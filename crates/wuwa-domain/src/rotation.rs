//! Team rotation evaluator, fair A/B weapon comparator, and expected re-farm DPS gain estimator.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::damage::{
    calculate_canonical_negative_status_proc, calculate_direct_hit, calculate_negative_status_tick,
    havoc_bane_def_reduction, DamageResult, DirectHitInput, NegativeStatusInput,
    NegativeStatusKind,
};
use crate::echo::{
    default_desired_substats_for, optimize_echoes_with_desired_substats, project_echo_to_lv25_ev,
    Echo, OptimizerConstraints, ScoredLoadout, SubstatKind, SubstatRoll,
};
use crate::error::DomainError;
use crate::model::{DamageKind, EnemyProfile, ResonatorStats, ScalingStat, WeaponStats};
use crate::stats::{
    evaluate_echo_loadout_passives, forte_bonus_nodes_buffs, forte_level_for_damage_kind,
    forte_skill_level_multiplier, scale_resonator_stats_for_level, scale_weapon_stats_for_level,
    ActiveBuffs, AggregatedStats, EchoLoadoutPassiveBreakdown, UnbuffedStatTotals,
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

/// Reference target enemy level for single-hit expected DPS Echo optimization.
const DPS_OPT_REFERENCE_ENEMY_LEVEL: u8 = 90;

/// Reference target enemy elemental resistance (10%) for expected DPS Echo optimization.
const DPS_OPT_REFERENCE_ENEMY_RES: f64 = 0.10;

/// Crit Rate threshold above which a Crit Rate overcap warning is surfaced (`100.5%`).
const CRIT_OVERCAP_WARNING_THRESHOLD: f64 = 1.005;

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

/// Canonical Negative Status proc specification evaluated alongside a team rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NegativeStatusProcSpec {
    /// Kind of Negative Status effect.
    pub kind: NegativeStatusKind,
    /// Level of the Resonator applying the status (`1..=120`).
    pub applicator_level: u8,
    /// Active stack count (`>= 1`, clamped to `kind.max_stacks()`).
    pub stacks: u8,
    /// Number of status ticks/detonations occurring across the rotation (`>= 1`).
    pub ticks: u32,
    /// Dedicated Negative Status amplification bonus as a decimal (e.g., `1.0` for +100% Frazzle Amp).
    #[serde(default)]
    pub status_amplification: f64,
    /// Optional enemy base elemental resistance override for this status's element;
    /// defaults to `TeamRotationInput.enemy.base_resistance` when `None`.
    #[serde(default)]
    pub enemy_resistance: Option<f64>,
}

/// Evaluated damage contribution for one [`NegativeStatusProcSpec`] in a team rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NegativeStatusBreakdownEntry {
    /// Kind of Negative Status effect.
    pub kind: NegativeStatusKind,
    /// Effective clamped stack count evaluated.
    pub stacks: u8,
    /// Number of ticks/detonations evaluated.
    pub ticks: u32,
    /// Expected damage per single tick/detonation.
    pub damage_per_tick: f64,
    /// Total damage across all `ticks` (`damage_per_tick * ticks`).
    pub total_damage: f64,
    /// Expected DPS contribution (`total_damage / duration_secs`).
    pub dps: f64,
    /// Fractional enemy DEF reduction applied by this entry (`0.0..=0.12` for `HavocBane`, `0.0` otherwise).
    pub def_reduction_applied: f64,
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
    /// Optional canonical Negative Status procs evaluated alongside direct hits;
    /// `HavocBane` stacks also apply team-wide enemy DEF reduction (`-2%` per stack up to `-12%`).
    #[serde(default)]
    pub negative_status_procs: Vec<NegativeStatusProcSpec>,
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
    /// Total expected team damage across all steps and canonical Negative Status procs.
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
    /// Total expected damage contributed by canonical Negative Status procs across the rotation.
    #[serde(default)]
    pub negative_status_total_damage: f64,
    /// Expected DPS contributed by canonical Negative Status procs (`negative_status_total_damage / duration_secs`).
    #[serde(default)]
    pub negative_status_dps: f64,
    /// Team-wide enemy DEF reduction percentage applied by active Havoc Bane stacks (`0.0..=12.0`).
    #[serde(default)]
    pub havoc_bane_def_reduction_pct: f64,
    /// Per-proc damage and DEF-shred breakdown for evaluated canonical Negative Status entries.
    #[serde(default)]
    pub negative_status_breakdown: Vec<NegativeStatusBreakdownEntry>,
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

/// Marginal expected-DPS gain from adding one median Lv25 roll of a substat on the #1 loadout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubstatMarginalGain {
    /// Substat evaluated.
    pub substat: SubstatKind,
    /// Median Lv25 roll value added (decimal for percentages, flat value for flat stats).
    pub median_roll_value: f64,
    /// Expected percentage damage gain (e.g., `4.82` for `+4.82%`).
    pub dps_gain_pct: f64,
}

/// Echo loadout ranked by true expected damage, with full final stat sheet and active passives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DpsEchoLoadout {
    /// Ordered IDs of the selected Echoes.
    pub echo_ids: Vec<String>,
    /// Sum of Echo costs in this loadout.
    pub total_cost: u8,
    /// Effective Energy Regen bonus above 100% (`aggregated_stats.energy_regen - 1.0`),
    /// including weapon, echoes, active buffs, and automatic Sonata/Main-Slot ER passives.
    pub total_er_bonus: f64,
    /// Total Roll Value (RV) summed across relevant offensive substats for this Resonator.
    pub total_roll_value: f64,
    /// Exact expected damage for a reference 100% multiplier hit of `primary_damage_kind`
    /// against a Lv90 / 10% RES target via [`calculate_direct_hit`].
    pub expected_damage: f64,
    /// Expected damage percentage relative to rank #1 (`100.0` for rank #1).
    pub relative_to_best_pct: f64,
    /// Final aggregated combat statistics (ATK, HP, DEF, Crit, ER, Elemental & Skill-type DMG%).
    pub aggregated_stats: AggregatedStats,
    /// Automatically evaluated Sonata set bonuses & Main-Slot Echo passive when enabled.
    #[serde(default)]
    pub active_passives: Option<EchoLoadoutPassiveBreakdown>,
    /// Optional advisory warning when Crit Rate overcaps (`> 100.5%`) or Crit ratio is skewed.
    #[serde(default)]
    pub crit_ratio_warning: Option<String>,
}

/// Full input specification for real expected-DPS Echo optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DpsOptimizeEchoesInput {
    /// Base Resonator statistics.
    pub resonator: ResonatorStats,
    /// Equipped Weapon statistics.
    pub weapon: WeaponStats,
    /// Primary stat scaling this Resonator's kit (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Primary damage classification (`Basic`, `Heavy`, `Skill`, `Liberation`, etc.).
    pub primary_damage_kind: DamageKind,
    /// Additional active combat buffs (team Outro, stage buffs, etc.) included during scoring.
    #[serde(default)]
    pub active_buffs: ActiveBuffs,
    /// Hard optimizer constraints (cost budget, slots, Sonata sets, ER floor, locks).
    pub constraints: OptimizerConstraints,
    /// When `true`, automatically evaluates Sonata set bonuses (2p/3p/5p) and Main-Slot passives.
    #[serde(default)]
    pub apply_loadout_passives: bool,
    /// Number of highest-DPS loadouts to return.
    pub top_n: usize,
}

/// Result of real expected-DPS Echo optimization with top loadouts and #1 substat sensitivity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DpsOptimizeEchoesResult {
    /// Ranked valid loadouts sorted descending by `expected_damage`.
    pub loadouts: Vec<DpsEchoLoadout>,
    /// Marginal DPS gain (`+1` median Lv25 roll) for relevant substats on the #1 loadout,
    /// sorted descending by `dps_gain_pct`.
    pub top_substat_sensitivity: Vec<SubstatMarginalGain>,
}

/// Single team member input for conflict-free multi-character Echo allocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamEchoAllocationMemberInput {
    /// Base Resonator statistics.
    pub resonator: ResonatorStats,
    /// Equipped Weapon statistics.
    pub weapon: WeaponStats,
    /// Primary stat scaling this Resonator's kit (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Primary damage classification (`Basic`, `Heavy`, `Skill`, `Liberation`, etc.).
    pub primary_damage_kind: DamageKind,
    /// Hard optimizer constraints (cost budget, slots, Sonata sets, ER floor, locks).
    pub constraints: OptimizerConstraints,
    /// Additional active combat buffs included during scoring.
    #[serde(default)]
    pub active_buffs: ActiveBuffs,
}

/// Full input specification for conflict-free Echo allocation across `1..=3` prioritized team members.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamEchoAllocationInput {
    /// `1..=3` team members ordered by descending Echo pick priority (index 0 picks first).
    pub members: Vec<TeamEchoAllocationMemberInput>,
    /// When `true`, evaluates and applies Sonata set bonuses (2p/3p/5p) and Main-Slot passives.
    pub apply_loadout_passives: bool,
    /// When `true`, ignores `locked_by_resonator` belonging to any member in this team so Echoes
    /// can be freely redistributed across the team while still respecting external locks.
    #[serde(default)]
    pub ignore_existing_team_locks: bool,
}

/// Conflict-free Echo allocation outcome for one team member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamMemberEchoAllocation {
    /// Resonator ID.
    pub resonator_id: String,
    /// Resonator display name.
    pub resonator_name: String,
    /// 1-based pick priority rank (`1`, `2`, or `3`).
    pub priority_rank: usize,
    /// Highest-DPS valid loadout from remaining unassigned inventory, or `None` if unsatisfied.
    pub loadout: Option<DpsEchoLoadout>,
    /// Explanatory warning when no loadout matched constraints from the remaining inventory.
    pub warning: Option<String>,
}

/// Aggregate result of multi-character conflict-free team Echo optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamEchoAllocationResult {
    /// Per-member allocation results in input priority order.
    pub allocations: Vec<TeamMemberEchoAllocation>,
    /// Total distinct Echoes assigned across all team members.
    pub total_echoes_assigned: usize,
    /// `true` when every team member received a valid loadout.
    pub all_members_satisfied: bool,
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

    let max_havoc_bane_stacks = input
        .negative_status_procs
        .iter()
        .filter(|proc_spec| proc_spec.kind == NegativeStatusKind::HavocBane)
        .map(|proc_spec| {
            proc_spec
                .stacks
                .min(NegativeStatusKind::HavocBane.max_stacks())
        })
        .max()
        .unwrap_or(0);
    let havoc_bane_def_red = havoc_bane_def_reduction(max_havoc_bane_stacks);

    let mut effective_enemy = input.enemy;
    if havoc_bane_def_red > 0.0 {
        effective_enemy.def_reduction =
            (effective_enemy.def_reduction + havoc_bane_def_red).min(0.90);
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
            &effective_enemy,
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

    let mut negative_status_total_damage = 0.0_f64;
    let mut negative_status_breakdown = Vec::with_capacity(input.negative_status_procs.len());

    for proc_spec in &input.negative_status_procs {
        if proc_spec.ticks == 0 || proc_spec.stacks == 0 {
            continue;
        }
        let clamped_stacks = proc_spec.stacks.min(proc_spec.kind.max_stacks());
        let mut proc_enemy = effective_enemy;
        if let Some(res_override) = proc_spec.enemy_resistance {
            if !res_override.is_finite() {
                return Err(DomainError::InvalidStat {
                    field: "enemy_resistance",
                    value: res_override,
                });
            }
            proc_enemy.base_resistance = res_override;
        }

        let per_tick = calculate_canonical_negative_status_proc(
            proc_spec.kind,
            proc_spec.applicator_level,
            clamped_stacks,
            proc_spec.status_amplification,
            &proc_enemy,
        )?;
        let proc_total = per_tick.average * f64::from(proc_spec.ticks);
        let proc_dps = proc_total / input.target_duration_secs;
        let def_reduction_applied = if proc_spec.kind == NegativeStatusKind::HavocBane {
            havoc_bane_def_reduction(clamped_stacks)
        } else {
            0.0
        };

        negative_status_total_damage += proc_total;
        negative_status_breakdown.push(NegativeStatusBreakdownEntry {
            kind: proc_spec.kind,
            stacks: clamped_stacks,
            ticks: proc_spec.ticks,
            damage_per_tick: per_tick.average,
            total_damage: proc_total,
            dps: proc_dps,
            def_reduction_applied,
        });
    }

    total_damage += negative_status_total_damage;
    let negative_status_dps = negative_status_total_damage / input.target_duration_secs;
    let havoc_bane_def_reduction_pct = havoc_bane_def_red * 100.0;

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
        negative_status_total_damage,
        negative_status_dps,
        havoc_bane_def_reduction_pct,
        negative_status_breakdown,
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
    let empty_buffs = ActiveBuffs::default();
    compare_weapon_options_extended(
        resonator,
        inventory,
        constraints,
        option_a,
        option_b,
        &empty_buffs,
        &empty_buffs,
        steps,
        duration_secs,
        enemy,
        min_energy_regen,
        apply_loadout_passives,
    )
}

