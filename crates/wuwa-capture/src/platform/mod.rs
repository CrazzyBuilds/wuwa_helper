//! Platform-abstracted 0-Touch capture adapters (ADR-0001, ADR-0003).
//!
//! On Windows, live screen capture, passive key-state polling, and native WinRT OCR
//! are provided via [`windows`]. On other platforms (Linux/macOS), [`unsupported`]
//! returns clean [`CaptureError::Unavailable`] errors while deterministic replay
//! sources in [`crate::replay`] remain available everywhere.

use std::sync::OnceLock;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::ports::{
    CaptureError, CombatAction, FrameSource, InputEvent, InputSource, KeyboardLayout, OcrEngine,
};

/// Returns the process-wide shared monotonic clock epoch used by both live screen capture
/// (`Frame.timestamp_ms`) and passive input polling (`InputEvent.timestamp_ms`) so frame and
/// input timestamps stay aligned on a single zero-skew timeline.
#[must_use]
pub fn shared_monotonic_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(not(target_os = "windows"))]
pub mod unsupported;

/// Maximum source frame edge length eligible for 2x OCR upscaling (`2048 * 2 = 4096`),
/// staying safely within Windows `OcrEngine::MaxImageDimension()`.
const DEFAULT_MAX_UPSCALE_SOURCE_DIM: u32 = 2048;

/// Groups OCR word detections `(x, y_center, height, text)` into visual horizontal rows.
///
/// `Windows.Media.Ocr` frequently emits multi-column UI panels (such as Echo stat labels on the
/// left and values on the right) as separate column blocks rather than row-by-row lines.
/// Clustering words by `y_center` within `(median_height * 0.65).max(6.0)` and sorting each
/// row left-to-right by `x` reconstructs clean `"<label> <value>"` lines.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[must_use]
pub(crate) fn group_ocr_words_into_rows(words: &[(f32, f32, f32, String)]) -> String {
    let mut valid: Vec<(f32, f32, f32, &str)> = words
        .iter()
        .filter_map(|(x, y_center, height, text)| {
            let trimmed = text.trim();
            if trimmed.is_empty() || !x.is_finite() || !y_center.is_finite() || !height.is_finite()
            {
                return None;
            }
            Some((*x, *y_center, *height, trimmed))
        })
        .collect();

    if valid.is_empty() {
        return String::new();
    }

    let mut heights: Vec<f32> = valid
        .iter()
        .map(|(_, _, height, _)| *height)
        .filter(|height| *height > 0.0)
        .collect();
    heights.sort_by(f32::total_cmp);

    let median_height = if heights.is_empty() {
        0.0
    } else if heights.len() % 2 == 1 {
        heights[heights.len() / 2]
    } else {
        let mid = heights.len() / 2;
        (heights[mid - 1] + heights[mid]) * 0.5
    };
    let row_tolerance = (median_height * 0.65).max(6.0);

    valid.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.total_cmp(&b.0)));

    struct OcrRow<'a> {
        y_sum: f32,
        count: usize,
        words: Vec<(f32, &'a str)>,
    }

    let mut rows: Vec<OcrRow<'_>> = Vec::new();
    for (x, y_center, _, text) in valid {
        if let Some(row) = rows.last_mut() {
            let row_mean_y = row.y_sum / (row.count as f32);
            if (y_center - row_mean_y).abs() <= row_tolerance {
                row.y_sum += y_center;
                row.count += 1;
                row.words.push((x, text));
                continue;
            }
        }
        rows.push(OcrRow {
            y_sum: y_center,
            count: 1,
            words: vec![(x, text)],
        });
    }

    let mut output_lines = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.words.sort_by(|a, b| a.0.total_cmp(&b.0));
        let line = row
            .words
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join(" ");
        output_lines.push(line);
    }

    output_lines.join("\n")
}

/// Computes exact pixel-center-aligned bilinear sample indices and quarter-pixel weights (`w0 + w1 == 4`)
/// for a 2x upscaled coordinate `dst` along an axis of source length `src_len`.
#[inline]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn bilinear_2x_axis(dst: usize, src_len: usize) -> (usize, usize, u32, u32) {
    if src_len <= 1 || dst == 0 {
        (0, 0, 4, 0)
    } else if dst >= src_len * 2 - 1 {
        (src_len - 1, src_len - 1, 4, 0)
    } else {
        let base = (dst - 1) / 2;
        let w1 = if (dst & 1) == 1 { 1 } else { 3 };
        (base, base + 1, 4 - w1, w1)
    }
}

