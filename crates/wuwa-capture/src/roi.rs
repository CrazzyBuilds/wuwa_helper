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

/// Returns a 16:9 normalized ROI covering the Echo title/cost/set header on the Backpack screen
/// while excluding the right-hand Echo portrait art (`x: 0.680, y: 0.100, w: 0.175, h: 0.180`).
#[must_use]
pub const fn echo_backpack_title_roi() -> NormalizedRect {
    NormalizedRect {
        x: 0.680,
        y: 0.100,
        w: 0.175,
        h: 0.180,
    }
}

/// Returns a 16:9 normalized ROI covering the circular Sonata set icon beside `+level` on the
/// right-hand Backpack Echo details panel (`x: 0.717, y: 0.182, w: 0.028, h: 0.030`).
///
/// Empirically calibrated against 1920×1080 and 1919×1079 Backpack Echo captures so it spans both
/// single-digit (`+0`..`+9`, icon center `x ≈ 0.7255`) and two-digit (`+10`..`+25`, icon center
/// `x ≈ 0.7344`) horizontal positions while excluding the `"COST"` row below (`y >= 0.235`).
#[must_use]
pub const fn echo_backpack_sonata_icon_roi() -> NormalizedRect {
    NormalizedRect {
        x: 0.717,
        y: 0.182,
        w: 0.028,
        h: 0.030,
    }
}

/// Canonical color signature for a Wuthering Waves Sonata set circular icon ring.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SonataColorSignature {
    /// Colored ring centered around `center_hue_deg` (`0.0..360.0`) with angular match tolerance
    /// `max_delta_deg`.
    HueRange {
        center_hue_deg: f64,
        max_delta_deg: f64,
    },
    /// Achromatic silver/white ring (`moonlit_clouds`, `lingering_tunes`, `song_of_feathered_trace`).
    NeutralWhite,
}

/// Maps all 36 known Sonata set IDs in `data/v1/sonata_sets.json` to their canonical icon color
/// signature.
fn sonata_color_signature(sonata_id: &str) -> Option<SonataColorSignature> {
    match sonata_id.trim().to_ascii_lowercase().as_str() {
        // Fusion (vivid orange-red; empirically measured ~14.0° on Reminiscence: Denia)
        "molten_rift"
        | "flaming_clawprint"
        | "flamewings_shadow"
        | "trailblazing_star"
        | "lamp_of_nether_road" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 12.0,
            max_delta_deg: 26.0,
        }),
        // Spectro & Shield Gold (warm gold/yellow)
        "celestial_light" | "eternal_radiance" | "rite_of_gilded_revelation" | "crown_of_valor" => {
            Some(SonataColorSignature::HueRange {
                center_hue_deg: 48.0,
                max_delta_deg: 20.0,
            })
        }
        // Healing Leaf Green
        "rejuvenating_glow" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 118.0,
            max_delta_deg: 24.0,
        }),
        // Aero Mint / Teal-Green
        "sierra_gale"
        | "gusts_of_welkin"
        | "windward_pilgrimage"
        | "sound_of_true_name"
        | "heart_of_evils_purge" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 158.0,
            max_delta_deg: 24.0,
        }),
        // Ocean Teal / Turquoise (Tidebreaking Courage)
        "tidebreaking_courage" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 185.0,
            max_delta_deg: 26.0,
        }),
        // Starry Cyan / Light Blue (Halo of Starry Radiance)
        "halo_of_starry_radiance" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 195.0,
            max_delta_deg: 26.0,
        }),
        // Glacio Ice Blue
        "freezing_frost" | "frosty_resolve" | "wishes_of_quiet_snowfall" => {
            Some(SonataColorSignature::HueRange {
                center_hue_deg: 205.0,
                max_delta_deg: 28.0,
            })
        }
        // Azure / Cobalt Blue (Empyrean Anthem)
        "empyrean_anthem" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 215.0,
            max_delta_deg: 28.0,
        }),
        // Royal / Cornflower Blue (empirically measured ~217.2° on Reminiscence: Fenrico)
        "law_of_harmony" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 217.0,
            max_delta_deg: 28.0,
        }),
        // Electro Violet / Purple
        "void_thunder" | "heart_of_sworn_vigil" | "flash_of_electric_reflection" => {
            Some(SonataColorSignature::HueRange {
                center_hue_deg: 274.0,
                max_delta_deg: 24.0,
            })
        }
        // Havoc Magenta / Rose-Pink & Neon Pink (empirically measured ~311.5°-320.5°)
        "sun_sinking_eclipse"
        | "dream_of_the_lost"
        | "midnight_veil"
        | "thread_of_severed_fate"
        | "pact_of_neonlight_leap" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 318.0,
            max_delta_deg: 26.0,
        }),
        // Crimson / Ruby-Magenta (1-piece Hack set, cleanly distinct from Fusion 12° and Havoc 318°)
        "shadow_of_shattered_dreams" => Some(SonataColorSignature::HueRange {
            center_hue_deg: 344.0,
            max_delta_deg: 22.0,
        }),
        // Achromatic Silver / White (empirically measured sat ~0.004 on Thousand-Puppet Pavilion)
        "moonlit_clouds"
        | "lingering_tunes"
        | "song_of_feathered_trace"
        | "reel_of_spliced_memories"
        | "flower_of_tinged_yearning" => Some(SonataColorSignature::NeutralWhite),
        _ => None,
    }
}

/// Converts an 8-bit sRGB triplet `(r, g, b)` to HSV `(hue_deg in 0.0..360.0, sat in 0.0..=1.0, val in 0.0..=1.0)`.
#[inline]
fn rgb_u8_to_hsv(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = f64::from(r) / 255.0;
    let gf = f64::from(g) / 255.0;
    let bf = f64::from(b) / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let sat = if max > 1e-9 { delta / max } else { 0.0 };
    let hue = if delta <= 1e-9 {
        0.0
    } else if (max - rf).abs() <= 1e-12 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() <= 1e-12 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    (hue.rem_euclid(360.0), sat, max)
}

/// Shortest angular distance in degrees (`0.0..=180.0`) between two hues on the `360°` circle.
#[inline]
fn circular_hue_distance_deg(a: f64, b: f64) -> f64 {
    let diff = (a - b).abs().rem_euclid(360.0);
    diff.min(360.0 - diff)
}

/// Classifies the circular Sonata set icon beside `+level` on the Backpack Echo panel strictly
/// among `allowed_sonata_ids`.
///
/// - Returns `None` if `allowed_sonata_ids` is empty.
/// - Deterministic single-set shortcut: if only one unique non-empty ID is legal for the Echo
///   species, returns `Some(id)` immediately without requiring pixel inspection.
/// - For multi-set Echo species, locates the circular icon ring inside
///   [`echo_backpack_sonata_icon_roi`], filters dark navy/grey background pixels (`v < 0.28`),
///   computes circular mean hue, saturation, hue concentration, and warm/cool/neutral ratios,
///   and returns the best-matching ID from `allowed_sonata_ids` ONLY when the match is confident
///   and unambiguously separated (`>= 18°`) from the runner-up (returning `None` rather than
///   hallucinating when two legal sets share indistinguishable colors).
#[must_use]
pub fn classify_backpack_sonata_icon(frame: &Frame, allowed_sonata_ids: &[&str]) -> Option<String> {
    let mut unique_ids: Vec<&str> = Vec::with_capacity(allowed_sonata_ids.len());
    for &raw_id in allowed_sonata_ids {
        let trimmed = raw_id.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !unique_ids
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(trimmed))
        {
            unique_ids.push(trimmed);
        }
    }

    if unique_ids.is_empty() {
        return None;
    }
    if unique_ids.len() == 1 {
        return Some(unique_ids[0].to_string());
    }

    let (w, h, rgba) = crop_roi_rgba(frame, echo_backpack_sonata_icon_roi()).ok()?;
    if w < 8 || h < 8 {
        return None;
    }

    let width = usize::try_from(w).ok()?;
    let height = usize::try_from(h).ok()?;

    // Precompute HSV grid for fast ring localization and circular statistics.
    let mut hsv_grid = Vec::with_capacity(width * height);
    for px in rgba.as_chunks::<4>().0 {
        hsv_grid.push(rgb_u8_to_hsv(px[0], px[1], px[2]));
    }

    // Locate the circular Sonata ring horizontally (handles both +0..+9 and +10..+25 offsets).
    let rad = (height as f64) * 0.43;
    let cy = (height as f64) * 0.5;
    let min_cx = (rad.floor() as usize).min(width.saturating_sub(1));
    let max_cx =
        ((width as f64 - rad).ceil().max(0.0) as usize).clamp(min_cx, width.saturating_sub(1));
    let mid_cx = (width as f64) * 0.5;

    let mut best_bins_hit: u32 = 0;
    let mut best_ring_bright: u32 = 0;
    let mut best_cx = mid_cx;
    let mut best_center_dist = f64::INFINITY;

    const RING_BINS: usize = 16;
    const RADIAL_SAMPLES: [f64; 3] = [0.78, 0.88, 0.98];

    for cx_idx in min_cx..=max_cx {
        let cx = cx_idx as f64;
        let mut bins_hit: u32 = 0;
        let mut ring_bright: u32 = 0;

        for bin in 0..RING_BINS {
            let angle = std::f64::consts::TAU * (bin as f64) / (RING_BINS as f64);
            let cos_a = angle.cos();
            let sin_a = angle.sin();
            let mut bin_has_bright = false;

            for &rf in &RADIAL_SAMPLES {
                let px_f = (cx + cos_a * rad * rf).round();
                let py_f = (cy + sin_a * rad * rf).round();
                if px_f >= 0.0 && py_f >= 0.0 && (px_f as usize) < width && (py_f as usize) < height
                {
                    let (_, _, val) = hsv_grid[(py_f as usize) * width + (px_f as usize)];
                    if val >= 0.40 {
                        bin_has_bright = true;
                        ring_bright += 1;
                    }
                }
            }

            if bin_has_bright {
                bins_hit += 1;
            }
        }

        let center_dist = (cx - mid_cx).abs();
        let better = bins_hit > best_bins_hit
            || (bins_hit == best_bins_hit && ring_bright > best_ring_bright)
            || (bins_hit == best_bins_hit
                && ring_bright == best_ring_bright
                && center_dist < best_center_dist);
        if better {
            best_bins_hit = bins_hit;
            best_ring_bright = ring_bright;
            best_cx = cx;
            best_center_dist = center_dist;
        }
    }

    // Reject crops that do not contain a bright circular icon ring (e.g., Equip screen or dark UI).
    if best_bins_hit < 12 {
        return None;
    }

    // Collect bright icon pixels inside the circle, filtering dark navy/grey background (`v < 0.28`).
    let max_r_sq = (rad * 1.02) * (rad * 1.02);
    let mut fg_count: usize = 0;
    let mut sat_count: usize = 0;
    let mut warm_count: usize = 0;
    let mut cool_count: usize = 0;
    let mut sat_sum_all = 0.0f64;
    let mut sat_sum_chromatic = 0.0f64;
    let mut weight_sum = 0.0f64;
    let mut cos_sum = 0.0f64;
    let mut sin_sum = 0.0f64;

    for y in 0..height {
        let dy = (y as f64) - cy;
        let dy_sq = dy * dy;
        for x in 0..width {
            let dx = (x as f64) - best_cx;
            if dx * dx + dy_sq > max_r_sq {
                continue;
            }
            let (hue_deg, sat, val) = hsv_grid[y * width + x];
            if val < 0.28 {
                continue;
            }
            fg_count += 1;
            sat_sum_all += sat;
            if sat >= 0.16 {
                sat_count += 1;
                sat_sum_chromatic += sat;
                let w_px = sat * val;
                let rad_h = hue_deg.to_radians();
                cos_sum += rad_h.cos() * w_px;
                sin_sum += rad_h.sin() * w_px;
                weight_sum += w_px;

                if !(75.0..295.0).contains(&hue_deg) {
                    warm_count += 1;
                } else if (95.0..=295.0).contains(&hue_deg) {
                    cool_count += 1;
                }
            }
        }
    }

    if fg_count < 16 {
        return None;
    }

    let sat_ratio = (sat_count as f64) / (fg_count as f64);
    let neutral_ratio = 1.0 - sat_ratio;
    let mean_sat_all = sat_sum_all / (fg_count as f64);
    let mean_sat_chromatic = if sat_count > 0 {
        sat_sum_chromatic / (sat_count as f64)
    } else {
        0.0
    };

    // Case 1: Achromatic silver/white icon (e.g., Moonlit Clouds, Song of Feathered Trace).
    if neutral_ratio > 0.85 && mean_sat_all < 0.08 {
        let neutral_matches: Vec<&str> = unique_ids
            .iter()
            .copied()
            .filter(|id| {
                matches!(
                    sonata_color_signature(id),
                    Some(SonataColorSignature::NeutralWhite)
                )
            })
            .collect();
        return if neutral_matches.len() == 1 {
            Some(neutral_matches[0].to_string())
        } else {
            None
        };
    }

    // Case 2: Chromatic icon ring — require coherent saturation & circular concentration.
    if sat_ratio < 0.22 || mean_sat_all < 0.10 || mean_sat_chromatic < 0.18 || weight_sum <= 1e-9 {
        return None;
    }

    let hue_concentration = cos_sum.hypot(sin_sum) / weight_sum;
    if hue_concentration < 0.55 {
        return None;
    }

    let mean_hue_deg = sin_sum.atan2(cos_sum).to_degrees().rem_euclid(360.0);
    let warm_ratio = (warm_count as f64) / (sat_count as f64);
    let cool_ratio = (cool_count as f64) / (sat_count as f64);

    // Score every HueRange candidate strictly within `allowed_sonata_ids`.
    let mut scored: Vec<(&str, f64, f64)> = Vec::new();
    for &id in &unique_ids {
        if let Some(SonataColorSignature::HueRange {
            center_hue_deg,
            max_delta_deg,
        }) = sonata_color_signature(id)
        {
            let delta = circular_hue_distance_deg(mean_hue_deg, center_hue_deg);
            scored.push((id, delta, max_delta_deg));
        }
    }

    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (best_id, best_delta, best_max_delta) = *scored.first()?;
    if best_delta > best_max_delta {
        return None;
    }

    // Sanity-check warm vs cool dominance for strongly warm/cool targets.
    if let Some(SonataColorSignature::HueRange { center_hue_deg, .. }) =
        sonata_color_signature(best_id)
    {
        let target_is_warm = !(75.0..295.0).contains(&center_hue_deg);
        let target_is_cool = (95.0..=295.0).contains(&center_hue_deg);
        if (target_is_warm && cool_ratio > warm_ratio)
            || (target_is_cool && warm_ratio > cool_ratio)
        {
            return None;
        }
    }

    // Require clear angular separation from any competing chromatic Sonata set so we NEVER
    // hallucinate between same-element/same-hue pairs (e.g., Flaming Clawprint vs Flamewing's Shadow).
    const MIN_RUNNER_UP_MARGIN_DEG: f64 = 18.0;
    if let Some(&(_, runner_up_delta, _)) = scored.get(1) {
        if runner_up_delta - best_delta < MIN_RUNNER_UP_MARGIN_DEG {
            return None;
        }
    }

    Some(best_id.to_string())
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

/// Converts a dark-panel RGBA8 UI crop (light or vivid rarity-colored text on a dark translucent
/// background, such as Wuthering Waves' Echo and Weapon details panels) into a crisp dark-on-white
/// grayscale padded [`Frame`].
///
/// Computes Rec.709 luminance (`0.0..=255.0`), boosts vivid rarity-colored foreground text
/// (4★ purple, 5★ gold, 3★ blue, 2★ green) using `max(r, g, b)` so low-green hues like 4★ purple
/// (`#C470FF`) remain crisp ink instead of fading to gray, stretches contrast linearly mapping
/// dark panel pixels (`<= 85`) to `0` and bright text (`>= 215`) to `255`, then inverts
/// (`255 - stretched`) so text becomes dark ink on a clean white canvas padded with `border`
/// pixels of pure white on every side.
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
            let r_u8 = rgba[src_idx];
            let g_u8 = rgba[src_idx + 1];
            let b_u8 = rgba[src_idx + 2];
            let r = f64::from(r_u8);
            let g = f64::from(g_u8);
            let b = f64::from(b_u8);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;

            let max_rgb = r_u8.max(g_u8).max(b_u8);
            let min_rgb = r_u8.min(g_u8).min(b_u8);
            let chroma = max_rgb - min_rgb;
            let is_vivid_rarity_text = max_rgb >= 165
                && chroma >= 45
                && (
                    // 4★ Purple weapon title (e.g. Variation #C470FF)
                    (r_u8 >= 130 && b_u8 >= 165 && b_u8 > g_u8.saturating_add(25))
                    // 5★ Gold weapon/echo title
                    || (r_u8 >= 185 && g_u8 >= 145 && r_u8 > b_u8.saturating_add(40))
                    // 3★ Blue weapon title (vivid azure, excluding low-saturation light-blue mist)
                    || (b_u8 >= 170 && g_u8 >= 120 && b_u8 > r_u8.saturating_add(45))
                    // 2★ Green weapon title
                    || (g_u8 >= 165 && g_u8 > r_u8.saturating_add(25))
                );

            let signal = if is_vivid_rarity_text {
                luma.max(f64::from(max_rgb))
            } else {
                luma
            };

            let stretched = if signal <= DARK_CLIP {
                0.0
            } else if signal >= BRIGHT_CLIP {
                255.0
            } else {
                ((signal - DARK_CLIP) / RANGE) * 255.0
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

/// Normalized ROI covering the bottom-right golden `"Equipped by <Resonator>"` strip on
/// Backpack → Echoes and Backpack → Weapons detail panels (`x: 0.68..0.98, y: 0.78..0.88`).
pub const BACKPACK_EQUIPPED_BY_STRIP_ROI: NormalizedRect = NormalizedRect {
    x: 0.680,
    y: 0.780,
    w: 0.300,
    h: 0.100,
};

/// Isolates warm golden-yellow UI text (such as `"Equipped by <Resonator>"` over the bright
/// light-blue glowing Backpack backdrop) as crisp dark ink on a pure white padded canvas.
///
/// Marks pixels matching warm gold (`r >= 165 && g >= 145 && r > b + 28 && g > b + 12`) as dark
/// ink and clears everything else (including bright cyan/sky glow) to pure white (`255`).
pub fn preprocess_gold_text_on_light_bg_for_ocr(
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
            if r >= 165 && g >= 145 && r > b.saturating_add(28) && g > b.saturating_add(12) {
                let gold_margin = r.saturating_sub(b);
                let gray = if gold_margin >= 44 {
                    0u8
                } else {
                    ((44 - gold_margin) as u16 * 12).min(180) as u8
                };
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

/// Returns the number of dark-ink pixels (`r < 180`) inside a preprocessed black-on-white frame.
#[must_use]
pub fn count_preprocessed_ink_pixels(frame: &Frame) -> usize {
    frame
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] < 180)
        .count()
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

/// Returns `true` when a black-on-white preprocessed OCR crop contains a plausible density of
/// dark ink pixels (`r < 128`) in `[0.002, 0.65]`, rejecting blank white crops (`< 0.002`) and
/// solid black blobs (`> 0.65`) before invoking expensive native OCR.
///
/// When the frame carries a standard `24px` pure-white padding border (`width > 48 && height > 48`
/// and outer 24px margin pixels have `r >= 250`), ink density is measured strictly over the
/// unpadded inner region `[24..w-24, 24..h-24]` so padding never masks a solid black inner crop.
#[must_use]
pub fn bw_crop_has_plausible_ink(frame: &Frame) -> bool {
    let width = frame.width() as usize;
    let height = frame.height() as usize;
    if width == 0 || height == 0 {
        return false;
    }

    let rgba = frame.rgba();
    const PAD: usize = 24;
    let has_white_pad = if width > PAD * 2 && height > PAD * 2 {
        let mut all_white = true;
        'pad_check: for y in 0..height {
            let row_base = y * width;
            if y < PAD || y >= height - PAD {
                for x in 0..width {
                    if rgba[(row_base + x) * 4] < 250 {
                        all_white = false;
                        break 'pad_check;
                    }
                }
            } else {
                for x in (0..PAD).chain((width - PAD)..width) {
                    if rgba[(row_base + x) * 4] < 250 {
                        all_white = false;
                        break 'pad_check;
                    }
                }
            }
        }
        all_white
    } else {
        false
    };

    let (x0, y0, x1, y1) = if has_white_pad {
        (PAD, PAD, width - PAD, height - PAD)
    } else {
        (0, 0, width, height)
    };

    let total = (x1 - x0) * (y1 - y0);
    if total == 0 {
        return false;
    }

    let mut ink_pixels: usize = 0;
    for y in y0..y1 {
        let row_base = y * width;
        for x in x0..x1 {
            if rgba[(row_base + x) * 4] < 128 {
                ink_pixels += 1;
            }
        }
    }

    let ratio = ink_pixels as f64 / total as f64;
    (0.002..=0.65).contains(&ratio)
}

/// Classification of a single vertical slice inside the boss HP bar ROI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HpColumnKind {
    Filled,
    EmptyTrack,
    DrainTrail,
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

/// Returns `true` when an RGB pixel matches the bright white/cream damage-drain trail
/// trailing immediately right of the filled boss HP bar during heavy hits.
#[inline]
const fn is_drain_trail_pixel(r: u8, g: u8, b: u8) -> bool {
    let max_ch = if r >= g && r >= b {
        r
    } else if g >= b {
        g
    } else {
        b
    };
    let min_ch = if r <= g && r <= b {
        r
    } else if g <= b {
        g
    } else {
        b
    };
    let chroma = max_ch - min_ch;
    let approx_luma_x100 = (r as u32) * 21 + (g as u32) * 72 + (b as u32) * 7;
    approx_luma_x100 >= 19_500 && chroma <= 45
}

/// Measures the remaining boss HP percentage (`0.0..=100.0`) inside `roi`, returning
/// `(Option<hp_pct>, confidence)`.
///
/// Scans columns left-to-right across the vertical middle band of `roi`, distinguishing
/// warm red/orange or yellow-shield HP fill from the dark empty track and bright white/cream
/// damage-drain trail while tolerating 1–2 px spark gaps. Returns `(Some(0.0), confidence)`
/// when a clear empty track (`>= 70%` dark columns) is present with zero filled columns, and
/// `(None, low_confidence)` (`< 0.4`) on bright/uniform loading screens or unstructured noise.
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
    let mut drain_cols: usize = 0;
    let mut inside_luma_sum = 0.0f64;
    let mut inside_px_count: u64 = 0;

    for cx in 0..w_us {
        let px_x = x0 as usize + cx;
        let mut fill_px = 0usize;
        let mut track_px = 0usize;
        let mut drain_px = 0usize;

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
            } else if is_drain_trail_pixel(r, g, b) {
                drain_px += 1;
            }
        }

        let kind = if fill_px >= col_threshold {
            filled_cols += 1;
            HpColumnKind::Filled
        } else if track_px >= col_threshold {
            track_cols += 1;
            HpColumnKind::EmptyTrack
        } else if drain_px >= col_threshold {
            drain_cols += 1;
            HpColumnKind::DrainTrail
        } else {
            HpColumnKind::Other
        };
        columns.push(kind);
    }

    let w_f = w_us as f64;
    let valid_bar_cols = if filled_cols > 0 {
        filled_cols + track_cols + drain_cols
    } else {
        filled_cols + track_cols
    };
    let valid_bar_ratio = valid_bar_cols as f64 / w_f;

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

    // Require the filled segment to anchor near the left edge of the HP bar (tolerating
    // up to 2..=5 px borderless/DPI shift).
    let max_leading_skip = (w_us / 40).clamp(2, 5);
    let first_filled = columns
        .iter()
        .take(max_leading_skip + 1)
        .position(|&k| k == HpColumnKind::Filled);

    let Some(start_col) = first_filled else {
        return (None, 0.25);
    };

    // Bridge translucent white hit-flash / shield sheen crossing the filled bar (`DrainTrail`/`Other`)
    // up to ~10% bar width (blocking far-away warm VFX while still bridging real Dragon of Dirge
    // hit-flash sheens) and 1–2 px dark spark gaps (`EmptyTrack`), terminating on >= 3 dark empty
    // track columns or an un-resumed non-fill gap.
    let max_other_gap = (w_us / 10).clamp(8, 58);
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
            HpColumnKind::DrainTrail | HpColumnKind::Other => {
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
            .filter(|&&k| matches!(k, HpColumnKind::EmptyTrack | HpColumnKind::DrainTrail))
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
        // Cap luminance-only fallback confidence to <= 0.65 so bright portraits on gamepad
        // never falsely trigger visual swap debouncing (0.85 threshold).
        let confidence = (0.50 + scaled * 0.15).clamp(0.50, 0.65);
        (Some(best_slot), confidence)
    } else {
        let low_confidence = ((margin / MIN_MARGIN) * 0.35).clamp(0.0, 0.35);
        (None, low_confidence)
    }
}

