//! Windows 0-Touch capture, passive keyboard/mouse/gamepad polling, and native WinRT OCR adapters.
//!
//! Strictly adheres to ADR-0001 (0-Touch anti-cheat invariant):
//! - Passive monitor screenshot capture via [`xcap::Monitor`] (no game process handles).
//! - Native `Windows.Media.Ocr` recognition via WinRT `SoftwareBitmap` (zero external DLLs).
//! - Passive read-only edge-detected input polling via `GetAsyncKeyState` (keyboard/mouse) and
//!   `XInputGetState` (gamepad) (zero global hooks, zero `XInputSetState`, zero `SendInput`,
//!   zero memory reads).

use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine as WinRtOcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{
    CoIncrementMTAUsage, CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_LSHIFT, VK_RBUTTON, VK_SPACE,
};
use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
use xcap::{Monitor, Window};

use crate::platform::{
    compute_monitor_relative_region, echo_vkey_for_layout, group_ocr_words_into_rows,
    is_wuwa_window_title, parse_capture_target_id, poll_xinput_edges, shared_monotonic_epoch,
    upscale_rgba_2x, CaptureTargetInfo, HoldActionTracker, ParsedCaptureTarget,
    PlatformCapabilities, XInputEdgeState, XINPUT_X,
};
use crate::ports::{
    CaptureError, CombatAction, Frame, FrameSource, InputEvent, InputSource, KeyboardLayout,
    OcrEngine,
};

/// Enumerates all available display monitors and eligible non-minimized windows on Windows.
///
/// Any visible window whose title contains `"wuthering waves"` (case-insensitive) is sorted to
/// the top, followed by display monitors (primary first), followed by other visible windows.
#[must_use]
pub fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    let mut wuwa_windows = Vec::new();
    let mut other_windows = Vec::new();

    if let Ok(windows) = Window::all() {
        for window in windows {
            if window.is_minimized().unwrap_or(true) {
                continue;
            }
            let Ok(raw_title) = window.title() else {
                continue;
            };
            let title = raw_title.trim().to_string();
            if title.is_empty() {
                continue;
            }
            let Ok(width) = window.width() else {
                continue;
            };
            let Ok(height) = window.height() else {
                continue;
            };
            if width < 320 || height < 200 {
                continue;
            }
            let Ok(id) = window.id() else {
                continue;
            };

            let info = CaptureTargetInfo {
                id: format!("window:{id}"),
                kind: "window".to_string(),
                title,
                width,
                height,
                is_primary: false,
            };

            if is_wuwa_window_title(&info.title) {
                wuwa_windows.push(info);
            } else {
                other_windows.push(info);
            }
        }
    }

    let mut monitors_info = Vec::new();
    if let Ok(monitors) = Monitor::all() {
        for monitor in monitors {
            let Ok(id) = monitor.id() else {
                continue;
            };
            let raw_name = monitor.name().unwrap_or_default();
            let title = {
                let trimmed = raw_name.trim();
                if trimmed.is_empty() {
                    format!("Monitor {id}")
                } else {
                    trimmed.to_string()
                }
            };
            let width = monitor.width().unwrap_or(0);
            let height = monitor.height().unwrap_or(0);
            let is_primary = monitor.is_primary().unwrap_or(false);

            monitors_info.push(CaptureTargetInfo {
                id: format!("monitor:{id}"),
                kind: "monitor".to_string(),
                title,
                width,
                height,
                is_primary,
            });
        }
    }

    monitors_info.sort_by_key(|m| !m.is_primary);
    other_windows.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
    });

    let mut targets =
        Vec::with_capacity(wuwa_windows.len() + monitors_info.len() + other_windows.len());
    targets.extend(wuwa_windows);
    targets.extend(monitors_info);
    targets.extend(other_windows);
    targets
}

/// TTL for caching the resolved monitor ID and optional monitor-relative window crop rectangle.
///
/// Avoids calling `Window::all()` on every 10 Hz telemetry tick while automatically refreshing
/// within 3 seconds (or immediately on capture failure) if the user moves or resizes the window.
const CAPTURE_PLAN_CACHE_TTL: Duration = Duration::from_secs(3);

