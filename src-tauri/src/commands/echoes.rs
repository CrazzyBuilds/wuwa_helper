//! Echo inventory CRUD, JSON import/export, Discord card OCR, and screen/passive Echo scanning commands.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use wuwa_capture::platform::{default_frame_source_for_target, default_ocr_engine};
use wuwa_capture::ports::{CaptureError, Frame, FrameSource, OcrEngine};
use wuwa_capture::roi::{
    crop_roi_rgba, detect_frame_change, preprocess_dark_panel_for_ocr, HudCalibrationProfile,
    NormalizedRect,
};
use wuwa_data::import::{
    export_inventory_snapshot, import_echoes_from_json, parse_discord_card_ocr, ImportItemIssue,
    ParsedDiscordCard,
};
use wuwa_domain::echo::{
    triage_echo_inventory as evaluate_echo_triage, Echo, EchoResonatorProfile, EchoTriageSummary,
};
use wuwa_domain::model::Element;

use super::{compute_frame_mean_brightness, encode_rgba_preview_png_data_url};
use crate::error::IpcError;
use crate::state::{resolved_hud_profile, AppState, CaptureSettings};

const WATCH_SCAN_CHANGE_THRESHOLD: f64 = 0.04;
const WATCH_SCAN_POLL_INTERVAL: Duration = Duration::from_millis(250);
pub(super) const ECHO_DIAG_PREVIEW_MAX_DIM: u32 = 480;

/// Summary returned after importing Echoes from native or community JSON into SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportEchoesSummary {
    /// Auto-detected input format identifier (e.g., `"wuwa_helper_v1"`, `"community_json"`).
    pub source_format: String,
    /// Number of valid Echoes persisted to SQLite.
    pub imported_count: usize,
    /// IDs of all Echoes persisted to SQLite in import order.
    pub imported_ids: Vec<String>,
    /// Individual items that failed parsing or validation and were skipped.
    pub skipped: Vec<ImportItemIssue>,
}

/// Visual & OCR Echo panel diagnostic snapshot returned by [`test_echo_capture_diagnostics`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoCaptureDiagnosticsResult {
    /// Active capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// Active HUD calibration profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Captured full frame width in pixels.
    pub frame_width: u32,
    /// Captured full frame height in pixels.
    pub frame_height: u32,
    /// Mean Rec.709 frame luminance across `[0.0..=255.0]` (values `< 3.0` indicate a black frame).
    pub mean_brightness: f64,
    /// `true` when `mean_brightness < 3.0` (e.g., DX12 exclusive fullscreen or blocked capture).
    pub is_likely_black_frame: bool,
    /// Active normalized ROI used to crop the Echo details panel.
    pub echo_roi: NormalizedRect,
    /// PNG data URL (`data:image/png;base64,...`) of the exact cropped `echo_details_panel` ROI.
    pub echo_crop_png_base64: String,
    /// PNG data URL (`data:image/png;base64,...`) of the `preprocess_dark_panel_for_ocr` output.
    pub echo_preprocessed_png_base64: String,
    /// Raw OCR text produced during Echo panel analysis, if available.
    pub raw_ocr_text: Option<String>,
    /// Parsed Echo card from dual-pass Echo OCR, if OCR succeeded.
    pub parsed_card: Option<ParsedDiscordCard>,
}

/// Pure implementation for listing all stored Echoes from SQLite.
pub fn list_echoes_impl(state: &AppState) -> Result<Vec<Echo>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_echoes().map_err(IpcError::from)
}

/// Tauri command wrapper for listing all stored Echoes.
#[tauri::command]
pub fn list_echoes(state: State<'_, AppState>) -> Result<Vec<Echo>, IpcError> {
    list_echoes_impl(state.inner())
}

/// Pure implementation for inserting or updating an Echo in SQLite.
pub fn upsert_echo_impl(state: &AppState, echo: &Echo) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_echo(echo).map_err(IpcError::from)
}

/// Tauri command wrapper for inserting or updating an Echo.
#[tauri::command]
pub fn upsert_echo(state: State<'_, AppState>, echo: Echo) -> Result<(), IpcError> {
    upsert_echo_impl(state.inner(), &echo)
}

