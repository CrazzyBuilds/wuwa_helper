//! Typed Tauri IPC command handlers and pure testable implementations.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use wuwa_data::import::{
    export_inventory_snapshot, import_echoes_from_json, parse_discord_card_ocr, ImportItemIssue,
    ParsedDiscordCard,
};
use wuwa_data::static_data::{
    ResonatorDefinition, SonataSetDefinition, ToaFloorDefinition, WeaponDefinition,
};
use wuwa_data::storage::{SavedResonatorBuild, SavedTeam};
use wuwa_domain::damage::{calculate_direct_hit, DamageResult, DirectHitInput};
use wuwa_domain::echo::{
    analyze_weak_links, optimize_echoes, Echo, OptimizerConstraints, ScoredLoadout, SubstatKind,
    WeakLinkReport,
};
use wuwa_domain::model::{EnemyProfile, ResonatorStats, WeaponStats};
use wuwa_domain::rotation::{
    compare_weapon_options, estimate_refarm_gains, evaluate_team_rotation, RefarmSlotEstimate,
    RotationStep, RotationSummary, TeamRotationInput, WeaponComparisonResult, WeaponOption,
};

use crate::error::IpcError;
use crate::state::AppState;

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

/// Request payload for combinatorial Echo optimization over the stored inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizeEchoesRequest {
    /// Hard optimizer constraints (cost budget, slots, Sonata, ER floor, locks, top_n).
    pub constraints: OptimizerConstraints,
    /// Desired substats scored by Roll Value (RV).
    pub desired_substats: Vec<SubstatKind>,
}

/// Response payload containing ranked Echo loadouts and weak-link analysis for the top loadout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizeEchoesResponse {
    /// Ranked valid loadouts sorted by descending score.
    pub loadouts: Vec<ScoredLoadout>,
    /// Upgrade headroom diagnostics for the highest-ranked loadout.
    pub weak_links: Vec<WeakLinkReport>,
}

/// Request payload for fair A/B weapon comparison with independent Echo re-optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareWeaponsRequest {
    /// Base Resonator statistics.
    pub resonator: ResonatorStats,
    /// Hard Echo optimizer constraints (cost budget, slots, Sonata, ER floor, locks, top_n).
    pub constraints: OptimizerConstraints,
    /// First candidate weapon option.
    pub option_a: WeaponOption,
    /// Second candidate weapon option.
    pub option_b: WeaponOption,
    /// Ordered rotation steps executed by this Resonator.
    pub steps: Vec<RotationStep>,
    /// Cycle duration in seconds (`> 0.0`).
    pub duration_secs: f64,
    /// Target enemy defensive and resistance profile.
    pub enemy: EnemyProfile,
    /// Minimum total Energy Regen required for smooth rotation cycling.
    pub min_energy_regen: f64,
}

/// Request payload for estimating expected solo rotation DPS gain from re-farming equipped Echoes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EstimateRefarmRequest {
    /// Base Resonator statistics.
    pub resonator: ResonatorStats,
    /// Equipped Weapon statistics.
    pub weapon: WeaponStats,
    /// Ordered IDs of currently equipped Echoes stored in SQLite.
    pub echo_ids: Vec<String>,
    /// Desired substats used to construct median and 75th-percentile replacement Echoes.
    pub desired_substats: Vec<SubstatKind>,
    /// Ordered rotation steps executed by this Resonator.
    pub steps: Vec<RotationStep>,
    /// Cycle duration in seconds (`> 0.0`).
    pub duration_secs: f64,
    /// Target enemy defensive and resistance profile.
    pub enemy: EnemyProfile,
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

/// Pure implementation of direct-hit damage calculation.
pub fn compute_direct_damage_impl(input: DirectHitInput) -> Result<DamageResult, IpcError> {
    calculate_direct_hit(&input).map_err(IpcError::from)
}