/// Lightweight cached capture plan storing strictly primitive integer coordinates/IDs
/// (zero raw OS handles, `Send + Sync`, zero `unsafe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CachedCapturePlan {
    monitor_id: u32,
    region: Option<(u32, u32, u32, u32)>,
}

/// Passive screen/window capturer backed strictly by [`xcap::Monitor`] capture APIs.
///
/// Strictly enforces ADR-0001 and DX11/DX12 swapchain compatibility:
/// - NEVER calls `Window::capture_image()` (`PrintWindow`) or `OpenProcess` on the game window.
/// - For `"auto"` and `"window:<id>"` targets, locates the window's host monitor via
///   `Window::current_monitor()` (`MonitorFromWindow`), then captures either the full monitor via
///   `Monitor::capture_image()` (borderless fullscreen / >= 95% coverage) or the clamped window
///   rectangle via `Monitor::capture_region()` (windowed mode).
/// - Caches the resolved primitive plan (`monitor_id` + optional relative region) for 3 seconds
///   and invalidates immediately on any capture failure.
#[derive(Debug)]
pub struct WindowsScreenCapturer {
    started_at: Instant,
    target_id: Option<String>,
    cached_plan: Option<CachedCapturePlan>,
    cached_at: Option<Instant>,
}

impl WindowsScreenCapturer {
    /// Creates a new passive Windows screen capturer in `"auto"` mode after verifying that at
    /// least one monitor is visible to the OS compositor.
    pub fn new() -> Result<Self, CaptureError> {
        Self::for_target(None)
    }

    /// Creates a new passive Windows screen capturer targeting `target_id`
    /// (`None` / `"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub fn for_target(target_id: Option<&str>) -> Result<Self, CaptureError> {
        let parsed = parse_capture_target_id(target_id)?;
        let normalized_target = match parsed {
            ParsedCaptureTarget::Auto => None,
            ParsedCaptureTarget::Window(id) => Some(format!("window:{id}")),
            ParsedCaptureTarget::Monitor(id) => Some(format!("monitor:{id}")),
        };

        let monitors = Monitor::all().map_err(|err| {
            CaptureError::Unavailable(format!("failed to enumerate monitors: {err}"))
        })?;
        if monitors.is_empty() {
            return Err(CaptureError::Unavailable(
                "no active display monitors found".to_string(),
            ));
        }