/// Fair A/B Weapon + Sequence Comparator with independent per-option extra buffs
/// (e.g., comparing **Weapon R1 + S0** vs **F2P Weapon R1 + S1/S2**), independent Echo
/// re-optimization, and optional automatic Sonata / Main-Slot Echo passive scoring.
#[allow(clippy::too_many_arguments)]
pub fn compare_weapon_options_extended(
    resonator: &ResonatorStats,
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    option_a: &WeaponOption,
    option_b: &WeaponOption,
    option_a_extra_buffs: &ActiveBuffs,
    option_b_extra_buffs: &ActiveBuffs,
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
    option_a_extra_buffs.validate()?;
    option_b_extra_buffs.validate()?;

    let eval_a = evaluate_weapon_option(
        resonator,
        inventory,
        constraints,
        option_a,
        option_a_extra_buffs,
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
        option_b_extra_buffs,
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

/// Optional Forte talent & bonus-node scaling profile for a Resonator build
/// (constructible from a persisted `SavedResonatorBuild`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForteBuildScaling {
    /// Optional Forte 5 skill levels (`1..=10`) in order:
    /// `[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`.
    pub forte_levels: Option<[u8; 5]>,
    /// Optional count of unlocked Forte bonus/inherent nodes (`0..=10`).
    pub forte_bonus_nodes_unlocked: Option<u8>,
}

/// Scales a slice of [`RotationStep`]s for a specific Resonator by its Forte skill levels
/// (`1..=10`) and unlocked Forte bonus nodes (`0..=10`), returning a new scaled step list.
///
/// - Steps matching `resonator_id` (case-insensitively):
///   - When `forte_levels` is `Some(levels)`, multiplies `step.skill_multiplier` by
///     `forte_skill_level_multiplier(forte_level_for_damage_kind(levels, step.damage_kind))`.
///   - When `forte_bonus_nodes_unlocked` is `Some(nodes)`, merges
///     `forte_bonus_nodes_buffs(nodes, step.scaling_stat)` into `step.step_buffs`.
/// - Steps belonging to other Resonators are preserved unchanged.
#[must_use]
pub fn apply_build_scaling_to_rotation_steps(
    steps: &[RotationStep],
    resonator_id: &str,
    forte_levels: Option<[u8; 5]>,
    forte_bonus_nodes_unlocked: Option<u8>,
) -> Vec<RotationStep> {
    let target_id = resonator_id.trim();
    steps
        .iter()
        .map(|step| {
            let mut scaled = step.clone();
            if !target_id.is_empty() && step.resonator_id.trim().eq_ignore_ascii_case(target_id) {
                if let Some(levels) = forte_levels {
                    let lv = forte_level_for_damage_kind(levels, step.damage_kind);
                    scaled.skill_multiplier *= forte_skill_level_multiplier(lv);
                }
                if let Some(nodes) = forte_bonus_nodes_unlocked {
                    let node_buffs = forte_bonus_nodes_buffs(nodes, step.scaling_stat);
                    scaled.step_buffs.merge_add(&node_buffs);
                }
            }
            scaled
        })
        .collect()
}

/// Estimates expected solo rotation DPS gain from re-farming each equipped Echo slot,
/// comparing current performance against median and 75th-percentile (snapped to legal roll tier)
/// synthetic replacements while applying automatic Sonata & Main-Slot Echo passives.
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
    let current_totals = UnbuffedStatTotals::from_loadout(resonator, weapon, &equipped_refs)?;
    let current_passives = evaluate_echo_loadout_passives(
        &equipped_refs,
        resonator.element,
        current_totals.energy_regen,
        Some(&resonator.id),
    );
    let current_damage = evaluate_solo_rotation_damage(
        resonator,
        weapon,
        &equipped_refs,
        Some(&current_passives.combined_buffs),
        steps,
        enemy,
    )?;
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
            let raw_p75 = bounds.min + 0.75 * (bounds.max - bounds.min);
            SubstatRoll {
                kind,
                value: nearest_legal_roll_value(kind, raw_p75),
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

        let median_totals =
            UnbuffedStatTotals::from_loadout_unchecked(resonator, weapon, &median_loadout);
        let median_passives = evaluate_echo_loadout_passives(
            &median_loadout,
            resonator.element,
            median_totals.energy_regen,
            Some(&resonator.id),
        );
        let strong_totals =
            UnbuffedStatTotals::from_loadout_unchecked(resonator, weapon, &strong_loadout);
        let strong_passives = evaluate_echo_loadout_passives(
            &strong_loadout,
            resonator.element,
            strong_totals.energy_regen,
            Some(&resonator.id),
        );

        let median_replacement_dps = evaluate_solo_rotation_damage(
            resonator,
            weapon,
            &median_loadout,
            Some(&median_passives.combined_buffs),
            steps,
            enemy,
        )? / duration_secs;
        let strong_replacement_dps = evaluate_solo_rotation_damage(
            resonator,
            weapon,
            &strong_loadout,
            Some(&strong_passives.combined_buffs),
            steps,
            enemy,
        )? / duration_secs;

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

/// Upgrade category evaluated by the Waveplate Upgrade Priority Planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WaveplateUpgradeCategory {
    /// Raising Resonator level & ascension (e.g., Lv.70 → 80 or Lv.80 → 90).
    ResonatorLevel,
    /// Raising equipped Weapon level & ascension (e.g., Lv.70 → 80 or Lv.80 → 90).
    WeaponLevel,
    /// Leveling a Forte active skill (`Normal`, `Skill`, `Forte`, `Liberation`, `Intro`).
    ForteSkill,
    /// Unlocking remaining Forte minor/major stat & inherent bonus nodes up to `10/10`.
    ForteBonusNodes,
    /// Re-farming the weakest equipped Echo slot in Tacet Fields (~600 Waveplates).
    EchoRefarm,
}

/// Single ranked Waveplate investment option with DPS gain, cost, and ROI tier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveplateUpgradeOption {
    /// Stable unique identifier for this upgrade option (e.g., `"forte_liberation_8"`).
    pub id: String,
    /// Upgrade category.
    pub category: WaveplateUpgradeCategory,
    /// Human-readable French title (e.g., `"Forte Libération (R) → Nv.8"`).
    pub title: String,
    /// Current state label (e.g., `"Nv.6"`).
    pub from_label: String,
    /// Target milestone label (e.g., `"Nv.8"`).
    pub to_label: String,
    /// Baseline solo rotation DPS before this upgrade.
    pub baseline_dps: f64,
    /// Projected solo rotation DPS after this upgrade.
    pub upgraded_dps: f64,
    /// Percentage DPS gain (`((upgraded_dps - baseline_dps) / baseline_dps) * 100`).
    pub dps_gain_pct: f64,
    /// Estimated Waveplate investment required for this milestone.
    pub estimated_waveplates: u32,
    /// Estimated natural regen days required (`estimated_waveplates / 240.0`).
    pub estimated_days: f64,
    /// ROI efficiency metric: percentage DPS gained per 100 Waveplates invested.
    pub dps_gain_per_100_wp: f64,
    /// Priority tier (`"S"`, `"A"`, `"B"`, or `"C"`).
    pub priority_tier: String,
    /// Concise French rationale explaining the gain and resource cost.
    pub rationale: String,
}

/// Complete input specification for [`evaluate_waveplate_upgrade_plan`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveplatePriorityInput {
    /// Base Resonator statistics at Lv.90 (provides `id`, `name`, `element`, and Lv.90 base stats).
    pub resonator_lvl90: ResonatorStats,
    /// Equipped Weapon statistics at Lv.90 (provides base ATK, level-scaled secondary stat, passive DMG%).
    pub weapon_lvl90: WeaponStats,
    /// Primary scaling attribute for this Resonator (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Current Resonator level (`1..=90`).
    pub current_level: u8,
    /// Current equipped Weapon level (`1..=90`).
    pub current_weapon_level: u8,
    /// Current Forte skill levels (`[Normal, Skill, Forte, Liberation, Intro]`, each `1..=10`).
    pub current_forte_levels: [u8; 5],
    /// Current count of unlocked Forte bonus & inherent nodes (`0..=10`).
    pub current_forte_bonus_nodes: u8,
    /// Currently equipped Echoes (`0..=5`).
    pub echoes: Vec<Echo>,
    /// Unscaled Lv.10 base rotation steps for this Resonator.
    pub rotation_steps: Vec<RotationStep>,
    /// Total cycle duration of the rotation in seconds (`> 0.0`).
    pub rotation_duration_secs: f64,
    /// Additional constant combat buffs (e.g., Sequence bonuses, weapon conditional passives, team buffs).
    #[serde(default)]
    pub extra_buffs: ActiveBuffs,
    /// Target enemy defensive and resistance profile.
    pub enemy: EnemyProfile,
    /// Desired substats used when evaluating Echo Weak-Link re-farm potential.
    #[serde(default)]
    pub desired_substats: Vec<SubstatKind>,
}

/// Ranked Waveplate Upgrade Priority Planner report for a Resonator build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveplatePriorityReport {
    /// Display name of the evaluated Resonator.
    pub resonator_name: String,
    /// Current solo rotation DPS at the Resonator's current levels, Forte, and Echoes.
    pub baseline_dps: f64,
    /// Applicable next-milestone upgrades sorted descending by ROI (`dps_gain_per_100_wp`).
    pub recommendations: Vec<WaveplateUpgradeOption>,
    /// Concise French summary recommending the #1 ROI Waveplate investment.
    pub top_pick_summary: String,
}

/// Natural Waveplates regenerated per 24-hour day (1 every 6 minutes).
const WAVEPLATES_PER_DAY: f64 = 240.0;

/// Minimum actionable percentage DPS gain (`0.05%`) required to emit a Waveplate recommendation.
const MIN_ACTIONABLE_WP_GAIN_PCT: f64 = 0.05;

/// Estimated Waveplates for 10 Tacet Field runs (`10 * 60 WP`) to re-farm the weakest Echo slot.
const ECHO_REFARM_WAVEPLATES: u32 = 600;

fn waveplate_priority_tier(dps_gain_per_100_wp: f64) -> &'static str {
    if dps_gain_per_100_wp >= 3.0 {
        "S"
    } else if dps_gain_per_100_wp >= 1.5 {
        "A"
    } else if dps_gain_per_100_wp >= 0.7 {
        "B"
    } else {
        "C"
    }
}

#[allow(clippy::too_many_arguments)]
fn build_waveplate_option(
    id: String,
    category: WaveplateUpgradeCategory,
    title: String,
    from_label: String,
    to_label: String,
    baseline_dps: f64,
    upgraded_dps: f64,
    estimated_waveplates: u32,
    rationale: String,
) -> Option<WaveplateUpgradeOption> {
    if estimated_waveplates == 0 || baseline_dps <= 0.0 {
        return None;
    }
    let dps_gain_pct = ((upgraded_dps - baseline_dps) / baseline_dps) * 100.0;
    if !dps_gain_pct.is_finite() || dps_gain_pct < MIN_ACTIONABLE_WP_GAIN_PCT {
        return None;
    }
    let wp_f = f64::from(estimated_waveplates);
    let estimated_days = ((wp_f / WAVEPLATES_PER_DAY) * 100.0).round() / 100.0;
    let dps_gain_per_100_wp = dps_gain_pct / (wp_f / 100.0);
    let priority_tier = waveplate_priority_tier(dps_gain_per_100_wp).to_string();
    Some(WaveplateUpgradeOption {
        id,
        category,
        title,
        from_label,
        to_label,
        baseline_dps,
        upgraded_dps,
        dps_gain_pct,
        estimated_waveplates,
        estimated_days,
        dps_gain_per_100_wp,
        priority_tier,
        rationale,
    })
}

