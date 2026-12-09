//! Offline CV/OCR regression suite, single-screenshot inspector, and video-frame replay bench
//! for WuWa Helper.
//!
//! Runs the exact production `wuwa-capture`, `wuwa-data`, and `wuwa-domain` pipelines against
//! static PNG/JPEG/WebP screenshots or ordered frame directories without requiring the live game.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Deserializer, Serialize};
use wuwa_capture::ports::{CaptureError, Frame, OcrEngine};
use wuwa_capture::roi::{
    classify_backpack_sonata_icon, crop_roi_rgba, detect_forte_bonus_nodes, detect_pause_modal,
    detect_resonance_chain_sequence, echo_backpack_title_roi, extract_forte_screen_with_ocr,
    extract_telemetry_sample_for_mode, extract_whiwa_score_for_mode, measure_concerto_pct,
    preprocess_dark_panel_for_ocr, ForteScreenDetection, HudCalibrationProfile, NormalizedRect,
};
use wuwa_data::import::{
    parse_discord_card_ocr, parse_roster_screen_ocr, refine_parsed_echoes_with_dataset,
    ParsedDiscordCard, ScannedRosterItem,
};
use wuwa_data::static_data::StaticDataset;
use wuwa_domain::telemetry::{
    analyze_combat_run, AutoRunController, AutoRunPhase, AutoRunTransition, EndgameMode,
    FrameTelemetrySample, InputEvent, RunAnalysisInput, RunDiagnosticReport,
};

/// Default absolute tolerance in percentage points for Boss HP assertions (`±3.5%`).
pub const DEFAULT_BOSS_HP_TOLERANCE_PCT: f64 = 3.5;

/// Default absolute tolerance in percentage points for Concerto Energy assertions (`±4.5%`).
pub const DEFAULT_CONCERTO_TOLERANCE_PCT: f64 = 4.5;

/// Fixed absolute tolerance in seconds for OCR stage timer assertions (`±0.5s`).
pub const DEFAULT_TIMER_TOLERANCE_SECS: f64 = 0.5;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

/// Resolves a HUD calibration profile string (`"16:9"` or `"21:9"`).
pub fn hud_profile_from_str(name: Option<&str>) -> Result<HudCalibrationProfile, String> {
    match name.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("16:9") | Some("16x9") => Ok(HudCalibrationProfile::default_16_9()),
        Some("21:9") | Some("21x9") => Ok(HudCalibrationProfile::default_21_9()),
        Some(other) => Err(format!(
            "unsupported HUD profile '{other}' (expected '16:9' or '21:9')"
        )),
    }
}

/// Resolves an endgame mode string (`"toa"` or `"whiwa"`).
pub fn endgame_mode_from_str(raw: &str) -> Result<EndgameMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "toa" | "tower_of_adversity" => Ok(EndgameMode::Toa),
        "whiwa" | "whimpering_wastes" => Ok(EndgameMode::WhiWa),
        other => Err(format!(
            "unsupported endgame mode '{other}' (expected 'toa' or 'whiwa')"
        )),
    }
}

/// Loads the repository's default static dataset (`data/v1`) from standard relative locations.
pub fn load_default_dataset() -> Result<StaticDataset, String> {
    let candidates = [
        PathBuf::from("data").join("v1"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/v1"),
    ];
    for candidate in &candidates {
        if candidate.is_dir() {
            return StaticDataset::load_from_dir(candidate).map_err(|err| {
                format!(
                    "failed to load static dataset from '{}': {err}",
                    candidate.display()
                )
            });
        }
    }

    let checked = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "unable to locate static dataset directory (checked: {checked})"
    ))
}

/// Decodes a `.png`, `.jpg`/`.jpeg`, or `.webp` image from disk into an RGBA8 [`Frame`].
pub fn load_frame_from_path(path: &Path, timestamp_ms: u64) -> Result<Frame, String> {
    let bytes = fs::read(path)
        .map_err(|err| format!("failed to read image '{}': {err}", path.display()))?;
    let decoded = image::load_from_memory(&bytes)
        .map_err(|err| format!("failed to decode image '{}': {err}", path.display()))?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Frame::try_new(timestamp_ms, width, height, rgba.into_raw())
        .map_err(|err| format!("invalid decoded frame '{}': {err}", path.display()))
}

/// Optional [`OcrEngine`] adapter backed by a local `tesseract` CLI binary (`--psm 6`).
///
/// Encodes each [`Frame`] to a unique temporary PNG in [`std::env::temp_dir`], invokes
/// `tesseract <tmp> stdout --psm 6`, always removes the temp file, and returns stdout.
#[derive(Debug, Clone, Copy, Default)]
pub struct TesseractCliOcrEngine;

impl TesseractCliOcrEngine {
    /// Creates a new [`TesseractCliOcrEngine`] adapter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Returns `true` if `tesseract --version` exits cleanly on `PATH`.
    #[must_use]
    pub fn is_available() -> bool {
        Command::new("tesseract")
            .arg("--version")
            .output()
            .is_ok_and(|out| out.status.success())
    }
}

