//! Golden Theorycraft Calibration Test Suite against the real `data/v1` dataset.
//!
//! Validates that all 60 Resonators simulate cleanly, meta S0R1 teams land in realistic
//! Prydwen/Maygi community DPS brackets against a Lv.100 10% RES target, team synergy
//! rankings obey real Wuthering Waves kit rules, `Quickswap` improves true quickswap
//! compositions, and character/weapon/Forte/ER progressions are strictly monotonic.

use std::path::Path;

use wuwa_data::static_data::{ResonatorDefinition, StaticDataset, WeaponType};
use wuwa_domain::echo::{Echo, EchoCost, MainStatKind, SubstatKind, SubstatRoll};
use wuwa_domain::model::{Element, EnemyProfile, ScalingStat};
use wuwa_domain::stats::ActiveBuffs;
use wuwa_domain::theorycraft::{
    simulate_canonical_team, ArchetypeTag, CanonicalTeamMemberInput, CanonicalTeamSimulation,
    CanonicalTeamSimulationInput, RotationStyle,
};

fn load_real_dataset() -> StaticDataset {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/v1");
    StaticDataset::load_from_dir(&dir).expect("load real data/v1 dataset")
}

/// Maps well-known Resonators to their canonical S0R1 signature or staple weapon ID in `weapons.json`.
fn canonical_weapon_id(res: &ResonatorDefinition) -> &'static str {
    match res.id.as_str() {
        "jinhsi" => "ages_of_harvest",
        "camellya" => "red_spring",
        "shorekeeper" => "stellar_symphony",
        "sanhua" => "emerald_of_genesis",
        "carlotta" => "the_last_dance",
        "changli" => "blazing_brilliance",
        "jiyan" => "verdant_summit",
        "xiangli_yao" => "veritys_handle",
        "yinlin" => "stringmaster",
        "zhezhi" => "rime_draped_sprouts",
        "verina" => "variation",
        "mortefi" => "static_mist",
        "phoebe" => "luminous_hymn",
        "encore" => "stringmaster",
        "phrolova" => "lethean_elegy",
        "cantarella" => "whispers_of_sirens",
        "roccia" => "tragicomedy",
        "zani" => "blazing_justice",
        "ciaccona" => "woodland_aria",
        "cartethyia" => "defiers_thorn",
        "brant" => "unflickering_valor",
        "rover_aero" => "overture",
        "baizhi" => "variation",
        "mornye" => "starfield_calibrator",
        "suisui" => "firstlights_herald",
        "qiuyuan" => "emerald_sentence",
        "aemeath" => "everbright_polestar",
        "lynae" => "spectrum_blaster",
        "yangyang_xuanling" => "azure_oath",
        "chisa" => "kumokiri",
        "augusta" => "thunderflare_dominion",
        "iuno" => "moongazers_sigil",
        "galbrena" => "lux_and_umbra",
        "lupa" => "wildfire_mark",
        "luuk_herssen" => "daybreakers_spine",
        "buling" => "variation",
        "youhu" => "marcato",
        "lucilla" => "rime_draped_sprouts",
        "sigrika" => "pulsation_bracer",
        "hiyuki" | "jingran" | "suoming" | "qingxiao" | "rover_electro" => "emerald_of_genesis",
        "hsin" | "denia" => "stringmaster",
        "rebecca" | "lucy" => "phasic_homogenizer",
        _ => match res.weapon_type.unwrap_or(WeaponType::Sword) {
            WeaponType::Broadblade => "lustrous_razor",
            WeaponType::Sword => "emerald_of_genesis",
            WeaponType::Pistols => "static_mist",
            WeaponType::Gauntlets => "abyss_surges",
            WeaponType::Rectifier => "cosmic_ripples",
        },
    }
}

/// Picks an appropriate Main-Slot Cost-4 (or signature Cost-3) Echo name for realistic passive testing.
fn main_slot_echo_name(res: &ResonatorDefinition) -> &'static str {
    match res.id.as_str() {
        "jinhsi" => "Jue",
        "camellya" => "Nightmare: Crownless",
        "shorekeeper" | "verina" | "baizhi" | "buling" | "youhu" | "suisui" => {
            "Fallacy of No Return"
        }
        "carlotta" => "Sentry Construct",
        "changli" | "encore" => "Nightmare: Inferno Rider",
        "jiyan" => "Nightmare: Feilian Beringal",
        "xiangli_yao" | "calcharo" => "Nightmare: Thundering Mephis",
        "yinlin" => "Nightmare: Tempest Mephis",
        "phrolova" => "Nightmare: Hecate",
        "cantarella" => "Lorelei",
        "cartethyia" | "rover_aero" => "Reminiscence: Fleurdelys",
        "zani" => "Nightmare: Mourning Aix",
        "brant" => "Dragon of Dirge",
        "ciaccona" => "Nightmare: Kelpie",
        "rebecca" | "lucy" => "Reminiscence - Nightmare: Adam Smasher",
        _ => "Impermanence Heron",
    }
}

