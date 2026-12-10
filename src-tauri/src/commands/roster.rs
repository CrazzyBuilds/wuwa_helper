//! Static catalog, Resonator builds CRUD, Teams CRUD, Custom Stage Buff Presets CRUD, ToA Vigor Plan,
//! passive 0-Touch Resonator/Weapon scanner, and community roster JSON importer commands.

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
    classify_weapon_header_rarity, compute_right_sidebar_fingerprint,
    count_preprocessed_ink_pixels, crop_roi_rgba, detect_forte_bonus_nodes, detect_frame_change,
    detect_resonance_chain_sequence, extract_forte_screen_with_ocr,
    extract_selected_sidebar_portrait_signature, parse_equipped_by_resonator_from_ocr,
    parse_weapon_bag_ocr_text, parse_weapon_bag_ocr_text_with_rarity,
    preprocess_dark_panel_for_ocr, preprocess_gold_text_on_light_bg_for_ocr, HudCalibrationProfile,
    NormalizedRect, ParsedWeaponBagCard, SidebarPortraitSignature, BACKPACK_EQUIPPED_BY_STRIP_ROI,
    RIGHT_SIDEBAR_PORTRAIT_ROI,
};
use wuwa_data::error::DataError;
use wuwa_data::import::{
    import_community_roster_json, parse_roster_screen_ocr_with_options,
    resonator_weapon_type_compatible, ImportItemIssue, ScannedRosterItem,
};
use wuwa_data::static_data::{
    ResonatorDefinition, SonataSetDefinition, StaticDataset, ToaFloorDefinition, WeaponDefinition,
};
use wuwa_data::storage::{
    normalize_owned_weapon, validate_owned_weapon, AccountResources, OwnedWeapon,
    SavedResonatorBuild, SavedTeam,
};
use wuwa_domain::model::Element;
use wuwa_domain::toa::{
    evaluate_toa_vigor_plan, ToaFloorAssignment, ToaVigorEvaluation, ToaVigorPlan,
};

use super::echoes::{
    emit_echo_scan_toast, emit_scanner_status_changed, EchoScanToastPayload,
    ECHO_DIAG_PREVIEW_MAX_DIM, WATCH_SCAN_CHANGE_THRESHOLD, WATCH_SCAN_POLL_INTERVAL,
};
use super::{
    compute_frame_mean_brightness, encode_rgba_preview_png_data_url, DashboardCaptureExclusionGuard,
};
use crate::error::IpcError;
use crate::state::{
    resolved_hud_profile, validate_custom_toa_floors, AppState, CaptureSettings,
    SavedStageBuffPreset,
};

/// Tauri event emitted to `"dashboard"` whenever a passive or one-shot Roster scan updates a build.
pub const SCANNER_ROSTER_DETECTED_EVENT: &str = "scanner://roster-detected";

/// Tauri event emitted to `"dashboard"` whenever F10 or Watch & Scan detects/saves a Weapon.
pub const SCANNER_WEAPON_DETECTED_EVENT: &str = "scanner://weapon-detected";

/// Polling interval (~450ms) for the passive 0-Touch Watch & Scan Weapons worker.
pub(crate) const WATCH_SCAN_WEAPONS_POLL_INTERVAL: Duration = Duration::from_millis(450);

/// French warning emitted when a character switch is detected on a non-Overview tab via the
/// right-sidebar portrait strip fingerprint.
pub(crate) const SIDEBAR_SWITCH_WARNING_FR: &str =
    "Changement de perso détecté hors Aperçu — passez 1s sur Aperçu (Overview) pour identifier le nouveau perso";

/// French warning emitted when Forte upper bonus nodes are detected but no skill level (`Lv.X/10`)
/// could be read by OCR.
pub(crate) const FORTE_LEVELS_UNREAD_WARNING_FR: &str =
    "Nœuds détectés mais niveaux de compétences non lus — essayez F10 sur l'écran Forte";

const HIGH_RESISTANCE_THRESHOLD: f64 = 0.35;

const CANONICAL_ELEMENTS: [Element; 6] = [
    Element::Glacio,
    Element::Fusion,
    Element::Electro,
    Element::Aero,
    Element::Spectro,
    Element::Havoc,
];

/// Complete static game catalog returned to the frontend from loaded versioned JSON data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticCatalogResponse {
    /// Version label derived from the static dataset directory (e.g., `"v1"`).
    pub schema_version: String,
    /// All Echo Sonata set definitions.
    pub sonata_sets: Vec<SonataSetDefinition>,
    /// All playable Resonator definitions.
    pub resonators: Vec<ResonatorDefinition>,
    /// All Weapon definitions across Syntonization ranks `1..=5`.
    pub weapons: Vec<WeaponDefinition>,
    /// All Tower of Adversity floor definitions (active custom cycle when imported, else bundled).
    pub toa_floors: Vec<ToaFloorDefinition>,
    /// `true` when a user-imported custom ToA cycle JSON override is currently active.
    #[serde(default)]
    pub custom_toa_cycle_active: bool,
}

/// Persisted Tower of Adversity (ToA) Vigor plan paired with its deterministic evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorPlanResponse {
    /// Persisted or default ToA Vigor plan.
    pub plan: ToaVigorPlan,
    /// Deterministic Vigor usage, over-budget flags, resistance warnings, and crest totals.
    pub evaluation: ToaVigorEvaluation,
}

/// Pure implementation for listing active Tower of Adversity floor definitions.
#[must_use]
pub fn list_toa_floors_impl(state: &AppState) -> Vec<ToaFloorDefinition> {
    state
        .active_toa_floors()
        .map(|(floors, _)| floors)
        .unwrap_or_else(|_| state.dataset().toa_floors.clone())
}

/// Tauri command wrapper for listing Tower of Adversity floor definitions.
#[tauri::command]
pub fn list_toa_floors(state: State<'_, AppState>) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    Ok(list_toa_floors_impl(state.inner()))
}

/// Pure implementation returning the full loaded static catalog (Sonata sets, Resonators, Weapons,
/// and active ToA floors with custom-cycle status flag).
#[must_use]
pub fn get_static_catalog_impl(state: &AppState) -> StaticCatalogResponse {
    let dataset = state.dataset();
    let (toa_floors, custom_toa_cycle_active) = state
        .active_toa_floors()
        .unwrap_or_else(|_| (dataset.toa_floors.clone(), false));
    StaticCatalogResponse {
        schema_version: dataset.schema_version.clone(),
        sonata_sets: dataset.sonata_sets.clone(),
        resonators: dataset.resonators.clone(),
        weapons: dataset.weapons.clone(),
        toa_floors,
        custom_toa_cycle_active,
    }
}

/// Tauri command wrapper for retrieving the loaded static catalog.
#[tauri::command]
pub fn get_static_catalog(state: State<'_, AppState>) -> Result<StaticCatalogResponse, IpcError> {
    Ok(get_static_catalog_impl(state.inner()))
}

/// Pure implementation parsing, validating, and persisting a custom Tower of Adversity (ToA)
/// cycle JSON override into SQLite `app_settings`.
pub fn import_toa_cycle_json_impl(
    state: &AppState,
    json_payload: &str,
) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    let trimmed = json_payload.trim();
    if trimmed.is_empty() {
        return Err(IpcError::invalid_input(
            "custom ToA cycle JSON payload must not be empty",
        ));
    }

    let mut floors: Vec<ToaFloorDefinition> = serde_json::from_str(trimmed).map_err(|err| {
        IpcError::invalid_input(format!("invalid custom ToA cycle JSON payload: {err}"))
    })?;

    for floor in &mut floors {
        floor.id = floor.id.trim().to_string();
        floor.cycle_id = floor.cycle_id.trim().to_string();
        floor.tower = floor.tower.trim().to_string();
        floor.boss_name = floor.boss_name.trim().to_string();
        if let Some(note) = floor.stage_buff_note.as_mut() {
            *note = note.trim().to_string();
        }
    }

    validate_custom_toa_floors(&floors)?;
    state.save_custom_toa_cycle(&floors)?;
    Ok(floors)
}

/// Tauri command wrapper importing and persisting a custom ToA cycle JSON override.
#[tauri::command(rename_all = "snake_case")]
pub fn import_toa_cycle_json(
    state: State<'_, AppState>,
    json_payload: String,
) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    import_toa_cycle_json_impl(state.inner(), &json_payload)
}

/// Pure implementation clearing any persisted custom ToA cycle override and returning the bundled
/// 12-floor static ToA catalog.
pub fn reset_toa_cycle_impl(state: &AppState) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    state.clear_custom_toa_cycle()?;
    Ok(state.dataset().toa_floors.clone())
}

/// Tauri command wrapper resetting the active ToA cycle back to the bundled static dataset.
#[tauri::command(rename_all = "snake_case")]
pub fn reset_toa_cycle(state: State<'_, AppState>) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    reset_toa_cycle_impl(state.inner())
}

/// Pure implementation for listing all saved Resonator builds from SQLite.
pub fn list_resonator_builds_impl(state: &AppState) -> Result<Vec<SavedResonatorBuild>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_resonator_builds().map_err(IpcError::from)
}

/// Tauri command wrapper for listing all saved Resonator builds.
#[tauri::command]
pub fn list_resonator_builds(
    state: State<'_, AppState>,
) -> Result<Vec<SavedResonatorBuild>, IpcError> {
    list_resonator_builds_impl(state.inner())
}

/// Pure implementation for inserting or updating a saved Resonator build in SQLite,
/// automatically synchronizing its equipped weapon into `owned_weapons` when `weapon_id`
/// is present and valid in the static dataset.
pub fn upsert_resonator_build_impl(
    state: &AppState,
    build: &SavedResonatorBuild,
) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_resonator_build(build)?;
    if build
        .weapon_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|wid| !wid.is_empty() && state.dataset().weapon(wid).is_some())
    {
        let _ = repo.sync_owned_weapon_for_build(build)?;
    }
    Ok(())
}

/// Tauri command wrapper for inserting or updating a saved Resonator build.
#[tauri::command]
pub fn upsert_resonator_build(
    state: State<'_, AppState>,
    build: SavedResonatorBuild,
) -> Result<(), IpcError> {
    upsert_resonator_build_impl(state.inner(), &build)
}

/// Pure implementation for deleting a saved Resonator build by ID from SQLite.
pub fn delete_resonator_build_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_resonator_build(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting a saved Resonator build by ID.
#[tauri::command]
pub fn delete_resonator_build(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_resonator_build_impl(state.inner(), &id)
}

/// Pure implementation for listing all saved team presets from SQLite.
pub fn list_teams_impl(state: &AppState) -> Result<Vec<SavedTeam>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_teams().map_err(IpcError::from)
}

/// Tauri command wrapper for listing all saved team presets.
#[tauri::command]
pub fn list_teams(state: State<'_, AppState>) -> Result<Vec<SavedTeam>, IpcError> {
    list_teams_impl(state.inner())
}

/// Pure implementation for inserting or updating a saved team preset in SQLite.
pub fn upsert_team_impl(state: &AppState, team: &SavedTeam) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_team(team).map_err(IpcError::from)
}

/// Tauri command wrapper for inserting or updating a saved team preset.
#[tauri::command]
pub fn upsert_team(state: State<'_, AppState>, team: SavedTeam) -> Result<(), IpcError> {
    upsert_team_impl(state.inner(), &team)
}

