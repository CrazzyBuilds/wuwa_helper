//! Pure cross-platform normalized Region of Interest (ROI) computer vision analyzers.
//!
//! Every function in this module operates strictly on in-memory [`Frame`] RGBA8 pixel
//! buffers with zero OS dependencies, enabling deterministic golden tests on Linux and
//! Windows CI alike.

use serde::{Deserialize, Serialize};
use wuwa_domain::telemetry::{EndgameMode, FrameTelemetrySample};

use crate::ports::{CaptureError, Frame, OcrEngine};

/// Resolution-independent rectangle expressed in normalized `[0.0, 1.0]` frame coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalizedRect {
    /// Horizontal origin as a fraction of frame width (`0.0 <= x < 1.0`).
    pub x: f32,
    /// Vertical origin as a fraction of frame height (`0.0 <= y < 1.0`).
    pub y: f32,
    /// Width as a fraction of frame width (`w > 0.0`).
    pub w: f32,
    /// Height as a fraction of frame height (`h > 0.0`).
    pub h: f32,
}

impl NormalizedRect {
    /// Converts this normalized rectangle to clamped pixel bounds `(x, y, width, height)`
    /// for a frame of size `frame_width x frame_height`.
    ///
    /// Guarantees `width >= 1`, `height >= 1`, `x + width <= frame_width`, and
    /// `y + height <= frame_height`.
    pub fn to_pixel_bounds(
        &self,
        frame_width: u32,
        frame_height: u32,
    ) -> Result<(u32, u32, u32, u32), CaptureError> {
        let invalid = || CaptureError::InvalidFrame {
            width: frame_width,
            height: frame_height,
        };

        if frame_width == 0 || frame_height == 0 {
            return Err(invalid());
        }

        if !self.x.is_finite() || !self.y.is_finite() || !self.w.is_finite() || !self.h.is_finite()
        {
            return Err(invalid());
        }

        if self.x < 0.0 || self.x >= 1.0 || self.y < 0.0 || self.y >= 1.0 {
            return Err(invalid());
        }

        if self.w <= 0.0 || self.h <= 0.0 {
            return Err(invalid());
        }

        let fw = frame_width as f32;
        let fh = frame_height as f32;

        let x0 = ((self.x * fw).floor() as u32).min(frame_width - 1);
        let y0 = ((self.y * fh).floor() as u32).min(frame_height - 1);

        let x1_raw = (((self.x + self.w).min(1.0)) * fw).round() as u32;
        let y1_raw = (((self.y + self.h).min(1.0)) * fh).round() as u32;

        let x1 = x1_raw.clamp(x0 + 1, frame_width);
        let y1 = y1_raw.clamp(y0 + 1, frame_height);

        Ok((x0, y0, x1 - x0, y1 - y0))
    }
}

fn default_resonator_panel_16_9() -> NormalizedRect {
    NormalizedRect {
        x: 0.095,
        y: 0.115,
        w: 0.215,
        h: 0.490,
    }
}

/// Normalized HUD Region-of-Interest calibration profile for Wuthering Waves endgame modes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudCalibrationProfile {
    /// Human-readable profile name (e.g., `"Default 16:9 (1920x1080)"`).
    pub name: String,
    /// Top-center boss health bar.
    pub boss_hp_bar: NormalizedRect,
    /// Top-center stage countdown timer (`MM:SS:CC` or `MM:SS`).
    pub stage_timer: NormalizedRect,
    /// Right-side team slot 1 highlight indicator.
    pub slot_1_indicator: NormalizedRect,
    /// Right-side team slot 2 highlight indicator.
    pub slot_2_indicator: NormalizedRect,
    /// Right-side team slot 3 highlight indicator.
    pub slot_3_indicator: NormalizedRect,
    /// Bottom-left Concerto Energy circular gauge.
    pub concerto_gauge: NormalizedRect,
    /// Top-left Whimpering Wastes score / wave counter.
    pub whiwa_score: NormalizedRect,
    /// Right-side Echo details panel (used by Watch & Scan passive detection).
    pub echo_details_panel: NormalizedRect,
    /// Left-side Character Menu Overview / Weapon info card (used by passive Roster Watch & Scan).
    #[serde(default = "default_resonator_panel_16_9")]
    pub resonator_panel: NormalizedRect,
    /// Centered bright-white Leave / Exit Confirmation pause dialog box.
    pub pause_modal: NormalizedRect,
}

impl HudCalibrationProfile {
    /// Default calibration profile for standard 16:9 displays (e.g. 1920×1080, 2560×1440),
    /// calibrated against live ToA and Whimpering Wastes captures.
    #[must_use]
    pub fn default_16_9() -> Self {
        Self {
            name: "Default 16:9 (1920x1080)".to_string(),
            boss_hp_bar: NormalizedRect {
                x: 0.354,
                y: 0.049,
                w: 0.298,
                h: 0.015,
            },
            stage_timer: NormalizedRect {
                x: 0.448,
                y: 0.092,
                w: 0.104,
                h: 0.076,
            },
            slot_1_indicator: NormalizedRect {
                x: 0.90,
                y: 0.18,
                w: 0.075,
                h: 0.10,
            },
            slot_2_indicator: NormalizedRect {
                x: 0.90,
                y: 0.30,
                w: 0.075,
                h: 0.10,
            },
            slot_3_indicator: NormalizedRect {
                x: 0.90,
                y: 0.42,
                w: 0.075,
                h: 0.10,
            },
            concerto_gauge: NormalizedRect {
                x: 0.370,
                y: 0.894,
                w: 0.039,
                h: 0.069,
            },
            whiwa_score: NormalizedRect {
                x: 0.015,
                y: 0.278,
                w: 0.145,
                h: 0.036,
            },
            echo_details_panel: NormalizedRect {
                x: 0.680,
                y: 0.10,
                w: 0.310,
                h: 0.80,
            },
            resonator_panel: default_resonator_panel_16_9(),
            pause_modal: NormalizedRect {
                x: 0.24,
                y: 0.30,
                w: 0.52,
                h: 0.12,
            },
        }
    }

    /// Default calibration profile for 21:9 ultrawide displays (e.g. 2560×1080, 3440×1440).
    #[must_use]
    pub fn default_21_9() -> Self {
        Self {
            name: "Default 21:9 Ultrawide (3440x1440)".to_string(),
            boss_hp_bar: NormalizedRect {
                x: 0.390,
                y: 0.049,
                w: 0.220,
                h: 0.015,
            },
            stage_timer: NormalizedRect {
                x: 0.461,
                y: 0.092,
                w: 0.078,
                h: 0.076,
            },
            slot_1_indicator: NormalizedRect {
                x: 0.92,
                y: 0.28,
                w: 0.065,
                h: 0.065,
            },
            slot_2_indicator: NormalizedRect {
                x: 0.92,
                y: 0.365,
                w: 0.065,
                h: 0.065,
            },
            slot_3_indicator: NormalizedRect {
                x: 0.92,
                y: 0.45,
                w: 0.065,
                h: 0.065,
            },
            concerto_gauge: NormalizedRect {
                x: 0.401,
                y: 0.894,
                w: 0.030,
                h: 0.069,
            },
            whiwa_score: NormalizedRect {
                x: 0.012,
                y: 0.278,
                w: 0.115,
                h: 0.036,
            },
            echo_details_panel: NormalizedRect {
                x: 0.735,
                y: 0.10,
                w: 0.255,
                h: 0.80,
            },
            resonator_panel: NormalizedRect {
                x: 0.140,
                y: 0.115,
                w: 0.170,
                h: 0.490,
            },
            pause_modal: NormalizedRect {
                x: 0.31,
                y: 0.30,
                w: 0.38,
                h: 0.12,
            },
        }
    }
}

impl Default for HudCalibrationProfile {
    fn default() -> Self {
        Self::default_16_9()
    }
}

/// Crops an RGBA8 sub-rectangle from `frame`, returning `(crop_width, crop_height, rgba_bytes)`.
pub fn crop_roi_rgba(
    frame: &Frame,
    roi: NormalizedRect,
) -> Result<(u32, u32, Vec<u8>), CaptureError> {
    let (x0, y0, w, h) = roi.to_pixel_bounds(frame.width(), frame.height())?;
    let frame_w = usize::try_from(frame.width()).map_err(|_| CaptureError::InvalidFrame {
        width: frame.width(),
        height: frame.height(),
    })?;
    let crop_w = usize::try_from(w).map_err(|_| CaptureError::InvalidFrame {
        width: w,
        height: h,
    })?;
    let crop_h = usize::try_from(h).map_err(|_| CaptureError::InvalidFrame {
        width: w,
        height: h,
    })?;
    let x0_us = usize::try_from(x0).map_err(|_| CaptureError::InvalidFrame {
        width: frame.width(),
        height: frame.height(),
    })?;
    let y0_us = usize::try_from(y0).map_err(|_| CaptureError::InvalidFrame {
        width: frame.width(),
        height: frame.height(),
    })?;

    let src = frame.rgba();
    let row_bytes = crop_w * 4;
    let mut out = Vec::with_capacity(row_bytes * crop_h);

    for row in 0..crop_h {
        let src_start = ((y0_us + row) * frame_w + x0_us) * 4;
        let src_end = src_start + row_bytes;
        out.extend_from_slice(&src[src_start..src_end]);
    }

    Ok((w, h, out))
}

