//! Echo inventory CRUD, JSON import/export, Discord card OCR, and screen/passive Echo scanning commands.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wuwa_capture::platform::{default_frame_source_for_target, default_ocr_engine};
use wuwa_capture::ports::{CaptureError, Frame, FrameSource, OcrEngine};
use wuwa_capture::roi::{
    classify_backpack_sonata_icon, compose_temporal_min_frame, compute_right_sidebar_fingerprint,
    crop_roi_rgba, detect_forte_bonus_nodes, detect_frame_change, detect_resonance_chain_sequence,
    echo_backpack_title_roi, preprocess_dark_panel_for_ocr, HudCalibrationProfile, NormalizedRect,
};
use wuwa_data::import::{
    export_inventory_snapshot, import_echoes_from_json, parse_discord_card_ocr,
    refine_parsed_echoes_with_dataset, ImportItemIssue, ParsedDiscordCard,
};
use wuwa_data::static_data::StaticDataset;
use wuwa_domain::echo::{
    normalize_species_key, triage_echo_inventory as evaluate_echo_triage, Echo,
    EchoResonatorProfile, EchoTriageSummary,
};
use wuwa_domain::model::Element;

use super::roster::{
    build_roster_scan_toast, build_weapon_scan_result_from_roster_build, build_weapon_scan_toast,
    merge_scanned_roster_into_build_with_sidebar, persist_roster_weapon_as_owned,
    scan_frame_for_roster_with_mask, scan_frame_for_weapon_with_dedup, RosterScanResult,
    WeaponScanResult, SCANNER_ROSTER_DETECTED_EVENT, SCANNER_WEAPON_DETECTED_EVENT,
};
use super::{
    compute_frame_mean_brightness, decode_base64_image_bytes, encode_rgba_preview_png_data_url,
    DashboardCaptureExclusionGuard, MAX_IMAGE_BYTES,
};
use crate::error::IpcError;
use crate::state::{resolved_hud_profile, AppState, CaptureSettings};

pub(crate) const WATCH_SCAN_CHANGE_THRESHOLD: f64 = 0.015;
pub(crate) const WATCH_SCAN_POLL_INTERVAL: Duration = Duration::from_millis(250);
pub(crate) const ECHO_DIAG_PREVIEW_MAX_DIM: u32 = 480;
pub(crate) const ECHO_BURST_FRAME_COUNT: usize = 3;
pub(crate) const ECHO_BURST_INTERVAL: Duration = Duration::from_millis(55);
pub(crate) const ECHO_BURST_MAX_STABILITY_CHANGE: f64 = 0.08;

/// Tauri event emitted to `"dashboard"` whenever F10 or Watch & Scan parses Echoes.
pub const SCANNER_ECHO_DETECTED_EVENT: &str = "scanner://echo-detected";

/// Tauri event emitted to both `"overlay"` and `"dashboard"` windows after global F10 or Watch & Scan OCR.
pub const SCANNER_ECHO_TOAST_EVENT: &str = "scanner://echo-toast";

/// Tauri event emitted to `"dashboard"` and `"overlay"` when Watch & Scan starts or stops.
pub const SCANNER_STATUS_CHANGED_EVENT: &str = "scanner://status-changed";

/// Payload emitted on [`SCANNER_STATUS_CHANGED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerStatusChangedPayload {
    /// `true` while a passive Watch & Scan worker is running.
    pub active: bool,
    /// Active Watch & Scan mode (`"echoes"`, `"roster"`, `"weapons"`, or `"idle"`).
    pub kind: String,
}

/// Outcome returned by the universal `F10` Smart Scan pipeline on a single captured frame.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SmartScanOutcome {
    /// An Echo details panel was parsed and persisted with deduplication.
    Echoes {
        /// Parsed Echo card with persisted IDs applied.
        card: ParsedDiscordCard,
        /// Number of newly persisted Echoes.
        saved_count: usize,
        /// Number of duplicate Echoes ignored.
        duplicate_count: usize,
        /// Toast notification summarizing the Echo scan.
        toast: EchoScanToastPayload,
    },
    /// No Echo panel was present; fell back to Resonator / Weapon / Resonance Chain `S0–S6`.
    Roster {
        /// Parsed and merged Roster scan result.
        result: RosterScanResult,
        /// Toast notification summarizing the Roster scan.
        toast: EchoScanToastPayload,
    },
    /// A Weapon card (e.g., unequipped Backpack weapon) was parsed and saved into `owned_weapons`.
    Weapon {
        /// Parsed and saved Weapon scan result.
        result: WeaponScanResult,
        /// Toast notification summarizing the Weapon scan.
        toast: EchoScanToastPayload,
    },
    /// Neither an Echo nor a Resonator / Weapon / Resonance Chain was detected on screen.
    NothingDetected {
        /// Error toast explaining nothing was detected.
        toast: EchoScanToastPayload,
    },
}

/// Compact toast notification emitted to the Overlay HUD and Dashboard after F10 or Watch & Scan OCR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EchoScanToastPayload {
    /// Trigger source: `"f10"` or `"watch_scan"`.
    pub source: String,
    /// Outcome status: `"saved"`, `"duplicate"`, `"partial"`, or `"error"`.
    pub status: String,
    /// Primary heading (e.g., `"Havoc Dreadmane"` or `"Scan Écho"`).
    pub title: String,
    /// Secondary detail line (e.g., `"5/5 substats · ajouté à l'inventaire"`).
    pub detail: String,
    /// Parsed Echo name when available.
    pub echo_name: Option<String>,
    /// Number of substats parsed on the primary scanned Echo (`0` on error/empty).
    pub substat_count: usize,
    /// Count of newly persisted Echoes in this scan event.
    pub saved_count: usize,
    /// Count of duplicate Echoes ignored in this scan event.
    pub duplicate_count: usize,
}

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

/// Pure implementation for parsing OCR text and refining Sonata/Echo names against the loaded [`StaticDataset`].
pub fn parse_discord_card_ocr_with_dataset_impl(
    raw_text: &str,
    dataset: &StaticDataset,
) -> Result<ParsedDiscordCard, IpcError> {
    let mut card = parse_discord_card_ocr(raw_text)?;
    refine_parsed_echoes_with_dataset(&mut card, dataset);
    Ok(card)
}

/// Tauri command wrapper for parsing OCR text from a WuWa Discord Bot build card.
#[tauri::command(rename_all = "snake_case")]
pub fn parse_discord_card_ocr_cmd(
    state: State<'_, AppState>,
    raw_text: String,
) -> Result<ParsedDiscordCard, IpcError> {
    parse_discord_card_ocr_with_dataset_impl(&raw_text, state.dataset())
}