/// Pure implementation for deleting an Echo by ID from SQLite.
pub fn delete_echo_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_echo(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting an Echo by ID.
#[tauri::command]
pub fn delete_echo(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_echo_impl(state.inner(), &id)
}

/// Pure implementation evaluating every stored Echo in SQLite across all static Resonators
/// and Sonata sets to produce Data Merge / Keep / Upgrade verdicts and Top 3 Resonator fits.
pub fn triage_echo_inventory_impl(state: &AppState) -> Result<EchoTriageSummary, IpcError> {
    let echoes = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    let dataset = state.dataset();
    let sonata_elements: HashMap<String, Option<Element>> = dataset
        .sonata_sets
        .iter()
        .map(|set| (set.name.clone(), set.element_bonus))
        .collect();
    let sonata_name_by_id: HashMap<&str, &str> = dataset
        .sonata_sets
        .iter()
        .map(|set| (set.id.as_str(), set.name.as_str()))
        .collect();

    let resonator_profiles: Vec<EchoResonatorProfile> = dataset
        .resonators
        .iter()
        .map(|res| {
            let mut preferred_sonata_names = Vec::new();
            if let Some(ref primary_id) = res.recommended_sonata_id {
                if let Some(&name) = sonata_name_by_id.get(primary_id.as_str()) {
                    preferred_sonata_names.push(name.to_string());
                }
            }
            if let Some(ref secondary_id) = res.recommended_secondary_sonata_id {
                if let Some(&name) = sonata_name_by_id.get(secondary_id.as_str()) {
                    preferred_sonata_names.push(name.to_string());
                }
            }

            let role_lower = res.role.trim().to_ascii_lowercase();
            let is_support = role_lower.contains("support") || role_lower.contains("heal");

            EchoResonatorProfile {
                id: res.id.clone(),
                name: res.name.clone(),
                element: res.element,
                scaling_stat: res.scaling_stat,
                primary_damage_kind: res.primary_damage_kind,
                is_support,
                preferred_sonata_names,
                preferred_substats: res.recommended_substats.clone(),
            }
        })
        .collect();

    Ok(evaluate_echo_triage(
        &echoes,
        &resonator_profiles,
        &sonata_elements,
    ))
}

/// Tauri command wrapper for Smart Echo Triage & Best-Fit Resonator Matcher across the inventory.
#[tauri::command]
pub fn triage_echo_inventory(state: State<'_, AppState>) -> Result<EchoTriageSummary, IpcError> {
    triage_echo_inventory_impl(state.inner())
}

/// Pure implementation for atomically equipping an Echo loadout onto a Resonator in SQLite.
pub fn equip_echo_loadout_impl(
    state: &AppState,
    resonator_id: &str,
    echo_ids: &[String],
) -> Result<usize, IpcError> {
    let mut repo = state.lock_repo()?;
    repo.equip_echo_loadout(resonator_id, echo_ids)
        .map_err(IpcError::from)
}

/// Tauri command wrapper for atomically equipping an Echo loadout onto a Resonator.
#[tauri::command(rename_all = "snake_case")]
pub fn equip_echo_loadout(
    state: State<'_, AppState>,
    resonator_id: String,
    echo_ids: Vec<String>,
) -> Result<usize, IpcError> {
    equip_echo_loadout_impl(state.inner(), &resonator_id, &echo_ids)
}

/// Pure implementation for importing Echoes from native or community JSON into SQLite.
pub fn import_echoes_json_impl(
    state: &AppState,
    raw_json: &str,
) -> Result<ImportEchoesSummary, IpcError> {
    let parsed = import_echoes_from_json(raw_json)?;
    let imported_ids: Vec<String> = parsed.imported.iter().map(|echo| echo.id.clone()).collect();

    {
        let mut repo = state.lock_repo()?;
        repo.upsert_echoes_batch(&parsed.imported)?;
    }

    Ok(ImportEchoesSummary {
        source_format: parsed.source_format,
        imported_count: imported_ids.len(),
        imported_ids,
        skipped: parsed.skipped,
    })
}

/// Tauri command wrapper for importing Echoes from native or community JSON.
#[tauri::command(rename_all = "snake_case")]
pub fn import_echoes_json(
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ImportEchoesSummary, IpcError> {
    import_echoes_json_impl(state.inner(), &raw_json)
}

/// Pure implementation for exporting all stored Echoes and saved Resonator builds as native JSON.
pub fn export_inventory_json_impl(state: &AppState) -> Result<String, IpcError> {
    let (echoes, builds) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let builds = repo.list_resonator_builds()?;
        (echoes, builds)
    };

    export_inventory_snapshot(echoes, builds).map_err(IpcError::from)
}

/// Tauri command wrapper for exporting the full inventory snapshot as native JSON.
#[tauri::command]
pub fn export_inventory_json(state: State<'_, AppState>) -> Result<String, IpcError> {
    export_inventory_json_impl(state.inner())
}

/// Pure implementation for parsing OCR text extracted from a WuWa Discord Bot build card.
pub fn parse_discord_card_ocr_impl(raw_text: &str) -> Result<ParsedDiscordCard, IpcError> {
    parse_discord_card_ocr(raw_text).map_err(IpcError::from)
}

/// Tauri command wrapper for parsing OCR text from a WuWa Discord Bot build card.
#[tauri::command(rename_all = "snake_case")]
pub fn parse_discord_card_ocr_cmd(raw_text: String) -> Result<ParsedDiscordCard, IpcError> {
    parse_discord_card_ocr_impl(&raw_text)
}

/// Pure testable helper decoding an encoded PNG/JPEG/WebP byte buffer into an RGBA8 [`Frame`],
/// running the supplied [`OcrEngine`], and parsing a WuWa Discord Bot build card.
pub fn scan_image_bytes_with_ocr(
    bytes: &[u8],
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let decoded = image::load_from_memory(bytes).map_err(|err| {
        IpcError::new(
            "INVALID_IMAGE",
            format!("unable to decode PNG/JPEG/WebP image buffer: {err}"),
        )
    })?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let frame = Frame::try_new(0, width, height, rgba.into_raw())?;
    let raw_text = ocr.read_text(&frame)?;
    parse_discord_card_ocr(&raw_text).map_err(IpcError::from)
}

/// Tauri command decoding a base64-encoded PNG/JPEG/WebP build card screenshot, running native
/// OS OCR, and parsing the Resonator, Weapon, and Echoes.
#[tauri::command(rename_all = "snake_case")]
pub fn scan_image_base64_discord_card(image_base64: String) -> Result<ParsedDiscordCard, IpcError> {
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

    let bytes = BASE64_STANDARD.decode(&cleaned).map_err(|err| {
        IpcError::new(
            "INVALID_BASE64",
            format!("failed to decode base64 image payload: {err}"),
        )
    })?;

    let ocr = default_ocr_engine()?;
    scan_image_bytes_with_ocr(&bytes, ocr.as_ref())
}

fn score_parsed_echo_card(card: &ParsedDiscordCard) -> isize {
    let total_substats: usize = card.echoes.iter().map(|echo| echo.substats.len()).sum();
    let positive = card
        .echoes
        .len()
        .saturating_mul(100)
        .saturating_add(total_substats.saturating_mul(10));
    let positive_i = isize::try_from(positive).unwrap_or(isize::MAX);
    let warnings_i = isize::try_from(card.warnings.len()).unwrap_or(isize::MAX);
    positive_i.saturating_sub(warnings_i)
}

/// Runs dual-pass Echo panel OCR using a precomputed dark-on-white preprocessed [`Frame`]
/// (Pass 1: preprocessed panel; Pass 2: raw RGBA crop when Pass 1 produced 0 echoes, `< 5`
/// substats on the first echo, or any warnings) and returns the higher-scoring parsed card.
fn scan_echo_panel_dual_pass_with_preprocessed(
    w: u32,
    h: u32,
    rgba: &[u8],
    preprocessed: &Frame,
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let pass1_ocr = ocr.read_text(preprocessed);
    let pass1_parsed = match &pass1_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text)),
        Err(_) => None,
    };

    if let Some(Ok(card1)) = &pass1_parsed {
        let is_complete_pass1 = !card1.echoes.is_empty()
            && card1.echoes[0].substats.len() >= 5
            && card1.warnings.is_empty();
        if is_complete_pass1 {
            return Ok(card1.clone());
        }
    }

    let raw_crop = Frame::try_new(timestamp_ms, w, h, rgba.to_vec())?;
    let pass2_ocr = ocr.read_text(&raw_crop);
    let pass2_parsed = match &pass2_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text)),
        Err(_) => None,
    };

    match (pass1_parsed, pass2_parsed) {
        (Some(Ok(c1)), Some(Ok(c2))) => {
            if score_parsed_echo_card(&c1) >= score_parsed_echo_card(&c2) {
                Ok(c1)
            } else {
                Ok(c2)
            }
        }
        (Some(Ok(c1)), _) => Ok(c1),
        (_, Some(Ok(c2))) => Ok(c2),
        (Some(Err(parse_err)), _) => Err(IpcError::from(parse_err)),
        (_, Some(Err(parse_err))) => Err(IpcError::from(parse_err)),
        (None, None) => match pass1_ocr {
            Err(ocr_err) => Err(IpcError::from(ocr_err)),
            Ok(_) => match pass2_ocr {
                Err(ocr_err) => Err(IpcError::from(ocr_err)),
                Ok(_) => Err(IpcError::new(
                    "OCR_FAILED",
                    "echo panel OCR returned no readable text",
                )),
            },
        },
    }
}

