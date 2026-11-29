//! Pure cross-platform normalized Region of Interest (ROI) computer vision analyzers.
//!
//! Every function in this module operates strictly on in-memory [`Frame`] RGBA8 pixel
//! buffers with zero OS dependencies, enabling deterministic golden tests on Linux and
//! Windows CI alike.

use serde::{Deserialize, Serialize};
use wuwa_domain::telemetry::FrameTelemetrySample;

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

        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.w.is_finite()
            || !self.h.is_finite()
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
                x: 0.30,
                y: 0.065,
                w: 0.40,
                h: 0.022,
            },
            stage_timer: NormalizedRect {
                x: 0.44,
                y: 0.10,
                w: 0.12,
                h: 0.068,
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
                x: 0.365,
                y: 0.895,
                w: 0.045,
                h: 0.075,
            },
            whiwa_score: NormalizedRect {
                x: 0.01,
                y: 0.24,
                w: 0.16,
                h: 0.12,
            },
            echo_details_panel: NormalizedRect {
                x: 0.67,
                y: 0.10,
                w: 0.315,
                h: 0.81,
            },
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
                x: 0.35,
                y: 0.065,
                w: 0.30,
                h: 0.022,
            },
            stage_timer: NormalizedRect {
                x: 0.47,
                y: 0.020,
                w: 0.06,
                h: 0.035,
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
                x: 0.39,
                y: 0.875,
                w: 0.034,
                h: 0.075,
            },
            whiwa_score: NormalizedRect {
                x: 0.02,
                y: 0.12,
                w: 0.095,
                h: 0.055,
            },
            echo_details_panel: NormalizedRect {
                x: 0.72,
                y: 0.14,
                w: 0.24,
                h: 0.72,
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

/// Classification of a single vertical slice inside the boss HP bar ROI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HpColumnKind {
    Filled,
    EmptyTrack,
    Other,
}

/// Returns `true` when an RGB pixel matches Wuthering Waves boss HP fill colors
/// (warm crimson/red/orange health fill or bright gold/yellow shield overlay).
#[inline]
const fn is_hp_fill_pixel(r: u8, g: u8, b: u8) -> bool {
    let warm_red_fill = r > 135 && r > g.saturating_add(35) && r > b.saturating_add(35);
    let shield_overlay_fill = r > 200 && g > 180 && b < 140;
    warm_red_fill || shield_overlay_fill
}

/// Returns `true` when an RGB pixel matches the dark empty boss HP track background.
#[inline]
const fn is_dark_track_pixel(r: u8, g: u8, b: u8) -> bool {
    r < 70 && g < 70 && b < 70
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

    for cx in 0..w_us {
        let px_x = x0 as usize + cx;
        let mut fill_px = 0usize;
        let mut track_px = 0usize;

        for py in band_y0..band_y1 {
            let idx = (py as usize * frame_w + px_x) * 4;
            let r = rgba[idx];
            let g = rgba[idx + 1];
            let b = rgba[idx + 2];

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
        if track_ratio >= 0.70 {
            let confidence = (0.65 + 0.25 * track_ratio).clamp(0.65, 0.90);
            return (Some(0.0), confidence);
        }
        return (None, (track_ratio * 0.4).clamp(0.0, 0.35));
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

    let mut last_filled = start_col;
    let mut gap = 0usize;
    for (cx, &kind) in columns.iter().enumerate().skip(start_col + 1) {
        if kind == HpColumnKind::Filled {
            last_filled = cx;
            gap = 0;
        } else {
            gap += 1;
            if gap > 2 {
                break;
            }
        }
    }

    let filled_span = last_filled + 1;
    let left_filled_count = columns[..filled_span]
        .iter()
        .filter(|&&k| k == HpColumnKind::Filled)
        .count();
    let left_fill_ratio = left_filled_count as f64 / filled_span as f64;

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

/// Detects the currently active on-field character slot (`1..=3`) by comparing highlight
/// luminance across the three slot indicator ROIs.
///
/// Returns `(Some(slot), confidence)` (`confidence` in `0.5..=1.0`) when one slot stands
/// clearly brighter than the runner-up, or `(None, low_confidence)` when all slots look
/// uniform or dark.
#[must_use]
pub fn detect_active_slot(frame: &Frame, profile: &HudCalibrationProfile) -> (Option<u8>, f64) {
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

#[inline]
const fn is_timer_horizontal_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\u{00A0}' | '\u{202F}')
}

#[inline]
const fn is_timer_separator(ch: char) -> bool {
    matches!(ch, ':' | ';' | '.')
}

/// Normalizes OCR `O`/`o` confusions to `'0'` within alphanumeric tokens composed solely of
/// digits and `O`/`o` that contain a digit or sit adjacent to a timer separator (`:`, `;`, `.`).
fn normalize_timer_ocr(ocr_text: &str) -> String {
    let chars: Vec<char> = ocr_text.chars().collect();
    let len = chars.len();
    let mut out = chars.clone();
    let mut i = 0;

    while i < len {
        if !chars[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }

        let start = i;
        let mut only_digits_or_o = true;
        let mut has_digit = false;
        let mut has_o = false;

        while i < len && chars[i].is_ascii_alphanumeric() {
            let ch = chars[i];
            if ch.is_ascii_digit() {
                has_digit = true;
            } else if matches!(ch, 'O' | 'o') {
                has_o = true;
            } else {
                only_digits_or_o = false;
            }
            i += 1;
        }
        let end = i;

        if only_digits_or_o && has_o {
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
                    if matches!(*ch, 'O' | 'o') {
                        *ch = '0';
                    }
                }
            }
        }
    }

    out.into_iter().collect()
}

/// Extracts a `MM:SS:CC` or `MM:SS` countdown timer from OCR text and returns remaining seconds.
///
/// Supports both ToA/WhiWa centisecond timers (e.g. `"04:52:03"`, `"04: 52: 03"`,
/// `"01 : 20 : 05"`, `"O4:52:03"`, `"04.52.03"` → `292.03` / `80.05`) and minute-second timers
/// (`"02:45"` → `165.0`), tolerating optional spaces around separators and `;`/`.` OCR separator
/// confusions in 3-part timers while rejecting out-of-range seconds (`>= 60`) or invalid
/// centiseconds (`>= 100`).
#[must_use]
pub fn parse_timer_text(ocr_text: &str) -> Option<f64> {
    let normalized = normalize_timer_ocr(ocr_text);
    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();

    for (sep1_idx, &sep1) in chars.iter().enumerate() {
        if !is_timer_separator(sep1) {
            continue;
        }

        // Skip optional horizontal whitespace preceding sep1, then collect 1..=2 minute digits.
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

        // Skip the second separator of an already-evaluated `MM:SS:CC` token.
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

        // Skip optional horizontal whitespace following sep1, then collect exactly 2 second digits.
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

        let mins: u32 = chars[min_start..min_end]
            .iter()
            .collect::<String>()
            .parse()
            .ok()?;
        let secs: u32 = chars[sec_start..sec_end]
            .iter()
            .collect::<String>()
            .parse()
            .ok()?;
        if secs >= 60 {
            continue;
        }

        // Check for optional `<sep2> CC` centiseconds segment (`MM:SS:CC` / `MM.SS.CC` / `MM;SS;CC`).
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
            if cs_len > 0 {
                if cs_len != 2 {
                    continue;
                }
                let centis: u32 = chars[cs_start..cs_end]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .ok()?;
                if centis >= 100 {
                    continue;
                }
                return Some(f64::from(mins * 60 + secs) + f64::from(centis) / 100.0);
            }
        }

        // Only accept 2-part `MM:SS` timers with ':' so decimal numbers (e.g. `12.34`) are ignored.
        if sep1 == ':' {
            return Some(f64::from(mins * 60 + secs));
        }
    }

    None
}