/// Detects the bright near-white 100% full-Concerto glow ring when white-hot bloom drops
/// chroma below the standard elemental hue threshold.
///
/// Requires:
/// - `>= 88%` of 72 angular sectors in the glow annulus (`0.68..=0.88 * R`) having bright
///   high-luma pixels (`luma >= 205`),
/// - bright center orb (`mean_luma >= 135`), and
/// - significantly darker outer backdrop outside the ring (`outer_mean_luma <= 165` and
///   `ring_mean_luma - outer_mean_luma >= 55`), rejecting white loading screens and bright menus.
fn detect_concerto_full_glow(frame: &Frame, x0: u32, y0: u32, w: u32, h: u32) -> bool {
    const SECTORS: usize = 72;
    let frame_w = frame.width() as usize;
    let rgba = frame.rgba();

    let cx = f64::from(x0) + f64::from(w) * 0.5;
    let cy = f64::from(y0) + f64::from(h) * 0.5;
    let rad = f64::from(w.min(h)) * 0.5;

    let mut bin_bright = [0u32; SECTORS];
    let mut bin_total = [0u32; SECTORS];
    let mut ring_luma_sum = 0.0f64;
    let mut ring_count: u64 = 0;
    let mut center_luma_sum = 0.0f64;
    let mut center_count: u64 = 0;
    let mut outer_luma_sum = 0.0f64;
    let mut outer_count: u64 = 0;

    let pad = 4u32;
    let scan_x0 = x0.saturating_sub(pad);
    let scan_y0 = y0.saturating_sub(pad);
    let scan_x1 = (x0 + w).saturating_add(pad).min(frame.width());
    let scan_y1 = (y0 + h).saturating_add(pad).min(frame.height());

    for py in scan_y0..scan_y1 {
        let row_base = py as usize * frame_w;
        let dy = f64::from(py) + 0.5 - cy;
        for px in scan_x0..scan_x1 {
            let dx = f64::from(px) + 0.5 - cx;
            let dist = dx.hypot(dy);
            let idx = (row_base + px as usize) * 4;
            let luma = 0.2126 * f64::from(rgba[idx])
                + 0.7152 * f64::from(rgba[idx + 1])
                + 0.0722 * f64::from(rgba[idx + 2]);

            if dist <= 0.44 * rad {
                center_luma_sum += luma;
                center_count += 1;
            } else if dist >= 0.68 * rad && dist <= 0.88 * rad {
                let mut angle = (-dy).atan2(dx);
                if angle < 0.0 {
                    angle += std::f64::consts::TAU;
                }
                let bin = (((angle / std::f64::consts::TAU) * SECTORS as f64).floor() as usize)
                    .min(SECTORS - 1);
                bin_total[bin] += 1;
                if luma >= 205.0 {
                    bin_bright[bin] += 1;
                }
                ring_luma_sum += luma;
                ring_count += 1;
            } else if dist > 0.94 * rad {
                outer_luma_sum += luma;
                outer_count += 1;
            }
        }
    }

    if center_count == 0 || ring_count == 0 || outer_count == 0 {
        return false;
    }

    let center_mean_luma = center_luma_sum / center_count as f64;
    let ring_mean_luma = ring_luma_sum / ring_count as f64;
    let outer_mean_luma = outer_luma_sum / outer_count as f64;
    if center_mean_luma < 135.0
        || outer_mean_luma > 165.0
        || (ring_mean_luma - outer_mean_luma) < 55.0
    {
        return false;
    }

    let mut glowing_sectors = 0usize;
    for k in 0..SECTORS {
        if bin_total[k] > 0 && (f64::from(bin_bright[k]) / f64::from(bin_total[k])) >= 0.40 {
            glowing_sectors += 1;
        }
    }

    (glowing_sectors as f64 / SECTORS as f64) >= 0.88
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
        if detect_concerto_full_glow(frame, x0, y0, w, h) {
            return (Some(100.0), 0.90);
        }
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
        if detect_concerto_full_glow(frame, x0, y0, w, h) {
            return (Some(100.0), 0.90);
        }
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
        if detect_concerto_full_glow(frame, x0, y0, w, h) {
            return (Some(100.0), 0.90);
        }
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
        if detect_concerto_full_glow(frame, x0, y0, w, h) {
            return (Some(100.0), 0.90);
        }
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
        if detect_concerto_full_glow(frame, x0, y0, w, h) {
            return (Some(100.0), 0.90);
        }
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

    if (white_pixels as f64 / total_pixels as f64) < 0.55 {
        return false;
    }

    // WuWa dims the outer arena behind the centered white pause/Leave confirmation modal,
    // whereas a full-screen Liberation white flash or loading screen is bright everywhere.
    let fw = frame.width();
    let fh = frame.height();
    let mut outer_luma_sum = 0.0f64;
    let mut outer_count: u64 = 0;

    let mut accumulate_strip = |sx0: u32, sy0: u32, sx1: u32, sy1: u32| {
        if sx0 >= sx1 || sy0 >= sy1 {
            return;
        }
        for py in sy0..sy1 {
            let row_base = py as usize * frame_w;
            for px in sx0..sx1 {
                let idx = (row_base + px as usize) * 4;
                outer_luma_sum += (0.2126 * f64::from(rgba[idx])
                    + 0.7152 * f64::from(rgba[idx + 1])
                    + 0.0722 * f64::from(rgba[idx + 2]))
                    / 255.0;
                outer_count += 1;
            }
        }
    };

    // Sample outer margin strips strictly outside the modal box.
    accumulate_strip(0, 0, fw, y0 / 2);
    accumulate_strip(0, ((y0 + h) + fh) / 2, fw, fh);
    accumulate_strip(0, y0, x0 / 2, y0 + h);
    accumulate_strip(((x0 + w) + fw) / 2, y0, fw, y0 + h);

    if outer_count == 0 {
        return false;
    }

    let outer_mean_luma = outer_luma_sum / outer_count as f64;
    outer_mean_luma <= 0.62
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
    /// Per-slot flags indicating whether OCR cleanly parsed a skill level (`true`) vs. fell
    /// back to default `1` (`false`), preventing transient OCR misses from silently overwriting
    /// higher persisted levels.
    #[serde(default)]
    pub parsed_skill_mask: [bool; 5],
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

    // Tight 4th sidebar tab gold check (`x=0.028..0.048, y=0.545..0.585`).
    let forte_tab_tight_roi = NormalizedRect {
        x: 0.028,
        y: 0.545,
        w: 0.020,
        h: 0.040,
    };
    let (tight_gold_ratio, _) = measure_sidebar_gold_and_dark_ratios(frame, forte_tab_tight_roi)?;
    if tight_gold_ratio < 0.08 {
        return None;
    }

    // Left sidebar background column (`x=0.01..0.06`) must be predominantly dark.
    let sidebar_column_roi = NormalizedRect {
        x: 0.010,
        y: 0.160,
        w: 0.050,
        h: 0.600,
    };
    let (_, sidebar_dark_ratio) = measure_sidebar_gold_and_dark_ratios(frame, sidebar_column_roi)?;
    if sidebar_dark_ratio < 0.55 {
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

    // 3rd sidebar icon (`y=0.40..0.44`) and 5th sidebar icon (`y=0.66..0.70`) must be dark
    // non-gold so a vertical yellow/gold card border (e.g. Token Overview) never triggers Forte.
    let icon3_roi = NormalizedRect {
        x: 0.020,
        y: 0.400,
        w: 0.038,
        h: 0.040,
    };
    let (icon3_gold_ratio, icon3_dark_ratio) =
        measure_sidebar_gold_and_dark_ratios(frame, icon3_roi)?;
    if icon3_gold_ratio > 0.02 || icon3_dark_ratio < 0.40 {
        return None;
    }

    let icon5_roi = NormalizedRect {
        x: 0.020,
        y: 0.660,
        w: 0.038,
        h: 0.040,
    };
    let (icon5_gold_ratio, icon5_dark_ratio) =
        measure_sidebar_gold_and_dark_ratios(frame, icon5_roi)?;
    if icon5_gold_ratio > 0.02 || icon5_dark_ratio < 0.40 {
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

    // Top-center dark-navy Forte backdrop (`x=0.40..0.60, y=0.05..0.12`, mean luma < 95).
    let top_center_roi = NormalizedRect {
        x: 0.400,
        y: 0.050,
        w: 0.200,
        h: 0.070,
    };
    let top_center_luma = mean_roi_luminance(frame, top_center_roi)? * 255.0;
    if top_center_luma >= 95.0 {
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
        flags[idx] = (bright_count as f64 / sample_count as f64) >= 0.45;
    }

    // Enforce WuWa's column monotonicity invariant: a top node (`2*c + 1`) cannot be unlocked
    // while its prerequisite bottom node (`2*c`) in the same column is locked.
    for col in 0..5 {
        if !flags[col * 2] && flags[col * 2 + 1] {
            flags[col * 2 + 1] = false;
        }
    }
    let unlocked_count = flags.iter().filter(|&&unlocked| unlocked).count() as u8;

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
/// Accepts `Lv.<1..=10>`, `Iv.<1..=10>`, `1v.<1..=10>`, `|v.<1..=10>`, `Niv.<1..=10>`,
/// spaced `"Lv. 1 0"` -> `10`, `<1..=10>/10`, and standalone numeric badges while normalizing
/// common OCR glyph confusions (`l`/`I`/`|` -> `1`, `O`/`o` -> `0`) and avoiding false
/// positives on bare `/10` / `l10` denominators or out-of-range values (`0`, `>= 11`).
#[must_use]
pub fn parse_forte_level_text(raw: &str) -> Option<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let chars: Vec<char> = trimmed.chars().collect();
    let lower: Vec<char> = chars.iter().map(|ch| ch.to_ascii_lowercase()).collect();
    let len = chars.len();

    let is_one_like = |ch: char| matches!(ch, '1' | 'l' | 'I' | '|');
    let is_zero_like = |ch: char| matches!(ch, '0' | 'O' | 'o');
    let is_slash_like_glyph = |ch: char| matches!(ch, 'l' | 'I' | '|');

    // Helper: extracts `<num>` from merged `<num><l|I|>10` (e.g. `"1l10"` -> `Some(Some(1))`,
    // `"10l10"` -> `Some(Some(10))`, bare `"l10"` -> `Some(None)` indicating slash-ten with no numerator).
    let split_merged_slash_ten = |slice: &[char]| -> Option<Option<u8>> {
        if slice.len() >= 3
            && slice.len() <= 5
            && is_slash_like_glyph(slice[slice.len() - 3])
            && is_one_like(slice[slice.len() - 2])
            && is_zero_like(slice[slice.len() - 1])
        {
            let prefix = &slice[..slice.len() - 3];
            if prefix.is_empty() {
                return Some(None);
            }
            let num_str: String = prefix.iter().collect();
            return Some(parse_normalized_forte_level_token(&num_str));
        }
        None
    };

    let mut saw_lv_prefix = false;
    let mut saw_slash_ten = false;

    // Pass 1: Explicit `Lv.` / `Iv.` / `1v.` / `|v.` (including `"1 v."`) / `Niv.` prefix.
    for i in 0..len {
        let prev_is_alnum = i > 0 && chars[i - 1].is_ascii_alphanumeric();
        if prev_is_alnum {
            continue;
        }
        let after_prefix =
            if i + 2 <= len && matches!(lower[i], 'l' | 'i' | '1' | '|') && lower[i + 1] == 'v' {
                Some(i + 2)
            } else if i + 3 <= len
                && ((matches!(lower[i], 'l' | 'i' | '1' | '|')
                    && chars[i + 1] == ' '
                    && lower[i + 2] == 'v')
                    || (lower[i] == 'n' && lower[i + 1] == 'i' && lower[i + 2] == 'v'))
            {
                Some(i + 3)
            } else {
                None
            };

        if let Some(mut pos) = after_prefix {
            saw_lv_prefix = true;
            while pos < len && (chars[pos].is_whitespace() || matches!(chars[pos], '.' | ':')) {
                pos += 1;
            }
            let start = pos;
            while pos < len && is_forte_digit_like(chars[pos]) {
                pos += 1;
            }
            if pos > start {
                let slice = &chars[start..pos];
                // Handle merged slash-ten like `"Lv.1l10"` or bare `"Lv. l10"`.
                if let Some(merged) = split_merged_slash_ten(slice) {
                    saw_slash_ten = true;
                    if let Some(level) = merged {
                        return Some(level);
                    }
                    continue;
                }
                // Collapse spaced `"Lv. 1 0"` -> `Some(10)` when a single one-like glyph is
                // followed by a single space and a standalone zero-like glyph.
                if slice.len() == 1
                    && is_one_like(slice[0])
                    && pos + 1 < len
                    && is_timer_horizontal_space(chars[pos])
                    && is_zero_like(chars[pos + 1])
                    && (pos + 2 >= len || !is_forte_digit_like(chars[pos + 2]))
                {
                    return Some(10);
                }
                let token: String = slice.iter().collect();
                if let Some(level) = parse_normalized_forte_level_token(&token) {
                    return Some(level);
                }
            }
        }
    }

    // Pass 2: Slash-delimited fraction form (`8/10`, `10 / 10`, `1 0/10`, `l0/10`, `I/10`).
    for (slash_idx, &ch) in chars.iter().enumerate() {
        if !matches!(ch, '/' | '\\') {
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
            // Check for spaced `"1 0/10"` immediately left of the slash.
            if left_end - left_start == 1
                && is_zero_like(chars[left_start])
                && left_start >= 2
                && is_timer_horizontal_space(chars[left_start - 1])
                && is_one_like(chars[left_start - 2])
                && (left_start < 3 || !is_forte_digit_like(chars[left_start - 3]))
            {
                return Some(10);
            }
            let token: String = chars[left_start..left_end].iter().collect();
            if let Some(level) = parse_normalized_forte_level_token(&token) {
                return Some(level);
            }
        }
    }

    // Never misread a bare `/10` or `l10` denominator with no numerator as level 10.
    if saw_slash_ten {
        return None;
    }

    // Pass 2b: Detect standalone merged `<num>l10` or bare `l10`/`|10`/`I10` denominators
    // when `/` in `/10` was misread as `l`, `|`, or `I`.
    let mut scan = 0;
    while scan < len {
        if is_forte_digit_like(chars[scan]) {
            let start = scan;
            while scan < len && is_forte_digit_like(chars[scan]) {
                scan += 1;
            }
            if let Some(merged) = split_merged_slash_ten(&chars[start..scan]) {
                return merged;
            }
        } else {
            scan += 1;
        }
    }

    // Pass 3: Standalone numeric token containing at least one ASCII digit (excluding slash denominators).
    let mut i = 0;
    while i < len {
        if matches!(chars[i], '/' | '\\') {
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
                    // If an explicit `Lv.` prefix was seen earlier in this crop (e.g.
                    // `"- Lv.].] 10"`) and Pass 1 failed to parse right after it, a detached
                    // trailing `10` is the `/10` denominator rather than Lv.10!
                    if saw_lv_prefix && level == 10 {
                        continue;
                    }
                    return Some(level);
                }
            }
        } else {
            i += 1;
        }
    }

    None
}

/// Normalized ROI covering the right-side character portrait strip on Character Menu screens
/// (`Overview`, `Weapon`, `Echoes`, `Forte`, `Resonance Chain`).
pub const RIGHT_SIDEBAR_PORTRAIT_ROI: NormalizedRect = NormalizedRect {
    x: 0.915,
    y: 0.140,
    w: 0.070,
    h: 0.680,
};

/// Median per-disc absolute luma difference threshold (`0..=255` scale) above which the 6 opaque
/// right-sidebar portrait interiors indicate the list scrolled to different characters.
pub const SIDEBAR_FINGERPRINT_CHANGE_THRESHOLD: f64 = 14.0;

/// Minimum golden selection-ring score (`0..=255`) required on a right-sidebar portrait slot to
/// consider that slot clearly highlighted as the active character (`>= 3` left-half angular bins).
const SIDEBAR_GOLDEN_RING_MIN_SCORE: u8 = 90;

/// Normalized center X of the 6 circular character portraits on the right sidebar (16:9).
const SIDEBAR_PORTRAIT_CENTER_X: f64 = 0.946;

/// Empirically calibrated normalized center Y coordinates of the 6 circular character portrait
/// slots on the right sidebar (16:9, spacing `0.1238 * h` starting at `0.2005 * h`).
const SIDEBAR_PORTRAIT_CENTER_YS: [f64; 6] = [0.2005, 0.3243, 0.4481, 0.5719, 0.6957, 0.8195];

/// Returns `true` when `(r, g, b)` matches the warm golden selection ring / diagonal arc around
/// the active Resonator portrait on the right sidebar.
#[inline]
fn is_sidebar_golden_ring_pixel(r: u8, g: u8, b: u8) -> bool {
    r >= 115
        && g >= 100
        && r > b.saturating_add(24)
        && g > b.saturating_add(15)
        && r.abs_diff(g) <= 38
}

