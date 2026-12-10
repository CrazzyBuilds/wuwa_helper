use std::collections::HashSet;
use std::path::PathBuf;

use wuwa_capture::platform::{CaptureTargetInfo, PlatformCapabilities};
use wuwa_capture::ports::{CaptureError, Frame};
use wuwa_capture::replay::{StubOcrEngine, SyntheticHudBuilder};
use wuwa_capture::roi::{HudCalibrationProfile, NormalizedRect};
use wuwa_data::error::DataError;
use wuwa_data::static_data::StaticDataset;
use wuwa_data::storage::{CombatRunRecord, SavedResonatorBuild, SavedTeam, SqliteRepository};
use wuwa_domain::damage::DirectHitInput;
use wuwa_domain::echo::{
    Echo, EchoCost, EchoTuningAdviceInput, MainStatKind, OptimizerConstraints, SubstatKind,
    SubstatRoll,
};
use wuwa_domain::error::DomainError;
use wuwa_domain::model::{Element, EnemyProfile, WeaponStats};
use wuwa_domain::rotation::{RotationStep, TeamMemberBuild, TeamRotationInput, WeaponOption};
use wuwa_domain::stats::ActiveBuffs;
use wuwa_domain::telemetry::{
    analyze_combat_run, CombatAction, DiagnosticVerdict, EndgameMode, InputEvent, KeyboardLayout,
    LiveOverlaySnapshot, RunAnalysisInput,
};
use wuwa_domain::toa::{ToaFloorAssignment, ToaVigorPlan};

use super::echoes::ECHO_DIAG_PREVIEW_MAX_DIM;
use super::telemetry::{LiveTelemetryProcessor, LiveTelemetryRunMeta};
use super::*;
use crate::state::{
    hud_calibration_for_profile, resolved_hud_profile, AppState, CaptureSettings, HotkeyConfig,
    OverlaySettings, RoiOverrides, SavedStageBuffPreset,
};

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
        quantity: 1,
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
        sample_echo(
            "e1",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            0.105,
            0.210,
        ),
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
            ..OptimizerConstraints::default()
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
    assert_eq!(
        list_echoes_impl(&state).expect("list after delete").len(),
        4
    );

    let err = optimize_echo_loadout_impl(&state, &request)
        .expect_err("4 echoes cannot satisfy 5pc Sonata");
    assert_eq!(err.code, "NO_VALID_LOADOUT");
}

#[test]
fn ipc_error_maps_domain_data_and_capture_variants_deterministically() {
    assert_eq!(
        IpcError::from(DomainError::InvalidLevel(200)).code,
        "INVALID_LEVEL"
    );
    assert_eq!(
        IpcError::from(DomainError::InvalidStat {
            field: "crit_rate",
            value: f64::NAN,
        })
        .code,
        "INVALID_STAT"
    );
    assert_eq!(
        IpcError::from(DomainError::InvalidStacks(0)).code,
        "INVALID_STACKS"
    );
    assert_eq!(
        IpcError::from(DomainError::CostBudgetExceeded {
            actual: 13,
            max: 12
        })
        .code,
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
    assert_eq!(
        IpcError::from(DomainError::InvalidEchoConstraint("3p + 3p".to_string())).code,
        "INVALID_ECHO_CONSTRAINT"
    );
    assert_eq!(
        IpcError::from(DomainError::NoValidLoadout).code,
        "NO_VALID_LOADOUT"
    );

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
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: "2026-11-28T12:00:00.000Z".to_string(),
    };
    upsert_resonator_build_impl(&state, &build).expect("insert build");

    build.sequence_node = 2;
    build.weapon_rank = 3;
    upsert_resonator_build_impl(&state, &build).expect("update build");

    let builds = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(builds, vec![build.clone()]);

    assert!(delete_resonator_build_impl(&state, "build-jinhsi").expect("delete build"));
    assert!(!delete_resonator_build_impl(&state, "build-jinhsi").expect("delete missing build"));
    assert!(list_resonator_builds_impl(&state)
        .expect("list builds after delete")
        .is_empty());

    let invalid_build = SavedResonatorBuild { level: 0, ..build };
    let err =
        upsert_resonator_build_impl(&state, &invalid_build).expect_err("level 0 build must fail");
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

    assert!(delete_team_impl(&state, "team-spectro").expect("delete team"));
    assert!(!delete_team_impl(&state, "team-spectro").expect("delete missing team"));
    assert!(list_teams_impl(&state)
        .expect("list teams after delete")
        .is_empty());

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
        apply_loadout_passives: false,
        negative_status_procs: Vec::new(),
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
        quantity: 1,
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
        quantity: 1,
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
        hp_pct: 0.0,
        def_pct: 0.0,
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
        hp_pct: 0.0,
        def_pct: 0.0,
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
            ..OptimizerConstraints::default()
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
        apply_loadout_passives: true,
        option_a_sequence: 0,
        option_b_sequence: 0,
    };

    let result = compare_weapons_ab_impl(&state, &request).expect("compare weapons");
    assert!(result
        .option_a
        .best_loadout
        .echo_ids
        .contains(&"jue-cd".to_string()));
    assert!(result
        .option_b
        .best_loadout
        .echo_ids
        .contains(&"jue-cr".to_string()));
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
        quantity: 1,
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
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: "2026-11-28T12:00:00.000Z".to_string(),
    };
    upsert_resonator_build_impl(&state, &build).expect("upsert build");

    let exported_json = export_inventory_json_impl(&state).expect("export snapshot");
    assert!(exported_json.contains("\"schema_version\": 1"));
    assert!(exported_json.contains("\"imp-1\""));
    assert!(exported_json.contains("\"build-1\""));

    let fresh_state = test_state();
    let reimport =
        import_echoes_json_impl(&fresh_state, &exported_json).expect("reimport exported snapshot");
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

#[test]
fn run_demo_telemetry_simulation_executes_cv_pipeline_and_persists_combat_run() {
    use wuwa_domain::telemetry::DiagnosticVerdict;

    let state = test_state();

    let report =
        run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f1"), Some(20_000.0))
            .expect("demo telemetry simulation");

    assert_eq!(report.mode, EndgameMode::Toa);
    assert!((report.duration_secs - 30.0).abs() < 1e-6);
    assert!(report.observed_dps > 0.0);
    assert_eq!(report.timeline.len(), 31);
    assert!(report.boss_hp_remaining_pct < 90.0);
    assert_eq!(report.verdict, DiagnosticVerdict::SkillIssueClearable);

    let snapshot = state
        .latest_overlay_snapshot()
        .expect("read latest snapshot")
        .expect("demo simulation must populate latest overlay snapshot");
    assert_eq!(snapshot.status, "ACTIVE");
    assert!(snapshot.cumulative_dps > 0.0);

    let runs = list_combat_runs_impl(&state, 10).expect("list persisted combat runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].mode, "tower_of_adversity");
    assert_eq!(runs[0].floor_id.as_deref(), Some("toa_v1_hazard_f1"));
    assert!((runs[0].duration_secs - 30.0).abs() < 1e-6);
    assert!((runs[0].observed_dps - report.observed_dps).abs() < 1e-6);

    let missing_err = run_demo_telemetry_simulation_impl(&state, Some("nonexistent_floor"), None)
        .expect_err("unknown floor must return NOT_FOUND");
    assert_eq!(missing_err.code, "NOT_FOUND");
}

#[test]
fn list_combat_runs_respects_limit_and_newest_first_order() {
    let state = test_state();

    run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f1"), None)
        .expect("first demo run");
    run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f2"), None)
        .expect("second demo run");

    let all = list_combat_runs_impl(&state, 10).expect("list all runs");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].floor_id.as_deref(), Some("toa_v1_hazard_f2"));
    assert_eq!(all[1].floor_id.as_deref(), Some("toa_v1_hazard_f1"));

    let top_one = list_combat_runs_impl(&state, 1).expect("list top 1 run");
    assert_eq!(top_one.len(), 1);
    assert_eq!(top_one[0].id, all[0].id);
}

#[test]
fn get_and_delete_combat_run_report_roundtrip_and_handle_not_found_and_legacy_summary() {
    let state = test_state();

    let original_report =
        run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f1"), Some(22_000.0))
            .expect("demo run");
    let runs = list_combat_runs_impl(&state, 10).expect("list runs");
    assert_eq!(runs.len(), 1);
    let run_id = runs[0].id.clone();

    // Reloading the stored report returns the complete RunDiagnosticReport (timeline, shares, findings, message).
    let reloaded = get_combat_run_report_impl(&state, &run_id).expect("reload full report");
    assert_eq!(reloaded.floor_name, original_report.floor_name);
    assert_eq!(reloaded.verdict, original_report.verdict);
    assert_eq!(reloaded.summary_message, original_report.summary_message);
    assert_eq!(reloaded.timeline.len(), original_report.timeline.len());
    assert_eq!(reloaded.field_shares, original_report.field_shares);
    assert_eq!(reloaded.findings, original_report.findings);
    assert!((reloaded.observed_dps - original_report.observed_dps).abs() < 1e-6);

    // Missing ID returns NOT_FOUND.
    let missing_err =
        get_combat_run_report_impl(&state, "missing-run-id").expect_err("missing run error");
    assert_eq!(missing_err.code, "NOT_FOUND");

    // Deleting removes the run cleanly and subsequent delete returns false.
    assert!(delete_combat_run_impl(&state, &run_id).expect("delete run"));
    assert!(!delete_combat_run_impl(&state, &run_id).expect("delete run again"));
    let deleted_err =
        get_combat_run_report_impl(&state, &run_id).expect_err("deleted run should be gone");
    assert_eq!(deleted_err.code, "NOT_FOUND");

    // Legacy summary-only events payload still opens gracefully.
    let legacy_record = CombatRunRecord {
        id: "legacy-run-1".to_string(),
        mode: "tower_of_adversity".to_string(),
        floor_id: Some("toa_v1_hazard_f1".to_string()),
        team_id: None,
        duration_secs: 45.0,
        boss_hp_remaining_pct: 12.0,
        observed_dps: 21_500.0,
        theoretical_dps: Some(25_000.0),
        required_dps: Some(18_000.0),
        events: vec![serde_json::json!({
            "kind": "summary",
            "floor_name": "Hazard Tower Floor 1 (Legacy)",
            "verdict": "SkillIssueClearable",
            "summary_message": "Legacy run summary.",
            "execution_efficiency_pct": 86.0,
            "pace_delta_secs": -2.5,
            "measured_avg_rotation_secs": 27.5,
            "downtime_secs": 4.2,
            "dodge_count": 5,
        })],
        note: None,
        created_at: "2026-11-28T10:00:00Z".to_string(),
    };
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.insert_combat_run(&legacy_record)
            .expect("insert legacy record");
    }
    let legacy_report =
        get_combat_run_report_impl(&state, "legacy-run-1").expect("parse legacy summary");
    assert_eq!(legacy_report.floor_name, "Hazard Tower Floor 1 (Legacy)");
    assert_eq!(
        legacy_report.verdict,
        DiagnosticVerdict::SkillIssueClearable
    );
    assert_eq!(legacy_report.summary_message, "Legacy run summary.");
    assert_eq!(legacy_report.dodge_count, 5);
    assert!((legacy_report.downtime_secs - 4.2).abs() < 1e-6);
}

#[test]
fn save_overlay_position_roundtrips_through_sqlite_app_settings() {
    let state = test_state();

    assert_eq!(
        state.load_overlay_position().expect("initial position"),
        (None, None)
    );

    save_overlay_position_impl(&state, 1520, 48).expect("save overlay position");
    assert_eq!(
        state.load_overlay_position().expect("loaded position"),
        (Some(1520), Some(48))
    );

    save_overlay_position_impl(&state, -120, 320).expect("update negative x position");
    assert_eq!(
        state.load_overlay_position().expect("reloaded position"),
        (Some(-120), Some(320))
    );
}

#[test]
fn scan_image_bytes_with_ocr_decodes_png_and_parses_discord_card() {
    let png_bytes = include_bytes!("../../icons/icon.png");
    let stub_ocr = StubOcrEngine::fixed(
        "Resonator: Carlotta Lv. 90\nWeapon: The Last Dance R1\n---\n[Cost 4] Sentry Construct (Frosty Resolve)\nMain: Crit Rate +22.0%\nCrit Rate +8.4%\nCrit DMG +16.8%",
    );

    let parsed = scan_image_bytes_with_ocr(png_bytes, &stub_ocr)
        .expect("valid PNG bytes + StubOcrEngine should parse card");
    assert_eq!(parsed.resonator_name.as_deref(), Some("Carlotta"));
    assert_eq!(parsed.resonator_level, Some(90));
    assert_eq!(parsed.weapon_name.as_deref(), Some("The Last Dance"));
    assert_eq!(parsed.weapon_rank, Some(1));
    assert_eq!(parsed.echoes.len(), 1);
    assert_eq!(parsed.echoes[0].name, "Sentry Construct");

    let bad_err = scan_image_bytes_with_ocr(b"not a valid image", &stub_ocr)
        .expect_err("corrupt image bytes must fail");
    assert_eq!(bad_err.code, "INVALID_IMAGE");
}

#[test]
fn scan_screen_echo_with_sources_crops_echo_panel_and_parses_card() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(500)
        .build()
        .expect("synthetic screen frame");
    let mut source = MemoryFrameSource::new([frame]);
    let ocr = StubOcrEngine::fixed(
        "[Cost 3] Lightcrusher (Celestial Light)\nMain: Spectro DMG +30.0%\nCrit Rate +9.3%\nCrit DMG +18.6%",
    );

    let parsed =
        scan_screen_echo_with_sources(&mut source, &ocr, &profile).expect("screen echo scan");
    assert_eq!(parsed.echoes.len(), 1);
    assert_eq!(parsed.echoes[0].name, "Lightcrusher");
    assert_eq!(parsed.echoes[0].cost, EchoCost::Cost3);

    let empty_err = scan_screen_echo_with_sources(&mut source, &ocr, &profile)
        .expect_err("empty source must report CAPTURE_UNAVAILABLE");
    assert_eq!(empty_err.code, "CAPTURE_UNAVAILABLE");
}

#[test]
fn get_capture_capabilities_reports_current_os_accurately() {
    let caps = get_capture_capabilities_impl();
    assert_eq!(caps.os, std::env::consts::OS);
    assert!(!caps.notes.trim().is_empty());

    let json = serde_json::to_string(&caps).expect("serialize capabilities");
    let decoded: PlatformCapabilities =
        serde_json::from_str(&json).expect("deserialize capabilities");
    assert_eq!(decoded, caps);
}

#[test]
fn keyboard_layout_commands_default_to_azerty_and_roundtrip() {
    let state = test_state();
    assert_eq!(
        get_keyboard_layout_impl(&state).expect("default layout"),
        KeyboardLayout::Azerty
    );
    assert_eq!(
        set_keyboard_layout_impl(&state, KeyboardLayout::Qwerty).expect("set qwerty"),
        KeyboardLayout::Qwerty
    );
    assert_eq!(
        get_keyboard_layout_impl(&state).expect("read qwerty"),
        KeyboardLayout::Qwerty
    );
}

#[test]
fn live_telemetry_processor_auto_mode_drives_continuous_recording_reset_and_anti_flaky_stop() {
    let profile = HudCalibrationProfile::default_16_9();
    let meta = LiveTelemetryRunMeta {
        mode: EndgameMode::Toa,
        auto_mode: true,
        floor_id: Some("toa_v1_hazard_f1".to_string()),
        floor_name: "Hazard Tower Floor 1".to_string(),
        team_id: None,
        total_boss_hp: Some(2_000_000.0),
        three_star_time_limit_secs: Some(150),
        theoretical_team_dps: Some(25_000.0),
        target_rotation_secs: 25.0,
        member_names: [
            "Jinhsi".to_string(),
            "Zhezhi".to_string(),
            "Shorekeeper".to_string(),
        ],
        whiwa_target_s_score: None,
        record_debug_bundle: false,
    };
    let mut proc = LiveTelemetryProcessor::new(meta);

    // Waiting frame (static timer 05:00:00) emits WAITING and ignores inputs.
    proc.ingest_inputs(vec![InputEvent {
        timestamp_ms: 500,
        action: CombatAction::Skill,
    }]);
    let f0 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_000)
        .boss_hp_pct(100.0)
        .active_slot(1)
        .build()
        .expect("f0");
    let s0 = proc.ingest_frame(&f0, &profile, Some(&StubOcrEngine::fixed("05:00:00")));
    assert_eq!(s0.snapshot.status, "WAITING");
    assert_eq!(s0.snapshot.raw_timer_ocr.as_deref(), Some("05:00:00"));
    assert!(s0.completed_attempt.is_none());
    assert!(proc.samples.is_empty());
    assert!(proc.inputs.is_empty());

    // Timer decrements across 2 consecutive -1.0 s/s frames -> Started & ACTIVE!
    let f1a = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_500)
        .boss_hp_pct(100.0)
        .active_slot(1)
        .build()
        .expect("f1a");
    let s1a = proc.ingest_frame(&f1a, &profile, Some(&StubOcrEngine::fixed("04:59:50")));
    assert_eq!(s1a.snapshot.status, "WAITING");

    let f1 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(2_000)
        .boss_hp_pct(100.0)
        .active_slot(1)
        .build()
        .expect("f1");
    let s1 = proc.ingest_frame(&f1, &profile, Some(&StubOcrEngine::fixed("04:59:00")));
    assert_eq!(s1.snapshot.status, "ACTIVE");
    assert_eq!(proc.samples.len(), 1);

    // Combat progresses for 5s -> HP drops to 80%.
    let f2 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(7_000)
        .boss_hp_pct(80.0)
        .active_slot(1)
        .build()
        .expect("f2");
    let s2 = proc.ingest_frame(&f2, &profile, Some(&StubOcrEngine::fixed("04:54:00")));
    assert_eq!(s2.snapshot.status, "ACTIVE");
    assert!((s2.snapshot.elapsed_secs - 5.0).abs() < 1e-6);

    // Real WuWa rule: Escape / Leave modal keeps recording continuously (NO pause, NO clock excision).
    let f_modal = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(8_000)
        .boss_hp_pct(80.0)
        .active_slot(1)
        .fill_rect(profile.pause_modal, [245, 245, 245, 255])
        .build()
        .expect("f_modal");
    let s_modal = proc.ingest_frame(&f_modal, &profile, Some(&StubOcrEngine::fixed("04:53:00")));
    assert_eq!(s_modal.snapshot.status, "ACTIVE");
    assert!((s_modal.snapshot.elapsed_secs - 6.0).abs() < 1e-6);

    proc.ingest_inputs(vec![InputEvent {
        timestamp_ms: 12_000,
        action: CombatAction::Echo,
    }]);
    assert_eq!(proc.inputs.len(), 1);

    // Modal closes at 18_000 -> continuous elapsed time is 16.0s (no time excised), last_action is "Echo".
    let f_after = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(18_000)
        .boss_hp_pct(75.0)
        .active_slot(1)
        .build()
        .expect("f_after");
    let s_after = proc.ingest_frame(&f_after, &profile, Some(&StubOcrEngine::fixed("04:43:00")));
    assert_eq!(s_after.snapshot.status, "ACTIVE");
    assert!((s_after.snapshot.elapsed_secs - 16.0).abs() < 1e-6);
    assert_eq!(s_after.snapshot.last_action.as_deref(), Some("Echo"));

    // Reset confirmed across 3 consecutive upward frames (04:43:00 -> 05:00:00) -> emits previous attempt & WAITING!
    for reset_ts in [20_000u64, 20_200] {
        let f_spike = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(reset_ts)
            .boss_hp_pct(100.0)
            .active_slot(1)
            .build()
            .expect("f_spike");
        let s_spike =
            proc.ingest_frame(&f_spike, &profile, Some(&StubOcrEngine::fixed("05:00:00")));
        assert!(
            s_spike.completed_attempt.is_none(),
            "unconfirmed 1-2 frame upward reset spike must not terminate run early"
        );
    }
    let f_reset = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(20_400)
        .boss_hp_pct(100.0)
        .active_slot(1)
        .build()
        .expect("f_reset");
    let s_reset = proc.ingest_frame(&f_reset, &profile, Some(&StubOcrEngine::fixed("05:00:00")));
    assert_eq!(s_reset.snapshot.status, "WAITING");
    let (prev_samples, prev_inputs) = s_reset
        .completed_attempt
        .expect("previous attempt must be emitted on confirmed reset");
    assert_eq!(prev_samples.len(), 6);
    assert_eq!(prev_inputs.len(), 1);
    assert!(proc.samples.is_empty());
}

#[test]
fn live_telemetry_processor_manual_mode_continues_recording_when_escape_modal_visible() {
    let profile = HudCalibrationProfile::default_16_9();
    let meta = LiveTelemetryRunMeta {
        mode: EndgameMode::Toa,
        auto_mode: false,
        floor_id: None,
        floor_name: "Manual Run".to_string(),
        team_id: None,
        total_boss_hp: Some(1_000_000.0),
        three_star_time_limit_secs: Some(120),
        theoretical_team_dps: None,
        target_rotation_secs: 25.0,
        member_names: ["A".to_string(), "B".to_string(), "C".to_string()],
        whiwa_target_s_score: None,
        record_debug_bundle: false,
    };
    let mut proc = LiveTelemetryProcessor::new(meta);

    let f0 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_000)
        .boss_hp_pct(100.0)
        .active_slot(1)
        .build()
        .expect("f0");
    assert_eq!(
        proc.ingest_frame(&f0, &profile, None).snapshot.status,
        "ACTIVE"
    );

    let f_modal = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(3_000)
        .fill_rect(profile.pause_modal, [242, 244, 246, 255])
        .build()
        .expect("f_modal");
    let modal_step = proc.ingest_frame(&f_modal, &profile, None);
    assert_eq!(modal_step.snapshot.status, "ACTIVE");
    assert!((modal_step.snapshot.elapsed_secs - 2.0).abs() < 1e-6);

    proc.ingest_inputs(vec![InputEvent {
        timestamp_ms: 5_000,
        action: CombatAction::Skill,
    }]);
    assert_eq!(proc.inputs.len(), 1);

    // Real WuWa rule: no time is excised -> elapsed at 13_000 is 12.0s.
    let f_after = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(13_000)
        .boss_hp_pct(90.0)
        .active_slot(1)
        .build()
        .expect("f_after");
    let after = proc.ingest_frame(&f_after, &profile, None);
    assert_eq!(after.snapshot.status, "ACTIVE");
    assert!((after.snapshot.elapsed_secs - 12.0).abs() < 1e-6);
    assert_eq!(after.snapshot.last_action.as_deref(), Some("Skill"));
}

#[test]
fn live_telemetry_processor_manual_mode_stays_active_on_blank_frames_and_analyzes_inputs() {
    let profile = HudCalibrationProfile::default_16_9();
    let meta = LiveTelemetryRunMeta {
        mode: EndgameMode::Toa,
        auto_mode: false,
        floor_id: None,
        floor_name: "ToA Floor 1 Mob Wave".to_string(),
        team_id: None,
        total_boss_hp: Some(1_500_000.0),
        three_star_time_limit_secs: Some(120),
        theoretical_team_dps: Some(30_000.0),
        target_rotation_secs: 25.0,
        member_names: [
            "Jinhsi".to_string(),
            "Zhezhi".to_string(),
            "Shorekeeper".to_string(),
        ],
        whiwa_target_s_score: None,
        record_debug_bundle: false,
    };
    let mut proc = LiveTelemetryProcessor::new(meta);

    // Neutral gray frames with no boss HP bar and equal slots (raw confidence < 0.5).
    let blank_at = |ts_ms: u64| {
        SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(ts_ms)
            .background([110, 110, 110, 255])
            .equal_slots([110, 110, 110, 255])
            .build()
            .expect("blank frame")
    };

    let s0 = proc.ingest_frame(&blank_at(1_000), &profile, None);
    assert_eq!(s0.snapshot.status, "ACTIVE");
    assert_eq!(s0.snapshot.elapsed_secs, 0.0);
    assert_eq!(s0.snapshot.input_count, 0);

    proc.ingest_inputs(vec![
        InputEvent {
            timestamp_ms: 2_000,
            action: CombatAction::Skill,
        },
        InputEvent {
            timestamp_ms: 4_000,
            action: CombatAction::Swap(2),
        },
        InputEvent {
            timestamp_ms: 5_000,
            action: CombatAction::Liberation,
        },
    ]);

    let s1 = proc.ingest_frame(&blank_at(6_000), &profile, None);
    assert_eq!(s1.snapshot.status, "ACTIVE");
    assert!((s1.snapshot.elapsed_secs - 5.0).abs() < 1e-6);
    assert_eq!(s1.snapshot.active_slot, 2);
    assert_eq!(s1.snapshot.input_count, 3);

    proc.ingest_inputs(vec![
        InputEvent {
            timestamp_ms: 9_000,
            action: CombatAction::Swap(3),
        },
        InputEvent {
            timestamp_ms: 11_000,
            action: CombatAction::Skill,
        },
    ]);

    let s2 = proc.ingest_frame(&blank_at(13_000), &profile, None);
    assert_eq!(s2.snapshot.status, "ACTIVE");
    assert!((s2.snapshot.elapsed_secs - 12.0).abs() < 1e-6);
    assert_eq!(s2.snapshot.active_slot, 3);
    assert_eq!(s2.snapshot.input_count, 5);

    let collected = proc.into_collected();
    let report = analyze_combat_run(&RunAnalysisInput {
        mode: collected.mode,
        floor_name: collected.floor_name,
        total_boss_hp: collected.total_boss_hp,
        three_star_time_limit_secs: collected.three_star_time_limit_secs,
        theoretical_team_dps: collected.theoretical_team_dps,
        target_rotation_secs: collected.target_rotation_secs,
        member_names: collected.member_names,
        samples: collected.samples,
        inputs: collected.inputs,
        whiwa_target_s_score: collected.whiwa_target_s_score,
    })
    .expect("manual run analysis");

    assert!((report.duration_secs - 12.0).abs() < 1e-6);
    assert_eq!(report.total_inputs, 5);
    assert_eq!(report.field_segments.len(), 3);
    assert!(report.field_shares[0].total_secs > 0.0);
    assert!(report.field_shares[1].total_secs > 0.0);
    assert!(report.field_shares[2].total_secs > 0.0);
}

#[test]
fn live_overlay_snapshot_deserializes_legacy_json_without_new_counter_fields() {
    let legacy_json = r#"{
        "status": "ACTIVE",
        "elapsed_secs": 12.5,
        "boss_hp_pct": 80.0,
        "active_slot": 1,
        "rolling_dps": 24000.0,
        "cumulative_dps": 22000.0,
        "pace_delta_secs": 2.5,
        "current_rotation_secs": 12.5,
        "outro_buff_remaining_secs": 0.0,
        "confidence": 0.92
    }"#;
    let snap: LiveOverlaySnapshot =
        serde_json::from_str(legacy_json).expect("legacy snapshot should deserialize");
    assert_eq!(snap.input_count, 0);
    assert_eq!(snap.last_action, None);
    assert_eq!(snap.whiwa_score, None);
    assert_eq!(snap.timer_remaining_secs, None);
    assert_eq!(snap.raw_timer_ocr, None);
}

#[test]
fn capture_settings_roundtrip_validation_and_corrupted_fallback() {
    let state = test_state();

    // Defaults on fresh DB
    let initial = get_capture_settings_impl(&state).expect("default capture settings");
    assert_eq!(initial, CaptureSettings::default());
    assert_eq!(initial.capture_target, "auto");
    assert_eq!(initial.hud_profile, "16:9");
    assert_eq!(initial.hotkeys.toggle_run, "F7");
    assert_eq!(initial.hotkeys.toggle_overlay, "F8");
    assert_eq!(initial.hotkeys.toggle_overlay_lock, "F9");
    assert_eq!(initial.hotkeys.scan_echo, "F10");

    assert_eq!(
        hud_calibration_for_profile("16:9"),
        HudCalibrationProfile::default_16_9()
    );
    assert_eq!(
        hud_calibration_for_profile("21:9"),
        HudCalibrationProfile::default_21_9()
    );
    assert_eq!(
        hud_calibration_for_profile("unknown"),
        HudCalibrationProfile::default_16_9()
    );

    // Update with 21:9, explicit window target, and custom hotkeys
    let custom = CaptureSettings {
        capture_target: " window:4242 ".to_string(),
        hud_profile: " 21:9 ".to_string(),
        hotkeys: HotkeyConfig {
            toggle_run: " Ctrl+Shift+F7 ".to_string(),
            toggle_overlay: "Alt+F8".to_string(),
            toggle_overlay_lock: "Alt+F9".to_string(),
            scan_echo: "F10".to_string(),
        },
        roi_overrides: RoiOverrides::default(),
        rover_nickname: Some("  CrazzyBuilds  ".to_string()),
    };
    let saved = update_capture_settings_impl(&state, custom).expect("save valid settings");
    assert_eq!(saved.capture_target, "window:4242");
    assert_eq!(saved.hud_profile, "21:9");
    assert_eq!(saved.hotkeys.toggle_run, "Ctrl+Shift+F7");
    assert_eq!(saved.rover_nickname.as_deref(), Some("CrazzyBuilds"));

    let reloaded = get_capture_settings_impl(&state).expect("reload persisted settings");
    assert_eq!(reloaded, saved);
    assert_eq!(
        state.active_hotkeys().expect("active hotkeys synced"),
        saved.hotkeys
    );

    // Invalid HUD profile rejected
    let bad_profile = CaptureSettings {
        hud_profile: "4:3".to_string(),
        ..saved.clone()
    };
    let err = update_capture_settings_impl(&state, bad_profile)
        .expect_err("invalid hud_profile must fail");
    assert_eq!(err.code, "INVALID_INPUT");

    // Invalid capture target rejected
    let bad_target = CaptureSettings {
        capture_target: "display:99".to_string(),
        ..saved.clone()
    };
    let err = update_capture_settings_impl(&state, bad_target)
        .expect_err("invalid capture_target must fail");
    assert_eq!(err.code, "INVALID_INPUT");

    // Invalid shortcut string rejected
    let bad_shortcut = CaptureSettings {
        hotkeys: HotkeyConfig {
            toggle_run: "Ctrl+NotARealKey".to_string(),
            ..saved.hotkeys.clone()
        },
        ..saved.clone()
    };
    let err =
        update_capture_settings_impl(&state, bad_shortcut).expect_err("invalid shortcut must fail");
    assert_eq!(err.code, "INVALID_SHORTCUT");

    // Empty shortcut rejected
    let empty_shortcut = CaptureSettings {
        hotkeys: HotkeyConfig {
            scan_echo: "   ".to_string(),
            ..saved.hotkeys.clone()
        },
        ..saved.clone()
    };
    let err =
        update_capture_settings_impl(&state, empty_shortcut).expect_err("blank shortcut must fail");
    assert_eq!(err.code, "INVALID_SHORTCUT");

    // Duplicate shortcut (including semantic Ctrl vs Control alias) rejected
    let duplicate_shortcut = CaptureSettings {
        hotkeys: HotkeyConfig {
            toggle_run: "Ctrl+F7".to_string(),
            toggle_overlay: "Control+F7".to_string(),
            toggle_overlay_lock: "F9".to_string(),
            scan_echo: "F10".to_string(),
        },
        ..saved
    };
    let err = update_capture_settings_impl(&state, duplicate_shortcut)
        .expect_err("duplicate shortcut must fail");
    assert_eq!(err.code, "INVALID_SHORTCUT");

    // Corrupted JSON in SQLite safely falls back to defaults
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(crate::state::CAPTURE_SETTINGS_KEY, "{not-valid-json")
            .expect("write corrupt settings");
    }
    assert_eq!(
        get_capture_settings_impl(&state).expect("corrupt json falls back safely"),
        CaptureSettings::default()
    );
}

#[test]
fn list_capture_targets_returns_serializable_list() {
    let targets = list_capture_targets_impl();
    #[cfg(not(target_os = "windows"))]
    assert!(targets.is_empty());

    let json = serde_json::to_string(&targets).expect("serialize capture targets");
    let decoded: Vec<CaptureTargetInfo> =
        serde_json::from_str(&json).expect("deserialize capture targets");
    assert_eq!(decoded, targets);
}

#[test]
fn equip_echo_loadout_and_mixed_3p_2p_optimize_command_roundtrip() {
    let state = test_state();
    let echoes = vec![
        sample_echo(
            "p1",
            "Reminiscence: Fenrico",
            EchoCost::Cost4,
            "Dream of the Lost",
            0.095,
            0.190,
        ),
        sample_echo(
            "p2",
            "Nightmare: Tambourinist",
            EchoCost::Cost3,
            "Dream of the Lost",
            0.084,
            0.168,
        ),
        sample_echo(
            "p3",
            "Nightmare: Havoc Warrior",
            EchoCost::Cost1,
            "Dream of the Lost",
            0.084,
            0.168,
        ),
        sample_echo(
            "s1",
            "Tambourinist",
            EchoCost::Cost3,
            "Sun-sinking Eclipse",
            0.084,
            0.168,
        ),
        sample_echo(
            "s2",
            "Havoc Dreadmane",
            EchoCost::Cost1,
            "Sun-sinking Eclipse",
            0.084,
            0.168,
        ),
    ];
    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("upsert echo");
    }

    let opt_req = OptimizeEchoesRequest {
        constraints: OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Dream of the Lost".to_string(), 3)),
            secondary_sonata_set: Some("Sun-sinking Eclipse".to_string()),
            secondary_sonata_pieces: Some(2),
            min_energy_regen_bonus: 0.0,
            resonator_id: Some("phrolova".to_string()),
            top_n: 3,
            project_unmaxed_to_25: false,
            ..OptimizerConstraints::default()
        },
        desired_substats: vec![SubstatKind::CritRate, SubstatKind::CritDmg],
    };

    let opt_res =
        optimize_echo_loadout_impl(&state, &opt_req).expect("3p+2p optimize should succeed");
    assert_eq!(opt_res.loadouts.len(), 1);
    assert_eq!(opt_res.loadouts[0].echo_ids.len(), 5);

    let equipped_count = equip_echo_loadout_impl(&state, "phrolova", &opt_res.loadouts[0].echo_ids)
        .expect("equip should succeed");
    assert_eq!(equipped_count, 5);

    let listed = list_echoes_impl(&state).expect("list echoes");
    assert!(listed
        .iter()
        .all(|e| e.locked_by_resonator.as_deref() == Some("phrolova")));

    let err = equip_echo_loadout_impl(&state, "phrolova", &["does-not-exist".to_string()])
        .expect_err("missing echo must fail");
    assert_eq!(err.code, "NOT_FOUND");
}

#[test]
fn overlay_settings_default_roundtrip_corrupt_fallback_and_opacity_validation() {
    let state = test_state();

    // Default settings on fresh DB
    let initial = get_overlay_settings_impl(&state).expect("default overlay settings");
    assert_eq!(initial, OverlaySettings::default());
    assert!((initial.opacity - 0.90).abs() < 1e-9);
    assert!(!initial.compact);
    assert!(initial.show_pace);
    assert!(initial.show_dps);
    assert!(initial.show_boss_hp);
    assert!(initial.show_rotation);
    assert!(initial.show_outro);
    assert!(initial.show_active_slot);

    // Update & roundtrip persistence
    let custom = OverlaySettings {
        hud_mode: "auto".to_string(),
        opacity: 0.72,
        scale: 1.15,
        minimal: true,
        compact: true,
        show_pace: true,
        show_dps: false,
        show_boss_hp: true,
        show_rotation: false,
        show_outro: true,
        show_active_slot: false,
    };
    let saved =
        update_overlay_settings_impl(&state, custom.clone()).expect("save valid overlay settings");
    assert_eq!(saved, custom);
    let reloaded = get_overlay_settings_impl(&state).expect("reload overlay settings");
    assert_eq!(reloaded, custom);

    // Reject out-of-range and non-finite opacity
    for bad_opacity in [
        0.44,
        0.0,
        -0.5,
        1.01,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let err = update_overlay_settings_impl(
            &state,
            OverlaySettings {
                opacity: bad_opacity,
                ..custom.clone()
            },
        )
        .expect_err("out-of-range opacity must be rejected");
        assert_eq!(err.code, "INVALID_INPUT");
    }

    // Previous valid settings remain intact after rejected updates
    assert_eq!(
        get_overlay_settings_impl(&state).expect("previous settings preserved"),
        custom
    );

    // Boundary values 0.45 and 1.0 succeed
    let min_saved = update_overlay_settings_impl(
        &state,
        OverlaySettings {
            opacity: 0.45,
            ..OverlaySettings::default()
        },
    )
    .expect("0.45 opacity accepted");
    assert!((min_saved.opacity - 0.45).abs() < 1e-9);

    let max_saved = update_overlay_settings_impl(
        &state,
        OverlaySettings {
            opacity: 1.0,
            ..OverlaySettings::default()
        },
    )
    .expect("1.0 opacity accepted");
    assert!((max_saved.opacity - 1.0).abs() < 1e-9);

    // Partial JSON fills missing fields from #[serde(default)]
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(
            crate::state::OVERLAY_SETTINGS_KEY,
            r#"{"opacity":0.65,"compact":true}"#,
        )
        .expect("write partial json");
    }
    let partial = get_overlay_settings_impl(&state).expect("partial json loads");
    assert!((partial.opacity - 0.65).abs() < 1e-9);
    assert!(partial.compact);
    assert!(partial.show_pace && partial.show_dps && partial.show_active_slot);

    // Corrupted JSON falls back cleanly to OverlaySettings::default()
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(crate::state::OVERLAY_SETTINGS_KEY, "{broken-json")
            .expect("write corrupt json");
    }
    assert_eq!(
        get_overlay_settings_impl(&state).expect("corrupt json fallback"),
        OverlaySettings::default()
    );
}

#[test]
fn full_profile_backup_roundtrip_and_atomic_rejection_on_invalid_payloads() {
    let source_state = test_state();

    let echo = sample_echo(
        "backup-e1",
        "Jue",
        EchoCost::Cost4,
        "Celestial Light",
        0.105,
        0.21,
    );
    upsert_echo_impl(&source_state, &echo).expect("seed echo");

    let build = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 90,
        sequence_node: 2,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: "2026-11-29T10:00:00Z".to_string(),
    };
    upsert_resonator_build_impl(&source_state, &build).expect("seed build");

    let team = SavedTeam {
        id: "team-jinhsi".to_string(),
        name: "Jinhsi Hypercarry".to_string(),
        member_ids: vec![
            "jinhsi".to_string(),
            "zhezhi".to_string(),
            "shorekeeper".to_string(),
        ],
        target_rotation_secs: 24.5,
        updated_at: "2026-11-29T10:00:00Z".to_string(),
    };
    upsert_team_impl(&source_state, &team).expect("seed team");

    set_keyboard_layout_impl(&source_state, KeyboardLayout::Qwerty).expect("seed layout");
    let capture = CaptureSettings {
        capture_target: "monitor:2".to_string(),
        hud_profile: "21:9".to_string(),
        hotkeys: HotkeyConfig {
            toggle_run: "Ctrl+F7".to_string(),
            toggle_overlay: "Ctrl+F8".to_string(),
            toggle_overlay_lock: "Ctrl+F9".to_string(),
            scan_echo: "Ctrl+F10".to_string(),
        },
        roi_overrides: RoiOverrides {
            stage_timer: Some(NormalizedRect {
                x: 0.45,
                y: 0.03,
                w: 0.08,
                h: 0.04,
            }),
            echo_details_panel: None,
            resonator_panel: None,
            whiwa_score: None,
        },
        rover_nickname: Some("CrazzyBuilds".to_string()),
    };
    update_capture_settings_impl(&source_state, capture.clone()).expect("seed capture");
    let overlay = OverlaySettings {
        hud_mode: "auto".to_string(),
        opacity: 0.78,
        scale: 0.90,
        minimal: false,
        compact: true,
        show_pace: true,
        show_dps: true,
        show_boss_hp: false,
        show_rotation: true,
        show_outro: false,
        show_active_slot: true,
    };
    update_overlay_settings_impl(&source_state, overlay.clone()).expect("seed overlay");

    // Export full profile JSON
    let exported_json =
        export_full_profile_json_impl(&source_state).expect("export full profile json");
    let parsed_backup: FullProfileBackupV1 =
        serde_json::from_str(&exported_json).expect("exported json parses cleanly");
    assert_eq!(parsed_backup.schema_version, FULL_PROFILE_SCHEMA_VERSION);
    assert_eq!(parsed_backup.echoes.len(), 1);
    assert_eq!(parsed_backup.resonator_builds.len(), 1);
    assert_eq!(parsed_backup.teams.len(), 1);
    assert_eq!(parsed_backup.keyboard_layout, KeyboardLayout::Qwerty);
    assert_eq!(parsed_backup.capture_settings, capture);
    assert_eq!(parsed_backup.overlay_settings, overlay);

    // Import into a brand-new empty DB
    let dest_state = test_state();
    let summary = import_full_profile_json_impl(&dest_state, &exported_json)
        .expect("import full profile into fresh DB");
    assert_eq!(summary.imported_echoes, 1);
    assert_eq!(summary.imported_builds, 1);
    assert_eq!(summary.imported_teams, 1);
    assert!(summary.settings_restored);
    assert!(summary.warnings.is_empty());

    assert_eq!(list_echoes_impl(&dest_state).expect("echoes"), vec![echo]);
    assert_eq!(
        list_resonator_builds_impl(&dest_state).expect("builds"),
        vec![build]
    );
    assert_eq!(list_teams_impl(&dest_state).expect("teams"), vec![team]);
    assert_eq!(
        get_keyboard_layout_impl(&dest_state).expect("layout"),
        KeyboardLayout::Qwerty
    );
    assert_eq!(
        get_capture_settings_impl(&dest_state).expect("capture"),
        capture
    );
    assert_eq!(
        dest_state.active_hotkeys().expect("active hotkeys"),
        capture.hotkeys
    );
    assert_eq!(
        get_overlay_settings_impl(&dest_state).expect("overlay"),
        overlay
    );

    // Unsupported schema rejected cleanly without modifying an empty target DB
    let clean_state = test_state();
    let mut wrong_schema = parsed_backup.clone();
    wrong_schema.schema_version = "wuwa_helper_profile_v999".to_string();
    let wrong_schema_json = serde_json::to_string(&wrong_schema).expect("serialize");
    let err = import_full_profile_json_impl(&clean_state, &wrong_schema_json)
        .expect_err("wrong schema must fail");
    assert_eq!(err.code, "INVALID_INPUT");
    assert!(list_echoes_impl(&clean_state).expect("echoes").is_empty());
    assert!(list_resonator_builds_impl(&clean_state)
        .expect("builds")
        .is_empty());
    assert!(list_teams_impl(&clean_state).expect("teams").is_empty());

    // Invalid overlay opacity rejected BEFORE writing echoes/builds/teams (no partial corruption)
    let mut bad_overlay = parsed_backup.clone();
    bad_overlay.overlay_settings.opacity = 0.2;
    let bad_overlay_json = serde_json::to_string(&bad_overlay).expect("serialize");
    let err = import_full_profile_json_impl(&clean_state, &bad_overlay_json)
        .expect_err("invalid overlay opacity must fail");
    assert_eq!(err.code, "INVALID_INPUT");
    assert!(list_echoes_impl(&clean_state).expect("echoes").is_empty());
    assert!(list_resonator_builds_impl(&clean_state)
        .expect("builds")
        .is_empty());
    assert!(list_teams_impl(&clean_state).expect("teams").is_empty());
    assert_eq!(
        get_keyboard_layout_impl(&clean_state).expect("layout untouched"),
        KeyboardLayout::Azerty
    );

    // Invalid hotkey rejected BEFORE writing any entities
    let mut bad_hotkey = parsed_backup.clone();
    bad_hotkey.capture_settings.hotkeys.toggle_run = "Ctrl+FakeKey".to_string();
    let bad_hotkey_json = serde_json::to_string(&bad_hotkey).expect("serialize");
    let err = import_full_profile_json_impl(&clean_state, &bad_hotkey_json)
        .expect_err("invalid hotkey must fail");
    assert_eq!(err.code, "INVALID_SHORTCUT");
    assert!(list_echoes_impl(&clean_state).expect("echoes").is_empty());
    assert_eq!(
        get_overlay_settings_impl(&clean_state).expect("overlay untouched"),
        OverlaySettings::default()
    );

    // Invalid team rejected BEFORE writing echoes/builds/settings
    let mut bad_team = parsed_backup;
    bad_team.teams[0].target_rotation_secs = -5.0;
    let bad_team_json = serde_json::to_string(&bad_team).expect("serialize");
    let err = import_full_profile_json_impl(&clean_state, &bad_team_json)
        .expect_err("invalid team must fail");
    assert_eq!(err.code, "DATA_VALIDATION");
    assert!(list_echoes_impl(&clean_state).expect("echoes").is_empty());
    assert!(list_resonator_builds_impl(&clean_state)
        .expect("builds")
        .is_empty());
}

#[test]
fn custom_stage_buffs_crud_validation_and_corrupt_json_fallback() {
    let state = test_state();

    // Initially empty
    assert!(list_custom_stage_buffs_impl(&state)
        .expect("empty list")
        .is_empty());

    // Upsert ToA and WhiWa presets
    let toa_preset = SavedStageBuffPreset {
        id: "preset-patch-2-8-f1".to_string(),
        name: "  Patch 2.8 — Hazard F1 Havoc +30%  ".to_string(),
        mode: "ToA".to_string(),
        patch_label: "2.8".to_string(),
        note: Some("Havoc DMG +30%, RES Shred 10%".to_string()),
        buffs: ActiveBuffs {
            elemental_dmg_bonus: 0.30,
            res_shred: 0.10,
            ..ActiveBuffs::default()
        },
    };
    let saved_toa =
        upsert_custom_stage_buff_impl(&state, toa_preset).expect("upsert ToA stage buff preset");
    assert_eq!(saved_toa.name, "Patch 2.8 — Hazard F1 Havoc +30%");

    let whiwa_preset = SavedStageBuffPreset {
        id: "preset-whiwa-seal".to_string(),
        name: "WhiWa — Reveler Captain's Seal".to_string(),
        mode: "WhiWa".to_string(),
        patch_label: "Cycle Nov 2026".to_string(),
        note: None,
        buffs: ActiveBuffs {
            atk_pct: 0.25,
            amplification_bonus: 0.20,
            ..ActiveBuffs::default()
        },
    };
    upsert_custom_stage_buff_impl(&state, whiwa_preset.clone()).expect("upsert WhiWa token preset");

    let listed = list_custom_stage_buffs_impl(&state).expect("list 2 presets");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0], saved_toa);
    assert_eq!(listed[1], whiwa_preset);

    // Update existing preset in place
    let mut updated_toa = saved_toa.clone();
    updated_toa.buffs.def_ignore = 0.15;
    upsert_custom_stage_buff_impl(&state, updated_toa.clone()).expect("update ToA preset");
    let after_update = list_custom_stage_buffs_impl(&state).expect("list after update");
    assert_eq!(after_update.len(), 2);
    assert_eq!(after_update[0], updated_toa);

    // Delete existing and non-existent presets
    assert!(delete_custom_stage_buff_impl(&state, "preset-patch-2-8-f1").expect("delete ok"));
    assert!(!delete_custom_stage_buff_impl(&state, "nonexistent").expect("delete missing"));
    assert_eq!(
        list_custom_stage_buffs_impl(&state).expect("remaining preset"),
        vec![whiwa_preset]
    );

    // Validation errors: empty id, empty name, invalid mode, negative def_ignore
    let empty_id = SavedStageBuffPreset {
        id: "   ".to_string(),
        name: "Valid Name".to_string(),
        mode: "ToA".to_string(),
        patch_label: "2.8".to_string(),
        note: None,
        buffs: ActiveBuffs::default(),
    };
    assert_eq!(
        upsert_custom_stage_buff_impl(&state, empty_id)
            .expect_err("empty id must fail")
            .code,
        "INVALID_INPUT"
    );

    let empty_name = SavedStageBuffPreset {
        id: "valid-id".to_string(),
        name: " ".to_string(),
        mode: "ToA".to_string(),
        patch_label: "2.8".to_string(),
        note: None,
        buffs: ActiveBuffs::default(),
    };
    assert_eq!(
        upsert_custom_stage_buff_impl(&state, empty_name)
            .expect_err("empty name must fail")
            .code,
        "INVALID_INPUT"
    );

    let bad_mode = SavedStageBuffPreset {
        id: "valid-id".to_string(),
        name: "Valid Name".to_string(),
        mode: "Hologram".to_string(),
        patch_label: "2.8".to_string(),
        note: None,
        buffs: ActiveBuffs::default(),
    };
    assert_eq!(
        upsert_custom_stage_buff_impl(&state, bad_mode)
            .expect_err("unsupported mode must fail")
            .code,
        "INVALID_INPUT"
    );

    let bad_buff = SavedStageBuffPreset {
        id: "valid-id".to_string(),
        name: "Bad Buff".to_string(),
        mode: "WhiWa".to_string(),
        patch_label: "2.8".to_string(),
        note: None,
        buffs: ActiveBuffs {
            def_ignore: -0.10,
            ..ActiveBuffs::default()
        },
    };
    assert_eq!(
        upsert_custom_stage_buff_impl(&state, bad_buff)
            .expect_err("negative def_ignore must fail")
            .code,
        "INVALID_STAT"
    );

    // Corrupt persisted JSON falls back cleanly to empty Vec
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(crate::state::CUSTOM_STAGE_BUFFS_KEY, "{not valid json")
            .expect("write corrupt json");
    }
    assert!(list_custom_stage_buffs_impl(&state)
        .expect("corrupt fallback")
        .is_empty());
}

#[test]
fn full_profile_backup_roundtrips_custom_stage_buffs_and_accepts_legacy_backups() {
    let source = test_state();
    let preset = SavedStageBuffPreset {
        id: "preset-whiwa-plunderer".to_string(),
        name: "WhiWa — Plunderer Captain's Seal".to_string(),
        mode: "WhiWa".to_string(),
        patch_label: "2.8".to_string(),
        note: Some("Electro DMG +40%".to_string()),
        buffs: ActiveBuffs {
            elemental_dmg_bonus: 0.40,
            atk_pct: 0.20,
            ..ActiveBuffs::default()
        },
    };
    upsert_custom_stage_buff_impl(&source, preset.clone()).expect("seed stage buff");

    let exported = export_full_profile_json_impl(&source).expect("export profile");
    let dest = test_state();
    let summary = import_full_profile_json_impl(&dest, &exported).expect("import profile");
    assert_eq!(summary.imported_stage_buffs, 1);
    assert_eq!(
        list_custom_stage_buffs_impl(&dest).expect("restored stage buffs"),
        vec![preset.clone()]
    );

    // Legacy backup JSON omitting `custom_stage_buffs` deserializes cleanly and keeps existing presets intact
    let mut legacy_value: serde_json::Value =
        serde_json::from_str(&exported).expect("parse exported json");
    if let Some(obj) = legacy_value.as_object_mut() {
        obj.remove("custom_stage_buffs");
    }
    let legacy_json = serde_json::to_string(&legacy_value).expect("serialize legacy json");
    let legacy_summary =
        import_full_profile_json_impl(&dest, &legacy_json).expect("import legacy profile");
    assert_eq!(legacy_summary.imported_stage_buffs, 0);
    assert_eq!(
        list_custom_stage_buffs_impl(&dest).expect("existing buffs preserved"),
        vec![preset]
    );
}

#[test]
fn evaluate_team_rotation_and_compare_weapons_return_active_passives_and_default_enabled_over_ipc()
{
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
        .expect("ages_of_harvest")
        .stats_for_rank(1)
        .expect("rank 1")
        .clone();

    let echoes = vec![
        sample_echo("j1", "Jue", EchoCost::Cost4, "Celestial Light", 0.09, 0.18),
        sample_echo(
            "j2",
            "Lightcrusher",
            EchoCost::Cost3,
            "Celestial Light",
            0.08,
            0.16,
        ),
        sample_echo(
            "j3",
            "Rocksteady Guardian",
            EchoCost::Cost3,
            "Celestial Light",
            0.08,
            0.16,
        ),
        sample_echo(
            "j4",
            "Clang Bang",
            EchoCost::Cost1,
            "Celestial Light",
            0.08,
            0.16,
        ),
        sample_echo(
            "j5",
            "Cruisewing",
            EchoCost::Cost1,
            "Celestial Light",
            0.08,
            0.16,
        ),
    ];
    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("seed echo");
    }

    // Verify EvaluateTeamRotationRequest defaults `apply_loadout_passives` to `true` when omitted in JSON
    let rotation_json = serde_json::json!({
        "name": "Jinhsi Passive Test",
        "target_duration_secs": 20.0,
        "members": [{
            "resonator": jinhsi,
            "weapon": ages,
            "echoes": echoes,
            "min_energy_regen": 1.0
        }],
        "steps": [{
            "resonator_id": "jinhsi",
            "label": "Illuminous Epiphany",
            "damage_kind": "Skill",
            "scaling_stat": "Atk",
            "skill_multiplier": 15.0,
            "hits": 1,
            "flat_damage_bonus": 0.0,
            "step_buffs": ActiveBuffs::default(),
            "negative_status": null
        }],
        "enemy": EnemyProfile::standard(100, 0.10),
        "toa_target": null
    });
    let ipc_rot_req: EvaluateTeamRotationRequest =
        serde_json::from_value(rotation_json).expect("deserialize EvaluateTeamRotationRequest");
    assert!(ipc_rot_req.apply_loadout_passives);
    let rot_input: TeamRotationInput = ipc_rot_req.into();
    let rot_summary = evaluate_team_rotation_impl(&rot_input).expect("evaluate rotation");
    let member_passives = rot_summary.member_contributions[0]
        .active_passives
        .as_ref()
        .expect("member active_passives returned");
    assert_eq!(member_passives.sonata_bonuses.len(), 1);
    assert_eq!(
        member_passives.sonata_bonuses[0].set_name,
        "Celestial Light"
    );
    assert_eq!(member_passives.sonata_bonuses[0].tier_activated, 5);
    assert_eq!(
        member_passives
            .main_slot_passive
            .as_ref()
            .map(|p| p.echo_name.as_str()),
        Some("Jue")
    );

    // Verify CompareWeaponsRequest defaults `apply_loadout_passives` to `true` when omitted in JSON
    let compare_json = serde_json::json!({
        "resonator": jinhsi,
        "constraints": OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 3,
            ..OptimizerConstraints::default()
        },
        "option_a": { "label": "Ages R1", "weapon": ages },
        "option_b": { "label": "Ages R1 B", "weapon": ages },
        "steps": [{
            "resonator_id": "jinhsi",
            "label": "Skill",
            "damage_kind": "Skill",
            "scaling_stat": "Atk",
            "skill_multiplier": 12.0,
            "hits": 1,
            "flat_damage_bonus": 0.0,
            "step_buffs": ActiveBuffs::default(),
            "negative_status": null
        }],
        "duration_secs": 20.0,
        "enemy": EnemyProfile::standard(100, 0.10),
        "min_energy_regen": 1.0
    });
    let cmp_req: CompareWeaponsRequest =
        serde_json::from_value(compare_json).expect("deserialize CompareWeaponsRequest");
    assert!(cmp_req.apply_loadout_passives);
    let cmp_res = compare_weapons_ab_impl(&state, &cmp_req).expect("compare weapons");
    let opt_a_passives = cmp_res
        .option_a
        .active_passives
        .as_ref()
        .expect("option_a active_passives returned");
    assert_eq!(opt_a_passives.sonata_bonuses[0].set_name, "Celestial Light");
    assert_eq!(opt_a_passives.sonata_bonuses[0].tier_activated, 5);
    assert_eq!(
        opt_a_passives
            .main_slot_passive
            .as_ref()
            .map(|p| p.echo_name.as_str()),
        Some("Jue")
    );
}

#[test]
fn optimize_echoes_dps_uses_static_resonator_scaling_defaults_and_validates_inputs() {
    let state = test_state();

    let echoes = vec![
        Echo {
            id: "c4_fleur".to_string(),
            name: "Reminiscence: Fleurdelys".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Windward Pilgrimage".to_string(),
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
            quantity: 1,
        },
        Echo {
            id: "c3_aero1".to_string(),
            name: "Cyan-Feathered Heron".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Aero),
            main_stat_value: 0.30,
            substats: vec![SubstatRoll {
                kind: SubstatKind::HpPct,
                value: 0.09,
            }],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "c3_aero2".to_string(),
            name: "Hoochief".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Aero),
            main_stat_value: 0.30,
            substats: vec![SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.168,
            }],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "c1_hp".to_string(),
            name: "Whiff Whaff".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::HpPct,
            main_stat_value: 0.228,
            substats: vec![SubstatRoll {
                kind: SubstatKind::HpPct,
                value: 0.09,
            }],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "c1_atk".to_string(),
            name: "Whiff Whaff".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.116,
            }],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "c1_hp2".to_string(),
            name: "Chirpuff".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::HpPct,
            main_stat_value: 0.228,
            substats: vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.084,
            }],
            locked_by_resonator: None,
            quantity: 1,
        },
    ];
    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("seed echo");
    }

    // Verify serde defaults: apply_loadout_passives = true, top_n = 5, active_buffs = default
    let req_json = serde_json::json!({
        "resonator_id": "cartethyia",
        "weapon_id": "emerald_of_genesis",
        "weapon_rank": 1,
        "constraints": {
            "max_cost": 12,
            "max_slots": 5,
            "required_sonata": ["Windward Pilgrimage", 5],
            "min_energy_regen_bonus": 0.0,
            "resonator_id": "cartethyia",
            "top_n": 3
        }
    });
    let request: OptimizeEchoesDpsRequest =
        serde_json::from_value(req_json).expect("deserialize OptimizeEchoesDpsRequest");
    assert!(request.apply_loadout_passives);
    assert_eq!(request.top_n, 5);
    assert!(request.active_buffs.is_zero());

    let result = optimize_echoes_dps_impl(&state, &request).expect("dps optimize cartethyia");
    assert!(!result.loadouts.is_empty());
    let top = &result.loadouts[0];
    assert!(top.echo_ids.iter().any(|id| id == "c1_hp"));
    assert!((top.relative_to_best_pct - 100.0).abs() < 1e-9);
    assert!(top.expected_damage > 0.0);
    let passives = top.active_passives.as_ref().expect("passives populated");
    assert_eq!(passives.sonata_bonuses[0].set_name, "Windward Pilgrimage");
    assert_eq!(
        passives
            .main_slot_passive
            .as_ref()
            .map(|p| p.echo_name.as_str()),
        Some("Reminiscence: Fleurdelys")
    );
    // Cartethyia scales on HP + Basic DMG
    assert!(result
        .top_substat_sensitivity
        .iter()
        .any(|g| g.substat == SubstatKind::HpPct));
    assert!(result
        .top_substat_sensitivity
        .iter()
        .any(|g| g.substat == SubstatKind::BasicDmgPct));

    // Reject invalid weapon rank
    let bad_rank = OptimizeEchoesDpsRequest {
        weapon_rank: 6,
        ..request.clone()
    };
    let rank_err = optimize_echoes_dps_impl(&state, &bad_rank).expect_err("reject rank 6");
    assert_eq!(rank_err.code, "INVALID_INPUT");

    // Reject unknown resonator ID
    let bad_res = OptimizeEchoesDpsRequest {
        resonator_id: "nonexistent".to_string(),
        ..request
    };
    let res_err = optimize_echoes_dps_impl(&state, &bad_res).expect_err("reject unknown res");
    assert_eq!(res_err.code, "NOT_FOUND");
}

#[test]
fn toa_vigor_plan_roundtrips_detects_conflicts_and_falls_back_on_corrupt_json() {
    let state = test_state();

    // Default empty plan evaluates cleanly to 0/30 crests with static floor resistances populated
    let initial = get_toa_vigor_plan_impl(&state).expect("get default toa vigor plan");
    assert!(!initial.plan.include_extended_hazard);
    assert!(initial.plan.assignments.is_empty());
    assert_eq!(initial.evaluation.max_possible_crests, 30);
    assert_eq!(initial.evaluation.total_expected_crests, 0);
    assert!(initial.evaluation.is_valid);
    let hazard_f1_slot = initial
        .evaluation
        .slots
        .iter()
        .find(|s| s.slot_id == "hazard_f1")
        .expect("hazard_f1 slot");
    assert!(hazard_f1_slot
        .resistant_elements
        .contains(&Element::Spectro));

    // Save 36-star plan with Shorekeeper over-budget (4 + 4 + 5 = 13 Vigor) and Havoc carry vs Hazard F4 (40% Havoc RES)
    let plan = ToaVigorPlan {
        include_extended_hazard: true,
        assignments: vec![
            ToaFloorAssignment {
                slot_id: "resonant_f4".to_string(),
                team_id: Some("team-jinhsi".to_string()),
                resonator_ids: vec![
                    "jinhsi".to_string(),
                    "zhezhi".to_string(),
                    "shorekeeper".to_string(),
                ],
                expected_crests: 3,
            },
            ToaFloorAssignment {
                slot_id: "echoing_f4".to_string(),
                team_id: Some("team-carlotta".to_string()),
                resonator_ids: vec![
                    "carlotta".to_string(),
                    "sanhua".to_string(),
                    "shorekeeper".to_string(),
                ],
                expected_crests: 3,
            },
            ToaFloorAssignment {
                slot_id: "hazard_f4".to_string(),
                team_id: Some("team-phrolova".to_string()),
                resonator_ids: vec![
                    "phrolova".to_string(),
                    "cantarella".to_string(),
                    "shorekeeper".to_string(),
                ],
                expected_crests: 3,
            },
        ],
    };

    let saved = save_toa_vigor_plan_impl(&state, plan.clone()).expect("save toa vigor plan");
    assert_eq!(saved.plan, plan);
    assert_eq!(saved.evaluation.max_possible_crests, 36);
    assert_eq!(saved.evaluation.total_expected_crests, 9);
    assert!(!saved.evaluation.is_valid);
    assert_eq!(
        saved.evaluation.over_budget_resonators,
        vec!["shorekeeper".to_string()]
    );
    // Phrolova & Cantarella (Havoc) face 40% Havoc RES on Hazard F4 (Hecate)
    assert!(saved
        .evaluation
        .resistance_conflicts
        .iter()
        .any(|c| c.slot_id == "hazard_f4"
            && c.resonator_id == "phrolova"
            && c.element == Element::Havoc));

    // Reload from SQLite matches persisted response
    let reloaded = get_toa_vigor_plan_impl(&state).expect("reload toa vigor plan");
    assert_eq!(reloaded, saved);

    // Corrupt JSON in app_settings falls back cleanly to default empty plan
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(crate::state::TOA_VIGOR_PLAN_KEY, "{broken json")
            .expect("write corrupt toa json");
    }
    let fallback = get_toa_vigor_plan_impl(&state).expect("fallback on corrupt json");
    assert!(fallback.plan.assignments.is_empty());
    assert!(!fallback.plan.include_extended_hazard);
    assert!(fallback.evaluation.is_valid);
}

#[test]
fn full_profile_backup_preserves_toa_vigor_plan_and_supports_legacy_backups() {
    let source = test_state();
    let plan = ToaVigorPlan {
        include_extended_hazard: true,
        assignments: vec![ToaFloorAssignment {
            slot_id: "hazard_f1".to_string(),
            team_id: Some("team-phrolova".to_string()),
            resonator_ids: vec![
                "phrolova".to_string(),
                "cantarella".to_string(),
                "shorekeeper".to_string(),
            ],
            expected_crests: 3,
        }],
    };
    save_toa_vigor_plan_impl(&source, plan.clone()).expect("seed toa vigor plan");

    let exported = export_full_profile_json_impl(&source).expect("export profile");
    let dest = test_state();
    import_full_profile_json_impl(&dest, &exported).expect("import profile");

    let restored = get_toa_vigor_plan_impl(&dest).expect("get restored toa vigor plan");
    assert_eq!(restored.plan, plan);
    assert_eq!(restored.evaluation.max_possible_crests, 36);
    assert_eq!(restored.evaluation.total_expected_crests, 3);

    // Legacy backup JSON omitting `toa_vigor_plan` deserializes cleanly and keeps existing plan intact
    let mut legacy_value: serde_json::Value =
        serde_json::from_str(&exported).expect("parse exported json");
    if let Some(obj) = legacy_value.as_object_mut() {
        obj.remove("toa_vigor_plan");
    }
    let legacy_json = serde_json::to_string(&legacy_value).expect("serialize legacy json");
    import_full_profile_json_impl(&dest, &legacy_json).expect("import legacy profile");

    let still_present =
        get_toa_vigor_plan_impl(&dest).expect("existing toa plan preserved on legacy import");
    assert_eq!(still_present.plan, plan);
}

#[test]
fn scan_screen_echo_dual_pass_selects_parse_with_more_substats() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(900)
        .build()
        .expect("synthetic frame");
    let (_, _, panel_w, panel_h) = profile
        .echo_details_panel
        .to_pixel_bounds(640, 360)
        .expect("panel bounds");

    // Preprocessed pass (padded +32px on both axes) returns 2 substats + warning,
    // while raw RGBA pass returns all 5 substats cleanly — dual-pass must pick the 5-substat result.
    let mut source_raw_wins = MemoryFrameSource::new([frame.clone()]);
    let ocr_raw_wins = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == panel_w + 32 && crop.height() == panel_h + 32 {
            Ok(
                "Reminiscence: Fenrico +25\nCOST 4\nCrit. DMG 44.0%\nATK 150\n+ ATK 7.9%\n+ Energy Regen 9.2%\n??? garbled\n"
                    .to_string(),
            )
        } else {
            Ok(
                "Reminiscence: Fenrico +25\nCOST 4\nCrit. DMG 44.0%\nATK 150\n+ ATK 7.9%\n+ Resonance Skill DMG Bonus 9.4%\n+ Basic Attack DMG Bonus 10.9%\n+ Energy Regen 9.2%\n+ HP 320\n"
                    .to_string(),
            )
        }
    });

    let parsed = scan_screen_echo_with_sources(&mut source_raw_wins, &ocr_raw_wins, &profile)
        .expect("dual-pass echo scan");
    assert_eq!(parsed.echoes.len(), 1);
    assert_eq!(parsed.echoes[0].substats.len(), 5);
    assert!(parsed.warnings.is_empty());

    // Conversely, when Pass 1 (preprocessed dark-on-white) returns 5 substats cleanly,
    // Pass 1 wins immediately even if Pass 2 would return fewer substats.
    let mut source_preproc_wins = MemoryFrameSource::new([frame]);
    let ocr_preproc_wins = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == panel_w + 32 && crop.height() == panel_h + 32 {
            Ok(
                "Havoc Dreadmane +25\nCOST 3\nHavoc DMG Bonus 30.0%\nATK 100\nATK 8.6%\nCrit. DMG 19.8%\nHeavy Attack DMG Bonus 10.1%\nATK 50\nResonance Liberation 8.6%\nDMG Bonus\n"
                    .to_string(),
            )
        } else {
            Ok("Havoc Dreadmane +25\nCOST 3\nHavoc DMG Bonus 30.0%\n".to_string())
        }
    });

    let parsed_preproc =
        scan_screen_echo_with_sources(&mut source_preproc_wins, &ocr_preproc_wins, &profile)
            .expect("dual-pass preproc wins");
    assert_eq!(parsed_preproc.echoes.len(), 1);
    assert_eq!(parsed_preproc.echoes[0].substats.len(), 5);
    assert!(parsed_preproc.warnings.is_empty());
}

#[test]
fn test_capture_diagnostics_reports_resolution_brightness_black_frame_and_png_previews() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let custom_timer_roi = NormalizedRect {
        x: 0.42,
        y: 0.09,
        w: 0.15,
        h: 0.07,
    };
    let timer_glyph_rect = NormalizedRect {
        x: custom_timer_roi.x + custom_timer_roi.w * 0.35,
        y: custom_timer_roi.y + custom_timer_roi.h * 0.35,
        w: custom_timer_roi.w * 0.25,
        h: custom_timer_roi.h * 0.25,
    };
    let bright_frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_500)
        .background([60, 70, 90, 255])
        .boss_hp_pct(80.0)
        .fill_rect(timer_glyph_rect, [245, 245, 245, 255])
        .build()
        .expect("bright frame");
    let black_frame =
        Frame::try_new(2_000, 640, 360, vec![0u8; 640 * 360 * 4]).expect("black frame");

    let mut source = MemoryFrameSource::new([bright_frame, black_frame]);
    let ocr = StubOcrEngine::fixed("04:52:03");
    let settings_ok = CaptureSettings {
        capture_target: "auto".to_string(),
        hud_profile: "16:9".to_string(),
        roi_overrides: RoiOverrides {
            stage_timer: Some(custom_timer_roi),
            echo_details_panel: None,
            resonator_panel: None,
            whiwa_score: None,
        },
        ..CaptureSettings::default()
    };

    let diag_ok = test_capture_diagnostics_with_sources(&mut source, Some(&ocr), &settings_ok)
        .expect("diagnostics for bright frame");
    assert_eq!(diag_ok.capture_target, "auto");
    assert_eq!(diag_ok.hud_profile, "16:9");
    assert_eq!(diag_ok.frame_width, 640);
    assert_eq!(diag_ok.frame_height, 360);
    assert_eq!(diag_ok.timer_roi, custom_timer_roi);
    assert!(diag_ok.mean_brightness > 40.0);
    assert!(!diag_ok.is_likely_black_frame);
    assert!(!diag_ok.pause_modal_visible);
    assert_eq!(diag_ok.raw_timer_ocr.as_deref(), Some("04:52:03"));
    assert!(diag_ok
        .parsed_timer_secs
        .is_some_and(|secs| (secs - 292.03).abs() < 1e-9));
    assert!(diag_ok
        .timer_crop_png_base64
        .starts_with("data:image/png;base64,"));
    assert!(diag_ok
        .timer_bw_png_base64
        .starts_with("data:image/png;base64,"));

    // Verify both PNG data URLs decode cleanly as valid PNG images
    for data_url in [&diag_ok.timer_crop_png_base64, &diag_ok.timer_bw_png_base64] {
        let b64 = data_url
            .strip_prefix("data:image/png;base64,")
            .expect("png data url prefix");
        let bytes = BASE64_STANDARD.decode(b64).expect("decode png base64");
        let decoded = image::load_from_memory(&bytes).expect("decode valid PNG");
        assert!(decoded.width() > 0 && decoded.height() > 0);
    }

    let settings_black = CaptureSettings {
        capture_target: "window:42".to_string(),
        hud_profile: "21:9".to_string(),
        ..CaptureSettings::default()
    };
    let diag_black = test_capture_diagnostics_with_sources(&mut source, None, &settings_black)
        .expect("diagnostics for black frame");
    assert_eq!(diag_black.capture_target, "window:42");
    assert_eq!(diag_black.hud_profile, "21:9");
    assert_eq!(
        diag_black.timer_roi,
        HudCalibrationProfile::default_21_9().stage_timer
    );
    assert!(diag_black.mean_brightness < 1.0);
    assert!(diag_black.is_likely_black_frame);
    assert_eq!(diag_black.raw_timer_ocr, None);
    assert_eq!(diag_black.parsed_timer_secs, None);
}

#[test]
fn roi_overrides_roundtrip_and_invalid_rect_rejection() {
    let state = test_state();

    let timer_override = NormalizedRect {
        x: 0.43,
        y: 0.11,
        w: 0.14,
        h: 0.065,
    };
    let echo_override = NormalizedRect {
        x: 0.66,
        y: 0.12,
        w: 0.34,
        h: 0.78,
    };
    let resonator_override = NormalizedRect {
        x: 0.09,
        y: 0.09,
        w: 0.29,
        h: 0.40,
    };
    let whiwa_override = NormalizedRect {
        x: 0.02,
        y: 0.22,
        w: 0.15,
        h: 0.11,
    };
    let valid = CaptureSettings {
        roi_overrides: RoiOverrides {
            stage_timer: Some(timer_override),
            echo_details_panel: Some(echo_override),
            resonator_panel: Some(resonator_override),
            whiwa_score: Some(whiwa_override),
        },
        ..CaptureSettings::default()
    };
    let saved = update_capture_settings_impl(&state, valid).expect("save valid roi overrides");
    assert_eq!(saved.roi_overrides.stage_timer, Some(timer_override));
    assert_eq!(saved.roi_overrides.echo_details_panel, Some(echo_override));
    assert_eq!(
        saved.roi_overrides.resonator_panel,
        Some(resonator_override)
    );
    assert_eq!(saved.roi_overrides.whiwa_score, Some(whiwa_override));

    let reloaded = get_capture_settings_impl(&state).expect("reload roi overrides");
    assert_eq!(reloaded, saved);
    let resolved = resolved_hud_profile(&reloaded);
    assert_eq!(resolved.stage_timer, timer_override);
    assert_eq!(resolved.echo_details_panel, echo_override);
    assert_eq!(resolved.resonator_panel, resonator_override);
    assert_eq!(resolved.whiwa_score, whiwa_override);

    // Reject NaN, Inf, out-of-range x/y, and out-of-range w/h with INVALID_INPUT
    let invalid_rects = [
        NormalizedRect {
            x: f32::NAN,
            y: 0.1,
            w: 0.2,
            h: 0.2,
        },
        NormalizedRect {
            x: 0.1,
            y: f32::INFINITY,
            w: 0.2,
            h: 0.2,
        },
        NormalizedRect {
            x: -0.01,
            y: 0.1,
            w: 0.2,
            h: 0.2,
        },
        NormalizedRect {
            x: 1.0,
            y: 0.1,
            w: 0.2,
            h: 0.2,
        },
        NormalizedRect {
            x: 0.1,
            y: 0.1,
            w: 0.005,
            h: 0.2,
        },
        NormalizedRect {
            x: 0.1,
            y: 0.1,
            w: 0.2,
            h: 1.05,
        },
        NormalizedRect {
            x: 0.995,
            y: 0.1,
            w: 0.05,
            h: 0.2,
        },
    ];

    for bad_rect in invalid_rects {
        let bad_timer = CaptureSettings {
            roi_overrides: RoiOverrides {
                stage_timer: Some(bad_rect),
                ..RoiOverrides::default()
            },
            ..CaptureSettings::default()
        };
        let err = update_capture_settings_impl(&state, bad_timer)
            .expect_err("invalid stage_timer override must fail");
        assert_eq!(err.code, "INVALID_INPUT");

        let bad_echo = CaptureSettings {
            roi_overrides: RoiOverrides {
                echo_details_panel: Some(bad_rect),
                ..RoiOverrides::default()
            },
            ..CaptureSettings::default()
        };
        let err = update_capture_settings_impl(&state, bad_echo)
            .expect_err("invalid echo_details_panel override must fail");
        assert_eq!(err.code, "INVALID_INPUT");

        let bad_resonator = CaptureSettings {
            roi_overrides: RoiOverrides {
                resonator_panel: Some(bad_rect),
                ..RoiOverrides::default()
            },
            ..CaptureSettings::default()
        };
        let err = update_capture_settings_impl(&state, bad_resonator)
            .expect_err("invalid resonator_panel override must fail");
        assert_eq!(err.code, "INVALID_INPUT");

        let bad_whiwa = CaptureSettings {
            roi_overrides: RoiOverrides {
                whiwa_score: Some(bad_rect),
                ..RoiOverrides::default()
            },
            ..CaptureSettings::default()
        };
        let err = update_capture_settings_impl(&state, bad_whiwa)
            .expect_err("invalid whiwa_score override must fail");
        assert_eq!(err.code, "INVALID_INPUT");
    }
}

#[test]
fn test_echo_capture_diagnostics_returns_valid_pngs_parsed_echoes_and_black_frame_flag() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let bright_frame = SyntheticHudBuilder::new(1920, 1080, profile)
        .timestamp_ms(3_000)
        .background([45, 50, 68, 255])
        .build()
        .expect("bright 1080p frame");
    let black_frame =
        Frame::try_new(4_000, 640, 360, vec![0u8; 640 * 360 * 4]).expect("black frame");

    let mut source = MemoryFrameSource::new([bright_frame, black_frame]);
    let echo_ocr_text = "Nightmare: Hecate\nCOST 4\nDream of the Lost\nCrit. Rate 22.0%\nCrit. DMG 18.6%\nCrit. Rate 8.7%\nATK 9.4%\nResonance Skill DMG Bonus 8.6%\nEnergy Regen 10.0%";
    let ocr = StubOcrEngine::fixed(echo_ocr_text);

    let custom_echo_roi = NormalizedRect {
        x: 0.66,
        y: 0.11,
        w: 0.32,
        h: 0.80,
    };
    let settings_ok = CaptureSettings {
        capture_target: "auto".to_string(),
        hud_profile: "16:9".to_string(),
        roi_overrides: RoiOverrides {
            stage_timer: None,
            echo_details_panel: Some(custom_echo_roi),
            resonator_panel: None,
            whiwa_score: None,
        },
        ..CaptureSettings::default()
    };

    let diag_ok = test_echo_capture_diagnostics_with_sources(&mut source, Some(&ocr), &settings_ok)
        .expect("echo diagnostics for bright frame");
    assert_eq!(diag_ok.capture_target, "auto");
    assert_eq!(diag_ok.hud_profile, "16:9");
    assert_eq!(diag_ok.frame_width, 1920);
    assert_eq!(diag_ok.frame_height, 1080);
    assert_eq!(diag_ok.echo_roi, custom_echo_roi);
    assert!(diag_ok.mean_brightness > 30.0);
    assert!(!diag_ok.is_likely_black_frame);
    assert!(diag_ok
        .raw_ocr_text
        .as_deref()
        .is_some_and(|raw| raw.contains("Nightmare: Hecate")));

    let parsed = diag_ok.parsed_card.as_ref().expect("parsed echo card");
    assert_eq!(parsed.echoes.len(), 1);
    assert_eq!(parsed.echoes[0].substats.len(), 5);

    // Both PNG data URLs must decode cleanly and respect preview downscaling max dimension
    for data_url in [
        &diag_ok.echo_crop_png_base64,
        &diag_ok.echo_preprocessed_png_base64,
    ] {
        let b64 = data_url
            .strip_prefix("data:image/png;base64,")
            .expect("png data url prefix");
        let bytes = BASE64_STANDARD.decode(b64).expect("decode png base64");
        let decoded = image::load_from_memory(&bytes).expect("decode valid PNG");
        assert!(decoded.width() > 0 && decoded.height() > 0);
        assert!(decoded.width() <= ECHO_DIAG_PREVIEW_MAX_DIM);
        assert!(decoded.height() <= ECHO_DIAG_PREVIEW_MAX_DIM);
    }

    let settings_black = CaptureSettings {
        capture_target: "window:99".to_string(),
        hud_profile: "21:9".to_string(),
        ..CaptureSettings::default()
    };
    let diag_black = test_echo_capture_diagnostics_with_sources(&mut source, None, &settings_black)
        .expect("echo diagnostics for black frame");
    assert_eq!(diag_black.capture_target, "window:99");
    assert_eq!(diag_black.hud_profile, "21:9");
    assert_eq!(
        diag_black.echo_roi,
        HudCalibrationProfile::default_21_9().echo_details_panel
    );
    assert!(diag_black.mean_brightness < 1.0);
    assert!(diag_black.is_likely_black_frame);
    assert_eq!(diag_black.raw_ocr_text, None);
    assert_eq!(diag_black.parsed_card, None);
}

#[test]
fn advise_echo_tuning_impl_computes_exact_odds_and_maps_domain_errors() {
    use wuwa_domain::echo::{SubstatRoll, TuningAdviceVerdict, TuningStrategyProfile};

    // +10 with 1 Crit (CritRate) -> 3/11 = 27.27% Double Crit -> Roll
    let roll_advice = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.084,
            },
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.090,
            },
        ],
        desired_substats: vec![
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
        ],
        target_min_roll_value: Some(2.0),
        strategy: TuningStrategyProfile::default(),
        stock_quantity: 1,
    })
    .expect("valid tuning advice");

    assert_eq!(roll_advice.unlocked_slots, 2);
    assert_eq!(roll_advice.remaining_slots, 3);
    assert!((roll_advice.double_crit_probability_pct - (3.0 / 11.0 * 100.0)).abs() < 1e-9);
    assert_eq!(roll_advice.remaining_tuners, 30);
    assert_eq!(roll_advice.remaining_premium_tubes, 26);
    assert_eq!(roll_advice.verdict, TuningAdviceVerdict::Roll);
    assert!(roll_advice.beat_target_rv_probability_pct.is_some());

    // Duplicate substats must return a structured IpcError
    let err = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.084,
            },
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.093,
            },
        ],
        desired_substats: vec![],
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::default(),
        stock_quantity: 1,
    })
    .expect_err("duplicate substats must return IpcError");
    assert_eq!(err.code, "DUPLICATE_SUBSTAT");
}

#[test]
fn optimize_team_echoes_and_equip_team_loadouts_roundtrip_conflict_free() {
    use wuwa_domain::echo::{EchoCost, MainStatKind, SubstatRoll};

    let state = test_state();

    let seed_echo = |id: &str,
                     name: &str,
                     cost: EchoCost,
                     main_stat: MainStatKind,
                     val: f64,
                     cr: f64,
                     locked: Option<&str>| Echo {
        id: id.to_string(),
        name: name.to_string(),
        cost,
        sonata_set: "Celestial Light".to_string(),
        main_stat_kind: main_stat,
        main_stat_value: val,
        substats: vec![SubstatRoll {
            kind: SubstatKind::CritRate,
            value: cr,
        }],
        locked_by_resonator: locked.map(str::to_string),
        quantity: 1,
    };

    let echoes = vec![
        seed_echo(
            "te-1",
            "Jue",
            EchoCost::Cost4,
            MainStatKind::CritRate,
            0.22,
            0.105,
            Some("zhezhi"),
        ),
        seed_echo(
            "te-2",
            "Mourning Aix",
            EchoCost::Cost4,
            MainStatKind::CritDmg,
            0.44,
            0.084,
            None,
        ),
        seed_echo(
            "te-3",
            "Lightcrusher",
            EchoCost::Cost3,
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            0.075,
            None,
        ),
        seed_echo(
            "te-4",
            "Rocksteady Guardian",
            EchoCost::Cost3,
            MainStatKind::ElementalDmg(Element::Glacio),
            0.30,
            0.063,
            None,
        ),
        seed_echo(
            "te-ext",
            "Dreamless",
            EchoCost::Cost4,
            MainStatKind::CritRate,
            0.22,
            0.105,
            Some("changli"),
        ),
    ];
    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("seed echo");
    }

    let make_member_req = |resonator_id: &str, weapon_id: &str| TeamEchoAllocateMemberRequest {
        resonator_id: resonator_id.to_string(),
        weapon_id: weapon_id.to_string(),
        weapon_rank: 1,
        constraints: OptimizerConstraints {
            max_cost: 7,
            max_slots: 2,
            required_sonata: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: Some(resonator_id.to_string()),
            top_n: 1,
            ..OptimizerConstraints::default()
        },
        active_buffs: ActiveBuffs::default(),
    };

    let result = optimize_team_echoes_impl(
        &state,
        &OptimizeTeamEchoesRequest {
            members: vec![
                make_member_req("jinhsi", "ages_of_harvest"),
                make_member_req("zhezhi", "red_spring"),
            ],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        },
    )
    .expect("optimize_team_echoes succeeds");

    assert!(result.all_members_satisfied);
    assert_eq!(result.allocations.len(), 2);

    let jinhsi_ids = result.allocations[0]
        .loadout
        .as_ref()
        .expect("jinhsi loadout")
        .echo_ids
        .clone();
    let zhezhi_ids = result.allocations[1]
        .loadout
        .as_ref()
        .expect("zhezhi loadout")
        .echo_ids
        .clone();

    // Zero overlap and external Changli lock never touched
    let jinhsi_set: HashSet<&String> = jinhsi_ids.iter().collect();
    let zhezhi_set: HashSet<&String> = zhezhi_ids.iter().collect();
    assert!(jinhsi_set.is_disjoint(&zhezhi_set));
    assert!(!jinhsi_set.contains(&"te-ext".to_string()));
    assert!(!zhezhi_set.contains(&"te-ext".to_string()));

    // Equip both loadouts atomically in one transaction
    let equipped = equip_team_echo_loadouts_impl(
        &state,
        &[
            TeamEquipAssignment {
                resonator_id: "jinhsi".to_string(),
                echo_ids: jinhsi_ids.clone(),
            },
            TeamEquipAssignment {
                resonator_id: "zhezhi".to_string(),
                echo_ids: zhezhi_ids.clone(),
            },
        ],
    )
    .expect("equip_team_echo_loadouts succeeds");
    assert_eq!(equipped, jinhsi_ids.len() + zhezhi_ids.len());

    let stored = list_echoes_impl(&state).expect("list echoes after team equip");
    for id in &jinhsi_ids {
        let echo = stored.iter().find(|e| e.id == *id).expect("echo exists");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("jinhsi"));
    }
    for id in &zhezhi_ids {
        let echo = stored.iter().find(|e| e.id == *id).expect("echo exists");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("zhezhi"));
    }
    let ext = stored.iter().find(|e| e.id == "te-ext").expect("ext echo");
    assert_eq!(ext.locked_by_resonator.as_deref(), Some("changli"));

    // Duplicate echo_id across members must fail with DATA_VALIDATION
    let dup_err = equip_team_echo_loadouts_impl(
        &state,
        &[
            TeamEquipAssignment {
                resonator_id: "jinhsi".to_string(),
                echo_ids: vec!["te-1".to_string()],
            },
            TeamEquipAssignment {
                resonator_id: "zhezhi".to_string(),
                echo_ids: vec!["te-1".to_string()],
            },
        ],
    )
    .expect_err("duplicate echo across members must fail");
    assert_eq!(dup_err.code, "DATA_VALIDATION");

    // Invalid weapon rank returns INVALID_INPUT
    let bad_rank = optimize_team_echoes_impl(
        &state,
        &OptimizeTeamEchoesRequest {
            members: vec![TeamEchoAllocateMemberRequest {
                weapon_rank: 9,
                ..make_member_req("jinhsi", "ages_of_harvest")
            }],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        },
    )
    .expect_err("invalid weapon rank must fail");
    assert_eq!(bad_rank.code, "INVALID_INPUT");
}

#[test]
fn compare_weapons_ab_and_team_rotation_apply_resonator_sequences_s0_to_s6() {
    use wuwa_domain::model::{DamageKind, ScalingStat};
    use wuwa_domain::rotation::ComparisonWinner;
    use wuwa_domain::stats::ActiveBuffs;

    let state = test_state();
    let dataset = state.dataset();
    let camellya = dataset
        .require_resonator("camellya")
        .expect("camellya")
        .base_stats_lvl90
        .clone();
    let zhezhi = dataset
        .require_resonator("zhezhi")
        .expect("zhezhi")
        .base_stats_lvl90
        .clone();
    let red_spring = dataset
        .require_weapon("red_spring")
        .expect("red_spring")
        .stats_for_rank(1)
        .expect("r1")
        .clone();
    let emerald = dataset
        .require_weapon("emerald_of_genesis")
        .expect("emerald_of_genesis")
        .stats_for_rank(1)
        .expect("r1")
        .clone();
    let cosmic = dataset
        .require_weapon("cosmic_ripples")
        .expect("cosmic_ripples")
        .stats_for_rank(1)
        .expect("r1")
        .clone();

    let echo = Echo {
        id: "cam-c4".to_string(),
        name: "Nightmare: Crownless".to_string(),
        cost: EchoCost::Cost4,
        sonata_set: "Sun-sinking Eclipse".to_string(),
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
        quantity: 1,
    };
    upsert_echo_impl(&state, &echo).expect("seed echo");

    let camellya_steps = vec![RotationStep {
        resonator_id: "camellya".to_string(),
        label: "Sweet Dream Spin".to_string(),
        damage_kind: DamageKind::Basic,
        scaling_stat: ScalingStat::Atk,
        skill_multiplier: 12.0,
        hits: 2,
        flat_damage_bonus: 0.0,
        step_buffs: ActiveBuffs::default(),
        negative_status: None,
    }];

    // 1. Same weapon: S2 strictly beats S0
    let s0_vs_s2_req = CompareWeaponsRequest {
        resonator: camellya.clone(),
        constraints: OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 1,
            ..OptimizerConstraints::default()
        },
        option_a: WeaponOption {
            label: "Emerald R1 + S0".to_string(),
            weapon: emerald.clone(),
        },
        option_b: WeaponOption {
            label: "Emerald R1 + S2".to_string(),
            weapon: emerald.clone(),
        },
        steps: camellya_steps.clone(),
        duration_secs: 25.0,
        enemy: EnemyProfile::standard(100, 0.10),
        min_energy_regen: 1.0,
        apply_loadout_passives: true,
        option_a_sequence: 0,
        option_b_sequence: 2,
    };
    let s0_vs_s2 = compare_weapons_ab_impl(&state, &s0_vs_s2_req).expect("s0 vs s2");
    assert_eq!(s0_vs_s2.winner, ComparisonWinner::OptionB);
    assert!(s0_vs_s2.option_b.team_dps > s0_vs_s2.option_a.team_dps);
    assert!(s0_vs_s2.dps_delta_pct > 15.0);

    // 2. Pull value comparison: Red Spring R1 + S0 vs Emerald of Genesis R1 + S2
    let pull_value_req = CompareWeaponsRequest {
        option_a: WeaponOption {
            label: "Red Spring R1 + S0".to_string(),
            weapon: red_spring.clone(),
        },
        option_b: WeaponOption {
            label: "Emerald R1 + S2".to_string(),
            weapon: emerald.clone(),
        },
        option_a_sequence: 0,
        option_b_sequence: 2,
        ..s0_vs_s2_req.clone()
    };
    let pull_value = compare_weapons_ab_impl(&state, &pull_value_req).expect("pull value");
    assert!(pull_value.option_a.team_dps > 0.0);
    assert!(pull_value.option_b.team_dps > 0.0);
    // Emerald R1 + S2 (CR+ER+28%CD+35%Basic) matches or exceeds Red Spring R1 + S0 on Basic hits
    assert_ne!(pull_value.winner, ComparisonWinner::Tie);

    // 3. Rejects sequence > 6 with INVALID_INPUT
    let bad_seq = CompareWeaponsRequest {
        option_b_sequence: 7,
        ..s0_vs_s2_req
    };
    let err = compare_weapons_ab_impl(&state, &bad_seq).expect_err("seq 7 must fail");
    assert_eq!(err.code, "INVALID_INPUT");

    // 4. evaluate_team_rotation_request_impl applies member_sequences (DPS + sequence ER)
    let base_rot_req = EvaluateTeamRotationRequest {
        name: "Camellya + Zhezhi".to_string(),
        target_duration_secs: 25.0,
        members: vec![
            TeamMemberBuild {
                resonator: camellya.clone(),
                weapon: red_spring,
                echoes: vec![echo],
                min_energy_regen: 1.0,
            },
            TeamMemberBuild {
                resonator: zhezhi,
                weapon: cosmic,
                echoes: vec![],
                min_energy_regen: 1.25,
            },
        ],
        steps: vec![
            RotationStep {
                resonator_id: "camellya".to_string(),
                label: "Sweet Dream Spin".to_string(),
                damage_kind: DamageKind::Basic,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 12.0,
                hits: 2,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
            RotationStep {
                resonator_id: "zhezhi".to_string(),
                label: "Stroke of Genius".to_string(),
                damage_kind: DamageKind::Basic,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 4.5,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
        ],
        enemy: EnemyProfile::standard(100, 0.10),
        toa_target: None,
        apply_loadout_passives: true,
        member_sequences: vec![0, 0],
        negative_status_procs: Vec::new(),
    };

    let s0_team =
        evaluate_team_rotation_request_impl(&state, &base_rot_req).expect("s0 team rotation");
    let mut seq_team_req = base_rot_req.clone();
    seq_team_req.member_sequences = vec![2, 1]; // Camellya S2, Zhezhi S1 (+10% CR, +15% ER)
    let s2_team =
        evaluate_team_rotation_request_impl(&state, &seq_team_req).expect("s2 team rotation");

    assert!(s2_team.team_dps > s0_team.team_dps);
    // Zhezhi S1 adds +15% ER, raising her effective ER and clearing any deficit
    assert!(
        s2_team.member_contributions[1].energy_regen
            > s0_team.member_contributions[1].energy_regen + 0.14
    );

    let mut bad_team_seq = base_rot_req;
    bad_team_seq.member_sequences = vec![0, 8];
    let team_err = evaluate_team_rotation_request_impl(&state, &bad_team_seq)
        .expect_err("team seq 8 must fail");
    assert_eq!(team_err.code, "INVALID_INPUT");
}

#[test]
fn triage_echo_inventory_command_evaluates_sqlite_echoes_against_all_static_resonators() {
    use wuwa_domain::echo::EchoTriageVerdict;

    let state = test_state();

    // Empty inventory returns clean zeroed summary.
    let empty_summary = triage_echo_inventory_impl(&state).expect("empty triage");
    assert_eq!(empty_summary.total_evaluated, 0);
    assert!(empty_summary.items.is_empty());

    let echoes = vec![
        // Double-Crit Cost-4 on Dream of the Lost -> Keep, top fit Phrolova
        Echo {
            id: "tri-phrolova".to_string(),
            name: "Hecate".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Dream of the Lost".to_string(),
            main_stat_kind: MainStatKind::CritDmg,
            main_stat_value: 0.44,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.198,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.094,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.101,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        // +0 HP% Cost-1 on Windward Pilgrimage -> UpgradeCandidate, top fit Cartethyia
        Echo {
            id: "tri-cartethyia".to_string(),
            name: "Galespirit".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Windward Pilgrimage".to_string(),
            main_stat_kind: MainStatKind::HpPct,
            main_stat_value: 0.228,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 1,
        },
        // +25 DEF% Cost-1 on Halo of Starry Radiance -> Keep, top fit Mornye
        Echo {
            id: "tri-mornye".to_string(),
            name: "Starlight Sprite".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Halo of Starry Radiance".to_string(),
            main_stat_kind: MainStatKind::DefPct,
            main_stat_value: 0.18,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.124,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.128,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 390.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        // Off-element Cost-3 Aero DMG on Molten Rift -> Discard
        Echo {
            id: "tri-off-elem".to_string(),
            name: "Violet-Feathered Heron".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Molten Rift".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Aero),
            main_stat_value: 0.30,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 1,
        },
    ];

    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("upsert triage echo");
    }

    let summary = triage_echo_inventory_impl(&state).expect("triage inventory");
    assert_eq!(summary.total_evaluated, 4);
    assert_eq!(summary.keep_count, 2);
    assert_eq!(summary.upgrade_count, 1);
    assert_eq!(summary.discard_count, 1);

    let phrolova_item = summary
        .items
        .iter()
        .find(|item| item.echo_id == "tri-phrolova")
        .expect("phrolova item");
    assert_eq!(phrolova_item.verdict, EchoTriageVerdict::Keep);
    assert_eq!(phrolova_item.top_fits[0].resonator_id, "phrolova");

    let cart_item = summary
        .items
        .iter()
        .find(|item| item.echo_id == "tri-cartethyia")
        .expect("cartethyia item");
    assert_eq!(cart_item.verdict, EchoTriageVerdict::UpgradeCandidate);
    assert_eq!(cart_item.top_fits[0].resonator_id, "cartethyia");

    let mornye_item = summary
        .items
        .iter()
        .find(|item| item.echo_id == "tri-mornye")
        .expect("mornye item");
    assert_eq!(mornye_item.verdict, EchoTriageVerdict::Keep);
    assert_eq!(mornye_item.top_fits[0].resonator_id, "mornye");

    let off_elem_item = summary
        .items
        .iter()
        .find(|item| item.echo_id == "tri-off-elem")
        .expect("off-element item");
    assert_eq!(off_elem_item.verdict, EchoTriageVerdict::Discard);
    assert!(!off_elem_item.main_stat_matches_sonata);
}

#[test]
fn persist_scanned_echoes_dedup_saves_unseen_ignores_duplicates_and_builds_toasts() {
    use wuwa_data::import::ParsedDiscordCard;

    let state = test_state();

    let complete_echo = Echo {
        id: "discord-echo-1".to_string(),
        name: "Havoc Dreadmane".to_string(),
        cost: EchoCost::Cost3,
        sonata_set: "Dream of the Lost".to_string(),
        main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
        main_stat_value: 0.30,
        substats: vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.081,
            },
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.186,
            },
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.094,
            },
            SubstatRoll {
                kind: SubstatKind::FlatAtk,
                value: 50.0,
            },
            SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.100,
            },
        ],
        locked_by_resonator: None,
        quantity: 1,
    };

    // First persistence saves the unseen Echo with a deterministic `scan-` ID.
    let (saved_first, dup_first) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&complete_echo))
            .expect("first dedup persist");
    assert_eq!(saved_first.len(), 1);
    assert_eq!(dup_first, 0);
    assert!(saved_first[0].id.starts_with("scan-"));

    let saved_card = ParsedDiscordCard {
        resonator_name: None,
        resonator_level: None,
        weapon_name: None,
        weapon_rank: None,
        echoes: saved_first.clone(),
        warnings: Vec::new(),
        raw_ocr_text: None,
    };
    let saved_toast = build_scan_toast_payload("f10", Ok((&saved_card, &saved_first, dup_first)));
    assert_eq!(saved_toast.source, "f10");
    assert_eq!(saved_toast.status, "saved");
    assert_eq!(saved_toast.title, "Havoc Dreadmane");
    assert_eq!(saved_toast.substat_count, 5);
    assert_eq!(saved_toast.saved_count, 1);
    assert_eq!(saved_toast.duplicate_count, 0);
    assert!(saved_toast.detail.contains("5/5 substats"));

    // Second persistence of same Echo (even with reordered substats) is deduplicated against SQLite.
    let mut reordered_dup = complete_echo.clone();
    reordered_dup.substats.reverse();
    let (saved_second, dup_second) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&reordered_dup))
            .expect("second dedup persist");
    assert!(saved_second.is_empty());
    assert_eq!(dup_second, 1);
    assert_eq!(list_echoes_impl(&state).expect("list echoes").len(), 1);

    let dup_toast =
        build_scan_toast_payload("watch_scan", Ok((&saved_card, &saved_second, dup_second)));
    assert_eq!(dup_toast.status, "duplicate");
    assert_eq!(dup_toast.saved_count, 0);
    assert_eq!(dup_toast.duplicate_count, 1);
    assert!(dup_toast.detail.contains("doublon"));

    // Partial Echo (< 5 substats) persists and reports `"partial"` status.
    let partial_echo = Echo {
        id: "discord-echo-1".to_string(),
        name: "Reminiscence: Fenrico".to_string(),
        cost: EchoCost::Cost4,
        sonata_set: "Dream of the Lost".to_string(),
        main_stat_kind: MainStatKind::CritDmg,
        main_stat_value: 0.44,
        substats: vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.087,
            },
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.079,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 430.0,
            },
        ],
        locked_by_resonator: None,
        quantity: 1,
    };
    let (saved_partial, dup_partial) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&partial_echo))
            .expect("partial persist");
    assert_eq!(saved_partial.len(), 1);
    assert_eq!(dup_partial, 0);
    assert_ne!(saved_partial[0].id, saved_first[0].id);
    assert_eq!(list_echoes_impl(&state).expect("list 2 echoes").len(), 2);

    let partial_card = ParsedDiscordCard {
        resonator_name: None,
        resonator_level: None,
        weapon_name: None,
        weapon_rank: None,
        echoes: saved_partial.clone(),
        warnings: Vec::new(),
        raw_ocr_text: None,
    };
    let partial_toast =
        build_scan_toast_payload("f10", Ok((&partial_card, &saved_partial, dup_partial)));
    assert_eq!(partial_toast.status, "partial");
    assert_eq!(partial_toast.substat_count, 3);
    assert!(partial_toast.detail.contains("3/5 substats"));

    // Error toast reports `"error"` status and error details.
    let err = IpcError::new("CAPTURE_UNAVAILABLE", "screen capture blocked");
    let err_toast = build_scan_toast_payload("f10", Err(&err));
    assert_eq!(err_toast.status, "error");
    assert_eq!(err_toast.saved_count, 0);
    assert!(err_toast.detail.contains("CAPTURE_UNAVAILABLE"));
    assert_eq!(SCANNER_ECHO_TOAST_EVENT, "scanner://echo-toast");
}

#[test]
fn merge_scanned_roster_links_overview_then_weapon_tab_and_preserves_fields() {
    let state = test_state();

    // Pass 1: Character Menu -> Overview scan for Jinhsi Lv.90 S2 (no weapon on this tab)
    let overview_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Jinhsi\nLv. 90/90\nSequence 2",
        state.dataset(),
    )
    .expect("parse overview");
    let build_after_overview = merge_scanned_roster_into_build(&state, &overview_scan, None)
        .expect("merge overview")
        .expect("saved build");
    assert_eq!(build_after_overview.resonator_id, "jinhsi");
    assert_eq!(build_after_overview.level, 90);
    assert_eq!(build_after_overview.sequence_node, 2);
    assert_eq!(build_after_overview.weapon_id, None);
    assert_eq!(build_after_overview.weapon_level, 1);
    assert_eq!(build_after_overview.weapon_rank, 0);

    // Pass 2: Character Menu -> Weapon tab scan (only weapon + rank visible; uses fallback_resonator_id)
    let weapon_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Ages of Harvest\nLv. 90/90\nSyntonize Rank 3",
        state.dataset(),
    )
    .expect("parse weapon tab");
    let build_after_weapon = merge_scanned_roster_into_build(&state, &weapon_scan, Some("jinhsi"))
        .expect("merge weapon tab")
        .expect("updated build");
    assert_eq!(build_after_weapon.resonator_id, "jinhsi");
    assert_eq!(build_after_weapon.level, 90); // preserved!
    assert_eq!(build_after_weapon.sequence_node, 2); // preserved!
    assert_eq!(
        build_after_weapon.weapon_id.as_deref(),
        Some("ages_of_harvest")
    );
    assert_eq!(build_after_weapon.weapon_rank, 3);

    // Reload from SQLite and verify persistence
    let stored = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].resonator_id, "jinhsi");
    assert_eq!(stored[0].weapon_id.as_deref(), Some("ages_of_harvest"));
    assert_eq!(stored[0].weapon_rank, 3);
    assert_eq!(stored[0].sequence_node, 2);
}

#[test]
fn test_roster_capture_diagnostics_and_right_panel_fallback() {
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use base64::Engine as _;
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let bright_frame = SyntheticHudBuilder::new(1920, 1080, profile.clone())
        .timestamp_ms(5_000)
        .background([40, 46, 62, 255])
        .build()
        .expect("bright frame");
    let black_frame =
        Frame::try_new(6_000, 640, 360, vec![0u8; 640 * 360 * 4]).expect("black frame");

    let mut source = MemoryFrameSource::new([bright_frame.clone(), black_frame]);
    let ocr = StubOcrEngine::fixed("Phrolova\nLv. 90/90\nSequence 1");

    let custom_roi = NormalizedRect {
        x: 0.09,
        y: 0.08,
        w: 0.29,
        h: 0.41,
    };
    let settings = CaptureSettings {
        capture_target: "auto".to_string(),
        hud_profile: "16:9".to_string(),
        roi_overrides: RoiOverrides {
            resonator_panel: Some(custom_roi),
            ..RoiOverrides::default()
        },
        ..CaptureSettings::default()
    };

    let diag = test_roster_capture_diagnostics_with_sources(
        &mut source,
        Some(&ocr),
        &settings,
        state.dataset(),
    )
    .expect("roster diagnostics");
    assert_eq!(diag.resonator_roi, custom_roi);
    assert!(!diag.looks_black);
    assert!(diag.mean_luma > 25.0);
    assert!(diag
        .raw_crop_png_base64
        .starts_with("data:image/png;base64,"));
    assert!(diag
        .preprocessed_png_base64
        .starts_with("data:image/png;base64,"));
    for data_url in [&diag.raw_crop_png_base64, &diag.preprocessed_png_base64] {
        let b64 = data_url
            .strip_prefix("data:image/png;base64,")
            .expect("png prefix");
        let bytes = BASE64_STANDARD.decode(b64).expect("decode b64");
        let img = image::load_from_memory(&bytes).expect("valid png");
        assert!(img.width() > 0 && img.height() > 0);
    }
    let parsed = diag.parsed.expect("parsed roster item");
    assert_eq!(parsed.resonator_id.as_deref(), Some("phrolova"));
    assert_eq!(parsed.resonator_level, Some(90));
    assert_eq!(parsed.sequence, Some(1));

    // Black frame detection
    let diag_black = test_roster_capture_diagnostics_with_sources(
        &mut source,
        None,
        &CaptureSettings::default(),
        state.dataset(),
    )
    .expect("black frame diagnostics");
    assert!(diag_black.looks_black);
    assert!(diag_black.mean_luma < 1.0);
    assert_eq!(diag_black.parsed, None);

    // One-shot scan via scan_screen_roster_with_sources persists to SQLite
    let mut scan_source = MemoryFrameSource::new([bright_frame]);
    let scan_ocr = StubOcrEngine::fixed("Lethean Elegy\nLv. 90/90\nRank 2\nEquipped by Phrolova");
    let scan_res =
        scan_screen_roster_with_sources(&state, &mut scan_source, &scan_ocr, &profile, None)
            .expect("one-shot roster scan");
    assert!(scan_res.updated);
    assert_eq!(scan_res.scanned.source_screen, "backpack_weapon");
    let saved = scan_res.saved_build.expect("saved build");
    assert_eq!(saved.resonator_id, "phrolova");
    assert_eq!(saved.weapon_id.as_deref(), Some("lethean_elegy"));
    assert_eq!(saved.weapon_rank, 2);
}

#[test]
fn import_community_roster_json_cmd_persists_echoes_and_builds_in_sqlite() {
    let state = test_state();
    let payload = r#"{
        "characters": [
            {
                "name": "Camellya",
                "level": 90,
                "sequence": 1,
                "weapon": { "name": "Red Spring", "rank": 2 }
            },
            {
                "name": "NotARealResonator",
                "level": 50
            }
        ],
        "echoes": [
            {
                "id": "roster-echo-1",
                "name": "Dreamless",
                "cost": 4,
                "sonata": "Sun-sinking Eclipse",
                "main_stat": { "stat": "Crit Rate", "value": "22%" },
                "substats": [
                    { "stat": "Crit DMG", "value": "19.8%" },
                    { "stat": "ATK%", "value": "9.4%" }
                ],
                "equippedBy": "Camellya"
            }
        ]
    }"#;

    let summary = import_community_roster_json_impl(&state, payload)
        .expect("import community roster into sqlite");
    assert_eq!(summary.builds_imported, 1);
    assert_eq!(summary.echoes_imported, 1);
    assert_eq!(summary.skipped_characters.len(), 1);
    assert!(summary.skipped_echoes.is_empty());
    assert_eq!(summary.builds.len(), 1);

    let stored_builds = list_resonator_builds_impl(&state).expect("list stored builds");
    assert_eq!(stored_builds.len(), 1);
    assert_eq!(stored_builds[0].resonator_id, "camellya");
    assert_eq!(stored_builds[0].weapon_id.as_deref(), Some("red_spring"));
    assert_eq!(stored_builds[0].weapon_rank, 2);
    assert_eq!(stored_builds[0].sequence_node, 1);

    let stored_echoes = list_echoes_impl(&state).expect("list stored echoes");
    assert_eq!(stored_echoes.len(), 1);
    assert_eq!(stored_echoes[0].id, "roster-echo-1");
}

#[test]
fn echo_ocr_commands_fuzzy_normalize_sonata_echo_names_and_infer_missing_cost() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let raw_ocr = r#"
Reminiscence: Fenrco +25
Crit. DMG 44.0%
+ Crit. Rate 8.7%
+ ATK 9.4%
Sonata Effect
Drearn of the Lost (3/3)
"#;

    let parsed = parse_discord_card_ocr_with_dataset_impl(raw_ocr, state.dataset())
        .expect("parse discord card ocr with dataset");
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert_eq!(parsed.echoes.len(), 1);
    assert_eq!(parsed.echoes[0].name, "Reminiscence: Fenrico");
    assert_eq!(parsed.echoes[0].sonata_set, "Dream of the Lost");
    assert_eq!(parsed.echoes[0].cost, EchoCost::Cost4);

    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_200)
        .build()
        .expect("synthetic screen frame");
    let mut source = MemoryFrameSource::new([frame]);
    let ocr = StubOcrEngine::fixed(
        "Nightrnare: Mourning Aix +25\nCrit. Rate 22.0%\nCrit. DMG 18.6%\nSonata: Halo of Stary Radiance",
    );

    let scanned =
        scan_screen_echo_with_sources(&mut source, &ocr, &profile).expect("scan screen echo");
    assert_eq!(scanned.echoes.len(), 1);
    assert_eq!(scanned.echoes[0].name, "Nightmare: Mourning Aix");
    assert_eq!(scanned.echoes[0].sonata_set, "Halo of Starry Radiance");
    assert_eq!(scanned.echoes[0].cost, EchoCost::Cost4);
}

#[test]
fn test_capture_diagnostics_includes_whiwa_score_previews_and_hardened_ocr() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let custom_whiwa_roi = NormalizedRect {
        x: 0.02,
        y: 0.22,
        w: 0.14,
        h: 0.10,
    };
    let timer_glyph_rect = NormalizedRect {
        x: profile.stage_timer.x + profile.stage_timer.w * 0.35,
        y: profile.stage_timer.y + profile.stage_timer.h * 0.35,
        w: profile.stage_timer.w * 0.25,
        h: profile.stage_timer.h * 0.25,
    };
    let whiwa_glyph_rect = NormalizedRect {
        x: custom_whiwa_roi.x + custom_whiwa_roi.w * 0.35,
        y: custom_whiwa_roi.y + custom_whiwa_roi.h * 0.35,
        w: custom_whiwa_roi.w * 0.25,
        h: custom_whiwa_roi.h * 0.25,
    };
    let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(5_000)
        .background([55, 65, 85, 255])
        .fill_rect(timer_glyph_rect, [245, 245, 245, 255])
        .fill_rect(whiwa_glyph_rect, [245, 245, 245, 255])
        .build()
        .expect("synthetic frame");
    let mut source = MemoryFrameSource::new([frame]);
    let (_, _, timer_w, timer_h) = profile
        .stage_timer
        .to_pixel_bounds(1280, 720)
        .expect("timer bounds");
    let ocr = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
            Ok("01:45:20".to_string())
        } else {
            Ok("Score: 2,45O".to_string())
        }
    });

    let settings = CaptureSettings {
        capture_target: "auto".to_string(),
        hud_profile: "16:9".to_string(),
        roi_overrides: RoiOverrides {
            whiwa_score: Some(custom_whiwa_roi),
            ..RoiOverrides::default()
        },
        ..CaptureSettings::default()
    };

    let diag = test_capture_diagnostics_with_sources(&mut source, Some(&ocr), &settings)
        .expect("capture diagnostics with whiwa");
    assert_eq!(diag.whiwa_score_roi, Some(custom_whiwa_roi));
    assert_eq!(diag.raw_whiwa_score_ocr.as_deref(), Some("Score: 2,45O"));
    assert_eq!(diag.parsed_whiwa_score, Some(2_450));

    for data_url in [
        diag.whiwa_score_crop_png_base64
            .as_deref()
            .expect("whiwa crop png"),
        diag.whiwa_score_bw_png_base64
            .as_deref()
            .expect("whiwa bw png"),
    ] {
        let b64 = data_url
            .strip_prefix("data:image/png;base64,")
            .expect("png data url prefix");
        let bytes = BASE64_STANDARD.decode(b64).expect("decode png base64");
        let decoded = image::load_from_memory(&bytes).expect("decode valid PNG");
        assert!(decoded.width() > 0 && decoded.height() > 0);
    }
}

#[test]
fn update_combat_run_note_persists_in_sqlite_and_validates_limits() {
    let state = test_state();

    let _ = run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f1"), Some(28_000.0))
        .expect("demo run");
    let runs = list_combat_runs_impl(&state, 10).expect("list runs");
    assert_eq!(runs.len(), 1);
    let run_id = runs[0].id.clone();
    assert_eq!(runs[0].note, None);

    assert!(
        update_combat_run_note_impl(&state, &run_id, "  Food buff + 24s rot  ")
            .expect("update note")
    );

    let updated_runs = list_combat_runs_impl(&state, 10).expect("relist runs");
    assert_eq!(updated_runs[0].note.as_deref(), Some("Food buff + 24s rot"));

    let report = get_combat_run_report_impl(&state, &run_id).expect("load report with note");
    assert_eq!(report.note.as_deref(), Some("Food buff + 24s rot"));

    // Clear note with empty/whitespace string
    assert!(update_combat_run_note_impl(&state, &run_id, "   ").expect("clear note"));
    let cleared_runs = list_combat_runs_impl(&state, 10).expect("list cleared runs");
    assert_eq!(cleared_runs[0].note, None);
    let cleared_report =
        get_combat_run_report_impl(&state, &run_id).expect("load report after clear");
    assert_eq!(cleared_report.note, None);

    // Missing run ID returns Ok(false)
    assert!(!update_combat_run_note_impl(&state, "nonexistent-run", "test").expect("missing id"));

    // Blank run ID or > 280 char note rejected with INVALID_INPUT
    let blank_err =
        update_combat_run_note_impl(&state, "  ", "note").expect_err("blank id must fail");
    assert_eq!(blank_err.code, "INVALID_INPUT");

    let long_note = "a".repeat(281);
    let long_err =
        update_combat_run_note_impl(&state, &run_id, &long_note).expect_err("long note must fail");
    assert_eq!(long_err.code, "INVALID_INPUT");
}

#[test]
fn dashboard_capture_exclusion_guard_tracks_nested_refcount_cleanly() {
    let state = test_state();
    assert_eq!(state.active_dashboard_capture_exclusions(), 0);

    {
        let _outer = super::DashboardCaptureExclusionGuard::acquire_counter_only(&state);
        assert_eq!(state.active_dashboard_capture_exclusions(), 1);

        {
            let _inner = super::DashboardCaptureExclusionGuard::acquire_counter_only(&state);
            assert_eq!(state.active_dashboard_capture_exclusions(), 2);
        }

        // Still excluded while outer Watch & Scan guard is alive.
        assert_eq!(state.active_dashboard_capture_exclusions(), 1);
    }

    // Restored to 0 once all nested guards drop.
    assert_eq!(state.active_dashboard_capture_exclusions(), 0);
}

#[test]
fn weapon_scan_prefers_last_scanned_resonator_over_incompatible_ui_fallback() {
    let state = test_state();

    let phrolova_overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 0",
        state.dataset(),
    )
    .expect("parse phrolova overview");
    let saved_overview = merge_scanned_roster_into_build(&state, &phrolova_overview, None)
        .expect("merge phrolova overview")
        .expect("saved phrolova build");
    assert_eq!(saved_overview.resonator_id, "phrolova");
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("last scanned resonator")
            .as_deref(),
        Some("phrolova")
    );

    let weapon_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 90/90\nSyntonize Rank 1",
        state.dataset(),
    )
    .expect("parse lethean elegy weapon tab");
    assert_eq!(weapon_scan.resonator_id, None);
    assert_eq!(weapon_scan.weapon_id.as_deref(), Some("lethean_elegy"));

    // Even when UI fallback points to Jinhsi (Broadblade), the Rectifier weapon must attach
    // to last-scanned Phrolova instead of overwriting Jinhsi.
    let saved_weapon = merge_scanned_roster_into_build(&state, &weapon_scan, Some("jinhsi"))
        .expect("merge weapon scan")
        .expect("updated phrolova build");
    assert_eq!(saved_weapon.resonator_id, "phrolova");
    assert_eq!(saved_weapon.weapon_id.as_deref(), Some("lethean_elegy"));
    assert_eq!(saved_weapon.weapon_rank, 1);

    let stored = list_resonator_builds_impl(&state).expect("list stored builds");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].resonator_id, "phrolova");
    assert_eq!(stored[0].weapon_id.as_deref(), Some("lethean_elegy"));
}

#[test]
fn weapon_scan_rejects_incompatible_fallback_resonator() {
    let state = test_state();

    // Seed Jinhsi (Broadblade) directly in SQLite without setting last_scanned_resonator_id.
    let jinhsi_build = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 90,
        sequence_node: 1,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: "2026-12-01T10:00:00Z".to_string(),
    };
    upsert_resonator_build_impl(&state, &jinhsi_build).expect("seed jinhsi build");
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("fresh state has no last scanned resonator"),
        None
    );

    // Scan Lethean Elegy (Rectifier) with incompatible Broadblade fallback ("jinhsi").
    let weapon_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 90/90\nSyntonize Rank 2",
        state.dataset(),
    )
    .expect("parse lethean elegy weapon tab");
    assert_eq!(weapon_scan.resonator_id, None);
    assert_eq!(weapon_scan.weapon_id.as_deref(), Some("lethean_elegy"));

    let merged = merge_scanned_roster_into_build(&state, &weapon_scan, Some("jinhsi"))
        .expect("merge should succeed with None");
    assert_eq!(merged, None);

    // Jinhsi build must remain completely untouched.
    let stored = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].resonator_id, "jinhsi");
    assert_eq!(stored[0].weapon_id.as_deref(), Some("ages_of_harvest"));
    assert_eq!(stored[0].weapon_rank, 1);
}

#[test]
fn resonance_chain_scan_updates_last_scanned_resonator_sequence() {
    let state = test_state();

    let verina_overview = wuwa_data::import::parse_roster_screen_ocr(
        "Verina\nLv. 80/90\nSequence 2",
        state.dataset(),
    )
    .expect("parse verina overview");
    let saved_overview = merge_scanned_roster_into_build(&state, &verina_overview, None)
        .expect("merge verina overview")
        .expect("saved verina build");
    assert_eq!(saved_overview.resonator_id, "verina");
    assert_eq!(saved_overview.level, 80);
    assert_eq!(saved_overview.sequence_node, 2);

    let chain_scan = wuwa_data::import::ScannedRosterItem {
        source_screen: "resonator_chain".to_string(),
        resonator_id: None,
        resonator_name: None,
        resonator_level: None,
        sequence: Some(6),
        weapon_id: None,
        weapon_name: None,
        weapon_level: None,
        weapon_rank: None,
        forte_levels: None,
        forte_bonus_nodes_unlocked: None,
        overview_stats: None,
        warnings: Vec::new(),
        raw_ocr_text: None,
    };
    let updated = merge_scanned_roster_into_build(&state, &chain_scan, None)
        .expect("merge resonance chain scan")
        .expect("updated verina build");
    assert_eq!(updated.resonator_id, "verina");
    assert_eq!(updated.level, 80);
    assert_eq!(updated.sequence_node, 6);

    let stored = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].resonator_id, "verina");
    assert_eq!(stored[0].sequence_node, 6);
}

#[test]
fn overlay_settings_hud_mode_persists_and_rejects_invalid() {
    let state = test_state();

    for mode in ["auto", "toa", "whiwa", "scan"] {
        let saved = update_overlay_settings_impl(
            &state,
            OverlaySettings {
                hud_mode: mode.to_string(),
                ..OverlaySettings::default()
            },
        )
        .expect("valid hud_mode must save");
        assert_eq!(saved.hud_mode, mode);

        let reloaded = get_overlay_settings_impl(&state).expect("reload overlay settings");
        assert_eq!(reloaded.hud_mode, mode);
    }

    let err = update_overlay_settings_impl(
        &state,
        OverlaySettings {
            hud_mode: "invalid_mode".to_string(),
            ..OverlaySettings::default()
        },
    )
    .expect_err("invalid hud_mode must be rejected");
    assert_eq!(err.code, "INVALID_INPUT");

    // Previous valid hud_mode ("scan") remains persisted.
    let after_err = get_overlay_settings_impl(&state).expect("settings intact after error");
    assert_eq!(after_err.hud_mode, "scan");
}

#[test]
fn weapon_scan_persists_weapon_level_on_resonator_build() {
    let state = test_state();

    let phrolova_overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 1",
        state.dataset(),
    )
    .expect("parse phrolova overview");
    let saved_overview = merge_scanned_roster_into_build(&state, &phrolova_overview, None)
        .expect("merge overview")
        .expect("saved overview build");
    assert_eq!(saved_overview.weapon_id, None);
    assert_eq!(saved_overview.weapon_level, 1);
    assert_eq!(saved_overview.weapon_rank, 0);

    let weapon_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 80/80\nSyntonize Rank 2",
        state.dataset(),
    )
    .expect("parse weapon scan with Lv.80");
    assert_eq!(weapon_scan.weapon_level, Some(80));
    assert_eq!(weapon_scan.weapon_rank, Some(2));

    let saved_weapon = merge_scanned_roster_into_build(&state, &weapon_scan, None)
        .expect("merge weapon scan")
        .expect("updated build");
    assert_eq!(saved_weapon.resonator_id, "phrolova");
    assert_eq!(saved_weapon.weapon_id.as_deref(), Some("lethean_elegy"));
    assert_eq!(saved_weapon.weapon_level, 80);
    assert_eq!(saved_weapon.weapon_rank, 2);

    let persisted = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].weapon_level, 80);
    assert_eq!(persisted[0].weapon_rank, 2);
}

#[test]
fn test_capture_diagnostics_reports_boss_hp_active_slot_and_resonance_chain_sequence() {
    use wuwa_capture::replay::MemoryFrameSource;

    let profile = HudCalibrationProfile::default_16_9();
    let combat_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(9_000)
        .background([30, 35, 45, 255])
        .boss_hp_pct(65.0)
        .active_slot(2)
        .build()
        .expect("synthetic combat frame");

    // Build a synthetic 1280x720 Resonance Chain screen with S1..=S3 unlocked (warm gold)
    // and the 5th left-sidebar star tab highlighted gold over a dark slate sidebar.
    let width = 1280u32;
    let height = 720u32;
    let mut chain_rgba = [24u8, 28, 36, 255].repeat((width * height) as usize);
    let paint_rect = |buf: &mut [u8], rect: NormalizedRect, color: [u8; 4]| {
        let (x0, y0, rw, rh) = rect
            .to_pixel_bounds(width, height)
            .expect("valid rect bounds");
        for py in y0..(y0 + rh) {
            for px in x0..(x0 + rw) {
                let idx = ((py * width + px) * 4) as usize;
                buf[idx..idx + 4].copy_from_slice(&color);
            }
        }
    };
    let gold = [235, 205, 115, 255];
    // Highlight left half of star tab gold, leaving dark slate around it so both tab_gold and tab_dark thresholds pass.
    paint_rect(
        &mut chain_rgba,
        NormalizedRect {
            x: 0.028,
            y: 0.650,
            w: 0.016,
            h: 0.040,
        },
        gold,
    );
    // Paint S1, S2, S3 sequence node centers warm gold (matching calibrated 16:9 centers).
    for (nx, ny) in [(0.4943_f32, 0.8999_f32), (0.5994, 0.8522), (0.6822, 0.7607)] {
        paint_rect(
            &mut chain_rgba,
            NormalizedRect {
                x: nx - 0.012,
                y: ny - 0.020,
                w: 0.024,
                h: 0.040,
            },
            gold,
        );
    }
    let chain_frame =
        Frame::try_new(9_500, width, height, chain_rgba).expect("synthetic chain frame");

    let mut source = MemoryFrameSource::new([combat_frame, chain_frame]);
    let settings = CaptureSettings {
        capture_target: "auto".to_string(),
        hud_profile: "16:9".to_string(),
        ..CaptureSettings::default()
    };

    let combat_diag = test_capture_diagnostics_with_sources(&mut source, None, &settings)
        .expect("combat capture diagnostics");
    assert!(
        combat_diag
            .boss_hp_pct
            .is_some_and(|hp| (hp - 65.0).abs() < 6.0),
        "expected boss_hp_pct near 65%, got {:?}",
        combat_diag.boss_hp_pct
    );
    assert_eq!(combat_diag.active_slot, Some(2));
    assert_eq!(combat_diag.resonance_chain_sequence, None);

    let chain_diag = test_capture_diagnostics_with_sources(&mut source, None, &settings)
        .expect("chain capture diagnostics");
    assert_eq!(chain_diag.resonance_chain_sequence, Some(3));
}

#[test]
fn smart_scan_frame_echo_panel_persists_echo_and_deduplicates() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (_, _, echo_w, echo_h) = profile
        .echo_details_panel
        .to_pixel_bounds(1280, 720)
        .expect("echo panel bounds");

    let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(1_000)
        .background([24, 28, 36, 255])
        .build()
        .expect("synthetic echo frame");

    let echo_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_echo_panel = (crop.width() == echo_w && crop.height() == echo_h)
            || (crop.width() == echo_w + 32 && crop.height() == echo_h + 32);
        if is_echo_panel {
            Ok(
                "Reminiscence: Fenrico +25\nCOST 4\nCrit. DMG 44.0%\nATK 150\n+ Crit. Rate 8.7%\n+ ATK 9.4%\n+ Resonance Skill DMG Bonus 9.4%\n+ Basic Attack DMG Bonus 10.9%\n+ Energy Regen 9.2%\nSonata Effect\nDream of the Lost (3/3)\n"
                    .to_string(),
            )
        } else {
            Ok(String::new())
        }
    });

    // First F10 scan persists the Echo from a single frame.
    let mut source1 = MemoryFrameSource::new([frame.clone()]);
    let outcome1 = smart_scan_frame_with_sources(&state, &mut source1, &echo_ocr, &profile)
        .expect("smart scan echo outcome");
    match outcome1 {
        SmartScanOutcome::Echoes {
            card,
            saved_count,
            duplicate_count,
            toast,
        } => {
            assert_eq!(card.echoes.len(), 1);
            assert_eq!(card.echoes[0].name, "Reminiscence: Fenrico");
            assert_eq!(card.echoes[0].sonata_set, "Dream of the Lost");
            assert_eq!(saved_count, 1);
            assert_eq!(duplicate_count, 0);
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.saved_count, 1);
        }
        other => panic!("expected SmartScanOutcome::Echoes, got {other:?}"),
    }

    let stored = list_echoes_impl(&state).expect("list stored echoes");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Reminiscence: Fenrico");

    // Second F10 scan of the exact same Echo detects duplicate without adding a copy.
    let mut source2 = MemoryFrameSource::new([frame]);
    let outcome2 = smart_scan_frame_with_sources(&state, &mut source2, &echo_ocr, &profile)
        .expect("smart scan duplicate echo");
    match outcome2 {
        SmartScanOutcome::Echoes {
            saved_count,
            duplicate_count,
            toast,
            ..
        } => {
            assert_eq!(saved_count, 0);
            assert_eq!(duplicate_count, 1);
            assert_eq!(toast.status, "duplicate");
        }
        other => panic!("expected SmartScanOutcome::Echoes (duplicate), got {other:?}"),
    }
    assert_eq!(list_echoes_impl(&state).expect("still 1 echo").len(), 1);
}

#[test]
fn smart_scan_frame_falls_back_to_overview_weapon_and_resonance_chain_s6() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let width = 1280u32;
    let height = 720u32;
    let (_, _, res_w, res_h) = profile
        .resonator_panel
        .to_pixel_bounds(width, height)
        .expect("resonator panel bounds");

    let menu_frame = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(2_000)
        .background([24, 28, 36, 255])
        .build()
        .expect("synthetic menu frame");

    // 1. Resonator Overview frame (no Echo on right) -> falls back to Roster and saves Phrolova.
    let overview_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_left_panel = (crop.width() == res_w && crop.height() == res_h)
            || (crop.width() == res_w + 32 && crop.height() == res_h + 32);
        if is_left_panel {
            Ok("Phrolova\nLv. 90/90\nSequence 0".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut overview_source = MemoryFrameSource::new([menu_frame.clone()]);
    let overview_outcome =
        smart_scan_frame_with_sources(&state, &mut overview_source, &overview_ocr, &profile)
            .expect("smart scan overview");
    match overview_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(result.updated);
            let saved = result.saved_build.expect("saved phrolova build");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(saved.level, 90);
            assert_eq!(saved.sequence_node, 0);
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.saved_count, 1);
        }
        other => panic!("expected SmartScanOutcome::Roster for Overview, got {other:?}"),
    }

    // 2. Weapon frame immediately following Overview -> links Lethean Elegy Lv.90 to Phrolova.
    let weapon_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_left_panel = (crop.width() == res_w && crop.height() == res_h)
            || (crop.width() == res_w + 32 && crop.height() == res_h + 32);
        if is_left_panel {
            Ok("Lethean Elegy\nLv. 90/90\nSyntonize Rank 1".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut weapon_source = MemoryFrameSource::new([menu_frame]);
    let weapon_outcome =
        smart_scan_frame_with_sources(&state, &mut weapon_source, &weapon_ocr, &profile)
            .expect("smart scan weapon");
    match weapon_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(result.updated);
            let saved = result.saved_build.expect("updated phrolova build");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(saved.weapon_id.as_deref(), Some("lethean_elegy"));
            assert_eq!(saved.weapon_level, 90);
            assert_eq!(saved.weapon_rank, 1);
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.saved_count, 1);
        }
        other => panic!("expected SmartScanOutcome::Roster for Weapon, got {other:?}"),
    }

    // 3. Resonance Chain S6 frame (synthetic 6-node gold chain + star sidebar, empty OCR)
    //    -> updates Phrolova to sequence_node == 6 without losing her weapon.
    let mut chain_rgba = [24u8, 28, 36, 255].repeat((width * height) as usize);
    let paint_rect = |buf: &mut [u8], rect: NormalizedRect, color: [u8; 4]| {
        let (x0, y0, rw, rh) = rect
            .to_pixel_bounds(width, height)
            .expect("valid rect bounds");
        for py in y0..(y0 + rh) {
            for px in x0..(x0 + rw) {
                let idx = ((py * width + px) * 4) as usize;
                buf[idx..idx + 4].copy_from_slice(&color);
            }
        }
    };
    let gold = [235, 205, 115, 255];
    paint_rect(
        &mut chain_rgba,
        NormalizedRect {
            x: 0.028,
            y: 0.650,
            w: 0.016,
            h: 0.040,
        },
        gold,
    );
    for (nx, ny) in [
        (0.4943_f32, 0.8999_f32),
        (0.5994, 0.8522),
        (0.6822, 0.7607),
        (0.7460, 0.6301),
        (0.7944, 0.4729),
        (0.8036, 0.2597),
    ] {
        paint_rect(
            &mut chain_rgba,
            NormalizedRect {
                x: nx - 0.012,
                y: ny - 0.020,
                w: 0.024,
                h: 0.040,
            },
            gold,
        );
    }
    let chain_frame =
        Frame::try_new(3_000, width, height, chain_rgba).expect("synthetic s6 chain frame");
    let mut chain_source = MemoryFrameSource::new([chain_frame]);
    let empty_ocr = StubOcrEngine::fixed("");
    let chain_outcome =
        smart_scan_frame_with_sources(&state, &mut chain_source, &empty_ocr, &profile)
            .expect("smart scan resonance chain s6");
    match chain_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert_eq!(result.scanned.source_screen, "resonator_chain");
            assert_eq!(result.scanned.sequence, Some(6));
            assert!(result.updated);
            let saved = result.saved_build.expect("updated s6 build");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(saved.sequence_node, 6);
            assert_eq!(saved.weapon_id.as_deref(), Some("lethean_elegy"));
            assert_eq!(saved.weapon_level, 90);
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.saved_count, 1);
        }
        other => panic!("expected SmartScanOutcome::Roster for S6 chain, got {other:?}"),
    }

    let stored_builds = list_resonator_builds_impl(&state).expect("list stored builds");
    assert_eq!(stored_builds.len(), 1);
    assert_eq!(stored_builds[0].resonator_id, "phrolova");
    assert_eq!(stored_builds[0].sequence_node, 6);
    assert_eq!(stored_builds[0].weapon_id.as_deref(), Some("lethean_elegy"));
    assert_eq!(stored_builds[0].weapon_level, 90);
}

#[test]
fn smart_scan_frame_blank_screen_returns_nothing_detected_error_toast() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let blank_frame = Frame::try_new(4_000, 1280, 720, vec![20u8; 1280 * 720 * 4])
        .expect("synthetic blank frame");
    let mut source = MemoryFrameSource::new([blank_frame]);
    let empty_ocr = StubOcrEngine::fixed("");

    let outcome = smart_scan_frame_with_sources(&state, &mut source, &empty_ocr, &profile)
        .expect("smart scan blank frame");
    match outcome {
        SmartScanOutcome::NothingDetected { toast } => {
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "error");
            assert_eq!(toast.title, "Scan F10");
            assert_eq!(
                toast.detail,
                "Aucun Écho, Perso, Arme ou Chaîne S0–S6 détecté sur l'écran"
            );
            assert_eq!(toast.saved_count, 0);
            assert_eq!(toast.duplicate_count, 0);
        }
        other => panic!("expected SmartScanOutcome::NothingDetected, got {other:?}"),
    }
}

#[test]
fn overlay_settings_scale_and_minimal_validate_persist_and_sanitize() {
    let state = test_state();

    // Fresh defaults: scale = 1.0, minimal = false.
    let initial = get_overlay_settings_impl(&state).expect("default overlay settings");
    assert!((initial.scale - 1.0).abs() < 1e-9);
    assert!(!initial.minimal);

    // Boundary scale values 0.75 and 1.35 + minimal toggle persist cleanly.
    let min_saved = update_overlay_settings_impl(
        &state,
        OverlaySettings {
            scale: 0.75,
            minimal: true,
            ..OverlaySettings::default()
        },
    )
    .expect("0.75 scale accepted");
    assert!((min_saved.scale - 0.75).abs() < 1e-9);
    assert!(min_saved.minimal);

    let reloaded = get_overlay_settings_impl(&state).expect("reload min scale");
    assert!((reloaded.scale - 0.75).abs() < 1e-9);
    assert!(reloaded.minimal);

    let max_saved = update_overlay_settings_impl(
        &state,
        OverlaySettings {
            scale: 1.35,
            minimal: false,
            ..OverlaySettings::default()
        },
    )
    .expect("1.35 scale accepted");
    assert!((max_saved.scale - 1.35).abs() < 1e-9);
    assert!(!max_saved.minimal);

    // Reject out-of-range and non-finite scale values with INVALID_INPUT.
    for bad_scale in [
        0.74,
        0.5,
        0.0,
        -1.0,
        1.36,
        2.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let err = update_overlay_settings_impl(
            &state,
            OverlaySettings {
                scale: bad_scale,
                ..OverlaySettings::default()
            },
        )
        .expect_err("out-of-range scale must be rejected");
        assert_eq!(err.code, "INVALID_INPUT");
    }

    // Legacy JSON without scale/minimal defaults cleanly, and out-of-range persisted scale clamps.
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(
            crate::state::OVERLAY_SETTINGS_KEY,
            r#"{"opacity":0.85,"compact":false}"#,
        )
        .expect("write legacy overlay json");
    }
    let legacy = get_overlay_settings_impl(&state).expect("load legacy overlay");
    assert!((legacy.scale - 1.0).abs() < 1e-9);
    assert!(!legacy.minimal);

    {
        let repo = state.lock_repo().expect("lock repo");
        repo.set_setting(
            crate::state::OVERLAY_SETTINGS_KEY,
            r#"{"opacity":0.85,"scale":2.5,"minimal":true}"#,
        )
        .expect("write out-of-bounds scale json");
    }
    let clamped = get_overlay_settings_impl(&state).expect("load clamped overlay");
    assert!((clamped.scale - 1.35).abs() < 1e-9);
    assert!(clamped.minimal);
}

#[test]
fn smart_scan_burst_prefers_temporal_min_composite_over_particle_corrupted_latest_frame() {
    use std::time::Duration;
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (echo_x, echo_y, echo_w, echo_h) = profile
        .echo_details_panel
        .to_pixel_bounds(640, 360)
        .expect("echo panel bounds");

    // 3 frames: frames 0 & 1 have a clean dark Echo panel [24, 28, 36]; frame 2 (latest) has a
    // localized bright 3D particle [250, 240, 220] across the center of the panel (~4% of area,
    // keeping inter-frame ROI change < 0.08 so the stability gate accepts temporal-min).
    // Temporal minimum erases the particle cleanly, keeping dark pixels [24, 28, 36].
    let particle_rect = NormalizedRect {
        x: profile.echo_details_panel.x + profile.echo_details_panel.w * 0.40,
        y: profile.echo_details_panel.y + profile.echo_details_panel.h * 0.40,
        w: profile.echo_details_panel.w * 0.20,
        h: profile.echo_details_panel.h * 0.20,
    };
    let clean_f0 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_000)
        .background([24, 28, 36, 255])
        .build()
        .expect("clean f0");
    let clean_f1 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_055)
        .background([24, 28, 36, 255])
        .build()
        .expect("clean f1");
    let particle_f2 = SyntheticHudBuilder::new(640, 360, profile.clone())
        .timestamp_ms(1_110)
        .background([24, 28, 36, 255])
        .fill_rect(particle_rect, [250, 240, 220, 255])
        .build()
        .expect("particle f2");

    // Verify our test pixel at the center of the Echo panel differs between latest and temporal-min.
    let center_x = echo_x as usize + echo_w as usize / 2;
    let center_y = echo_y as usize + echo_h as usize / 2;
    let probe_idx = (center_y * 640 + center_x) * 4;
    assert_eq!(particle_f2.rgba()[probe_idx], 250);
    assert_eq!(clean_f0.rgba()[probe_idx], 24);

    // Stub OCR inspects the crop's interior pixel: on the dark temporal-min composite (which
    // preprocesses to bright white background >= 200), it returns all 5 substats cleanly; on the
    // particle-washed latest frame (preprocesses to black background <= 50), it returns 2 substats.
    let ocr = StubOcrEngine::with_fn(|crop| {
        let mid_idx = ((crop.height() as usize / 2) * crop.width() as usize
            + (crop.width() as usize / 2))
            * 4;
        let mid_r = crop.rgba()[mid_idx];
        // Preprocessed clean dark panel has white background (mid_r >= 240);
        // raw clean panel has dark background (mid_r <= 40).
        // Preprocessed bright particle frame has black background (mid_r <= 10);
        // raw bright particle frame has bright pixel (mid_r == 250).
        if mid_r >= 240 && mid_r == 255 {
            Ok(
                "Reminiscence: Fenrico +25\nCOST 4\nCrit. DMG 44.0%\nATK 150\n+ Crit. Rate 8.7%\n+ ATK 9.4%\n+ Resonance Skill DMG Bonus 9.4%\n+ Basic Attack DMG Bonus 10.9%\n+ Energy Regen 9.2%\nSonata Effect\nDream of the Lost (3/3)\n"
                    .to_string(),
            )
        } else {
            Ok(
                "Reminiscence: Fenrico +25\nCOST 4\nCrit. DMG 44.0%\n+ Crit. Rate 8.7%\n+ ATK 9.4%\n"
                    .to_string(),
            )
        }
    });

    let mut source = MemoryFrameSource::new([clean_f0, clean_f1, particle_f2]);
    let outcome =
        smart_scan_burst_with_sources(&state, &mut source, &ocr, &profile, 3, Duration::ZERO)
            .expect("burst smart scan");
    match outcome {
        SmartScanOutcome::Echoes {
            card,
            saved_count,
            toast,
            ..
        } => {
            assert_eq!(saved_count, 1);
            assert_eq!(card.echoes.len(), 1);
            assert_eq!(
                card.echoes[0].substats.len(),
                5,
                "temporal-min composite must beat particle-washed latest frame"
            );
            assert_eq!(toast.status, "saved");
        }
        other => panic!("expected SmartScanOutcome::Echoes, got {other:?}"),
    }
}

#[test]
fn live_telemetry_processor_blocks_whiwa_in_toa_and_guards_whiwa_vfx_timer_gaps() {
    use super::telemetry::{LiveTelemetryProcessor, LiveTelemetryRunMeta};

    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(1_000)
        .boss_hp_pct(80.0)
        .active_slot(1)
        .build()
        .expect("toa frame");

    // 1. In ToA mode, LiveTelemetryProcessor skips WhiWa score extraction completely.
    let mut toa_proc = LiveTelemetryProcessor::new(LiveTelemetryRunMeta {
        mode: EndgameMode::Toa,
        auto_mode: false,
        floor_id: None,
        floor_name: "Hazard Tower F1".to_string(),
        team_id: None,
        total_boss_hp: Some(2_000_000.0),
        three_star_time_limit_secs: Some(120),
        theoretical_team_dps: None,
        target_rotation_secs: 25.0,
        member_names: ["A".to_string(), "B".to_string(), "C".to_string()],
        whiwa_target_s_score: None,
        record_debug_bundle: false,
    });
    let (_, _, timer_w, timer_h) = profile
        .stage_timer
        .to_pixel_bounds(1280, 720)
        .expect("timer bounds");
    let toa_ocr = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
            Ok("04:50:10".to_string())
        } else {
            Ok("Total Points: 180".to_string())
        }
    });
    let toa_step = toa_proc.ingest_frame(&frame, &profile, Some(&toa_ocr));
    assert_eq!(toa_step.snapshot.whiwa_score, None);

    // 2. In WhiWa auto-mode, missing timer for 6s while WhiWa score is visible must stay ACTIVE.
    let mut whiwa_proc = LiveTelemetryProcessor::new(LiveTelemetryRunMeta {
        mode: EndgameMode::WhiWa,
        auto_mode: true,
        floor_id: None,
        floor_name: "Infinite Torrents".to_string(),
        team_id: None,
        total_boss_hp: None,
        three_star_time_limit_secs: Some(120),
        theoretical_team_dps: None,
        target_rotation_secs: 25.0,
        member_names: ["A".to_string(), "B".to_string(), "C".to_string()],
        whiwa_target_s_score: Some(2_250),
        record_debug_bundle: false,
    });

    let timer_glyph_rect = NormalizedRect {
        x: profile.stage_timer.x + profile.stage_timer.w * 0.35,
        y: profile.stage_timer.y + profile.stage_timer.h * 0.35,
        w: profile.stage_timer.w * 0.25,
        h: profile.stage_timer.h * 0.25,
    };
    let whiwa_glyph_rect = NormalizedRect {
        x: profile.whiwa_score.x + profile.whiwa_score.w * 0.35,
        y: profile.whiwa_score.y + profile.whiwa_score.h * 0.35,
        w: profile.whiwa_score.w * 0.25,
        h: profile.whiwa_score.h * 0.25,
    };

    let start_ocr_1 = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
            Ok("02:00:00".to_string())
        } else {
            Ok("Total Points: 0".to_string())
        }
    });
    let start_ocr_2 = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
            Ok("01:59:80".to_string())
        } else {
            Ok("Total Points: 50".to_string())
        }
    });
    let start_ocr_3 = StubOcrEngine::with_fn(move |crop| {
        if crop.width() == timer_w + 48 && crop.height() == timer_h + 48 {
            Ok("01:59:60".to_string())
        } else {
            Ok("Total Points: 100".to_string())
        }
    });
    let vfx_hidden_timer_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_timer = (crop.width() == timer_w + 48 && crop.height() == timer_h + 48)
            || (crop.width() == timer_w && crop.height() == timer_h);
        if is_timer {
            Ok(String::new())
        } else {
            Ok("Total Points: 450".to_string())
        }
    });

    let f0 = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(0)
        .fill_rect(timer_glyph_rect, [245, 245, 245, 255])
        .fill_rect(whiwa_glyph_rect, [245, 245, 245, 255])
        .build()
        .expect("f0");
    let f1 = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(200)
        .fill_rect(timer_glyph_rect, [245, 245, 245, 255])
        .fill_rect(whiwa_glyph_rect, [245, 245, 245, 255])
        .build()
        .expect("f1");
    let f2 = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(400)
        .fill_rect(timer_glyph_rect, [245, 245, 245, 255])
        .fill_rect(whiwa_glyph_rect, [245, 245, 245, 255])
        .build()
        .expect("f2");
    let _ = whiwa_proc.ingest_frame(&f0, &profile, Some(&start_ocr_1));
    let _ = whiwa_proc.ingest_frame(&f1, &profile, Some(&start_ocr_2));
    let s_start = whiwa_proc.ingest_frame(&f2, &profile, Some(&start_ocr_3));
    assert_eq!(s_start.snapshot.status, "ACTIVE");
    assert_eq!(s_start.snapshot.whiwa_score, Some(100));

    for tick in 1..=12u64 {
        let fx = SyntheticHudBuilder::new(1280, 720, profile.clone())
            .timestamp_ms(400 + tick * 500)
            .fill_rect(whiwa_glyph_rect, [245, 245, 245, 255])
            .build()
            .expect("fx");
        let step = whiwa_proc.ingest_frame(&fx, &profile, Some(&vfx_hidden_timer_ocr));
        assert_eq!(step.snapshot.status, "ACTIVE");
        assert!(step.completed_attempt.is_none());
        assert_eq!(step.snapshot.whiwa_score, Some(450));
    }
}

#[test]
fn forte_scan_updates_last_scanned_resonator_and_smart_scan_handles_forte_screen() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();

    let make_forte_frame = |ts: u64, unlocked: usize| -> Frame {
        let width = 1920u32;
        let height = 1080u32;
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            *px = [32, 40, 52, 255];
        }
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
        // Gold 4th sidebar Forte tab; inactive tabs above and 5th star tab below remain dark.
        paint_rect(
            &mut rgba,
            NormalizedRect {
                x: 0.028,
                y: 0.545,
                w: 0.020,
                h: 0.040,
            },
            [242, 218, 138, 255],
        );
        let centers = [
            (0.244_f32, 0.579_f32),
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
        for (idx, (nx, ny)) in centers.into_iter().enumerate() {
            if idx < unlocked {
                paint_rect(
                    &mut rgba,
                    NormalizedRect {
                        x: nx - 0.012,
                        y: ny - 0.021,
                        w: 0.024,
                        h: 0.042,
                    },
                    [236, 240, 244, 255],
                );
            }
        }
        Frame::try_new(ts, width, height, rgba).expect("synthetic forte frame")
    };

    // 1. Before any Resonator is scanned, F10 Smart Scan on a Forte screen returns a partial toast.
    let mut partial_source = MemoryFrameSource::new([make_forte_frame(1_000, 6)]);
    let forte_ocr_calls = std::sync::atomic::AtomicUsize::new(0);
    let partial_ocr = StubOcrEngine::with_fn(move |crop| {
        // Skill level preprocessed crops have height = round(0.042*1080) + 40 = 85 (width 232 or 242).
        if crop.height() < 120 {
            let n = forte_ocr_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let texts = ["Lv.6", "Lv.8", "Lv.10", "Lv.9", "Lv.6"];
            Ok(texts.get(n).copied().unwrap_or("").to_string())
        } else {
            Ok(String::new())
        }
    });
    let partial_outcome =
        smart_scan_frame_with_sources(&state, &mut partial_source, &partial_ocr, &profile)
            .expect("smart scan forte without resonator");
    match partial_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert_eq!(result.scanned.source_screen, "resonator_forte");
            assert_eq!(result.scanned.forte_levels, Some([6, 8, 10, 9, 6]));
            assert_eq!(result.scanned.forte_bonus_nodes_unlocked, Some(6));
            assert!(!result.updated);
            assert!(result.saved_build.is_none());
            assert_eq!(toast.status, "partial");
            assert!(toast.title.contains("Forte 6/8/10/9/6"));
            assert!(toast.title.contains("6/10 nœuds"));
        }
        other => panic!("expected partial SmartScanOutcome::Roster, got {other:?}"),
    }

    // 2. Scan Phrolova Overview first so `last_scanned_resonator_id` becomes `"phrolova"`.
    let overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 1",
        state.dataset(),
    )
    .expect("parse phrolova overview");
    let saved_overview = merge_scanned_roster_into_build(&state, &overview, None)
        .expect("merge overview")
        .expect("saved phrolova build");
    assert_eq!(saved_overview.resonator_id, "phrolova");
    assert_eq!(saved_overview.forte_levels, [1, 1, 1, 1, 1]);
    assert_eq!(saved_overview.forte_bonus_nodes_unlocked, 0);

    // 3. F10 Smart Scan on a 10/10 Forte screen merges onto Phrolova and persists to SQLite.
    let mut full_source = MemoryFrameSource::new([make_forte_frame(2_000, 10)]);
    let full_ocr = StubOcrEngine::with_fn(|crop| {
        if crop.height() < 120 {
            Ok("Lv.10".to_string())
        } else {
            Ok(String::new())
        }
    });
    let full_outcome = smart_scan_frame_with_sources(&state, &mut full_source, &full_ocr, &profile)
        .expect("smart scan forte with phrolova");
    match full_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert_eq!(result.scanned.source_screen, "resonator_forte");
            assert_eq!(result.scanned.forte_levels, Some([10, 10, 10, 10, 10]));
            assert_eq!(result.scanned.forte_bonus_nodes_unlocked, Some(10));
            assert!(result.updated);
            let saved = result.saved_build.expect("updated phrolova build");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(saved.level, 90);
            assert_eq!(saved.sequence_node, 1);
            assert_eq!(saved.forte_levels, [10, 10, 10, 10, 10]);
            assert_eq!(saved.forte_bonus_nodes_unlocked, 10);
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.title, "Phrolova");
            assert_eq!(
                toast.detail,
                "Forte 10/10/10/10/10 · 10/10 nœuds · enregistré"
            );
            assert_eq!(toast.saved_count, 1);
        }
        other => panic!("expected saved SmartScanOutcome::Roster, got {other:?}"),
    }

    let persisted = list_resonator_builds_impl(&state).expect("list stored builds");
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].resonator_id, "phrolova");
    assert_eq!(persisted[0].forte_levels, [10, 10, 10, 10, 10]);
    assert_eq!(persisted[0].forte_bonus_nodes_unlocked, 10);
}

#[test]
fn advise_echo_tuning_strategies_and_net_recycle_math_roundtrip() {
    use wuwa_domain::echo::{TuningAdviceVerdict, TuningStrategyProfile};

    let desired = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        SubstatKind::AtkPct,
        SubstatKind::EnergyRegen,
    ];

    // +10 with 0 Crit & 1 desired (ATK% + Flat HP): strategy profiles diverge cleanly
    let plus10_subs = vec![
        SubstatRoll {
            kind: SubstatKind::AtkPct,
            value: 0.094,
        },
        SubstatRoll {
            kind: SubstatKind::FlatHp,
            value: 390.0,
        },
    ];

    let save_exp = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: plus10_subs.clone(),
        desired_substats: desired.clone(),
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::SaveExp,
        stock_quantity: 1,
    })
    .expect("save exp +10");
    assert_eq!(save_exp.verdict, TuningAdviceVerdict::Trash);
    assert_eq!(save_exp.recommended_next_level, 0);
    assert_eq!(save_exp.next_step_exp, 0);
    assert_eq!(save_exp.next_step_tuners, 0);
    assert_eq!(save_exp.invested_echo_exp, 16_500);
    assert_eq!(save_exp.invested_tuners, 20);
    assert_eq!(save_exp.net_exp_loss_if_recycled_now, 4_125);
    assert_eq!(save_exp.net_tuners_loss_if_recycled_now, 14);

    let balanced = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: plus10_subs.clone(),
        desired_substats: desired.clone(),
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::Balanced,
        stock_quantity: 1,
    })
    .expect("balanced +10");
    assert_eq!(balanced.verdict, TuningAdviceVerdict::Risky);
    assert_eq!(balanced.recommended_next_level, 15);
    assert_eq!(balanced.next_step_exp, 23_100);
    assert_eq!(balanced.next_step_tuners, 10);

    let fast_build = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: plus10_subs,
        desired_substats: desired.clone(),
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::FastBuild,
        stock_quantity: 1,
    })
    .expect("fast build +10");
    assert_eq!(fast_build.verdict, TuningAdviceVerdict::Roll);
    assert_eq!(fast_build.recommended_next_level, 15);
    assert_eq!(fast_build.next_step_exp, 23_100);
    assert_eq!(fast_build.next_step_tuners, 10);

    // +20 with 1 Crit & 1 desired: SaveExp -> Trash, Balanced -> Risky (+25), FastBuild -> Roll (+25)
    let plus20_one_crit = vec![
        SubstatRoll {
            kind: SubstatKind::CritDmg,
            value: 0.174,
        },
        SubstatRoll {
            kind: SubstatKind::FlatHp,
            value: 430.0,
        },
        SubstatRoll {
            kind: SubstatKind::FlatDef,
            value: 50.0,
        },
        SubstatRoll {
            kind: SubstatKind::DefPct,
            value: 0.100,
        },
    ];
    let p20_save_exp = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: plus20_one_crit.clone(),
        desired_substats: desired.clone(),
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::SaveExp,
        stock_quantity: 1,
    })
    .expect("save exp +20");
    assert_eq!(p20_save_exp.verdict, TuningAdviceVerdict::Trash);
    assert_eq!(p20_save_exp.net_exp_loss_if_recycled_now, 19_775);
    assert_eq!(p20_save_exp.net_tuners_loss_if_recycled_now, 28);

    let p20_fast = advise_echo_tuning_impl(EchoTuningAdviceInput {
        current_substats: plus20_one_crit,
        desired_substats: desired,
        target_min_roll_value: None,
        strategy: TuningStrategyProfile::FastBuild,
        stock_quantity: 1,
    })
    .expect("fast build +20");
    assert_eq!(p20_fast.verdict, TuningAdviceVerdict::Roll);
    assert_eq!(p20_fast.recommended_next_level, 25);
    assert_eq!(p20_fast.next_step_exp, 63_500);
    assert_eq!(p20_fast.next_step_tuners, 10);
}

#[test]
fn project_unmaxed_to_25_promotes_plus10_double_crit_in_rv_and_dps_optimizers() {
    let state = test_state();

    // Promising +10 Double Crit Cost-4 (main stat Lv10 Crit DMG 23.5%, 2/5 substats, current RV = 1.60)
    let promising_plus10 = Echo {
        id: "jue-plus10".to_string(),
        name: "Jue".to_string(),
        cost: EchoCost::Cost4,
        sonata_set: "Celestial Light".to_string(),
        main_stat_kind: MainStatKind::CritDmg,
        main_stat_value: 0.235,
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
        quantity: 1,
    };

    // Mediocre +25 Cost-4 (main stat Lv25 Crit DMG 44.0%, 5/5 substats, current RV = 1.722)
    let mediocre_plus25 = Echo {
        id: "jue-plus25".to_string(),
        name: "Jue".to_string(),
        cost: EchoCost::Cost4,
        sonata_set: "Celestial Light".to_string(),
        main_stat_kind: MainStatKind::CritDmg,
        main_stat_value: 0.44,
        substats: vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            },
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.071,
            },
            SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.076,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 360.0,
            },
            SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 50.0,
            },
        ],
        locked_by_resonator: None,
        quantity: 1,
    };

    upsert_echo_impl(&state, &promising_plus10).expect("upsert +10 echo");
    upsert_echo_impl(&state, &mediocre_plus25).expect("upsert +25 echo");

    let desired = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        SubstatKind::AtkPct,
        SubstatKind::EnergyRegen,
    ];

    // 1. RV Optimizer (`optimize_echo_loadout_impl`): exact -> +25 wins; projected -> +10 wins!
    let exact_rv = optimize_echo_loadout_impl(
        &state,
        &OptimizeEchoesRequest {
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 2,
                project_unmaxed_to_25: false,
                ..OptimizerConstraints::default()
            },
            desired_substats: desired.clone(),
        },
    )
    .expect("exact rv optimize");
    assert_eq!(exact_rv.loadouts[0].echo_ids, vec!["jue-plus25"]);

    let projected_rv = optimize_echo_loadout_impl(
        &state,
        &OptimizeEchoesRequest {
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 2,
                project_unmaxed_to_25: true,
                ..OptimizerConstraints::default()
            },
            desired_substats: desired,
        },
    )
    .expect("projected rv optimize");
    assert_eq!(projected_rv.loadouts[0].echo_ids, vec!["jue-plus10"]);
    assert!(projected_rv.loadouts[0].score > projected_rv.loadouts[1].score);

    // 2. DPS Optimizer (`optimize_echoes_dps_impl`): exact -> +25 wins; projected -> +10 wins!
    let exact_dps = optimize_echoes_dps_impl(
        &state,
        &OptimizeEchoesDpsRequest {
            resonator_id: "jinhsi".to_string(),
            weapon_id: "ages_of_harvest".to_string(),
            weapon_rank: 1,
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 2,
                project_unmaxed_to_25: false,
                ..OptimizerConstraints::default()
            },
            active_buffs: ActiveBuffs::default(),
            apply_loadout_passives: false,
            top_n: 2,
        },
    )
    .expect("exact dps optimize");
    assert_eq!(exact_dps.loadouts[0].echo_ids, vec!["jue-plus25"]);

    let projected_dps = optimize_echoes_dps_impl(
        &state,
        &OptimizeEchoesDpsRequest {
            resonator_id: "jinhsi".to_string(),
            weapon_id: "ages_of_harvest".to_string(),
            weapon_rank: 1,
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 2,
                project_unmaxed_to_25: true,
                ..OptimizerConstraints::default()
            },
            active_buffs: ActiveBuffs::default(),
            apply_loadout_passives: false,
            top_n: 2,
        },
    )
    .expect("projected dps optimize");
    assert_eq!(projected_dps.loadouts[0].echo_ids, vec!["jue-plus10"]);
    assert!(projected_dps.loadouts[0].expected_damage > projected_dps.loadouts[1].expected_damage);
}

#[test]
fn lot21_post_run_report_parity_whiwa_timeline_rotations_concerto_and_legacy_roundtrip() {
    use wuwa_domain::telemetry::FrameTelemetrySample;

    let state = test_state();

    // 1. Demo ToA simulation populates rotation_cycles & concerto_summary, leaves whiwa_timeline empty,
    //    and roundtrips through SQLite get_combat_run_report_impl.
    let demo_report =
        run_demo_telemetry_simulation_impl(&state, Some("toa_v1_hazard_f1"), Some(28_000.0))
            .expect("demo run");
    assert!(demo_report.whiwa_timeline.is_empty());
    assert_eq!(demo_report.rotation_cycles.len(), 1);
    assert_eq!(demo_report.rotation_cycles[0].cycle_index, 1);
    assert!((demo_report.rotation_cycles[0].duration_secs - 29.0).abs() < 1e-6);
    assert_eq!(demo_report.rotation_cycles[0].slots_visited, vec![1, 2, 3]);
    assert_eq!(demo_report.rotation_cycles[0].liberation_count, 1);

    let demo_concerto = demo_report
        .concerto_summary
        .as_ref()
        .expect("demo concerto_summary");
    assert_eq!(demo_concerto.total_swaps, 3);
    assert_eq!(demo_concerto.outro_ready_swaps, 3);
    assert!((demo_concerto.outro_efficiency_pct - 100.0).abs() < 1e-6);
    assert!((demo_concerto.avg_concerto_at_swap_pct - 96.0).abs() < 1e-6);
    assert!((demo_concerto.peak_concerto_pct - 96.0).abs() < 1e-6);

    let runs = list_combat_runs_impl(&state, 5).expect("list runs");
    assert_eq!(runs.len(), 1);
    let reloaded = get_combat_run_report_impl(&state, &runs[0].id).expect("reload demo report");
    assert_eq!(reloaded.rotation_cycles, demo_report.rotation_cycles);
    assert_eq!(reloaded.concerto_summary, demo_report.concerto_summary);
    assert!(reloaded.whiwa_timeline.is_empty());

    // 2. Legacy stored full RunDiagnosticReport JSON without the 3 new fields deserializes cleanly.
    let legacy_full_record = CombatRunRecord {
        id: "legacy-full-v0".to_string(),
        mode: "tower_of_adversity".to_string(),
        floor_id: Some("toa_v1_hazard_f1".to_string()),
        team_id: None,
        duration_secs: 60.0,
        boss_hp_remaining_pct: 10.0,
        observed_dps: 30_000.0,
        theoretical_dps: Some(36_000.0),
        required_dps: Some(25_000.0),
        events: vec![serde_json::json!({
            "mode": "Toa",
            "floor_name": "Hazard Tower Floor 1 (Pre-Lot21)",
            "duration_secs": 60.0,
            "boss_hp_remaining_pct": 10.0,
            "observed_dps": 30000.0,
            "theoretical_team_dps": 36000.0,
            "required_dps": 25000.0,
            "execution_efficiency_pct": 83.3,
            "pace_delta_secs": 5.0,
            "measured_avg_rotation_secs": 24.0,
            "target_rotation_secs": 25.0,
            "downtime_secs": 1.5,
            "dodge_count": 2,
            "total_inputs": 40,
            "field_segments": [],
            "field_shares": [],
            "timeline": [],
            "findings": [],
            "verdict": "Cleared",
            "summary_message": "Pre-Lot21 stored JSON"
        })],
        note: None,
        created_at: "2026-12-01T10:00:00Z".to_string(),
    };
    {
        let repo = state.lock_repo().expect("lock repo");
        repo.insert_combat_run(&legacy_full_record)
            .expect("insert pre-lot21 report");
    }
    let parsed_legacy =
        get_combat_run_report_impl(&state, "legacy-full-v0").expect("deserialize pre-lot21 JSON");
    assert_eq!(parsed_legacy.floor_name, "Hazard Tower Floor 1 (Pre-Lot21)");
    assert!(parsed_legacy.whiwa_timeline.is_empty());
    assert!(parsed_legacy.rotation_cycles.is_empty());
    assert!(parsed_legacy.concerto_summary.is_none());

    // 3. Offline WhiWa analysis via command impl returns monotonic whiwa_timeline + concerto_summary.
    let whiwa_report = analyze_combat_run_impl(&RunAnalysisInput {
        mode: EndgameMode::WhiWa,
        floor_name: "Infinite Torrents".to_string(),
        total_boss_hp: None,
        three_star_time_limit_secs: Some(120),
        theoretical_team_dps: None,
        target_rotation_secs: 25.0,
        member_names: [
            "Camellya".to_string(),
            "Sanhua".to_string(),
            "Shorekeeper".to_string(),
        ],
        samples: vec![
            FrameTelemetrySample {
                timestamp_ms: 0,
                boss_hp_pct: None,
                timer_remaining_secs: Some(120.0),
                active_slot: Some(1),
                concerto_pct: Some(25.0),
                whiwa_score: Some(0),
                confidence: 0.95,
            },
            FrameTelemetrySample {
                timestamp_ms: 9_500,
                boss_hp_pct: None,
                timer_remaining_secs: Some(110.5),
                active_slot: Some(1),
                concerto_pct: Some(92.0),
                whiwa_score: Some(400),
                confidence: 0.95,
            },
            FrameTelemetrySample {
                timestamp_ms: 19_500,
                boss_hp_pct: None,
                timer_remaining_secs: Some(100.5),
                active_slot: Some(2),
                concerto_pct: Some(55.0),
                whiwa_score: Some(1_100),
                confidence: 0.95,
            },
            FrameTelemetrySample {
                timestamp_ms: 25_000,
                boss_hp_pct: None,
                timer_remaining_secs: Some(95.0),
                active_slot: Some(1),
                concerto_pct: Some(40.0),
                whiwa_score: Some(1_450),
                confidence: 0.95,
            },
        ],
        inputs: vec![
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 20_000,
                action: CombatAction::Swap(1),
            },
        ],
        whiwa_target_s_score: Some(2_250),
    })
    .expect("whiwa command analysis");
    assert_eq!(whiwa_report.whiwa_timeline.len(), 4);
    assert_eq!(whiwa_report.whiwa_timeline[0].score, 0);
    assert_eq!(whiwa_report.whiwa_timeline[3].score, 1_450);
    assert_eq!(whiwa_report.rotation_cycles.len(), 1);
    assert!((whiwa_report.rotation_cycles[0].duration_secs - 20.0).abs() < 1e-6);
    let whiwa_concerto = whiwa_report
        .concerto_summary
        .expect("whiwa concerto summary");
    assert_eq!(whiwa_concerto.total_swaps, 2);
    assert_eq!(whiwa_concerto.outro_ready_swaps, 1);
    assert!((whiwa_concerto.outro_efficiency_pct - 50.0).abs() < 1e-6);
}

#[test]
fn diagnose_image_base64_and_bytes_run_full_cv_forte_echo_and_roster_pipeline() {
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use base64::Engine as _;
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();

    let encode_frame_png = |frame: &Frame| -> Vec<u8> {
        let mut buf = Vec::new();
        PngEncoder::new(&mut buf)
            .write_image(
                frame.rgba(),
                frame.width(),
                frame.height(),
                ExtendedColorType::Rgba8,
            )
            .expect("encode frame as png");
        buf
    };

    // 1. Combat HUD PNG bytes with active OCR stub (dispatches timer, Echo panel, and Roster panel).
    let combat_frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .boss_hp_pct(68.0)
        .active_slot(2)
        .build()
        .expect("combat frame");
    let combat_png = encode_frame_png(&combat_frame);

    let combat_ocr = StubOcrEngine::with_fn(|crop| {
        // Timer ROI is wider than tall (~115x75 padded), Echo/Roster panels are taller than wide.
        if crop.width() > crop.height() {
            Ok("02:40".to_string())
        } else if crop.width() > 170 {
            // Echo panel crop (w=0.31*640 ≈ 198 + padding)
            Ok(concat!(
                "Jué\n",
                "COST 4\n",
                "Celestial Light\n",
                "Crit. Rate 22.0%\n",
                "Crit. DMG 15.0%\n",
                "Crit. Rate 8.1%\n",
                "ATK 8.6%\n",
                "Energy Regen 9.2%\n",
                "Resonance Skill DMG Bonus 8.6%\n",
            )
            .to_string())
        } else {
            // Resonator panel crop (w=0.215*640 ≈ 138 + padding)
            Ok("Jinhsi\nLv.90/90\nATK 2240\nCrit. Rate 72.5%\nCrit. DMG 268.0%".to_string())
        }
    });

    let full_diag = diagnose_image_bytes_with_ocr(&state, &combat_png, &combat_ocr, true)
        .expect("diagnose combat png with OCR");
    assert!(full_diag.ocr_available);
    assert_eq!(full_diag.capture.frame_width, 640);
    assert_eq!(full_diag.capture.frame_height, 360);
    assert!(full_diag
        .capture
        .boss_hp_pct
        .is_some_and(|hp| (hp - 68.0).abs() <= 3.0));
    assert_eq!(full_diag.capture.active_slot, Some(2));
    assert_eq!(full_diag.capture.parsed_timer_secs, Some(160.0));
    assert_eq!(full_diag.capture.forte_detection, None);
    assert!(full_diag
        .capture
        .timer_crop_png_base64
        .starts_with("data:image/png;base64,"));
    assert!(full_diag
        .echo
        .echo_crop_png_base64
        .starts_with("data:image/png;base64,"));
    let parsed_card = full_diag
        .echo
        .parsed_card
        .as_ref()
        .expect("echo card parsed");
    assert_eq!(parsed_card.echoes.len(), 1);
    assert_eq!(parsed_card.echoes[0].substats.len(), 5);
    let parsed_roster = full_diag.roster.parsed.as_ref().expect("roster parsed");
    assert_eq!(parsed_roster.resonator_id.as_deref(), Some("jinhsi"));
    assert_eq!(parsed_roster.resonator_level, Some(90));

    // 2. Synthetic 16:9 Forte screen PNG tests both OCR-enabled levels and CV-only bonus node fallback.
    let width = 1280u32;
    let height = 720u32;
    let mut forte_rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for px in forte_rgba.as_chunks_mut::<4>().0 {
        *px = [32, 40, 52, 255];
    }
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
    // Active 4th sidebar Forte tab (gold).
    paint_rect(
        &mut forte_rgba,
        NormalizedRect {
            x: 0.028,
            y: 0.545,
            w: 0.020,
            h: 0.040,
        },
        [242, 218, 138, 255],
    );
    // 10 Forte upper bonus nodes: unlock 7 of 10.
    let forte_centers: [(f64, f64); 10] = [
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
    let unlocked_flags = [
        true, true, true, false, true, true, true, false, true, false,
    ];
    let rx = 0.0115 * f64::from(width);
    let ry = 0.020 * f64::from(height);
    for (idx, &(nx, ny)) in forte_centers.iter().enumerate() {
        let color = if unlocked_flags[idx] {
            [232, 236, 240, 255]
        } else {
            [72, 78, 88, 255]
        };
        let cx = nx * f64::from(width);
        let cy = ny * f64::from(height);
        let x0 = ((cx - rx).floor().max(0.0) as u32).min(width - 1);
        let x1 = ((cx + rx).ceil().max(0.0) as u32).min(width - 1);
        let y0 = ((cy - ry).floor().max(0.0) as u32).min(height - 1);
        let y1 = ((cy + ry).ceil().max(0.0) as u32).min(height - 1);
        for py in y0..=y1 {
            let row_base = py as usize * width as usize;
            for px in x0..=x1 {
                let off = (row_base + px as usize) * 4;
                forte_rgba[off..off + 4].copy_from_slice(&color);
            }
        }
    }
    let forte_frame = Frame::try_new(0, width, height, forte_rgba).expect("forte frame");
    let forte_png = encode_frame_png(&forte_frame);

    let forte_skill_counter = AtomicUsize::new(0);
    let forte_levels_text = ["Lv.8", "Lv.10", "Lv.10", "Lv.9", "Lv.6"];
    let forte_ocr = StubOcrEngine::with_fn(move |crop| {
        // Preprocessed Forte skill crops at 1280x720 are 168x70 (w=0.100) or 174x70 (w=0.105).
        if (165..=178).contains(&crop.width()) && (68..=72).contains(&crop.height()) {
            let i = forte_skill_counter.fetch_add(1, Ordering::Relaxed);
            Ok(forte_levels_text.get(i).copied().unwrap_or("").to_string())
        } else {
            Ok(String::new())
        }
    });

    let forte_diag_ocr = diagnose_image_bytes_with_ocr(&state, &forte_png, &forte_ocr, true)
        .expect("diagnose forte png with OCR");
    let forte_with_ocr = forte_diag_ocr
        .capture
        .forte_detection
        .expect("forte_detection populated with OCR");
    assert_eq!(forte_with_ocr.bonus_nodes_unlocked, 7);
    assert_eq!(forte_with_ocr.bonus_node_flags, unlocked_flags);
    assert_eq!(forte_with_ocr.skill_levels, [8, 10, 10, 9, 6]);

    // CV-only fallback (ocr_available = false) still populates Forte bonus nodes without OCR.
    let empty_ocr = StubOcrEngine::fixed("");
    let forte_diag_cv = diagnose_image_bytes_with_ocr(&state, &forte_png, &empty_ocr, false)
        .expect("diagnose forte png CV-only");
    assert!(!forte_diag_cv.ocr_available);
    let forte_cv = forte_diag_cv
        .capture
        .forte_detection
        .expect("forte_detection populated in CV-only fallback");
    assert_eq!(forte_cv.bonus_nodes_unlocked, 7);
    assert_eq!(forte_cv.bonus_node_flags, unlocked_flags);
    assert_eq!(forte_cv.skill_levels, [1, 1, 1, 1, 1]);
    assert!(forte_diag_cv.echo.parsed_card.is_none());
    assert!(forte_diag_cv.roster.parsed.is_none());

    // 3. Base64 wrapper strips data URL prefix, executes cleanly, and rejects invalid/oversized inputs.
    let data_url = format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&combat_png)
    );
    let b64_diag = diagnose_image_base64_impl(&state, &data_url)
        .expect("diagnose_image_base64_impl succeeds on data URL");
    assert_eq!(b64_diag.capture.frame_width, 640);
    assert!(b64_diag
        .capture
        .boss_hp_pct
        .is_some_and(|hp| (hp - 68.0).abs() <= 3.0));
    assert_eq!(b64_diag.capture.active_slot, Some(2));

    let empty_err = diagnose_image_base64_impl(&state, "   ").expect_err("empty base64 fails");
    assert_eq!(empty_err.code, "INVALID_BASE64");

    let bad_b64_err =
        diagnose_image_base64_impl(&state, "!!!not-base64!!!").expect_err("bad base64 fails");
    assert_eq!(bad_b64_err.code, "INVALID_BASE64");

    let bad_img_err = diagnose_image_base64_impl(&state, &BASE64_STANDARD.encode(b"not an image"))
        .expect_err("non-image bytes fail");
    assert_eq!(bad_img_err.code, "INVALID_IMAGE");

    let oversized = "A".repeat(23 * 1024 * 1024);
    let too_large_err =
        diagnose_image_base64_impl(&state, &oversized).expect_err("oversized payload fails");
    assert_eq!(too_large_err.code, "IMAGE_TOO_LARGE");
}

#[test]
fn runtime_status_roundtrips_worker_state_overlay_snapshot_and_resonator_ttl() {
    use std::time::{Duration, Instant};

    let state = test_state();

    let initial = get_runtime_status_impl(&state).expect("initial runtime status");
    assert!(!initial.telemetry_running);
    assert_eq!(initial.active_watch_scanner, None);
    assert_eq!(initial.latest_overlay_snapshot, None);

    let telemetry_stop = state
        .try_reserve_telemetry_stop()
        .expect("reserve telemetry")
        .expect("telemetry slot free");
    let scanner_stop = state
        .try_reserve_scanner_stop_for("echoes")
        .expect("reserve scanner")
        .expect("scanner slot free");

    let snap = wuwa_domain::telemetry::LiveOverlaySnapshot {
        status: "ACTIVE".to_string(),
        elapsed_secs: 12.5,
        boss_hp_pct: Some(72.0),
        active_slot: 2,
        rolling_dps: 45_000.0,
        cumulative_dps: 42_000.0,
        pace_delta_secs: Some(3.2),
        current_rotation_secs: 10.0,
        outro_buff_remaining_secs: 8.5,
        confidence: 0.95,
        input_count: 24,
        last_action: Some("Skill".to_string()),
        whiwa_score: None,
        timer_remaining_secs: Some(107.5),
        raw_timer_ocr: Some("01:47:50".to_string()),
        concerto_pct: Some(85.0),
        mode: Some(EndgameMode::Toa),
    };
    state
        .set_latest_overlay_snapshot(Some(snap.clone()))
        .expect("store overlay snapshot");

    let active = get_runtime_status_impl(&state).expect("active runtime status");
    assert!(active.telemetry_running);
    assert_eq!(active.active_watch_scanner.as_deref(), Some("echoes"));
    assert_eq!(active.latest_overlay_snapshot, Some(snap));

    state.release_telemetry_stop(&telemetry_stop);
    state.release_scanner_stop(&scanner_stop);

    let cleared = get_runtime_status_impl(&state).expect("cleared runtime status");
    assert!(!cleared.telemetry_running);
    assert_eq!(cleared.active_watch_scanner, None);

    // Verify 60s TTL on `last_scanned_resonator_id`.
    state
        .set_last_scanned_resonator_id(Some("phrolova".to_string()))
        .expect("set fresh last_scanned_resonator_id");
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("read fresh resonator")
            .as_deref(),
        Some("phrolova")
    );
    let expired_instant = Instant::now()
        .checked_sub(Duration::from_secs(65))
        .expect("past instant");
    state
        .set_last_scanned_resonator_id_at(Some("phrolova".to_string()), expired_instant)
        .expect("set expired resonator");
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("expired resonator returns None"),
        None
    );
}

#[test]
fn merge_scanned_roster_enforces_weapon_compatibility_on_direct_id_and_ignores_unequipped_backpack_weapons(
) {
    let state = test_state();

    // Seed Jinhsi (Broadblade) with Ages of Harvest and Phrolova (Rectifier) as last scanned.
    let jinhsi_seed = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 90,
        sequence_node: 1,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [8, 10, 10, 10, 6],
        forte_bonus_nodes_unlocked: 10,
        updated_at: String::new(),
    };
    upsert_resonator_build_impl(&state, &jinhsi_seed).expect("seed jinhsi");

    let phrolova_overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 0",
        state.dataset(),
    )
    .expect("parse phrolova overview");
    let _ = merge_scanned_roster_into_build(&state, &phrolova_overview, None)
        .expect("merge phrolova")
        .expect("saved phrolova");

    // 1. Direct resonator_id = Some("jinhsi") (Broadblade) + incompatible Rectifier weapon
    //    ("lethean_elegy") on a Backpack weapon screen MUST be rejected without mutating Jinhsi.
    let bogus_direct_weapon = wuwa_data::import::ScannedRosterItem {
        source_screen: "backpack_weapon".to_string(),
        resonator_id: Some("jinhsi".to_string()),
        resonator_name: Some("Jinhsi".to_string()),
        resonator_level: None,
        sequence: None,
        weapon_id: Some("lethean_elegy".to_string()),
        weapon_name: Some("Lethean Elegy".to_string()),
        weapon_level: Some(90),
        weapon_rank: Some(5),
        forte_levels: None,
        forte_bonus_nodes_unlocked: None,
        overview_stats: None,
        warnings: Vec::new(),
        raw_ocr_text: None,
    };
    let rejected = merge_scanned_roster_into_build(&state, &bogus_direct_weapon, None)
        .expect("incompatible direct weapon should not error");
    assert_eq!(rejected, None);

    // 2. Unequipped Backpack Weapon screen (`source_screen == "backpack_weapon"`, `resonator_id == None`)
    //    MUST NOT fall back to `last_scanned_resonator_id` ("phrolova") even though Rectifier is compatible!
    let unequipped_backpack_rectifier = wuwa_data::import::ScannedRosterItem {
        source_screen: "backpack_weapon".to_string(),
        resonator_id: None,
        resonator_name: None,
        resonator_level: None,
        sequence: None,
        weapon_id: Some("lethean_elegy".to_string()),
        weapon_name: Some("Lethean Elegy".to_string()),
        weapon_level: Some(80),
        weapon_rank: Some(3),
        forte_levels: None,
        forte_bonus_nodes_unlocked: None,
        overview_stats: None,
        warnings: Vec::new(),
        raw_ocr_text: None,
    };
    let ignored_backpack =
        merge_scanned_roster_into_build(&state, &unequipped_backpack_rectifier, Some("phrolova"))
            .expect("unequipped backpack weapon should return Ok(None)");
    assert_eq!(ignored_backpack, None);

    let builds = list_resonator_builds_impl(&state).expect("list builds");
    let jinhsi = builds
        .iter()
        .find(|b| b.resonator_id == "jinhsi")
        .expect("jinhsi intact");
    assert_eq!(jinhsi.weapon_id.as_deref(), Some("ages_of_harvest"));
    assert_eq!(jinhsi.weapon_rank, 1);

    let phrolova = builds
        .iter()
        .find(|b| b.resonator_id == "phrolova")
        .expect("phrolova intact");
    assert_ne!(
        phrolova.weapon_id.as_deref(),
        Some("lethean_elegy"),
        "unequipped backpack weapon must not overwrite last_scanned_resonator_id"
    );
}

#[test]
fn forte_partial_ocr_mask_preserves_previously_saved_lv10_skills() {
    let state = test_state();

    let seeded = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 90,
        sequence_node: 2,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [6, 10, 10, 10, 6],
        forte_bonus_nodes_unlocked: 10,
        updated_at: String::new(),
    };
    upsert_resonator_build_impl(&state, &seeded).expect("seed jinhsi lv10 forte");
    state
        .set_last_scanned_resonator_id(Some("jinhsi".to_string()))
        .expect("set last scanned jinhsi");

    // Simulate a partial Forte scan where slots 1 and 2 failed OCR (defaulted to 1, mask = false)
    // while slot 0 upgraded to Lv.8 and slot 4 upgraded to Lv.7 (mask = true).
    let partial_forte = wuwa_data::import::ScannedRosterItem {
        source_screen: "resonator_forte".to_string(),
        resonator_id: None,
        resonator_name: None,
        resonator_level: None,
        sequence: None,
        weapon_id: None,
        weapon_name: None,
        weapon_level: None,
        weapon_rank: None,
        forte_levels: Some([8, 1, 1, 10, 7]),
        forte_bonus_nodes_unlocked: Some(10),
        overview_stats: None,
        warnings: Vec::new(),
        raw_ocr_text: None,
    };

    let merged = merge_scanned_roster_into_build_with_mask(
        &state,
        &partial_forte,
        None,
        Some([true, false, false, true, true]),
    )
    .expect("merge partial forte")
    .expect("updated jinhsi build");

    assert_eq!(
        merged.forte_levels,
        [8, 10, 10, 10, 7],
        "unreadable slots (mask=false) must preserve previously saved Lv.10 skills"
    );
}

#[test]
fn persisted_combat_run_reports_populate_run_id_on_demo_and_retrieval() {
    let state = test_state();

    let demo_report = run_demo_telemetry_simulation_impl(&state, None, None)
        .expect("demo telemetry simulation succeeds");
    let saved_id = demo_report
        .run_id
        .clone()
        .expect("demo report must carry persisted run_id");
    assert!(saved_id.starts_with("demo-"));

    let reloaded = get_combat_run_report_impl(&state, &saved_id)
        .expect("get_combat_run_report succeeds for demo run");
    assert_eq!(reloaded.run_id.as_deref(), Some(saved_id.as_str()));

    let runs = list_combat_runs_impl(&state, 10).expect("list combat runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, saved_id);
}

#[test]
fn smart_scan_rejects_black_frames_without_ocr_and_passes_weapon_screens_to_roster() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();

    // 1. Black frame (luminance 0.0 < 3.0) rejects immediately with 0 OCR calls!
    let ocr_calls = Arc::new(AtomicUsize::new(0));
    let ocr_calls_clone = Arc::clone(&ocr_calls);
    let counting_ocr = StubOcrEngine::with_fn(move |_| {
        ocr_calls_clone.fetch_add(1, Ordering::SeqCst);
        Ok(String::new())
    });
    let black_frame =
        Frame::try_new(1_000, 1280, 720, vec![0u8; 1280 * 720 * 4]).expect("black frame");
    let mut black_source = MemoryFrameSource::new([black_frame]);

    let black_outcome = smart_scan_burst_with_sources(
        &state,
        &mut black_source,
        &counting_ocr,
        &profile,
        3,
        std::time::Duration::ZERO,
    )
    .expect("black frame smart scan returns outcome");
    match black_outcome {
        SmartScanOutcome::NothingDetected { toast } => {
            assert_eq!(toast.status, "error");
            assert!(
                toast.title.contains("noir") || toast.detail.contains("noire"),
                "expected clear black-frame toast, got: {toast:?}"
            );
        }
        other => panic!("expected NothingDetected for black frame, got {other:?}"),
    }
    assert_eq!(
        ocr_calls.load(Ordering::SeqCst),
        0,
        "black frame must short-circuit before running any OCR calls"
    );

    // 2. Equipped Backpack Weapon screen passes cleanly through Echo step into Roster weapon merge!
    let (_, _, echo_w, echo_h) = profile
        .echo_details_panel
        .to_pixel_bounds(1280, 720)
        .expect("echo bounds");
    let menu_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(2_000)
        .background([28, 32, 42, 255])
        .build()
        .expect("weapon screen frame");
    let weapon_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_right_panel = (crop.width() == echo_w && crop.height() == echo_h)
            || (crop.width() == echo_w + 32 && crop.height() == echo_h + 32);
        if is_right_panel {
            Ok(
                "Ages of Harvest\nLv. 90/90\nRank. 2\nEquipped by Jinhsi\nCrit. Rate 24.3%"
                    .to_string(),
            )
        } else {
            Ok(String::new())
        }
    });
    let mut weapon_source = MemoryFrameSource::new([menu_frame]);
    let weapon_outcome = smart_scan_burst_with_sources(
        &state,
        &mut weapon_source,
        &weapon_ocr,
        &profile,
        1,
        std::time::Duration::ZERO,
    )
    .expect("weapon smart scan");
    match weapon_outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(result.updated);
            let build = result.saved_build.expect("saved jinhsi weapon build");
            assert_eq!(build.resonator_id, "jinhsi");
            assert_eq!(build.weapon_id.as_deref(), Some("ages_of_harvest"));
            assert_eq!(build.weapon_rank, 2);
            assert_eq!(toast.status, "saved");
        }
        other => panic!("expected SmartScanOutcome::Roster for weapon screen, got {other:?}"),
    }
}

#[test]
fn optimize_echoes_dps_honors_saved_forte_weapon_level_and_sequence_build_scaling() {
    let state = test_state();

    // Seed a valid 5-piece Spectro Frazzle / Celestial Light loadout for Jinhsi in SQLite.
    let echoes = vec![
        Echo {
            id: "jinhsi-e1".to_string(),
            name: "Jué".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.086,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.086,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.092,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "jinhsi-e2".to_string(),
            name: "Mourning Aix".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.150,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 40.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "jinhsi-e3".to_string(),
            name: "Lightcrusher".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.150,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 40.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "jinhsi-e4".to_string(),
            name: "Spectro Prism".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.150,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 30.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
        Echo {
            id: "jinhsi-e5".to_string(),
            name: "Zig Zag".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.150,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.079,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 30.0,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        },
    ];
    for echo in &echoes {
        upsert_echo_impl(&state, echo).expect("seed echo");
    }

    let request = OptimizeEchoesDpsRequest {
        resonator_id: "jinhsi".to_string(),
        weapon_id: "ages_of_harvest".to_string(),
        weapon_rank: 1,
        constraints: OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.0,
            top_n: 1,
            project_unmaxed_to_25: false,
            ..OptimizerConstraints::default()
        },
        active_buffs: ActiveBuffs::default(),
        apply_loadout_passives: true,
        top_n: 1,
    };

    // Low-investment saved build: Lv.70 / Weapon Lv.70 / S0 / Forte Lv.1 / 0 bonus nodes.
    let low_build = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 70,
        sequence_node: 0,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 70,
        weapon_rank: 1,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: String::new(),
    };
    upsert_resonator_build_impl(&state, &low_build).expect("save low build");
    let low_res = optimize_echoes_dps_impl(&state, &request).expect("low build dps opt");

    // High-investment saved build: Lv.90 / Weapon Lv.90 / S2 / Forte Lv.10 / 10 bonus nodes.
    let high_build = SavedResonatorBuild {
        id: "build-jinhsi".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 90,
        sequence_node: 2,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 90,
        weapon_rank: 1,
        forte_levels: [10, 10, 10, 10, 10],
        forte_bonus_nodes_unlocked: 10,
        updated_at: String::new(),
    };
    upsert_resonator_build_impl(&state, &high_build).expect("save high build");
    let high_res = optimize_echoes_dps_impl(&state, &request).expect("high build dps opt");

    assert!(
        high_res.loadouts[0].expected_damage > low_res.loadouts[0].expected_damage * 2.0,
        "Lv90/W90/S2/Forte10/10-nodes expected_damage ({}) must significantly exceed Lv70/W70/S0/Forte1/0-nodes ({})",
        high_res.loadouts[0].expected_damage,
        low_res.loadouts[0].expected_damage,
    );
    assert!(
        high_res.loadouts[0].aggregated_stats.atk
            > low_res.loadouts[0].aggregated_stats.atk + 200.0,
        "Lv90 + W90 + 10 Forte nodes must raise atk over Lv70 + W70 + 0 nodes"
    );
}

#[test]
fn persist_scanned_echoes_dedup_updates_stacked_echo_quantity_in_place() {
    let state = test_state();

    let mut stack_echo = Echo {
        id: "discord-echo-1".to_string(),
        name: "Thousand-Puppet Pavilion".to_string(),
        cost: EchoCost::Cost4,
        sonata_set: "Song of Feathered Trace".to_string(),
        main_stat_kind: MainStatKind::CritRate,
        main_stat_value: 0.044,
        substats: Vec::new(),
        locked_by_resonator: None,
        quantity: 3,
    };

    let (saved1, dup1) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&stack_echo)).expect("save 1");
    assert_eq!(saved1.len(), 1);
    assert_eq!(dup1, 0);
    assert_eq!(saved1[0].quantity, 3);
    let persisted_id = saved1[0].id.clone();

    // Re-scanning identical stack with same quantity -> ignored as duplicate
    let (saved2, dup2) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&stack_echo)).expect("save 2");
    assert!(saved2.is_empty());
    assert_eq!(dup2, 1);

    // Re-scanning identical stack after farming one more (`Owned: 3` -> `Owned: 4`) -> updated in place!
    stack_echo.quantity = 4;
    let (saved3, dup3) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&stack_echo)).expect("save 3");
    assert_eq!(saved3.len(), 1);
    assert_eq!(dup3, 0);
    assert_eq!(saved3[0].id, persisted_id);
    assert_eq!(saved3[0].quantity, 4);

    let all_echoes = list_echoes_impl(&state).expect("list echoes");
    assert_eq!(all_echoes.len(), 1);
    assert_eq!(all_echoes[0].id, persisted_id);
    assert_eq!(all_echoes[0].quantity, 4);

    // Verify DomainError::InvalidInput maps to INVALID_INPUT IPC code
    assert_eq!(
        IpcError::from(DomainError::InvalidInput("bad quantity".to_string())).code,
        "INVALID_INPUT"
    );
}

#[test]
fn evaluate_waveplate_priority_impl_ranks_upgrades_for_saved_lv80_build_with_echoes() {
    use wuwa_domain::echo::SubstatRoll;
    use wuwa_domain::rotation::WaveplateUpgradeCategory;

    let state = test_state();

    let saved_build = SavedResonatorBuild {
        id: "build-jinhsi-wp".to_string(),
        resonator_id: "jinhsi".to_string(),
        level: 80,
        sequence_node: 1,
        weapon_id: Some("ages_of_harvest".to_string()),
        weapon_level: 80,
        weapon_rank: 1,
        forte_levels: [6, 6, 6, 6, 6],
        forte_bonus_nodes_unlocked: 6,
        updated_at: String::new(),
    };
    upsert_resonator_build_impl(&state, &saved_build).expect("seed lv80 jinhsi build");

    let equipped_echoes = vec![
        Echo {
            id: "wp-jue-c4".to_string(),
            name: "Jue".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritDmg,
            main_stat_value: 0.44,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.086,
                },
            ],
            locked_by_resonator: Some("Jinhsi".to_string()),
            quantity: 1,
        },
        Echo {
            id: "wp-c3-a".to_string(),
            name: "Mourning Aix".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 390.0,
                },
            ],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        },
        Echo {
            id: "wp-c3-b".to_string(),
            name: "Lightcrusher".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.069,
            }],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        },
        Echo {
            id: "wp-c1-a".to_string(),
            name: "Spectro Prism".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.150,
            }],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        },
        Echo {
            id: "wp-c1-b".to_string(),
            name: "Cruisewing".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.079,
            }],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        },
    ];
    for echo in &equipped_echoes {
        upsert_echo_impl(&state, echo).expect("seed equipped echo");
    }

    let report = evaluate_waveplate_priority_impl(
        &state,
        WaveplatePriorityRequest {
            resonator_id: "jinhsi".to_string(),
            weapon_id: None,
            weapon_rank: None,
            enemy_level: Some(100),
            enemy_resistance: Some(0.10),
        },
    )
    .expect("evaluate waveplate priority");

    assert_eq!(report.resonator_name, "Jinhsi");
    assert!(report.baseline_dps > 0.0);
    assert!(
        report.recommendations.len() >= 4,
        "expected Resonator/Weapon/Forte/Nodes/Echo recommendations, got {:?}",
        report.recommendations
    );
    assert!(report
        .recommendations
        .iter()
        .all(|opt| opt.dps_gain_pct > 0.0 && opt.dps_gain_per_100_wp > 0.0));
    assert!(report
        .recommendations
        .windows(2)
        .all(|pair| pair[0].dps_gain_per_100_wp >= pair[1].dps_gain_per_100_wp - 1e-9));
    assert!(report
        .recommendations
        .iter()
        .any(|opt| opt.category == WaveplateUpgradeCategory::ResonatorLevel));
    assert!(report
        .recommendations
        .iter()
        .any(|opt| opt.category == WaveplateUpgradeCategory::WeaponLevel));
    assert!(report
        .recommendations
        .iter()
        .any(|opt| opt.category == WaveplateUpgradeCategory::ForteSkill));
    assert!(report
        .recommendations
        .iter()
        .any(|opt| opt.category == WaveplateUpgradeCategory::ForteBonusNodes));
    assert!(!report.top_pick_summary.trim().is_empty());
}

#[test]
fn advise_echo_tuning_request_forwards_stock_quantity_and_returns_stock_metrics() {
    use wuwa_domain::echo::TuningStrategyProfile;

    let desired = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        SubstatKind::AtkPct,
        SubstatKind::EnergyRegen,
    ];

    let single = advise_echo_tuning_request_impl(EchoTuningAdviceRequest {
        current_substats: Vec::new(),
        desired_substats: desired.clone(),
        target_min_roll_value: Some(2.4),
        strategy: TuningStrategyProfile::Balanced,
        stock_quantity: None,
    })
    .expect("single tuning advice");
    assert_eq!(single.stock_quantity, 1);
    assert_eq!(single.stock_beat_target_probability_pct, None);
    assert_eq!(single.stock_verdict, None);

    let stacked = advise_echo_tuning_request_impl(EchoTuningAdviceRequest {
        current_substats: Vec::new(),
        desired_substats: desired,
        target_min_roll_value: Some(2.4),
        strategy: TuningStrategyProfile::Balanced,
        stock_quantity: Some(4),
    })
    .expect("stacked tuning advice");
    assert_eq!(stacked.stock_quantity, 4);
    let single_prob = single
        .beat_target_rv_probability_pct
        .expect("single beat target prob");
    let stacked_prob = stacked
        .stock_beat_target_probability_pct
        .expect("stacked beat target prob");
    assert!(
        stacked_prob > single_prob,
        "4 stacked echoes ({stacked_prob}%) must have higher combined probability than 1 ({single_prob}%)"
    );
    let verdict = stacked
        .stock_verdict
        .as_deref()
        .expect("stock verdict for quantity 4");
    assert!(
        verdict.contains("Stock ×4"),
        "expected Stock ×4 in verdict, got: {verdict}"
    );
}

#[test]
fn recover_unknown_echo_sonatas_from_frame_recovers_sun_sinking_eclipse_for_havoc_dreadmane() {
    use wuwa_capture::roi::echo_backpack_sonata_icon_roi;
    use wuwa_data::import::ParsedDiscordCard;

    let state = test_state();
    let width = 1920u32;
    let height = 1080u32;
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = 36;
        px[1] = 44;
        px[2] = 56;
        px[3] = 255;
    }

    // Draw a synthetic Havoc magenta/purple Sonata ring inside `echo_backpack_sonata_icon_roi`.
    let roi = echo_backpack_sonata_icon_roi();
    let (x0, y0, cw, ch) = roi
        .to_pixel_bounds(width, height)
        .expect("valid backpack sonata icon ROI");
    let cx = f64::from(x0) + f64::from(cw) * 0.63;
    let cy = f64::from(y0) + f64::from(ch) * 0.5;
    let outer_r = f64::from(ch) * 0.44;
    let inner_r = f64::from(ch) * 0.28;
    let glyph_r = f64::from(ch) * 0.16;

    for y in y0..(y0 + ch) {
        for x in x0..(x0 + cw) {
            let dist = (f64::from(x) - cx).hypot(f64::from(y) - cy);
            let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
            if dist <= outer_r && dist >= inner_r {
                rgba[idx] = 210;
                rgba[idx + 1] = 145;
                rgba[idx + 2] = 195;
                rgba[idx + 3] = 255;
            } else if dist <= glyph_r {
                rgba[idx] = 240;
                rgba[idx + 1] = 240;
                rgba[idx + 2] = 240;
                rgba[idx + 3] = 255;
            }
        }
    }
    let frame = Frame::try_new(0, width, height, rgba).expect("synthetic backpack frame");

    let mut card = ParsedDiscordCard {
        resonator_name: None,
        resonator_level: None,
        weapon_name: None,
        weapon_rank: None,
        echoes: vec![Echo {
            id: "backpack-dreadmane".to_string(),
            name: "Havoc Dreadmane".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Unknown".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
            main_stat_value: 0.30,
            substats: Vec::new(),
            locked_by_resonator: None,
            quantity: 1,
        }],
        warnings: Vec::new(),
        raw_ocr_text: None,
    };

    super::echoes::recover_unknown_echo_sonatas_from_frame(&frame, &mut card, state.dataset());
    assert_eq!(card.echoes[0].sonata_set, "Sun-sinking Eclipse");
}

#[test]
fn debug_recording_collector_writes_bundle_and_populates_report_recording_dir() {
    use std::fs;

    use super::telemetry::DebugRecordingCollector;
    use wuwa_domain::telemetry::{analyze_combat_run, RunAnalysisInput};

    let profile = HudCalibrationProfile::default_16_9();
    let temp_base =
        std::env::temp_dir().join(format!("wuwa-helper-rec-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_base);

    let meta = LiveTelemetryRunMeta {
        mode: EndgameMode::Toa,
        auto_mode: true,
        floor_id: Some("toa_v1_hazard_f1".to_string()),
        floor_name: "Hazard Tower Floor 1".to_string(),
        team_id: None,
        total_boss_hp: Some(2_000_000.0),
        three_star_time_limit_secs: Some(150),
        theoretical_team_dps: Some(25_000.0),
        target_rotation_secs: 25.0,
        member_names: [
            "Jinhsi".to_string(),
            "Zhezhi".to_string(),
            "Shorekeeper".to_string(),
        ],
        whiwa_target_s_score: None,
        record_debug_bundle: true,
    };
    let mut proc = LiveTelemetryProcessor::new(meta);

    let make_frame = |ts_ms: u64, hp_pct: f64| {
        SyntheticHudBuilder::new(320, 180, profile.clone())
            .timestamp_ms(ts_ms)
            .boss_hp_pct(hp_pct)
            .active_slot(1)
            .build()
            .expect("synthetic frame")
    };

    // Arm Waiting -> Started (2 consecutive downward timer ticks).
    let _ = proc.ingest_frame(
        &make_frame(1_000, 100.0),
        &profile,
        Some(&StubOcrEngine::fixed("05:00:00")),
    );
    let _ = proc.ingest_frame(
        &make_frame(1_500, 99.0),
        &profile,
        Some(&StubOcrEngine::fixed("04:59:50")),
    );
    let _ = proc.ingest_frame(
        &make_frame(2_000, 96.0),
        &profile,
        Some(&StubOcrEngine::fixed("04:59:00")),
    );

    // Push dense frames at 100ms intervals while Running; collector must downsample to <= 2 fps (>= 500ms).
    proc.ingest_inputs(vec![
        InputEvent {
            timestamp_ms: 2_100,
            action: CombatAction::Skill,
        },
        InputEvent {
            timestamp_ms: 2_800,
            action: CombatAction::Liberation,
        },
        InputEvent {
            timestamp_ms: 3_400,
            action: CombatAction::Swap(2),
        },
    ]);
    for step in 1..=15u64 {
        let ts = 2_000 + step * 100;
        let total_centis = 29_900u64 - step * 10;
        let mins = total_centis / 6_000;
        let whole_secs = (total_centis % 6_000) / 100;
        let centis = total_centis % 100;
        let timer_str = format!("{mins:02}:{whole_secs:02}:{centis:02}");
        let hp = (96.0 - (step as f64) * 5.0).max(10.0);
        let _ = proc.ingest_frame(
            &make_frame(ts, hp),
            &profile,
            Some(&StubOcrEngine::fixed(timer_str)),
        );
    }

    // Complete the run via consecutive 0.0% boss HP frames with halted timer ("04:57:50").
    let mut completed_attempt = None;
    let mut completed_recording = None;
    for k in 0..4u64 {
        let ts = 3_600 + k * 200;
        let out = proc.ingest_frame(
            &make_frame(ts, 0.0),
            &profile,
            Some(&StubOcrEngine::fixed("04:57:50")),
        );
        if out.completed_attempt.is_some() {
            completed_attempt = out.completed_attempt;
            completed_recording = out.completed_recording;
            break;
        }
    }

    let (samples, inputs) = completed_attempt.expect("completed attempt");
    let recorder: DebugRecordingCollector =
        completed_recording.expect("completed debug recording collector");
    assert!(
        (3..=5).contains(&recorder.frame_count()),
        "2 fps downsampling over ~1.6s should capture 3..=5 frames, got {}",
        recorder.frame_count()
    );

    let mut report = analyze_combat_run(&RunAnalysisInput {
        mode: EndgameMode::Toa,
        floor_name: "Hazard Tower Floor 1".to_string(),
        total_boss_hp: Some(2_000_000.0),
        three_star_time_limit_secs: Some(150),
        theoretical_team_dps: Some(25_000.0),
        target_rotation_secs: 25.0,
        member_names: [
            "Jinhsi".to_string(),
            "Zhezhi".to_string(),
            "Shorekeeper".to_string(),
        ],
        samples,
        inputs: inputs.clone(),
        whiwa_target_s_score: None,
    })
    .expect("analyze completed run");

    let bundle_dir = recorder
        .finalize_to_dir(&temp_base, report.mode, &inputs, report.duration_secs)
        .expect("finalize debug recording bundle");
    report.recording_dir = Some(bundle_dir.display().to_string());

    assert_eq!(
        report.recording_dir.as_deref(),
        Some(bundle_dir.to_string_lossy().as_ref())
    );
    let first_frame_path = bundle_dir.join("frame_0001.jpg");
    assert!(first_frame_path.is_file(), "frame_0001.jpg must exist");
    let jpeg_bytes = fs::read(&first_frame_path).expect("read frame_0001.jpg");
    let decoded = image::load_from_memory(&jpeg_bytes).expect("decode valid JPEG frame");
    assert_eq!(decoded.width(), 320);
    assert_eq!(decoded.height(), 180);

    let inputs_path = bundle_dir.join("inputs.json");
    assert!(inputs_path.is_file(), "inputs.json must exist");
    let parsed_inputs: Vec<InputEvent> =
        serde_json::from_str(&fs::read_to_string(&inputs_path).expect("read inputs.json"))
            .expect("parse inputs.json");
    assert_eq!(parsed_inputs.len(), 3);
    assert!(parsed_inputs[0].timestamp_ms < 500);

    let metadata_path = bundle_dir.join("metadata.json");
    assert!(metadata_path.is_file(), "metadata.json must exist");
    let meta_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&metadata_path).expect("read metadata.json"))
            .expect("parse metadata.json");
    assert_eq!(meta_json["mode"], "toa");
    assert_eq!(meta_json["fps"], 2);
    assert_eq!(meta_json["frame_count"], recorder.frame_count());
    assert_eq!(meta_json["input_count"], 3);
    assert!(meta_json["duration_secs"].as_f64().unwrap_or(0.0) > 0.0);

    let _ = fs::remove_dir_all(&temp_base);
}

#[test]
fn custom_toa_cycle_import_overrides_catalog_vigor_and_resets_to_12_bundled_floors() {
    use wuwa_domain::toa::{ToaFloorAssignment, ToaVigorPlan};

    let state = test_state();

    // Baseline bundled catalog has 12 ToA floors and custom_toa_cycle_active == false
    let baseline_catalog = get_static_catalog_impl(&state);
    assert_eq!(baseline_catalog.toa_floors.len(), 12);
    assert!(!baseline_catalog.custom_toa_cycle_active);
    assert_eq!(list_toa_floors_impl(&state).len(), 12);

    // Import a custom monthly ToA cycle where Hazard Floor 1 has 40% Aero RES (instead of Spectro)
    let custom_cycle_json = r#"[
        {
            "id": "toa_custom_2026_12_h1",
            "cycle_id": "2026-12-toa",
            "tower": "Hazard Tower",
            "floor": 1,
            "boss_name": "Feilian Beringal (Cycle Dec)",
            "enemy_level": 100,
            "total_hp": 2650000.0,
            "three_star_time_limit_secs": 150,
            "resistances": {
                "Glacio": 0.1,
                "Fusion": 0.1,
                "Electro": 0.1,
                "Aero": 0.4,
                "Spectro": 0.1,
                "Havoc": 0.1
            },
            "stage_buff_note": "Enemy Aero RES +30%. Negative Status DMG +25%.",
            "stage_buffs": {
                "elemental_dmg_bonus": 0.25
            }
        },
        {
            "id": "toa_custom_2026_12_h2",
            "cycle_id": "2026-12-toa",
            "tower": "Hazard Tower",
            "floor": 2,
            "boss_name": "Mourning Aix (Cycle Dec)",
            "enemy_level": 100,
            "total_hp": 2950000.0,
            "three_star_time_limit_secs": 150,
            "resistances": {
                "Glacio": 0.1,
                "Fusion": 0.1,
                "Electro": 0.1,
                "Aero": 0.1,
                "Spectro": 0.4,
                "Havoc": 0.1
            },
            "stage_buff_note": "Enemy Spectro RES +30%.",
            "stage_buffs": {}
        }
    ]"#;

    let imported =
        import_toa_cycle_json_impl(&state, custom_cycle_json).expect("import valid custom cycle");
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0].id, "toa_custom_2026_12_h1");

    // Static catalog & list_toa_floors now reflect the imported custom cycle
    let custom_catalog = get_static_catalog_impl(&state);
    assert!(custom_catalog.custom_toa_cycle_active);
    assert_eq!(custom_catalog.toa_floors.len(), 2);
    assert_eq!(custom_catalog.toa_floors[0].id, "toa_custom_2026_12_h1");
    assert_eq!(list_toa_floors_impl(&state).len(), 2);

    // ToA Vigor resistance conflicts dynamically pick up the custom cycle's Aero RES on hazard_f1
    let vigor_resp = save_toa_vigor_plan_impl(
        &state,
        ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![ToaFloorAssignment {
                slot_id: "hazard_f1".to_string(),
                team_id: None,
                resonator_ids: vec!["cartethyia".to_string(), "jinhsi".to_string()],
                expected_crests: 3,
            }],
        },
    )
    .expect("evaluate vigor plan against custom cycle");
    assert!(
        vigor_resp
            .evaluation
            .resistance_conflicts
            .iter()
            .any(|c| c.slot_id == "hazard_f1"
                && c.resonator_id == "cartethyia"
                && c.element == Element::Aero),
        "Aero carry on custom Aero-resistant Hazard F1 must trigger conflict"
    );
    assert!(
        !vigor_resp
            .evaluation
            .resistance_conflicts
            .iter()
            .any(|c| c.slot_id == "hazard_f1" && c.resonator_id == "jinhsi"),
        "Spectro carry should not conflict on custom Aero-resistant Hazard F1"
    );

    // Demo telemetry simulation can resolve the imported custom floor ID directly
    let demo_report =
        run_demo_telemetry_simulation_impl(&state, Some("toa_custom_2026_12_h1"), None)
            .expect("demo telemetry with custom floor id");
    assert!(demo_report
        .floor_name
        .contains("Feilian Beringal (Cycle Dec)"));

    // Validation rejects malformed JSON, empty list, negative HP, and out-of-range RES
    assert_eq!(
        import_toa_cycle_json_impl(&state, "{not valid json")
            .expect_err("bad json")
            .code,
        "INVALID_INPUT"
    );
    assert_eq!(
        import_toa_cycle_json_impl(&state, "[]")
            .expect_err("empty list")
            .code,
        "INVALID_INPUT"
    );
    let bad_hp = custom_cycle_json.replace("2650000.0", "-500.0");
    assert_eq!(
        import_toa_cycle_json_impl(&state, &bad_hp)
            .expect_err("negative hp")
            .code,
        "INVALID_INPUT"
    );
    let bad_res_high = custom_cycle_json.replace("\"Aero\": 0.4", "\"Aero\": 1.25");
    assert_eq!(
        import_toa_cycle_json_impl(&state, &bad_res_high)
            .expect_err("res > 1.0")
            .code,
        "INVALID_INPUT"
    );
    let bad_res_neg = custom_cycle_json.replace("\"Aero\": 0.4", "\"Aero\": -0.1");
    assert_eq!(
        import_toa_cycle_json_impl(&state, &bad_res_neg)
            .expect_err("res < 0.0")
            .code,
        "INVALID_INPUT"
    );

    // Resetting restores all 12 bundled static ToA floors and flips custom_toa_cycle_active back to false
    let restored = reset_toa_cycle_impl(&state).expect("reset toa cycle");
    assert_eq!(restored.len(), 12);
    let restored_catalog = get_static_catalog_impl(&state);
    assert!(!restored_catalog.custom_toa_cycle_active);
    assert_eq!(restored_catalog.toa_floors.len(), 12);
    let restored_vigor = get_toa_vigor_plan_impl(&state).expect("vigor plan after reset");
    assert!(
        restored_vigor
            .evaluation
            .resistance_conflicts
            .iter()
            .any(|c| c.slot_id == "hazard_f1"
                && c.resonator_id == "jinhsi"
                && c.element == Element::Spectro),
        "Bundled Hazard F1 Spectro RES conflict must be restored after reset"
    );
}

#[test]
fn evaluate_team_rotation_request_forwards_negative_status_procs_and_havoc_bane_def_shred() {
    use wuwa_domain::damage::NegativeStatusKind;
    use wuwa_domain::model::{DamageKind, ScalingStat};
    use wuwa_domain::rotation::NegativeStatusProcSpec;

    let state = test_state();
    let dataset = state.dataset();
    let jinhsi = dataset
        .require_resonator("jinhsi")
        .expect("jinhsi")
        .base_stats_lvl90
        .clone();
    let ages = dataset
        .require_weapon("ages_of_harvest")
        .expect("ages")
        .stats_for_rank(1)
        .expect("r1")
        .clone();

    let base_req = EvaluateTeamRotationRequest {
        name: "Spectro Frazzle + Havoc Bane Test".to_string(),
        target_duration_secs: 25.0,
        members: vec![TeamMemberBuild {
            resonator: jinhsi.clone(),
            weapon: ages,
            echoes: vec![sample_echo(
                "e_ns_1",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                0.093,
                0.186,
            )],
            min_energy_regen: 1.0,
        }],
        steps: vec![RotationStep {
            resonator_id: jinhsi.id.clone(),
            label: "Illuminous Epiphany".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 18.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }],
        enemy: EnemyProfile::standard(100, 0.10),
        toa_target: None,
        apply_loadout_passives: true,
        member_sequences: vec![0],
        negative_status_procs: Vec::new(),
    };

    let baseline = evaluate_team_rotation_request_impl(&state, &base_req).expect("baseline");
    assert_eq!(baseline.negative_status_total_damage, 0.0);
    assert_eq!(baseline.havoc_bane_def_reduction_pct, 0.0);

    let mut with_procs_req = base_req;
    with_procs_req.negative_status_procs = vec![
        NegativeStatusProcSpec {
            kind: NegativeStatusKind::HavocBane,
            applicator_level: 90,
            stacks: 6,
            ticks: 2,
            status_amplification: 0.0,
            enemy_resistance: None,
        },
        NegativeStatusProcSpec {
            kind: NegativeStatusKind::SpectroFrazzle,
            applicator_level: 90,
            stacks: 10,
            ticks: 5,
            status_amplification: 1.0,
            enemy_resistance: None,
        },
    ];

    let boosted =
        evaluate_team_rotation_request_impl(&state, &with_procs_req).expect("with status procs");
    assert!((boosted.havoc_bane_def_reduction_pct - 12.0).abs() < 1e-9);
    assert!(boosted.negative_status_total_damage > 0.0);
    assert!(boosted.negative_status_dps > 0.0);
    assert_eq!(boosted.negative_status_breakdown.len(), 2);
    assert!(boosted.step_breakdown[0].average_damage > baseline.step_breakdown[0].average_damage);
    assert!(boosted.team_dps > baseline.team_dps + boosted.negative_status_dps);
}

#[test]
fn owned_weapons_ipc_crud_validation_and_sync_from_builds() {
    use wuwa_data::storage::OwnedWeapon;

    let state = test_state();
    assert!(list_owned_weapons_impl(&state)
        .expect("initial list")
        .is_empty());

    // Valid weapon upsert with blank ID and mixed-case weapon_id / resonator_id.
    let saved = upsert_owned_weapon_impl(
        &state,
        OwnedWeapon {
            id: String::new(),
            weapon_id: "  Ages_Of_Harvest ".to_string(),
            level: 90,
            rank: 1,
            equipped_by_resonator: Some(" Jinhsi ".to_string()),
            locked: true,
            updated_at: String::new(),
        },
    )
    .expect("upsert valid owned weapon");
    assert!(saved.id.starts_with("wpn_"));
    assert_eq!(saved.weapon_id, "ages_of_harvest");
    assert_eq!(saved.equipped_by_resonator.as_deref(), Some("jinhsi"));
    assert!(saved.locked);
    assert!(saved.updated_at.ends_with('Z'));

    // Reject unknown weapon_id not in static catalog.
    let err = upsert_owned_weapon_impl(
        &state,
        OwnedWeapon {
            id: String::new(),
            weapon_id: "nonexistent_weapon_xyz".to_string(),
            level: 90,
            rank: 1,
            equipped_by_resonator: None,
            locked: false,
            updated_at: String::new(),
        },
    )
    .expect_err("unknown weapon_id must fail");
    assert_eq!(err.code, "NOT_FOUND");

    // Reject out-of-range level and rank.
    let bad_level = upsert_owned_weapon_impl(
        &state,
        OwnedWeapon {
            id: String::new(),
            weapon_id: "ages_of_harvest".to_string(),
            level: 95,
            rank: 1,
            equipped_by_resonator: None,
            locked: false,
            updated_at: String::new(),
        },
    )
    .expect_err("level > 90 must fail");
    assert_eq!(bad_level.code, "DATA_VALIDATION");

    let bad_rank = upsert_owned_weapon_impl(
        &state,
        OwnedWeapon {
            id: String::new(),
            weapon_id: "ages_of_harvest".to_string(),
            level: 90,
            rank: 6,
            equipped_by_resonator: None,
            locked: false,
            updated_at: String::new(),
        },
    )
    .expect_err("rank > 5 must fail");
    assert_eq!(bad_rank.code, "DATA_VALIDATION");

    // Sync from resonator builds updates Jinhsi's weapon rank/level and adds Shorekeeper's Variation.
    upsert_resonator_build_impl(
        &state,
        &SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_level: 80,
            weapon_rank: 2,
            forte_levels: [6, 10, 10, 10, 6],
            forte_bonus_nodes_unlocked: 10,
            updated_at: String::new(),
        },
    )
    .expect("seed jinhsi build");
    upsert_resonator_build_impl(
        &state,
        &SavedResonatorBuild {
            id: "build-shorekeeper".to_string(),
            resonator_id: "shorekeeper".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("variation".to_string()),
            weapon_level: 90,
            weapon_rank: 5,
            forte_levels: [1, 8, 8, 10, 8],
            forte_bonus_nodes_unlocked: 8,
            updated_at: String::new(),
        },
    )
    .expect("seed shorekeeper build");

    let synced = sync_owned_weapons_from_builds_impl(&state).expect("sync owned weapons");
    assert_eq!(synced.len(), 2);
    let jinhsi_wpn = synced
        .iter()
        .find(|w| w.id == saved.id)
        .expect("existing jinhsi weapon preserved");
    assert_eq!(jinhsi_wpn.level, 80);
    assert_eq!(jinhsi_wpn.rank, 2);
    assert!(jinhsi_wpn.locked);
    assert!(synced.iter().any(|w| {
        w.weapon_id == "variation"
            && w.level == 90
            && w.rank == 5
            && w.equipped_by_resonator.as_deref() == Some("shorekeeper")
    }));

    assert!(delete_owned_weapon_impl(&state, &saved.id).expect("delete owned weapon"));
    assert!(!delete_owned_weapon_impl(&state, &saved.id).expect("delete missing"));
    assert_eq!(list_owned_weapons_impl(&state).expect("remaining").len(), 1);
}

#[test]
fn scan_weapon_from_ocr_text_and_sources_handle_save_dedup_and_multiple_copies() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();

    // 1. Dry run (save_to_inventory = false) parses cleanly without persisting.
    let dry = scan_weapon_from_ocr_text_impl(
        &state,
        "Lethean Elegy\nRectifier\nLv.90/90\nSyntonization Rank 1\nEquipped: Phrolova",
        false,
    )
    .expect("dry weapon scan");
    assert_eq!(dry.weapon_id.as_deref(), Some("lethean_elegy"));
    assert_eq!(dry.weapon_name.as_deref(), Some("Lethean Elegy"));
    assert_eq!(dry.level, Some(90));
    assert_eq!(dry.rank, Some(1));
    assert_eq!(dry.equipped_by_resonator.as_deref(), Some("phrolova"));
    assert_eq!(dry.saved_weapon, None);
    assert!(list_owned_weapons_impl(&state).expect("empty").is_empty());

    // 2. Save enabled inserts Lethean Elegy equipped by Phrolova.
    let saved1 = scan_weapon_from_ocr_text_impl(
        &state,
        "Lethean Elegy\nLv.80 / 90\nSyntonization Rank 1\nEquipped by Phrolova",
        true,
    )
    .expect("save weapon scan 1");
    let first_id = saved1
        .saved_weapon
        .as_ref()
        .expect("saved weapon 1")
        .id
        .clone();
    assert_eq!(list_owned_weapons_impl(&state).expect("count 1").len(), 1);

    // 3. Re-scanning same weapon equipped by Phrolova at Lv.90 R2 deduplicates and updates in place.
    let saved2 = scan_weapon_from_ocr_text_impl(
        &state,
        "Lethean Elegy\nLv.90/90\nRank 2\nEquipped: Phrolova",
        true,
    )
    .expect("save weapon scan 2");
    let updated = saved2.saved_weapon.expect("saved weapon 2");
    assert_eq!(updated.id, first_id);
    assert_eq!(updated.level, 90);
    assert_eq!(updated.rank, 2);
    assert_eq!(list_owned_weapons_impl(&state).expect("still 1").len(), 1);

    // 4. Two unequipped Variation copies at different levels stay distinct, while rescanning the
    //    exact same unequipped copy deduplicates.
    let var_a = scan_weapon_from_ocr_text_impl(&state, "Variation\nLv.90/90\nR5", true)
        .expect("variation copy A");
    let var_a_id = var_a.saved_weapon.expect("var A").id;
    let var_a_rescan = scan_weapon_from_ocr_text_impl(&state, "Variation\nLv.90/90\nRank 5", true)
        .expect("variation copy A rescan");
    assert_eq!(
        var_a_rescan.saved_weapon.expect("var A rescan").id,
        var_a_id
    );

    let var_b = scan_weapon_from_ocr_text_impl(&state, "Variation\nLv.1/20\nR1", true)
        .expect("variation copy B");
    assert_ne!(var_b.saved_weapon.expect("var B").id, var_a_id);
    assert_eq!(list_owned_weapons_impl(&state).expect("3 total").len(), 3);

    // 5. Passive frame source + StubOcrEngine wrapper works end-to-end.
    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .build()
        .expect("synthetic frame");
    let mut source = MemoryFrameSource::new(vec![frame]);
    let ocr =
        StubOcrEngine::fixed("Ages of Harvest\nLv.90/90\nSyntonization Rank 1\nEquipped: Jinhsi");
    let from_frame = scan_screen_weapon_with_sources(&state, &mut source, &ocr, &profile, true)
        .expect("scan from frame");
    assert_eq!(from_frame.weapon_id.as_deref(), Some("ages_of_harvest"));
    assert_eq!(from_frame.equipped_by_resonator.as_deref(), Some("jinhsi"));
    assert!(from_frame.saved_weapon.is_some());
    assert_eq!(list_owned_weapons_impl(&state).expect("4 total").len(), 4);
}

#[test]
fn account_resources_ipc_and_full_profile_backup_roundtrip_and_legacy_compat() {
    use std::collections::BTreeMap;
    use wuwa_data::storage::{AccountResources, OwnedWeapon, ResourceInventoryMode};

    let source = test_state();

    // Default resources in empty DB.
    let default_res = get_account_resources_impl(&source).expect("default resources");
    assert_eq!(default_res, AccountResources::default());

    let weapon = upsert_owned_weapon_impl(
        &source,
        OwnedWeapon {
            id: "wpn-backup-1".to_string(),
            weapon_id: "emerald_of_genesis".to_string(),
            level: 90,
            rank: 1,
            equipped_by_resonator: Some("sanhua".to_string()),
            locked: true,
            updated_at: "2026-12-09T15:00:00Z".to_string(),
        },
    )
    .expect("seed owned weapon");

    let saved_resources = save_account_resources_impl(
        &source,
        AccountResources {
            mode: ResourceInventoryMode::Detailed,
            shell_credits: 2_350_000,
            resonator_exp: 95,
            weapon_exp: 44,
            echo_exp: 180,
            premium_tuners: 1_240,
            crystal_solvents: 12,
            generic_forgery_gold: 8,
            generic_weekly_boss_mats: 5,
            forgery_gold_by_weapon_type: BTreeMap::from([("Sword".to_string(), 19)]),
            weekly_boss_mats_by_key: BTreeMap::from([("unending_destruction".to_string(), 7)]),
            overworld_boss_mats_by_key: BTreeMap::from([("elegy_tacet_core".to_string(), 24)]),
            ascension_flowers_by_key: BTreeMap::from([("wintry_bell".to_string(), 45)]),
            updated_at: "2026-12-09T15:05:00Z".to_string(),
        },
    )
    .expect("seed account resources");

    // Export & import into fresh DB.
    let exported = export_full_profile_json_impl(&source).expect("export full profile");
    let dest = test_state();
    let summary = import_full_profile_json_impl(&dest, &exported).expect("import full profile");
    assert_eq!(summary.owned_weapons_imported, 1);
    assert_eq!(
        list_owned_weapons_impl(&dest).expect("restored weapons"),
        vec![weapon.clone()]
    );
    assert_eq!(
        get_account_resources_impl(&dest).expect("restored resources"),
        saved_resources
    );

    // Legacy backup omitting `owned_weapons` and `account_resources` imports cleanly and preserves existing data.
    let mut legacy_val: serde_json::Value =
        serde_json::from_str(&exported).expect("parse exported json");
    if let Some(obj) = legacy_val.as_object_mut() {
        obj.remove("owned_weapons");
        obj.remove("account_resources");
    }
    let legacy_json = serde_json::to_string(&legacy_val).expect("serialize legacy");
    let legacy_summary =
        import_full_profile_json_impl(&dest, &legacy_json).expect("import legacy profile");
    assert_eq!(legacy_summary.owned_weapons_imported, 0);
    assert_eq!(
        list_owned_weapons_impl(&dest).expect("existing weapon preserved"),
        vec![weapon]
    );
    assert_eq!(
        get_account_resources_impl(&dest).expect("existing resources preserved"),
        saved_resources
    );

    // Invalid owned weapon in backup is rejected upfront before mutating an empty DB.
    let clean = test_state();
    let mut invalid_val: serde_json::Value =
        serde_json::from_str(&exported).expect("parse exported");
    invalid_val["owned_weapons"][0]["rank"] = serde_json::json!(9);
    let invalid_json = serde_json::to_string(&invalid_val).expect("serialize invalid");
    let err = import_full_profile_json_impl(&clean, &invalid_json)
        .expect_err("invalid owned weapon rank must fail");
    assert_eq!(err.code, "DATA_VALIDATION");
    assert!(list_owned_weapons_impl(&clean)
        .expect("clean db untouched")
        .is_empty());
}

#[test]
fn recommend_account_teams_ipc_deserializes_defaults_handles_empty_and_synthesizes_weapons() {
    use wuwa_domain::account_solver::{AccountTeamSortMetric, GearSharingPolicy};
    use wuwa_domain::theorycraft::RotationStyle;

    // 1. All fields on AccountTeamRecommendationRequest are optional via #[serde(default)].
    let default_req: AccountTeamRecommendationRequest =
        serde_json::from_str("{}").expect("empty JSON object must deserialize with defaults");
    assert_eq!(default_req.rotation_style, RotationStyle::Standard);
    assert_eq!(
        default_req.gear_sharing_policy,
        GearSharingPolicy::ToaSwapBetweenTeams
    );
    assert_eq!(default_req.sort_by, AccountTeamSortMetric::CurrentDps);
    assert_eq!(default_req.top_n, 5);
    assert_eq!(default_req.max_disjoint_teams, None);
    assert_eq!(default_req.enemy_level, 100);
    assert!((default_req.enemy_resistance - 0.10).abs() < 1e-9);

    let state = test_state();

    // 2. Invalid enemy_level fails cleanly.
    let bad_req = AccountTeamRecommendationRequest {
        enemy_level: 0,
        ..AccountTeamRecommendationRequest::default()
    };
    let err = recommend_account_teams_impl(&state, bad_req).expect_err("enemy_level=0 must fail");
    assert_eq!(err.code, "INVALID_LEVEL");

    // 3. Empty account returns graceful empty result with French warning.
    let empty_res = recommend_account_teams_impl(&state, default_req.clone())
        .expect("empty account should return gracefully");
    assert_eq!(empty_res.owned_resonator_count, 0);
    assert!(empty_res.best_team.is_none());
    assert!(empty_res.top_teams.is_empty());
    assert!(empty_res.disjoint_teams.is_empty());
    assert!(!empty_res.warnings.is_empty());

    // 4. Saved builds with equipped weapons in a legacy DB where `owned_weapons` is still empty
    //    synthesizes virtual weapons and adds the required French warning.
    {
        let repo = state.lock_repo().expect("lock repo");
        for (res_id, wpn_id) in [
            ("jinhsi", "ages_of_harvest"),
            ("zhezhi", "rime_draped_sprouts"),
            ("shorekeeper", "stellar_symphony"),
        ] {
            repo.upsert_resonator_build(&SavedResonatorBuild {
                id: format!("build_{res_id}"),
                resonator_id: res_id.to_string(),
                level: 90,
                sequence_node: 0,
                weapon_id: Some(wpn_id.to_string()),
                weapon_level: 90,
                weapon_rank: 1,
                forte_levels: [10; 5],
                forte_bonus_nodes_unlocked: 10,
                updated_at: String::new(),
            })
            .expect("seed legacy resonator build");
        }
    }

    let synth_res = recommend_account_teams_impl(&state, default_req)
        .expect("synthesized weapon recommendation should succeed");
    assert_eq!(synth_res.owned_resonator_count, 3);
    assert_eq!(synth_res.owned_weapon_count, 0);
    assert!(
        synth_res.warnings.iter().any(|w| {
            w.contains("Inventaire d'armes vide : armes déduites depuis vos builds persos.")
        }),
        "expected French synthesized-weapons warning, got {:?}",
        synth_res.warnings
    );

    let best = synth_res.best_team.expect("should form 3-member team");
    assert_eq!(best.team_key, "jinhsi+shorekeeper+zhezhi");
    assert_eq!(best.members.len(), 3);
    assert!(best.current_dps > 5_000.0);
    assert!(best.potential_dps > best.current_dps * 2.0);
    assert!(best
        .members
        .iter()
        .any(|m| m.resonator_id == "jinhsi" && m.assigned_weapon_id == "ages_of_harvest"));
}

#[test]
fn recommend_account_teams_ipc_end_to_end_toa_swap_strict_no_share_and_potential_dps() {
    use wuwa_data::storage::OwnedWeapon;
    use wuwa_domain::account_solver::{AccountTeamSortMetric, GearSharingPolicy};
    use wuwa_domain::theorycraft::RotationStyle;

    let state = test_state();

    // Seed real owned weapons in SQLite first so subsequent build upserts auto-sync idempotently
    // onto these exact 6 owned weapon records rather than creating duplicates.
    let owned_weapons = [
        ("ow_1", "ages_of_harvest", 90, 1, Some("jinhsi")),
        ("ow_2", "rime_draped_sprouts", 90, 1, Some("zhezhi")),
        ("ow_3", "stellar_symphony", 90, 1, Some("shorekeeper")),
        ("ow_4", "red_spring", 90, 1, Some("camellya")),
        ("ow_5", "emerald_of_genesis", 90, 1, Some("sanhua")),
        ("ow_6", "variation", 90, 3, Some("verina")),
    ];
    for (id, wpn_id, level, rank, owner) in owned_weapons {
        upsert_owned_weapon_impl(
            &state,
            OwnedWeapon {
                id: id.to_string(),
                weapon_id: wpn_id.to_string(),
                level,
                rank,
                equipped_by_resonator: owner.map(str::to_string),
                locked: true,
                updated_at: String::new(),
            },
        )
        .expect("seed owned weapon");
    }

    // Seed 6 meta resonators (2 full synergistic teams).
    let builds = [
        ("jinhsi", 90, [10; 5], 10, "ages_of_harvest", 1),
        ("zhezhi", 90, [10; 5], 10, "rime_draped_sprouts", 1),
        ("shorekeeper", 90, [10; 5], 10, "stellar_symphony", 1),
        ("camellya", 90, [10; 5], 10, "red_spring", 1),
        ("sanhua", 90, [10; 5], 10, "emerald_of_genesis", 1),
        ("verina", 90, [10; 5], 10, "variation", 3),
    ];
    for (res_id, level, fortes, nodes, wpn_id, wpn_rank) in builds {
        upsert_resonator_build_impl(
            &state,
            &SavedResonatorBuild {
                id: format!("b_{res_id}"),
                resonator_id: res_id.to_string(),
                level,
                sequence_node: 0,
                weapon_id: Some(wpn_id.to_string()),
                weapon_level: 90,
                weapon_rank: wpn_rank,
                forte_levels: fortes,
                forte_bonus_nodes_unlocked: nodes,
                updated_at: String::new(),
            },
        )
        .expect("seed build");
    }

    // Seed Echo sets in SQLite (Celestial Light, Sun-sinking Eclipse, Rejuvenating Glow, Moonlit Clouds).
    let sets = [
        ("cl", "Celestial Light", Element::Spectro),
        ("sse", "Sun-sinking Eclipse", Element::Havoc),
        ("rg", "Rejuvenating Glow", Element::Spectro),
        ("mc", "Moonlit Clouds", Element::Glacio),
    ];
    for (prefix, sonata, el) in sets {
        let pieces = [
            (
                format!("{prefix}_c4"),
                format!("{prefix}_Boss"),
                EchoCost::Cost4,
                MainStatKind::CritRate,
                0.22,
            ),
            (
                format!("{prefix}_c3a"),
                format!("{prefix}_EliteA"),
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(el),
                0.30,
            ),
            (
                format!("{prefix}_c3b"),
                format!("{prefix}_EliteB"),
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(el),
                0.30,
            ),
            (
                format!("{prefix}_c1a"),
                format!("{prefix}_CommonA"),
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
            (
                format!("{prefix}_c1b"),
                format!("{prefix}_CommonB"),
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
        ];
        for (id, name, cost, main_kind, main_val) in pieces {
            upsert_echo_impl(
                &state,
                &Echo {
                    id,
                    name,
                    cost,
                    sonata_set: sonata.to_string(),
                    main_stat_kind: main_kind,
                    main_stat_value: main_val,
                    substats: vec![
                        SubstatRoll {
                            kind: SubstatKind::CritRate,
                            value: 0.087,
                        },
                        SubstatRoll {
                            kind: SubstatKind::CritDmg,
                            value: 0.174,
                        },
                        SubstatRoll {
                            kind: SubstatKind::EnergyRegen,
                            value: 0.108,
                        },
                    ],
                    locked_by_resonator: None,
                    quantity: 1,
                },
            )
            .expect("seed echo");
        }
    }

    // 1. ToaSwapBetweenTeams: 2 disjoint teams, 0 unused resonators, high real DPS, JSON round-trip.
    let toa_res = recommend_account_teams_impl(
        &state,
        AccountTeamRecommendationRequest {
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
            sort_by: AccountTeamSortMetric::CurrentDps,
            top_n: 5,
            max_disjoint_teams: None,
            ..AccountTeamRecommendationRequest::default()
        },
    )
    .expect("ToA swap recommendation");

    assert_eq!(toa_res.owned_resonator_count, 6);
    assert_eq!(toa_res.owned_weapon_count, 6);
    assert_eq!(toa_res.owned_echo_count, 20);
    assert_eq!(toa_res.disjoint_teams.len(), 2);
    assert!(toa_res.unused_owned_resonator_ids.is_empty());
    assert!(toa_res.disjoint_total_current_dps > 80_000.0);
    assert!(toa_res.disjoint_total_potential_dps >= toa_res.disjoint_total_current_dps);

    // Verify JSON serialization matches the exact snake_case enum contract expected by Lot C2.
    let serialized = serde_json::to_value(&toa_res).expect("serialize recommendations");
    assert_eq!(serialized["rotation_style"], "standard");
    assert_eq!(serialized["gear_sharing_policy"], "toa_swap_between_teams");
    assert_eq!(serialized["sort_by"], "current_dps");

    // 2. StrictNoShare: zero shared resonators, owned weapon IDs, OR echo IDs across disjoint teams.
    let strict_res = recommend_account_teams_impl(
        &state,
        AccountTeamRecommendationRequest {
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            sort_by: AccountTeamSortMetric::CurrentDps,
            top_n: 5,
            max_disjoint_teams: Some(2),
            ..AccountTeamRecommendationRequest::default()
        },
    )
    .expect("StrictNoShare recommendation");

    assert_eq!(strict_res.disjoint_teams.len(), 2);
    let mut seen_res = HashSet::new();
    let mut seen_weapons = HashSet::new();
    let mut seen_echoes = HashSet::new();
    for team in &strict_res.disjoint_teams {
        for member in &team.members {
            assert!(seen_res.insert(member.resonator_id.clone()));
            if let Some(ref oid) = member.assigned_owned_weapon_id {
                assert!(
                    seen_weapons.insert(oid.clone()),
                    "StrictNoShare must not reuse owned weapon '{oid}'"
                );
            }
            for eid in &member.assigned_echo_ids {
                assert!(
                    seen_echoes.insert(eid.clone()),
                    "StrictNoShare must not reuse echo '{eid}'"
                );
            }
        }
    }
    assert_eq!(seen_res.len(), 6);
    assert_eq!(seen_weapons.len(), 6);
}

#[test]
fn generate_account_roadmap_ipc_defaults_validation_and_end_to_end_modes() {
    use std::collections::BTreeMap;
    use wuwa_data::storage::{AccountResources, OwnedWeapon, ResourceInventoryMode};
    use wuwa_domain::account_roadmap::{
        AccountRoadmapMode, EchoSlotVerdict, EchoStoppingProfile, RoadmapActionKind,
    };
    use wuwa_domain::account_solver::GearSharingPolicy;
    use wuwa_domain::theorycraft::RotationStyle;

    // 1. All fields on AccountRoadmapRequest are optional via #[serde(default)].
    let default_req: AccountRoadmapRequest =
        serde_json::from_str("{}").expect("empty JSON object must deserialize with defaults");
    assert_eq!(default_req.mode, AccountRoadmapMode::ToaMultiTeam);
    assert!(default_req.focus_member_ids.is_empty());
    assert_eq!(default_req.rotation_style, RotationStyle::Standard);
    assert_eq!(
        default_req.gear_sharing_policy,
        GearSharingPolicy::ToaSwapBetweenTeams
    );
    assert_eq!(default_req.stopping_profile, EchoStoppingProfile::Balanced);
    assert_eq!(default_req.target_team_count, None);
    assert!((default_req.target_clear_dps - 38_000.0).abs() < 1e-9);
    assert!((default_req.safety_margin_pct - 15.0).abs() < 1e-9);
    assert_eq!(default_req.enemy_level, 100);
    assert!((default_req.enemy_resistance - 0.10).abs() < 1e-9);

    let state = test_state();

    // 2. Validation checks.
    let bad_dps = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            target_clear_dps: 0.0,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect_err("target_clear_dps = 0 must fail");
    assert_eq!(bad_dps.code, "INVALID_INPUT");

    let bad_enemy = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            enemy_level: 0,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect_err("enemy_level = 0 must fail");
    assert_eq!(bad_enemy.code, "INVALID_LEVEL");

    // 3. Empty account returns graceful report with French warning.
    let empty_report =
        generate_account_roadmap_impl(&state, default_req).expect("empty account roadmap");
    assert!(empty_report.teams.is_empty());
    assert!(empty_report.actions.is_empty());
    assert!(empty_report.echo_diagnostics.is_empty());
    assert_eq!(empty_report.resource_inventory_mode, "quick");
    assert!((empty_report.target_ready_dps - 43_700.0).abs() < 1e-6);
    assert!(!empty_report.warnings.is_empty());

    // 4. Seed 6 resonators (2 disjoint teams: built Jinhsi team + under-built Camellya team).
    let builds = [
        ("jinhsi", 90, [10; 5], 10, "ages_of_harvest", 90),
        ("zhezhi", 90, [10; 5], 10, "rime_draped_sprouts", 90),
        ("shorekeeper", 90, [10; 5], 10, "stellar_symphony", 90),
        ("camellya", 75, [7, 7, 7, 7, 6], 6, "red_spring", 75),
        ("sanhua", 80, [7, 7, 7, 7, 6], 6, "emerald_of_genesis", 80),
        ("verina", 80, [6, 6, 6, 6, 6], 6, "variation", 80),
    ];
    for (res_id, level, fortes, nodes, wpn_id, wpn_lv) in builds {
        upsert_resonator_build_impl(
            &state,
            &SavedResonatorBuild {
                id: format!("rm_b_{res_id}"),
                resonator_id: res_id.to_string(),
                level,
                sequence_node: 0,
                weapon_id: Some(wpn_id.to_string()),
                weapon_level: wpn_lv,
                weapon_rank: 1,
                forte_levels: fortes,
                forte_bonus_nodes_unlocked: nodes,
                updated_at: String::new(),
            },
        )
        .expect("seed resonator build");
    }

    let owned_weapons = [
        ("rm_w1", "ages_of_harvest", 90, 1, Some("jinhsi")),
        ("rm_w2", "rime_draped_sprouts", 90, 1, Some("zhezhi")),
        ("rm_w3", "stellar_symphony", 90, 1, Some("shorekeeper")),
        ("rm_w4", "red_spring", 75, 1, Some("camellya")),
        ("rm_w5", "emerald_of_genesis", 80, 1, Some("sanhua")),
        ("rm_w6", "variation", 80, 3, Some("verina")),
    ];
    for (id, wpn_id, level, rank, owner) in owned_weapons {
        upsert_owned_weapon_impl(
            &state,
            OwnedWeapon {
                id: id.to_string(),
                weapon_id: wpn_id.to_string(),
                level,
                rank,
                equipped_by_resonator: owner.map(str::to_string),
                locked: true,
                updated_at: String::new(),
            },
        )
        .expect("seed owned weapon");
    }

    // Seed strong Echoes for Jinhsi + Shorekeeper, weak Echoes for Camellya + a `+0` Havoc stack!
    let strong_subs = vec![
        SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.099,
        },
        SubstatRoll {
            kind: SubstatKind::CritDmg,
            value: 0.198,
        },
        SubstatRoll {
            kind: SubstatKind::AtkPct,
            value: 0.109,
        },
        SubstatRoll {
            kind: SubstatKind::SkillDmgPct,
            value: 0.109,
        },
        SubstatRoll {
            kind: SubstatKind::EnergyRegen,
            value: 0.108,
        },
    ];
    let weak_subs = vec![
        SubstatRoll {
            kind: SubstatKind::FlatHp,
            value: 360.0,
        },
        SubstatRoll {
            kind: SubstatKind::FlatDef,
            value: 40.0,
        },
    ];

    for (prefix, sonata, el, owner, subs) in [
        (
            "rm_cl",
            "Celestial Light",
            Element::Spectro,
            Some("jinhsi"),
            &strong_subs,
        ),
        (
            "rm_mc",
            "Moonlit Clouds",
            Element::Glacio,
            Some("zhezhi"),
            &strong_subs,
        ),
        (
            "rm_rg",
            "Rejuvenating Glow",
            Element::Spectro,
            Some("shorekeeper"),
            &strong_subs,
        ),
        (
            "rm_sse",
            "Sun-sinking Eclipse",
            Element::Havoc,
            Some("camellya"),
            &weak_subs,
        ),
    ] {
        let pieces = [
            (
                format!("{prefix}_c4"),
                format!("{prefix}_Boss"),
                EchoCost::Cost4,
                MainStatKind::CritDmg,
                0.44,
            ),
            (
                format!("{prefix}_c3a"),
                format!("{prefix}_EliteA"),
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(el),
                0.30,
            ),
            (
                format!("{prefix}_c3b"),
                format!("{prefix}_EliteB"),
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(el),
                0.30,
            ),
            (
                format!("{prefix}_c1a"),
                format!("{prefix}_CommonA"),
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
            (
                format!("{prefix}_c1b"),
                format!("{prefix}_CommonB"),
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
        ];
        for (id, name, cost, main_kind, main_val) in pieces {
            upsert_echo_impl(
                &state,
                &Echo {
                    id,
                    name,
                    cost,
                    sonata_set: sonata.to_string(),
                    main_stat_kind: main_kind,
                    main_stat_value: main_val,
                    substats: subs.clone(),
                    locked_by_resonator: owner.map(str::to_string),
                    quantity: 1,
                },
            )
            .expect("seed echo");
        }
    }

    // Add a stack of 6x `+0` Havoc Cost-3 Echoes in inventory for Camellya!
    upsert_echo_impl(
        &state,
        &Echo {
            id: "rm_stock_havoc_c3".to_string(),
            name: "Havoc Dreadmane".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Sun-sinking Eclipse".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
            main_stat_value: 0.060,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 6,
        },
    )
    .expect("seed +0 stock echo");

    // 5. Baseline with empty stock (ToaMultiTeam).
    let baseline = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::ToaMultiTeam,
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            target_team_count: Some(2),
            target_clear_dps: 32_000.0,
            safety_margin_pct: 15.0,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("baseline ToA roadmap");

    assert_eq!(baseline.teams.len(), 2);
    assert_eq!(baseline.echo_diagnostics.len(), 30);
    assert_eq!(
        baseline.stopped_echo_count + baseline.tune_stock_echo_count + baseline.refarm_echo_count,
        baseline.echo_diagnostics.len()
    );
    assert!(baseline.stopped_echo_count >= 10);
    assert!(baseline.tune_stock_echo_count >= 2);
    assert!(!baseline.actions.is_empty());
    assert!(baseline
        .actions
        .iter()
        .any(|a| a.kind == RoadmapActionKind::WeaponLevel));
    assert!(baseline
        .actions
        .iter()
        .any(|a| a.kind == RoadmapActionKind::EchoTuneStock));
    assert!(
        baseline
            .echo_diagnostics
            .iter()
            .any(|d| d.verdict == EchoSlotVerdict::TuneOwnedStock
                && d.matching_plus0_stock_count == 6)
    );

    // Verify exact snake_case JSON wire contract expected by Lot D2 frontend.
    let serialized = serde_json::to_value(&baseline).expect("serialize roadmap");
    assert_eq!(serialized["mode"], "toa_multi_team");
    assert_eq!(serialized["rotation_style"], "standard");
    assert_eq!(serialized["gear_sharing_policy"], "strict_no_share");
    assert_eq!(serialized["stopping_profile"], "balanced");
    assert_eq!(serialized["resource_inventory_mode"], "quick");

    // 6. Save Detailed resources in SQLite and verify net Waveplates & missing Forgery drop!
    save_account_resources_impl(
        &state,
        AccountResources {
            mode: ResourceInventoryMode::Detailed,
            shell_credits: 1_500_000,
            resonator_exp: 60,
            weapon_exp: 40,
            echo_exp: 120,
            premium_tuners: 400,
            crystal_solvents: 5,
            generic_forgery_gold: 6,
            generic_weekly_boss_mats: 6,
            forgery_gold_by_weapon_type: BTreeMap::from([("Sword".to_string(), 25)]),
            weekly_boss_mats_by_key: BTreeMap::new(),
            overworld_boss_mats_by_key: BTreeMap::new(),
            ascension_flowers_by_key: BTreeMap::new(),
            updated_at: String::new(),
        },
    )
    .expect("save detailed resources");

    let with_stock = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::ToaMultiTeam,
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            target_team_count: Some(2),
            target_clear_dps: 32_000.0,
            safety_margin_pct: 15.0,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("roadmap with detailed stock");

    assert_eq!(with_stock.resource_inventory_mode, "detailed");
    assert!(with_stock.total_net_waveplates < baseline.total_net_waveplates);
    assert!(with_stock.shopping_list.forgery_gold < baseline.shopping_list.forgery_gold);
    assert!(with_stock
        .warnings
        .iter()
        .any(|w| w.contains("Solvant(s) de cristal")));

    // 7. FocusTeam mode targets only the explicitly requested team.
    let focused = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![
                "camellya".to_string(),
                "sanhua".to_string(),
                "verina".to_string(),
            ],
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("focus team roadmap");

    assert_eq!(focused.mode, AccountRoadmapMode::FocusTeam);
    assert_eq!(focused.teams.len(), 1);
    assert_eq!(focused.teams[0].team_key, "camellya+sanhua+verina");
    assert!(focused
        .actions
        .iter()
        .all(|a| a.team_key == "camellya+sanhua+verina"));
}

#[test]
fn echo_farming_plan_and_upgrade_strategy_ipc_end_to_end() {
    use wuwa_data::storage::{AccountResources, ResourceInventoryMode};
    use wuwa_domain::account_roadmap::{AccountRoadmapMode, EchoStoppingProfile};
    use wuwa_domain::account_solver::GearSharingPolicy;
    use wuwa_domain::echo::{
        EchoFarmDifficulty, EchoFarmSource, EchoStrategyComparisonInput, EchoUpgradeGoal,
        EchoUpgradePolicy,
    };

    // 1. Standalone compare_echo_upgrade_strategies validation & exact Markov DP
    let bad = compare_echo_upgrade_strategies_impl(EchoStrategyComparisonInput {
        minutes_per_good_plus0: -1.0,
        ..EchoStrategyComparisonInput::default()
    })
    .expect_err("negative minutes must fail");
    assert_eq!(bad.code, "INVALID_INPUT");

    let cmp = compare_echo_upgrade_strategies_impl(EchoStrategyComparisonInput {
        goal: EchoUpgradeGoal::DoubleCrit,
        other_desired_count: 3,
        useful_substat_count: None,
        farm_difficulty: EchoFarmDifficulty::VeryEasy,
        minutes_per_good_plus0: 0.9,
        waveplates_per_good_plus0: 0,
        stock_echo_exp: 100_000,
        stock_tuners: 90,
        owned_plus0_count: 0,
    })
    .expect("valid strategy comparison");
    assert_eq!(cmp.recommended_policy, EchoUpgradePolicy::UltraEcoPlus5);
    assert_eq!(cmp.rows.len(), 5);
    assert!((cmp.rows[4].success_probability_pct - 12.82).abs() < 1e-6);
    assert!((cmp.rows[4].expected_echoes_needed - 7.80).abs() < 1e-6);
    for pair in cmp.rows.windows(2) {
        assert!(pair[0].expected_net_echo_exp < pair[1].expected_net_echo_exp);
        assert!(pair[0].expected_net_tuners < pair[1].expected_net_tuners);
    }

    // 2. Full roadmap IPC with real v1 static dataset (verifies sonata_sets.json farm_source wiring!)
    let state = test_state();
    assert_eq!(
        state
            .dataset()
            .sonata_set("dream_of_the_lost")
            .and_then(|s| s.echo_farm_source()),
        Some(EchoFarmSource::NightmareNest)
    );
    assert_eq!(
        state
            .dataset()
            .sonata_set("shadow_of_shattered_dreams")
            .and_then(|s| s.echo_farm_source()),
        Some(EchoFarmSource::NightmareBoss)
    );
    assert_eq!(
        state
            .dataset()
            .sonata_set("sun_sinking_eclipse")
            .and_then(|s| s.echo_farm_source()),
        Some(EchoFarmSource::TacetFieldOrGateways)
    );

    // Seed Phrolova (Nightmare Nest: Dream of the Lost) + Camellya (Tacet Field: Sun-sinking Eclipse)
    for (rid, wid) in [
        ("phrolova", "lethean_elegy"),
        ("camellya", "red_spring"),
        ("verina", "variation"),
    ] {
        upsert_resonator_build_impl(
            &state,
            &SavedResonatorBuild {
                id: format!("lot35_build_{rid}"),
                resonator_id: rid.to_string(),
                level: 90,
                weapon_id: Some(wid.to_string()),
                weapon_level: 90,
                weapon_rank: 1,
                sequence_node: 0,
                forte_levels: [10; 5],
                forte_bonus_nodes_unlocked: 10,
                updated_at: String::new(),
            },
        )
        .expect("seed build");
    }

    // Seed stock resources: 100 Premium Sealed Tubes (= 500,000 Echo EXP) + 350 Tuners
    save_account_resources_impl(
        &state,
        AccountResources {
            mode: ResourceInventoryMode::Quick,
            echo_exp: 100,
            premium_tuners: 350,
            ..AccountResources::default()
        },
    )
    .expect("seed resources");

    // Seed 6x +0 Havoc Cost-3 Sun-sinking Eclipse stock for Camellya -> tune_owned_stock group
    upsert_echo_impl(
        &state,
        &Echo {
            id: "lot35_stock_havoc_c3".to_string(),
            name: "Havoc Dreadmane".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Sun-sinking Eclipse".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
            main_stat_value: 0.060,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 6,
        },
    )
    .expect("seed +0 stock");

    let roadmap = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![
                "phrolova".to_string(),
                "camellya".to_string(),
                "verina".to_string(),
            ],
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::Auto,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("roadmap with echo farming plan");

    let plan = &roadmap.echo_farming_plan;
    assert_eq!(plan.selected_policy, EchoUpgradePolicy::Auto);
    assert_eq!(plan.strategy_overview.len(), 5);
    assert_eq!(plan.stock_echo_exp_available, 500_000);
    assert_eq!(plan.stock_tuners_available, 350);
    assert!(plan.total_slots_to_farm >= 10);

    let keys: Vec<&str> = plan
        .routine_groups
        .iter()
        .map(|g| g.group_key.as_str())
        .collect();
    assert!(keys.contains(&"tune_owned_stock"));
    assert!(keys.contains(&"nightmare_nest"));
    assert!(keys.contains(&"nightmare_boss"));
    assert!(keys.contains(&"tacet_field_gateways"));

    // Explicit policy override (UltraEcoPlus5) lowers total expected net EXP vs RushPlus25!
    let ultra = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![
                "phrolova".to_string(),
                "camellya".to_string(),
                "verina".to_string(),
            ],
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::UltraEcoPlus5,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("ultra eco roadmap");
    let rush = generate_account_roadmap_impl(
        &state,
        AccountRoadmapRequest {
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![
                "phrolova".to_string(),
                "camellya".to_string(),
                "verina".to_string(),
            ],
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::RushPlus25,
            ..AccountRoadmapRequest::default()
        },
    )
    .expect("rush roadmap");
    assert_eq!(
        ultra.echo_farming_plan.selected_policy,
        EchoUpgradePolicy::UltraEcoPlus5
    );
    assert!(
        ultra.echo_farming_plan.total_expected_net_echo_exp
            < rush.echo_farming_plan.total_expected_net_echo_exp
    );
    assert!(
        ultra.echo_farming_plan.total_expected_plus0_echoes
            > rush.echo_farming_plan.total_expected_plus0_echoes
    );

    // Verify exact JSON field names and enum serialization on echo_farming_plan
    assert_eq!(
        serde_json::to_value(EchoUpgradePolicy::UltraEcoPlus5).unwrap(),
        "ultra_eco_plus5"
    );
    assert_eq!(
        serde_json::to_value(EchoUpgradePolicy::EcoPlus10).unwrap(),
        "eco_plus10"
    );
    assert_eq!(
        serde_json::to_value(EchoUpgradePolicy::BalancedPlus15).unwrap(),
        "balanced_plus15"
    );
    assert_eq!(
        serde_json::to_value(EchoUpgradePolicy::FastPlus20).unwrap(),
        "fast_plus20"
    );
    assert_eq!(
        serde_json::to_value(EchoUpgradePolicy::RushPlus25).unwrap(),
        "rush_plus25"
    );
    assert_eq!(
        serde_json::to_value(EchoFarmSource::TacetFieldOrGateways).unwrap(),
        "tacet_field_or_gateways"
    );
    assert_eq!(
        serde_json::to_value(EchoFarmDifficulty::VeryEasy).unwrap(),
        "very_easy"
    );
    assert_eq!(
        serde_json::to_value(EchoUpgradeGoal::DoubleCritPlusOne).unwrap(),
        "double_crit_plus_one"
    );
    let json = serde_json::to_value(&roadmap.echo_farming_plan).expect("serialize plan");
    assert_eq!(json["selected_policy"], "auto");
    assert!(json["strategy_overview"].is_array());
    assert!(json["routine_groups"].is_array());
    assert!(json["total_slots_to_farm"].is_number());
    assert!(json["stock_echo_exp_coverage_pct"].is_number());
    assert!(json["stock_tuners_coverage_pct"].is_number());
}

#[test]
fn real_weapon_screenshots_ocr_verification() {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use wuwa_capture::ports::{CaptureError, OcrEngine};
    use wuwa_capture::replay::MemoryFrameSource;

    if !Command::new("tesseract")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }

    static COUNTER: AtomicU64 = AtomicU64::new(1);
    struct LocalTesseract;
    impl OcrEngine for LocalTesseract {
        fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
            let mut png_bytes = Vec::new();
            PngEncoder::new(&mut png_bytes)
                .write_image(
                    frame.rgba(),
                    frame.width(),
                    frame.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let tmp = std::env::temp_dir().join(format!(
                "wuwa-test-wpn-ocr-{}-{seq}.png",
                std::process::id()
            ));
            std::fs::write(&tmp, &png_bytes).map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
            let out = Command::new("tesseract")
                .arg(&tmp)
                .arg("stdout")
                .arg("--psm")
                .arg("6")
                .output();
            let _ = std::fs::remove_file(&tmp);
            let out = out.map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        }
    }

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let ocr = LocalTesseract;
    let fixtures_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/test_fixtures");

    let cases = [
        (
            "weapon_backpack_lethean_elegy.jpg",
            "lethean_elegy",
            "Lethean Elegy",
            90u8,
            1u8,
        ),
        (
            "weapon_guardian_rectifier.png",
            "guardian_rectifier",
            "Guardian Rectifier",
            20u8,
            1u8,
        ),
        (
            "weapon_tyro_sword_r5.png",
            "tyro_sword",
            "Tyro Sword",
            60u8,
            5u8,
        ),
        (
            "weapon_jinzhou_keeper.png",
            "jinzhou_keeper",
            "Jinzhou Keeper",
            70u8,
            1u8,
        ),
    ];

    for (file, exp_id, exp_name, exp_lvl, exp_rank) in cases {
        let path = fixtures_dir.join(file);
        let decoded = image::open(&path).expect("open fixture").to_rgba8();
        let (w, h) = decoded.dimensions();
        let frame = Frame::try_new(0, w, h, decoded.into_raw()).expect("frame");
        let mut source = MemoryFrameSource::new(vec![frame]);

        let scanned = scan_screen_weapon_with_sources(&state, &mut source, &ocr, &profile, true)
            .unwrap_or_else(|err| {
                panic!("scan_screen_weapon_with_sources failed on {file}: {err:?}")
            });

        assert_eq!(
            scanned.weapon_id.as_deref(),
            Some(exp_id),
            "weapon_id mismatch on {file}: {scanned:?}"
        );
        assert_eq!(
            scanned.weapon_name.as_deref(),
            Some(exp_name),
            "weapon_name mismatch on {file}: {scanned:?}"
        );
        assert_eq!(
            scanned.level,
            Some(exp_lvl),
            "level mismatch on {file}: {scanned:?}"
        );
        assert_eq!(
            scanned.rank,
            Some(exp_rank),
            "rank mismatch on {file}: {scanned:?}"
        );
        let saved = scanned
            .saved_weapon
            .as_ref()
            .unwrap_or_else(|| panic!("expected saved_weapon on {file}"));
        assert_eq!(saved.weapon_id, exp_id);
        assert_eq!(saved.level, exp_lvl);
        assert_eq!(saved.rank, exp_rank);
    }

    assert_eq!(
        list_owned_weapons_impl(&state)
            .expect("list persisted fixture weapons")
            .len(),
        4
    );
}

#[test]
fn auto_sync_owned_weapons_from_build_upsert_and_roster_merge() {
    let state = test_state();

    // 1. Upserting a Resonator build with a valid static weapon_id auto-syncs `owned_weapons`.
    upsert_resonator_build_impl(
        &state,
        &SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_level: 80,
            weapon_rank: 1,
            forte_levels: [6, 10, 10, 10, 6],
            forte_bonus_nodes_unlocked: 10,
            updated_at: String::new(),
        },
    )
    .expect("upsert jinhsi build");

    let after_first = list_owned_weapons_impl(&state).expect("list after first upsert");
    assert_eq!(after_first.len(), 1);
    assert_eq!(after_first[0].weapon_id, "ages_of_harvest");
    assert_eq!(after_first[0].level, 80);
    assert_eq!(after_first[0].rank, 1);
    assert_eq!(
        after_first[0].equipped_by_resonator.as_deref(),
        Some("jinhsi")
    );
    let first_owned_id = after_first[0].id.clone();

    // Updating the same build's weapon level/rank updates the existing owned_weapons row in place.
    upsert_resonator_build_impl(
        &state,
        &SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 1,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_level: 90,
            weapon_rank: 2,
            forte_levels: [6, 10, 10, 10, 6],
            forte_bonus_nodes_unlocked: 10,
            updated_at: String::new(),
        },
    )
    .expect("update jinhsi build");

    let after_update = list_owned_weapons_impl(&state).expect("list after update");
    assert_eq!(after_update.len(), 1);
    assert_eq!(after_update[0].id, first_owned_id);
    assert_eq!(after_update[0].level, 90);
    assert_eq!(after_update[0].rank, 2);

    // 2. Overview-only roster merge (no weapon scanned) must NOT fabricate a fake owned weapon.
    let overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 0",
        state.dataset(),
    )
    .expect("parse phrolova overview");
    merge_scanned_roster_into_build(&state, &overview, None)
        .expect("merge phrolova overview")
        .expect("saved phrolova build");
    assert_eq!(
        list_owned_weapons_impl(&state)
            .expect("no fake weapon on overview")
            .len(),
        1
    );

    // 3. Scanning Phrolova's real weapon via roster merge DOES auto-sync into `owned_weapons`.
    let weapon_scan = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 90/90\nSyntonize Rank 1",
        state.dataset(),
    )
    .expect("parse lethean elegy");
    merge_scanned_roster_into_build(&state, &weapon_scan, None)
        .expect("merge phrolova weapon")
        .expect("updated phrolova build");

    let owned = list_owned_weapons_impl(&state).expect("list after weapon merge");
    assert_eq!(owned.len(), 2);
    assert!(owned.iter().any(|w| {
        w.weapon_id == "lethean_elegy"
            && w.level == 90
            && w.rank == 1
            && w.equipped_by_resonator.as_deref() == Some("phrolova")
    }));
}

#[test]
fn smart_scan_f10_saves_unequipped_and_wrapped_backpack_weapons_and_watch_scan_dedups() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (_, _, echo_w, echo_h) = profile
        .echo_details_panel
        .to_pixel_bounds(1280, 720)
        .expect("echo bounds");

    let bag_frame = SyntheticHudBuilder::new(1280, 720, profile.clone())
        .timestamp_ms(1_000)
        .background([28, 32, 42, 255])
        .build()
        .expect("bag frame");

    // 1. Unequipped Backpack weapon -> SmartScanOutcome::Weapon, persisted to `owned_weapons`.
    let unequipped_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_right_panel = (crop.width() == echo_w && crop.height() == echo_h)
            || (crop.width() == echo_w + 32 && crop.height() == echo_h + 32);
        if is_right_panel {
            Ok("Variation\nRectifier\nLv. 90/90\nRank 5\nEnergy Regen 51.8%".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut src1 = MemoryFrameSource::new([bag_frame.clone()]);
    let outcome1 = smart_scan_frame_with_sources(&state, &mut src1, &unequipped_ocr, &profile)
        .expect("f10 unequipped backpack weapon");
    match outcome1 {
        SmartScanOutcome::Weapon { result, toast } => {
            assert_eq!(result.weapon_id.as_deref(), Some("variation"));
            assert_eq!(result.level, Some(90));
            assert_eq!(result.rank, Some(5));
            assert_eq!(result.equipped_by_resonator, None);
            assert!(result.saved_weapon.is_some());
            assert_eq!(toast.source, "f10");
            assert_eq!(toast.status, "saved");
            assert_eq!(toast.saved_count, 1);
            assert_eq!(toast.duplicate_count, 0);
        }
        other => panic!("expected SmartScanOutcome::Weapon, got {other:?}"),
    }

    // Re-scanning the exact same unequipped weapon deduplicates cleanly.
    let mut src2 = MemoryFrameSource::new([bag_frame.clone()]);
    let outcome2 = smart_scan_frame_with_sources(&state, &mut src2, &unequipped_ocr, &profile)
        .expect("f10 duplicate backpack weapon");
    match outcome2 {
        SmartScanOutcome::Weapon { result, toast } => {
            assert_eq!(result.weapon_id.as_deref(), Some("variation"));
            assert!(result.saved_weapon.is_some());
            assert_eq!(toast.status, "duplicate");
            assert_eq!(toast.saved_count, 0);
            assert_eq!(toast.duplicate_count, 1);
        }
        other => panic!("expected duplicate SmartScanOutcome::Weapon, got {other:?}"),
    }
    assert_eq!(
        list_owned_weapons_impl(&state)
            .expect("still 1 weapon")
            .len(),
        1
    );

    // 2. Wrapped two-line weapon title caught by Step 2b `parse_weapon_bag_ocr_text` fallback.
    let wrapped_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_right_panel = (crop.width() == echo_w && crop.height() == echo_h)
            || (crop.width() == echo_w + 32 && crop.height() == echo_h + 32);
        if is_right_panel {
            Ok("Emerald of\nGenesis\nSword\nLv. 90/90\nSyntonization Rank 1".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut src3 = MemoryFrameSource::new([bag_frame.clone()]);
    let outcome3 = smart_scan_frame_with_sources(&state, &mut src3, &wrapped_ocr, &profile)
        .expect("f10 wrapped weapon fallback");
    match outcome3 {
        SmartScanOutcome::Weapon { result, toast } => {
            assert_eq!(result.weapon_id.as_deref(), Some("emerald_of_genesis"));
            assert_eq!(result.level, Some(90));
            assert_eq!(result.rank, Some(1));
            assert!(result.saved_weapon.is_some());
            assert_eq!(toast.status, "saved");
        }
        other => panic!("expected SmartScanOutcome::Weapon for wrapped title, got {other:?}"),
    }
    assert_eq!(list_owned_weapons_impl(&state).expect("2 weapons").len(), 2);

    // 3. Watch & Scan Weapons single-frame helper saves once, then reports duplicate on rescan,
    //    and skips black frames without invoking OCR.
    let watch_ocr = StubOcrEngine::fixed("Stringmaster\nLv. 80/90\nRank 1");
    let (watch_res1, watch_dup1) =
        watch_scan_weapon_frame_once(&state, &bag_frame, &profile, &watch_ocr)
            .expect("watch scan 1")
            .expect("recognized stringmaster");
    assert_eq!(watch_res1.weapon_id.as_deref(), Some("stringmaster"));
    assert!(!watch_dup1);

    let (watch_res2, watch_dup2) =
        watch_scan_weapon_frame_once(&state, &bag_frame, &profile, &watch_ocr)
            .expect("watch scan 2")
            .expect("dedup stringmaster");
    assert_eq!(watch_res2.weapon_id.as_deref(), Some("stringmaster"));
    assert!(watch_dup2);
    assert_eq!(list_owned_weapons_impl(&state).expect("3 weapons").len(), 3);

    let black_frame = Frame::try_new(2_000, 1280, 720, vec![0u8; 1280 * 720 * 4]).expect("black");
    assert!(
        watch_scan_weapon_frame_once(&state, &black_frame, &profile, &watch_ocr)
            .expect("black frame watch scan")
            .is_none()
    );
}

#[test]
fn lot31b_sidebar_switch_guard_invalidates_last_resonator_on_weapon_and_forte_tabs() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (width, height) = (1920u32, 1080u32);
    let (_, _, res_w, res_h) = profile
        .resonator_panel
        .to_pixel_bounds(width, height)
        .expect("resonator bounds");

    let sidebar_portrait_a = NormalizedRect {
        x: 0.925,
        y: 0.18,
        w: 0.050,
        h: 0.15,
    };
    let sidebar_portrait_b = NormalizedRect {
        x: 0.925,
        y: 0.46,
        w: 0.050,
        h: 0.15,
    };

    // Frame A: Phrolova Overview with right-sidebar portrait pattern A.
    let overview_frame_a = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(1_000)
        .background([24, 28, 36, 255])
        .fill_rect(sidebar_portrait_a, [235, 215, 200, 255])
        .build()
        .expect("overview frame A");

    let overview_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_left = (crop.width() == res_w && crop.height() == res_h)
            || (crop.width() == res_w + 32 && crop.height() == res_h + 32);
        if is_left {
            Ok("Phrolova\nLv. 90/90\nSequence 1".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut src_overview = MemoryFrameSource::new([overview_frame_a]);
    let overview_out =
        smart_scan_frame_with_sources(&state, &mut src_overview, &overview_ocr, &profile)
            .expect("scan overview A");
    match overview_out {
        SmartScanOutcome::Roster { result, .. } => {
            let saved = result.saved_build.expect("saved phrolova build");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(
                saved.weapon_id, None,
                "Overview scan must NOT fabricate a weapon"
            );
            assert_eq!(saved.weapon_level, 1);
            assert_eq!(saved.weapon_rank, 0);
        }
        other => panic!("expected SmartScanOutcome::Roster for Overview, got {other:?}"),
    }

    // Frame B (Weapon tab): user switched to another character on the right sidebar (pattern B)
    // WITHOUT visiting Overview -> must clear `last_scanned_resonator_id`, NOT corrupt Phrolova,
    // and return the clear French switch-detected warning toast.
    let weapon_frame_b = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(2_000)
        .background([24, 28, 36, 255])
        .fill_rect(sidebar_portrait_b, [235, 215, 200, 255])
        .build()
        .expect("weapon frame B");
    let weapon_ocr = StubOcrEngine::with_fn(move |crop| {
        let is_left = (crop.width() == res_w && crop.height() == res_h)
            || (crop.width() == res_w + 32 && crop.height() == res_h + 32);
        if is_left {
            Ok("Lethean Elegy\nLv. 80/80\nSyntonize Rank 2".to_string())
        } else {
            Ok(String::new())
        }
    });
    let mut src_weapon_b = MemoryFrameSource::new([weapon_frame_b]);
    let weapon_switch_out =
        smart_scan_frame_with_sources(&state, &mut src_weapon_b, &weapon_ocr, &profile)
            .expect("scan weapon B after switch");
    match weapon_switch_out {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(!result.updated);
            assert!(result.saved_build.is_none());
            assert_eq!(toast.status, "partial");
            assert!(
                toast
                    .detail
                    .contains("Changement de perso détecté hors Aperçu"),
                "unexpected toast detail: {}",
                toast.detail
            );
        }
        other => panic!("expected switch warning Roster outcome, got {other:?}"),
    }
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("check cleared resonator"),
        None,
        "character switch must clear last_scanned_resonator_id"
    );
    let stored_after_weapon_switch = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(stored_after_weapon_switch.len(), 1);
    assert_eq!(
        stored_after_weapon_switch[0].weapon_id, None,
        "Phrolova must remain untouched after switch on Weapon tab"
    );

    // Re-seed Phrolova with sidebar pattern A, then switch character on a Forte tab -> must also
    // invalidate instead of overwriting Phrolova's Forte levels!
    let overview_frame_a2 = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(3_000)
        .background([24, 28, 36, 255])
        .fill_rect(sidebar_portrait_a, [235, 215, 200, 255])
        .build()
        .expect("overview frame A2");
    let mut src_overview2 = MemoryFrameSource::new([overview_frame_a2]);
    let _ = smart_scan_frame_with_sources(&state, &mut src_overview2, &overview_ocr, &profile)
        .expect("re-scan overview A");

    // Synthesize a Forte screen with sidebar pattern B (different character on right sidebar!).
    let forte_b = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(4_000)
        .background([24, 28, 36, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.024,
                y: 0.535,
                w: 0.030,
                h: 0.060,
            },
            [235, 205, 115, 255],
        )
        .fill_rect(sidebar_portrait_b, [235, 215, 200, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.232,
                y: 0.559,
                w: 0.024,
                h: 0.040,
            },
            [240, 240, 240, 255],
        )
        .fill_rect(
            NormalizedRect {
                x: 0.348,
                y: 0.436,
                w: 0.024,
                h: 0.040,
            },
            [240, 240, 240, 255],
        )
        .build()
        .expect("forte frame B");

    let forte_ocr = StubOcrEngine::fixed(
        "Lv.10/10\nForte Circuit\nLv.9/10  Lv.8/10\nResonance Skill  Resonance Liberation\nLv.7/10  Lv.6/10\nNormal Attack  Intro Skill",
    );
    let mut src_forte_b = MemoryFrameSource::new([forte_b]);
    let forte_switch_out =
        smart_scan_frame_with_sources(&state, &mut src_forte_b, &forte_ocr, &profile)
            .expect("scan forte B after switch");
    match forte_switch_out {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(!result.updated);
            assert!(result.saved_build.is_none());
            assert_eq!(toast.status, "partial");
            assert!(toast
                .detail
                .contains("Changement de perso détecté hors Aperçu"));
        }
        other => panic!("expected switch warning Roster outcome for Forte, got {other:?}"),
    }
    let stored_after_forte_switch = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(
        stored_after_forte_switch[0].forte_levels,
        [1, 1, 1, 1, 1],
        "Phrolova's Forte levels must NOT be corrupted after character switch"
    );
    assert_eq!(stored_after_forte_switch[0].forte_bonus_nodes_unlocked, 0);
}

#[test]
fn lot31b_forte_unread_levels_toast_warning_and_weapon_level_downgrade_update() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (width, height) = (1920u32, 1080u32);

    // 1. Seed Phrolova with weapon Lv.90, then scan weapon Lv.80 -> MUST update to 80 (< 90).
    let overview = wuwa_data::import::parse_roster_screen_ocr(
        "Phrolova\nLv. 90/90\nSequence 0",
        state.dataset(),
    )
    .expect("parse overview");
    let _ = merge_scanned_roster_into_build(&state, &overview, None).expect("merge overview");

    let weapon_lv90 = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 90/90\nSyntonize Rank 1",
        state.dataset(),
    )
    .expect("parse weapon lv90");
    let b1 = merge_scanned_roster_into_build(&state, &weapon_lv90, None)
        .expect("merge lv90")
        .expect("build lv90");
    assert_eq!(b1.weapon_level, 90);
    assert_eq!(b1.weapon_rank, 1);

    let weapon_lv80 = wuwa_data::import::parse_roster_screen_ocr(
        "Lethean Elegy\nLv. 80/80\nSyntonize Rank 3",
        state.dataset(),
    )
    .expect("parse weapon lv80");
    let b2 = merge_scanned_roster_into_build(&state, &weapon_lv80, None)
        .expect("merge lv80")
        .expect("build lv80");
    assert_eq!(
        b2.weapon_level, 80,
        "scanning a lower weapon level (80 < 90) must always update prev.weapon_level"
    );
    assert_eq!(b2.weapon_rank, 3);

    // 2. Forte screen where nodes are detected but OCR reads zero skill levels -> clear French warning toast.
    let forte_frame = SyntheticHudBuilder::new(width, height, profile.clone())
        .timestamp_ms(5_000)
        .background([24, 28, 36, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.024,
                y: 0.535,
                w: 0.030,
                h: 0.060,
            },
            [235, 205, 115, 255],
        )
        .build()
        .expect("forte frame");
    let empty_ocr = StubOcrEngine::fixed("");
    let mut src = MemoryFrameSource::new([forte_frame]);
    let outcome = smart_scan_frame_with_sources(&state, &mut src, &empty_ocr, &profile)
        .expect("scan forte unread levels");
    match outcome {
        SmartScanOutcome::Roster { result, toast } => {
            assert_eq!(result.scanned.source_screen, "resonator_forte");
            assert_eq!(result.scanned.forte_levels, None);
            assert_eq!(toast.status, "partial");
            assert!(
                toast
                    .detail
                    .contains("Nœuds détectés mais niveaux de compétences non lus"),
                "expected unread forte levels warning toast, got: {}",
                toast.detail
            );
        }
        other => panic!("expected SmartScanOutcome::Roster, got {other:?}"),
    }
}

#[test]
fn lot31b_dual_pass_echo_merges_non_conflicting_substats_from_preprocessed_and_raw() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let frame = SyntheticHudBuilder::new(1920, 1080, profile.clone())
        .timestamp_ms(1_000)
        .background([24, 28, 36, 255])
        .build()
        .expect("echo frame");

    // Pass 1 (preprocessed) reads 3 substats; Pass 2 (raw) recovers 2 additional non-conflicting
    // substats + 1 overlapping substat -> dual-pass merge yields all 5 valid substats!
    let pass_counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let pass_counter_clone = std::sync::Arc::clone(&pass_counter);
    let ocr = StubOcrEngine::with_fn(move |_| {
        let n = pass_counter_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            Ok("\
Havoc Dreadmane
Cost 3
+25
Sonata Effect: Sun-sinking Eclipse
Havoc DMG Bonus 30.0%
ATK 100
Crit. Rate 8.1%
Crit. DMG 16.2%
ATK 8.6%
"
            .to_string())
        } else {
            Ok("\
Havoc Dreadmane
Cost 3
+25
Sonata Effect: Sun-sinking Eclipse
Havoc DMG Bonus 30.0%
ATK 100
Crit. Rate 8.1%
Energy Regen 10.0%
Resonance Skill DMG Bonus 9.4%
"
            .to_string())
        }
    });

    let mut source = MemoryFrameSource::new([frame]);
    let card = scan_screen_echo_with_sources_and_dataset(
        &mut source,
        &ocr,
        &profile,
        Some(state.dataset()),
    )
    .expect("dual-pass merged echo scan");

    assert_eq!(card.echoes.len(), 1);
    let echo = &card.echoes[0];
    assert_eq!(echo.name, "Havoc Dreadmane");
    assert_eq!(echo.sonata_set, "Sun-sinking Eclipse");
    assert_eq!(
        echo.substats.len(),
        5,
        "dual-pass must merge non-conflicting valid substats up to 5: {:?}",
        echo.substats
    );
    let kinds: Vec<SubstatKind> = echo.substats.iter().map(|s| s.kind).collect();
    assert!(kinds.contains(&SubstatKind::CritRate));
    assert!(kinds.contains(&SubstatKind::CritDmg));
    assert!(kinds.contains(&SubstatKind::AtkPct));
    assert!(kinds.contains(&SubstatKind::EnergyRegen));
    assert!(kinds.contains(&SubstatKind::SkillDmgPct));
}

#[test]
fn lot31b_rover_nickname_setting_validates_and_drives_live_overview_scan() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();

    // Blank nickname normalizes to None; overly long (>48 chars) is rejected.
    let saved_blank = update_capture_settings_impl(
        &state,
        CaptureSettings {
            rover_nickname: Some("   ".to_string()),
            ..CaptureSettings::default()
        },
    )
    .expect("blank rover_nickname normalizes to None");
    assert_eq!(saved_blank.rover_nickname, None);

    let err_long = update_capture_settings_impl(
        &state,
        CaptureSettings {
            rover_nickname: Some("A".repeat(49)),
            ..CaptureSettings::default()
        },
    )
    .expect_err("rover_nickname > 48 chars must fail");
    assert_eq!(err_long.code, "INVALID_INPUT");

    // Configure short custom Rover nickname "Nathan" -> live Overview scan recognizes Rover (Aero).
    let saved = update_capture_settings_impl(
        &state,
        CaptureSettings {
            rover_nickname: Some("  Nathan ".to_string()),
            ..CaptureSettings::default()
        },
    )
    .expect("save rover_nickname");
    assert_eq!(saved.rover_nickname.as_deref(), Some("Nathan"));

    let frame = SyntheticHudBuilder::new(1920, 1080, profile.clone())
        .timestamp_ms(1_000)
        .background([24, 28, 36, 255])
        .build()
        .expect("overview frame");
    let ocr = StubOcrEngine::fixed(
        "Aero\nNathan\nLv. 90/90\nHP 16500\nATK 2100\nDEF 1100\nCrit. Rate 65.0%",
    );
    let mut source = MemoryFrameSource::new([frame]);
    let scan = scan_screen_roster_with_sources(&state, &mut source, &ocr, &profile, None)
        .expect("live scan with configured rover_nickname");
    assert_eq!(scan.scanned.resonator_id.as_deref(), Some("rover_aero"));
    let build = scan.saved_build.expect("saved rover_aero build");
    assert_eq!(build.resonator_id, "rover_aero");
    assert_eq!(build.weapon_id, None);
    assert_eq!(build.weapon_level, 1);
    assert_eq!(build.weapon_rank, 0);
}

#[test]
fn lot32a_offline_box_import_dry_run_save_dedup_and_plateau_skipping() {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let tmp_dir = std::env::temp_dir().join(format!(
        "wuwa-helper-lot32a-box-import-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create temp frames dir");

    let write_png = |name: &str, frame: &Frame| {
        let mut png_bytes = Vec::new();
        PngEncoder::new(&mut png_bytes)
            .write_image(
                frame.rgba(),
                frame.width(),
                frame.height(),
                ExtendedColorType::Rgba8,
            )
            .expect("encode png");
        std::fs::write(tmp_dir.join(name), &png_bytes).expect("write png");
    };

    // Frame 0 (ts=0): near-black frame -> skipped
    let black = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([0, 0, 0, 255])
        .build()
        .expect("black frame");
    write_png("00_black.png", &black);

    // Frame 1 (ts=500): Jinhsi Overview
    let overview = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(profile.resonator_panel, [60, 72, 96, 255])
        .build()
        .expect("overview frame");
    write_png("01_overview_jinhsi.png", &overview);

    // Frame 2 (ts=1000): Identical duplicate of Frame 1 -> skipped by plateau filter
    write_png("02_overview_jinhsi_dup.png", &overview);

    // Frame 3 (ts=1500): Jinhsi Weapon tab (Ages of Harvest Lv.90 R1)
    let weapon_tab = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(profile.resonator_panel, [110, 82, 56, 255])
        .build()
        .expect("weapon tab frame");
    write_png("03_weapon_jinhsi.png", &weapon_tab);

    // Frame 4 (ts=2000): Forte screen (same right sidebar as Overview -> attaches to Jinhsi)
    let forte = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.024,
                y: 0.535,
                w: 0.030,
                h: 0.060,
            },
            [235, 205, 115, 255],
        )
        .fill_rect(
            NormalizedRect {
                x: 0.20,
                y: 0.50,
                w: 0.60,
                h: 0.40,
            },
            [70, 58, 92, 255],
        )
        .build()
        .expect("forte frame");
    write_png("04_forte_jinhsi.png", &forte);

    // Frame 5 (ts=2500): Resonance Chain screen (5th left-sidebar star tab highlighted gold)
    let chain = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.030,
                y: 0.655,
                w: 0.018,
                h: 0.035,
            },
            [235, 205, 115, 255],
        )
        .fill_rect(
            NormalizedRect {
                x: 0.20,
                y: 0.50,
                w: 0.60,
                h: 0.40,
            },
            [52, 84, 108, 255],
        )
        .build()
        .expect("chain frame");
    write_png("05_chain_jinhsi.png", &chain);

    // Frame 6 (ts=3000): Echo details panel (Havoc Dreadmane +25, 5 substats)
    let echo_frame = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(profile.echo_details_panel, [48, 96, 80, 255])
        .build()
        .expect("echo frame");
    write_png("06_echo_dreadmane.png", &echo_frame);

    // Frame 7 (ts=3500): Unequipped Backpack Weapon (Stringmaster Lv.80 R1)
    let bag_weapon = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(profile.echo_details_panel, [128, 66, 58, 255])
        .build()
        .expect("backpack weapon frame");
    write_png("07_backpack_weapon.png", &bag_weapon);

    // Stub OCR keyed by frame timestamp_ms (`idx * 500` at 2.0 FPS) and ROI side (left
    // `resonator_panel` vs right `echo_details_panel`, matching real in-game screen layouts).
    let (lw, lh, lrgba) = wuwa_capture::roi::crop_roi_rgba(&overview, profile.resonator_panel)
        .expect("crop left roi");
    let lpre_w = wuwa_capture::roi::preprocess_dark_panel_for_ocr(lw, lh, &lrgba, 16, 0)
        .expect("pre left roi")
        .width();
    let (rw, rh, rrgba) = wuwa_capture::roi::crop_roi_rgba(&echo_frame, profile.echo_details_panel)
        .expect("crop right roi");
    let rpre_w = wuwa_capture::roi::preprocess_dark_panel_for_ocr(rw, rh, &rrgba, 16, 0)
        .expect("pre right roi")
        .width();

    let make_stub_ocr = move || {
        StubOcrEngine::with_fn(move |f| {
            let is_left_panel = f.width() == lw || f.width() == lpre_w;
            let is_right_panel = f.width() == rw || f.width() == rpre_w;
            match f.timestamp_ms {
                500 if is_left_panel => {
                    Ok("Jinhsi\nLv. 90/90\nHP 14800\nATK 2340\nDEF 1180".to_string())
                }
                1500 if is_left_panel => {
                    Ok("Ages of Harvest\nLv. 90/90\nSyntonize Rank 1\nATK 587".to_string())
                }
                2000 => Ok("Lv.10/10\nLv.10/10\nLv.10/10\nLv.10/10\nLv.6/10".to_string()),
                3000 if is_right_panel => Ok("\
Havoc Dreadmane
Cost 3
+25
Sonata Effect: Sun-sinking Eclipse
Havoc DMG Bonus 30.0%
ATK 100
Crit. Rate 8.1%
Crit. DMG 16.2%
ATK 8.6%
Energy Regen 10.0%
Resonance Skill DMG Bonus 9.4%"
                    .to_string()),
                3500 if is_right_panel => {
                    Ok("Stringmaster\nLv. 80/80\nSyntonize Rank 1\nATK 450".to_string())
                }
                _ => Ok(String::new()),
            }
        })
    };

    // 1. Dry-run preview (`save_to_db: false`) must report counts accurately WITHOUT writing SQLite.
    let dry_req = OfflineBoxImportRequest {
        source_path: tmp_dir.display().to_string(),
        fps: 2.0,
        save_to_db: false,
    };
    let dry_report =
        import_account_from_video_or_folder_with_ocr(&state, &dry_req, &make_stub_ocr())
            .expect("dry-run import succeeds");
    assert_eq!(dry_report.source_kind, "frames_dir");
    assert_eq!(dry_report.total_frames_scanned, 8);
    assert_eq!(dry_report.skipped_frames, 2);
    assert_eq!(dry_report.stable_frames_analyzed, 6);
    assert_eq!(dry_report.echoes_saved, 1);
    assert_eq!(dry_report.echoes_duplicates, 0);
    assert_eq!(dry_report.resonators_updated, 1);
    assert_eq!(dry_report.forte_screens_parsed, 1);
    assert_eq!(dry_report.chains_parsed, 1);
    assert_eq!(dry_report.weapons_saved, 2);
    assert_eq!(dry_report.weapons_duplicates, 0);
    assert_eq!(dry_report.imported_resonator_names, vec!["Jinhsi"]);
    assert_eq!(
        dry_report.imported_weapon_names,
        vec!["Ages of Harvest", "Stringmaster"]
    );

    assert!(
        list_echoes_impl(&state).expect("list echoes").is_empty(),
        "dry-run must NOT write Echoes to SQLite"
    );
    assert!(
        list_resonator_builds_impl(&state)
            .expect("list builds")
            .is_empty(),
        "dry-run must NOT write Resonator builds to SQLite"
    );
    assert!(
        list_owned_weapons_impl(&state)
            .expect("list weapons")
            .is_empty(),
        "dry-run must NOT write OwnedWeapons to SQLite"
    );

    // 2. Real persistence (`save_to_db: true`) must commit all entities cleanly to SQLite.
    let save_req = OfflineBoxImportRequest {
        source_path: tmp_dir.display().to_string(),
        fps: 2.0,
        save_to_db: true,
    };
    let save_report =
        import_account_from_video_or_folder_with_ocr(&state, &save_req, &make_stub_ocr())
            .expect("real import succeeds");
    assert_eq!(save_report.echoes_saved, 1);
    assert_eq!(save_report.echoes_duplicates, 0);
    assert_eq!(save_report.resonators_updated, 1);
    assert_eq!(save_report.forte_screens_parsed, 1);
    assert_eq!(save_report.chains_parsed, 1);
    assert_eq!(save_report.weapons_saved, 2);
    assert_eq!(save_report.weapons_duplicates, 0);
    assert_eq!(save_report.imported_resonator_names, vec!["Jinhsi"]);
    assert_eq!(
        save_report.imported_weapon_names,
        vec!["Ages of Harvest", "Stringmaster"]
    );

    let saved_echoes = list_echoes_impl(&state).expect("list echoes after save");
    assert_eq!(saved_echoes.len(), 1);
    assert_eq!(saved_echoes[0].name, "Havoc Dreadmane");
    assert_eq!(saved_echoes[0].substats.len(), 5);

    let saved_builds = list_resonator_builds_impl(&state).expect("list builds after save");
    assert_eq!(saved_builds.len(), 1);
    assert_eq!(saved_builds[0].resonator_id, "jinhsi");
    assert_eq!(saved_builds[0].level, 90);
    assert_eq!(
        saved_builds[0].weapon_id.as_deref(),
        Some("ages_of_harvest")
    );
    assert_eq!(saved_builds[0].weapon_level, 90);
    assert_eq!(saved_builds[0].weapon_rank, 1);

    let saved_weapons = list_owned_weapons_impl(&state).expect("list weapons after save");
    assert_eq!(saved_weapons.len(), 2);
    assert!(saved_weapons.iter().any(|w| {
        w.weapon_id == "ages_of_harvest" && w.equipped_by_resonator.as_deref() == Some("jinhsi")
    }));
    assert!(saved_weapons.iter().any(|w| {
        w.weapon_id == "stringmaster" && w.level == 80 && w.equipped_by_resonator.is_none()
    }));

    // 3. Re-importing the exact same folder must count Echo & Weapons as duplicates (zero new writes).
    let second_report =
        import_account_from_video_or_folder_with_ocr(&state, &save_req, &make_stub_ocr())
            .expect("second import succeeds");
    assert_eq!(second_report.echoes_saved, 0);
    assert_eq!(second_report.echoes_duplicates, 1);
    assert_eq!(second_report.weapons_saved, 0);
    assert_eq!(second_report.weapons_duplicates, 2);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn lot32a_offline_box_import_missing_path_empty_dir_and_request_defaults() {
    let state = test_state();

    // Verify serde defaults match the shared IPC contract (`fps = 2.0`, `save_to_db = true`).
    let parsed: OfflineBoxImportRequest =
        serde_json::from_str(r#"{"source_path": "/tmp/box"}"#).expect("deserialize defaults");
    assert!((parsed.fps - 2.0).abs() < 1e-9);
    assert!(parsed.save_to_db);

    // Missing path returns INVALID_INPUT with clear French message.
    let missing_err = import_account_from_video_or_folder_impl(
        &state,
        &OfflineBoxImportRequest {
            source_path: "/nonexistent/path/to/wuwa_box_recording_xyz.mp4".to_string(),
            fps: 2.0,
            save_to_db: true,
        },
    )
    .expect_err("missing path must fail");
    assert_eq!(missing_err.code, "INVALID_INPUT");
    assert!(
        missing_err.message.contains("Chemin introuvable"),
        "expected French missing path error, got: {}",
        missing_err.message
    );

    // Empty directory returns INVALID_INPUT.
    let empty_dir = std::env::temp_dir().join(format!(
        "wuwa-helper-lot32a-empty-dir-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&empty_dir);
    std::fs::create_dir_all(&empty_dir).expect("create empty dir");
    let empty_err = import_account_from_video_or_folder_impl(
        &state,
        &OfflineBoxImportRequest {
            source_path: empty_dir.display().to_string(),
            fps: 2.0,
            save_to_db: true,
        },
    )
    .expect_err("empty dir must fail");
    assert_eq!(empty_err.code, "INVALID_INPUT");

    // Unsupported file extension returns INVALID_INPUT.
    let txt_path = empty_dir.join("notes.txt");
    std::fs::write(&txt_path, "not a video").expect("write txt");
    let bad_ext_err = import_account_from_video_or_folder_impl(
        &state,
        &OfflineBoxImportRequest {
            source_path: txt_path.display().to_string(),
            fps: 2.0,
            save_to_db: true,
        },
    )
    .expect_err("unsupported extension must fail");
    assert_eq!(bad_ext_err.code, "INVALID_INPUT");

    let _ = std::fs::remove_dir_all(&empty_dir);
}

#[test]
fn lot32a_offline_box_import_sidebar_switch_guard_prevents_forte_corruption() {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    use wuwa_capture::roi::RIGHT_SIDEBAR_PORTRAIT_ROI;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let tmp_dir = std::env::temp_dir().join(format!(
        "wuwa-helper-lot32a-sidebar-guard-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create sidebar guard dir");

    let write_png = |name: &str, frame: &Frame| {
        let mut png_bytes = Vec::new();
        PngEncoder::new(&mut png_bytes)
            .write_image(
                frame.rgba(),
                frame.width(),
                frame.height(),
                ExtendedColorType::Rgba8,
            )
            .expect("encode png");
        std::fs::write(tmp_dir.join(name), &png_bytes).expect("write png");
    };

    // Frame 0 (ts=0): Jinhsi Overview with bright right portrait sidebar.
    let overview = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(profile.resonator_panel, [60, 72, 96, 255])
        .fill_rect(RIGHT_SIDEBAR_PORTRAIT_ROI, [210, 210, 210, 255])
        .build()
        .expect("overview frame");
    write_png("00_overview.png", &overview);

    // Frame 1 (ts=500): Forte screen after switching character on the right sidebar (dark sidebar).
    let forte_switched = SyntheticHudBuilder::new(640, 360, profile.clone())
        .background([24, 28, 36, 255])
        .fill_rect(
            NormalizedRect {
                x: 0.024,
                y: 0.535,
                w: 0.030,
                h: 0.060,
            },
            [235, 205, 115, 255],
        )
        .fill_rect(RIGHT_SIDEBAR_PORTRAIT_ROI, [20, 20, 20, 255])
        .build()
        .expect("forte switched frame");
    write_png("01_forte_switched.png", &forte_switched);

    let stub_ocr = StubOcrEngine::with_fn(|f| match f.timestamp_ms {
        0 => Ok("Jinhsi\nLv. 90/90\nHP 14800\nATK 2340\nDEF 1180".to_string()),
        500 => Ok("Lv.10/10\nLv.10/10\nLv.10/10\nLv.10/10\nLv.10/10".to_string()),
        _ => Ok(String::new()),
    });

    let report = import_account_from_video_or_folder_with_ocr(
        &state,
        &OfflineBoxImportRequest {
            source_path: tmp_dir.display().to_string(),
            fps: 2.0,
            save_to_db: true,
        },
        &stub_ocr,
    )
    .expect("import with sidebar switch succeeds");

    let _ = std::fs::remove_dir_all(&tmp_dir);

    assert_eq!(report.forte_screens_parsed, 1);
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("Changement de perso détecté hors Aperçu")),
        "expected sidebar switch warning, got: {:?}",
        report.warnings
    );

    let builds = list_resonator_builds_impl(&state).expect("list builds");
    assert_eq!(builds.len(), 1);
    assert_eq!(
        builds[0].forte_levels,
        [1, 1, 1, 1, 1],
        "Jinhsi's Forte levels must NOT be corrupted after a character switch"
    );
}

#[test]
fn lot33b_persist_scanned_echoes_dedup_merges_backpack_unknown_and_character_menu_zero_duplicates()
{
    let state = test_state();

    // 1. Backpack scan: Sonata "Unknown", owner None, 4 substats captured.
    let backpack_echo = Echo {
        id: "discord-echo-bp".to_string(),
        name: "Havoc Dreadmane".to_string(),
        cost: EchoCost::Cost3,
        sonata_set: "Unknown".to_string(),
        main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
        main_stat_value: 0.30,
        substats: vec![
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.086,
            },
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.198,
            },
            SubstatRoll {
                kind: SubstatKind::HeavyDmgPct,
                value: 0.101,
            },
            SubstatRoll {
                kind: SubstatKind::LiberationDmgPct,
                value: 0.086,
            },
        ],
        locked_by_resonator: None,
        quantity: 1,
    };

    let (saved_bp, dup_bp) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&backpack_echo))
            .expect("save backpack echo");
    assert_eq!(saved_bp.len(), 1);
    assert_eq!(dup_bp, 0);
    let persisted_id = saved_bp[0].id.clone();

    // 2. Character Menu scan of the SAME Echo: known Sonata "Sun-sinking Eclipse",
    //    owner Some("phrolova"), all 5 substats (strict superset of the 4 Backpack substats).
    let char_menu_echo = Echo {
        id: "discord-echo-cm".to_string(),
        name: "Havoc Dreadmane".to_string(),
        cost: EchoCost::Cost3,
        sonata_set: "Sun-sinking Eclipse".to_string(),
        main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
        main_stat_value: 0.30,
        substats: vec![
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.086,
            },
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.198,
            },
            SubstatRoll {
                kind: SubstatKind::HeavyDmgPct,
                value: 0.101,
            },
            SubstatRoll {
                kind: SubstatKind::LiberationDmgPct,
                value: 0.086,
            },
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.075,
            },
        ],
        locked_by_resonator: Some("phrolova".to_string()),
        quantity: 1,
    };

    let (saved_cm, dup_cm) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&char_menu_echo))
            .expect("merge character menu echo");
    assert_eq!(saved_cm.len(), 1);
    assert_eq!(dup_cm, 0);
    assert_eq!(saved_cm[0].id, persisted_id);

    let all_echoes = list_echoes_impl(&state).expect("list echoes after cross-screen merge");
    assert_eq!(
        all_echoes.len(),
        1,
        "Backpack + Character Menu scans of the same Echo MUST merge into 1 Echo (0 duplicates)"
    );
    assert_eq!(all_echoes[0].sonata_set, "Sun-sinking Eclipse");
    assert_eq!(
        all_echoes[0].locked_by_resonator.as_deref(),
        Some("phrolova")
    );
    assert_eq!(all_echoes[0].substats.len(), 5);

    // 3. Re-scanning the partial Backpack card again must be deduplicated without losing
    //    the known Sonata, 5th substat, or owner.
    let (saved_bp2, dup_bp2) =
        persist_scanned_echoes_dedup(&state, std::slice::from_ref(&backpack_echo))
            .expect("rescan backpack echo");
    assert!(saved_bp2.is_empty());
    assert_eq!(dup_bp2, 1);

    let after_rescan = list_echoes_impl(&state).expect("list echoes after rescan");
    assert_eq!(after_rescan.len(), 1);
    assert_eq!(after_rescan[0].sonata_set, "Sun-sinking Eclipse");
    assert_eq!(
        after_rescan[0].locked_by_resonator.as_deref(),
        Some("phrolova")
    );
    assert_eq!(after_rescan[0].substats.len(), 5);
}

#[test]
fn lot33b_real_video_v4_sidebar_fingerprint_and_v1_v3_gold_equipped_strip_if_present() {
    let v4_dir = std::path::Path::new("/tmp/vid_v2/frames/v4");
    if v4_dir.join("f_0005.jpg").exists()
        && v4_dir.join("f_0008.jpg").exists()
        && v4_dir.join("f_0010.jpg").exists()
        && v4_dir.join("f_0020.jpg").exists()
    {
        let load_frame = |path: &std::path::Path| -> Frame {
            let img = image::open(path).expect("open real frame").to_rgba8();
            let (w, h) = img.dimensions();
            Frame::try_new(0, w, h, img.into_raw()).expect("frame")
        };

        let f5 = load_frame(&v4_dir.join("f_0005.jpg")); // Phrolova Weapon
        let f8 = load_frame(&v4_dir.join("f_0008.jpg")); // Phrolova Forte
        let f10 = load_frame(&v4_dir.join("f_0010.jpg")); // Phrolova Resonance Chain
        let f20 = load_frame(&v4_dir.join("f_0020.jpg")); // Qiuyuan Overview

        let fp5 = wuwa_capture::roi::compute_right_sidebar_fingerprint(&f5).expect("fp5");
        let fp8 = wuwa_capture::roi::compute_right_sidebar_fingerprint(&f8).expect("fp8");
        let fp10 = wuwa_capture::roi::compute_right_sidebar_fingerprint(&f10).expect("fp10");
        let fp20 = wuwa_capture::roi::compute_right_sidebar_fingerprint(&f20).expect("fp20");

        assert!(
            !wuwa_capture::roi::sidebar_fingerprint_changed(&fp5, &fp8),
            "Phrolova Weapon (f_0005) -> Forte (f_0008) must NOT trigger switch; rings5={:?}, rings8={:?}",
            &fp5[54..60],
            &fp8[54..60]
        );
        assert!(
            !wuwa_capture::roi::sidebar_fingerprint_changed(&fp5, &fp10),
            "Phrolova Weapon (f_0005) -> Chain (f_0010) must NOT trigger switch; rings5={:?}, rings10={:?}",
            &fp5[54..60],
            &fp10[54..60]
        );
        assert!(
            !wuwa_capture::roi::sidebar_fingerprint_changed(&fp8, &fp10),
            "Phrolova Forte (f_0008) -> Chain (f_0010) must NOT trigger switch"
        );
        assert!(
            wuwa_capture::roi::sidebar_fingerprint_changed(&fp5, &fp20),
            "Phrolova (f_0005) -> Qiuyuan (f_0020) MUST trigger switch; rings5={:?}, rings20={:?}",
            &fp5[54..60],
            &fp20[54..60]
        );
    }

    let v1_f10 = std::path::Path::new("/tmp/vid_v2/frames/v1/f_0010.jpg");
    let v3_f10 = std::path::Path::new("/tmp/vid_v2/frames/v3/f_0010.jpg");
    if v1_f10.exists()
        && v3_f10.exists()
        && std::process::Command::new("tesseract")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        use image::codecs::png::PngEncoder;
        use image::{ExtendedColorType, ImageEncoder};
        use std::sync::atomic::{AtomicU64, Ordering};
        use wuwa_capture::ports::{CaptureError, OcrEngine};
        use wuwa_capture::replay::MemoryFrameSource;

        static COUNTER: AtomicU64 = AtomicU64::new(1);
        struct RealTesseract;
        impl OcrEngine for RealTesseract {
            fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
                let mut png_bytes = Vec::new();
                PngEncoder::new(&mut png_bytes)
                    .write_image(
                        frame.rgba(),
                        frame.width(),
                        frame.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
                let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
                let tmp = std::env::temp_dir()
                    .join(format!("wuwa-lot33b-ocr-{}-{seq}.png", std::process::id()));
                std::fs::write(&tmp, &png_bytes)
                    .map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
                let out = std::process::Command::new("tesseract")
                    .arg(&tmp)
                    .arg("stdout")
                    .arg("--psm")
                    .arg("6")
                    .output();
                let _ = std::fs::remove_file(&tmp);
                let out = out.map_err(|e| CaptureError::OcrFailed(e.to_string()))?;
                Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
            }
        }

        let load_frame = |path: &std::path::Path| -> Frame {
            let img = image::open(path).expect("open real frame").to_rgba8();
            let (w, h) = img.dimensions();
            Frame::try_new(0, w, h, img.into_raw()).expect("frame")
        };

        let state = test_state();
        let profile = HudCalibrationProfile::default_16_9();
        let ocr = RealTesseract;

        // 1. Real v3/f_0010.jpg: 4★ purple "Variation" + gold "Equipped by Shorekeeper"
        let weapon_frame = load_frame(v3_f10);
        let mut w_src = MemoryFrameSource::new(vec![weapon_frame]);
        let w_res = scan_screen_weapon_with_sources(&state, &mut w_src, &ocr, &profile, false)
            .expect("scan real v3 Variation frame");
        assert_eq!(
            w_res.weapon_name.as_deref(),
            Some("Variation"),
            "4★ purple Variation must be read (not Rectifier#25); raw={:?}",
            w_res.raw_ocr_text
        );
        assert_eq!(w_res.level, Some(90));
        assert_eq!(w_res.rank, Some(1));
        assert_eq!(
            w_res.equipped_by_resonator.as_deref(),
            Some("shorekeeper"),
            "gold Equipped by Shorekeeper strip must be recovered; raw={:?}",
            w_res.raw_ocr_text
        );

        // 2. Real v1/f_0010.jpg: Backpack Echo + gold "Equipped by Yangyang: Xuanling"
        let echo_frame = load_frame(v1_f10);
        let mut e_src = MemoryFrameSource::new(vec![echo_frame]);
        let e_card = scan_screen_echo_with_sources_and_dataset(
            &mut e_src,
            &ocr,
            &profile,
            Some(state.dataset()),
        )
        .expect("scan real v1 Echo frame");
        assert_eq!(e_card.echoes.len(), 1);
        assert_eq!(
            e_card.echoes[0].locked_by_resonator.as_deref(),
            Some("yangyang_xuanling"),
            "gold Equipped by Yangyang: Xuanling strip must be recovered; raw={:?}",
            e_card.raw_ocr_text
        );
    }
}

#[test]
fn track34b_cross_tab_portrait_auto_learning_switches_to_learned_and_guards_unseen() {
    use wuwa_capture::replay::MemoryFrameSource;

    let state = test_state();
    let profile = HudCalibrationProfile::default_16_9();
    let (w, h) = (1920u32, 1080u32);
    let (_, _, res_w, res_h) = profile
        .resonator_panel
        .to_pixel_bounds(w, h)
        .expect("resonator bounds");

    let make_sidebar_frame = |ts_ms: u64, selected_slot: usize| -> Frame {
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[22, 26, 36, 255]);
        }
        let xc = 0.946 * f64::from(w);
        let ys = [0.2005, 0.3243, 0.4481, 0.5719, 0.6957, 0.8195];
        let disc_rx = 0.018 * f64::from(w);
        let disc_ry = 0.032 * f64::from(h);
        let ring_in_rx = 0.024 * f64::from(w);
        let ring_in_ry = 0.043 * f64::from(h);
        let ring_out_rx = 0.033 * f64::from(w);
        let ring_out_ry = 0.058 * f64::from(h);

        let palettes: [([u8; 3], [u8; 3]); 6] = [
            ([185, 220, 210], [215, 55, 70]),   // slot 0: Phrolova
            ([45, 52, 48], [225, 215, 195]),    // slot 1: Qiuyuan
            ([95, 185, 240], [235, 238, 245]),  // slot 2: Unseen Shorekeeper
            ([245, 145, 185], [75, 45, 95]),    // slot 3
            ([50, 50, 58], [180, 165, 130]),    // slot 4
            ([235, 215, 145], [105, 140, 210]), // slot 5
        ];

        for (slot_idx, &yc_n) in ys.iter().enumerate() {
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
                        rgba[idx] = base[0];
                        rgba[idx + 1] = base[1];
                        rgba[idx + 2] = base[2];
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
        Frame::try_new(ts_ms, w, h, rgba).expect("sidebar frame")
    };

    let make_left_ocr = move |text: &'static str| {
        StubOcrEngine::with_fn(move |crop| {
            let is_left = (crop.width() == res_w && crop.height() == res_h)
                || (crop.width() == res_w + 32 && crop.height() == res_h + 32);
            if is_left {
                Ok(text.to_string())
            } else {
                Ok(String::new())
            }
        })
    };

    // 1. Learn Phrolova on Overview (slot 0) and Qiuyuan on Overview (slot 1).
    let mut src1 = MemoryFrameSource::new([make_sidebar_frame(1_000, 0)]);
    let _ = smart_scan_frame_with_sources(
        &state,
        &mut src1,
        &make_left_ocr("Phrolova\nLv. 90/90"),
        &profile,
    )
    .expect("scan phrolova overview");

    let mut src2 = MemoryFrameSource::new([make_sidebar_frame(2_000, 1)]);
    let _ = smart_scan_frame_with_sources(
        &state,
        &mut src2,
        &make_left_ocr("Qiuyuan\nLv. 81/90"),
        &profile,
    )
    .expect("scan qiuyuan overview");
    assert_eq!(
        state.last_scanned_resonator_id().expect("last res"),
        Some("qiuyuan".to_string())
    );

    // 2. User switches on Weapon tab directly back to slot 0 (Phrolova, ALREADY LEARNED!):
    // Must auto-switch to Phrolova and equip Lethean Elegy on Phrolova without overwriting Qiuyuan!
    let mut src3 = MemoryFrameSource::new([make_sidebar_frame(3_000, 0)]);
    let out3 = smart_scan_frame_with_sources(
        &state,
        &mut src3,
        &make_left_ocr("Lethean Elegy\nLv. 90/90\nRank 1"),
        &profile,
    )
    .expect("scan phrolova weapon via portrait auto-learning");
    match out3 {
        SmartScanOutcome::Roster { result, .. } => {
            let saved = result
                .saved_build
                .expect("portrait auto-learning must associate weapon to Phrolova");
            assert_eq!(saved.resonator_id, "phrolova");
            assert_eq!(saved.weapon_id.as_deref(), Some("lethean_elegy"));
            assert_eq!(saved.weapon_level, 90);
            assert_eq!(saved.weapon_rank, 1);
        }
        other => panic!("expected Roster outcome, got {other:?}"),
    }
    assert_eq!(
        state
            .last_scanned_resonator_id()
            .expect("switched last res"),
        Some("phrolova".to_string())
    );

    // 3. User switches on Weapon tab to UNSEEN slot 2: safety guard MUST fire and refuse!
    let mut src4 = MemoryFrameSource::new([make_sidebar_frame(4_000, 2)]);
    let out4 = smart_scan_frame_with_sources(
        &state,
        &mut src4,
        &make_left_ocr("Variation\nLv. 90/90\nRank 1"),
        &profile,
    )
    .expect("scan unseen character weapon");
    match out4 {
        SmartScanOutcome::Roster { result, toast } => {
            assert!(!result.updated);
            assert!(result.saved_build.is_none());
            assert!(
                toast
                    .detail
                    .contains("Changement de perso détecté hors Aperçu"),
                "unseen portrait switch must trigger safety warning, got: {}",
                toast.detail
            );
        }
        other => panic!("expected switch warning Roster outcome, got {other:?}"),
    }
    assert_eq!(state.last_scanned_resonator_id().expect("cleared"), None);
}

#[test]
fn track34b_real_weapon_fixtures_classify_all_five_rarities() {
    use wuwa_capture::roi::classify_weapon_header_rarity;

    let fixtures_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../docs/test_fixtures");
    let cases = [
        ("weapon_backpack_lethean_elegy.jpg", true, Some(5)),
        ("weapon_backpack_variation_purple.jpg", true, Some(4)),
        ("weapon_equip_lethean_elegy.jpg", false, Some(5)),
        ("weapon_jinzhou_keeper.png", false, Some(4)),
        ("weapon_guardian_rectifier.png", false, Some(3)),
        ("weapon_tyro_sword_r5.png", false, Some(2)),
        ("weapon_equip_training_pistols.jpg", false, Some(1)),
    ];

    for (filename, is_backpack, expected) in cases {
        let path = fixtures_dir.join(filename);
        if !path.exists() {
            continue;
        }
        let img = image::open(&path).expect("open weapon fixture").to_rgba8();
        let (w, h) = img.dimensions();
        let frame = Frame::try_new(0, w, h, img.into_raw()).expect("weapon fixture frame");
        let got = classify_weapon_header_rarity(&frame, is_backpack);
        assert_eq!(
            got, expected,
            "rarity mismatch on fixture `{filename}` (is_backpack={is_backpack})"
        );
    }
}

#[test]
fn track34b_real_video_v4_portrait_matching_and_v3_rarity_if_present() {
    use wuwa_capture::roi::{
        classify_weapon_header_rarity, extract_selected_sidebar_portrait_signature,
        match_sidebar_portrait_signature, sidebar_portrait_distance,
    };

    let load_frame = |path: &std::path::Path| -> Frame {
        let img = image::open(path).expect("open real frame").to_rgba8();
        let (w, h) = img.dimensions();
        Frame::try_new(0, w, h, img.into_raw()).expect("frame")
    };

    let v4_dir = std::path::Path::new("/tmp/vid_v2/frames/v4");
    if v4_dir.join("f_0001.jpg").exists()
        && v4_dir.join("f_0005.jpg").exists()
        && v4_dir.join("f_0007.jpg").exists()
        && v4_dir.join("f_0008.jpg").exists()
        && v4_dir.join("f_0010.jpg").exists()
        && v4_dir.join("f_0015.jpg").exists()
        && v4_dir.join("f_0016.jpg").exists()
        && v4_dir.join("f_0020.jpg").exists()
        && v4_dir.join("f_0026.jpg").exists()
        && v4_dir.join("f_0027.jpg").exists()
        && v4_dir.join("f_0028.jpg").exists()
        && v4_dir.join("f_0032.jpg").exists()
    {
        let sig_phrolova_ov =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0001.jpg")))
                .expect("phrolova overview sig");
        let sig_phrolova_wpn =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0005.jpg")))
                .expect("phrolova weapon sig");
        let sig_phrolova_forte7 =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0007.jpg")))
                .expect("phrolova forte f_0007 sig");
        let sig_phrolova_forte =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0008.jpg")))
                .expect("phrolova forte sig");
        let sig_phrolova_chain =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0010.jpg")))
                .expect("phrolova chain sig");
        let sig_qiuyuan_ov =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0020.jpg")))
                .expect("qiuyuan overview sig");
        let sig_qiuyuan_wpn =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0016.jpg")))
                .expect("qiuyuan weapon sig");
        let sig_shorekeeper_ov =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0026.jpg")))
                .expect("shorekeeper overview sig");
        let sig_shorekeeper_wpn =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0027.jpg")))
                .expect("shorekeeper weapon sig");
        let sig_shorekeeper_forte =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0028.jpg")))
                .expect("shorekeeper forte sig");
        let sig_aemeath_unseen =
            extract_selected_sidebar_portrait_signature(&load_frame(&v4_dir.join("f_0032.jpg")))
                .expect("aemeath overview sig");

        let d_ph_w = sidebar_portrait_distance(&sig_phrolova_ov, &sig_phrolova_wpn);
        let d_ph_f7 = sidebar_portrait_distance(&sig_phrolova_ov, &sig_phrolova_forte7);
        let d_ph_f = sidebar_portrait_distance(&sig_phrolova_ov, &sig_phrolova_forte);
        let d_ph_c = sidebar_portrait_distance(&sig_phrolova_ov, &sig_phrolova_chain);
        let d_qy_w = sidebar_portrait_distance(&sig_qiuyuan_ov, &sig_qiuyuan_wpn);
        let d_sk_w = sidebar_portrait_distance(&sig_shorekeeper_ov, &sig_shorekeeper_wpn);
        let d_sk_f = sidebar_portrait_distance(&sig_shorekeeper_ov, &sig_shorekeeper_forte);
        let d_ph_qy = sidebar_portrait_distance(&sig_phrolova_ov, &sig_qiuyuan_ov);
        let d_ph_sk = sidebar_portrait_distance(&sig_phrolova_ov, &sig_shorekeeper_ov);
        let d_qy_sk = sidebar_portrait_distance(&sig_qiuyuan_ov, &sig_shorekeeper_ov);
        let d_ph_ae = sidebar_portrait_distance(&sig_phrolova_ov, &sig_aemeath_unseen);

        eprintln!(
            "[Track34B v4 portrait distances] same: ph(w={d_ph_w:.4}, f7={d_ph_f7:.4}, f8={d_ph_f:.4}, c={d_ph_c:.4}), qy(w={d_qy_w:.4}), sk(w={d_sk_w:.4}, f={d_sk_f:.4}) | diff: ph-qy={d_ph_qy:.4}, ph-sk={d_ph_sk:.4}, qy-sk={d_qy_sk:.4}, ph-ae={d_ph_ae:.4}"
        );

        let cache = vec![
            ("phrolova".to_string(), sig_phrolova_ov),
            ("qiuyuan".to_string(), sig_qiuyuan_ov),
            ("shorekeeper".to_string(), sig_shorekeeper_ov),
        ];

        assert_eq!(
            match_sidebar_portrait_signature(&sig_phrolova_wpn, &cache),
            Some("phrolova")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_phrolova_forte7, &cache),
            Some("phrolova")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_phrolova_forte, &cache),
            Some("phrolova")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_phrolova_chain, &cache),
            Some("phrolova")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_qiuyuan_wpn, &cache),
            Some("qiuyuan")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_shorekeeper_wpn, &cache),
            Some("shorekeeper")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_shorekeeper_forte, &cache),
            Some("shorekeeper")
        );
        assert_eq!(
            match_sidebar_portrait_signature(&sig_aemeath_unseen, &cache),
            None,
            "unseen Aemeath portrait MUST NOT false-match any learned character"
        );
    }

    let v3_dir = std::path::Path::new("/tmp/vid_v2/frames/v3");
    if v3_dir.join("f_0001.jpg").exists() && v3_dir.join("f_0034.jpg").exists() {
        let v3_cases = [
            ("f_0001.jpg", Some(5)), // Lethean Elegy 5★
            ("f_0003.jpg", Some(5)), // Static Mist 5★
            ("f_0006.jpg", Some(5)), // Azure Oath 5★
            ("f_0007.jpg", Some(5)), // Bloodpact's Pledge 5★
            ("f_0010.jpg", Some(4)), // Variation 4★
            ("f_0012.jpg", Some(4)), // Call of the Abyss 4★
            ("f_0015.jpg", Some(4)), // Jinzhou Keeper 4★
            ("f_0027.jpg", Some(3)), // Guardian Sword 3★
            ("f_0030.jpg", Some(3)), // Originite: Type V 3★
            ("f_0033.jpg", Some(1)), // Training Sword 1★
            ("f_0034.jpg", Some(1)), // Training Pistols 1★
        ];
        for (fname, expected) in v3_cases {
            let p = v3_dir.join(fname);
            if p.exists() {
                let got = classify_weapon_header_rarity(&load_frame(&p), true);
                assert_eq!(
                    got, expected,
                    "v3 Backpack weapon rarity mismatch on `{fname}`"
                );
            }
        }
    }
}

#[test]
fn local_assets_pack_discovers_files_reads_data_urls_and_enforces_security_limits() {
    let state = test_state();

    // Initially unset
    let initial = get_local_assets_status_impl(&state).expect("initial local assets status");
    assert_eq!(initial.dir, None);
    assert!(!initial.exists);
    assert_eq!(initial.counts, LocalAssetsCounts::default());
    assert!(initial.available_keys.is_empty());
    assert_eq!(
        read_local_asset_data_url_impl(&state, "resonators", "phrolova")
            .expect("unset dir returns None"),
        None
    );

    // Reject non-existent directory
    let missing_dir = std::env::temp_dir().join("wuwa_helper_nonexistent_assets_dir_36a");
    let _ = std::fs::remove_dir_all(&missing_dir);
    let err = set_local_assets_dir_impl(&state, Some(missing_dir.display().to_string()))
        .expect_err("non-existent directory must fail validation");
    assert_eq!(err.code, "INVALID_INPUT");

    // Create a unique temporary asset pack directory
    let unique_suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("unix epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "wuwa_helper_local_assets_test_{}_{}",
        std::process::id(),
        unique_suffix
    ));
    let resonators_dir = root.join("resonators");
    let weapons_dir = root.join("weapons");
    let echoes_dir = root.join("echoes");
    let sonatas_dir = root.join("sonatas");
    std::fs::create_dir_all(&resonators_dir).expect("create resonators dir");
    std::fs::create_dir_all(&weapons_dir).expect("create weapons dir");
    std::fs::create_dir_all(&echoes_dir).expect("create echoes dir");
    std::fs::create_dir_all(&sonatas_dir).expect("create sonatas dir");

    let png_bytes: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];
    let webp_bytes: Vec<u8> = b"RIFF\x10\x00\x00\x00WEBPVP8 ".to_vec();
    let oversized_bytes: Vec<u8> = vec![0x42; (MAX_LOCAL_ASSET_BYTES as usize) + 1];

    std::fs::write(resonators_dir.join("Phrolova.png"), &png_bytes).expect("write phrolova.png");
    std::fs::write(weapons_dir.join("variation.webp"), &webp_bytes).expect("write variation.webp");
    std::fs::write(echoes_dir.join("oversized_echo.png"), &oversized_bytes)
        .expect("write oversized_echo.png");
    std::fs::write(
        sonatas_dir.join("dream_of_the_lost.jpg"),
        b"\xff\xd8\xff\xe0",
    )
    .expect("write dream_of_the_lost.jpg");
    // Non-image file must be ignored by discovery
    std::fs::write(resonators_dir.join("readme.txt"), b"ignored").expect("write readme.txt");

    let status = set_local_assets_dir_impl(&state, Some(format!("  {}  ", root.display())))
        .expect("set valid local assets dir");
    assert_eq!(status.dir, Some(root.display().to_string()));
    assert!(status.exists);
    assert_eq!(
        status.counts,
        LocalAssetsCounts {
            resonators: 1,
            weapons: 1,
            echoes: 1,
            sonatas: 1,
        }
    );
    assert_eq!(
        status.available_keys,
        vec![
            "echoes/oversized_echo".to_string(),
            "resonators/phrolova".to_string(),
            "sonatas/dream_of_the_lost".to_string(),
            "weapons/variation".to_string(),
        ]
    );

    // Valid reads return properly formatted base64 data URLs (case-insensitive stem match)
    let phrolova_url = read_local_asset_data_url_impl(&state, "resonators", "phrolova")
        .expect("read phrolova")
        .expect("phrolova should exist");
    assert!(
        phrolova_url.starts_with("data:image/png;base64,"),
        "unexpected png data URL: {phrolova_url}"
    );
    let decoded_png = decode_base64_image_bytes(&phrolova_url).expect("decode png data url");
    assert_eq!(decoded_png, png_bytes);

    let variation_url = read_local_asset_data_url_impl(&state, "weapons", "variation")
        .expect("read variation")
        .expect("variation should exist");
    assert!(
        variation_url.starts_with("data:image/webp;base64,"),
        "unexpected webp data URL: {variation_url}"
    );

    let sonata_url = read_local_asset_data_url_impl(&state, "sonatas", "dream_of_the_lost")
        .expect("read sonata")
        .expect("sonata should exist");
    assert!(
        sonata_url.starts_with("data:image/jpeg;base64,"),
        "unexpected jpeg data URL: {sonata_url}"
    );

    // Missing asset id returns Ok(None)
    assert_eq!(
        read_local_asset_data_url_impl(&state, "resonators", "shorekeeper")
            .expect("missing asset returns None"),
        None
    );

    // Path traversal & invalid category are strictly rejected
    for bad_id in ["../secret", "foo/bar", r"foo\bar", "a.b", "", "bad id"] {
        let traversal_err = read_local_asset_data_url_impl(&state, "resonators", bad_id)
            .expect_err(&format!("asset_id '{bad_id}' must be rejected"));
        assert_eq!(traversal_err.code, "INVALID_INPUT");
    }
    let bad_cat_err = read_local_asset_data_url_impl(&state, "avatars", "phrolova")
        .expect_err("unknown category must be rejected");
    assert_eq!(bad_cat_err.code, "INVALID_INPUT");

    // Files > 512 KiB are rejected cleanly
    let size_err = read_local_asset_data_url_impl(&state, "echoes", "oversized_echo")
        .expect_err("oversized file must be rejected");
    assert_eq!(size_err.code, "INVALID_INPUT");
    assert!(
        size_err.message.contains("512 KiB"),
        "expected 512 KiB message, got: {}",
        size_err.message
    );

    // Clearing with None resets cleanly
    let cleared = set_local_assets_dir_impl(&state, None).expect("clear with None");
    assert_eq!(cleared.dir, None);
    assert!(!cleared.exists);
    assert_eq!(cleared.counts, LocalAssetsCounts::default());
    assert!(cleared.available_keys.is_empty());

    // Setting then clearing with whitespace-only string also resets cleanly
    let _ =
        set_local_assets_dir_impl(&state, Some(root.display().to_string())).expect("re-set dir");
    let cleared_blank =
        set_local_assets_dir_impl(&state, Some("   ".to_string())).expect("clear with blank");
    assert_eq!(cleared_blank.dir, None);
    assert!(!cleared_blank.exists);

    let _ = std::fs::remove_dir_all(&root);
}