/// Extracts a Whimpering Wastes integer score from OCR text, tolerating thousands
/// separators such as commas (`"4,250"`) or spaces (`"4 250"`).
#[must_use]
pub fn parse_whiwa_score(ocr_text: &str) -> Option<u32> {
    let chars: Vec<char> = ocr_text.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut best: Option<u32> = None;

    while i < len {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }

        let mut digits = String::new();
        while i < len && chars[i].is_ascii_digit() {
            digits.push(chars[i]);
            i += 1;
        }

        // Merge grouped thousands segments separated by ',' or a single space/NBSP
        // followed by exactly 3 digits (not immediately followed by a 4th digit).
        while i < len {
            let sep = chars[i];
            if matches!(sep, ',' | ' ' | '\u{00A0}' | '\u{202F}')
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

        if let Ok(value) = digits.parse::<u32>() {
            best = Some(best.map_or(value, |cur| cur.max(value)));
        }
    }

    best
}

/// Runs all normalized ROI analyzers (and optional OCR on `stage_timer` and `whiwa_score`)
/// to produce a ready-to-ingest [`FrameTelemetrySample`].
#[must_use]
pub fn extract_telemetry_sample(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
) -> FrameTelemetrySample {
    let (boss_hp_pct, hp_conf) = measure_boss_hp_pct(frame, profile.boss_hp_bar);
    let (active_slot, slot_conf) = detect_active_slot(frame, profile);

    let (timer_remaining_secs, whiwa_score) = if let Some(engine) = ocr {
        let timer = crop_roi_rgba(frame, profile.stage_timer)
            .ok()
            .and_then(|(w, h, rgba)| Frame::try_new(frame.timestamp_ms, w, h, rgba).ok())
            .and_then(|crop| engine.read_text(&crop).ok())
            .and_then(|text| parse_timer_text(&text));

        let score = crop_roi_rgba(frame, profile.whiwa_score)
            .ok()
            .and_then(|(w, h, rgba)| Frame::try_new(frame.timestamp_ms, w, h, rgba).ok())
            .and_then(|crop| engine.read_text(&crop).ok())
            .and_then(|text| parse_whiwa_score(&text));

        (timer, score)
    } else {
        (None, None)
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

    FrameTelemetrySample {
        timestamp_ms: frame.timestamp_ms,
        boss_hp_pct,
        timer_remaining_secs,
        active_slot,
        concerto_pct: None,
        whiwa_score,
        confidence,
    }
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
        assert!(detect_frame_change(&frame_a, &different_size, profile.echo_details_panel).is_err());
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

        let (cw, ch, bytes) =
            crop_roi_rgba(&frame, profile.stage_timer).expect("crop stage timer");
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
        assert!(sample.boss_hp_pct.is_some_and(|hp| (hp - 62.0).abs() <= 1.5));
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
}