/// Builds a realistic Lv.25 double-crit 5-Echo set tailored to `res` (respecting 4-4-1-1-1, 3p+2p,
/// HP/DEF scaling, ER needs, and Support sets).
fn build_realistic_echoes(dataset: &StaticDataset, res: &ResonatorDefinition) -> Vec<Echo> {
    let profile = dataset
        .require_rotation_profile(&res.id)
        .expect("rotation profile");
    let primary_set = res
        .recommended_sonata_id
        .as_deref()
        .unwrap_or("celestial_light");
    let secondary_set = res.recommended_secondary_sonata_id.as_deref();
    let tertiary_set = res.recommended_tertiary_sonata_id.as_deref();
    let use_3p_2p = secondary_set.is_some() && res.recommended_sonata_pieces == Some(3);
    let use_1p_2p_2p = secondary_set.is_some()
        && tertiary_set.is_some()
        && res.recommended_sonata_pieces == Some(1);
    let is_44111 = res.recommended_layout == "4-4-1-1-1";

    let wpn = dataset
        .require_weapon(canonical_weapon_id(res))
        .expect("weapon")
        .stats_for_rank(1)
        .expect("r1");

    // Pick complementary Crit Cost-4 main stat (CR if weapon has CD or no CR, CD if weapon has >=20% CR).
    let is_pure_support = profile.has_tag(ArchetypeTag::Support)
        && !profile.has_tag(ArchetypeTag::MainDps)
        && !profile.has_tag(ArchetypeTag::SubDps);
    let cost4_main = if is_pure_support {
        match res.scaling_stat {
            ScalingStat::Hp => (MainStatKind::HpPct, 0.33),
            ScalingStat::Def => (MainStatKind::DefPct, 0.418),
            ScalingStat::Atk => (MainStatKind::AtkPct, 0.33),
        }
    } else if wpn.crit_rate >= 0.20 {
        (MainStatKind::CritDmg, 0.44)
    } else {
        (MainStatKind::CritRate, 0.22)
    };

    // High-ER characters (>= 200% required) equip ER Cost-3 Echoes to meet their thresholds cleanly.
    let needs_er_c3 = profile.er_requirement_base_pct >= 180.0;
    let cost3_main = if needs_er_c3 {
        (MainStatKind::EnergyRegen, 0.32)
    } else {
        (MainStatKind::ElementalDmg(res.element), 0.30)
    };

    let cost1_main = match res.scaling_stat {
        ScalingStat::Atk => (MainStatKind::AtkPct, 0.18),
        ScalingStat::Hp => (MainStatKind::HpPct, 0.228),
        ScalingStat::Def => (MainStatKind::DefPct, 0.18),
    };

    // Realistic mid-tier Lv.25 double-crit substats (average 7.5% CR, 15.0% CD, + scaling% + ER/DMG%).
    let scaling_sub = match res.scaling_stat {
        ScalingStat::Atk => SubstatRoll {
            kind: SubstatKind::AtkPct,
            value: 0.086,
        },
        ScalingStat::Hp => SubstatRoll {
            kind: SubstatKind::HpPct,
            value: 0.086,
        },
        ScalingStat::Def => SubstatRoll {
            kind: SubstatKind::DefPct,
            value: 0.109,
        },
    };
    let dmg_sub = match res.primary_damage_kind {
        wuwa_domain::model::DamageKind::Basic => SubstatKind::BasicDmgPct,
        wuwa_domain::model::DamageKind::Heavy => SubstatKind::HeavyDmgPct,
        wuwa_domain::model::DamageKind::Liberation => SubstatKind::LiberationDmgPct,
        _ => SubstatKind::SkillDmgPct,
    };

    let set_for_slot = |slot: usize| -> String {
        if use_1p_2p_2p {
            if slot == 0 {
                primary_set.to_string()
            } else if slot <= 2 {
                secondary_set.unwrap_or(primary_set).to_string()
            } else {
                tertiary_set.unwrap_or(primary_set).to_string()
            }
        } else if use_3p_2p && slot >= 3 {
            secondary_set.unwrap_or(primary_set).to_string()
        } else {
            primary_set.to_string()
        }
    };

    let er_per_piece = if needs_er_c3 {
        0.108
    } else if profile.er_requirement_base_pct > 100.0 {
        0.092
    } else {
        0.0
    };

    let make_subs = |slot: usize| -> Vec<SubstatRoll> {
        let mut subs = vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.075,
            },
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.150,
            },
            scaling_sub,
        ];
        if er_per_piece > 0.0 && (needs_er_c3 || slot < 3) {
            subs.push(SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: er_per_piece,
            });
        } else {
            subs.push(SubstatRoll {
                kind: dmg_sub,
                value: 0.086,
            });
        }
        subs
    };

    let main_name = main_slot_echo_name(res);
    if is_44111 {
        let second_c4_main = if cost4_main.0 == MainStatKind::CritRate {
            (MainStatKind::CritDmg, 0.44)
        } else {
            (MainStatKind::CritRate, 0.22)
        };
        vec![
            Echo {
                id: format!("{}_e1", res.id),
                name: main_name.to_string(),
                cost: EchoCost::Cost4,
                sonata_set: set_for_slot(0),
                main_stat_kind: cost4_main.0,
                main_stat_value: cost4_main.1,
                substats: make_subs(0),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e2", res.id),
                name: format!("{}_BossB", res.id),
                cost: EchoCost::Cost4,
                sonata_set: set_for_slot(1),
                main_stat_kind: second_c4_main.0,
                main_stat_value: second_c4_main.1,
                substats: make_subs(1),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e3", res.id),
                name: format!("{}_CommonA", res.id),
                cost: EchoCost::Cost1,
                sonata_set: set_for_slot(2),
                main_stat_kind: cost1_main.0,
                main_stat_value: cost1_main.1,
                substats: make_subs(2),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e4", res.id),
                name: format!("{}_CommonB", res.id),
                cost: EchoCost::Cost1,
                sonata_set: set_for_slot(3),
                main_stat_kind: cost1_main.0,
                main_stat_value: cost1_main.1,
                substats: make_subs(3),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e5", res.id),
                name: format!("{}_CommonC", res.id),
                cost: EchoCost::Cost1,
                sonata_set: set_for_slot(4),
                main_stat_kind: cost1_main.0,
                main_stat_value: cost1_main.1,
                substats: make_subs(4),
                locked_by_resonator: None,
                quantity: 1,
            },
        ]
    } else {
        vec![
            Echo {
                id: format!("{}_e1", res.id),
                name: main_name.to_string(),
                cost: EchoCost::Cost4,
                sonata_set: set_for_slot(0),
                main_stat_kind: cost4_main.0,
                main_stat_value: cost4_main.1,
                substats: make_subs(0),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e2", res.id),
                name: format!("{}_EliteA", res.id),
                cost: EchoCost::Cost3,
                sonata_set: set_for_slot(1),
                main_stat_kind: cost3_main.0,
                main_stat_value: cost3_main.1,
                substats: make_subs(1),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e3", res.id),
                name: format!("{}_EliteB", res.id),
                cost: EchoCost::Cost3,
                sonata_set: set_for_slot(2),
                main_stat_kind: cost3_main.0,
                main_stat_value: cost3_main.1,
                substats: make_subs(2),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e4", res.id),
                name: format!("{}_CommonA", res.id),
                cost: EchoCost::Cost1,
                sonata_set: set_for_slot(3),
                main_stat_kind: cost1_main.0,
                main_stat_value: cost1_main.1,
                substats: make_subs(3),
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{}_e5", res.id),
                name: format!("{}_CommonB", res.id),
                cost: EchoCost::Cost1,
                sonata_set: set_for_slot(4),
                main_stat_kind: cost1_main.0,
                main_stat_value: cost1_main.1,
                substats: make_subs(4),
                locked_by_resonator: None,
                quantity: 1,
            },
        ]
    }
}

