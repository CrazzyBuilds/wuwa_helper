//! Deterministic Wuthering Waves damage formulas: Direct Hit and Negative Status pipelines.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::model::{Element, EnemyProfile};

/// Input parameters for a single direct ability hit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DirectHitInput {
    /// Attacker's level (`1..=120`).
    pub attacker_level: u8,
    /// Total effective scaling stat (e.g., total ATK, HP, or DEF after buffs).
    pub total_scaling_stat: f64,
    /// Motion value / skill multiplier as a decimal (e.g., `2.45` for 245%).
    pub skill_multiplier: f64,
    /// Flat damage bonus added directly to base hit damage before multipliers.
    pub flat_damage_bonus: f64,
    /// Elemental DMG% bonus as a decimal (additive with `skill_type_dmg_bonus`).
    pub elemental_dmg_bonus: f64,
    /// Skill-type DMG% bonus as a decimal (additive with `elemental_dmg_bonus`).
    pub skill_type_dmg_bonus: f64,
    /// Damage Amplification / Deepen bonus as a decimal (multiplicative with DMG% bonus).
    pub amplification_bonus: f64,
    /// Crit Rate as a decimal (clamped to `0.0..=1.0` when computing expected average).
    pub crit_rate: f64,
    /// Crit DMG multiplier as a decimal (e.g., `2.50` for 250% in-game Crit DMG; must be `>= 1.0`).
    pub crit_dmg_multiplier: f64,
    /// Target enemy defensive and elemental resistance profile.
    pub enemy: EnemyProfile,
}

/// Output of a damage calculation covering non-crit, crit, and expected average damage.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DamageResult {
    /// Damage dealt on a non-critical hit.
    pub non_crit: f64,
    /// Damage dealt on a critical hit.
    pub crit: f64,
    /// Expected average damage accounting for Crit Rate.
    pub average: f64,
}

/// Supported Negative Status DoT / stack / detonation effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NegativeStatusKind {
    /// Spectro Frazzle status tick (max 10 stacks).
    SpectroFrazzle,
    /// Aero Erosion status tick (max 6 stacks).
    AeroErosion,
    /// Havoc Bane status detonation & enemy DEF reduction debuff (max 6 stacks, -2% DEF per stack up to -12%).
    HavocBane,
    /// Glacio Chafe status tick (max 10 stacks).
    GlacioChafe,
    /// Electro Flare status tick (max 10 stacks).
    ElectroFlare,
    /// Fusion Burst status detonation (max 10 stacks).
    FusionBurst,
}

impl NegativeStatusKind {
    /// Returns the elemental attribute associated with this Negative Status.
    #[must_use]
    pub const fn element(self) -> Element {
        match self {
            Self::SpectroFrazzle => Element::Spectro,
            Self::AeroErosion => Element::Aero,
            Self::HavocBane => Element::Havoc,
            Self::GlacioChafe => Element::Glacio,
            Self::ElectroFlare => Element::Electro,
            Self::FusionBurst => Element::Fusion,
        }
    }

    /// Returns the canonical maximum stack count for this Negative Status.
    #[must_use]
    pub const fn max_stacks(self) -> u8 {
        match self {
            Self::SpectroFrazzle => 10,
            Self::AeroErosion => 6,
            Self::HavocBane => 6,
            Self::GlacioChafe => 10,
            Self::ElectroFlare => 10,
            Self::FusionBurst => 10,
        }
    }
}

/// Piecewise-linear Wuthering Waves Lv.1..=90 Negative Status level scaling multiplier.
///
/// Anchor points: `Lv.1 -> 0.05`, `Lv.50 -> 0.355`, `Lv.60 -> 0.485`, `Lv.70 -> 0.635`,
/// `Lv.80 -> 0.805`, `Lv.90+ -> 1.0`.
#[must_use]
pub fn negative_status_level_scale(level: u8) -> f64 {
    const ANCHORS: [(u8, f64); 6] = [
        (1, 0.05),
        (50, 0.355),
        (60, 0.485),
        (70, 0.635),
        (80, 0.805),
        (90, 1.0),
    ];

    if level <= ANCHORS[0].0 {
        return ANCHORS[0].1;
    }
    if level >= ANCHORS[ANCHORS.len() - 1].0 {
        return ANCHORS[ANCHORS.len() - 1].1;
    }

    for pair in ANCHORS.windows(2) {
        let (l0, v0) = pair[0];
        let (l1, v1) = pair[1];
        if level >= l0 && level <= l1 {
            let t = f64::from(level - l0) / f64::from(l1 - l0);
            return v0 + t * (v1 - v0);
        }
    }

    1.0
}