/// Computes a 64-byte fingerprint of the 6 right-sidebar circular character portraits strictly
/// immune to 3D camera background changes across Character Menu tabs (`Overview`, `Weapon`,
/// `Forte`, `Resonance Chain`):
///
/// - Bytes `0..54`: 3×3 Rec.709 luminance grids sampled strictly inside the opaque circular face
///   interior (`rx = 0.011 * w`, `ry = 0.019 * h`) of each of the 6 portrait slots (`6 * 9 = 54`).
/// - Bytes `54..60`: golden selection ring score (`0..=255`) sampled in the elliptical annulus
///   immediately surrounding each of the 6 portrait slots so clicking another visible portrait
///   registers immediately even without scrolling.
/// - Bytes `60..64`: reserved zeros.
///
/// Returns `None` if `frame` is too small (`< 64x64`).
#[must_use]
pub fn compute_right_sidebar_fingerprint(frame: &Frame) -> Option<[u8; 64]> {
    let width = frame.width();
    let height = frame.height();
    if width < 64 || height < 64 {
        return None;
    }

    let w_f = f64::from(width);
    let h_f = f64::from(height);
    let frame_w = width as usize;
    let rgba = frame.rgba();
    let mut fp = [0u8; 64];

    let xc_f = SIDEBAR_PORTRAIT_CENTER_X * w_f;
    let rx_f = (0.011 * w_f).max(2.0);
    let ry_f = (0.019 * h_f).max(2.0);

    // Outer elliptical annulus strictly outside the opaque circular portrait disc (excluding blonde
    // hair inside the avatar) and restricted to the left half (`dx < 0`) so top-right favorite star
    // badges and 5-star rarity crescents on unselected characters never cause false triggers.
    let excl_rx = (0.0225 * w_f).max(3.0);
    let excl_ry = (0.0400 * h_f).max(3.0);
    let ring_rx = (0.0345 * w_f).max(5.0);
    let ring_ry = (0.0612 * h_f).max(5.0);

    for (slot_idx, &yc_norm) in SIDEBAR_PORTRAIT_CENTER_YS.iter().enumerate() {
        let yc_f = yc_norm * h_f;

        // 1. 3×3 luma grid inside the opaque portrait face box `[xc - rx, xc + rx] x [yc - ry, yc + ry]`.
        let bx0 = (xc_f - rx_f).floor().clamp(0.0, w_f - 1.0) as u32;
        let bx1 = (xc_f + rx_f).ceil().clamp(f64::from(bx0 + 1), w_f) as u32;
        let by0 = (yc_f - ry_f).floor().clamp(0.0, h_f - 1.0) as u32;
        let by1 = (yc_f + ry_f).ceil().clamp(f64::from(by0 + 1), h_f) as u32;
        let bw = bx1 - bx0;
        let bh = by1 - by0;

        for gy in 0..3u32 {
            let cy0 = by0 + (gy * bh) / 3;
            let cy1 = (by0 + ((gy + 1) * bh) / 3).max(cy0 + 1).min(height);
            for gx in 0..3u32 {
                let cx0 = bx0 + (gx * bw) / 3;
                let cx1 = (bx0 + ((gx + 1) * bw) / 3).max(cx0 + 1).min(width);

                let mut luma_sum = 0.0f64;
                let mut count = 0u64;
                for py in cy0..cy1 {
                    let row_base = py as usize * frame_w;
                    for px in cx0..cx1 {
                        let idx = (row_base + px as usize) * 4;
                        let r = f64::from(rgba[idx]);
                        let g = f64::from(rgba[idx + 1]);
                        let b = f64::from(rgba[idx + 2]);
                        luma_sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        count += 1;
                    }
                }
                if count > 0 {
                    fp[slot_idx * 9 + (gy * 3 + gx) as usize] =
                        (luma_sum / count as f64).round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        // 2. Left-half 8-sector angular-bin golden selection ring score in the outer annulus
        // (`dx < 0`, excluding top-right favorite star badges and 5-star rarity crescents).
        let ax0 = (xc_f - ring_rx).floor().clamp(0.0, w_f - 1.0) as u32;
        let ax1 = xc_f.ceil().clamp(f64::from(ax0 + 1), w_f) as u32;
        let ay0 = (yc_f - ring_ry).floor().clamp(0.0, h_f - 1.0) as u32;
        let ay1 = (yc_f + ring_ry).ceil().clamp(f64::from(ay0 + 1), h_f) as u32;

        let mut left_bins = [0u32; 8];
        let mut gold_hits = 0u32;
        for py in ay0..ay1 {
            let dy = f64::from(py) + 0.5 - yc_f;
            let dy_in = dy / excl_ry;
            let dy_out = dy / ring_ry;
            let dy_in_sq = dy_in * dy_in;
            let dy_out_sq = dy_out * dy_out;
            let row_base = py as usize * frame_w;
            for px in ax0..ax1 {
                let dx = f64::from(px) + 0.5 - xc_f;
                if dx >= 0.0 {
                    continue;
                }
                let dx_out = dx / ring_rx;
                if dx_out * dx_out + dy_out_sq > 1.0 {
                    continue;
                }
                let dx_in = dx / excl_rx;
                if dx_in * dx_in + dy_in_sq < 1.0 {
                    continue;
                }
                let idx = (row_base + px as usize) * 4;
                if is_sidebar_golden_ring_pixel(rgba[idx], rgba[idx + 1], rgba[idx + 2]) {
                    let mut ang = dy.atan2(dx);
                    if ang < 0.0 {
                        ang += std::f64::consts::TAU;
                    }
                    let bin = ((ang - std::f64::consts::FRAC_PI_2) / (std::f64::consts::PI / 8.0))
                        .floor() as isize;
                    if (0..8).contains(&bin) {
                        left_bins[bin as usize] += 1;
                        gold_hits += 1;
                    }
                }
            }
        }

        let min_hits_per_bin = if width >= 1280 { 2 } else { 1 };
        let bins_hit = left_bins
            .iter()
            .filter(|&&cnt| cnt >= min_hits_per_bin)
            .count() as u32;
        let hit_bonus = (gold_hits / 16).min(10);
        fp[54 + slot_idx] = (bins_hit * 30 + hit_bonus).min(255) as u8;
    }

    Some(fp)
}

/// Returns the dominant golden-ringed portrait slot index (`0..6`) when that slot has a clear
/// golden selection ring (`>= 25`) standing out above the runner-up slot.
fn dominant_sidebar_golden_slot(fp: &[u8; 64]) -> Option<usize> {
    let mut best_idx = 0usize;
    let mut best_score = 0u8;
    let mut second_score = 0u8;

    for (idx, &score) in fp[54..60].iter().enumerate() {
        if score > best_score {
            second_score = best_score;
            best_score = score;
            best_idx = idx;
        } else if score > second_score {
            second_score = score;
        }
    }

    if best_score >= SIDEBAR_GOLDEN_RING_MIN_SCORE && best_score >= second_score.saturating_add(20)
    {
        Some(best_idx)
    } else {
        None
    }
}

/// Returns `true` when the right-sidebar portrait fingerprint indicates the user switched or
/// scrolled to another Resonator:
///
/// 1. The dominant golden-ringed portrait slot (`0..6`, score `>= 25`) changed between `prev` and
///    `curr` (clicking another visible character in the sidebar), OR
/// 2. The median per-disc luma difference across the 6 opaque portrait interiors exceeds
///    [`SIDEBAR_FINGERPRINT_CHANGE_THRESHOLD`] (`14.0`, meaning the sidebar scrolled).
#[must_use]
pub fn sidebar_fingerprint_changed(prev: &[u8; 64], curr: &[u8; 64]) -> bool {
    if let (Some(prev_slot), Some(curr_slot)) = (
        dominant_sidebar_golden_slot(prev),
        dominant_sidebar_golden_slot(curr),
    ) {
        if prev_slot != curr_slot {
            return true;
        }
    }

    let mut disc_diffs = [0.0f64; 6];
    for (slot_idx, slot_diff) in disc_diffs.iter_mut().enumerate() {
        let base = slot_idx * 9;
        let sum_abs: u32 = prev[base..base + 9]
            .iter()
            .zip(curr[base..base + 9].iter())
            .map(|(&a, &b)| u32::from(a.abs_diff(b)))
            .sum();
        *slot_diff = f64::from(sum_abs) / 9.0;
    }
    disc_diffs.sort_by(|a, b| a.total_cmp(b));
    let median_diff = (disc_diffs[2] + disc_diffs[3]) / 2.0;
    median_diff > SIDEBAR_FINGERPRINT_CHANGE_THRESHOLD
}

/// 48-byte illumination-normalized `4×4 × (Y, R-G, B-Y)` signature of the currently selected
/// circular character portrait on the right sidebar (`Overview`, `Weapon`, `Echoes`, `Forte`,
/// `Resonance Chain`).
pub type SidebarPortraitSignature = [u8; 48];

/// Maximum normalized L1 distance (`0.0..=1.0`) for a multi-candidate sidebar portrait match.
/// Empirically calibrated on 1080p frames: same-character cross-tab distance is ~`0.0014..0.0025`,
/// while distinct characters start around `0.059+`.
pub const SIDEBAR_PORTRAIT_MAX_MATCH_DIST: f32 = 0.032;

/// Extra-strict maximum normalized L1 distance (`0.0..=1.0`) when only a single portrait is
/// currently learned in the cache so unseen characters never false-match.
pub const SIDEBAR_PORTRAIT_SINGLE_CANDIDATE_MAX_DIST: f32 = 0.025;

/// Minimum distance margin (`second_best - best`) required when `>= 2` portraits are cached.
pub const SIDEBAR_PORTRAIT_MIN_MARGIN: f32 = 0.018;

/// Extracts a 48-byte [`SidebarPortraitSignature`] from the currently selected right-sidebar
/// character portrait disc (`r <= 0.62 * disc_radius` to exclude the golden selection ring and
/// outer edge antialiasing).
///
/// Returns `None` when the frame is too small (`< 64×64`), no right-sidebar slot has a clear
/// golden selection ring, or the sampled disc interior is completely flat (synthetic blank/noise).
#[must_use]
pub fn extract_selected_sidebar_portrait_signature(
    frame: &Frame,
) -> Option<SidebarPortraitSignature> {
    let fp = compute_right_sidebar_fingerprint(frame)?;
    let slot_idx = dominant_sidebar_golden_slot(&fp)?;

    let width = frame.width();
    let height = frame.height();
    let w_f = f64::from(width);
    let h_f = f64::from(height);
    let frame_w = width as usize;
    let rgba = frame.rgba();

    let xc_f = SIDEBAR_PORTRAIT_CENTER_X * w_f;
    let yc_f = SIDEBAR_PORTRAIT_CENTER_YS[slot_idx] * h_f;

    // Sample strictly inside `r <= 0.62 * disc_radius` (`disc_rx = 0.020*w`, `disc_ry = 0.036*h`)
    // to exclude the golden selection ring, outer border, and edge antialiasing.
    let inner_rx = (0.62 * 0.020 * w_f).max(2.0);
    let inner_ry = (0.62 * 0.036 * h_f).max(2.0);

    let bx0 = (xc_f - inner_rx).floor().clamp(0.0, w_f - 1.0) as u32;
    let bx1 = (xc_f + inner_rx).ceil().clamp(f64::from(bx0 + 1), w_f) as u32;
    let by0 = (yc_f - inner_ry).floor().clamp(0.0, h_f - 1.0) as u32;
    let by1 = (yc_f + inner_ry).ceil().clamp(f64::from(by0 + 1), h_f) as u32;
    let bw = bx1 - bx0;
    let bh = by1 - by0;

    let mut cells_rgb = [(0.0f64, 0.0f64, 0.0f64); 16];
    let mut y_sum_all = 0.0f64;

    for gy in 0..4u32 {
        let cy0 = by0 + (gy * bh) / 4;
        let cy1 = (by0 + ((gy + 1) * bh) / 4).max(cy0 + 1).min(height);
        for gx in 0..4u32 {
            let cx0 = bx0 + (gx * bw) / 4;
            let cx1 = (bx0 + ((gx + 1) * bw) / 4).max(cx0 + 1).min(width);

            let mut r_in = 0.0f64;
            let mut g_in = 0.0f64;
            let mut b_in = 0.0f64;
            let mut cnt_in = 0u64;

            let mut r_all = 0.0f64;
            let mut g_all = 0.0f64;
            let mut b_all = 0.0f64;
            let mut cnt_all = 0u64;

            for py in cy0..cy1 {
                let dy = (f64::from(py) + 0.5 - yc_f) / inner_ry;
                let dy_sq = dy * dy;
                let row_base = py as usize * frame_w;
                for px in cx0..cx1 {
                    let idx = (row_base + px as usize) * 4;
                    let r = f64::from(rgba[idx]);
                    let g = f64::from(rgba[idx + 1]);
                    let b = f64::from(rgba[idx + 2]);
                    r_all += r;
                    g_all += g;
                    b_all += b;
                    cnt_all += 1;

                    let dx = (f64::from(px) + 0.5 - xc_f) / inner_rx;
                    if dx * dx + dy_sq <= 1.0 {
                        r_in += r;
                        g_in += g;
                        b_in += b;
                        cnt_in += 1;
                    }
                }
            }

            let (mr, mg, mb) = if cnt_in > 0 {
                let n = cnt_in as f64;
                (r_in / n, g_in / n, b_in / n)
            } else if cnt_all > 0 {
                let n = cnt_all as f64;
                (r_all / n, g_all / n, b_all / n)
            } else {
                (0.0, 0.0, 0.0)
            };

            let cell_idx = (gy * 4 + gx) as usize;
            cells_rgb[cell_idx] = (mr, mg, mb);
            y_sum_all += 0.2126 * mr + 0.7152 * mg + 0.0722 * mb;
        }
    }

    let mean_y = y_sum_all / 16.0;
    // Mild illumination gain normalization absorbs subtle tab glow / compression shifts while
    // preserving genuine dark-vs-bright hair/skin contrast between different characters.
    let gain = (128.0 / mean_y.max(24.0)).clamp(0.75, 1.35);

    let mut sig = [0u8; 48];
    let mut min_y = 255u8;
    let mut max_y = 0u8;
    let mut min_c = 255u8;
    let mut max_c = 0u8;

    for (cell_idx, &(r, g, b)) in cells_rgb.iter().enumerate() {
        let rs = (r * gain).clamp(0.0, 255.0);
        let gs = (g * gain).clamp(0.0, 255.0);
        let bs = (b * gain).clamp(0.0, 255.0);

        let y = (0.2126 * rs + 0.7152 * gs + 0.0722 * bs)
            .round()
            .clamp(0.0, 255.0) as u8;
        let rg = ((rs - gs) * 0.5 + 128.0).round().clamp(0.0, 255.0) as u8;
        let by = ((bs - (0.2126 * rs + 0.7152 * gs + 0.0722 * bs)) * 0.5 + 128.0)
            .round()
            .clamp(0.0, 255.0) as u8;

        min_y = min_y.min(y);
        max_y = max_y.max(y);
        min_c = min_c.min(rg).min(by);
        max_c = max_c.max(rg).max(by);

        let base = cell_idx * 3;
        sig[base] = y;
        sig[base + 1] = rg;
        sig[base + 2] = by;
    }

    // Reject completely uniform solid-color interiors (never a real character avatar).
    if max_y.saturating_sub(min_y) < 6 && max_c.saturating_sub(min_c) < 6 {
        return None;
    }

    Some(sig)
}

/// Computes the normalized mean per-channel L1 distance (`0.0..=1.0`) between two
/// [`SidebarPortraitSignature`] vectors.
#[must_use]
pub fn sidebar_portrait_distance(
    a: &SidebarPortraitSignature,
    b: &SidebarPortraitSignature,
) -> f32 {
    let sum_abs: u32 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| u32::from(x.abs_diff(y)))
        .sum();
    (sum_abs as f32) / (48.0 * 255.0)
}

/// Matches a queried [`SidebarPortraitSignature`] against a cache of learned
/// `(resonator_id, signature)` pairs.
///
/// Returns `Some(resonator_id)` ONLY when:
/// - `cache.len() == 1`: `best_dist <= SIDEBAR_PORTRAIT_SINGLE_CANDIDATE_MAX_DIST`
/// - `cache.len() >= 2`: `best_dist <= SIDEBAR_PORTRAIT_MAX_MATCH_DIST` AND
///   `second_best_dist - best_dist >= SIDEBAR_PORTRAIT_MIN_MARGIN`
///
/// This guarantees that unseen character portraits never false-match an already-learned character.
#[must_use]
pub fn match_sidebar_portrait_signature<'a>(
    query: &SidebarPortraitSignature,
    cache: &'a [(String, SidebarPortraitSignature)],
) -> Option<&'a str> {
    if cache.is_empty() {
        return None;
    }

    let mut best_id: Option<&'a str> = None;
    let mut best_dist = f32::INFINITY;
    let mut second_dist = f32::INFINITY;

    for (id, sig) in cache {
        let d = sidebar_portrait_distance(query, sig);
        if d < best_dist {
            second_dist = best_dist;
            best_dist = d;
            best_id = Some(id.as_str());
        } else if d < second_dist {
            second_dist = d;
        }
    }

    let matched = best_id?;
    if cache.len() == 1 {
        if best_dist <= SIDEBAR_PORTRAIT_SINGLE_CANDIDATE_MAX_DIST {
            Some(matched)
        } else {
            None
        }
    } else if best_dist <= SIDEBAR_PORTRAIT_MAX_MATCH_DIST
        && (second_dist - best_dist) >= SIDEBAR_PORTRAIT_MIN_MARGIN
    {
        Some(matched)
    } else {
        None
    }
}

/// Calibrated 16:9 normalized wide lower Forte strip covering all 5 skill badges and their
/// labels (`x: 0.14..0.86, y: 0.56..0.95`) for 1-call Pass 0 OCR.
const FORTE_WIDE_STRIP_ROI_16_9: NormalizedRect = NormalizedRect {
    x: 0.140,
    y: 0.560,
    w: 0.720,
    h: 0.390,
};

/// Extracts all explicit Forte skill level tokens (`Lv.1..10`, `Lv.1..10/10`, `Niv.1..10`, or
/// `<1..10>/10`) from a single wide-strip OCR line in left-to-right order.
///
/// Rejects bare digits without `Lv.`/`/10` and bare `/10` denominators so background noise never
/// produces false positives.
fn extract_explicit_forte_levels_from_line(line: &str) -> Vec<u8> {
    let chars: Vec<char> = line.chars().collect();
    let lower: Vec<char> = chars.iter().map(|ch| ch.to_ascii_lowercase()).collect();
    let len = chars.len();
    let mut levels = Vec::new();

    let is_one_like = |ch: char| matches!(ch, '1' | 'l' | 'I' | '|');
    let is_zero_like = |ch: char| matches!(ch, '0' | 'O' | 'o');
    let is_slash_like_glyph = |ch: char| matches!(ch, 'l' | 'I' | '|');

    let split_merged_slash_ten = |slice: &[char]| -> Option<Option<u8>> {
        if slice.len() >= 3
            && slice.len() <= 5
            && is_slash_like_glyph(slice[slice.len() - 3])
            && is_one_like(slice[slice.len() - 2])
            && is_zero_like(slice[slice.len() - 1])
        {
            let prefix = &slice[..slice.len() - 3];
            if prefix.is_empty() {
                return Some(None);
            }
            let num_str: String = prefix.iter().collect();
            return Some(parse_normalized_forte_level_token(&num_str));
        }
        None
    };

    let mut i = 0usize;
    while i < len {
        let prev_is_alnum = i > 0 && chars[i - 1].is_ascii_alphanumeric();

        // 1. Explicit `Lv.` / `Iv.` / `1v.` / `|v.` / `Niv.` prefix.
        let after_prefix = if !prev_is_alnum
            && i + 2 <= len
            && matches!(lower[i], 'l' | 'i' | '1' | '|')
            && lower[i + 1] == 'v'
        {
            Some(i + 2)
        } else if !prev_is_alnum
            && i + 3 <= len
            && ((matches!(lower[i], 'l' | 'i' | '1' | '|')
                && chars[i + 1] == ' '
                && lower[i + 2] == 'v')
                || (lower[i] == 'n' && lower[i + 1] == 'i' && lower[i + 2] == 'v'))
        {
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
                let slice = &chars[start..pos];
                let parsed = if let Some(merged) = split_merged_slash_ten(slice) {
                    merged
                } else if slice.len() == 1
                    && is_one_like(slice[0])
                    && pos + 1 < len
                    && is_timer_horizontal_space(chars[pos])
                    && is_zero_like(chars[pos + 1])
                    && (pos + 2 >= len || !is_forte_digit_like(chars[pos + 2]))
                {
                    pos += 2;
                    Some(10)
                } else {
                    let token: String = slice.iter().collect();
                    parse_normalized_forte_level_token(&token)
                };

                if let Some(level) = parsed {
                    levels.push(level);
                    // Skip optional trailing `/10` so it isn't parsed a second time.
                    let mut tail = pos;
                    while tail < len && chars[tail].is_whitespace() {
                        tail += 1;
                    }
                    if tail < len && matches!(chars[tail], '/' | '\\') {
                        tail += 1;
                        while tail < len && chars[tail].is_whitespace() {
                            tail += 1;
                        }
                        while tail < len && is_forte_digit_like(chars[tail]) {
                            tail += 1;
                        }
                        pos = tail;
                    }
                    i = pos;
                    continue;
                }
            }
        }

        // 2. Explicit `<1..=10>/10` fraction without a preceding `Lv.` prefix.
        if matches!(chars[i], '/' | '\\') {
            let mut right = i + 1;
            while right < len && chars[right].is_whitespace() {
                right += 1;
            }
            let right_start = right;
            while right < len && is_forte_digit_like(chars[right]) {
                right += 1;
            }
            let right_token: String = chars[right_start..right].iter().collect();
            if parse_normalized_forte_level_token(&right_token) == Some(10) {
                let mut left_end = i;
                while left_end > 0 && chars[left_end - 1].is_whitespace() {
                    left_end -= 1;
                }
                let mut left_start = left_end;
                while left_start > 0 && is_forte_digit_like(chars[left_start - 1]) {
                    left_start -= 1;
                }
                if left_end > left_start {
                    let parsed = if left_end - left_start == 1
                        && is_zero_like(chars[left_start])
                        && left_start >= 2
                        && is_timer_horizontal_space(chars[left_start - 1])
                        && is_one_like(chars[left_start - 2])
                        && (left_start < 3 || !is_forte_digit_like(chars[left_start - 3]))
                    {
                        Some(10)
                    } else {
                        let token: String = chars[left_start..left_end].iter().collect();
                        parse_normalized_forte_level_token(&token)
                    };
                    if let Some(level) = parsed {
                        levels.push(level);
                        i = right;
                        continue;
                    }
                }
            }
        }

        i += 1;
    }

    levels
}

/// Finds all unambiguous Forte tree label mentions (`(byte_offset, skill_index)`) inside a single
/// lowercased ASCII-folded line.
fn find_forte_tree_labels_in_line(folded_line: &str) -> Vec<(usize, usize)> {
    const LABEL_PATTERNS: [(&str, usize); 11] = [
        ("normal attack", 0),
        ("basic attack", 0),
        ("attaque normale", 0),
        ("attaque de base", 0),
        ("resonance skill", 1),
        ("competence resonatrice", 1),
        ("forte circuit", 2),
        ("circuit de forte", 2),
        ("resonance liberation", 3),
        ("liberation resonatrice", 3),
        ("intro skill", 4),
    ];

    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut seen = [false; 5];
    for &(pat, idx) in &LABEL_PATTERNS {
        if !seen[idx] {
            if let Some(pos) = folded_line.find(pat) {
                seen[idx] = true;
                found.push((pos, idx));
            }
        }
    }
    if !seen[4] {
        for pat in ["competence d'intro", "competence intro"] {
            if let Some(pos) = folded_line.find(pat) {
                found.push((pos, 4));
                break;
            }
        }
    }
    found.sort_by_key(|&(pos, _)| pos);
    found
}

/// Parses Forte skill levels (`[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`)
/// from a single wide-strip OCR read (`x: 0.14..0.86, y: 0.56..0.95`).
///
/// Associates explicit `Lv.X/10` tokens using:
/// 1. Same-line tree labels (`Normal Attack`, `Resonance Skill`, `Forte Circuit`, `Resonance Liberation`, `Intro Skill`),
/// 2. Arch-layout next-line tree labels directly beneath each badge row,
/// 3. Unambiguous 5-token layouts (`[1, 2, 2]` WuWa arch rows or a single 5-token row).
///
/// Unresolved slots keep `mask[idx] = false` so callers fall back to individual badge crops only
/// for missing skills.
#[must_use]
pub fn parse_forte_wide_strip_ocr(raw_text: &str) -> ([u8; 5], [bool; 5]) {
    let mut levels = [1u8; 5];
    let mut mask = [false; 5];

    let lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return (levels, mask);
    }

    let folded_lines: Vec<String> = lines
        .iter()
        .map(|line| line.chars().map(fold_latin_char).collect())
        .collect();
    let line_levels: Vec<Vec<u8>> = lines
        .iter()
        .map(|line| extract_explicit_forte_levels_from_line(line))
        .collect();
    let mut line_consumed = vec![false; lines.len()];

    // Strategy 1: Same-line tree label + explicit level association.
    for (idx, toks) in line_levels.iter().enumerate() {
        if toks.is_empty() {
            continue;
        }
        let labels = find_forte_tree_labels_in_line(&folded_lines[idx]);
        if !labels.is_empty() && labels.len() == toks.len() {
            for (&(_, skill_idx), &lv) in labels.iter().zip(toks.iter()) {
                if !mask[skill_idx] {
                    levels[skill_idx] = lv;
                    mask[skill_idx] = true;
                }
            }
            line_consumed[idx] = true;
        }
    }

    // Strategy 2: Next-line arch label association (WuWa prints the skill name directly below `Lv.X/10`).
    for (idx, toks) in line_levels.iter().enumerate() {
        if toks.is_empty() || line_consumed[idx] {
            continue;
        }
        let mut below = String::new();
        for next_idx in (idx + 1)..lines.len().min(idx + 3) {
            if !line_levels[next_idx].is_empty() {
                break;
            }
            if !below.is_empty() {
                below.push(' ');
            }
            below.push_str(&folded_lines[next_idx]);
        }
        if below.is_empty() {
            continue;
        }

        let has_forte = below.contains("forte") || below.contains("circuit");
        let has_resonance = below.contains("resonance") || below.contains("resonatrice");
        let has_liberation = below.contains("liberation");
        let has_normal = below.contains("normal")
            || below.contains("basic")
            || below.contains("attaque normale")
            || below.contains("attaque de base");
        let has_intro = below.contains("intro");
        let has_bottom_anchor = has_normal
            || has_intro
            || below.contains("attack")
            || below.contains("attaque")
            || below.contains("outro")
            || below.contains("tune");

        if toks.len() == 1 {
            let matched_slot = if has_forte && !has_normal && !has_intro && !has_liberation {
                Some(2)
            } else if has_normal && !has_intro && !has_forte {
                Some(0)
            } else if has_intro && !has_normal && !has_forte {
                Some(4)
            } else if has_liberation && !below.contains("skill") {
                Some(3)
            } else if has_resonance && below.contains("skill") && !has_liberation {
                Some(1)
            } else {
                None
            };
            if let Some(slot) = matched_slot {
                if !mask[slot] {
                    levels[slot] = toks[0];
                    mask[slot] = true;
                }
                line_consumed[idx] = true;
            }
        } else if toks.len() == 2 {
            if has_resonance || has_liberation {
                if !mask[1] {
                    levels[1] = toks[0];
                    mask[1] = true;
                }
                if !mask[3] {
                    levels[3] = toks[1];
                    mask[3] = true;
                }
                line_consumed[idx] = true;
            } else if has_bottom_anchor {
                if !mask[0] {
                    levels[0] = toks[0];
                    mask[0] = true;
                }
                if !mask[4] {
                    levels[4] = toks[1];
                    mask[4] = true;
                }
                line_consumed[idx] = true;
            }
        }
    }

    // Strategy 3: Unambiguous 5-token shape fallback (`[1, 2, 2]` arch or single 5-token line).
    if mask.iter().any(|&ok| !ok) {
        let non_empty_rows: Vec<&Vec<u8>> = line_levels.iter().filter(|r| !r.is_empty()).collect();
        let total_tokens: usize = non_empty_rows.iter().map(|r| r.len()).sum();
        if total_tokens == 5 {
            if non_empty_rows.len() == 3
                && non_empty_rows[0].len() == 1
                && non_empty_rows[1].len() == 2
                && non_empty_rows[2].len() == 2
            {
                let arch_map = [
                    (2usize, non_empty_rows[0][0]),
                    (1, non_empty_rows[1][0]),
                    (3, non_empty_rows[1][1]),
                    (0, non_empty_rows[2][0]),
                    (4, non_empty_rows[2][1]),
                ];
                for (slot, lv) in arch_map {
                    if !mask[slot] {
                        levels[slot] = lv;
                        mask[slot] = true;
                    }
                }
            } else if non_empty_rows.len() == 1 && non_empty_rows[0].len() == 5 {
                for (slot, &lv) in non_empty_rows[0].iter().enumerate() {
                    if !mask[slot] {
                        levels[slot] = lv;
                        mask[slot] = true;
                    }
                }
            }
        }
    }

    (levels, mask)
}