        Ok(Self {
            started_at: shared_monotonic_epoch(),
            target_id: normalized_target,
            cached_plan: None,
            cached_at: None,
        })
    }

    fn resolve_primary_monitor_plan() -> Result<CachedCapturePlan, CaptureError> {
        let monitors = Monitor::all().map_err(|err| {
            CaptureError::Unavailable(format!("failed to enumerate monitors: {err}"))
        })?;

        let primary = monitors
            .iter()
            .find(|monitor| monitor.is_primary().unwrap_or(false))
            .or_else(|| monitors.first())
            .ok_or_else(|| {
                CaptureError::Unavailable("no active display monitors found".to_string())
            })?;

        let monitor_id = primary.id().map_err(|err| {
            CaptureError::Unavailable(format!("failed to read primary monitor id: {err}"))
        })?;

        Ok(CachedCapturePlan {
            monitor_id,
            region: None,
        })
    }

    fn resolve_window_plan(window: &Window) -> Result<CachedCapturePlan, CaptureError> {
        let monitor = window.current_monitor().map_err(|err| {
            CaptureError::Unavailable(format!("failed to resolve window host monitor: {err}"))
        })?;
        let monitor_id = monitor.id().map_err(|err| {
            CaptureError::Unavailable(format!("failed to read host monitor id: {err}"))
        })?;

        let region = match (
            monitor.x(),
            monitor.y(),
            monitor.width(),
            monitor.height(),
            window.x(),
            window.y(),
            window.width(),
            window.height(),
        ) {
            (
                Ok(mon_x),
                Ok(mon_y),
                Ok(mon_w),
                Ok(mon_h),
                Ok(win_x),
                Ok(win_y),
                Ok(win_w),
                Ok(win_h),
            ) => compute_monitor_relative_region(
                mon_x, mon_y, mon_w, mon_h, win_x, win_y, win_w, win_h,
            ),
            _ => None,
        };

        Ok(CachedCapturePlan { monitor_id, region })
    }

    fn resolve_plan(&self) -> Result<CachedCapturePlan, CaptureError> {
        match parse_capture_target_id(self.target_id.as_deref())? {
            ParsedCaptureTarget::Monitor(monitor_id) => {
                let monitors = Monitor::all().map_err(|err| {
                    CaptureError::Unavailable(format!("failed to enumerate monitors: {err}"))
                })?;
                let exists = monitors
                    .iter()
                    .any(|monitor| monitor.id().ok() == Some(monitor_id));
                if !exists {
                    return Err(CaptureError::Unavailable(format!(
                        "target monitor 'monitor:{monitor_id}' is no longer available"
                    )));
                }
                Ok(CachedCapturePlan {
                    monitor_id,
                    region: None,
                })
            }
            ParsedCaptureTarget::Window(window_id) => {
                let windows = Window::all().map_err(|err| {
                    CaptureError::Unavailable(format!("failed to enumerate windows: {err}"))
                })?;
                let target = windows
                    .into_iter()
                    .find(|window| window.id().ok() == Some(window_id))
                    .ok_or_else(|| {
                        CaptureError::Unavailable(format!(
                            "target window 'window:{window_id}' is no longer available"
                        ))
                    })?;
                if target.is_minimized().unwrap_or(false) {
                    return Err(CaptureError::Unavailable(format!(
                        "target window 'window:{window_id}' is currently minimized"
                    )));
                }
                Self::resolve_window_plan(&target)
            }
            ParsedCaptureTarget::Auto => {
                let wuwa_plan = Window::all().ok().and_then(|windows| {
                    windows
                        .into_iter()
                        .find(|window| {
                            if window.is_minimized().unwrap_or(true) {
                                return false;
                            }
                            let matches_title = window
                                .title()
                                .ok()
                                .is_some_and(|title| is_wuwa_window_title(&title));
                            if !matches_title {
                                return false;
                            }
                            let w = window.width().unwrap_or(0);
                            let h = window.height().unwrap_or(0);
                            w >= 640 && h >= 360
                        })
                        .and_then(|window| Self::resolve_window_plan(&window).ok())
                });

                if let Some(plan) = wuwa_plan {
                    Ok(plan)
                } else {
                    Self::resolve_primary_monitor_plan()
                }
            }
        }
    }

    fn capture_with_plan(&self, plan: CachedCapturePlan) -> Result<Frame, CaptureError> {
        let monitors = Monitor::all().map_err(|err| {
            CaptureError::Unavailable(format!("failed to enumerate monitors: {err}"))
        })?;
        let target = monitors
            .into_iter()
            .find(|monitor| monitor.id().ok() == Some(plan.monitor_id))
            .ok_or_else(|| {
                CaptureError::Unavailable(format!(
                    "target monitor 'monitor:{}' is no longer available",
                    plan.monitor_id
                ))
            })?;

        let image = match plan.region {
            Some((rel_x, rel_y, cap_w, cap_h)) => {
                target.capture_region(rel_x, rel_y, cap_w, cap_h).map_err(|err| {
                    CaptureError::Unavailable(format!(
                        "failed to capture monitor:{} region ({rel_x},{rel_y} {cap_w}x{cap_h}): {err}",
                        plan.monitor_id
                    ))
                })?
            }
            None => target.capture_image().map_err(|err| {
                CaptureError::Unavailable(format!(
                    "failed to capture monitor:{}: {err}",
                    plan.monitor_id
                ))
            })?,
        };

        let (width, height) = image.dimensions();
        let rgba = image.into_raw();
        let timestamp_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);

        Frame::try_new(timestamp_ms, width, height, rgba)
    }
}

