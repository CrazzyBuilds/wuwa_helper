//! Echo inventory CRUD, JSON import/export, Discord card OCR, and screen/passive Echo scanning commands.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wuwa_capture::platform::{default_frame_source_for_target, default_ocr_engine};
use wuwa_capture::ports::{CaptureError, Frame, FrameSource, OcrEngine};
use wuwa_capture::roi::{
    classify_backpack_sonata_icon, compose_temporal_min_frame, compute_right_sidebar_fingerprint,
    count_preprocessed_ink_pixels, crop_roi_rgba, detect_forte_bonus_nodes, detect_frame_change,
    detect_resonance_chain_sequence, echo_backpack_title_roi,
    extract_selected_sidebar_portrait_signature, match_sidebar_portrait_signature,
    parse_equipped_by_resonator_from_ocr, preprocess_dark_panel_for_ocr,
    preprocess_gold_text_on_light_bg_for_ocr, sidebar_fingerprint_changed, HudCalibrationProfile,
    NormalizedRect, SidebarPortraitSignature, BACKPACK_EQUIPPED_BY_STRIP_ROI,
};
use wuwa_data::import::{
    echoes_match_for_consensus, export_inventory_snapshot, import_echoes_from_json,
    merge_echo_frame_consensus, parse_discord_card_ocr, refine_parsed_echoes_with_dataset,
    resonator_weapon_type_compatible, ImportItemIssue, ParsedDiscordCard,
};
use wuwa_data::static_data::StaticDataset;
use wuwa_data::storage::OwnedWeapon;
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
    SIDEBAR_SWITCH_WARNING_FR,
};
use super::{
    compute_frame_mean_brightness, decode_base64_image_bytes, default_true,
    encode_rgba_preview_png_data_url, DashboardCaptureExclusionGuard, MAX_IMAGE_BYTES,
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

    let w_echo = &winner.echoes[0];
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

    let mut merged = merge_echo_frame_consensus(w_echo, d_echo);
    if !w_known && d_known {
        merged.name = d_echo.name.clone();
    }
    if !is_known_sonata_set(&merged.sonata_set, dataset)
        && is_known_sonata_set(&d_echo.sonata_set, dataset)
    {
        merged.sonata_set = d_echo.sonata_set.clone();
    }
    winner.echoes[0] = merged;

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

/// When a parsed single Backpack Echo missed its golden `"Equipped by <Resonator>"` line over
/// the bright light-blue bottom-right glow (`x: 0.68..0.98, y: 0.78..0.88`), isolates warm-gold
/// text pixels via [`preprocess_gold_text_on_light_bg_for_ocr`] and recovers the owning Resonator
/// ID in a single lightweight 1-line OCR pass.
fn maybe_recover_echo_equipped_by_from_backpack_roi(
    frame: &Frame,
    card: &mut ParsedDiscordCard,
    ocr: &dyn OcrEngine,
    dataset: Option<&StaticDataset>,
) {
    if card.echoes.len() != 1 || card.echoes[0].locked_by_resonator.is_some() {
        return;
    }
    let Some(ds) = dataset else {
        return;
    };
    let Ok((sw, sh, srgba)) = crop_roi_rgba(frame, BACKPACK_EQUIPPED_BY_STRIP_ROI) else {
        return;
    };
    let Ok(pre) = preprocess_gold_text_on_light_bg_for_ocr(sw, sh, &srgba, 16, frame.timestamp_ms)
    else {
        return;
    };
    if count_preprocessed_ink_pixels(&pre) < 15 {
        return;
    }
    let Ok(strip_text) = ocr.read_text(&pre) else {
        return;
    };
    if strip_text.trim().is_empty() {
        return;
    }
    let known_resonator_names: Vec<&str> = ds.resonators.iter().map(|r| r.name.as_str()).collect();
    let Some(matched_name) =
        parse_equipped_by_resonator_from_ocr(&strip_text, &known_resonator_names)
    else {
        return;
    };
    let canonical_id = ds
        .resonators
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(&matched_name))
        .map_or(matched_name, |r| r.id.clone());
    card.echoes[0].locked_by_resonator = Some(canonical_id);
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
                maybe_recover_echo_equipped_by_from_backpack_roi(
                    &frame, &mut card, engine, dataset,
                );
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
    maybe_recover_echo_equipped_by_from_backpack_roi(frame, &mut card, ocr, dataset);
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
        maybe_recover_echo_equipped_by_from_backpack_roi(latest, &mut card, ocr, dataset);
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

fn echo_sonata_agnostic_key(echo: &Echo) -> String {
    let main_scaled = (echo.main_stat_value * 10_000.0).round() as i64;
    format!(
        "{}|{:?}|{:?}|{}",
        echo.name.trim().to_ascii_lowercase(),
        echo.cost,
        echo.main_stat_kind,
        main_scaled
    )
}

fn is_unknown_sonata(sonata: &str) -> bool {
    let trimmed = sonata.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown")
}

fn sonatas_compatible_for_cross_screen_merge(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim()) || is_unknown_sonata(a) || is_unknown_sonata(b)
}

fn substats_is_subset(smaller: &Echo, larger: &Echo) -> bool {
    if smaller.substats.len() > larger.substats.len() {
        return false;
    }
    smaller.substats.iter().all(|s| {
        let s_scaled = (s.value * 10_000.0).round() as i64;
        larger.substats.iter().any(|l| {
            l.kind == s.kind && ((l.value * 10_000.0).round() as i64 - s_scaled).abs() <= 1
        })
    })
}

fn substats_is_strict_superset(smaller: &Echo, larger: &Echo) -> bool {
    larger.substats.len() > smaller.substats.len() && substats_is_subset(smaller, larger)
}

