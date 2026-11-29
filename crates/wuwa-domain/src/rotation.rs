//! Team rotation evaluator, fair A/B weapon comparator, and expected re-farm DPS gain estimator.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::damage::{
    calculate_direct_hit, calculate_negative_status_tick, DamageResult, DirectHitInput,
    NegativeStatusInput, NegativeStatusKind,
};
use crate::echo::{
    optimize_echoes, Echo, OptimizerConstraints, ScoredLoadout, SubstatKind, SubstatRoll,
};
use crate::error::DomainError;
use crate::model::{DamageKind, EnemyProfile, ResonatorStats, ScalingStat, WeaponStats};
use crate::stats::{
    evaluate_echo_loadout_passives, ActiveBuffs, EchoLoadoutPassiveBreakdown, UnbuffedStatTotals,
};

/// Floating-point tolerance for ER threshold and ToA clearability checks.
const THRESHOLD_EPSILON: f64 = 1e-9;

/// Maximum possible ER bonus contributed by Echo loadout passives
/// (up to two 2p ER Sonata sets = +20% + Fallacy of No Return = +10%).
const MAX_LOADOUT_PASSIVE_ER_BONUS: f64 = 0.30;

/// Floating-point tolerance below which two weapons are considered tied in DPS.
const WEAPON_TIE_EPSILON: f64 = 1e-6;

/// Maximum number of substat lines on a synthetic replacement Echo.
const MAX_REPLACEMENT_SUBSTATS: usize = 5;

/// Configuration for a Negative Status tick within a [`RotationStep`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NegativeStatusStep {
    /// Negative status kind (e.g., Spectro Frazzle or Aero Erosion).
    pub kind: NegativeStatusKind,
    /// Number of active stacks (`>= 1`).
    pub stacks: u32,
    /// Base damage per stack before DMG%, amplification, and enemy mitigation.
    pub base_damage_per_stack: f64,
    /// Status-specific amplification bonus as a decimal.
    pub status_amplification: f64,
    /// Whether this status tick is mitigated by enemy DEF.
    pub affected_by_def: bool,
    /// Whether this status tick can critically strike.
    pub can_crit: bool,
}

/// A single discrete ability or status action in a combat rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotationStep {
    /// ID of the Resonator executing this step.
    pub resonator_id: String,
    /// Human-readable label for this action (e.g., `"Illuminous Epiphany"`).
    pub label: String,
    /// Ability damage classification used for skill-type DMG% bonuses.
    pub damage_kind: DamageKind,
    /// Primary stat scaling this action (ATK, HP, or DEF).
    pub scaling_stat: ScalingStat,
    /// Motion value / skill multiplier per hit as a decimal.
    pub skill_multiplier: f64,
    /// Number of hits (`>= 1`).
    pub hits: u32,
    /// Flat damage bonus per hit added before DMG% and amplification multipliers.
    pub flat_damage_bonus: f64,
    /// Active buffs (e.g., Outro Amplification, Shorekeeper Crit, team ATK%) during this step.
    pub step_buffs: ActiveBuffs,
    /// Optional Negative Status configuration; when `Some`, evaluates via the Negative Status pipeline.
    pub negative_status: Option<NegativeStatusStep>,
}

/// Complete gear and Energy Regen requirement for one team member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamMemberBuild {
    /// Base Resonator statistics.
    pub resonator: ResonatorStats,
    /// Equipped Weapon statistics.
    pub weapon: WeaponStats,
    /// Equipped Echoes.
    pub echoes: Vec<Echo>,
    /// Minimum total Energy Regen required for smooth rotation cycling (e.g., `1.25` for 125%).
    pub min_energy_regen: f64,
}

/// Tower of Adversity (or endgame boss) DPS clearability benchmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToaClearTarget {
    /// Total boss / wave HP pool that must be depleted.
    pub total_hp: f64,
    /// Time limit in seconds to achieve full stars (e.g., `120`).
    pub time_limit_secs: u32,
}

/// Full input specification for evaluating a multi-character team rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamRotationInput {
    /// Display name of the rotation.
    pub name: String,
    /// Total cycle duration of the rotation in seconds (must be `> 0.0`).
    pub target_duration_secs: f64,
    /// Participating team members with their equipped gear.
    pub members: Vec<TeamMemberBuild>,
    /// Ordered sequence of rotation actions.
    pub steps: Vec<RotationStep>,
    /// Target enemy defensive and resistance profile.
    pub enemy: EnemyProfile,
    /// Optional Tower of Adversity clearability target.
    pub toa_target: Option<ToaClearTarget>,
    /// When `true`, automatically evaluates and applies Sonata set bonuses (2p/3p/5p) and
    /// Main-Slot (Slot 1) Echo passives onto each member's rotation steps and ER check.
    #[serde(default)]
    pub apply_loadout_passives: bool,
}

/// Damage and Energy Regen summary for a single Resonator in a team rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberContribution {
    /// Resonator ID.
    pub resonator_id: String,
    /// Total expected average damage contributed across the rotation.
    pub total_damage: f64,
    /// Expected DPS contributed (`total_damage / duration_secs`).
    pub dps: f64,
    /// Percentage share of total team damage (`0.0..=100.0`).
    pub share_pct: f64,
    /// Member's effective Energy Regen (base + weapon + echoes + loadout passive ER when enabled).
    pub energy_regen: f64,
    /// Member's configured minimum Energy Regen threshold.
    pub min_energy_regen: f64,
    /// Automatically evaluated Sonata set bonuses & Main-Slot Echo passive when enabled.
    #[serde(default)]
    pub active_passives: Option<EchoLoadoutPassiveBreakdown>,
}

/// Per-step damage output breakdown across average, crit, and non-crit outcomes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepDamageBreakdown {
    /// Action label from the input step.
    pub label: String,
    /// Executing Resonator ID.
    pub resonator_id: String,
    /// Expected average damage across all hits of this step.
    pub average_damage: f64,
    /// Total critical damage across all hits of this step.
    pub crit_damage: f64,
    /// Total non-critical damage across all hits of this step.
    pub non_crit_damage: f64,
}

/// Alert raised when a team member's total Energy Regen falls short of their threshold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErDeficitAlert {
    /// Resonator ID experiencing the ER deficit.
    pub resonator_id: String,
    /// Member's actual total Energy Regen.
    pub current_er: f64,
    /// Member's required minimum Energy Regen.
    pub required_er: f64,
    /// Shortfall (`required_er - current_er`).
    pub deficit: f64,
}

/// Tower of Adversity clearability assessment comparing team DPS against required DPS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClearabilityVerdict {
    /// Minimum DPS needed to deplete `total_hp` within `time_limit_secs`.
    pub required_dps: f64,
    /// Theoretical team DPS computed from the rotation.
    pub theoretical_dps: f64,
    /// Percentage margin over or under required DPS (`((theoretical - required) / required) * 100`).
    pub margin_pct: f64,
    /// Whether theoretical team DPS meets or exceeds `required_dps`.
    pub is_clearable: bool,
}

/// Complete result of evaluating a team rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotationSummary {
    /// Rotation name from the input.
    pub rotation_name: String,
    /// Cycle duration in seconds.
    pub duration_secs: f64,
    /// Total expected team damage across all steps.
    pub total_damage: f64,
    /// Expected team DPS (`total_damage / duration_secs`).
    pub team_dps: f64,
    /// Per-member damage shares and ER metrics in input member order.
    pub member_contributions: Vec<MemberContribution>,
    /// Per-step damage breakdown in input step order.
    pub step_breakdown: Vec<StepDamageBreakdown>,
    /// Energy Regen deficit alerts for members below `min_energy_regen`.
    pub er_alerts: Vec<ErDeficitAlert>,
    /// Optional Tower of Adversity clearability verdict.
    pub clearability: Option<ClearabilityVerdict>,
}

/// A candidate weapon option for fair A/B comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponOption {
    /// Human-readable label (e.g., `"Signature R1"` or `"Standard 5-Star R1"`).
    pub label: String,
    /// Weapon statistics.
    pub weapon: WeaponStats,
}