impl FrameSource for WindowsScreenCapturer {
    fn next_frame(&mut self) -> Result<Option<Frame>, CaptureError> {
        if let (Some(plan), Some(cached_at)) = (self.cached_plan, self.cached_at) {
            if cached_at.elapsed() < CAPTURE_PLAN_CACHE_TTL {
                if let Ok(frame) = self.capture_with_plan(plan) {
                    return Ok(Some(frame));
                }
                // Invalidate stale cache immediately on capture failure and re-resolve once.
                self.cached_plan = None;
                self.cached_at = None;
            }
        }

        let plan = self.resolve_plan()?;
        match self.capture_with_plan(plan) {
            Ok(frame) => {
                self.cached_plan = Some(plan);
                self.cached_at = Some(Instant::now());
                Ok(Some(frame))
            }
            Err(err) => {
                self.cached_plan = None;
                self.cached_at = None;
                Err(err)
            }
        }
    }
}

/// RAII guard ensuring COM MTA is initialized on the calling thread before WinRT activation.
///
/// Calls `CoUninitialize` on drop **only** when `CoInitializeEx` returned `S_OK` or
/// `S_FALSE` (matching Win32 apartment ref-counting rules). When the thread was already
/// initialized in STA (`RPC_E_CHANGED_MODE`), the existing apartment is left untouched.
/// Keeps the process-wide COM Multi-Threaded Apartment (MTA) alive for the lifetime of the process
/// so WinRT agile objects (`Windows.Media.Ocr`) and their async threadpool workers never observe a
/// premature `1 -> 0` MTA teardown when short-lived worker threads call `CoUninitialize`.
fn ensure_process_mta() -> windows::core::Result<()> {
    static PROCESS_MTA: OnceLock<Result<(), i32>> = OnceLock::new();
    let res = PROCESS_MTA.get_or_init(|| {
        // SAFETY: `CoIncrementMTAUsage` increments the process-wide COM MTA usage refcount once;
        // intentionally retained until process exit so background WinRT callbacks remain valid.
        unsafe { CoIncrementMTAUsage() }
            .map(|_cookie| ())
            .map_err(|err| err.code().0)
    });
    match *res {
        Ok(()) => Ok(()),
        Err(hr) => Err(windows::core::Error::from_hresult(windows::core::HRESULT(
            hr,
        ))),
    }
}

struct ComGuard {
    should_uninitialize: bool,
    /// Prevent moving across threads so `CoUninitialize` always runs on the initializing thread.
    _not_send: PhantomData<*const ()>,
}

impl ComGuard {
    fn init_mta() -> windows::core::Result<Self> {
        ensure_process_mta()?;
        // SAFETY: `CoInitializeEx(None, COINIT_MULTITHREADED)` initializes COM MTA for the
        // calling thread and is paired with `CoUninitialize` in `Drop` when `S_OK` or `S_FALSE`.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninitialize: true,
                _not_send: PhantomData,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninitialize: false,
                _not_send: PhantomData,
            })
        } else {
            Err(windows::core::Error::from_hresult(hr))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Paired 1-to-1 with a successful `CoInitializeEx` on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Native Windows 10/11 OCR engine powered by `Windows.Media.Ocr.OcrEngine`.
///
/// Stores no cross-thread COM interface on the struct itself: each worker thread lazily caches
/// its own thread-local [`WinRtOcrEngine`] inside an active [`ComGuard`] scope backed by the
/// process-wide MTA (`CoIncrementMTAUsage`), avoiding repeated WinRT engine activation overhead
/// on every crop while preventing cross-thread or post-`CoUninitialize` faults.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsOcrEngine;

thread_local! {
    static CACHED_WINRT_OCR_ENGINE: RefCell<Option<WinRtOcrEngine>> = const { RefCell::new(None) };
}

fn get_or_create_thread_ocr_engine() -> Result<WinRtOcrEngine, CaptureError> {
    CACHED_WINRT_OCR_ENGINE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(ref engine) = *slot {
            return Ok(engine.clone());
        }
        let created = WinRtOcrEngine::TryCreateFromUserProfileLanguages().map_err(|err| {
            CaptureError::Unavailable(format!(
                "Windows.Media.Ocr unavailable (ensure a Windows OCR language pack is installed): {err}"
            ))
        })?;
        *slot = Some(created.clone());
        Ok(created)
    })
}