/// Converts an RGBA8 ROI buffer into a high-contrast black-on-white padded [`Frame`]
/// optimized for WinRT/native OCR of bright HUD digits.
///
/// Pixels with Rec.709 luminance `0.2126 * r + 0.7152 * g + 0.0722 * b >= luma_threshold`
/// become pure black `(0, 0, 0, 255)` on a pure white `(255, 255, 255, 255)` canvas with
/// `border` pixels of white padding on every side.
pub fn threshold_bright_text_to_bw_padded(
    width: u32,
    height: u32,
    rgba: &[u8],
    luma_threshold: u8,
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];
    let threshold = f64::from(luma_threshold);

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = f64::from(rgba[src_idx]);
            let g = f64::from(rgba[src_idx + 1]);
            let b = f64::from(rgba[src_idx + 2]);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if luma >= threshold {
                let dst_idx = (dst_row + x) * 4;
                out[dst_idx] = 0;
                out[dst_idx + 1] = 0;
                out[dst_idx + 2] = 0;
                out[dst_idx + 3] = 255;
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Converts a dark-panel RGBA8 UI crop (light text on a dark translucent background, such as
/// Wuthering Waves' Echo details panel) into a crisp dark-on-white grayscale padded [`Frame`].
///
/// Computes Rec.709 luminance (`0.0..=255.0`), stretches contrast linearly mapping dark panel
/// pixels (`luma <= 85`) to `0` and bright text (`luma >= 215`) to `255`, then inverts
/// (`255 - stretched`) so light text becomes dark ink on a clean white canvas padded with
/// `border` pixels of pure white on every side.
pub fn preprocess_dark_panel_for_ocr(
    width: u32,
    height: u32,
    rgba: &[u8],
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];

    const DARK_CLIP: f64 = 85.0;
    const BRIGHT_CLIP: f64 = 215.0;
    const RANGE: f64 = BRIGHT_CLIP - DARK_CLIP;

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = f64::from(rgba[src_idx]);
            let g = f64::from(rgba[src_idx + 1]);
            let b = f64::from(rgba[src_idx + 2]);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let stretched = if luma <= DARK_CLIP {
                0.0
            } else if luma >= BRIGHT_CLIP {
                255.0
            } else {
                ((luma - DARK_CLIP) / RANGE) * 255.0
            };
            let inv = (255.0 - stretched).round().clamp(0.0, 255.0) as u8;
            let dst_idx = (dst_row + x) * 4;
            out[dst_idx] = inv;
            out[dst_idx + 1] = inv;
            out[dst_idx + 2] = inv;
            out[dst_idx + 3] = 255;
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Converts a HUD countdown timer RGBA8 crop into a color-filtered black-on-white padded [`Frame`].
///
/// Marks a pixel as black ink ONLY when its Rec.709 luminance is `>= luma_threshold` AND either:
/// - its RGB channel spread `max(r, g, b) - min(r, g, b) <= max_chroma` (pure white ToA digits), OR
/// - it matches bright Whimpering Wastes cyan-white digits (`g >= 185 && b >= 200 && r >= 115 && b >= r`).
///
/// This cleanly strips colored combat damage numbers (magenta/pink crits, yellow/gold flashes,
/// red VFX) while preserving crisp ToA and WhiWa timer digits on a white padded canvas.
pub fn threshold_hud_timer_to_bw_padded(
    width: u32,
    height: u32,
    rgba: &[u8],
    luma_threshold: u8,
    max_chroma: u8,
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];
    let threshold = f64::from(luma_threshold);

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r_u8 = rgba[src_idx];
            let g_u8 = rgba[src_idx + 1];
            let b_u8 = rgba[src_idx + 2];
            let luma =
                0.2126 * f64::from(r_u8) + 0.7152 * f64::from(g_u8) + 0.0722 * f64::from(b_u8);
            if luma >= threshold {
                let max_ch = r_u8.max(g_u8).max(b_u8);
                let min_ch = r_u8.min(g_u8).min(b_u8);
                let is_low_sat = max_ch - min_ch <= max_chroma;
                let is_whiwa_cyan = g_u8 >= 185 && b_u8 >= 200 && r_u8 >= 115 && b_u8 >= r_u8;
                if is_low_sat || is_whiwa_cyan {
                    let dst_idx = (dst_row + x) * 4;
                    out[dst_idx] = 0;
                    out[dst_idx + 1] = 0;
                    out[dst_idx + 2] = 0;
                    out[dst_idx + 3] = 255;
                }
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Converts a Whimpering Wastes countdown timer RGBA8 crop into a cyan-only black-on-white
/// padded [`Frame`] isolating WuWa's bright cyan digits (`00:54:79`) while stripping the white
/// `"Countdown"` label and bright water/foam backgrounds.
///
/// Marks ONLY pixels matching `r >= 120 && g >= 205 && b >= 225 && b >= r.saturating_add(15)`
/// as black ink `(0, 0, 0, 255)` on a pure white `(255, 255, 255, 255)` canvas padded by
/// `border` white pixels on every side.
pub fn threshold_whiwa_cyan_timer_to_bw_padded(
    width: u32,
    height: u32,
    rgba: &[u8],
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = rgba[src_idx];
            let g = rgba[src_idx + 1];
            let b = rgba[src_idx + 2];
            if r >= 120 && g >= 205 && b >= 225 && b >= r.saturating_add(15) {
                let dst_idx = (dst_row + x) * 4;
                out[dst_idx] = 0;
                out[dst_idx + 1] = 0;
                out[dst_idx + 2] = 0;
                out[dst_idx + 3] = 255;
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Converts a Whimpering Wastes countdown timer RGBA8 crop into an anti-aliased dark-on-white
/// grayscale padded [`Frame`] preserving smooth glyph edges for both bright cyan digits and
/// urgent red/orange (`< 30s`) digits while stripping white labels and water/foam noise.
///
/// Matches:
/// - WhiWa bright cyan digits (`b >= r.saturating_add(10) && g >= 165 && b >= 185`):
///   `strength = g.min(b)`, `ink = ((strength as i32 - 175) * 4).clamp(0, 255) as u8`
/// - Urgent red/orange `< 30s` digits (`r >= 195 && r >= g.saturating_add(40) && r >= b.saturating_add(40)`):
///   `ink = ((r as i32 - 180) * 4).clamp(0, 255) as u8`
///
/// Writes `255 - ink` grayscale onto a pure white canvas padded by `border` pixels on every side.
pub fn preprocess_whiwa_soft_timer_for_ocr(
    width: u32,
    height: u32,
    rgba: &[u8],
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = rgba[src_idx];
            let g = rgba[src_idx + 1];
            let b = rgba[src_idx + 2];

            let ink = if b >= r.saturating_add(10) && g >= 165 && b >= 185 {
                let strength = g.min(b);
                ((i32::from(strength) - 175) * 4).clamp(0, 255) as u8
            } else if r >= 195 && r >= g.saturating_add(40) && r >= b.saturating_add(40) {
                ((i32::from(r) - 180) * 4).clamp(0, 255) as u8
            } else {
                0
            };

            if ink > 0 {
                let gray = 255u8.saturating_sub(ink);
                let dst_idx = (dst_row + x) * 4;
                out[dst_idx] = gray;
                out[dst_idx + 1] = gray;
                out[dst_idx + 2] = gray;
                out[dst_idx + 3] = 255;
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Composes a temporal minimum composite [`Frame`] across `frames` to erase transient bright
/// 3D background particles behind translucent UI panels while preserving static bright UI text.
///
/// - Rejects empty slices or mismatched frame dimensions with [`CaptureError::InvalidFrame`].
/// - For a single frame, returns a clone of that frame.
/// - For `N >= 2` frames, computes per-pixel channel-wise `min(r)`, `min(g)`, `min(b)` with
///   `a = 255` and uses the last frame's `timestamp_ms`.
pub fn compose_temporal_min_frame(frames: &[&Frame]) -> Result<Frame, CaptureError> {
    let Some(first) = frames.first() else {
        return Err(CaptureError::InvalidFrame {
            width: 0,
            height: 0,
        });
    };

    if frames.len() == 1 {
        return Ok((*first).clone());
    }

    let width = first.width();
    let height = first.height();
    for frame in &frames[1..] {
        if frame.width() != width || frame.height() != height {
            return Err(CaptureError::InvalidFrame {
                width: frame.width(),
                height: frame.height(),
            });
        }
    }

    let mut out = first.rgba().to_vec();
    for frame in &frames[1..] {
        let src = frame.rgba();
        for (dst_px, src_px) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0.iter())
        {
            dst_px[0] = dst_px[0].min(src_px[0]);
            dst_px[1] = dst_px[1].min(src_px[1]);
            dst_px[2] = dst_px[2].min(src_px[2]);
            dst_px[3] = 255;
        }
    }

    let timestamp_ms = frames
        .last()
        .map_or(first.timestamp_ms, |frame| frame.timestamp_ms);
    Frame::try_new(timestamp_ms, width, height, out)
}

/// Converts a Whimpering Wastes score RGBA8 crop into a high-contrast black-on-white padded
/// [`Frame`] preserving both white labels (`"Total Points:"`) and WuWa's bright gold score
/// digits while rejecting blue/teal/magenta combat VFX.
///
/// Marks a pixel as black ink `(0, 0, 0, 255)` on a pure white `(255, 255, 255, 255)` canvas
/// padded by `24` white pixels on every side when it matches either:
/// - neutral bright white (`r >= 180 && g >= 185 && b >= 180 && (max - min) <= 35 && b <= r + 15`),
///   which preserves `"Total Points:"` while stripping pale-blue/lavender water splash VFX, OR
/// - WuWa bright gold (`r >= 205 && g >= 175 && r >= b + 30 && g >= b + 18`), trimming the warm
///   outer glow halo around italic digits so `1` stays distinct from `7`.
pub fn threshold_whiwa_score_to_bw_padded(
    width: u32,
    height: u32,
    rgba: &[u8],
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    const BORDER: u32 = 24;
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = BORDER.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(BORDER).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut out = vec![255u8; out_len];

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = rgba[src_idx];
            let g = rgba[src_idx + 1];
            let b = rgba[src_idx + 2];
            let max_ch = r.max(g).max(b);
            let min_ch = r.min(g).min(b);
            let is_bright_white = r >= 180
                && g >= 185
                && b >= 180
                && (max_ch - min_ch) <= 35
                && b <= r.saturating_add(15);
            let is_wuwa_gold =
                r >= 205 && g >= 175 && r >= b.saturating_add(30) && g >= b.saturating_add(18);
            if is_bright_white || is_wuwa_gold {
                let dst_idx = (dst_row + x) * 4;
                out[dst_idx] = 0;
                out[dst_idx + 1] = 0;
                out[dst_idx + 2] = 0;
                out[dst_idx + 3] = 255;
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

/// Classification of a single vertical slice inside the boss HP bar ROI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HpColumnKind {
    Filled,
    EmptyTrack,
    Other,
}

/// Returns `true` when an RGB pixel matches Wuthering Waves boss HP fill colors
/// (full left-to-right golden-orange to crimson-red health gradient or bright gold/yellow shield
/// overlay).
#[inline]
const fn is_hp_fill_pixel(r: u8, g: u8, b: u8) -> bool {
    let warm_red_fill = r > 135 && r > g.saturating_add(35) && r > b.saturating_add(35);
    let warm_gold_orange_fill = r > 185 && g > 125 && b < 130 && r > b.saturating_add(65);
    let shield_overlay_fill = r > 200 && g > 180 && b < 140;
    warm_red_fill || warm_gold_orange_fill || shield_overlay_fill
}

/// Returns `true` when an RGB pixel matches the semi-transparent dark empty boss HP track
/// background (including cool/blue-tinted dark track pixels over glowing arena beams).
#[inline]
const fn is_dark_track_pixel(r: u8, g: u8, b: u8) -> bool {
    let approx_luma_x100 = (r as u32) * 21 + (g as u32) * 72 + (b as u32) * 7;
    r < 75 && g < 80 && b < 105 && approx_luma_x100 < 8_200
}

/// Measures the remaining boss HP percentage (`0.0..=100.0`) inside `roi`, returning
/// `(Option<hp_pct>, confidence)`.
///
/// Scans columns left-to-right across the vertical middle band of `roi`, distinguishing
/// warm red/orange or yellow-shield HP fill from the dark empty track while tolerating
/// 1–2 px spark gaps. Returns `(Some(0.0), confidence)` when a clear empty track
/// (`>= 70%` dark columns) is present with zero filled columns, and `(None, low_confidence)`
/// (`< 0.4`) on bright/uniform loading screens or unstructured noise.
#[must_use]
pub fn measure_boss_hp_pct(frame: &Frame, roi: NormalizedRect) -> (Option<f64>, f64) {
    let Ok((x0, y0, w, h)) = roi.to_pixel_bounds(frame.width(), frame.height()) else {
        return (None, 0.0);
    };

    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();

    let band_y0 = y0 + h / 4;
    let band_y1 = (y0 + h - h / 4).max(band_y0 + 1).min(y0 + h);
    let band_h = (band_y1 - band_y0) as usize;
    let col_threshold = band_h.div_ceil(2);

    let w_us = w as usize;
    let mut columns = Vec::with_capacity(w_us);
    let mut filled_cols: usize = 0;
    let mut track_cols: usize = 0;
    let mut inside_luma_sum = 0.0f64;
    let mut inside_px_count: u64 = 0;

    for cx in 0..w_us {
        let px_x = x0 as usize + cx;
        let mut fill_px = 0usize;
        let mut track_px = 0usize;

        for py in band_y0..band_y1 {
            let idx = (py as usize * frame_w + px_x) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            inside_luma_sum +=
                0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
            inside_px_count += 1;

            if is_hp_fill_pixel(r, g, b) {
                fill_px += 1;
            } else if is_dark_track_pixel(r, g, b) {
                track_px += 1;
            }
        }

        let kind = if fill_px >= col_threshold {
            filled_cols += 1;
            HpColumnKind::Filled
        } else if track_px >= col_threshold {
            track_cols += 1;
            HpColumnKind::EmptyTrack
        } else {
            HpColumnKind::Other
        };
        columns.push(kind);
    }

    let w_f = w_us as f64;
    let valid_bar_ratio = (filled_cols + track_cols) as f64 / w_f;

    if valid_bar_ratio < 0.65 {
        return (None, (valid_bar_ratio * 0.4).clamp(0.0, 0.35));
    }

    if filled_cols == 0 {
        let track_ratio = track_cols as f64 / w_f;
        let inside_mean_luma = if inside_px_count > 0 {
            inside_luma_sum / inside_px_count as f64
        } else {
            255.0
        };
        if track_ratio >= 0.70 && inside_mean_luma <= 55.0 {
            // Distinguish a genuine bordered empty 0% boss HP bar from uniform dark menus,
            // dimmed Leave modals, or dark top header bars by requiring a brighter horizontal
            // bezel or arena backdrop immediately above AND below the bar.
            let strip = (h / 2 + 1).clamp(2, 4);
            let max_strip_row_luma = |row_start: u32, row_end: u32| -> Option<f64> {
                let mut best: Option<f64> = None;
                for py in row_start..row_end {
                    let row_base = py as usize * frame_w;
                    let mut sum = 0.0f64;
                    for px in x0..(x0 + w) {
                        let idx = (row_base + px as usize) * 4;
                        sum += 0.2126 * f64::from(rgba[idx])
                            + 0.7152 * f64::from(rgba[idx + 1])
                            + 0.0722 * f64::from(rgba[idx + 2]);
                    }
                    let row_mean = sum / w_f;
                    best = Some(best.map_or(row_mean, |cur| cur.max(row_mean)));
                }
                best
            };

            let above_luma = max_strip_row_luma(y0.saturating_sub(strip), y0);
            let below_luma = max_strip_row_luma(
                (y0 + h).min(frame.height()),
                (y0 + h).saturating_add(strip).min(frame.height()),
            );

            if let (Some(above), Some(below)) = (above_luma, below_luma) {
                if (above - inside_mean_luma) >= 20.0 && (below - inside_mean_luma) >= 20.0 {
                    let confidence = (0.65 + 0.25 * track_ratio).clamp(0.65, 0.90);
                    return (Some(0.0), confidence);
                }
            }
        }
        return (None, (track_ratio * 0.30).clamp(0.0, 0.30));
    }

    // Require the filled segment to anchor near the left edge of the HP bar.
    let max_leading_skip = (w_us / 20).clamp(1, 2);
    let first_filled = columns
        .iter()
        .take(max_leading_skip + 1)
        .position(|&k| k == HpColumnKind::Filled);

    let Some(start_col) = first_filled else {
        return (None, 0.25);
    };

    // Bridge translucent white hit-flash / shield sheen crossing the filled bar (`Other` columns)
    // and 1–2 px dark spark gaps (`EmptyTrack`), only terminating on >= 3 dark empty track columns
    // or a large un-resumed `Other` gap.
    let max_other_gap = (w_us / 5).max(8);
    let mut last_filled = start_col;
    let mut track_gap = 0usize;
    let mut other_gap = 0usize;
    for (cx, &kind) in columns.iter().enumerate().skip(start_col + 1) {
        match kind {
            HpColumnKind::Filled => {
                last_filled = cx;
                track_gap = 0;
                other_gap = 0;
            }
            HpColumnKind::EmptyTrack => {
                track_gap += 1;
                if track_gap >= 3 {
                    break;
                }
            }
            HpColumnKind::Other => {
                other_gap += 1;
                if other_gap > max_other_gap {
                    break;
                }
            }
        }
    }

    let filled_span = last_filled + 1;
    let left_filled_count = columns[..filled_span]
        .iter()
        .filter(|&&k| k == HpColumnKind::Filled)
        .count();
    let left_fill_ratio = left_filled_count as f64 / filled_span as f64;
    if left_fill_ratio < 0.60 {
        return (None, (left_fill_ratio * 0.45).clamp(0.0, 0.35));
    }

    let right_span = w_us - filled_span;
    let right_track_ratio = if right_span == 0 {
        1.0
    } else {
        let right_track_count = columns[filled_span..]
            .iter()
            .filter(|&&k| k == HpColumnKind::EmptyTrack)
            .count();
        right_track_count as f64 / right_span as f64
    };
    if right_span >= 10 && right_track_ratio < 0.55 {
        return (None, (right_track_ratio * 0.45).clamp(0.0, 0.35));
    }

    // Guard against false >= 90% Boss HP detections on mob-only ToA floors where warm golden
    // arena walls/sky span the top of the screen with no dark empty track on the right.
    // A real full boss HP bar has a dark HUD bezel / non-fill backdrop immediately above or below
    // rather than solid HP-fill-colored wall/sky extending continuously above AND below it.
    if right_span < w_us / 10 {
        if left_fill_ratio < 0.75 {
            return (None, (left_fill_ratio * 0.40).clamp(0.0, 0.35));
        }
        let strip = (h / 2 + 1).clamp(2, 4);
        let strip_fill_ratio = |row_start: u32, row_end: u32| -> Option<f64> {
            if row_start >= row_end {
                return None;
            }
            let mut fill_count: u64 = 0;
            let mut total: u64 = 0;
            for py in row_start..row_end {
                let row_base = py as usize * frame_w;
                for px in x0..(x0 + w) {
                    let idx = (row_base + px as usize) * 4;
                    if is_hp_fill_pixel(rgba[idx], rgba[idx + 1], rgba[idx + 2]) {
                        fill_count += 1;
                    }
                    total += 1;
                }
            }
            if total == 0 {
                None
            } else {
                Some(fill_count as f64 / total as f64)
            }
        };

        let above_fill = strip_fill_ratio(y0.saturating_sub(strip), y0);
        let below_fill = strip_fill_ratio(
            (y0 + h).min(frame.height()),
            (y0 + h).saturating_add(strip).min(frame.height()),
        );
        if let (Some(af), Some(bf)) = (above_fill, below_fill) {
            if af >= 0.50 && bf >= 0.50 {
                return (None, 0.25);
            }
        }
    }

    let structure_score = 0.4 * valid_bar_ratio + 0.3 * left_fill_ratio + 0.3 * right_track_ratio;
    if structure_score < 0.55 {
        return (None, (structure_score * 0.6).clamp(0.0, 0.35));
    }

    let hp_pct = ((filled_span as f64 / w_f) * 100.0).clamp(0.0, 100.0);
    let confidence = structure_score.clamp(0.50, 0.99);
    (Some(hp_pct), confidence)
}

/// Computes mean perceptual luminance (Rec.709 normalized to `0.0..=1.0`) inside `roi`.
fn mean_roi_luminance(frame: &Frame, roi: NormalizedRect) -> Option<f64> {
    let (x0, y0, w, h) = roi.to_pixel_bounds(frame.width(), frame.height()).ok()?;
    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();

    let mut sum = 0.0f64;
    let count = u64::from(w) * u64::from(h);

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            let r = f64::from(rgba[idx]);
            let g = f64::from(rgba[idx + 1]);
            let b = f64::from(rgba[idx + 2]);
            sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        }
    }

    Some(sum / count as f64)
}

/// Measures the fraction of crisp near-white pixels (`r,g,b > 205`, chroma `< 30`) inside the
/// top-left swap keycap sub-box (`[1]` / `[2]` / `[3]`) of a team slot indicator ROI.
///
/// In Wuthering Waves, the two off-field resonators display bright white keycap badges to the left
/// of their portraits while the currently active on-field resonator omits the badge.
fn slot_keycap_white_ratio(frame: &Frame, slot_roi: NormalizedRect) -> Option<f64> {
    let badge_roi = NormalizedRect {
        x: slot_roi.x + slot_roi.w * 0.04,
        y: slot_roi.y + slot_roi.h * 0.15,
        w: (slot_roi.w * 0.18).max(0.001),
        h: (slot_roi.h * 0.24).max(0.001),
    };
    let (x0, y0, w, h) = badge_roi
        .to_pixel_bounds(frame.width(), frame.height())
        .ok()?;
    let total = u64::from(w) * u64::from(h);
    if total == 0 {
        return None;
    }

    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();
    let mut white_px: u64 = 0;

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            if r > 205 && g > 205 && b > 205 {
                let max_ch = r.max(g).max(b);
                let min_ch = r.min(g).min(b);
                if max_ch - min_ch < 30 {
                    white_px += 1;
                }
            }
        }
    }

    Some(white_px as f64 / total as f64)
}

/// Detects the currently active on-field character slot (`1..=3`).
///
/// First checks Wuthering Waves' real swap keycap pattern: when exactly two slots display a bright
/// white `[1]`/`[2]`/`[3]` keycap badge (`>= 40%` near-white pixels) and the remaining slot omits
/// the badge (`<= 15%`), that badge-free slot is the active on-field resonator.
///
/// Falls back to highlight luminance comparison across the three slot indicator ROIs when keycap
/// badges are absent (e.g. synthetic test frames or custom slot ROIs).
#[must_use]
pub fn detect_active_slot(frame: &Frame, profile: &HudCalibrationProfile) -> (Option<u8>, f64) {
    if let (Some(b1), Some(b2), Some(b3)) = (
        slot_keycap_white_ratio(frame, profile.slot_1_indicator),
        slot_keycap_white_ratio(frame, profile.slot_2_indicator),
        slot_keycap_white_ratio(frame, profile.slot_3_indicator),
    ) {
        let mut by_badge = [(1u8, b1), (2u8, b2), (3u8, b3)];
        by_badge.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (lowest_slot, lowest_ratio) = by_badge[0];
        let mid_ratio = by_badge[1].1;
        let highest_ratio = by_badge[2].1;
        let gap = mid_ratio - lowest_ratio;

        if lowest_ratio <= 0.15 && mid_ratio >= 0.40 && highest_ratio >= 0.40 && gap >= 0.35 {
            let confidence = (0.65 + 0.35 * gap).clamp(0.65, 0.98);
            return (Some(lowest_slot), confidence);
        }
    }

    let Some(l1) = mean_roi_luminance(frame, profile.slot_1_indicator) else {
        return (None, 0.0);
    };
    let Some(l2) = mean_roi_luminance(frame, profile.slot_2_indicator) else {
        return (None, 0.0);
    };
    let Some(l3) = mean_roi_luminance(frame, profile.slot_3_indicator) else {
        return (None, 0.0);
    };

    let mut slots = [(1u8, l1), (2u8, l2), (3u8, l3)];
    slots.sort_by(|a, b| b.1.total_cmp(&a.1));

    let (best_slot, best_lum) = slots[0];
    let second_lum = slots[1].1;
    let margin = (best_lum - second_lum).max(0.0);

    const MIN_MARGIN: f64 = 0.08;
    const FULL_CONFIDENCE_MARGIN: f64 = 0.35;
    const MIN_ACTIVE_LUMINANCE: f64 = 0.15;

    if margin >= MIN_MARGIN && best_lum >= MIN_ACTIVE_LUMINANCE {
        let scaled = (margin - MIN_MARGIN) / (FULL_CONFIDENCE_MARGIN - MIN_MARGIN);
        let confidence = (0.5 + scaled * 0.5).clamp(0.5, 1.0);
        (Some(best_slot), confidence)
    } else {
        let low_confidence = ((margin / MIN_MARGIN) * 0.35).clamp(0.0, 0.35);
        (None, low_confidence)
    }
}

/// Measures the active resonator's circular Concerto Energy gauge fill (`0.0..=100.0`) inside
/// `roi`, returning `(Option<concerto_pct>, confidence)`.
///
/// Calibrated against Wuthering Waves' bottom-left circular Concerto Energy dial:
/// - Samples the center elemental emblem (`r <= 0.44 * R`) to establish the active character's
///   elemental hue vector (works across all 6 elements: Havoc, Fusion, Glacio, Electro, Aero,
///   Spectro) and verifies radial chroma contrast against the dark inner gap (`0.48..=0.56 * R`),
///   cleanly rejecting flat menus, modals, and non-combat screens.
/// - Scans 72 counter-clockwise angular sectors (`5°` each, starting at 3 o'clock:
///   3 -> 12 -> 9 -> 6 -> 3 o'clock) across the outer Concerto fill ring annulus
///   (`0.58..=0.72 * R`), matching pixels aligned with the elemental hue while tolerating
///   thin cardinal tick crossings at 3/12/9/6 o'clock.
#[must_use]
pub fn measure_concerto_pct(frame: &Frame, roi: NormalizedRect) -> (Option<f64>, f64) {
    let Ok((x0, y0, w, h)) = roi.to_pixel_bounds(frame.width(), frame.height()) else {
        return (None, 0.0);
    };
    if w < 16 || h < 16 {
        return (None, 0.0);
    }

    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();

    let cx = f64::from(x0) + f64::from(w) * 0.5;
    let cy = f64::from(y0) + f64::from(h) * 0.5;
    let rad = f64::from(w.min(h)) * 0.5;

    // Pass 1: Sample center elemental icon (r <= 0.44 * R) and inner dark gap (0.48..=0.56 * R).
    let mut center_chromas: Vec<u8> = Vec::new();
    let mut gap_chroma_sum: u64 = 0;
    let mut gap_count: u64 = 0;
    let mut icon_r_sum = 0.0f64;
    let mut icon_g_sum = 0.0f64;
    let mut icon_b_sum = 0.0f64;
    let mut icon_count: u64 = 0;

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        let dy = f64::from(py) + 0.5 - cy;
        for px in x0..(x0 + w) {
            let dx = f64::from(px) + 0.5 - cx;
            let dist = dx.hypot(dy);
            let idx = (row_base + px as usize) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            let max_ch = r.max(g).max(b);
            let min_ch = r.min(g).min(b);
            let chroma = max_ch - min_ch;

            if dist <= 0.44 * rad {
                center_chromas.push(chroma);
                if chroma >= 45 && max_ch >= 110 {
                    icon_r_sum += f64::from(r);
                    icon_g_sum += f64::from(g);
                    icon_b_sum += f64::from(b);
                    icon_count += 1;
                }
            } else if dist >= 0.48 * rad && dist <= 0.56 * rad {
                gap_chroma_sum += u64::from(chroma);
                gap_count += 1;
            }
        }
    }

    if center_chromas.is_empty() || gap_count == 0 || icon_count == 0 {
        return (None, 0.0);
    }

    let icon_ratio = icon_count as f64 / center_chromas.len() as f64;
    center_chromas.sort_unstable_by(|a, b| b.cmp(a));
    let top_k = (center_chromas.len() / 3).max(1);
    let center_peak_chroma = center_chromas[..top_k]
        .iter()
        .map(|&c| f64::from(c))
        .sum::<f64>()
        / top_k as f64;
    let gap_mean_chroma = gap_chroma_sum as f64 / gap_count as f64;
    let radial_contrast = center_peak_chroma - gap_mean_chroma;

    if icon_ratio < 0.15 || center_peak_chroma < 65.0 || radial_contrast < 35.0 {
        let low_conf = (radial_contrast.max(0.0) / 35.0 * 0.30).clamp(0.0, 0.30);
        return (None, low_conf);
    }

    let ir = icon_r_sum / icon_count as f64;
    let ig = icon_g_sum / icon_count as f64;
    let ib = icon_b_sum / icon_count as f64;
    let imean = (ir + ig + ib) / 3.0;
    let iv = (ir - imean, ig - imean, ib - imean);
    let iv_norm = (iv.0 * iv.0 + iv.1 * iv.1 + iv.2 * iv.2).sqrt();
    if iv_norm < 1e-3 {
        return (None, 0.0);
    }

    // Pass 2: Bin outer Concerto fill ring annulus (0.58..=0.72 * R) into 72 counter-clockwise
    // sectors starting at 3 o'clock (dx = +1, dy = 0): 3 -> 12 -> 9 -> 6 -> 3 o'clock.
    const SECTORS: usize = 72;
    let mut bin_filled = [0u32; SECTORS];
    let mut bin_total = [0u32; SECTORS];

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        let dy = f64::from(py) + 0.5 - cy;
        for px in x0..(x0 + w) {
            let dx = f64::from(px) + 0.5 - cx;
            let dist = dx.hypot(dy);
            if dist < 0.58 * rad || dist > 0.72 * rad {
                continue;
            }

            let mut angle = (-dy).atan2(dx);
            if angle < 0.0 {
                angle += std::f64::consts::TAU;
            }
            let bin = (((angle / std::f64::consts::TAU) * SECTORS as f64).floor() as usize)
                .min(SECTORS - 1);
            bin_total[bin] += 1;

            let idx = (row_base + px as usize) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            let max_ch = r.max(g).max(b);
            let min_ch = r.min(g).min(b);
            if max_ch - min_ch >= 38 && max_ch >= 115 {
                let rf = f64::from(r);
                let gf = f64::from(g);
                let bf = f64::from(b);
                let pm = (rf + gf + bf) / 3.0;
                let pv = (rf - pm, gf - pm, bf - pm);
                let pv_norm = (pv.0 * pv.0 + pv.1 * pv.1 + pv.2 * pv.2).sqrt();
                if pv_norm > 1e-3 {
                    let cos_sim = (iv.0 * pv.0 + iv.1 * pv.1 + iv.2 * pv.2) / (iv_norm * pv_norm);
                    if cos_sim >= 0.65 {
                        bin_filled[bin] += 1;
                    }
                }
            }
        }
    }

    let mut is_filled = [false; SECTORS];
    let mut total_filled_bins = 0usize;
    for k in 0..SECTORS {
        if bin_total[k] > 0 && (f64::from(bin_filled[k]) / f64::from(bin_total[k])) >= 0.40 {
            is_filled[k] = true;
            total_filled_bins += 1;
        }
    }

    // Allow start at bin 0, 1, or 2 because the thin white 3-o'clock cardinal tick sits at bin 0.
    let start_bin = (0..=2).find(|&k| is_filled[k]);
    let dial_conf = (0.65 + (radial_contrast - 35.0) / 160.0).clamp(0.65, 0.95);

    let Some(start) = start_bin else {
        // Empty Concerto gauge: tolerate up to 8 scattered background-bleed bins out of 72.
        if total_filled_bins <= 8 {
            return (Some(0.0), dial_conf);
        }
        return (None, 0.25);
    };

    let mut last_filled = start;
    let mut gap = 0usize;
    for (k, &filled) in is_filled.iter().enumerate().skip(start + 1) {
        if filled {
            last_filled = k;
            gap = 0;
        } else {
            gap += 1;
            if gap > 2 {
                break;
            }
        }
    }

    let arc_span = last_filled + 1;
    let arc_filled_count = is_filled[..arc_span].iter().filter(|&&f| f).count();
    let arc_density = arc_filled_count as f64 / arc_span as f64;
    if arc_density < 0.65 {
        return (None, 0.25);
    }

    let concerto_pct = if last_filled >= SECTORS - 2 && total_filled_bins >= SECTORS - 3 {
        100.0
    } else {
        ((arc_span as f64 / SECTORS as f64) * 100.0).clamp(0.0, 100.0)
    };
    let confidence = (0.5 * dial_conf + 0.5 * arc_density).clamp(0.60, 0.98);
    (Some(concerto_pct), confidence)
}

/// Computes the mean absolute RGB difference normalized to `0.0..=1.0` inside `roi`
/// between two frames of identical dimensions.
///
/// Used by **Watch & Scan passif** to detect when the player selects a new Echo panel.
pub fn detect_frame_change(
    prev: &Frame,
    curr: &Frame,
    roi: NormalizedRect,
) -> Result<f64, CaptureError> {
    if prev.width() != curr.width() || prev.height() != curr.height() {
        return Err(CaptureError::InvalidFrame {
            width: curr.width(),
            height: curr.height(),
        });
    }

    let (x0, y0, w, h) = roi.to_pixel_bounds(prev.width(), prev.height())?;
    let frame_w = prev.width() as usize;
    let prev_rgba = prev.rgba();
    let curr_rgba = curr.rgba();

    let mut abs_diff_sum: u64 = 0;

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            abs_diff_sum += u64::from(prev_rgba[idx].abs_diff(curr_rgba[idx]));
            abs_diff_sum += u64::from(prev_rgba[idx + 1].abs_diff(curr_rgba[idx + 1]));
            abs_diff_sum += u64::from(prev_rgba[idx + 2].abs_diff(curr_rgba[idx + 2]));
        }
    }

    let max_diff = u64::from(w) * u64::from(h) * 3 * 255;
    Ok((abs_diff_sum as f64 / max_diff as f64).clamp(0.0, 1.0))
}