impl OcrEngine for TesseractCliOcrEngine {
    fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
        let mut png_bytes = Vec::new();
        let encoder = PngEncoder::new(&mut png_bytes);
        encoder
            .write_image(
                frame.rgba(),
                frame.width(),
                frame.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(|err| {
                CaptureError::OcrFailed(format!("failed to encode PNG for tesseract: {err}"))
            })?;

        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path =
            std::env::temp_dir().join(format!("wuwa-bench-ocr-{}-{seq}.png", std::process::id()));

        fs::write(&tmp_path, &png_bytes).map_err(|err| {
            CaptureError::OcrFailed(format!(
                "failed to write temporary OCR PNG '{}': {err}",
                tmp_path.display()
            ))
        })?;

        let output_result = Command::new("tesseract")
            .arg(&tmp_path)
            .arg("stdout")
            .arg("--psm")
            .arg("6")
            .output();

        let _ = fs::remove_file(&tmp_path);

        let output = output_result.map_err(|err| {
            CaptureError::OcrFailed(format!("failed to invoke tesseract binary: {err}"))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(CaptureError::OcrFailed(format!(
                "tesseract exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

/// Top-level `expected.json` regression suite manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchSuite {
    /// Optional default HUD calibration profile (`"16:9"` or `"21:9"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Ordered screenshot regression cases to evaluate.
    #[serde(default)]
    pub cases: Vec<BenchCase>,
}

/// A single screenshot regression case within [`BenchSuite`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchCase {
    /// Relative path to the fixture screenshot file inside the fixtures directory.
    pub file: String,
    /// Optional human-readable description shown in the summary table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Optional endgame mode hint (`Toa` or `WhiWa`) for mode-aware telemetry extraction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<EndgameMode>,
    /// Expected CV and/or OCR observations for this screenshot.
    #[serde(default)]
    pub expect: BenchExpectation,
}

/// Optional CV and OCR assertions for a [`BenchCase`].
///
/// For double-option fields (`Option<Option<T>>`):
/// - Key omitted (`None`): assertion is not checked.
/// - Key set to `null` (`Some(None)`): asserts the observed value MUST be `None`.
/// - Key set to a value (`Some(Some(v))`): asserts the observed value matches `v` (within tolerance when applicable).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BenchExpectation {
    /// Expected Boss HP percentage (`0.0..=100.0`), or `Some(None)` to assert no boss bar.
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub boss_hp_pct: Option<Option<f64>>,
    /// Custom Boss HP percentage tolerance (defaults to `3.5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss_hp_tolerance_pct: Option<f64>,
    /// Expected Concerto Energy percentage (`0.0..=100.0`), or `Some(None)` to assert absent.
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub concerto_pct: Option<Option<f64>>,
    /// Custom Concerto Energy percentage tolerance (defaults to `4.5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concerto_tolerance_pct: Option<f64>,
    /// Expected active team slot (`1..=3`), or `Some(None)` to assert absent/ambiguous.
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_slot: Option<Option<u8>>,
    /// Expected Resonance Chain sequence (`0..=6`), or `Some(None)` to assert non-chain screen.
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub resonance_chain: Option<Option<u8>>,
    /// Expected Forte unlocked bonus nodes (`0..=10`), or `Some(None)` to assert non-Forte screen.
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub forte_bonus_nodes: Option<Option<u8>>,
    /// Expected 5 Forte skill levels (`[Normal, Skill, Forte, Liberation, Intro]`, OCR-dependent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forte_levels: Option<[u8; 5]>,
    /// Expected stage countdown timer in seconds (`±0.5s`, OCR-dependent).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub timer_secs: Option<Option<f64>>,
    /// Expected Whimpering Wastes score (OCR-dependent).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub whiwa_score: Option<Option<u32>>,
    /// Expected detected Resonator ID on Character Menu screens (OCR-dependent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resonator_id: Option<String>,
    /// Expected detected Weapon ID on Character/Backpack Weapon screens (OCR-dependent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_id: Option<String>,
    /// Expected count of parsed Echoes from the Echo details panel (OCR-dependent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo_count: Option<usize>,
}

/// Complete CV + OCR observation extracted from a single screenshot frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchObservation {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Whether an active OCR engine was used for OCR-dependent fields.
    pub ocr_available: bool,
    /// Endgame mode hint passed to telemetry extraction, if any.
    pub mode: Option<EndgameMode>,
    /// Measured Boss HP bar percentage (`0.0..=100.0`).
    pub boss_hp_pct: Option<f64>,
    /// Measured Concerto Energy gauge percentage (`0.0..=100.0`).
    pub concerto_pct: Option<f64>,
    /// Detected active team slot (`1..=3`).
    pub active_slot: Option<u8>,
    /// Whether the Leave / Exit confirmation modal was detected.
    pub pause_modal_visible: bool,
    /// Detected Resonance Chain sequence (`0..=6`).
    pub resonance_chain: Option<u8>,
    /// Detected unlocked Forte bonus nodes (`0..=10`).
    pub forte_bonus_nodes: Option<u8>,
    /// Detected Forte skill levels (`[Normal, Skill, Forte, Liberation, Intro]`, OCR-dependent).
    pub forte_levels: Option<[u8; 5]>,
    /// Per-slot OCR parse confidence mask for `forte_levels` (`true` = parsed, `false` = default fallback).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forte_parsed_skill_mask: Option<[bool; 5]>,
    /// Parsed stage countdown timer in seconds (OCR-dependent).
    pub timer_secs: Option<f64>,
    /// Raw trimmed OCR text from the stage timer ROI.
    pub raw_timer_ocr: Option<String>,
    /// Parsed Whimpering Wastes integer score (OCR-dependent).
    pub whiwa_score: Option<u32>,
    /// Raw trimmed OCR text from the WhiWa score ROI.
    pub raw_whiwa_score_ocr: Option<String>,
    /// Detected Resonator ID (OCR-dependent).
    pub resonator_id: Option<String>,
    /// Detected Resonator display name (OCR-dependent).
    pub resonator_name: Option<String>,
    /// Detected Weapon ID (OCR-dependent).
    pub weapon_id: Option<String>,
    /// Detected Weapon display name (OCR-dependent).
    pub weapon_name: Option<String>,
    /// Number of Echoes parsed from the Echo details panel (OCR-dependent).
    pub echo_count: usize,
    /// Names of Echoes parsed from the Echo details panel.
    pub echo_names: Vec<String>,
    /// Resolved Sonata set names of Echoes parsed from the Echo details panel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub echo_sonata_sets: Vec<String>,
    /// Stack quantities (`Owned: N`) of Echoes parsed from the Echo details panel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub echo_quantities: Vec<u32>,
}

/// Evaluation outcome for a single [`BenchCase`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchCaseReport {
    /// Fixture file path from [`BenchCase::file`].
    pub file: String,
    /// Optional human-readable label from [`BenchCase::label`].
    pub label: Option<String>,
    /// `true` when zero assertion failures occurred.
    pub passed: bool,
    /// Detailed failure diagnostics for each violated expectation.
    pub failures: Vec<String>,
    /// Count of OCR-dependent expectations skipped because `ocr_available == false`.
    pub skipped_ocr_checks: usize,
    /// Informational notes (such as `SKIP_OCR: ...`) recorded during evaluation.
    pub notes: Vec<String>,
}

fn is_known_echo_species(name: &str, dataset: &StaticDataset) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.starts_with("Echo #")
    {
        return false;
    }
    dataset
        .echoes
        .iter()
        .any(|e| e.name.eq_ignore_ascii_case(trimmed))
}

fn is_known_sonata_set(name: &str, dataset: &StaticDataset) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return false;
    }
    dataset
        .sonata_sets
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case(trimmed) || s.id.eq_ignore_ascii_case(trimmed))
}

fn score_parsed_echo_card(card: &ParsedDiscordCard, dataset: &StaticDataset) -> isize {
    let mut positive: usize = 0;
    for echo in &card.echoes {
        positive = positive.saturating_add(100);
        if is_known_echo_species(&echo.name, dataset) {
            positive = positive.saturating_add(45);
        }
        if is_known_sonata_set(&echo.sonata_set, dataset) {
            positive = positive.saturating_add(35);
        }
        positive = positive.saturating_add(echo.substats.len().saturating_mul(10));
    }
    let positive_i = isize::try_from(positive).unwrap_or(isize::MAX);
    let warnings_i = isize::try_from(card.warnings.len().saturating_mul(2)).unwrap_or(isize::MAX);
    positive_i.saturating_sub(warnings_i)
}