fn substats_compatible_for_cross_screen_merge(a: &Echo, b: &Echo) -> bool {
    if a.substats.len() == b.substats.len() {
        return substats_is_subset(a, b) && substats_is_subset(b, a);
    }
    (!a.substats.is_empty() && substats_is_strict_superset(a, b))
        || (!b.substats.is_empty() && substats_is_strict_superset(b, a))
}

/// Finds an existing Echo matching across Backpack vs Character Menu screens or multi-frame
/// scans: same normalized species, cost, main stat/level, compatible Sonata (equal or at least
/// one `"Unknown"`), and compatible/mergeable substats via [`echoes_match_for_consensus`].
fn find_cross_screen_echo_match(existing: &[Echo], echo: &Echo) -> Option<usize> {
    let agnostic_key = echo_sonata_agnostic_key(echo);
    existing.iter().position(|prev| {
        (echo_sonata_agnostic_key(prev) == agnostic_key
            && sonatas_compatible_for_cross_screen_merge(&prev.sonata_set, &echo.sonata_set)
            && substats_compatible_for_cross_screen_merge(prev, echo))
            || echoes_match_for_consensus(prev, echo)
    })
}

/// Merges a cross-screen or multi-frame scan `incoming` into `prev` in-place via
/// [`merge_echo_frame_consensus`], preserving known Sonata, exact roll-table substats,
/// higher stacked `quantity`, and newly discovered `locked_by_resonator`.
/// Returns `true` when `prev` was meaningfully upgraded.
fn merge_cross_screen_echo_in_place(prev: &mut Echo, incoming: &Echo) -> bool {
    let before = prev.clone();
    let mut merged = merge_echo_frame_consensus(prev, incoming);
    // Preserve explicit owner updates (e.g., Echo moved from Resonator A to Resonator B)
    // and exact-count updates when substat counts already match.
    if incoming.locked_by_resonator.is_some()
        && merged.locked_by_resonator != incoming.locked_by_resonator
    {
        merged.locked_by_resonator = incoming.locked_by_resonator.clone();
    }
    if incoming.substats.len() == before.substats.len()
        && incoming.quantity != before.quantity
        && incoming.quantity > 1
    {
        merged.quantity = incoming.quantity;
    }
    let changed = merged != before;
    if changed {
        *prev = merged;
    }
    changed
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

        // Cross-screen Backpack ↔ Character Menu upgrade fallback: merges an Echo whose Sonata
        // was `"Unknown"` on one screen and resolved on the other (and/or whose substat list is
        // equal or a strict subset), eliminating cross-screen duplicates.
        if let Some(merge_idx) = find_cross_screen_echo_match(&existing, echo) {
            let old_sig = echo_dedup_signature(&existing[merge_idx]);
            let prev = &mut existing[merge_idx];
            let changed = merge_cross_screen_echo_in_place(prev, echo);
            let new_sig = echo_dedup_signature(prev);
            if new_sig != old_sig {
                index_by_sig.remove(&old_sig);
                index_by_sig.insert(new_sig, merge_idx);
            }
            if changed {
                to_upsert.push(prev.clone());
            } else {
                duplicate_count += 1;
            }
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
    let portrait_sig = extract_selected_sidebar_portrait_signature(latest_frame);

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
                portrait_sig,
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
                    portrait_sig,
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
            let mut pending_candidate_echo: Option<Echo> = None;
            let mut seen_signatures: HashSet<String> = HashSet::new();
            let mut last_screen_signature: Option<String> = None;

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        if let Ok(change) = detect_frame_change(prev, &curr_frame, roi) {
                            if change > WATCH_SCAN_CHANGE_THRESHOLD {
                                pending_stable_scan = true;
                                pending_candidate_sig = None;
                                pending_candidate_echo = None;
                            } else if pending_stable_scan {
                                if compute_frame_mean_brightness(&curr_frame) < 3.0 {
                                    pending_stable_scan = false;
                                    pending_candidate_sig = None;
                                    pending_candidate_echo = None;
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
                                        pending_candidate_echo = None;
                                        prev_frame = Some(curr_frame);
                                        thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                        continue;
                                    }

                                    // Multi-frame consensus merge across consecutive stable cycles
                                    // of the same Echo before committing to SQLite.
                                    let mut consensus_matched = false;
                                    if let Some(ref prev_echo) = pending_candidate_echo {
                                        if echoes_match_for_consensus(prev_echo, &parsed.echoes[0])
                                        {
                                            parsed.echoes[0] = merge_echo_frame_consensus(
                                                prev_echo,
                                                &parsed.echoes[0],
                                            );
                                            consensus_matched = true;
                                        }
                                    }

                                    let primary_sig = echo_dedup_signature(&parsed.echoes[0]);
                                    let watch_sig = format!(
                                        "{primary_sig}|{:?}|{}",
                                        parsed.echoes[0].locked_by_resonator,
                                        parsed.echoes[0].quantity
                                    );
                                    let is_complete_known =
                                        is_watch_scan_fast_commit_ready(&parsed, dataset_opt);

                                    // Require 2 coherent/consensus readings (or 1 complete valid
                                    // 5-substat known-species/known-sonata reading) before saving.
                                    if !is_complete_known
                                        && !consensus_matched
                                        && pending_candidate_sig.as_deref()
                                            != Some(watch_sig.as_str())
                                    {
                                        pending_candidate_sig = Some(watch_sig);
                                        pending_candidate_echo = Some(parsed.echoes[0].clone());
                                        prev_frame = Some(curr_frame);
                                        thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                        continue;
                                    }

                                    pending_stable_scan = false;
                                    pending_candidate_sig = None;
                                    pending_candidate_echo = None;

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
                                    pending_candidate_echo = None;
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

// ============================================================================
// Lot 32A — Offline Video / Frames Folder Batch Account Importer
// ============================================================================

const OFFLINE_IMPORT_MAX_EXTRACTED_FRAMES: usize = 1800;
const OFFLINE_IMPORT_CENTER_ROI: NormalizedRect = NormalizedRect {
    x: 0.20,
    y: 0.50,
    w: 0.60,
    h: 0.40,
};

fn default_import_fps() -> f64 {
    2.0
}

/// Request payload for offline batch account importing from a video recording or frames directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfflineBoxImportRequest {
    /// Path to a video file (`.mp4`/`.mkv`/`.mov`/`.webm`/`.avi`) or a directory containing
    /// `.png`/`.jpg`/`.jpeg`/`.webp` frames.
    pub source_path: String,
    /// Video frame extraction rate in FPS (default `2.0`, clamped to `0.5..=5.0`).
    #[serde(default = "default_import_fps")]
    pub fps: f64,
    /// When `true` (default), persists detected Echoes, Resonators, and Weapons to SQLite.
    /// When `false`, runs an in-memory dry-run preview without mutating SQLite.
    #[serde(default = "default_true")]
    pub save_to_db: bool,
}

/// Aggregated summary returned by [`import_account_from_video_or_folder`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineBoxImportReport {
    /// Normalized source path provided by the caller.
    pub source_path: String,
    /// Resolved source kind (`"video"` or `"frames_dir"`).
    pub source_kind: String,
    /// Total frames enumerated from the directory or extracted by `ffmpeg`.
    pub total_frames_scanned: usize,
    /// Distinct non-black frames actually analyzed through the unified CV/OCR pipeline.
    pub stable_frames_analyzed: usize,
    /// Number of newly saved (or upgraded) Echoes (or would-be saved in dry-run mode).
    pub echoes_saved: usize,
    /// Number of duplicate Echoes ignored.
    pub echoes_duplicates: usize,
    /// Number of unique Resonators created or updated.
    pub resonators_updated: usize,
    /// Number of Forte skill tree screens parsed.
    pub forte_screens_parsed: usize,
    /// Number of Resonance Chain (`S0–S6`) screens parsed.
    pub chains_parsed: usize,
    /// Number of newly saved (or updated) owned Weapons.
    pub weapons_saved: usize,
    /// Number of duplicate Weapons ignored.
    pub weapons_duplicates: usize,
    /// Number of frames skipped (near-black, unreadable, or visually identical plateau frames).
    pub skipped_frames: usize,
    /// Deduplicated, sorted display names of Resonators updated in this batch.
    pub imported_resonator_names: Vec<String>,
    /// Deduplicated, sorted display names of Weapons saved in this batch.
    pub imported_weapon_names: Vec<String>,
    /// Non-fatal warnings encountered during extraction or frame analysis.
    pub warnings: Vec<String>,
}

/// RAII temporary directory guard that deletes its directory tree on drop.
struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, IpcError> {
        static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(1);
        let seq = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("{prefix}-{}-{seq}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).map_err(|err| {
            IpcError::new(
                "TEMP_DIR_FAILED",
                format!(
                    "Impossible de créer le dossier temporaire '{}': {err}",
                    path.display()
                ),
            )
        })?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn is_supported_image_extension(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .is_some_and(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
}

fn is_supported_video_extension(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .is_some_and(|ext| matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm" | "avi"))
}

fn collect_sorted_image_paths(dir: &Path) -> Result<Vec<PathBuf>, IpcError> {
    let entries = fs::read_dir(dir).map_err(|err| {
        IpcError::invalid_input(format!(
            "Impossible de lire le dossier '{}': {err}",
            dir.display()
        ))
    })?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| {
            IpcError::invalid_input(format!("Impossible d'énumérer '{}': {err}", dir.display()))
        })?;
        let path = entry.path();
        if is_supported_image_extension(&path) {
            paths.push(path);
        }
    }
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(paths)
}

struct ResolvedOfflineImportSource {
    source_kind: String,
    frame_paths: Vec<PathBuf>,
    _temp_dir_guard: Option<TempDirGuard>,
    warnings: Vec<String>,
}

fn resolve_offline_import_frames(
    source_path: &str,
    clamped_fps: f64,
) -> Result<ResolvedOfflineImportSource, IpcError> {
    let trimmed = source_path.trim();
    if trimmed.is_empty() {
        return Err(IpcError::invalid_input(
            "Chemin introuvable : aucun fichier vidéo ni dossier d'images spécifié.",
        ));
    }

    let path = PathBuf::from(trimmed);
    if !path.exists() {
        return Err(IpcError::invalid_input(format!(
            "Chemin introuvable : '{}'",
            path.display()
        )));
    }

    let mut warnings = Vec::new();

    if path.is_dir() {
        let frames = collect_sorted_image_paths(&path)?;
        if frames.is_empty() {
            return Err(IpcError::invalid_input(format!(
                "Aucune capture PNG/JPG/WebP trouvée dans '{}'.",
                path.display()
            )));
        }
        return Ok(ResolvedOfflineImportSource {
            source_kind: "frames_dir".to_string(),
            frame_paths: frames,
            _temp_dir_guard: None,
            warnings,
        });
    }

    if is_supported_video_extension(&path) {
        let tmp_guard = TempDirGuard::new("wuwa-box-import")?;
        let output_pattern = tmp_guard.path().join("frame_%06d.jpg");
        let vf_filter = format!("fps={clamped_fps:.2}");
        let max_frames_arg = OFFLINE_IMPORT_MAX_EXTRACTED_FRAMES.to_string();

        let output = Command::new("ffmpeg")
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-i")
            .arg(&path)
            .arg("-vf")
            .arg(&vf_filter)
            .arg("-frames:v")
            .arg(&max_frames_arg)
            .arg("-q:v")
            .arg("3")
            .arg(&output_pattern)
            .output();

        let out = match output {
            Ok(out) => out,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(IpcError::new(
                    "FFMPEG_NOT_FOUND",
                    "ffmpeg introuvable dans le PATH. Installez ffmpeg (ex: winget install Gyan.FFmpeg) ou fournissez directement un dossier de captures PNG/JPG.",
                ));
            }
            Err(err) => {
                return Err(IpcError::new(
                    "FFMPEG_FAILED",
                    format!("Impossible de lancer ffmpeg : {err}"),
                ));
            }
        };

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(IpcError::new(
                "FFMPEG_FAILED",
                format!("ffmpeg a échoué ({}): {stderr}", out.status),
            ));
        }

        let frames = collect_sorted_image_paths(tmp_guard.path())?;
        if frames.is_empty() {
            return Err(IpcError::invalid_input(format!(
                "ffmpeg n'a extrait aucune image exploitable depuis '{}'.",
                path.display()
            )));
        }
        if frames.len() >= OFFLINE_IMPORT_MAX_EXTRACTED_FRAMES {
            warnings.push(format!(
                "Extraction limitée à {OFFLINE_IMPORT_MAX_EXTRACTED_FRAMES} images pour protéger l'espace disque."
            ));
        }
        return Ok(ResolvedOfflineImportSource {
            source_kind: "video".to_string(),
            frame_paths: frames,
            _temp_dir_guard: Some(tmp_guard),
            warnings,
        });
    }

    Err(IpcError::invalid_input(format!(
        "Format non pris en charge pour '{}'. Fournissez une vidéo (.mp4, .mkv, .mov, .webm, .avi) ou un dossier de captures PNG/JPG/WebP.",
        path.display()
    )))
}