/// Performs a fast 2x bilinear upscale on an RGBA8 image buffer when `width.max(height) <= 2048`.
///
/// Returns `None` if dimensions are zero, exceed the safe 2x upscale cap (`2048`), overflow,
/// or do not match `rgba.len()`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[must_use]
pub(crate) fn upscale_rgba_2x(width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if width == 0 || height == 0 || width.max(height) > DEFAULT_MAX_UPSCALE_SOURCE_DIM {
        return None;
    }

    let src_w = usize::try_from(width).ok()?;
    let src_h = usize::try_from(height).ok()?;
    let expected_len = src_w.checked_mul(src_h)?.checked_mul(4)?;
    if rgba.len() != expected_len {
        return None;
    }

    let out_w_u32 = width.checked_mul(2)?;
    let out_h_u32 = height.checked_mul(2)?;
    let out_w = usize::try_from(out_w_u32).ok()?;
    let out_h = usize::try_from(out_h_u32).ok()?;
    let out_len = out_w.checked_mul(out_h)?.checked_mul(4)?;

    let mut out = vec![0u8; out_len];
    let src_stride = src_w * 4;
    let out_stride = out_w * 4;

    // Precompute horizontal lookup table once per call so inner loops stay tight and branchless.
    let x_lut: Vec<(usize, usize, u32, u32)> =
        (0..out_w).map(|dx| bilinear_2x_axis(dx, src_w)).collect();

    for dy in 0..out_h {
        let (y0, y1, wy0, wy1) = bilinear_2x_axis(dy, src_h);
        let row0_offset = y0 * src_stride;
        let row1_offset = y1 * src_stride;
        let dst_row_offset = dy * out_stride;

        for (dx, &(x0, x1, wx0, wx1)) in x_lut.iter().enumerate() {
            let p00 = row0_offset + x0 * 4;
            let p01 = row0_offset + x1 * 4;
            let p10 = row1_offset + x0 * 4;
            let p11 = row1_offset + x1 * 4;
            let dst = dst_row_offset + dx * 4;

            let w00 = wy0 * wx0;
            let w01 = wy0 * wx1;
            let w10 = wy1 * wx0;
            let w11 = wy1 * wx1;

            for c in 0..4 {
                let sum = u32::from(rgba[p00 + c]) * w00
                    + u32::from(rgba[p01 + c]) * w01
                    + u32::from(rgba[p10 + c]) * w10
                    + u32::from(rgba[p11 + c]) * w11;
                out[dst + c] = ((sum + 8) >> 4) as u8;
            }
        }
    }

    Some((out_w_u32, out_h_u32, out))
}

/// Minimum continuous hold duration (ms) on the attack button (`LMB` / Gamepad `X`) to emit
/// a [`CombatAction::HeavyAttack`] event.
pub const HEAVY_ATTACK_HOLD_MS: u64 = 320;

/// Pure, cross-platform tracker that emits a held [`CombatAction`] (such as
/// [`CombatAction::HeavyAttack`]) once a button remains continuously pressed for at least
/// `threshold_ms` milliseconds without repeating until released and re-pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldActionTracker {
    pressed_since_ms: Option<u64>,
    fired: bool,
    threshold_ms: u64,
    action: CombatAction,
}

impl HoldActionTracker {
    /// Creates a new tracker configured for [`CombatAction::HeavyAttack`] at
    /// [`HEAVY_ATTACK_HOLD_MS`] (`320ms`).
    #[must_use]
    pub const fn new() -> Self {
        Self::with_threshold(HEAVY_ATTACK_HOLD_MS, CombatAction::HeavyAttack)
    }

    /// Creates a tracker with a custom hold threshold and emitted [`CombatAction`].
    #[must_use]
    pub const fn with_threshold(threshold_ms: u64, action: CombatAction) -> Self {
        Self {
            pressed_since_ms: None,
            fired: false,
            threshold_ms,
            action,
        }
    }

    /// Seeds initial startup/reconnect button state so an attack button already held down
    /// before polling began does not trigger a phantom hold event until released and re-pressed.
    pub fn seed_held(&mut self, is_down: bool) {
        if is_down {
            self.pressed_since_ms = Some(0);
            self.fired = true;
        } else {
            self.reset();
        }
    }

    /// Resets held state (e.g., when a gamepad disconnects).
    pub fn reset(&mut self) {
        self.pressed_since_ms = None;
        self.fired = false;
    }

    /// Updates the tracker with the current button state at `now_ms`.
    ///
    /// - On rising edge (`!was_down && is_down`): records `pressed_since_ms = Some(now_ms)` and
    ///   returns `None` (the caller still emits the tap action such as [`CombatAction::BasicAttack`]).
    /// - While held and `!fired` once `now_ms.saturating_sub(start_ms) >= threshold_ms`: marks
    ///   `fired = true` and returns `Some(action)` exactly once per hold.
    /// - On release (`!is_down`): resets internal state so a subsequent hold can fire again.
    #[must_use]
    pub fn update(&mut self, is_down: bool, now_ms: u64) -> Option<CombatAction> {
        if !is_down {
            self.pressed_since_ms = None;
            self.fired = false;
            return None;
        }

        match self.pressed_since_ms {
            None => {
                self.pressed_since_ms = Some(now_ms);
                self.fired = false;
                None
            }
            Some(start_ms) => {
                if !self.fired && now_ms.saturating_sub(start_ms) >= self.threshold_ms {
                    self.fired = true;
                    Some(self.action)
                } else {
                    None
                }
            }
        }
    }
}