fn maybe_recover_echo_title_from_backpack_roi(
    frame: &Frame,
    card: &mut ParsedDiscordCard,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
) {
    if card.echoes.len() != 1 || is_known_echo_species(&card.echoes[0].name, dataset) {
        return;
    }

    let Ok((tw, th, trgba)) = crop_roi_rgba(frame, echo_backpack_title_roi()) else {
        return;
    };

    let title_text = preprocess_dark_panel_for_ocr(tw, th, &trgba, 16, frame.timestamp_ms)
        .ok()
        .and_then(|pre| ocr.read_text(&pre).ok())
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            Frame::try_new(frame.timestamp_ms, tw, th, trgba)
                .ok()
                .and_then(|raw| ocr.read_text(&raw).ok())
                .filter(|text| !text.trim().is_empty())
        });

    let Some(title_raw) = title_text else {
        return;
    };

    let Some(first_title_line) = title_raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
    else {
        return;
    };

    if let Some(ref existing_raw) = card.raw_ocr_text {
        let combined = format!("{first_title_line}\n{existing_raw}");
        if let Ok(mut reparsed) = parse_discord_card_ocr(&combined) {
            refine_parsed_echoes_with_dataset(&mut reparsed, dataset);
            if !reparsed.echoes.is_empty()
                && score_parsed_echo_card(&reparsed, dataset)
                    >= score_parsed_echo_card(card, dataset)
            {
                *card = reparsed;
                return;
            }
        }
    }

    let mut patched = card.clone();
    patched.echoes[0].name = first_title_line.to_string();
    refine_parsed_echoes_with_dataset(&mut patched, dataset);
    if is_known_echo_species(&patched.echoes[0].name, dataset) {
        *card = patched;
    }
}

fn scan_echo_panel_dual_pass(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
) -> Option<ParsedDiscordCard> {
    let (w, h, rgba) = crop_roi_rgba(frame, roi).ok()?;
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, &rgba, 16, frame.timestamp_ms).ok()?;

    let pass1 = ocr.read_text(&preprocessed).ok().and_then(|text| {
        let mut card = parse_discord_card_ocr(&text).ok()?;
        refine_parsed_echoes_with_dataset(&mut card, dataset);
        Some(card)
    });

    if let Some(ref card1) = pass1 {
        let is_complete = !card1.echoes.is_empty()
            && card1.echoes[0].substats.len() >= 5
            && is_known_echo_species(&card1.echoes[0].name, dataset)
            && is_known_sonata_set(&card1.echoes[0].sonata_set, dataset)
            && card1.warnings.is_empty();
        if is_complete {
            return Some(card1.clone());
        }
    }

    let pass2 = Frame::try_new(frame.timestamp_ms, w, h, rgba)
        .ok()
        .and_then(|raw_crop| ocr.read_text(&raw_crop).ok())
        .and_then(|text| {
            let mut card = parse_discord_card_ocr(&text).ok()?;
            refine_parsed_echoes_with_dataset(&mut card, dataset);
            Some(card)
        });

    let mut chosen = match (pass1, pass2) {
        (Some(c1), Some(c2)) => {
            if score_parsed_echo_card(&c1, dataset) >= score_parsed_echo_card(&c2, dataset) {
                c1
            } else {
                c2
            }
        }
        (Some(c1), None) => c1,
        (None, Some(c2)) => c2,
        (None, None) => return None,
    };

    refine_parsed_echoes_with_dataset(&mut chosen, dataset);
    maybe_recover_echo_title_from_backpack_roi(frame, &mut chosen, ocr, dataset);
    maybe_recover_echo_sonata_from_backpack_icon(frame, &mut chosen, dataset);
    Some(chosen)
}

fn maybe_recover_echo_sonata_from_backpack_icon(
    frame: &Frame,
    card: &mut ParsedDiscordCard,
    dataset: &StaticDataset,
) {
    if card.echoes.len() != 1 || is_known_sonata_set(&card.echoes[0].sonata_set, dataset) {
        return;
    }

    let echo_name = card.echoes[0].name.trim();
    let Some(echo_def) = dataset
        .echoes
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(echo_name))
    else {
        return;
    };

    let allowed_ids: Vec<&str> = echo_def.sonata_set_ids.iter().map(String::as_str).collect();
    let Some(sonata_id) = classify_backpack_sonata_icon(frame, &allowed_ids) else {
        return;
    };

    let resolved_name = dataset
        .sonata_sets
        .iter()
        .find(|s| s.id.eq_ignore_ascii_case(&sonata_id))
        .map_or(sonata_id, |s| s.name.clone());
    card.echoes[0].sonata_set = resolved_name;
}

fn score_scanned_roster(item: &ScannedRosterItem) -> isize {
    let mut score: isize = 0;
    if item.resonator_id.is_some() {
        score += 100;
    }
    if item.weapon_id.is_some() {
        score += 100;
    }
    if item.resonator_level.is_some() {
        score += 25;
    }
    if item.weapon_level.is_some() {
        score += 25;
    }
    if item.weapon_rank.is_some() {
        score += 20;
    }
    if item.sequence.is_some() {
        score += 20;
    }
    let warning_penalty =
        isize::try_from(item.warnings.len().saturating_mul(2)).unwrap_or(isize::MAX);
    score.saturating_sub(warning_penalty)
}

fn scan_roster_roi_dual_pass(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
) -> Option<ScannedRosterItem> {
    let (w, h, rgba) = crop_roi_rgba(frame, roi).ok()?;
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, &rgba, 16, frame.timestamp_ms).ok()?;

    let pass1 = ocr
        .read_text(&preprocessed)
        .ok()
        .and_then(|text| parse_roster_screen_ocr(&text, dataset).ok());

    if let Some(ref item1) = pass1 {
        let has_entity = item1.resonator_id.is_some() || item1.weapon_id.is_some();
        let has_detail = item1.resonator_level.is_some()
            || item1.weapon_level.is_some()
            || item1.weapon_rank.is_some()
            || item1.sequence.is_some();
        if has_entity && has_detail && item1.warnings.is_empty() {
            return Some(item1.clone());
        }
    }

    let pass2 = Frame::try_new(frame.timestamp_ms, w, h, rgba)
        .ok()
        .and_then(|raw_crop| ocr.read_text(&raw_crop).ok())
        .and_then(|text| parse_roster_screen_ocr(&text, dataset).ok());

    match (pass1, pass2) {
        (Some(i1), Some(i2)) => {
            if score_scanned_roster(&i1) >= score_scanned_roster(&i2) {
                Some(i1)
            } else {
                Some(i2)
            }
        }
        (Some(i1), None) => Some(i1),
        (None, Some(i2)) => Some(i2),
        (None, None) => None,
    }
}