/// Pure implementation for deleting a saved team preset by ID from SQLite.
pub fn delete_team_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_team(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting a saved team preset by ID.
#[tauri::command]
pub fn delete_team(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_team_impl(state.inner(), &id)
}

fn toa_floor_slot_id(tower: &str, floor: u8) -> Option<String> {
    if !(1..=4).contains(&floor) {
        return None;
    }
    let lower = tower.trim().to_ascii_lowercase();
    let prefix = if lower.contains("resonant") {
        "resonant"
    } else if lower.contains("echoing") {
        "echoing"
    } else if lower.contains("hazard") {
        "hazard"
    } else {
        return None;
    };
    Some(format!("{prefix}_f{floor}"))
}

fn build_toa_slot_resistances(state: &AppState) -> HashMap<String, Vec<Element>> {
    let mut map: HashMap<String, Vec<Element>> = HashMap::new();
    let active_floors = state
        .active_toa_floors()
        .map(|(floors, _)| floors)
        .unwrap_or_else(|_| state.dataset().toa_floors.clone());
    for floor_def in &active_floors {
        let Some(slot_id) = toa_floor_slot_id(&floor_def.tower, floor_def.floor) else {
            continue;
        };
        let high_elements: Vec<Element> = CANONICAL_ELEMENTS
            .iter()
            .copied()
            .filter(|element| {
                floor_def
                    .resistances
                    .get(element)
                    .copied()
                    .is_some_and(|res| res.is_finite() && res >= HIGH_RESISTANCE_THRESHOLD)
            })
            .collect();
        if !high_elements.is_empty() {
            map.insert(slot_id, high_elements);
        }
    }
    map
}

fn build_resonator_elements(state: &AppState) -> HashMap<String, Element> {
    state
        .dataset()
        .resonators
        .iter()
        .map(|res| (res.id.clone(), res.element))
        .collect()
}

pub(super) fn normalize_toa_vigor_plan(plan: ToaVigorPlan) -> ToaVigorPlan {
    let mut ordered_slot_ids: Vec<String> = Vec::with_capacity(plan.assignments.len());
    let mut by_slot: HashMap<String, ToaFloorAssignment> =
        HashMap::with_capacity(plan.assignments.len());

    for raw in plan.assignments {
        let slot_id = raw.slot_id.trim().to_string();
        if slot_id.is_empty() {
            continue;
        }
        let mut seen: HashSet<String> = HashSet::with_capacity(3);
        let mut resonator_ids: Vec<String> = Vec::with_capacity(3);
        for res_id in raw.resonator_ids {
            let trimmed = res_id.trim().to_string();
            if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
                continue;
            }
            resonator_ids.push(trimmed);
            if resonator_ids.len() == 3 {
                break;
            }
        }
        if resonator_ids.is_empty() {
            by_slot.remove(&slot_id);
            continue;
        }
        let team_id = raw
            .team_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        let expected_crests = raw.expected_crests.min(3);
        if !by_slot.contains_key(&slot_id) {
            ordered_slot_ids.push(slot_id.clone());
        }
        by_slot.insert(
            slot_id.clone(),
            ToaFloorAssignment {
                slot_id,
                team_id,
                resonator_ids,
                expected_crests,
            },
        );
    }

    let assignments = ordered_slot_ids
        .into_iter()
        .filter_map(|slot_id| by_slot.remove(&slot_id))
        .collect();

    ToaVigorPlan {
        include_extended_hazard: plan.include_extended_hazard,
        assignments,
    }
}

fn evaluate_toa_plan_with_dataset(state: &AppState, plan: ToaVigorPlan) -> ToaVigorPlanResponse {
    let resonator_elements = build_resonator_elements(state);
    let slot_resistances = build_toa_slot_resistances(state);
    let evaluation = evaluate_toa_vigor_plan(&plan, &resonator_elements, &slot_resistances);
    ToaVigorPlanResponse { plan, evaluation }
}

/// Pure implementation returning the persisted [`ToaVigorPlan`] and its live evaluation.
pub fn get_toa_vigor_plan_impl(state: &AppState) -> Result<ToaVigorPlanResponse, IpcError> {
    let plan = state.load_toa_vigor_plan()?;
    Ok(evaluate_toa_plan_with_dataset(state, plan))
}

/// Tauri command wrapper returning the persisted ToA Vigor plan and its evaluation.
#[tauri::command]
pub fn get_toa_vigor_plan(state: State<'_, AppState>) -> Result<ToaVigorPlanResponse, IpcError> {
    get_toa_vigor_plan_impl(state.inner())
}

/// Pure implementation normalizing, persisting, and evaluating a [`ToaVigorPlan`].
pub fn save_toa_vigor_plan_impl(
    state: &AppState,
    plan: ToaVigorPlan,
) -> Result<ToaVigorPlanResponse, IpcError> {
    let normalized = normalize_toa_vigor_plan(plan);
    state.save_toa_vigor_plan(&normalized)?;
    Ok(evaluate_toa_plan_with_dataset(state, normalized))
}

/// Tauri command wrapper saving a ToA Vigor plan to SQLite and returning its fresh evaluation.
#[tauri::command]
pub fn save_toa_vigor_plan(
    state: State<'_, AppState>,
    plan: ToaVigorPlan,
) -> Result<ToaVigorPlanResponse, IpcError> {
    save_toa_vigor_plan_impl(state.inner(), plan)
}

/// Validates and normalizes a [`SavedStageBuffPreset`] before persisting it.
pub fn validate_and_normalize_stage_buff_preset(
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    let id = preset.id.trim().to_string();
    if id.is_empty() {
        return Err(IpcError::invalid_input(
            "custom stage buff preset 'id' must not be empty",
        ));
    }

    let name = preset.name.trim().to_string();
    if name.is_empty() {
        return Err(IpcError::invalid_input(
            "custom stage buff preset 'name' must not be empty",
        ));
    }

    let raw_mode = preset.mode.trim();
    let mode = match raw_mode {
        "ToA" => "ToA".to_string(),
        "WhiWa" => "WhiWa".to_string(),
        _ => {
            return Err(IpcError::invalid_input(format!(
                "unsupported custom stage buff preset mode '{raw_mode}' (expected 'ToA' or 'WhiWa')"
            )));
        }
    };

    preset.buffs.validate()?;

    let patch_label = preset.patch_label.trim().to_string();
    let note = preset
        .note
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(SavedStageBuffPreset {
        id,
        name,
        mode,
        patch_label,
        note,
        buffs: preset.buffs,
    })
}

/// Pure implementation returning all persisted custom patch stage / WhiWa token buff presets.
pub fn list_custom_stage_buffs_impl(
    state: &AppState,
) -> Result<Vec<SavedStageBuffPreset>, IpcError> {
    state.load_custom_stage_buffs()
}

/// Tauri command wrapper returning all persisted custom patch stage / WhiWa token buff presets.
#[tauri::command]
pub fn list_custom_stage_buffs(
    state: State<'_, AppState>,
) -> Result<Vec<SavedStageBuffPreset>, IpcError> {
    list_custom_stage_buffs_impl(state.inner())
}

/// Pure implementation validating and upserting a [`SavedStageBuffPreset`].
pub fn upsert_custom_stage_buff_impl(
    state: &AppState,
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    let normalized = validate_and_normalize_stage_buff_preset(preset)?;
    state.modify_custom_stage_buffs(|presets| {
        if let Some(existing) = presets.iter_mut().find(|item| item.id == normalized.id) {
            *existing = normalized.clone();
        } else {
            presets.push(normalized.clone());
        }
        (true, ())
    })?;
    Ok(normalized)
}

/// Tauri command wrapper validating and upserting a custom patch stage / WhiWa token buff preset.
#[tauri::command]
pub fn upsert_custom_stage_buff(
    state: State<'_, AppState>,
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    upsert_custom_stage_buff_impl(state.inner(), preset)
}

/// Pure implementation deleting a persisted custom stage buff preset by ID.
pub fn delete_custom_stage_buff_impl(state: &AppState, preset_id: &str) -> Result<bool, IpcError> {
    let target = preset_id.trim();
    if target.is_empty() {
        return Ok(false);
    }
    state.modify_custom_stage_buffs(|presets| {
        let before = presets.len();
        presets.retain(|item| item.id != target);
        let removed = presets.len() != before;
        (removed, removed)
    })
}

/// Tauri command wrapper deleting a persisted custom stage buff preset by ID.
#[tauri::command(rename_all = "snake_case")]
pub fn delete_custom_stage_buff(
    state: State<'_, AppState>,
    preset_id: String,
) -> Result<bool, IpcError> {
    delete_custom_stage_buff_impl(state.inner(), &preset_id)
}

// ============================================================================
// Lot 15.1 — 0-Touch Passive Resonator & Weapon Scanner + Community Roster Importer
// ============================================================================

/// Result returned after a one-shot or Watch & Scan Resonator/Weapon OCR capture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RosterScanResult {
    /// Parsed Resonator/Weapon fields from OCR.
    pub scanned: ScannedRosterItem,
    /// Persisted [`SavedResonatorBuild`] if a target Resonator was resolved and saved.
    pub saved_build: Option<SavedResonatorBuild>,
    /// `true` when SQLite was updated with a new or modified build.
    pub updated: bool,
}

/// Visual & OCR diagnostic snapshot for the Character Menu Resonator/Weapon panel ROI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RosterCaptureDiagnosticsResult {
    /// Active capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// Active HUD calibration profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Captured full frame width in pixels.
    pub frame_width: u32,
    /// Captured full frame height in pixels.
    pub frame_height: u32,
    /// Mean Rec.709 frame luminance across `[0.0..=255.0]` (`< 3.0` indicates a black frame).
    pub mean_luma: f64,
    /// `true` when `mean_luma < 3.0` (e.g., DX12 exclusive fullscreen or blocked capture).
    pub looks_black: bool,
    /// Active normalized ROI used to crop `resonator_panel`.
    pub resonator_roi: NormalizedRect,
    /// PNG data URL (`data:image/png;base64,...`) of the raw `resonator_panel` ROI crop.
    pub raw_crop_png_base64: String,
    /// PNG data URL (`data:image/png;base64,...`) of the inverted dark-on-white preprocessed crop.
    pub preprocessed_png_base64: String,
    /// Raw OCR text produced during dual-pass analysis, if available.
    pub raw_ocr_text: Option<String>,
    /// Parsed [`ScannedRosterItem`], if OCR succeeded.
    pub parsed: Option<ScannedRosterItem>,
}

/// Summary returned after importing a full community roster JSON payload into SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportCommunityRosterSummary {
    /// Auto-detected input schema label.
    pub source_format: String,
    /// Number of valid Echoes persisted to SQLite.
    pub echoes_imported: usize,
    /// Number of Resonator builds persisted to SQLite.
    pub builds_imported: usize,
    /// Individual Echoes skipped due to parsing or validation failures.
    pub skipped_echoes: Vec<ImportItemIssue>,
    /// Individual characters skipped (unrecognized Resonator or invalid object).
    pub skipped_characters: Vec<ImportItemIssue>,
    /// Saved Resonator builds persisted to SQLite.
    pub builds: Vec<SavedResonatorBuild>,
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
    if item.forte_levels.is_some() {
        score += 20;
    }
    if item.forte_bonus_nodes_unlocked.is_some() {
        score += 10;
    }
    if let Some(ref stats) = item.overview_stats {
        let stat_bonus = isize::try_from(stats.count().saturating_mul(5)).unwrap_or(0);
        score += stat_bonus;
    }
    let warning_penalty =
        isize::try_from(item.warnings.len().saturating_mul(2)).unwrap_or(isize::MAX);
    score.saturating_sub(warning_penalty)
}