fn build_member_with_sequence(
    dataset: &StaticDataset,
    resonator_id: &str,
    sequence_node: u8,
) -> CanonicalTeamMemberInput {
    let res = dataset
        .require_resonator(resonator_id)
        .expect("resonator exists");
    let weapon = dataset
        .require_weapon(canonical_weapon_id(res))
        .expect("weapon exists")
        .stats_for_rank(1)
        .expect("rank 1")
        .clone();
    let profile = dataset
        .require_rotation_profile(resonator_id)
        .expect("rotation profile exists")
        .clone();
    let echoes = build_realistic_echoes(dataset, res);

    CanonicalTeamMemberInput {
        resonator_lvl90: res.base_stats_lvl90.clone(),
        weapon_lvl90: weapon,
        level: 90,
        weapon_level: 90,
        sequence_node,
        sequence_buffs: res.cumulative_sequence_buffs(sequence_node),
        forte_levels: [10; 5],
        forte_bonus_nodes_unlocked: 10,
        echoes,
        profile,
        extra_buffs: ActiveBuffs::default(),
    }
}

fn build_s0r1_member(dataset: &StaticDataset, resonator_id: &str) -> CanonicalTeamMemberInput {
    build_member_with_sequence(dataset, resonator_id, 0)
}

fn simulate_team_with_sequences(
    dataset: &StaticDataset,
    specs: &[(&str, u8)],
    style: RotationStyle,
) -> CanonicalTeamSimulation {
    let members = specs
        .iter()
        .map(|&(id, seq)| build_member_with_sequence(dataset, id, seq))
        .collect();
    simulate_canonical_team(&CanonicalTeamSimulationInput {
        members,
        rotation_style: style,
        enemy: EnemyProfile::standard(100, 0.10),
        apply_loadout_passives: true,
    })
    .expect("team simulation should succeed")
}

fn simulate_team(
    dataset: &StaticDataset,
    ids: &[&str],
    style: RotationStyle,
) -> CanonicalTeamSimulation {
    let members = ids
        .iter()
        .map(|id| build_s0r1_member(dataset, id))
        .collect();
    simulate_canonical_team(&CanonicalTeamSimulationInput {
        members,
        rotation_style: style,
        enemy: EnemyProfile::standard(100, 0.10),
        apply_loadout_passives: true,
    })
    .expect("team simulation should succeed")
}

