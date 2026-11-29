//! Windows 0-Touch capture, passive keyboard/mouse polling, and native WinRT OCR adapters.
//!
//! Strictly adheres to ADR-0001 (0-Touch anti-cheat invariant):
//! - Passive monitor screenshot capture via [`xcap::Monitor`] (no game process handles).
//! - Native `Windows.Media.Ocr` recognition via WinRT `SoftwareBitmap` (zero external DLLs).
//! - Passive read-only edge-detected key polling via `GetAsyncKeyState` (zero global hooks,
//!   zero `SendInput`, zero memory reads).

use std::marker::PhantomData;
use std::time::Instant;

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine as WinRtOcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_LSHIFT, VK_RBUTTON, VK_SPACE,
};
use xcap::Monitor;

use crate::platform::{
    echo_vkey_for_layout, group_ocr_words_into_rows, upscale_rgba_2x, PlatformCapabilities,
};
use crate::ports::{
    CaptureError, CombatAction, Frame, FrameSource, InputEvent, InputSource, KeyboardLayout,
    OcrEngine,
};

/// Passive primary-monitor screen capturer backed by [`xcap::Monitor`].
///
/// Resolves the primary monitor on each capture so the capturer remains `Send` without
/// `unsafe` and survives display hotplug or resolution changes gracefully.
#[derive(Debug)]
pub struct WindowsScreenCapturer {
    started_at: Instant,
}

impl WindowsScreenCapturer {
    /// Creates a new passive Windows screen capturer after verifying that at least one
    /// monitor is visible to the OS compositor.
    pub fn new() -> Result<Self, CaptureError> {
        let monitors = Monitor::all()
            .map_err(|err| CaptureError::Unavailable(format!("failed to enumerate monitors: {err}")))?;
        if monitors.is_empty() {
            return Err(CaptureError::Unavailable(
                "no active display monitors found".to_string(),
            ));
        }
        Ok(Self {
            started_at: Instant::now(),
        })
    }
}

impl FrameSource for WindowsScreenCapturer {
    fn next_frame(&mut self) -> Result<Option<Frame>, CaptureError> {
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

        let image = primary.capture_image().map_err(|err| {
            CaptureError::Unavailable(format!("failed to capture primary monitor: {err}"))
        })?;

        let (width, height) = image.dimensions();
        let rgba = image.into_raw();
        let timestamp_ms = u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);

        Frame::try_new(timestamp_ms, width, height, rgba).map(Some)
    }
}

/// RAII guard ensuring COM MTA is initialized on the calling thread before WinRT activation.
///
/// Calls `CoUninitialize` on drop **only** when `CoInitializeEx` returned `S_OK` or
/// `S_FALSE` (matching Win32 apartment ref-counting rules). When the thread was already
/// initialized in STA (`RPC_E_CHANGED_MODE`), the existing apartment is left untouched.
struct ComGuard {
    should_uninitialize: bool,
    /// Prevent moving across threads so `CoUninitialize` always runs on the initializing thread.
    _not_send: PhantomData<*const ()>,
}

impl ComGuard {
    fn init_mta() -> windows::core::Result<Self> {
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
#[derive(Debug, Clone)]
pub struct WindowsOcrEngine {
    engine: WinRtOcrEngine,
}

impl WindowsOcrEngine {
    /// Initializes the WinRT OCR engine using the user's installed profile languages.
    pub fn new() -> Result<Self, CaptureError> {
        let _com = ComGuard::init_mta().map_err(|err| {
            CaptureError::Unavailable(format!("COM MTA initialization failed: {err}"))
        })?;
        let engine = WinRtOcrEngine::TryCreateFromUserProfileLanguages().map_err(|err| {
            CaptureError::Unavailable(format!(
                "Windows.Media.Ocr unavailable (ensure a Windows OCR language pack is installed): {err}"
            ))
        })?;
        Ok(Self { engine })
    }
}

impl OcrEngine for WindowsOcrEngine {
    fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
        let _com = ComGuard::init_mta().map_err(|err| {
            CaptureError::OcrFailed(format!("COM MTA initialization failed: {err}"))
        })?;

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
        writer.WriteBytes(&bgra).map_err(|err| {
            CaptureError::OcrFailed(format!("DataWriter::WriteBytes failed: {err}"))
        })?;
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

        let operation = self.engine.RecognizeAsync(&bitmap).map_err(|err| {
            CaptureError::OcrFailed(format!("OcrEngine::RecognizeAsync failed: {err}"))
        })?;
        let result = operation.join().map_err(|err| {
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

/// Passive read-only Windows keyboard & mouse poller using `GetAsyncKeyState` rising-edge
/// detection (ADR-0001: zero global hooks, zero input injection).
#[derive(Debug)]
pub struct WindowsKeyboardPoller {
    started_at: Instant,
    tracked_keys: [(i32, CombatAction); 10],
    prev_down: [bool; 10],
}

impl WindowsKeyboardPoller {
    /// Creates a new passive poller for the given [`KeyboardLayout`], seeded with the current
    /// physical key states so keys already held down at startup do not trigger spurious events.
    #[must_use]
    pub fn with_layout(layout: KeyboardLayout) -> Self {
        let tracked_keys = tracked_keys_for_layout(layout);
        let mut prev_down = [false; 10];
        for (idx, &(vkey, _)) in tracked_keys.iter().enumerate() {
            prev_down[idx] = is_vkey_pressed(vkey);
        }
        Self {
            started_at: Instant::now(),
            tracked_keys,
            prev_down,
        }
    }

    /// Creates a new passive poller using the default QWERTY combat key bindings.
    #[must_use]
    pub fn new() -> Self {
        Self::with_layout(KeyboardLayout::Qwerty)
    }
}

impl Default for WindowsKeyboardPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSource for WindowsKeyboardPoller {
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
            self.prev_down[idx] = is_down;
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

/// Constructs the default Windows passive [`FrameSource`].
pub fn default_frame_source() -> Result<Box<dyn FrameSource>, CaptureError> {
    Ok(Box::new(WindowsScreenCapturer::new()?))
}

/// Constructs a Windows read-only [`InputSource`] configured for `layout`.
pub fn default_input_source_for_layout(
    layout: KeyboardLayout,
) -> Result<Box<dyn InputSource>, CaptureError> {
    Ok(Box::new(WindowsKeyboardPoller::with_layout(layout)))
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
        notes: "Windows 0-Touch adapters active (xcap passive screen capture, GetAsyncKeyState read-only polling, Windows.Media.Ocr).".to_string(),
    }
}