/// Evaluates all applicable next-milestone Waveplate investments (Resonator level, Weapon level,
/// Forte skills, Forte bonus nodes, and Echo Weak-Link re-farm) and ranks them by true rotation
/// DPS ROI (`dps_gain_per_100_wp`).
pub fn evaluate_waveplate_upgrade_plan(
    input: &WaveplatePriorityInput,
) -> Result<WaveplatePriorityReport, DomainError> {
    validate_positive_duration("rotation_duration_secs", input.rotation_duration_secs)?;
    if !(1..=90).contains(&input.current_level) {
        return Err(DomainError::InvalidLevel(input.current_level));
    }
    if !(1..=90).contains(&input.current_weapon_level) {
        return Err(DomainError::InvalidLevel(input.current_weapon_level));
    }
    for &lv in &input.current_forte_levels {
        if !(1..=10).contains(&lv) {
            return Err(DomainError::InvalidStat {
                field: "current_forte_levels",
                value: f64::from(lv),
            });
        }
    }
    if input.current_forte_bonus_nodes > 10 {
        return Err(DomainError::InvalidStat {
            field: "current_forte_bonus_nodes",
            value: f64::from(input.current_forte_bonus_nodes),
        });
    }
    input.enemy.validate()?;
    input.extra_buffs.validate()?;

    let eval_dps = |level: u8,
                    weapon_level: u8,
                    forte_levels: [u8; 5],
                    bonus_nodes: u8,
                    echoes: &[Echo]|
     -> Result<f64, DomainError> {
        let resonator = scale_resonator_stats_for_level(&input.resonator_lvl90, level);
        let weapon = scale_weapon_stats_for_level(&input.weapon_lvl90, weapon_level);
        let echo_refs: Vec<&Echo> = echoes.iter().collect();
        let totals = UnbuffedStatTotals::from_loadout(&resonator, &weapon, &echo_refs)?;
        let passives = evaluate_echo_loadout_passives(
            &echo_refs,
            resonator.element,
            totals.energy_regen,
            Some(&resonator.id),
        );
        let mut combined_extra = input.extra_buffs.clone();
        combined_extra.merge_add(&passives.combined_buffs);
        let node_buffs = forte_bonus_nodes_buffs(bonus_nodes, input.scaling_stat);
        combined_extra.merge_add(&node_buffs);

        let scaled_steps = apply_build_scaling_to_rotation_steps(
            &input.rotation_steps,
            &resonator.id,
            Some(forte_levels),
            None,
        );
        let total_damage = evaluate_solo_rotation_damage(
            &resonator,
            &weapon,
            &echo_refs,
            Some(&combined_extra),
            &scaled_steps,
            &input.enemy,
        )?;
        Ok(total_damage / input.rotation_duration_secs)
    };

    let baseline_dps = eval_dps(
        input.current_level,
        input.current_weapon_level,
        input.current_forte_levels,
        input.current_forte_bonus_nodes,
        &input.echoes,
    )?;

    let mut recommendations: Vec<WaveplateUpgradeOption> = Vec::new();

    // 1. Resonator Level milestones
    if input.current_level < 80 {
        let dps_80 = eval_dps(
            80,
            input.current_weapon_level,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "resonator_level_80".to_string(),
            WaveplateUpgradeCategory::ResonatorLevel,
            "Niveau Résonateur → 80".to_string(),
            format!("Nv.{}", input.current_level),
            "Nv.80".to_string(),
            baseline_dps,
            dps_80,
            240,
            format!(
                "Monter {} du Nv.{} au Nv.80 améliore les stats de base et réduit la pénalité de DEF ennemie.",
                input.resonator_lvl90.name, input.current_level
            ),
        ) {
            recommendations.push(opt);
        }

        let dps_90 = eval_dps(
            90,
            input.current_weapon_level,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "resonator_level_90".to_string(),
            WaveplateUpgradeCategory::ResonatorLevel,
            "Niveau Résonateur → 90".to_string(),
            format!("Nv.{}", input.current_level),
            "Nv.90".to_string(),
            baseline_dps,
            dps_90,
            660,
            format!(
                "Ascension finale de {} jusqu'au Nv.90 (stats de base max + multiplicateur de DEF optimal).",
                input.resonator_lvl90.name
            ),
        ) {
            recommendations.push(opt);
        }
    } else if input.current_level < 90 {
        let dps_90 = eval_dps(
            90,
            input.current_weapon_level,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "resonator_level_90".to_string(),
            WaveplateUpgradeCategory::ResonatorLevel,
            "Niveau Résonateur → 90".to_string(),
            format!("Nv.{}", input.current_level),
            "Nv.90".to_string(),
            baseline_dps,
            dps_90,
            420,
            format!(
                "Ascension finale de {} du Nv.{} au Nv.90 (gain garanti de stats de base et de pénétration DEF par niveau).",
                input.resonator_lvl90.name, input.current_level
            ),
        ) {
            recommendations.push(opt);
        }
    }

    // 2. Weapon Level milestones
    if input.current_weapon_level < 80 {
        let dps_80 = eval_dps(
            input.current_level,
            80,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "weapon_level_80".to_string(),
            WaveplateUpgradeCategory::WeaponLevel,
            "Niveau Arme → 80".to_string(),
            format!("Nv.{}", input.current_weapon_level),
            "Nv.80".to_string(),
            baseline_dps,
            dps_80,
            180,
            format!(
                "Monter {} au Nv.80 augmente l'ATK de base et la stat secondaire pour un coût modéré.",
                input.weapon_lvl90.name
            ),
        ) {
            recommendations.push(opt);
        }

        let dps_90 = eval_dps(
            input.current_level,
            90,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "weapon_level_90".to_string(),
            WaveplateUpgradeCategory::WeaponLevel,
            "Niveau Arme → 90".to_string(),
            format!("Nv.{}", input.current_weapon_level),
            "Nv.90".to_string(),
            baseline_dps,
            dps_90,
            500,
            format!(
                "Maximiser {} au Nv.90 débloque 100% de son ATK de base et de sa stat secondaire.",
                input.weapon_lvl90.name
            ),
        ) {
            recommendations.push(opt);
        }
    } else if input.current_weapon_level < 90 {
        let dps_90 = eval_dps(
            input.current_level,
            90,
            input.current_forte_levels,
            input.current_forte_bonus_nodes,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "weapon_level_90".to_string(),
            WaveplateUpgradeCategory::WeaponLevel,
            "Niveau Arme → 90".to_string(),
            format!("Nv.{}", input.current_weapon_level),
            "Nv.90".to_string(),
            baseline_dps,
            dps_90,
            320,
            format!(
                "Passer {} du Nv.{} au Nv.90 offre un gain garanti sans RNG.",
                input.weapon_lvl90.name, input.current_weapon_level
            ),
        ) {
            recommendations.push(opt);
        }
    }

    // 3. Forte Skills (5 slots: Normal, Skill, Forte, Liberation, Intro)
    const FORTE_SLOT_NAMES: [&str; 5] = [
        "Attaque Normale",
        "Compétence (E)",
        "Circuit Forte",
        "Libération (R)",
        "Intro",
    ];
    const FORTE_SLOT_IDS: [&str; 5] = ["normal", "skill", "forte", "liberation", "intro"];

    for slot_idx in 0..5 {
        let lv = input.current_forte_levels[slot_idx];
        let milestone = if lv < 6 {
            Some((6u8, 120u32))
        } else if lv < 8 {
            Some((8u8, 200u32))
        } else if lv < 10 {
            Some((10u8, 360u32))
        } else {
            None
        };
        if let Some((target_lv, wp_cost)) = milestone {
            let mut next_levels = input.current_forte_levels;
            next_levels[slot_idx] = target_lv;
            let upgraded_dps = eval_dps(
                input.current_level,
                input.current_weapon_level,
                next_levels,
                input.current_forte_bonus_nodes,
                &input.echoes,
            )?;
            let slot_name = FORTE_SLOT_NAMES[slot_idx];
            if let Some(opt) = build_waveplate_option(
                format!("forte_{}_{target_lv}", FORTE_SLOT_IDS[slot_idx]),
                WaveplateUpgradeCategory::ForteSkill,
                format!("Forte {slot_name} → Nv.{target_lv}"),
                format!("Nv.{lv}"),
                format!("Nv.{target_lv}"),
                baseline_dps,
                upgraded_dps,
                wp_cost,
                format!(
                    "Monter {slot_name} de Nv.{lv} à Nv.{target_lv} augmente directement les multiplicateurs de la rotation."
                ),
            ) {
                recommendations.push(opt);
            }
        }
    }

    // 4. Forte Bonus Nodes (0..=10)
    if input.current_forte_bonus_nodes < 10 {
        let missing_nodes = 10 - input.current_forte_bonus_nodes;
        let wp_cost = (u32::from(missing_nodes) * 60).max(60);
        let upgraded_dps = eval_dps(
            input.current_level,
            input.current_weapon_level,
            input.current_forte_levels,
            10,
            &input.echoes,
        )?;
        if let Some(opt) = build_waveplate_option(
            "forte_bonus_nodes_10".to_string(),
            WaveplateUpgradeCategory::ForteBonusNodes,
            "Nœuds Bonus & Passifs Forte → 10/10".to_string(),
            format!("{}/10", input.current_forte_bonus_nodes),
            "10/10".to_string(),
            baseline_dps,
            upgraded_dps,
            wp_cost,
            format!(
                "Débloquer les {missing_nodes} nœuds Forte restants octroie des stats permanentes et les passifs inhérents."
            ),
        ) {
            recommendations.push(opt);
        }
    }

    // 5. Echo Weak-Link Re-farm (Tacet Fields)
    if !input.echoes.is_empty() {
        let baseline_resonator =
            scale_resonator_stats_for_level(&input.resonator_lvl90, input.current_level);
        let baseline_weapon =
            scale_weapon_stats_for_level(&input.weapon_lvl90, input.current_weapon_level);
        let node_buffs =
            forte_bonus_nodes_buffs(input.current_forte_bonus_nodes, input.scaling_stat);

        let mut baseline_steps = apply_build_scaling_to_rotation_steps(
            &input.rotation_steps,
            &baseline_resonator.id,
            Some(input.current_forte_levels),
            None,
        );
        for step in &mut baseline_steps {
            step.step_buffs.merge_add(&input.extra_buffs);
            step.step_buffs.merge_add(&node_buffs);
        }

        let effective_desired = if input.desired_substats.is_empty() {
            let inferred_kind = input
                .rotation_steps
                .iter()
                .max_by(|a, b| {
                    (a.skill_multiplier * f64::from(a.hits))
                        .total_cmp(&(b.skill_multiplier * f64::from(b.hits)))
                })
                .map_or(DamageKind::Skill, |s| s.damage_kind);
            default_desired_substats_for(input.scaling_stat, inferred_kind)
        } else {
            input.desired_substats.clone()
        };

        let refarm_estimates = estimate_refarm_gains(
            &baseline_resonator,
            &baseline_weapon,
            &input.echoes,
            &effective_desired,
            &baseline_steps,
            input.rotation_duration_secs,
            &input.enemy,
        )?;

        if let Some(weakest) = refarm_estimates.first() {
            if let Some(opt) = build_waveplate_option(
                format!("echo_refarm_slot_{}", weakest.slot_index + 1),
                WaveplateUpgradeCategory::EchoRefarm,
                format!("Re-farm Écho — {}", weakest.echo_name),
                format!("Slot {} actuel", weakest.slot_index + 1),
                "Remplacement solide (P75)".to_string(),
                baseline_dps,
                weakest.strong_replacement_dps,
                ECHO_REFARM_WAVEPLATES,
                format!(
                    "Maillon faible (slot {} · {}) : un remplacement P75 apporte +{:.1}% DPS (médian : +{:.1}%) pour ~{} WP (10 Champs Tacets).",
                    weakest.slot_index + 1,
                    weakest.echo_name,
                    weakest.expected_strong_gain_pct,
                    weakest.expected_median_gain_pct,
                    ECHO_REFARM_WAVEPLATES
                ),
            ) {
                recommendations.push(opt);
            }
        }
    }

    recommendations.sort_by(|a, b| {
        b.dps_gain_per_100_wp
            .total_cmp(&a.dps_gain_per_100_wp)
            .then_with(|| b.dps_gain_pct.total_cmp(&a.dps_gain_pct))
            .then_with(|| a.id.cmp(&b.id))
    });

    let top_pick_summary = if let Some(top) = recommendations.first() {
        format!(
            "Priorité #1 (Tier {}) : {} ({} → {}) pour +{:.1}% DPS (~{} WP · {:.1} j · +{:.2}% / 100 WP).",
            top.priority_tier,
            top.title,
            top.from_label,
            top.to_label,
            top.dps_gain_pct,
            top.estimated_waveplates,
            top.estimated_days,
            top.dps_gain_per_100_wp
        )
    } else {
        format!(
            "{} est déjà optimisé : aucune amélioration Waveplates rentable (> +0.05% DPS) détectée.",
            input.resonator_lvl90.name
        )
    };

    Ok(WaveplatePriorityReport {
        resonator_name: input.resonator_lvl90.name.clone(),
        baseline_dps,
        recommendations,
        top_pick_summary,
    })
}