/// Computes the canonical pre-mitigation base damage for a single Negative Status proc/tick
/// given `kind`, `level`, and `stacks` (clamped to `1..=kind.max_stacks()`).
#[must_use]
pub fn negative_status_base_damage_for_stacks(
    kind: NegativeStatusKind,
    level: u8,
    stacks: u8,
) -> f64 {
    let s = stacks.clamp(1, kind.max_stacks());
    let lv90_base = match kind {
        NegativeStatusKind::SpectroFrazzle => 1666.0 * (1.0 + 0.50 * f64::from(s - 1)),
        NegativeStatusKind::AeroErosion => 2200.0 * (1.0 + 1.50 * f64::from(s - 1)),
        NegativeStatusKind::HavocBane => 1850.0 * f64::from(s),
        NegativeStatusKind::GlacioChafe => 1720.0 * (1.0 + 0.55 * f64::from(s - 1)),
        NegativeStatusKind::ElectroFlare => 1800.0 * (1.0 + 0.50 * f64::from(s - 1)),
        NegativeStatusKind::FusionBurst => 1800.0 * (1.0 + 0.55 * f64::from(s - 1)),
    };
    lv90_base * negative_status_level_scale(level)
}

/// Computes the fractional enemy DEF reduction granted by active Havoc Bane stacks
/// (`-2%` DEF per stack, up to `-12%` at 6 stacks).
#[must_use]
pub fn havoc_bane_def_reduction(stacks: u8) -> f64 {
    (f64::from(stacks.min(6)) * 0.02).clamp(0.0, 0.12)
}

/// Input parameters for a single Negative Status damage tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NegativeStatusInput {
    /// Kind of negative status effect.
    pub kind: NegativeStatusKind,
    /// Level of the Resonator who applied the status (`1..=120`).
    pub applicator_level: u8,
    /// Active stack count (`>= 1`).
    pub stacks: u32,
    /// Base damage per stack before bonuses and enemy mitigation.
    pub base_damage_per_stack: f64,
    /// Elemental DMG% bonus applicable to the status tick.
    pub elemental_dmg_bonus: f64,
    /// Dedicated status amplification bonus (multiplicative with elemental DMG%).
    pub status_amplification: f64,
    /// Whether this status tick is mitigated by enemy DEF.
    pub affected_by_def: bool,
    /// Whether this status tick can critically strike (e.g., kit override).
    pub can_crit: bool,
    /// Crit Rate used only when `can_crit` is `true`.
    pub crit_rate: f64,
    /// Crit DMG multiplier used only when `can_crit` is `true` (must be `>= 1.0`).
    pub crit_dmg_multiplier: f64,
    /// Target enemy defensive and elemental resistance profile.
    pub enemy: EnemyProfile,
}

/// Computes the Wuthering Waves defense mitigation multiplier.
///
/// Formula:
/// `(800 + 8 * lvl) / (800 + 8 * lvl + enemy.defense() * (1 - def_reduction).max(0) * (1 - def_ignore).max(0))`
#[must_use]
pub fn defense_multiplier(attacker_level: u8, enemy: &EnemyProfile) -> f64 {
    let attacker_term = 800.0 + 8.0 * f64::from(attacker_level);
    let effective_def =
        enemy.defense() * (1.0 - enemy.def_reduction).max(0.0) * (1.0 - enemy.def_ignore).max(0.0);
    attacker_term / (attacker_term + effective_def)
}

/// Computes the three-bracket Wuthering Waves elemental resistance multiplier.
///
/// - `total_res <= 0.0` => `1.0 - total_res / 2.0`
/// - `0.0 < total_res < 0.80` => `1.0 - total_res`
/// - `total_res >= 0.80` => `1.0 / (1.0 + 5.0 * total_res)`
#[must_use]
pub fn resistance_multiplier(total_res: f64) -> f64 {
    if total_res <= 0.0 {
        1.0 - total_res / 2.0
    } else if total_res < 0.80 {
        1.0 - total_res
    } else {
        1.0 / (1.0 + 5.0 * total_res)
    }
}