/// Detects whether Wuthering Waves' bright-white centered pause / Leave / Exit Confirmation
/// modal dialog is currently visible inside `roi`.
///
/// Returns `true` when at least `55%` of pixels in `roi` are bright near-white
/// (`r > 210 && g > 210 && b > 210` with channel spread `max(r,g,b) - min(r,g,b) < 30`).
#[must_use]
pub fn detect_pause_modal(frame: &Frame, roi: NormalizedRect) -> bool {
    let Ok((x0, y0, w, h)) = roi.to_pixel_bounds(frame.width(), frame.height()) else {
        return false;
    };

    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();
    let total_pixels = u64::from(w) * u64::from(h);
    if total_pixels == 0 {
        return false;
    }

    let mut white_pixels: u64 = 0;
    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];
            if r > 210 && g > 210 && b > 210 {
                let max_ch = r.max(g).max(b);
                let min_ch = r.min(g).min(b);
                if max_ch - min_ch < 30 {
                    white_pixels += 1;
                }
            }
        }
    }

    (white_pixels as f64 / total_pixels as f64) >= 0.55
}

/// Calibrated 16:9 normalized `(x, y)` centers of the 6 Resonance Chain sequence nodes
/// ordered from S1 (bottom-left) to S6 (top-right).
const RESONANCE_CHAIN_NODE_CENTERS_16_9: [(f64, f64); 6] = [
    (0.4943, 0.8999),
    (0.5994, 0.8522),
    (0.6822, 0.7607),
    (0.7460, 0.6301),
    (0.7944, 0.4729),
    (0.8036, 0.2597),
];

/// Returns `true` when an RGB pixel matches the warm-gold active highlight of Wuthering Waves'
/// Resonance Chain sidebar star tab and unlocked sequence nodes.
#[inline]
const fn is_resonance_chain_gold_pixel(r: u8, g: u8, b: u8) -> bool {
    r >= 205 && g >= 185 && r > b.saturating_add(35) && g > b.saturating_add(20)
}

/// Detects the unlocked Resonance Chain sequence (`0..=6`, corresponding to `S0..=S6`) directly
/// from a 16:9 Character Resonance Chain screen frame without requiring OCR.
///
/// Verifies that the left sidebar's 5th tab (Resonance Chain star icon around
/// `x: 0.024..0.056, y: 0.635..0.715`) carries a warm-gold active highlight (`gold_ratio >= 0.04`),
/// then samples the 6 calibrated sequence node centers (`S1..=S6`) with normalized radius
/// `(rx = 0.015 * width, ry = 0.026 * height)`. A node is considered unlocked when at least `20%`
/// of sampled pixels match warm gold. Non-monotonic patterns (e.g. `S1` unlit while `S4` is lit)
/// and non-Resonance-Chain screens return `None`.
#[must_use]
pub fn detect_resonance_chain_sequence(frame: &Frame) -> Option<u8> {
    let width = frame.width();
    let height = frame.height();
    if width < 64 || height < 64 {
        return None;
    }

    let frame_w = width as usize;
    let rgba = frame.rgba();

    // Verify the left sidebar Resonance Chain star tab (5th tab) has a warm-gold active highlight
    // framed by the dark translucent sidebar, and that the inactive tabs above it are dark
    // non-gold slate (cleanly rejecting bright golden combat arenas like Echoing Tower).
    let star_tab_roi = NormalizedRect {
        x: 0.024,
        y: 0.635,
        w: 0.032,
        h: 0.080,
    };
    let (tx0, ty0, tw, th) = star_tab_roi.to_pixel_bounds(width, height).ok()?;
    let tab_total = u64::from(tw) * u64::from(th);
    if tab_total == 0 {
        return None;
    }

    let mut tab_gold: u64 = 0;
    let mut tab_dark: u64 = 0;
    for py in ty0..(ty0 + th) {
        let row_base = py as usize * frame_w;
        for px in tx0..(tx0 + tw) {
            let idx = (row_base + px as usize) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            if is_resonance_chain_gold_pixel(r, g, b) {
                tab_gold += 1;
            } else if r < 110 && g < 120 && b < 130 {
                tab_dark += 1;
            }
        }
    }
    let tab_gold_ratio = tab_gold as f64 / tab_total as f64;
    let tab_dark_ratio = tab_dark as f64 / tab_total as f64;
    if tab_gold_ratio < 0.04 || tab_dark_ratio < 0.15 {
        return None;
    }

    let above_sidebar_roi = NormalizedRect {
        x: 0.024,
        y: 0.15,
        w: 0.032,
        h: 0.40,
    };
    let (ax0, ay0, aw, ah) = above_sidebar_roi.to_pixel_bounds(width, height).ok()?;
    let above_total = u64::from(aw) * u64::from(ah);
    if above_total == 0 {
        return None;
    }
    let mut above_gold: u64 = 0;
    let mut above_dark: u64 = 0;
    for py in ay0..(ay0 + ah) {
        let row_base = py as usize * frame_w;
        for px in ax0..(ax0 + aw) {
            let idx = (row_base + px as usize) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            if is_resonance_chain_gold_pixel(r, g, b) {
                above_gold += 1;
            } else if r < 110 && g < 120 && b < 135 {
                above_dark += 1;
            }
        }
    }
    let above_gold_ratio = above_gold as f64 / above_total as f64;
    let above_dark_ratio = above_dark as f64 / above_total as f64;
    if above_dark_ratio < 0.45 || above_gold_ratio > 0.02 {
        return None;
    }

    let fw = f64::from(width);
    let fh = f64::from(height);
    let rx = (0.015 * fw).max(1.0);
    let ry = (0.026 * fh).max(1.0);
    let max_x = width - 1;
    let max_y = height - 1;

    let mut seq = 0u8;
    let mut saw_unlit = false;

    for (nx, ny) in RESONANCE_CHAIN_NODE_CENTERS_16_9 {
        let cx = nx * fw;
        let cy = ny * fh;
        let x0 = ((cx - rx).floor().max(0.0) as u32).min(max_x);
        let x1 = ((cx + rx).ceil().max(0.0) as u32).min(max_x);
        let y0 = ((cy - ry).floor().max(0.0) as u32).min(max_y);
        let y1 = ((cy + ry).ceil().max(0.0) as u32).min(max_y);

        let mut gold_count: u64 = 0;
        let mut sample_count: u64 = 0;
        for py in y0..=y1 {
            let dy = (f64::from(py) + 0.5 - cy) / ry;
            let row_base = py as usize * frame_w;
            for px in x0..=x1 {
                let dx = (f64::from(px) + 0.5 - cx) / rx;
                if dx * dx + dy * dy > 1.0 {
                    continue;
                }
                let idx = (row_base + px as usize) * 4;
                if is_resonance_chain_gold_pixel(rgba[idx], rgba[idx + 1], rgba[idx + 2]) {
                    gold_count += 1;
                }
                sample_count += 1;
            }
        }

        if sample_count == 0 {
            return None;
        }
        let lit = (gold_count as f64 / sample_count as f64) >= 0.20;
        if lit {
            if saw_unlit {
                return None;
            }
            seq += 1;
        } else {
            saw_unlit = true;
        }
    }

    Some(seq)
}

/// Detected 16:9 Character Forte screen skill levels and unlocked bonus nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForteScreenDetection {
    /// Skill levels (`1..=10`) in left-to-right tree order:
    /// `[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`.
    pub skill_levels: [u8; 5],
    /// Count of unlocked Forte bonus/inherent nodes (`0..=10`).
    pub bonus_nodes_unlocked: u8,
    /// Per-node unlocked flags across the 10 calibrated bonus nodes (columns 1..=5, bottom then top).
    pub bonus_node_flags: [bool; 10],
}

/// Calibrated 16:9 normalized `(x, y)` centers for the 10 Forte upper bonus/inherent nodes
/// ordered by column `1..=5`, bottom node then top node.
const FORTE_BONUS_NODE_CENTERS_16_9: [(f64, f64); 10] = [
    (0.244, 0.579),
    (0.244, 0.371),
    (0.360, 0.456),
    (0.360, 0.250),
    (0.502, 0.415),
    (0.502, 0.207),
    (0.644, 0.456),
    (0.644, 0.250),
    (0.757, 0.579),
    (0.757, 0.371),
];

/// Calibrated 16:9 normalized ROIs for the 5 bottom Forte skill level badges (`Lv.1..10`):
/// `[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`.
const FORTE_SKILL_LEVEL_ROIS_16_9: [NormalizedRect; 5] = [
    NormalizedRect {
        x: 0.195,
        y: 0.875,
        w: 0.100,
        h: 0.042,
    },
    NormalizedRect {
        x: 0.310,
        y: 0.748,
        w: 0.100,
        h: 0.042,
    },
    NormalizedRect {
        x: 0.450,
        y: 0.708,
        w: 0.105,
        h: 0.042,
    },
    NormalizedRect {
        x: 0.592,
        y: 0.748,
        w: 0.105,
        h: 0.042,
    },
    NormalizedRect {
        x: 0.708,
        y: 0.875,
        w: 0.100,
        h: 0.042,
    },
];

/// Measures `(gold_ratio, dark_ratio)` inside a normalized sidebar ROI on a 16:9 frame.
fn measure_sidebar_gold_and_dark_ratios(frame: &Frame, roi: NormalizedRect) -> Option<(f64, f64)> {
    let width = frame.width();
    let height = frame.height();
    let (x0, y0, w, h) = roi.to_pixel_bounds(width, height).ok()?;
    let total = u64::from(w) * u64::from(h);
    if total == 0 {
        return None;
    }

    let frame_w = width as usize;
    let rgba = frame.rgba();
    let mut gold: u64 = 0;
    let mut dark: u64 = 0;

    for py in y0..(y0 + h) {
        let row_base = py as usize * frame_w;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
            if is_resonance_chain_gold_pixel(r, g, b) {
                gold += 1;
            } else if r < 110 && g < 120 && b < 135 {
                dark += 1;
            }
        }
    }

    let total_f = total as f64;
    Some((gold as f64 / total_f, dark as f64 / total_f))
}

/// Detects the unlocked upper Forte bonus/inherent nodes (`0..=10`) directly from a 16:9
/// Character Forte screen frame without requiring OCR.
///
/// Verifies three sidebar invariants before sampling the 10 calibrated node boxes:
/// 1. 4th left-sidebar Forte icon (`x: 0.020..0.058, y: 0.525..0.605`) carries warm-gold active
///    highlight (`gold_ratio >= 0.03`),
/// 2. Inactive sidebar region above (`x: 0.020..0.058, y: 0.16..0.46`) is dark and non-gold
///    (`dark_ratio >= 0.45 && gold_ratio <= 0.02`),
/// 3. 5th Resonance Chain star tab below (`x: 0.024..0.056, y: 0.635..0.715`) is non-gold
///    (`gold_ratio <= 0.02`).
///
/// Around each of the 10 calibrated node centers, samples a rectangular box of half-extents
/// `rx = 0.0115 * width, ry = 0.020 * height` and marks the node unlocked when at least `45%`
/// of sampled pixels have Rec.709 luminance `>= 190.0`.
#[must_use]
pub fn detect_forte_bonus_nodes(frame: &Frame) -> Option<(u8, [bool; 10])> {
    let width = frame.width();
    let height = frame.height();
    if width < 64 || height < 64 {
        return None;
    }

    let forte_tab_roi = NormalizedRect {
        x: 0.020,
        y: 0.525,
        w: 0.038,
        h: 0.080,
    };
    let (forte_gold_ratio, _) = measure_sidebar_gold_and_dark_ratios(frame, forte_tab_roi)?;
    if forte_gold_ratio < 0.03 {
        return None;
    }

    let above_sidebar_roi = NormalizedRect {
        x: 0.020,
        y: 0.160,
        w: 0.038,
        h: 0.300,
    };
    let (above_gold_ratio, above_dark_ratio) =
        measure_sidebar_gold_and_dark_ratios(frame, above_sidebar_roi)?;
    if above_dark_ratio < 0.45 || above_gold_ratio > 0.02 {
        return None;
    }

    let star_tab_roi = NormalizedRect {
        x: 0.024,
        y: 0.635,
        w: 0.032,
        h: 0.080,
    };
    let (star_gold_ratio, _) = measure_sidebar_gold_and_dark_ratios(frame, star_tab_roi)?;
    if star_gold_ratio > 0.02 {
        return None;
    }

    let frame_w = width as usize;
    let rgba = frame.rgba();
    let fw = f64::from(width);
    let fh = f64::from(height);
    let rx = (0.0115 * fw).max(1.0);
    let ry = (0.020 * fh).max(1.0);
    let max_x = width - 1;
    let max_y = height - 1;

    let mut flags = [false; 10];
    let mut unlocked_count = 0u8;

    for (idx, &(nx, ny)) in FORTE_BONUS_NODE_CENTERS_16_9.iter().enumerate() {
        let cx = nx * fw;
        let cy = ny * fh;
        let x0 = ((cx - rx).floor().max(0.0) as u32).min(max_x);
        let x1 = ((cx + rx).ceil().max(0.0) as u32).min(max_x);
        let y0 = ((cy - ry).floor().max(0.0) as u32).min(max_y);
        let y1 = ((cy + ry).ceil().max(0.0) as u32).min(max_y);

        let mut bright_count: u64 = 0;
        let mut sample_count: u64 = 0;

        for py in y0..=y1 {
            let row_base = py as usize * frame_w;
            for px in x0..=x1 {
                let idx_rgba = (row_base + px as usize) * 4;
                let r = f64::from(rgba[idx_rgba]);
                let g = f64::from(rgba[idx_rgba + 1]);
                let b = f64::from(rgba[idx_rgba + 2]);
                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                if luma >= 190.0 {
                    bright_count += 1;
                }
                sample_count += 1;
            }
        }

        if sample_count == 0 {
            return None;
        }
        let unlocked = (bright_count as f64 / sample_count as f64) >= 0.45;
        flags[idx] = unlocked;
        if unlocked {
            unlocked_count += 1;
        }
    }

    Some((unlocked_count, flags))
}

/// Converts a Forte skill level badge RGBA8 crop into a dark-on-white padded [`Frame`] using
/// red-channel local-background-adaptive white text isolation.
///
/// Estimates local background `(mr, mg)` from the top and bottom 3 border rows of the crop,
/// then renders pixels matching `r - mr >= 35.0 && g - mg >= 25.0 && r >= 200` as dark ink
/// proportional to `dr = r - mr` on a pure white canvas padded by `border` white pixels on
/// every side.
pub fn preprocess_forte_level_crop_for_ocr(
    width: u32,
    height: u32,
    rgba: &[u8],
    border: u32,
    timestamp_ms: u64,
) -> Result<Frame, CaptureError> {
    let invalid = || CaptureError::InvalidFrame { width, height };
    if width == 0 || height == 0 {
        return Err(invalid());
    }

    let src_w = usize::try_from(width).map_err(|_| invalid())?;
    let src_h = usize::try_from(height).map_err(|_| invalid())?;
    let expected_len = src_w
        .checked_mul(src_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;
    if rgba.len() != expected_len {
        return Err(invalid());
    }

    let pad_total = border.checked_mul(2).ok_or_else(invalid)?;
    let out_w_u32 = width.checked_add(pad_total).ok_or_else(invalid)?;
    let out_h_u32 = height.checked_add(pad_total).ok_or_else(invalid)?;
    let out_w = usize::try_from(out_w_u32).map_err(|_| invalid())?;
    let out_h = usize::try_from(out_h_u32).map_err(|_| invalid())?;
    let border_us = usize::try_from(border).map_err(|_| invalid())?;
    let out_len = out_w
        .checked_mul(out_h)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(invalid)?;

    let mut sum_r: f64 = 0.0;
    let mut sum_g: f64 = 0.0;
    let mut bg_count: u64 = 0;
    let bottom_start = src_h.saturating_sub(3);

    for y in 0..src_h {
        if y >= 3 && y < bottom_start {
            continue;
        }
        let row_base = y * src_w;
        for x in 0..src_w {
            let idx = (row_base + x) * 4;
            sum_r += f64::from(rgba[idx]);
            sum_g += f64::from(rgba[idx + 1]);
            bg_count += 1;
        }
    }

    let (mr, mg) = if bg_count > 0 {
        (sum_r / bg_count as f64, sum_g / bg_count as f64)
    } else {
        (0.0, 0.0)
    };

    let mut out = vec![255u8; out_len];

    for y in 0..src_h {
        let src_row = y * src_w;
        let dst_row = (y + border_us) * out_w + border_us;
        for x in 0..src_w {
            let src_idx = (src_row + x) * 4;
            let r = rgba[src_idx];
            let g = rgba[src_idx + 1];
            let dr = f64::from(r) - mr;
            let dg = f64::from(g) - mg;
            if dr >= 35.0 && dg >= 25.0 && r >= 200 {
                let ink = (dr * 3.5).clamp(0.0, 255.0).round() as u8;
                let gray = 255u8.saturating_sub(ink);
                let dst_idx = (dst_row + x) * 4;
                out[dst_idx] = gray;
                out[dst_idx + 1] = gray;
                out[dst_idx + 2] = gray;
                out[dst_idx + 3] = 255;
            }
        }
    }

    Frame::try_new(timestamp_ms, out_w_u32, out_h_u32, out)
}

#[inline]
const fn is_forte_digit_like(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, 'l' | 'I' | '|' | 'O' | 'o')
}

fn parse_normalized_forte_level_token(token: &str) -> Option<u8> {
    let trimmed = token
        .trim()
        .trim_matches(|ch| matches!(ch, '.' | ',' | ':'));
    if trimmed.is_empty() || trimmed.len() > 2 {
        return None;
    }
    let mut digits = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        let mapped = match ch {
            '0'..='9' => ch,
            'l' | 'I' | '|' => '1',
            'O' | 'o' => '0',
            _ => return None,
        };
        digits.push(mapped);
    }
    let level = digits.parse::<u8>().ok()?;
    (1..=10).contains(&level).then_some(level)
}

/// Parses a Forte skill level (`1..=10`) from raw OCR text of a Forte skill badge.
///
/// Accepts `Lv.<1..=10>`, `Niv.<1..=10>`, `<1..=10>/10`, and standalone numeric badges while
/// normalizing common OCR glyph confusions (`l`/`I`/`|` -> `1`, `O`/`o` -> `0`) and avoiding
/// false positives on bare `/10` denominators or out-of-range values (`0`, `>= 11`).
#[must_use]
pub fn parse_forte_level_text(raw: &str) -> Option<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let chars: Vec<char> = trimmed.chars().collect();
    let lower: Vec<char> = chars.iter().map(|ch| ch.to_ascii_lowercase()).collect();
    let len = chars.len();

    // Pass 1: Explicit `Lv.` / `Niv.` prefix (case-insensitive, word-boundary guarded).
    for i in 0..len {
        let prev_is_alpha = i > 0 && chars[i - 1].is_ascii_alphabetic();
        if prev_is_alpha {
            continue;
        }
        let after_prefix = if i + 2 <= len && lower[i] == 'l' && lower[i + 1] == 'v' {
            Some(i + 2)
        } else if i + 3 <= len && lower[i] == 'n' && lower[i + 1] == 'i' && lower[i + 2] == 'v' {
            Some(i + 3)
        } else {
            None
        };

        if let Some(mut pos) = after_prefix {
            while pos < len && (chars[pos].is_whitespace() || matches!(chars[pos], '.' | ':')) {
                pos += 1;
            }
            let start = pos;
            while pos < len && is_forte_digit_like(chars[pos]) {
                pos += 1;
            }
            if pos > start {
                let token: String = chars[start..pos].iter().collect();
                if let Some(level) = parse_normalized_forte_level_token(&token) {
                    return Some(level);
                }
            }
        }
    }

    // Pass 2: Slash-delimited fraction form (`8/10`, `10 / 10`, `l0/10`, `I/10`).
    let mut saw_slash_ten = false;
    for (slash_idx, &ch) in chars.iter().enumerate() {
        if ch != '/' {
            continue;
        }
        let mut right = slash_idx + 1;
        while right < len && chars[right].is_whitespace() {
            right += 1;
        }
        let right_start = right;
        while right < len && is_forte_digit_like(chars[right]) {
            right += 1;
        }
        let right_token: String = chars[right_start..right].iter().collect();
        let right_is_ten = parse_normalized_forte_level_token(&right_token) == Some(10);
        if right_is_ten {
            saw_slash_ten = true;
        }

        let mut left_end = slash_idx;
        while left_end > 0 && chars[left_end - 1].is_whitespace() {
            left_end -= 1;
        }
        let mut left_start = left_end;
        while left_start > 0 && is_forte_digit_like(chars[left_start - 1]) {
            left_start -= 1;
        }
        if left_end > left_start {
            let token: String = chars[left_start..left_end].iter().collect();
            if let Some(level) = parse_normalized_forte_level_token(&token) {
                return Some(level);
            }
        }
    }

    // Never misread a bare `/10` denominator with no numerator as level 10.
    if saw_slash_ten {
        return None;
    }

    // Pass 3: Standalone numeric token containing at least one ASCII digit (excluding slash denominators).
    let mut i = 0;
    while i < len {
        if chars[i] == '/' {
            i += 1;
            while i < len && (chars[i].is_whitespace() || is_forte_digit_like(chars[i])) {
                i += 1;
            }
            continue;
        }
        if is_forte_digit_like(chars[i]) {
            let start = i;
            let mut has_ascii_digit = false;
            while i < len && is_forte_digit_like(chars[i]) {
                if chars[i].is_ascii_digit() {
                    has_ascii_digit = true;
                }
                i += 1;
            }
            let prev_alpha = start > 0 && chars[start - 1].is_ascii_alphabetic();
            let next_alpha = i < len && chars[i].is_ascii_alphabetic();
            if has_ascii_digit && !prev_alpha && !next_alpha {
                let token: String = chars[start..i].iter().collect();
                if let Some(level) = parse_normalized_forte_level_token(&token) {
                    return Some(level);
                }
            }
        } else {
            i += 1;
        }
    }

    None
}

