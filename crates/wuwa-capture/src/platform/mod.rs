//! Platform-abstracted 0-Touch capture adapters (ADR-0001, ADR-0003).
//!
//! On Windows, live screen capture, passive key-state polling, and native WinRT OCR
//! are provided via [`windows`]. On other platforms (Linux/macOS), [`unsupported`]
//! returns clean [`CaptureError::Unavailable`] errors while deterministic replay
//! sources in [`crate::replay`] remain available everywhere.

use serde::{Deserialize, Serialize};

use crate::ports::{CaptureError, FrameSource, InputSource, OcrEngine};

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(not(target_os = "windows"))]
pub mod unsupported;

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
    /// Human-readable capability and roadmap notes.
    pub notes: String,
}

/// Constructs the default passive [`FrameSource`] for the current operating system.
pub fn default_frame_source() -> Result<Box<dyn FrameSource>, CaptureError> {
    #[cfg(target_os = "windows")]
    {
        windows::default_frame_source()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::default_frame_source()
    }
}

/// Constructs the default read-only [`InputSource`] for the current operating system.
pub fn default_input_source() -> Result<Box<dyn InputSource>, CaptureError> {
    #[cfg(target_os = "windows")]
    {
        windows::default_input_source()
    }
    #[cfg(not(target_os = "windows"))]
    {
        unsupported::default_input_source()
    }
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
    fn platform_capabilities_serde_roundtrip() {
        let caps = platform_capture_capabilities();
        assert_eq!(caps.os, std::env::consts::OS);
        let json = serde_json::to_string(&caps).expect("serialize PlatformCapabilities");
        let decoded: PlatformCapabilities =
            serde_json::from_str(&json).expect("deserialize PlatformCapabilities");
        assert_eq!(decoded, caps);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn non_windows_factories_return_unavailable_cleanly() {
        let caps = platform_capture_capabilities();
        assert!(!caps.screen_capture_available);
        assert!(!caps.input_polling_available);
        assert!(!caps.native_ocr_available);
        assert!(caps.notes.contains("Phase 5"));

        assert!(matches!(
            default_frame_source(),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_input_source(),
            Err(CaptureError::Unavailable(_))
        ));
        assert!(matches!(
            default_ocr_engine(),
            Err(CaptureError::Unavailable(_))
        ));
    }
}