/// Optimization and DPS evaluation result for a single weapon option.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponEvaluation {
    /// Display label from the [`WeaponOption`].
    pub label: String,
    /// Weapon ID.
    pub weapon_id: String,
    /// Highest-DPS Echo loadout selected specifically for this weapon.
    pub best_loadout: ScoredLoadout,
    /// Expected rotation DPS with `best_loadout`.
    pub team_dps: f64,
    /// Expected total rotation damage with `best_loadout`.
    pub total_damage: f64,
    /// Remaining ER deficit relative to `min_energy_regen` (`0.0` when met).
    pub er_deficit: f64,
    /// Automatically evaluated Sonata set bonuses & Main-Slot Echo passive when enabled.
    #[serde(default)]
    pub active_passives: Option<EchoLoadoutPassiveBreakdown>,
}

/// Winner classification for a fair A/B weapon comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComparisonWinner {
    /// Option A achieves strictly higher DPS.
    OptionA,
    /// Option B achieves strictly higher DPS.
    OptionB,
    /// Both options are within floating-point tie tolerance (`< 1e-6` DPS).
    Tie,
}

/// Side-by-side result of comparing two weapon options with independent Echo re-optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponComparisonResult {
    /// Evaluation of Option A.
    pub option_a: WeaponEvaluation,
    /// Evaluation of Option B.
    pub option_b: WeaponEvaluation,
    /// Absolute DPS difference (`option_b.team_dps - option_a.team_dps`).
    pub dps_delta: f64,
    /// Percentage DPS difference relative to Option A (`0.0` if Option A DPS is `0.0`).
    pub dps_delta_pct: f64,
    /// Winning weapon option.
    pub winner: ComparisonWinner,
}

/// Expected DPS improvement from re-farming a single equipped Echo slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefarmSlotEstimate {
    /// Zero-based index of the Echo in the input `equipped` slice.
    pub slot_index: usize,
    /// Echo unique ID.
    pub echo_id: String,
    /// Echo species name.
    pub echo_name: String,
    /// Baseline solo rotation DPS with current Echoes.
    pub current_dps: f64,
    /// Projected DPS if this slot is replaced with median desired substat rolls.
    pub median_replacement_dps: f64,
    /// Projected DPS if this slot is replaced with 75th-percentile desired substat rolls.
    pub strong_replacement_dps: f64,
    /// Expected percentage DPS gain for a median replacement.
    pub expected_median_gain_pct: f64,
    /// Expected percentage DPS gain for a 75th-percentile (strong) replacement.
    pub expected_strong_gain_pct: f64,
}

/// Evaluates a full multi-character team rotation, computing per-step damage, member shares,
/// Energy Regen deficit alerts, and optional Tower of Adversity clearability.
pub fn evaluate_team_rotation(input: &TeamRotationInput) -> Result<RotationSummary, DomainError> {
    validate_positive_duration("target_duration_secs", input.target_duration_secs)?;
    if input.members.is_empty() {
        return Err(DomainError::InvalidStat {
            field: "members",
            value: 0.0,
        });
    }
    input.enemy.validate()?;

    if let Some(target) = &input.toa_target {
        if !target.total_hp.is_finite() || target.total_hp <= 0.0 {
            return Err(DomainError::InvalidStat {
                field: "toa_target.total_hp",
                value: target.total_hp,
            });
        }
        if target.time_limit_secs == 0 {
            return Err(DomainError::InvalidStat {
                field: "toa_target.time_limit_secs",
                value: 0.0,
            });
        }
    }

    let mut member_index_by_id: HashMap<&str, usize> = HashMap::with_capacity(input.members.len());
    let mut member_totals: Vec<UnbuffedStatTotals> = Vec::with_capacity(input.members.len());
    let mut member_effective_er: Vec<f64> = Vec::with_capacity(input.members.len());
    let mut member_passives: Vec<Option<EchoLoadoutPassiveBreakdown>> =
        Vec::with_capacity(input.members.len());
    let mut er_alerts: Vec<ErDeficitAlert> = Vec::new();

    for (idx, member) in input.members.iter().enumerate() {
        if member_index_by_id
            .insert(member.resonator.id.as_str(), idx)
            .is_some()
        {
            return Err(DomainError::InvalidStat {
                field: "duplicate_member_resonator_id",
                value: idx as f64,
            });
        }
        if !member.min_energy_regen.is_finite() || member.min_energy_regen < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "min_energy_regen",
                value: member.min_energy_regen,
            });
        }

        let echo_refs: Vec<&Echo> = member.echoes.iter().collect();
        let totals =
            UnbuffedStatTotals::from_loadout(&member.resonator, &member.weapon, &echo_refs)?;

        let passive_breakdown = if input.apply_loadout_passives {
            Some(evaluate_echo_loadout_passives(
                &echo_refs,
                member.resonator.element,
                totals.energy_regen,
                Some(&member.resonator.id),
            ))
        } else {
            None
        };

        let effective_er = totals.energy_regen
            + passive_breakdown
                .as_ref()
                .map_or(0.0, |b| b.combined_buffs.energy_regen);

        if effective_er + THRESHOLD_EPSILON < member.min_energy_regen {
            er_alerts.push(ErDeficitAlert {
                resonator_id: member.resonator.id.clone(),
                current_er: effective_er,
                required_er: member.min_energy_regen,
                deficit: (member.min_energy_regen - effective_er).max(0.0),
            });
        }

        member_totals.push(totals);
        member_effective_er.push(effective_er);
        member_passives.push(passive_breakdown);
    }

    let mut member_damages = vec![0.0_f64; input.members.len()];
    let mut step_breakdown = Vec::with_capacity(input.steps.len());
    let mut total_damage = 0.0_f64;

    for (step_idx, step) in input.steps.iter().enumerate() {
        let Some(&member_idx) = member_index_by_id.get(step.resonator_id.as_str()) else {
            return Err(DomainError::InvalidStat {
                field: "unknown_resonator_id",
                value: step_idx as f64,
            });
        };

        let member = &input.members[member_idx];
        let extra_buffs = member_passives[member_idx]
            .as_ref()
            .map(|breakdown| &breakdown.combined_buffs);
        let step_result = evaluate_step_damage_from_totals(
            member.resonator.level,
            &member_totals[member_idx],
            step,
            extra_buffs,
            &input.enemy,
        )?;

        member_damages[member_idx] += step_result.average;
        total_damage += step_result.average;

        step_breakdown.push(StepDamageBreakdown {
            label: step.label.clone(),
            resonator_id: step.resonator_id.clone(),
            average_damage: step_result.average,
            crit_damage: step_result.crit,
            non_crit_damage: step_result.non_crit,
        });
    }

    let team_dps = total_damage / input.target_duration_secs;
    let member_contributions = input
        .members
        .iter()
        .zip(member_passives)
        .enumerate()
        .map(|(idx, (member, active_passives))| {
            let dmg = member_damages[idx];
            let share_pct = if total_damage > 0.0 {
                (dmg / total_damage) * 100.0
            } else {
                0.0
            };
            MemberContribution {
                resonator_id: member.resonator.id.clone(),
                total_damage: dmg,
                dps: dmg / input.target_duration_secs,
                share_pct,
                energy_regen: member_effective_er[idx],
                min_energy_regen: member.min_energy_regen,
                active_passives,
            }
        })
        .collect();

    let clearability = input.toa_target.as_ref().map(|target| {
        let required_dps = target.total_hp / f64::from(target.time_limit_secs);
        let margin_pct = ((team_dps - required_dps) / required_dps) * 100.0;
        ClearabilityVerdict {
            required_dps,
            theoretical_dps: team_dps,
            margin_pct,
            is_clearable: team_dps + THRESHOLD_EPSILON >= required_dps,
        }
    });

    Ok(RotationSummary {
        rotation_name: input.name.clone(),
        duration_secs: input.target_duration_secs,
        total_damage,
        team_dps,
        member_contributions,
        step_breakdown,
        er_alerts,
        clearability,
    })
}

/// Fair A/B Weapon Comparator that independently re-optimizes Echoes for each weapon using
/// actual rotation DPS as the scoring function (without automatic loadout passives).
#[allow(clippy::too_many_arguments)]
pub fn compare_weapon_options(
    resonator: &ResonatorStats,
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    option_a: &WeaponOption,
    option_b: &WeaponOption,
    steps: &[RotationStep],
    duration_secs: f64,
    enemy: &EnemyProfile,
    min_energy_regen: f64,
) -> Result<WeaponComparisonResult, DomainError> {
    compare_weapon_options_with_passives(
        resonator,
        inventory,
        constraints,
        option_a,
        option_b,
        steps,
        duration_secs,
        enemy,
        min_energy_regen,
        false,
    )
}