/// Validates and computes a Direct Hit damage result across all Wuthering Waves multiplier brackets.
pub fn calculate_direct_hit(input: &DirectHitInput) -> Result<DamageResult, DomainError> {
    validate_level(input.attacker_level)?;
    input.enemy.validate()?;

    validate_non_negative("total_scaling_stat", input.total_scaling_stat)?;
    validate_non_negative("skill_multiplier", input.skill_multiplier)?;
    validate_finite("flat_damage_bonus", input.flat_damage_bonus)?;
    validate_finite("elemental_dmg_bonus", input.elemental_dmg_bonus)?;
    validate_finite("skill_type_dmg_bonus", input.skill_type_dmg_bonus)?;
    validate_finite("amplification_bonus", input.amplification_bonus)?;
    validate_finite("crit_rate", input.crit_rate)?;
    if !input.crit_dmg_multiplier.is_finite() || input.crit_dmg_multiplier < 1.0 {
        return Err(DomainError::InvalidStat {
            field: "crit_dmg_multiplier",
            value: input.crit_dmg_multiplier,
        });
    }

    let base =
        (input.total_scaling_stat * input.skill_multiplier + input.flat_damage_bonus).max(0.0);
    let dmg_bonus = (1.0 + input.elemental_dmg_bonus + input.skill_type_dmg_bonus).max(0.0);
    let amp = (1.0 + input.amplification_bonus).max(0.0);
    let def_mult = defense_multiplier(input.attacker_level, &input.enemy);
    let res_mult = resistance_multiplier(input.enemy.effective_resistance());

    let non_crit = base * dmg_bonus * amp * def_mult * res_mult;
    let crit = non_crit * input.crit_dmg_multiplier;
    let eff_crit_rate = input.crit_rate.clamp(0.0, 1.0);
    let average = non_crit * (1.0 + eff_crit_rate * (input.crit_dmg_multiplier - 1.0));

    Ok(DamageResult {
        non_crit,
        crit,
        average,
    })
}

/// Validates and computes a single Negative Status tick (e.g., Spectro Frazzle or Aero Erosion).
pub fn calculate_negative_status_tick(
    input: &NegativeStatusInput,
) -> Result<DamageResult, DomainError> {
    validate_level(input.applicator_level)?;
    if input.stacks == 0 {
        return Err(DomainError::InvalidStacks(input.stacks));
    }
    input.enemy.validate()?;

    validate_non_negative("base_damage_per_stack", input.base_damage_per_stack)?;
    validate_finite("elemental_dmg_bonus", input.elemental_dmg_bonus)?;
    validate_finite("status_amplification", input.status_amplification)?;

    if input.can_crit {
        validate_finite("crit_rate", input.crit_rate)?;
        if !input.crit_dmg_multiplier.is_finite() || input.crit_dmg_multiplier < 1.0 {
            return Err(DomainError::InvalidStat {
                field: "crit_dmg_multiplier",
                value: input.crit_dmg_multiplier,
            });
        }
    }

    let base = input.base_damage_per_stack * f64::from(input.stacks);
    let dmg_bonus = (1.0 + input.elemental_dmg_bonus).max(0.0);
    let amp = (1.0 + input.status_amplification).max(0.0);
    let res_mult = resistance_multiplier(input.enemy.effective_resistance());
    let def_mult = if input.affected_by_def {
        defense_multiplier(input.applicator_level, &input.enemy)
    } else {
        1.0
    };

    let non_crit = base * dmg_bonus * amp * res_mult * def_mult;
    if !input.can_crit {
        return Ok(DamageResult {
            non_crit,
            crit: non_crit,
            average: non_crit,
        });
    }

    let crit = non_crit * input.crit_dmg_multiplier;
    let eff_crit_rate = input.crit_rate.clamp(0.0, 1.0);
    let average = non_crit * (1.0 + eff_crit_rate * (input.crit_dmg_multiplier - 1.0));

    Ok(DamageResult {
        non_crit,
        crit,
        average,
    })
}