/// Pure testable helper decoding an encoded PNG/JPEG/WebP byte buffer into an RGBA8 [`Frame`],
/// running dual-pass [`OcrEngine`] (raw RGBA + dark-panel preprocessed fallback), and parsing a
/// WuWa Discord Bot build card or dark Echo screenshot.
pub fn scan_image_bytes_with_ocr(
    bytes: &[u8],
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::new(
            "IMAGE_TOO_LARGE",
            format!(
                "image buffer exceeds maximum allowed size of {} MiB",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ),
        ));
    }

    let decoded = image::load_from_memory(bytes).map_err(|err| {
        IpcError::new(
            "INVALID_IMAGE",
            format!("unable to decode PNG/JPEG/WebP image buffer: {err}"),
        )
    })?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let raw_bytes = rgba.into_raw();
    let frame = Frame::try_new(0, width, height, raw_bytes.clone())?;

    let pass1_ocr = ocr.read_text(&frame);
    let pass1_parsed = match &pass1_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text)),
        Err(_) => None,
    };

    if let Some(Ok(card1)) = &pass1_parsed {
        let is_complete = !card1.echoes.is_empty()
            && card1.echoes.iter().all(|e| e.substats.len() >= 5)
            && card1.warnings.is_empty();
        if is_complete {
            return Ok(card1.clone());
        }
    }

    let pass2_parsed = preprocess_dark_panel_for_ocr(width, height, &raw_bytes, 16, 0)
        .ok()
        .and_then(|pre| ocr.read_text(&pre).ok())
        .map(|text| parse_discord_card_ocr(&text));

    match (pass1_parsed, pass2_parsed) {
        (Some(Ok(c1)), Some(Ok(c2))) => {
            if score_parsed_echo_card(&c1, None) >= score_parsed_echo_card(&c2, None) {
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
            Ok(_) => Err(IpcError::new(
                "OCR_FAILED",
                "image OCR returned no readable text",
            )),
        },
    }
}

/// Tauri command decoding a base64-encoded PNG/JPEG/WebP build card screenshot (up to 16 MiB),
/// running native OS OCR with dark-panel fallback, and parsing the Resonator, Weapon, and Echoes.
#[tauri::command(rename_all = "snake_case")]
pub fn scan_image_base64_discord_card(
    state: State<'_, AppState>,
    image_base64: String,
) -> Result<ParsedDiscordCard, IpcError> {
    let bytes = decode_base64_image_bytes(&image_base64)?;
    let ocr = default_ocr_engine()?;
    let mut card = scan_image_bytes_with_ocr(&bytes, ocr.as_ref())?;
    refine_parsed_echoes_with_dataset(&mut card, state.dataset());
    Ok(card)
}

fn is_known_echo_species(name: &str, dataset: Option<&StaticDataset>) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.starts_with("Echo #")
    {
        return false;
    }
    match dataset {
        Some(ds) => ds
            .echoes
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case(trimmed)),
        None => true,
    }
}

fn is_known_sonata_set(name: &str, dataset: Option<&StaticDataset>) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return false;
    }
    match dataset {
        Some(ds) => ds
            .sonata_sets
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(trimmed) || s.id.eq_ignore_ascii_case(trimmed)),
        None => true,
    }
}

fn is_valid_substat_value(substat: &wuwa_domain::echo::SubstatRoll) -> bool {
    if !substat.value.is_finite() || substat.value <= 0.0 {
        return false;
    }
    let bounds = substat.kind.roll_bounds();
    substat.value >= bounds.min - 1e-4 && substat.value <= bounds.max + 1e-4
}

fn score_parsed_echo_card(card: &ParsedDiscordCard, dataset: Option<&StaticDataset>) -> isize {
    let mut positive: usize = 0;
    for echo in &card.echoes {
        positive = positive.saturating_add(100);
        if is_known_echo_species(&echo.name, dataset) {
            positive = positive.saturating_add(45);
        }
        if is_known_sonata_set(&echo.sonata_set, dataset) {
            positive = positive.saturating_add(35);
        }
        for substat in &echo.substats {
            positive = positive.saturating_add(10);
            if is_valid_substat_value(substat) {
                positive = positive.saturating_add(3);
            }
        }
    }
    let positive_i = isize::try_from(positive).unwrap_or(isize::MAX);
    let warnings_i = isize::try_from(card.warnings.len().saturating_mul(2)).unwrap_or(isize::MAX);
    positive_i.saturating_sub(warnings_i)
}

fn is_complete_high_confidence_echo_card(
    card: &ParsedDiscordCard,
    dataset: Option<&StaticDataset>,
) -> bool {
    let Some(first) = card.echoes.first() else {
        return false;
    };
    first.substats.len() >= 5
        && is_known_echo_species(&first.name, dataset)
        && is_known_sonata_set(&first.sonata_set, dataset)
        && first.substats.iter().all(is_valid_substat_value)
        && card.warnings.is_empty()
}

/// Fast-path commit check for passive Watch & Scan Echoes: commits immediately without a second
/// consensus cycle whenever 5 valid substats + known species + known Sonata are present (even if
/// an earlier OCR pass recorded a warning that was subsequently recovered by dual-pass merging or
/// Sonata icon classification).
fn is_watch_scan_fast_commit_ready(
    card: &ParsedDiscordCard,
    dataset: Option<&StaticDataset>,
) -> bool {
    let Some(first) = card.echoes.first() else {
        return false;
    };
    first.substats.len() == 5
        && is_known_echo_species(&first.name, dataset)
        && is_known_sonata_set(&first.sonata_set, dataset)
        && first.substats.iter().all(is_valid_substat_value)
}

/// Merges two dual-pass [`ParsedDiscordCard`] readings (e.g., preprocessed vs. raw RGBA, or
/// temporal-minimum composite vs. latest frame): keeps the higher-scoring card as primary and,
/// when both parsed the same single Echo, merges non-conflicting valid substats (up to 5 unique
/// `SubstatKind`s) plus any missing species/Sonata/owner fields from the secondary pass.
fn merge_dual_pass_echo_cards(
    c1: ParsedDiscordCard,
    c2: ParsedDiscordCard,
    dataset: Option<&StaticDataset>,
) -> ParsedDiscordCard {
    let (mut winner, donor) =
        if score_parsed_echo_card(&c1, dataset) >= score_parsed_echo_card(&c2, dataset) {
            (c1, c2)
        } else {
            (c2, c1)
        };

    if winner.echoes.len() != 1 || donor.echoes.len() != 1 {
        return winner;
    }

    let w_echo = &mut winner.echoes[0];
    let d_echo = &donor.echoes[0];

    let same_cost = w_echo.cost == d_echo.cost;
    let same_main_stat = w_echo.main_stat_kind == d_echo.main_stat_kind;
    let w_known = is_known_echo_species(&w_echo.name, dataset);
    let d_known = is_known_echo_species(&d_echo.name, dataset);
    let species_compatible = !w_known
        || !d_known
        || normalize_species_key(&w_echo.name) == normalize_species_key(&d_echo.name);

    if !same_cost || !same_main_stat || !species_compatible {
        return winner;
    }

    if !w_known && d_known {
        w_echo.name = d_echo.name.clone();
    }
    if !is_known_sonata_set(&w_echo.sonata_set, dataset)
        && is_known_sonata_set(&d_echo.sonata_set, dataset)
    {
        w_echo.sonata_set = d_echo.sonata_set.clone();
    }
    if w_echo.locked_by_resonator.is_none() && d_echo.locked_by_resonator.is_some() {
        w_echo.locked_by_resonator = d_echo.locked_by_resonator.clone();
    }

    // Replace any out-of-bounds substat value in winner with a valid value of the same kind from donor.
    for existing in &mut w_echo.substats {
        if !is_valid_substat_value(existing) {
            if let Some(better) = d_echo
                .substats
                .iter()
                .find(|s| s.kind == existing.kind && is_valid_substat_value(s))
            {
                *existing = *better;
            }
        }
    }

    // Merge non-conflicting valid substats from donor up to 5 unique SubstatKinds.
    for candidate in &d_echo.substats {
        if w_echo.substats.len() >= 5 {
            break;
        }
        if !is_valid_substat_value(candidate) {
            continue;
        }
        if !w_echo
            .substats
            .iter()
            .any(|existing| existing.kind == candidate.kind)
        {
            w_echo.substats.push(*candidate);
        }
    }

    winner
}