/// Runs dual-pass Echo panel OCR (Pass 1: dark-on-white contrast-inverted panel; Pass 2: raw RGBA
/// crop when Pass 1 produced 0 echoes, `< 5` substats on the first echo, or any warnings) and
/// returns the higher-scoring parsed card.
fn scan_echo_panel_dual_pass(
    w: u32,
    h: u32,
    rgba: &[u8],
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, rgba, 16, timestamp_ms)?;
    scan_echo_panel_dual_pass_with_preprocessed(w, h, rgba, &preprocessed, timestamp_ms, ocr)
}

/// Pure testable implementation of 1-click visual & OCR Echo panel capture diagnostics.
pub fn test_echo_capture_diagnostics_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let profile = resolved_hud_profile(settings);
    let echo_roi = profile.echo_details_panel;
    let mean_brightness = compute_frame_mean_brightness(&frame);
    let is_likely_black_frame = mean_brightness < 3.0;

    let (crop_w, crop_h, crop_rgba) = crop_roi_rgba(&frame, echo_roi)?;
    let preprocessed =
        preprocess_dark_panel_for_ocr(crop_w, crop_h, &crop_rgba, 16, frame.timestamp_ms)?;

    let echo_crop_png_base64 =
        encode_rgba_preview_png_data_url(crop_w, crop_h, &crop_rgba, ECHO_DIAG_PREVIEW_MAX_DIM)?;
    let echo_preprocessed_png_base64 = encode_rgba_preview_png_data_url(
        preprocessed.width(),
        preprocessed.height(),
        preprocessed.rgba(),
        ECHO_DIAG_PREVIEW_MAX_DIM,
    )?;

    let (raw_ocr_text, parsed_card) = match ocr {
        Some(engine) => match scan_echo_panel_dual_pass_with_preprocessed(
            crop_w,
            crop_h,
            &crop_rgba,
            &preprocessed,
            frame.timestamp_ms,
            engine,
        ) {
            Ok(card) => {
                let raw = card
                    .raw_ocr_text
                    .clone()
                    .filter(|text| !text.trim().is_empty());
                (raw, Some(card))
            }
            Err(_) => (None, None),
        },
        None => (None, None),
    };

    Ok(EchoCaptureDiagnosticsResult {
        capture_target: settings.capture_target.clone(),
        hud_profile: settings.hud_profile.clone(),
        frame_width: frame.width(),
        frame_height: frame.height(),
        mean_brightness,
        is_likely_black_frame,
        echo_roi,
        echo_crop_png_base64,
        echo_preprocessed_png_base64,
        raw_ocr_text,
        parsed_card,
    })
}

