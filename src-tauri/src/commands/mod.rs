//! Typed Tauri IPC command handlers and pure testable implementations, organized by domain.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use image::codecs::png::PngEncoder;
use image::imageops::{resize, FilterType};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
#[cfg(target_os = "windows")]
use tauri::Manager as _;
use wuwa_capture::ports::Frame;

use crate::error::IpcError;
use crate::state::AppState;

pub mod assets;
pub mod echoes;
pub mod optimizer;
pub mod roster;
pub mod settings;
pub mod telemetry;

pub use assets::*;
pub use echoes::*;
pub use optimizer::*;
pub use roster::*;
pub use settings::*;
pub use telemetry::*;

pub(super) const DEFAULT_TARGET_ROTATION_SECS: f64 = 25.0;
pub(super) const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMAGE_BASE64_CHARS: usize = (MAX_IMAGE_BYTES / 3 + 2) * 4;

pub(super) fn decode_base64_image_bytes(image_base64: &str) -> Result<Vec<u8>, IpcError> {
    let trimmed = image_base64.trim();
    let raw_payload = if let Some(comma_idx) = trimmed.find(',') {
        if trimmed[..comma_idx].starts_with("data:") {
            &trimmed[comma_idx + 1..]
        } else {
            trimmed
        }
    } else {
        trimmed
    };

    let cleaned: String = raw_payload
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err(IpcError::new(
            "INVALID_BASE64",
            "image_base64 payload must not be empty",
        ));
    }
    if cleaned.len() > MAX_IMAGE_BASE64_CHARS {
        return Err(IpcError::new(
            "IMAGE_TOO_LARGE",
            format!(
                "image payload exceeds maximum allowed size of {} MiB",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ),
        ));
    }

    let bytes = BASE64_STANDARD.decode(&cleaned).map_err(|err| {
        IpcError::new(
            "INVALID_BASE64",
            format!("failed to decode base64 image payload: {err}"),
        )
    })?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::new(
            "IMAGE_TOO_LARGE",
            format!(
                "decoded image exceeds maximum allowed size of {} MiB",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ),
        ));
    }
    Ok(bytes)
}

#[cfg(target_os = "windows")]
const DWM_CAPTURE_EXCLUSION_SETTLE: std::time::Duration = std::time::Duration::from_millis(35);

/// RAII guard that temporarily hides the `"dashboard"` window from OS screen capture
/// (`WDA_EXCLUDEFROMCAPTURE` on Windows) while a capture or Watch & Scan session is active,
/// preventing WuWa Helper's own UI text from bleeding into `xcap` OCR reads.
///
/// Reference-counted via [`AppState::dashboard_capture_exclusion_count`] so concurrent or nested
/// Watch & Scan workers and one-shot diagnostics only restore `set_content_protected(false)` once
/// the last active guard drops.
pub(crate) struct DashboardCaptureExclusionGuard {
    #[cfg(target_os = "windows")]
    app: Option<tauri::AppHandle>,
    counter: Arc<AtomicUsize>,
}

impl DashboardCaptureExclusionGuard {
    /// Acquires capture exclusion for the `"dashboard"` window and waits briefly on Windows for
    /// DWM composition when transitioning from `0 -> 1`.
    #[must_use]
    pub(crate) fn acquire(app: &tauri::AppHandle, state: &AppState) -> Self {
        let counter = state.dashboard_capture_exclusion_count();
        let prev = counter.fetch_add(1, Ordering::SeqCst);
        #[cfg(target_os = "windows")]
        {
            if prev == 0 {
                if let Some(dashboard) = app.get_webview_window("dashboard") {
                    let _ = dashboard.set_content_protected(true);
                    std::thread::sleep(DWM_CAPTURE_EXCLUSION_SETTLE);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (app, prev);
        }

        Self {
            #[cfg(target_os = "windows")]
            app: Some(app.clone()),
            counter,
        }
    }

    #[cfg(test)]
    pub(crate) fn acquire_counter_only(state: &AppState) -> Self {
        let counter = state.dashboard_capture_exclusion_count();
        counter.fetch_add(1, Ordering::SeqCst);
        Self {
            #[cfg(target_os = "windows")]
            app: None,
            counter,
        }
    }
}

impl Drop for DashboardCaptureExclusionGuard {
    fn drop(&mut self) {
        let prev = self.counter.fetch_sub(1, Ordering::SeqCst);
        #[cfg(target_os = "windows")]
        {
            if prev == 1 && self.counter.load(Ordering::SeqCst) == 0 {
                if let Some(ref app) = self.app {
                    if let Some(dashboard) = app.get_webview_window("dashboard") {
                        let _ = dashboard.set_content_protected(false);
                    }
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = prev;
        }
    }
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_top_n() -> usize {
    5
}

pub(super) fn validate_sequence_node(label: &str, seq: u8) -> Result<(), IpcError> {
    if seq > 6 {
        return Err(IpcError::invalid_input(format!(
            "{label} must be in 0..=6 (got {seq})"
        )));
    }
    Ok(())
}

pub(super) fn compute_frame_mean_brightness(frame: &Frame) -> f64 {
    let pixel_count = u64::from(frame.width()) * u64::from(frame.height());
    if pixel_count == 0 {
        return 0.0;
    }

    let mut sum = 0.0f64;
    for px in frame.rgba().as_chunks::<4>().0 {
        sum += 0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2]);
    }
    (sum / pixel_count as f64).clamp(0.0, 255.0)
}

pub(super) fn encode_rgba_to_png_data_url(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<String, IpcError> {
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|err| {
            IpcError::new(
                "IMAGE_ENCODE_FAILED",
                format!("failed to encode diagnostic PNG ({width}x{height}): {err}"),
            )
        })?;
    Ok(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png_bytes)
    ))
}

pub(super) fn encode_rgba_preview_png_data_url(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_dim: u32,
) -> Result<String, IpcError> {
    if width <= max_dim && height <= max_dim {
        return encode_rgba_to_png_data_url(width, height, rgba);
    }

    let img = RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or_else(|| {
        IpcError::new(
            "IMAGE_ENCODE_FAILED",
            format!("invalid RGBA buffer size for preview ({width}x{height})"),
        )
    })?;
    let longest = f64::from(width.max(height));
    let scale = f64::from(max_dim) / longest;
    let target_w = ((f64::from(width) * scale).round() as u32).max(1);
    let target_h = ((f64::from(height) * scale).round() as u32).max(1);
    let resized = resize(&img, target_w, target_h, FilterType::Triangle);
    encode_rgba_to_png_data_url(target_w, target_h, resized.as_raw())
}

#[cfg(test)]
mod tests;