fn compute_import_frame_max_change(
    prev: &Frame,
    curr: &Frame,
    profile: &HudCalibrationProfile,
) -> f64 {
    if prev.width() != curr.width() || prev.height() != curr.height() {
        return 1.0;
    }
    let left = detect_frame_change(prev, curr, profile.resonator_panel).unwrap_or(1.0);
    let right = detect_frame_change(prev, curr, profile.echo_details_panel).unwrap_or(1.0);
    let center = detect_frame_change(prev, curr, OFFLINE_IMPORT_CENTER_ROI).unwrap_or(1.0);
    left.max(right).max(center)
}

fn push_unique_warning(warnings: &mut Vec<String>, msg: impl Into<String>) {
    let text = msg.into();
    if !warnings.iter().any(|existing| existing == &text) {
        warnings.push(text);
    }
}

fn canonical_resonator_name(dataset: &StaticDataset, resonator_id: &str) -> String {
    dataset
        .resonator(resonator_id)
        .map(|r| r.name.clone())
        .unwrap_or_else(|| resonator_id.to_string())
}

fn canonical_weapon_name(dataset: &StaticDataset, weapon_id: &str) -> String {
    dataset
        .weapon(weapon_id)
        .map(|w| w.name.clone())
        .unwrap_or_else(|| weapon_id.to_string())
}