/// Captures a single frame using the persisted capture settings and returns brightness,
/// Echo ROI crop/preprocessed PNG previews, raw OCR text, and parsed Echo card.
pub fn test_echo_capture_diagnostics_impl(
    state: &AppState,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_echo_capture_diagnostics_with_sources(frame_source.as_mut(), ocr.as_deref(), &settings)
}

/// Tauri command wrapper running 1-click visual & OCR Echo capture diagnostics.
#[tauri::command]
pub fn test_echo_capture_diagnostics(
    state: State<'_, AppState>,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    test_echo_capture_diagnostics_impl(state.inner())
}

/// Pure testable helper capturing one frame, cropping the Echo details panel ROI, running dual-pass
/// OCR (dark-on-white preprocessed + raw RGBA fallback), and parsing the Echo card.
pub fn scan_screen_echo_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
) -> Result<ParsedDiscordCard, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let (w, h, rgba) = crop_roi_rgba(&frame, profile.echo_details_panel)?;
    scan_echo_panel_dual_pass(w, h, &rgba, frame.timestamp_ms, ocr)
}

/// Captures a single screen frame using the persisted capture target and HUD profile
/// and parses the Echo details panel.
pub fn scan_screen_echo_once_impl(state: &AppState) -> Result<ParsedDiscordCard, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    scan_screen_echo_with_sources(frame_source.as_mut(), ocr.as_ref(), &profile)
}