#[allow(clippy::too_many_arguments)]
fn scan_roster_panel_dual_pass_with_preprocessed(
    w: u32,
    h: u32,
    rgba: &[u8],
    preprocessed: &Frame,
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
    rover_nickname: Option<&str>,
    weapon_rarity_hint: Option<u8>,
) -> Result<ScannedRosterItem, IpcError> {
    let pass1_ocr = ocr.read_text(preprocessed);
    let pass1_parsed = match &pass1_ocr {
        Ok(text) => Some(parse_roster_screen_ocr_with_options(
            text,
            dataset,
            rover_nickname,
            weapon_rarity_hint,
        )),
        Err(_) => None,
    };

    if let Some(Ok(item1)) = &pass1_parsed {
        let has_entity = item1.resonator_id.is_some() || item1.weapon_id.is_some();
        let has_detail = item1.resonator_level.is_some()
            || item1.weapon_level.is_some()
            || item1.weapon_rank.is_some()
            || item1.sequence.is_some();
        if has_entity && has_detail && item1.warnings.is_empty() {
            return Ok(item1.clone());
        }
    }

    let raw_crop = Frame::try_new(timestamp_ms, w, h, rgba.to_vec())?;
    let pass2_ocr = ocr.read_text(&raw_crop);
    let pass2_parsed = match &pass2_ocr {
        Ok(text) => Some(parse_roster_screen_ocr_with_options(
            text,
            dataset,
            rover_nickname,
            weapon_rarity_hint,
        )),
        Err(_) => None,
    };

    match (pass1_parsed, pass2_parsed) {
        (Some(Ok(i1)), Some(Ok(i2))) => {
            if score_scanned_roster(&i1) >= score_scanned_roster(&i2) {
                Ok(i1)
            } else {
                Ok(i2)
            }
        }
        (Some(Ok(i1)), _) => Ok(i1),
        (_, Some(Ok(i2))) => Ok(i2),
        (Some(Err(parse_err)), _) => Err(IpcError::from(parse_err)),
        (_, Some(Err(parse_err))) => Err(IpcError::from(parse_err)),
        (None, None) => match pass1_ocr {
            Err(ocr_err) => Err(IpcError::from(ocr_err)),
            Ok(_) => match pass2_ocr {
                Err(ocr_err) => Err(IpcError::from(ocr_err)),
                Ok(_) => Err(IpcError::new(
                    "OCR_FAILED",
                    "roster panel OCR returned no readable text",
                )),
            },
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_roster_panel_dual_pass(
    w: u32,
    h: u32,
    rgba: &[u8],
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
    rover_nickname: Option<&str>,
    weapon_rarity_hint: Option<u8>,
) -> Result<ScannedRosterItem, IpcError> {
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, rgba, 16, timestamp_ms)?;
    scan_roster_panel_dual_pass_with_preprocessed(
        w,
        h,
        rgba,
        &preprocessed,
        timestamp_ms,
        ocr,
        dataset,
        rover_nickname,
        weapon_rarity_hint,
    )
}

pub(super) fn scan_frame_for_roster_with_mask(
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: &dyn OcrEngine,
    dataset: &StaticDataset,
    rover_nickname: Option<&str>,
) -> Result<(ScannedRosterItem, Option<[bool; 5]>), IpcError> {
    // Fast (<1ms) sidebar CV detectors run BEFORE panel OCR so Resonance Chain and Forte screens
    // are never hijacked by overlapping background text or wasted OCR passes.
    if let Some(seq) = detect_resonance_chain_sequence(frame) {
        return Ok((
            ScannedRosterItem {
                source_screen: "resonator_chain".to_string(),
                resonator_id: None,
                resonator_name: None,
                resonator_level: None,
                sequence: Some(seq),
                weapon_id: None,
                weapon_name: None,
                weapon_level: None,
                weapon_rank: None,
                forte_levels: None,
                forte_bonus_nodes_unlocked: None,
                overview_stats: None,
                warnings: Vec::new(),
                raw_ocr_text: None,
            },
            None,
        ));
    }

    if let Some((bonus_nodes_unlocked, _)) = detect_forte_bonus_nodes(frame) {
        if let Some(forte) = extract_forte_screen_with_ocr(frame, ocr) {
            let any_skill_parsed = forte.parsed_skill_mask.iter().any(|&ok| ok);
            return Ok((
                ScannedRosterItem {
                    source_screen: "resonator_forte".to_string(),
                    resonator_id: None,
                    resonator_name: None,
                    resonator_level: None,
                    sequence: None,
                    weapon_id: None,
                    weapon_name: None,
                    weapon_level: None,
                    weapon_rank: None,
                    forte_levels: any_skill_parsed.then_some(forte.skill_levels),
                    forte_bonus_nodes_unlocked: Some(forte.bonus_nodes_unlocked),
                    overview_stats: None,
                    warnings: Vec::new(),
                    raw_ocr_text: None,
                },
                any_skill_parsed.then_some(forte.parsed_skill_mask),
            ));
        }
        return Ok((
            ScannedRosterItem {
                source_screen: "resonator_forte".to_string(),
                resonator_id: None,
                resonator_name: None,
                resonator_level: None,
                sequence: None,
                weapon_id: None,
                weapon_name: None,
                weapon_level: None,
                weapon_rank: None,
                forte_levels: None,
                forte_bonus_nodes_unlocked: Some(bonus_nodes_unlocked),
                overview_stats: None,
                warnings: Vec::new(),
                raw_ocr_text: None,
            },
            None,
        ));
    }

    let left_rarity_hint = classify_weapon_header_rarity(frame, false);
    let (lw, lh, lrgba) = crop_roi_rgba(frame, profile.resonator_panel)?;
    let left_result = scan_roster_panel_dual_pass(
        lw,
        lh,
        &lrgba,
        frame.timestamp_ms,
        ocr,
        dataset,
        rover_nickname,
        left_rarity_hint,
    );

    if let Ok(ref left_item) = left_result {
        if left_item.resonator_id.is_some() || left_item.weapon_id.is_some() {
            return Ok((left_item.clone(), None));
        }
    }

    // Fallback: try right-side Backpack → Weapons detail panel (`echo_details_panel`).
    let right_rarity_hint = classify_weapon_header_rarity(frame, true);
    let (rw, rh, rrgba) = crop_roi_rgba(frame, profile.echo_details_panel)?;
    let right_result = scan_roster_panel_dual_pass(
        rw,
        rh,
        &rrgba,
        frame.timestamp_ms,
        ocr,
        dataset,
        rover_nickname,
        right_rarity_hint,
    );

    match (left_result, right_result) {
        (_, Ok(mut right_item))
            if right_item.resonator_id.is_some() || right_item.weapon_id.is_some() =>
        {
            if right_item.weapon_id.is_some() && right_item.source_screen == "resonator_weapon" {
                right_item.source_screen = "backpack_weapon".to_string();
            }
            if right_item.source_screen == "backpack_weapon" && right_item.resonator_id.is_none() {
                let known_resonator_names: Vec<&str> =
                    dataset.resonators.iter().map(|r| r.name.as_str()).collect();
                if let Some(matched_name) =
                    recover_backpack_equipped_by_from_gold_strip(frame, ocr, &known_resonator_names)
                {
                    if let Some(res) = dataset
                        .resonators
                        .iter()
                        .find(|r| r.name.eq_ignore_ascii_case(&matched_name))
                    {
                        right_item.resonator_id = Some(res.id.clone());
                        right_item.resonator_name = Some(res.name.clone());
                    }
                }
            }
            Ok((right_item, None))
        }
        (Ok(left_item), _)
            if left_item.source_screen == "resonator_chain" && left_item.sequence.is_some() =>
        {
            Ok((left_item, None))
        }
        (Ok(left_item), _) => Ok((left_item, None)),
        (Err(_), Ok(right_item)) => Ok((right_item, None)),
        (Err(left_err), Err(_)) => Err(left_err),
    }
}

/// Merges a [`ScannedRosterItem`] into the player's SQLite `resonator_builds` table while
/// enforcing right-sidebar portrait strip character-switch protection across non-Overview tabs.
///
/// - Never fabricates a default weapon when scanning an Overview screen (`weapon_id: None`,
///   `weapon_level: 1`, `weapon_rank: 0` on brand-new builds).
/// - Saves `(resonator_id, sidebar_fp)` on Overview scans and verifies `sidebar_fp` on Weapon,
///   Forte, and Resonance Chain tabs; if a character switch is detected, clears
///   `last_scanned_resonator_id`, appends [`SIDEBAR_SWITCH_WARNING_FR`] to `scanned.warnings`,
///   and returns `Ok((None, true))` without corrupting the previously scanned Resonator.
pub(super) fn merge_scanned_roster_into_build_with_sidebar(
    state: &AppState,
    scanned: &mut ScannedRosterItem,
    fallback_resonator_id: Option<&str>,
    forte_parsed_mask: Option<[bool; 5]>,
    sidebar_fp: Option<[u8; 64]>,
    portrait_sig: Option<SidebarPortraitSignature>,
) -> Result<(Option<SavedResonatorBuild>, bool), IpcError> {
    let dataset = state.dataset();
    let has_resonator_fields = scanned.resonator_level.is_some()
        || scanned.sequence.is_some()
        || scanned.forte_levels.is_some()
        || scanned.forte_bonus_nodes_unlocked.is_some();
    let has_actionable_data = scanned.resonator_id.is_some()
        || scanned.weapon_id.is_some()
        || scanned.weapon_level.is_some()
        || scanned.weapon_rank.is_some()
        || has_resonator_fields;

    if !has_actionable_data {
        return Ok((None, false));
    }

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
        .filter(|wid| !wid.is_empty() && dataset.weapon(wid).is_some());

    // Enforce weapon-type compatibility even when `direct_resonator_id` is `Some` (e.g., garbled
    // `Equipped by` OCR mis-linking a Rectifier to a Broadblade Resonator).
    let mut effective_weapon_id = valid_weapon_id;
    let mut weapon_rejected_incompatible = false;
    if let (Some(ref direct_id), Some(wid)) = (&direct_resonator_id, valid_weapon_id) {
        if !resonator_weapon_type_compatible(direct_id, wid, dataset) {
            weapon_rejected_incompatible = true;
            effective_weapon_id = None;
            if !has_resonator_fields {
                return Ok((None, false));
            }
        }
    }

    if let Some(ref id) = direct_resonator_id {
        let is_overview = scanned.source_screen == "resonator_overview";
        let fp_to_store = is_overview.then_some(sidebar_fp).flatten();
        let _ = state.set_last_scanned_resonator_with_sidebar(Some(id.clone()), fp_to_store);
        if is_overview {
            if let Some(sig) = portrait_sig {
                let _ = state.remember_sidebar_portrait(id, sig);
            }
        }
    }

    let resolved_resonator_id = if let Some(direct_id) = direct_resonator_id {
        Some(direct_id)
    } else if scanned.source_screen == "backpack_weapon" {
        // Unequipped Backpack Weapon screen without `Equipped by <Resonator>`: never associate
        // with `last_scanned_resonator_id` or fallback to avoid overwriting a Resonator's weapon.
        None
    } else {
        let (mut cand1_raw, invalidated_by_switch) =
            state.last_scanned_resonator_for_sidebar(sidebar_fp.as_ref())?;
        if invalidated_by_switch {
            // Try cross-tab right-sidebar portrait auto-learning before refusing the switch.
            let matched_id = portrait_sig
                .as_ref()
                .and_then(|sig| state.match_sidebar_portrait(sig).ok().flatten())
                .filter(|id| dataset.resonator(id).is_some());
            if let Some(learned_id) = matched_id {
                let _ = state
                    .set_last_scanned_resonator_with_sidebar(Some(learned_id.clone()), sidebar_fp);
                cand1_raw = Some(learned_id);
            } else {
                if !scanned
                    .warnings
                    .iter()
                    .any(|w| w == SIDEBAR_SWITCH_WARNING_FR)
                {
                    scanned.warnings.push(SIDEBAR_SWITCH_WARNING_FR.to_string());
                }
                return Ok((None, true));
            }
        } else if cand1_raw.is_none() {
            if let Some(learned_id) = portrait_sig
                .as_ref()
                .and_then(|sig| state.match_sidebar_portrait(sig).ok().flatten())
                .filter(|id| dataset.resonator(id).is_some())
            {
                let _ = state
                    .set_last_scanned_resonator_with_sidebar(Some(learned_id.clone()), sidebar_fp);
                cand1_raw = Some(learned_id);
            }
        }

        let cand1 = cand1_raw
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty() && dataset.resonator(id).is_some());
        let cand2 = fallback_resonator_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && dataset.resonator(id).is_some())
            .map(str::to_string);

        if let Some(wid) = effective_weapon_id {
            cand1
                .filter(|cand| resonator_weapon_type_compatible(cand, wid, dataset))
                .or_else(|| {
                    cand2.filter(|cand| resonator_weapon_type_compatible(cand, wid, dataset))
                })
        } else {
            cand1.or(cand2)
        }
    };

    let Some(target_resonator_id) = resolved_resonator_id else {
        return Ok((None, false));
    };

    // Final compatibility guard on `(target_resonator_id, effective_weapon_id)`.
    if let Some(wid) = effective_weapon_id {
        if !resonator_weapon_type_compatible(&target_resonator_id, wid, dataset) {
            weapon_rejected_incompatible = true;
            effective_weapon_id = None;
        }
    }

    let repo = state.lock_repo()?;
    let existing = repo
        .list_resonator_builds()?
        .into_iter()
        .find(|b| b.resonator_id == target_resonator_id);
    let had_existing = existing.is_some();

    let mut build = match existing {
        Some(mut prev) => {
            if let Some(level) = scanned.resonator_level {
                prev.level = level.clamp(1, 90);
            }
            if let Some(seq) = scanned.sequence {
                prev.sequence_node = seq.min(6);
            }
            if !weapon_rejected_incompatible {
                if let Some(weapon_id) = effective_weapon_id {
                    prev.weapon_id = Some(weapon_id.to_string());
                    if prev.weapon_rank == 0 {
                        prev.weapon_rank = 1;
                    }
                }
                if prev.weapon_id.is_some() {
                    if let Some(wlv) = scanned.weapon_level {
                        prev.weapon_level = wlv.clamp(1, 90);
                    }
                    if let Some(rank) = scanned.weapon_rank {
                        prev.weapon_rank = rank.clamp(1, 5);
                    }
                }
            }
            if let Some(levels) = scanned.forte_levels {
                for (idx, &lv) in levels.iter().enumerate() {
                    if forte_parsed_mask.is_none_or(|mask| mask[idx]) {
                        prev.forte_levels[idx] = lv.clamp(1, 10);
                    }
                }
            }
            if let Some(nodes) = scanned.forte_bonus_nodes_unlocked {
                prev.forte_bonus_nodes_unlocked = nodes.min(10);
            }
            prev.updated_at = String::new();
            prev
        }
        None => {
            let (weapon_id, weapon_level, weapon_rank) = if let Some(wid) = effective_weapon_id {
                (
                    Some(wid.to_string()),
                    scanned.weapon_level.unwrap_or(90).clamp(1, 90),
                    scanned.weapon_rank.unwrap_or(1).clamp(1, 5),
                )
            } else {
                (None, 1, 0)
            };
            let forte_levels = scanned.forte_levels.map_or([1, 1, 1, 1, 1], |levels| {
                let mut out = [1u8; 5];
                for (idx, &lv) in levels.iter().enumerate() {
                    if forte_parsed_mask.is_none_or(|mask| mask[idx]) {
                        out[idx] = lv.clamp(1, 10);
                    }
                }
                out
            });
            let forte_bonus_nodes_unlocked =
                scanned.forte_bonus_nodes_unlocked.unwrap_or(0).min(10);
            SavedResonatorBuild {
                id: format!("build-{target_resonator_id}"),
                resonator_id: target_resonator_id,
                level: scanned.resonator_level.unwrap_or(90).clamp(1, 90),
                sequence_node: scanned.sequence.unwrap_or(0).min(6),
                weapon_id,
                weapon_level,
                weapon_rank,
                forte_levels,
                forte_bonus_nodes_unlocked,
                updated_at: String::new(),
            }
        }
    };

    repo.upsert_resonator_build(&build)?;

    let should_sync_weapon = effective_weapon_id.is_some()
        || (had_existing
            && !weapon_rejected_incompatible
            && (scanned.weapon_level.is_some() || scanned.weapon_rank.is_some()));
    if should_sync_weapon
        && build
            .weapon_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|wid| !wid.is_empty() && dataset.weapon(wid).is_some())
    {
        let _ = repo.sync_owned_weapon_for_build(&build)?;
    }

    if let Some(persisted) = repo
        .list_resonator_builds()?
        .into_iter()
        .find(|b| b.id == build.id)
    {
        build = persisted;
    }

    Ok((Some(build), false))
}