/// In-memory Echo deduplication mirror of [`persist_scanned_echoes_dedup`] for dry-run previews.
///
/// Returns `(saved_or_upgraded_count, duplicate_count)`.
fn dedup_echoes_in_memory(
    existing: &mut Vec<Echo>,
    index_by_sig: &mut HashMap<String, usize>,
    echoes: &[Echo],
) -> (usize, usize) {
    let mut saved_count = 0usize;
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
                saved_count += 1;
            } else {
                duplicate_count += 1;
            }
            continue;
        }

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
            saved_count += 1;
            continue;
        }

        if let Some(merge_idx) = find_cross_screen_echo_match(existing, echo) {
            let old_sig = echo_dedup_signature(&existing[merge_idx]);
            let prev = &mut existing[merge_idx];
            let changed = merge_cross_screen_echo_in_place(prev, echo);
            let new_sig = echo_dedup_signature(prev);
            if new_sig != old_sig {
                index_by_sig.remove(&old_sig);
                index_by_sig.insert(new_sig, merge_idx);
            }
            if changed {
                saved_count += 1;
            } else {
                duplicate_count += 1;
            }
            continue;
        }

        let new_idx = existing.len();
        existing.push(echo.clone());
        index_by_sig.insert(sig, new_idx);
        saved_count += 1;
    }

    (saved_count, duplicate_count)
}

/// In-memory Weapon deduplication mirror of `persist_scanned_weapon_dedup`.
///
/// Returns `true` when an identical owned weapon row already existed (`is_duplicate`),
/// or `false` when the weapon was newly added or updated in-place.
fn dedup_weapon_in_memory(
    existing_weapons: &mut Vec<OwnedWeapon>,
    weapon_id: &str,
    level: Option<u8>,
    rank: Option<u8>,
    equipped_by_resonator: Option<&str>,
) -> bool {
    let wid = weapon_id.trim().to_ascii_lowercase();
    let eq_res = equipped_by_resonator
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let target_level = level.unwrap_or(1).clamp(1, 90);
    let target_rank = rank.unwrap_or(1).clamp(1, 5);

    let matched_idx = if let Some(ref eq) = eq_res {
        existing_weapons.iter().position(|item| {
            item.weapon_id.eq_ignore_ascii_case(&wid)
                && item
                    .equipped_by_resonator
                    .as_deref()
                    .is_some_and(|existing_eq| existing_eq.eq_ignore_ascii_case(eq))
        })
    } else {
        existing_weapons.iter().position(|item| {
            item.weapon_id.eq_ignore_ascii_case(&wid)
                && item.equipped_by_resonator.is_none()
                && item.level == target_level
                && item.rank == target_rank
        })
    };

    if let Some(idx) = matched_idx {
        let prev = &mut existing_weapons[idx];
        let resolved_level = level.unwrap_or(prev.level).clamp(1, 90);
        let resolved_rank = rank.unwrap_or(prev.rank).clamp(1, 5);
        if prev.level == resolved_level && prev.rank == resolved_rank {
            return true;
        }
        prev.level = resolved_level;
        prev.rank = resolved_rank;
        return false;
    }

    existing_weapons.push(OwnedWeapon {
        id: String::new(),
        weapon_id: wid,
        level: target_level,
        rank: target_rank,
        equipped_by_resonator: eq_res,
        locked: false,
        updated_at: String::new(),
    });
    false
}

