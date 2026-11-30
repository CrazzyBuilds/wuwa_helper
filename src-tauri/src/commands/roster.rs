//! Static catalog, Resonator builds CRUD, Teams CRUD, Custom Stage Buff Presets CRUD, and ToA Vigor Plan commands.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tauri::State;
use wuwa_data::static_data::{
    ResonatorDefinition, SonataSetDefinition, ToaFloorDefinition, WeaponDefinition,
};
use wuwa_data::storage::{SavedResonatorBuild, SavedTeam};
use wuwa_domain::model::Element;
use wuwa_domain::toa::{
    evaluate_toa_vigor_plan, ToaFloorAssignment, ToaVigorEvaluation, ToaVigorPlan,
};

use crate::error::IpcError;
use crate::state::{AppState, SavedStageBuffPreset};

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
    /// All Tower of Adversity floor definitions.
    pub toa_floors: Vec<ToaFloorDefinition>,
}

/// Persisted Tower of Adversity (ToA) Vigor plan paired with its deterministic evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorPlanResponse {
    /// Persisted or default ToA Vigor plan.
    pub plan: ToaVigorPlan,
    /// Deterministic Vigor usage, over-budget flags, resistance warnings, and crest totals.
    pub evaluation: ToaVigorEvaluation,
}

/// Pure implementation for listing loaded Tower of Adversity floor definitions.
#[must_use]
pub fn list_toa_floors_impl(state: &AppState) -> Vec<ToaFloorDefinition> {
    state.dataset().toa_floors.clone()
}

/// Tauri command wrapper for listing Tower of Adversity floor definitions.
#[tauri::command]
pub fn list_toa_floors(state: State<'_, AppState>) -> Result<Vec<ToaFloorDefinition>, IpcError> {
    Ok(list_toa_floors_impl(state.inner()))
}

/// Pure implementation returning the full loaded static catalog (Sonata sets, Resonators, Weapons, ToA floors).
#[must_use]
pub fn get_static_catalog_impl(state: &AppState) -> StaticCatalogResponse {
    let dataset = state.dataset();
    StaticCatalogResponse {
        schema_version: dataset.schema_version.clone(),
        sonata_sets: dataset.sonata_sets.clone(),
        resonators: dataset.resonators.clone(),
        weapons: dataset.weapons.clone(),
        toa_floors: dataset.toa_floors.clone(),
    }
}

/// Tauri command wrapper for retrieving the loaded static catalog.
#[tauri::command]
pub fn get_static_catalog(state: State<'_, AppState>) -> Result<StaticCatalogResponse, IpcError> {
    Ok(get_static_catalog_impl(state.inner()))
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

/// Pure implementation for inserting or updating a saved Resonator build in SQLite.
pub fn upsert_resonator_build_impl(
    state: &AppState,
    build: &SavedResonatorBuild,
) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_resonator_build(build).map_err(IpcError::from)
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
    for floor_def in &state.dataset().toa_floors {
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
    let mut presets = state.load_custom_stage_buffs()?;
    if let Some(existing) = presets.iter_mut().find(|item| item.id == normalized.id) {
        *existing = normalized.clone();
    } else {
        presets.push(normalized.clone());
    }
    state.save_custom_stage_buffs(&presets)?;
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
    let mut presets = state.load_custom_stage_buffs()?;
    let before = presets.len();
    presets.retain(|item| item.id != target);
    if presets.len() == before {
        return Ok(false);
    }
    state.save_custom_stage_buffs(&presets)?;
    Ok(true)
}

/// Tauri command wrapper deleting a persisted custom stage buff preset by ID.
#[tauri::command(rename_all = "snake_case")]
pub fn delete_custom_stage_buff(
    state: State<'_, AppState>,
    preset_id: String,
) -> Result<bool, IpcError> {
    delete_custom_stage_buff_impl(state.inner(), &preset_id)
}