/// Runs dual-pass Echo panel OCR using a precomputed dark-on-white preprocessed [`Frame`]
/// (Pass 1: preprocessed panel; Pass 2: raw RGBA crop unless Pass 1 already parsed a known
/// species, known Sonata set, and 5 valid substats with zero warnings) and returns the
/// higher-scoring parsed card.
fn scan_echo_panel_dual_pass_with_preprocessed(
    w: u32,
    h: u32,
    rgba: &[u8],
    preprocessed: &Frame,
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
) -> Result<ParsedDiscordCard, IpcError> {
    let pass1_ocr = ocr.read_text(preprocessed);
    let pass1_parsed = match &pass1_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text).map(|mut card| {
            if let Some(ds) = dataset {
                refine_parsed_echoes_with_dataset(&mut card, ds);
            }
            card
        })),
        Err(_) => None,
    };

    if let Some(Ok(card1)) = &pass1_parsed {
        if is_complete_high_confidence_echo_card(card1, dataset) {
            return Ok(card1.clone());
        }
    }

    let raw_crop = Frame::try_new(timestamp_ms, w, h, rgba.to_vec())?;
    let pass2_ocr = ocr.read_text(&raw_crop);
    let pass2_parsed = match &pass2_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text).map(|mut card| {
            if let Some(ds) = dataset {
                refine_parsed_echoes_with_dataset(&mut card, ds);
            }
            card
        })),
        Err(_) => None,
    };

    match (pass1_parsed, pass2_parsed) {
        (Some(Ok(c1)), Some(Ok(c2))) => Ok(merge_dual_pass_echo_cards(c1, c2, dataset)),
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
/// crop when Pass 1 is incomplete or has unknown species/Sonata) and returns the higher-scoring card.
fn scan_echo_panel_dual_pass(
    w: u32,
    h: u32,
    rgba: &[u8],
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
) -> Result<ParsedDiscordCard, IpcError> {
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, rgba, 16, timestamp_ms)?;
    scan_echo_panel_dual_pass_with_preprocessed(
        w,
        h,
        rgba,
        &preprocessed,
        timestamp_ms,
        ocr,
        dataset,
    )
}

/// When a parsed single Echo card has an unknown/garbled species name (e.g., Backpack right-hand
/// Echo portrait art bleeding into the header line), runs a quick OCR pass on
/// [`echo_backpack_title_roi`] and prepends the title line for re-parsing & dataset refinement.
fn maybe_recover_echo_title_from_backpack_roi(
    frame: &Frame,
    card: &mut ParsedDiscordCard,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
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
            if let Some(ds) = dataset {
                refine_parsed_echoes_with_dataset(&mut reparsed, ds);
            }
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
    if let Some(ds) = dataset {
        refine_parsed_echoes_with_dataset(&mut patched, ds);
    }
    if is_known_echo_species(&patched.echoes[0].name, dataset) {
        *card = patched;
    }
}

/// Recovers missing (`"Unknown"` or empty) Sonata set names on parsed Backpack Echoes by
/// inspecting the circular Sonata icon color ring beside `+level` and restricting classification
/// strictly to the Echo species' legal `sonata_set_ids` in `dataset`.
pub(crate) fn recover_unknown_echo_sonatas_from_frame(
    frame: &Frame,
    card: &mut ParsedDiscordCard,
    dataset: &StaticDataset,
) {
    for echo in &mut card.echoes {
        let sonata_trimmed = echo.sonata_set.trim();
        if !sonata_trimmed.is_empty() && !sonata_trimmed.eq_ignore_ascii_case("unknown") {
            continue;
        }
        let name_trimmed = echo.name.trim();
        if name_trimmed.is_empty() {
            continue;
        }
        let target_key = normalize_species_key(name_trimmed);
        let Some(species) = dataset.echoes.iter().find(|e| {
            e.name.eq_ignore_ascii_case(name_trimmed)
                || normalize_species_key(&e.name) == target_key
        }) else {
            continue;
        };
        if species.sonata_set_ids.is_empty() {
            continue;
        }
        let allowed_refs: Vec<&str> = species.sonata_set_ids.iter().map(String::as_str).collect();
        let Some(sonata_id) = classify_backpack_sonata_icon(frame, &allowed_refs) else {
            continue;
        };
        let display_name = dataset
            .sonata_sets
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(&sonata_id))
            .map_or(sonata_id, |s| s.name.clone());
        echo.sonata_set = display_name;
    }
}

/// Pure testable implementation of 1-click visual & OCR Echo panel capture diagnostics with optional
/// dataset refinement and Backpack Sonata icon recovery.
pub fn test_echo_capture_diagnostics_with_dataset(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
    dataset: Option<&StaticDataset>,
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
            dataset,
        ) {
            Ok(mut card) => {
                maybe_recover_echo_title_from_backpack_roi(&frame, &mut card, engine, dataset);
                if let Some(ds) = dataset {
                    refine_parsed_echoes_with_dataset(&mut card, ds);
                    recover_unknown_echo_sonatas_from_frame(&frame, &mut card, ds);
                }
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

/// Pure testable implementation of 1-click visual & OCR Echo panel capture diagnostics.
pub fn test_echo_capture_diagnostics_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    test_echo_capture_diagnostics_with_dataset(frame_source, ocr, settings, None)
}

/// Captures a single frame using the persisted capture settings and returns brightness,
/// Echo ROI crop/preprocessed PNG previews, raw OCR text, and parsed Echo card.
pub fn test_echo_capture_diagnostics_impl(
    state: &AppState,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_echo_capture_diagnostics_with_dataset(
        frame_source.as_mut(),
        ocr.as_deref(),
        &settings,
        Some(state.dataset()),
    )
}

/// Tauri command wrapper running 1-click visual & OCR Echo capture diagnostics.
#[tauri::command]
pub fn test_echo_capture_diagnostics(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    test_echo_capture_diagnostics_impl(state.inner())
}

/// Captures up to `count` sequential frames spaced by `interval`, tolerating `Ok(None)` cleanly
/// once a finite source ends (so single-frame mock sources in unit tests work without error).
pub fn capture_burst_frames(
    frame_source: &mut dyn FrameSource,
    count: usize,
    interval: Duration,
) -> Result<Vec<Frame>, IpcError> {
    let target = count.max(1);
    let mut frames = Vec::with_capacity(target);
    for idx in 0..target {
        if idx > 0 && !interval.is_zero() {
            thread::sleep(interval);
        }
        match frame_source.next_frame()? {
            Some(frame) => frames.push(frame),
            None => break,
        }
    }
    if frames.is_empty() {
        return Err(IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        )));
    }
    Ok(frames)
}