/// Merges a [`ScannedRosterItem`] into the player's SQLite `resonator_builds` table, optionally
/// restricting Forte skill-level updates to slots where `forte_parsed_mask[i] == true`.
///
/// Delegates to [`merge_scanned_roster_into_build_with_sidebar`] with `sidebar_fp = None`.
pub fn merge_scanned_roster_into_build_with_mask(
    state: &AppState,
    scanned: &ScannedRosterItem,
    fallback_resonator_id: Option<&str>,
    forte_parsed_mask: Option<[bool; 5]>,
) -> Result<Option<SavedResonatorBuild>, IpcError> {
    let mut cloned = scanned.clone();
    merge_scanned_roster_into_build_with_sidebar(
        state,
        &mut cloned,
        fallback_resonator_id,
        forte_parsed_mask,
        None,
        None,
    )
    .map(|(build, _)| build)
}

/// Merges a [`ScannedRosterItem`] into the player's SQLite `resonator_builds` table.
///
/// Delegates to [`merge_scanned_roster_into_build_with_mask`] with `forte_parsed_mask = None`.
pub fn merge_scanned_roster_into_build(
    state: &AppState,
    scanned: &ScannedRosterItem,
    fallback_resonator_id: Option<&str>,
) -> Result<Option<SavedResonatorBuild>, IpcError> {
    merge_scanned_roster_into_build_with_mask(state, scanned, fallback_resonator_id, None)
}

pub(super) fn build_roster_scan_toast(
    source: &str,
    dataset: &StaticDataset,
    result: Result<&RosterScanResult, &IpcError>,
    is_duplicate: bool,
) -> EchoScanToastPayload {
    match result {
        Err(err) => EchoScanToastPayload {
            source: source.to_string(),
            status: "error".to_string(),
            title: "Scan Perso / Arme — Erreur".to_string(),
            detail: format!("{}: {}", err.code, err.message),
            echo_name: None,
            substat_count: 0,
            saved_count: 0,
            duplicate_count: 0,
        },
        Ok(scan) => {
            if is_duplicate {
                let title = scan
                    .scanned
                    .resonator_name
                    .clone()
                    .or_else(|| scan.scanned.weapon_name.clone())
                    .or_else(|| {
                        (scan.scanned.source_screen == "resonator_chain")
                            .then_some(scan.scanned.sequence)
                            .flatten()
                            .map(|seq| format!("Chaîne de résonance S{seq}"))
                    })
                    .or_else(|| {
                        (scan.scanned.source_screen == "resonator_forte").then(|| {
                            scan.scanned
                                .forte_levels
                                .map(|[a, b, c, d, e]| format!("Forte {a}/{b}/{c}/{d}/{e}"))
                                .unwrap_or_else(|| "Forte".to_string())
                        })
                    })
                    .unwrap_or_else(|| "Scan Perso / Arme".to_string());
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "duplicate".to_string(),
                    title,
                    detail: "↺ Déjà synchronisé dans le Roster".to_string(),
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 0,
                    duplicate_count: 1,
                };
            }

            if let Some(ref build) = scan.saved_build {
                let res_name = dataset
                    .resonator(&build.resonator_id)
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| build.resonator_id.clone());
                let (status, detail) = if scan.scanned.source_screen == "resonator_forte" {
                    if scan.scanned.forte_levels.is_none() {
                        (
                            "partial",
                            format!(
                                "{}/10 nœuds · {FORTE_LEVELS_UNREAD_WARNING_FR}",
                                build.forte_bonus_nodes_unlocked
                            ),
                        )
                    } else {
                        let [a, b, c, d, e] = build.forte_levels;
                        (
                            "saved",
                            format!(
                                "Forte {a}/{b}/{c}/{d}/{e} · {}/10 nœuds · enregistré",
                                build.forte_bonus_nodes_unlocked
                            ),
                        )
                    }
                } else {
                    let weapon_label = build
                        .weapon_id
                        .as_deref()
                        .and_then(|wid| dataset.weapon(wid))
                        .map(|w| {
                            format!(
                                " · {} Lv.{} R{}",
                                w.name, build.weapon_level, build.weapon_rank
                            )
                        })
                        .unwrap_or_default();
                    (
                        "saved",
                        format!(
                            "Lv.{} · S{}{weapon_label} · enregistré",
                            build.level, build.sequence_node
                        ),
                    )
                };
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: status.to_string(),
                    title: res_name,
                    detail,
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 1,
                    duplicate_count: 0,
                };
            }

            if scan
                .scanned
                .warnings
                .iter()
                .any(|w| w == SIDEBAR_SWITCH_WARNING_FR)
            {
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "partial".to_string(),
                    title: "Changement de perso détecté".to_string(),
                    detail: SIDEBAR_SWITCH_WARNING_FR.to_string(),
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 0,
                    duplicate_count: 0,
                };
            }

            if let Some(ref weapon_name) = scan.scanned.weapon_name {
                let level_suffix = scan
                    .scanned
                    .weapon_level
                    .map(|wlv| format!(" Lv.{wlv}"))
                    .unwrap_or_default();
                let rank_suffix = scan
                    .scanned
                    .weapon_rank
                    .map(|r| format!(" R{r}"))
                    .unwrap_or_default();
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "partial".to_string(),
                    title: format!("{weapon_name}{level_suffix}{rank_suffix}"),
                    detail:
                        "Arme détectée — scannez d'abord l'Aperçu du Résonateur compatible pour l'associer"
                            .to_string(),
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 0,
                    duplicate_count: 0,
                };
            }

            if scan.scanned.source_screen == "resonator_chain" {
                if let Some(seq) = scan.scanned.sequence {
                    return EchoScanToastPayload {
                        source: source.to_string(),
                        status: "partial".to_string(),
                        title: format!("Chaîne de résonance S{seq}"),
                        detail: "Scannez d'abord l'Aperçu du Résonateur pour associer sa séquence"
                            .to_string(),
                        echo_name: None,
                        substat_count: 0,
                        saved_count: 0,
                        duplicate_count: 0,
                    };
                }
            }

            if scan.scanned.source_screen == "resonator_forte"
                && (scan.scanned.forte_levels.is_some()
                    || scan.scanned.forte_bonus_nodes_unlocked.is_some())
            {
                let levels_label = scan
                    .scanned
                    .forte_levels
                    .map(|[a, b, c, d, e]| format!("Forte {a}/{b}/{c}/{d}/{e}"))
                    .unwrap_or_else(|| "Forte".to_string());
                let nodes_suffix = scan
                    .scanned
                    .forte_bonus_nodes_unlocked
                    .map(|n| format!(" · {n}/10 nœuds"))
                    .unwrap_or_default();
                let detail = if scan.scanned.forte_levels.is_none() {
                    FORTE_LEVELS_UNREAD_WARNING_FR.to_string()
                } else {
                    "Scannez d'abord l'Aperçu du Résonateur pour associer ses aptitudes Forte"
                        .to_string()
                };
                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "partial".to_string(),
                    title: format!("{levels_label}{nodes_suffix}"),
                    detail,
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 0,
                    duplicate_count: 0,
                };
            }

            let detail = scan.scanned.warnings.first().cloned().unwrap_or_else(|| {
                "Aucun Résonateur ou Arme détecté dans la zone capturée".to_string()
            });
            EchoScanToastPayload {
                source: source.to_string(),
                status: "error".to_string(),
                title: "Scan Perso / Arme".to_string(),
                detail,
                echo_name: None,
                substat_count: 0,
                saved_count: 0,
                duplicate_count: 0,
            }
        }
    }
}