/// Extracts all 5 Forte skill levels (`Lv.1..10`) and 10 upper bonus node flags from a 16:9
/// Character Forte screen frame.
///
/// Immediately returns `None` on non-Forte screens via [`detect_forte_bonus_nodes`].
/// Runs a fast 1-call Pass 0 on the wide lower Forte strip (`x: 0.14..0.86, y: 0.56..0.95`),
/// then falls back to individual per-badge crops (`preprocess_forte_level_crop_for_ocr` + raw)
/// ONLY for any skill index `0..5` that Pass 0 did not parse, defaulting unreadable skills to `1`
/// while recording `parsed_skill_mask[idx] = false`.
#[must_use]
pub fn extract_forte_screen_with_ocr(
    frame: &Frame,
    ocr: &dyn OcrEngine,
) -> Option<ForteScreenDetection> {
    let (bonus_nodes_unlocked, bonus_node_flags) = detect_forte_bonus_nodes(frame)?;
    let mut skill_levels = [1u8; 5];
    let mut parsed_skill_mask = [false; 5];

    // Pass 0: Single-call wide lower Forte strip OCR (faster and far more reliable on Windows.Media.Ocr).
    if let Ok((sw, sh, srgba)) = crop_roi_rgba(frame, FORTE_WIDE_STRIP_ROI_16_9) {
        if let Ok(strip_frame) = Frame::try_new(frame.timestamp_ms, sw, sh, srgba) {
            if let Ok(strip_text) = ocr.read_text(&strip_frame) {
                let (strip_levels, strip_mask) = parse_forte_wide_strip_ocr(&strip_text);
                for idx in 0..5 {
                    if strip_mask[idx] {
                        skill_levels[idx] = strip_levels[idx];
                        parsed_skill_mask[idx] = true;
                    }
                }
            }
        }
    }

    // Fallback: individual per-badge crops ONLY for skills not yet parsed by Pass 0.
    for (idx, roi) in FORTE_SKILL_LEVEL_ROIS_16_9.iter().enumerate() {
        if parsed_skill_mask[idx] {
            continue;
        }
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
            parsed_skill_mask[idx] = true;
        }
    }

    Some(ForteScreenDetection {
        skill_levels,
        parsed_skill_mask,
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

/// Returns the strict maximum valid countdown minutes for `mode`:
/// `Toa => 6`, `WhiWa => 3`, `None => 10`.
#[inline]
const fn max_timer_minutes_for_mode(mode: Option<EndgameMode>) -> u32 {
    match mode {
        Some(EndgameMode::Toa) => 6,
        Some(EndgameMode::WhiWa) => 3,
        None => 10,
    }
}

/// Mode-aware countdown timer parser enforcing strict upper minute bounds across all tiers:
/// - `Some(EndgameMode::Toa)` -> `mins <= 6`
/// - `Some(EndgameMode::WhiWa)` -> `mins <= 3`
/// - `None` -> `mins <= 10` (max `659.99s`)
///
/// Prevents desktop clock leaks (`"14:35"`), implausible OCR garbage (`"74:52:03"`),
/// comma-separated damage numbers (`"12,34,56"`), and cross-line merges (`"Wave 2\n15\n30"`).
#[must_use]
pub fn parse_timer_text_for_mode(raw: &str, mode: Option<EndgameMode>) -> Option<f64> {
    let max_mins = max_timer_minutes_for_mode(mode);
    let normalized = normalize_timer_ocr(raw);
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
            let sep2 = chars[sep2_idx];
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

            // Reject 4-part separator chains (e.g. `"04,52,03,99"`).
            let mut after_cs = cs_end;
            while after_cs < len && is_timer_horizontal_space(chars[after_cs]) {
                after_cs += 1;
            }
            if after_cs < len && is_timer_separator(chars[after_cs]) {
                let mut after_sep3 = after_cs + 1;
                while after_sep3 < len && is_timer_horizontal_space(chars[after_sep3]) {
                    after_sep3 += 1;
                }
                if after_sep3 < len && chars[after_sep3].is_ascii_digit() {
                    continue;
                }
            }

            // Non-colon separator pairs (`.` / `,` / `;` with zero `:`) require strict 2-digit
            // `MM`, `SS`, `CC` groups so arbitrary comma/dot damage numbers don't leak through.
            let has_colon = sep1 == ':' || sep2 == ':';
            if !has_colon && (min_len != 2 || cs_len != 2) {
                continue;
            }

            let (Some(mins), Some(secs), Some(centis)) = (
                parse_ascii_u32_slice(&chars[min_start..min_end]),
                parse_ascii_u32_slice(&chars[sec_start..sec_end]),
                parse_ascii_u32_slice(&chars[cs_start..cs_end]),
            ) else {
                continue;
            };
            if mins <= max_mins && secs < 60 && centis < 100 {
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

        // Case A: `MM SS<sep>CC` (left is SS (2 digits), right is CC (1..=2 digits), preceded by horizontal space + MM (1..=2 digits <= max_mins)).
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
                        if mins <= max_mins && secs < 60 && centis < 100 {
                            return Some(
                                f64::from(mins * 60 + secs) + centis_fraction(centis, right_len),
                            );
                        }
                    }
                }
            }
        }

        // Case B: `MM<sep>SS CC` (left is MM (1..=2 digits <= max_mins), right is SS (2 digits < 60), followed by horizontal space + CC (1..=2 digits)).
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
                        if mins <= max_mins && secs < 60 && centis < 100 {
                            return Some(
                                f64::from(mins * 60 + secs) + centis_fraction(centis, post_len),
                            );
                        }
                    }
                }
            }
        }
    }

    // Tier 2: 2-part `MM:SS` timers (strictly requires `:` and `mins <= max_mins` so desktop
    // clocks like `"14:35"` and decimal numbers like `"12.34"` are ignored).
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
        if mins <= max_mins && secs < 60 {
            return Some(f64::from(mins * 60 + secs));
        }
    }

    // Tier 3: Fallback per-line 3-group space-separated `MM SS CC` (e.g. `"04 52 03"` or
    // `"04 52 3"`) when OCR drops both colons — evaluated strictly line-by-line so separate
    // lines such as `"Wave 2\n15\n30"` can never merge into `02:15:30`.
    for line in normalized.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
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
            if mins <= max_mins && secs < 60 && centis < 100 {
                return Some(f64::from(mins * 60 + secs) + centis_fraction(centis, cs_tok.len()));
            }
        }
    }

    // Tier 4: Isolated 6-digit contiguous `MMSSCC` token (e.g. `"005479"` -> `00:54:79` = `54.79s`)
    // when OCR drops both colons and merges all 6 digits together.
    let tier4_max_mins = max_mins.min(5);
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
                    if mins <= tier4_max_mins && secs < 60 && centis < 100 {
                        return Some(f64::from(mins * 60 + secs) + f64::from(centis) / 100.0);
                    }
                }
            }
        }
    }

    None
}

/// Extracts a `MM:SS:CC` or `MM:SS` countdown timer from OCR text and returns remaining seconds
/// (default upper bound `mins <= 10`, i.e. max `659.99s`).
///
/// Supports ToA/WhiWa centisecond timers (e.g. `"04:52:03"`, `"04: 52: 03"`, `"01 : 20 : 05"`,
/// `"O4:52:03"`, `"0l:20:05"`, `"04.52.03"`, `"04,52,03"`, `"04:52,03"`), mixed single-dropped-
/// colon 3-group outputs (`"04 52:03"`, `"04:52 03"`), per-line space-separated 3-group outputs
/// (`"04 52 03"`), and minute-second timers (`"02:45"` → `165.0`), while rejecting out-of-range
/// minutes (`> 10`), seconds (`>= 60`), or invalid centiseconds (`>= 100`).
#[must_use]
pub fn parse_timer_text(ocr_text: &str) -> Option<f64> {
    parse_timer_text_for_mode(ocr_text, None)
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

/// Scans a grouped numeric token starting at `chars[start]` (merging thousands segments
/// separated by `,`, `.`, or space/NBSP followed by exactly 3 digits) and returns
/// `(Option<parsed_value>, next_index)`.
///
/// Always returns `next_index` past the entire grouped numeric token so rejected spikes like
/// `"124,580"` cannot have their trailing `"580"` re-parsed as a separate score. Rejects
/// wave fractions (`1/4`), duration tokens (`120s`), tokens attached to a leading ASCII letter
/// (`N2`), and implausible damage spikes (`> 50_000`).
fn scan_whiwa_numeric_at(chars: &[char], start: usize) -> (Option<u32>, usize) {
    let len = chars.len();
    if start >= len || !chars[start].is_ascii_digit() {
        return (None, start);
    }

    let mut i = start;
    let mut digits = String::new();
    while i < len && chars[i].is_ascii_digit() {
        digits.push(chars[i]);
        i += 1;
    }

    // Merge grouped thousands segments separated by ',', '.', or a single space/NBSP
    // followed by exactly 3 digits (not immediately followed by a 4th digit) BEFORE validating
    // so rejected >50_000 spikes like `"124,580"` are consumed atomically.
    let first_group_end = i;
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

    // Reject digits glued to a preceding letter (e.g. `"N2"` from the Resonator sidebar icon).
    if start > 0 && chars[start - 1].is_ascii_alphabetic() {
        return (None, i);
    }

    // Skip wave-fraction tokens like `1/4` or `2 / 4` (e.g. `"Waves: 1/4"`).
    let mut prev_non_space = start;
    while prev_non_space > 0 && is_timer_horizontal_space(chars[prev_non_space - 1]) {
        prev_non_space -= 1;
    }
    let after_slash = prev_non_space > 0 && chars[prev_non_space - 1] == '/';

    let mut next_non_space = first_group_end;
    while next_non_space < len && is_timer_horizontal_space(chars[next_non_space]) {
        next_non_space += 1;
    }
    let before_slash = next_non_space < len && chars[next_non_space] == '/';

    if after_slash || before_slash {
        return (None, first_group_end);
    }

    // Reject duration tokens immediately followed (no space) by `'s'` or `'S'` (e.g. `"120s"`).
    if (first_group_end < len && matches!(chars[first_group_end], 's' | 'S'))
        || (i < len && matches!(chars[i], 's' | 'S'))
    {
        return (None, i);
    }

    let parsed = digits
        .parse::<u32>()
        .ok()
        .filter(|&value| value <= MAX_PLAUSIBLE_WHIWA_SCORE);
    (parsed, i)
}

/// Extracts a Whimpering Wastes integer score from OCR text with explicit label-anchoring
/// control:
/// - Rejects English and French Tower of Adversity objective cues (`"at least"`, `"tower"`,
///   `"floor"`, `"clear the challenge"`, `"tour"`, `"étage"`, `"etage"`, `"terminez"`,
///   `"complétez"`, `"complete challenge"`, `"defeat"`, `"vaincre"`, `"120 s"`, `"180 s"`,
///   `"300 s"`).
/// - When a WhiWa score label (`"total"`, `"points"`, `"point"`, `"pamis"`, `"score"`, `"pts"`,
///   or a non-wave/non-timer `":"`) is present, extracts ONLY the numeric token immediately
///   anchored to that label — never taking `max()` against stray floating damage numbers.
/// - When `require_label == true` (used in `Auto` mode when `mode == None`), REQUIRES a
///   recognizable score cue (`"total"`, `"point"`, `"pamis"`, `"score"`, `"pts"`, or `":"` with
///   value `>= 10`), eliminating phantom menu/ToA scores (`"N2"`, `"4 Complete Challenge"`,
///   `"26 et e e"`).
/// - Even when `require_label == false` (`mode == Some(EndgameMode::WhiWa)`), rejects bare
///   single-digit numbers `< 10` unless preceded by a label (e.g. `"Total Points: 0"` stays
///   valid while bare `"N2"` / `"2"` / `"4"` are rejected).
#[must_use]
pub fn parse_whiwa_score_for_mode(raw: &str, require_label: bool) -> Option<u32> {
    let lower = raw.to_lowercase();
    const REJECT_CUES: [&str; 19] = [
        "at least",
        "tower",
        "floor",
        "clear the challenge",
        "tour",
        "étage",
        "etage",
        "terminez",
        "complétez",
        "completez",
        "complete challenge",
        "defeat",
        "vaincre",
        "120 s",
        "180 s",
        "300 s",
        "first half points",
        "proceed to second half",
        "second half points",
    ];
    if REJECT_CUES.iter().any(|cue| lower.contains(cue)) {
        return None;
    }

    let normalized = normalize_whiwa_score_ocr(raw);
    let chars: Vec<char> = normalized.chars().collect();
    let lower_chars: Vec<char> = chars.iter().map(|ch| ch.to_ascii_lowercase()).collect();
    let len = chars.len();

    let matches_word_at = |pos: usize, word: &[char]| -> bool {
        if pos + word.len() > len {
            return false;
        }
        let left_ok = pos == 0 || !lower_chars[pos - 1].is_ascii_alphabetic();
        let right_ok =
            pos + word.len() == len || !lower_chars[pos + word.len()].is_ascii_alphabetic();
        left_ok && right_ok && lower_chars[pos..pos + word.len()] == *word
    };

    // Helper: after a score label ends at `pos`, skips separator punctuation/whitespace
    // (and an optional secondary label word like `"points"`/`"pamis"`/`"pts"` after `"total"`)
    // and extracts the single numeric token immediately following it.
    let extract_immediately_after_label = |mut pos: usize| -> Option<u32> {
        loop {
            while pos < len
                && (chars[pos].is_whitespace() || matches!(chars[pos], ':' | '-' | '.' | '='))
            {
                pos += 1;
            }
            if pos >= len {
                return None;
            }
            if chars[pos].is_ascii_digit() {
                return scan_whiwa_numeric_at(&chars, pos).0;
            }
            // OCR frequently reads zero `0` after `"Total Points:"` / `"Total Pamis:"` / `"Points:"`
            // as `()` or standalone `O`/`o` (e.g. `"Total Points: ()"`).
            if chars[pos] == '('
                && pos + 1 < len
                && chars[pos + 1] == ')'
                && (pos + 2 == len || !chars[pos + 2].is_ascii_alphanumeric())
            {
                return Some(0);
            }
            if matches!(chars[pos], 'O' | 'o')
                && (pos + 1 == len || !chars[pos + 1].is_ascii_alphanumeric())
            {
                return Some(0);
            }
            // Allow a second score label word immediately following `"total"` (e.g.
            // `"Total Points: 1,040"` or `"Total Pamis: 1040"`).
            let mut skipped_word = false;
            for sub in [
                &['p', 'o', 'i', 'n', 't', 's'][..],
                &['p', 'o', 'i', 'n', 't'][..],
                &['p', 'a', 'm', 'i', 's'][..],
                &['s', 'c', 'o', 'r', 'e'][..],
                &['p', 't', 's'][..],
            ] {
                if matches_word_at(pos, sub) {
                    pos += sub.len();
                    skipped_word = true;
                    break;
                }
            }
            if !skipped_word {
                return None;
            }
        }
    };

    // Pass 1: Leading score keywords (`"points"`, `"point"`, `"pamis"`, `"score"`, `"total"`, `"pts"`).
    const LEADING_LABELS: [&[char]; 6] = [
        &['p', 'o', 'i', 'n', 't', 's'],
        &['p', 'o', 'i', 'n', 't'],
        &['p', 'a', 'm', 'i', 's'],
        &['s', 'c', 'o', 'r', 'e'],
        &['t', 'o', 't', 'a', 'l'],
        &['p', 't', 's'],
    ];
    let mut saw_score_keyword = false;
    for i in 0..len {
        for label in LEADING_LABELS {
            if matches_word_at(i, label) {
                saw_score_keyword = true;
                if let Some(value) = extract_immediately_after_label(i + label.len()) {
                    return Some(value);
                }
            }
        }
    }

    // Pass 2: Trailing `"pts"` label immediately after a numeric token (e.g. `"1,040 pts"`).
    let mut i = 0;
    while i < len {
        if chars[i].is_ascii_digit() {
            let (parsed, end) = scan_whiwa_numeric_at(&chars, i);
            if let Some(value) = parsed {
                let mut after = end;
                while after < len && is_timer_horizontal_space(chars[after]) {
                    after += 1;
                }
                if matches_word_at(after, &['p', 't', 's']) {
                    return Some(value);
                }
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }

    // Pass 3: Colon-anchored score cue (`"<label>: <value>"`), skipping `"Waves:"`, `"Wave:"`,
    // `"Time:"`, and timer colons (`"01:20"` where a digit immediately precedes `:`).
    for (colon_idx, &ch) in chars.iter().enumerate() {
        if ch != ':' {
            continue;
        }
        // Skip timer colons like `"01:20"`.
        let mut before = colon_idx;
        while before > 0 && is_timer_horizontal_space(chars[before - 1]) {
            before -= 1;
        }
        if before > 0 && chars[before - 1].is_ascii_digit() {
            continue;
        }
        // Skip non-score labeled prefixes (`"Wave:"`, `"Waves:"`, `"Time:"`, `"Floor:"`, `"Lv:"`).
        let mut word_start = before;
        while word_start > 0 && lower_chars[word_start - 1].is_ascii_alphabetic() {
            word_start -= 1;
        }
        let preceding_word: String = lower_chars[word_start..before].iter().collect();
        if matches!(
            preceding_word.as_str(),
            "wave" | "waves" | "time" | "countdown" | "floor" | "lv"
        ) {
            continue;
        }

        let mut after = colon_idx + 1;
        while after < len && is_timer_horizontal_space(chars[after]) {
            after += 1;
        }
        if let Some(value) = scan_whiwa_numeric_at(&chars, after).0 {
            if !require_label || value >= 10 {
                return Some(value);
            }
        }
    }

    // If a score keyword was present with no adjacent valid score, or if a label is required
    // (Auto mode), do NOT fall back to arbitrary unlabeled numbers in the ROI.
    if require_label || saw_score_keyword {
        return None;
    }

    // Pass 4 (explicit WhiWa mode unlabeled fallback): scan standalone numeric tokens,
    // rejecting bare single-digit numbers `< 10` (like `"2"`, `"4"`, `"N2"`).
    let mut best: Option<u32> = None;
    let mut idx = 0;
    while idx < len {
        if !chars[idx].is_ascii_digit() {
            idx += 1;
            continue;
        }
        let (parsed, end) = scan_whiwa_numeric_at(&chars, idx);
        if let Some(value) = parsed {
            if value >= 10 {
                best = Some(best.map_or(value, |cur| cur.max(value)));
            }
        }
        idx = end.max(idx + 1);
    }

    best
}

/// Extracts a Whimpering Wastes integer score from OCR text, tolerating common OCR digit
/// confusions (`O`/`o`/`Q` -> `0`, `I`/`l`/`|` -> `1`, `S` -> `5` adjacent to digits,
/// `B` -> `8` inside numeric tokens) and thousands separators (`,`, `.`, spaces), while
/// anchoring to labels when present and ignoring bare single-digit noise (`< 10`) and
/// implausible combat damage spikes above `50_000`.
#[must_use]
pub fn parse_whiwa_score(ocr_text: &str) -> Option<u32> {
    parse_whiwa_score_for_mode(ocr_text, false)
}

/// Alias for [`parse_whiwa_score`] provided for callers referencing `parse_whiwa_score_text`.
#[inline]
#[must_use]
pub fn parse_whiwa_score_text(raw: &str) -> Option<u32> {
    parse_whiwa_score(raw)
}

/// Runs multi-pass high-contrast B&W (gated by [`bw_crop_has_plausible_ink`]) + raw fallback OCR
/// on the stage countdown timer ROI, returning `(parsed_secs, trimmed_raw_ocr_text, best_bw_preview)`.
///
/// Skips the WhiWa cyan-only pass when `mode == Some(EndgameMode::Toa)` and enforces mode-aware
/// upper minute bounds via [`parse_timer_text_for_mode`].
#[must_use]
pub fn extract_stage_timer_with_debug(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    mode: Option<EndgameMode>,
) -> (Option<f64>, Option<String>, Option<Frame>) {
    let Ok((w, h, rgba)) = crop_roi_rgba(frame, roi) else {
        return (None, None, None);
    };

    let trim_non_empty = |opt: &Option<String>| {
        opt.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };

    let mut first_raw_text: Option<String> = None;
    let mut best_bw_preview: Option<Frame> = None;

    let mut record_raw = |trimmed: Option<String>| {
        if first_raw_text.is_none() {
            first_raw_text = trimmed;
        }
    };

    // Pass 1: Color-filtered HUD timer binarization (strips colored combat damage numbers).
    if let Ok(bw_frame) =
        threshold_hud_timer_to_bw_padded(w, h, &rgba, 185, 55, 24, frame.timestamp_ms)
    {
        if bw_crop_has_plausible_ink(&bw_frame) {
            let text = ocr.read_text(&bw_frame).ok();
            let trimmed = trim_non_empty(&text);
            if let Some(parsed) = text
                .as_deref()
                .and_then(|t| parse_timer_text_for_mode(t, mode))
            {
                return (Some(parsed), trimmed, Some(bw_frame));
            }
            record_raw(trimmed);
            best_bw_preview = Some(bw_frame);
        } else {
            best_bw_preview = Some(bw_frame);
        }
    }

    // Pass 2: WhiWa cyan-only binarizer (skipped in ToA mode; strips white "Countdown" label
    // and bright water/foam backgrounds, leaving only crisp cyan countdown digits).
    if mode != Some(EndgameMode::Toa) {
        if let Ok(bw_frame) =
            threshold_whiwa_cyan_timer_to_bw_padded(w, h, &rgba, 24, frame.timestamp_ms)
        {
            if bw_crop_has_plausible_ink(&bw_frame) {
                let text = ocr.read_text(&bw_frame).ok();
                let trimmed = trim_non_empty(&text);
                if let Some(parsed) = text
                    .as_deref()
                    .and_then(|t| parse_timer_text_for_mode(t, mode))
                {
                    return (Some(parsed), trimmed, Some(bw_frame));
                }
                record_raw(trimmed);
                if best_bw_preview.is_none() {
                    best_bw_preview = Some(bw_frame);
                }
            }
        }
    }

    // Pass 3: Soft anti-aliased WhiWa cyan + urgent red (< 30s) timer preprocessor.
    if let Ok(soft_frame) = preprocess_whiwa_soft_timer_for_ocr(w, h, &rgba, 24, frame.timestamp_ms)
    {
        if bw_crop_has_plausible_ink(&soft_frame) {
            let text = ocr.read_text(&soft_frame).ok();
            let trimmed = trim_non_empty(&text);
            if let Some(parsed) = text
                .as_deref()
                .and_then(|t| parse_timer_text_for_mode(t, mode))
            {
                return (Some(parsed), trimmed, Some(soft_frame));
            }
            record_raw(trimmed);
            if best_bw_preview.is_none() {
                best_bw_preview = Some(soft_frame);
            }
        }
    }

    // Pass 4: Broader luminance threshold for dimmer/shaded screens.
    if let Ok(bw_frame) =
        threshold_bright_text_to_bw_padded(w, h, &rgba, 155, 24, frame.timestamp_ms)
    {
        if bw_crop_has_plausible_ink(&bw_frame) {
            let text = ocr.read_text(&bw_frame).ok();
            let trimmed = trim_non_empty(&text);
            if let Some(parsed) = text
                .as_deref()
                .and_then(|t| parse_timer_text_for_mode(t, mode))
            {
                return (Some(parsed), trimmed, Some(bw_frame));
            }
            record_raw(trimmed);
            if best_bw_preview.is_none() {
                best_bw_preview = Some(bw_frame);
            }
        }
    }

    // Pass 5: Raw RGBA crop fallback.
    if let Ok(crop) = Frame::try_new(frame.timestamp_ms, w, h, rgba) {
        let text = ocr.read_text(&crop).ok();
        let trimmed = trim_non_empty(&text);
        if let Some(parsed) = text
            .as_deref()
            .and_then(|t| parse_timer_text_for_mode(t, mode))
        {
            return (Some(parsed), trimmed, best_bw_preview);
        }
        record_raw(trimmed);
    }

    (None, first_raw_text, best_bw_preview)
}

/// Runs multi-pass high-contrast B&W (gated by [`bw_crop_has_plausible_ink`]) + raw fallback OCR
/// on the Whimpering Wastes score ROI using mode-aware label enforcement (`require_label = mode.is_none()`),
/// returning `(parsed_score, trimmed_raw_ocr_text)`.
#[must_use]
pub fn extract_whiwa_score_for_mode(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    mode: Option<EndgameMode>,
) -> (Option<u32>, Option<String>) {
    if mode == Some(EndgameMode::Toa) {
        return (None, None);
    }
    let require_label = mode.is_none();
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
        .filter(bw_crop_has_plausible_ink)
        .and_then(|bw_frame| ocr.read_text(&bw_frame).ok());
    let pass1_trimmed = trim_non_empty(&pass1_text);
    if let Some(parsed) = pass1_text
        .as_deref()
        .and_then(|t| parse_whiwa_score_for_mode(t, require_label))
    {
        return (Some(parsed), pass1_trimmed);
    }

    // Pass 2: Broader bright-text luminance threshold for dimmer or gold-tinted HUD digits.
    let pass2_text = threshold_bright_text_to_bw_padded(w, h, &rgba, 155, 24, frame.timestamp_ms)
        .ok()
        .filter(bw_crop_has_plausible_ink)
        .and_then(|bw_frame| ocr.read_text(&bw_frame).ok());
    let pass2_trimmed = trim_non_empty(&pass2_text);
    if let Some(parsed) = pass2_text
        .as_deref()
        .and_then(|t| parse_whiwa_score_for_mode(t, require_label))
    {
        return (Some(parsed), pass2_trimmed);
    }

    // Pass 3: Raw RGBA crop fallback.
    let pass3_text = Frame::try_new(frame.timestamp_ms, w, h, rgba)
        .ok()
        .and_then(|crop| ocr.read_text(&crop).ok());
    let pass3_trimmed = trim_non_empty(&pass3_text);
    if let Some(parsed) = pass3_text
        .as_deref()
        .and_then(|t| parse_whiwa_score_for_mode(t, require_label))
    {
        return (Some(parsed), pass3_trimmed);
    }

    (None, pass1_trimmed.or(pass2_trimmed).or(pass3_trimmed))
}

/// Runs multi-pass high-contrast B&W + raw fallback OCR on the Whimpering Wastes score ROI,
/// returning `(parsed_score, trimmed_raw_ocr_text)`.
#[must_use]
pub fn extract_whiwa_score_with_debug(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
) -> (Option<u32>, Option<String>) {
    extract_whiwa_score_for_mode(frame, roi, ocr, Some(EndgameMode::WhiWa))
}

/// Runs all normalized ROI analyzers (and optional mode-aware OCR on `stage_timer` and
/// `whiwa_score`) to produce a ready-to-ingest [`FrameTelemetrySample`] along with the trimmed
/// raw timer OCR text for live diagnostics.
///
/// When `mode == Some(EndgameMode::Toa)`, Whimpering Wastes score OCR is skipped completely
/// (`whiwa_score = None`) so Tower of Adversity objective text can never leak as phantom points.
/// When `mode == None` (`Auto` mode), WhiWa score OCR requires a recognizable label cue.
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
        let (timer, raw_timer, _bw_preview) =
            extract_stage_timer_with_debug(frame, profile.stage_timer, engine, mode);

        let score = if mode == Some(EndgameMode::Toa) {
            None
        } else {
            extract_whiwa_score_for_mode(frame, profile.whiwa_score, engine, mode).0
        };

        (timer, raw_timer, score)
    } else {
        (None, None, None)
    };

    let combat_active =
        boss_hp_pct.is_some() || timer_remaining_secs.is_some() || whiwa_score.is_some();

    let base_confidence = match (boss_hp_pct, active_slot) {
        (Some(_), Some(_)) => 0.7 * hp_conf + 0.3 * slot_conf,
        (Some(_), None) => hp_conf,
        (None, Some(_)) if timer_remaining_secs.is_some() || whiwa_score.is_some() => {
            slot_conf.max((0.6 * slot_conf + 0.35).min(0.95))
        }
        (None, Some(_)) => slot_conf.min(0.45),
        (None, None) => hp_conf.max(slot_conf).min(0.45),
    };
    let confidence = if timer_remaining_secs.is_some() || whiwa_score.is_some() {
        base_confidence.max(0.75)
    } else if !combat_active {
        base_confidence.min(0.45)
    } else {
        base_confidence
    }
    .clamp(0.0, 1.0);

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

// ============================================================================
// 0-Touch Passive Weapon Bag Card OCR Parser
// ============================================================================

/// Structured weapon details parsed from OCR text of the in-game Backpack → Weapons detail panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedWeaponBagCard {
    /// Matched canonical weapon display name from `known_weapon_names`, if detected.
    pub weapon_name: Option<String>,
    /// Extracted weapon level (`1..=90`), if detected.
    pub level: Option<u8>,
    /// Extracted weapon Syntonization rank (`1..=5`), if detected.
    pub rank: Option<u8>,
    /// Matched canonical Resonator display name currently equipping this weapon, if detected.
    pub equipped_by_resonator: Option<String>,
    /// Non-fatal parsing warnings.
    pub warnings: Vec<String>,
}

fn fold_latin_char(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'ç' | 'Ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        other => other.to_ascii_lowercase(),
    }
}

