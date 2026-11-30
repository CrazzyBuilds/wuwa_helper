//! Typed Tauri IPC command handlers and pure testable implementations, organized by domain.

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use image::codecs::png::PngEncoder;
use image::imageops::{resize, FilterType};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use wuwa_capture::ports::Frame;

use crate::error::IpcError;

pub mod echoes;
pub mod optimizer;
pub mod roster;
pub mod settings;
pub mod telemetry;

pub use echoes::*;
pub use optimizer::*;
pub use roster::*;
pub use settings::*;
pub use telemetry::*;

pub(super) const DEFAULT_TARGET_ROTATION_SECS: f64 = 25.0;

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