fn roster_scan_signature(
    scanned: &ScannedRosterItem,
    effective_resonator_id: Option<&str>,
) -> String {
    format!(
        "{}|{}|{:?}|{:?}|{}|{:?}|{:?}|{:?}|{:?}",
        scanned.source_screen,
        effective_resonator_id.unwrap_or(""),
        scanned.resonator_level,
        scanned.sequence,
        scanned.weapon_id.as_deref().unwrap_or(""),
        scanned.weapon_level,
        scanned.weapon_rank,
        scanned.forte_levels,
        scanned.forte_bonus_nodes_unlocked,
    )
}

/// Pure testable helper capturing one frame, running dual-pass OCR on `resonator_panel`
/// (with fallback to right-side `echo_details_panel` for Backpack → Weapons), and merging
/// the detected Resonator/Weapon into SQLite.
pub fn scan_screen_roster_with_sources(
    state: &AppState,
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
    active_resonator_id: Option<&str>,
) -> Result<RosterScanResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let rover_nickname = state
        .load_capture_settings()
        .ok()
        .and_then(|s| s.rover_nickname);
    let (mut scanned, forte_mask) = scan_frame_for_roster_with_mask(
        &frame,
        profile,
        ocr,
        state.dataset(),
        rover_nickname.as_deref(),
    )?;
    let sidebar_fp = compute_right_sidebar_fingerprint(&frame);
    let portrait_sig = extract_selected_sidebar_portrait_signature(&frame);
    let (saved_build, _) = merge_scanned_roster_into_build_with_sidebar(
        state,
        &mut scanned,
        active_resonator_id,
        forte_mask,
        sidebar_fp,
        portrait_sig,
    )?;
    let updated = saved_build.is_some();

    Ok(RosterScanResult {
        scanned,
        saved_build,
        updated,
    })
}

/// Captures a single screen frame using persisted capture settings and merges detected
/// Resonator/Weapon info into SQLite.
pub fn scan_screen_roster_once_impl(
    state: &AppState,
    active_resonator_id: Option<&str>,
) -> Result<RosterScanResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    scan_screen_roster_with_sources(
        state,
        frame_source.as_mut(),
        ocr.as_ref(),
        &profile,
        active_resonator_id,
    )
}

/// Tauri command wrapper capturing and parsing the currently visible Resonator or Weapon screen,
/// persisting into SQLite, and emitting `"scanner://roster-detected"` + `"scanner://echo-toast"`.
#[tauri::command(rename_all = "snake_case")]
pub fn scan_screen_roster_once(
    state: State<'_, AppState>,
    app: AppHandle,
    active_resonator_id: Option<String>,
) -> Result<RosterScanResult, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    match scan_screen_roster_once_impl(state.inner(), active_resonator_id.as_deref()) {
        Ok(result) => {
            let toast = build_roster_scan_toast("roster_scan", state.dataset(), Ok(&result), false);
            emit_echo_scan_toast(&app, &toast);
            if result.saved_build.is_some() {
                let _ = app.emit_to("dashboard", SCANNER_ROSTER_DETECTED_EVENT, &result);
            }
            Ok(result)
        }
        Err(err) => {
            let toast = build_roster_scan_toast("roster_scan", state.dataset(), Err(&err), false);
            emit_echo_scan_toast(&app, &toast);
            Err(err)
        }
    }
}

/// Pure testable implementation of 1-click visual & OCR Resonator panel capture diagnostics.
pub fn test_roster_capture_diagnostics_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
    dataset: &StaticDataset,
) -> Result<RosterCaptureDiagnosticsResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let profile = resolved_hud_profile(settings);
    let resonator_roi = profile.resonator_panel;
    let mean_luma = compute_frame_mean_brightness(&frame);
    let looks_black = mean_luma < 3.0;

    let (crop_w, crop_h, crop_rgba) = crop_roi_rgba(&frame, resonator_roi)?;
    let preprocessed =
        preprocess_dark_panel_for_ocr(crop_w, crop_h, &crop_rgba, 16, frame.timestamp_ms)?;

    let raw_crop_png_base64 =
        encode_rgba_preview_png_data_url(crop_w, crop_h, &crop_rgba, ECHO_DIAG_PREVIEW_MAX_DIM)?;
    let preprocessed_png_base64 = encode_rgba_preview_png_data_url(
        preprocessed.width(),
        preprocessed.height(),
        preprocessed.rgba(),
        ECHO_DIAG_PREVIEW_MAX_DIM,
    )?;

    let (raw_ocr_text, parsed) = match ocr {
        Some(engine) => match scan_roster_panel_dual_pass_with_preprocessed(
            crop_w,
            crop_h,
            &crop_rgba,
            &preprocessed,
            frame.timestamp_ms,
            engine,
            dataset,
            settings.rover_nickname.as_deref(),
            classify_weapon_header_rarity(&frame, false),
        ) {
            Ok(item) => {
                let raw = item
                    .raw_ocr_text
                    .clone()
                    .filter(|text| !text.trim().is_empty());
                (raw, Some(item))
            }
            Err(_) => (None, None),
        },
        None => (None, None),
    };

    Ok(RosterCaptureDiagnosticsResult {
        capture_target: settings.capture_target.clone(),
        hud_profile: settings.hud_profile.clone(),
        frame_width: frame.width(),
        frame_height: frame.height(),
        mean_luma,
        looks_black,
        resonator_roi,
        raw_crop_png_base64,
        preprocessed_png_base64,
        raw_ocr_text,
        parsed,
    })
}

/// Captures a single frame using persisted capture settings and returns brightness,
/// `resonator_panel` raw/preprocessed PNG previews, raw OCR text, and parsed Roster item.
pub fn test_roster_capture_diagnostics_impl(
    state: &AppState,
) -> Result<RosterCaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_roster_capture_diagnostics_with_sources(
        frame_source.as_mut(),
        ocr.as_deref(),
        &settings,
        state.dataset(),
    )
}

/// Tauri command wrapper running 1-click visual & OCR Resonator panel capture diagnostics.
#[tauri::command]
pub fn test_roster_capture_diagnostics(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RosterCaptureDiagnosticsResult, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    test_roster_capture_diagnostics_impl(state.inner())
}