/// Runs all CV and (when `ocr_available` is `true`) OCR analyzers on a single [`Frame`].
#[must_use]
pub fn inspect_frame(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
    ocr_available: bool,
    dataset: &StaticDataset,
    mode: Option<EndgameMode>,
) -> BenchObservation {
    let active_ocr = ocr_available.then_some(ocr).flatten();

    let (sample, raw_timer_ocr) =
        extract_telemetry_sample_for_mode(frame, profile, active_ocr, mode);
    let pause_modal_visible = detect_pause_modal(frame, profile.pause_modal);
    let (concerto_pct, _) = measure_concerto_pct(frame, profile.concerto_gauge);
    let resonance_chain = detect_resonance_chain_sequence(frame);

    let forte_detection = if let Some(engine) = active_ocr {
        extract_forte_screen_with_ocr(frame, engine)
    } else {
        detect_forte_bonus_nodes(frame).map(|(bonus_nodes_unlocked, bonus_node_flags)| {
            ForteScreenDetection {
                skill_levels: [1; 5],
                parsed_skill_mask: [false; 5],
                bonus_nodes_unlocked,
                bonus_node_flags,
            }
        })
    };
    let forte_bonus_nodes = forte_detection.as_ref().map(|f| f.bonus_nodes_unlocked);
    let forte_levels = forte_detection
        .as_ref()
        .filter(|_| active_ocr.is_some())
        .map(|f| f.skill_levels);
    let forte_parsed_skill_mask = forte_detection.as_ref().map(|f| f.parsed_skill_mask);

    let (whiwa_score, raw_whiwa_score_ocr) = match active_ocr {
        Some(engine) => extract_whiwa_score_for_mode(frame, profile.whiwa_score, engine, mode),
        None => (None, None),
    };

    let (resonator_id, resonator_name, weapon_id, weapon_name) = if let Some(engine) = active_ocr {
        let left = scan_roster_roi_dual_pass(frame, profile.resonator_panel, engine, dataset);
        let chosen = match left {
            Some(ref item) if item.resonator_id.is_some() || item.weapon_id.is_some() => left,
            _ => scan_roster_roi_dual_pass(frame, profile.echo_details_panel, engine, dataset)
                .filter(|item| item.resonator_id.is_some() || item.weapon_id.is_some())
                .or(left),
        };
        match chosen {
            Some(item) => (
                item.resonator_id,
                item.resonator_name,
                item.weapon_id,
                item.weapon_name,
            ),
            None => (None, None, None, None),
        }
    } else {
        (None, None, None, None)
    };

    let (echo_count, echo_names, echo_sonata_sets, echo_quantities) =
        if let Some(engine) = active_ocr {
            match scan_echo_panel_dual_pass(frame, profile.echo_details_panel, engine, dataset) {
                Some(card) => {
                    let names = card.echoes.iter().map(|e| e.name.clone()).collect();
                    let sonata_sets = card.echoes.iter().map(|e| e.sonata_set.clone()).collect();
                    let quantities = card.echoes.iter().map(|e| e.quantity).collect();
                    (card.echoes.len(), names, sonata_sets, quantities)
                }
                None => (0, Vec::new(), Vec::new(), Vec::new()),
            }
        } else {
            (0, Vec::new(), Vec::new(), Vec::new())
        };

    BenchObservation {
        width: frame.width(),
        height: frame.height(),
        ocr_available: active_ocr.is_some(),
        mode,
        boss_hp_pct: sample.boss_hp_pct,
        concerto_pct,
        active_slot: sample.active_slot,
        pause_modal_visible,
        resonance_chain,
        forte_bonus_nodes,
        forte_levels,
        forte_parsed_skill_mask,
        timer_secs: sample.timer_remaining_secs,
        raw_timer_ocr,
        whiwa_score,
        raw_whiwa_score_ocr,
        resonator_id,
        resonator_name,
        weapon_id,
        weapon_name,
        echo_count,
        echo_names,
        echo_sonata_sets,
        echo_quantities,
    }
}

/// Evaluates a [`BenchCase`] expectation against an observed [`BenchObservation`].
///
/// OCR-dependent expectations are cleanly skipped (recording `SKIP_OCR` notes and incrementing
/// `skipped_ocr_checks`) when `ocr_available == false`.
#[must_use]
pub fn evaluate_case(
    case: &BenchCase,
    observation: &BenchObservation,
    ocr_available: bool,
) -> BenchCaseReport {
    let mut failures = Vec::new();
    let mut notes = Vec::new();
    let mut skipped_ocr_checks = 0usize;
    let expect = &case.expect;

    // 1. Boss HP % (CV)
    if let Some(expected_opt) = expect.boss_hp_pct {
        match (expected_opt, observation.boss_hp_pct) {
            (None, None) => {}
            (None, Some(actual)) => failures.push(format!(
                "boss_hp_pct: expected None, got Some({actual:.2}%)"
            )),
            (Some(expected), Some(actual)) => {
                let tol = expect
                    .boss_hp_tolerance_pct
                    .unwrap_or(DEFAULT_BOSS_HP_TOLERANCE_PCT)
                    .abs();
                if (actual - expected).abs() > tol {
                    failures.push(format!(
                        "boss_hp_pct: expected {expected:.2}% ± {tol:.2}%, got {actual:.2}%"
                    ));
                }
            }
            (Some(expected), None) => {
                let tol = expect
                    .boss_hp_tolerance_pct
                    .unwrap_or(DEFAULT_BOSS_HP_TOLERANCE_PCT)
                    .abs();
                failures.push(format!(
                    "boss_hp_pct: expected {expected:.2}% ± {tol:.2}%, got None"
                ));
            }
        }
    }

    // 2. Concerto Energy % (CV)
    if let Some(expected_opt) = expect.concerto_pct {
        match (expected_opt, observation.concerto_pct) {
            (None, None) => {}
            (None, Some(actual)) => failures.push(format!(
                "concerto_pct: expected None, got Some({actual:.2}%)"
            )),
            (Some(expected), Some(actual)) => {
                let tol = expect
                    .concerto_tolerance_pct
                    .unwrap_or(DEFAULT_CONCERTO_TOLERANCE_PCT)
                    .abs();
                if (actual - expected).abs() > tol {
                    failures.push(format!(
                        "concerto_pct: expected {expected:.2}% ± {tol:.2}%, got {actual:.2}%"
                    ));
                }
            }
            (Some(expected), None) => {
                let tol = expect
                    .concerto_tolerance_pct
                    .unwrap_or(DEFAULT_CONCERTO_TOLERANCE_PCT)
                    .abs();
                failures.push(format!(
                    "concerto_pct: expected {expected:.2}% ± {tol:.2}%, got None"
                ));
            }
        }
    }

    // 3. Active slot (CV)
    if let Some(expected) = expect.active_slot {
        if observation.active_slot != expected {
            failures.push(format!(
                "active_slot: expected {expected:?}, got {:?}",
                observation.active_slot
            ));
        }
    }

    // 4. Resonance Chain S0–S6 (CV)
    if let Some(expected) = expect.resonance_chain {
        if observation.resonance_chain != expected {
            failures.push(format!(
                "resonance_chain: expected {expected:?}, got {:?}",
                observation.resonance_chain
            ));
        }
    }

    // 5. Forte unlocked bonus nodes 0..=10 (CV)
    if let Some(expected) = expect.forte_bonus_nodes {
        if observation.forte_bonus_nodes != expected {
            failures.push(format!(
                "forte_bonus_nodes: expected {expected:?}, got {:?}",
                observation.forte_bonus_nodes
            ));
        }
    }

    // 6. Forte skill levels (OCR-dependent)
    if let Some(expected) = expect.forte_levels {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: forte_levels (OCR unavailable)".to_string());
        } else if observation.forte_levels != Some(expected) {
            failures.push(format!(
                "forte_levels: expected {expected:?}, got {:?}",
                observation.forte_levels
            ));
        }
    }

    // 7. Stage timer seconds (OCR-dependent, ±0.5s)
    if let Some(expected_opt) = expect.timer_secs {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: timer_secs (OCR unavailable)".to_string());
        } else {
            match (expected_opt, observation.timer_secs) {
                (None, None) => {}
                (None, Some(actual)) => failures.push(format!(
                    "timer_secs: expected None, got Some({actual:.2}s)"
                )),
                (Some(expected), Some(actual)) => {
                    if (actual - expected).abs() > DEFAULT_TIMER_TOLERANCE_SECS {
                        failures.push(format!(
                            "timer_secs: expected {expected:.2}s ± {DEFAULT_TIMER_TOLERANCE_SECS:.1}s, got {actual:.2}s"
                        ));
                    }
                }
                (Some(expected), None) => failures.push(format!(
                    "timer_secs: expected {expected:.2}s ± {DEFAULT_TIMER_TOLERANCE_SECS:.1}s, got None"
                )),
            }
        }
    }

    // 8. WhiWa score (OCR-dependent)
    if let Some(expected_opt) = expect.whiwa_score {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: whiwa_score (OCR unavailable)".to_string());
        } else if observation.whiwa_score != expected_opt {
            failures.push(format!(
                "whiwa_score: expected {expected_opt:?}, got {:?}",
                observation.whiwa_score
            ));
        }
    }

    // 9. Resonator ID (OCR-dependent)
    if let Some(ref expected) = expect.resonator_id {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: resonator_id (OCR unavailable)".to_string());
        } else if observation.resonator_id.as_deref() != Some(expected.as_str()) {
            failures.push(format!(
                "resonator_id: expected Some({expected:?}), got {:?}",
                observation.resonator_id
            ));
        }
    }

    // 10. Weapon ID (OCR-dependent)
    if let Some(ref expected) = expect.weapon_id {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: weapon_id (OCR unavailable)".to_string());
        } else if observation.weapon_id.as_deref() != Some(expected.as_str()) {
            failures.push(format!(
                "weapon_id: expected Some({expected:?}), got {:?}",
                observation.weapon_id
            ));
        }
    }

    // 11. Echo count (OCR-dependent)
    if let Some(expected) = expect.echo_count {
        if !ocr_available {
            skipped_ocr_checks += 1;
            notes.push("SKIP_OCR: echo_count (OCR unavailable)".to_string());
        } else if observation.echo_count != expected {
            failures.push(format!(
                "echo_count: expected {expected}, got {}",
                observation.echo_count
            ));
        }
    }

    BenchCaseReport {
        file: case.file.clone(),
        label: case.label.clone(),
        passed: failures.is_empty(),
        failures,
        skipped_ocr_checks,
        notes,
    }
}