/// Core testable batch offline importer scanning an ordered slice of image paths through the
/// unified 0-Touch CV/OCR pipeline (Forte/Chain CV → Echo details → Roster Overview/Weapon →
/// Backpack Weapon fallback), honoring `rover_nickname`, the right-sidebar character-switch guard,
/// plateau frame deduplication, and `save_to_db` dry-run mode.
#[allow(clippy::too_many_arguments)]
pub fn import_account_from_frames_with_ocr(
    state: &AppState,
    frame_paths: &[PathBuf],
    source_path: &str,
    source_kind: &str,
    fps: f64,
    save_to_db: bool,
    profile: &HudCalibrationProfile,
    ocr: &dyn OcrEngine,
) -> Result<OfflineBoxImportReport, IpcError> {
    let dataset = state.dataset();
    let clamped_fps = if fps.is_finite() {
        fps.clamp(0.5, 5.0)
    } else {
        default_import_fps()
    };
    let step_ms = ((1_000.0 / clamped_fps).round() as u64).max(1);
    let rover_nickname = state
        .load_capture_settings()
        .ok()
        .and_then(|s| s.rover_nickname);

    // Pre-seed read-only caches from SQLite so dry-run previews and auto-synced weapon counts
    // mirror real DB deduplication accurately without mutating SQLite when `save_to_db == false`.
    let (mut dry_echoes, mut dry_echo_index, mut tracked_weapons) = {
        let repo = state.lock_repo()?;
        let existing_echoes = if save_to_db {
            Vec::new()
        } else {
            repo.list_echoes()?
        };
        let echo_index: HashMap<String, usize> = existing_echoes
            .iter()
            .enumerate()
            .map(|(idx, e)| (echo_dedup_signature(e), idx))
            .collect();
        let existing_weapons = repo.list_owned_weapons()?;
        (existing_echoes, echo_index, existing_weapons)
    };

    let mut last_analyzed_frame: Option<Frame> = None;
    let mut tracked_resonator_id: Option<String> = None;
    let mut tracked_sidebar_fp: Option<[u8; 64]> = None;
    let mut local_portrait_cache: Vec<(String, SidebarPortraitSignature)> = Vec::new();

    let mut stable_frames_analyzed = 0usize;
    let mut echoes_saved = 0usize;
    let mut echoes_duplicates = 0usize;
    let mut forte_screens_parsed = 0usize;
    let mut chains_parsed = 0usize;
    let mut weapons_saved = 0usize;
    let mut weapons_duplicates = 0usize;
    let mut skipped_frames = 0usize;

    let mut updated_resonator_ids: HashSet<String> = HashSet::new();
    let mut imported_resonator_names: BTreeSet<String> = BTreeSet::new();
    let mut imported_weapon_names: BTreeSet<String> = BTreeSet::new();
    let mut warnings: Vec<String> = Vec::new();

    for (idx, frame_path) in frame_paths.iter().enumerate() {
        let ts_ms = (idx as u64).saturating_mul(step_ms);
        let decoded = match image::open(frame_path) {
            Ok(img) => img.to_rgba8(),
            Err(err) => {
                skipped_frames += 1;
                let file_label = frame_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("frame");
                push_unique_warning(
                    &mut warnings,
                    format!("Image ignorée ({file_label}) : {err}"),
                );
                continue;
            }
        };
        let (width, height) = decoded.dimensions();
        let frame = match Frame::try_new(ts_ms, width, height, decoded.into_raw()) {
            Ok(frame) => frame,
            Err(err) => {
                skipped_frames += 1;
                push_unique_warning(&mut warnings, format!("Image invalide ignorée : {err}"));
                continue;
            }
        };

        if compute_frame_mean_brightness(&frame) < 3.0 {
            skipped_frames += 1;
            continue;
        }

        if let Some(ref prev) = last_analyzed_frame {
            let max_change = compute_import_frame_max_change(prev, &frame, profile);
            if max_change <= WATCH_SCAN_CHANGE_THRESHOLD {
                skipped_frames += 1;
                continue;
            }
        }

        stable_frames_analyzed += 1;
        let sidebar_fp = compute_right_sidebar_fingerprint(&frame);
        let portrait_sig = extract_selected_sidebar_portrait_signature(&frame);

        // Step 1: Fast (<1ms) sidebar CV detectors for Resonance Chain S0–S6 and Forte screens.
        let is_chain_screen = detect_resonance_chain_sequence(&frame).is_some();
        let is_forte_screen = !is_chain_screen && detect_forte_bonus_nodes(&frame).is_some();
        if is_chain_screen || is_forte_screen {
            if let Ok((mut scanned, forte_mask)) = scan_frame_for_roster_with_mask(
                &frame,
                profile,
                ocr,
                dataset,
                rover_nickname.as_deref(),
            ) {
                if is_chain_screen && scanned.sequence.is_some() {
                    chains_parsed += 1;
                } else if is_forte_screen
                    && (scanned.forte_levels.is_some()
                        || scanned.forte_bonus_nodes_unlocked.is_some())
                {
                    forte_screens_parsed += 1;
                }

                let mut switched = match (tracked_sidebar_fp.as_ref(), sidebar_fp.as_ref()) {
                    (Some(prev_fp), Some(curr_fp)) => sidebar_fingerprint_changed(prev_fp, curr_fp),
                    _ => false,
                };

                if switched || tracked_resonator_id.is_none() {
                    if let Some(matched_id) = portrait_sig
                        .as_ref()
                        .and_then(|sig| {
                            match_sidebar_portrait_signature(sig, &local_portrait_cache)
                        })
                        .map(str::to_string)
                    {
                        tracked_resonator_id = Some(matched_id);
                        tracked_sidebar_fp = sidebar_fp;
                        switched = false;
                    }
                }

                if switched {
                    tracked_resonator_id = None;
                    tracked_sidebar_fp = None;
                    if save_to_db {
                        let _ = state.set_last_scanned_resonator_with_sidebar(None, None);
                    }
                    push_unique_warning(&mut warnings, SIDEBAR_SWITCH_WARNING_FR);
                } else if let Some(ref active_res_id) = tracked_resonator_id {
                    if save_to_db {
                        let _ = state.set_last_scanned_resonator_with_sidebar(
                            Some(active_res_id.clone()),
                            tracked_sidebar_fp,
                        );
                        let (saved_build, invalidated) =
                            merge_scanned_roster_into_build_with_sidebar(
                                state,
                                &mut scanned,
                                Some(active_res_id.as_str()),
                                forte_mask,
                                sidebar_fp,
                                portrait_sig,
                            )?;
                        if invalidated {
                            tracked_resonator_id = None;
                            tracked_sidebar_fp = None;
                            push_unique_warning(&mut warnings, SIDEBAR_SWITCH_WARNING_FR);
                        } else if let Some(build) = saved_build {
                            updated_resonator_ids.insert(build.resonator_id.clone());
                            imported_resonator_names
                                .insert(canonical_resonator_name(dataset, &build.resonator_id));
                        }
                    } else {
                        updated_resonator_ids.insert(active_res_id.clone());
                        imported_resonator_names
                            .insert(canonical_resonator_name(dataset, active_res_id));
                    }
                } else if is_forte_screen {
                    push_unique_warning(
                        &mut warnings,
                        "Écran Forte détecté sans Résonateur actif (passez d'abord sur l'Aperçu du Résonateur).",
                    );
                } else {
                    push_unique_warning(
                        &mut warnings,
                        "Chaîne de résonance détectée sans Résonateur actif (passez d'abord sur l'Aperçu du Résonateur).",
                    );
                }
            }
            last_analyzed_frame = Some(frame);
            continue;
        }

        // Step 2: Echo details panel (dual-pass substat merging + dataset refinement + Sonata icon recovery).
        if let Ok(mut card) = scan_echo_panel_from_frames(
            std::slice::from_ref(&frame),
            profile.echo_details_panel,
            ocr,
            Some(dataset),
        ) {
            refine_parsed_echoes_with_dataset(&mut card, dataset);
            recover_unknown_echo_sonatas_from_frame(&frame, &mut card, dataset);
            if !card.echoes.is_empty() {
                if save_to_db {
                    let (saved, dup_count) = persist_scanned_echoes_dedup(state, &card.echoes)?;
                    echoes_saved += saved.len();
                    echoes_duplicates += dup_count;
                } else {
                    let (saved_count, dup_count) =
                        dedup_echoes_in_memory(&mut dry_echoes, &mut dry_echo_index, &card.echoes);
                    echoes_saved += saved_count;
                    echoes_duplicates += dup_count;
                }
                last_analyzed_frame = Some(frame);
                continue;
            }
        }

        // Step 3: Roster Overview / Character Weapon / Backpack Weapon via unified Roster parser.
        if let Ok((mut scanned, forte_mask)) = scan_frame_for_roster_with_mask(
            &frame,
            profile,
            ocr,
            dataset,
            rover_nickname.as_deref(),
        ) {
            if scanned.resonator_id.is_some()
                || scanned.weapon_id.is_some()
                || scanned.sequence.is_some()
                || scanned.forte_levels.is_some()
                || scanned.forte_bonus_nodes_unlocked.is_some()
            {
                let direct_resonator_id = scanned
                    .resonator_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty() && dataset.resonator(id).is_some())
                    .map(str::to_string);
                let valid_weapon_id = scanned
                    .weapon_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|wid| !wid.is_empty() && dataset.weapon(wid).is_some())
                    .map(str::to_string);

                let mut invalidated_by_switch = false;
                if let Some(ref direct_id) = direct_resonator_id {
                    let is_overview = scanned.source_screen == "resonator_overview";
                    tracked_resonator_id = Some(direct_id.clone());
                    tracked_sidebar_fp = is_overview.then_some(sidebar_fp).flatten();
                    if is_overview {
                        if let Some(sig) = portrait_sig {
                            if let Some(existing) = local_portrait_cache
                                .iter_mut()
                                .find(|(id, _)| id == direct_id)
                            {
                                existing.1 = sig;
                            } else {
                                local_portrait_cache.push((direct_id.clone(), sig));
                            }
                            if save_to_db {
                                let _ = state.remember_sidebar_portrait(direct_id, sig);
                            }
                        }
                    }
                } else if scanned.source_screen != "backpack_weapon" {
                    let mut switched = match (tracked_sidebar_fp.as_ref(), sidebar_fp.as_ref()) {
                        (Some(prev_fp), Some(curr_fp)) => {
                            sidebar_fingerprint_changed(prev_fp, curr_fp)
                        }
                        _ => false,
                    };
                    if switched || tracked_resonator_id.is_none() {
                        if let Some(matched_id) = portrait_sig
                            .as_ref()
                            .and_then(|sig| {
                                match_sidebar_portrait_signature(sig, &local_portrait_cache)
                            })
                            .map(str::to_string)
                        {
                            tracked_resonator_id = Some(matched_id);
                            tracked_sidebar_fp = sidebar_fp;
                            switched = false;
                        }
                    }
                    if switched {
                        tracked_resonator_id = None;
                        tracked_sidebar_fp = None;
                        invalidated_by_switch = true;
                        push_unique_warning(&mut warnings, SIDEBAR_SWITCH_WARNING_FR);
                    }
                }

                if save_to_db {
                    if invalidated_by_switch {
                        let _ = state.set_last_scanned_resonator_with_sidebar(None, None);
                    } else if direct_resonator_id.is_none() {
                        let _ = state.set_last_scanned_resonator_with_sidebar(
                            tracked_resonator_id.clone(),
                            tracked_sidebar_fp,
                        );
                    }

                    let fallback_res = (!invalidated_by_switch)
                        .then_some(tracked_resonator_id.as_deref())
                        .flatten();
                    let (saved_build, merge_invalidated) =
                        merge_scanned_roster_into_build_with_sidebar(
                            state,
                            &mut scanned,
                            fallback_res,
                            forte_mask,
                            sidebar_fp,
                            portrait_sig,
                        )?;
                    if merge_invalidated {
                        tracked_resonator_id = None;
                        tracked_sidebar_fp = None;
                        push_unique_warning(&mut warnings, SIDEBAR_SWITCH_WARNING_FR);
                    }

                    if let Some(ref build) = saved_build {
                        updated_resonator_ids.insert(build.resonator_id.clone());
                        imported_resonator_names
                            .insert(canonical_resonator_name(dataset, &build.resonator_id));
                        if scanned.source_screen == "resonator_chain" && scanned.sequence.is_some()
                        {
                            chains_parsed += 1;
                        }
                        let weapon_compatible = valid_weapon_id.as_deref().is_none_or(|wid| {
                            resonator_weapon_type_compatible(&build.resonator_id, wid, dataset)
                        });
                        if weapon_compatible
                            && (scanned.weapon_id.is_some()
                                || scanned.weapon_level.is_some()
                                || scanned.weapon_rank.is_some())
                        {
                            if let Some(ref wid) = build.weapon_id {
                                let is_dup = dedup_weapon_in_memory(
                                    &mut tracked_weapons,
                                    wid,
                                    Some(build.weapon_level),
                                    Some(build.weapon_rank),
                                    Some(&build.resonator_id),
                                );
                                if is_dup {
                                    weapons_duplicates += 1;
                                } else {
                                    weapons_saved += 1;
                                    imported_weapon_names
                                        .insert(canonical_weapon_name(dataset, wid));
                                }
                            }
                        }
                    } else if !invalidated_by_switch
                        && !merge_invalidated
                        && scanned.weapon_id.is_some()
                    {
                        if let Some((weapon_result, is_dup)) =
                            persist_roster_weapon_as_owned(state, &scanned)?
                        {
                            if let Some(ref wid) = weapon_result.weapon_id {
                                let _ = dedup_weapon_in_memory(
                                    &mut tracked_weapons,
                                    wid,
                                    weapon_result.level,
                                    weapon_result.rank,
                                    weapon_result.equipped_by_resonator.as_deref(),
                                );
                                if is_dup {
                                    weapons_duplicates += 1;
                                } else {
                                    weapons_saved += 1;
                                    imported_weapon_names
                                        .insert(canonical_weapon_name(dataset, wid));
                                }
                            }
                        }
                    }
                } else {
                    // Dry-run preview: mirror Roster build resolution & owned weapon dedup in memory.
                    let has_resonator_fields = scanned.resonator_level.is_some()
                        || scanned.sequence.is_some()
                        || scanned.forte_levels.is_some()
                        || scanned.forte_bonus_nodes_unlocked.is_some();
                    let mut effective_weapon_id = valid_weapon_id.as_deref();
                    let mut rejected_incompatible = false;
                    if let (Some(ref direct_id), Some(wid)) =
                        (&direct_resonator_id, valid_weapon_id.as_deref())
                    {
                        if !resonator_weapon_type_compatible(direct_id, wid, dataset) {
                            rejected_incompatible = true;
                            effective_weapon_id = None;
                        }
                    }

                    let target_resonator_id = if let Some(ref direct_id) = direct_resonator_id {
                        if rejected_incompatible && !has_resonator_fields {
                            None
                        } else {
                            Some(direct_id.clone())
                        }
                    } else if scanned.source_screen == "backpack_weapon" || invalidated_by_switch {
                        None
                    } else if let Some(wid) = effective_weapon_id {
                        tracked_resonator_id
                            .clone()
                            .filter(|cand| resonator_weapon_type_compatible(cand, wid, dataset))
                    } else {
                        tracked_resonator_id.clone()
                    };

                    if let Some(ref target_id) = target_resonator_id {
                        if let Some(wid) = effective_weapon_id {
                            if !resonator_weapon_type_compatible(target_id, wid, dataset) {
                                effective_weapon_id = None;
                            }
                        }
                        updated_resonator_ids.insert(target_id.clone());
                        imported_resonator_names
                            .insert(canonical_resonator_name(dataset, target_id));
                        if scanned.source_screen == "resonator_chain" && scanned.sequence.is_some()
                        {
                            chains_parsed += 1;
                        }
                        if let Some(wid) = effective_weapon_id {
                            let w_level = scanned.weapon_level.or(Some(90));
                            let w_rank = scanned.weapon_rank.or(Some(1));
                            let is_dup = dedup_weapon_in_memory(
                                &mut tracked_weapons,
                                wid,
                                w_level,
                                w_rank,
                                Some(target_id),
                            );
                            if is_dup {
                                weapons_duplicates += 1;
                            } else {
                                weapons_saved += 1;
                                imported_weapon_names.insert(canonical_weapon_name(dataset, wid));
                            }
                        }
                    } else if !invalidated_by_switch {
                        if let Some(wid) = valid_weapon_id.as_deref() {
                            let is_dup = dedup_weapon_in_memory(
                                &mut tracked_weapons,
                                wid,
                                scanned.weapon_level,
                                scanned.weapon_rank,
                                None,
                            );
                            if is_dup {
                                weapons_duplicates += 1;
                            } else {
                                weapons_saved += 1;
                                imported_weapon_names.insert(canonical_weapon_name(dataset, wid));
                            }
                        }
                    }
                }

                last_analyzed_frame = Some(frame);
                continue;
            }
        }

        // Step 4: Fallback dedicated Backpack Weapon parser.
        if let Ok((weapon_result, db_is_dup)) =
            scan_frame_for_weapon_with_dedup(state, &frame, profile, ocr, save_to_db)
        {
            if let Some(ref wid) = weapon_result.weapon_id {
                let mem_is_dup = dedup_weapon_in_memory(
                    &mut tracked_weapons,
                    wid,
                    weapon_result.level,
                    weapon_result.rank,
                    weapon_result.equipped_by_resonator.as_deref(),
                );
                let is_dup = if save_to_db { db_is_dup } else { mem_is_dup };
                if is_dup {
                    weapons_duplicates += 1;
                } else {
                    weapons_saved += 1;
                    imported_weapon_names.insert(canonical_weapon_name(dataset, wid));
                }
            }
        }

        last_analyzed_frame = Some(frame);
    }

    Ok(OfflineBoxImportReport {
        source_path: source_path.to_string(),
        source_kind: source_kind.to_string(),
        total_frames_scanned: frame_paths.len(),
        stable_frames_analyzed,
        echoes_saved,
        echoes_duplicates,
        resonators_updated: updated_resonator_ids.len(),
        forte_screens_parsed,
        chains_parsed,
        weapons_saved,
        weapons_duplicates,
        skipped_frames,
        imported_resonator_names: imported_resonator_names.into_iter().collect(),
        imported_weapon_names: imported_weapon_names.into_iter().collect(),
        warnings,
    })
}