fn normalize_alnum_spaces(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        let folded = fold_latin_char(ch);
        if folded.is_ascii_alphanumeric() {
            out.push(folded);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn normalize_compact(input: &str) -> String {
    input
        .chars()
        .map(fold_latin_char)
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

fn normalize_ocr_lookalikes(compact: &str) -> String {
    compact
        .chars()
        .map(|ch| match ch {
            '0' => 'o',
            '1' | 'i' => 'l',
            '5' => 's',
            other => other,
        })
        .collect()
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    if a == b {
        return 0;
    }
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.is_empty() {
        return b_bytes.len();
    }
    if b_bytes.is_empty() {
        return a_bytes.len();
    }

    let mut prev: Vec<usize> = (0..=b_bytes.len()).collect();
    let mut curr = vec![0usize; b_bytes.len() + 1];

    for (i, &ca) in a_bytes.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[b_bytes.len()]
}

fn contains_word_bounded(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let left_ok = idx == 0 || bytes[idx - 1] == b' ';
        let right_ok = end == bytes.len() || bytes[end] == b' ';
        if left_ok && right_ok {
            return true;
        }
        let step = haystack[idx..].chars().next().map_or(1, char::len_utf8);
        start = idx + step;
    }
    false
}

fn is_bare_weapon_class_header(raw: &str) -> bool {
    let norm = normalize_alnum_spaces(raw);
    matches!(
        norm.as_str(),
        "broadblade"
            | "sword"
            | "pistols"
            | "gauntlets"
            | "rectifier"
            | "epee"
            | "lame large"
            | "pistolets"
            | "gantelets"
            | "redresseur"
            | "rectificateur"
    )
}

fn candidate_allowed_for_known_name(raw_cand: &str, known_name: &str, weapon_mode: bool) -> bool {
    if !weapon_mode {
        return true;
    }
    if is_bare_weapon_class_header(raw_cand) {
        return false;
    }
    if known_name.contains('#') {
        let has_hash_or_digit =
            raw_cand.contains('#') || raw_cand.chars().any(|c| c.is_ascii_digit());
        if !has_hash_or_digit {
            return false;
        }
        let required_digits: String = known_name.chars().filter(|c| c.is_ascii_digit()).collect();
        if !required_digits.is_empty() {
            let cand_compact = normalize_compact(raw_cand);
            if !cand_compact.contains(&required_digits) {
                return false;
            }
        }
    }
    true
}

/// Normalized ROI covering the weapon title text on the Backpack → Weapons right details panel
/// (`x: 0.688, y: 0.110, w: 0.145, h: 0.052`), excluding the right-hand 3D weapon preview art.
const BACKPACK_WEAPON_TITLE_ROI: NormalizedRect = NormalizedRect {
    x: 0.688,
    y: 0.110,
    w: 0.145,
    h: 0.052,
};

/// Normalized ROI covering the unobstructed left portion of the horizontal rarity accent bar
/// under the Backpack → Weapons header (`x: 0.682, y: 0.376, w: 0.135, h: 0.020`).
const BACKPACK_WEAPON_ACCENT_BAR_ROI: NormalizedRect = NormalizedRect {
    x: 0.682,
    y: 0.376,
    w: 0.135,
    h: 0.020,
};

/// Normalized ROI covering the rarity-colored weapon title text on the Character Menu → Weapon
/// left details panel (`x: 0.105, y: 0.180, w: 0.185, h: 0.048`).
const CHARACTER_WEAPON_TITLE_ROI: NormalizedRect = NormalizedRect {
    x: 0.105,
    y: 0.180,
    w: 0.185,
    h: 0.048,
};

/// Classifies the weapon rarity (`1..=5`) from the weapon title text and (on Backpack screens)
/// horizontal rarity accent bar pixels.
///
/// Maps vivid rarity chroma into:
/// - `Some(5)`: Gold / Amber (`hue 22°..75°`)
/// - `Some(4)`: Purple / Violet (`hue 255°..335°`)
/// - `Some(3)`: Blue / Cyan (`hue 185°..248°`)
/// - `Some(2)`: Green / Emerald (`hue 95°..172°`)
/// - `Some(1)`: Neutral Bright Grey / White (`val >= 0.68`, `sat < 0.16`, negligible chromatic pixels)
/// - `None`: Dark, blank, or chromatically ambiguous crop.
#[must_use]
pub fn classify_weapon_header_rarity(frame: &Frame, is_backpack: bool) -> Option<u8> {
    if frame.width() < 64 || frame.height() < 64 {
        return None;
    }

    let rois: &[NormalizedRect] = if is_backpack {
        &[BACKPACK_WEAPON_TITLE_ROI, BACKPACK_WEAPON_ACCENT_BAR_ROI]
    } else {
        &[CHARACTER_WEAPON_TITLE_ROI]
    };

    let mut fg_count = 0usize;
    let mut sat_count = 0usize;
    let mut neutral_white_count = 0usize;
    // Buckets indexed as [gold_5, purple_4, blue_3, green_2]
    let mut bucket_weights = [0.0f64; 4];

    for &roi in rois {
        let Ok((_, _, rgba)) = crop_roi_rgba(frame, roi) else {
            continue;
        };
        for px in rgba.as_chunks::<4>().0 {
            let (hue, sat, val) = rgb_u8_to_hsv(px[0], px[1], px[2]);
            // Filter dark translucent slate panel background (`val < 0.52`).
            if val < 0.52 {
                continue;
            }
            fg_count += 1;
            if sat >= 0.22 {
                sat_count += 1;
                let w = sat * val;
                if (22.0..=75.0).contains(&hue) {
                    bucket_weights[0] += w; // 5★ Gold / Amber
                } else if (255.0..=335.0).contains(&hue) {
                    bucket_weights[1] += w; // 4★ Purple / Violet
                } else if (185.0..=248.0).contains(&hue) {
                    bucket_weights[2] += w; // 3★ Blue / Cyan
                } else if (95.0..=172.0).contains(&hue) {
                    bucket_weights[3] += w; // 2★ Green
                }
            } else if val >= 0.68 && sat < 0.16 {
                neutral_white_count += 1;
            }
        }
    }

    if fg_count < 12 {
        return None;
    }

    let sat_ratio = (sat_count as f64) / (fg_count as f64);
    let total_bucket_weight: f64 = bucket_weights.iter().sum();

    if sat_count >= 8 && sat_ratio >= 0.12 && total_bucket_weight > 1e-6 {
        let rarities = [5u8, 4u8, 3u8, 2u8];
        let mut best_idx = 0usize;
        let mut best_w = -1.0f64;
        let mut second_w = -1.0f64;
        for (idx, &w) in bucket_weights.iter().enumerate() {
            if w > best_w {
                second_w = best_w;
                best_w = w;
                best_idx = idx;
            } else if w > second_w {
                second_w = w;
            }
        }

        let dominates_total = best_w >= 0.55 * total_bucket_weight;
        let dominates_second = second_w <= 1e-6 || best_w >= 1.5 * second_w;
        if dominates_total && dominates_second {
            return Some(rarities[best_idx]);
        }
        return None;
    }

    let white_ratio = (neutral_white_count as f64) / (fg_count as f64);
    if neutral_white_count >= 12 && white_ratio >= 0.65 && sat_ratio < 0.12 {
        return Some(1);
    }

    None
}

fn fuzzy_match_known_name(candidates: &[String], known_names: &[&str]) -> Option<String> {
    let pairs: Vec<(&str, u8)> = known_names.iter().map(|&n| (n, 0)).collect();
    fuzzy_match_known_name_with_mode_and_rarity(candidates, &pairs, false, None)
}

fn fuzzy_match_known_name_with_mode_and_rarity(
    candidates: &[String],
    known_entries: &[(&str, u8)],
    weapon_mode: bool,
    rarity_hint: Option<u8>,
) -> Option<String> {
    let entries: Vec<(&str, u8, String, String, String, usize)> = known_entries
        .iter()
        .copied()
        .map(|(name, rarity)| (name.trim(), rarity))
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, rarity)| {
            let spaced = normalize_alnum_spaces(name);
            let compact = normalize_compact(name);
            let lookalike = normalize_ocr_lookalikes(&compact);
            let word_count = spaced.split_whitespace().count().max(1);
            (name, rarity, spaced, compact, lookalike, word_count)
        })
        .filter(|(_, _, _, compact, _, _)| !compact.is_empty())
        .collect();

    if entries.is_empty() || candidates.is_empty() {
        return None;
    }

    // Tier 1: Exact normalized full-candidate match (prefer longest canonical name, earliest line).
    // NEVER overridden by `rarity_hint`.
    let mut exact_best: Option<(usize, usize, &str)> = None;
    for (line_idx, cand) in candidates.iter().enumerate() {
        let cand_compact = normalize_compact(cand);
        if cand_compact.is_empty() {
            continue;
        }
        for &(name, _, _, ref compact, _, _) in &entries {
            if !candidate_allowed_for_known_name(cand, name, weapon_mode) {
                continue;
            }
            if cand_compact == *compact {
                let better = match exact_best {
                    None => true,
                    Some((best_len, best_line, _)) => {
                        compact.len() > best_len
                            || (compact.len() == best_len && line_idx < best_line)
                    }
                };
                if better {
                    exact_best = Some((compact.len(), line_idx, name));
                }
            }
        }
    }
    if let Some((_, _, name)) = exact_best {
        return Some(name.to_string());
    }

    // Tier 2: Exact word-bounded substring match inside a candidate line.
    // NEVER overridden by `rarity_hint`.
    let mut substr_best: Option<(usize, usize, &str)> = None;
    for (line_idx, cand) in candidates.iter().enumerate() {
        let cand_spaced = normalize_alnum_spaces(cand);
        if cand_spaced.is_empty() {
            continue;
        }
        for &(name, _, ref spaced, _, _, _) in &entries {
            if !candidate_allowed_for_known_name(cand, name, weapon_mode) {
                continue;
            }
            if spaced.len() >= 4 && contains_word_bounded(&cand_spaced, spaced) {
                let better = match substr_best {
                    None => true,
                    Some((best_len, best_line, _)) => {
                        spaced.len() > best_len
                            || (spaced.len() == best_len && line_idx < best_line)
                    }
                };
                if better {
                    substr_best = Some((spaced.len(), line_idx, name));
                }
            }
        }
    }
    if let Some((_, _, name)) = substr_best {
        return Some(name.to_string());
    }

    // Tier 3: Fuzzy Levenshtein match over full candidates and matching-length word windows.
    // Softly boosts candidates whose rarity matches `rarity_hint` (+0.08).
    const RARITY_HINT_BONUS: f64 = 0.08;
    let mut fuzzy_best: Option<(f64, usize, usize, &str)> = None;
    for (line_idx, cand) in candidates.iter().enumerate() {
        if cand.len() > 72 {
            continue;
        }
        let cand_spaced = normalize_alnum_spaces(cand);
        if cand_spaced.is_empty() {
            continue;
        }
        let words: Vec<&str> = cand_spaced.split_whitespace().collect();

        for &(name, rarity, _, ref compact, ref lookalike, word_count) in &entries {
            if !candidate_allowed_for_known_name(cand, name, weapon_mode) {
                continue;
            }
            let mut slices_to_score: Vec<String> = Vec::new();
            let full_compact = normalize_compact(&cand_spaced);
            if !full_compact.is_empty() {
                slices_to_score.push(full_compact);
            }
            if words.len() > word_count {
                for window in words.windows(word_count) {
                    let joined = window.concat();
                    if !joined.is_empty() {
                        slices_to_score.push(joined);
                    }
                }
            }

            let rarity_bonus =
                if weapon_mode && rarity > 0 && rarity_hint.is_some_and(|hint| hint == rarity) {
                    RARITY_HINT_BONUS
                } else {
                    0.0
                };

            for slice in &slices_to_score {
                let max_len = slice.len().max(compact.len());
                if max_len == 0 {
                    continue;
                }
                let raw_dist = levenshtein_distance(slice, compact);
                let lookalike_dist =
                    levenshtein_distance(&normalize_ocr_lookalikes(slice), lookalike);
                let dist = raw_dist.min(lookalike_dist);

                let passes = if max_len <= 6 {
                    dist <= 1
                } else {
                    let sim = 1.0 - (dist as f64 / max_len as f64);
                    dist <= 4 && sim >= 0.78
                };
                if !passes {
                    continue;
                }

                // Slightly prefer exact character match over lookalike-only match, plus soft rarity bonus.
                let base_sim = 1.0 - (dist as f64 / max_len as f64);
                let sim = (if raw_dist == dist {
                    base_sim
                } else {
                    base_sim - 0.005
                }) + rarity_bonus;
                let better = match fuzzy_best {
                    None => true,
                    Some((best_sim, best_len, best_line, _)) => {
                        sim > best_sim + 1e-9
                            || ((sim - best_sim).abs() <= 1e-9
                                && (compact.len() > best_len
                                    || (compact.len() == best_len && line_idx < best_line)))
                    }
                };
                if better {
                    fuzzy_best = Some((sim, compact.len(), line_idx, name));
                }
            }
        }
    }

    fuzzy_best.map(|(_, _, _, name)| name.to_string())
}

fn is_valid_weapon_level_cap(cap: u16) -> bool {
    matches!(cap, 20 | 40 | 50 | 60 | 70 | 80 | 90)
}

fn parse_leading_u16(s: &str) -> Option<(u16, &str)> {
    let trimmed = s.trim_start();
    let digit_end = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    if digit_end == 0 {
        return None;
    }
    let val = trimmed[..digit_end].parse::<u16>().ok()?;
    Some((val, &trimmed[digit_end..]))
}

fn parse_weapon_level_from_line(line: &str) -> Option<u8> {
    let lower: String = line.chars().map(fold_latin_char).collect();
    let bytes = lower.as_bytes();

    // 1. Explicit level prefixes: "lv", "iv", "1v", "|v", "niv", "level", "niveau".
    let prefixes: &[&str] = &["niveau", "level", "niv", "lv", "iv", "1v", "|v"];
    for &prefix in prefixes {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(prefix) {
            let idx = search_from + rel;
            let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphabetic();
            let after_idx = idx + prefix.len();
            if left_ok && after_idx < lower.len() {
                let rest = lower[after_idx..]
                    .trim_start_matches(|c: char| c == '.' || c == ':' || c.is_whitespace());
                if let Some((lvl, after_lvl)) = parse_leading_u16(rest) {
                    let after_trimmed = after_lvl.trim_start();
                    if let Some(after_slash) = after_trimmed.strip_prefix('/') {
                        if let Some((cap, _)) = parse_leading_u16(after_slash) {
                            if (1..=90).contains(&lvl) && lvl <= cap && (20..=90).contains(&cap) {
                                return u8::try_from(lvl).ok();
                            }
                        }
                    } else if !after_trimmed.starts_with('%') && (1..=90).contains(&lvl) {
                        return u8::try_from(lvl).ok();
                    }
                }
            }
            search_from = idx + prefix.len();
        }
    }

    // 2. Prefix-less fallback: "80/90" or "80 / 90" where cap is a valid weapon ascension cap.
    for (slash_idx, _) in lower.match_indices('/') {
        let left = lower[..slash_idx].trim_end();
        let right = lower[slash_idx + 1..].trim_start();
        let left_digit_start = left
            .char_indices()
            .rev()
            .find(|&(_, c)| !c.is_ascii_digit())
            .map_or(0, |(pos, c)| pos + c.len_utf8());
        let left_num_str = &left[left_digit_start..];
        if left_num_str.is_empty() || left_num_str.len() > 2 {
            continue;
        }
        let Ok(lvl) = left_num_str.parse::<u16>() else {
            continue;
        };
        if let Some((cap, after_cap)) = parse_leading_u16(right) {
            if !after_cap.trim_start().starts_with('%')
                && (1..=90).contains(&lvl)
                && lvl <= cap
                && is_valid_weapon_level_cap(cap)
            {
                return u8::try_from(lvl).ok();
            }
        }
    }

    None
}

fn has_valid_rank_slash_denominator(after_slash: &str) -> bool {
    let trimmed = after_slash.trim_start();
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    // Accept `/5` or `/4` (and single-digit `1..=5`), rejecting multi-digit level caps like `/40` or `/90`.
    digits.len() == 1 && matches!(digits.as_bytes()[0], b'1'..=b'5')
}