/// Extracts all 5 Forte skill levels (`Lv.1..10`) and 10 upper bonus node flags from a 16:9
/// Character Forte screen frame.
///
/// Immediately returns `None` on non-Forte screens via [`detect_forte_bonus_nodes`]. For each of
/// the 5 calibrated skill-level ROIs, preprocesses the crop with
/// [`preprocess_forte_level_crop_for_ocr`] (`20px` white border) and runs `ocr.read_text`,
/// falling back to the raw crop when preprocessed OCR is empty or unparseable, and defaulting
/// unreadable skills to `1`.
#[must_use]
pub fn extract_forte_screen_with_ocr(
    frame: &Frame,
    ocr: &dyn OcrEngine,
) -> Option<ForteScreenDetection> {
    let (bonus_nodes_unlocked, bonus_node_flags) = detect_forte_bonus_nodes(frame)?;
    let mut skill_levels = [1u8; 5];

    for (idx, roi) in FORTE_SKILL_LEVEL_ROIS_16_9.iter().enumerate() {
        let Ok((w, h, rgba)) = crop_roi_rgba(frame, *roi) else {
            continue;
        };

        let mut parsed_level = None;
        if let Ok(preproc) =
            preprocess_forte_level_crop_for_ocr(w, h, &rgba, 20, frame.timestamp_ms)
        {
            if let Ok(text) = ocr.read_text(&preproc) {
                parsed_level = parse_forte_level_text(&text);
            }
        }

        if parsed_level.is_none() {
            if let Ok(raw_crop) = Frame::try_new(frame.timestamp_ms, w, h, rgba) {
                if let Ok(raw_text) = ocr.read_text(&raw_crop) {
                    parsed_level = parse_forte_level_text(&raw_text);
                }
            }
        }

        if let Some(level) = parsed_level {
            skill_levels[idx] = level;
        }
    }

    Some(ForteScreenDetection {
        skill_levels,
        bonus_nodes_unlocked,
        bonus_node_flags,
    })
}

#[inline]
const fn is_timer_horizontal_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\u{00A0}' | '\u{202F}')
}

#[inline]
const fn is_timer_separator(ch: char) -> bool {
    matches!(ch, ':' | ';' | '.' | ',')
}

/// Normalizes OCR `O`/`o` -> `'0'` and `I`/`l`/`|` -> `'1'` confusions within timer-like digit
/// tokens composed solely of digits and those glyphs that contain a digit or sit adjacent to a
/// timer separator (`:`, `;`, `.`, `,`).
fn normalize_timer_ocr(ocr_text: &str) -> String {
    let chars: Vec<char> = ocr_text.chars().collect();
    let len = chars.len();
    let mut out = chars.clone();
    let mut i = 0;

    while i < len {
        if !(chars[i].is_ascii_alphanumeric() || chars[i] == '|') {
            i += 1;
            continue;
        }

        let start = i;
        let mut only_timer_glyphs = true;
        let mut has_digit = false;
        let mut has_fixable = false;

        while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '|') {
            let ch = chars[i];
            if ch.is_ascii_digit() {
                has_digit = true;
            } else if matches!(ch, 'O' | 'o' | 'I' | 'l' | '|') {
                has_fixable = true;
            } else {
                only_timer_glyphs = false;
            }
            i += 1;
        }
        let end = i;

        if only_timer_glyphs && has_fixable {
            let mut prev = start;
            while prev > 0 && is_timer_horizontal_space(chars[prev - 1]) {
                prev -= 1;
            }
            let prev_is_sep = prev > 0 && is_timer_separator(chars[prev - 1]);

            let mut next = end;
            while next < len && is_timer_horizontal_space(chars[next]) {
                next += 1;
            }
            let next_is_sep = next < len && is_timer_separator(chars[next]);

            if has_digit || prev_is_sep || next_is_sep {
                for ch in &mut out[start..end] {
                    match *ch {
                        'O' | 'o' => *ch = '0',
                        'I' | 'l' | '|' => *ch = '1',
                        _ => {}
                    }
                }
            }
        }
    }

    out.into_iter().collect()
}

fn parse_ascii_u32_slice(slice: &[char]) -> Option<u32> {
    if slice.is_empty() || !slice.iter().all(char::is_ascii_digit) {
        return None;
    }
    slice.iter().collect::<String>().parse::<u32>().ok()
}

fn centis_fraction(centis: u32, cs_len: usize) -> f64 {
    if cs_len == 1 {
        f64::from(centis) / 10.0
    } else {
        f64::from(centis) / 100.0
    }
}

/// Extracts a `MM:SS:CC` or `MM:SS` countdown timer from OCR text and returns remaining seconds.
///
/// Supports ToA/WhiWa centisecond timers (e.g. `"04:52:03"`, `"04: 52: 03"`, `"01 : 20 : 05"`,
/// `"O4:52:03"`, `"0l:20:05"`, `"04.52.03"`, `"04,52,03"`, `"04:52,03"`), mixed single-dropped-
/// colon 3-group outputs (`"04 52:03"`, `"04:52 03"`), space-separated 3-group outputs
/// (`"04 52 03"`), and minute-second timers (`"02:45"` → `165.0`), while rejecting out-of-range
/// seconds (`>= 60`) or invalid centiseconds (`>= 100`).
#[must_use]
pub fn parse_timer_text(ocr_text: &str) -> Option<f64> {
    let normalized = normalize_timer_ocr(ocr_text);
    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();

    // Tier 1a: Explicit 3-part `MM <sep1> SS <sep2> CC` (where sep is `:`, `;`, `.`, or `,`).
    for (sep1_idx, &sep1) in chars.iter().enumerate() {
        if !is_timer_separator(sep1) {
            continue;
        }

        let mut min_end = sep1_idx;
        while min_end > 0 && is_timer_horizontal_space(chars[min_end - 1]) {
            min_end -= 1;
        }
        let mut min_start = min_end;
        while min_start > 0 && chars[min_start - 1].is_ascii_digit() {
            min_start -= 1;
        }
        let min_len = min_end - min_start;
        if !(1..=2).contains(&min_len) {
            continue;
        }

        // Skip the second separator of an already-evaluated 3-part timer.
        let mut before_min = min_start;
        while before_min > 0 && is_timer_horizontal_space(chars[before_min - 1]) {
            before_min -= 1;
        }
        if before_min > 0 && is_timer_separator(chars[before_min - 1]) {
            let mut before_prev_sep = before_min - 1;
            while before_prev_sep > 0 && is_timer_horizontal_space(chars[before_prev_sep - 1]) {
                before_prev_sep -= 1;
            }
            if before_prev_sep > 0 && chars[before_prev_sep - 1].is_ascii_digit() {
                continue;
            }
        }

        let mut sec_start = sep1_idx + 1;
        while sec_start < len && is_timer_horizontal_space(chars[sec_start]) {
            sec_start += 1;
        }
        let mut sec_end = sec_start;
        while sec_end < len && chars[sec_end].is_ascii_digit() {
            sec_end += 1;
        }
        if sec_end - sec_start != 2 {
            continue;
        }

        let mut sep2_idx = sec_end;
        while sep2_idx < len && is_timer_horizontal_space(chars[sep2_idx]) {
            sep2_idx += 1;
        }
        if sep2_idx < len && is_timer_separator(chars[sep2_idx]) {
            let mut cs_start = sep2_idx + 1;
            while cs_start < len && is_timer_horizontal_space(chars[cs_start]) {
                cs_start += 1;
            }
            let mut cs_end = cs_start;
            while cs_end < len && chars[cs_end].is_ascii_digit() {
                cs_end += 1;
            }
            let cs_len = cs_end - cs_start;
            if !(1..=2).contains(&cs_len) {
                continue;
            }
            let (Some(mins), Some(secs), Some(centis)) = (
                parse_ascii_u32_slice(&chars[min_start..min_end]),
                parse_ascii_u32_slice(&chars[sec_start..sec_end]),
                parse_ascii_u32_slice(&chars[cs_start..cs_end]),
            ) else {
                continue;
            };
            if secs < 60 && centis < 100 {
                return Some(f64::from(mins * 60 + secs) + centis_fraction(centis, cs_len));
            }
        }
    }

    // Tier 1b: Mixed single-dropped-colon 3-group patterns on the same line:
    // - `MM SS<sep>CC` (e.g. `"04 52:03"`)
    // - `MM<sep>SS CC` (e.g. `"04:52 03"`)
    for (sep_idx, &sep) in chars.iter().enumerate() {
        if !is_timer_separator(sep) {
            continue;
        }

        // Collect digit group immediately left of `sep`.
        let mut left_end = sep_idx;
        while left_end > 0 && is_timer_horizontal_space(chars[left_end - 1]) {
            left_end -= 1;
        }
        let mut left_start = left_end;
        while left_start > 0 && chars[left_start - 1].is_ascii_digit() {
            left_start -= 1;
        }
        let left_len = left_end - left_start;

        // Collect digit group immediately right of `sep`.
        let mut right_start = sep_idx + 1;
        while right_start < len && is_timer_horizontal_space(chars[right_start]) {
            right_start += 1;
        }
        let mut right_end = right_start;
        while right_end < len && chars[right_end].is_ascii_digit() {
            right_end += 1;
        }
        let right_len = right_end - right_start;

        if left_len == 0 || right_len == 0 {
            continue;
        }

        // Case A: `MM SS<sep>CC` (left is SS (2 digits), right is CC (1..=2 digits), preceded by horizontal space + MM (1..=2 digits <= 10)).
        if left_len == 2 && (1..=2).contains(&right_len) {
            let mut prev_ws_end = left_start;
            while prev_ws_end > 0 && is_timer_horizontal_space(chars[prev_ws_end - 1]) {
                prev_ws_end -= 1;
            }
            if prev_ws_end < left_start {
                let mut pre_start = prev_ws_end;
                while pre_start > 0 && chars[pre_start - 1].is_ascii_digit() {
                    pre_start -= 1;
                }
                let pre_len = prev_ws_end - pre_start;
                if (1..=2).contains(&pre_len) {
                    if let (Some(mins), Some(secs), Some(centis)) = (
                        parse_ascii_u32_slice(&chars[pre_start..prev_ws_end]),
                        parse_ascii_u32_slice(&chars[left_start..left_end]),
                        parse_ascii_u32_slice(&chars[right_start..right_end]),
                    ) {
                        if mins <= 10 && secs < 60 && centis < 100 {
                            return Some(
                                f64::from(mins * 60 + secs) + centis_fraction(centis, right_len),
                            );
                        }
                    }
                }
            }
        }

        // Case B: `MM<sep>SS CC` (left is MM (1..=2 digits <= 10), right is SS (2 digits < 60), followed by horizontal space + CC (1..=2 digits)).
        if (1..=2).contains(&left_len) && right_len == 2 {
            let mut next_ws_start = right_end;
            while next_ws_start < len && is_timer_horizontal_space(chars[next_ws_start]) {
                next_ws_start += 1;
            }
            if next_ws_start > right_end
                && next_ws_start < len
                && chars[next_ws_start].is_ascii_digit()
            {
                let mut post_end = next_ws_start;
                while post_end < len && chars[post_end].is_ascii_digit() {
                    post_end += 1;
                }
                let post_len = post_end - next_ws_start;
                if (1..=2).contains(&post_len) {
                    if let (Some(mins), Some(secs), Some(centis)) = (
                        parse_ascii_u32_slice(&chars[left_start..left_end]),
                        parse_ascii_u32_slice(&chars[right_start..right_end]),
                        parse_ascii_u32_slice(&chars[next_ws_start..post_end]),
                    ) {
                        if mins <= 10 && secs < 60 && centis < 100 {
                            return Some(
                                f64::from(mins * 60 + secs) + centis_fraction(centis, post_len),
                            );
                        }
                    }
                }
            }
        }
    }

    // Tier 2: 2-part `MM:SS` timers (strictly requires `:` so decimal numbers like `12.34` are ignored,
    // and skips tokens that were part of an invalid 3-part timer such as `04:52:100`).
    for (sep1_idx, &sep1) in chars.iter().enumerate() {
        if sep1 != ':' {
            continue;
        }

        let mut min_end = sep1_idx;
        while min_end > 0 && is_timer_horizontal_space(chars[min_end - 1]) {
            min_end -= 1;
        }
        let mut min_start = min_end;
        while min_start > 0 && chars[min_start - 1].is_ascii_digit() {
            min_start -= 1;
        }
        let min_len = min_end - min_start;
        if !(1..=2).contains(&min_len) {
            continue;
        }

        // Skip if preceded by `<digit><sep>` (second separator of an invalid 3-part timer).
        let mut before_min = min_start;
        while before_min > 0 && is_timer_horizontal_space(chars[before_min - 1]) {
            before_min -= 1;
        }
        if before_min > 0 && is_timer_separator(chars[before_min - 1]) {
            let mut before_prev_sep = before_min - 1;
            while before_prev_sep > 0 && is_timer_horizontal_space(chars[before_prev_sep - 1]) {
                before_prev_sep -= 1;
            }
            if before_prev_sep > 0 && chars[before_prev_sep - 1].is_ascii_digit() {
                continue;
            }
        }

        let mut sec_start = sep1_idx + 1;
        while sec_start < len && is_timer_horizontal_space(chars[sec_start]) {
            sec_start += 1;
        }
        let mut sec_end = sec_start;
        while sec_end < len && chars[sec_end].is_ascii_digit() {
            sec_end += 1;
        }
        if sec_end - sec_start != 2 {
            continue;
        }

        // Reject if followed by `<sep><digit>` (means it was an invalid 3-part timer like `04:52:100`).
        let mut after_sec = sec_end;
        while after_sec < len && is_timer_horizontal_space(chars[after_sec]) {
            after_sec += 1;
        }
        if after_sec < len && is_timer_separator(chars[after_sec]) {
            let mut after_sep2 = after_sec + 1;
            while after_sep2 < len && is_timer_horizontal_space(chars[after_sep2]) {
                after_sep2 += 1;
            }
            if after_sep2 < len && chars[after_sep2].is_ascii_digit() {
                continue;
            }
        }

        let (Some(mins), Some(secs)) = (
            parse_ascii_u32_slice(&chars[min_start..min_end]),
            parse_ascii_u32_slice(&chars[sec_start..sec_end]),
        ) else {
            continue;
        };
        if secs < 60 {
            return Some(f64::from(mins * 60 + secs));
        }
    }

    // Tier 3: Fallback 3-group space-separated `MM SS CC` (e.g. `"04 52 03"` or `"04 52 3"`)
    // when WinRT OCR drops both colons between countdown groups.
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    for window in tokens.windows(3) {
        let (min_tok, sec_tok, cs_tok) = (window[0], window[1], window[2]);
        if !(1..=2).contains(&min_tok.len())
            || sec_tok.len() != 2
            || !(1..=2).contains(&cs_tok.len())
        {
            continue;
        }
        if !min_tok.bytes().all(|b| b.is_ascii_digit())
            || !sec_tok.bytes().all(|b| b.is_ascii_digit())
            || !cs_tok.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let Ok(mins) = min_tok.parse::<u32>() else {
            continue;
        };
        let Ok(secs) = sec_tok.parse::<u32>() else {
            continue;
        };
        let Ok(centis) = cs_tok.parse::<u32>() else {
            continue;
        };
        if mins <= 10 && secs < 60 && centis < 100 {
            return Some(f64::from(mins * 60 + secs) + centis_fraction(centis, cs_tok.len()));
        }
    }

    // Tier 4: Isolated 6-digit contiguous `MMSSCC` token (e.g. `"005479"` -> `00:54:79` = `54.79s`)
    // when OCR drops both colons and merges all 6 digits together.
    let mut idx = 0;
    while idx < len {
        if !chars[idx].is_ascii_digit() {
            idx += 1;
            continue;
        }
        let start = idx;
        while idx < len && chars[idx].is_ascii_digit() {
            idx += 1;
        }
        let end = idx;
        if end - start == 6 {
            let left_boundary = start == 0 || !chars[start - 1].is_ascii_alphanumeric();
            let right_boundary = end == len || !chars[end].is_ascii_alphanumeric();
            if left_boundary && right_boundary {
                if let (Some(mins), Some(secs), Some(centis)) = (
                    parse_ascii_u32_slice(&chars[start..start + 2]),
                    parse_ascii_u32_slice(&chars[start + 2..start + 4]),
                    parse_ascii_u32_slice(&chars[start + 4..start + 6]),
                ) {
                    if mins <= 5 && secs < 60 && centis < 100 {
                        return Some(f64::from(mins * 60 + secs) + f64::from(centis) / 100.0);
                    }
                }
            }
        }
    }

    None
}

/// Maximum plausible Whimpering Wastes score accepted by OCR parsing.
/// Higher values (e.g. 6-digit combat damage numbers bleeding into the ROI) are ignored.
const MAX_PLAUSIBLE_WHIWA_SCORE: u32 = 50_000;

#[inline]
const fn is_whiwa_thousands_sep(ch: char) -> bool {
    matches!(ch, ',' | '.' | ' ' | '\u{00A0}' | '\u{202F}')
}

#[inline]
const fn is_whiwa_score_glyph(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, 'O' | 'o' | 'Q' | 'I' | 'l' | '|' | 'S' | 'B')
}

/// Normalizes common OCR digit confusions inside numeric score tokens:
/// `O`/`o`/`Q` -> `'0'`, `I`/`l`/`|` -> `'1'`, `S` -> `'5'` (when adjacent to digits),
/// and `B` -> `'8'` (when embedded in a numeric token).
fn normalize_whiwa_score_ocr(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let len = chars.len();
    let mut out = chars.clone();
    let mut i = 0;

    while i < len {
        if !(chars[i].is_ascii_alphanumeric() || chars[i] == '|') {
            i += 1;
            continue;
        }

        let start = i;
        let mut only_score_glyphs = true;
        let mut has_digit = false;
        let mut has_fixable = false;

        while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '|') {
            let ch = chars[i];
            if ch.is_ascii_digit() {
                has_digit = true;
            } else if is_whiwa_score_glyph(ch) {
                has_fixable = true;
            } else {
                only_score_glyphs = false;
            }
            i += 1;
        }
        let end = i;

        if !only_score_glyphs || !has_fixable {
            continue;
        }

        // Also normalize a 3-glyph thousands group directly following `<digit><sep>`
        // (e.g. `"2,OOO"` -> `"2,000"`) or a leading 1..=2 glyph group right before
        // `,`/`.'` + 3 score glyphs (e.g. `"l,450"` -> `"1,450"`).
        let after_digit_sep = (end - start) == 3
            && start >= 2
            && is_whiwa_thousands_sep(chars[start - 1])
            && chars[start - 2].is_ascii_digit();
        let before_sep_thousands = (1..=2).contains(&(end - start))
            && end + 3 < len
            && matches!(chars[end], ',' | '.')
            && is_whiwa_score_glyph(chars[end + 1])
            && is_whiwa_score_glyph(chars[end + 2])
            && is_whiwa_score_glyph(chars[end + 3])
            && (end + 4 >= len || !chars[end + 4].is_ascii_alphanumeric());

        if !(has_digit || after_digit_sep || before_sep_thousands) {
            continue;
        }

        for idx in start..end {
            let ch = chars[idx];
            match ch {
                'O' | 'o' | 'Q' => out[idx] = '0',
                'I' | 'l' | '|' => out[idx] = '1',
                'B' if has_digit => out[idx] = '8',
                'S' => {
                    let prev_is_digit = idx > start && chars[idx - 1].is_ascii_digit();
                    let next_is_digit = idx + 1 < end && chars[idx + 1].is_ascii_digit();
                    let is_trailing_seconds_suffix = idx + 1 == end && prev_is_digit;
                    if !is_trailing_seconds_suffix && (prev_is_digit || next_is_digit) {
                        out[idx] = '5';
                    }
                }
                _ => {}
            }
        }
    }

    out.into_iter().collect()
}