impl Default for HoldActionTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns the ASCII virtual-key code bound to Echo activation for the given [`KeyboardLayout`].
///
/// On AZERTY keyboards, `'A'` activates the Echo skill while `'Q'` is left-strafe and is never polled.
/// On QWERTY keyboards, `'Q'` activates the Echo skill.
#[must_use]
pub const fn echo_vkey_for_layout(layout: KeyboardLayout) -> i32 {
    match layout {
        KeyboardLayout::Azerty => b'A' as i32,
        KeyboardLayout::Qwerty => b'Q' as i32,
    }
}

/// Win32 XInput (`xinput1_4.dll`) D-Pad Up button bitmask (`XINPUT_GAMEPAD_DPAD_UP`) -> Swap(1).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_DPAD_UP: u16 = 0x0001;
/// Win32 XInput (`xinput1_4.dll`) D-Pad Down button bitmask (`XINPUT_GAMEPAD_DPAD_DOWN`) -> Swap(3).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_DPAD_DOWN: u16 = 0x0002;
/// Win32 XInput (`xinput1_4.dll`) D-Pad Right button bitmask (`XINPUT_GAMEPAD_DPAD_RIGHT`) -> Swap(2).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_DPAD_RIGHT: u16 = 0x0008;
/// Win32 XInput (`xinput1_4.dll`) Right Shoulder (RB / R1) bitmask (`XINPUT_GAMEPAD_RIGHT_SHOULDER`) -> Dodge.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_RIGHT_SHOULDER: u16 = 0x0200;
/// Win32 XInput (`xinput1_4.dll`) A / Cross button bitmask (`XINPUT_GAMEPAD_A`) -> Jump.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_A: u16 = 0x1000;
/// Win32 XInput (`xinput1_4.dll`) B / Circle button bitmask (`XINPUT_GAMEPAD_B`) -> Dodge.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_B: u16 = 0x2000;
/// Win32 XInput (`xinput1_4.dll`) X / Square button bitmask (`XINPUT_GAMEPAD_X`) -> BasicAttack.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_X: u16 = 0x4000;
/// Win32 XInput (`xinput1_4.dll`) Y / Triangle button bitmask (`XINPUT_GAMEPAD_Y`) -> Skill.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_Y: u16 = 0x8000;
/// Analog trigger activation threshold (`0..=255`) for XInput Left Trigger (Echo) and Right Trigger (Liberation).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) const XINPUT_TRIGGER_THRESHOLD: u8 = 120;

/// Lightweight cross-platform snapshot of read-only XInput digital buttons and analog triggers.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) struct XInputEdgeState {
    /// Raw `XINPUT_GAMEPAD.wButtons` bitmask.
    pub buttons: u16,
    /// Raw `XINPUT_GAMEPAD.bLeftTrigger` value (`0..=255`).
    pub left_trigger: u8,
    /// Raw `XINPUT_GAMEPAD.bRightTrigger` value (`0..=255`).
    pub right_trigger: u8,
}

/// Detects rising-edge WuWa combat actions between `prev` and `curr` XInput snapshots and
/// appends them to `out`, then updates `*prev = curr`.
///
/// Only `0 -> 1` digital button transitions and `< XINPUT_TRIGGER_THRESHOLD -> >= XINPUT_TRIGGER_THRESHOLD`
/// analog trigger crossings emit events. Pressing both RB (`XINPUT_RIGHT_SHOULDER`) and B (`XINPUT_B`)
/// on the same polling tick emits a single [`CombatAction::Dodge`].
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn poll_xinput_edges(
    prev: &mut XInputEdgeState,
    curr: XInputEdgeState,
    timestamp_ms: u64,
    out: &mut Vec<InputEvent>,
) {
    let rising_buttons = curr.buttons & !prev.buttons;

    const BUTTON_MAPPINGS: [(u16, CombatAction); 6] = [
        (XINPUT_DPAD_UP, CombatAction::Swap(1)),
        (XINPUT_DPAD_RIGHT, CombatAction::Swap(2)),
        (XINPUT_DPAD_DOWN, CombatAction::Swap(3)),
        (XINPUT_X, CombatAction::BasicAttack),
        (XINPUT_Y, CombatAction::Skill),
        (XINPUT_A, CombatAction::Jump),
    ];

    for (mask, action) in BUTTON_MAPPINGS {
        if (rising_buttons & mask) != 0 {
            out.push(InputEvent {
                timestamp_ms,
                action,
            });
        }
    }

    const DODGE_MASK: u16 = XINPUT_RIGHT_SHOULDER | XINPUT_B;
    if (rising_buttons & DODGE_MASK) != 0 {
        out.push(InputEvent {
            timestamp_ms,
            action: CombatAction::Dodge,
        });
    }

    if prev.left_trigger < XINPUT_TRIGGER_THRESHOLD && curr.left_trigger >= XINPUT_TRIGGER_THRESHOLD
    {
        out.push(InputEvent {
            timestamp_ms,
            action: CombatAction::Echo,
        });
    }

    if prev.right_trigger < XINPUT_TRIGGER_THRESHOLD
        && curr.right_trigger >= XINPUT_TRIGGER_THRESHOLD
    {
        out.push(InputEvent {
            timestamp_ms,
            action: CombatAction::Liberation,
        });
    }

    *prev = curr;
}