/// Testable entry point resolving `request.source_path` (video via `ffmpeg` or frames directory)
/// and running [`import_account_from_frames_with_ocr`] with an injected [`OcrEngine`].
pub fn import_account_from_video_or_folder_with_ocr(
    state: &AppState,
    request: &OfflineBoxImportRequest,
    ocr: &dyn OcrEngine,
) -> Result<OfflineBoxImportReport, IpcError> {
    let clamped_fps = if request.fps.is_finite() {
        request.fps.clamp(0.5, 5.0)
    } else {
        default_import_fps()
    };
    let trimmed_source = request.source_path.trim().to_string();
    let mut resolved = resolve_offline_import_frames(&trimmed_source, clamped_fps)?;

    let settings = state.load_capture_settings().unwrap_or_default();
    let profile = resolved_hud_profile(&settings);
    let mut report = import_account_from_frames_with_ocr(
        state,
        &resolved.frame_paths,
        &trimmed_source,
        &resolved.source_kind,
        clamped_fps,
        request.save_to_db,
        &profile,
        ocr,
    )?;
    for warning in resolved.warnings.drain(..) {
        push_unique_warning(&mut report.warnings, warning);
    }
    Ok(report)
}

/// Production implementation resolving a local video file (via `ffmpeg`) or screenshot directory
/// and batch-importing Echoes, Resonators, Forte, Chains, and Weapons using the platform OCR engine.
pub fn import_account_from_video_or_folder_impl(
    state: &AppState,
    request: &OfflineBoxImportRequest,
) -> Result<OfflineBoxImportReport, IpcError> {
    let clamped_fps = if request.fps.is_finite() {
        request.fps.clamp(0.5, 5.0)
    } else {
        default_import_fps()
    };
    let trimmed_source = request.source_path.trim().to_string();
    let mut resolved = resolve_offline_import_frames(&trimmed_source, clamped_fps)?;

    let ocr = default_ocr_engine()?;
    let settings = state.load_capture_settings().unwrap_or_default();
    let profile = resolved_hud_profile(&settings);
    let mut report = import_account_from_frames_with_ocr(
        state,
        &resolved.frame_paths,
        &trimmed_source,
        &resolved.source_kind,
        clamped_fps,
        request.save_to_db,
        &profile,
        ocr.as_ref(),
    )?;
    for warning in resolved.warnings.drain(..) {
        push_unique_warning(&mut report.warnings, warning);
    }
    Ok(report)
}

/// Tauri command wrapper batch-importing an account from an offline video recording or frames folder.
#[tauri::command(rename_all = "snake_case")]
pub fn import_account_from_video_or_folder(
    state: State<'_, AppState>,
    request: OfflineBoxImportRequest,
) -> Result<OfflineBoxImportReport, IpcError> {
    import_account_from_video_or_folder_impl(state.inner(), &request)
}