/// Optimizes Echo loadouts by true expected damage against a reference Lv90 / 10% RES target,
/// returning full final stat sheets, active Sonata & Main-Slot passives, Crit ratio advisories,
/// and marginal `+1` median-roll substat sensitivity for the #1 loadout.
pub fn optimize_echoes_for_dps(
    inventory: &[Echo],
    input: &DpsOptimizeEchoesInput,
) -> Result<DpsOptimizeEchoesResult, DomainError> {
    // Upfront validation of resonator, weapon, active buffs, and constraints.
    let base_totals = UnbuffedStatTotals::from_loadout(&input.resonator, &input.weapon, &[])?;
    let base_stats = base_totals.try_with_buffs(&input.active_buffs)?;
    if !input.constraints.min_energy_regen_bonus.is_finite()
        || input.constraints.min_energy_regen_bonus < 0.0
    {
        return Err(DomainError::InvalidStat {
            field: "min_energy_regen_bonus",
            value: input.constraints.min_energy_regen_bonus,
        });
    }
    if !base_stats.crit_dmg_multiplier.is_finite() || base_stats.crit_dmg_multiplier < 1.0 {
        return Err(DomainError::InvalidStat {
            field: "crit_dmg_multiplier",
            value: base_stats.crit_dmg_multiplier,
        });
    }
    if input.top_n == 0 {
        return Err(DomainError::NoValidLoadout);
    }

    let rv_substats = relevant_roll_value_substats(input.scaling_stat, input.primary_damage_kind);
    let mut inner_constraints = input.constraints.clone();
    inner_constraints.top_n = input.top_n;

    // Relax the echo-only ER floor inside the inner DFS by weapon ER + active buff ER +
    // max possible Sonata/Main-Slot ER passives so valid loadouts relying on weapon or passive ER
    // are never pruned prematurely, then enforce the exact post-passive ER floor inside the scorer.
    let passive_er_headroom = if input.apply_loadout_passives {
        MAX_LOADOUT_PASSIVE_ER_BONUS
    } else {
        0.0
    };
    let non_echo_er_headroom = input.weapon.energy_regen.max(0.0)
        + input.active_buffs.energy_regen.max(0.0)
        + (input.resonator.base_energy_regen - 1.0).max(0.0)
        + passive_er_headroom;
    inner_constraints.min_energy_regen_bonus =
        (input.constraints.min_energy_regen_bonus - non_echo_er_headroom).max(0.0);

    let required_er_bonus = input.constraints.min_energy_regen_bonus;
    let score_fn = |echoes: &[&Echo]| -> f64 {
        let totals =
            UnbuffedStatTotals::from_loadout_unchecked(&input.resonator, &input.weapon, echoes);
        let stats = if input.apply_loadout_passives {
            let breakdown = evaluate_echo_loadout_passives(
                echoes,
                input.resonator.element,
                totals.energy_regen + input.active_buffs.energy_regen,
                Some(&input.resonator.id),
            );
            let mut merged = input.active_buffs.clone();
            merged.merge_add(&breakdown.combined_buffs);
            totals.with_buffs(&merged)
        } else {
            totals.with_buffs(&input.active_buffs)
        };

        let effective_er_bonus = stats.energy_regen - 1.0;
        if effective_er_bonus + THRESHOLD_EPSILON < required_er_bonus {
            return f64::NEG_INFINITY;
        }

        reference_direct_hit_damage(
            input.resonator.level,
            &stats,
            input.scaling_stat,
            input.primary_damage_kind,
        )
        .unwrap_or(f64::NEG_INFINITY)
    };

    let scored_loadouts = optimize_echoes_with_desired_substats(
        inventory,
        &inner_constraints,
        &rv_substats,
        score_fn,
    )?;

    let projected_inventory = if input.constraints.project_unmaxed_to_25 {
        Some(
            inventory
                .iter()
                .map(|echo| project_echo_to_lv25_ev(echo, &rv_substats))
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let effective_inventory = projected_inventory.as_deref().unwrap_or(inventory);

    let echo_by_id: HashMap<&str, &Echo> = effective_inventory
        .iter()
        .map(|echo| (echo.id.as_str(), echo))
        .collect();

    let mut loadouts: Vec<DpsEchoLoadout> = Vec::with_capacity(scored_loadouts.len());
    let mut top_sensitivity_context: Option<(UnbuffedStatTotals, ActiveBuffs, f64)> = None;

    for scored in scored_loadouts {
        if !scored.score.is_finite() {
            continue;
        }
        let selected_echoes: Vec<&Echo> = scored
            .echo_ids
            .iter()
            .filter_map(|id| echo_by_id.get(id.as_str()).copied())
            .collect();

        let totals = UnbuffedStatTotals::from_loadout_unchecked(
            &input.resonator,
            &input.weapon,
            &selected_echoes,
        );
        let active_passives = if input.apply_loadout_passives {
            Some(evaluate_echo_loadout_passives(
                &selected_echoes,
                input.resonator.element,
                totals.energy_regen + input.active_buffs.energy_regen,
                Some(&input.resonator.id),
            ))
        } else {
            None
        };

        let mut merged_buffs = input.active_buffs.clone();
        if let Some(ref breakdown) = active_passives {
            merged_buffs.merge_add(&breakdown.combined_buffs);
        }
        let aggregated_stats = totals.with_buffs(&merged_buffs);
        let total_er_bonus = aggregated_stats.energy_regen - 1.0;
        if total_er_bonus + THRESHOLD_EPSILON < required_er_bonus {
            continue;
        }

        let expected_damage = reference_direct_hit_damage(
            input.resonator.level,
            &aggregated_stats,
            input.scaling_stat,
            input.primary_damage_kind,
        )?;

        let total_roll_value: f64 = selected_echoes
            .iter()
            .map(|echo| echo.roll_value_score(&rv_substats))
            .sum();
        let crit_ratio_warning = evaluate_crit_ratio_warning(&aggregated_stats);

        if top_sensitivity_context.is_none() {
            top_sensitivity_context = Some((totals, merged_buffs, expected_damage));
        }

        loadouts.push(DpsEchoLoadout {
            echo_ids: scored.echo_ids,
            total_cost: scored.total_cost,
            total_er_bonus,
            total_roll_value,
            expected_damage,
            relative_to_best_pct: 100.0,
            aggregated_stats,
            active_passives,
            crit_ratio_warning,
        });
    }

    if loadouts.is_empty() {
        return Err(DomainError::NoValidLoadout);
    }

    let best_damage = loadouts[0].expected_damage;
    for (idx, loadout) in loadouts.iter_mut().enumerate() {
        loadout.relative_to_best_pct = if idx == 0 {
            100.0
        } else if best_damage > 0.0 {
            (loadout.expected_damage / best_damage) * 100.0
        } else {
            0.0
        };
    }

    let top_substat_sensitivity =
        if let Some((top_totals, top_buffs, base_dmg)) = top_sensitivity_context {
            compute_substat_sensitivity(
                input.resonator.level,
                &top_totals,
                &top_buffs,
                input.scaling_stat,
                input.primary_damage_kind,
                base_dmg,
            )?
        } else {
            Vec::new()
        };

    Ok(DpsOptimizeEchoesResult {
        loadouts,
        top_substat_sensitivity,
    })
}

/// Allocates conflict-free Echo loadouts across `1..=3` prioritized team members.
///
/// Members are optimized sequentially in input order (`priority_rank = 1, 2, 3`): each Echo
/// selected for a higher-priority member is immediately excluded from the pool available to
/// subsequent members, guaranteeing strict zero-overlap across the entire team.
///
/// When `input.ignore_existing_team_locks` is `true`, locks held by any member of this team
/// (matched case-insensitively by Resonator ID or display name) are ignored during search so
/// the allocator can freely redistribute the team's Echoes, while locks held by external
/// non-team Resonators remain strictly respected.
pub fn optimize_team_echoes_conflict_free(
    inventory: &[Echo],
    input: &TeamEchoAllocationInput,
) -> Result<TeamEchoAllocationResult, DomainError> {
    if input.members.is_empty() || input.members.len() > 3 {
        return Err(DomainError::InvalidEchoConstraint(format!(
            "team echo allocation requires 1..=3 members (got {})",
            input.members.len()
        )));
    }

    let mut seen_member_ids: HashSet<String> = HashSet::with_capacity(input.members.len());
    let mut team_lock_keys: HashSet<String> = HashSet::with_capacity(input.members.len() * 2);

    for member in &input.members {
        let normalized_id = member.resonator.id.trim().to_ascii_lowercase();
        if normalized_id.is_empty() {
            return Err(DomainError::InvalidEchoConstraint(
                "team member resonator.id must not be empty".to_string(),
            ));
        }
        if !seen_member_ids.insert(normalized_id.clone()) {
            return Err(DomainError::InvalidEchoConstraint(format!(
                "duplicate resonator_id '{}' in team echo allocation",
                member.resonator.id
            )));
        }
        team_lock_keys.insert(normalized_id);

        let normalized_name = member.resonator.name.trim().to_ascii_lowercase();
        if !normalized_name.is_empty() {
            team_lock_keys.insert(normalized_name);
        }
    }

    for echo in inventory {
        echo.validate()?;
    }

    let mut assigned_echo_ids: HashSet<String> = HashSet::new();
    let mut allocations: Vec<TeamMemberEchoAllocation> = Vec::with_capacity(input.members.len());

    for (idx, member) in input.members.iter().enumerate() {
        let priority_rank = idx + 1;
        let available_pool: Vec<Echo> = inventory
            .iter()
            .filter(|echo| !assigned_echo_ids.contains(&echo.id))
            .map(|echo| {
                if input.ignore_existing_team_locks {
                    let is_team_lock = echo.locked_by_resonator.as_deref().is_some_and(|owner| {
                        team_lock_keys.contains(&owner.trim().to_ascii_lowercase())
                    });
                    if is_team_lock {
                        let mut unlocked = echo.clone();
                        unlocked.locked_by_resonator = None;
                        return unlocked;
                    }
                }
                echo.clone()
            })
            .collect();

        let mut member_constraints = member.constraints.clone();
        member_constraints.top_n = 1;

        let dps_input = DpsOptimizeEchoesInput {
            resonator: member.resonator.clone(),
            weapon: member.weapon.clone(),
            scaling_stat: member.scaling_stat,
            primary_damage_kind: member.primary_damage_kind,
            active_buffs: member.active_buffs.clone(),
            constraints: member_constraints,
            apply_loadout_passives: input.apply_loadout_passives,
            top_n: 1,
        };

        match optimize_echoes_for_dps(&available_pool, &dps_input) {
            Ok(result) => {
                if let Some(best) = result.loadouts.into_iter().next() {
                    for echo_id in &best.echo_ids {
                        assigned_echo_ids.insert(echo_id.clone());
                    }
                    allocations.push(TeamMemberEchoAllocation {
                        resonator_id: member.resonator.id.clone(),
                        resonator_name: member.resonator.name.clone(),
                        priority_rank,
                        loadout: Some(best),
                        warning: None,
                    });
                } else {
                    allocations.push(TeamMemberEchoAllocation {
                        resonator_id: member.resonator.id.clone(),
                        resonator_name: member.resonator.name.clone(),
                        priority_rank,
                        loadout: None,
                        warning: Some(format_team_allocation_warning(member, available_pool.len())),
                    });
                }
            }
            Err(DomainError::NoValidLoadout) => {
                allocations.push(TeamMemberEchoAllocation {
                    resonator_id: member.resonator.id.clone(),
                    resonator_name: member.resonator.name.clone(),
                    priority_rank,
                    loadout: None,
                    warning: Some(format_team_allocation_warning(member, available_pool.len())),
                });
            }
            Err(err) => return Err(err),
        }
    }

    let total_echoes_assigned = assigned_echo_ids.len();
    let all_members_satisfied = allocations.iter().all(|alloc| alloc.loadout.is_some());

    Ok(TeamEchoAllocationResult {
        allocations,
        total_echoes_assigned,
        all_members_satisfied,
    })
}

fn format_team_allocation_warning(
    member: &TeamEchoAllocationMemberInput,
    remaining_pool_size: usize,
) -> String {
    if remaining_pool_size == 0 {
        return format!(
            "Aucun Écho disponible dans l'inventaire restant pour {} après les membres prioritaires.",
            member.resonator.name
        );
    }

    let mut reasons: Vec<String> = Vec::new();
    if let Some((ref set_name, pieces)) = member.constraints.required_sonata {
        if pieces > 0 && !set_name.trim().is_empty() {
            reasons.push(format!("{pieces}p {}", set_name.trim()));
        }
    }
    if let Some(ref sec_set) = member.constraints.secondary_sonata_set {
        let sec_pieces = member.constraints.secondary_sonata_pieces.unwrap_or(2);
        if !sec_set.trim().is_empty() {
            reasons.push(format!("{sec_pieces}p {}", sec_set.trim()));
        }
    }
    if member.constraints.min_energy_regen_bonus > THRESHOLD_EPSILON {
        reasons.push(format!(
            "ER min +{:.0}%",
            member.constraints.min_energy_regen_bonus * 100.0
        ));
    }

    if reasons.is_empty() {
        format!(
            "Aucun loadout valide pour {} parmi les {remaining_pool_size} Écho(s) restant(s) (vérifiez les verrous d'autres personnages).",
            member.resonator.name
        )
    } else {
        format!(
            "Aucun loadout valide pour {} avec les {remaining_pool_size} Écho(s) restant(s) (contraintes : {}).",
            member.resonator.name,
            reasons.join(", ")
        )
    }
}

fn reference_direct_hit_damage(
    attacker_level: u8,
    stats: &AggregatedStats,
    scaling_stat: ScalingStat,
    primary_damage_kind: DamageKind,
) -> Result<f64, DomainError> {
    let mut enemy =
        EnemyProfile::standard(DPS_OPT_REFERENCE_ENEMY_LEVEL, DPS_OPT_REFERENCE_ENEMY_RES);
    enemy.def_ignore += stats.def_ignore;
    enemy.resistance_shred += stats.res_shred;

    let direct_input = DirectHitInput {
        attacker_level,
        total_scaling_stat: stats.scaling_stat_value(scaling_stat),
        skill_multiplier: 1.0,
        flat_damage_bonus: 0.0,
        elemental_dmg_bonus: stats.elemental_dmg_bonus,
        skill_type_dmg_bonus: stats.skill_type_dmg_bonus(primary_damage_kind),
        amplification_bonus: stats.amplification_for(primary_damage_kind),
        crit_rate: stats.crit_rate,
        crit_dmg_multiplier: stats.crit_dmg_multiplier,
        enemy,
    };
    calculate_direct_hit(&direct_input).map(|res| res.average)
}

fn nearest_legal_roll_value(kind: SubstatKind, target: f64) -> f64 {
    kind.legal_roll_values()
        .iter()
        .copied()
        .min_by(|a, b| {
            (a - target)
                .abs()
                .total_cmp(&(b - target).abs())
                .then_with(|| a.total_cmp(b))
        })
        .unwrap_or(target)
}

fn desired_substats_from_steps(steps: &[RotationStep]) -> Vec<SubstatKind> {
    let mut substats = vec![SubstatKind::CritRate, SubstatKind::CritDmg];
    let mut seen: HashSet<SubstatKind> = substats.iter().copied().collect();
    for step in steps {
        let pct = scaling_pct_substat(step.scaling_stat);
        if seen.insert(pct) {
            substats.push(pct);
        }
        if let Some(dmg_sub) = matching_skill_dmg_substat(step.damage_kind) {
            if seen.insert(dmg_sub) {
                substats.push(dmg_sub);
            }
        }
    }
    if seen.insert(SubstatKind::EnergyRegen) {
        substats.push(SubstatKind::EnergyRegen);
    }
    substats
}

fn scaling_pct_substat(scaling_stat: ScalingStat) -> SubstatKind {
    match scaling_stat {
        ScalingStat::Atk => SubstatKind::AtkPct,
        ScalingStat::Hp => SubstatKind::HpPct,
        ScalingStat::Def => SubstatKind::DefPct,
    }
}

fn scaling_flat_substat(scaling_stat: ScalingStat) -> SubstatKind {
    match scaling_stat {
        ScalingStat::Atk => SubstatKind::FlatAtk,
        ScalingStat::Hp => SubstatKind::FlatHp,
        ScalingStat::Def => SubstatKind::FlatDef,
    }
}

fn matching_skill_dmg_substat(damage_kind: DamageKind) -> Option<SubstatKind> {
    match damage_kind {
        DamageKind::Basic => Some(SubstatKind::BasicDmgPct),
        DamageKind::Heavy => Some(SubstatKind::HeavyDmgPct),
        DamageKind::Skill => Some(SubstatKind::SkillDmgPct),
        DamageKind::Liberation => Some(SubstatKind::LiberationDmgPct),
        DamageKind::Intro | DamageKind::Outro | DamageKind::Echo | DamageKind::Coordinated => None,
    }
}

fn relevant_roll_value_substats(
    scaling_stat: ScalingStat,
    primary_damage_kind: DamageKind,
) -> Vec<SubstatKind> {
    let mut substats = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        scaling_pct_substat(scaling_stat),
        SubstatKind::EnergyRegen,
    ];
    if let Some(skill_substat) = matching_skill_dmg_substat(primary_damage_kind) {
        substats.push(skill_substat);
    }
    substats
}

fn apply_substat_delta_to_buffs(buffs: &mut ActiveBuffs, substat: SubstatKind, delta: f64) {
    match substat {
        SubstatKind::CritRate => buffs.crit_rate += delta,
        SubstatKind::CritDmg => buffs.crit_dmg += delta,
        SubstatKind::AtkPct => buffs.atk_pct += delta,
        SubstatKind::HpPct => buffs.hp_pct += delta,
        SubstatKind::DefPct => buffs.def_pct += delta,
        SubstatKind::FlatAtk => buffs.flat_atk += delta,
        SubstatKind::FlatHp => buffs.flat_hp += delta,
        SubstatKind::FlatDef => buffs.flat_def += delta,
        SubstatKind::EnergyRegen => buffs.energy_regen += delta,
        SubstatKind::BasicDmgPct => buffs.basic_dmg_bonus += delta,
        SubstatKind::HeavyDmgPct => buffs.heavy_dmg_bonus += delta,
        SubstatKind::SkillDmgPct => buffs.skill_dmg_bonus += delta,
        SubstatKind::LiberationDmgPct => buffs.liberation_dmg_bonus += delta,
    }
}

fn evaluate_crit_ratio_warning(stats: &AggregatedStats) -> Option<String> {
    if stats.crit_rate > CRIT_OVERCAP_WARNING_THRESHOLD {
        Some(format!(
            "Sur-cap Crit Rate ({:.1}% > 100%) — un Cost-4 Crit DMG éviterait de gaspiller du Crit Rate",
            stats.crit_rate * 100.0
        ))
    } else if stats.crit_rate < 0.55 && stats.crit_dmg_multiplier > 2.60 {
        Some(format!(
            "Ratio Crit déséquilibré ({:.1}% CR / {:.1}% CD) — un Cost-4 Crit Rate augmenterait le DPS moyen",
            stats.crit_rate * 100.0,
            stats.crit_dmg_multiplier * 100.0
        ))
    } else if stats.crit_rate > 0.85 && stats.crit_dmg_multiplier < 2.00 {
        Some(format!(
            "Crit DMG faible ({:.1}% CR / {:.1}% CD) — un Cost-4 Crit DMG équilibrerait mieux le build",
            stats.crit_rate * 100.0,
            stats.crit_dmg_multiplier * 100.0
        ))
    } else {
        None
    }
}

fn compute_substat_sensitivity(
    attacker_level: u8,
    top_totals: &UnbuffedStatTotals,
    top_buffs: &ActiveBuffs,
    scaling_stat: ScalingStat,
    primary_damage_kind: DamageKind,
    base_damage: f64,
) -> Result<Vec<SubstatMarginalGain>, DomainError> {
    let mut candidates = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        scaling_pct_substat(scaling_stat),
        scaling_flat_substat(scaling_stat),
    ];
    if let Some(skill_substat) = matching_skill_dmg_substat(primary_damage_kind) {
        candidates.push(skill_substat);
    }

    let mut gains = Vec::with_capacity(candidates.len());
    for substat in candidates {
        let median_roll_value = substat.roll_bounds().median;
        let mut perturbed_buffs = top_buffs.clone();
        apply_substat_delta_to_buffs(&mut perturbed_buffs, substat, median_roll_value);
        let perturbed_stats = top_totals.with_buffs(&perturbed_buffs);
        let new_damage = reference_direct_hit_damage(
            attacker_level,
            &perturbed_stats,
            scaling_stat,
            primary_damage_kind,
        )?;
        let dps_gain_pct = if base_damage > 0.0 {
            ((new_damage - base_damage) / base_damage) * 100.0
        } else {
            0.0
        };
        gains.push(SubstatMarginalGain {
            substat,
            median_roll_value,
            dps_gain_pct,
        });
    }

    gains.sort_by(|a, b| {
        b.dps_gain_pct
            .total_cmp(&a.dps_gain_pct)
            .then_with(|| a.substat.to_string().cmp(&b.substat.to_string()))
    });

    Ok(gains)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_weapon_option(
    resonator: &ResonatorStats,
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    option: &WeaponOption,
    option_extra_buffs: &ActiveBuffs,
    steps: &[RotationStep],
    duration_secs: f64,
    enemy: &EnemyProfile,
    min_energy_regen: f64,
    apply_loadout_passives: bool,
) -> Result<WeaponEvaluation, DomainError> {
    let option_er_bonus = option_extra_buffs.energy_regen;
    let merged_steps: Vec<RotationStep>;
    let effective_steps: &[RotationStep] = if option_extra_buffs.is_zero() {
        steps
    } else {
        merged_steps = steps
            .iter()
            .map(|step| {
                let mut cloned = step.clone();
                cloned.step_buffs.merge_add(option_extra_buffs);
                cloned
            })
            .collect();
        &merged_steps
    };

    // Upfront validation of resonator, weapon, and all rotation steps before optimizer search.
    evaluate_solo_rotation_damage(resonator, &option.weapon, &[], None, effective_steps, enemy)?;

    let desired_substats = desired_substats_from_steps(effective_steps);
    let base_constraints = constraints.clone();

    let score_base = |echoes: &[&Echo]| -> f64 {
        let totals = UnbuffedStatTotals::from_loadout_unchecked(resonator, &option.weapon, echoes);
        let extra = if apply_loadout_passives {
            Some(
                evaluate_echo_loadout_passives(
                    echoes,
                    resonator.element,
                    totals.energy_regen + option_er_bonus,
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
            effective_steps,
            enemy,
        )
        .map(|damage| damage / duration_secs)
        .unwrap_or(0.0)
    };

    let required_echo_er = (min_energy_regen
        - resonator.base_energy_regen
        - option.weapon.energy_regen
        - option_er_bonus)
        .max(0.0);

    let loadouts = if apply_loadout_passives && required_echo_er > THRESHOLD_EPSILON {
        // Allow passive ER from Sonata sets / Main-Slot Echoes to help meet `min_energy_regen`,
        // while rejecting loadouts whose post-passive total ER still falls short.
        let mut er_aware_constraints = base_constraints.clone();
        let relaxed_echo_er = (required_echo_er - MAX_LOADOUT_PASSIVE_ER_BONUS).max(0.0);
        er_aware_constraints.min_energy_regen_bonus =
            base_constraints.min_energy_regen_bonus.max(relaxed_echo_er);

        let strict_er_score_fn = |echoes: &[&Echo]| -> f64 {
            let totals =
                UnbuffedStatTotals::from_loadout_unchecked(resonator, &option.weapon, echoes);
            let breakdown = evaluate_echo_loadout_passives(
                echoes,
                resonator.element,
                totals.energy_regen + option_er_bonus,
                Some(&resonator.id),
            );
            let effective_er =
                totals.energy_regen + option_er_bonus + breakdown.combined_buffs.energy_regen;
            if effective_er + THRESHOLD_EPSILON < min_energy_regen {
                return f64::NEG_INFINITY;
            }
            evaluate_solo_rotation_damage_unchecked(
                resonator.level,
                &totals,
                Some(&breakdown.combined_buffs),
                effective_steps,
                enemy,
            )
            .map(|damage| damage / duration_secs)
            .unwrap_or(0.0)
        };

        match optimize_echoes_with_desired_substats(
            inventory,
            &er_aware_constraints,
            &desired_substats,
            strict_er_score_fn,
        ) {
            Ok(results) => results,
            Err(DomainError::NoValidLoadout) => optimize_echoes_with_desired_substats(
                inventory,
                &base_constraints,
                &desired_substats,
                score_base,
            )?,
            Err(err) => return Err(err),
        }
    } else {
        let mut er_aware_constraints = base_constraints.clone();
        er_aware_constraints.min_energy_regen_bonus = base_constraints
            .min_energy_regen_bonus
            .max(required_echo_er);

        match optimize_echoes_with_desired_substats(
            inventory,
            &er_aware_constraints,
            &desired_substats,
            score_base,
        ) {
            Ok(results) => results,
            Err(DomainError::NoValidLoadout)
                if er_aware_constraints.min_energy_regen_bonus
                    > base_constraints.min_energy_regen_bonus + THRESHOLD_EPSILON =>
            {
                optimize_echoes_with_desired_substats(
                    inventory,
                    &base_constraints,
                    &desired_substats,
                    score_base,
                )?
            }
            Err(err) => return Err(err),
        }
    };

    let best_loadout = loadouts
        .into_iter()
        .next()
        .ok_or(DomainError::NoValidLoadout)?;

    let projected_inventory = if constraints.project_unmaxed_to_25 {
        Some(
            inventory
                .iter()
                .map(|echo| project_echo_to_lv25_ev(echo, &desired_substats))
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let effective_inventory = projected_inventory.as_deref().unwrap_or(inventory);

    let echo_by_id: HashMap<&str, &Echo> = effective_inventory
        .iter()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let selected_echoes: Vec<&Echo> = best_loadout
        .echo_ids
        .iter()
        .filter_map(|id| echo_by_id.get(id.as_str()).copied())
        .collect();

    let unbuffed_er = resonator.base_energy_regen
        + option.weapon.energy_regen
        + option_er_bonus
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
    let selected_totals =
        UnbuffedStatTotals::from_loadout_unchecked(resonator, &option.weapon, &selected_echoes);
    let total_damage = evaluate_solo_rotation_damage_unchecked(
        resonator.level,
        &selected_totals,
        extra_buffs,
        effective_steps,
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
            status_amplification: status.status_amplification
                + stats.amplification_bonus
                + stats.elemental_amp,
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
            amplification_bonus: stats.amplification_for(step.damage_kind),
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
            hp_pct: 0.0,
            def_pct: 0.0,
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
            hp_pct: 0.0,
            def_pct: 0.0,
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
            quantity: 1,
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
                    hp_pct: 0.0,
                    def_pct: 0.0,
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
                    hp_pct: 0.0,
                    def_pct: 0.0,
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
            negative_status_procs: Vec::new(),
        };

        let summary = evaluate_team_rotation(&clearable_input).expect("valid team rotation");
        assert_eq!(summary.rotation_name, "Jinhsi Hypercarry 25s");
        assert_eq!(summary.step_breakdown.len(), 4);
        assert_eq!(summary.member_contributions.len(), 3);
        assert!(summary.total_damage > 0.0);
        assert!(approx_eq(
            summary.team_dps,
            summary.total_damage / 25.0,
            1e-9
        ));

        // Share percentages sum to 100%
        let share_sum: f64 = summary
            .member_contributions
            .iter()
            .map(|m| m.share_pct)
            .sum();
        assert!(approx_eq(share_sum, 100.0, 1e-9));

        // Jinhsi is the primary carry
        assert!(
            summary.member_contributions[0].share_pct > summary.member_contributions[1].share_pct
        );
        assert!(
            summary.member_contributions[1].share_pct > summary.member_contributions[2].share_pct
        );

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
            negative_status_procs: Vec::new(),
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
            negative_status_procs: Vec::new(),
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
            negative_status_procs: Vec::new(),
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
            negative_status_procs: Vec::new(),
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
                hp_pct: 0.0,
                def_pct: 0.0,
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
                hp_pct: 0.0,
                def_pct: 0.0,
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
            comparison
                .option_a
                .best_loadout
                .echo_ids
                .contains(&"c4_cd".to_string()),
            "expected CR weapon to pick CD Cost-4, got {:?}",
            comparison.option_a.best_loadout.echo_ids
        );
        // Weapon B (Crit DMG) MUST pick Crit Rate Cost-4 (`c4_cr`)
        assert!(
            comparison
                .option_b
                .best_loadout
                .echo_ids
                .contains(&"c4_cr".to_string()),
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
            negative_status_procs: Vec::new(),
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
            negative_status_procs: Vec::new(),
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
                hp_pct: 0.0,
                def_pct: 0.0,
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
        assert_eq!(
            res.option_a.best_loadout.echo_ids,
            vec!["c3_dmg".to_string()]
        );
        assert_eq!(res.option_a.er_deficit, 0.0);

        // Crit weapon needs +0.30 ER from echoes => picks ER Cost-3 to satisfy 1.30 ER fairly
        assert_eq!(
            res.option_b.best_loadout.echo_ids,
            vec!["c3_er".to_string()]
        );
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
                hp_pct: 0.0,
                def_pct: 0.0,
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
                hp_pct: 0.0,
                def_pct: 0.0,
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
        assert!(approx_eq(
            passives_a.combined_buffs.basic_dmg_bonus,
            0.12,
            1e-9
        ));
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
            negative_status_procs: Vec::new(),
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

    #[test]
    fn optimize_echoes_for_dps_picks_crit_rate_cost4_over_higher_rv_crit_dmg_when_weapon_gives_high_cd(
    ) {
        let res = jinhsi();
        // High Crit DMG signature weapon (+72% CD, 0% CR)
        let high_cd_weapon = WeaponStats {
            id: "high_cd_blade".to_string(),
            name: "High CD Blade".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.0,
            crit_dmg: 0.72,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        };

        // Cost-4 Crit Rate with moderate substats (lower RV)
        let c4_cr = make_echo(
            "c4_cr",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                (SubstatKind::CritRate, 0.075),
                (SubstatKind::CritDmg, 0.150),
            ],
        );

        // Cost-4 Crit DMG with higher raw substat RV, but leaves total CR very low while CD balloons
        let c4_cd = make_echo(
            "c4_cd",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![
                (SubstatKind::CritRate, 0.084),
                (SubstatKind::CritDmg, 0.180),
                (SubstatKind::AtkPct, 0.090),
            ],
        );

        let c3_a = make_echo(
            "c3_a",
            "Lightcrusher",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![
                (SubstatKind::CritRate, 0.075),
                (SubstatKind::CritDmg, 0.150),
            ],
        );
        let c3_b = make_echo(
            "c3_b",
            "Rocksteady Guardian",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![
                (SubstatKind::CritRate, 0.075),
                (SubstatKind::CritDmg, 0.150),
            ],
        );
        let c1_a = make_echo(
            "c1_a",
            "Clang Bang",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![
                (SubstatKind::CritRate, 0.075),
                (SubstatKind::CritDmg, 0.150),
            ],
        );
        let c1_b = make_echo(
            "c1_b",
            "Cruisewing",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![
                (SubstatKind::CritRate, 0.075),
                (SubstatKind::CritDmg, 0.150),
            ],
        );

        let rv_substats = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
            SubstatKind::SkillDmgPct,
        ];
        assert!(
            c4_cd.roll_value_score(&rv_substats) > c4_cr.roll_value_score(&rv_substats),
            "Crit DMG Cost-4 must have strictly higher raw RV than Crit Rate Cost-4"
        );

        let inventory = vec![c4_cr, c4_cd, c3_a, c3_b, c1_a, c1_b];
        let input = DpsOptimizeEchoesInput {
            resonator: res,
            weapon: high_cd_weapon,
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: Some(("Celestial Light".to_string(), 5)),
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 3,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: true,
            top_n: 3,
        };

        let result = optimize_echoes_for_dps(&inventory, &input).expect("valid dps optimization");
        assert!(result.loadouts.len() >= 2);
        let best = &result.loadouts[0];
        let second = &result.loadouts[1];

        assert!(
            best.echo_ids.iter().any(|id| id == "c4_cr"),
            "Expected Crit Rate Cost-4 to beat higher-RV Crit DMG Cost-4, got {:?}",
            best.echo_ids
        );
        assert!(best.expected_damage > second.expected_damage);
        assert!(approx_eq(best.relative_to_best_pct, 100.0, 1e-9));
        assert!(second.relative_to_best_pct < 100.0 && second.relative_to_best_pct > 0.0);

        let passives = best.active_passives.as_ref().expect("passives populated");
        assert_eq!(passives.sonata_bonuses[0].set_name, "Celestial Light");
        assert_eq!(passives.sonata_bonuses[0].tier_activated, 5);
        assert_eq!(
            passives
                .main_slot_passive
                .as_ref()
                .map(|p| p.echo_name.as_str()),
            Some("Jue")
        );
        assert!(best.aggregated_stats.skill_dmg_bonus >= 0.16 - 1e-9);
    }

    #[test]
    fn optimize_echoes_for_dps_respects_hp_scaling_for_cartethyia() {
        let cartethyia = ResonatorStats {
            id: "cartethyia".to_string(),
            name: "Cartethyia".to_string(),
            element: Element::Aero,
            level: 90,
            base_atk: 312.0,
            base_hp: 14800.0,
            base_def: 1120.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        };
        let weapon = WeaponStats {
            id: "defiers_thorn".to_string(),
            name: "Defier's Thorn".to_string(),
            base_atk: 412.5,
            atk_pct: 0.0,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.0,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.20,
        };

        let c4 = make_echo(
            "c4_fleur",
            "Reminiscence: Fleurdelys",
            EchoCost::Cost4,
            "Windward Pilgrimage",
            MainStatKind::CritRate,
            0.22,
            vec![
                (SubstatKind::CritRate, 0.084),
                (SubstatKind::CritDmg, 0.168),
            ],
        );
        let c3_a = make_echo(
            "c3_aero1",
            "Cyan-Feathered Heron",
            EchoCost::Cost3,
            "Windward Pilgrimage",
            MainStatKind::ElementalDmg(Element::Aero),
            0.30,
            vec![(SubstatKind::CritRate, 0.084)],
        );
        let c3_b = make_echo(
            "c3_aero2",
            "Hoochief",
            EchoCost::Cost3,
            "Windward Pilgrimage",
            MainStatKind::ElementalDmg(Element::Aero),
            0.30,
            vec![(SubstatKind::CritDmg, 0.168)],
        );
        let c1_hp_a = make_echo(
            "c1_hp_a",
            "Whiff Whaff",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::HpPct,
            0.228,
            vec![(SubstatKind::HpPct, 0.090), (SubstatKind::FlatHp, 450.0)],
        );
        let c1_hp_b = make_echo(
            "c1_hp_b",
            "Chirpuff",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::HpPct,
            0.228,
            vec![(SubstatKind::HpPct, 0.090)],
        );
        // Same species as c1_hp_a/b, with massive ATK% instead of HP%
        let c1_atk_a = make_echo(
            "c1_atk_a",
            "Whiff Whaff",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::AtkPct,
            0.18,
            vec![(SubstatKind::AtkPct, 0.116), (SubstatKind::FlatAtk, 70.0)],
        );
        let c1_atk_b = make_echo(
            "c1_atk_b",
            "Chirpuff",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::AtkPct,
            0.18,
            vec![(SubstatKind::AtkPct, 0.116), (SubstatKind::FlatAtk, 70.0)],
        );

        let inventory = vec![c4, c3_a, c3_b, c1_hp_a, c1_hp_b, c1_atk_a, c1_atk_b];
        let input = DpsOptimizeEchoesInput {
            resonator: cartethyia,
            weapon,
            scaling_stat: ScalingStat::Hp,
            primary_damage_kind: DamageKind::Basic,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: Some(("Windward Pilgrimage".to_string(), 5)),
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 3,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: true,
            top_n: 3,
        };

        let result = optimize_echoes_for_dps(&inventory, &input).expect("cartethyia optimization");
        let best = &result.loadouts[0];
        assert!(best.echo_ids.iter().any(|id| id == "c1_hp_a"));
        assert!(best.echo_ids.iter().any(|id| id == "c1_hp_b"));
        assert!(best.aggregated_stats.hp > 26000.0);

        // Sensitivity must evaluate HpPct, FlatHp, BasicDmgPct (NOT AtkPct/FlatAtk)
        let substats: Vec<SubstatKind> = result
            .top_substat_sensitivity
            .iter()
            .map(|s| s.substat)
            .collect();
        assert!(substats.contains(&SubstatKind::HpPct));
        assert!(substats.contains(&SubstatKind::FlatHp));
        assert!(substats.contains(&SubstatKind::BasicDmgPct));
        assert!(!substats.contains(&SubstatKind::AtkPct));
    }

    #[test]
    fn optimize_echoes_for_dps_substat_sensitivity_and_crit_warnings_and_passive_er() {
        let res = jinhsi();
        // Low CR (~40%), very high CD (~280%) setup -> CritRate sensitivity must beat CritDmg
        // AND crit_ratio_warning must fire for skewed crit ratio
        let low_cr_high_cd_weapon = WeaponStats {
            id: "cd_stick".to_string(),
            name: "CD Stick".to_string(),
            base_atk: 500.0,
            atk_pct: 0.0,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.0,
            crit_dmg: 0.86,
            energy_regen: 0.0,
            dmg_bonus: 0.0,
        };
        let echoes_low_cr = vec![
            make_echo(
                "e1",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![(SubstatKind::CritRate, 0.105)],
            ),
            make_echo(
                "e2",
                "Lightcrusher",
                EchoCost::Cost3,
                "Moonlit Clouds",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    (SubstatKind::CritRate, 0.105),
                    (SubstatKind::EnergyRegen, 0.10),
                ],
            ),
            make_echo(
                "e3",
                "Rocksteady Guardian",
                EchoCost::Cost3,
                "Moonlit Clouds",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![(SubstatKind::CritRate, 0.105)],
            ),
        ];

        // Require +20% ER bonus: echoes only provide +10%, Moonlit Clouds 2p provides +10% ER!
        let input_low_cr = DpsOptimizeEchoesInput {
            resonator: res.clone(),
            weapon: low_cr_high_cd_weapon,
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: None,
                min_energy_regen_bonus: 0.20,
                resonator_id: None,
                top_n: 3,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: true,
            top_n: 3,
        };

        let result_low =
            optimize_echoes_for_dps(&echoes_low_cr, &input_low_cr).expect("valid with passive ER");
        let top_low = &result_low.loadouts[0];
        assert!(top_low.total_er_bonus >= 0.20 - 1e-9);
        assert!(
            top_low.aggregated_stats.crit_rate < 0.55
                && top_low.aggregated_stats.crit_dmg_multiplier > 2.60
        );
        assert!(
            top_low.crit_ratio_warning.is_some(),
            "Expected skewed crit ratio warning"
        );

        let cr_gain = result_low
            .top_substat_sensitivity
            .iter()
            .find(|g| g.substat == SubstatKind::CritRate)
            .expect("CritRate sensitivity present");
        let cd_gain = result_low
            .top_substat_sensitivity
            .iter()
            .find(|g| g.substat == SubstatKind::CritDmg)
            .expect("CritDmg sensitivity present");
        assert!(
            cr_gain.dps_gain_pct > cd_gain.dps_gain_pct,
            "At low CR / high CD, CritRate gain ({}) must exceed CritDmg gain ({})",
            cr_gain.dps_gain_pct,
            cd_gain.dps_gain_pct
        );
        // Sorted descending
        for pair in result_low.top_substat_sensitivity.windows(2) {
            assert!(pair[0].dps_gain_pct >= pair[1].dps_gain_pct);
        }

        // Now test CR > 100% overcap warning (5% base + 40% weapon + 22% C4 + 20% Eternal Radiance + 20% subs = 107%)
        let overcap_weapon = WeaponStats {
            id: "cr_stick".to_string(),
            name: "CR Stick".to_string(),
            base_atk: 500.0,
            atk_pct: 0.0,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.40,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.0,
        };
        let echoes_overcap = vec![
            make_echo(
                "o1",
                "Nightmare: Mourning Aix",
                EchoCost::Cost4,
                "Eternal Radiance",
                MainStatKind::CritRate,
                0.22,
                vec![(SubstatKind::CritRate, 0.105)],
            ),
            make_echo(
                "o2",
                "Capitaneus",
                EchoCost::Cost3,
                "Eternal Radiance",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![(SubstatKind::CritRate, 0.105)],
            ),
            make_echo(
                "o3",
                "Lightcrusher",
                EchoCost::Cost3,
                "Eternal Radiance",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![],
            ),
            make_echo(
                "o4",
                "Clang Bang",
                EchoCost::Cost1,
                "Eternal Radiance",
                MainStatKind::AtkPct,
                0.18,
                vec![],
            ),
            make_echo(
                "o5",
                "Cruisewing",
                EchoCost::Cost1,
                "Eternal Radiance",
                MainStatKind::AtkPct,
                0.18,
                vec![],
            ),
        ];
        let input_overcap = DpsOptimizeEchoesInput {
            resonator: res,
            weapon: overcap_weapon,
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 12,
                max_slots: 5,
                required_sonata: Some(("Eternal Radiance".to_string(), 5)),
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 1,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: true,
            top_n: 1,
        };
        let result_overcap =
            optimize_echoes_for_dps(&echoes_overcap, &input_overcap).expect("overcap opt");
        let top_overcap = &result_overcap.loadouts[0];
        assert!(top_overcap.aggregated_stats.crit_rate > 1.005);
        let warning = top_overcap
            .crit_ratio_warning
            .as_deref()
            .expect("overcap warning must be populated");
        assert!(warning.contains("Sur-cap Crit Rate"));
        // At >100% CR, adding more CritRate yields 0% DPS gain!
        let overcap_cr_gain = result_overcap
            .top_substat_sensitivity
            .iter()
            .find(|g| g.substat == SubstatKind::CritRate)
            .expect("CritRate entry present");
        assert!(approx_eq(overcap_cr_gain.dps_gain_pct, 0.0, 1e-9));
    }

    #[test]
    fn optimize_team_echoes_conflict_free_guarantees_zero_overlap_and_priority_order() {
        let member_a = ResonatorStats {
            id: "phrolova".to_string(),
            name: "Phrolova".to_string(),
            element: Element::Havoc,
            level: 90,
            base_atk: 438.0,
            base_hp: 10500.0,
            base_def: 1180.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
        };
        let member_b = ResonatorStats {
            id: "cantarella".to_string(),
            name: "Cantarella".to_string(),
            element: Element::Havoc,
            level: 90,
            base_atk: 390.0,
            base_hp: 11200.0,
            base_def: 1200.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
        };
        let member_c = ResonatorStats {
            id: "danjin".to_string(),
            name: "Danjin".to_string(),
            element: Element::Havoc,
            level: 90,
            base_atk: 340.0,
            base_hp: 9800.0,
            base_def: 1050.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
        };

        let weapon = WeaponStats {
            id: "havoc_rect".to_string(),
            name: "Havoc Rectifier".to_string(),
            base_atk: 500.0,
            atk_pct: 0.12,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.12,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        };

        // Shared Havoc Sonata pool with one clearly dominant god-roll Cost-4 ("c4_god")
        // and two weaker Cost-4 pieces, plus Cost-3 and Cost-1 pieces.
        let inventory = vec![
            make_echo(
                "c4_god",
                "Nightmare: Crownless",
                EchoCost::Cost4,
                "Midnight Veil",
                MainStatKind::CritRate,
                0.22,
                vec![
                    (SubstatKind::CritRate, 0.105),
                    (SubstatKind::CritDmg, 0.21),
                    (SubstatKind::AtkPct, 0.116),
                ],
            ),
            make_echo(
                "c4_mid",
                "Dreamless",
                EchoCost::Cost4,
                "Midnight Veil",
                MainStatKind::CritRate,
                0.22,
                vec![(SubstatKind::CritDmg, 0.15)],
            ),
            make_echo(
                "c4_low",
                "Lorelei",
                EchoCost::Cost4,
                "Midnight Veil",
                MainStatKind::AtkPct,
                0.33,
                vec![(SubstatKind::FlatAtk, 40.0)],
            ),
            make_echo(
                "c3_a",
                "Havoc Dreadmane",
                EchoCost::Cost3,
                "Midnight Veil",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![(SubstatKind::CritRate, 0.084)],
            ),
            make_echo(
                "c3_b",
                "Tambourinist",
                EchoCost::Cost3,
                "Midnight Veil",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![(SubstatKind::CritDmg, 0.168)],
            ),
            make_echo(
                "c3_c",
                "Roseshroom",
                EchoCost::Cost3,
                "Midnight Veil",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![(SubstatKind::AtkPct, 0.09)],
            ),
            make_echo(
                "c1_a",
                "Havoc Warrior",
                EchoCost::Cost1,
                "Midnight Veil",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::CritRate, 0.075)],
            ),
            make_echo(
                "c1_b",
                "Chirpuff",
                EchoCost::Cost1,
                "Midnight Veil",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::CritDmg, 0.15)],
            ),
            make_echo(
                "c1_c",
                "Excarat",
                EchoCost::Cost1,
                "Midnight Veil",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::FlatAtk, 50.0)],
            ),
        ];

        let make_member = |resonator: ResonatorStats| TeamEchoAllocationMemberInput {
            resonator,
            weapon: weapon.clone(),
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            constraints: OptimizerConstraints {
                max_cost: 8,
                max_slots: 3,
                required_sonata: None,
                min_energy_regen_bonus: 0.0,
                resonator_id: None,
                top_n: 1,
                ..OptimizerConstraints::default()
            },
            active_buffs: ActiveBuffs::default(),
        };

        // Run 1: Phrolova (#1) -> Cantarella (#2) -> Danjin (#3)
        let input_abc = TeamEchoAllocationInput {
            members: vec![
                make_member(member_a.clone()),
                make_member(member_b.clone()),
                make_member(member_c.clone()),
            ],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        };
        let res_abc = optimize_team_echoes_conflict_free(&inventory, &input_abc)
            .expect("3-member conflict-free allocation");
        assert!(res_abc.all_members_satisfied);
        assert_eq!(res_abc.allocations.len(), 3);
        assert_eq!(res_abc.allocations[0].priority_rank, 1);
        assert_eq!(res_abc.allocations[1].priority_rank, 2);
        assert_eq!(res_abc.allocations[2].priority_rank, 3);

        // Strict zero-overlap invariant across all 3 members!
        let mut seen_echo_ids: HashSet<String> = HashSet::new();
        for alloc in &res_abc.allocations {
            let loadout = alloc.loadout.as_ref().expect("member satisfied");
            assert!(alloc.warning.is_none());
            for eid in &loadout.echo_ids {
                assert!(
                    seen_echo_ids.insert(eid.clone()),
                    "echo '{eid}' was assigned to more than one team member!"
                );
            }
        }
        assert_eq!(res_abc.total_echoes_assigned, seen_echo_ids.len());
        assert!(res_abc.allocations[0]
            .loadout
            .as_ref()
            .expect("phrolova loadout")
            .echo_ids
            .contains(&"c4_god".to_string()));
        assert!(!res_abc.allocations[1]
            .loadout
            .as_ref()
            .expect("cantarella loadout")
            .echo_ids
            .contains(&"c4_god".to_string()));

        // Run 2: Swap priority so Cantarella (#1) picks before Phrolova (#2)
        let input_bac = TeamEchoAllocationInput {
            members: vec![
                make_member(member_b),
                make_member(member_a),
                make_member(member_c),
            ],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        };
        let res_bac = optimize_team_echoes_conflict_free(&inventory, &input_bac)
            .expect("swapped priority allocation");
        assert!(res_bac.allocations[0]
            .loadout
            .as_ref()
            .expect("cantarella #1 loadout")
            .echo_ids
            .contains(&"c4_god".to_string()));
        assert!(!res_bac.allocations[1]
            .loadout
            .as_ref()
            .expect("phrolova #2 loadout")
            .echo_ids
            .contains(&"c4_god".to_string()));
    }

    #[test]
    fn optimize_team_echoes_respects_external_locks_ignores_team_locks_and_warns_when_unsatisfied()
    {
        let m1 = jinhsi();
        let m2 = zhezhi();
        let weapon = WeaponStats {
            id: "ages_of_harvest".to_string(),
            name: "Ages of Harvest".to_string(),
            base_atk: 587.5,
            atk_pct: 0.0,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.243,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.12,
        };

        let mut team_locked_god = make_echo(
            "e_team_locked",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![(SubstatKind::CritRate, 0.105), (SubstatKind::CritDmg, 0.21)],
        );
        // Locked by teammate Zhezhi (using capitalized display name like OCR import)
        team_locked_god.locked_by_resonator = Some("Zhezhi".to_string());

        let mut external_locked_god = make_echo(
            "e_external_locked",
            "Mourning Aix",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![(SubstatKind::CritRate, 0.105), (SubstatKind::CritDmg, 0.21)],
        );
        // Locked by external non-team Resonator Changli -> MUST NEVER be stolen!
        external_locked_god.locked_by_resonator = Some("changli".to_string());

        let unlocked_piece = make_echo(
            "e_free",
            "Lightcrusher",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![(SubstatKind::AtkPct, 0.09)],
        );

        let inventory = vec![team_locked_god, external_locked_god, unlocked_piece];

        let make_member = |res: ResonatorStats, req_sonata: Option<(String, u8)>| {
            let res_id = res.id.clone();
            TeamEchoAllocationMemberInput {
                resonator: res,
                weapon: weapon.clone(),
                scaling_stat: ScalingStat::Atk,
                primary_damage_kind: DamageKind::Skill,
                constraints: OptimizerConstraints {
                    max_cost: 4,
                    max_slots: 1,
                    required_sonata: req_sonata,
                    min_energy_regen_bonus: 0.0,
                    resonator_id: Some(res_id),
                    top_n: 1,
                    ..OptimizerConstraints::default()
                },
                active_buffs: ActiveBuffs::default(),
            }
        };

        // ignore_existing_team_locks = true: Jinhsi (#1) can take Zhezhi's echo,
        // Zhezhi (#2) gets e_free, and neither can touch Changli's external echo!
        let input_free = TeamEchoAllocationInput {
            members: vec![make_member(m1.clone(), None), make_member(m2.clone(), None)],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        };
        let res_free = optimize_team_echoes_conflict_free(&inventory, &input_free)
            .expect("team lock redistribution");
        assert!(res_free.all_members_satisfied);
        assert_eq!(
            res_free.allocations[0]
                .loadout
                .as_ref()
                .expect("jinhsi loadout")
                .echo_ids,
            vec!["e_team_locked".to_string()]
        );
        assert_eq!(
            res_free.allocations[1]
                .loadout
                .as_ref()
                .expect("zhezhi loadout")
                .echo_ids,
            vec!["e_free".to_string()]
        );
        assert_eq!(res_free.total_echoes_assigned, 2);

        // ignore_existing_team_locks = false: Jinhsi (#1) cannot take Zhezhi's locked echo,
        // so Jinhsi takes e_free, leaving Zhezhi with no eligible echo (since lock string "Zhezhi" != "zhezhi")
        // or if locked by "zhezhi", Zhezhi keeps it!
        let mut inventory_exact_lock = inventory.clone();
        inventory_exact_lock[0].locked_by_resonator = Some("zhezhi".to_string());
        let input_strict_locks = TeamEchoAllocationInput {
            members: vec![make_member(m1.clone(), None), make_member(m2.clone(), None)],
            apply_loadout_passives: false,
            ignore_existing_team_locks: false,
        };
        let res_strict =
            optimize_team_echoes_conflict_free(&inventory_exact_lock, &input_strict_locks)
                .expect("strict lock allocation");
        assert_eq!(
            res_strict.allocations[0]
                .loadout
                .as_ref()
                .expect("jinhsi gets only unlocked")
                .echo_ids,
            vec!["e_free".to_string()]
        );
        assert_eq!(
            res_strict.allocations[1]
                .loadout
                .as_ref()
                .expect("zhezhi keeps own locked echo")
                .echo_ids,
            vec!["e_team_locked".to_string()]
        );

        // Unsatisfied member produces loadout: None + clear warning + all_members_satisfied = false
        let input_unsatisfied = TeamEchoAllocationInput {
            members: vec![
                make_member(m1.clone(), None),
                make_member(m2.clone(), Some(("Freezing Frost".to_string(), 1))),
            ],
            apply_loadout_passives: true,
            ignore_existing_team_locks: true,
        };
        let res_partial = optimize_team_echoes_conflict_free(&inventory, &input_unsatisfied)
            .expect("partial allocation succeeds with warning");
        assert!(!res_partial.all_members_satisfied);
        assert!(res_partial.allocations[0].loadout.is_some());
        assert!(res_partial.allocations[1].loadout.is_none());
        let warning = res_partial.allocations[1]
            .warning
            .as_deref()
            .expect("unsatisfied warning present");
        assert!(warning.contains("Freezing Frost"));

        // Invalid inputs: empty members and duplicate resonator IDs
        let err_empty = optimize_team_echoes_conflict_free(
            &inventory,
            &TeamEchoAllocationInput {
                members: vec![],
                apply_loadout_passives: true,
                ignore_existing_team_locks: true,
            },
        );
        assert!(matches!(
            err_empty,
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        let mut m1_upper = m1.clone();
        m1_upper.id = "JINHSI".to_string();
        let err_dup = optimize_team_echoes_conflict_free(
            &inventory,
            &TeamEchoAllocationInput {
                members: vec![make_member(m1, None), make_member(m1_upper, None)],
                apply_loadout_passives: true,
                ignore_existing_team_locks: true,
            },
        );
        assert!(matches!(
            err_dup,
            Err(DomainError::InvalidEchoConstraint(_))
        ));
    }

    #[test]
    fn compare_weapon_options_extended_applies_independent_extra_buffs_and_er_bonus() {
        let jinhsi = jinhsi();
        let echo = make_echo(
            "e1",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![
                (SubstatKind::CritRate, 0.084),
                (SubstatKind::CritDmg, 0.168),
            ],
        );

        let opt_a = WeaponOption {
            label: "Ages R1 + S0".to_string(),
            weapon: weapon_crit_rate(),
        };
        let opt_b = WeaponOption {
            label: "Ages R1 + S2".to_string(),
            weapon: weapon_crit_rate(),
        };

        let seq_a = ActiveBuffs::default();
        let seq_b = ActiveBuffs {
            skill_dmg_bonus: 0.40,
            atk_pct: 0.12,
            energy_regen: 0.20,
            ..ActiveBuffs::default()
        };

        let steps = vec![RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Illuminous Epiphany".to_string(),
            damage_kind: DamageKind::Skill,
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
            required_sonata: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 1,
            ..OptimizerConstraints::default()
        };

        let result = compare_weapon_options_extended(
            &jinhsi,
            &[echo],
            &constraints,
            &opt_a,
            &opt_b,
            &seq_a,
            &seq_b,
            &steps,
            20.0,
            &EnemyProfile::standard(90, 0.10),
            1.20,
            true,
        )
        .expect("extended weapon comparison");

        assert_eq!(result.winner, ComparisonWinner::OptionB);
        assert!(result.option_b.team_dps > result.option_a.team_dps);
        // Option A has 1.00 ER (< 1.20 required => 0.20 deficit), Option B gets +0.20 ER from seq_b => 0.0 deficit!
        assert!(approx_eq(result.option_a.er_deficit, 0.20, 1e-9));
        assert!(approx_eq(result.option_b.er_deficit, 0.0, 1e-9));
    }

    #[test]
    fn optimize_echoes_for_dps_projects_unmaxed_plus10_double_crit_above_mediocre_plus25() {
        let resonator = jinhsi();
        let weapon = weapon_crit_rate();

        // +10 Double Crit Cost-4 (main stat Lv10 Crit DMG 23.5%, 2/5 substats)
        let promising_plus10 = make_echo(
            "jue-plus10-dc",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.235,
            vec![
                (SubstatKind::CritRate, 0.087),
                (SubstatKind::CritDmg, 0.174),
            ],
        );

        // Mediocre +25 Cost-4 (main stat Lv25 Crit DMG 44.0%, 5/5 substats with only 1 low Crit + dead stats)
        let mediocre_plus25 = make_echo(
            "jue-plus25-med",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![
                (SubstatKind::CritRate, 0.063),
                (SubstatKind::AtkPct, 0.071),
                (SubstatKind::FlatHp, 390.0),
                (SubstatKind::FlatDef, 50.0),
                (SubstatKind::DefPct, 0.090),
            ],
        );

        let inventory = vec![promising_plus10, mediocre_plus25];

        // Exact Lv25-only comparison (default false): +25 piece wins because of 44% vs 23.5% Crit DMG main stat
        let exact_input = DpsOptimizeEchoesInput {
            resonator: resonator.clone(),
            weapon: weapon.clone(),
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 2,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: false,
            top_n: 2,
        };
        let exact_res = optimize_echoes_for_dps(&inventory, &exact_input).expect("exact dps opt");
        assert_eq!(exact_res.loadouts[0].echo_ids, vec!["jue-plus25-med"]);

        // Projected +0..+25 EV comparison (true): +10 Double Crit upgrades main stat to 44% + EV substats and wins!
        let mut projected_input = exact_input;
        projected_input.constraints.project_unmaxed_to_25 = true;
        let proj_res =
            optimize_echoes_for_dps(&inventory, &projected_input).expect("projected dps opt");
        assert_eq!(proj_res.loadouts[0].echo_ids, vec!["jue-plus10-dc"]);
        assert!(proj_res.loadouts[0].expected_damage > proj_res.loadouts[1].expected_damage);
    }

    #[test]
    fn multiplicative_outro_amp_and_echo_coordinated_dmg_scale_rotation_accurately() {
        let res = jinhsi();
        let wpn = weapon_crit_rate(); // +12% dmg_bonus
        let echo = make_echo(
            "e_spec",
            "Jue",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![],
        );

        let mk_input = |buffs: ActiveBuffs, kind: DamageKind| TeamRotationInput {
            name: "Amp vs Additive".to_string(),
            target_duration_secs: 10.0,
            members: vec![TeamMemberBuild {
                resonator: res.clone(),
                weapon: wpn.clone(),
                echoes: vec![echo.clone()],
                min_energy_regen: 1.0,
            }],
            steps: vec![RotationStep {
                resonator_id: res.id.clone(),
                label: "Hit".to_string(),
                damage_kind: kind,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 5.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: buffs,
                negative_status: None,
            }],
            enemy: EnemyProfile::standard(90, 0.10),
            toa_target: None,
            apply_loadout_passives: false,
            negative_status_procs: Vec::new(),
        };

        // Existing DMG% = 0.12 (weapon) + 0.30 (Cost3) = 0.42 => bracket 1.42
        // Additive +38% Basic DMG => 1.80x
        // Multiplicative +38% Basic Amp (Sanhua Outro) => 1.42 * 1.38 = 1.9596x!
        let add_res = evaluate_team_rotation(&mk_input(
            ActiveBuffs {
                basic_dmg_bonus: 0.38,
                ..ActiveBuffs::default()
            },
            DamageKind::Basic,
        ))
        .expect("additive basic");
        let amp_res = evaluate_team_rotation(&mk_input(
            ActiveBuffs {
                basic_amp: 0.38,
                ..ActiveBuffs::default()
            },
            DamageKind::Basic,
        ))
        .expect("multiplicative basic amp");
        assert!(approx_eq(
            amp_res.total_damage / add_res.total_damage,
            (1.42 * 1.38) / 1.80,
            1e-9
        ));

        // Echo & Coordinated DMG% and Amp brackets apply cleanly
        let base_echo = evaluate_team_rotation(&mk_input(ActiveBuffs::default(), DamageKind::Echo))
            .expect("base echo");
        let buffed_echo = evaluate_team_rotation(&mk_input(
            ActiveBuffs {
                echo_dmg_bonus: 0.35,
                echo_amp: 0.20,
                elemental_amp: 0.20,
                ..ActiveBuffs::default()
            },
            DamageKind::Echo,
        ))
        .expect("buffed echo");
        assert!(approx_eq(
            buffed_echo.total_damage / base_echo.total_damage,
            ((1.42 + 0.35) * (1.0 + 0.20 + 0.20)) / 1.42,
            1e-9
        ));

        let base_coord =
            evaluate_team_rotation(&mk_input(ActiveBuffs::default(), DamageKind::Coordinated))
                .expect("base coord");
        let buffed_coord = evaluate_team_rotation(&mk_input(
            ActiveBuffs {
                coordinated_dmg_bonus: 0.80,
                coordinated_amp: 0.25,
                ..ActiveBuffs::default()
            },
            DamageKind::Coordinated,
        ))
        .expect("buffed coord");
        assert!(approx_eq(
            buffed_coord.total_damage / base_coord.total_damage,
            ((1.42 + 0.80) * 1.25) / 1.42,
            1e-9
        ));
    }

    #[test]
    fn estimate_refarm_gains_applies_loadout_passives_and_snaps_strong_rolls() {
        let res = jinhsi();
        let wpn = weapon_crit_rate();
        // 5p Celestial Light + Jue Main-Slot (+40% Spectro + 16% Skill!)
        let equipped = vec![
            make_echo(
                "e1",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![(SubstatKind::FlatHp, 390.0)],
            ),
            make_echo(
                "e2",
                "Mourning Aix",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![(SubstatKind::CritRate, 0.087)],
            ),
            make_echo(
                "e3",
                "Lightcrusher",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![(SubstatKind::CritDmg, 0.174)],
            ),
            make_echo(
                "e4",
                "Zig Zag",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::AtkPct, 0.094)],
            ),
            make_echo(
                "e5",
                "Clang Bang",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![(SubstatKind::SkillDmgPct, 0.094)],
            ),
        ];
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
        let enemy = EnemyProfile::standard(90, 0.10);

        let estimates = estimate_refarm_gains(
            &res,
            &wpn,
            &equipped,
            &[SubstatKind::CritRate, SubstatKind::CritDmg],
            &steps,
            20.0,
            &enemy,
        )
        .expect("refarm with passives");

        // Compare baseline current_dps against explicit solo rotation WITH passives
        let refs: Vec<&Echo> = equipped.iter().collect();
        let totals = UnbuffedStatTotals::from_loadout(&res, &wpn, &refs).expect("totals");
        let passives =
            evaluate_echo_loadout_passives(&refs, res.element, totals.energy_regen, Some(&res.id));
        let expected_current_dps = evaluate_solo_rotation_damage(
            &res,
            &wpn,
            &refs,
            Some(&passives.combined_buffs),
            &steps,
            &enemy,
        )
        .expect("solo dmg with passives")
            / 20.0;
        let without_passives_dps =
            evaluate_solo_rotation_damage(&res, &wpn, &refs, None, &steps, &enemy)
                .expect("solo dmg without passives")
                / 20.0;
        assert!(approx_eq(
            estimates[0].current_dps,
            expected_current_dps,
            1e-9
        ));
        assert!(estimates[0].current_dps > without_passives_dps);

        // Verify nearest_legal_roll_value snaps 75th-percentile to canonical tiers
        assert!(approx_eq(
            nearest_legal_roll_value(SubstatKind::CritRate, 0.063 + 0.75 * (0.105 - 0.063)),
            0.093,
            1e-12
        ));
        assert!(approx_eq(
            nearest_legal_roll_value(SubstatKind::CritDmg, 0.126 + 0.75 * (0.210 - 0.126)),
            0.186,
            1e-12
        ));
        assert!(approx_eq(
            nearest_legal_roll_value(SubstatKind::AtkPct, 0.064 + 0.75 * (0.116 - 0.064)),
            0.101,
            1e-12
        ));
    }

    #[test]
    fn apply_build_scaling_to_rotation_steps_and_plus20_ev_dps_opt() {
        let steps = vec![
            RotationStep {
                resonator_id: "jinhsi".to_string(),
                label: "Skill".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 10.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
            RotationStep {
                resonator_id: "zhezhi".to_string(),
                label: "Coordinated".to_string(),
                damage_kind: DamageKind::Coordinated,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 2.0,
                hits: 5,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
        ];

        // Scale only Jinhsi (Skill Lv.6 = 0.731x, 10 bonus nodes = +12% ATK & +10% DMG)
        let scaled = apply_build_scaling_to_rotation_steps(
            &steps,
            "jinhsi",
            Some([1, 6, 1, 1, 1]),
            Some(10),
        );
        assert!(approx_eq(scaled[0].skill_multiplier, 10.0 * 0.731, 1e-9));
        assert!(approx_eq(scaled[0].step_buffs.atk_pct, 0.12, 1e-9));
        assert!(approx_eq(
            scaled[0].step_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        // Zhezhi step must remain completely untouched
        assert_eq!(scaled[1], steps[1]);

        // Ensure optimize_echoes_for_dps handles a +20 echo missing 3+ desired stats cleanly (no TooManySubstats!)
        let plus20_echo = make_echo(
            "p20-4-dead",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.35,
            vec![
                (SubstatKind::FlatHp, 390.0),
                (SubstatKind::FlatDef, 50.0),
                (SubstatKind::DefPct, 0.109),
                (SubstatKind::BasicDmgPct, 0.079),
            ],
        );
        let dps_input = DpsOptimizeEchoesInput {
            resonator: jinhsi(),
            weapon: weapon_crit_rate(),
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            active_buffs: ActiveBuffs::default(),
            constraints: OptimizerConstraints {
                max_cost: 4,
                max_slots: 1,
                top_n: 1,
                project_unmaxed_to_25: true,
                ..OptimizerConstraints::default()
            },
            apply_loadout_passives: true,
            top_n: 1,
        };
        let res = optimize_echoes_for_dps(&[plus20_echo], &dps_input)
            .expect("+20 EV projection with >5 synthetic entries must succeed");
        assert_eq!(res.loadouts.len(), 1);
        assert!(res.loadouts[0].expected_damage > 0.0);
    }

    #[test]
    fn waveplate_priority_planner_ranks_high_roi_skills_above_low_weight_skills() {
        let res = jinhsi();
        let wpn = weapon_crit_rate();
        let enemy = EnemyProfile::standard(90, 0.10);

        let steps = vec![
            RotationStep {
                resonator_id: res.id.clone(),
                label: "Liberation Burst".to_string(),
                damage_kind: DamageKind::Liberation,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 16.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
            RotationStep {
                resonator_id: res.id.clone(),
                label: "Skill Combo".to_string(),
                damage_kind: DamageKind::Skill,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 4.0,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
            RotationStep {
                resonator_id: res.id.clone(),
                label: "Intro Hit".to_string(),
                damage_kind: DamageKind::Intro,
                scaling_stat: ScalingStat::Atk,
                skill_multiplier: 0.8,
                hits: 1,
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            },
        ];

        let echoes = vec![
            make_echo(
                "wp-e1",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![
                    (SubstatKind::CritRate, 0.069),
                    (SubstatKind::FlatHp, 390.0),
                    (SubstatKind::FlatDef, 50.0),
                    (SubstatKind::DefPct, 0.090),
                    (SubstatKind::HpPct, 0.071),
                ],
            ),
            make_echo(
                "wp-e2",
                "Mourning Aix",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    (SubstatKind::CritRate, 0.087),
                    (SubstatKind::CritDmg, 0.174),
                    (SubstatKind::AtkPct, 0.094),
                    (SubstatKind::EnergyRegen, 0.092),
                    (SubstatKind::LiberationDmgPct, 0.086),
                ],
            ),
        ];

        let input = WaveplatePriorityInput {
            resonator_lvl90: res,
            weapon_lvl90: wpn,
            scaling_stat: ScalingStat::Atk,
            current_level: 80,
            current_weapon_level: 80,
            current_forte_levels: [6, 6, 6, 6, 6],
            current_forte_bonus_nodes: 6,
            echoes,
            rotation_steps: steps,
            rotation_duration_secs: 20.0,
            extra_buffs: ActiveBuffs::default(),
            enemy,
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::LiberationDmgPct,
                SubstatKind::EnergyRegen,
            ],
        };

        let report = evaluate_waveplate_upgrade_plan(&input).expect("valid waveplate plan");
        assert_eq!(report.resonator_name, "Jinhsi");
        assert!(report.baseline_dps > 0.0);
        assert!(report.recommendations.len() >= 5);
        assert!(report.top_pick_summary.contains("Priorité #1"));

        // Must be sorted descending by dps_gain_per_100_wp
        for pair in report.recommendations.windows(2) {
            assert!(
                pair[0].dps_gain_per_100_wp >= pair[1].dps_gain_per_100_wp - 1e-9,
                "recommendations not sorted: {} ({}) before {} ({})",
                pair[0].id,
                pair[0].dps_gain_per_100_wp,
                pair[1].id,
                pair[1].dps_gain_per_100_wp
            );
        }

        let lib_opt = report
            .recommendations
            .iter()
            .find(|opt| opt.id == "forte_liberation_8")
            .expect("Liberation 6->8 option must be present");
        let intro_opt = report
            .recommendations
            .iter()
            .find(|opt| opt.id == "forte_intro_8")
            .expect("Intro 6->8 option must be present");
        assert!(
            lib_opt.dps_gain_per_100_wp > intro_opt.dps_gain_per_100_wp,
            "high-weight Liberation ({:.2}/100WP) must beat low-weight Intro ({:.2}/100WP)",
            lib_opt.dps_gain_per_100_wp,
            intro_opt.dps_gain_per_100_wp
        );
        assert_eq!(lib_opt.estimated_waveplates, 200);
        assert!(approx_eq(lib_opt.estimated_days, 0.83, 1e-9));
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
            .any(|opt| opt.category == WaveplateUpgradeCategory::ForteBonusNodes));
        assert!(report
            .recommendations
            .iter()
            .any(|opt| opt.category == WaveplateUpgradeCategory::EchoRefarm));
    }

    #[test]
    fn waveplate_priority_planner_maxed_resonator_recommends_only_echo_refarm() {
        let res = jinhsi();
        let wpn = weapon_crit_rate();
        let enemy = EnemyProfile::standard(90, 0.10);

        let steps = vec![RotationStep {
            resonator_id: res.id.clone(),
            label: "Skill Nuke".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 12.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];

        // Weak echo with only flat/DEF dead rolls -> strong refarm gain available
        let weak_echo = make_echo(
            "wp-weak-1",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![
                (SubstatKind::FlatHp, 360.0),
                (SubstatKind::FlatDef, 50.0),
                (SubstatKind::DefPct, 0.090),
                (SubstatKind::HpPct, 0.071),
                (SubstatKind::BasicDmgPct, 0.071),
            ],
        );

        let input = WaveplatePriorityInput {
            resonator_lvl90: res,
            weapon_lvl90: wpn,
            scaling_stat: ScalingStat::Atk,
            current_level: 90,
            current_weapon_level: 90,
            current_forte_levels: [10, 10, 10, 10, 10],
            current_forte_bonus_nodes: 10,
            echoes: vec![weak_echo],
            rotation_steps: steps,
            rotation_duration_secs: 20.0,
            extra_buffs: ActiveBuffs::default(),
            enemy,
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::SkillDmgPct,
                SubstatKind::EnergyRegen,
            ],
        };

        let report = evaluate_waveplate_upgrade_plan(&input).expect("maxed resonator plan");
        assert_eq!(report.recommendations.len(), 1);
        assert_eq!(
            report.recommendations[0].category,
            WaveplateUpgradeCategory::EchoRefarm
        );
        assert_eq!(report.recommendations[0].estimated_waveplates, 600);
        assert!(approx_eq(
            report.recommendations[0].estimated_days,
            2.5,
            1e-9
        ));
        assert!(report.recommendations[0].dps_gain_pct > 5.0);
        assert!(report.top_pick_summary.contains("Re-farm Écho"));

        // Invalid level / forte / bonus nodes must fail cleanly
        let mut bad_level = input.clone();
        bad_level.current_level = 91;
        assert!(matches!(
            evaluate_waveplate_upgrade_plan(&bad_level),
            Err(DomainError::InvalidLevel(91))
        ));

        let mut bad_nodes = input;
        bad_nodes.current_forte_bonus_nodes = 11;
        assert!(matches!(
            evaluate_waveplate_upgrade_plan(&bad_nodes),
            Err(DomainError::InvalidStat {
                field: "current_forte_bonus_nodes",
                ..
            })
        ));
    }

    #[test]
    fn team_rotation_havoc_bane_def_shred_boosts_direct_hits_and_accumulates_status_procs() {
        let base_member = TeamMemberBuild {
            resonator: jinhsi(),
            weapon: weapon_crit_rate(),
            echoes: vec![make_echo(
                "e_c4",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![(SubstatKind::CritRate, 0.084), (SubstatKind::AtkPct, 0.094)],
            )],
            min_energy_regen: 1.0,
        };
        let step = RotationStep {
            resonator_id: "jinhsi".to_string(),
            label: "Illuminous Epiphany".to_string(),
            damage_kind: DamageKind::Skill,
            scaling_stat: ScalingStat::Atk,
            skill_multiplier: 12.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        };
        let enemy = EnemyProfile::standard(100, 0.10);

        let baseline_input = TeamRotationInput {
            name: "Baseline".to_string(),
            target_duration_secs: 25.0,
            members: vec![base_member],
            steps: vec![step],
            enemy,
            toa_target: Some(ToaClearTarget {
                total_hp: 1_000_000.0,
                time_limit_secs: 120,
            }),
            apply_loadout_passives: false,
            negative_status_procs: Vec::new(),
        };
        let baseline = evaluate_team_rotation(&baseline_input).expect("baseline rotation");
        assert_eq!(baseline.negative_status_total_damage, 0.0);
        assert_eq!(baseline.negative_status_dps, 0.0);
        assert_eq!(baseline.havoc_bane_def_reduction_pct, 0.0);
        assert!(baseline.negative_status_breakdown.is_empty());

        // Add Havoc Bane (6 stacks -> -12% enemy DEF) + Spectro Frazzle (10 stacks, +100% amp, 6 ticks)
        // + Aero Erosion (6 stacks, 4 ticks, custom 40% Aero RES override).
        let with_status_input = TeamRotationInput {
            negative_status_procs: vec![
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
                    ticks: 6,
                    status_amplification: 1.0,
                    enemy_resistance: None,
                },
                NegativeStatusProcSpec {
                    kind: NegativeStatusKind::AeroErosion,
                    applicator_level: 90,
                    stacks: 6,
                    ticks: 4,
                    status_amplification: 0.0,
                    enemy_resistance: Some(0.40),
                },
            ],
            ..baseline_input
        };
        let with_status = evaluate_team_rotation(&with_status_input).expect("status rotation");

        // Havoc Bane at 6 stacks applies -12% DEF reduction team-wide, boosting direct hit damage!
        assert!(approx_eq(
            with_status.havoc_bane_def_reduction_pct,
            12.0,
            1e-9
        ));
        assert!(
            with_status.step_breakdown[0].average_damage
                > baseline.step_breakdown[0].average_damage
        );
        let expected_def_ratio = (1520.0 / (1520.0 + 1592.0 * 0.88)) / (1520.0 / (1520.0 + 1592.0));
        assert!(approx_eq(
            with_status.step_breakdown[0].average_damage
                / baseline.step_breakdown[0].average_damage,
            expected_def_ratio,
            1e-9
        ));

        // Status breakdown entries & totals accumulate cleanly into total_damage and team_dps
        assert_eq!(with_status.negative_status_breakdown.len(), 3);
        assert!(approx_eq(
            with_status.negative_status_breakdown[0].def_reduction_applied,
            0.12,
            1e-9
        ));
        assert_eq!(
            with_status.negative_status_breakdown[1].def_reduction_applied,
            0.0
        );
        let sum_status: f64 = with_status
            .negative_status_breakdown
            .iter()
            .map(|e| e.total_damage)
            .sum();
        assert!(approx_eq(
            with_status.negative_status_total_damage,
            sum_status,
            1e-9
        ));
        assert!(approx_eq(
            with_status.negative_status_dps,
            sum_status / 25.0,
            1e-9
        ));
        assert!(approx_eq(
            with_status.total_damage,
            with_status.step_breakdown[0].average_damage + sum_status,
            1e-9
        ));
        assert!(approx_eq(
            with_status.team_dps,
            with_status.total_damage / 25.0,
            1e-9
        ));
        assert!(with_status.team_dps > baseline.team_dps);

        // Aero Erosion with 40% RES override deals 0.6/0.9 = 2/3 of what it would deal at 10% RES
        let mut aero_enemy_10 = enemy;
        aero_enemy_10.def_reduction = 0.12;
        let expected_aero_10 = calculate_canonical_negative_status_proc(
            NegativeStatusKind::AeroErosion,
            90,
            6,
            0.0,
            &aero_enemy_10,
        )
        .expect("aero 10% res");
        assert!(approx_eq(
            with_status.negative_status_breakdown[2].damage_per_tick,
            expected_aero_10.average * (0.60 / 0.90),
            1e-9
        ));
    }
}