fn invalidate_thread_ocr_engine() {
    CACHED_WINRT_OCR_ENGINE.with(|cell| {
        let _ = cell.borrow_mut().take();
    });
}

impl WindowsOcrEngine {
    /// Verifies that the WinRT OCR engine can be initialized with the user's profile languages.
    pub fn new() -> Result<Self, CaptureError> {
        let _com = ComGuard::init_mta().map_err(|err| {
            CaptureError::Unavailable(format!("COM MTA initialization failed: {err}"))
        })?;
        let _probe = get_or_create_thread_ocr_engine()?;
        Ok(Self)
    }
}

impl OcrEngine for WindowsOcrEngine {
    fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
        let _com = ComGuard::init_mta().map_err(|err| {
            CaptureError::OcrFailed(format!("COM MTA initialization failed: {err}"))
        })?;
        read_text_with_active_com(frame)
    }
}

fn read_text_with_active_com(frame: &Frame) -> Result<String, CaptureError> {
    let engine = get_or_create_thread_ocr_engine()?;

    let max_dim = WinRtOcrEngine::MaxImageDimension().ok();
    if let Some(limit) = max_dim {
        if frame.width() > limit || frame.height() > limit {
            return Err(CaptureError::OcrFailed(format!(
                "frame {}x{} exceeds Windows OCR max dimension {limit}",
                frame.width(),
                frame.height()
            )));
        }
    }

    // Upscale 2x when both doubled dimensions stay within Windows OCR's maximum dimension,
    // substantially improving recognition of thin game glyphs (`%`, decimal points, `HP`).
    let upscaled = if max_dim.is_none_or(|limit| {
        frame.width().checked_mul(2).is_some_and(|w| w <= limit)
            && frame.height().checked_mul(2).is_some_and(|h| h <= limit)
    }) {
        upscale_rgba_2x(frame.width(), frame.height(), frame.rgba())
    } else {
        None
    };

    let (ocr_width, ocr_height, ocr_rgba): (u32, u32, &[u8]) = match upscaled.as_ref() {
        Some((w, h, buf)) => (*w, *h, buf.as_slice()),
        None => (frame.width(), frame.height(), frame.rgba()),
    };

    let width_i32 = i32::try_from(ocr_width).map_err(|_| CaptureError::InvalidFrame {
        width: ocr_width,
        height: ocr_height,
    })?;
    let height_i32 = i32::try_from(ocr_height).map_err(|_| CaptureError::InvalidFrame {
        width: ocr_width,
        height: ocr_height,
    })?;

    // Convert RGBA8 -> BGRA8 for Windows SoftwareBitmap::CreateCopyFromBuffer.
    let mut bgra = Vec::with_capacity(ocr_rgba.len());
    for px in ocr_rgba.as_chunks::<4>().0 {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(px[3]);
    }

    if u32::try_from(bgra.len()).is_err() {
        return Err(CaptureError::InvalidFrame {
            width: ocr_width,
            height: ocr_height,
        });
    }

    let writer = DataWriter::new()
        .map_err(|err| CaptureError::OcrFailed(format!("DataWriter::new failed: {err}")))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|err| CaptureError::OcrFailed(format!("DataWriter::WriteBytes failed: {err}")))?;
    let buffer = writer.DetachBuffer().map_err(|err| {
        CaptureError::OcrFailed(format!("DataWriter::DetachBuffer failed: {err}"))
    })?;

    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width_i32,
        height_i32,
    )
    .map_err(|err| {
        CaptureError::OcrFailed(format!(
            "SoftwareBitmap::CreateCopyFromBuffer failed: {err}"
        ))
    })?;

    let operation = engine.RecognizeAsync(&bitmap).map_err(|err| {
        invalidate_thread_ocr_engine();
        CaptureError::OcrFailed(format!("OcrEngine::RecognizeAsync failed: {err}"))
    })?;
    let result = operation.join().map_err(|err| {
        invalidate_thread_ocr_engine();
        CaptureError::OcrFailed(format!("OCR recognition operation failed: {err}"))
    })?;

    let lines = result
        .Lines()
        .map_err(|err| CaptureError::OcrFailed(format!("OcrResult::Lines failed: {err}")))?;

    let mut words = Vec::new();
    for line in lines {
        let line_words = line
            .Words()
            .map_err(|err| CaptureError::OcrFailed(format!("OcrLine::Words failed: {err}")))?;
        for word in line_words {
            let rect = word.BoundingRect().map_err(|err| {
                CaptureError::OcrFailed(format!("OcrWord::BoundingRect failed: {err}"))
            })?;
            let text = word
                .Text()
                .map_err(|err| CaptureError::OcrFailed(format!("OcrWord::Text failed: {err}")))?
                .to_string_lossy();
            words.push((rect.X, rect.Y + rect.Height * 0.5, rect.Height, text));
        }
    }

    Ok(group_ocr_words_into_rows(&words))
}