fn scan_echo_panel_single_frame(
    frame: &Frame,
    echo_roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
) -> Result<ParsedDiscordCard, IpcError> {
    let (w, h, rgba) = crop_roi_rgba(frame, echo_roi)?;
    let mut card = scan_echo_panel_dual_pass(w, h, &rgba, frame.timestamp_ms, ocr, dataset)?;
    maybe_recover_echo_title_from_backpack_roi(frame, &mut card, ocr, dataset);
    if let Some(ds) = dataset {
        recover_unknown_echo_sonatas_from_frame(frame, &mut card, ds);
    }
    Ok(card)
}

/// Runs Echo panel OCR across a captured burst: when `frames.len() >= 2` and consecutive frames
/// are stable inside `echo_roi` (`detect_frame_change < 0.08`), crops the Echo ROI first, builds a
/// per-pixel temporal-minimum composite (erasing transient bright 3D particles behind translucent
/// Echo cards without creating a ghosted Franken-frame while scrolling), and compares its parsed
/// card score against the latest single frame.
fn scan_echo_panel_from_frames(
    frames: &[Frame],
    echo_roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
) -> Result<ParsedDiscordCard, IpcError> {
    let latest = frames.last().ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    if frames.len() < 2 {
        return scan_echo_panel_single_frame(latest, echo_roi, ocr, dataset);
    }

    let is_burst_stable = frames.windows(2).all(|pair| {
        detect_frame_change(&pair[0], &pair[1], echo_roi)
            .is_ok_and(|delta| delta < ECHO_BURST_MAX_STABILITY_CHANGE)
    });

    if !is_burst_stable {
        return scan_echo_panel_single_frame(latest, echo_roi, ocr, dataset);
    }

    // Crop Echo ROI on each frame before computing temporal-minimum to avoid full-frame allocation.
    let cropped_frames: Result<Vec<Frame>, IpcError> = frames
        .iter()
        .map(|f| {
            let (w, h, rgba) = crop_roi_rgba(f, echo_roi)?;
            Frame::try_new(f.timestamp_ms, w, h, rgba).map_err(IpcError::from)
        })
        .collect();

    let temporal_result = cropped_frames.and_then(|crops| {
        let refs: Vec<&Frame> = crops.iter().collect();
        let composite = compose_temporal_min_frame(&refs).map_err(IpcError::from)?;
        let mut card = scan_echo_panel_dual_pass(
            composite.width(),
            composite.height(),
            composite.rgba(),
            composite.timestamp_ms,
            ocr,
            dataset,
        )?;
        maybe_recover_echo_title_from_backpack_roi(latest, &mut card, ocr, dataset);
        if let Some(ds) = dataset {
            recover_unknown_echo_sonatas_from_frame(latest, &mut card, ds);
        }
        Ok(card)
    });

    let latest_result = scan_echo_panel_single_frame(latest, echo_roi, ocr, dataset);

    match (temporal_result, latest_result) {
        (Ok(card_min), Ok(card_latest)) => {
            Ok(merge_dual_pass_echo_cards(card_min, card_latest, dataset))
        }
        (Ok(card_min), Err(_)) => Ok(card_min),
        (Err(_), Ok(card_latest)) => Ok(card_latest),
        (Err(err), Err(_)) => Err(err),
    }
}

/// Pure testable helper capturing a burst of up to `burst_count` frames, building an anti-particle
/// temporal-minimum composite when `burst_count >= 2` and ROI-stable, and returning the
/// highest-scoring parsed Echo card.
pub fn scan_screen_echo_burst_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
    burst_count: usize,
    interval: Duration,
) -> Result<ParsedDiscordCard, IpcError> {
    let frames = capture_burst_frames(frame_source, burst_count, interval)?;
    scan_echo_panel_from_frames(&frames, profile.echo_details_panel, ocr, None)
}

/// Pure testable helper capturing one frame, cropping the Echo details panel ROI, running dual-pass
/// OCR with optional dataset refinement and Backpack Sonata icon recovery.
pub fn scan_screen_echo_with_sources_and_dataset(
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
    dataset: Option<&StaticDataset>,
) -> Result<ParsedDiscordCard, IpcError> {
    let frames = capture_burst_frames(frame_source, 1, Duration::ZERO)?;
    let mut card = scan_echo_panel_from_frames(&frames, profile.echo_details_panel, ocr, dataset)?;
    if let Some(ds) = dataset {
        refine_parsed_echoes_with_dataset(&mut card, ds);
        if let Some(latest) = frames.last() {
            recover_unknown_echo_sonatas_from_frame(latest, &mut card, ds);
        }
    }
    Ok(card)
}

/// Pure testable helper capturing one frame, cropping the Echo details panel ROI, running dual-pass
/// OCR (dark-on-white preprocessed + raw RGBA fallback), and parsing the Echo card.
pub fn scan_screen_echo_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
) -> Result<ParsedDiscordCard, IpcError> {
    scan_screen_echo_with_sources_and_dataset(frame_source, ocr, profile, None)
}

/// Captures a 3-frame anti-particle burst using the persisted capture target and HUD profile
/// and parses the Echo details panel with dataset refinement and Backpack title ROI fallback.
pub fn scan_screen_echo_once_impl(state: &AppState) -> Result<ParsedDiscordCard, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    let frames = capture_burst_frames(
        frame_source.as_mut(),
        ECHO_BURST_FRAME_COUNT,
        ECHO_BURST_INTERVAL,
    )?;
    let mut card = scan_echo_panel_from_frames(
        &frames,
        profile.echo_details_panel,
        ocr.as_ref(),
        Some(state.dataset()),
    )?;
    refine_parsed_echoes_with_dataset(&mut card, state.dataset());
    if let Some(latest) = frames.last() {
        recover_unknown_echo_sonatas_from_frame(latest, &mut card, state.dataset());
    }
    Ok(card)
}