/// Descriptor for an available screen capture target (visible window or display monitor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureTargetInfo {
    /// Stable target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub id: String,
    /// Target kind (`"auto"`, `"window"`, or `"monitor"`).
    pub kind: String,
    /// Human-readable display label (window title or monitor name).
    pub title: String,
    /// Width of the capture surface in pixels.
    pub width: u32,
    /// Height of the capture surface in pixels.
    pub height: u32,
    /// Whether this target represents the primary display monitor.
    pub is_primary: bool,
}

/// Parsed capture target selector resolved from a persisted target ID string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum ParsedCaptureTarget {
    Auto,
    Window(u32),
    Monitor(u32),
}

/// Parses an optional capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn parse_capture_target_id(
    target_id: Option<&str>,
) -> Result<ParsedCaptureTarget, CaptureError> {
    let Some(raw) = target_id.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ParsedCaptureTarget::Auto);
    };

    if raw.eq_ignore_ascii_case("auto") {
        return Ok(ParsedCaptureTarget::Auto);
    }

    if let Some(id_str) = raw.strip_prefix("window:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            CaptureError::Unavailable(format!("invalid window capture target id '{raw}'"))
        })?;
        return Ok(ParsedCaptureTarget::Window(id));
    }

    if let Some(id_str) = raw.strip_prefix("monitor:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            CaptureError::Unavailable(format!("invalid monitor capture target id '{raw}'"))
        })?;
        return Ok(ParsedCaptureTarget::Monitor(id));
    }

    Err(CaptureError::Unavailable(format!(
        "unsupported capture target '{raw}' (expected 'auto', 'window:<id>', or 'monitor:<id>')"
    )))
}

/// Returns `true` if a window title matches Wuthering Waves (case-insensitive).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[must_use]
pub(crate) fn is_wuwa_window_title(title: &str) -> bool {
    title.to_ascii_lowercase().contains("wuthering waves")
}

/// Computes a clamped monitor-relative capture region `(rel_x, rel_y, width, height)` for a
/// window located at `(win_x, win_y, win_w, win_h)` on a monitor at `(mon_x, mon_y, mon_w, mon_h)`.
///
/// Returns `None` when the window covers at least 95% of the monitor area (borderless fullscreen
/// or maximized, where full-monitor `Monitor::capture_image()` is faster and avoids clipping) or
/// when bounds are degenerate/disjoint. Otherwise returns `Some((rel_x, rel_y, cap_w, cap_h))`
/// guaranteed to lie strictly within `[0..mon_w, 0..mon_h]` with `cap_w > 0 && cap_h > 0`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[must_use]
pub(crate) fn compute_monitor_relative_region(
    mon_x: i32,
    mon_y: i32,
    mon_w: u32,
    mon_h: u32,
    win_x: i32,
    win_y: i32,
    win_w: u32,
    win_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    if mon_w == 0 || mon_h == 0 || win_w == 0 || win_h == 0 {
        return None;
    }

    let mon_left = i64::from(mon_x);
    let mon_top = i64::from(mon_y);
    let mon_right = mon_left + i64::from(mon_w);
    let mon_bottom = mon_top + i64::from(mon_h);

    let win_left = i64::from(win_x);
    let win_top = i64::from(win_y);
    let win_right = win_left + i64::from(win_w);
    let win_bottom = win_top + i64::from(win_h);

    let inter_left = mon_left.max(win_left);
    let inter_top = mon_top.max(win_top);
    let inter_right = mon_right.min(win_right);
    let inter_bottom = mon_bottom.min(win_bottom);

    if inter_right <= inter_left || inter_bottom <= inter_top {
        return None;
    }

    let cap_w = u32::try_from(inter_right - inter_left).ok()?;
    let cap_h = u32::try_from(inter_bottom - inter_top).ok()?;
    let rel_x = u32::try_from(inter_left - mon_left).ok()?;
    let rel_y = u32::try_from(inter_top - mon_top).ok()?;

    if cap_w == 0 || cap_h == 0 {
        return None;
    }

    let inter_area = u128::from(cap_w) * u128::from(cap_h);
    let mon_area = u128::from(mon_w) * u128::from(mon_h);
    if inter_area.saturating_mul(100) >= mon_area.saturating_mul(95) {
        return None;
    }

    Some((rel_x, rel_y, cap_w, cap_h))
}