/// Extracts a Whimpering Wastes integer score from OCR text, tolerating common OCR digit
/// confusions (`O`/`o`/`Q` -> `0`, `I`/`l`/`|` -> `1`, `S` -> `5` adjacent to digits,
/// `B` -> `8` inside numeric tokens) and thousands separators (`,`, `.`, spaces), while
/// ignoring implausible combat damage spikes above `50_000`.
#[must_use]
pub fn parse_whiwa_score(ocr_text: &str) -> Option<u32> {
    let lower = ocr_text.to_ascii_lowercase();
    if lower.contains("at least")
        || lower.contains("tower")
        || lower.contains("floor")
        || lower.contains("clear the challenge")
    {
        return None;
    }

    let normalized = normalize_whiwa_score_ocr(ocr_text);
    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut best: Option<u32> = None;

    while i < len {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }

        let start = i;
        let mut digits = String::new();
        while i < len && chars[i].is_ascii_digit() {
            digits.push(chars[i]);
            i += 1;
        }

        // Skip wave-fraction tokens like `1/4` or `2 / 4` (e.g. `"Waves: 1/4"`) so wave counters
        // never override `"Total Points: 0"` or masquerade as scores.
        let mut prev_non_space = start;
        while prev_non_space > 0 && is_timer_horizontal_space(chars[prev_non_space - 1]) {
            prev_non_space -= 1;
        }
        let after_slash = prev_non_space > 0 && chars[prev_non_space - 1] == '/';

        let mut next_non_space = i;
        while next_non_space < len && is_timer_horizontal_space(chars[next_non_space]) {
            next_non_space += 1;
        }
        let before_slash = next_non_space < len && chars[next_non_space] == '/';

        if after_slash || before_slash {
            continue;
        }

        // Reject duration tokens immediately followed (no space) by `'s'` or `'S'` (e.g. `"120s"`, `"180s"`).
        if i < len && matches!(chars[i], 's' | 'S') {
            continue;
        }

        // Merge grouped thousands segments separated by ',', '.', or a single space/NBSP
        // followed by exactly 3 digits (not immediately followed by a 4th digit).
        while i < len {
            let sep = chars[i];
            if is_whiwa_thousands_sep(sep)
                && i + 3 < len
                && chars[i + 1].is_ascii_digit()
                && chars[i + 2].is_ascii_digit()
                && chars[i + 3].is_ascii_digit()
                && (i + 4 >= len || !chars[i + 4].is_ascii_digit())
            {
                digits.push(chars[i + 1]);
                digits.push(chars[i + 2]);
                digits.push(chars[i + 3]);
                i += 4;
            } else {
                break;
            }
        }

        // Reject grouped numeric tokens immediately followed by `'s'` or `'S'`.
        if i < len && matches!(chars[i], 's' | 'S') {
            continue;
        }

        if let Ok(value) = digits.parse::<u32>() {
            if value <= MAX_PLAUSIBLE_WHIWA_SCORE {
                best = Some(best.map_or(value, |cur| cur.max(value)));
            }
        }
    }

    best
}

/// Alias for [`parse_whiwa_score`] provided for callers referencing `parse_whiwa_score_text`.
#[inline]
#[must_use]
pub fn parse_whiwa_score_text(raw: &str) -> Option<u32> {
    parse_whiwa_score(raw)
}

/// Runs multi-pass high-contrast B&W + raw fallback OCR on the Whimpering Wastes score ROI,
/// returning `(parsed_score, trimmed_raw_ocr_text)`.
#[must_use]
pub fn extract_whiwa_score_with_debug(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
) -> (Option<u32>, Option<String>) {
    let Ok((w, h, rgba)) = crop_roi_rgba(frame, roi) else {
        return (None, None);
    };

    let trim_non_empty = |opt: &Option<String>| {
        opt.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };

    // Pass 1: WhiWa Gold + White HUD score binarization (keeps gold score digits & white labels,
    // strips blue/teal/magenta combat VFX).
    let pass1_text = threshold_whiwa_score_to_bw_padded(w, h, &rgba, frame.timestamp_ms)
        .ok()
        .and_then(|bw_frame| ocr.read_text(&bw_frame).ok());
    let pass1_trimmed = trim_non_empty(&pass1_text);
    if let Some(parsed) = pass1_text.as_deref().and_then(parse_whiwa_score) {
        return (Some(parsed), pass1_trimmed);
    }

    // Pass 2: Broader bright-text luminance threshold for dimmer or gold-tinted HUD digits.
    let pass2_text = threshold_bright_text_to_bw_padded(w, h, &rgba, 155, 24, frame.timestamp_ms)
        .ok()
        .and_then(|bw_frame| ocr.read_text(&bw_frame).ok());
    let pass2_trimmed = trim_non_empty(&pass2_text);
    if let Some(parsed) = pass2_text.as_deref().and_then(parse_whiwa_score) {
        return (Some(parsed), pass2_trimmed);
    }

    // Pass 3: Raw RGBA crop fallback.
    let pass3_text = Frame::try_new(frame.timestamp_ms, w, h, rgba)
        .ok()
        .and_then(|crop| ocr.read_text(&crop).ok());
    let pass3_trimmed = trim_non_empty(&pass3_text);
    if let Some(parsed) = pass3_text.as_deref().and_then(parse_whiwa_score) {
        return (Some(parsed), pass3_trimmed);
    }

    (None, pass1_trimmed.or(pass2_trimmed).or(pass3_trimmed))
}

/// Runs all normalized ROI analyzers (and optional mode-aware OCR on `stage_timer` and
/// `whiwa_score`) to produce a ready-to-ingest [`FrameTelemetrySample`] along with the trimmed
/// raw timer OCR text for live diagnostics.
///
/// When `mode == Some(EndgameMode::Toa)`, Whimpering Wastes score OCR is skipped completely
/// (`whiwa_score = None`) so Tower of Adversity objective text can never leak as phantom points.
#[must_use]
pub fn extract_telemetry_sample_for_mode(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
    mode: Option<EndgameMode>,
) -> (FrameTelemetrySample, Option<String>) {
    let (boss_hp_pct, hp_conf) = measure_boss_hp_pct(frame, profile.boss_hp_bar);
    let (active_slot, slot_conf) = detect_active_slot(frame, profile);

    let (timer_remaining_secs, raw_timer_ocr, whiwa_score) = if let Some(engine) = ocr {
        let (timer, raw_timer) = if let Ok((w, h, rgba)) = crop_roi_rgba(frame, profile.stage_timer)
        {
            let trim_non_empty = |opt: &Option<String>| {
                opt.as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };

            // Pass 1: Color-filtered HUD timer binarization (strips colored combat damage numbers).
            let pass1_text =
                threshold_hud_timer_to_bw_padded(w, h, &rgba, 185, 55, 24, frame.timestamp_ms)
                    .ok()
                    .and_then(|bw_frame| engine.read_text(&bw_frame).ok());
            let pass1_trimmed = trim_non_empty(&pass1_text);

            if let Some(parsed) = pass1_text.as_deref().and_then(parse_timer_text) {
                (Some(parsed), pass1_trimmed)
            } else {
                // Pass 2: WhiWa cyan-only binarizer (strips white "Countdown" label and bright
                // water/foam backgrounds, leaving only crisp cyan countdown digits).
                let pass2_text =
                    threshold_whiwa_cyan_timer_to_bw_padded(w, h, &rgba, 24, frame.timestamp_ms)
                        .ok()
                        .and_then(|bw_frame| engine.read_text(&bw_frame).ok());
                let pass2_trimmed = trim_non_empty(&pass2_text);

                if let Some(parsed) = pass2_text.as_deref().and_then(parse_timer_text) {
                    (Some(parsed), pass2_trimmed)
                } else {
                    // Pass 3: Soft anti-aliased WhiWa cyan + urgent red (< 30s) timer preprocessor.
                    let pass3_text =
                        preprocess_whiwa_soft_timer_for_ocr(w, h, &rgba, 24, frame.timestamp_ms)
                            .ok()
                            .and_then(|soft_frame| engine.read_text(&soft_frame).ok());
                    let pass3_trimmed = trim_non_empty(&pass3_text);

                    if let Some(parsed) = pass3_text.as_deref().and_then(parse_timer_text) {
                        (Some(parsed), pass3_trimmed)
                    } else {
                        // Pass 4: Broader luminance threshold for dimmer/shaded screens.
                        let pass4_text = threshold_bright_text_to_bw_padded(
                            w,
                            h,
                            &rgba,
                            155,
                            24,
                            frame.timestamp_ms,
                        )
                        .ok()
                        .and_then(|bw_frame| engine.read_text(&bw_frame).ok());
                        let pass4_trimmed = trim_non_empty(&pass4_text);

                        if let Some(parsed) = pass4_text.as_deref().and_then(parse_timer_text) {
                            (Some(parsed), pass4_trimmed)
                        } else {
                            // Pass 5: Raw RGBA crop fallback.
                            let pass5_text = Frame::try_new(frame.timestamp_ms, w, h, rgba)
                                .ok()
                                .and_then(|crop| engine.read_text(&crop).ok());
                            let pass5_trimmed = trim_non_empty(&pass5_text);

                            if let Some(parsed) = pass5_text.as_deref().and_then(parse_timer_text) {
                                (Some(parsed), pass5_trimmed)
                            } else {
                                (
                                    None,
                                    pass1_trimmed
                                        .or(pass2_trimmed)
                                        .or(pass3_trimmed)
                                        .or(pass4_trimmed)
                                        .or(pass5_trimmed),
                                )
                            }
                        }
                    }
                }
            }
        } else {
            (None, None)
        };

        let score = if mode == Some(EndgameMode::Toa) {
            None
        } else {
            extract_whiwa_score_with_debug(frame, profile.whiwa_score, engine).0
        };

        (timer, raw_timer, score)
    } else {
        (None, None, None)
    };

    let base_confidence = match (boss_hp_pct, active_slot) {
        (Some(_), Some(_)) => 0.7 * hp_conf + 0.3 * slot_conf,
        (Some(_), None) => hp_conf,
        (None, Some(_)) if timer_remaining_secs.is_some() || whiwa_score.is_some() => {
            slot_conf.max((0.6 * slot_conf + 0.35).min(0.95))
        }
        (None, Some(_)) => slot_conf,
        (None, None) => hp_conf.max(slot_conf),
    };
    let confidence = if timer_remaining_secs.is_some() || whiwa_score.is_some() {
        base_confidence.max(0.75)
    } else {
        base_confidence
    }
    .clamp(0.0, 1.0);

    let combat_active =
        boss_hp_pct.is_some() || timer_remaining_secs.is_some() || whiwa_score.is_some();
    let concerto_pct = if combat_active {
        measure_concerto_pct(frame, profile.concerto_gauge).0
    } else {
        None
    };

    (
        FrameTelemetrySample {
            timestamp_ms: frame.timestamp_ms,
            boss_hp_pct,
            timer_remaining_secs,
            active_slot,
            concerto_pct,
            whiwa_score,
            confidence,
        },
        raw_timer_ocr,
    )
}

/// Runs all normalized ROI analyzers (and optional OCR on `stage_timer` and `whiwa_score`)
/// to produce a ready-to-ingest [`FrameTelemetrySample`] along with the trimmed raw timer
/// OCR text for live diagnostics.
#[must_use]
pub fn extract_telemetry_sample_with_debug(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
) -> (FrameTelemetrySample, Option<String>) {
    extract_telemetry_sample_for_mode(frame, profile, ocr, None)
}