/// Builds the 10-key combat polling table for `layout`.
///
/// On [`KeyboardLayout::Azerty`], `'A'` is bound to [`CombatAction::Echo`] and `'Q'` is never
/// polled so strafing left cannot trigger false Echo activations.
/// On [`KeyboardLayout::Qwerty`], `'Q'` is bound to [`CombatAction::Echo`].
const fn tracked_keys_for_layout(layout: KeyboardLayout) -> [(i32, CombatAction); 10] {
    [
        (b'1' as i32, CombatAction::Swap(1)),
        (b'2' as i32, CombatAction::Swap(2)),
        (b'3' as i32, CombatAction::Swap(3)),
        (b'E' as i32, CombatAction::Skill),
        (b'R' as i32, CombatAction::Liberation),
        (echo_vkey_for_layout(layout), CombatAction::Echo),
        (VK_LSHIFT.0 as i32, CombatAction::Dodge),
        (VK_RBUTTON.0 as i32, CombatAction::Dodge),
        (VK_SPACE.0 as i32, CombatAction::Jump),
        (VK_LBUTTON.0 as i32, CombatAction::BasicAttack),
    ]
}

/// Win32 `ERROR_SUCCESS` (`0`) returned by `XInputGetState` when a controller slot is connected.
const XINPUT_ERROR_SUCCESS: u32 = 0;

/// Passive read-only Windows keyboard, mouse, and XInput gamepad poller using rising-edge
/// detection via `GetAsyncKeyState` and `XInputGetState` (ADR-0001: zero global hooks,
/// zero `XInputSetState`, zero input injection).
#[derive(Debug)]
pub struct WindowsInputPoller {
    started_at: Instant,
    tracked_keys: [(i32, CombatAction); 10],
    prev_down: [bool; 10],
    lmb_hold_tracker: HoldActionTracker,
    gamepad_states: [Option<XInputEdgeState>; 4],
    gamepad_attack_hold_trackers: [HoldActionTracker; 4],
}

/// Backwards-compatible alias for [`WindowsInputPoller`].
pub type WindowsKeyboardPoller = WindowsInputPoller;

