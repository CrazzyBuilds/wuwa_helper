//! Fallback platform adapters for non-Windows hosts (ADR-0003).
//!
//! Live 0-Touch OS capture, input polling, and native OCR target Windows first in v1;
//! Linux (Wayland/PipeWire + native OCR) support is planned for Phase 5. Deterministic
//! replay and synthetic fixtures in [`crate::replay`] remain fully functional on all OSes.

use crate::platform::{CaptureTargetInfo, PlatformCapabilities};
use crate::ports::{CaptureError, FrameSource, InputSource, KeyboardLayout, OcrEngine};

const UNSUPPORTED_MSG: &str = "live 0-Touch OS capture targets Windows in v1; Linux support is planned in Phase 5 (ADR-0003). Use replay/synthetic sources on non-Windows hosts.";

/// Returns an empty list of capture targets on non-Windows platforms.
#[must_use]
pub fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    Vec::new()
}

/// Returns [`CaptureError::Unavailable`] on non-Windows platforms.
pub fn default_frame_source_for_target(
    _target_id: Option<&str>,
) -> Result<Box<dyn FrameSource>, CaptureError> {
    Err(CaptureError::Unavailable(format!(
        "screen capture unavailable on {}: {UNSUPPORTED_MSG}",
        std::env::consts::OS
    )))
}

/// Returns [`CaptureError::Unavailable`] on non-Windows platforms.
pub fn default_frame_source() -> Result<Box<dyn FrameSource>, CaptureError> {
    default_frame_source_for_target(None)
}

/// Returns [`CaptureError::Unavailable`] on non-Windows platforms.
pub fn default_input_source_for_layout(
    _layout: KeyboardLayout,
) -> Result<Box<dyn InputSource>, CaptureError> {
    Err(CaptureError::Unavailable(format!(
        "input polling unavailable on {}: {UNSUPPORTED_MSG}",
        std::env::consts::OS
    )))
}

/// Returns [`CaptureError::Unavailable`] on non-Windows platforms.
pub fn default_input_source() -> Result<Box<dyn InputSource>, CaptureError> {
    default_input_source_for_layout(KeyboardLayout::Qwerty)
}

/// Returns [`CaptureError::Unavailable`] on non-Windows platforms.
pub fn default_ocr_engine() -> Result<Box<dyn OcrEngine>, CaptureError> {
    Err(CaptureError::Unavailable(format!(
        "native OCR unavailable on {}: {UNSUPPORTED_MSG}",
        std::env::consts::OS
    )))
}

/// Reports non-Windows capabilities cleanly without failing.
#[must_use]
pub fn platform_capture_capabilities() -> PlatformCapabilities {
    PlatformCapabilities {
        os: std::env::consts::OS.to_string(),
        screen_capture_available: false,
        input_polling_available: false,
        native_ocr_available: false,
        is_elevated_admin: None,
        notes: "Windows v1 target; Linux Wayland/PipeWire capture & OCR planned in Phase 5 (ADR-0003). Replay and synthetic telemetry work on all platforms.".to_string(),
    }
}