/// Tauri command wrapper capturing and parsing the currently visible Echo details panel once.
#[tauri::command]
pub fn scan_screen_echo_once(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<ParsedDiscordCard, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    scan_screen_echo_once_impl(state.inner())
}

fn fnv1a_hex_32(input: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for &byte in input.as_bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

fn echo_dedup_signature(echo: &Echo) -> String {
    let main_scaled = (echo.main_stat_value * 10_000.0).round() as i64;
    let mut substats_sig: Vec<(String, i64)> = echo
        .substats
        .iter()
        .map(|s| (format!("{:?}", s.kind), (s.value * 10_000.0).round() as i64))
        .collect();
    substats_sig.sort();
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

fn echo_base_identity_key(echo: &Echo) -> String {
    let main_scaled = (echo.main_stat_value * 10_000.0).round() as i64;
    format!(
        "{}|{:?}|{}|{:?}|{}",
        echo.name.trim().to_ascii_lowercase(),
        echo.cost,
        echo.sonata_set.trim().to_ascii_lowercase(),
        echo.main_stat_kind,
        main_scaled
    )
}

fn substats_is_strict_superset(smaller: &Echo, larger: &Echo) -> bool {
    if larger.substats.len() <= smaller.substats.len() {
        return false;
    }
    smaller.substats.iter().all(|s| {
        let s_scaled = (s.value * 10_000.0).round() as i64;
        larger.substats.iter().any(|l| {
            l.kind == s.kind && ((l.value * 10_000.0).round() as i64 - s_scaled).abs() <= 1
        })
    })
}

/// Persists unseen scanned Echoes into SQLite in a single transaction via `upsert_echoes_batch`,
/// deduplicating against existing Echoes by normalized stat signature, upgrading partial Echoes
/// in-place when a richer superset scan arrives, and updating `locked_by_resonator` when changed.
///
/// Returns `(newly_saved_or_upgraded_echoes, duplicate_count)`.
pub fn persist_scanned_echoes_dedup(
    state: &AppState,
    echoes: &[Echo],
) -> Result<(Vec<Echo>, usize), IpcError> {
    let mut repo = state.lock_repo()?;
    let mut existing = repo.list_echoes()?;
    let mut index_by_sig: HashMap<String, usize> = existing
        .iter()
        .enumerate()
        .map(|(idx, e)| (echo_dedup_signature(e), idx))
        .collect();
    let mut used_ids: HashSet<String> = existing.iter().map(|e| e.id.clone()).collect();

    let mut to_upsert = Vec::new();
    let mut duplicate_count = 0usize;

    for echo in echoes {
        let sig = echo_dedup_signature(echo);
        if let Some(&existing_idx) = index_by_sig.get(&sig) {
            let prev = &mut existing[existing_idx];
            let mut changed = false;
            if echo.locked_by_resonator.is_some()
                && prev.locked_by_resonator != echo.locked_by_resonator
            {
                prev.locked_by_resonator = echo.locked_by_resonator.clone();
                changed = true;
            }
            if prev.quantity != echo.quantity {
                prev.quantity = echo.quantity;
                changed = true;
            }
            if changed {
                to_upsert.push(prev.clone());
            } else {
                duplicate_count += 1;
            }
            continue;
        }

        // Check if an existing partial Echo with the same species/cost/sonata/main stat can be
        // upgraded in-place by this richer superset scan.
        let base_key = echo_base_identity_key(echo);
        if let Some((upgrade_idx, _)) = existing.iter().enumerate().find(|(_, prev)| {
            echo_base_identity_key(prev) == base_key && substats_is_strict_superset(prev, echo)
        }) {
            let old_sig = echo_dedup_signature(&existing[upgrade_idx]);
            index_by_sig.remove(&old_sig);
            let prev = &mut existing[upgrade_idx];
            prev.substats = echo.substats.clone();
            prev.quantity = echo.quantity;
            if echo.locked_by_resonator.is_some() {
                prev.locked_by_resonator = echo.locked_by_resonator.clone();
            }
            index_by_sig.insert(sig, upgrade_idx);
            to_upsert.push(prev.clone());
            continue;
        }

        let mut candidate = echo.clone();
        let needs_generated_id = candidate.id.trim().is_empty()
            || candidate.id.starts_with("discord-echo-")
            || used_ids.contains(&candidate.id);
        if needs_generated_id {
            let base_id = format!("scan-{}", fnv1a_hex_32(&sig));
            let mut final_id = base_id.clone();
            let mut suffix = 2usize;
            while used_ids.contains(&final_id) {
                final_id = format!("{base_id}-{suffix}");
                suffix += 1;
            }
            candidate.id = final_id;
        }

        used_ids.insert(candidate.id.clone());
        let new_idx = existing.len();
        existing.push(candidate.clone());
        index_by_sig.insert(sig, new_idx);
        to_upsert.push(candidate);
    }

    if !to_upsert.is_empty() {
        repo.upsert_echoes_batch(&to_upsert)?;
    }

    Ok((to_upsert, duplicate_count))
}

/// Builds a compact [`EchoScanToastPayload`] summarizing a global `F10` or Watch & Scan result.
#[must_use]
pub fn build_scan_toast_payload(
    source: &str,
    scan_result: Result<(&ParsedDiscordCard, &[Echo], usize), &IpcError>,
) -> EchoScanToastPayload {
    match scan_result {
        Err(err) => EchoScanToastPayload {
            source: source.to_string(),
            status: "error".to_string(),
            title: "Scan Écho — Erreur".to_string(),
            detail: format!("{}: {}", err.code, err.message),
            echo_name: None,
            substat_count: 0,
            saved_count: 0,
            duplicate_count: 0,
        },
        Ok((card, saved, duplicate_count)) => {
            if card.echoes.is_empty() {
                let detail = card
                    .warnings
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Aucun Écho détecté dans la zone capturée".to_string());
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "error".to_string(),
                    title: "Scan Écho".to_string(),
                    detail,
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 0,
                    duplicate_count: 0,
                };
            }

            if saved.is_empty() && duplicate_count > 0 {
                let first = &card.echoes[0];
                let detail = if duplicate_count == 1 {
                    "↺ Déjà en inventaire (doublon ignoré)".to_string()
                } else {
                    format!("↺ {duplicate_count} échos déjà en inventaire (doublons ignorés)")
                };
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "duplicate".to_string(),
                    title: first.name.clone(),
                    detail,
                    echo_name: Some(first.name.clone()),
                    substat_count: first.substats.len(),
                    saved_count: 0,
                    duplicate_count,
                };
            }

            let primary = saved.first().unwrap_or(&card.echoes[0]);
            let substat_count = primary.substats.len();
            let has_partial = saved.iter().any(|echo| echo.substats.len() < 5);
            let status = if has_partial { "partial" } else { "saved" };
            let detail = if saved.len() == 1 {
                if has_partial {
                    format!("{substat_count}/5 substats (partiel) · ajouté à l'inventaire")
                } else {
                    format!("{substat_count}/5 substats · ajouté à l'inventaire")
                }
            } else {
                format!(
                    "{} échos ajoutés ({substat_count}/5 substats sur {})",
                    saved.len(),
                    primary.name
                )
            };

            EchoScanToastPayload {
                source: source.to_string(),
                status: status.to_string(),
                title: primary.name.clone(),
                detail,
                echo_name: Some(primary.name.clone()),
                substat_count,
                saved_count: saved.len(),
                duplicate_count,
            }
        }
    }
}