impl WindowsInputPoller {
    /// Creates a new passive poller for the given [`KeyboardLayout`], seeded with the current
    /// physical key and connected XInput gamepad states so inputs already held down at startup
    /// do not trigger spurious events.
    #[must_use]
    pub fn with_layout(layout: KeyboardLayout) -> Self {
        let tracked_keys = tracked_keys_for_layout(layout);
        let mut prev_down = [false; 10];
        let mut lmb_hold_tracker = HoldActionTracker::new();
        for (idx, &(vkey, _)) in tracked_keys.iter().enumerate() {
            let down = is_vkey_pressed(vkey);
            prev_down[idx] = down;
            if vkey == VK_LBUTTON.0 as i32 {
                lmb_hold_tracker.seed_held(down);
            }
        }
        let mut gamepad_states = [None; 4];
        let mut gamepad_attack_hold_trackers = [HoldActionTracker::new(); 4];
        for (slot, state_slot) in gamepad_states.iter_mut().enumerate() {
            if let Ok(user_index) = u32::try_from(slot) {
                let state = read_xinput_state(user_index);
                if let Some(curr) = state {
                    gamepad_attack_hold_trackers[slot].seed_held((curr.buttons & XINPUT_X) != 0);
                }
                *state_slot = state;
            }
        }
        Self {
            started_at: shared_monotonic_epoch(),
            tracked_keys,
            prev_down,
            lmb_hold_tracker,
            gamepad_states,
            gamepad_attack_hold_trackers,
        }
    }

    /// Creates a new passive poller using the default QWERTY combat key bindings.
    #[must_use]
    pub fn new() -> Self {
        Self::with_layout(KeyboardLayout::Qwerty)
    }
}

impl Default for WindowsInputPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSource for WindowsInputPoller {
    fn poll_events(&mut self) -> Result<Vec<InputEvent>, CaptureError> {
        let timestamp_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut events = Vec::new();

        for (idx, &(vkey, action)) in self.tracked_keys.iter().enumerate() {
            let is_down = is_vkey_pressed(vkey);
            if is_down && !self.prev_down[idx] {
                events.push(InputEvent {
                    timestamp_ms,
                    action,
                });
            }
            if vkey == VK_LBUTTON.0 as i32 {
                if let Some(held_action) = self.lmb_hold_tracker.update(is_down, timestamp_ms) {
                    events.push(InputEvent {
                        timestamp_ms,
                        action: held_action,
                    });
                }
            }
            self.prev_down[idx] = is_down;
        }

        for (slot, prev_slot) in self.gamepad_states.iter_mut().enumerate() {
            let Ok(user_index) = u32::try_from(slot) else {
                continue;
            };
            match read_xinput_state(user_index) {
                Some(curr) => match prev_slot {
                    Some(prev) => {
                        poll_xinput_edges(prev, curr, timestamp_ms, &mut events);
                        let attack_down = (curr.buttons & XINPUT_X) != 0;
                        if let Some(held_action) = self.gamepad_attack_hold_trackers[slot]
                            .update(attack_down, timestamp_ms)
                        {
                            events.push(InputEvent {
                                timestamp_ms,
                                action: held_action,
                            });
                        }
                    }
                    // Newly connected controller: seed current state without emitting phantom events.
                    None => {
                        *prev_slot = Some(curr);
                        self.gamepad_attack_hold_trackers[slot]
                            .seed_held((curr.buttons & XINPUT_X) != 0);
                    }
                },
                // Disconnected controller (`status != 0`): reset slot so reconnect re-seeds cleanly.
                None => {
                    *prev_slot = None;
                    self.gamepad_attack_hold_trackers[slot].reset();
                }
            }
        }

        Ok(events)
    }
}

/// Read-only Win32 key-state check testing the high-order bit (`0x8000`) of `GetAsyncKeyState`.
#[inline]
fn is_vkey_pressed(vkey: i32) -> bool {
    // SAFETY: `GetAsyncKeyState` is a passive read-only Win32 query taking a virtual-key code
    // and returning a bitmask without installing hooks or mutating OS input state.
    let state = unsafe { GetAsyncKeyState(vkey) };
    // High-order bit (0x8000, the sign bit of i16) indicates the key is currently down.
    state < 0
}