/// Starts a passive 4 Hz watch-and-scan worker monitoring the Character Menu (`resonator_panel`)
/// and right-side Backpack Weapons (`echo_details_panel`) ROIs.
///
/// Remembers `last_resonator_id` across Overview → Weapon tab transitions so manually browsing
/// a Resonator's Overview then Weapon tab automatically records level, sequence, weapon, and rank
/// in SQLite. Reuses the single shared scanner slot (`try_reserve_scanner_stop`).
#[tauri::command]
pub fn start_watch_and_scan_roster(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let profile = resolved_hud_profile(&capture_settings);

    let Some(stop_flag) = state.try_reserve_scanner_stop_for("roster")? else {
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
        .name("wuwa-watch-scan-roster".to_string())
        .spawn(move || {
            let _capture_guard = capture_guard;
            let mut prev_frame: Option<Frame> = None;
            let mut pending_stable_scan = false;
            let mut seen_signatures: HashSet<String> = HashSet::new();
            let mut last_screen_signature: Option<String> = None;

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        let left_change =
                            detect_frame_change(prev, &curr_frame, profile.resonator_panel)
                                .unwrap_or(0.0);
                        let right_change =
                            detect_frame_change(prev, &curr_frame, profile.echo_details_panel)
                                .unwrap_or(0.0);
                        let sidebar_change =
                            detect_frame_change(prev, &curr_frame, RIGHT_SIDEBAR_PORTRAIT_ROI)
                                .unwrap_or(0.0);
                        let max_change = left_change.max(right_change).max(sidebar_change);

                        if max_change > WATCH_SCAN_CHANGE_THRESHOLD {
                            pending_stable_scan = true;
                        } else if pending_stable_scan {
                            pending_stable_scan = false;
                            if compute_frame_mean_brightness(&curr_frame) < 3.0 {
                                prev_frame = Some(curr_frame);
                                thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                continue;
                            }

                            if let Some(app_state) = worker_app.try_state::<AppState>() {
                                let rover_nickname = app_state
                                    .load_capture_settings()
                                    .ok()
                                    .and_then(|s| s.rover_nickname);
                                if let Ok((mut scanned, forte_mask)) =
                                    scan_frame_for_roster_with_mask(
                                        &curr_frame,
                                        &profile,
                                        ocr.as_ref(),
                                        app_state.dataset(),
                                        rover_nickname.as_deref(),
                                    )
                                {
                                    let sidebar_fp = compute_right_sidebar_fingerprint(&curr_frame);
                                    let portrait_sig =
                                        extract_selected_sidebar_portrait_signature(&curr_frame);
                                    let mut invalidated_by_switch = false;
                                    let last_resonator_id = if let Some(valid_id) =
                                        scanned.resonator_id.as_deref().map(str::trim).filter(
                                            |id| {
                                                !id.is_empty()
                                                    && app_state.dataset().resonator(id).is_some()
                                            },
                                        ) {
                                        let id_owned = valid_id.to_string();
                                        let is_overview =
                                            scanned.source_screen == "resonator_overview";
                                        let fp_to_store =
                                            is_overview.then_some(sidebar_fp).flatten();
                                        let _ = app_state.set_last_scanned_resonator_with_sidebar(
                                            Some(id_owned.clone()),
                                            fp_to_store,
                                        );
                                        if is_overview {
                                            if let Some(sig) = portrait_sig {
                                                let _ = app_state
                                                    .remember_sidebar_portrait(&id_owned, sig);
                                            }
                                        }
                                        Some(id_owned)
                                    } else if scanned.source_screen != "backpack_weapon" {
                                        match app_state
                                            .last_scanned_resonator_for_sidebar(sidebar_fp.as_ref())
                                        {
                                            Ok((id, switched)) => {
                                                if switched || id.is_none() {
                                                    let matched_id = portrait_sig
                                                        .as_ref()
                                                        .and_then(|sig| {
                                                            app_state
                                                                .match_sidebar_portrait(sig)
                                                                .ok()
                                                                .flatten()
                                                        })
                                                        .filter(|rid| {
                                                            app_state
                                                                .dataset()
                                                                .resonator(rid)
                                                                .is_some()
                                                        });
                                                    if let Some(learned_id) = matched_id {
                                                        let _ = app_state
                                                            .set_last_scanned_resonator_with_sidebar(
                                                                Some(learned_id.clone()),
                                                                sidebar_fp,
                                                            );
                                                        Some(learned_id)
                                                    } else {
                                                        invalidated_by_switch = switched;
                                                        id
                                                    }
                                                } else {
                                                    id
                                                }
                                            }
                                            Err(_) => None,
                                        }
                                    } else {
                                        None
                                    };

                                    if invalidated_by_switch {
                                        if !scanned
                                            .warnings
                                            .iter()
                                            .any(|w| w == SIDEBAR_SWITCH_WARNING_FR)
                                        {
                                            scanned
                                                .warnings
                                                .push(SIDEBAR_SWITCH_WARNING_FR.to_string());
                                        }
                                        let switch_sig =
                                            format!("sidebar_switch|{}", scanned.source_screen);
                                        if last_screen_signature.as_deref()
                                            != Some(switch_sig.as_str())
                                        {
                                            last_screen_signature = Some(switch_sig);
                                            let result = RosterScanResult {
                                                scanned,
                                                saved_build: None,
                                                updated: false,
                                            };
                                            let toast = build_roster_scan_toast(
                                                "watch_scan_roster",
                                                app_state.dataset(),
                                                Ok(&result),
                                                false,
                                            );
                                            emit_echo_scan_toast(&worker_app, &toast);
                                        }
                                        prev_frame = Some(curr_frame);
                                        thread::sleep(WATCH_SCAN_POLL_INTERVAL);
                                        continue;
                                    }

                                    let effective_res = scanned
                                        .resonator_id
                                        .as_deref()
                                        .or(last_resonator_id.as_deref());

                                    if scanned.resonator_id.is_some()
                                        || scanned.weapon_id.is_some()
                                        || scanned.sequence.is_some()
                                        || scanned.forte_levels.is_some()
                                        || scanned.forte_bonus_nodes_unlocked.is_some()
                                    {
                                        let sig = roster_scan_signature(&scanned, effective_res);
                                        if seen_signatures.contains(&sig) {
                                            if last_screen_signature.as_deref()
                                                != Some(sig.as_str())
                                            {
                                                last_screen_signature = Some(sig);
                                                let dup_result = RosterScanResult {
                                                    scanned,
                                                    saved_build: None,
                                                    updated: false,
                                                };
                                                let toast = build_roster_scan_toast(
                                                    "watch_scan_roster",
                                                    app_state.dataset(),
                                                    Ok(&dup_result),
                                                    true,
                                                );
                                                emit_echo_scan_toast(&worker_app, &toast);
                                            }
                                        } else {
                                            last_screen_signature = Some(sig.clone());
                                            match merge_scanned_roster_into_build_with_sidebar(
                                                app_state.inner(),
                                                &mut scanned,
                                                last_resonator_id.as_deref(),
                                                forte_mask,
                                                sidebar_fp,
                                                portrait_sig,
                                            ) {
                                                Ok((saved_build, _)) => {
                                                    let updated = saved_build.is_some();
                                                    if updated {
                                                        seen_signatures.insert(sig);
                                                    }
                                                    let result = RosterScanResult {
                                                        scanned,
                                                        saved_build,
                                                        updated,
                                                    };
                                                    let toast = build_roster_scan_toast(
                                                        "watch_scan_roster",
                                                        app_state.dataset(),
                                                        Ok(&result),
                                                        false,
                                                    );
                                                    if result.updated {
                                                        let _ = worker_app.emit_to(
                                                            "dashboard",
                                                            SCANNER_ROSTER_DETECTED_EVENT,
                                                            &result,
                                                        );
                                                    }
                                                    emit_echo_scan_toast(&worker_app, &toast);
                                                }
                                                Err(err) => {
                                                    let toast = build_roster_scan_toast(
                                                        "watch_scan_roster",
                                                        app_state.dataset(),
                                                        Err(&err),
                                                        false,
                                                    );
                                                    emit_echo_scan_toast(&worker_app, &toast);
                                                }
                                            }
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
                format!("failed to spawn watch-and-scan roster worker thread: {err}"),
            ));
        }
    };

    state.attach_scanner_worker(&stop_flag, join_handle)?;
    if !stop_flag.load(Ordering::SeqCst) {
        emit_scanner_status_changed(&app, true, "roster");
    }
    Ok(true)
}

/// Stops the passive watch-and-scan Roster background thread if running.
#[tauri::command]
pub fn stop_watch_and_scan_roster(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let stopped = state.stop_scanner_worker()?;
    if stopped {
        emit_scanner_status_changed(&app, false, "idle");
    }
    Ok(stopped)
}

/// Pure testable implementation importing a full community roster JSON payload
/// (`WuWa_Inventory_Kamera`, etc.) into SQLite (`echoes` + `resonator_builds`).
pub fn import_community_roster_json_impl(
    state: &AppState,
    raw_json: &str,
) -> Result<ImportCommunityRosterSummary, IpcError> {
    let parsed = import_community_roster_json(raw_json, state.dataset())?;

    {
        let mut repo = state.lock_repo()?;
        if !parsed.echoes.is_empty() {
            repo.upsert_echoes_batch(&parsed.echoes)?;
        }
        for build in &parsed.builds {
            repo.upsert_resonator_build(build)?;
        }
    }

    Ok(ImportCommunityRosterSummary {
        source_format: parsed.source_format,
        echoes_imported: parsed.echoes.len(),
        builds_imported: parsed.builds.len(),
        skipped_echoes: parsed.skipped_echoes,
        skipped_characters: parsed.skipped_characters,
        builds: parsed.builds,
    })
}

/// Tauri command wrapper importing a full community roster JSON payload (`WuWa_Inventory_Kamera`).
#[tauri::command(rename_all = "snake_case")]
pub fn import_community_roster_json_cmd(
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ImportCommunityRosterSummary, IpcError> {
    import_community_roster_json_impl(state.inner(), &raw_json)
}

// ============================================================================
// Lot A1 — Owned Weapons Inventory, Passive Weapon Bag Scanner & Account Resources
// ============================================================================

/// Result returned after scanning a Backpack → Weapons detail card via passive OCR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponScanResult {
    /// Matched canonical static weapon ID from `weapons.json`, if detected.
    pub weapon_id: Option<String>,
    /// Matched canonical weapon display name, if detected.
    pub weapon_name: Option<String>,
    /// Extracted weapon level (`1..=90`), if detected.
    pub level: Option<u8>,
    /// Extracted weapon Syntonization rank (`1..=5`), if detected.
    pub rank: Option<u8>,
    /// Matched canonical Resonator ID currently equipping the weapon, if detected.
    pub equipped_by_resonator: Option<String>,
    /// Persisted [`OwnedWeapon`] when `save_to_inventory` was enabled and a weapon was recognized.
    pub saved_weapon: Option<OwnedWeapon>,
    /// Raw OCR text captured from the right-side detail panel.
    pub raw_ocr_text: String,
    /// Non-fatal parsing or persistence warnings.
    pub warnings: Vec<String>,
}

/// Pure implementation listing all owned weapons from SQLite.
pub fn list_owned_weapons_impl(state: &AppState) -> Result<Vec<OwnedWeapon>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_owned_weapons().map_err(IpcError::from)
}

/// Tauri command wrapper listing all owned weapons in the account inventory.
#[tauri::command]
pub fn list_owned_weapons(state: State<'_, AppState>) -> Result<Vec<OwnedWeapon>, IpcError> {
    list_owned_weapons_impl(state.inner())
}

/// Pure implementation validating against static catalog & upserting an [`OwnedWeapon`] in SQLite.
pub fn upsert_owned_weapon_impl(
    state: &AppState,
    weapon: OwnedWeapon,
) -> Result<OwnedWeapon, IpcError> {
    validate_owned_weapon(&weapon)?;
    let normalized = normalize_owned_weapon(&weapon);
    if state.dataset().weapon(&normalized.weapon_id).is_none() {
        return Err(IpcError::from(DataError::NotFound {
            entity: "weapon",
            id: normalized.weapon_id,
        }));
    }
    let repo = state.lock_repo()?;
    repo.upsert_owned_weapon(&normalized)
        .map_err(IpcError::from)
}

/// Tauri command wrapper validating and inserting/updating an owned weapon.
#[tauri::command]
pub fn upsert_owned_weapon(
    state: State<'_, AppState>,
    weapon: OwnedWeapon,
) -> Result<OwnedWeapon, IpcError> {
    upsert_owned_weapon_impl(state.inner(), weapon)
}

/// Pure implementation deleting an owned weapon by ID from SQLite.
pub fn delete_owned_weapon_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_owned_weapon(id).map_err(IpcError::from)
}

/// Tauri command wrapper deleting an owned weapon by ID.
#[tauri::command]
pub fn delete_owned_weapon(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_owned_weapon_impl(state.inner(), &id)
}

/// Pure implementation synchronizing `owned_weapons` from all saved `resonator_builds`.
pub fn sync_owned_weapons_from_builds_impl(state: &AppState) -> Result<Vec<OwnedWeapon>, IpcError> {
    let mut repo = state.lock_repo()?;
    repo.sync_owned_weapons_from_builds()
        .map_err(IpcError::from)
}

/// Tauri command wrapper synchronizing `owned_weapons` from saved Resonator builds.
#[tauri::command]
pub fn sync_owned_weapons_from_builds(
    state: State<'_, AppState>,
) -> Result<Vec<OwnedWeapon>, IpcError> {
    sync_owned_weapons_from_builds_impl(state.inner())
}

fn score_parsed_weapon_card(card: &ParsedWeaponBagCard) -> isize {
    let mut score: isize = 0;
    if card.weapon_name.is_some() {
        score += 100;
    }
    if card.level.is_some() {
        score += 30;
    }
    if card.rank.is_some() {
        score += 25;
    }
    if card.equipped_by_resonator.is_some() {
        score += 20;
    }
    let penalty = isize::try_from(card.warnings.len().saturating_mul(2)).unwrap_or(isize::MAX);
    score.saturating_sub(penalty)
}

/// Persists or updates a recognized weapon in `owned_weapons` with deduplication.
///
/// Returns `(saved_weapon, is_duplicate)` where `is_duplicate == true` when an identical row
/// already existed in SQLite (no insert and no level/rank update needed).
pub(super) fn persist_scanned_weapon_dedup(
    state: &AppState,
    weapon_id: &str,
    level: Option<u8>,
    rank: Option<u8>,
    equipped_by_resonator: Option<&str>,
) -> Result<(OwnedWeapon, bool), IpcError> {
    let wid = weapon_id.trim().to_ascii_lowercase();
    let eq_res = equipped_by_resonator
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let repo = state.lock_repo()?;
    let existing_weapons = repo.list_owned_weapons()?;
    let target_level = level.unwrap_or(1).clamp(1, 90);
    let target_rank = rank.unwrap_or(1).clamp(1, 5);

    // Deduplication strategy:
    // 1. If equipped by a Resonator, match an existing owned weapon with the same
    //    `(weapon_id, equipped_by_resonator)` and update its level/rank in place.
    // 2. If unequipped, match an existing unequipped copy with identical
    //    `(weapon_id, level, rank)` so re-scanning the same card does not duplicate it,
    //    while distinct copies at different levels/ranks remain separate rows.
    let matched_existing = if let Some(ref eq) = eq_res {
        existing_weapons.iter().find(|item| {
            item.weapon_id.eq_ignore_ascii_case(&wid)
                && item
                    .equipped_by_resonator
                    .as_deref()
                    .is_some_and(|existing_eq| existing_eq.eq_ignore_ascii_case(eq))
        })
    } else {
        existing_weapons.iter().find(|item| {
            item.weapon_id.eq_ignore_ascii_case(&wid)
                && item.equipped_by_resonator.is_none()
                && item.level == target_level
                && item.rank == target_rank
        })
    };

    if let Some(prev) = matched_existing {
        let resolved_level = level.unwrap_or(prev.level).clamp(1, 90);
        let resolved_rank = rank.unwrap_or(prev.rank).clamp(1, 5);
        if prev.level == resolved_level && prev.rank == resolved_rank {
            return Ok((prev.clone(), true));
        }
        let candidate = OwnedWeapon {
            id: prev.id.clone(),
            weapon_id: wid,
            level: resolved_level,
            rank: resolved_rank,
            equipped_by_resonator: eq_res,
            locked: prev.locked,
            updated_at: String::new(),
        };
        return Ok((repo.upsert_owned_weapon(&candidate)?, false));
    }

    let candidate = OwnedWeapon {
        id: String::new(),
        weapon_id: wid,
        level: target_level,
        rank: target_rank,
        equipped_by_resonator: eq_res,
        locked: false,
        updated_at: String::new(),
    };
    Ok((repo.upsert_owned_weapon(&candidate)?, false))
}

/// Parses Backpack/Character weapon OCR text against the loaded static dataset, optionally
/// saving/deduplicating the recognized weapon in `owned_weapons`, and returns
/// `(WeaponScanResult, is_duplicate)`.
pub(super) fn scan_weapon_from_ocr_text_with_dedup(
    state: &AppState,
    raw_ocr_text: &str,
    save_to_inventory: bool,
) -> Result<(WeaponScanResult, bool), IpcError> {
    scan_weapon_from_ocr_text_with_dedup_and_rarity(state, raw_ocr_text, save_to_inventory, None)
}

pub(super) fn scan_weapon_from_ocr_text_with_dedup_and_rarity(
    state: &AppState,
    raw_ocr_text: &str,
    save_to_inventory: bool,
    rarity_hint: Option<u8>,
) -> Result<(WeaponScanResult, bool), IpcError> {
    let dataset = state.dataset();
    let known_weapons_with_rarity: Vec<(&str, u8)> = dataset
        .weapons
        .iter()
        .map(|w| (w.name.as_str(), w.rarity))
        .collect();
    let known_resonator_names: Vec<&str> =
        dataset.resonators.iter().map(|r| r.name.as_str()).collect();

    let parsed = parse_weapon_bag_ocr_text_with_rarity(
        raw_ocr_text,
        &known_weapons_with_rarity,
        &known_resonator_names,
        rarity_hint,
    );

    let matched_weapon = parsed.weapon_name.as_deref().and_then(|matched_name| {
        dataset
            .weapons
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(matched_name))
    });
    let weapon_id = matched_weapon.map(|w| w.id.clone());
    let weapon_name = matched_weapon
        .map(|w| w.name.clone())
        .or(parsed.weapon_name);

    let equipped_by_resonator = parsed
        .equipped_by_resonator
        .as_deref()
        .and_then(|matched_res| {
            dataset
                .resonators
                .iter()
                .find(|r| r.name.eq_ignore_ascii_case(matched_res))
                .map(|r| r.id.clone())
        });

    let mut warnings = parsed.warnings;
    let mut saved_weapon = None;
    let mut is_duplicate = false;

    if save_to_inventory {
        if let Some(ref wid) = weapon_id {
            let (saved, dup) = persist_scanned_weapon_dedup(
                state,
                wid,
                parsed.level,
                parsed.rank,
                equipped_by_resonator.as_deref(),
            )?;
            saved_weapon = Some(saved);
            is_duplicate = dup;
        } else {
            warnings.push("Skipped saving because no known weapon was recognized".to_string());
        }
    }

    Ok((
        WeaponScanResult {
            weapon_id,
            weapon_name,
            level: parsed.level,
            rank: parsed.rank,
            equipped_by_resonator,
            saved_weapon,
            raw_ocr_text: raw_ocr_text.to_string(),
            warnings,
        },
        is_duplicate,
    ))
}

/// Pure testable helper parsing Backpack → Weapons OCR text against the loaded static dataset
/// and optionally saving/deduplicating the recognized weapon in `owned_weapons`.
pub fn scan_weapon_from_ocr_text_impl(
    state: &AppState,
    raw_ocr_text: &str,
    save_to_inventory: bool,
) -> Result<WeaponScanResult, IpcError> {
    scan_weapon_from_ocr_text_with_dedup(state, raw_ocr_text, save_to_inventory)
        .map(|(result, _)| result)
}

/// Persists a weapon detected by `scan_frame_for_roster_with_mask` directly into `owned_weapons`
/// even when no matching Resonator build could be updated (e.g., an unequipped Backpack weapon).
pub(super) fn persist_roster_weapon_as_owned(
    state: &AppState,
    scanned: &ScannedRosterItem,
) -> Result<Option<(WeaponScanResult, bool)>, IpcError> {
    let dataset = state.dataset();
    let Some(wid) = scanned
        .weapon_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    else {
        return Ok(None);
    };
    let Some(weapon_def) = dataset.weapon(wid) else {
        return Ok(None);
    };

    let raw_ocr_text = scanned.raw_ocr_text.clone().unwrap_or_default();
    let bag_parsed = if raw_ocr_text.trim().is_empty() {
        None
    } else {
        let known_weapon_names: Vec<&str> =
            dataset.weapons.iter().map(|w| w.name.as_str()).collect();
        let known_resonator_names: Vec<&str> =
            dataset.resonators.iter().map(|r| r.name.as_str()).collect();
        Some(parse_weapon_bag_ocr_text(
            &raw_ocr_text,
            &known_weapon_names,
            &known_resonator_names,
        ))
    };

    let level = scanned
        .weapon_level
        .or_else(|| bag_parsed.as_ref().and_then(|p| p.level));
    let rank = scanned
        .weapon_rank
        .or_else(|| bag_parsed.as_ref().and_then(|p| p.rank));
    let equipped_by_resonator = scanned
        .resonator_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty() && dataset.resonator(id).is_some())
        .map(str::to_string)
        .or_else(|| {
            bag_parsed
                .as_ref()
                .and_then(|p| p.equipped_by_resonator.as_deref())
                .and_then(|res_name| {
                    dataset
                        .resonators
                        .iter()
                        .find(|r| r.name.eq_ignore_ascii_case(res_name))
                        .map(|r| r.id.clone())
                })
        });

    let (saved, is_duplicate) = persist_scanned_weapon_dedup(
        state,
        &weapon_def.id,
        level,
        rank,
        equipped_by_resonator.as_deref(),
    )?;

    Ok(Some((
        WeaponScanResult {
            weapon_id: Some(weapon_def.id.clone()),
            weapon_name: Some(weapon_def.name.clone()),
            level: level.or(Some(saved.level)),
            rank: rank.or(Some(saved.rank)),
            equipped_by_resonator,
            saved_weapon: Some(saved),
            raw_ocr_text,
            warnings: Vec::new(),
        },
        is_duplicate,
    )))
}