/// Emits an [`EchoScanToastPayload`] to both the `"overlay"` HUD and `"dashboard"` windows.
pub fn emit_echo_scan_toast(app: &AppHandle, toast: &EchoScanToastPayload) {
    let _ = app.emit_to("overlay", SCANNER_ECHO_TOAST_EVENT, toast);
    let _ = app.emit_to("dashboard", SCANNER_ECHO_TOAST_EVENT, toast);
}

/// Emits [`ScannerStatusChangedPayload`] to both `"overlay"` and `"dashboard"` windows.
pub(super) fn emit_scanner_status_changed(app: &AppHandle, active: bool, kind: &str) {
    let payload = ScannerStatusChangedPayload {
        active,
        kind: kind.to_string(),
    };
    let _ = app.emit_to("overlay", SCANNER_STATUS_CHANGED_EVENT, &payload);
    let _ = app.emit_to("dashboard", SCANNER_STATUS_CHANGED_EVENT, &payload);
}

/// Pure testable universal `F10` Smart Scan pipeline over a burst of up to `burst_count` frames:
/// 1. Captures up to `burst_count` sequential frames spaced by `interval`.
/// 2. Runs Echo OCR on the temporal-minimum composite vs. the latest single frame (picking the
///    higher-scoring [`ParsedDiscordCard`]), refines against the dataset, and persists unseen
///    Echoes with deduplication if at least one Echo was parsed.
/// 3. Otherwise falls back to [`scan_frame_for_roster`] (Resonator Overview, Weapon tab,
///    Backpack Weapons, or Resonance Chain `S0–S6` visual detection) on the latest frame
///    and merges into SQLite.
/// 4. Returns [`SmartScanOutcome::NothingDetected`] with a clear French error toast when neither
///    an Echo nor a Roster entity was detected.
pub fn smart_scan_burst_with_sources(
    state: &AppState,
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
    burst_count: usize,
    interval: Duration,
) -> Result<SmartScanOutcome, IpcError> {
    let frames = capture_burst_frames(frame_source, burst_count, interval)?;
    let latest_frame = frames.last().ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    // Fast upfront black-frame rejection: avoid burning ~18 OCR calls on DX12 exclusive-fullscreen
    // black frames and return a clear actionable toast immediately.
    if compute_frame_mean_brightness(latest_frame) < 3.0 {
        let toast = EchoScanToastPayload {
            source: "f10".to_string(),
            status: "error".to_string(),
            title: "Scan F10 — Écran noir".to_string(),
            detail: "Capture noire détectée — passez le jeu en Fenêtré sans bordure (Borderless)"
                .to_string(),
            echo_name: None,
            substat_count: 0,
            saved_count: 0,
            duplicate_count: 0,
        };
        return Ok(SmartScanOutcome::NothingDetected { toast });
    }

    let rover_nickname = state
        .load_capture_settings()
        .ok()
        .and_then(|s| s.rover_nickname);
    let sidebar_fp = compute_right_sidebar_fingerprint(latest_frame);

    // Fast (<1ms) sidebar CV detectors run BEFORE blind Echo/Roster OCR so Forte and Resonance
    // Chain screens can never be hijacked by overlapping background text.
    if detect_resonance_chain_sequence(latest_frame).is_some()
        || detect_forte_bonus_nodes(latest_frame).is_some()
    {
        if let Ok((mut scanned, forte_mask)) = scan_frame_for_roster_with_mask(
            latest_frame,
            profile,
            ocr,
            state.dataset(),
            rover_nickname.as_deref(),
        ) {
            let (saved_build, _) = merge_scanned_roster_into_build_with_sidebar(
                state,
                &mut scanned,
                None,
                forte_mask,
                sidebar_fp,
            )?;
            let updated = saved_build.is_some();
            let result = RosterScanResult {
                scanned,
                saved_build,
                updated,
            };
            let toast = build_roster_scan_toast("f10", state.dataset(), Ok(&result), false);
            return Ok(SmartScanOutcome::Roster { result, toast });
        }
    }

    // Step 1: Try Echo details panel on the right half (ROI-gated temporal-min vs latest frame,
    // with Backpack title ROI fallback when the Echo species name is garbled).
    if let Ok(mut card) = scan_echo_panel_from_frames(
        &frames,
        profile.echo_details_panel,
        ocr,
        Some(state.dataset()),
    ) {
        refine_parsed_echoes_with_dataset(&mut card, state.dataset());
        recover_unknown_echo_sonatas_from_frame(latest_frame, &mut card, state.dataset());
        if !card.echoes.is_empty() {
            let (saved, duplicate_count) = persist_scanned_echoes_dedup(state, &card.echoes)?;
            let saved_ids_by_sig: HashMap<String, String> = saved
                .iter()
                .map(|echo| (echo_dedup_signature(echo), echo.id.clone()))
                .collect();
            for echo in &mut card.echoes {
                if let Some(persisted_id) = saved_ids_by_sig.get(&echo_dedup_signature(echo)) {
                    echo.id = persisted_id.clone();
                }
            }
            let toast = build_scan_toast_payload("f10", Ok((&card, &saved, duplicate_count)));
            let saved_count = saved.len();
            return Ok(SmartScanOutcome::Echoes {
                card,
                saved_count,
                duplicate_count,
                toast,
            });
        }
    }

    // Step 2: Fall back to Resonator Overview / Weapon / Resonance Chain S0–S6 on the latest frame.
    if let Ok((mut scanned, forte_mask)) = scan_frame_for_roster_with_mask(
        latest_frame,
        profile,
        ocr,
        state.dataset(),
        rover_nickname.as_deref(),
    ) {
        if scanned.resonator_id.is_some()
            || scanned.weapon_id.is_some()
            || scanned.sequence.is_some()
            || scanned.forte_levels.is_some()
            || scanned.forte_bonus_nodes_unlocked.is_some()
        {
            let (saved_build, invalidated_by_switch) =
                merge_scanned_roster_into_build_with_sidebar(
                    state,
                    &mut scanned,
                    None,
                    forte_mask,
                    sidebar_fp,
                )?;

            // Always save/dedup detected weapons into `owned_weapons`, even when `saved_build` is
            // `None` (e.g. an unequipped weapon in Backpack → Weapons or Weapon tab before Overview),
            // EXCEPT when a character switch was just detected on a non-Overview tab (emit the
            // switch warning toast instead).
            if !invalidated_by_switch && saved_build.is_none() && scanned.weapon_id.is_some() {
                if let Some((weapon_result, is_duplicate)) =
                    persist_roster_weapon_as_owned(state, &scanned)?
                {
                    let toast = build_weapon_scan_toast(
                        "f10",
                        state.dataset(),
                        Ok((&weapon_result, is_duplicate)),
                    );
                    return Ok(SmartScanOutcome::Weapon {
                        result: weapon_result,
                        toast,
                    });
                }
            }

            let updated = saved_build.is_some();
            let result = RosterScanResult {
                scanned,
                saved_build,
                updated,
            };
            let toast = build_roster_scan_toast("f10", state.dataset(), Ok(&result), false);
            return Ok(SmartScanOutcome::Roster { result, toast });
        }
    }

    // Step 2b: Dedicated Weapon Bag parser fallback (handles wrapped titles / noisy weapon OCR
    // that `parse_roster_screen_ocr` may miss) and saves/dedups directly into `owned_weapons`.
    if let Ok((weapon_result, is_duplicate)) =
        scan_frame_for_weapon_with_dedup(state, latest_frame, profile, ocr, true)
    {
        if weapon_result.weapon_id.is_some() {
            let toast =
                build_weapon_scan_toast("f10", state.dataset(), Ok((&weapon_result, is_duplicate)));
            return Ok(SmartScanOutcome::Weapon {
                result: weapon_result,
                toast,
            });
        }
    }

    // Step 3: Neither Echo nor Roster entity detected.
    let toast = EchoScanToastPayload {
        source: "f10".to_string(),
        status: "error".to_string(),
        title: "Scan F10".to_string(),
        detail: "Aucun Écho, Perso, Arme ou Chaîne S0–S6 détecté sur l'écran".to_string(),
        echo_name: None,
        substat_count: 0,
        saved_count: 0,
        duplicate_count: 0,
    };
    Ok(SmartScanOutcome::NothingDetected { toast })
}