/// Runtime summary of 0-Touch OS capture capabilities on the current platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformCapabilities {
    /// Current operating system identifier (e.g. `"windows"`, `"linux"`, `"macos"`).
    pub os: String,
    /// Whether passive OS screen capture is available on this platform.
    pub screen_capture_available: bool,
    /// Whether passive read-only combat input polling is available on this platform.
    pub input_polling_available: bool,
    /// Whether native zero-DLL OS OCR is available on this platform.
    pub native_ocr_available: bool,
    /// Whether the current process is running with elevated Administrator privileges
    /// (`None` on non-Windows platforms or if the OS token query fails).
    #[serde(default)]
    pub is_elevated_admin: Option<bool>,
    /// Human-readable capability and roadmap notes.
    pub notes: String,
}

/// Enumerates available passive screen capture targets (monitors and eligible visible windows).
#[must_use]
pub fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    #[cfg(target_os = "windows")]
    {
        windows::list_capture_targets()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::list_capture_targets()
    }
}

/// Constructs a passive [`FrameSource`] bound to the requested capture target
/// (`None` / `"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
pub fn default_frame_source_for_target(
    target_id: Option<&str>,
) -> Result<Box<dyn FrameSource>, CaptureError> {
    #[cfg(target_os = "windows")]
    {
        windows::default_frame_source_for_target(target_id)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::default_frame_source_for_target(target_id)
    }
}

/// Constructs the default passive [`FrameSource`] for the current operating system.
pub fn default_frame_source() -> Result<Box<dyn FrameSource>, CaptureError> {
    default_frame_source_for_target(None)
}

/// Constructs a read-only [`InputSource`] for the current operating system using the
/// requested physical [`KeyboardLayout`] (`Azerty` or `Qwerty`).
pub fn default_input_source_for_layout(
    layout: KeyboardLayout,
) -> Result<Box<dyn InputSource>, CaptureError> {
    #[cfg(target_os = "windows")]
    {
        windows::default_input_source_for_layout(layout)
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::default_input_source_for_layout(layout)
    }
}

/// Constructs the default read-only [`InputSource`] for the current operating system
/// (defaults to [`KeyboardLayout::Qwerty`] for backwards compatibility).
pub fn default_input_source() -> Result<Box<dyn InputSource>, CaptureError> {
    default_input_source_for_layout(KeyboardLayout::Qwerty)
}

/// Constructs the default native [`OcrEngine`] for the current operating system.
pub fn default_ocr_engine() -> Result<Box<dyn OcrEngine>, CaptureError> {
    #[cfg(target_os = "windows")]
    {
        windows::default_ocr_engine()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::default_ocr_engine()
    }
}