/// Runs all normalized ROI analyzers (and optional OCR on `stage_timer` and `whiwa_score`)
/// to produce a ready-to-ingest [`FrameTelemetrySample`].
#[must_use]
pub fn extract_telemetry_sample(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
) -> FrameTelemetrySample {
    extract_telemetry_sample_with_debug(frame, profile, ocr).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{StubOcrEngine, SyntheticHudBuilder};

    #[test]
    fn normalized_rect_to_pixel_bounds_validates_and_clamps() {
        let rect = NormalizedRect {
            x: 0.25,
            y: 0.5,
            w: 0.5,
            h: 0.25,
        };
        assert_eq!(rect.to_pixel_bounds(1920, 1080), Ok((480, 540, 960, 270)));

        // Overflowing w/h beyond 1.0 clamps cleanly to frame edge.
        let edge_rect = NormalizedRect {
            x: 0.9,
            y: 0.9,
            w: 0.5,
            h: 0.5,
        };
        assert_eq!(edge_rect.to_pixel_bounds(100, 100), Ok((90, 90, 10, 10)));

        // Tiny rect still guarantees >= 1x1 pixel output.
        let tiny_rect = NormalizedRect {
            x: 0.5,
            y: 0.5,
            w: 0.0001,
            h: 0.0001,
        };
        assert_eq!(tiny_rect.to_pixel_bounds(100, 100), Ok((50, 50, 1, 1)));

        // Invalid coordinates or dimensions return InvalidFrame.
        assert!(NormalizedRect {
            x: -0.1,
            y: 0.0,
            w: 0.5,
            h: 0.5
        }
        .to_pixel_bounds(100, 100)
        .is_err());
        assert!(NormalizedRect {
            x: 1.0,
            y: 0.0,
            w: 0.5,
            h: 0.5
        }
        .to_pixel_bounds(100, 100)
        .is_err());
        assert!(NormalizedRect {
            x: 0.1,
            y: 0.1,
            w: 0.0,
            h: 0.5
        }
        .to_pixel_bounds(100, 100)
        .is_err());
        assert!(rect.to_pixel_bounds(0, 100).is_err());
    }

    #[test]
    fn calibration_profiles_have_valid_rois_and_serde_roundtrip() {
        for profile in [
            HudCalibrationProfile::default_16_9(),
            HudCalibrationProfile::default_21_9(),
        ] {
            for roi in [
                profile.boss_hp_bar,
                profile.stage_timer,
                profile.slot_1_indicator,
                profile.slot_2_indicator,
                profile.slot_3_indicator,
                profile.concerto_gauge,
                profile.whiwa_score,
                profile.echo_details_panel,
                profile.resonator_panel,
                profile.pause_modal,
            ] {
                assert!(roi.to_pixel_bounds(1920, 1080).is_ok());
            }

            let json = serde_json::to_string(&profile).expect("serialize profile");
            let decoded: HudCalibrationProfile =
                serde_json::from_str(&json).expect("deserialize profile");
            assert_eq!(decoded, profile);
        }
    }

    #[test]
    fn measure_boss_hp_pct_tracks_target_percentages_accurately() {
        let profile = HudCalibrationProfile::default_16_9();

        for target_pct in [100.0, 62.0, 15.0, 0.0] {
            let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
                .boss_hp_pct(target_pct)
                .build()
                .expect("synthetic frame");

            let (measured, confidence) = measure_boss_hp_pct(&frame, profile.boss_hp_bar);
            let measured_pct = measured.expect("should detect HP percentage");
            assert!(
                (measured_pct - target_pct).abs() <= 1.5,
                "target {target_pct}%, measured {measured_pct}%"
            );
            assert!(
                confidence >= 0.75,
                "expected high confidence for {target_pct}%, got {confidence}"
            );
        }
    }

    #[test]
    fn measure_boss_hp_pct_supports_shield_overlay_and_spark_gap() {
        let profile = HudCalibrationProfile::default_16_9();
        let shield_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .boss_hp_shield_pct(50.0)
            .build()
            .expect("synthetic shield frame");

        let (measured, confidence) = measure_boss_hp_pct(&shield_frame, profile.boss_hp_bar);
        let measured_pct = measured.expect("shield bar should be detected");
        assert!((measured_pct - 50.0).abs() <= 1.5);
        assert!(confidence >= 0.75);

        // Inject a 2px dark spark gap near 30% inside a 62% filled HP bar and confirm
        // the scanner bridges the gap without truncating HP early.
        let base = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .boss_hp_pct(62.0)
            .build()
            .expect("base frame");
        let (x0, y0, w, h) = profile
            .boss_hp_bar
            .to_pixel_bounds(1280, 720)
            .expect("bounds");
        let mut rgba = base.into_rgba();
        let gap_x = x0 + (w * 30 / 100);
        for py in y0..(y0 + h) {
            for px in gap_x..(gap_x + 2) {
                let idx = (py as usize * 1280 + px as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[24, 24, 28, 255]);
            }
        }
        let gapped = Frame::try_new(0, 1280, 720, rgba).expect("gapped frame");
        let (gapped_pct, gapped_conf) = measure_boss_hp_pct(&gapped, profile.boss_hp_bar);
        assert!(
            gapped_pct.is_some_and(|v| (v - 62.0).abs() <= 1.5),
            "expected ~62% across 2px spark gap, got {gapped_pct:?}"
        );
        assert!(gapped_conf >= 0.75);
    }

    #[test]
    fn measure_boss_hp_pct_reports_low_confidence_on_bright_loading_screen() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .background([242, 245, 250, 255])
            .build()
            .expect("bright loading screen");

        let (measured, confidence) = measure_boss_hp_pct(&frame, profile.boss_hp_bar);
        assert_eq!(measured, None);
        assert!(
            confidence < 0.4,
            "loading screen confidence must be < 0.4, got {confidence}"
        );

        let sample = extract_telemetry_sample(&frame, &profile, None);
        assert_eq!(sample.boss_hp_pct, None);
        assert_eq!(sample.active_slot, None);
        assert!(sample.confidence < 0.4);
    }

    #[test]
    fn detect_active_slot_identifies_slots_1_2_3_and_rejects_ambiguous_equal_slots() {
        let profile = HudCalibrationProfile::default_16_9();

        for expected_slot in [1u8, 2, 3] {
            let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
                .active_slot(expected_slot)
                .build()
                .expect("slot frame");
            let (slot, confidence) = detect_active_slot(&frame, &profile);
            assert_eq!(slot, Some(expected_slot));
            assert!(
                confidence >= 0.8,
                "expected high confidence for slot {expected_slot}, got {confidence}"
            );
        }

        let equal_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .equal_slots([110, 110, 110, 255])
            .build()
            .expect("equal slots frame");
        let (slot, confidence) = detect_active_slot(&equal_frame, &profile);
        assert_eq!(slot, None);
        assert!(confidence < 0.4);
    }

    #[test]
    fn detect_frame_change_distinguishes_identical_and_changed_echo_panels() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame_a = SyntheticHudBuilder::new(640, 360, profile.clone())
            .fill_rect(profile.echo_details_panel, [30, 35, 45, 255])
            .build()
            .expect("frame A");
        let frame_a_copy = frame_a.clone();

        let same_delta =
            detect_frame_change(&frame_a, &frame_a_copy, profile.echo_details_panel).expect("diff");
        assert_eq!(same_delta, 0.0);

        let frame_b = SyntheticHudBuilder::new(640, 360, profile.clone())
            .fill_rect(profile.echo_details_panel, [220, 210, 195, 255])
            .build()
            .expect("frame B");

        let changed_delta =
            detect_frame_change(&frame_a, &frame_b, profile.echo_details_panel).expect("diff");
        assert!(
            changed_delta > 0.6,
            "expected large delta on Echo panel change, got {changed_delta}"
        );

        let different_size = SyntheticHudBuilder::new(320, 180, profile.clone())
            .build()
            .expect("small frame");
        assert!(
            detect_frame_change(&frame_a, &different_size, profile.echo_details_panel).is_err()
        );
    }

    #[test]
    fn parse_timer_text_parses_valid_timers_and_rejects_invalid_seconds() {
        assert_eq!(parse_timer_text("02:45"), Some(165.0));
        assert_eq!(parse_timer_text("4:12"), Some(252.0));
        assert_eq!(parse_timer_text("4:00"), Some(240.0));
        assert_eq!(parse_timer_text("Time 01:59"), Some(119.0));
        assert_eq!(parse_timer_text("00:08 remaining"), Some(8.0));
        assert_eq!(parse_timer_text("01:75"), None);
        assert_eq!(parse_timer_text("01:60"), None);
        assert_eq!(parse_timer_text("no timer here"), None);

        // Real ToA & WhiWa `MM:SS:CC` countdown format (including spaced WinRT OCR output & noise).
        assert!(
            parse_timer_text("04:52:03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04:52:03"
        );
        assert!(
            parse_timer_text("04: 52: 03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04: 52: 03"
        );
        assert!(
            parse_timer_text("01 : 20 : 05").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for 01 : 20 : 05"
        );
        assert!(
            parse_timer_text("O4:52:03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for O4:52:03"
        );
        assert!(
            parse_timer_text("04.52.03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04.52.03"
        );
        assert!(
            parse_timer_text("04;52;03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04;52;03"
        );
        assert!(
            parse_timer_text("Countdown\n01:20:05").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for Countdown\\n01:20:05"
        );
        assert!(
            parse_timer_text("Countdown 01:20:05").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for Countdown 01:20:05"
        );
        assert_eq!(parse_timer_text("12.34"), None);
        assert_eq!(parse_timer_text("04;52"), None);
        assert_eq!(parse_timer_text("04:52:100"), None);
        assert_eq!(parse_timer_text("04: 52: 100"), None);
        assert_eq!(parse_timer_text("04:60:05"), None);
        assert_eq!(parse_timer_text("04: 60: 05"), None);
    }

    #[test]
    fn detect_pause_modal_distinguishes_white_leave_dialog_from_combat_frame() {
        let profile = HudCalibrationProfile::default_16_9();

        let combat_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .boss_hp_pct(74.0)
            .active_slot(1)
            .build()
            .expect("combat frame");
        assert!(!detect_pause_modal(&combat_frame, profile.pause_modal));

        // Bright saturated gold/yellow combat VFX should NOT trigger white modal detection.
        let vfx_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .fill_rect(profile.pause_modal, [245, 225, 110, 255])
            .build()
            .expect("yellow vfx frame");
        assert!(!detect_pause_modal(&vfx_frame, profile.pause_modal));

        // Real WuWa Leave / Exit Confirmation modal is a bright near-white centered panel.
        let modal_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .fill_rect(profile.pause_modal, [244, 245, 248, 255])
            .build()
            .expect("pause modal frame");
        assert!(detect_pause_modal(&modal_frame, profile.pause_modal));
    }

    #[test]
    fn parse_whiwa_score_handles_commas_spaces_and_labels() {
        assert_eq!(parse_whiwa_score("4,250"), Some(4250));
        assert_eq!(parse_whiwa_score("4 250"), Some(4250));
        assert_eq!(parse_whiwa_score("Score: 12,340 pts"), Some(12340));
        assert_eq!(parse_whiwa_score("Wave 3  Score 4,250"), Some(4250));
        assert_eq!(parse_whiwa_score("850"), Some(850));
        assert_eq!(parse_whiwa_score("0"), Some(0));
        assert_eq!(parse_whiwa_score("no score"), None);
    }

    #[test]
    fn crop_roi_rgba_produces_exact_dimensions_and_extract_telemetry_sample_end_to_end() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(12_500)
            .boss_hp_pct(62.0)
            .active_slot(2)
            .build()
            .expect("hud frame");

        let (cw, ch, bytes) = crop_roi_rgba(&frame, profile.stage_timer).expect("crop stage timer");
        let (_, _, exp_w, exp_h) = profile
            .stage_timer
            .to_pixel_bounds(1280, 720)
            .expect("bounds");
        assert_eq!((cw, ch), (exp_w, exp_h));
        assert_eq!(bytes.len(), (cw * ch * 4) as usize);

        let (_, _, timer_w, timer_h) = profile
            .stage_timer
            .to_pixel_bounds(1280, 720)
            .expect("timer bounds");
        let ocr = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == timer_w && crop.height() == timer_h {
                Ok("Time 02:45".to_string())
            } else {
                Ok("Score 4,250".to_string())
            }
        });

        let sample = extract_telemetry_sample(&frame, &profile, Some(&ocr));
        assert_eq!(sample.timestamp_ms, 12_500);
        assert!(sample
            .boss_hp_pct
            .is_some_and(|hp| (hp - 62.0).abs() <= 1.5));
        assert_eq!(sample.active_slot, Some(2));
        assert_eq!(sample.timer_remaining_secs, Some(165.0));
        assert_eq!(sample.whiwa_score, Some(4250));
        assert!(sample.confidence >= 0.85);
    }

    #[test]
    fn extract_telemetry_sample_preserves_confident_active_slot_without_boss_bar_or_ocr() {
        let profile = HudCalibrationProfile::default_16_9();
        // Neutral mid-gray background (no boss HP bar detected), with a modest highlight
        // margin on slot 1 (slot_conf in ~0.55..0.60, previously pushed < 0.50 by * 0.8).
        let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(4_200)
            .background([110, 110, 110, 255])
            .fill_rect(profile.slot_1_indicator, [150, 150, 150, 255])
            .fill_rect(profile.slot_2_indicator, [120, 120, 120, 255])
            .fill_rect(profile.slot_3_indicator, [120, 120, 120, 255])
            .build()
            .expect("slot-only frame");

        let (raw_slot, raw_slot_conf) = detect_active_slot(&frame, &profile);
        assert_eq!(raw_slot, Some(1));
        assert!(
            (0.50..0.65).contains(&raw_slot_conf),
            "expected borderline-confident slot_conf in 0.50..0.65, got {raw_slot_conf}"
        );

        let sample = extract_telemetry_sample(&frame, &profile, None);
        assert_eq!(sample.boss_hp_pct, None);
        assert_eq!(sample.active_slot, Some(1));
        assert!(
            sample.confidence >= 0.50,
            "slot-only confident sample must stay >= 0.50, got {}",
            sample.confidence
        );
    }

    #[test]
    fn extract_telemetry_sample_timer_only_frame_yields_high_confidence() {
        let profile = HudCalibrationProfile::default_16_9();
        // Neutral mid-gray mob-wave frame with no boss HP bar and equal slot highlights.
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(9_000)
            .background([120, 120, 120, 255])
            .equal_slots([120, 120, 120, 255])
            .build()
            .expect("timer-only mob-wave frame");

        let (_, _, timer_w, timer_h) = profile
            .stage_timer
            .to_pixel_bounds(1280, 720)
            .expect("timer bounds");
        let ocr = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == timer_w && crop.height() == timer_h {
                Ok("04: 52: 03".to_string())
            } else {
                Ok(String::new())
            }
        });

        let sample = extract_telemetry_sample(&frame, &profile, Some(&ocr));
        assert_eq!(sample.boss_hp_pct, None);
        assert_eq!(sample.active_slot, None);
        assert!(
            sample
                .timer_remaining_secs
                .is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected parsed timer 292.03, got {:?}",
            sample.timer_remaining_secs
        );
        assert!(
            sample.confidence >= 0.75,
            "timer-only frame must have confidence >= 0.75, got {}",
            sample.confidence
        );
    }

    #[test]
    fn threshold_bright_text_to_bw_padded_isolates_bright_digits_and_adds_white_border() {
        // 3x2 RGBA image:
        // (0,0) dark pill background [30, 32, 38, 255] -> luma ~32 < 170 -> white
        // (1,0) bright white digit   [245, 248, 250, 255] -> luma ~248 >= 170 -> black
        // (2,0) pink damage number   [255, 80, 150, 255] -> luma ~122 < 170 -> white
        // (0,1) bright cyan digit    [140, 235, 255, 255] -> luma ~216 >= 170 -> black
        // (1,1) mid-gray noise       [120, 120, 120, 255] -> luma 120 < 170 -> white
        // (2,1) pure white           [255, 255, 255, 255] -> luma 255 >= 170 -> black
        let rgba: Vec<u8> = vec![
            30, 32, 38, 255, 245, 248, 250, 255, 255, 80, 150, 255, // row 0
            140, 235, 255, 255, 120, 120, 120, 255, 255, 255, 255, 255, // row 1
        ];

        let border = 4;
        let out = threshold_bright_text_to_bw_padded(3, 2, &rgba, 170, border, 1_234)
            .expect("bw padded frame");
        assert_eq!(out.timestamp_ms, 1_234);
        assert_eq!(out.width(), 3 + 2 * border);
        assert_eq!(out.height(), 2 + 2 * border);

        let pixel_at = |x: u32, y: u32| -> [u8; 4] {
            let idx = (y as usize * out.width() as usize + x as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        // Border corners must be pure white.
        assert_eq!(pixel_at(0, 0), [255, 255, 255, 255]);
        assert_eq!(
            pixel_at(out.width() - 1, out.height() - 1),
            [255, 255, 255, 255]
        );

        // Inner pixels offset by border.
        assert_eq!(pixel_at(border, border), [255, 255, 255, 255]); // dark pill -> white
        assert_eq!(pixel_at(border + 1, border), [0, 0, 0, 255]); // white digit -> black
        assert_eq!(pixel_at(border + 2, border), [255, 255, 255, 255]); // pink dmg -> white
        assert_eq!(pixel_at(border, border + 1), [0, 0, 0, 255]); // cyan digit -> black
        assert_eq!(pixel_at(border + 1, border + 1), [255, 255, 255, 255]); // mid-gray -> white
        assert_eq!(pixel_at(border + 2, border + 1), [0, 0, 0, 255]); // pure white -> black

        // Invalid dimensions/buffer length rejected cleanly.
        assert!(threshold_bright_text_to_bw_padded(0, 2, &[], 170, 4, 0).is_err());
        assert!(threshold_bright_text_to_bw_padded(3, 2, &[0; 8], 170, 4, 0).is_err());
    }

    #[test]
    fn parse_timer_text_supports_single_centisecond_digit_and_space_separated_mm_ss_cc() {
        assert!(
            parse_timer_text("04:52:3").is_some_and(|v| (v - 292.3).abs() < 1e-9),
            "expected 292.3 for 04:52:3, got {:?}",
            parse_timer_text("04:52:3")
        );
        assert!(
            parse_timer_text("04:52:03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04:52:03, got {:?}",
            parse_timer_text("04:52:03")
        );
        assert!(
            parse_timer_text("04 52 03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for 04 52 03, got {:?}",
            parse_timer_text("04 52 03")
        );
        assert!(
            parse_timer_text("04 52 3").is_some_and(|v| (v - 292.3).abs() < 1e-9),
            "expected 292.3 for 04 52 3, got {:?}",
            parse_timer_text("04 52 3")
        );
        assert!(
            parse_timer_text("Time 10 05 99").is_some_and(|v| (v - 605.99).abs() < 1e-9),
            "expected 605.99 for Time 10 05 99"
        );
        // Reject out-of-range space-separated groups (mins > 10, secs >= 60, centis >= 100).
        assert_eq!(parse_timer_text("11 52 03"), None);
        assert_eq!(parse_timer_text("04 60 03"), None);
        assert_eq!(parse_timer_text("04 52 100"), None);
    }

    #[test]
    fn extract_telemetry_sample_with_debug_uses_bw_padded_crop_first_and_returns_raw_timer_ocr() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(7_500)
            .build()
            .expect("frame");

        let (_, _, timer_w, timer_h) = profile
            .stage_timer
            .to_pixel_bounds(1280, 720)
            .expect("timer bounds");

        // Stub only returns a timer when given the B&W padded frame (width + 48, height + 48).
        let ocr = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
                Ok("  04 52 03 \n".to_string())
            } else {
                Ok(String::new())
            }
        });

        let (sample, raw_ocr) = extract_telemetry_sample_with_debug(&frame, &profile, Some(&ocr));
        assert!(sample
            .timer_remaining_secs
            .is_some_and(|v| (v - 292.03).abs() < 1e-9));
        assert_eq!(raw_ocr.as_deref(), Some("04 52 03"));
    }

    #[test]
    fn preprocess_dark_panel_for_ocr_inverts_bright_text_and_clears_dark_background() {
        // 3x1 RGBA: dark translucent panel, mid-dark shadow, bright white UI text
        let rgba: Vec<u8> = vec![
            35, 38, 45, 255, // dark panel background (luma ~38 <= 85) -> white (255)
            75, 78, 82, 255, // translucent panel bg (luma ~78 <= 85) -> white (255)
            225, 228, 232, 255, // bright light text (luma ~228 >= 215) -> black (0)
        ];

        let border = 8;
        let out = preprocess_dark_panel_for_ocr(3, 1, &rgba, border, 999)
            .expect("dark panel preprocessed frame");
        assert_eq!(out.timestamp_ms, 999);
        assert_eq!(out.width(), 3 + 2 * border);
        assert_eq!(out.height(), 1 + 2 * border);

        let pixel_at = |x: u32, y: u32| -> [u8; 4] {
            let idx = (y as usize * out.width() as usize + x as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        // White border preserved
        assert_eq!(pixel_at(0, 0), [255, 255, 255, 255]);
        assert_eq!(
            pixel_at(out.width() - 1, out.height() - 1),
            [255, 255, 255, 255]
        );

        // Dark backgrounds become clean white (>= 240)
        assert!(pixel_at(border, border)[0] >= 240);
        assert!(pixel_at(border + 1, border)[0] >= 240);

        // Bright text becomes crisp dark ink (<= 30)
        assert!(pixel_at(border + 2, border)[0] <= 30);

        // Invalid dimensions rejected cleanly
        assert!(preprocess_dark_panel_for_ocr(0, 1, &[], 8, 0).is_err());
        assert!(preprocess_dark_panel_for_ocr(3, 1, &[0; 4], 8, 0).is_err());
    }

    #[test]
    fn threshold_hud_timer_to_bw_padded_keeps_white_and_whiwa_cyan_while_rejecting_damage_numbers()
    {
        // 5x1 RGBA:
        // (0,0) pure white ToA digit     (245, 245, 245) -> black ink
        // (1,0) WhiWa cyan-white digit   (165, 240, 255) -> black ink
        // (2,0) magenta damage number    (235,  65, 130) -> white (rejected!)
        // (3,0) bright yellow/gold flash (255, 235,  90) -> white (rejected!)
        // (4,0) bright pink crit number  (255, 175, 220) -> white (rejected!)
        let rgba: Vec<u8> = vec![
            245, 245, 245, 255, // ToA white
            165, 240, 255, 255, // WhiWa cyan-white
            235, 65, 130, 255, // magenta damage number
            255, 235, 90, 255, // yellow/gold flash
            255, 175, 220, 255, // bright pink damage number
        ];

        let border = 4;
        let out = threshold_hud_timer_to_bw_padded(5, 1, &rgba, 185, 55, border, 321)
            .expect("hud timer filtered frame");
        assert_eq!(out.width(), 5 + 2 * border);
        assert_eq!(out.height(), 1 + 2 * border);

        let pixel_at = |x: u32, y: u32| -> [u8; 4] {
            let idx = (y as usize * out.width() as usize + x as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        assert_eq!(pixel_at(border, border), [0, 0, 0, 255]); // white ToA digit kept
        assert_eq!(pixel_at(border + 1, border), [0, 0, 0, 255]); // cyan WhiWa digit kept
        assert_eq!(pixel_at(border + 2, border), [255, 255, 255, 255]); // magenta rejected
        assert_eq!(pixel_at(border + 3, border), [255, 255, 255, 255]); // yellow rejected
        assert_eq!(pixel_at(border + 4, border), [255, 255, 255, 255]); // bright pink rejected
    }

    #[test]
    fn parse_timer_text_handles_mixed_dropped_colons_commas_and_one_glyph_confusions() {
        assert!(
            parse_timer_text("04 52:03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for '04 52:03', got {:?}",
            parse_timer_text("04 52:03")
        );
        assert!(
            parse_timer_text("04:52 03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for '04:52 03', got {:?}",
            parse_timer_text("04:52 03")
        );
        assert!(
            parse_timer_text("0l:20:05").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for '0l:20:05', got {:?}",
            parse_timer_text("0l:20:05")
        );
        assert!(
            parse_timer_text("0I:20:|5").is_some_and(|v| (v - 80.15).abs() < 1e-9),
            "expected 80.15 for '0I:20:|5', got {:?}",
            parse_timer_text("0I:20:|5")
        );
        assert!(
            parse_timer_text("04,52,03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for '04,52,03', got {:?}",
            parse_timer_text("04,52,03")
        );
        assert!(
            parse_timer_text("04:52,03").is_some_and(|v| (v - 292.03).abs() < 1e-9),
            "expected 292.03 for '04:52,03', got {:?}",
            parse_timer_text("04:52,03")
        );
        // Comma-only 2-part decimal should still be rejected
        assert_eq!(parse_timer_text("12,34"), None);
    }

    #[test]
    fn parse_whiwa_score_text_hardens_ocr_confusions_separators_and_rejects_damage_spikes() {
        assert_eq!(parse_whiwa_score_text("2,450"), Some(2_450));
        assert_eq!(parse_whiwa_score_text("2 450"), Some(2_450));
        assert_eq!(parse_whiwa_score_text("2.450"), Some(2_450));
        assert_eq!(parse_whiwa_score_text("245O"), Some(2_450));
        assert_eq!(parse_whiwa_score_text("2,45Q"), Some(2_450));
        assert_eq!(parse_whiwa_score_text("2,OOO"), Some(2_000));
        assert_eq!(parse_whiwa_score_text("Score: 3,120"), Some(3_120));
        assert_eq!(parse_whiwa_score_text("l,450"), Some(1_450));
        assert_eq!(parse_whiwa_score_text("I|20"), Some(1_120));
        assert_eq!(parse_whiwa_score_text("2S40"), Some(2_540));
        assert_eq!(parse_whiwa_score_text("2B50"), Some(2_850));

        // Reject 6-digit combat damage numbers bleeding into the WhiWa score crop (> 50_000).
        assert_eq!(parse_whiwa_score_text("124580"), None);
        assert_eq!(parse_whiwa_score_text("124,580"), None);
        // When both a 6-digit damage hit and a valid score appear, ignore the spike and keep the score.
        assert_eq!(parse_whiwa_score_text("124580  Score: 3,120"), Some(3_120));
        // Non-numeric words containing S/B/O/I must not turn into phantom scores.
        assert_eq!(parse_whiwa_score_text("Grade S BOSS"), None);
    }

    #[test]
    fn extract_whiwa_score_with_debug_prefers_bw_padded_crop_and_falls_back_to_raw() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(9_500)
            .build()
            .expect("frame");

        let (_, _, score_w, score_h) = profile
            .whiwa_score
            .to_pixel_bounds(1280, 720)
            .expect("whiwa bounds");

        // Stub returns score only on the B&W padded crop (width + 48, height + 48).
        let ocr_bw = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == score_w + 48 && crop.height() == score_h + 48 {
                Ok("  Score: 2,45O \n".to_string())
            } else {
                Ok(String::new())
            }
        });
        let (parsed_bw, raw_bw) =
            extract_whiwa_score_with_debug(&frame, profile.whiwa_score, &ocr_bw);
        assert_eq!(parsed_bw, Some(2_450));
        assert_eq!(raw_bw.as_deref(), Some("Score: 2,45O"));

        // Stub returns score only on the raw RGBA crop -> verifies raw fallback.
        let ocr_raw = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == score_w && crop.height() == score_h {
                Ok("3 120".to_string())
            } else {
                Ok(String::new())
            }
        });
        let (parsed_raw, raw_text) =
            extract_whiwa_score_with_debug(&frame, profile.whiwa_score, &ocr_raw);
        assert_eq!(parsed_raw, Some(3_120));
        assert_eq!(raw_text.as_deref(), Some("3 120"));
    }

    #[test]
    fn threshold_whiwa_score_to_bw_padded_keeps_gold_and_white_while_rejecting_vfx_and_water() {
        // 5x1 RGBA:
        // (0,0) bright WuWa gold score digit (240, 210,  80) -> black ink
        // (1,0) bright white label pixel     (245, 245, 245) -> black ink
        // (2,0) magenta combat VFX           (240,  60, 180) -> white (rejected)
        // (3,0) blue arena water             ( 40, 120, 170) -> white (rejected)
        // (4,0) teal combat VFX              ( 35, 205, 215) -> white (rejected)
        let rgba: Vec<u8> = vec![
            240, 210, 80, 255, // gold score
            245, 245, 245, 255, // white label
            240, 60, 180, 255, // magenta VFX
            40, 120, 170, 255, // blue water
            35, 205, 215, 255, // teal VFX
        ];

        let border = 24u32;
        let out = threshold_whiwa_score_to_bw_padded(5, 1, &rgba, 777)
            .expect("whiwa gold+white bw padded frame");
        assert_eq!(out.timestamp_ms, 777);
        assert_eq!(out.width(), 5 + 2 * border);
        assert_eq!(out.height(), 1 + 2 * border);

        let pixel_at = |x: u32, y: u32| -> [u8; 4] {
            let idx = (y as usize * out.width() as usize + x as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        // White padding border preserved
        assert_eq!(pixel_at(0, 0), [255, 255, 255, 255]);
        assert_eq!(
            pixel_at(out.width() - 1, out.height() - 1),
            [255, 255, 255, 255]
        );

        // Inner pixels offset by 24px border
        assert_eq!(pixel_at(border, border), [0, 0, 0, 255]); // gold kept
        assert_eq!(pixel_at(border + 1, border), [0, 0, 0, 255]); // white kept
        assert_eq!(pixel_at(border + 2, border), [255, 255, 255, 255]); // magenta rejected
        assert_eq!(pixel_at(border + 3, border), [255, 255, 255, 255]); // blue water rejected
        assert_eq!(pixel_at(border + 4, border), [255, 255, 255, 255]); // teal VFX rejected

        // Invalid dimensions / buffer lengths rejected cleanly
        assert!(threshold_whiwa_score_to_bw_padded(0, 1, &[], 0).is_err());
        assert!(threshold_whiwa_score_to_bw_padded(5, 1, &[0; 8], 0).is_err());
    }

    #[test]
    fn parse_timer_text_handles_whiwa_countdown_label_mm_ss_cc_and_mm_ss_while_rejecting_bare_scores(
    ) {
        assert!(
            parse_timer_text("Countdown\n01:20:05").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for Countdown\\n01:20:05"
        );
        assert!(
            parse_timer_text("Countdown\n01:20").is_some_and(|v| (v - 80.0).abs() < 1e-9),
            "expected 80.0 for Countdown\\n01:20"
        );
        assert!(
            parse_timer_text("01:20").is_some_and(|v| (v - 80.0).abs() < 1e-9),
            "expected 80.0 for 01:20"
        );
        assert!(
            parse_timer_text("02:00").is_some_and(|v| (v - 120.0).abs() < 1e-9),
            "expected 120.0 for 02:00"
        );
        assert!(
            parse_timer_text("04:58:09").is_some_and(|v| (v - 298.09).abs() < 1e-9),
            "expected 298.09 for 04:58:09"
        );
        assert_eq!(parse_timer_text("Total Points: 50"), None);
        assert_eq!(parse_timer_text("50"), None);
        assert_eq!(parse_timer_text("1420"), None);
    }

    /// Synthesizes a realistic Wuthering Waves circular Concerto Energy gauge inside
    /// `profile.concerto_gauge` with an elemental center emblem, dark inner gap, optional
    /// 4 white cardinal tick marks, and a counter-clockwise outer ring filled from 3 o'clock
    /// (`3 -> 12 -> 9 -> 6 -> 3 o'clock`) to `fill_pct` (`0.0..=100.0`).
    fn synthesize_concerto_frame(
        width: u32,
        height: u32,
        profile: &HudCalibrationProfile,
        bg_rgba: [u8; 4],
        left_half_bg: Option<[u8; 4]>,
        element_rgba: [u8; 4],
        fill_pct: f64,
    ) -> Frame {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        for py in 0..height {
            for px in 0..width {
                let color = match left_half_bg {
                    Some(left_col) if px < width / 2 => left_col,
                    _ => bg_rgba,
                };
                let idx = (py as usize * width as usize + px as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&color);
            }
        }

        let (x0, y0, cw, ch) = profile
            .concerto_gauge
            .to_pixel_bounds(width, height)
            .expect("concerto bounds");
        let cx = f64::from(x0) + f64::from(cw) * 0.5;
        let cy = f64::from(y0) + f64::from(ch) * 0.5;
        let rad = f64::from(cw.min(ch)) * 0.5;
        let fill_angle = (fill_pct.clamp(0.0, 100.0) / 100.0) * std::f64::consts::TAU;

        for py in y0..(y0 + ch) {
            let dy = f64::from(py) + 0.5 - cy;
            for px in x0..(x0 + cw) {
                let dx = f64::from(px) + 0.5 - cx;
                let dist = dx.hypot(dy);
                let idx = (py as usize * width as usize + px as usize) * 4;

                if dist <= 0.40 * rad {
                    // Elemental emblem inside center disk (ring-shaped swirl stroke + core).
                    if dist <= 0.14 * rad || (dist >= 0.24 * rad && dist <= 0.39 * rad) {
                        rgba[idx..idx + 4].copy_from_slice(&element_rgba);
                    } else {
                        rgba[idx..idx + 4].copy_from_slice(&[34, 38, 44, 255]);
                    }
                } else if dist >= 0.46 * rad && dist <= 0.57 * rad {
                    // Dark neutral gap between elemental icon and outer Concerto ring.
                    rgba[idx..idx + 4].copy_from_slice(&[42, 46, 50, 255]);
                } else if dist >= 0.58 * rad && dist <= 0.72 * rad {
                    let mut angle = (-dy).atan2(dx);
                    if angle < 0.0 {
                        angle += std::f64::consts::TAU;
                    }
                    // Thin white cardinal ticks at 3/12/9/6 o'clock (~2 degrees half-width).
                    let near_tick = [
                        0.0,
                        std::f64::consts::FRAC_PI_2,
                        std::f64::consts::PI,
                        3.0 * std::f64::consts::FRAC_PI_2,
                    ]
                    .iter()
                    .any(|&t| {
                        (angle - t).abs() < 0.035 || (std::f64::consts::TAU - angle).abs() < 0.035
                    });

                    if near_tick {
                        rgba[idx..idx + 4].copy_from_slice(&[235, 238, 242, 255]);
                    } else if fill_pct > 0.0 && angle <= fill_angle {
                        rgba[idx..idx + 4].copy_from_slice(&element_rgba);
                    } else {
                        // Unfilled translucent neutral track.
                        rgba[idx..idx + 4].copy_from_slice(&[98, 106, 110, 255]);
                    }
                }
            }
        }

        Frame::try_new(1_000, width, height, rgba).expect("concerto synthetic frame")
    }

    #[test]
    fn golden_crownless_boss_hp_gradient_and_dark_menu_negative_cases() {
        let profile = HudCalibrationProfile::default_16_9();
        let (w, h) = (1024u32, 577u32);
        let (x0, y0, bw, bh) = profile
            .boss_hp_bar
            .to_pixel_bounds(w, h)
            .expect("boss hp bounds");

        // 1. Real Crownless orange-to-crimson gradient at 100% over teal ToA arena backdrop.
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [92, 140, 132, 255];
        }
        for py in y0..(y0 + bh) {
            for cx in 0..bw {
                let t = f64::from(cx) / f64::from(bw.max(1));
                let r = (255.0 - 3.0 * t).round() as u8;
                let g = (171.0 - 122.0 * t).round() as u8;
                let b = (64.0 - 47.0 * t).round() as u8;
                let idx = (py as usize * w as usize + (x0 + cx) as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        let crownless = Frame::try_new(0, w, h, rgba).expect("crownless frame");
        let (hp, conf) = measure_boss_hp_pct(&crownless, profile.boss_hp_bar);
        assert!(
            hp.is_some_and(|v| (98.0..=100.0).contains(&v)),
            "expected Crownless gradient HP in 98..=100%, got {hp:?}"
        );
        assert!(conf >= 0.90, "expected high confidence >= 0.90, got {conf}");

        // 2. Real uniform dark menus (Weapon / Echo / Token Overview / dimmed Leave backdrop)
        // must NEVER false-positive as Boss HP = 0.0%!
        for dark_bg in [
            [24, 27, 35, 255], // Resonator Weapon dark sky
            [23, 38, 67, 255], // Dimmed WhiWa Leave modal backdrop
            [29, 19, 42, 255], // WhiWa Waters Details dark purple header
            [8, 8, 10, 255],   // Token Overview black header
        ] {
            let menu_frame = SyntheticHudBuilder::new(w, h, profile.clone())
                .background(dark_bg)
                .build()
                .expect("dark menu frame");
            let (menu_hp, menu_conf) = measure_boss_hp_pct(&menu_frame, profile.boss_hp_bar);
            assert_eq!(
                menu_hp, None,
                "dark menu {dark_bg:?} must not false-positive as 0% boss HP"
            );
            assert!(
                menu_conf <= 0.35,
                "dark menu confidence must stay <= 0.35, got {menu_conf}"
            );
        }
    }

    #[test]
    fn golden_whiwa_gold_score_lavender_splash_rejection_and_wave_fraction_filtering() {
        // Real measured WhiWa pixel colors:
        // (0,0) Gold score '50'                (238, 220, 140) -> black ink
        // (1,0) White label 'Total Points:'    (205, 215, 212) -> black ink
        // (2,0) Pale lavender water splash VFX (200, 212, 226) -> white (rejected!)
        // (3,0) Magenta '5424' damage spam     (242,  62, 165) -> white (rejected!)
        // (4,0) Dark blue WhiWa water          ( 28,  72, 118) -> white (rejected!)
        let rgba: Vec<u8> = vec![
            238, 220, 140, 255, // gold '50'
            205, 215, 212, 255, // white 'Total Points:'
            200, 212, 226, 255, // pale lavender water splash
            242, 62, 165, 255, // magenta 5424 damage spam
            28, 72, 118, 255, // arena water
        ];
        let border = 24u32;
        let out = threshold_whiwa_score_to_bw_padded(5, 1, &rgba, 500).expect("whiwa bw");
        let pixel_at = |x: u32| -> [u8; 4] {
            let idx = (border as usize * out.width() as usize + (border + x) as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        assert_eq!(pixel_at(0), [0, 0, 0, 255]); // gold '50' kept
        assert_eq!(pixel_at(1), [0, 0, 0, 255]); // white 'Total Points:' kept
        assert_eq!(pixel_at(2), [255, 255, 255, 255]); // pale lavender splash rejected
        assert_eq!(pixel_at(3), [255, 255, 255, 255]); // magenta 5424 rejected
        assert_eq!(pixel_at(4), [255, 255, 255, 255]); // dark water rejected

        // Wave fractions like `Waves: 1/4` must never masquerade as a WhiWa score.
        assert_eq!(parse_whiwa_score("Total Points: 0\nWaves: 1/4"), Some(0));
        assert_eq!(parse_whiwa_score("Total Points: 50\nWaves: 1/4"), Some(50));
        assert_eq!(parse_whiwa_score("Waves: 1/4"), None);
        assert_eq!(parse_whiwa_score("Waves: 2 / 4"), None);
    }

    #[test]
    fn golden_real_keycap_badge_active_slot_detection_handles_all_three_slots() {
        let profile = HudCalibrationProfile::default_16_9();
        let (w, h) = (1920u32, 1080u32);

        for expected_active in [1u8, 2, 3] {
            // Paint realistic mid-tone character portraits with similar luminance across all 3
            // slots, and render crisp white keycap badges on the TWO off-field slots only.
            let mut builder = SyntheticHudBuilder::new(w, h, profile.clone())
                .background([40, 65, 92, 255])
                .fill_rect(profile.slot_1_indicator, [110, 112, 118, 255])
                .fill_rect(profile.slot_2_indicator, [115, 118, 122, 255])
                .fill_rect(profile.slot_3_indicator, [112, 116, 120, 255]);

            for (slot_id, slot_roi) in [
                (1u8, profile.slot_1_indicator),
                (2u8, profile.slot_2_indicator),
                (3u8, profile.slot_3_indicator),
            ] {
                if slot_id != expected_active {
                    let badge = NormalizedRect {
                        x: slot_roi.x + slot_roi.w * 0.04,
                        y: slot_roi.y + slot_roi.h * 0.16,
                        w: slot_roi.w * 0.17,
                        h: slot_roi.h * 0.22,
                    };
                    builder = builder.fill_rect(badge, [242, 244, 248, 255]);
                }
            }

            let frame = builder.build().expect("keycap slot frame");
            let (detected, conf) = detect_active_slot(&frame, &profile);
            assert_eq!(
                detected,
                Some(expected_active),
                "expected active slot {expected_active} from keycap absence"
            );
            assert!(
                conf >= 0.80,
                "expected high confidence >= 0.80 for slot {expected_active}, got {conf}"
            );
        }
    }

    #[test]
    fn golden_concerto_gauge_tracks_0_25_50_100_pct_across_elements_and_rejects_menus() {
        let profile = HudCalibrationProfile::default_16_9();
        let havoc_magenta = [227, 75, 165, 255];
        let fusion_orange = [235, 120, 55, 255];

        // 0% Fusion (like real ToA Crownless opening frame at 1024x577).
        let f0 = synthesize_concerto_frame(
            1024,
            577,
            &profile,
            [64, 72, 76, 255],
            None,
            fusion_orange,
            0.0,
        );
        let (p0, c0) = measure_concerto_pct(&f0, profile.concerto_gauge);
        assert_eq!(p0, Some(0.0));
        assert!(c0 >= 0.70, "expected >= 0.70 conf at 0%, got {c0}");

        // 25% Havoc with bright yellow arena floor stripe behind left half (like real ToA mob frame).
        let f25 = synthesize_concerto_frame(
            1920,
            1080,
            &profile,
            [78, 86, 90, 255],
            Some([205, 180, 95, 255]),
            havoc_magenta,
            25.0,
        );
        let (p25, c25) = measure_concerto_pct(&f25, profile.concerto_gauge);
        assert!(
            p25.is_some_and(|v| (v - 25.0).abs() <= 4.0),
            "expected ~25% Havoc over yellow floor, got {p25:?}"
        );
        assert!(c25 >= 0.75, "expected >= 0.75 conf at 25%, got {c25}");

        // 50% Havoc.
        let f50 = synthesize_concerto_frame(
            1920,
            1080,
            &profile,
            [40, 70, 95, 255],
            None,
            havoc_magenta,
            50.0,
        );
        let (p50, c50) = measure_concerto_pct(&f50, profile.concerto_gauge);
        assert!(
            p50.is_some_and(|v| (v - 50.0).abs() <= 4.0),
            "expected ~50% Havoc, got {p50:?}"
        );
        assert!(c50 >= 0.75);

        // 100% Havoc (like real WhiWa First Half with full Concerto Energy).
        let f100 = synthesize_concerto_frame(
            1920,
            1080,
            &profile,
            [36, 68, 92, 255],
            None,
            havoc_magenta,
            100.0,
        );
        let (p100, c100) = measure_concerto_pct(&f100, profile.concerto_gauge);
        assert_eq!(p100, Some(100.0));
        assert!(c100 >= 0.80);

        // Negative cases: flat colored menu / character dress / dark screen must return None!
        for flat_bg in [
            [148, 195, 213, 255], // uniform bright cyan menu background
            [137, 41, 57, 255],   // uniform red character dress
            [24, 28, 36, 255],    // dark Echo menu
        ] {
            let menu = SyntheticHudBuilder::new(1024, 577, profile.clone())
                .background(flat_bg)
                .build()
                .expect("flat menu");
            let (mp, mc) = measure_concerto_pct(&menu, profile.concerto_gauge);
            assert_eq!(mp, None, "flat menu {flat_bg:?} must not trigger concerto");
            assert!(mc <= 0.30);
        }

        // End-to-end wiring: `extract_telemetry_sample` populates `concerto_pct` ONLY when
        // combat is active (e.g. timer or boss HP present), and leaves it `None` otherwise.
        let sample_idle = extract_telemetry_sample(&f100, &profile, None);
        assert_eq!(
            sample_idle.concerto_pct, None,
            "concerto must stay None when neither boss HP, timer, nor WhiWa score is active"
        );

        let ocr_timer = StubOcrEngine::fixed("Countdown\n01:20:05");
        let sample_combat = extract_telemetry_sample(&f100, &profile, Some(&ocr_timer));
        assert!(sample_combat
            .timer_remaining_secs
            .is_some_and(|v| (v - 80.05).abs() < 1e-9));
        assert_eq!(sample_combat.concerto_pct, Some(100.0));

        // 75% Aero (counter-clockwise from 3 -> 12 -> 9 -> 6 o'clock).
        let aero_teal = [65, 225, 185, 255];
        let f75 = synthesize_concerto_frame(
            1920,
            1080,
            &profile,
            [45, 52, 58, 255],
            None,
            aero_teal,
            75.0,
        );
        let (p75, c75) = measure_concerto_pct(&f75, profile.concerto_gauge);
        assert!(
            p75.is_some_and(|v| (v - 75.0).abs() <= 4.0),
            "expected ~75% counter-clockwise Aero Concerto, got {p75:?}"
        );
        assert!(c75 >= 0.75);
    }

    #[test]
    fn threshold_whiwa_cyan_timer_isolates_cyan_digits_and_strips_white_label_and_foam() {
        // 5x1 RGBA:
        // (0,0) WhiWa cyan digit       (140, 228, 245) -> black ink
        // (1,0) White "Countdown" text (248, 248, 248) -> white (stripped!)
        // (2,0) Bright white-blue foam (215, 225, 228) -> white (b < r + 15 -> stripped!)
        // (3,0) Dark arena water       ( 35, 120, 175) -> white (stripped!)
        // (4,0) Bright magenta crit    (240,  80, 180) -> white (stripped!)
        let rgba: Vec<u8> = vec![
            140, 228, 245, 255, // WhiWa cyan digit
            248, 248, 248, 255, // White label
            215, 225, 228, 255, // Pale foam
            35, 120, 175, 255, // Dark water
            240, 80, 180, 255, // Magenta crit
        ];

        let border = 6u32;
        let out = threshold_whiwa_cyan_timer_to_bw_padded(5, 1, &rgba, border, 4_321)
            .expect("cyan timer bw frame");
        assert_eq!(out.timestamp_ms, 4_321);
        assert_eq!(out.width(), 5 + 2 * border);
        assert_eq!(out.height(), 1 + 2 * border);

        let pixel_at = |x: u32| -> [u8; 4] {
            let idx = (border as usize * out.width() as usize + (border + x) as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };

        assert_eq!(pixel_at(0), [0, 0, 0, 255]); // cyan digit kept
        assert_eq!(pixel_at(1), [255, 255, 255, 255]); // white label stripped
        assert_eq!(pixel_at(2), [255, 255, 255, 255]); // pale foam stripped
        assert_eq!(pixel_at(3), [255, 255, 255, 255]); // dark water stripped
        assert_eq!(pixel_at(4), [255, 255, 255, 255]); // magenta crit stripped

        assert!(threshold_whiwa_cyan_timer_to_bw_padded(0, 1, &[], 6, 0).is_err());
        assert!(threshold_whiwa_cyan_timer_to_bw_padded(5, 1, &[0; 8], 6, 0).is_err());
    }

    #[test]
    fn extract_telemetry_sample_with_debug_uses_whiwa_cyan_pass_2_when_pass_1_fails() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(8_000)
            .build()
            .expect("frame");

        // Pass 1 (hud_timer) returns garbage from bright foam; Pass 2 (whiwa_cyan) returns timer.
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let ocr = StubOcrEngine::with_fn(move |_| {
            let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                Ok("Countdown noise".to_string())
            } else if n == 1 {
                Ok("00:54:79".to_string())
            } else {
                Ok(String::new())
            }
        });

        let (sample, raw_ocr) = extract_telemetry_sample_with_debug(&frame, &profile, Some(&ocr));
        assert!(sample
            .timer_remaining_secs
            .is_some_and(|v| (v - 54.79).abs() < 1e-9));
        assert_eq!(raw_ocr.as_deref(), Some("00:54:79"));
    }

    #[test]
    fn measure_boss_hp_pct_bridges_white_hit_flash_supports_gold_orange_and_rejects_golden_wall() {
        let profile = HudCalibrationProfile::default_16_9();
        let (w, h) = (1920u32, 1080u32);
        let (x0, y0, bw, bh) = profile
            .boss_hp_bar
            .to_pixel_bounds(w, h)
            .expect("boss hp bounds");

        // 1. Dragon of Dirge 88% HP with golden-orange -> crimson fill AND a 24px white hit-flash
        // sheen crossing the bar around 35% width.
        let base = SyntheticHudBuilder::new(w, h, profile.clone())
            .boss_hp_pct(88.0)
            .build()
            .expect("88% base");
        let mut rgba = base.into_rgba();
        let fill_end = ((f64::from(bw) * 0.88).round() as u32).min(bw);
        for py in y0..(y0 + bh) {
            for cx in 0..fill_end {
                let t = f64::from(cx) / f64::from(bw.max(1));
                let r = (232.0 - 10.0 * t).round() as u8;
                let g = (165.0 - 115.0 * t).round() as u8;
                let b = (62.0 - 30.0 * t).round() as u8;
                let idx = (py as usize * w as usize + (x0 + cx) as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        // Inject a 24px translucent white hit-flash sheen around 35% of bar width.
        let sheen_start = x0 + (bw * 35 / 100);
        for py in y0..(y0 + bh) {
            for px in sheen_start..(sheen_start + 24) {
                let idx = (py as usize * w as usize + px as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[242, 238, 234, 255]);
            }
        }
        let flashed = Frame::try_new(0, w, h, rgba).expect("flashed frame");
        let (hp_flashed, conf_flashed) = measure_boss_hp_pct(&flashed, profile.boss_hp_bar);
        assert!(
            hp_flashed.is_some_and(|v| (v - 88.0).abs() <= 2.0),
            "expected ~88% across white hit-flash sheen, got {hp_flashed:?}"
        );
        assert!(conf_flashed >= 0.70);

        // 2. Low-HP 15% pure warm golden-orange fill (left side of WuWa gradient).
        let low_base = SyntheticHudBuilder::new(w, h, profile.clone())
            .boss_hp_pct(15.0)
            .build()
            .expect("15% base");
        let mut low_rgba = low_base.into_rgba();
        let low_end = ((f64::from(bw) * 0.15).round() as u32).min(bw);
        for py in y0..(y0 + bh) {
            for cx in 0..low_end {
                let idx = (py as usize * w as usize + (x0 + cx) as usize) * 4;
                low_rgba[idx..idx + 4].copy_from_slice(&[218, 162, 68, 255]);
            }
        }
        let low_frame = Frame::try_new(0, w, h, low_rgba).expect("low gold-orange frame");
        let (hp_low, conf_low) = measure_boss_hp_pct(&low_frame, profile.boss_hp_bar);
        assert!(
            hp_low.is_some_and(|v| (v - 15.0).abs() <= 1.5),
            "expected ~15% warm golden-orange HP bar, got {hp_low:?}"
        );
        assert!(conf_low >= 0.80);

        // 3. Mob-only ToA floor with uniform golden arena wall/sky covering the top region
        // (no dark empty track and no dark bezel contrast above/below) must return None!
        let golden_wall = SyntheticHudBuilder::new(w, h, profile.clone())
            .background([225, 165, 72, 255])
            .build()
            .expect("golden arena wall");
        let (wall_hp, wall_conf) = measure_boss_hp_pct(&golden_wall, profile.boss_hp_bar);
        assert_eq!(
            wall_hp, None,
            "uniform golden arena wall/sky must not false-positive as 100% boss HP"
        );
        assert!(wall_conf <= 0.35);
    }

    /// Synthesizes a 16:9 Resonance Chain screen frame with optional active gold sidebar star tab
    /// and a 6-element bitmask selecting which of S1..S6 nodes are lit warm gold.
    fn synthesize_resonance_chain_frame(
        width: u32,
        height: u32,
        sidebar_tab_lit: bool,
        lit_nodes: [bool; 6],
    ) -> Frame {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        // Dark starry slate-blue Resonance Chain background.
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [28, 38, 48, 255];
        }

        let gold = [242, 218, 138, 255];
        let unlit_silver = [195, 202, 210, 255];

        if sidebar_tab_lit {
            let tab_roi = NormalizedRect {
                x: 0.030,
                y: 0.655,
                w: 0.020,
                h: 0.040,
            };
            let (tx0, ty0, tw, th) = tab_roi.to_pixel_bounds(width, height).expect("tab bounds");
            for py in ty0..(ty0 + th) {
                let row_base = py as usize * width as usize;
                for px in tx0..(tx0 + tw) {
                    let idx = (row_base + px as usize) * 4;
                    rgba[idx..idx + 4].copy_from_slice(&gold);
                }
            }
        }

        let fw = f64::from(width);
        let fh = f64::from(height);
        let rx = 0.015 * fw;
        let ry = 0.026 * fh;
        for (i, &(nx, ny)) in RESONANCE_CHAIN_NODE_CENTERS_16_9.iter().enumerate() {
            let color = if lit_nodes[i] { gold } else { unlit_silver };
            let cx = nx * fw;
            let cy = ny * fh;
            let x0 = ((cx - rx).floor().max(0.0) as u32).min(width - 1);
            let x1 = ((cx + rx).ceil().max(0.0) as u32).min(width - 1);
            let y0 = ((cy - ry).floor().max(0.0) as u32).min(height - 1);
            let y1 = ((cy + ry).ceil().max(0.0) as u32).min(height - 1);
            for py in y0..=y1 {
                let dy = (f64::from(py) + 0.5 - cy) / ry;
                let row_base = py as usize * width as usize;
                for px in x0..=x1 {
                    let dx = (f64::from(px) + 0.5 - cx) / rx;
                    if dx * dx + dy * dy <= 1.0 {
                        let idx = (row_base + px as usize) * 4;
                        rgba[idx..idx + 4].copy_from_slice(&color);
                    }
                }
            }
        }

        Frame::try_new(0, width, height, rgba).expect("resonance chain synthetic frame")
    }

    #[test]
    fn golden_detect_resonance_chain_sequence_s0_s1_s5_s6_and_non_chain_negatives() {
        let f_s0 = synthesize_resonance_chain_frame(1920, 1080, true, [false; 6]);
        assert_eq!(detect_resonance_chain_sequence(&f_s0), Some(0));

        let f_s1 = synthesize_resonance_chain_frame(
            1920,
            1080,
            true,
            [true, false, false, false, false, false],
        );
        assert_eq!(detect_resonance_chain_sequence(&f_s1), Some(1));

        let f_s5 = synthesize_resonance_chain_frame(
            1920,
            1080,
            true,
            [true, true, true, true, true, false],
        );
        assert_eq!(detect_resonance_chain_sequence(&f_s5), Some(5));

        let f_s6 = synthesize_resonance_chain_frame(1920, 1080, true, [true; 6]);
        assert_eq!(detect_resonance_chain_sequence(&f_s6), Some(6));

        // Non-monotonic nodes (e.g. S1 unlit, S4 lit) must return None!
        let f_non_monotonic = synthesize_resonance_chain_frame(
            1920,
            1080,
            true,
            [false, false, false, true, false, false],
        );
        assert_eq!(detect_resonance_chain_sequence(&f_non_monotonic), None);

        // Missing gold sidebar star tab (e.g. combat / other character menu tab) must return None!
        let f_no_tab = synthesize_resonance_chain_frame(1920, 1080, false, [true; 6]);
        assert_eq!(detect_resonance_chain_sequence(&f_no_tab), None);

        // Combat frame must return None!
        let profile = HudCalibrationProfile::default_16_9();
        let combat = SyntheticHudBuilder::new(1920, 1080, profile.clone())
            .boss_hp_pct(75.0)
            .active_slot(1)
            .build()
            .expect("combat frame");
        assert_eq!(detect_resonance_chain_sequence(&combat), None);

        // Bright golden Echoing Tower combat wall covering the left sidebar must NOT false-positive as S0!
        let golden_arena = SyntheticHudBuilder::new(1920, 1080, profile)
            .background([235, 200, 118, 255])
            .build()
            .expect("golden arena frame");
        assert_eq!(detect_resonance_chain_sequence(&golden_arena), None);
    }

    #[test]
    fn parse_whiwa_score_rejects_toa_objective_cues_and_seconds_suffix_tokens() {
        assert_eq!(
            parse_whiwa_score("Clear the challenge with at least 180s left"),
            None
        );
        assert_eq!(parse_whiwa_score("Hazard Tower 300"), None);
        assert_eq!(parse_whiwa_score("Floor 4 Remaining 150"), None);
        assert_eq!(parse_whiwa_score("120s"), None);
        assert_eq!(parse_whiwa_score("180S"), None);
        assert_eq!(parse_whiwa_score("120s left"), None);
        assert_eq!(parse_whiwa_score("180s  Total Points: 2,450"), Some(2_450));
        assert_eq!(parse_whiwa_score("Total Points: 1,250"), Some(1_250));
    }

    #[test]
    fn extract_telemetry_sample_for_mode_skips_whiwa_score_in_toa() {
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(10_000)
            .boss_hp_pct(70.0)
            .active_slot(1)
            .build()
            .expect("toa frame");

        let (_, _, timer_w, timer_h) = profile
            .stage_timer
            .to_pixel_bounds(1280, 720)
            .expect("timer bounds");
        let ocr = StubOcrEngine::with_fn(move |crop| {
            if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
                Ok("04:12:30".to_string())
            } else {
                Ok("Total Points: 2,450".to_string())
            }
        });

        let (toa_sample, toa_raw) =
            extract_telemetry_sample_for_mode(&frame, &profile, Some(&ocr), Some(EndgameMode::Toa));
        assert_eq!(toa_sample.whiwa_score, None);
        assert!(toa_sample
            .timer_remaining_secs
            .is_some_and(|v| (v - 252.30).abs() < 1e-9));
        assert_eq!(toa_raw.as_deref(), Some("04:12:30"));

        let (whiwa_sample, _) = extract_telemetry_sample_for_mode(
            &frame,
            &profile,
            Some(&ocr),
            Some(EndgameMode::WhiWa),
        );
        assert_eq!(whiwa_sample.whiwa_score, Some(2_450));
    }

    #[test]
    fn parse_timer_text_supports_tier4_contiguous_six_digit_mmsscc_and_soft_timer_preprocess() {
        assert!(
            parse_timer_text("005479").is_some_and(|v| (v - 54.79).abs() < 1e-9),
            "expected 54.79 for 005479, got {:?}",
            parse_timer_text("005479")
        );
        assert!(
            parse_timer_text("Countdown 012005").is_some_and(|v| (v - 80.05).abs() < 1e-9),
            "expected 80.05 for Countdown 012005"
        );
        // Reject out-of-range minutes (> 5), invalid seconds (>= 60), 7+ digits, and non-isolated tokens.
        assert_eq!(parse_timer_text("060000"), None);
        assert_eq!(parse_timer_text("006000"), None);
        assert_eq!(parse_timer_text("0054791"), None);
        assert_eq!(parse_timer_text("abc005479"), None);
        assert_eq!(parse_timer_text("005479s"), None);

        // Soft timer preprocessor isolates bright cyan & urgent red (< 30s) digits while stripping white/water.
        // (0,0) bright cyan core        (140, 230, 245) -> strength=230, ink=220, gray=35
        // (1,0) soft cyan anti-alias    (130, 195, 210) -> strength=195, ink=80,  gray=175
        // (2,0) urgent red digit (<30s) (245,  70,  65) -> r=245, ink=255, gray=0
        // (3,0) soft urgent red edge    (205,  80,  75) -> r=205, ink=100, gray=155
        // (4,0) white "Countdown" label (248, 248, 248) -> stripped (255)
        // (5,0) dark arena water        ( 30, 110, 165) -> stripped (255)
        let rgba: Vec<u8> = vec![
            140, 230, 245, 255, // cyan core
            130, 195, 210, 255, // cyan edge
            245, 70, 65, 255, // urgent red core
            205, 80, 75, 255, // urgent red edge
            248, 248, 248, 255, // white label
            30, 110, 165, 255, // dark water
        ];
        let border = 4u32;
        let out = preprocess_whiwa_soft_timer_for_ocr(6, 1, &rgba, border, 9_001)
            .expect("soft timer preprocess");
        assert_eq!(out.timestamp_ms, 9_001);
        assert_eq!(out.width(), 6 + 2 * border);
        assert_eq!(out.height(), 1 + 2 * border);

        let px = |x: u32| -> [u8; 4] {
            let idx = (border as usize * out.width() as usize + (border + x) as usize) * 4;
            [
                out.rgba()[idx],
                out.rgba()[idx + 1],
                out.rgba()[idx + 2],
                out.rgba()[idx + 3],
            ]
        };
        assert_eq!(px(0), [35, 35, 35, 255]);
        assert_eq!(px(1), [175, 175, 175, 255]);
        assert_eq!(px(2), [0, 0, 0, 255]);
        assert_eq!(px(3), [155, 155, 155, 255]);
        assert_eq!(px(4), [255, 255, 255, 255]);
        assert_eq!(px(5), [255, 255, 255, 255]);

        // Verify pass 3 (soft timer) fires after pass 1 & pass 2 fail in extract_telemetry_sample_for_mode.
        let profile = HudCalibrationProfile::default_16_9();
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(8_500)
            .build()
            .expect("frame");
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let ocr = StubOcrEngine::with_fn(move |_| {
            let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 2 {
                Ok("005479".to_string())
            } else {
                Ok(String::new())
            }
        });
        let (sample, raw) = extract_telemetry_sample_for_mode(
            &frame,
            &profile,
            Some(&ocr),
            Some(EndgameMode::WhiWa),
        );
        assert!(sample
            .timer_remaining_secs
            .is_some_and(|v| (v - 54.79).abs() < 1e-9));
        assert_eq!(raw.as_deref(), Some("005479"));
    }

    #[test]
    fn compose_temporal_min_frame_erases_moving_particles_and_preserves_static_text() {
        // 3x1 pixels across 3 frames:
        // px 0: static white UI text [240, 242, 245] in all 3 frames -> stays [240, 242, 245, 255]
        // px 1: dark panel [30, 34, 40], hit by bright particle [250, 230, 180] on frame 2 -> [30, 34, 40, 255]
        // px 2: dark panel [28, 32, 38], hit by bright particle [220, 240, 255] on frame 0 -> [28, 32, 38, 255]
        let f0 = Frame::try_new(
            100,
            3,
            1,
            vec![240, 242, 245, 255, 30, 34, 40, 255, 220, 240, 255, 255],
        )
        .expect("f0");
        let f1 = Frame::try_new(
            155,
            3,
            1,
            vec![240, 242, 245, 255, 30, 34, 40, 255, 28, 32, 38, 255],
        )
        .expect("f1");
        let f2 = Frame::try_new(
            210,
            3,
            1,
            vec![240, 242, 245, 255, 250, 230, 180, 255, 28, 32, 38, 255],
        )
        .expect("f2");

        let min_frame = compose_temporal_min_frame(&[&f0, &f1, &f2]).expect("temporal min");
        assert_eq!(min_frame.timestamp_ms, 210);
        assert_eq!(min_frame.width(), 3);
        assert_eq!(min_frame.height(), 1);
        assert_eq!(
            min_frame.rgba(),
            &[240, 242, 245, 255, 30, 34, 40, 255, 28, 32, 38, 255]
        );

        // Single frame clones identically.
        let single = compose_temporal_min_frame(&[&f0]).expect("single frame");
        assert_eq!(single, f0);

        // Empty slice and mismatched dimensions return InvalidFrame.
        assert!(compose_temporal_min_frame(&[]).is_err());
        let wrong_size = Frame::try_new(300, 2, 1, vec![0u8; 8]).expect("wrong size");
        assert!(compose_temporal_min_frame(&[&f0, &wrong_size]).is_err());
    }

    #[test]
    fn measure_concerto_pct_reads_94_pct_accurately_without_premature_100_snap() {
        let profile = HudCalibrationProfile::default_16_9();
        let havoc_magenta = [227, 75, 165, 255];

        let f94 = synthesize_concerto_frame(
            1920,
            1080,
            &profile,
            [36, 68, 92, 255],
            None,
            havoc_magenta,
            94.0,
        );
        let (p94, c94) = measure_concerto_pct(&f94, profile.concerto_gauge);
        assert!(
            p94.is_some_and(|v| (90.0..98.5).contains(&v)),
            "expected ~94% Concerto without snapping to 100%, got {p94:?}"
        );
        assert!(c94 >= 0.75);
    }

    /// Synthesizes a 16:9 Forte screen frame with optional active gold 4th sidebar tab,
    /// optional 5th star tab, and a 10-element bitmask selecting which bonus nodes are unlocked.
    fn synthesize_forte_frame(
        width: u32,
        height: u32,
        forte_tab_lit: bool,
        star_tab_lit: bool,
        unlocked_nodes: [bool; 10],
    ) -> Frame {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        // Dark slate Forte background.
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [32, 40, 52, 255];
        }

        let gold = [242, 218, 138, 255];
        let unlocked_bright = [232, 236, 240, 255];
        let locked_dim = [72, 78, 88, 255];

        let paint_rect = |buf: &mut [u8], roi: NormalizedRect, color: [u8; 4]| {
            let (x0, y0, w, h) = roi.to_pixel_bounds(width, height).expect("roi bounds");
            for py in y0..(y0 + h) {
                let row_base = py as usize * width as usize;
                for px in x0..(x0 + w) {
                    let idx = (row_base + px as usize) * 4;
                    buf[idx..idx + 4].copy_from_slice(&color);
                }
            }
        };

        if forte_tab_lit {
            paint_rect(
                &mut rgba,
                NormalizedRect {
                    x: 0.028,
                    y: 0.545,
                    w: 0.020,
                    h: 0.040,
                },
                gold,
            );
        }

        if star_tab_lit {
            paint_rect(
                &mut rgba,
                NormalizedRect {
                    x: 0.030,
                    y: 0.655,
                    w: 0.020,
                    h: 0.040,
                },
                gold,
            );
        }

        let fw = f64::from(width);
        let fh = f64::from(height);
        let rx = 0.0115 * fw;
        let ry = 0.020 * fh;
        for (i, &(nx, ny)) in FORTE_BONUS_NODE_CENTERS_16_9.iter().enumerate() {
            let color = if unlocked_nodes[i] {
                unlocked_bright
            } else {
                locked_dim
            };
            let cx = nx * fw;
            let cy = ny * fh;
            let x0 = ((cx - rx).floor().max(0.0) as u32).min(width - 1);
            let x1 = ((cx + rx).ceil().max(0.0) as u32).min(width - 1);
            let y0 = ((cy - ry).floor().max(0.0) as u32).min(height - 1);
            let y1 = ((cy + ry).ceil().max(0.0) as u32).min(height - 1);
            for py in y0..=y1 {
                let row_base = py as usize * width as usize;
                for px in x0..=x1 {
                    let idx = (row_base + px as usize) * 4;
                    rgba[idx..idx + 4].copy_from_slice(&color);
                }
            }
        }

        Frame::try_new(0, width, height, rgba).expect("forte synthetic frame")
    }

    #[test]
    fn golden_detect_forte_bonus_nodes_0_6_10_and_non_forte_negatives() {
        let f_0 = synthesize_forte_frame(1920, 1080, true, false, [false; 10]);
        assert_eq!(detect_forte_bonus_nodes(&f_0), Some((0, [false; 10])));

        let flags_6 = [
            true, false, true, true, true, true, true, false, false, false,
        ];
        let f_6 = synthesize_forte_frame(1920, 1080, true, false, flags_6);
        assert_eq!(detect_forte_bonus_nodes(&f_6), Some((6, flags_6)));

        let f_10 = synthesize_forte_frame(1920, 1080, true, false, [true; 10]);
        assert_eq!(detect_forte_bonus_nodes(&f_10), Some((10, [true; 10])));

        // Missing Forte gold sidebar tab -> None.
        let f_no_tab = synthesize_forte_frame(1920, 1080, false, false, [true; 10]);
        assert_eq!(detect_forte_bonus_nodes(&f_no_tab), None);

        // Both Forte & Resonance Chain star tabs gold -> None.
        let f_both_tabs = synthesize_forte_frame(1920, 1080, true, true, [true; 10]);
        assert_eq!(detect_forte_bonus_nodes(&f_both_tabs), None);

        // Resonance Chain screen (5th star tab active) must return None.
        let chain_frame = synthesize_resonance_chain_frame(1920, 1080, true, [true; 6]);
        assert_eq!(detect_forte_bonus_nodes(&chain_frame), None);

        // Combat frame & bright golden arena must return None.
        let profile = HudCalibrationProfile::default_16_9();
        let combat = SyntheticHudBuilder::new(1920, 1080, profile.clone())
            .boss_hp_pct(70.0)
            .active_slot(1)
            .build()
            .expect("combat frame");
        assert_eq!(detect_forte_bonus_nodes(&combat), None);

        let golden_arena = SyntheticHudBuilder::new(1920, 1080, profile)
            .background([235, 200, 118, 255])
            .build()
            .expect("golden arena frame");
        assert_eq!(detect_forte_bonus_nodes(&golden_arena), None);
    }

    #[test]
    fn parse_forte_level_text_handles_prefixes_ocr_confusions_fractions_and_rejects_invalid() {
        assert_eq!(parse_forte_level_text("Lv.10"), Some(10));
        assert_eq!(parse_forte_level_text("Lv. 10"), Some(10));
        assert_eq!(parse_forte_level_text("LV.6"), Some(6));
        assert_eq!(parse_forte_level_text("Lv1"), Some(1));
        assert_eq!(parse_forte_level_text("Niv. 8"), Some(8));
        assert_eq!(parse_forte_level_text("Lv.l0"), Some(10));
        assert_eq!(parse_forte_level_text("Lv.I0"), Some(10));
        assert_eq!(parse_forte_level_text("Lv.1O"), Some(10));
        assert_eq!(parse_forte_level_text("Lv.lo"), Some(10));
        assert_eq!(parse_forte_level_text("Lv. l"), Some(1));
        assert_eq!(parse_forte_level_text("Lv. 8/10"), Some(8));
        assert_eq!(parse_forte_level_text("10/10"), Some(10));
        assert_eq!(parse_forte_level_text("6 / 10"), Some(6));
        assert_eq!(parse_forte_level_text("l0/10"), Some(10));
        assert_eq!(parse_forte_level_text("I/10"), Some(1));
        assert_eq!(parse_forte_level_text("9"), Some(9));

        // Bare `/10`, out-of-range, empty, and non-numeric text must return None.
        assert_eq!(parse_forte_level_text("/10"), None);
        assert_eq!(parse_forte_level_text("Lv.0"), None);
        assert_eq!(parse_forte_level_text("Lv.11"), None);
        assert_eq!(parse_forte_level_text("Lv.90"), None);
        assert_eq!(parse_forte_level_text("Basic Attack"), None);
        assert_eq!(parse_forte_level_text(""), None);
    }

    #[test]
    fn extract_forte_screen_with_ocr_reads_levels_with_raw_fallback_and_defaults_unreadable() {
        let flags = [
            true, true, true, true, true, true, false, false, false, false,
        ];
        let frame = synthesize_forte_frame(1920, 1080, true, false, flags);

        let call_idx = std::sync::atomic::AtomicUsize::new(0);
        // Skill 0: preprocessed succeeds ("Lv.10")
        // Skill 1: preprocessed empty -> raw fallback succeeds ("Lv. 8/10")
        // Skill 2: preprocessed succeeds ("Lv.l0")
        // Skill 3: both empty -> defaults to 1
        // Skill 4: preprocessed succeeds ("6/10")
        let ocr = StubOcrEngine::with_fn(move |_| {
            let n = call_idx.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match n {
                0 => Ok("Lv.10".to_string()),
                1 => Ok(String::new()),
                2 => Ok("Lv. 8/10".to_string()),
                3 => Ok("Lv.l0".to_string()),
                4 => Ok("/10".to_string()),
                5 => Ok(String::new()),
                6 => Ok("6/10".to_string()),
                _ => Ok(String::new()),
            }
        });

        let detected =
            extract_forte_screen_with_ocr(&frame, &ocr).expect("forte screen must be detected");
        assert_eq!(detected.skill_levels, [10, 8, 10, 1, 6]);
        assert_eq!(detected.bonus_nodes_unlocked, 6);
        assert_eq!(detected.bonus_node_flags, flags);

        // Non-Forte screen returns None immediately without invoking OCR.
        let non_forte = synthesize_forte_frame(1920, 1080, false, false, [true; 10]);
        let panic_ocr = StubOcrEngine::with_fn(|_| panic!("OCR must not run on non-Forte screen"));
        assert_eq!(extract_forte_screen_with_ocr(&non_forte, &panic_ocr), None);

        // Verify red-channel local-background-adaptive preprocessor isolates white text on tinted bg.
        // 4x7 image: top/bottom 3 rows are tinted background [140, 120, 150], middle row has white text [245, 245, 248].
        let mut rgba = Vec::with_capacity(4 * 7 * 4);
        for y in 0..7 {
            for x in 0..4 {
                if y == 3 && (x == 1 || x == 2) {
                    rgba.extend_from_slice(&[245, 245, 248, 255]);
                } else {
                    rgba.extend_from_slice(&[140, 120, 150, 255]);
                }
            }
        }
        let preproc =
            preprocess_forte_level_crop_for_ocr(4, 7, &rgba, 20, 42).expect("forte preproc");
        assert_eq!(preproc.width(), 44);
        assert_eq!(preproc.height(), 47);
        assert_eq!(preproc.timestamp_ms, 42);
        let px_at = |x: usize, y: usize| -> u8 {
            let idx = ((y + 20) * 44 + (x + 20)) * 4;
            preproc.rgba()[idx]
        };
        assert_eq!(px_at(0, 3), 255, "background pixel must remain white");
        assert_eq!(px_at(1, 3), 0, "white text pixel must become dark ink");
        assert_eq!(px_at(2, 3), 0, "white text pixel must become dark ink");
    }
}