/// Fair A/B Weapon Comparator with optional automatic Sonata set bonuses (2p/3p/5p) and
/// Main-Slot (Slot 1) Echo passive scoring.
#[allow(clippy::too_many_arguments)]
pub fn compare_weapon_options_with_passives(
    resonator: &ResonatorStats,
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    option_a: &WeaponOption,
    option_b: &WeaponOption,
    steps: &[RotationStep],
    duration_secs: f64,
    enemy: &EnemyProfile,
    min_energy_regen: f64,
    apply_loadout_passives: bool,
) -> Result<WeaponComparisonResult, DomainError> {
    validate_positive_duration("duration_secs", duration_secs)?;
    if !min_energy_regen.is_finite() || min_energy_regen < 0.0 {
        return Err(DomainError::InvalidStat {
            field: "min_energy_regen",
            value: min_energy_regen,
        });
    }
    if !constraints.min_energy_regen_bonus.is_finite() || constraints.min_energy_regen_bonus < 0.0 {
        return Err(DomainError::InvalidStat {
            field: "min_energy_regen_bonus",
            value: constraints.min_energy_regen_bonus,
        });
    }
    enemy.validate()?;

    let eval_a = evaluate_weapon_option(
        resonator,
        inventory,
        constraints,
        option_a,
        steps,
        duration_secs,
        enemy,
        min_energy_regen,
        apply_loadout_passives,
    )?;
    let eval_b = evaluate_weapon_option(
        resonator,
        inventory,
        constraints,
        option_b,
        steps,
        duration_secs,
        enemy,
        min_energy_regen,
        apply_loadout_passives,
    )?;

    let dps_delta = eval_b.team_dps - eval_a.team_dps;
    let dps_delta_pct = if eval_a.team_dps > 0.0 {
        (dps_delta / eval_a.team_dps) * 100.0
    } else {
        0.0
    };
    let winner = if dps_delta.abs() < WEAPON_TIE_EPSILON {
        ComparisonWinner::Tie
    } else if dps_delta > 0.0 {
        ComparisonWinner::OptionB
    } else {
        ComparisonWinner::OptionA
    };

    Ok(WeaponComparisonResult {
        option_a: eval_a,
        option_b: eval_b,
        dps_delta,
        dps_delta_pct,
        winner,
    })
}