/// Pure testable universal `F10` Smart Scan pipeline on a single captured frame.
pub fn smart_scan_frame_with_sources(
    state: &AppState,
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
) -> Result<SmartScanOutcome, IpcError> {
    smart_scan_burst_with_sources(state, frame_source, ocr, profile, 1, Duration::ZERO)
}

/// Captures a 3-frame anti-particle burst using persisted capture settings and executes the
/// universal `F10` Smart Scan pipeline (Echo → Roster / Weapon / Resonance Chain `S0–S6`).
pub fn smart_scan_screen_once_impl(state: &AppState) -> Result<SmartScanOutcome, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    smart_scan_burst_with_sources(
        state,
        frame_source.as_mut(),
        ocr.as_ref(),
        &profile,
        ECHO_BURST_FRAME_COUNT,
        ECHO_BURST_INTERVAL,
    )
}

/// Runs the universal global `F10` Smart Scan pipeline: captures a single frame under capture
/// exclusion, runs Echo → Roster / Weapon / Resonance Chain `S0–S6` fallback, persists unseen
/// Echoes or merges Roster builds into SQLite, emits `"scanner://echo-detected"` or
/// `"scanner://roster-detected"` to `"dashboard"`, and always emits `"scanner://echo-toast"` to
/// both `"overlay"` and `"dashboard"`.
pub fn handle_hotkey_echo_scan(handle: &AppHandle) {
    let Some(app_state) = handle.try_state::<AppState>() else {
        let err = IpcError::new("STATE_UNAVAILABLE", "application state is not registered");
        let payload = ParsedDiscordCard {
            resonator_name: None,
            resonator_level: None,
            weapon_name: None,
            weapon_rank: None,
            echoes: Vec::new(),
            warnings: vec![format!("{}: {}", err.code, err.message)],
            raw_ocr_text: None,
        };
        let toast = build_scan_toast_payload("f10", Err(&err));
        let _ = handle.emit_to("dashboard", SCANNER_ECHO_DETECTED_EVENT, &payload);
        emit_echo_scan_toast(handle, &toast);
        return;
    };

    let _capture_guard = DashboardCaptureExclusionGuard::acquire(handle, app_state.inner());

    match smart_scan_screen_once_impl(app_state.inner()) {
        Ok(SmartScanOutcome::Echoes { card, toast, .. }) => {
            if !card.echoes.is_empty() {
                let _ = handle.emit_to("dashboard", SCANNER_ECHO_DETECTED_EVENT, &card);
            }
            emit_echo_scan_toast(handle, &toast);
        }
        Ok(SmartScanOutcome::Roster { result, toast }) => {
            if result.updated {
                let _ = handle.emit_to("dashboard", SCANNER_ROSTER_DETECTED_EVENT, &result);
                if let Some(weapon_event) =
                    build_weapon_scan_result_from_roster_build(app_state.inner(), &result)
                {
                    let _ =
                        handle.emit_to("dashboard", SCANNER_WEAPON_DETECTED_EVENT, &weapon_event);
                }
            }
            emit_echo_scan_toast(handle, &toast);
        }
        Ok(SmartScanOutcome::Weapon { result, toast }) => {
            if result.saved_weapon.is_some() {
                let _ = handle.emit_to("dashboard", SCANNER_WEAPON_DETECTED_EVENT, &result);
            }
            emit_echo_scan_toast(handle, &toast);
        }
        Ok(SmartScanOutcome::NothingDetected { toast }) => {
            emit_echo_scan_toast(handle, &toast);
        }
        Err(err) => {
            let payload = ParsedDiscordCard {
                resonator_name: None,
                resonator_level: None,
                weapon_name: None,
                weapon_rank: None,
                echoes: Vec::new(),
                warnings: vec![format!("{}: {}", err.code, err.message)],
                raw_ocr_text: None,
            };
            let toast = build_scan_toast_payload("f10", Err(&err));
            let _ = handle.emit_to("dashboard", SCANNER_ECHO_DETECTED_EVENT, &payload);
            emit_echo_scan_toast(handle, &toast);
        }
    }
}