/// Tauri command wrapper capturing and parsing the currently visible Echo details panel once.
#[tauri::command]
pub fn scan_screen_echo_once(state: State<'_, AppState>) -> Result<ParsedDiscordCard, IpcError> {
    scan_screen_echo_once_impl(state.inner())
}

fn echo_dedup_signature(echo: &Echo) -> String {
    let main_scaled = (echo.main_stat_value * 10_000.0).round() as i64;
    let substats_sig: Vec<(String, i64)> = echo
        .substats
        .iter()
        .map(|s| (format!("{:?}", s.kind), (s.value * 10_000.0).round() as i64))
        .collect();
    format!(
        "{}|{:?}|{}|{:?}|{}|{:?}",
        echo.name.trim().to_ascii_lowercase(),
        echo.cost,
        echo.sonata_set.trim().to_ascii_lowercase(),
        echo.main_stat_kind,
        main_scaled,
        substats_sig
    )
}

/// Starts a passive 4 Hz watch-and-scan worker monitoring the Echo details panel ROI.
///
/// Whenever `detect_frame_change(prev, curr, roi) > 0.04` followed by 1 stabilization tick,
/// runs OCR and emits `"scanner://echo-detected"` to `"dashboard"` for unseen Echoes.
#[tauri::command]
pub fn start_watch_and_scan_echoes(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let echo_roi = resolved_hud_profile(&capture_settings).echo_details_panel;

    let Some(stop_flag) = state.try_reserve_scanner_stop()? else {
        return Ok(false);
    };

    let mut frame_source =
        match default_frame_source_for_target(Some(capture_settings.capture_target.as_str())) {
            Ok(source) => source,
            Err(err) => {
                state.release_scanner_stop(&stop_flag);
                return Err(IpcError::from(err));
            }
        };
    let ocr = match default_ocr_engine() {
        Ok(engine) => engine,
        Err(err) => {
            state.release_scanner_stop(&stop_flag);
            return Err(IpcError::from(err));
        }
    };

    let worker_stop = Arc::clone(&stop_flag);
    let worker_app = app.clone();

    let join_handle = match thread::Builder::new()
        .name("wuwa-watch-scan-echoes".to_string())
        .spawn(move || {
            let roi = echo_roi;
            let mut prev_frame: Option<Frame> = None;
            let mut pending_stable_scan = false;
            let mut seen_signatures: HashSet<String> = HashSet::new();

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        if let Ok(change) = detect_frame_change(prev, &curr_frame, roi) {
                            if change > WATCH_SCAN_CHANGE_THRESHOLD {
                                pending_stable_scan = true;
                            } else if pending_stable_scan {
                                pending_stable_scan = false;
                                if let Ok((w, h, rgba)) = crop_roi_rgba(&curr_frame, roi) {
                                    if let Ok(mut parsed) = scan_echo_panel_dual_pass(
                                        w,
                                        h,
                                        &rgba,
                                        curr_frame.timestamp_ms,
                                        ocr.as_ref(),
                                    ) {
                                        parsed.echoes.retain(|echo| {
                                            seen_signatures.insert(echo_dedup_signature(echo))
                                        });
                                        if !parsed.echoes.is_empty() {
                                            let _ = worker_app.emit_to(
                                                "dashboard",
                                                "scanner://echo-detected",
                                                &parsed,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        pending_stable_scan = true;
                    }
                    prev_frame = Some(curr_frame);
                }

                thread::sleep(WATCH_SCAN_POLL_INTERVAL);
            }
        }) {
        Ok(handle) => handle,
        Err(err) => {
            state.release_scanner_stop(&stop_flag);
            return Err(IpcError::new(
                "WORKER_SPAWN_FAILED",
                format!("failed to spawn watch-and-scan echo worker thread: {err}"),
            ));
        }
    };

    state.attach_scanner_worker(&stop_flag, join_handle)?;
    Ok(true)
}

/// Stops the passive watch-and-scan Echo background thread if running.
#[tauri::command]
pub fn stop_watch_and_scan_echoes(state: State<'_, AppState>) -> Result<bool, IpcError> {
    state.stop_scanner_worker()
}