/// Tauri command wrapper for direct-hit damage calculation.
#[tauri::command]
pub fn compute_direct_damage(input: DirectHitInput) -> Result<DamageResult, IpcError> {
    compute_direct_damage_impl(input)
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

/// Pure implementation for optimizing Echo loadouts by desired substat Roll Value
/// and running weak-link analysis on the top loadout.
pub fn optimize_echo_loadout_impl(
    state: &AppState,
    request: &OptimizeEchoesRequest,
) -> Result<OptimizeEchoesResponse, IpcError> {
    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    let loadouts = optimize_echoes(&inventory, &request.constraints, |loadout| {
        loadout
            .iter()
            .map(|echo| echo.roll_value_score(&request.desired_substats))
            .sum()
    })?;

    let weak_links = if let Some(top) = loadouts.first() {
        let by_id: HashMap<&str, &Echo> = inventory
            .iter()
            .map(|echo| (echo.id.as_str(), echo))
            .collect();
        let top_echoes: Vec<&Echo> = top
            .echo_ids
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .collect();
        analyze_weak_links(&top_echoes, &request.desired_substats)
    } else {
        Vec::new()
    };

    Ok(OptimizeEchoesResponse {
        loadouts,
        weak_links,
    })
}

/// Tauri command wrapper for optimizing Echo loadouts.
#[tauri::command]
pub fn optimize_echo_loadout(
    state: State<'_, AppState>,
    request: OptimizeEchoesRequest,
) -> Result<OptimizeEchoesResponse, IpcError> {
    optimize_echo_loadout_impl(state.inner(), &request)
}

/// Toggles the transparent click-through overlay HUD window and returns its new visibility state.
#[tauri::command]
pub fn toggle_overlay_window(app: AppHandle) -> Result<bool, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new("WINDOW_NOT_FOUND", "overlay webview window is not registered")
    })?;

    let currently_visible = window.is_visible()?;
    if currently_visible {
        window.hide()?;
        Ok(false)
    } else {
        window.show()?;
        window.set_ignore_cursor_events(true)?;
        Ok(true)
    }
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

/// Pure implementation for evaluating a full multi-character team rotation.
pub fn evaluate_team_rotation_impl(input: &TeamRotationInput) -> Result<RotationSummary, IpcError> {
    evaluate_team_rotation(input).map_err(IpcError::from)
}

/// Tauri command wrapper for evaluating a multi-character team rotation.
#[tauri::command]
pub fn evaluate_team_rotation_cmd(input: TeamRotationInput) -> Result<RotationSummary, IpcError> {
    evaluate_team_rotation_impl(&input)
}

/// Pure implementation for fair A/B weapon comparison with independent Echo re-optimization.
pub fn compare_weapons_ab_impl(
    state: &AppState,
    request: &CompareWeaponsRequest,
) -> Result<WeaponComparisonResult, IpcError> {
    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    compare_weapon_options(
        &request.resonator,
        &inventory,
        &request.constraints,
        &request.option_a,
        &request.option_b,
        &request.steps,
        request.duration_secs,
        &request.enemy,
        request.min_energy_regen,
    )
    .map_err(IpcError::from)
}

/// Tauri command wrapper for fair A/B weapon comparison.
#[tauri::command]
pub fn compare_weapons_ab(
    state: State<'_, AppState>,
    request: CompareWeaponsRequest,
) -> Result<WeaponComparisonResult, IpcError> {
    compare_weapons_ab_impl(state.inner(), &request)
}

/// Pure implementation for estimating expected solo rotation DPS gains from re-farming each Echo slot.
pub fn estimate_refarm_gains_impl(
    state: &AppState,
    request: &EstimateRefarmRequest,
) -> Result<Vec<RefarmSlotEstimate>, IpcError> {
    let mut seen_ids: HashSet<&str> = HashSet::with_capacity(request.echo_ids.len());
    for id in &request.echo_ids {
        if !seen_ids.insert(id.as_str()) {
            return Err(IpcError::new(
                "INVALID_INPUT",
                format!("duplicate echo_id '{id}' in refarm request"),
            ));
        }
    }

    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    let by_id: HashMap<&str, &Echo> = inventory
        .iter()
        .map(|echo| (echo.id.as_str(), echo))
        .collect();

    let mut equipped = Vec::with_capacity(request.echo_ids.len());
    for id in &request.echo_ids {
        let echo = by_id.get(id.as_str()).copied().ok_or_else(|| {
            IpcError::new("NOT_FOUND", format!("echo '{id}' not found in inventory"))
        })?;
        equipped.push(echo.clone());
    }

    estimate_refarm_gains(
        &request.resonator,
        &request.weapon,
        &equipped,
        &request.desired_substats,
        &request.steps,
        request.duration_secs,
        &request.enemy,
    )
    .map_err(IpcError::from)
}