/// Starts a passive 4 Hz watch-and-scan worker monitoring the Echo details panel ROI.
///
/// Pre-seeds deduplication signatures from SQLite at startup. Whenever
/// `detect_frame_change(prev, curr, roi) > 0.04` followed by 1 stabilization tick, runs OCR,
/// immediately persists unseen Echoes to SQLite, emits `"scanner://echo-detected"` to `"dashboard"`,
/// and emits `"scanner://echo-toast"` to both `"overlay"` and `"dashboard"`.
#[tauri::command]
pub fn start_watch_and_scan_echoes(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let echo_roi = resolved_hud_profile(&capture_settings).echo_details_panel;

    let Some(stop_flag) = state.try_reserve_scanner_stop_for("echoes")? else {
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
    let capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());

    let join_handle = match thread::Builder::new()
        .name("wuwa-watch-scan-echoes".to_string())
        .spawn(move || {
            let _capture_guard = capture_guard;
            let roi = echo_roi;
            let mut prev_frame: Option<Frame> = None;
            let mut pending_stable_scan = false;
            let mut pending_candidate_sig: Option<String> = None;
            let mut seen_signatures: HashSet<String> = HashSet::new();
            let mut last_screen_signature: Option<String> = None;

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        if let Ok(change) = detect_frame_change(prev, &curr_frame, roi) {
                            if change > WATCH_SCAN_CHANGE_THRESHOLD {
                                pending_stable_scan = true;
                                pending_candidate_sig = None;
                            } else if pending_stable_scan {
                                if compute_frame_mean_brightness(&curr_frame) < 3.0 {
                                    pending_stable_scan = false;
                                    pending_candidate_sig = None;
                                    prev_frame = Some(curr_frame);
                                    thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                    continue;
                                }

                                let app_state = worker_app.try_state::<AppState>();
                                let dataset_opt = app_state.as_deref().map(AppState::dataset);

                                // Use 2-frame temporal-min over the cropped Echo ROI while frames
                                // are stable (`change <= 0.015 < 0.08`) to erase 3D particles.
                                let burst = [prev.clone(), curr_frame.clone()];
                                if let Ok(mut parsed) = scan_echo_panel_from_frames(
                                    &burst,
                                    roi,
                                    ocr.as_ref(),
                                    dataset_opt,
                                ) {
                                    if let Some(ds) = dataset_opt {
                                        refine_parsed_echoes_with_dataset(&mut parsed, ds);
                                        recover_unknown_echo_sonatas_from_frame(
                                            &curr_frame,
                                            &mut parsed,
                                            ds,
                                        );
                                    }
                                    if parsed.echoes.is_empty() {
                                        pending_stable_scan = false;
                                        pending_candidate_sig = None;
                                        prev_frame = Some(curr_frame);
                                        thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                        continue;
                                    }

                                    let primary_sig = echo_dedup_signature(&parsed.echoes[0]);
                                    let watch_sig = format!(
                                        "{primary_sig}|{:?}|{}",
                                        parsed.echoes[0].locked_by_resonator,
                                        parsed.echoes[0].quantity
                                    );
                                    let is_complete_known =
                                        is_watch_scan_fast_commit_ready(&parsed, dataset_opt);

                                    // Require 2 coherent readings (or 1 complete valid 5-substat
                                    // known-species/known-sonata reading) before auto-persisting.
                                    if !is_complete_known
                                        && pending_candidate_sig.as_deref()
                                            != Some(watch_sig.as_str())
                                    {
                                        pending_candidate_sig = Some(watch_sig);
                                        prev_frame = Some(curr_frame);
                                        thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                        continue;
                                    }

                                    pending_stable_scan = false;
                                    pending_candidate_sig = None;

                                    if let Some(app_state) = app_state {
                                        // Re-sync `seen_signatures` against SQLite so Echoes
                                        // deleted in the UI can be re-scanned immediately.
                                        if let Ok(repo) = app_state.lock_repo() {
                                            if let Ok(db_echoes) = repo.list_echoes() {
                                                seen_signatures = db_echoes
                                                    .iter()
                                                    .map(|e| {
                                                        format!(
                                                            "{}|{:?}|{}",
                                                            echo_dedup_signature(e),
                                                            e.locked_by_resonator,
                                                            e.quantity
                                                        )
                                                    })
                                                    .collect();
                                            }
                                        }

                                        let has_unseen = parsed.echoes.iter().any(|echo| {
                                            let key = format!(
                                                "{}|{:?}|{}",
                                                echo_dedup_signature(echo),
                                                echo.locked_by_resonator,
                                                echo.quantity
                                            );
                                            !seen_signatures.contains(&key)
                                        });

                                        if !has_unseen {
                                            if last_screen_signature.as_deref()
                                                != Some(watch_sig.as_str())
                                            {
                                                last_screen_signature = Some(watch_sig);
                                                let toast = build_scan_toast_payload(
                                                    "watch_scan",
                                                    Ok((&parsed, &[], parsed.echoes.len())),
                                                );
                                                emit_echo_scan_toast(&worker_app, &toast);
                                            }
                                        } else {
                                            let prev_screen_same = last_screen_signature.as_deref()
                                                == Some(watch_sig.as_str());
                                            last_screen_signature = Some(watch_sig);

                                            match persist_scanned_echoes_dedup(
                                                app_state.inner(),
                                                &parsed.echoes,
                                            ) {
                                                Ok((saved, duplicate_count)) => {
                                                    // Insert into `seen_signatures` ONLY AFTER
                                                    // DB persistence succeeds.
                                                    for echo in &saved {
                                                        seen_signatures.insert(format!(
                                                            "{}|{:?}|{}",
                                                            echo_dedup_signature(echo),
                                                            echo.locked_by_resonator,
                                                            echo.quantity
                                                        ));
                                                    }
                                                    if !saved.is_empty() {
                                                        let toast = build_scan_toast_payload(
                                                            "watch_scan",
                                                            Ok((&parsed, &saved, duplicate_count)),
                                                        );
                                                        parsed.echoes = saved;
                                                        let _ = worker_app.emit_to(
                                                            "dashboard",
                                                            SCANNER_ECHO_DETECTED_EVENT,
                                                            &parsed,
                                                        );
                                                        emit_echo_scan_toast(&worker_app, &toast);
                                                    } else if duplicate_count > 0
                                                        && !prev_screen_same
                                                    {
                                                        let toast = build_scan_toast_payload(
                                                            "watch_scan",
                                                            Ok((&parsed, &[], duplicate_count)),
                                                        );
                                                        emit_echo_scan_toast(&worker_app, &toast);
                                                    }
                                                }
                                                Err(err) => {
                                                    let toast = build_scan_toast_payload(
                                                        "watch_scan",
                                                        Err(&err),
                                                    );
                                                    emit_echo_scan_toast(&worker_app, &toast);
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    pending_stable_scan = false;
                                    pending_candidate_sig = None;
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

            if let Some(app_state) = worker_app.try_state::<AppState>() {
                let _ = app_state.set_active_watch_scanner(None);
            }
            emit_scanner_status_changed(&worker_app, false, "idle");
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
    if !stop_flag.load(Ordering::SeqCst) {
        emit_scanner_status_changed(&app, true, "echoes");
    }
    Ok(true)
}

/// Stops the passive watch-and-scan Echo background thread if running.
#[tauri::command]
pub fn stop_watch_and_scan_echoes(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let stopped = state.stop_scanner_worker()?;
    if stopped {
        emit_scanner_status_changed(&app, false, "idle");
    }
    Ok(stopped)
}