/// Computes a canonical Wuthering Waves Negative Status proc/tick using exact level & stack scaling.
///
/// Per WuWa rules, canonical Negative Status damage is unaffected by ATK, Crit, or generic
/// Elemental/Skill DMG% bonuses (`elemental_dmg_bonus = 0.0`, `can_crit = false`), and scales
/// strictly with applicator level, active stacks, dedicated `status_amplification`, enemy DEF
/// (`affected_by_def = true`), and enemy elemental RES.
pub fn calculate_canonical_negative_status_proc(
    kind: NegativeStatusKind,
    applicator_level: u8,
    stacks: u8,
    status_amplification: f64,
    enemy: &EnemyProfile,
) -> Result<DamageResult, DomainError> {
    if stacks == 0 {
        return Err(DomainError::InvalidStacks(0));
    }
    let clamped_stacks = stacks.min(kind.max_stacks());
    let total_base = negative_status_base_damage_for_stacks(kind, applicator_level, clamped_stacks);
    let input = NegativeStatusInput {
        kind,
        applicator_level,
        stacks: 1,
        base_damage_per_stack: total_base,
        elemental_dmg_bonus: 0.0,
        status_amplification,
        affected_by_def: true,
        can_crit: false,
        crit_rate: 0.0,
        crit_dmg_multiplier: 1.0,
        enemy: *enemy,
    };
    calculate_negative_status_tick(&input)
}

fn validate_level(level: u8) -> Result<(), DomainError> {
    if (1..=120).contains(&level) {
        Ok(())
    } else {
        Err(DomainError::InvalidLevel(level))
    }
}