/// Builds a [`WeaponScanResult`] from a [`RosterScanResult`] whose build was updated with a
/// scanned weapon, so `"scanner://weapon-detected"` can also refresh the Arsenal UI on F10.
pub(super) fn build_weapon_scan_result_from_roster_build(
    state: &AppState,
    result: &RosterScanResult,
) -> Option<WeaponScanResult> {
    result.scanned.weapon_id.as_ref()?;
    let build = result.saved_build.as_ref()?;
    let wid = build.weapon_id.as_deref()?;
    let weapon_def = state.dataset().weapon(wid)?;
    let saved_weapon = state
        .lock_repo()
        .ok()
        .and_then(|repo| repo.list_owned_weapons().ok())
        .and_then(|weapons| {
            weapons.into_iter().find(|w| {
                w.weapon_id.eq_ignore_ascii_case(&weapon_def.id)
                    && w.equipped_by_resonator
                        .as_deref()
                        .is_some_and(|eq| eq.eq_ignore_ascii_case(&build.resonator_id))
            })
        });

    Some(WeaponScanResult {
        weapon_id: Some(weapon_def.id.clone()),
        weapon_name: Some(weapon_def.name.clone()),
        level: Some(build.weapon_level),
        rank: Some(build.weapon_rank),
        equipped_by_resonator: Some(build.resonator_id.clone()),
        saved_weapon,
        raw_ocr_text: result.scanned.raw_ocr_text.clone().unwrap_or_default(),
        warnings: Vec::new(),
    })
}

/// Builds a compact French [`EchoScanToastPayload`] summarizing a Weapon Bag / F10 weapon scan.
#[must_use]
pub(super) fn build_weapon_scan_toast(
    source: &str,
    dataset: &StaticDataset,
    result: Result<(&WeaponScanResult, bool), &IpcError>,
) -> EchoScanToastPayload {
    match result {
        Err(err) => EchoScanToastPayload {
            source: source.to_string(),
            status: "error".to_string(),
            title: "Scan Arme — Erreur".to_string(),
            detail: format!("{}: {}", err.code, err.message),
            echo_name: None,
            substat_count: 0,
            saved_count: 0,
            duplicate_count: 0,
        },
        Ok((scan, is_duplicate)) => {
            let title = scan
                .weapon_name
                .clone()
                .or_else(|| scan.weapon_id.clone())
                .unwrap_or_else(|| "Scan Arme".to_string());

            if let Some(ref saved) = scan.saved_weapon {
                let eq_suffix = saved
                    .equipped_by_resonator
                    .as_deref()
                    .map(|rid| {
                        let res_name = dataset
                            .resonator(rid)
                            .map(|r| r.name.as_str())
                            .unwrap_or(rid);
                        format!(" · équipé par {res_name}")
                    })
                    .unwrap_or_default();
                let meta = format!("Lv.{} · R{}{eq_suffix}", saved.level, saved.rank);

                if is_duplicate {
                    return EchoScanToastPayload {
                        source: source.to_string(),
                        status: "duplicate".to_string(),
                        title,
                        detail: format!("{meta} · ↺ Déjà dans l'Arsenal"),
                        echo_name: None,
                        substat_count: 0,
                        saved_count: 0,
                        duplicate_count: 1,
                    };
                }

                return EchoScanToastPayload {
                    source: source.to_string(),
                    status: "saved".to_string(),
                    title,
                    detail: format!("{meta} · ajouté à l'Arsenal"),
                    echo_name: None,
                    substat_count: 0,
                    saved_count: 1,
                    duplicate_count: 0,
                };
            }

            let detail = scan
                .warnings
                .first()
                .cloned()
                .unwrap_or_else(|| "Aucune Arme reconnue dans la zone capturée".to_string());
            EchoScanToastPayload {
                source: source.to_string(),
                status: "error".to_string(),
                title,
                detail,
                echo_name: None,
                substat_count: 0,
                saved_count: 0,
                duplicate_count: 0,
            }
        }
    }
}

fn weapon_scan_signature(result: &WeaponScanResult) -> String {
    let level = result
        .saved_weapon
        .as_ref()
        .map(|w| w.level)
        .or(result.level)
        .unwrap_or(0);
    let rank = result
        .saved_weapon
        .as_ref()
        .map(|w| w.rank)
        .or(result.rank)
        .unwrap_or(0);
    format!(
        "{}|{level}|{rank}|{}",
        result.weapon_id.as_deref().unwrap_or(""),
        result.equipped_by_resonator.as_deref().unwrap_or("")
    )
}

/// Recovers `"Equipped by <Resonator>"` from the bottom-right golden-text strip
/// (`x: 0.68..0.98, y: 0.78..0.88`) over the bright light-blue Backpack backdrop.
fn recover_backpack_equipped_by_from_gold_strip(
    frame: &Frame,
    ocr: &dyn OcrEngine,
    known_resonator_names: &[&str],
) -> Option<String> {
    let (sw, sh, srgba) = crop_roi_rgba(frame, BACKPACK_EQUIPPED_BY_STRIP_ROI).ok()?;
    let pre =
        preprocess_gold_text_on_light_bg_for_ocr(sw, sh, &srgba, 16, frame.timestamp_ms).ok()?;
    if count_preprocessed_ink_pixels(&pre) < 15 {
        return None;
    }
    let strip_text = ocr.read_text(&pre).ok()?;
    if strip_text.trim().is_empty() {
        return None;
    }
    parse_equipped_by_resonator_from_ocr(&strip_text, known_resonator_names)
}

fn scan_weapon_panel_dual_pass(
    frame: &Frame,
    roi: NormalizedRect,
    ocr: &dyn OcrEngine,
    known_weapons_with_rarity: &[(&str, u8)],
    known_resonator_names: &[&str],
    rarity_hint: Option<u8>,
) -> Result<(isize, ParsedWeaponBagCard, String), IpcError> {
    let (w, h, rgba) = crop_roi_rgba(frame, roi)?;
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, &rgba, 16, frame.timestamp_ms)?;

    let pass1_ocr = ocr.read_text(&preprocessed);
    let pass1_scored = pass1_ocr.as_ref().ok().map(|text| {
        let parsed = parse_weapon_bag_ocr_text_with_rarity(
            text,
            known_weapons_with_rarity,
            known_resonator_names,
            rarity_hint,
        );
        (score_parsed_weapon_card(&parsed), parsed, text.clone())
    });

    let mut chosen = if let Some((score1, ref parsed, ref text)) = pass1_scored {
        if parsed.weapon_name.is_some()
            && parsed.level.is_some()
            && parsed.rank.is_some()
            && parsed.warnings.is_empty()
        {
            Some((score1, parsed.clone(), text.clone()))
        } else {
            None
        }
    } else {
        None
    };

    if chosen.is_none() {
        let raw_crop = Frame::try_new(frame.timestamp_ms, w, h, rgba)?;
        let pass2_ocr = ocr.read_text(&raw_crop);
        let pass2_scored = pass2_ocr.as_ref().ok().map(|text| {
            let parsed = parse_weapon_bag_ocr_text_with_rarity(
                text,
                known_weapons_with_rarity,
                known_resonator_names,
                rarity_hint,
            );
            (score_parsed_weapon_card(&parsed), parsed, text.clone())
        });

        chosen = match (pass1_scored, pass2_scored) {
            (Some((s1, p1, t1)), Some((s2, p2, t2))) => {
                if s1 >= s2 {
                    Some((s1, p1, t1))
                } else {
                    Some((s2, p2, t2))
                }
            }
            (Some(res), None) | (None, Some(res)) => Some(res),
            (None, None) => match pass1_ocr {
                Err(err) => return Err(IpcError::from(err)),
                Ok(_) => match pass2_ocr {
                    Err(err) => return Err(IpcError::from(err)),
                    Ok(_) => Some((
                        0,
                        ParsedWeaponBagCard {
                            weapon_name: None,
                            level: None,
                            rank: None,
                            equipped_by_resonator: None,
                            warnings: vec!["Weapon OCR text was empty".to_string()],
                        },
                        String::new(),
                    )),
                },
            },
        };
    }

    let (mut score, mut parsed, mut text) = chosen.expect("chosen weapon scan result");
    if parsed.weapon_name.is_some() && parsed.equipped_by_resonator.is_none() {
        if let Some(matched_name) =
            recover_backpack_equipped_by_from_gold_strip(frame, ocr, known_resonator_names)
        {
            parsed.equipped_by_resonator = Some(matched_name.clone());
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str("Equipped by ");
            text.push_str(&matched_name);
            score = score_parsed_weapon_card(&parsed);
        }
    }

    Ok((score, parsed, text))
}