/// Tauri command wrapper for estimating expected re-farm DPS gains per Echo slot.
#[tauri::command]
pub fn estimate_refarm_gains_cmd(
    state: State<'_, AppState>,
    request: EstimateRefarmRequest,
) -> Result<Vec<RefarmSlotEstimate>, IpcError> {
    estimate_refarm_gains_impl(state.inner(), &request)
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use wuwa_capture::ports::CaptureError;
    use wuwa_data::error::DataError;
    use wuwa_data::static_data::StaticDataset;
    use wuwa_data::storage::SqliteRepository;
    use wuwa_domain::echo::{EchoCost, MainStatKind, SubstatRoll};
    use wuwa_domain::error::DomainError;
    use wuwa_domain::model::{Element, EnemyProfile};

    use super::*;

    fn test_state() -> AppState {
        let repo = SqliteRepository::open_in_memory().expect("in-memory sqlite repo");
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data/v1");
        let dataset = StaticDataset::load_from_dir(&data_dir).expect("load data/v1 static dataset");
        AppState::new(repo, dataset)
    }

    fn sample_echo(
        id: &str,
        name: &str,
        cost: EchoCost,
        sonata_set: &str,
        crit_rate: f64,
        crit_dmg: f64,
    ) -> Echo {
        Echo {
            id: id.to_string(),
            name: name.to_string(),
            cost,
            sonata_set: sonata_set.to_string(),
            main_stat_kind: match cost {
                EchoCost::Cost4 => MainStatKind::CritRate,
                EchoCost::Cost3 => MainStatKind::ElementalDmg(Element::Spectro),
                EchoCost::Cost1 => MainStatKind::AtkPct,
            },
            main_stat_value: match cost {
                EchoCost::Cost4 => 0.22,
                EchoCost::Cost3 => 0.30,
                EchoCost::Cost1 => 0.18,
            },
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: crit_rate,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: crit_dmg,
                },
            ],
            locked_by_resonator: None,
        }
    }

    #[test]
    fn compute_direct_damage_returns_expected_values_and_maps_errors() {
        let input = DirectHitInput {
            attacker_level: 90,
            total_scaling_stat: 2000.0,
            skill_multiplier: 1.0,
            flat_damage_bonus: 0.0,
            elemental_dmg_bonus: 0.0,
            skill_type_dmg_bonus: 0.0,
            amplification_bonus: 0.0,
            crit_rate: 0.50,
            crit_dmg_multiplier: 2.00,
            enemy: EnemyProfile::standard(90, 0.10),
        };

        let result = compute_direct_damage_impl(input).expect("valid direct hit calculation");
        assert!(result.non_crit > 0.0);
        assert!((result.crit - result.non_crit * 2.0).abs() < 1e-6);
        assert!((result.average - result.non_crit * 1.5).abs() < 1e-6);

        let mut bad_level = input;
        bad_level.attacker_level = 0;
        let err = compute_direct_damage_impl(bad_level).expect_err("level 0 must fail");
        assert_eq!(err.code, "INVALID_LEVEL");

        let mut bad_crit = input;
        bad_crit.crit_dmg_multiplier = 0.5;
        let err = compute_direct_damage_impl(bad_crit).expect_err("crit_dmg < 1.0 must fail");
        assert_eq!(err.code, "INVALID_STAT");
    }

    #[test]
    fn echo_crud_and_optimizer_commands_work_against_sqlite_and_static_data() {
        let state = test_state();

        let floors = list_toa_floors_impl(&state);
        assert!(
            !floors.is_empty(),
            "data/v1 should include Tower of Adversity floors"
        );

        let echoes = vec![
            sample_echo("e1", "Jue", EchoCost::Cost4, "Celestial Light", 0.105, 0.210),
            sample_echo(
                "e2",
                "Lightcrusher",
                EchoCost::Cost3,
                "Celestial Light",
                0.084,
                0.168,
            ),
            sample_echo(
                "e3",
                "Rocksteady Guardian",
                EchoCost::Cost3,
                "Celestial Light",
                0.063,
                0.126,
            ),
            sample_echo(
                "e4",
                "Clang Bang",
                EchoCost::Cost1,
                "Celestial Light",
                0.093,
                0.186,
            ),
            sample_echo(
                "e5",
                "Cruisewing",
                EchoCost::Cost1,
                "Celestial Light",
                0.075,
                0.150,
            ),
        ];

        for echo in &echoes {
            upsert_echo_impl(&state, echo).expect("upsert echo");
        }

        let listed = list_echoes_impl(&state).expect("list echoes");
        assert_eq!(listed.len(), 5);

        let request = OptimizeEchoesRequest {
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: Some(("Celestial Light".to_string(), 5)),
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 3,
            },
            desired_substats: vec![SubstatKind::CritRate, SubstatKind::CritDmg],
        };

        let response = optimize_echo_loadout_impl(&state, &request).expect("optimize echoes");
        assert_eq!(response.loadouts.len(), 1);
        assert_eq!(response.loadouts[0].total_cost, 12);
        assert_eq!(response.loadouts[0].echo_ids.len(), 5);
        assert_eq!(response.weak_links.len(), 5);
        // e3 has min crit rolls (0.063 / 0.126), so it must be ranked as the weakest link.
        assert_eq!(response.weak_links[0].echo_id, "e3");

        assert!(delete_echo_impl(&state, "e5").expect("delete existing echo"));
        assert!(!delete_echo_impl(&state, "e5").expect("delete missing echo"));
        assert_eq!(list_echoes_impl(&state).expect("list after delete").len(), 4);

        let err = optimize_echo_loadout_impl(&state, &request)
            .expect_err("4 echoes cannot satisfy 5pc Sonata");
        assert_eq!(err.code, "NO_VALID_LOADOUT");
    }

    #[test]
    fn ipc_error_maps_domain_data_and_capture_variants_deterministically() {
        assert_eq!(IpcError::from(DomainError::InvalidLevel(200)).code, "INVALID_LEVEL");
        assert_eq!(
            IpcError::from(DomainError::InvalidStat {
                field: "crit_rate",
                value: f64::NAN,
            })
            .code,
            "INVALID_STAT"
        );
        assert_eq!(IpcError::from(DomainError::InvalidStacks(0)).code, "INVALID_STACKS");
        assert_eq!(
            IpcError::from(DomainError::CostBudgetExceeded { actual: 13, max: 12 }).code,
            "COST_BUDGET_EXCEEDED"
        );
        assert_eq!(
            IpcError::from(DomainError::DuplicateSubstat {
                echo_id: "e1".to_string(),
                substat: "CritRate".to_string(),
            })
            .code,
            "DUPLICATE_SUBSTAT"
        );
        assert_eq!(
            IpcError::from(DomainError::TooManySubstats {
                echo_id: "e1".to_string(),
                count: 6,
            })
            .code,
            "TOO_MANY_SUBSTATS"
        );
        assert_eq!(IpcError::from(DomainError::NoValidLoadout).code, "NO_VALID_LOADOUT");

        assert_eq!(
            IpcError::from(DataError::Validation("bad field".to_string())).code,
            "DATA_VALIDATION"
        );
        assert_eq!(
            IpcError::from(DataError::NotFound {
                entity: "resonator",
                id: "missing".to_string(),
            })
            .code,
            "NOT_FOUND"
        );
        assert_eq!(
            IpcError::from(DataError::Domain(DomainError::InvalidLevel(0))).code,
            "INVALID_LEVEL"
        );

        assert_eq!(
            IpcError::from(CaptureError::Unavailable("no display".to_string())).code,
            "CAPTURE_UNAVAILABLE"
        );
        assert_eq!(
            IpcError::from(CaptureError::InvalidFrame {
                width: 0,
                height: 0,
            })
            .code,
            "INVALID_FRAME"
        );
        assert_eq!(
            IpcError::from(CaptureError::OcrFailed("engine timeout".to_string())).code,
            "OCR_FAILED"
        );
    }

    #[test]
    fn get_static_catalog_returns_full_v1_dataset() {
        let state = test_state();
        let catalog = get_static_catalog_impl(&state);

        assert_eq!(catalog.schema_version, "v1");
        assert!(!catalog.sonata_sets.is_empty());
        assert!(!catalog.resonators.is_empty());
        assert!(!catalog.weapons.is_empty());
        assert!(!catalog.toa_floors.is_empty());
        assert!(catalog.resonators.iter().any(|r| r.id == "jinhsi"));
        assert!(catalog.weapons.iter().any(|w| w.id == "ages_of_harvest"));

        let serialized = serde_json::to_string(&catalog).expect("serialize catalog");
        let deserialized: StaticCatalogResponse =
            serde_json::from_str(&serialized).expect("deserialize catalog");
        assert_eq!(deserialized, catalog);
    }

    #[test]
    fn resonator_builds_and_teams_crud_roundtrip_and_validate() {
        let state = test_state();

        assert!(list_resonator_builds_impl(&state)
            .expect("empty builds")
            .is_empty());
        assert!(list_teams_impl(&state).expect("empty teams").is_empty());

        let mut build = SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_rank: 1,
            updated_at: "2026-11-28T12:00:00.000Z".to_string(),
        };
        upsert_resonator_build_impl(&state, &build).expect("insert build");

        build.sequence_node = 2;
        build.weapon_rank = 3;
        upsert_resonator_build_impl(&state, &build).expect("update build");

        let builds = list_resonator_builds_impl(&state).expect("list builds");
        assert_eq!(builds, vec![build.clone()]);

        let invalid_build = SavedResonatorBuild {
            level: 0,
            ..build
        };
        let err = upsert_resonator_build_impl(&state, &invalid_build)
            .expect_err("level 0 build must fail");
        assert_eq!(err.code, "INVALID_LEVEL");

        let mut team = SavedTeam {
            id: "team-spectro".to_string(),
            name: "Jinhsi Hypercarry".to_string(),
            member_ids: vec!["jinhsi".to_string(), "shorekeeper".to_string()],
            target_rotation_secs: 25.0,
            updated_at: "2026-11-28T12:05:00.000Z".to_string(),
        };
        upsert_team_impl(&state, &team).expect("insert team");

        team.target_rotation_secs = 24.0;
        upsert_team_impl(&state, &team).expect("update team");

        let teams = list_teams_impl(&state).expect("list teams");
        assert_eq!(teams, vec![team.clone()]);

        let invalid_team = SavedTeam {
            member_ids: Vec::new(),
            ..team
        };
        let err = upsert_team_impl(&state, &invalid_team).expect_err("empty team must fail");
        assert_eq!(err.code, "DATA_VALIDATION");
    }

    #[test]
    fn evaluate_team_rotation_computes_contributions_er_alerts_and_clearability() {
        use wuwa_domain::model::{DamageKind, ScalingStat};
        use wuwa_domain::rotation::{TeamMemberBuild, ToaClearTarget};
        use wuwa_domain::stats::ActiveBuffs;

        let state = test_state();
        let catalog = get_static_catalog_impl(&state);
        let jinhsi = catalog
            .resonators
            .iter()
            .find(|r| r.id == "jinhsi")
            .expect("jinhsi in catalog")
            .base_stats_lvl90
            .clone();
        let ages = catalog
            .weapons
            .iter()
            .find(|w| w.id == "ages_of_harvest")
            .expect("ages_of_harvest in catalog")
            .stats_for_rank(1)
            .expect("rank 1")
            .clone();

        let input = TeamRotationInput {
            name: "Jinhsi Solo Benchmark".to_string(),
            target_duration_secs: 20.0,
            members: vec![TeamMemberBuild {
                resonator: jinhsi.clone(),
                weapon: ages,
                echoes: vec![sample_echo(
                    "e1",
                    "Jue",
                    EchoCost::Cost4,
                    "Celestial Light",
                    0.093,
                    0.186,
                )],
                min_energy_regen: 1.25,
            }],
            steps: vec![RotationStep {
                resonator_id: jinhsi.id.clone(),
                label: "Illuminous Epiphany".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 18.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs {
                    amplification_bonus: 0.38,
                    ..ActiveBuffs::default()
                },
                negative_status: None,
            }],
            enemy: EnemyProfile::standard(100, 0.10),
            toa_target: Some(ToaClearTarget {
                total_hp: 500_000.0,
                time_limit_secs: 120,
            }),
        };

        let summary = evaluate_team_rotation_impl(&input).expect("valid team rotation");
        assert_eq!(summary.rotation_name, "Jinhsi Solo Benchmark");
        assert!(summary.total_damage > 0.0);
        assert!(summary.team_dps > 0.0);
        assert_eq!(summary.member_contributions.len(), 1);
        assert_eq!(summary.step_breakdown.len(), 1);
        // Base ER is 1.00 < required 1.25 -> ER alert must be raised.
        assert_eq!(summary.er_alerts.len(), 1);
        assert_eq!(summary.er_alerts[0].resonator_id, "jinhsi");
        assert!(summary.clearability.is_some());

        let mut bad_input = input;
        bad_input.target_duration_secs = 0.0;
        let err = evaluate_team_rotation_impl(&bad_input).expect_err("zero duration must fail");
        assert_eq!(err.code, "INVALID_STAT");
    }

    #[test]
    fn compare_weapons_ab_reoptimizes_echoes_per_weapon_from_sqlite() {
        use wuwa_domain::model::{DamageKind, ScalingStat};
        use wuwa_domain::rotation::ComparisonWinner;
        use wuwa_domain::stats::ActiveBuffs;

        let state = test_state();
        let catalog = get_static_catalog_impl(&state);
        let jinhsi = catalog
            .resonators
            .iter()
            .find(|r| r.id == "jinhsi")
            .expect("jinhsi in catalog")
            .base_stats_lvl90
            .clone();

        let cr_4cost = Echo {
            id: "jue-cr".to_string(),
            name: "Jue".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
            ],
            locked_by_resonator: None,
        };
        let cd_4cost = Echo {
            id: "jue-cd".to_string(),
            name: "Jue".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritDmg,
            main_stat_value: 0.44,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
            ],
            locked_by_resonator: None,
        };
        let c3_a = sample_echo(
            "c3-a",
            "Lightcrusher",
            EchoCost::Cost3,
            "Celestial Light",
            0.084,
            0.168,
        );
        let c3_b = sample_echo(
            "c3-b",
            "Rocksteady Guardian",
            EchoCost::Cost3,
            "Celestial Light",
            0.084,
            0.168,
        );
        let c1_a = sample_echo(
            "c1-a",
            "Clang Bang",
            EchoCost::Cost1,
            "Celestial Light",
            0.084,
            0.168,
        );
        let c1_b = sample_echo(
            "c1-b",
            "Cruisewing",
            EchoCost::Cost1,
            "Celestial Light",
            0.084,
            0.168,
        );

        for echo in [&cr_4cost, &cd_4cost, &c3_a, &c3_b, &c1_a, &c1_b] {
            upsert_echo_impl(&state, echo).expect("seed echo");
        }

        let high_cr_weapon = WeaponStats {
            id: "wpn-high-cr".to_string(),
            name: "High CR Broadblade".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            crit_rate: 0.40,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        };
        let high_cd_weapon = WeaponStats {
            id: "wpn-high-cd".to_string(),
            name: "High CD Broadblade".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            crit_rate: 0.0,
            crit_dmg: 0.72,
            energy_regen: 0.0,
            dmg_bonus: 0.24,
        };

        let request = CompareWeaponsRequest {
            resonator: jinhsi.clone(),
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: Some(("Celestial Light".to_string(), 5)),
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 3,
            },
            option_a: WeaponOption {
                label: "High CR Option".to_string(),
                weapon: high_cr_weapon,
            },
            option_b: WeaponOption {
                label: "High CD Option".to_string(),
                weapon: high_cd_weapon,
            },
            steps: vec![RotationStep {
                resonator_id: jinhsi.id,
                label: "Illuminous Epiphany".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 12.0,
                hits: 2,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            }],
            duration_secs: 20.0,
            enemy: EnemyProfile::standard(90, 0.10),
            min_energy_regen: 1.0,
        };

        let result = compare_weapons_ab_impl(&state, &request).expect("compare weapons");
        assert!(result.option_a.best_loadout.echo_ids.contains(&"jue-cd".to_string()));
        assert!(result.option_b.best_loadout.echo_ids.contains(&"jue-cr".to_string()));
        assert!(result.option_a.team_dps > 0.0);
        assert!(result.option_b.team_dps > 0.0);
        assert_ne!(result.winner, ComparisonWinner::Tie);
    }

    #[test]
    fn estimate_refarm_gains_ranks_weakest_slot_and_reports_not_found() {
        use wuwa_domain::model::{DamageKind, ScalingStat};
        use wuwa_domain::stats::ActiveBuffs;

        let state = test_state();
        let catalog = get_static_catalog_impl(&state);
        let jinhsi = catalog
            .resonators
            .iter()
            .find(|r| r.id == "jinhsi")
            .expect("jinhsi in catalog")
            .base_stats_lvl90
            .clone();
        let ages = catalog
            .weapons
            .iter()
            .find(|w| w.id == "ages_of_harvest")
            .expect("ages_of_harvest in catalog")
            .stats_for_rank(1)
            .expect("rank 1")
            .clone();

        let strong = sample_echo(
            "e-strong",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            0.105,
            0.210,
        );
        let weak = Echo {
            id: "e-weak".to_string(),
            name: "Clang Bang".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 40.0,
            }],
            locked_by_resonator: None,
        };
        upsert_echo_impl(&state, &strong).expect("upsert strong");
        upsert_echo_impl(&state, &weak).expect("upsert weak");

        let steps = vec![RotationStep {
            resonator_id: jinhsi.id.clone(),
            label: "Epiphany".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 10.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let request = EstimateRefarmRequest {
            resonator: jinhsi,
            weapon: ages,
            echo_ids: vec!["e-strong".to_string(), "e-weak".to_string()],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
            ],
            steps,
            duration_secs: 20.0,
            enemy: EnemyProfile::standard(90, 0.10),
        };

        let estimates = estimate_refarm_gains_impl(&state, &request).expect("estimate refarm");
        assert_eq!(estimates.len(), 2);
        assert_eq!(estimates[0].echo_id, "e-weak");
        assert!(estimates[0].expected_strong_gain_pct > estimates[1].expected_strong_gain_pct);
        assert!(estimates[0].expected_strong_gain_pct > 0.0);

        let mut dup_req = request.clone();
        dup_req.echo_ids = vec!["e-strong".to_string(), "e-strong".to_string()];
        let dup_err = estimate_refarm_gains_impl(&state, &dup_req)
            .expect_err("duplicate echo_ids must fail with INVALID_INPUT");
        assert_eq!(dup_err.code, "INVALID_INPUT");

        let mut missing_req = request;
        missing_req.echo_ids.push("does-not-exist".to_string());
        let err = estimate_refarm_gains_impl(&state, &missing_req)
            .expect_err("missing echo ID must fail with NOT_FOUND");
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[test]
    fn import_and_export_inventory_json_roundtrip_and_skip_invalid_items() {
        let state = test_state();

        let community_json = r#"{
            "echoes": [
                {
                    "id": "imp-1",
                    "name": "Jue",
                    "cost": 4,
                    "sonata": "Celestial Light",
                    "main_stat": { "stat": "Crit Rate", "value": "22%" },
                    "substats": [
                        { "stat": "Crit Rate", "value": "8.4%" },
                        { "stat": "Crit DMG", "value": "16.8%" }
                    ]
                },
                {
                    "id": "imp-bad",
                    "name": "Broken Echo",
                    "cost": 99,
                    "sonata": "Celestial Light",
                    "main_stat": { "stat": "Crit Rate", "value": "22%" }
                }
            ]
        }"#;

        let summary = import_echoes_json_impl(&state, community_json).expect("import json");
        assert_eq!(summary.source_format, "community_json");
        assert_eq!(summary.imported_count, 1);
        assert_eq!(summary.imported_ids, vec!["imp-1".to_string()]);
        assert_eq!(summary.skipped.len(), 1);
        assert_eq!(summary.skipped[0].echo_id.as_deref(), Some("imp-bad"));

        let build = SavedResonatorBuild {
            id: "build-1".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_rank: 1,
            updated_at: "2026-11-28T12:00:00.000Z".to_string(),
        };
        upsert_resonator_build_impl(&state, &build).expect("upsert build");

        let exported_json = export_inventory_json_impl(&state).expect("export snapshot");
        assert!(exported_json.contains("\"schema_version\": 1"));
        assert!(exported_json.contains("\"imp-1\""));
        assert!(exported_json.contains("\"build-1\""));

        let fresh_state = test_state();
        let reimport = import_echoes_json_impl(&fresh_state, &exported_json)
            .expect("reimport exported snapshot");
        assert_eq!(reimport.source_format, "wuwa_helper_v1");
        assert_eq!(reimport.imported_count, 1);
        assert!(reimport.skipped.is_empty());

        let persisted = list_echoes_impl(&fresh_state).expect("list reimported echoes");
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].id, "imp-1");

        // Native snapshot containing a blank-name echo must cleanly skip the bad item
        // while atomically persisting valid siblings.
        let snapshot_with_blank_name = r#"{
            "schema_version": 1,
            "echoes": [
                {
                    "id": "imp-2",
                    "name": "Mourning Aix",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritDmg",
                    "main_stat_value": 0.44,
                    "substats": [],
                    "locked_by_resonator": null
                },
                {
                    "id": "imp-blank-name",
                    "name": "   ",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": null
                }
            ],
            "builds": []
        }"#;
        let blank_summary = import_echoes_json_impl(&fresh_state, snapshot_with_blank_name)
            .expect("import snapshot with blank-name echo");
        assert_eq!(blank_summary.imported_count, 1);
        assert_eq!(blank_summary.imported_ids, vec!["imp-2".to_string()]);
        assert_eq!(blank_summary.skipped.len(), 1);
        assert_eq!(
            blank_summary.skipped[0].echo_id.as_deref(),
            Some("imp-blank-name")
        );
        assert_eq!(
            list_echoes_impl(&fresh_state)
                .expect("list after blank-name import")
                .len(),
            2
        );
    }

    #[test]
    fn parse_discord_card_ocr_extracts_card_and_rejects_empty_text() {
        let raw_text = r#"
Resonator: Jinhsi Lv. 90
Weapon: Ages of Harvest R1
---
[Cost 4] Jue (Celestial Light)
Main: Crit Rate +22.0%
Crit Rate +9.3%
Crit DMG +18.6%
ATK% +9.4%
"#;

        let parsed = parse_discord_card_ocr_impl(raw_text).expect("parse discord ocr");
        assert_eq!(parsed.resonator_name.as_deref(), Some("Jinhsi"));
        assert_eq!(parsed.resonator_level, Some(90));
        assert_eq!(parsed.weapon_name.as_deref(), Some("Ages of Harvest"));
        assert_eq!(parsed.weapon_rank, Some(1));
        assert_eq!(parsed.echoes.len(), 1);
        assert_eq!(parsed.echoes[0].name, "Jue");
        assert_eq!(parsed.echoes[0].substats.len(), 3);

        let err = parse_discord_card_ocr_impl("   ").expect_err("blank text must fail");
        assert_eq!(err.code, "DATA_VALIDATION");
    }
}