#[test]
fn all_60_resonators_simulate_cleanly_with_finite_positive_dps() {
    let dataset = load_real_dataset();
    assert_eq!(dataset.resonators.len(), 60);
    assert_eq!(dataset.weapons.len(), 111);
    assert_eq!(dataset.sonata_sets.len(), 36);
    assert_eq!(dataset.rotation_profiles().len(), 60);
    assert_eq!(dataset.echoes.len(), 157);

    for res in &dataset.resonators {
        let solo = simulate_team(&dataset, &[&res.id], RotationStyle::Standard);
        assert!(
            solo.team_dps.is_finite() && solo.team_dps > 1_000.0,
            "resonator '{}' solo DPS must be finite and > 1000 (got {:.1})",
            res.id,
            solo.team_dps
        );
        assert!(
            solo.rotation_secs.is_finite() && solo.rotation_secs > 0.0,
            "resonator '{}' rotation_secs invalid: {}",
            res.id,
            solo.rotation_secs
        );
        assert_eq!(solo.member_contributions.len(), 1);
    }
}

#[test]
fn golden_s0r1_meta_teams_land_in_realistic_dps_brackets() {
    let dataset = load_real_dataset();

    let benchmarks: &[(&str, &[&str], RotationStyle, f64, f64)] = &[
        (
            "Jinhsi + Zhezhi + Shorekeeper",
            &["jinhsi", "zhezhi", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Camellya + Sanhua + Shorekeeper",
            &["camellya", "sanhua", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Carlotta + Zhezhi + Shorekeeper",
            &["carlotta", "zhezhi", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Cartethyia + Ciaccona + Rover Aero",
            &["cartethyia", "ciaccona", "rover_aero"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Phrolova + Cantarella + Shorekeeper",
            &["phrolova", "cantarella", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Zani + Phoebe + Shorekeeper",
            &["zani", "phoebe", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            80_000.0,
        ),
        (
            "Jiyan + Mortefi + Verina",
            &["jiyan", "mortefi", "verina"],
            RotationStyle::Standard,
            38_000.0,
            65_000.0,
        ),
        (
            "Encore + Sanhua + Verina",
            &["encore", "sanhua", "verina"],
            RotationStyle::Standard,
            38_000.0,
            65_000.0,
        ),
        (
            "Xiangli Yao + Yinlin + Shorekeeper",
            &["xiangli_yao", "yinlin", "shorekeeper"],
            RotationStyle::Standard,
            38_000.0,
            65_000.0,
        ),
        (
            "Changli + Xiangli Yao + Shorekeeper (Standard)",
            &["changli", "xiangli_yao", "shorekeeper"],
            RotationStyle::Standard,
            38_000.0,
            65_000.0,
        ),
        (
            "Changli + Xiangli Yao + Shorekeeper (Quickswap)",
            &["changli", "xiangli_yao", "shorekeeper"],
            RotationStyle::Quickswap,
            48_000.0,
            80_000.0,
        ),
        (
            "Changli + Carlotta + Shorekeeper (Quickswap)",
            &["changli", "carlotta", "shorekeeper"],
            RotationStyle::Quickswap,
            48_000.0,
            80_000.0,
        ),
        (
            "Sigrika + Qiuyuan + Shorekeeper",
            &["sigrika", "qiuyuan", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            82_000.0,
        ),
        (
            "Hsin + Suoming + Shorekeeper",
            &["hsin", "suoming", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            82_000.0,
        ),
        (
            "Jingran + Denia + Shorekeeper",
            &["jingran", "denia", "shorekeeper"],
            RotationStyle::Standard,
            48_000.0,
            82_000.0,
        ),
        (
            "Hiyuki + Lucilla + Suisui",
            &["hiyuki", "lucilla", "suisui"],
            RotationStyle::Standard,
            48_000.0,
            82_000.0,
        ),
    ];

    println!("\n=== Golden S0R1 Calibration Table (Lv.90 / Forte 10 / vs Lv.100 10% RES) ===");
    let mut failures: Vec<String> = Vec::new();
    for &(label, ids, style, min_dps, max_dps) in benchmarks {
        let sim = simulate_team(&dataset, ids, style);
        let shares: Vec<String> = sim
            .member_contributions
            .iter()
            .map(|c| format!("{} {:.1}%", c.resonator_name, c.dps_share_pct))
            .collect();
        println!(
            "{label:<48} | {:>7.0} DPS | {:>4.1}s | neg={:>6.0} | [{}] | ER warn={}",
            sim.team_dps,
            sim.rotation_secs,
            sim.negative_status_damage,
            shares.join(", "),
            sim.er_warnings.len()
        );
        if sim.team_dps < min_dps || sim.team_dps > max_dps {
            failures.push(format!(
                "{label}: expected DPS in [{min_dps:.0}, {max_dps:.0}], got {:.1} (rot={:.1}s)",
                sim.team_dps, sim.rotation_secs
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "Calibration bracket mismatches:\n{}",
        failures.join("\n")
    );
}

#[test]
fn golden_synergy_ordering_invariants_hold() {
    let dataset = load_real_dataset();

    // 1. Jinhsi + Zhezhi + SK > Jinhsi + Sanhua + SK (Coordinated Attacks + Skill Amp)
    let jinhsi_zhezhi = simulate_team(
        &dataset,
        &["jinhsi", "zhezhi", "shorekeeper"],
        RotationStyle::Standard,
    );
    let jinhsi_sanhua = simulate_team(
        &dataset,
        &["jinhsi", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        jinhsi_zhezhi.team_dps > jinhsi_sanhua.team_dps * 1.15,
        "Jinhsi+Zhezhi ({:.0}) must clearly beat Jinhsi+Sanhua ({:.0})",
        jinhsi_zhezhi.team_dps,
        jinhsi_sanhua.team_dps
    );
    assert!(jinhsi_zhezhi
        .active_synergies
        .iter()
        .any(|s| s.contains("Incandescence")));

    // 2. Camellya + Sanhua + SK > Camellya + Mortefi + SK (Basic Amp vs Heavy Amp)
    let camellya_sanhua = simulate_team(
        &dataset,
        &["camellya", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    let camellya_mortefi = simulate_team(
        &dataset,
        &["camellya", "mortefi", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        camellya_sanhua.team_dps > camellya_mortefi.team_dps * 1.10,
        "Camellya+Sanhua ({:.0}) must beat Camellya+Mortefi ({:.0})",
        camellya_sanhua.team_dps,
        camellya_mortefi.team_dps
    );

    // 3. Jiyan + Mortefi + SK > Jiyan + Sanhua + SK (Heavy Amp vs Basic Amp)
    let jiyan_mortefi = simulate_team(
        &dataset,
        &["jiyan", "mortefi", "shorekeeper"],
        RotationStyle::Standard,
    );
    let jiyan_sanhua = simulate_team(
        &dataset,
        &["jiyan", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        jiyan_mortefi.team_dps > jiyan_sanhua.team_dps * 1.10,
        "Jiyan+Mortefi ({:.0}) must beat Jiyan+Sanhua ({:.0})",
        jiyan_mortefi.team_dps,
        jiyan_sanhua.team_dps
    );

    // 4. Zani + Phoebe + SK > Zani + Sanhua + SK (Spectro Frazzle synergy + RES shred)
    let zani_phoebe = simulate_team(
        &dataset,
        &["zani", "phoebe", "shorekeeper"],
        RotationStyle::Standard,
    );
    let zani_sanhua = simulate_team(
        &dataset,
        &["zani", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        zani_phoebe.team_dps > zani_sanhua.team_dps * 1.25,
        "Zani+Phoebe ({:.0}) must strongly beat Zani+Sanhua ({:.0})",
        zani_phoebe.team_dps,
        zani_sanhua.team_dps
    );
    assert!(zani_phoebe
        .active_synergies
        .iter()
        .any(|s| s.contains("Spectro Frazzle")));

    // 5. Cartethyia + Ciaccona + Rover Aero > Cartethyia + Sanhua + Verina
    let cart_bis = simulate_team(
        &dataset,
        &["cartethyia", "ciaccona", "rover_aero"],
        RotationStyle::Standard,
    );
    let cart_alt = simulate_team(
        &dataset,
        &["cartethyia", "sanhua", "verina"],
        RotationStyle::Standard,
    );
    assert!(
        cart_bis.team_dps > cart_alt.team_dps * 1.15,
        "Cartethyia+Ciaccona+RoverAero ({:.0}) must beat Cartethyia+Sanhua+Verina ({:.0})",
        cart_bis.team_dps,
        cart_alt.team_dps
    );
    assert!(cart_bis
        .active_synergies
        .iter()
        .any(|s| s.contains("Aero Erosion")));

    // 6. Phrolova partner hierarchy:
    //    Phrolova + Cantarella + SK > Phrolova + Qiuyuan + SK > Phrolova + Danjin + SK
    //    Phrolova + Cantarella + SK > Phrolova + Roccia  + SK > Phrolova + Danjin + SK
    let phro_cantarella = simulate_team(
        &dataset,
        &["phrolova", "cantarella", "shorekeeper"],
        RotationStyle::Standard,
    );
    let phro_qiuyuan = simulate_team(
        &dataset,
        &["phrolova", "qiuyuan", "shorekeeper"],
        RotationStyle::Standard,
    );
    let phro_roccia = simulate_team(
        &dataset,
        &["phrolova", "roccia", "shorekeeper"],
        RotationStyle::Standard,
    );
    let phro_danjin = simulate_team(
        &dataset,
        &["phrolova", "danjin", "shorekeeper"],
        RotationStyle::Standard,
    );
    let phro_miss = simulate_team(
        &dataset,
        &["phrolova", "mortefi", "baizhi"],
        RotationStyle::Standard,
    );
    println!(
        "Phrolova hierarchy: Cantarella={:.0}, Qiuyuan={:.0}, Roccia={:.0}, Danjin={:.0}, Mismatched={:.0}",
        phro_cantarella.team_dps,
        phro_qiuyuan.team_dps,
        phro_roccia.team_dps,
        phro_danjin.team_dps,
        phro_miss.team_dps,
    );
    assert!(
        phro_cantarella.team_dps > phro_qiuyuan.team_dps,
        "Phrolova+Cantarella+SK ({:.0}) must beat Phrolova+Qiuyuan+SK ({:.0})",
        phro_cantarella.team_dps,
        phro_qiuyuan.team_dps
    );
    assert!(
        phro_cantarella.team_dps > phro_roccia.team_dps,
        "Phrolova+Cantarella+SK ({:.0}) must beat Phrolova+Roccia+SK ({:.0})",
        phro_cantarella.team_dps,
        phro_roccia.team_dps
    );
    assert!(
        phro_qiuyuan.team_dps > phro_danjin.team_dps,
        "Phrolova+Qiuyuan+SK ({:.0}) must beat Phrolova+Danjin+SK ({:.0})",
        phro_qiuyuan.team_dps,
        phro_danjin.team_dps
    );
    assert!(
        phro_roccia.team_dps > phro_danjin.team_dps,
        "Phrolova+Roccia+SK ({:.0}) must beat Phrolova+Danjin+SK ({:.0})",
        phro_roccia.team_dps,
        phro_danjin.team_dps
    );
    assert!(
        phro_cantarella.team_dps > phro_miss.team_dps * 1.20,
        "Phrolova+Cantarella+SK ({:.0}) must beat Phrolova+Mortefi+Baizhi ({:.0})",
        phro_cantarella.team_dps,
        phro_miss.team_dps
    );

    // 7. Sigrika + Qiuyuan + SK > Sigrika + Sanhua + SK (Echo Skill Amp + Crit DMG synergy)
    let sigrika_qiuyuan = simulate_team(
        &dataset,
        &["sigrika", "qiuyuan", "shorekeeper"],
        RotationStyle::Standard,
    );
    let sigrika_sanhua = simulate_team(
        &dataset,
        &["sigrika", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        sigrika_qiuyuan.team_dps > sigrika_sanhua.team_dps * 1.15,
        "Sigrika+Qiuyuan+SK ({:.0}) must clearly beat Sigrika+Sanhua+SK ({:.0})",
        sigrika_qiuyuan.team_dps,
        sigrika_sanhua.team_dps
    );

    // 8. Hsin + Suoming + SK > Hsin + Sanhua + SK (Electro + Coordinated Amp synergy)
    let hsin_suoming = simulate_team(
        &dataset,
        &["hsin", "suoming", "shorekeeper"],
        RotationStyle::Standard,
    );
    let hsin_sanhua = simulate_team(
        &dataset,
        &["hsin", "sanhua", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        hsin_suoming.team_dps > hsin_sanhua.team_dps * 1.10,
        "Hsin+Suoming+SK ({:.0}) must beat Hsin+Sanhua+SK ({:.0})",
        hsin_suoming.team_dps,
        hsin_sanhua.team_dps
    );

    // 9. Permutation invariance: shuffling member order gives identical team DPS
    let perm_a = simulate_team(
        &dataset,
        &["jinhsi", "zhezhi", "shorekeeper"],
        RotationStyle::Standard,
    );
    let perm_b = simulate_team(
        &dataset,
        &["shorekeeper", "jinhsi", "zhezhi"],
        RotationStyle::Standard,
    );
    assert!(
        (perm_a.team_dps - perm_b.team_dps).abs() < 1e-6,
        "Team DPS must be invariant to member ordering: {:.2} vs {:.2}",
        perm_a.team_dps,
        perm_b.team_dps
    );
}

#[test]
fn golden_quickswap_beats_standard_on_true_quickswap_teams() {
    let dataset = load_real_dataset();

    let changli_xly_std = simulate_team(
        &dataset,
        &["changli", "xiangli_yao", "shorekeeper"],
        RotationStyle::Standard,
    );
    let changli_xly_qs = simulate_team(
        &dataset,
        &["changli", "xiangli_yao", "shorekeeper"],
        RotationStyle::Quickswap,
    );
    assert!(changli_xly_qs.effective_quickswap_active);
    assert!(changli_xly_qs.rotation_secs < changli_xly_std.rotation_secs);
    assert!(
        changli_xly_qs.team_dps > changli_xly_std.team_dps * 1.05,
        "Quickswap Changli+XLY+SK ({:.0}) must beat Standard ({:.0})",
        changli_xly_qs.team_dps,
        changli_xly_std.team_dps
    );

    let changli_carlotta_std = simulate_team(
        &dataset,
        &["changli", "carlotta", "shorekeeper"],
        RotationStyle::Standard,
    );
    let changli_carlotta_qs = simulate_team(
        &dataset,
        &["changli", "carlotta", "shorekeeper"],
        RotationStyle::Quickswap,
    );
    assert!(changli_carlotta_qs.effective_quickswap_active);
    assert!(changli_carlotta_qs.rotation_secs < changli_carlotta_std.rotation_secs);
    assert!(
        changli_carlotta_qs.team_dps > changli_carlotta_std.team_dps * 1.05,
        "Quickswap Changli+Carlotta+SK ({:.0}) must beat Standard ({:.0})",
        changli_carlotta_qs.team_dps,
        changli_carlotta_std.team_dps
    );
}

#[test]
fn golden_monotonic_progression_and_er_deficit_penalties() {
    let dataset = load_real_dataset();
    let base_team = || {
        vec![
            build_s0r1_member(&dataset, "carlotta"),
            build_s0r1_member(&dataset, "zhezhi"),
            build_s0r1_member(&dataset, "shorekeeper"),
        ]
    };

    let run = |members: Vec<CanonicalTeamMemberInput>| {
        simulate_canonical_team(&CanonicalTeamSimulationInput {
            members,
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("valid sim")
    };

    let maxed = run(base_team());

    // Forte 6 -> 10 strictly increases team DPS
    let mut low_forte = base_team();
    low_forte[0].forte_levels = [6; 5];
    let sim_low_forte = run(low_forte);
    assert!(
        maxed.team_dps > sim_low_forte.team_dps,
        "Forte 10 ({:.0}) must beat Forte 6 ({:.0})",
        maxed.team_dps,
        sim_low_forte.team_dps
    );

    // Weapon 70 -> 90 strictly increases team DPS
    let mut low_wpn = base_team();
    low_wpn[0].weapon_level = 70;
    let sim_low_wpn = run(low_wpn);
    assert!(
        maxed.team_dps > sim_low_wpn.team_dps,
        "Weapon 90 ({:.0}) must beat Weapon 70 ({:.0})",
        maxed.team_dps,
        sim_low_wpn.team_dps
    );

    // Resonator 70 -> 90 strictly increases team DPS
    let mut low_lvl = base_team();
    low_lvl[0].level = 70;
    let sim_low_lvl = run(low_lvl);
    assert!(
        maxed.team_dps > sim_low_lvl.team_dps,
        "Resonator 90 ({:.0}) must beat Resonator 70 ({:.0})",
        maxed.team_dps,
        sim_low_lvl.team_dps
    );

    // ER deficit increases rotation_secs, lowers DPS, and emits an ER warning
    let mut er_starved = base_team();
    for echo in &mut er_starved[2].echoes {
        if echo.main_stat_kind == MainStatKind::EnergyRegen {
            echo.main_stat_kind = MainStatKind::ElementalDmg(Element::Spectro);
            echo.main_stat_value = 0.30;
        }
        echo.substats
            .retain(|roll| roll.kind != SubstatKind::EnergyRegen);
    }
    let sim_er_starved = run(er_starved);
    assert!(
        sim_er_starved.rotation_secs > maxed.rotation_secs,
        "ER deficit should extend rotation ({:.1}s vs {:.1}s)",
        sim_er_starved.rotation_secs,
        maxed.rotation_secs
    );
    assert!(
        sim_er_starved.team_dps < maxed.team_dps,
        "ER deficit should reduce DPS ({:.0} vs {:.0})",
        sim_er_starved.team_dps,
        maxed.team_dps
    );
    assert!(
        !sim_er_starved.er_warnings.is_empty(),
        "ER deficit must emit an ER warning"
    );
}

#[test]
fn golden_limited_5star_teams_strictly_beat_chixia_s6_and_lingyang() {
    let dataset = load_real_dataset();

    let phrolova_cantarella = simulate_team(
        &dataset,
        &["phrolova", "cantarella", "shorekeeper"],
        RotationStyle::Standard,
    );
    let phrolova_qiuyuan = simulate_team(
        &dataset,
        &["phrolova", "qiuyuan", "shorekeeper"],
        RotationStyle::Standard,
    );
    let aemeath_lynae_mornye = simulate_team(
        &dataset,
        &["aemeath", "lynae", "mornye"],
        RotationStyle::Standard,
    );
    let yangyang_xuanling_chisa = simulate_team(
        &dataset,
        &["yangyang_xuanling", "chisa", "shorekeeper"],
        RotationStyle::Standard,
    );
    let carlotta_zhezhi = simulate_team(
        &dataset,
        &["carlotta", "zhezhi", "shorekeeper"],
        RotationStyle::Standard,
    );
    let jinhsi_zhezhi = simulate_team(
        &dataset,
        &["jinhsi", "zhezhi", "shorekeeper"],
        RotationStyle::Standard,
    );

    let chixia_s0 = simulate_team_with_sequences(
        &dataset,
        &[("chixia", 0), ("sanhua", 0), ("shorekeeper", 0)],
        RotationStyle::Standard,
    );
    let chixia_s6 = simulate_team_with_sequences(
        &dataset,
        &[("chixia", 6), ("sanhua", 0), ("shorekeeper", 0)],
        RotationStyle::Standard,
    );
    let lingyang_s0 = simulate_team_with_sequences(
        &dataset,
        &[("lingyang", 0), ("sanhua", 0), ("shorekeeper", 0)],
        RotationStyle::Standard,
    );
    let rover_havoc_s6 = simulate_team_with_sequences(
        &dataset,
        &[("rover_havoc", 6), ("danjin", 0), ("shorekeeper", 0)],
        RotationStyle::Standard,
    );

    // Realistic 4* / Standard 5* brackets after Lot 33A recalibration.
    assert!(
        (22_000.0..=35_000.0).contains(&chixia_s0.team_dps),
        "Chixia S0 + Sanhua + SK expected in [22k, 35k], got {:.0}",
        chixia_s0.team_dps
    );
    assert!(
        (28_000.0..=42_000.0).contains(&chixia_s6.team_dps),
        "Chixia S6 + Sanhua + SK expected in [28k, 42k], got {:.0}",
        chixia_s6.team_dps
    );
    assert!(
        chixia_s6.team_dps > chixia_s0.team_dps,
        "Chixia S6 ({:.0}) must strictly beat Chixia S0 ({:.0})",
        chixia_s6.team_dps,
        chixia_s0.team_dps
    );
    assert!(
        (32_000.0..=44_000.0).contains(&lingyang_s0.team_dps),
        "Lingyang S0 + Sanhua + SK expected in [32k, 44k], got {:.0}",
        lingyang_s0.team_dps
    );

    // Core Lot 33A invariant: Phrolova teams and modern limited 5* carries strictly beat
    // Chixia (even S6!) and Lingyang.
    for (label, sim) in [
        ("Phrolova + Cantarella + SK", &phrolova_cantarella),
        ("Phrolova + Qiuyuan + SK", &phrolova_qiuyuan),
        ("Aemeath + Lynae + Mornye", &aemeath_lynae_mornye),
        ("Yangyang: Xuanling + Chisa + SK", &yangyang_xuanling_chisa),
        ("Carlotta + Zhezhi + SK", &carlotta_zhezhi),
        ("Jinhsi + Zhezhi + SK", &jinhsi_zhezhi),
    ] {
        assert!(
            sim.team_dps > chixia_s6.team_dps * 1.40,
            "{label} ({:.0}) must decisively beat Chixia S6 + Sanhua + SK ({:.0})",
            sim.team_dps,
            chixia_s6.team_dps
        );
        assert!(
            sim.team_dps > lingyang_s0.team_dps * 1.35,
            "{label} ({:.0}) must decisively beat Lingyang S0 + Sanhua + SK ({:.0})",
            sim.team_dps,
            lingyang_s0.team_dps
        );
        assert!(
            sim.team_dps > rover_havoc_s6.team_dps * 1.25,
            "{label} ({:.0}) must clearly beat Rover (Havoc) S6 + Danjin + SK ({:.0})",
            sim.team_dps,
            rover_havoc_s6.team_dps
        );
    }
}

#[test]
fn golden_3_5_to_3_8_sonatas_and_1p_2p_2p_cyberpunk_builds_activate_cleanly() {
    let dataset = load_real_dataset();

    // 1. Rebecca & Lucy activate 1p Shadow of Shattered Dreams + 2p Element + 2p Lingering Tunes + Adam Smasher Main-Slot
    for (res_id, expected_sec) in [("rebecca", "Void Thunder"), ("lucy", "Celestial Light")] {
        let member = build_s0r1_member(&dataset, res_id);
        let echo_refs: Vec<&Echo> = member.echoes.iter().collect();
        let breakdown = wuwa_domain::stats::evaluate_echo_loadout_passives(
            &echo_refs,
            member.resonator_lvl90.element,
            1.2,
            Some(res_id),
        );
        assert_eq!(
            breakdown.sonata_bonuses.len(),
            3,
            "{res_id} should activate 3 Sonata tiers"
        );
        assert!(breakdown
            .sonata_bonuses
            .iter()
            .any(|s| s.set_name == "Shadow of Shattered Dreams" && s.tier_activated == 1));
        assert!(breakdown
            .sonata_bonuses
            .iter()
            .any(|s| s.set_name == expected_sec && s.tier_activated == 2));
        assert!(breakdown
            .sonata_bonuses
            .iter()
            .any(|s| s.set_name == "Lingering Tunes" && s.tier_activated == 2));
        let main = breakdown
            .main_slot_passive
            .as_ref()
            .expect("Adam Smasher main-slot passive");
        assert!((main.buffs.crit_rate - 0.15).abs() < 1e-9);
    }

    // 2. Lucy + Rebecca + Shorekeeper simulates cleanly with strong synergy
    let lucy_team = simulate_team(
        &dataset,
        &["lucy", "rebecca", "shorekeeper"],
        RotationStyle::Quickswap,
    );
    assert!(
        lucy_team.team_dps > 45_000.0,
        "Lucy + Rebecca + Shorekeeper expected > 45k DPS, got {:.0}",
        lucy_team.team_dps
    );

    // 3. Hsin (Heart of Sworn Vigil 5p) + Suoming (Flash of Electric Reflection 5p) + Shorekeeper
    let hsin_team = simulate_team(
        &dataset,
        &["hsin", "suoming", "shorekeeper"],
        RotationStyle::Standard,
    );
    assert!(
        hsin_team
            .active_synergies
            .iter()
            .any(|s| s.contains("Flash of Electric Reflection 5p")),
        "Hsin + Suoming must activate Flash of Electric Reflection 5p Outro buff"
    );
}