fn validate_finite(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

fn validate_non_negative(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn base_direct_input() -> DirectHitInput {
        DirectHitInput {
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
        }
    }

    #[test]
    fn golden_direct_hit_base_lvl90_vs_lvl90() {
        // Attacker lvl 90 -> 800 + 720 = 1520
        // Enemy lvl 90 -> DEF = 8*90 + 792 = 1512
        // DEF mult = 1520 / (1520 + 1512) = 1520 / 3032
        // RES mult (0.10) = 0.90
        // Base = 2000 * 1.0 = 2000
        let input = base_direct_input();
        let res = calculate_direct_hit(&input).expect("valid input");

        let expected_def = 1520.0 / 3032.0;
        let expected_non_crit = 2000.0 * expected_def * 0.90;
        let expected_crit = expected_non_crit * 2.0;
        let expected_avg = expected_non_crit * 1.5;

        assert!(approx_eq(res.non_crit, expected_non_crit, 1e-9));
        assert!(approx_eq(res.crit, expected_crit, 1e-9));
        assert!(approx_eq(res.average, expected_avg, 1e-9));
    }

    #[test]
    fn golden_additive_dmg_bonus_vs_multiplicative_amplification() {
        // Elemental 40% + Skill 30% => 1.70 DMG bonus bracket
        // Amplification 45% => 1.45 separate multiplicative bracket => combined 2.465 (NOT 2.15)
        let mut input = base_direct_input();
        input.flat_damage_bonus = 500.0; // Base = 2500
        input.elemental_dmg_bonus = 0.40;
        input.skill_type_dmg_bonus = 0.30;
        input.amplification_bonus = 0.45;
        input.crit_rate = 0.75;
        input.crit_dmg_multiplier = 2.60;

        let res = calculate_direct_hit(&input).expect("valid input");

        let def_mult = 1520.0 / 3032.0;
        let res_mult = 0.90;
        let expected_non_crit = 2500.0 * 1.70 * 1.45 * def_mult * res_mult;
        let expected_crit = expected_non_crit * 2.60;
        let expected_avg = expected_non_crit * (1.0 + 0.75 * 1.60);

        assert!(approx_eq(res.non_crit, expected_non_crit, 1e-9));
        assert!(approx_eq(res.crit, expected_crit, 1e-9));
        assert!(approx_eq(res.average, expected_avg, 1e-9));
    }

    #[test]
    fn golden_crit_rate_clamped_to_unit_interval() {
        let mut overcap = base_direct_input();
        overcap.crit_rate = 1.35;
        overcap.crit_dmg_multiplier = 2.50;
        let res_over = calculate_direct_hit(&overcap).expect("valid");
        assert!(approx_eq(res_over.average, res_over.crit, 1e-9));

        let mut negative = base_direct_input();
        negative.crit_rate = -0.25;
        let res_neg = calculate_direct_hit(&negative).expect("valid");
        assert!(approx_eq(res_neg.average, res_neg.non_crit, 1e-9));
    }

    #[test]
    fn golden_defense_ignore_and_reduction_stack_multiplicatively() {
        let enemy = EnemyProfile {
            level: 100, // DEF = 1592
            base_resistance: 0.10,
            resistance_shred: 0.0,
            def_ignore: 0.18,
            def_reduction: 0.20,
        };
        let mult = defense_multiplier(90, &enemy);
        let eff_def = 1592.0 * 0.80 * 0.82;
        let expected = 1520.0 / (1520.0 + eff_def);
        assert!(approx_eq(mult, expected, 1e-12));

        // 100% DEF ignore => defense completely bypassed => 1.0
        let full_ignore = EnemyProfile {
            def_ignore: 1.2,
            ..enemy
        };
        assert!(approx_eq(defense_multiplier(90, &full_ignore), 1.0, 1e-12));
    }

    #[test]
    fn golden_resistance_all_three_brackets_and_boundaries() {
        // Negative resistance bracket (<= 0.0): 1 - res / 2
        assert!(approx_eq(resistance_multiplier(-0.20), 1.10, 1e-12));
        assert!(approx_eq(resistance_multiplier(0.0), 1.00, 1e-12));

        // Standard resistance bracket (0.0 < res < 0.80): 1 - res
        assert!(approx_eq(resistance_multiplier(0.10), 0.90, 1e-12));
        assert!(approx_eq(resistance_multiplier(0.40), 0.60, 1e-12));
        assert!(approx_eq(resistance_multiplier(0.79), 0.21, 1e-12));

        // High resistance bracket (>= 0.80): 1 / (1 + 5 * res)
        assert!(approx_eq(resistance_multiplier(0.80), 0.20, 1e-12));
        assert!(approx_eq(resistance_multiplier(1.00), 1.0 / 6.0, 1e-12));

        // Shredding 0.10 base resistance by 0.30 => -0.20 effective RES => 1.10x
        let mut input = base_direct_input();
        input.enemy.resistance_shred = 0.30;
        let res = calculate_direct_hit(&input).expect("valid");
        let expected_non_crit = 2000.0 * (1520.0 / 3032.0) * 1.10;
        assert!(approx_eq(res.non_crit, expected_non_crit, 1e-9));
    }

    #[test]
    fn direct_hit_rejects_invalid_inputs() {
        let mut bad_lvl = base_direct_input();
        bad_lvl.attacker_level = 0;
        assert_eq!(
            calculate_direct_hit(&bad_lvl),
            Err(DomainError::InvalidLevel(0))
        );

        let mut bad_enemy_lvl = base_direct_input();
        bad_enemy_lvl.enemy.level = 121;
        assert_eq!(
            calculate_direct_hit(&bad_enemy_lvl),
            Err(DomainError::InvalidLevel(121))
        );

        let mut bad_stat = base_direct_input();
        bad_stat.total_scaling_stat = -10.0;
        assert!(matches!(
            calculate_direct_hit(&bad_stat),
            Err(DomainError::InvalidStat {
                field: "total_scaling_stat",
                ..
            })
        ));

        let mut bad_mv = base_direct_input();
        bad_mv.skill_multiplier = f64::NAN;
        assert!(matches!(
            calculate_direct_hit(&bad_mv),
            Err(DomainError::InvalidStat {
                field: "skill_multiplier",
                ..
            })
        ));

        let mut bad_cd = base_direct_input();
        bad_cd.crit_dmg_multiplier = 0.99;
        assert!(matches!(
            calculate_direct_hit(&bad_cd),
            Err(DomainError::InvalidStat {
                field: "crit_dmg_multiplier",
                ..
            })
        ));
    }

    #[test]
    fn direct_hit_clamps_negative_base_damage_to_zero() {
        let mut input = base_direct_input();
        input.total_scaling_stat = 100.0;
        input.skill_multiplier = 1.0;
        input.flat_damage_bonus = -500.0;

        let res = calculate_direct_hit(&input).expect("valid input");
        assert_eq!(res.non_crit, 0.0);
        assert_eq!(res.crit, 0.0);
        assert_eq!(res.average, 0.0);
    }

    #[test]
    fn golden_negative_status_non_crit_default_and_def_toggle() {
        let enemy = EnemyProfile::standard(90, 0.10);
        let input = NegativeStatusInput {
            kind: NegativeStatusKind::SpectroFrazzle,
            applicator_level: 90,
            stacks: 10,
            base_damage_per_stack: 350.0,
            elemental_dmg_bonus: 0.40,
            status_amplification: 1.00,
            affected_by_def: false,
            can_crit: false,
            crit_rate: 0.80,
            crit_dmg_multiplier: 2.50,
            enemy,
        };

        let res = calculate_negative_status_tick(&input).expect("valid status input");
        let expected = 350.0 * 10.0 * 1.40 * 2.00 * 0.90;
        assert!(approx_eq(res.non_crit, expected, 1e-9));
        assert!(approx_eq(res.crit, expected, 1e-9));
        assert!(approx_eq(res.average, expected, 1e-9));

        // Now enable DEF mitigation
        let with_def = NegativeStatusInput {
            affected_by_def: true,
            ..input
        };
        let res_def = calculate_negative_status_tick(&with_def).expect("valid");
        let expected_def = expected * (1520.0 / 3032.0);
        assert!(approx_eq(res_def.average, expected_def, 1e-9));
    }

    #[test]
    fn golden_negative_status_crit_override_and_validation() {
        let enemy = EnemyProfile::standard(90, 0.10);
        let input = NegativeStatusInput {
            kind: NegativeStatusKind::AeroErosion,
            applicator_level: 90,
            stacks: 5,
            base_damage_per_stack: 400.0,
            elemental_dmg_bonus: 0.20,
            status_amplification: 0.50,
            affected_by_def: true,
            can_crit: true,
            crit_rate: 0.60,
            crit_dmg_multiplier: 2.50,
            enemy,
        };

        let res = calculate_negative_status_tick(&input).expect("valid");
        let non_crit = 400.0 * 5.0 * 1.20 * 1.50 * 0.90 * (1520.0 / 3032.0);
        assert!(approx_eq(res.non_crit, non_crit, 1e-9));
        assert!(approx_eq(res.crit, non_crit * 2.50, 1e-9));
        assert!(approx_eq(res.average, non_crit * (1.0 + 0.60 * 1.50), 1e-9));

        // Invalid stacks = 0
        let zero_stacks = NegativeStatusInput { stacks: 0, ..input };
        assert_eq!(
            calculate_negative_status_tick(&zero_stacks),
            Err(DomainError::InvalidStacks(0))
        );

        // Invalid crit_dmg_multiplier only checked when can_crit == true
        let bad_cd = NegativeStatusInput {
            crit_dmg_multiplier: 0.5,
            ..input
        };
        assert!(matches!(
            calculate_negative_status_tick(&bad_cd),
            Err(DomainError::InvalidStat {
                field: "crit_dmg_multiplier",
                ..
            })
        ));
    }

    #[test]
    fn canonical_negative_status_all_six_kinds_metadata_and_scaling() {
        let all_kinds = [
            (NegativeStatusKind::SpectroFrazzle, Element::Spectro, 10_u8),
            (NegativeStatusKind::AeroErosion, Element::Aero, 6_u8),
            (NegativeStatusKind::HavocBane, Element::Havoc, 6_u8),
            (NegativeStatusKind::GlacioChafe, Element::Glacio, 10_u8),
            (NegativeStatusKind::ElectroFlare, Element::Electro, 10_u8),
            (NegativeStatusKind::FusionBurst, Element::Fusion, 10_u8),
        ];

        // Level curve anchor points & strict monotonicity
        assert!(approx_eq(negative_status_level_scale(1), 0.05, 1e-12));
        assert!(approx_eq(negative_status_level_scale(50), 0.355, 1e-12));
        assert!(approx_eq(negative_status_level_scale(60), 0.485, 1e-12));
        assert!(approx_eq(negative_status_level_scale(70), 0.635, 1e-12));
        assert!(approx_eq(negative_status_level_scale(80), 0.805, 1e-12));
        assert!(approx_eq(negative_status_level_scale(90), 1.0, 1e-12));
        assert!(approx_eq(negative_status_level_scale(100), 1.0, 1e-12));
        for lvl in 1..90_u8 {
            assert!(negative_status_level_scale(lvl + 1) > negative_status_level_scale(lvl));
        }

        // Havoc Bane DEF reduction: -2% per stack up to -12% at 6 stacks
        assert!(approx_eq(havoc_bane_def_reduction(0), 0.0, 1e-12));
        assert!(approx_eq(havoc_bane_def_reduction(1), 0.02, 1e-12));
        assert!(approx_eq(havoc_bane_def_reduction(3), 0.06, 1e-12));
        assert!(approx_eq(havoc_bane_def_reduction(6), 0.12, 1e-12));
        assert!(approx_eq(havoc_bane_def_reduction(10), 0.12, 1e-12));

        let enemy_lv90 = EnemyProfile::standard(90, 0.10);
        let enemy_high_res = EnemyProfile::standard(90, 0.40);
        let enemy_def_shred = EnemyProfile {
            def_reduction: 0.12,
            ..enemy_lv90
        };

        for (kind, expected_el, expected_max) in all_kinds {
            assert_eq!(kind.element(), expected_el);
            assert_eq!(kind.max_stacks(), expected_max);

            let proc_lv70_s1 =
                calculate_canonical_negative_status_proc(kind, 70, 1, 0.0, &enemy_lv90)
                    .expect("lv70 1 stack");
            let proc_lv90_s1 =
                calculate_canonical_negative_status_proc(kind, 90, 1, 0.0, &enemy_lv90)
                    .expect("lv90 1 stack");
            let proc_lv90_max =
                calculate_canonical_negative_status_proc(kind, 90, expected_max, 0.0, &enemy_lv90)
                    .expect("lv90 max stacks");
            let proc_lv90_overcap = calculate_canonical_negative_status_proc(
                kind,
                90,
                expected_max + 5,
                0.0,
                &enemy_lv90,
            )
            .expect("overcapped stacks clamped");
            let proc_amp =
                calculate_canonical_negative_status_proc(kind, 90, expected_max, 1.0, &enemy_lv90)
                    .expect("with +100% status amp");
            let proc_high_res = calculate_canonical_negative_status_proc(
                kind,
                90,
                expected_max,
                0.0,
                &enemy_high_res,
            )
            .expect("high res");
            let proc_def_shred = calculate_canonical_negative_status_proc(
                kind,
                90,
                expected_max,
                0.0,
                &enemy_def_shred,
            )
            .expect("def shred");

            // Non-crit invariant (no Crit scaling)
            assert!(approx_eq(proc_lv90_max.non_crit, proc_lv90_max.crit, 1e-12));
            assert!(approx_eq(
                proc_lv90_max.non_crit,
                proc_lv90_max.average,
                1e-12
            ));

            // Scales with Level, Stacks (clamped at max_stacks), Status Amp, DEF, and RES
            assert!(proc_lv90_s1.average > proc_lv70_s1.average);
            assert!(proc_lv90_max.average > proc_lv90_s1.average);
            assert!(approx_eq(
                proc_lv90_overcap.average,
                proc_lv90_max.average,
                1e-9
            ));
            assert!(approx_eq(
                proc_amp.average,
                proc_lv90_max.average * 2.0,
                1e-9
            ));
            assert!(proc_high_res.average < proc_lv90_max.average);
            assert!(proc_def_shred.average > proc_lv90_max.average);

            // Exact formula verification for Lv90 max stacks
            let expected_base = negative_status_base_damage_for_stacks(kind, 90, expected_max);
            let expected_dmg = expected_base * (1520.0 / 3032.0) * 0.90;
            assert!(approx_eq(proc_lv90_max.average, expected_dmg, 1e-9));

            // Zero stacks rejected
            assert_eq!(
                calculate_canonical_negative_status_proc(kind, 90, 0, 0.0, &enemy_lv90),
                Err(DomainError::InvalidStacks(0))
            );
        }
    }
}