/// Scans a single captured frame for a Weapon card: tries the right-side Backpack → Weapons
/// detail panel (`profile.echo_details_panel`) first, then falls back to the left-side Character
/// Menu → Weapon panel (`profile.resonator_panel`) when no known weapon was matched on the right.
pub(super) fn scan_frame_for_weapon_with_dedup(
    state: &AppState,
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: &dyn OcrEngine,
    save_to_inventory: bool,
) -> Result<(WeaponScanResult, bool), IpcError> {
    let dataset = state.dataset();
    let known_weapons_with_rarity: Vec<(&str, u8)> = dataset
        .weapons
        .iter()
        .map(|w| (w.name.as_str(), w.rarity))
        .collect();
    let known_resonator_names: Vec<&str> =
        dataset.resonators.iter().map(|r| r.name.as_str()).collect();

    let right_rarity_hint = classify_weapon_header_rarity(frame, true);
    let right_result = scan_weapon_panel_dual_pass(
        frame,
        profile.echo_details_panel,
        ocr,
        &known_weapons_with_rarity,
        &known_resonator_names,
        right_rarity_hint,
    );

    if let Ok((_, ref right_parsed, ref right_text)) = right_result {
        if right_parsed.weapon_name.is_some() {
            return scan_weapon_from_ocr_text_with_dedup_and_rarity(
                state,
                right_text,
                save_to_inventory,
                right_rarity_hint,
            );
        }
    }

    // Fallback: Character Menu → Weapon tab displays weapon details in the left-side panel.
    let left_rarity_hint = classify_weapon_header_rarity(frame, false);
    let left_result = scan_weapon_panel_dual_pass(
        frame,
        profile.resonator_panel,
        ocr,
        &known_weapons_with_rarity,
        &known_resonator_names,
        left_rarity_hint,
    );

    let (best_text, best_rarity) = match (right_result, left_result) {
        (_, Ok((_, left_parsed, left_text))) if left_parsed.weapon_name.is_some() => {
            (left_text, left_rarity_hint)
        }
        (Ok((_, _, right_text)), _) => (right_text, right_rarity_hint),
        (Err(_), Ok((_, _, left_text))) => (left_text, left_rarity_hint),
        (Err(right_err), Err(_)) => return Err(right_err),
    };

    scan_weapon_from_ocr_text_with_dedup_and_rarity(
        state,
        &best_text,
        save_to_inventory,
        best_rarity,
    )
}

/// Pure testable helper capturing one frame, running dual-pass OCR on the right-side Backpack
/// weapon panel (`profile.echo_details_panel`, with fallback to `profile.resonator_panel` for
/// Character Menu → Weapon screens), and delegating to [`scan_weapon_from_ocr_text_with_dedup`].
pub fn scan_screen_weapon_with_sources(
    state: &AppState,
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
    save_to_inventory: bool,
) -> Result<WeaponScanResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    scan_frame_for_weapon_with_dedup(state, &frame, profile, ocr, save_to_inventory)
        .map(|(result, _)| result)
}

/// Captures a single screen frame using persisted capture settings and parses the Backpack weapon card.
pub fn scan_screen_weapon_once_impl(
    state: &AppState,
    save_to_inventory: bool,
) -> Result<WeaponScanResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    scan_screen_weapon_with_sources(
        state,
        frame_source.as_mut(),
        ocr.as_ref(),
        &profile,
        save_to_inventory,
    )
}

/// Tauri command wrapper passively capturing and parsing the currently visible Backpack → Weapons
/// detail panel, optionally saving/deduplicating it in `owned_weapons`.
#[tauri::command(rename_all = "snake_case")]
pub fn scan_screen_weapon_once(
    state: State<'_, AppState>,
    app: AppHandle,
    save_to_inventory: Option<bool>,
) -> Result<WeaponScanResult, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    scan_screen_weapon_once_impl(state.inner(), save_to_inventory.unwrap_or(false))
}

/// Pure testable single-tick helper for passive Watch & Scan Weapons: OCRs the right-side Weapon
/// Bag panel (`profile.echo_details_panel`) on `frame`, saves/deduplicates into `owned_weapons`,
/// and returns `Ok(Some((result, is_duplicate)))` when a known weapon was recognized.
pub fn watch_scan_weapon_frame_once(
    state: &AppState,
    frame: &Frame,
    profile: &HudCalibrationProfile,
    ocr: &dyn OcrEngine,
) -> Result<Option<(WeaponScanResult, bool)>, IpcError> {
    if compute_frame_mean_brightness(frame) < 3.0 {
        return Ok(None);
    }

    let dataset = state.dataset();
    let known_weapons_with_rarity: Vec<(&str, u8)> = dataset
        .weapons
        .iter()
        .map(|w| (w.name.as_str(), w.rarity))
        .collect();
    let known_resonator_names: Vec<&str> =
        dataset.resonators.iter().map(|r| r.name.as_str()).collect();
    let rarity_hint = classify_weapon_header_rarity(frame, true);

    let (_, parsed, best_text) = scan_weapon_panel_dual_pass(
        frame,
        profile.echo_details_panel,
        ocr,
        &known_weapons_with_rarity,
        &known_resonator_names,
        rarity_hint,
    )?;

    if parsed.weapon_name.is_none() {
        return Ok(None);
    }

    let (result, is_duplicate) =
        scan_weapon_from_ocr_text_with_dedup_and_rarity(state, &best_text, true, rarity_hint)?;
    if result.weapon_id.is_some() {
        Ok(Some((result, is_duplicate)))
    } else {
        Ok(None)
    }
}

/// Starts a passive 0-Touch watch-and-scan worker monitoring the right-side Backpack → Weapons
/// detail panel (`profile.echo_details_panel`) every ~450ms.
///
/// Uses [`detect_frame_change`] so OCR only runs after the user selects a new weapon and the
/// panel settles. Automatically saves/deduplicates recognized weapons into `owned_weapons`,
/// emits `"scanner://weapon-detected"` to `"dashboard"`, and emits `"scanner://echo-toast"` to
/// both `"overlay"` and `"dashboard"`.
#[tauri::command]
pub fn start_watch_and_scan_weapons(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, IpcError> {
    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let profile = resolved_hud_profile(&capture_settings);

    let Some(stop_flag) = state.try_reserve_scanner_stop_for("weapons")? else {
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
        .name("wuwa-watch-scan-weapons".to_string())
        .spawn(move || {
            let _capture_guard = capture_guard;
            let mut prev_frame: Option<Frame> = None;
            let mut pending_stable_scan = false;
            let mut last_screen_signature: Option<String> = None;

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        let right_change =
                            detect_frame_change(prev, &curr_frame, profile.echo_details_panel)
                                .unwrap_or(0.0);

                        if right_change > WATCH_SCAN_CHANGE_THRESHOLD {
                            pending_stable_scan = true;
                        } else if pending_stable_scan {
                            pending_stable_scan = false;
                            if let Some(app_state) = worker_app.try_state::<AppState>() {
                                match watch_scan_weapon_frame_once(
                                    app_state.inner(),
                                    &curr_frame,
                                    &profile,
                                    ocr.as_ref(),
                                ) {
                                    Ok(Some((result, is_duplicate))) => {
                                        let sig = weapon_scan_signature(&result);
                                        if is_duplicate {
                                            if last_screen_signature.as_deref()
                                                != Some(sig.as_str())
                                            {
                                                last_screen_signature = Some(sig);
                                                let toast = build_weapon_scan_toast(
                                                    "watch_scan_weapons",
                                                    app_state.dataset(),
                                                    Ok((&result, true)),
                                                );
                                                emit_echo_scan_toast(&worker_app, &toast);
                                            }
                                        } else {
                                            last_screen_signature = Some(sig);
                                            let toast = build_weapon_scan_toast(
                                                "watch_scan_weapons",
                                                app_state.dataset(),
                                                Ok((&result, false)),
                                            );
                                            let _ = worker_app.emit_to(
                                                "dashboard",
                                                SCANNER_WEAPON_DETECTED_EVENT,
                                                &result,
                                            );
                                            emit_echo_scan_toast(&worker_app, &toast);
                                        }
                                    }
                                    Ok(None) => {}
                                    Err(err) => {
                                        let toast = build_weapon_scan_toast(
                                            "watch_scan_weapons",
                                            app_state.dataset(),
                                            Err(&err),
                                        );
                                        emit_echo_scan_toast(&worker_app, &toast);
                                    }
                                }
                            }
                        }
                    } else {
                        pending_stable_scan = true;
                    }
                    prev_frame = Some(curr_frame);
                }

                thread::sleep(WATCH_SCAN_WEAPONS_POLL_INTERVAL);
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
                format!("failed to spawn watch-and-scan weapons worker thread: {err}"),
            ));
        }
    };

    state.attach_scanner_worker(&stop_flag, join_handle)?;
    if !stop_flag.load(Ordering::SeqCst) {
        emit_scanner_status_changed(&app, true, "weapons");
    }
    Ok(true)
}

/// Stops the passive watch-and-scan Weapons background thread if running.
#[tauri::command]
pub fn stop_watch_and_scan_weapons(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, IpcError> {
    let stopped = state.stop_scanner_worker()?;
    if stopped {
        emit_scanner_status_changed(&app, false, "idle");
    }
    Ok(stopped)
}

/// Pure implementation reading the persisted [`AccountResources`] snapshot from SQLite.
pub fn get_account_resources_impl(state: &AppState) -> Result<AccountResources, IpcError> {
    let repo = state.lock_repo()?;
    repo.get_account_resources().map_err(IpcError::from)
}

/// Tauri command wrapper returning the persisted account progression resource inventory.
#[tauri::command]
pub fn get_account_resources(state: State<'_, AppState>) -> Result<AccountResources, IpcError> {
    get_account_resources_impl(state.inner())
}

/// Pure implementation saving the [`AccountResources`] snapshot into SQLite.
pub fn save_account_resources_impl(
    state: &AppState,
    resources: AccountResources,
) -> Result<AccountResources, IpcError> {
    let repo = state.lock_repo()?;
    repo.save_account_resources(&resources)
        .map_err(IpcError::from)
}

/// Tauri command wrapper persisting the account progression resource inventory.
#[tauri::command]
pub fn save_account_resources(
    state: State<'_, AppState>,
    resources: AccountResources,
) -> Result<AccountResources, IpcError> {
    save_account_resources_impl(state.inner(), resources)
}