/// Read-only Win32 XInput query for controller slot `user_index` (`0..4`).
///
/// Strictly read-only (never calls `XInputSetState`): returns `Some(XInputEdgeState)` when
/// `XInputGetState` returns `ERROR_SUCCESS` (`0`), or `None` when the slot is disconnected.
#[inline]
fn read_xinput_state(user_index: u32) -> Option<XInputEdgeState> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: `XInputGetState` is a passive read-only Win32 query writing into a valid,
    // properly aligned `XINPUT_STATE` struct without hooks, vibration writes, or process handles.
    let status = unsafe { XInputGetState(user_index, std::ptr::from_mut(&mut state)) };
    if status == XINPUT_ERROR_SUCCESS {
        Some(XInputEdgeState {
            buttons: state.Gamepad.wButtons.0,
            left_trigger: state.Gamepad.bLeftTrigger,
            right_trigger: state.Gamepad.bRightTrigger,
        })
    } else {
        None
    }
}

/// Constructs a Windows passive [`FrameSource`] bound to `target_id`.
pub fn default_frame_source_for_target(
    target_id: Option<&str>,
) -> Result<Box<dyn FrameSource>, CaptureError> {
    Ok(Box::new(WindowsScreenCapturer::for_target(target_id)?))
}

/// Constructs the default Windows passive [`FrameSource`].
pub fn default_frame_source() -> Result<Box<dyn FrameSource>, CaptureError> {
    default_frame_source_for_target(None)
}

/// Constructs a Windows read-only [`InputSource`] configured for `layout`.
pub fn default_input_source_for_layout(
    layout: KeyboardLayout,
) -> Result<Box<dyn InputSource>, CaptureError> {
    Ok(Box::new(WindowsInputPoller::with_layout(layout)))
}

/// Constructs the default Windows read-only [`InputSource`] (QWERTY layout).
pub fn default_input_source() -> Result<Box<dyn InputSource>, CaptureError> {
    default_input_source_for_layout(KeyboardLayout::Qwerty)
}

/// Constructs the default Windows native [`OcrEngine`].
pub fn default_ocr_engine() -> Result<Box<dyn OcrEngine>, CaptureError> {
    Ok(Box::new(WindowsOcrEngine::new()?))
}

/// Queries our own process access token to detect whether WuWa Helper is running elevated.
///
/// Strictly adheres to ADR-0001: inspects ONLY `GetCurrentProcess()` (zero interaction with
/// Wuthering Waves or any external process) and returns `None` cleanly on any OS error.
fn is_current_process_elevated() -> Option<bool> {
    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess()` returns a pseudo-handle to our own process (no close
    // needed), and `OpenProcessToken` writes a valid token handle into `token` on `Ok(())`.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if opened.is_err() || token.is_invalid() {
        return None;
    }

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned_len: u32 = 0;
    let Ok(buf_size) = u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()) else {
        // SAFETY: `token` was opened by `OpenProcessToken` above and is closed once here.
        let _ = unsafe { CloseHandle(token) };
        return None;
    };

    // SAFETY: `token` is a valid `TOKEN_QUERY` handle for our own process and `elevation`
    // is a properly aligned `TOKEN_ELEVATION` buffer of size `buf_size`.
    let query_result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::from_mut(&mut elevation).cast::<core::ffi::c_void>()),
            buf_size,
            &mut returned_len,
        )
    };

    // SAFETY: `token` was opened by `OpenProcessToken` above and is closed exactly once.
    let _ = unsafe { CloseHandle(token) };

    query_result.ok().map(|()| elevation.TokenIsElevated != 0)
}

/// Reports live 0-Touch Windows capture capabilities.
#[must_use]
pub fn platform_capture_capabilities() -> PlatformCapabilities {
    PlatformCapabilities {
        os: std::env::consts::OS.to_string(),
        screen_capture_available: true,
        input_polling_available: true,
        native_ocr_available: true,
        is_elevated_admin: is_current_process_elevated(),
        notes: "Windows 0-Touch adapters active (xcap passive screen capture, passive Keyboard (AZERTY/QWERTY) & Gamepad (XInput) 0-Touch input polling via GetAsyncKeyState/XInputGetState, Windows.Media.Ocr).".to_string(),
    }
}