fn parse_rank_digit_token(s: &str) -> Option<u8> {
    let trimmed = s.trim_start_matches(|c: char| {
        c == ':' || c == '.' || c == '-' || c == '#' || c.is_whitespace()
    });
    // Never read a bare `/5` denominator as a rank when the numerator is missing.
    if trimmed.starts_with('/') {
        return None;
    }
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    let next = chars.next();
    match first {
        // Explicit `Rank` / `Rang` / `Syntonization` prefix allows a glued passive title
        // immediately after the digit (e.g., `"Rank 1Underworld Requiem"` from real Tesseract
        // OCR) as well as fraction forms `"Rank 3/5"` / `"Rank 3/4"` (always extracting the
        // numerator), while rejecting multi-digit numbers (`"Rank 12"`), decimals (`"Rank 1.5"`),
        // or `%`.
        '1'..='5' => {
            if next == Some('/') {
                let after_slash = chars.as_str();
                if has_valid_rank_slash_denominator(after_slash) {
                    Some((first as u8) - b'0')
                } else {
                    None
                }
            } else if next.is_none_or(|c| !c.is_ascii_digit() && c != '%' && c != '.') {
                Some((first as u8) - b'0')
            } else {
                None
            }
        }
        'i' | 'l' | '|' => {
            if next == Some('/') {
                let after_slash = chars.as_str();
                if has_valid_rank_slash_denominator(after_slash) {
                    Some(1)
                } else {
                    None
                }
            } else if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '%') {
                Some(1)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_weapon_rank_from_line_with_shorthand(line: &str, allow_standalone_r: bool) -> Option<u8> {
    let lower: String = line.chars().map(fold_latin_char).collect();
    let bytes = lower.as_bytes();

    // 1. "Syntonization Rank X" / "Rang de syntonisation X" / "Rank X" / "Rang X" (including `3/5`, `3/4`).
    for keyword in ["syntonization", "syntonisation", "rank", "rang"] {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(keyword) {
            let idx = search_from + rel;
            let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphabetic();
            let after_idx = idx + keyword.len();
            let right_ok = after_idx == lower.len() || !bytes[after_idx].is_ascii_alphabetic();
            if left_ok && right_ok {
                let mut rest = lower[after_idx..].trim_start();
                for sub in ["rank", "rang", "de syntonisation", "lv", "level"] {
                    if let Some(stripped) = rest.strip_prefix(sub) {
                        if stripped
                            .chars()
                            .next()
                            .is_none_or(|c| !c.is_ascii_alphabetic())
                        {
                            rest = stripped.trim_start();
                        }
                    }
                }
                if let Some(rank) = parse_rank_digit_token(rest) {
                    return Some(rank);
                }
            }
            search_from = after_idx;
        }
    }

    if !allow_standalone_r {
        return None;
    }

    // 2. Token-bounded shorthand "R1".."R5" or "R 1".."R 5" (only on short weapon header lines).
    for (idx, _) in lower.match_indices('r') {
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        if !left_ok {
            continue;
        }
        let after = &lower[idx + 1..];
        let trimmed_after = if let Some(stripped) = after.strip_prefix(' ') {
            stripped
        } else {
            after
        };
        let mut chars = trimmed_after.chars();
        if let Some(digit) = chars.next() {
            if ('1'..='5').contains(&digit) {
                let next = chars.next();
                if next == Some('/') {
                    if has_valid_rank_slash_denominator(chars.as_str()) {
                        return Some((digit as u8) - b'0');
                    }
                } else if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != '%' && c != '.') {
                    return Some((digit as u8) - b'0');
                }
            }
        }
    }

    None
}

fn parse_weapon_equipped_resonator(
    lines: &[&str],
    known_resonator_names: &[&str],
) -> Option<String> {
    if known_resonator_names.is_empty() {
        return None;
    }

    for (idx, &line) in lines.iter().enumerate() {
        let lower: String = line.chars().map(fold_latin_char).collect();
        let anchor_end = lower
            .find("equipped")
            .map(|pos| pos + "equipped".len())
            .or_else(|| lower.find("equipe").map(|pos| pos + "equipe".len()));

        let Some(end_idx) = anchor_end else {
            continue;
        };

        let mut trailing = lower[end_idx..].trim_start();
        for prefix in ["by", "par", ":", "-", "·", "."] {
            loop {
                let trimmed = trailing.trim_start();
                if let Some(rest) = trimmed.strip_prefix(prefix) {
                    let is_word = prefix.chars().all(|c| c.is_ascii_alphabetic());
                    if !is_word
                        || rest
                            .chars()
                            .next()
                            .is_none_or(|c| !c.is_ascii_alphanumeric())
                    {
                        trailing = rest.trim_start();
                        continue;
                    }
                }
                break;
            }
        }

        let mut candidates: Vec<String> = Vec::new();
        if !trailing.is_empty() {
            candidates.push(trailing.to_string());
        } else if let Some(&next_line) = lines.get(idx + 1) {
            let next_trimmed = next_line.trim();
            if !next_trimmed.is_empty() {
                candidates.push(next_trimmed.to_string());
            }
        }

        if let Some(matched) = fuzzy_match_known_name(&candidates, known_resonator_names) {
            return Some(matched);
        }
    }

    None
}

/// Parses an `"Equipped by <Resonator>"` / `"Équipé par <Resonator>"` OCR strip against
/// `known_resonator_names`, returning the matched display name when found.
#[must_use]
pub fn parse_equipped_by_resonator_from_ocr(
    raw_ocr_text: &str,
    known_resonator_names: &[&str],
) -> Option<String> {
    let lines: Vec<&str> = raw_ocr_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    parse_weapon_equipped_resonator(&lines, known_resonator_names)
}

fn is_weapon_metadata_or_stat_line(line: &str) -> bool {
    let norm = normalize_alnum_spaces(line);
    if norm.is_empty() {
        return true;
    }
    is_bare_weapon_class_header(line)
        || norm.starts_with("equipped")
        || norm.starts_with("equipe")
        || norm.starts_with("syntonization")
        || norm.starts_with("syntonisation")
        || norm.starts_with("rank ")
        || norm.starts_with("rang ")
        || norm.starts_with("atk ")
        || norm.starts_with("crit ")
        || norm.starts_with("energy regen")
        || norm.starts_with("hp ")
        || norm.starts_with("def ")
}

fn strip_inline_level_or_rank(line: &str) -> String {
    let lower: String = line.chars().map(fold_latin_char).collect();
    let mut cut = lower.len();
    for marker in [
        " level ",
        " niveau ",
        " lv.",
        " lv ",
        " niv.",
        " niv ",
        " rank ",
        " rang ",
        " syntonization",
    ] {
        if let Some(pos) = lower.find(marker) {
            cut = cut.min(pos);
        }
    }
    lower[..cut].trim().to_string()
}

/// Parses OCR text extracted from the in-game Backpack → Weapons detail panel into a
/// [`ParsedWeaponBagCard`], matching the weapon title against `known_weapon_names` and any
/// `"Equipped: <Resonator>"` / `"Equipped by <Resonator>"` line against `known_resonator_names`.
#[must_use]
pub fn parse_weapon_bag_ocr_text(
    raw_ocr_text: &str,
    known_weapon_names: &[&str],
    known_resonator_names: &[&str],
) -> ParsedWeaponBagCard {
    let weapons_with_rarity: Vec<(&str, u8)> = known_weapon_names.iter().map(|&n| (n, 0)).collect();
    parse_weapon_bag_ocr_text_with_rarity(
        raw_ocr_text,
        &weapons_with_rarity,
        known_resonator_names,
        None,
    )
}

/// Parses OCR text extracted from the in-game Backpack → Weapons detail panel with an optional
/// visually detected weapon rarity hint (`1..=5`) from [`classify_weapon_header_rarity`].
///
/// Softly boosts fuzzy weapon candidates matching `rarity_hint` (`+0.08` similarity bonus) while
/// NEVER overriding exact weapon name matches.
#[must_use]
pub fn parse_weapon_bag_ocr_text_with_rarity(
    raw_ocr_text: &str,
    known_weapons_with_rarity: &[(&str, u8)],
    known_resonator_names: &[&str],
    rarity_hint: Option<u8>,
) -> ParsedWeaponBagCard {
    let lines: Vec<&str> = raw_ocr_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    let mut warnings = Vec::new();
    if lines.is_empty() {
        warnings.push("Weapon OCR text was empty".to_string());
        return ParsedWeaponBagCard {
            weapon_name: None,
            level: None,
            rank: None,
            equipped_by_resonator: None,
            warnings,
        };
    }

    let level = lines
        .iter()
        .find_map(|line| parse_weapon_level_from_line(line));
    // Prefer explicit `Syntonization Rank` / `Rank` / `Rang` anywhere on the card, and allow
    // standalone `R1..R5` strictly on the short weapon header lines (first 8 lines, `<= 45` chars).
    let rank = lines
        .iter()
        .find_map(|line| parse_weapon_rank_from_line_with_shorthand(line, false))
        .or_else(|| {
            lines
                .iter()
                .take(8)
                .filter(|line| line.len() <= 45)
                .find_map(|line| parse_weapon_rank_from_line_with_shorthand(line, true))
        });
    let equipped_by_resonator = parse_weapon_equipped_resonator(&lines, known_resonator_names);

    let mut weapon_candidates: Vec<String> = Vec::new();
    let mut title_lines: Vec<String> = Vec::new();
    for &line in &lines {
        if is_weapon_metadata_or_stat_line(line) {
            continue;
        }
        let cleaned = strip_inline_level_or_rank(line);
        if is_bare_weapon_class_header(&cleaned) {
            continue;
        }
        if !cleaned.is_empty() {
            weapon_candidates.push(cleaned.clone());
            title_lines.push(cleaned);
        }
        if line != title_lines.last().map(String::as_str).unwrap_or("") {
            weapon_candidates.push(line.to_string());
        }
    }
    // Also test consecutive 2-line joins for wrapped weapon titles (e.g., "Emerald of\nGenesis").
    for pair in title_lines.windows(2) {
        if pair[0].len() <= 32 && pair[1].len() <= 32 {
            weapon_candidates.push(format!("{} {}", pair[0], pair[1]));
        }
    }

    let weapon_name = fuzzy_match_known_name_with_mode_and_rarity(
        &weapon_candidates,
        known_weapons_with_rarity,
        true,
        rarity_hint,
    );

    if weapon_name.is_none() {
        warnings.push("Could not match any known weapon name from OCR text".to_string());
    } else {
        if level.is_none() {
            warnings.push("Weapon level not detected in OCR text".to_string());
        }
        if rank.is_none() {
            warnings.push("Weapon Syntonization rank not detected in OCR text".to_string());
        }
    }

    ParsedWeaponBagCard {
        weapon_name,
        level,
        rank,
        equipped_by_resonator,
        warnings,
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
                (0.50..=0.65).contains(&confidence),
                "luminance-only fallback for slot {expected_slot} must be capped in 0.50..=0.65, got {confidence}"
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
        assert_eq!(parse_whiwa_score("Total Points: 0"), Some(0));
        assert_eq!(parse_whiwa_score("0"), None);
        assert_eq!(parse_whiwa_score("2"), None);
        assert_eq!(parse_whiwa_score("N2"), None);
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
            sample.confidence <= 0.45,
            "slot-only frame without boss HP/timer/WhiWa score must cap confidence <= 0.45, got {}",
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
        let glyph_rect = NormalizedRect {
            x: profile.stage_timer.x + profile.stage_timer.w * 0.20,
            y: profile.stage_timer.y + profile.stage_timer.h * 0.30,
            w: profile.stage_timer.w * 0.40,
            h: profile.stage_timer.h * 0.30,
        };
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(7_500)
            .fill_rect(glyph_rect, [245, 245, 245, 255])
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
        let score_glyph = NormalizedRect {
            x: profile.whiwa_score.x + profile.whiwa_score.w * 0.20,
            y: profile.whiwa_score.y + profile.whiwa_score.h * 0.25,
            w: profile.whiwa_score.w * 0.35,
            h: profile.whiwa_score.h * 0.40,
        };
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(9_500)
            .fill_rect(score_glyph, [240, 210, 80, 255])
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
        let cyan_glyph = NormalizedRect {
            x: profile.stage_timer.x + profile.stage_timer.w * 0.20,
            y: profile.stage_timer.y + profile.stage_timer.h * 0.30,
            w: profile.stage_timer.w * 0.40,
            h: profile.stage_timer.h * 0.30,
        };
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(8_000)
            .fill_rect(cyan_glyph, [140, 230, 245, 255])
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
        let timer_glyph = NormalizedRect {
            x: profile.stage_timer.x + profile.stage_timer.w * 0.20,
            y: profile.stage_timer.y + profile.stage_timer.h * 0.30,
            w: profile.stage_timer.w * 0.40,
            h: profile.stage_timer.h * 0.30,
        };
        let score_glyph = NormalizedRect {
            x: profile.whiwa_score.x + profile.whiwa_score.w * 0.20,
            y: profile.whiwa_score.y + profile.whiwa_score.h * 0.25,
            w: profile.whiwa_score.w * 0.35,
            h: profile.whiwa_score.h * 0.40,
        };
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(10_000)
            .boss_hp_pct(70.0)
            .active_slot(1)
            .fill_rect(timer_glyph, [245, 245, 245, 255])
            .fill_rect(score_glyph, [240, 210, 80, 255])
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
        let cyan_glyph = NormalizedRect {
            x: profile.stage_timer.x + profile.stage_timer.w * 0.20,
            y: profile.stage_timer.y + profile.stage_timer.h * 0.30,
            w: profile.stage_timer.w * 0.40,
            h: profile.stage_timer.h * 0.30,
        };
        let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(8_500)
            .fill_rect(cyan_glyph, [140, 230, 245, 255])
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
        // Pass 0 (wide strip): returns empty so fallback per-badge crops execute.
        // Skill 0: preprocessed succeeds ("Lv.10")
        // Skill 1: preprocessed empty -> raw fallback succeeds ("Lv. 8/10")
        // Skill 2: preprocessed succeeds ("Lv.l0")
        // Skill 3: both empty -> defaults to 1
        // Skill 4: preprocessed succeeds ("6/10")
        let ocr = StubOcrEngine::with_fn(move |crop| {
            // Wide strip is much taller than individual 4.2%-height skill badge crops.
            if crop.height() > 150 {
                return Ok(String::new());
            }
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
        assert_eq!(detected.parsed_skill_mask, [true, true, true, false, true]);
        assert_eq!(detected.bonus_nodes_unlocked, 6);
        assert_eq!(detected.bonus_node_flags, flags);

        // Legacy JSON without `parsed_skill_mask` deserializes cleanly with `[false; 5]`.
        let legacy_json = r#"{
            "skill_levels": [10, 10, 10, 10, 10],
            "bonus_nodes_unlocked": 10,
            "bonus_node_flags": [true,true,true,true,true,true,true,true,true,true]
        }"#;
        let decoded: ForteScreenDetection =
            serde_json::from_str(legacy_json).expect("legacy ForteScreenDetection");
        assert_eq!(decoded.parsed_skill_mask, [false; 5]);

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

    #[test]
    fn bw_crop_has_plausible_ink_rejects_blank_and_solid_black_crops_including_padded() {
        // Unpadded 100x20 blank white -> false
        let blank = Frame::try_new(0, 100, 20, vec![255u8; 100 * 20 * 4]).expect("blank");
        assert!(!bw_crop_has_plausible_ink(&blank));

        // Unpadded 100x20 solid black -> false
        let solid = Frame::try_new(0, 100, 20, vec![0u8; 100 * 20 * 4]).expect("solid");
        assert!(!bw_crop_has_plausible_ink(&solid));

        // Unpadded 100x20 with ~10% black ink -> true
        let mut good_rgba = vec![255u8; 100 * 20 * 4];
        for i in 0..200 {
            good_rgba[i * 4..i * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        let good = Frame::try_new(0, 100, 20, good_rgba).expect("good");
        assert!(bw_crop_has_plausible_ink(&good));

        // 24px-padded crop of a 100% solid white loading screen -> inner is 100% black -> MUST return false!
        let white_screen_rgba = vec![250u8; 120 * 50 * 4];
        let padded_solid =
            threshold_bright_text_to_bw_padded(120, 50, &white_screen_rgba, 185, 24, 0)
                .expect("padded solid");
        assert!(
            !bw_crop_has_plausible_ink(&padded_solid),
            "24px-padded solid-black inner crop must be rejected"
        );

        // 24px-padded crop of a dark blank screen -> inner is 100% white -> MUST return false!
        let dark_screen_rgba = vec![20u8; 120 * 50 * 4];
        let padded_blank =
            threshold_bright_text_to_bw_padded(120, 50, &dark_screen_rgba, 185, 24, 0)
                .expect("padded blank");
        assert!(
            !bw_crop_has_plausible_ink(&padded_blank),
            "24px-padded blank inner crop must be rejected"
        );
    }

    #[test]
    fn extract_stage_timer_with_debug_skips_blank_bw_passes_and_whiwa_cyan_pass_in_toa() {
        let profile = HudCalibrationProfile::default_16_9();
        // Blank dark frame -> Passes 1-4 are skipped by ink gate; only raw Pass 5 invokes OCR.
        let blank_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .build()
            .expect("blank frame");
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let ocr = StubOcrEngine::with_fn(move |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(String::new())
        });
        let (parsed, _, preview) = extract_stage_timer_with_debug(
            &blank_frame,
            profile.stage_timer,
            &ocr,
            Some(EndgameMode::Toa),
        );
        assert_eq!(parsed, None);
        assert!(preview.is_some());

        // Cyan digits in stage_timer ROI:
        // In ToA mode, Pass 2 (WhiWa cyan-only) is skipped so OCR call count is 1 fewer than WhiWa mode.
        let cyan_glyph = NormalizedRect {
            x: profile.stage_timer.x + profile.stage_timer.w * 0.20,
            y: profile.stage_timer.y + profile.stage_timer.h * 0.30,
            w: profile.stage_timer.w * 0.40,
            h: profile.stage_timer.h * 0.30,
        };
        let cyan_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .fill_rect(cyan_glyph, [140, 230, 245, 255])
            .build()
            .expect("cyan frame");

        let toa_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let toa_calls_clone = std::sync::Arc::clone(&toa_calls);
        let toa_ocr = StubOcrEngine::with_fn(move |_| {
            toa_calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(String::new())
        });
        let _ = extract_stage_timer_with_debug(
            &cyan_frame,
            profile.stage_timer,
            &toa_ocr,
            Some(EndgameMode::Toa),
        );

        let whiwa_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let whiwa_calls_clone = std::sync::Arc::clone(&whiwa_calls);
        let whiwa_ocr = StubOcrEngine::with_fn(move |_| {
            whiwa_calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(String::new())
        });
        let _ = extract_stage_timer_with_debug(
            &cyan_frame,
            profile.stage_timer,
            &whiwa_ocr,
            Some(EndgameMode::WhiWa),
        );

        assert_eq!(
            whiwa_calls.load(std::sync::atomic::Ordering::SeqCst),
            toa_calls.load(std::sync::atomic::Ordering::SeqCst) + 1,
            "ToA mode must skip the WhiWa cyan pass"
        );
    }

    #[test]
    fn parse_timer_text_for_mode_enforces_minute_caps_per_line_tier3_and_comma_restrictions() {
        // Desktop clock & implausible minutes rejected across all tiers.
        assert_eq!(parse_timer_text("74:52:03"), None);
        assert_eq!(parse_timer_text("14:35"), None);
        assert_eq!(parse_timer_text("11:00"), None);
        assert_eq!(parse_timer_text("11:00:00"), None);
        assert_eq!(parse_timer_text("12,34,56"), None);
        assert_eq!(parse_timer_text("1,23,4"), None);
        assert_eq!(parse_timer_text("04,52,03,99"), None);

        // Cross-line tokens must never merge in Tier 3!
        assert_eq!(parse_timer_text("Wave 2\n15\n30"), None);
        assert_eq!(parse_timer_text("02\n15\n30"), None);

        // Mode-specific minute bounds: ToA <= 6, WhiWa <= 3, None <= 10.
        assert_eq!(
            parse_timer_text_for_mode("06:00", Some(EndgameMode::Toa)),
            Some(360.0)
        );
        assert_eq!(
            parse_timer_text_for_mode("07:00", Some(EndgameMode::Toa)),
            None
        );
        assert_eq!(
            parse_timer_text_for_mode("03:00", Some(EndgameMode::WhiWa)),
            Some(180.0)
        );
        assert_eq!(
            parse_timer_text_for_mode("04:00", Some(EndgameMode::WhiWa)),
            None
        );
        assert!(
            parse_timer_text_for_mode("01:54:79", Some(EndgameMode::WhiWa))
                .is_some_and(|v| (v - 114.79).abs() < 1e-9)
        );
        assert_eq!(parse_timer_text_for_mode("10:00", None), Some(600.0));
    }

    #[test]
    fn parse_whiwa_score_for_mode_enforces_label_anchoring_french_rejections_and_auto_mode() {
        // Label-anchored extraction MUST return the score immediately after the label,
        // NEVER taking max() against a floating damage number!
        assert_eq!(
            parse_whiwa_score_for_mode("18450 Total Points: 1,040", true),
            Some(1_040)
        );
        assert_eq!(
            parse_whiwa_score_for_mode("Total Points: 1,040\n18450", true),
            Some(1_040)
        );
        assert_eq!(
            parse_whiwa_score_for_mode("Total Pamis: 1040", true),
            Some(1_040)
        );
        assert_eq!(parse_whiwa_score_for_mode("Total Points: 0", true), Some(0));
        assert_eq!(parse_whiwa_score_for_mode("1,040 pts", true), Some(1_040));
        assert_eq!(parse_whiwa_score_for_mode(": 250", true), Some(250));
        assert_eq!(parse_whiwa_score_for_mode(": 4", true), None);

        // Auto mode (`require_label == true`) kills 100% of unlabeled menu/ToA phantom scores!
        assert_eq!(parse_whiwa_score_for_mode("N2", true), None);
        assert_eq!(
            parse_whiwa_score_for_mode("4 Complete Challenge -", true),
            None
        );
        assert_eq!(parse_whiwa_score_for_mode("26 et e e", true), None);
        assert_eq!(parse_whiwa_score_for_mode("4,250", true), None);

        // Even in explicit WhiWa mode (`require_label == false`), bare single-digit & ToA cues are rejected.
        assert_eq!(parse_whiwa_score_for_mode("N2", false), None);
        assert_eq!(
            parse_whiwa_score_for_mode("4 Complete Challenge -", false),
            None
        );
        assert_eq!(
            parse_whiwa_score_for_mode("Tour de l'Adversité 300", false),
            None
        );
        assert_eq!(parse_whiwa_score_for_mode("Étage 4 : 180", false), None);
        assert_eq!(
            parse_whiwa_score_for_mode("Terminez le défi 120 s", false),
            None
        );
        assert_eq!(parse_whiwa_score_for_mode("Complétez 180 s", false), None);
        assert_eq!(
            parse_whiwa_score_for_mode("Defeat all enemies 300 s", false),
            None
        );
        assert_eq!(parse_whiwa_score_for_mode("Vaincre 50", false), None);
    }

    #[test]
    fn measure_boss_hp_pct_handles_white_drain_trail_and_borderless_leading_shift() {
        let profile = HudCalibrationProfile::default_16_9();
        let (w, h) = (1920u32, 1080u32);
        let (x0, y0, bw, bh) = profile
            .boss_hp_bar
            .to_pixel_bounds(w, h)
            .expect("boss hp bounds");

        // Heavy nuke drops boss HP from 85% -> 35%: 35% red fill, 50% bright cream/white drain
        // trail immediately to its right, 15% dark empty track.
        let base = SyntheticHudBuilder::new(w, h, profile.clone())
            .boss_hp_pct(35.0)
            .build()
            .expect("base frame");
        let mut rgba = base.into_rgba();
        let fill_end = ((f64::from(bw) * 0.35).round() as u32).min(bw);
        let drain_end = ((f64::from(bw) * 0.85).round() as u32).min(bw);
        for py in y0..(y0 + bh) {
            for cx in fill_end..drain_end {
                let idx = (py as usize * w as usize + (x0 + cx) as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[240, 232, 218, 255]);
            }
        }
        // Also simulate a 3px DPI/borderless shift at the left edge of the HP bar.
        for py in y0..(y0 + bh) {
            for cx in 0..3 {
                let idx = (py as usize * w as usize + (x0 + cx) as usize) * 4;
                rgba[idx..idx + 4].copy_from_slice(&[60, 70, 80, 255]);
            }
        }
        let nuked = Frame::try_new(0, w, h, rgba).expect("nuked frame");
        let (hp, conf) = measure_boss_hp_pct(&nuked, profile.boss_hp_bar);
        assert!(
            hp.is_some_and(|v| (v - 35.0).abs() <= 2.0),
            "expected ~35% HP with white damage-drain trail and 3px shift, got {hp:?}"
        );
        assert!(conf >= 0.75, "expected high confidence, got {conf}");
    }

    #[test]
    fn measure_concerto_pct_detects_white_full_glow_100_while_rejecting_white_loading_screen() {
        let profile = HudCalibrationProfile::default_16_9();
        let (w, h) = (1920u32, 1080u32);
        let (x0, y0, cw, ch) = profile
            .concerto_gauge
            .to_pixel_bounds(w, h)
            .expect("concerto bounds");
        let cx = f64::from(x0) + f64::from(cw) * 0.5;
        let cy = f64::from(y0) + f64::from(ch) * 0.5;
        let rad = f64::from(cw.min(ch)) * 0.5;

        // 1. White-hot 100% Concerto full glow over dark combat arena (low chroma everywhere!).
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [35, 48, 62, 255];
        }
        for py in y0..(y0 + ch) {
            let dy = f64::from(py) + 0.5 - cy;
            for px in x0..(x0 + cw) {
                let dx = f64::from(px) + 0.5 - cx;
                let dist = dx.hypot(dy);
                let idx = (py as usize * w as usize + px as usize) * 4;
                if dist <= 0.44 * rad {
                    rgba[idx..idx + 4].copy_from_slice(&[195, 198, 205, 255]);
                } else if dist >= 0.66 * rad && dist <= 0.89 * rad {
                    rgba[idx..idx + 4].copy_from_slice(&[242, 245, 248, 255]);
                }
            }
        }
        let glow_frame = Frame::try_new(0, w, h, rgba).expect("glow frame");
        let (pct, conf) = measure_concerto_pct(&glow_frame, profile.concerto_gauge);
        assert_eq!(pct, Some(100.0));
        assert!((conf - 0.90).abs() < 1e-9);

        // 2. Uniform bright white loading screen MUST return None!
        let loading = SyntheticHudBuilder::new(w, h, profile.clone())
            .background([245, 246, 248, 255])
            .build()
            .expect("white loading screen");
        let (loading_pct, _) = measure_concerto_pct(&loading, profile.concerto_gauge);
        assert_eq!(loading_pct, None);
    }

    #[test]
    fn detect_pause_modal_rejects_fullscreen_liberation_white_flash() {
        let profile = HudCalibrationProfile::default_16_9();
        let white_flash = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .background([244, 245, 248, 255])
            .build()
            .expect("liberation white flash");
        assert!(
            !detect_pause_modal(&white_flash, profile.pause_modal),
            "full-screen Liberation white flash must not trigger pause modal"
        );
    }

    #[test]
    fn detect_forte_bonus_nodes_enforces_column_monotonicity_and_rejects_bright_top_or_gold_border()
    {
        // 1. Column monotonicity: top node lit while bottom node locked in col 0 and col 4
        // must be clamped to false and excluded from bonus_nodes_unlocked.
        let invalid_flags = [
            false,
            true, // col 0: impossible (top without bottom) -> clamped to [false, false]
            true, true, // col 1: valid (2)
            true, false, // col 2: valid (1)
            false, false, // col 3: valid (0)
            false, true, // col 4: impossible -> clamped to [false, false]
        ];
        let mono_frame = synthesize_forte_frame(1920, 1080, true, false, invalid_flags);
        let (count, clamped) =
            detect_forte_bonus_nodes(&mono_frame).expect("forte screen with monotonic clamp");
        assert_eq!(count, 3);
        assert_eq!(
            clamped,
            [false, false, true, true, true, false, false, false, false, false]
        );

        // 2. Vertical gold card border spanning 3rd/4th/5th sidebar icons (Token Overview style) -> None.
        let mut token_rgba =
            synthesize_forte_frame(1920, 1080, true, false, [false; 10]).into_rgba();
        let border_roi = NormalizedRect {
            x: 0.020,
            y: 0.380,
            w: 0.038,
            h: 0.340,
        };
        let (bx0, by0, bw, bh) = border_roi.to_pixel_bounds(1920, 1080).expect("bounds");
        for py in by0..(by0 + bh) {
            for px in bx0..(bx0 + bw) {
                let idx = (py as usize * 1920 + px as usize) * 4;
                token_rgba[idx..idx + 4].copy_from_slice(&[242, 218, 138, 255]);
            }
        }
        let token_frame = Frame::try_new(0, 1920, 1080, token_rgba).expect("token overview");
        assert_eq!(detect_forte_bonus_nodes(&token_frame), None);

        // 3. Bright non-navy top-center backdrop (mean luma >= 95) -> None.
        let mut bright_top_rgba =
            synthesize_forte_frame(1920, 1080, true, false, [false; 10]).into_rgba();
        let top_roi = NormalizedRect {
            x: 0.400,
            y: 0.050,
            w: 0.200,
            h: 0.070,
        };
        let (tx0, ty0, tw, th) = top_roi.to_pixel_bounds(1920, 1080).expect("bounds");
        for py in ty0..(ty0 + th) {
            for px in tx0..(tx0 + tw) {
                let idx = (py as usize * 1920 + px as usize) * 4;
                bright_top_rgba[idx..idx + 4].copy_from_slice(&[180, 185, 195, 255]);
            }
        }
        let bright_top = Frame::try_new(0, 1920, 1080, bright_top_rgba).expect("bright top");
        assert_eq!(detect_forte_bonus_nodes(&bright_top), None);
    }

    #[test]
    fn parse_forte_level_text_handles_iv_1v_spaced_10_and_sanhua_denominator_traps() {
        assert_eq!(parse_forte_level_text("Iv. 8"), Some(8));
        assert_eq!(parse_forte_level_text("1v. 8"), Some(8));
        assert_eq!(parse_forte_level_text("|v. 8"), Some(8));
        assert_eq!(parse_forte_level_text("1 v. 8"), Some(8));
        assert_eq!(parse_forte_level_text("Lv. 1 0"), Some(10));
        assert_eq!(parse_forte_level_text("Lv. 1 0/10"), Some(10));
        assert_eq!(parse_forte_level_text("1 0/10"), Some(10));

        // Sanhua Intro Skill Lv.1/10 denominator traps: NEVER return denominator 10!
        assert_eq!(parse_forte_level_text("Lv.1/10"), Some(1));
        assert_eq!(parse_forte_level_text("Lv.1l10"), Some(1));
        assert_eq!(parse_forte_level_text("1l10"), Some(1));
        assert_eq!(parse_forte_level_text("Lv. /10"), None);
        assert_eq!(parse_forte_level_text("/ 10"), None);
        assert_eq!(parse_forte_level_text("l10"), None);
        assert_eq!(parse_forte_level_text("Lv. l10"), None);
        assert_eq!(parse_forte_level_text("- Lv.].] 10"), None);
    }

    #[test]
    fn echo_backpack_title_roi_is_valid_and_excludes_right_portrait() {
        let roi = echo_backpack_title_roi();
        assert!((roi.x - 0.680).abs() < 1e-6);
        assert!((roi.y - 0.100).abs() < 1e-6);
        assert!((roi.w - 0.175).abs() < 1e-6);
        assert!((roi.h - 0.180).abs() < 1e-6);
        assert!(roi.x + roi.w <= 0.86);
        assert!(roi.to_pixel_bounds(1920, 1080).is_ok());
    }

    #[test]
    fn parse_whiwa_score_handles_zero_parens_and_rejects_half_transition_banners() {
        // Zero rendered as `()`, `O`, `o`, or `0` after score label -> Some(0) in both modes!
        for raw in [
            "Total Points: ()",
            "Total Points: O",
            "Total Points: o",
            "Total Points: 0",
            "Total Pamis: ()",
            "Points: ()",
        ] {
            assert_eq!(
                parse_whiwa_score_for_mode(raw, true),
                Some(0),
                "expected Some(0) with require_label=true for '{raw}'"
            );
            assert_eq!(
                parse_whiwa_score_for_mode(raw, false),
                Some(0),
                "expected Some(0) with require_label=false for '{raw}'"
            );
        }

        // End-of-half transition banners MUST be rejected so Auto-Run stops immediately!
        for transition in [
            "First Half Points: 1680",
            "Proceed to Second Half",
            "Second Half Points: 2450",
            "First Half Points: 0",
        ] {
            assert_eq!(
                parse_whiwa_score_for_mode(transition, true),
                None,
                "expected None with require_label=true for '{transition}'"
            );
            assert_eq!(
                parse_whiwa_score_for_mode(transition, false),
                None,
                "expected None with require_label=false for '{transition}'"
            );
        }

        // Words starting with 'O' after label must NOT falsely parse as 0
        assert_eq!(parse_whiwa_score_for_mode("Total Points: Open", true), None);
    }

    fn build_synthetic_backpack_icon_frame(
        width: u32,
        height: u32,
        center_x_frac: f32,
        ring_rgb: (u8, u8, u8),
        inner_rgb: (u8, u8, u8),
    ) -> Frame {
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        // Fill with realistic dark slate-blue Backpack panel background (~v=0.22).
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = 36;
            px[1] = 44;
            px[2] = 56;
            px[3] = 255;
        }

        let roi = echo_backpack_sonata_icon_roi();
        let (x0, y0, cw, ch) = roi
            .to_pixel_bounds(width, height)
            .expect("valid backpack sonata icon ROI");
        let cx = f64::from(x0) + f64::from(cw) * f64::from(center_x_frac);
        let cy = f64::from(y0) + f64::from(ch) * 0.5;
        let outer_r = f64::from(ch) * 0.44;
        let inner_r = f64::from(ch) * 0.28;
        let glyph_r = f64::from(ch) * 0.16;

        for y in y0..(y0 + ch) {
            for x in x0..(x0 + cw) {
                let dx = f64::from(x) - cx;
                let dy = f64::from(y) - cy;
                let dist = dx.hypot(dy);
                let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
                if dist <= outer_r && dist >= inner_r {
                    rgba[idx] = ring_rgb.0;
                    rgba[idx + 1] = ring_rgb.1;
                    rgba[idx + 2] = ring_rgb.2;
                    rgba[idx + 3] = 255;
                } else if dist <= glyph_r {
                    rgba[idx] = inner_rgb.0;
                    rgba[idx + 1] = inner_rgb.1;
                    rgba[idx + 2] = inner_rgb.2;
                    rgba[idx + 3] = 255;
                }
            }
        }

        Frame::try_new(0, width, height, rgba).expect("synthetic backpack frame")
    }

    #[test]
    fn echo_backpack_sonata_icon_roi_is_valid_and_within_backpack_header() {
        let roi = echo_backpack_sonata_icon_roi();
        let title_roi = echo_backpack_title_roi();
        assert!(roi.x >= title_roi.x);
        assert!(roi.x + roi.w <= title_roi.x + title_roi.w);
        assert!(roi.y >= title_roi.y);
        assert!(roi.y + roi.h <= title_roi.y + title_roi.h);
        assert!(roi.to_pixel_bounds(1920, 1080).is_ok());
        assert!(roi.to_pixel_bounds(1919, 1079).is_ok());
    }

    #[test]
    fn classify_backpack_sonata_icon_handles_empty_and_single_set_shortcut() {
        let dark = Frame::try_new(0, 640, 360, vec![10u8; 640 * 360 * 4]).expect("dark frame");
        assert_eq!(classify_backpack_sonata_icon(&dark, &[]), None);
        assert_eq!(
            classify_backpack_sonata_icon(&dark, &["song_of_feathered_trace"]),
            Some("song_of_feathered_trace".to_string())
        );
        // Duplicate single ID still shortcuts deterministically.
        assert_eq!(
            classify_backpack_sonata_icon(&dark, &["dream_of_the_lost", "dream_of_the_lost"]),
            Some("dream_of_the_lost".to_string())
        );
    }

    #[test]
    fn classify_backpack_sonata_icon_disambiguates_elemental_and_neutral_hues() {
        struct SonataHueCase<'a> {
            label: &'a str,
            cx_frac: f32,
            rgb: (u8, u8, u8),
            allowed: &'a [&'a str],
            expected: &'a str,
        }

        let cases = [
            // Havoc magenta/pink ring (+25 right-aligned) vs Fusion red
            SonataHueCase {
                label: "havoc_vs_fusion",
                cx_frac: 0.63,
                rgb: (210, 145, 195),
                allowed: &["molten_rift", "sun_sinking_eclipse"],
                expected: "sun_sinking_eclipse",
            },
            // Aero mint green (+10 right-aligned) vs Fusion red
            SonataHueCase {
                label: "aero_vs_fusion",
                cx_frac: 0.63,
                rgb: (110, 225, 185),
                allowed: &["molten_rift", "sierra_gale"],
                expected: "sierra_gale",
            },
            // Fusion orange-red (+0 left-aligned) vs Aero green
            SonataHueCase {
                label: "fusion_vs_aero",
                cx_frac: 0.30,
                rgb: (235, 110, 82),
                allowed: &["flaming_clawprint", "windward_pilgrimage"],
                expected: "flaming_clawprint",
            },
            // Glacio / Law of Harmony blue (+20 right-aligned) vs Havoc Dream of the Lost
            SonataHueCase {
                label: "blue_vs_havoc",
                cx_frac: 0.63,
                rgb: (120, 165, 235),
                allowed: &["dream_of_the_lost", "law_of_harmony"],
                expected: "law_of_harmony",
            },
            // Spectro gold (+25 right-aligned) vs Glacio blue
            SonataHueCase {
                label: "spectro_vs_glacio",
                cx_frac: 0.63,
                rgb: (238, 206, 98),
                allowed: &["freezing_frost", "celestial_light"],
                expected: "celestial_light",
            },
            // Electro violet (+25 right-aligned) vs Fusion red & Spectro gold
            SonataHueCase {
                label: "electro_vs_fusion_spectro",
                cx_frac: 0.63,
                rgb: (165, 110, 235),
                allowed: &["celestial_light", "molten_rift", "void_thunder"],
                expected: "void_thunder",
            },
            // Neutral silver/white (+0 left-aligned) vs Glacio blue & Fusion red
            SonataHueCase {
                label: "neutral_vs_chromatic",
                cx_frac: 0.30,
                rgb: (235, 236, 238),
                allowed: &["freezing_frost", "molten_rift", "moonlit_clouds"],
                expected: "moonlit_clouds",
            },
        ];

        for case in &cases {
            let frame = build_synthetic_backpack_icon_frame(
                1920,
                1080,
                case.cx_frac,
                case.rgb,
                (240, 240, 240),
            );
            assert_eq!(
                classify_backpack_sonata_icon(&frame, case.allowed).as_deref(),
                Some(case.expected),
                "case '{}' failed to classify expected Sonata set",
                case.label
            );
        }
    }

    #[test]
    fn classify_backpack_sonata_icon_rejects_ambiguous_and_dark_crops() {
        // 1. Dark / blank frame -> None
        let dark = Frame::try_new(0, 1920, 1080, vec![18u8; 1920 * 1080 * 4]).expect("dark frame");
        assert_eq!(
            classify_backpack_sonata_icon(&dark, &["molten_rift", "sun_sinking_eclipse"]),
            None
        );

        // 2. Two Fusion red sets -> indistinguishable hue, MUST return None (no hallucination!)
        let red_frame =
            build_synthetic_backpack_icon_frame(1920, 1080, 0.30, (235, 110, 82), (240, 240, 240));
        assert_eq!(
            classify_backpack_sonata_icon(&red_frame, &["flaming_clawprint", "flamewings_shadow"]),
            None
        );

        // 3. Two Aero green sets -> indistinguishable hue, MUST return None!
        let aero_frame =
            build_synthetic_backpack_icon_frame(1920, 1080, 0.63, (110, 225, 185), (240, 240, 240));
        assert_eq!(
            classify_backpack_sonata_icon(&aero_frame, &["gusts_of_welkin", "windward_pilgrimage"]),
            None
        );

        // 4. Two NeutralWhite sets -> indistinguishable, MUST return None!
        let white_frame =
            build_synthetic_backpack_icon_frame(1920, 1080, 0.30, (235, 236, 238), (245, 245, 245));
        assert_eq!(
            classify_backpack_sonata_icon(&white_frame, &["moonlit_clouds", "lingering_tunes"]),
            None
        );

        // 5. Observed hue does not match any allowed set (blue ring when only Fusion/Aero allowed) -> None!
        let blue_frame =
            build_synthetic_backpack_icon_frame(1920, 1080, 0.63, (120, 165, 235), (240, 240, 240));
        assert_eq!(
            classify_backpack_sonata_icon(&blue_frame, &["molten_rift", "sierra_gale"]),
            None
        );
    }

    #[test]
    fn parse_weapon_bag_ocr_text_extracts_clean_and_noisy_weapon_cards() {
        let weapons = &[
            "Ages of Harvest",
            "Lethean Elegy",
            "Emerald of Genesis",
            "Stringmaster",
            "Variation",
            "Blazing Brilliance",
            "Defier's Thorn",
        ];
        let resonators = &[
            "Jinhsi",
            "Phrolova",
            "Shorekeeper",
            "Rover (Havoc)",
            "Changli",
        ];

        // 1. Clean English Backpack card with Syntonization Rank + Equipped: Phrolova.
        let clean = parse_weapon_bag_ocr_text(
            "Lethean Elegy\nRectifier\nLv.90/90\nSyntonization Rank 1\nATK 587\nCrit. Rate 24.3%\nEquipped: Phrolova",
            weapons,
            resonators,
        );
        assert_eq!(clean.weapon_name.as_deref(), Some("Lethean Elegy"));
        assert_eq!(clean.level, Some(90));
        assert_eq!(clean.rank, Some(1));
        assert_eq!(clean.equipped_by_resonator.as_deref(), Some("Phrolova"));
        assert!(clean.warnings.is_empty());

        // 2. Spaced level, Rank 5, and "Equipped by Shorekeeper".
        let spaced = parse_weapon_bag_ocr_text(
            "Variation\nLv 80 / 90\nRank 5\nEnergy Regen 51.8%\nEquipped by Shorekeeper",
            weapons,
            resonators,
        );
        assert_eq!(spaced.weapon_name.as_deref(), Some("Variation"));
        assert_eq!(spaced.level, Some(80));
        assert_eq!(spaced.rank, Some(5));
        assert_eq!(spaced.equipped_by_resonator.as_deref(), Some("Shorekeeper"));
        assert!(spaced.warnings.is_empty());

        // 3. Noisy OCR: lookalike letters in weapon name, "Iv.70/80", shorthand "R3", wrapped title, French equipped line.
        let noisy = parse_weapon_bag_ocr_text(
            "Ages of Harve5t\nIv.70/80\nR3\nÉquipé par Jinhsi",
            weapons,
            resonators,
        );
        assert_eq!(noisy.weapon_name.as_deref(), Some("Ages of Harvest"));
        assert_eq!(noisy.level, Some(70));
        assert_eq!(noisy.rank, Some(3));
        assert_eq!(noisy.equipped_by_resonator.as_deref(), Some("Jinhsi"));
        assert!(noisy.warnings.is_empty());

        // 4. Wrapped two-line weapon title, apostrophe stripped, unequipped, no false R match on "Rectifier" / "CR".
        let wrapped = parse_weapon_bag_ocr_text(
            "Emerald of\nGenesis\nSword\nLv. 60/60\nSyntonization Rank l\nCrit. Rate 24.3%",
            weapons,
            resonators,
        );
        assert_eq!(wrapped.weapon_name.as_deref(), Some("Emerald of Genesis"));
        assert_eq!(wrapped.level, Some(60));
        assert_eq!(wrapped.rank, Some(1));
        assert_eq!(wrapped.equipped_by_resonator, None);
        assert!(wrapped.warnings.is_empty());

        // 5. Empty OCR produces clear warning and all-None fields.
        let empty = parse_weapon_bag_ocr_text("   \n  ", weapons, resonators);
        assert_eq!(empty.weapon_name, None);
        assert_eq!(empty.level, None);
        assert_eq!(empty.rank, None);
        assert_eq!(empty.equipped_by_resonator, None);
        assert!(!empty.warnings.is_empty());
    }

    #[test]
    fn parse_weapon_bag_ocr_text_regression_real_tesseract_captures() {
        let weapons = &[
            "Lethean Elegy",
            "Guardian Rectifier",
            "Tyro Sword",
            "Jinzhou Keeper",
            "Ages of Harvest",
            "Variation",
        ];
        let resonators = &["Phrolova", "Baizhi", "Danjin", "Verina"];

        // 1. Real Tesseract raw OCR of `weapon_backpack_lethean_elegy.jpg` (glued "Rank 1Underworld Requiem").
        let lethean_raw = parse_weapon_bag_ocr_text(
            "Lethean Elegy\n23\n\nRectifier / #\nLevel 90/90 i )\ne e O X Y\n\nWATK 587\n4 Crit. Rate 243%\nRank 1Underworld Requiem\nATKis increased by 12%.",
            weapons,
            resonators,
        );
        assert_eq!(lethean_raw.weapon_name.as_deref(), Some("Lethean Elegy"));
        assert_eq!(lethean_raw.level, Some(90));
        assert_eq!(lethean_raw.rank, Some(1));
        assert!(lethean_raw.warnings.is_empty());

        // 2. Real Tesseract OCR of `weapon_guardian_rectifier.png`.
        let guardian = parse_weapon_bag_ocr_text(
            "& &\nGuardian Rectifier\n\nLv.20/40\n\nA X X X X . i\nX ATK 84\nX ATK 95%\nRank 1 Companionship o\nIncreases Basic Attack and Heavy\nAttack DMG Bonus by 12%.",
            weapons,
            resonators,
        );
        assert_eq!(guardian.weapon_name.as_deref(), Some("Guardian Rectifier"));
        assert_eq!(guardian.level, Some(20));
        assert_eq!(guardian.rank, Some(1));
        assert!(guardian.warnings.is_empty());

        // 3. Real Tesseract OCR of `weapon_tyro_sword_r5.png` (MAX banner garbled to "= __vax]").
        let tyro = parse_weapon_bag_ocr_text(
            "N\\ 6\nTyro Sword\n\nLv.60 = __vax]\nX\n\nX ATK 175\nX ATK 109%\nRank 5 Prologue\n\nIncreases ATK by 10%.",
            weapons,
            resonators,
        );
        assert_eq!(tyro.weapon_name.as_deref(), Some("Tyro Sword"));
        assert_eq!(tyro.level, Some(60));
        assert_eq!(tyro.rank, Some(5));
        assert!(tyro.warnings.is_empty());

        // 4. Real Tesseract raw OCR of `weapon_jinzhou_keeper.png`.
        let jinzhou = parse_weapon_bag_ocr_text(
            "& e\nJinzhou Keeper\n\nLv.70/70 = __vAx]\nX d d ol\nX ATK 293\nX ATK 30.1%\nRank 1 Guardian\n\nCasting Intro Skillincreases the",
            weapons,
            resonators,
        );
        assert_eq!(jinzhou.weapon_name.as_deref(), Some("Jinzhou Keeper"));
        assert_eq!(jinzhou.level, Some(70));
        assert_eq!(jinzhou.rank, Some(1));
        assert!(jinzhou.warnings.is_empty());

        // Guard: explicit "Rank 12" or "Rank 1%" must NOT falsely match Rank 1.
        let non_rank = parse_weapon_bag_ocr_text(
            "Tyro Sword\nLv.60/60\nRank 12\nRank 1%",
            weapons,
            resonators,
        );
        assert_eq!(non_rank.rank, None);

        // Lot 31B: "Rank 3/5" and "Rank 3/4" extract the numerator (3), never denominator (5/4),
        // and bare "Rank /5" extracts None.
        let frac_r3_5 =
            parse_weapon_bag_ocr_text("Ages of Harvest\nLv.90/90\nRank 3/5", weapons, resonators);
        assert_eq!(frac_r3_5.rank, Some(3));
        let frac_r3_4 = parse_weapon_bag_ocr_text(
            "Ages of Harvest\nLv.90/90\nSyntonization Rank 3/4",
            weapons,
            resonators,
        );
        assert_eq!(frac_r3_4.rank, Some(3));
        let missing_num =
            parse_weapon_bag_ocr_text("Ages of Harvest\nLv.90/90\nRank /5", weapons, resonators);
        assert_eq!(missing_num.rank, None);

        // Standalone R1..R5 in long passive prose (>45 chars) or past header line 8 is ignored.
        let prose_r5 = parse_weapon_bag_ocr_text(
            "Lethean Elegy\nLv.90/90\nATK 587\nCrit. Rate 24.3%\nUpon casting Resonance Liberation, triggers R5 resonance waves across the arena.",
            weapons,
            resonators,
        );
        assert_eq!(prose_r5.rank, None);
    }

    #[test]
    fn compute_right_sidebar_fingerprint_detects_character_switch_and_stability() {
        let profile = HudCalibrationProfile::default_16_9();
        let sidebar_slot_top = NormalizedRect {
            x: 0.925,
            y: 0.18,
            w: 0.050,
            h: 0.14,
        };
        let sidebar_slot_mid = NormalizedRect {
            x: 0.925,
            y: 0.44,
            w: 0.050,
            h: 0.14,
        };

        let frame_a = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .background([24, 28, 36, 255])
            .fill_rect(sidebar_slot_top, [230, 210, 190, 255])
            .build()
            .expect("frame_a");
        let frame_a_slight_shift = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .background([26, 30, 38, 255])
            .fill_rect(sidebar_slot_top, [228, 208, 188, 255])
            .build()
            .expect("frame_a_slight_shift");
        let frame_b = SyntheticHudBuilder::new(1280, 720, profile)
            .background([24, 28, 36, 255])
            .fill_rect(sidebar_slot_mid, [235, 220, 200, 255])
            .build()
            .expect("frame_b");

        let fp_a = compute_right_sidebar_fingerprint(&frame_a).expect("fp_a");
        let fp_a2 = compute_right_sidebar_fingerprint(&frame_a_slight_shift).expect("fp_a2");
        let fp_b = compute_right_sidebar_fingerprint(&frame_b).expect("fp_b");

        assert!(!sidebar_fingerprint_changed(&fp_a, &fp_a2));
        assert!(sidebar_fingerprint_changed(&fp_a, &fp_b));

        // Tiny frames below 64x64 return None.
        let tiny = Frame::try_new(0, 32, 32, vec![0u8; 32 * 32 * 4]).expect("tiny");
        assert_eq!(compute_right_sidebar_fingerprint(&tiny), None);
    }

    #[test]
    fn extract_forte_screen_pass0_wide_strip_reads_all_five_in_one_ocr_call() {
        let flags = [true; 10];
        let frame = synthesize_forte_frame(1920, 1080, true, false, flags);
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls_clone = std::sync::Arc::clone(&calls);

        // Simulated Windows.Media.Ocr output on the wide lower Forte strip in WuWa arch layout:
        // top: Forte Circuit (Lv.10/10), mid: Resonance Skill (6) + Liberation (7), bottom: Normal (6) + Intro (6).
        let ocr = StubOcrEngine::with_fn(move |_| {
            calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(
                "Lv.10/10\nForte Circuit\nLv.6/10  Lv.7/10\nResonance  Resonance\nSkill  Liberation\nLv.6/10  Lv.6/10\nNormal Attack  Outro Skill  Tune Break  Intro Skill"
                    .to_string(),
            )
        });

        let detected =
            extract_forte_screen_with_ocr(&frame, &ocr).expect("forte screen must be detected");
        assert_eq!(detected.skill_levels, [6, 6, 10, 7, 6]);
        assert_eq!(detected.parsed_skill_mask, [true, true, true, true, true]);
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "Pass 0 must resolve all 5 Forte skills in a single OCR call"
        );

        // Partial Pass 0 (only Forte Circuit + middle row) falls back ONLY for the 2 missing bottom badges.
        let partial_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let partial_calls_clone = std::sync::Arc::clone(&partial_calls);
        let partial_ocr = StubOcrEngine::with_fn(move |crop| {
            let n = partial_calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                assert!(crop.height() > 150, "first call must be the wide strip");
                Ok("Lv.10/10\nForte Circuit\nLv.8/10  Lv.9/10\nResonance Skill  Resonance Liberation".to_string())
            } else {
                Ok("Lv.7/10".to_string())
            }
        });
        let partial = extract_forte_screen_with_ocr(&frame, &partial_ocr)
            .expect("partial pass0 forte must succeed");
        assert_eq!(partial.skill_levels, [7, 8, 10, 9, 7]);
        assert_eq!(partial.parsed_skill_mask, [true, true, true, true, true]);
        assert_eq!(
            partial_calls.load(std::sync::atomic::Ordering::SeqCst),
            3,
            "1 wide strip call + 2 missing badge fallback calls"
        );
    }

    #[test]
    fn lot33b_utf8_punctuation_and_em_dash_never_panic_in_weapon_parsers() {
        let weapons = &["Variation", "Lethean Elegy", "Rectifier#25"];
        let resonators = &["Phrolova", "Shorekeeper", "Yangyang"];

        // Em-dash / yen / smart quotes / French accents directly adjacent to slashes and markers
        // must never panic on UTF-8 char boundaries.
        assert_eq!(parse_weapon_level_from_line("—/90"), None);
        assert_eq!(parse_weapon_level_from_line("Lv.80—/90"), Some(80));
        assert_eq!(parse_weapon_level_from_line("¥—/90"), None);
        assert_eq!(parse_weapon_level_from_line("é‘’80/90"), Some(80));

        let parsed = parse_weapon_bag_ocr_text(
            "Variation\n—/90\nLv.80—/90\nRank 5 — ‘é’\nEquipped by Shorekeeper",
            weapons,
            resonators,
        );
        assert_eq!(parsed.weapon_name.as_deref(), Some("Variation"));
        assert_eq!(parsed.level, Some(80));
        assert_eq!(parsed.rank, Some(5));
        assert_eq!(parsed.equipped_by_resonator.as_deref(), Some("Shorekeeper"));
    }

    #[test]
    fn lot33b_preprocess_dark_panel_preserves_vivid_rarity_colored_titles() {
        // 6x1 RGBA: dark bg, 4★ purple (#C470FF), 5★ gold (#F2C964), 3★ blue (#58B4FF), 2★ green (#60DC82), misty light-blue bg
        let rgba: Vec<u8> = vec![
            38, 42, 50, 255, // dark bg -> white
            196, 112, 255, 255, // 4★ purple (Variation) -> crisp dark ink
            242, 201, 100, 255, // 5★ gold -> crisp dark ink
            88, 180, 255, 255, // 3★ blue -> crisp dark ink
            96, 220, 130, 255, // 2★ green -> crisp dark ink
            70, 76, 84, 255, // translucent dark panel -> white
        ];

        let border = 4;
        let out = preprocess_dark_panel_for_ocr(6, 1, &rgba, border, 123)
            .expect("dark panel with rarity colors");
        let luma_at = |x: u32| -> u8 {
            let idx = (border as usize * out.width() as usize + (border + x) as usize) * 4;
            out.rgba()[idx]
        };

        assert!(
            luma_at(0) >= 245,
            "dark bg must be white, got {}",
            luma_at(0)
        );
        assert!(
            luma_at(1) <= 25,
            "4★ purple must be crisp dark ink, got {}",
            luma_at(1)
        );
        assert!(
            luma_at(2) <= 25,
            "5★ gold must be crisp dark ink, got {}",
            luma_at(2)
        );
        assert!(
            luma_at(3) <= 25,
            "3★ blue must be crisp dark ink, got {}",
            luma_at(3)
        );
        assert!(
            luma_at(4) <= 25,
            "2★ green must be crisp dark ink, got {}",
            luma_at(4)
        );
        assert!(
            luma_at(5) >= 245,
            "translucent dark bg must be white, got {}",
            luma_at(5)
        );
    }

    #[test]
    fn lot33b_preprocess_gold_text_on_light_bg_isolates_equipped_by_strip() {
        // 4x1 RGBA: bright light-blue sky glow, white mist, warm golden text, deeper golden edge
        let rgba: Vec<u8> = vec![
            145, 178, 198, 255, // light-blue Backpack glow -> cleared to white
            235, 240, 245, 255, // bright white mist -> cleared to white
            230, 206, 126, 255, // warm gold "Equipped by ..." -> black ink
            195, 172, 118, 255, // warm gold stroke -> dark ink
        ];
        let border = 4;
        let out =
            preprocess_gold_text_on_light_bg_for_ocr(4, 1, &rgba, border, 456).expect("gold strip");
        let px_at = |x: u32| -> u8 {
            let idx = (border as usize * out.width() as usize + (border + x) as usize) * 4;
            out.rgba()[idx]
        };

        assert_eq!(px_at(0), 255);
        assert_eq!(px_at(1), 255);
        assert_eq!(px_at(2), 0);
        assert_eq!(px_at(3), 0);
        assert_eq!(count_preprocessed_ink_pixels(&out), 2);
    }

    #[test]
    fn lot33b_bare_weapon_class_never_matches_hash_weapons_while_variation_and_hash_exact_match() {
        let weapons = &[
            "Variation",
            "Rectifier#25",
            "Sword#18",
            "Broadblade#41",
            "Pistols#26",
            "Gauntlets#21D",
        ];
        let resonators = &["Shorekeeper", "Phrolova", "Yangyang"];

        for bare_text in [
            "Rectifier\nLevel 90/90\nATK 337\nRank 1",
            "Rectifier / #\nLevel 90/90",
            "Sword\nLevel 90/90",
            "Broadblade\nLevel 90/90",
            "Pistols\nLevel 90/90",
            "Gauntlets\nLevel 90/90",
            "Épée\nNiveau 90/90",
            "Lame large\nNiveau 90/90",
            "Pistolets\nNiveau 90/90",
            "Gantelets\nNiveau 90/90",
            "Redresseur\nNiveau 90/90",
            "Rectifier Level 90/90",
        ] {
            let parsed = parse_weapon_bag_ocr_text(bare_text, weapons, resonators);
            assert_eq!(
                parsed.weapon_name, None,
                "bare weapon class header `{bare_text}` must NEVER match a #XX catalog weapon"
            );
        }

        let variation = parse_weapon_bag_ocr_text(
            "Variation\nRectifier\nLevel 90/90\nRank 1\nEquipped by Shorekeeper",
            weapons,
            resonators,
        );
        assert_eq!(variation.weapon_name.as_deref(), Some("Variation"));
        assert_eq!(variation.level, Some(90));
        assert_eq!(variation.rank, Some(1));
        assert_eq!(
            variation.equipped_by_resonator.as_deref(),
            Some("Shorekeeper")
        );

        let rect25 = parse_weapon_bag_ocr_text(
            "Rectifier#25\nRectifier\nLevel 90/90\nRank 5",
            weapons,
            resonators,
        );
        assert_eq!(rect25.weapon_name.as_deref(), Some("Rectifier#25"));
    }

    #[test]
    fn lot33b_sidebar_fingerprint_ignores_3d_bg_changes_and_detects_golden_ring_click() {
        let make_sidebar_frame = |bg: [u8; 4], selected_slot: usize| -> Frame {
            let w = 1280u32;
            let h = 720u32;
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for px in rgba.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&bg);
            }
            let xc = (0.946 * w as f64) as i32;
            let rx_in = (0.014 * w as f64) as i32;
            let ry_in = (0.024 * h as f64) as i32;
            let ring_rx = (0.027 * w as f64) as i32;
            let ring_ry = (0.048 * h as f64) as i32;
            let slot_colors: [[u8; 4]; 6] = [
                [170, 185, 190, 255],
                [90, 105, 95, 255],
                [115, 160, 210, 255],
                [220, 145, 170, 255],
                [75, 80, 90, 255],
                [210, 195, 165, 255],
            ];
            for (slot_idx, &yf) in SIDEBAR_PORTRAIT_CENTER_YS.iter().enumerate() {
                let yc = (yf * h as f64) as i32;
                // Draw golden selection ring around selected slot
                if slot_idx == selected_slot {
                    for py in (yc - ring_ry).max(0)..(yc + ring_ry).min(h as i32) {
                        for px in (xc - ring_rx).max(0)..(xc + ring_rx).min(w as i32) {
                            let dx = (px - xc) as f64 / ring_rx as f64;
                            let dy = (py - yc) as f64 / ring_ry as f64;
                            let r2 = dx * dx + dy * dy;
                            if (0.72..=1.0).contains(&r2) {
                                let idx = (py as usize * w as usize + px as usize) * 4;
                                rgba[idx..idx + 4].copy_from_slice(&[240, 215, 120, 255]);
                            }
                        }
                    }
                }
                // Draw opaque portrait interior disc
                for py in (yc - ry_in).max(0)..(yc + ry_in).min(h as i32) {
                    for px in (xc - rx_in).max(0)..(xc + rx_in).min(w as i32) {
                        let idx = (py as usize * w as usize + px as usize) * 4;
                        rgba[idx..idx + 4].copy_from_slice(&slot_colors[slot_idx]);
                    }
                }
            }
            Frame::try_new(0, w, h, rgba).expect("sidebar frame")
        };

        // Same character selected (slot 0) while 3D camera background behind sidebar swings from
        // dark space to bright blue-white aura -> MUST NOT trigger a false switch!
        let phrolova_weapon = make_sidebar_frame([18, 22, 30, 255], 0);
        let phrolova_forte = make_sidebar_frame([160, 190, 215, 255], 0);
        let qiuyuan_overview = make_sidebar_frame([18, 22, 30, 255], 1);

        let fp_w = compute_right_sidebar_fingerprint(&phrolova_weapon).expect("fp_w");
        let fp_f = compute_right_sidebar_fingerprint(&phrolova_forte).expect("fp_f");
        let fp_q = compute_right_sidebar_fingerprint(&qiuyuan_overview).expect("fp_q");

        assert!(
            !sidebar_fingerprint_changed(&fp_w, &fp_f),
            "changing 3D background behind opaque portraits must NOT trigger character switch"
        );
        assert!(
            sidebar_fingerprint_changed(&fp_w, &fp_q),
            "moving golden selection ring from slot 0 to slot 1 MUST trigger character switch"
        );
    }

    #[test]
    fn track34b_sonata_icon_classifier_covers_all_6_new_sonata_sets() {
        let make_ring_frame = |ring_rgb: [u8; 3]| -> Frame {
            let (w, h) = (1920u32, 1080u32);
            let mut rgba = vec![16u8; (w as usize) * (h as usize) * 4];
            for px in rgba.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            let roi = echo_backpack_sonata_icon_roi();
            let (x0, y0, rw, rh) = roi.to_pixel_bounds(w, h).expect("roi bounds");
            let cx = f64::from(x0) + f64::from(rw) * 0.5;
            let cy = f64::from(y0) + f64::from(rh) * 0.5;
            let rad = f64::from(rh) * 0.43;
            for py in y0..(y0 + rh) {
                for px in x0..(x0 + rw) {
                    let dist = (f64::from(px) - cx).hypot(f64::from(py) - cy);
                    if dist >= rad * 0.65 && dist <= rad * 1.02 {
                        let idx = (py as usize * w as usize + px as usize) * 4;
                        rgba[idx] = ring_rgb[0];
                        rgba[idx + 1] = ring_rgb[1];
                        rgba[idx + 2] = ring_rgb[2];
                        rgba[idx + 3] = 255;
                    }
                }
            }
            Frame::try_new(0, w, h, rgba).expect("ring frame")
        };

        // Aero mint -> heart_of_evils_purge vs Fusion lamp_of_nether_road
        let aero_frame = make_ring_frame([70, 235, 185]);
        assert_eq!(
            classify_backpack_sonata_icon(
                &aero_frame,
                &["heart_of_evils_purge", "lamp_of_nether_road"]
            )
            .as_deref(),
            Some("heart_of_evils_purge")
        );

        // Fusion orange-red -> lamp_of_nether_road vs Electro heart_of_sworn_vigil
        let fusion_frame = make_ring_frame([245, 92, 42]);
        assert_eq!(
            classify_backpack_sonata_icon(
                &fusion_frame,
                &["lamp_of_nether_road", "heart_of_sworn_vigil"]
            )
            .as_deref(),
            Some("lamp_of_nether_road")
        );

        // Neutral white/silver -> flower_of_tinged_yearning vs flash_of_electric_reflection
        let neutral_frame = make_ring_frame([235, 235, 235]);
        assert_eq!(
            classify_backpack_sonata_icon(
                &neutral_frame,
                &["flower_of_tinged_yearning", "flash_of_electric_reflection"]
            )
            .as_deref(),
            Some("flower_of_tinged_yearning")
        );

        // Electro violet -> flash_of_electric_reflection vs Aero heart_of_evils_purge
        let electro_frame = make_ring_frame([170, 72, 245]);
        assert_eq!(
            classify_backpack_sonata_icon(
                &electro_frame,
                &["flash_of_electric_reflection", "heart_of_evils_purge"]
            )
            .as_deref(),
            Some("flash_of_electric_reflection")
        );

        // Crimson-magenta -> shadow_of_shattered_dreams distinct from Fusion & Havoc
        let crimson_frame = make_ring_frame([240, 48, 98]);
        assert_eq!(
            classify_backpack_sonata_icon(
                &crimson_frame,
                &[
                    "shadow_of_shattered_dreams",
                    "lamp_of_nether_road",
                    "sun_sinking_eclipse"
                ]
            )
            .as_deref(),
            Some("shadow_of_shattered_dreams")
        );
    }

    #[test]
    fn track34b_sidebar_portrait_signature_matches_same_char_and_rejects_unseen() {
        let (w, h) = (1920u32, 1080u32);
        let make_portrait_frame = |bg: [u8; 4], selected_slot: usize, bright_shift: i16| -> Frame {
            let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
            for px in rgba.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&bg);
            }
            let xc = SIDEBAR_PORTRAIT_CENTER_X * f64::from(w);
            let disc_rx = 0.018 * f64::from(w);
            let disc_ry = 0.032 * f64::from(h);
            let ring_in_rx = 0.024 * f64::from(w);
            let ring_in_ry = 0.043 * f64::from(h);
            let ring_out_rx = 0.033 * f64::from(w);
            let ring_out_ry = 0.058 * f64::from(h);

            // Distinct patterned avatars for slots 0, 1, 2 (top hair vs bottom face/outfit).
            let palettes: [([u8; 3], [u8; 3]); 6] = [
                ([185, 220, 210], [215, 55, 70]), // slot 0: mint hair + crimson outfit
                ([45, 52, 48], [225, 215, 195]),  // slot 1: dark hair + pale coat
                ([95, 185, 240], [235, 238, 245]), // slot 2: blue hair + white coat
                ([245, 145, 185], [75, 45, 95]),  // slot 3: pink hair + dark violet
                ([50, 50, 58], [180, 165, 130]),  // slot 4: black hair + gold trim
                ([235, 215, 145], [105, 140, 210]), // slot 5: blonde hair + blue coat
            ];

            for (slot_idx, &yc_n) in SIDEBAR_PORTRAIT_CENTER_YS.iter().enumerate() {
                let yc = yc_n * f64::from(h);
                let (top_c, bot_c) = palettes[slot_idx];
                let ay0 = ((yc - ring_out_ry).floor().max(0.0)) as u32;
                let ay1 = ((yc + ring_out_ry).ceil().min(f64::from(h))) as u32;
                let ax0 = ((xc - ring_out_rx).floor().max(0.0)) as u32;
                let ax1 = ((xc + ring_out_rx).ceil().min(f64::from(w))) as u32;
                for py in ay0..ay1 {
                    let dy = f64::from(py) + 0.5 - yc;
                    for px in ax0..ax1 {
                        let dx = f64::from(px) + 0.5 - xc;
                        let d_disc = (dx / disc_rx).powi(2) + (dy / disc_ry).powi(2);
                        let d_in = (dx / ring_in_rx).powi(2) + (dy / ring_in_ry).powi(2);
                        let d_out = (dx / ring_out_rx).powi(2) + (dy / ring_out_ry).powi(2);
                        let idx = (py as usize * w as usize + px as usize) * 4;
                        if d_disc <= 1.0 {
                            let base = if dy < 0.0 { top_c } else { bot_c };
                            rgba[idx] = (i16::from(base[0]) + bright_shift).clamp(0, 255) as u8;
                            rgba[idx + 1] = (i16::from(base[1]) + bright_shift).clamp(0, 255) as u8;
                            rgba[idx + 2] = (i16::from(base[2]) + bright_shift).clamp(0, 255) as u8;
                            rgba[idx + 3] = 255;
                        } else if slot_idx == selected_slot && d_in >= 1.0 && d_out <= 1.0 {
                            rgba[idx] = 232;
                            rgba[idx + 1] = 212;
                            rgba[idx + 2] = 138;
                            rgba[idx + 3] = 255;
                        }
                    }
                }
            }
            Frame::try_new(0, w, h, rgba).expect("portrait frame")
        };

        let f_slot0_overview = make_portrait_frame([20, 24, 34, 255], 0, 0);
        let f_slot0_forte = make_portrait_frame([170, 195, 220, 255], 0, 4);
        let f_slot1_overview = make_portrait_frame([20, 24, 34, 255], 1, 0);
        let f_slot2_unseen = make_portrait_frame([20, 24, 34, 255], 2, 0);

        let sig0_a = extract_selected_sidebar_portrait_signature(&f_slot0_overview).expect("sig0");
        let sig0_b = extract_selected_sidebar_portrait_signature(&f_slot0_forte).expect("sig0_b");
        let sig1 = extract_selected_sidebar_portrait_signature(&f_slot1_overview).expect("sig1");
        let sig2 = extract_selected_sidebar_portrait_signature(&f_slot2_unseen).expect("sig2");

        assert!(
            sidebar_portrait_distance(&sig0_a, &sig0_b) < 0.02,
            "same portrait across tabs must have tiny distance"
        );
        assert!(
            sidebar_portrait_distance(&sig0_a, &sig1) > 0.12,
            "different characters must have large portrait distance"
        );

        // Single-entry cache: matches same character, rejects unseen characters.
        let cache_one = vec![("phrolova".to_string(), sig0_a)];
        assert_eq!(
            match_sidebar_portrait_signature(&sig0_b, &cache_one),
            Some("phrolova")
        );
        assert_eq!(match_sidebar_portrait_signature(&sig1, &cache_one), None);
        assert_eq!(match_sidebar_portrait_signature(&sig2, &cache_one), None);

        // Multi-entry cache: matches learned characters, rejects unseen slot 2.
        let cache_two = vec![
            ("phrolova".to_string(), sig0_a),
            ("qiuyuan".to_string(), sig1),
        ];
        assert_eq!(
            match_sidebar_portrait_signature(&sig0_b, &cache_two),
            Some("phrolova")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig1, &cache_two),
            Some("qiuyuan")
        );
        assert_eq!(match_sidebar_portrait_signature(&sig2, &cache_two), None);
    }

    #[test]
    fn track34b_weapon_rarity_classifier_and_fuzzy_rarity_hint() {
        let make_weapon_frame = |is_backpack: bool, title_rgb: [u8; 3]| -> Frame {
            let (w, h) = (1920u32, 1080u32);
            let mut rgba = vec![24u8; (w as usize) * (h as usize) * 4];
            for px in rgba.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            let roi = if is_backpack {
                BACKPACK_WEAPON_TITLE_ROI
            } else {
                CHARACTER_WEAPON_TITLE_ROI
            };
            let (x0, y0, rw, rh) = roi.to_pixel_bounds(w, h).expect("title roi");
            for py in (y0 + rh / 3)..(y0 + (rh * 2) / 3) {
                for px in (x0 + rw / 8)..(x0 + (rw * 5) / 8) {
                    let idx = (py as usize * w as usize + px as usize) * 4;
                    rgba[idx] = title_rgb[0];
                    rgba[idx + 1] = title_rgb[1];
                    rgba[idx + 2] = title_rgb[2];
                    rgba[idx + 3] = 255;
                }
            }
            Frame::try_new(0, w, h, rgba).expect("weapon frame")
        };

        for is_backpack in [true, false] {
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [242, 210, 102]),
                    is_backpack
                ),
                Some(5)
            );
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [204, 112, 245]),
                    is_backpack
                ),
                Some(4)
            );
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [76, 168, 248]),
                    is_backpack
                ),
                Some(3)
            );
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [92, 232, 138]),
                    is_backpack
                ),
                Some(2)
            );
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [232, 234, 238]),
                    is_backpack
                ),
                Some(1)
            );
            assert_eq!(
                classify_weapon_header_rarity(
                    &make_weapon_frame(is_backpack, [30, 34, 42]),
                    is_backpack
                ),
                None
            );
        }

        // Soft rarity boost (+0.08) breaks a fuzzy tie without overriding an exact weapon name.
        let weapons = &[("Crimson Blade", 5u8), ("Crimson Flade", 4u8)];
        let parsed_4 = parse_weapon_bag_ocr_text_with_rarity(
            "Crimson Xlade\nLevel 80/80\nRank 1",
            weapons,
            &[],
            Some(4),
        );
        assert_eq!(parsed_4.weapon_name.as_deref(), Some("Crimson Flade"));

        let parsed_5 = parse_weapon_bag_ocr_text_with_rarity(
            "Crimson Xlade\nLevel 80/80\nRank 1",
            weapons,
            &[],
            Some(5),
        );
        assert_eq!(parsed_5.weapon_name.as_deref(), Some("Crimson Blade"));

        // Exact weapon name MUST NEVER be overridden even if rarity hint disagrees.
        let parsed_exact = parse_weapon_bag_ocr_text_with_rarity(
            "Crimson Blade\nLevel 90/90\nRank 1",
            weapons,
            &[],
            Some(4),
        );
        assert_eq!(parsed_exact.weapon_name.as_deref(), Some("Crimson Blade"));
    }
}