/// Estimates expected solo rotation DPS gain from re-farming each equipped Echo slot,
/// comparing current performance against median and 75th-percentile synthetic replacements.
///
/// Results are sorted descending by `expected_strong_gain_pct` (highest farm priority first).
pub fn estimate_refarm_gains(
    resonator: &ResonatorStats,
    weapon: &WeaponStats,
    equipped: &[Echo],
    desired_substats: &[SubstatKind],
    steps: &[RotationStep],
    duration_secs: f64,
    enemy: &EnemyProfile,
) -> Result<Vec<RefarmSlotEstimate>, DomainError> {
    validate_positive_duration("duration_secs", duration_secs)?;
    enemy.validate()?;

    let equipped_refs: Vec<&Echo> = equipped.iter().collect();
    let current_damage =
        evaluate_solo_rotation_damage(resonator, weapon, &equipped_refs, None, steps, enemy)?;
    let current_dps = current_damage / duration_secs;

    if equipped.is_empty() {
        return Ok(Vec::new());
    }

    let mut seen_substats: HashSet<SubstatKind> = HashSet::with_capacity(MAX_REPLACEMENT_SUBSTATS);
    let mut unique_desired: Vec<SubstatKind> = Vec::with_capacity(MAX_REPLACEMENT_SUBSTATS);
    for &kind in desired_substats {
        if seen_substats.insert(kind) {
            unique_desired.push(kind);
            if unique_desired.len() == MAX_REPLACEMENT_SUBSTATS {
                break;
            }
        }
    }

    let median_substats: Vec<SubstatRoll> = unique_desired
        .iter()
        .map(|&kind| SubstatRoll {
            kind,
            value: kind.roll_bounds().median,
        })
        .collect();

    let strong_substats: Vec<SubstatRoll> = unique_desired
        .iter()
        .map(|&kind| {
            let bounds = kind.roll_bounds();
            SubstatRoll {
                kind,
                value: bounds.min + 0.75 * (bounds.max - bounds.min),
            }
        })
        .collect();

    let mut estimates = Vec::with_capacity(equipped.len());

    for (slot_index, original) in equipped.iter().enumerate() {
        let mut median_echo = original.clone();
        median_echo.substats.clone_from(&median_substats);

        let mut strong_echo = original.clone();
        strong_echo.substats.clone_from(&strong_substats);

        let median_loadout: Vec<&Echo> = equipped
            .iter()
            .enumerate()
            .map(|(i, echo)| if i == slot_index { &median_echo } else { echo })
            .collect();
        let strong_loadout: Vec<&Echo> = equipped
            .iter()
            .enumerate()
            .map(|(i, echo)| if i == slot_index { &strong_echo } else { echo })
            .collect();

        let median_replacement_dps =
            evaluate_solo_rotation_damage(resonator, weapon, &median_loadout, None, steps, enemy)?
                / duration_secs;
        let strong_replacement_dps =
            evaluate_solo_rotation_damage(resonator, weapon, &strong_loadout, None, steps, enemy)?
                / duration_secs;

        let expected_median_gain_pct = if current_dps > 0.0 {
            ((median_replacement_dps - current_dps) / current_dps) * 100.0
        } else {
            0.0
        };
        let expected_strong_gain_pct = if current_dps > 0.0 {
            ((strong_replacement_dps - current_dps) / current_dps) * 100.0
        } else {
            0.0
        };

        estimates.push(RefarmSlotEstimate {
            slot_index,
            echo_id: original.id.clone(),
            echo_name: original.name.clone(),
            current_dps,
            median_replacement_dps,
            strong_replacement_dps,
            expected_median_gain_pct,
            expected_strong_gain_pct,
        });
    }

    estimates.sort_by(|a, b| {
        b.expected_strong_gain_pct
            .total_cmp(&a.expected_strong_gain_pct)
            .then_with(|| {
                b.expected_median_gain_pct
                    .total_cmp(&a.expected_median_gain_pct)
            })
            .then_with(|| a.slot_index.cmp(&b.slot_index))
    });

    Ok(estimates)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_weapon_option(
    resonator: &ResonatorStats,
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    option: &WeaponOption,
    steps: &[RotationStep],
    duration_secs: f64,
    enemy: &EnemyProfile,
    min_energy_regen: f64,
    apply_loadout_passives: bool,
) -> Result<WeaponEvaluation, DomainError> {
    // Upfront validation of resonator, weapon, and all rotation steps before optimizer search.
    evaluate_solo_rotation_damage(resonator, &option.weapon, &[], None, steps, enemy)?;

    let score_base = |echoes: &[&Echo]| -> f64 {
        let totals = UnbuffedStatTotals::from_loadout_unchecked(resonator, &option.weapon, echoes);
        let extra = if apply_loadout_passives {
            Some(
                evaluate_echo_loadout_passives(
                    echoes,
                    resonator.element,
                    totals.energy_regen,
                    Some(&resonator.id),
                )
                .combined_buffs,
            )
        } else {
            None
        };
        evaluate_solo_rotation_damage_unchecked(
            resonator.level,
            &totals,
            extra.as_ref(),
            steps,
            enemy,
        )
        .map(|damage| damage / duration_secs)
        .unwrap_or(0.0)
    };

    let required_echo_er =
        (min_energy_regen - resonator.base_energy_regen - option.weapon.energy_regen).max(0.0);

    let loadouts = if apply_loadout_passives && required_echo_er > THRESHOLD_EPSILON {
        // Allow passive ER from Sonata sets / Main-Slot Echoes to help meet `min_energy_regen`,
        // while rejecting loadouts whose post-passive total ER still falls short.
        let mut er_aware_constraints = constraints.clone();
        let relaxed_echo_er = (required_echo_er - MAX_LOADOUT_PASSIVE_ER_BONUS).max(0.0);
        er_aware_constraints.min_energy_regen_bonus = constraints
            .min_energy_regen_bonus
            .max(relaxed_echo_er);

        let strict_er_score_fn = |echoes: &[&Echo]| -> f64 {
            let totals =
                UnbuffedStatTotals::from_loadout_unchecked(resonator, &option.weapon, echoes);
            let breakdown = evaluate_echo_loadout_passives(
                echoes,
                resonator.element,
                totals.energy_regen,
                Some(&resonator.id),
            );
            let effective_er = totals.energy_regen + breakdown.combined_buffs.energy_regen;
            if effective_er + THRESHOLD_EPSILON < min_energy_regen {
                return f64::NEG_INFINITY;
            }
            evaluate_solo_rotation_damage_unchecked(
                resonator.level,
                &totals,
                Some(&breakdown.combined_buffs),
                steps,
                enemy,
            )
            .map(|damage| damage / duration_secs)
            .unwrap_or(0.0)
        };

        match optimize_echoes(inventory, &er_aware_constraints, strict_er_score_fn) {
            Ok(results) => results,
            Err(DomainError::NoValidLoadout) => {
                optimize_echoes(inventory, constraints, score_base)?
            }
            Err(err) => return Err(err),
        }
    } else {
        let mut er_aware_constraints = constraints.clone();
        er_aware_constraints.min_energy_regen_bonus = constraints
            .min_energy_regen_bonus
            .max(required_echo_er);

        match optimize_echoes(inventory, &er_aware_constraints, score_base) {
            Ok(results) => results,
            Err(DomainError::NoValidLoadout)
                if er_aware_constraints.min_energy_regen_bonus
                    > constraints.min_energy_regen_bonus + THRESHOLD_EPSILON =>
            {
                optimize_echoes(inventory, constraints, score_base)?
            }
            Err(err) => return Err(err),
        }
    };

    let best_loadout = loadouts
        .into_iter()
        .next()
        .ok_or(DomainError::NoValidLoadout)?;

    let echo_by_id: HashMap<&str, &Echo> = inventory.iter().map(|e| (e.id.as_str(), e)).collect();
    let selected_echoes: Vec<&Echo> = best_loadout
        .echo_ids
        .iter()
        .filter_map(|id| echo_by_id.get(id.as_str()).copied())
        .collect();

    let unbuffed_er = resonator.base_energy_regen
        + option.weapon.energy_regen
        + best_loadout.total_energy_regen_bonus;
    let active_passives = if apply_loadout_passives {
        Some(evaluate_echo_loadout_passives(
            &selected_echoes,
            resonator.element,
            unbuffed_er,
            Some(&resonator.id),
        ))
    } else {
        None
    };

    let extra_buffs = active_passives
        .as_ref()
        .map(|breakdown| &breakdown.combined_buffs);
    let total_damage = evaluate_solo_rotation_damage(
        resonator,
        &option.weapon,
        &selected_echoes,
        extra_buffs,
        steps,
        enemy,
    )?;
    let team_dps = total_damage / duration_secs;

    let total_er = unbuffed_er
        + active_passives
            .as_ref()
            .map_or(0.0, |b| b.combined_buffs.energy_regen);
    let er_deficit = if total_er + THRESHOLD_EPSILON < min_energy_regen {
        (min_energy_regen - total_er).max(0.0)
    } else {
        0.0
    };

    Ok(WeaponEvaluation {
        label: option.label.clone(),
        weapon_id: option.weapon.id.clone(),
        best_loadout,
        team_dps,
        total_damage,
        er_deficit,
        active_passives,
    })
}

fn evaluate_solo_rotation_damage(
    resonator: &ResonatorStats,
    weapon: &WeaponStats,
    echoes: &[&Echo],
    extra_buffs: Option<&ActiveBuffs>,
    steps: &[RotationStep],
    enemy: &EnemyProfile,
) -> Result<f64, DomainError> {
    // Validate resonator, weapon, and echoes once upfront (even if `steps` is empty).
    let totals = UnbuffedStatTotals::from_loadout(resonator, weapon, echoes)?;

    let mut total_damage = 0.0_f64;
    for (step_idx, step) in steps.iter().enumerate() {
        if step.resonator_id != resonator.id {
            return Err(DomainError::InvalidStat {
                field: "unknown_resonator_id",
                value: step_idx as f64,
            });
        }
        let result =
            evaluate_step_damage_from_totals(resonator.level, &totals, step, extra_buffs, enemy)?;
        total_damage += result.average;
    }
    Ok(total_damage)
}

fn evaluate_solo_rotation_damage_unchecked(
    resonator_level: u8,
    totals: &UnbuffedStatTotals,
    extra_buffs: Option<&ActiveBuffs>,
    steps: &[RotationStep],
    enemy: &EnemyProfile,
) -> Result<f64, DomainError> {
    let mut total_damage = 0.0_f64;
    for step in steps {
        let stats = if let Some(extra) = extra_buffs {
            let mut merged = step.step_buffs.clone();
            merged.merge_add(extra);
            totals.with_buffs(&merged)
        } else {
            totals.with_buffs(&step.step_buffs)
        };
        let result = evaluate_step_damage_with_stats(resonator_level, &stats, step, enemy)?;
        total_damage += result.average;
    }
    Ok(total_damage)
}

fn evaluate_step_damage_from_totals(
    resonator_level: u8,
    totals: &UnbuffedStatTotals,
    step: &RotationStep,
    extra_buffs: Option<&ActiveBuffs>,
    enemy: &EnemyProfile,
) -> Result<DamageResult, DomainError> {
    if step.hits == 0 {
        return Err(DomainError::InvalidStat {
            field: "hits",
            value: 0.0,
        });
    }

    let stats = if let Some(extra) = extra_buffs {
        step.step_buffs.validate()?;
        let mut merged = step.step_buffs.clone();
        merged.merge_add(extra);
        totals.try_with_buffs(&merged)?
    } else {
        totals.try_with_buffs(&step.step_buffs)?
    };
    evaluate_step_damage_with_stats(resonator_level, &stats, step, enemy)
}

fn evaluate_step_damage_with_stats(
    resonator_level: u8,
    stats: &crate::stats::AggregatedStats,
    step: &RotationStep,
    enemy: &EnemyProfile,
) -> Result<DamageResult, DomainError> {
    let mut step_enemy = *enemy;
    step_enemy.def_ignore += stats.def_ignore;
    step_enemy.resistance_shred += stats.res_shred;

    let per_hit = if let Some(status) = &step.negative_status {
        let status_input = NegativeStatusInput {
            kind: status.kind,
            applicator_level: resonator_level,
            stacks: status.stacks,
            base_damage_per_stack: status.base_damage_per_stack,
            elemental_dmg_bonus: stats.elemental_dmg_bonus,
            status_amplification: status.status_amplification + stats.amplification_bonus,
            affected_by_def: status.affected_by_def,
            can_crit: status.can_crit,
            crit_rate: stats.crit_rate,
            crit_dmg_multiplier: stats.crit_dmg_multiplier,
            enemy: step_enemy,
        };
        calculate_negative_status_tick(&status_input)?
    } else {
        let direct_input = DirectHitInput {
            attacker_level: resonator_level,
            total_scaling_stat: stats.scaling_stat_value(step.scaling_stat),
            skill_multiplier: step.skill_multiplier,
            flat_damage_bonus: step.flat_damage_bonus,
            elemental_dmg_bonus: stats.elemental_dmg_bonus,
            skill_type_dmg_bonus: stats.skill_type_dmg_bonus(step.damage_kind),
            amplification_bonus: stats.amplification_bonus,
            crit_rate: stats.crit_rate,
            crit_dmg_multiplier: stats.crit_dmg_multiplier,
            enemy: step_enemy,
        };
        calculate_direct_hit(&direct_input)?
    };

    let hits = f64::from(step.hits);
    Ok(DamageResult {
        non_crit: per_hit.non_crit * hits,
        crit: per_hit.crit * hits,
        average: per_hit.average * hits,
    })
}

fn validate_positive_duration(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{EchoCost, MainStatKind};
    use crate::model::Element;

    fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn jinhsi() -> ResonatorStats {
        ResonatorStats {
            id: "jinhsi".to_string(),
            name: "Jinhsi".to_string(),
            element: Element::Spectro,
            level: 90,
            base_atk: 412.0,
            base_hp: 10825.0,
            base_def: 1258.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        }
    }

    fn zhezhi() -> ResonatorStats {
        ResonatorStats {
            id: "zhezhi".to_string(),
            name: "Zhezhi".to_string(),
            element: Element::Glacio,
            level: 90,
            base_atk: 375.0,
            base_hp: 12250.0,
            base_def: 1197.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        }
    }

    fn verina() -> ResonatorStats {
        ResonatorStats {
            id: "verina".to_string(),
            name: "Verina".to_string(),
            element: Element::Spectro,
            level: 90,
            base_atk: 337.0,
            base_hp: 14237.0,
            base_def: 1100.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        }
    }

    fn weapon_crit_rate() -> WeaponStats {
        WeaponStats {
            id: "wpn_cr".to_string(),
            name: "Ages of Harvest".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            crit_rate: 0.243,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        }
    }

    fn weapon_crit_dmg() -> WeaponStats {
        WeaponStats {
            id: "wpn_cd".to_string(),
            name: "Verdant Summit".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            crit_rate: 0.0,
            crit_dmg: 0.486,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        }
    }

    fn make_echo(
        id: &str,
        name: &str,
        cost: EchoCost,
        sonata_set: &str,
        main_stat_kind: MainStatKind,
        main_stat_value: f64,
        substats: Vec<(SubstatKind, f64)>,
    ) -> Echo {
        Echo {
            id: id.to_string(),
            name: name.to_string(),
            cost,
            sonata_set: sonata_set.to_string(),
            main_stat_kind,
            main_stat_value,
            substats: substats
                .into_iter()
                .map(|(kind, value)| SubstatRoll { kind, value })
                .collect(),
            locked_by_resonator: None,
        }
    }

    #[test]
    fn full_three_character_team_rotation_buffs_shares_er_alert_and_toa_verdicts() {
        let jinhsi_echoes = vec![
            make_echo(
                "j4",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![
                    (SubstatKind::CritRate, 0.095),
                    (SubstatKind::CritDmg, 0.18),
                    (SubstatKind::SkillDmgPct, 0.10),
                    (SubstatKind::EnergyRegen, 0.12),
                ],
            ),
            make_echo(
                "j3",
                "Aix",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    (SubstatKind::CritRate, 0.09),
                    (SubstatKind::AtkPct, 0.10),
                    (SubstatKind::EnergyRegen, 0.10),
                ],
            ),
        ];

        let zhezhi_echoes = vec![make_echo(
            "z4",
            "Lampylumen",
            EchoCost::Cost4,
            "Empyrean Anthem",
            MainStatKind::CritRate,
            0.22,
            vec![
                (SubstatKind::CritDmg, 0.18),
                (SubstatKind::EnergyRegen, 0.10),
            ],
        )];

        let verina_echoes = vec![make_echo(
            "v3",
            "Bell-Borne",
            EchoCost::Cost3,
            "Rejuvenating Glow",
            MainStatKind::EnergyRegen,
            0.32,
            vec![(SubstatKind::EnergyRegen, 0.12)],
        )];

        let team_members = vec![
            TeamMemberBuild {
                resonator: jinhsi(),
                weapon: weapon_crit_rate(),
                echoes: jinhsi_echoes,
                min_energy_regen: 1.20, // Has 1.22 -> OK
            },
            TeamMemberBuild {
                resonator: zhezhi(),
                weapon: WeaponStats {
                    id: "rime_draped".to_string(),
                    name: "Rime-Draped Sprouts".to_string(),
                    base_atk: 500.0,
                    atk_pct: 0.12,
                    crit_rate: 0.0,
                    crit_dmg: 0.72,
                    energy_regen: 0.0,
                    dmg_bonus: 0.0,
                },
                echoes: zhezhi_echoes,
                min_energy_regen: 1.30, // Has 1.10 -> 0.20 deficit alert!
            },
            TeamMemberBuild {
                resonator: verina(),
                weapon: WeaponStats {
                    id: "variation".to_string(),
                    name: "Variation".to_string(),
                    base_atk: 337.0,
                    atk_pct: 0.0,
                    crit_rate: 0.0,
                    crit_dmg: 0.0,
                    energy_regen: 0.518,
                    dmg_bonus: 0.0,
                },
                echoes: verina_echoes,
                min_energy_regen: 1.80, // Has 1.958 -> OK
            },
        ];

        let steps = vec![
            RotationStep {
                resonator_id: "verina".to_string(),
                label: "Verina Liberation".to_string(),
                damage_kind: DamageKind::Liberation,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 1.50,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
            RotationStep {
                resonator_id: "zhezhi".to_string(),
                label: "Zhezhi Coordinated".to_string(),
                damage_kind: DamageKind::Coordinated,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 0.65,
                hits: 10,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs {
                    atk_pct: 0.20, // Verina team ATK buff
                    amplification_bonus: 0.15,
                    ..ActiveBuffs::default()
                },
                negative_status: None,
            },
            RotationStep {
                resonator_id: "jinhsi".to_string(),
                label: "Jinhsi Illuminous Epiphany".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 18.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs {
                    atk_pct: 0.20,             // Verina ATK%
                    amplification_bonus: 0.40, // Zhezhi Outro Skill Amp + Verina Outro Amp
                    ..ActiveBuffs::default()
                },
                negative_status: None,
            },
            RotationStep {
                resonator_id: "jinhsi".to_string(),
                label: "Spectro Frazzle Proc".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 0.0,
                hits: 2,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: Some(NegativeStatusStep {
                    kind: NegativeStatusKind::SpectroFrazzle,
                    stacks: 5,
                    base_damage_per_stack: 300.0,
                    status_amplification: 0.50,
                    affected_by_def: false,
                    can_crit: false,
                }),
            },
        ];

        let clearable_input = TeamRotationInput {
            name: "Jinhsi Hypercarry 25s".to_string(),
            target_duration_secs: 25.0,
            members: team_members.clone(),
            steps: steps.clone(),
            enemy: EnemyProfile::standard(100, 0.10),
            toa_target: Some(ToaClearTarget {
                total_hp: 150_000.0,
                time_limit_secs: 120,
            }),
            apply_loadout_passives: false,
        };

        let summary = evaluate_team_rotation(&clearable_input).expect("valid team rotation");
        assert_eq!(summary.rotation_name, "Jinhsi Hypercarry 25s");
        assert_eq!(summary.step_breakdown.len(), 4);
        assert_eq!(summary.member_contributions.len(), 3);
        assert!(summary.total_damage > 0.0);
        assert!(approx_eq(summary.team_dps, summary.total_damage / 25.0, 1e-9));

        // Share percentages sum to 100%
        let share_sum: f64 = summary.member_contributions.iter().map(|m| m.share_pct).sum();
        assert!(approx_eq(share_sum, 100.0, 1e-9));

        // Jinhsi is the primary carry
        assert!(summary.member_contributions[0].share_pct > summary.member_contributions[1].share_pct);
        assert!(summary.member_contributions[1].share_pct > summary.member_contributions[2].share_pct);

        // Exactly Zhezhi triggers ER deficit alert (1.10 vs 1.30 => 0.20 deficit)
        assert_eq!(summary.er_alerts.len(), 1);
        assert_eq!(summary.er_alerts[0].resonator_id, "zhezhi");
        assert!(approx_eq(summary.er_alerts[0].current_er, 1.10, 1e-9));
        assert!(approx_eq(summary.er_alerts[0].required_er, 1.30, 1e-9));
        assert!(approx_eq(summary.er_alerts[0].deficit, 0.20, 1e-9));

        // Clearable verdict
        let verdict = summary.clearability.expect("toa target set");
        assert!(verdict.is_clearable);
        assert!(verdict.margin_pct > 0.0);
        assert!(approx_eq(verdict.required_dps, 150_000.0 / 120.0, 1e-9));

        // Build-gap verdict (huge HP pool)
        let build_gap_input = TeamRotationInput {
            toa_target: Some(ToaClearTarget {
                total_hp: 50_000_000.0,
                time_limit_secs: 120,
            }),
            ..clearable_input
        };
        let gap_summary = evaluate_team_rotation(&build_gap_input).expect("valid");
        let gap_verdict = gap_summary.clearability.expect("toa target set");
        assert!(!gap_verdict.is_clearable);
        assert!(gap_verdict.margin_pct < 0.0);
    }

    #[test]
    fn rotation_rejects_invalid_duration_members_steps_and_toa_target() {
        let base_member = TeamMemberBuild {
            resonator: jinhsi(),
            weapon: weapon_crit_rate(),
            echoes: vec![],
            min_energy_regen: 1.0,
        };
        let base_step = RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Skill".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 5.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        };

        // Zero duration
        let bad_dur = TeamRotationInput {
            name: "Bad".to_string(),
            target_duration_secs: 0.0,
            members: vec![base_member.clone()],
            steps: vec![base_step.clone()],
            enemy: EnemyProfile::standard(90, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
        };
        assert!(matches!(
            evaluate_team_rotation(&bad_dur),
            Err(DomainError::InvalidStat {
                field: "target_duration_secs",
                ..
            })
        ));

        // Duplicate resonator ID
        let dup_members = TeamRotationInput {
            name: "Dup".to_string(),
            target_duration_secs: 20.0,
            members: vec![base_member.clone(), base_member.clone()],
            steps: vec![base_step.clone()],
            enemy: EnemyProfile::standard(90, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
        };
        assert!(matches!(
            evaluate_team_rotation(&dup_members),
            Err(DomainError::InvalidStat {
                field: "duplicate_member_resonator_id",
                ..
            })
        ));

        // Unknown resonator in step
        let mut unknown_step = base_step.clone();
        unknown_step.resonator_id = "ghost".to_string();
        let bad_step_ref = TeamRotationInput {
            name: "Ghost".to_string(),
            target_duration_secs: 20.0,
            members: vec![base_member.clone()],
            steps: vec![unknown_step],
            enemy: EnemyProfile::standard(90, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
        };
        assert!(matches!(
            evaluate_team_rotation(&bad_step_ref),
            Err(DomainError::InvalidStat {
                field: "unknown_resonator_id",
                ..
            })
        ));

        // Zero hits
        let mut zero_hits = base_step;
        zero_hits.hits = 0;
        let bad_hits = TeamRotationInput {
            name: "ZeroHits".to_string(),
            target_duration_secs: 20.0,
            members: vec![base_member],
            steps: vec![zero_hits],
            enemy: EnemyProfile::standard(90, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
        };
        assert!(matches!(
            evaluate_team_rotation(&bad_hits),
            Err(DomainError::InvalidStat { field: "hits", .. })
        ));
    }

    #[test]
    fn fair_ab_weapon_comparator_auto_selects_complementary_crit_cost4_echoes() {
        let resonator = jinhsi();

        // Inventory with two Cost-4 echoes (one Crit DMG, one Crit Rate) plus matching 3-3-1-1 pieces.
        // All substats are balanced so Crit Rate weapon prefers Crit DMG Cost-4,
        // and Crit DMG weapon prefers Crit Rate Cost-4 to optimize the 1:2 crit ratio!
        let inventory = vec![
            make_echo(
                "c4_cd",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
            make_echo(
                "c4_cr",
                "Mourning Aix",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritRate,
                0.22,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
            make_echo(
                "c3_a",
                "Rocksteady Guardian",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
            make_echo(
                "c3_b",
                "Cyan-Feathered Heron",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
            make_echo(
                "c1_a",
                "Zig Zag",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
            make_echo(
                "c1_b",
                "Whiff Whaff",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    (SubstatKind::CritRate, 0.084),
                    (SubstatKind::CritDmg, 0.168),
                ],
            ),
        ];

        // Weapon A: high Crit Rate (+36%) -> with 5% base + 42% substats = 83% CR; needs Crit DMG Cost-4!
        let option_a = WeaponOption {
            label: "High Crit Rate Broadblade".to_string(),
            weapon: WeaponStats {
                id: "wpn_high_cr".to_string(),
                name: "High CR".to_string(),
                base_atk: 588.0,
                atk_pct: 0.12,
                crit_rate: 0.36,
                crit_dmg: 0.0,
                energy_regen: 0.0,
                dmg_bonus: 0.12,
            },
        };

        // Weapon B: high Crit DMG (+72%) -> with 5% base + 42% substats = 47% CR, 306% CD; needs Crit Rate Cost-4!
        let option_b = WeaponOption {
            label: "High Crit DMG Broadblade".to_string(),
            weapon: WeaponStats {
                id: "wpn_high_cd".to_string(),
                name: "High CD".to_string(),
                base_atk: 588.0,
                atk_pct: 0.12,
                crit_rate: 0.0,
                crit_dmg: 0.72,
                energy_regen: 0.0,
                dmg_bonus: 0.12,
            },
        };

        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Nuke".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 15.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.0,
            resonator_id: Some("jinhsi".to_string()),
            top_n: 3,
            ..OptimizerConstraints::default()
        };

        let comparison = compare_weapon_options(
            &resonator,
            &inventory,
            &constraints,
            &option_a,
            &option_b,
            &steps,
            20.0,
            &EnemyProfile::standard(90, 0.10),
            1.00,
        )
        .expect("valid comparison");

        // Weapon A (Crit Rate) MUST pick Crit DMG Cost-4 (`c4_cd`)
        assert!(
            comparison.option_a.best_loadout.echo_ids.contains(&"c4_cd".to_string()),
            "expected CR weapon to pick CD Cost-4, got {:?}",
            comparison.option_a.best_loadout.echo_ids
        );
        // Weapon B (Crit DMG) MUST pick Crit Rate Cost-4 (`c4_cr`)
        assert!(
            comparison.option_b.best_loadout.echo_ids.contains(&"c4_cr".to_string()),
            "expected CD weapon to pick CR Cost-4, got {:?}",
            comparison.option_b.best_loadout.echo_ids
        );

        assert!(approx_eq(
            comparison.dps_delta,
            comparison.option_b.team_dps - comparison.option_a.team_dps,
            1e-9
        ));
        assert_eq!(comparison.option_a.er_deficit, 0.0);
        assert_eq!(comparison.option_b.er_deficit, 0.0);

        // Comparing identical weapons yields Tie
        let tie_cmp = compare_weapon_options(
            &resonator,
            &inventory,
            &constraints,
            &option_a,
            &option_a,
            &steps,
            20.0,
            &EnemyProfile::standard(90, 0.10),
            1.00,
        )
        .expect("valid tie");
        assert_eq!(tie_cmp.winner, ComparisonWinner::Tie);
        assert!(tie_cmp.dps_delta.abs() < 1e-9);
    }

    #[test]
    fn refarm_gain_estimator_ranks_weakest_echo_slot_highest_priority() {
        let resonator = jinhsi();
        let weapon = weapon_crit_rate();

        // Slot 0: Strong double-crit + ATK% + Skill% piece
        let strong_slot = make_echo(
            "slot_0_strong",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![
                (SubstatKind::CritRate, 0.105),
                (SubstatKind::CritDmg, 0.210),
                (SubstatKind::AtkPct, 0.116),
                (SubstatKind::SkillDmgPct, 0.116),
            ],
        );

        // Slot 1: Mediocre piece (single low Crit Rate roll)
        let medium_slot = make_echo(
            "slot_1_med",
            "Aix",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![
                (SubstatKind::CritRate, 0.063),
                (SubstatKind::FlatHp, 320.0),
                (SubstatKind::DefPct, 0.081),
            ],
        );

        // Slot 2: Complete dead-roll piece (no offensive substats at all!)
        let weakest_slot = make_echo(
            "slot_2_weak",
            "Zig Zag",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![
                (SubstatKind::FlatHp, 350.0),
                (SubstatKind::FlatDef, 40.0),
                (SubstatKind::DefPct, 0.09),
            ],
        );

        let equipped = vec![strong_slot, medium_slot, weakest_slot];
        let desired = vec![
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::SkillDmgPct,
        ];
        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Skill".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 12.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let estimates = estimate_refarm_gains(
            &resonator,
            &weapon,
            &equipped,
            &desired,
            &steps,
            20.0,
            &EnemyProfile::standard(90, 0.10),
        )
        .expect("valid refarm estimates");

        assert_eq!(estimates.len(), 3);
        // Weakest slot (slot 2) MUST be ranked first with largest positive DPS gain
        assert_eq!(estimates[0].slot_index, 2);
        assert_eq!(estimates[0].echo_id, "slot_2_weak");
        assert!(estimates[0].expected_strong_gain_pct > estimates[1].expected_strong_gain_pct);
        assert!(estimates[0].expected_median_gain_pct > 0.0);
        assert!(estimates[0].strong_replacement_dps > estimates[0].median_replacement_dps);

        // Medium slot (slot 1) ranked second
        assert_eq!(estimates[1].slot_index, 1);
        assert_eq!(estimates[1].echo_id, "slot_1_med");

        // Near-perfect slot (slot 0) ranked last (already exceeds 75th percentile => negative gain)
        assert_eq!(estimates[2].slot_index, 0);
        assert_eq!(estimates[2].echo_id, "slot_0_strong");
        assert!(estimates[2].expected_strong_gain_pct < 0.0);
    }

    #[test]
    fn weapon_comparator_reports_er_deficit_when_inventory_cannot_meet_threshold() {
        let resonator = jinhsi();
        let inventory = vec![make_echo(
            "e1",
            "Zig Zag",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![(SubstatKind::CritRate, 0.084)],
        )];

        let opt_a = WeaponOption {
            label: "No ER".to_string(),
            weapon: weapon_crit_rate(),
        };
        let opt_b = WeaponOption {
            label: "With ER".to_string(),
            weapon: WeaponStats {
                energy_regen: 0.30,
                ..weapon_crit_dmg()
            },
        };
        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Hit".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 5.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let res = compare_weapon_options(
            &resonator,
            &inventory,
            &OptimizerConstraints::default(),
            &opt_a,
            &opt_b,
            &steps,
            10.0,
            &EnemyProfile::standard(90, 0.10),
            1.25,
        )
        .expect("should fallback and report ER deficit");

        assert!(approx_eq(res.option_a.er_deficit, 0.25, 1e-9));
        assert_eq!(res.option_b.er_deficit, 0.0);
    }

    #[test]
    fn rotation_step_buffs_apply_def_ignore_and_res_shred_and_handles_empty_steps() {
        let member = TeamMemberBuild {
            resonator: jinhsi(),
            weapon: weapon_crit_rate(),
            echoes: vec![],
            min_energy_regen: 1.0,
        };
        let enemy = EnemyProfile::standard(100, 0.10);

        let plain_step = RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Plain".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 10.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        };
        let shredded_step = RotationStep {
            label: "Shredded".to_string(),
            step_buffs: ActiveBuffs {
                def_ignore: 0.20,
                res_shred: 0.15,
                ..ActiveBuffs::default()
            },
            ..plain_step.clone()
        };

        let summary = evaluate_team_rotation(&TeamRotationInput {
            name: "Shred test".to_string(),
            target_duration_secs: 10.0,
            members: vec![member.clone()],
            steps: vec![plain_step, shredded_step],
            enemy,
            toa_target: None,
            apply_loadout_passives: false,
        })
        .expect("valid");

        assert!(
            summary.step_breakdown[1].average_damage > summary.step_breakdown[0].average_damage
        );

        // Empty steps yield 0 damage and 0% share without NaN
        let empty = evaluate_team_rotation(&TeamRotationInput {
            name: "Empty".to_string(),
            target_duration_secs: 10.0,
            members: vec![member],
            steps: vec![],
            enemy,
            toa_target: Some(ToaClearTarget {
                total_hp: 100_000.0,
                time_limit_secs: 60,
            }),
            apply_loadout_passives: false,
        })
        .expect("valid empty steps");
        assert_eq!(empty.total_damage, 0.0);
        assert_eq!(empty.member_contributions[0].share_pct, 0.0);
        assert!(!empty.clearability.expect("toa").is_clearable);
    }

    #[test]
    fn weapon_comparator_balances_er_requirement_fairly_between_er_and_dps_weapons() {
        let resonator = jinhsi();
        let inventory = vec![
            make_echo(
                "c3_dmg",
                "Aix",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![(SubstatKind::CritRate, 0.09)],
            ),
            make_echo(
                "c3_er",
                "Heron",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::EnergyRegen,
                0.32,
                vec![(SubstatKind::CritRate, 0.09)],
            ),
        ];

        let opt_er_weapon = WeaponOption {
            label: "ER Weapon".to_string(),
            weapon: WeaponStats {
                id: "wpn_er".to_string(),
                name: "ER Blade".to_string(),
                base_atk: 500.0,
                atk_pct: 0.0,
                crit_rate: 0.0,
                crit_dmg: 0.0,
                energy_regen: 0.35,
                dmg_bonus: 0.0,
            },
        };
        let opt_crit_weapon = WeaponOption {
            label: "Crit Weapon".to_string(),
            weapon: weapon_crit_rate(), // 0.0 ER
        };

        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Skill".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 10.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let constraints = OptimizerConstraints {
            max_cost: 3,
            max_slots: 1,
            required_sonata: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: Some("jinhsi".to_string()),
            top_n: 2,
            ..OptimizerConstraints::default()
        };

        let res = compare_weapon_options(
            &resonator,
            &inventory,
            &constraints,
            &opt_er_weapon,
            &opt_crit_weapon,
            &steps,
            10.0,
            &EnemyProfile::standard(90, 0.10),
            1.30,
        )
        .expect("valid comparison");

        // ER weapon already meets 1.30 ER => picks Spectro DMG Cost-3
        assert_eq!(res.option_a.best_loadout.echo_ids, vec!["c3_dmg".to_string()]);
        assert_eq!(res.option_a.er_deficit, 0.0);

        // Crit weapon needs +0.30 ER from echoes => picks ER Cost-3 to satisfy 1.30 ER fairly
        assert_eq!(res.option_b.best_loadout.echo_ids, vec!["c3_er".to_string()]);
        assert_eq!(res.option_b.er_deficit, 0.0);
    }

    #[test]
    fn refarm_estimator_deduplicates_and_caps_desired_substats_and_handles_empty_equipped() {
        let resonator = jinhsi();
        let weapon = weapon_crit_rate();
        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Skill".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 8.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];
        let enemy = EnemyProfile::standard(90, 0.10);

        let empty = estimate_refarm_gains(
            &resonator,
            &weapon,
            &[],
            &[SubstatKind::CritRate],
            &steps,
            10.0,
            &enemy,
        )
        .expect("valid empty equipped");
        assert!(empty.is_empty());

        // Duplicates + 6 distinct substats should safely cap at 5 without triggering TooManySubstats
        let equipped = vec![make_echo(
            "e1",
            "Zig Zag",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![],
        )];
        let over_desired = vec![
            SubstatKind::CritRate,
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::FlatAtk,
            SubstatKind::SkillDmgPct,
            SubstatKind::EnergyRegen,
        ];
        let res = estimate_refarm_gains(
            &resonator,
            &weapon,
            &equipped,
            &over_desired,
            &steps,
            10.0,
            &enemy,
        )
        .expect("should deduplicate and cap at 5");
        assert_eq!(res.len(), 1);
        assert!(res[0].expected_strong_gain_pct > res[0].expected_median_gain_pct);
        assert!(res[0].expected_median_gain_pct > 0.0);
    }

    #[test]
    fn weapon_comparator_rejects_nan_and_negative_min_energy_regen_bonus() {
        let resonator = jinhsi();
        let inventory = vec![make_echo(
            "e1",
            "Zig Zag",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![(SubstatKind::CritRate, 0.084)],
        )];
        let opt_a = WeaponOption {
            label: "A".to_string(),
            weapon: weapon_crit_rate(),
        };
        let opt_b = WeaponOption {
            label: "B".to_string(),
            weapon: weapon_crit_dmg(),
        };
        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Hit".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 5.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];
        let enemy = EnemyProfile::standard(90, 0.10);

        let nan_constraints = OptimizerConstraints {
            min_energy_regen_bonus: f64::NAN,
            ..OptimizerConstraints::default()
        };
        assert!(matches!(
            compare_weapon_options(
                &resonator,
                &inventory,
                &nan_constraints,
                &opt_a,
                &opt_b,
                &steps,
                10.0,
                &enemy,
                1.20,
            ),
            Err(DomainError::InvalidStat {
                field: "min_energy_regen_bonus",
                ..
            })
        ));

        let neg_constraints = OptimizerConstraints {
            min_energy_regen_bonus: -0.10,
            ..OptimizerConstraints::default()
        };
        assert!(matches!(
            compare_weapon_options(
                &resonator,
                &inventory,
                &neg_constraints,
                &opt_a,
                &opt_b,
                &steps,
                10.0,
                &enemy,
                1.20,
            ),
            Err(DomainError::InvalidStat {
                field: "min_energy_regen_bonus",
                ..
            })
        ));
    }

    #[test]
    fn weapon_comparator_with_passives_rewards_er_weapon_reaching_tidebreaking_250_er() {
        let brant = ResonatorStats {
            id: "brant".to_string(),
            name: "Brant".to_string(),
            element: Element::Fusion,
            level: 90,
            base_atk: 382.5,
            base_hp: 11675.0,
            base_def: 1307.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        };

        // 5 distinct Tidebreaking Courage echoes providing +63% ER total:
        // - With ER weapon (+77% ER): 100% + 77% + 63% = 240% base + 10% (2p Tidebreaking) = 250% ER!
        //   => activates +30% Elemental DMG AND meets min_energy_regen = 2.50 (er_deficit = 0.0)
        // - With non-ER weapon (0% ER): 100% + 0% + 63% + 10% = 173% ER < 250%
        //   => +30% Elemental DMG NOT active!
        let inventory = vec![
            make_echo(
                "tc_4",
                "Dragon of Dirge",
                EchoCost::Cost4,
                "Tidebreaking Courage",
                MainStatKind::CritRate,
                0.22,
                vec![(SubstatKind::CritDmg, 0.168)],
            ),
            make_echo(
                "tc_3a",
                "Hurriclaw",
                EchoCost::Cost3,
                "Tidebreaking Courage",
                MainStatKind::EnergyRegen,
                0.32,
                vec![(SubstatKind::CritRate, 0.084)],
            ),
            make_echo(
                "tc_3b",
                "Questless Knight",
                EchoCost::Cost3,
                "Tidebreaking Courage",
                MainStatKind::ElementalDmg(Element::Fusion),
                0.30,
                vec![(SubstatKind::EnergyRegen, 0.11)],
            ),
            make_echo(
                "tc_1a",
                "Fae Ignis",
                EchoCost::Cost1,
                "Tidebreaking Courage",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::EnergyRegen, 0.10)],
            ),
            make_echo(
                "tc_1b",
                "Nimbus Wraith",
                EchoCost::Cost1,
                "Tidebreaking Courage",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::EnergyRegen, 0.10)],
            ),
        ];

        // Identical offensive base stats; Weapon A has +77% ER, Weapon B has 0% ER
        let opt_er = WeaponOption {
            label: "Unflickering Valor".to_string(),
            weapon: WeaponStats {
                id: "unflickering_valor".to_string(),
                name: "Unflickering Valor".to_string(),
                base_atk: 412.5,
                atk_pct: 0.0,
                crit_rate: 0.08,
                crit_dmg: 0.0,
                energy_regen: 0.77,
                dmg_bonus: 0.0,
            },
        };
        let opt_no_er = WeaponOption {
            label: "Plain Sword".to_string(),
            weapon: WeaponStats {
                id: "plain_sword".to_string(),
                name: "Plain Sword".to_string(),
                base_atk: 412.5,
                atk_pct: 0.0,
                crit_rate: 0.08,
                crit_dmg: 0.0,
                energy_regen: 0.0,
                dmg_bonus: 0.0,
            },
        };

        let steps = vec![RotationStep {
            resonator_id: "brant".to_string(),
            label: "Returned from Ashes".to_string(),
            damage_kind: DamageKind::Basic,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 12.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Tidebreaking Courage".to_string(), 5)),
            min_energy_regen_bonus: 0.0,
            resonator_id: Some("brant".to_string()),
            top_n: 3,
            ..OptimizerConstraints::default()
        };

        let enemy = EnemyProfile::standard(100, 0.10);

        // Without passives, both weapons deal identical damage (same offensive stats)
        let without_passives = compare_weapon_options_with_passives(
            &brant,
            &inventory,
            &constraints,
            &opt_er,
            &opt_no_er,
            &steps,
            20.0,
            &enemy,
            2.50,
            false,
        )
        .expect("compare without passives");
        assert_eq!(without_passives.winner, ComparisonWinner::Tie);
        assert!(without_passives.option_a.active_passives.is_none());

        // With passives enabled, ER weapon activates Tidebreaking 250% ER (+30% DMG) and wins!
        let with_passives = compare_weapon_options_with_passives(
            &brant,
            &inventory,
            &constraints,
            &opt_er,
            &opt_no_er,
            &steps,
            20.0,
            &enemy,
            2.50,
            true,
        )
        .expect("compare with passives");
        assert_eq!(with_passives.winner, ComparisonWinner::OptionA);
        assert!(with_passives.option_a.team_dps > with_passives.option_b.team_dps);
        assert_eq!(with_passives.option_a.er_deficit, 0.0);
        assert!(with_passives.option_b.er_deficit > 0.70);

        let passives_a = with_passives
            .option_a
            .active_passives
            .as_ref()
            .expect("option A passives");
        assert!(approx_eq(
            passives_a.combined_buffs.elemental_dmg_bonus,
            0.30 + 0.12, // 30% Tidebreaking + 12% Dragon of Dirge (Fusion)
            1e-9
        ));
        assert!(approx_eq(passives_a.combined_buffs.basic_dmg_bonus, 0.12, 1e-9));
        assert!(passives_a.sonata_bonuses[0]
            .description
            .contains("≥250% ER actif"));

        let passives_b = with_passives
            .option_b
            .active_passives
            .as_ref()
            .expect("option B passives");
        assert!(approx_eq(
            passives_b.combined_buffs.elemental_dmg_bonus,
            0.12, // Only Dragon of Dirge Fusion DMG; Tidebreaking +30% DMG is inactive
            1e-9
        ));
        assert!(passives_b.sonata_bonuses[0]
            .description
            .contains("non atteint"));
    }

    #[test]
    fn evaluate_team_rotation_applies_dream_of_the_lost_sun_sinking_and_lorelei_passives() {
        let phrolova = ResonatorStats {
            id: "phrolova".to_string(),
            name: "Phrolova".to_string(),
            element: Element::Havoc,
            level: 90,
            base_atk: 438.0,
            base_hp: 10500.0,
            base_def: 1180.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        };

        let echoes = vec![
            make_echo(
                "e1",
                "Lorelei",
                EchoCost::Cost4,
                "Dream of the Lost",
                MainStatKind::CritDmg,
                0.44,
                vec![(SubstatKind::CritRate, 0.084)],
            ),
            make_echo(
                "e2",
                "Tambourinist",
                EchoCost::Cost3,
                "Dream of the Lost",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![],
            ),
            make_echo(
                "e3",
                "Havoc Warrior",
                EchoCost::Cost1,
                "Dream of the Lost",
                MainStatKind::AtkPct,
                0.18,
                vec![],
            ),
            make_echo(
                "e4",
                "Havoc Dreadmane",
                EchoCost::Cost3,
                "Sun-sinking Eclipse",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![],
            ),
            make_echo(
                "e5",
                "Roseshroom",
                EchoCost::Cost1,
                "Sun-sinking Eclipse",
                MainStatKind::AtkPct,
                0.18,
                vec![],
            ),
        ];

        let base_input = TeamRotationInput {
            name: "Phrolova Hybrid 3+2".to_string(),
            target_duration_secs: 20.0,
            members: vec![TeamMemberBuild {
                resonator: phrolova,
                weapon: weapon_crit_rate(),
                echoes,
                min_energy_regen: 1.0,
            }],
            steps: vec![RotationStep {
                resonator_id: "phrolova".to_string(),
                label: "Basic Combo".to_string(),
                damage_kind: DamageKind::Basic,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 10.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            }],
            enemy: EnemyProfile::standard(100, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
        };

        let without = evaluate_team_rotation(&base_input).expect("without passives");
        assert!(without.member_contributions[0].active_passives.is_none());

        let with_input = TeamRotationInput {
            apply_loadout_passives: true,
            ..base_input
        };
        let with = evaluate_team_rotation(&with_input).expect("with passives");
        assert!(with.total_damage > without.total_damage);

        let breakdown = with.member_contributions[0]
            .active_passives
            .as_ref()
            .expect("active passives reported");
        assert_eq!(breakdown.sonata_bonuses.len(), 2);
        assert_eq!(breakdown.sonata_bonuses[0].set_name, "Dream of the Lost");
        assert_eq!(breakdown.sonata_bonuses[0].tier_activated, 3);
        assert_eq!(breakdown.sonata_bonuses[1].set_name, "Sun-sinking Eclipse");
        assert_eq!(breakdown.sonata_bonuses[1].tier_activated, 2);

        let main_slot = breakdown
            .main_slot_passive
            .as_ref()
            .expect("Lorelei main-slot passive");
        assert_eq!(main_slot.echo_name, "Lorelei");
        assert!(approx_eq(breakdown.combined_buffs.crit_rate, 0.20, 1e-9));
        assert!(approx_eq(
            breakdown.combined_buffs.elemental_dmg_bonus,
            0.22, // +10% Sun-sinking Eclipse + 12% Lorelei Havoc DMG
            1e-9
        ));
        assert!(approx_eq(
            breakdown.combined_buffs.basic_dmg_bonus,
            0.12, // +12% Lorelei Basic DMG
            1e-9
        ));
    }
}
