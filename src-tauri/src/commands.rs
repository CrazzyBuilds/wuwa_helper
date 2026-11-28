//! Typed Tauri IPC command handlers and pure testable implementations.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use wuwa_data::static_data::ToaFloorDefinition;
use wuwa_domain::damage::{calculate_direct_hit, DamageResult, DirectHitInput};
use wuwa_domain::echo::{
    analyze_weak_links, optimize_echoes, Echo, OptimizerConstraints, ScoredLoadout, SubstatKind,
    WeakLinkReport,
};

use crate::error::IpcError;
use crate::state::AppState;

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
}