/// Reports which live 0-Touch capture backends are supported on the current platform.
#[must_use]
pub fn platform_capture_capabilities() -> PlatformCapabilities {
    #[cfg(target_os = "windows")]
    {
        windows::platform_capture_capabilities()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::platform_capture_capabilities()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_monotonic_epoch_is_consistent_across_calls_and_threads() {
        let e1 = shared_monotonic_epoch();
        let e2 = shared_monotonic_epoch();
        assert_eq!(e1, e2);

        let thread_epoch = std::thread::spawn(shared_monotonic_epoch)
            .join()
            .expect("join thread");
        assert_eq!(e1, thread_epoch);
    }

    #[test]
    fn platform_capabilities_serde_roundtrip() {
        let caps = platform_capture_capabilities();
        assert_eq!(caps.os, std::env::consts::OS);
        let json = serde_json::to_string(&caps).expect("serialize PlatformCapabilities");
        let decoded: PlatformCapabilities =
            serde_json::from_str(&json).expect("deserialize PlatformCapabilities");
        assert_eq!(decoded, caps);

        let legacy_json = r#"{
            "os": "windows",
            "screen_capture_available": true,
            "input_polling_available": true,
            "native_ocr_available": true,
            "notes": "legacy"
        }"#;
        let legacy: PlatformCapabilities =
            serde_json::from_str(legacy_json).expect("legacy capabilities should deserialize");
        assert_eq!(legacy.is_elevated_admin, None);
    }

    #[test]
    fn echo_vkey_maps_azerty_to_a_and_qwerty_to_q() {
        assert_eq!(echo_vkey_for_layout(KeyboardLayout::Azerty), b'A' as i32);
        assert_ne!(echo_vkey_for_layout(KeyboardLayout::Azerty), b'Q' as i32);
        assert_eq!(echo_vkey_for_layout(KeyboardLayout::Qwerty), b'Q' as i32);
    }

    #[test]
    fn hold_action_tracker_distinguishes_short_tap_from_heavy_attack_hold_and_rearms_on_release() {
        let mut tracker = HoldActionTracker::new();
        assert_eq!(tracker, HoldActionTracker::default());

        // Short tap (< 320ms): rising edge at 1_000, still held at 1_319, released at 1_320 -> no HeavyAttack.
        assert_eq!(tracker.update(true, 1_000), None);
        assert_eq!(tracker.update(true, 1_200), None);
        assert_eq!(tracker.update(true, 1_319), None);
        assert_eq!(tracker.update(false, 1_320), None);

        // Long press (>= 320ms): rising edge at 2_000, held through 2_320 -> emits HeavyAttack once.
        assert_eq!(tracker.update(true, 2_000), None);
        assert_eq!(tracker.update(true, 2_300), None);
        assert_eq!(
            tracker.update(true, 2_000 + HEAVY_ATTACK_HOLD_MS),
            Some(CombatAction::HeavyAttack)
        );
        // Continuing to hold must NOT emit duplicates.
        assert_eq!(tracker.update(true, 2_600), None);
        assert_eq!(tracker.update(true, 3_000), None);

        // Release and re-hold -> fires HeavyAttack cleanly a second time.
        assert_eq!(tracker.update(false, 3_100), None);
        assert_eq!(tracker.update(true, 3_200), None);
        assert_eq!(tracker.update(true, 3_519), None);
        assert_eq!(tracker.update(true, 3_520), Some(CombatAction::HeavyAttack));
        assert_eq!(tracker.update(true, 3_900), None);

        // Seeded already-held button at startup does not fire until released and pressed again.
        let mut seeded = HoldActionTracker::new();
        seeded.seed_held(true);
        assert_eq!(seeded.update(true, 500), None);
        assert_eq!(seeded.update(false, 600), None);
        assert_eq!(seeded.update(true, 700), None);
        assert_eq!(
            seeded.update(true, 700 + HEAVY_ATTACK_HOLD_MS),
            Some(CombatAction::HeavyAttack)
        );
    }

    #[test]
    fn xinput_rising_edges_map_all_wuwa_combat_actions() {
        let cases: &[(XInputEdgeState, CombatAction)] = &[
            (
                XInputEdgeState {
                    buttons: XINPUT_X,
                    ..XInputEdgeState::default()
                },
                CombatAction::BasicAttack,
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_Y,
                    ..XInputEdgeState::default()
                },
                CombatAction::Skill,
            ),
            (
                XInputEdgeState {
                    right_trigger: XINPUT_TRIGGER_THRESHOLD,
                    ..XInputEdgeState::default()
                },
                CombatAction::Liberation,
            ),
            (
                XInputEdgeState {
                    left_trigger: XINPUT_TRIGGER_THRESHOLD,
                    ..XInputEdgeState::default()
                },
                CombatAction::Echo,
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_RIGHT_SHOULDER,
                    ..XInputEdgeState::default()
                },
                CombatAction::Dodge,
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_B,
                    ..XInputEdgeState::default()
                },
                CombatAction::Dodge,
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_A,
                    ..XInputEdgeState::default()
                },
                CombatAction::Jump,
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_DPAD_UP,
                    ..XInputEdgeState::default()
                },
                CombatAction::Swap(1),
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_DPAD_RIGHT,
                    ..XInputEdgeState::default()
                },
                CombatAction::Swap(2),
            ),
            (
                XInputEdgeState {
                    buttons: XINPUT_DPAD_DOWN,
                    ..XInputEdgeState::default()
                },
                CombatAction::Swap(3),
            ),
        ];

        for (idx, &(curr, expected_action)) in cases.iter().enumerate() {
            let mut prev = XInputEdgeState::default();
            let mut out = Vec::new();
            let ts = 100 + idx as u64;
            poll_xinput_edges(&mut prev, curr, ts, &mut out);
            assert_eq!(
                out,
                vec![InputEvent {
                    timestamp_ms: ts,
                    action: expected_action,
                }]
            );
            assert_eq!(prev, curr);
        }

        // Pressing both RB and B on the same tick emits a single deduplicated Dodge.
        let mut prev = XInputEdgeState::default();
        let mut out = Vec::new();
        let dual_dodge = XInputEdgeState {
            buttons: XINPUT_RIGHT_SHOULDER | XINPUT_B,
            ..XInputEdgeState::default()
        };
        poll_xinput_edges(&mut prev, dual_dodge, 500, &mut out);
        assert_eq!(
            out,
            vec![InputEvent {
                timestamp_ms: 500,
                action: CombatAction::Dodge,
            }]
        );

        // Triggers strictly below threshold and unmapped buttons emit nothing.
        let mut prev_idle = XInputEdgeState::default();
        let mut out_idle = Vec::new();
        let below_threshold = XInputEdgeState {
            buttons: 0x0004 | 0x0010 | 0x0020 | 0x0100, // D-Pad Left, Start, Back, LB
            left_trigger: XINPUT_TRIGGER_THRESHOLD - 1,
            right_trigger: XINPUT_TRIGGER_THRESHOLD - 1,
        };
        poll_xinput_edges(&mut prev_idle, below_threshold, 600, &mut out_idle);
        assert!(out_idle.is_empty());
        assert_eq!(prev_idle, below_threshold);
    }

    #[test]
    fn xinput_held_inputs_emit_zero_duplicates_and_repress_emits_cleanly() {
        let mut prev = XInputEdgeState::default();
        let mut out = Vec::new();

        // Tick 1: rising edges on X (BasicAttack), LT (Echo), and RT (Liberation).
        let pressed = XInputEdgeState {
            buttons: XINPUT_X | XINPUT_Y,
            left_trigger: XINPUT_TRIGGER_THRESHOLD,
            right_trigger: 180,
        };
        poll_xinput_edges(&mut prev, pressed, 1_000, &mut out);
        assert_eq!(
            out,
            vec![
                InputEvent {
                    timestamp_ms: 1_000,
                    action: CombatAction::BasicAttack,
                },
                InputEvent {
                    timestamp_ms: 1_000,
                    action: CombatAction::Skill,
                },
                InputEvent {
                    timestamp_ms: 1_000,
                    action: CombatAction::Echo,
                },
                InputEvent {
                    timestamp_ms: 1_000,
                    action: CombatAction::Liberation,
                },
            ]
        );

        // Tick 2 & 3: held buttons and fluctuating triggers still >= threshold emit ZERO duplicates.
        out.clear();
        poll_xinput_edges(
            &mut prev,
            XInputEdgeState {
                buttons: XINPUT_X | XINPUT_Y,
                left_trigger: 255,
                right_trigger: 255,
            },
            1_100,
            &mut out,
        );
        poll_xinput_edges(
            &mut prev,
            XInputEdgeState {
                buttons: XINPUT_X | XINPUT_Y,
                left_trigger: XINPUT_TRIGGER_THRESHOLD,
                right_trigger: XINPUT_TRIGGER_THRESHOLD,
            },
            1_200,
            &mut out,
        );
        assert!(out.is_empty());

        // Tick 4: release buttons and drop triggers below threshold -> zero events.
        poll_xinput_edges(
            &mut prev,
            XInputEdgeState {
                buttons: 0,
                left_trigger: XINPUT_TRIGGER_THRESHOLD - 1,
                right_trigger: 0,
            },
            1_300,
            &mut out,
        );
        assert!(out.is_empty());

        // Tick 5: re-press X and LT -> clean rising edges at the new timestamp.
        poll_xinput_edges(
            &mut prev,
            XInputEdgeState {
                buttons: XINPUT_X,
                left_trigger: 200,
                right_trigger: 0,
            },
            1_400,
            &mut out,
        );
        assert_eq!(
            out,
            vec![
                InputEvent {
                    timestamp_ms: 1_400,
                    action: CombatAction::BasicAttack,
                },
                InputEvent {
                    timestamp_ms: 1_400,
                    action: CombatAction::Echo,
                },
            ]
        );
    }

    #[test]
    fn group_ocr_words_into_rows_reconstructs_column_scrambled_stats() {
        let scrambled = vec![
            (20.0_f32, 100.0_f32, 20.0_f32, "Crit.".to_string()),
            (68.0_f32, 101.0_f32, 20.0_f32, "DMG".to_string()),
            (20.0_f32, 130.0_f32, 20.0_f32, "ATK".to_string()),
            (260.0_f32, 102.0_f32, 20.0_f32, "44.0%".to_string()),
            (260.0_f32, 131.0_f32, 20.0_f32, "150".to_string()),
        ];

        let reconstructed = group_ocr_words_into_rows(&scrambled);
        assert_eq!(reconstructed, "Crit. DMG 44.0%\nATK 150");
        assert_eq!(group_ocr_words_into_rows(&[]), "");
    }

    #[test]
    fn upscale_rgba_2x_bilinear_interpolates_and_respects_dimension_cap() {
        // 2x2 image: top-left black (0), top-right white (255), bottom-left red, bottom-right blue
        let rgba: Vec<u8> = vec![
            0, 0, 0, 255, // (0, 0)
            255, 255, 255, 255, // (1, 0)
            200, 0, 0, 255, // (0, 1)
            0, 0, 200, 255, // (1, 1)
        ];

        let (out_w, out_h, out) = upscale_rgba_2x(2, 2, &rgba).expect("2x2 image should upscale");
        assert_eq!((out_w, out_h), (4, 4));
        assert_eq!(out.len(), 4 * 4 * 4);

        // Corners match source pixels identically
        assert_eq!(&out[0..4], &[0, 0, 0, 255]);
        assert_eq!(&out[3 * 4..4 * 4], &[255, 255, 255, 255]);
        assert_eq!(&out[(3 * 4) * 4..(3 * 4 + 1) * 4], &[200, 0, 0, 255]);
        assert_eq!(&out[(3 * 4 + 3) * 4..(3 * 4 + 4) * 4], &[0, 0, 200, 255]);

        // Top row interior pixels smoothly interpolate between 0 and 255 (25% -> 64, 75% -> 191)
        assert_eq!(&out[4..8], &[64, 64, 64, 255]);
        assert_eq!(&out[8..12], &[191, 191, 191, 255]);

        // 1x1 uniform pixel stays identical across 2x2 output
        let (w1, h1, out1) = upscale_rgba_2x(1, 1, &[12, 34, 56, 255]).expect("1x1 upscale");
        assert_eq!((w1, h1), (2, 2));
        for px in out1.as_chunks::<4>().0 {
            assert_eq!(px, &[12, 34, 56, 255]);
        }

        // Oversized frames (> 2048) and mismatched buffer sizes cleanly return None
        assert!(upscale_rgba_2x(2049, 100, &[]).is_none());
        assert!(upscale_rgba_2x(0, 10, &[]).is_none());
        assert!(upscale_rgba_2x(2, 2, &[0u8; 4]).is_none());
    }

    #[test]
    fn capture_target_info_and_parser_handle_auto_window_monitor_and_invalid_ids() {
        let info = CaptureTargetInfo {
            id: "window:12345".to_string(),
            kind: "window".to_string(),
            title: "Wuthering Waves".to_string(),
            width: 2560,
            height: 1440,
            is_primary: false,
        };
        let json = serde_json::to_string(&info).expect("serialize CaptureTargetInfo");
        let decoded: CaptureTargetInfo =
            serde_json::from_str(&json).expect("deserialize CaptureTargetInfo");
        assert_eq!(decoded, info);

        assert_eq!(
            parse_capture_target_id(None).expect("None -> Auto"),
            ParsedCaptureTarget::Auto
        );
        assert_eq!(
            parse_capture_target_id(Some("")).expect("empty -> Auto"),
            ParsedCaptureTarget::Auto
        );
        assert_eq!(
            parse_capture_target_id(Some("auto")).expect("auto -> Auto"),
            ParsedCaptureTarget::Auto
        );
        assert_eq!(
            parse_capture_target_id(Some("AUTO")).expect("AUTO -> Auto"),
            ParsedCaptureTarget::Auto
        );
        assert_eq!(
            parse_capture_target_id(Some("window:42")).expect("window:42"),
            ParsedCaptureTarget::Window(42)
        );
        assert_eq!(
            parse_capture_target_id(Some("monitor:7")).expect("monitor:7"),
            ParsedCaptureTarget::Monitor(7)
        );
        assert!(matches!(
            parse_capture_target_id(Some("window:not_a_number")),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            parse_capture_target_id(Some("display:1")),
            Err(CaptureError::Unavailable(_))
        ));

        assert!(is_wuwa_window_title("Wuthering Waves  "));
        assert!(is_wuwa_window_title("WUTHERING WAVES - DirectX 12"));
        assert!(!is_wuwa_window_title("Discord"));
    }

    #[test]
    fn compute_monitor_relative_region_handles_fullscreen_windowed_multimonitor_and_clamping() {
        // Exact borderless fullscreen -> None (capture full monitor)
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, 0, 0, 1920, 1080),
            None
        );

        // Maximized window with DWM invisible shadow borders (-8, -8, 1936, 1096) -> None
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, -8, -8, 1936, 1096),
            None
        );

        // >= 95% coverage (1900x1060 on 1920x1080 = ~97.1%) -> None
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, 10, 10, 1900, 1060),
            None
        );

        // Standard windowed game on primary monitor -> exact relative region
        assert_eq!(
            compute_monitor_relative_region(0, 0, 2560, 1440, 320, 180, 1920, 1080),
            Some((320, 180, 1920, 1080))
        );

        // Windowed game on left-side secondary monitor with negative virtual coordinates
        assert_eq!(
            compute_monitor_relative_region(-1920, 0, 1920, 1080, -1800, 120, 1280, 720),
            Some((120, 120, 1280, 720))
        );

        // Window extending past monitor edge is clamped strictly within [0..mon_w, 0..mon_h]
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, 1500, 800, 800, 600),
            Some((1500, 800, 420, 280))
        );

        // Disjoint window or zero dimensions -> None
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, 2000, 0, 1280, 720),
            None
        );
        assert_eq!(
            compute_monitor_relative_region(0, 0, 0, 1080, 0, 0, 1280, 720),
            None
        );
        assert_eq!(
            compute_monitor_relative_region(0, 0, 1920, 1080, 100, 100, 0, 720),
            None
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn non_windows_factories_return_unavailable_cleanly() {
        let caps = platform_capture_capabilities();
        assert!(!caps.screen_capture_available);
        assert!(!caps.input_polling_available);
        assert!(!caps.native_ocr_available);
        assert_eq!(caps.is_elevated_admin, None);
        assert!(caps.notes.contains("Phase 5"));
        assert!(list_capture_targets().is_empty());

        assert!(matches!(
            default_frame_source(),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_frame_source_for_target(Some("window:1")),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_input_source(),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_input_source_for_layout(KeyboardLayout::Azerty),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_ocr_engine(),
            Err(CaptureError::Unavailable(_))
        ));
    }
}