fn is_supported_image_path(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .is_some_and(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
}

fn load_input_events_from_path(path: &Path) -> Result<Vec<InputEvent>, String> {
    let raw = fs::read_to_string(path).map_err(|err| {
        format!(
            "failed to read input events file '{}': {err}",
            path.display()
        )
    })?;
    let mut events: Vec<InputEvent> = serde_json::from_str(&raw).map_err(|err| {
        format!(
            "failed to parse input events JSON '{}': {err}",
            path.display()
        )
    })?;
    events.sort_by_key(|ev| ev.timestamp_ms);
    Ok(events)
}

/// Replays all `.png`/`.jpg`/`.jpeg`/`.webp` frames in `frames_dir` (sorted lexicographically,
/// spaced by `1000 / fps` ms) through [`extract_telemetry_sample_for_mode`],
/// [`AutoRunController`], and [`analyze_combat_run`], returning the full [`RunDiagnosticReport`].
///
/// Auto-discovers `<frames_dir>/inputs.json` when present; use [`replay_frames_dir_with_inputs`]
/// to pass an explicit synchronized input event log path.
pub fn replay_frames_dir(
    frames_dir: &Path,
    mode: EndgameMode,
    fps: u32,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
) -> Result<RunDiagnosticReport, String> {
    replay_frames_dir_with_inputs(frames_dir, None, mode, fps, profile, ocr)
}

/// Replays all `.png`/`.jpg`/`.jpeg`/`.webp` frames in `frames_dir` alongside an optional
/// synchronized `inputs.json` (`Vec<InputEvent>`) log.
///
/// - When `inputs_path` is `Some(path)`, loads input events from `path` (erroring if unreadable
///   or malformed).
/// - When `inputs_path` is `None`, auto-discovers `<frames_dir>/inputs.json` if it exists.
/// - Synchronizes input timestamps through [`AutoRunController::active_timestamp_ms`] and trims
///   them cleanly to `[start_ts_ms, end_ts_ms]` / `last_active_combat_ts_ms`, matching live
///   telemetry analysis.
pub fn replay_frames_dir_with_inputs(
    frames_dir: &Path,
    inputs_path: Option<&Path>,
    mode: EndgameMode,
    fps: u32,
    profile: &HudCalibrationProfile,
    ocr: Option<&dyn OcrEngine>,
) -> Result<RunDiagnosticReport, String> {
    if fps == 0 {
        return Err("fps must be >= 1".to_string());
    }

    let raw_inputs: Vec<InputEvent> = match inputs_path {
        Some(path) => load_input_events_from_path(path)?,
        None => {
            let candidate = frames_dir.join("inputs.json");
            if candidate.is_file() {
                load_input_events_from_path(&candidate)?
            } else {
                Vec::new()
            }
        }
    };

    let entries = fs::read_dir(frames_dir).map_err(|err| {
        format!(
            "failed to read frames directory '{}': {err}",
            frames_dir.display()
        )
    })?;

    let mut image_paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| {
            format!(
                "failed to enumerate entry in '{}': {err}",
                frames_dir.display()
            )
        })?;
        let path = entry.path();
        if is_supported_image_path(&path) {
            image_paths.push(path);
        }
    }

    image_paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    if image_paths.is_empty() {
        return Err(format!(
            "no .png/.jpg/.jpeg/.webp frames found in '{}'",
            frames_dir.display()
        ));
    }

    let step_ms = (1_000u64 / u64::from(fps)).max(1);
    let mut controller = AutoRunController::new();
    let mut all_samples: Vec<FrameTelemetrySample> = Vec::with_capacity(image_paths.len());
    let mut active_samples: Vec<FrameTelemetrySample> = Vec::new();
    let mut active_inputs: Vec<InputEvent> = Vec::new();
    let mut completed_attempts: Vec<(Vec<FrameTelemetrySample>, Vec<InputEvent>)> = Vec::new();
    let mut input_cursor = 0usize;

    for (idx, path) in image_paths.iter().enumerate() {
        let ts_ms = (idx as u64).saturating_mul(step_ms);
        let frame = load_frame_from_path(path, ts_ms)?;
        let pause_modal_visible = detect_pause_modal(&frame, profile.pause_modal);
        let (mut sample, _raw_timer) =
            extract_telemetry_sample_for_mode(&frame, profile, ocr, Some(mode));
        all_samples.push(sample.clone());

        let whiwa_hud_visible = mode == EndgameMode::WhiWa && sample.whiwa_score.is_some();
        let was_running = controller.phase() == AutoRunPhase::Running;
        let pause_offset_ms = frame
            .timestamp_ms
            .saturating_sub(controller.active_timestamp_ms(frame.timestamp_ms));
        let transition = controller.update_for_mode(
            frame.timestamp_ms,
            sample.timer_remaining_secs,
            sample.boss_hp_pct,
            pause_modal_visible,
            whiwa_hud_visible,
            mode,
        );

        match transition {
            AutoRunTransition::Completed | AutoRunTransition::ResetPreviousAndWaiting => {
                if was_running {
                    while input_cursor < raw_inputs.len()
                        && raw_inputs[input_cursor].timestamp_ms <= ts_ms
                    {
                        let mut ev = raw_inputs[input_cursor];
                        ev.timestamp_ms = ev.timestamp_ms.saturating_sub(pause_offset_ms);
                        active_inputs.push(ev);
                        input_cursor += 1;
                    }
                } else {
                    while input_cursor < raw_inputs.len()
                        && raw_inputs[input_cursor].timestamp_ms <= ts_ms
                    {
                        input_cursor += 1;
                    }
                }

                if matches!(transition, AutoRunTransition::Completed) {
                    if let Some(last_raw_ts) = controller.last_active_combat_ts_ms() {
                        let cutoff_ts = last_raw_ts.saturating_sub(pause_offset_ms);
                        active_samples.retain(|s| s.timestamp_ms <= cutoff_ts);
                        active_inputs.retain(|ev| ev.timestamp_ms <= cutoff_ts);
                    }
                }
                if active_samples.len() >= 2 {
                    completed_attempts.push((
                        std::mem::take(&mut active_samples),
                        std::mem::take(&mut active_inputs),
                    ));
                } else {
                    active_samples.clear();
                    active_inputs.clear();
                }
            }
            AutoRunTransition::Started
            | AutoRunTransition::Resumed
            | AutoRunTransition::None
            | AutoRunTransition::Paused => {
                if controller.phase() == AutoRunPhase::Running {
                    sample.timestamp_ms = controller.active_timestamp_ms(sample.timestamp_ms);
                    active_samples.push(sample);

                    if matches!(
                        transition,
                        AutoRunTransition::Started | AutoRunTransition::Resumed
                    ) {
                        while input_cursor < raw_inputs.len()
                            && raw_inputs[input_cursor].timestamp_ms < ts_ms
                        {
                            input_cursor += 1;
                        }
                    }

                    while input_cursor < raw_inputs.len()
                        && raw_inputs[input_cursor].timestamp_ms <= ts_ms
                    {
                        let mut ev = raw_inputs[input_cursor];
                        ev.timestamp_ms = controller.active_timestamp_ms(ev.timestamp_ms);
                        active_inputs.push(ev);
                        input_cursor += 1;
                    }
                } else {
                    while input_cursor < raw_inputs.len()
                        && raw_inputs[input_cursor].timestamp_ms <= ts_ms
                    {
                        input_cursor += 1;
                    }
                }
            }
        }
    }

    if active_samples.len() >= 2 {
        completed_attempts.push((active_samples, active_inputs));
    }

    let (chosen_samples, mut chosen_inputs) = completed_attempts
        .into_iter()
        .max_by_key(|(samples, _)| samples.len())
        .unwrap_or((all_samples, raw_inputs));

    if let (Some(first), Some(last)) = (chosen_samples.first(), chosen_samples.last()) {
        let start_ts = first.timestamp_ms;
        let end_ts = last.timestamp_ms;
        chosen_inputs.retain(|ev| ev.timestamp_ms >= start_ts && ev.timestamp_ms <= end_ts);
    } else {
        chosen_inputs.clear();
    }

    let floor_name = frames_dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .map_or_else(
            || match mode {
                EndgameMode::Toa => "Offline Replay (ToA)".to_string(),
                EndgameMode::WhiWa => "Offline Replay (WhiWa)".to_string(),
            },
            |dir_name| format!("Replay: {dir_name}"),
        );

    let input = RunAnalysisInput {
        mode,
        floor_name,
        total_boss_hp: None,
        three_star_time_limit_secs: None,
        theoretical_team_dps: None,
        target_rotation_secs: 25.0,
        member_names: [
            "Slot 1".to_string(),
            "Slot 2".to_string(),
            "Slot 3".to_string(),
        ],
        samples: chosen_samples,
        inputs: chosen_inputs,
        whiwa_target_s_score: (mode == EndgameMode::WhiWa).then_some(2_250),
    };

    analyze_combat_run(&input).map_err(|err| format!("combat run analysis failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wuwa_capture::replay::{StubOcrEngine, SyntheticHudBuilder};

    fn sample_observation() -> BenchObservation {
        BenchObservation {
            width: 1920,
            height: 1080,
            ocr_available: true,
            mode: Some(EndgameMode::Toa),
            boss_hp_pct: Some(74.2),
            concerto_pct: Some(88.0),
            active_slot: Some(2),
            pause_modal_visible: false,
            resonance_chain: None,
            forte_bonus_nodes: None,
            forte_levels: None,
            forte_parsed_skill_mask: None,
            timer_secs: Some(152.3),
            raw_timer_ocr: Some("02:32".to_string()),
            whiwa_score: None,
            raw_whiwa_score_ocr: None,
            resonator_id: Some("jinhsi".to_string()),
            resonator_name: Some("Jinhsi".to_string()),
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_name: Some("Ages of Harvest".to_string()),
            echo_count: 1,
            echo_names: vec!["Jué".to_string()],
            echo_sonata_sets: vec!["Celestial Light".to_string()],
            echo_quantities: vec![1],
        }
    }

    #[test]
    fn bench_suite_serde_roundtrip_preserves_none_vs_null_vs_value() {
        let raw_json = r#"{
            "profile": "16:9",
            "cases": [
                {
                    "file": "toa_combat.png",
                    "label": "ToA Hazard F1",
                    "mode": "Toa",
                    "expect": {
                        "boss_hp_pct": 75.0,
                        "boss_hp_tolerance_pct": 2.5,
                        "concerto_pct": null,
                        "active_slot": 1,
                        "resonance_chain": null,
                        "forte_bonus_nodes": 8,
                        "forte_levels": [10, 10, 10, 10, 6],
                        "timer_secs": 152.0,
                        "whiwa_score": null,
                        "resonator_id": "jinhsi",
                        "weapon_id": "ages_of_harvest",
                        "echo_count": 1
                    }
                },
                {
                    "file": "empty_expect.png",
                    "expect": {}
                }
            ]
        }"#;

        let parsed: BenchSuite = serde_json::from_str(raw_json).expect("parse BenchSuite JSON");
        assert_eq!(parsed.profile.as_deref(), Some("16:9"));
        assert_eq!(parsed.cases.len(), 2);

        let first = &parsed.cases[0].expect;
        assert_eq!(first.boss_hp_pct, Some(Some(75.0)));
        assert_eq!(first.boss_hp_tolerance_pct, Some(2.5));
        assert_eq!(first.concerto_pct, Some(None));
        assert_eq!(first.active_slot, Some(Some(1)));
        assert_eq!(first.resonance_chain, Some(None));
        assert_eq!(first.forte_bonus_nodes, Some(Some(8)));
        assert_eq!(first.forte_levels, Some([10, 10, 10, 10, 6]));
        assert_eq!(first.timer_secs, Some(Some(152.0)));
        assert_eq!(first.whiwa_score, Some(None));
        assert_eq!(first.resonator_id.as_deref(), Some("jinhsi"));
        assert_eq!(first.weapon_id.as_deref(), Some("ages_of_harvest"));
        assert_eq!(first.echo_count, Some(1));

        let second = &parsed.cases[1].expect;
        assert_eq!(second.boss_hp_pct, None);
        assert_eq!(second.concerto_pct, None);
        assert_eq!(second.active_slot, None);
        assert_eq!(second.timer_secs, None);

        // Full roundtrip preserves all three states: omitted (None), null (Some(None)), value (Some(Some(v))).
        let reserialized = serde_json::to_string_pretty(&parsed).expect("serialize BenchSuite");
        let reparsed: BenchSuite =
            serde_json::from_str(&reserialized).expect("reparse BenchSuite JSON");
        assert_eq!(parsed, reparsed);
    }

    #[test]
    fn evaluate_case_handles_pass_tolerance_null_assertions_and_ocr_skip() {
        let obs = sample_observation();

        // 1. Pass within default tolerances (±3.5% HP, ±4.5% Concerto, ±0.5s timer).
        let passing_case = BenchCase {
            file: "combat.png".to_string(),
            label: Some("Within tolerance".to_string()),
            mode: Some(EndgameMode::Toa),
            expect: BenchExpectation {
                boss_hp_pct: Some(Some(75.0)),
                concerto_pct: Some(Some(91.5)),
                active_slot: Some(Some(2)),
                resonance_chain: Some(None),
                timer_secs: Some(Some(152.0)),
                whiwa_score: Some(None),
                resonator_id: Some("jinhsi".to_string()),
                weapon_id: Some("ages_of_harvest".to_string()),
                echo_count: Some(1),
                ..BenchExpectation::default()
            },
        };
        let report_pass = evaluate_case(&passing_case, &obs, true);
        assert!(
            report_pass.passed,
            "expected pass, got failures: {:?}",
            report_pass.failures
        );
        assert_eq!(report_pass.skipped_ocr_checks, 0);

        // 2. Fail on tighter custom tolerance, wrong slot, and asserting None when Some is observed.
        let failing_case = BenchCase {
            file: "combat.png".to_string(),
            label: Some("Strict failure".to_string()),
            mode: Some(EndgameMode::Toa),
            expect: BenchExpectation {
                boss_hp_pct: Some(Some(75.0)),
                boss_hp_tolerance_pct: Some(0.2),
                concerto_pct: Some(None),
                active_slot: Some(Some(1)),
                timer_secs: Some(Some(150.0)),
                ..BenchExpectation::default()
            },
        };
        let report_fail = evaluate_case(&failing_case, &obs, true);
        assert!(!report_fail.passed);
        assert_eq!(report_fail.failures.len(), 4);

        // 3. When ocr_available == false, OCR checks skip cleanly with SKIP_OCR notes while CV checks still run.
        let ocr_only_mismatch_case = BenchCase {
            file: "forte.png".to_string(),
            label: Some("CV pass + OCR skipped".to_string()),
            mode: None,
            expect: BenchExpectation {
                boss_hp_pct: Some(Some(74.0)),
                forte_levels: Some([10, 10, 10, 10, 10]),
                timer_secs: Some(Some(99.0)),
                whiwa_score: Some(Some(2_500)),
                resonator_id: Some("camellya".to_string()),
                weapon_id: Some("red_spring".to_string()),
                echo_count: Some(5),
                ..BenchExpectation::default()
            },
        };
        let report_skip = evaluate_case(&ocr_only_mismatch_case, &obs, false);
        assert!(
            report_skip.passed,
            "CV passed and OCR checks must be skipped cleanly: {:?}",
            report_skip.failures
        );
        assert_eq!(report_skip.skipped_ocr_checks, 6);
        assert_eq!(report_skip.notes.len(), 6);
        assert!(report_skip.notes.iter().all(|n| n.starts_with("SKIP_OCR:")));
    }

    #[test]
    fn inspect_frame_and_replay_frames_dir_run_end_to_end() {
        let profile = HudCalibrationProfile::default_16_9();
        let dataset = load_default_dataset().expect("load default static dataset");

        let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(0)
            .boss_hp_pct(62.0)
            .active_slot(3)
            .build()
            .expect("build synthetic HUD frame");
        let ocr = StubOcrEngine::fixed("02:45");

        let obs = inspect_frame(
            &frame,
            &profile,
            Some(&ocr),
            true,
            &dataset,
            Some(EndgameMode::Toa),
        );
        assert_eq!(obs.width, 640);
        assert_eq!(obs.height, 360);
        assert!(obs.ocr_available);
        assert!(obs.boss_hp_pct.is_some_and(|hp| (hp - 62.0).abs() <= 3.5));
        assert_eq!(obs.active_slot, Some(3));
        assert!(obs.timer_secs.is_some_and(|t| (t - 165.0).abs() <= 0.5));

        // Write 4 synthetic PNG frames into a temp directory and replay them at 2 fps.
        let tmp_dir =
            std::env::temp_dir().join(format!("wuwa-bench-replay-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp replay dir");

        for (idx, hp) in [100.0, 92.0, 84.0, 76.0].iter().enumerate() {
            let synth = SyntheticHudBuilder::new(640, 360, profile.clone())
                .boss_hp_pct(*hp)
                .active_slot(1)
                .build()
                .expect("synthetic replay frame");
            let mut png_bytes = Vec::new();
            PngEncoder::new(&mut png_bytes)
                .write_image(
                    synth.rgba(),
                    synth.width(),
                    synth.height(),
                    ExtendedColorType::Rgba8,
                )
                .expect("encode replay png");
            let path = tmp_dir.join(format!("frame_{idx:04}.png"));
            fs::write(&path, &png_bytes).expect("write replay png");
        }

        let seq_ocr = StubOcrEngine::with_fn(|f| {
            let rem = 180u64.saturating_sub(f.timestamp_ms / 1_000);
            Ok(format!("{:02}:{:02}", rem / 60, rem % 60))
        });

        let report = replay_frames_dir(&tmp_dir, EndgameMode::Toa, 2, &profile, Some(&seq_ocr))
            .expect("replay_frames_dir succeeds");
        let _ = fs::remove_dir_all(&tmp_dir);

        assert_eq!(report.mode, EndgameMode::Toa);
        assert!(report.duration_secs > 0.0);
        assert!(report.boss_hp_remaining_pct < 90.0);
    }

    #[test]
    fn replay_frames_dir_with_inputs_loads_inputs_and_computes_rotation_and_field_metrics() {
        use wuwa_domain::telemetry::CombatAction;

        let profile = HudCalibrationProfile::default_16_9();
        let tmp_dir = std::env::temp_dir().join(format!(
            "wuwa-bench-replay-inputs-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create temp replay dir");

        // Write 28 synthetic frames at 1 fps (0..27s) with Boss HP draining 100% -> 46%.
        for idx in 0..28u32 {
            let hp = 100.0 - f64::from(idx) * 2.0;
            let active_slot = if !(8..20).contains(&idx) {
                1
            } else if idx < 14 {
                2
            } else {
                3
            };
            let synth = SyntheticHudBuilder::new(640, 360, profile.clone())
                .boss_hp_pct(hp)
                .active_slot(active_slot)
                .build()
                .expect("synthetic replay frame");
            let mut png_bytes = Vec::new();
            PngEncoder::new(&mut png_bytes)
                .write_image(
                    synth.rgba(),
                    synth.width(),
                    synth.height(),
                    ExtendedColorType::Rgba8,
                )
                .expect("encode replay png");
            let path = tmp_dir.join(format!("frame_{idx:04}.png"));
            fs::write(&path, &png_bytes).expect("write replay png");
        }

        // Write synchronized combat inputs covering a full 1 -> 2 -> 3 -> 1 rotation cycle
        // plus one out-of-window trailing event at 99_000ms that must be trimmed.
        let events = vec![
            InputEvent {
                timestamp_ms: 2_000,
                action: CombatAction::Swap(1),
            },
            InputEvent {
                timestamp_ms: 3_000,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 4_500,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 6_000,
                action: CombatAction::Echo,
            },
            InputEvent {
                timestamp_ms: 8_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 9_500,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 11_000,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 14_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 15_500,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 17_500,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 20_000,
                action: CombatAction::Swap(1),
            },
            InputEvent {
                timestamp_ms: 22_000,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 24_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 99_000,
                action: CombatAction::Dodge,
            },
        ];

        let inputs_path = tmp_dir.join("inputs.json");
        fs::write(
            &inputs_path,
            serde_json::to_string_pretty(&events).expect("serialize inputs"),
        )
        .expect("write inputs.json");

        let seq_ocr = StubOcrEngine::with_fn(|f| {
            let rem = 180u64.saturating_sub(f.timestamp_ms / 1_000);
            Ok(format!("{:02}:{:02}", rem / 60, rem % 60))
        });

        // 1. Explicit `--inputs` path
        let report_explicit = replay_frames_dir_with_inputs(
            &tmp_dir,
            Some(&inputs_path),
            EndgameMode::Toa,
            1,
            &profile,
            Some(&seq_ocr),
        )
        .expect("replay_frames_dir_with_inputs explicit succeeds");

        // 2. Auto-discovery of `<frames_dir>/inputs.json` when `inputs_path` is `None`
        let report_auto = replay_frames_dir_with_inputs(
            &tmp_dir,
            None,
            EndgameMode::Toa,
            1,
            &profile,
            Some(&seq_ocr),
        )
        .expect("replay_frames_dir_with_inputs auto-discovery succeeds");

        let _ = fs::remove_dir_all(&tmp_dir);

        assert_eq!(report_explicit, report_auto);
        assert!(
            report_explicit.total_inputs >= 10,
            "expected >= 10 trimmed combat inputs, got {}",
            report_explicit.total_inputs
        );
        // Trailing 99_000ms dodge must have been trimmed out.
        assert_eq!(report_explicit.dodge_count, 1);
        assert!(report_explicit.input_summary.swap_count >= 3);
        assert!(report_explicit.input_summary.liberation_count >= 2);
        assert!(
            report_explicit
                .measured_avg_rotation_secs
                .is_some_and(|rot| rot >= 8.0),
            "expected measured rotation duration, got {:?}",
            report_explicit.measured_avg_rotation_secs
        );
        assert!(
            !report_explicit.rotation_cycles.is_empty(),
            "expected at least one completed rotation cycle"
        );
        let active_slots_with_time = report_explicit
            .field_shares
            .iter()
            .filter(|s| s.total_secs > 0.0)
            .count();
        assert!(
            active_slots_with_time >= 3,
            "expected field-time across all 3 slots, got {:?}",
            report_explicit.field_shares
        );
    }

    #[test]
    fn classify_backpack_sonata_icon_verified_against_real_backpack_fixtures() {
        let fixtures_dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/test_fixtures");
        if !fixtures_dir.is_dir() {
            return;
        }
        let dataset = load_default_dataset().expect("load default dataset");

        // 1. Havoc Dreadmane (+25) -> echoes.json allows ["molten_rift", "sun_sinking_eclipse"]
        let dreadmane =
            load_frame_from_path(&fixtures_dir.join("echo_backpack_havoc_dreadmane.jpg"), 0)
                .expect("load dreadmane fixture");
        let dreadmane_allowed: Vec<&str> = dataset
            .echoes
            .iter()
            .find(|e| e.id == "havoc_dreadmane")
            .expect("havoc_dreadmane in dataset")
            .sonata_set_ids
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            classify_backpack_sonata_icon(&dreadmane, &dreadmane_allowed).as_deref(),
            Some("sun_sinking_eclipse")
        );

        // 2. Reminiscence: Fenrico (+20, blue Law of Harmony ring) -> ["dream_of_the_lost", "law_of_harmony"]
        let fenrico =
            load_frame_from_path(&fixtures_dir.join("echo_unmaxed_fenrico_plus20.png"), 0)
                .expect("load fenrico fixture");
        let fenrico_allowed: Vec<&str> = dataset
            .echoes
            .iter()
            .find(|e| e.id == "reminiscence_fenrico")
            .expect("reminiscence_fenrico in dataset")
            .sonata_set_ids
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            classify_backpack_sonata_icon(&fenrico, &fenrico_allowed).as_deref(),
            Some("law_of_harmony")
        );

        // 3. Reminiscence: Threnodian - Leviathan (+10, Havoc pink scissors) -> ["flamewings_shadow", "thread_of_severed_fate"]
        let leviathan =
            load_frame_from_path(&fixtures_dir.join("echo_unmaxed_leviathan_plus10.png"), 0)
                .expect("load leviathan fixture");
        let leviathan_allowed: Vec<&str> = dataset
            .echoes
            .iter()
            .find(|e| e.id == "reminiscence_threnodian_leviathan")
            .expect("reminiscence_threnodian_leviathan in dataset")
            .sonata_set_ids
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            classify_backpack_sonata_icon(&leviathan, &leviathan_allowed).as_deref(),
            Some("thread_of_severed_fate")
        );

        // 4. Thousand-Puppet Pavilion (+0, Neutral white feather ring)
        let pavilion = load_frame_from_path(
            &fixtures_dir.join("echo_stacked_backpack_pavilion_x3.png"),
            0,
        )
        .expect("load pavilion fixture");
        assert_eq!(
            classify_backpack_sonata_icon(&pavilion, &["song_of_feathered_trace", "molten_rift"])
                .as_deref(),
            Some("song_of_feathered_trace")
        );

        // 5. Reminiscence: Denia (+0, vivid red Fusion ring):
        //    - Disambiguates cleanly vs non-Fusion set (e.g. Aero green)
        //    - Refuses to hallucinate between two same-hue Fusion sets
        let denia =
            load_frame_from_path(&fixtures_dir.join("echo_stacked_backpack_denia_x4.png"), 0)
                .expect("load denia fixture");
        assert_eq!(
            classify_backpack_sonata_icon(&denia, &["flaming_clawprint", "windward_pilgrimage"])
                .as_deref(),
            Some("flaming_clawprint")
        );
        assert_eq!(
            classify_backpack_sonata_icon(&denia, &["flaming_clawprint", "flamewings_shadow"]),
            None
        );

        // 6. Equip screen (different layout, no icon at Backpack ROI) -> cleanly returns None
        let equip_fenrico =
            load_frame_from_path(&fixtures_dir.join("echo_equip_fenrico_dream.jpg"), 0)
                .expect("load equip fenrico fixture");
        assert_eq!(
            classify_backpack_sonata_icon(&equip_fenrico, &fenrico_allowed),
            None
        );
    }
}
