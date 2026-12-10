//! Deterministic multi-character theorycraft simulation engine supporting
//! canonical `Standard` and `Quickswap` rotations, targeted Outro routing,
//! stat-to-stat conversions, Coordinated Attack stack synergies, Negative Status
//! synergies, and Energy Regen deficit downtime modeling.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::damage::{
    calculate_canonical_negative_status_proc, calculate_direct_hit, havoc_bane_def_reduction,
    DirectHitInput, NegativeStatusKind,
};
use crate::echo::Echo;
use crate::error::DomainError;
use crate::model::{DamageKind, Element, EnemyProfile, ResonatorStats, ScalingStat, WeaponStats};
use crate::stats::{
    evaluate_echo_loadout_passives, forte_bonus_nodes_buffs, forte_skill_level_multiplier,
    scale_resonator_stats_for_level, scale_weapon_stats_for_level, ActiveBuffs,
    EchoLoadoutPassiveBreakdown, UnbuffedStatTotals,
};

/// Floating-point tolerance for ER threshold and quickswap savings comparisons.
const EPSILON: f64 = 1e-9;

/// Minimum seconds of total rotation time saved to consider `Quickswap` active.
const MIN_QUICKSWAP_SAVINGS_SECS: f64 = 0.5;

/// Uptime multiplier applied to swap-ended (non-teamwide) Outros during active `Quickswap`.
const QUICKSWAP_NON_TEAMWIDE_OUTRO_UPTIME: f64 = 0.60;

/// Funneling downtime added per `100%` Energy Regen deficit (`6.0s` per `100%` ER missing).
const ER_DEFICIT_DOWNTIME_SECS_PER_100_PCT: f64 = 6.0;

/// Energy Regen requirement reduction (`-10%`) granted when a teammate has [`ArchetypeTag::Battery`].
const BATTERY_ER_REDUCTION_PCT: f64 = 10.0;

/// Base Jinhsi-style Incandescence stacks generated solo without Coordinated Attack teammates.
const BASE_COORDINATED_STACKS: f64 = 24.0;

/// Bonus Incandescence stacks granted by one off-element [`ArchetypeTag::CoordinatedAttacker`].
const OFF_ELEMENT_COORDINATED_BONUS_STACKS: f64 = 22.0;

/// Extra Incandescence stacks when a second off-element Coordinated Attacker is present.
const SECOND_OFF_ELEMENT_COORDINATED_BONUS_STACKS: f64 = 4.0;

/// Smaller Incandescence stack bonus from a same-element Coordinated Attacker (shared ICD).
const SAME_ELEMENT_COORDINATED_BONUS_STACKS: f64 = 6.0;

/// Maximum Incandescence stacks.
const MAX_COORDINATED_STACKS: f64 = 50.0;

/// Rotation execution style evaluated by [`simulate_canonical_team`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotationStyle {
    /// Traditional sequential hypercarry/swap rotation preserving full Outro uptime.
    #[default]
    Standard,
    /// Swap-cancel intensive rotation compressing field times at the cost of non-teamwide Outro uptime.
    Quickswap,
}

/// Canonical combat archetype and synergy tags attached to a Resonator's rotation profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchetypeTag {
    /// Primary on-field damage dealer.
    MainDps,
    /// Off-field or short-window burst sub-damage dealer / buffer.
    SubDps,
    /// Teamwide buffer / utility support.
    Support,
    /// Dedicated sustain / healer.
    Healer,
    /// Generates off-field Coordinated Attacks (e.g., Zhezhi, Yinlin, Mortefi, Yuanwu, Cantarella).
    CoordinatedAttacker,
    /// Gains meaningful rotation compression and/or extra casts via swap-cancels.
    QuickswapFriendly,
    /// Generates extra team energy, reducing teammates' ER requirement.
    Battery,
    /// Deals significant Echo Skill damage or triggers Echo Skill synergy casts.
    EchoSkillDps,
    /// Applies Spectro Frazzle stacks.
    SpectroFrazzleApplier,
    /// Consumes or scales directly with Spectro Frazzle stacks (e.g., Zani, Phoebe).
    SpectroFrazzleDetonator,
    /// Applies Aero Erosion stacks.
    AeroErosionApplier,
    /// Consumes or scales directly with Aero Erosion stacks (e.g., Cartethyia).
    AeroErosionDetonator,
    /// Applies Havoc Bane stacks (teamwide DEF reduction).
    HavocBaneApplier,
    /// Applies Glacio Chafe stacks.
    GlacioChafeApplier,
    /// Applies Electro Flare stacks.
    ElectroFlareApplier,
    /// Applies Fusion Burst stacks.
    FusionBurstApplier,
}

fn default_hits() -> u32 {
    1
}

fn default_quickswap_mv_multiplier() -> f64 {
    1.0
}

fn default_true() -> bool {
    true
}

/// A canonical aggregated action group executed within one full rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalRotationAction {
    /// Human-readable label for this action group (e.g., `"Illuminous Epiphany"`).
    pub label: String,
    /// Damage classification governing skill-type DMG% and Amplification brackets.
    pub damage_kind: DamageKind,
    /// Forte skill tree index (`0=Normal, 1=Skill, 2=Forte, 3=Liberation, 4=Intro, None=Echo/Outro`).
    #[serde(default)]
    pub forte_tree: Option<u8>,
    /// Primary stat scaling this action (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Total Lv.10 motion value for this action group across one canonical rotation.
    pub mv_lvl10: f64,
    /// Number of discrete hits composing this action group (metadata, `>= 1`).
    #[serde(default = "default_hits")]
    pub hits: u32,
    /// Action-local inherent buffs (e.g., skill-specific DMG% or Crit buffs).
    #[serde(default)]
    pub self_buffs: ActiveBuffs,
    /// When `true`, adds `incandescence_stacks * coordinated_stack_mv_bonus` to `mv_lvl10`.
    #[serde(default)]
    pub scales_with_coordinated_stacks: bool,
    /// Extra Lv.10 motion value added per Coordinated Attack / Incandescence stack.
    #[serde(default)]
    pub coordinated_stack_mv_bonus: f64,
}

/// Dynamic stat-to-stat conversion passive evaluated from a member's real aggregated stats.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StatConversionRule {
    /// Converts Energy Regen (decimal, e.g. `2.50` = 250% ER) into teamwide Crit Rate & Crit DMG.
    ErToTeamCrit {
        /// Lower ER bound (decimal) where the conversion begins (`0.0` for Shorekeeper's `ER / 2.50`).
        min_er: f64,
        /// Upper ER cap (decimal) where maximum Crit buffs are reached (e.g. `2.50`).
        max_er: f64,
        /// Maximum teamwide Crit Rate bonus as a decimal (e.g. `0.125`).
        max_crit_rate: f64,
        /// Maximum teamwide Crit DMG bonus as a decimal (e.g. `0.25`).
        max_crit_dmg: f64,
    },
    /// Converts Energy Regen above `min_er` up to `max_er` into flat ATK on the wearer (e.g., Brant).
    ErToSelfFlatAtk {
        /// ER threshold (decimal) above which flat ATK is granted (e.g. `1.50`).
        min_er: f64,
        /// Upper ER cap (decimal, e.g. `2.80`).
        max_er: f64,
        /// Flat ATK granted per `1%` (`0.01`) ER above `min_er`.
        atk_per_pct_er: f64,
        /// Maximum flat ATK granted by this conversion.
        cap_flat_atk: f64,
    },
    /// Converts Defense into teamwide Crit DMG (e.g., Mornye).
    DefToTeamCritDmg {
        /// Lower DEF bound where conversion starts.
        min_def: f64,
        /// Upper DEF cap where `max_crit_dmg` is reached.
        max_def: f64,
        /// Maximum teamwide Crit DMG bonus as a decimal.
        max_crit_dmg: f64,
    },
}

/// Declarative Outro / team-buff rule specifying scope, element/damage-kind gating, and buffs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TargetedOutroRule {
    /// When `true`, persists across swaps and applies to the whole team (`1.0` uptime even in Quickswap).
    pub is_teamwide: bool,
    /// When `Some(el)`, `element_amp`, `extra_buffs.elemental_dmg_bonus`, and `extra_buffs.res_shred`
    /// only apply to recipients matching `el`.
    pub target_element: Option<Element>,
    /// Multiplicative elemental Amplification applied when recipient matches `target_element`.
    pub element_amp: f64,
    /// When `Some(dk)`, `damage_kind_amp` only applies to actions of kind `dk`.
    pub target_damage_kind: Option<DamageKind>,
    /// Multiplicative skill-type Amplification for `target_damage_kind`.
    pub damage_kind_amp: f64,
    /// Multiplicative All-DMG Amplification (e.g. `+0.15` for Shorekeeper/Verina/Baizhi/Suisui/Iuno).
    pub all_dmg_amp: f64,
    /// Additional flat/stat/RES/DEF buffs granted alongside the Outro.
    pub extra_buffs: ActiveBuffs,
}

impl TargetedOutroRule {
    /// Returns `true` when this Outro grants no combat buffs at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.element_amp.abs() <= EPSILON
            && self.damage_kind_amp.abs() <= EPSILON
            && self.all_dmg_amp.abs() <= EPSILON
            && self.extra_buffs.is_zero()
    }
}

/// Canonical Negative Status application / detonation profile for one Resonator.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NegativeStatusContribution {
    /// Kind of Negative Status applied or amplified.
    pub status: NegativeStatusKind,
    /// Average stacks applied / maintained across one rotation.
    pub applied_stacks: u8,
    /// Number of status ticks/detonations triggered per rotation.
    #[serde(default)]
    pub detonation_procs: u32,
    /// Dedicated Negative Status damage amplification bonus (e.g., `+1.0` for +100% Frazzle/Erosion Amp).
    #[serde(default)]
    pub detonation_amp_bonus: f64,
}

/// Complete canonical rotation profile for a single Resonator (loaded from `data/v1/rotations.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalRotationProfile {
    /// Stable Resonator ID matching `resonators.json`.
    pub resonator_id: String,
    /// Combat role and synergy tags.
    #[serde(default)]
    pub archetype_tags: Vec<ArchetypeTag>,
    /// Standard sequential rotation field time in seconds.
    pub base_field_time_secs: f64,
    /// Compressed Quickswap field time in seconds.
    pub quickswap_field_time_secs: f64,
    /// Optional MV multiplier applied to this unit's actions when `Quickswap` is active (default `1.0`).
    #[serde(default = "default_quickswap_mv_multiplier")]
    pub quickswap_mv_multiplier: f64,
    /// Base Energy Regen percentage required for smooth cycling (e.g., `120.0` for 120%).
    pub er_requirement_base_pct: f64,
    /// Permanent or average-uptime inherent self-passives.
    #[serde(default)]
    pub self_passives: ActiveBuffs,
    /// Stat-to-stat conversion passives evaluated dynamically from aggregated stats.
    #[serde(default)]
    pub stat_conversions: Vec<StatConversionRule>,
    /// Outro / team-buff profile granted by this Resonator.
    #[serde(default)]
    pub outro_rule: TargetedOutroRule,
    /// Optional Negative Status application / amplification contribution.
    #[serde(default)]
    pub negative_status: Option<NegativeStatusContribution>,
    /// Ordered canonical action groups executed in one rotation.
    pub actions: Vec<CanonicalRotationAction>,
}

impl CanonicalRotationProfile {
    /// Validates all numeric invariants and bounds of this rotation profile.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.resonator_id.trim().is_empty() {
            return Err(DomainError::InvalidStat {
                field: "profile.resonator_id",
                value: 0.0,
            });
        }
        validate_positive("profile.base_field_time_secs", self.base_field_time_secs)?;
        validate_positive(
            "profile.quickswap_field_time_secs",
            self.quickswap_field_time_secs,
        )?;
        validate_positive(
            "profile.quickswap_mv_multiplier",
            self.quickswap_mv_multiplier,
        )?;
        if !self.er_requirement_base_pct.is_finite() || self.er_requirement_base_pct < 100.0 {
            return Err(DomainError::InvalidStat {
                field: "profile.er_requirement_base_pct",
                value: self.er_requirement_base_pct,
            });
        }
        self.self_passives.validate()?;
        validate_finite("outro_rule.element_amp", self.outro_rule.element_amp)?;
        validate_finite(
            "outro_rule.damage_kind_amp",
            self.outro_rule.damage_kind_amp,
        )?;
        validate_finite("outro_rule.all_dmg_amp", self.outro_rule.all_dmg_amp)?;
        self.outro_rule.extra_buffs.validate()?;

        for rule in &self.stat_conversions {
            match *rule {
                StatConversionRule::ErToTeamCrit {
                    min_er,
                    max_er,
                    max_crit_rate,
                    max_crit_dmg,
                } => {
                    validate_non_negative("stat_conversion.min_er", min_er)?;
                    validate_positive("stat_conversion.max_er", max_er)?;
                    if max_er <= min_er {
                        return Err(DomainError::InvalidStat {
                            field: "stat_conversion.max_er",
                            value: max_er,
                        });
                    }
                    validate_non_negative("stat_conversion.max_crit_rate", max_crit_rate)?;
                    validate_non_negative("stat_conversion.max_crit_dmg", max_crit_dmg)?;
                }
                StatConversionRule::ErToSelfFlatAtk {
                    min_er,
                    max_er,
                    atk_per_pct_er,
                    cap_flat_atk,
                } => {
                    validate_non_negative("stat_conversion.min_er", min_er)?;
                    validate_positive("stat_conversion.max_er", max_er)?;
                    if max_er <= min_er {
                        return Err(DomainError::InvalidStat {
                            field: "stat_conversion.max_er",
                            value: max_er,
                        });
                    }
                    validate_non_negative("stat_conversion.atk_per_pct_er", atk_per_pct_er)?;
                    validate_non_negative("stat_conversion.cap_flat_atk", cap_flat_atk)?;
                }
                StatConversionRule::DefToTeamCritDmg {
                    min_def,
                    max_def,
                    max_crit_dmg,
                } => {
                    validate_non_negative("stat_conversion.min_def", min_def)?;
                    validate_positive("stat_conversion.max_def", max_def)?;
                    if max_def <= min_def {
                        return Err(DomainError::InvalidStat {
                            field: "stat_conversion.max_def",
                            value: max_def,
                        });
                    }
                    validate_non_negative("stat_conversion.max_crit_dmg", max_crit_dmg)?;
                }
            }
        }

        if let Some(neg) = &self.negative_status {
            validate_finite(
                "negative_status.detonation_amp_bonus",
                neg.detonation_amp_bonus,
            )?;
        }

        for action in &self.actions {
            if action.label.trim().is_empty() {
                return Err(DomainError::InvalidStat {
                    field: "action.label",
                    value: 0.0,
                });
            }
            if let Some(tree) = action.forte_tree {
                if tree > 4 {
                    return Err(DomainError::InvalidStat {
                        field: "action.forte_tree",
                        value: f64::from(tree),
                    });
                }
            }
            validate_non_negative("action.mv_lvl10", action.mv_lvl10)?;
            if action.hits == 0 {
                return Err(DomainError::InvalidStat {
                    field: "action.hits",
                    value: 0.0,
                });
            }
            validate_non_negative(
                "action.coordinated_stack_mv_bonus",
                action.coordinated_stack_mv_bonus,
            )?;
            action.self_buffs.validate()?;
        }

        Ok(())
    }

    /// Returns `true` if this profile carries `tag`.
    #[must_use]
    pub fn has_tag(&self, tag: ArchetypeTag) -> bool {
        self.archetype_tags.contains(&tag)
    }

    /// Infers the dominant scaling stat from this profile's highest-MV action (defaults to `Atk`).
    #[must_use]
    pub fn primary_scaling_stat(&self) -> ScalingStat {
        self.actions
            .iter()
            .max_by(|a, b| a.mv_lvl10.total_cmp(&b.mv_lvl10))
            .map_or(ScalingStat::Atk, |action| action.scaling_stat)
    }
}

/// Complete build and canonical rotation profile for one team member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalTeamMemberInput {
    /// Level-90 base Resonator statistics.
    pub resonator_lvl90: ResonatorStats,
    /// Level-90 equipped Weapon statistics (at current Syntonization rank).
    pub weapon_lvl90: WeaponStats,
    /// Current Resonator level (`1..=90`, or up to `120` for trials).
    pub level: u8,
    /// Current Weapon level (`1..=90`).
    pub weapon_level: u8,
    /// Unlocked Resonance Chain sequence node (`0..=6`).
    pub sequence_node: u8,
    /// Pre-resolved cumulative buffs for `1..=sequence_node`.
    #[serde(default)]
    pub sequence_buffs: ActiveBuffs,
    /// Forte skill tree levels `[Normal, Skill, Forte, Liberation, Intro]` (`1..=10`).
    pub forte_levels: [u8; 5],
    /// Number of unlocked Forte bonus stat & inherent nodes (`0..=10`).
    pub forte_bonus_nodes_unlocked: u8,
    /// Equipped Echoes.
    #[serde(default)]
    pub echoes: Vec<Echo>,
    /// Canonical rotation profile for this Resonator.
    pub profile: CanonicalRotationProfile,
    /// Optional external buffs (e.g., ToA floor stage buffs or custom overrides).
    #[serde(default)]
    pub extra_buffs: ActiveBuffs,
}

/// Full input specification for [`simulate_canonical_team`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalTeamSimulationInput {
    /// Participating team members (`1..=3`).
    pub members: Vec<CanonicalTeamMemberInput>,
    /// Requested rotation style (`Standard` or `Quickswap`).
    #[serde(default)]
    pub rotation_style: RotationStyle,
    /// Target enemy defensive and elemental resistance profile.
    pub enemy: EnemyProfile,
    /// Whether to evaluate Sonata set bonuses and Main-Slot Echo passives automatically (default `true`).
    #[serde(default = "default_true")]
    pub apply_loadout_passives: bool,
}

/// Per-member damage, ER, and field-time output from [`simulate_canonical_team`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalMemberContribution {
    /// Resonator stable ID.
    pub resonator_id: String,
    /// Resonator display name.
    pub resonator_name: String,
    /// Expected direct damage contributed across one full rotation.
    pub total_damage: f64,
    /// Expected direct DPS contributed (`total_damage / rotation_secs`).
    pub dps: f64,
    /// Percentage share of total team damage (`0.0..=100.0`).
    pub dps_share_pct: f64,
    /// Effective Energy Regen percentage including weapon, Echoes, passives, and team buffs.
    pub effective_er_pct: f64,
    /// Effective ER requirement percentage after any Battery reduction.
    pub required_er_pct: f64,
    /// Energy Regen shortfall (`0.0` when met).
    pub er_deficit_pct: f64,
    /// Effective on-field time in seconds used for this rotation.
    pub field_time_secs: f64,
}

/// Complete deterministic simulation output from [`simulate_canonical_team`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalTeamSimulation {
    /// Requested rotation style.
    pub rotation_style: RotationStyle,
    /// `true` when `Quickswap` was requested and at least 2 members benefit from swap-cancels.
    pub effective_quickswap_active: bool,
    /// Total cycle duration in seconds (sum of member field times + ER deficit funneling downtime).
    pub rotation_secs: f64,
    /// Total expected team damage (direct hits + Negative Status procs).
    pub total_damage: f64,
    /// Expected sustained team DPS (`total_damage / rotation_secs`).
    pub team_dps: f64,
    /// Expected damage contributed by Negative Status procs across the rotation.
    pub negative_status_damage: f64,
    /// Per-member contribution breakdown in input member order.
    pub member_contributions: Vec<CanonicalMemberContribution>,
    /// Human-readable explanations of all active team synergies.
    pub active_synergies: Vec<String>,
    /// Human-readable Energy Regen deficit warnings (empty when all members meet ER requirements).
    pub er_warnings: Vec<String>,
}

struct PreparedMember {
    scaled_resonator: ResonatorStats,
    totals: UnbuffedStatTotals,
    loadout_passives: Option<EchoLoadoutPassiveBreakdown>,
    personal_buffs: ActiveBuffs,
    solo_baseline_damage: f64,
    /// Normalized keys of teamwide Sonata / Main-Slot buffs already baked into `personal_buffs`.
    self_team_passive_keys: HashSet<&'static str>,
}

/// Simulates a `1..=3` member team using canonical rotation profiles, dynamic synergies,
/// targeted Outro routing, `Standard` vs `Quickswap` timing, and ER deficit penalties.
pub fn simulate_canonical_team(
    input: &CanonicalTeamSimulationInput,
) -> Result<CanonicalTeamSimulation, DomainError> {
    let n = input.members.len();
    if !(1..=3).contains(&n) {
        return Err(DomainError::InvalidStat {
            field: "members",
            value: n as f64,
        });
    }
    input.enemy.validate()?;

    let mut seen_ids: HashSet<&str> = HashSet::with_capacity(n);
    let mut prepared: Vec<PreparedMember> = Vec::with_capacity(n);

    for member in &input.members {
        if !(1..=120).contains(&member.level) {
            return Err(DomainError::InvalidLevel(member.level));
        }
        if !(1..=90).contains(&member.weapon_level) {
            return Err(DomainError::InvalidLevel(member.weapon_level));
        }
        if member.sequence_node > 6 {
            return Err(DomainError::InvalidStat {
                field: "sequence_node",
                value: f64::from(member.sequence_node),
            });
        }
        if member.forte_bonus_nodes_unlocked > 10 {
            return Err(DomainError::InvalidStat {
                field: "forte_bonus_nodes_unlocked",
                value: f64::from(member.forte_bonus_nodes_unlocked),
            });
        }
        if !seen_ids.insert(member.resonator_lvl90.id.as_str()) {
            return Err(DomainError::InvalidStat {
                field: "duplicate_member_resonator_id",
                value: 0.0,
            });
        }
        member.profile.validate()?;
        member.sequence_buffs.validate()?;
        member.extra_buffs.validate()?;

        let scaled_resonator =
            scale_resonator_stats_for_level(&member.resonator_lvl90, member.level);
        let scaled_weapon = scale_weapon_stats_for_level(&member.weapon_lvl90, member.weapon_level);
        let echo_refs: Vec<&Echo> = member.echoes.iter().collect();
        let totals =
            UnbuffedStatTotals::from_loadout(&scaled_resonator, &scaled_weapon, &echo_refs)?;

        let loadout_passives = if input.apply_loadout_passives {
            Some(evaluate_echo_loadout_passives(
                &echo_refs,
                scaled_resonator.element,
                totals.energy_regen,
                Some(&scaled_resonator.id),
            ))
        } else {
            None
        };

        let mut personal_buffs = member.profile.self_passives.clone();
        let forte_nodes = forte_bonus_nodes_buffs(
            member.forte_bonus_nodes_unlocked,
            member.profile.primary_scaling_stat(),
        );
        personal_buffs.merge_add(&forte_nodes);
        personal_buffs.merge_add(&member.sequence_buffs);
        personal_buffs.merge_add(&member.extra_buffs);

        let mut self_team_passive_keys: HashSet<&'static str> = HashSet::new();
        if let Some(ref breakdown) = loadout_passives {
            personal_buffs.merge_add(&breakdown.combined_buffs);
            record_wearer_baked_team_keys(breakdown, &mut self_team_passive_keys);
        }

        let solo_baseline_damage = estimate_solo_baseline_damage(
            &scaled_resonator,
            &totals,
            &personal_buffs,
            member.forte_levels,
            &member.profile,
            &input.enemy,
        )?;

        prepared.push(PreparedMember {
            scaled_resonator,
            totals,
            loadout_passives,
            personal_buffs,
            solo_baseline_damage,
            self_team_passive_keys,
        });
    }

    // Determine whether Quickswap is genuinely active (>= 2 members benefit with real time savings).
    let quickswap_beneficiaries = input
        .members
        .iter()
        .filter(|m| {
            m.profile.has_tag(ArchetypeTag::QuickswapFriendly)
                || m.profile.quickswap_field_time_secs + 0.25 < m.profile.base_field_time_secs
        })
        .count();
    let total_base_time: f64 = input
        .members
        .iter()
        .map(|m| m.profile.base_field_time_secs)
        .sum();
    let total_qs_time: f64 = input
        .members
        .iter()
        .map(|m| m.profile.quickswap_field_time_secs)
        .sum();
    let time_saved = (total_base_time - total_qs_time).max(0.0);
    let effective_quickswap_active = input.rotation_style == RotationStyle::Quickswap
        && quickswap_beneficiaries >= 2
        && time_saved >= MIN_QUICKSWAP_SAVINGS_SECS;

    let mut active_synergies: Vec<String> = Vec::new();
    if effective_quickswap_active {
        active_synergies.push(format!("Quickswap actif (-{time_saved:.1}s rotation)"));
    }

    // Build canonical permutation-invariant rotation order:
    // Support/Healer -> Sub-DPS/Secondary -> Primary Main DPS -> loop.
    let canonical_order = build_canonical_rotation_order(&input.members, &prepared);
    let outro_recipient = build_outro_recipient_map(&canonical_order);

    // Accumulate team buffs per member (starting from personal_buffs).
    let mut member_buffs: Vec<ActiveBuffs> =
        prepared.iter().map(|p| p.personal_buffs.clone()).collect();
    let mut applied_team_keys: Vec<HashSet<&'static str>> = prepared
        .iter()
        .map(|p| p.self_team_passive_keys.clone())
        .collect();

    // 1. Propagate teamwide & next-carry Sonata and Main-Slot Echo passives cleanly (deduplicated).
    if input.apply_loadout_passives {
        propagate_support_loadout_passives(
            &input.members,
            &prepared,
            &outro_recipient,
            &mut member_buffs,
            &mut applied_team_keys,
            &mut active_synergies,
        );
    }

    // 2. Route Outros (teamwide at 1.0 uptime; non-teamwide to canonical recipient at 1.0 or 0.60 in Quickswap).
    let non_teamwide_uptime = if effective_quickswap_active {
        QUICKSWAP_NON_TEAMWIDE_OUTRO_UPTIME
    } else {
        1.0
    };
    for (src_idx, member) in input.members.iter().enumerate() {
        let rule = &member.profile.outro_rule;
        if rule.is_empty() {
            continue;
        }
        if rule.is_teamwide {
            for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                let dst_el = prepared[dst_idx].scaled_resonator.element;
                apply_outro_rule(rule, dst_el, 1.0, dst_buffs);
            }
            if let Some(desc) =
                describe_outro_synergy(&member.resonator_lvl90.name, rule, None, None, 1.0)
            {
                active_synergies.push(desc);
            }
        } else if let Some(dst_idx) = outro_recipient[src_idx] {
            let dst_el = prepared[dst_idx].scaled_resonator.element;
            let applied_any = apply_outro_rule(
                rule,
                dst_el,
                non_teamwide_uptime,
                &mut member_buffs[dst_idx],
            );
            if applied_any {
                if let Some(desc) = describe_outro_synergy(
                    &member.resonator_lvl90.name,
                    rule,
                    Some(&input.members[dst_idx].resonator_lvl90.name),
                    Some(dst_el),
                    non_teamwide_uptime,
                ) {
                    active_synergies.push(desc);
                }
            }
        }
    }

    // 3. Evaluate Stat Conversion Rules using each member's effective ER / DEF.
    let mut conversion_team_buffs = ActiveBuffs::default();
    let mut conversion_self_buffs: Vec<ActiveBuffs> = vec![ActiveBuffs::default(); n];
    for (idx, member) in input.members.iter().enumerate() {
        if member.profile.stat_conversions.is_empty() {
            continue;
        }
        let pre_stats = prepared[idx].totals.with_buffs(&member_buffs[idx]);
        for rule in &member.profile.stat_conversions {
            match *rule {
                StatConversionRule::ErToTeamCrit {
                    min_er,
                    max_er,
                    max_crit_rate,
                    max_crit_dmg,
                } => {
                    let ratio =
                        ((pre_stats.energy_regen - min_er) / (max_er - min_er)).clamp(0.0, 1.0);
                    let cr = ratio * max_crit_rate;
                    let cd = ratio * max_crit_dmg;
                    conversion_team_buffs.crit_rate += cr;
                    conversion_team_buffs.crit_dmg += cd;
                    if cr > EPSILON || cd > EPSILON {
                        active_synergies.push(format!(
                            "Conversion ER {} (+{:.1}% CR / +{:.1}% CD équipe)",
                            member.resonator_lvl90.name,
                            cr * 100.0,
                            cd * 100.0
                        ));
                    }
                }
                StatConversionRule::ErToSelfFlatAtk {
                    min_er,
                    max_er,
                    atk_per_pct_er,
                    cap_flat_atk,
                } => {
                    let pct_above = (pre_stats.energy_regen.min(max_er) - min_er).max(0.0) * 100.0;
                    let bonus_atk = (pct_above * atk_per_pct_er).min(cap_flat_atk);
                    conversion_self_buffs[idx].flat_atk += bonus_atk;
                    if bonus_atk > 1.0 {
                        active_synergies.push(format!(
                            "Conversion ER {} (+{:.0} ATK)",
                            member.resonator_lvl90.name, bonus_atk
                        ));
                    }
                }
                StatConversionRule::DefToTeamCritDmg {
                    min_def,
                    max_def,
                    max_crit_dmg,
                } => {
                    let ratio = ((pre_stats.def - min_def) / (max_def - min_def)).clamp(0.0, 1.0);
                    let cd = ratio * max_crit_dmg;
                    conversion_team_buffs.crit_dmg += cd;
                    if cd > EPSILON {
                        active_synergies.push(format!(
                            "Conversion DEF {} (+{:.1}% CD équipe)",
                            member.resonator_lvl90.name,
                            cd * 100.0
                        ));
                    }
                }
            }
        }
    }
    for (idx, buffs) in member_buffs.iter_mut().enumerate() {
        buffs.merge_add(&conversion_team_buffs);
        buffs.merge_add(&conversion_self_buffs[idx]);
    }

    // 4. Negative Status teamwide aggregation, Havoc Bane DEF shred, and Detonator/Echo synergies.
    let mut status_stacks_total: HashMap<NegativeStatusKind, u8> = HashMap::new();
    let mut status_procs_total: HashMap<NegativeStatusKind, u32> = HashMap::new();
    let mut status_amp_total: HashMap<NegativeStatusKind, f64> = HashMap::new();
    let mut status_max_level: HashMap<NegativeStatusKind, u8> = HashMap::new();

    for (idx, member) in input.members.iter().enumerate() {
        if let Some(neg) = member.profile.negative_status {
            let entry_stacks = status_stacks_total.entry(neg.status).or_insert(0);
            *entry_stacks = entry_stacks
                .saturating_add(neg.applied_stacks)
                .min(neg.status.max_stacks());

            *status_procs_total.entry(neg.status).or_insert(0) += neg.detonation_procs;
            *status_amp_total.entry(neg.status).or_insert(0.0) += neg.detonation_amp_bonus;

            let lvl = prepared[idx].scaled_resonator.level;
            let max_lvl = status_max_level.entry(neg.status).or_insert(lvl);
            if lvl > *max_lvl {
                *max_lvl = lvl;
            }
        }
    }

    // Apply Havoc Bane DEF reduction to ALL team hits.
    let mut effective_enemy = input.enemy;
    let havoc_bane_stacks = status_stacks_total
        .get(&NegativeStatusKind::HavocBane)
        .copied()
        .unwrap_or(0);
    let havoc_bane_def_red = havoc_bane_def_reduction(havoc_bane_stacks);
    if havoc_bane_def_red > EPSILON {
        effective_enemy.def_reduction =
            (effective_enemy.def_reduction + havoc_bane_def_red).min(0.90);
        active_synergies.push(format!(
            "Havoc Bane (-{:.0}% DEF ennemi, {} stacks)",
            havoc_bane_def_red * 100.0,
            havoc_bane_stacks
        ));
    }

    // Per-member detonator MV multiplier and Negative Status / Echo Skill synergies.
    let mut member_mv_synergy_factor = vec![1.0_f64; n];
    for (idx, member) in input.members.iter().enumerate() {
        // Spectro Frazzle Detonator synergy (Zani, Phoebe)
        if member
            .profile
            .has_tag(ArchetypeTag::SpectroFrazzleDetonator)
        {
            let (teammate_stacks, teammate_amp, applier_names) = teammate_status_contributions(
                &input.members,
                idx,
                NegativeStatusKind::SpectroFrazzle,
            );
            if teammate_stacks > 0 {
                let capped = f64::from(teammate_stacks.min(10));
                member_buffs[idx].elemental_dmg_bonus += capped * 0.035;
                member_buffs[idx].amplification_bonus += (teammate_amp * 0.45).max(0.0);
                active_synergies.push(format!(
                    "Spectro Frazzle ({} → {})",
                    applier_names.join(" + "),
                    member.resonator_lvl90.name
                ));
            } else if !member.profile.has_tag(ArchetypeTag::SpectroFrazzleApplier) {
                // Pure Frazzle detonator (e.g. Zani) without any applier loses Blaze uptime.
                member_mv_synergy_factor[idx] *= 0.80;
            }
        }

        // Aero Erosion Detonator synergy (Cartethyia)
        if member.profile.has_tag(ArchetypeTag::AeroErosionDetonator) {
            let (teammate_stacks, teammate_amp, applier_names) =
                teammate_status_contributions(&input.members, idx, NegativeStatusKind::AeroErosion);
            if teammate_stacks > 0 {
                let capped = f64::from(teammate_stacks.min(6));
                member_buffs[idx].elemental_dmg_bonus += capped * 0.06;
                member_buffs[idx].amplification_bonus += (teammate_amp * 0.25).max(0.0);
                active_synergies.push(format!(
                    "Aero Erosion ({} → {})",
                    applier_names.join(" + "),
                    member.resonator_lvl90.name
                ));
            }
        }

        // Echo Skill synergy (e.g., Phrolova + Cantarella/Qiuyuan/Roccia, Galbrena + Qiuyuan)
        if member.profile.has_tag(ArchetypeTag::EchoSkillDps)
            && member.profile.has_tag(ArchetypeTag::MainDps)
        {
            let partners: Vec<&str> = input
                .members
                .iter()
                .enumerate()
                .filter(|(j, other)| *j != idx && other.profile.has_tag(ArchetypeTag::EchoSkillDps))
                .map(|(_, other)| other.resonator_lvl90.name.as_str())
                .collect();
            if !partners.is_empty() {
                let bonus = (partners.len() as f64 * 0.12).min(0.20);
                member_buffs[idx].echo_dmg_bonus += bonus;
                member_buffs[idx].amplification_bonus += 0.08;
                active_synergies.push(format!(
                    "Synergie Echo Skill ({} → {})",
                    partners.join(" + "),
                    member.resonator_lvl90.name
                ));
            }
        }
    }

    // 5. Compute Coordinated Attack / Incandescence stacks per member.
    let mut member_coord_stacks = vec![BASE_COORDINATED_STACKS; n];
    for (idx, member) in input.members.iter().enumerate() {
        let uses_coord = member
            .profile
            .actions
            .iter()
            .any(|action| action.scales_with_coordinated_stacks);
        if !uses_coord {
            continue;
        }
        let own_el = prepared[idx].scaled_resonator.element;
        let mut off_el_coords: Vec<&str> = Vec::new();
        let mut same_el_coords: Vec<&str> = Vec::new();
        for (j, other) in input.members.iter().enumerate() {
            if j == idx || !other.profile.has_tag(ArchetypeTag::CoordinatedAttacker) {
                continue;
            }
            if prepared[j].scaled_resonator.element != own_el {
                off_el_coords.push(other.resonator_lvl90.name.as_str());
            } else {
                same_el_coords.push(other.resonator_lvl90.name.as_str());
            }
        }
        let mut stacks = BASE_COORDINATED_STACKS;
        if !off_el_coords.is_empty() {
            stacks += OFF_ELEMENT_COORDINATED_BONUS_STACKS;
            if off_el_coords.len() >= 2 {
                stacks += SECOND_OFF_ELEMENT_COORDINATED_BONUS_STACKS;
            }
        } else if !same_el_coords.is_empty() {
            stacks += SAME_ELEMENT_COORDINATED_BONUS_STACKS;
        }
        stacks = stacks.min(MAX_COORDINATED_STACKS);
        member_coord_stacks[idx] = stacks;

        if !off_el_coords.is_empty() {
            active_synergies.push(format!(
                "Attaques Coordonnées ({} → {:.0} stacks Incandescence {})",
                off_el_coords.join(" + "),
                stacks,
                member.resonator_lvl90.name
            ));
        } else if !same_el_coords.is_empty() {
            active_synergies.push(format!(
                "Attaques Coordonnées même élément ({} → {:.0} stacks Incandescence {})",
                same_el_coords.join(" + "),
                stacks,
                member.resonator_lvl90.name
            ));
        }
    }

    // 6. ER checks, Battery reductions, and rotation duration (field times + ER funneling downtime).
    let mut member_field_times = Vec::with_capacity(n);
    let mut member_effective_er_pct = Vec::with_capacity(n);
    let mut member_required_er_pct = Vec::with_capacity(n);
    let mut member_er_deficit_pct = Vec::with_capacity(n);
    let mut er_warnings: Vec<String> = Vec::new();
    let mut total_er_downtime = 0.0_f64;

    for (idx, member) in input.members.iter().enumerate() {
        let field_time = if effective_quickswap_active {
            member.profile.quickswap_field_time_secs
        } else {
            member.profile.base_field_time_secs
        };
        member_field_times.push(field_time);

        let has_battery_teammate = input
            .members
            .iter()
            .enumerate()
            .any(|(j, other)| j != idx && other.profile.has_tag(ArchetypeTag::Battery));
        let required_er = if has_battery_teammate {
            (member.profile.er_requirement_base_pct - BATTERY_ER_REDUCTION_PCT).max(100.0)
        } else {
            member.profile.er_requirement_base_pct
        };

        let stats = prepared[idx].totals.with_buffs(&member_buffs[idx]);
        let effective_er = stats.energy_regen * 100.0;
        let deficit = if effective_er + 1e-6 < required_er {
            (required_er - effective_er).max(0.0)
        } else {
            0.0
        };

        if deficit > 0.0 {
            let downtime = (deficit / 100.0) * ER_DEFICIT_DOWNTIME_SECS_PER_100_PCT;
            total_er_downtime += downtime;
            er_warnings.push(format!(
                "Déficit ER sur {} ({:.0}% / {:.0}% requis, +{:.1}s de temps mort)",
                member.resonator_lvl90.name, effective_er, required_er, downtime
            ));
        }

        member_effective_er_pct.push(effective_er);
        member_required_er_pct.push(required_er);
        member_er_deficit_pct.push(deficit);
    }

    let base_rotation_secs: f64 = member_field_times.iter().sum();
    let rotation_secs = (base_rotation_secs + total_er_downtime).max(1.0);

    // 7. Evaluate direct-hit damage for every action of every member.
    let mut member_damages = vec![0.0_f64; n];
    for (idx, member) in input.members.iter().enumerate() {
        let qs_mv_mult = if effective_quickswap_active {
            member.profile.quickswap_mv_multiplier
        } else {
            1.0
        };
        let coord_stacks = member_coord_stacks[idx];
        let synergy_factor = member_mv_synergy_factor[idx];

        let mut member_total = 0.0_f64;
        for action in &member.profile.actions {
            let forte_mult = match action.forte_tree {
                Some(tree) => forte_skill_level_multiplier(member.forte_levels[usize::from(tree)]),
                None => 1.0,
            };
            let raw_mv = if action.scales_with_coordinated_stacks {
                action.mv_lvl10 + coord_stacks * action.coordinated_stack_mv_bonus
            } else {
                action.mv_lvl10
            };
            let effective_mv = raw_mv * forte_mult * qs_mv_mult * synergy_factor;
            if effective_mv <= 0.0 {
                continue;
            }

            let mut action_buffs = member_buffs[idx].clone();
            action_buffs.merge_add(&action.self_buffs);
            let agg = prepared[idx].totals.with_buffs(&action_buffs);

            let mut action_enemy = effective_enemy;
            action_enemy.resistance_shred += agg.res_shred;
            action_enemy.def_ignore = (action_enemy.def_ignore + agg.def_ignore).min(1.0);

            let hit = calculate_direct_hit(&DirectHitInput {
                attacker_level: prepared[idx].scaled_resonator.level,
                total_scaling_stat: agg.scaling_stat_value(action.scaling_stat),
                skill_multiplier: effective_mv,
                flat_damage_bonus: 0.0,
                elemental_dmg_bonus: agg.elemental_dmg_bonus,
                skill_type_dmg_bonus: agg.skill_type_dmg_bonus(action.damage_kind),
                amplification_bonus: agg.amplification_for(action.damage_kind),
                crit_rate: agg.crit_rate,
                crit_dmg_multiplier: agg.crit_dmg_multiplier,
                enemy: action_enemy,
            })?;
            member_total += hit.average;
        }
        member_damages[idx] = member_total;
    }

    // 8. Evaluate canonical Negative Status proc damage across all active team statuses.
    let mut negative_status_damage = 0.0_f64;
    for kind in [
        NegativeStatusKind::SpectroFrazzle,
        NegativeStatusKind::AeroErosion,
        NegativeStatusKind::HavocBane,
        NegativeStatusKind::GlacioChafe,
        NegativeStatusKind::ElectroFlare,
        NegativeStatusKind::FusionBurst,
    ] {
        let stacks = status_stacks_total.get(&kind).copied().unwrap_or(0);
        let procs = status_procs_total.get(&kind).copied().unwrap_or(0);
        if stacks == 0 || procs == 0 {
            continue;
        }
        let applicator_level = status_max_level.get(&kind).copied().unwrap_or(90);
        let status_amp = status_amp_total.get(&kind).copied().unwrap_or(0.0);

        // Include any matching elemental RES shred available from team members of that element.
        let matching_res_shred = input
            .members
            .iter()
            .enumerate()
            .filter(|(idx, _)| prepared[*idx].scaled_resonator.element == kind.element())
            .map(|(idx, _)| member_buffs[idx].res_shred)
            .fold(0.0_f64, f64::max);
        let mut status_enemy = effective_enemy;
        status_enemy.resistance_shred += matching_res_shred;

        let proc_dmg = calculate_canonical_negative_status_proc(
            kind,
            applicator_level,
            stacks,
            status_amp,
            &status_enemy,
        )?;
        negative_status_damage += proc_dmg.average * f64::from(procs);
    }

    let direct_total: f64 = member_damages.iter().sum();
    let total_damage = direct_total + negative_status_damage;
    let team_dps = total_damage / rotation_secs;

    let member_contributions = input
        .members
        .iter()
        .enumerate()
        .map(|(idx, member)| {
            let dmg = member_damages[idx];
            let dps = dmg / rotation_secs;
            let share = if total_damage > 0.0 {
                (dmg / total_damage) * 100.0
            } else {
                0.0
            };
            CanonicalMemberContribution {
                resonator_id: member.resonator_lvl90.id.clone(),
                resonator_name: member.resonator_lvl90.name.clone(),
                total_damage: dmg,
                dps,
                dps_share_pct: share,
                effective_er_pct: member_effective_er_pct[idx],
                required_er_pct: member_required_er_pct[idx],
                er_deficit_pct: member_er_deficit_pct[idx],
                field_time_secs: member_field_times[idx],
            }
        })
        .collect();

    Ok(CanonicalTeamSimulation {
        rotation_style: input.rotation_style,
        effective_quickswap_active,
        rotation_secs,
        total_damage,
        team_dps,
        negative_status_damage,
        member_contributions,
        active_synergies,
        er_warnings,
    })
}

fn estimate_solo_baseline_damage(
    resonator: &ResonatorStats,
    totals: &UnbuffedStatTotals,
    personal_buffs: &ActiveBuffs,
    forte_levels: [u8; 5],
    profile: &CanonicalRotationProfile,
    enemy: &EnemyProfile,
) -> Result<f64, DomainError> {
    let mut total = 0.0_f64;
    for action in &profile.actions {
        let forte_mult = match action.forte_tree {
            Some(tree) => forte_skill_level_multiplier(forte_levels[usize::from(tree)]),
            None => 1.0,
        };
        let raw_mv = if action.scales_with_coordinated_stacks {
            action.mv_lvl10 + BASE_COORDINATED_STACKS * action.coordinated_stack_mv_bonus
        } else {
            action.mv_lvl10
        };
        let effective_mv = raw_mv * forte_mult;
        if effective_mv <= 0.0 {
            continue;
        }
        let mut action_buffs = personal_buffs.clone();
        action_buffs.merge_add(&action.self_buffs);
        let agg = totals.with_buffs(&action_buffs);

        let mut action_enemy = *enemy;
        action_enemy.resistance_shred += agg.res_shred;
        action_enemy.def_ignore = (action_enemy.def_ignore + agg.def_ignore).min(1.0);

        let hit = calculate_direct_hit(&DirectHitInput {
            attacker_level: resonator.level,
            total_scaling_stat: agg.scaling_stat_value(action.scaling_stat),
            skill_multiplier: effective_mv,
            flat_damage_bonus: 0.0,
            elemental_dmg_bonus: agg.elemental_dmg_bonus,
            skill_type_dmg_bonus: agg.skill_type_dmg_bonus(action.damage_kind),
            amplification_bonus: agg.amplification_for(action.damage_kind),
            crit_rate: agg.crit_rate,
            crit_dmg_multiplier: agg.crit_dmg_multiplier,
            enemy: action_enemy,
        })?;
        total += hit.average;
    }
    Ok(total)
}

/// Orders team members into a canonical permutation-invariant rotation loop:
/// Support/Healer (0) -> Sub-DPS / Secondary DPS (1) -> Primary Main DPS (2) -> loop.
fn build_canonical_rotation_order(
    members: &[CanonicalTeamMemberInput],
    prepared: &[PreparedMember],
) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..members.len()).collect();
    indices.sort_by(|&a, &b| {
        let rank_a = role_order_rank(&members[a].profile);
        let rank_b = role_order_rank(&members[b].profile);
        rank_a
            .cmp(&rank_b)
            .then_with(|| {
                prepared[a]
                    .solo_baseline_damage
                    .total_cmp(&prepared[b].solo_baseline_damage)
            })
            .then_with(|| {
                members[a]
                    .resonator_lvl90
                    .id
                    .cmp(&members[b].resonator_lvl90.id)
            })
    });
    indices
}

fn role_order_rank(profile: &CanonicalRotationProfile) -> u8 {
    if profile.has_tag(ArchetypeTag::MainDps) {
        2
    } else if profile.has_tag(ArchetypeTag::SubDps) {
        1
    } else {
        0
    }
}

fn build_outro_recipient_map(canonical_order: &[usize]) -> Vec<Option<usize>> {
    let n = canonical_order.len();
    let mut map = vec![None; n];
    if n <= 1 {
        return map;
    }
    for pos in 0..n {
        let src = canonical_order[pos];
        let dst = canonical_order[(pos + 1) % n];
        map[src] = Some(dst);
    }
    map
}

fn record_wearer_baked_team_keys(
    breakdown: &EchoLoadoutPassiveBreakdown,
    keys: &mut HashSet<&'static str>,
) {
    for set in &breakdown.sonata_bonuses {
        if set.tier_activated >= 5 {
            match set.set_name.as_str() {
                "Rejuvenating Glow" => {
                    keys.insert("rejuvenating_glow_5p");
                }
                "Halo of Starry Radiance" => {
                    keys.insert("halo_of_starry_radiance_5p");
                }
                "Flower of Tinged Yearning" => {
                    keys.insert("flower_of_tinged_yearning_5p_base");
                }
                "Gusts of Welkin" => {
                    keys.insert("gusts_of_welkin_5p_team");
                }
                "Flaming Clawprint" => {
                    keys.insert("flaming_clawprint_5p_team");
                }
                _ => {}
            }
        } else if set.tier_activated >= 3 && set.set_name == "Law of Harmony" {
            keys.insert("law_of_harmony_3p_team");
        }
    }
    if let Some(ref main_slot) = breakdown.main_slot_passive {
        if main_slot
            .echo_name
            .to_ascii_lowercase()
            .contains("fallacy of no return")
        {
            keys.insert("fallacy_of_no_return_team");
        }
    }
}

fn propagate_support_loadout_passives(
    members: &[CanonicalTeamMemberInput],
    prepared: &[PreparedMember],
    outro_recipient: &[Option<usize>],
    member_buffs: &mut [ActiveBuffs],
    applied_team_keys: &mut [HashSet<&'static str>],
    active_synergies: &mut Vec<String>,
) {
    let mut announced_keys: HashSet<&'static str> = HashSet::new();

    for (src_idx, prep) in prepared.iter().enumerate() {
        let Some(ref breakdown) = prep.loadout_passives else {
            continue;
        };
        let src_name = &members[src_idx].resonator_lvl90.name;

        // Sonata set team/next-carry buffs
        for set in &breakdown.sonata_bonuses {
            match (set.set_name.as_str(), set.tier_activated) {
                ("Rejuvenating Glow", 5) => {
                    let mut granted = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if applied_team_keys[dst_idx].insert("rejuvenating_glow_5p") {
                            dst_buffs.atk_pct += 0.15;
                            granted = true;
                        }
                    }
                    if granted && announced_keys.insert("rejuvenating_glow_5p") {
                        active_synergies.push(format!(
                            "Rejuvenating Glow 5p ({src_name} → +15% ATK équipe)"
                        ));
                    }
                }
                ("Halo of Starry Radiance", 5) => {
                    let mut granted = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if applied_team_keys[dst_idx].insert("halo_of_starry_radiance_5p") {
                            dst_buffs.atk_pct += 0.15;
                            granted = true;
                        }
                    }
                    if granted && announced_keys.insert("halo_of_starry_radiance_5p") {
                        active_synergies.push(format!(
                            "Halo of Starry Radiance 5p ({src_name} → +15% ATK équipe)"
                        ));
                    }
                }
                ("Flower of Tinged Yearning", 5) => {
                    let mut granted_base = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if applied_team_keys[dst_idx].insert("flower_of_tinged_yearning_5p_base") {
                            dst_buffs.atk_pct += 0.10;
                            granted_base = true;
                        }
                    }
                    let mut granted_unison = false;
                    if members.len() >= 2 {
                        for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                            if applied_team_keys[dst_idx]
                                .insert("flower_of_tinged_yearning_5p_unison")
                            {
                                dst_buffs.atk_pct += 0.15;
                                granted_unison = true;
                            }
                        }
                    }
                    if (granted_base || granted_unison)
                        && announced_keys.insert("flower_of_tinged_yearning_5p")
                    {
                        let desc = if granted_unison {
                            format!(
                                "Flower of Tinged Yearning 5p ({src_name} → +25% ATK équipe avec Unison)"
                            )
                        } else {
                            format!("Flower of Tinged Yearning 5p ({src_name} → +10% ATK équipe)")
                        };
                        active_synergies.push(desc);
                    }
                }
                ("Flash of Electric Reflection", 5) => {
                    if let Some(dst_idx) = outro_recipient[src_idx] {
                        if prepared[dst_idx].scaled_resonator.element == Element::Electro
                            && applied_team_keys[dst_idx].insert("flash_of_electric_reflection_5p")
                        {
                            member_buffs[dst_idx].elemental_dmg_bonus += 0.25;
                            active_synergies.push(format!(
                                "Flash of Electric Reflection 5p ({src_name} → +25% Electro DMG {})",
                                members[dst_idx].resonator_lvl90.name
                            ));
                        }
                    }
                }
                ("Moonlit Clouds", 5) => {
                    if let Some(dst_idx) = outro_recipient[src_idx] {
                        if applied_team_keys[dst_idx].insert("moonlit_clouds_5p") {
                            member_buffs[dst_idx].atk_pct += 0.225;
                            active_synergies.push(format!(
                                "Moonlit Clouds 5p ({src_name} → +22.5% ATK {})",
                                members[dst_idx].resonator_lvl90.name
                            ));
                        }
                    }
                }
                ("Empyrean Anthem", 5) => {
                    if let Some(dst_idx) = outro_recipient[src_idx] {
                        if applied_team_keys[dst_idx].insert("empyrean_anthem_5p") {
                            member_buffs[dst_idx].atk_pct += 0.20;
                            active_synergies.push(format!(
                                "Empyrean Anthem 5p ({src_name} → +20% ATK {})",
                                members[dst_idx].resonator_lvl90.name
                            ));
                        }
                    }
                }
                ("Midnight Veil", 5) => {
                    if let Some(dst_idx) = outro_recipient[src_idx] {
                        if prepared[dst_idx].scaled_resonator.element == Element::Havoc
                            && applied_team_keys[dst_idx].insert("midnight_veil_5p")
                        {
                            member_buffs[dst_idx].elemental_dmg_bonus += 0.15;
                            active_synergies.push(format!(
                                "Midnight Veil 5p ({src_name} → +15% Havoc DMG {})",
                                members[dst_idx].resonator_lvl90.name
                            ));
                        }
                    }
                }
                ("Pact of Neonlight Leap", 5) => {
                    if let Some(dst_idx) = outro_recipient[src_idx] {
                        if applied_team_keys[dst_idx].insert("pact_of_neonlight_leap_5p") {
                            member_buffs[dst_idx].atk_pct += 0.225;
                            active_synergies.push(format!(
                                "Pact of Neonlight Leap 5p ({src_name} → +22.5% ATK {})",
                                members[dst_idx].resonator_lvl90.name
                            ));
                        }
                    }
                }
                ("Gusts of Welkin", 5) => {
                    let mut granted = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if prepared[dst_idx].scaled_resonator.element == Element::Aero
                            && applied_team_keys[dst_idx].insert("gusts_of_welkin_5p_team")
                        {
                            dst_buffs.elemental_dmg_bonus += 0.15;
                            granted = true;
                        }
                    }
                    if granted && announced_keys.insert("gusts_of_welkin_5p_team") {
                        active_synergies.push(format!(
                            "Gusts of Welkin 5p ({src_name} → +15% Aero DMG équipe)"
                        ));
                    }
                }
                ("Flaming Clawprint", 5) => {
                    let mut granted = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if prepared[dst_idx].scaled_resonator.element == Element::Fusion
                            && applied_team_keys[dst_idx].insert("flaming_clawprint_5p_team")
                        {
                            dst_buffs.elemental_dmg_bonus += 0.15;
                            granted = true;
                        }
                    }
                    if granted && announced_keys.insert("flaming_clawprint_5p_team") {
                        active_synergies.push(format!(
                            "Flaming Clawprint 5p ({src_name} → +15% Fusion DMG équipe)"
                        ));
                    }
                }
                ("Law of Harmony", 3) => {
                    let mut granted = false;
                    for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                        if applied_team_keys[dst_idx].insert("law_of_harmony_3p_team") {
                            dst_buffs.echo_dmg_bonus += 0.16;
                            granted = true;
                        }
                    }
                    if granted && announced_keys.insert("law_of_harmony_3p_team") {
                        active_synergies.push(format!(
                            "Law of Harmony 3p ({src_name} → +16% Echo DMG équipe)"
                        ));
                    }
                }
                _ => {}
            }
        }

        // Main-Slot teamwide Echo passive (Fallacy of No Return: +10% team ATK; +10% ER stays on wearer)
        if let Some(ref main_slot) = breakdown.main_slot_passive {
            if main_slot
                .echo_name
                .to_ascii_lowercase()
                .contains("fallacy of no return")
            {
                let mut granted = false;
                for (dst_idx, dst_buffs) in member_buffs.iter_mut().enumerate() {
                    if applied_team_keys[dst_idx].insert("fallacy_of_no_return_team") {
                        dst_buffs.atk_pct += 0.10;
                        granted = true;
                    }
                }
                if granted && announced_keys.insert("fallacy_of_no_return_team") {
                    active_synergies.push(format!(
                        "Fallacy of No Return ({src_name} → +10% ATK équipe)"
                    ));
                }
            }
        }
    }
}

fn apply_outro_rule(
    rule: &TargetedOutroRule,
    recipient_element: Element,
    uptime: f64,
    dst: &mut ActiveBuffs,
) -> bool {
    let mut applied = false;
    let element_matches = rule
        .target_element
        .is_none_or(|target| target == recipient_element);

    if element_matches && rule.element_amp.abs() > EPSILON {
        dst.elemental_amp += rule.element_amp * uptime;
        applied = true;
    }

    if let Some(dk) = rule.target_damage_kind {
        if rule.damage_kind_amp.abs() > EPSILON {
            let scaled = rule.damage_kind_amp * uptime;
            match dk {
                DamageKind::Basic => dst.basic_amp += scaled,
                DamageKind::Heavy => dst.heavy_amp += scaled,
                DamageKind::Skill => dst.skill_amp += scaled,
                DamageKind::Liberation => dst.liberation_amp += scaled,
                DamageKind::Echo => dst.echo_amp += scaled,
                DamageKind::Coordinated => dst.coordinated_amp += scaled,
                DamageKind::Intro | DamageKind::Outro => {}
            }
            applied = true;
        }
    }

    if rule.all_dmg_amp.abs() > EPSILON {
        dst.amplification_bonus += rule.all_dmg_amp * uptime;
        applied = true;
    }

    if !rule.extra_buffs.is_zero() {
        let mut scaled = scale_buffs(&rule.extra_buffs, uptime);
        if !element_matches {
            scaled.elemental_dmg_bonus = 0.0;
            scaled.res_shred = 0.0;
        }
        if !scaled.is_zero() {
            dst.merge_add(&scaled);
            applied = true;
        }
    }

    applied
}

fn scale_buffs(buffs: &ActiveBuffs, factor: f64) -> ActiveBuffs {
    ActiveBuffs {
        atk_pct: buffs.atk_pct * factor,
        flat_atk: buffs.flat_atk * factor,
        hp_pct: buffs.hp_pct * factor,
        flat_hp: buffs.flat_hp * factor,
        def_pct: buffs.def_pct * factor,
        flat_def: buffs.flat_def * factor,
        crit_rate: buffs.crit_rate * factor,
        crit_dmg: buffs.crit_dmg * factor,
        energy_regen: buffs.energy_regen * factor,
        elemental_dmg_bonus: buffs.elemental_dmg_bonus * factor,
        basic_dmg_bonus: buffs.basic_dmg_bonus * factor,
        heavy_dmg_bonus: buffs.heavy_dmg_bonus * factor,
        skill_dmg_bonus: buffs.skill_dmg_bonus * factor,
        liberation_dmg_bonus: buffs.liberation_dmg_bonus * factor,
        echo_dmg_bonus: buffs.echo_dmg_bonus * factor,
        coordinated_dmg_bonus: buffs.coordinated_dmg_bonus * factor,
        amplification_bonus: buffs.amplification_bonus * factor,
        basic_amp: buffs.basic_amp * factor,
        heavy_amp: buffs.heavy_amp * factor,
        skill_amp: buffs.skill_amp * factor,
        liberation_amp: buffs.liberation_amp * factor,
        echo_amp: buffs.echo_amp * factor,
        coordinated_amp: buffs.coordinated_amp * factor,
        elemental_amp: buffs.elemental_amp * factor,
        def_ignore: buffs.def_ignore * factor,
        res_shred: buffs.res_shred * factor,
    }
}

fn describe_outro_synergy(
    source_name: &str,
    rule: &TargetedOutroRule,
    recipient_name: Option<&str>,
    recipient_element: Option<Element>,
    uptime: f64,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let el_matches = match (rule.target_element, recipient_element) {
        (Some(target), Some(actual)) => target == actual,
        _ => true,
    };

    if el_matches && rule.element_amp > EPSILON {
        let el_label = rule.target_element.map_or("Elem", |el| element_label(el));
        parts.push(format!(
            "+{:.0}% {el_label} Amp",
            rule.element_amp * uptime * 100.0
        ));
    }
    if let Some(dk) = rule.target_damage_kind {
        if rule.damage_kind_amp > EPSILON {
            parts.push(format!(
                "+{:.0}% {} Amp",
                rule.damage_kind_amp * uptime * 100.0,
                damage_kind_label(dk)
            ));
        }
    }
    if rule.all_dmg_amp > EPSILON {
        parts.push(format!(
            "+{:.0}% All-DMG Amp",
            rule.all_dmg_amp * uptime * 100.0
        ));
    }
    if rule.extra_buffs.atk_pct > EPSILON {
        parts.push(format!(
            "+{:.0}% ATK",
            rule.extra_buffs.atk_pct * uptime * 100.0
        ));
    }
    if el_matches && rule.extra_buffs.elemental_dmg_bonus > EPSILON {
        let el_label = rule
            .target_element
            .map_or("All-DMG", |el| element_label(el));
        parts.push(format!(
            "+{:.0}% {el_label} DMG",
            rule.extra_buffs.elemental_dmg_bonus * uptime * 100.0
        ));
    }
    if el_matches && rule.extra_buffs.res_shred > EPSILON {
        parts.push(format!(
            "-{:.0}% RES",
            rule.extra_buffs.res_shred * uptime * 100.0
        ));
    }
    if rule.extra_buffs.def_ignore > EPSILON {
        parts.push(format!(
            "-{:.0}% DEF",
            rule.extra_buffs.def_ignore * uptime * 100.0
        ));
    }
    if rule.extra_buffs.crit_dmg > EPSILON {
        parts.push(format!(
            "+{:.0}% CD",
            rule.extra_buffs.crit_dmg * uptime * 100.0
        ));
    }
    if rule.extra_buffs.energy_regen > EPSILON {
        parts.push(format!(
            "+{:.0}% ER",
            rule.extra_buffs.energy_regen * uptime * 100.0
        ));
    }

    if parts.is_empty() {
        return None;
    }

    let target_label = recipient_name.unwrap_or("équipe");
    Some(format!(
        "Outro {source_name} ({} → {target_label})",
        parts.join(", ")
    ))
}

fn teammate_status_contributions(
    members: &[CanonicalTeamMemberInput],
    self_idx: usize,
    kind: NegativeStatusKind,
) -> (u8, f64, Vec<&str>) {
    let mut stacks = 0_u8;
    let mut amp = 0.0_f64;
    let mut names = Vec::new();
    for (j, other) in members.iter().enumerate() {
        if j == self_idx {
            continue;
        }
        if let Some(neg) = other.profile.negative_status {
            if neg.status == kind && (neg.applied_stacks > 0 || neg.detonation_amp_bonus > EPSILON)
            {
                stacks = stacks.saturating_add(neg.applied_stacks);
                amp += neg.detonation_amp_bonus;
                names.push(other.resonator_lvl90.name.as_str());
            }
        }
    }
    (stacks, amp, names)
}

const fn element_label(el: Element) -> &'static str {
    match el {
        Element::Glacio => "Glacio",
        Element::Fusion => "Fusion",
        Element::Electro => "Electro",
        Element::Aero => "Aero",
        Element::Spectro => "Spectro",
        Element::Havoc => "Havoc",
    }
}

const fn damage_kind_label(kind: DamageKind) -> &'static str {
    match kind {
        DamageKind::Basic => "Basic",
        DamageKind::Heavy => "Heavy",
        DamageKind::Skill => "Skill",
        DamageKind::Liberation => "Liberation",
        DamageKind::Intro => "Intro",
        DamageKind::Outro => "Outro",
        DamageKind::Echo => "Echo",
        DamageKind::Coordinated => "Coordinated",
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

fn validate_positive(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{EchoCost, MainStatKind, SubstatKind, SubstatRoll};

    fn dummy_resonator(id: &str, name: &str, element: Element) -> ResonatorStats {
        ResonatorStats {
            id: id.to_string(),
            name: name.to_string(),
            element,
            level: 90,
            base_atk: 425.0,
            base_hp: 10800.0,
            base_def: 1200.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        }
    }

    fn dummy_weapon(id: &str, er: f64) -> WeaponStats {
        WeaponStats {
            id: id.to_string(),
            name: id.to_string(),
            base_atk: 587.5,
            atk_pct: 0.12,
            hp_pct: 0.0,
            def_pct: 0.0,
            crit_rate: 0.243,
            crit_dmg: 0.0,
            energy_regen: er,
            dmg_bonus: 0.20,
        }
    }

    fn dummy_echo(
        id: &str,
        name: &str,
        cost: EchoCost,
        set: &str,
        main: MainStatKind,
        val: f64,
    ) -> Echo {
        Echo {
            id: id.to_string(),
            name: name.to_string(),
            cost,
            sonata_set: set.to_string(),
            main_stat_kind: main,
            main_stat_value: val,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.15,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.10,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        }
    }

    #[test]
    fn targeted_outro_gates_element_and_damage_kind_and_deduplicates_rejuv_glow() {
        let carry_profile = CanonicalRotationProfile {
            resonator_id: "carry".to_string(),
            archetype_tags: vec![ArchetypeTag::MainDps],
            base_field_time_secs: 12.0,
            quickswap_field_time_secs: 11.5,
            quickswap_mv_multiplier: 1.0,
            er_requirement_base_pct: 120.0,
            self_passives: ActiveBuffs::default(),
            stat_conversions: vec![],
            outro_rule: TargetedOutroRule::default(),
            negative_status: None,
            actions: vec![CanonicalRotationAction {
                label: "Skill Nuke".to_string(),
                damage_kind: DamageKind::Skill,
                forte_tree: Some(2),
                scaling_stat: ScalingStat::Atk,
                mv_lvl10: 60.0,
                hits: 1,
                self_buffs: ActiveBuffs::default(),
                scales_with_coordinated_stacks: false,
                coordinated_stack_mv_bonus: 0.0,
            }],
        };

        let make_support = |id: &str, target_el: Element, target_dk: DamageKind, rejuv: bool| {
            let set = if rejuv {
                "Rejuvenating Glow"
            } else {
                "Moonlit Clouds"
            };
            let echoes = vec![
                dummy_echo(
                    &format!("{id}_1"),
                    "Fallacy of No Return",
                    EchoCost::Cost4,
                    set,
                    MainStatKind::AtkPct,
                    0.30,
                ),
                dummy_echo(
                    &format!("{id}_2"),
                    "Echo B",
                    EchoCost::Cost3,
                    set,
                    MainStatKind::EnergyRegen,
                    0.32,
                ),
                dummy_echo(
                    &format!("{id}_3"),
                    "Echo C",
                    EchoCost::Cost3,
                    set,
                    MainStatKind::EnergyRegen,
                    0.32,
                ),
                dummy_echo(
                    &format!("{id}_4"),
                    "Echo D",
                    EchoCost::Cost1,
                    set,
                    MainStatKind::AtkPct,
                    0.18,
                ),
                dummy_echo(
                    &format!("{id}_5"),
                    "Echo E",
                    EchoCost::Cost1,
                    set,
                    MainStatKind::AtkPct,
                    0.18,
                ),
            ];
            CanonicalTeamMemberInput {
                resonator_lvl90: dummy_resonator(id, id, target_el),
                weapon_lvl90: dummy_weapon("wpn", 0.50),
                level: 90,
                weapon_level: 90,
                sequence_node: 0,
                sequence_buffs: ActiveBuffs::default(),
                forte_levels: [10; 5],
                forte_bonus_nodes_unlocked: 10,
                echoes,
                profile: CanonicalRotationProfile {
                    resonator_id: id.to_string(),
                    archetype_tags: vec![ArchetypeTag::SubDps],
                    base_field_time_secs: 5.0,
                    quickswap_field_time_secs: 4.8,
                    quickswap_mv_multiplier: 1.0,
                    er_requirement_base_pct: 120.0,
                    self_passives: ActiveBuffs::default(),
                    stat_conversions: vec![],
                    outro_rule: TargetedOutroRule {
                        is_teamwide: false,
                        target_element: Some(target_el),
                        element_amp: 0.20,
                        target_damage_kind: Some(target_dk),
                        damage_kind_amp: 0.25,
                        all_dmg_amp: 0.0,
                        extra_buffs: ActiveBuffs::default(),
                    },
                    negative_status: None,
                    actions: vec![CanonicalRotationAction {
                        label: "Sub Burst".to_string(),
                        damage_kind: DamageKind::Liberation,
                        forte_tree: Some(3),
                        scaling_stat: ScalingStat::Atk,
                        mv_lvl10: 10.0,
                        hits: 1,
                        self_buffs: ActiveBuffs::default(),
                        scales_with_coordinated_stacks: false,
                        coordinated_stack_mv_bonus: 0.0,
                    }],
                },
                extra_buffs: ActiveBuffs::default(),
            }
        };

        let carry_member = CanonicalTeamMemberInput {
            resonator_lvl90: dummy_resonator("carry", "Carry", Element::Glacio),
            weapon_lvl90: dummy_weapon("wpn", 0.20),
            level: 90,
            weapon_level: 90,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels: [10; 5],
            forte_bonus_nodes_unlocked: 10,
            echoes: vec![],
            profile: carry_profile,
            extra_buffs: ActiveBuffs::default(),
        };

        // Matching Glacio + Skill support vs mismatched Fusion + Basic support
        let matched = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![
                carry_member.clone(),
                make_support("sup_match", Element::Glacio, DamageKind::Skill, true),
            ],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("matched sim");

        let mismatched = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![
                carry_member.clone(),
                make_support("sup_miss", Element::Fusion, DamageKind::Basic, true),
            ],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("mismatched sim");

        // Glacio+Skill match gives +45% Amp vs +0% Amp on carry
        assert!(
            matched.member_contributions[0].total_damage
                > mismatched.member_contributions[0].total_damage * 1.40
        );

        // Two Rejuvenating Glow carriers must NOT double-stack +15% ATK onto the carry
        let sup_a = make_support("sup_a", Element::Fusion, DamageKind::Basic, true);
        let sup_b = make_support("sup_b", Element::Fusion, DamageKind::Basic, true);
        let two_rejuv = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![carry_member.clone(), sup_a, sup_b],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("two rejuv sim");
        assert!(
            (two_rejuv.member_contributions[0].total_damage
                - mismatched.member_contributions[0].total_damage)
                .abs()
                < 1e-6,
            "2x Rejuvenating Glow should deduplicate onto the carry"
        );
    }

    #[test]
    fn er_deficit_extends_rotation_duration_and_emits_warning() {
        let member = CanonicalTeamMemberInput {
            resonator_lvl90: dummy_resonator("carry", "Carry", Element::Spectro),
            weapon_lvl90: dummy_weapon("wpn", 0.0),
            level: 90,
            weapon_level: 90,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels: [10; 5],
            forte_bonus_nodes_unlocked: 10,
            echoes: vec![],
            profile: CanonicalRotationProfile {
                resonator_id: "carry".to_string(),
                archetype_tags: vec![ArchetypeTag::MainDps],
                base_field_time_secs: 15.0,
                quickswap_field_time_secs: 15.0,
                quickswap_mv_multiplier: 1.0,
                er_requirement_base_pct: 150.0,
                self_passives: ActiveBuffs::default(),
                stat_conversions: vec![],
                outro_rule: TargetedOutroRule::default(),
                negative_status: None,
                actions: vec![CanonicalRotationAction {
                    label: "Combo".to_string(),
                    damage_kind: DamageKind::Basic,
                    forte_tree: Some(0),
                    scaling_stat: ScalingStat::Atk,
                    mv_lvl10: 50.0,
                    hits: 5,
                    self_buffs: ActiveBuffs::default(),
                    scales_with_coordinated_stacks: false,
                    coordinated_stack_mv_bonus: 0.0,
                }],
            },
            extra_buffs: ActiveBuffs::default(),
        };

        let sim = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![member],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("valid sim");

        // 100% ER vs 150% required => 50% deficit => +3.0s downtime => 18.0s rotation
        assert!((sim.rotation_secs - 18.0).abs() < 1e-6);
        assert_eq!(sim.er_warnings.len(), 1);
        assert!((sim.member_contributions[0].er_deficit_pct - 50.0).abs() < 1e-6);
    }

    #[test]
    fn stat_conversions_and_havoc_bane_def_shred_apply_cleanly() {
        let carry = CanonicalTeamMemberInput {
            resonator_lvl90: dummy_resonator("carry", "Carry", Element::Havoc),
            weapon_lvl90: dummy_weapon("wpn", 0.25),
            level: 90,
            weapon_level: 90,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels: [10; 5],
            forte_bonus_nodes_unlocked: 10,
            echoes: vec![],
            profile: CanonicalRotationProfile {
                resonator_id: "carry".to_string(),
                archetype_tags: vec![ArchetypeTag::MainDps],
                base_field_time_secs: 12.0,
                quickswap_field_time_secs: 12.0,
                quickswap_mv_multiplier: 1.0,
                er_requirement_base_pct: 120.0,
                self_passives: ActiveBuffs::default(),
                stat_conversions: vec![],
                outro_rule: TargetedOutroRule::default(),
                negative_status: None,
                actions: vec![CanonicalRotationAction {
                    label: "Burst".to_string(),
                    damage_kind: DamageKind::Liberation,
                    forte_tree: Some(3),
                    scaling_stat: ScalingStat::Atk,
                    mv_lvl10: 50.0,
                    hits: 1,
                    self_buffs: ActiveBuffs::default(),
                    scales_with_coordinated_stacks: false,
                    coordinated_stack_mv_bonus: 0.0,
                }],
            },
            extra_buffs: ActiveBuffs::default(),
        };

        let sk = CanonicalTeamMemberInput {
            resonator_lvl90: dummy_resonator("sk", "Shorekeeper", Element::Spectro),
            weapon_lvl90: dummy_weapon("stellar", 1.50),
            level: 90,
            weapon_level: 90,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels: [10; 5],
            forte_bonus_nodes_unlocked: 10,
            echoes: vec![],
            profile: CanonicalRotationProfile {
                resonator_id: "sk".to_string(),
                archetype_tags: vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                base_field_time_secs: 5.5,
                quickswap_field_time_secs: 5.0,
                quickswap_mv_multiplier: 1.0,
                er_requirement_base_pct: 250.0,
                self_passives: ActiveBuffs::default(),
                stat_conversions: vec![StatConversionRule::ErToTeamCrit {
                    min_er: 0.0,
                    max_er: 2.50,
                    max_crit_rate: 0.125,
                    max_crit_dmg: 0.25,
                }],
                outro_rule: TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    ..TargetedOutroRule::default()
                },
                negative_status: Some(NegativeStatusContribution {
                    status: NegativeStatusKind::HavocBane,
                    applied_stacks: 6,
                    detonation_procs: 1,
                    detonation_amp_bonus: 0.0,
                }),
                actions: vec![],
            },
            extra_buffs: ActiveBuffs::default(),
        };

        let solo = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![carry.clone()],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: false,
        })
        .expect("solo");

        let with_sk = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![carry, sk],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: false,
        })
        .expect("with_sk");

        // Carry's direct damage gets +12.5% CR, +25% CD, +15% Amp, and -12% enemy DEF!
        // Exact multiplier: (1 + 0.418*0.75)/(1 + 0.293*0.50) * 1.15 * (def_shred_mult / base_def_mult) ≈ 1.403
        let expected_crit_gain = (1.0 + 0.418 * 0.75) / (1.0 + 0.293 * 0.50);
        let expected_def_gain = (1520.0 / (1520.0 + 1592.0 * 0.88)) / (1520.0 / (1520.0 + 1592.0));
        let expected_total_gain = expected_crit_gain * 1.15 * expected_def_gain;
        let actual_gain = with_sk.member_contributions[0].total_damage
            / solo.member_contributions[0].total_damage;
        assert!(
            (actual_gain - expected_total_gain).abs() < 1e-6,
            "expected gain {expected_total_gain:.6}, got {actual_gain:.6}"
        );
        assert!(with_sk.negative_status_damage > 0.0);
        assert!(with_sk
            .active_synergies
            .iter()
            .any(|s| s.contains("Havoc Bane")));
    }

    #[test]
    fn flower_of_tinged_yearning_and_flash_of_electric_reflection_team_buffs() {
        let mk_five = |prefix: &str, set_name: &str| -> Vec<Echo> {
            ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"]
                .into_iter()
                .enumerate()
                .map(|(i, sp)| Echo {
                    id: format!("{prefix}_{i}"),
                    name: sp.to_string(),
                    cost: if i == 0 {
                        EchoCost::Cost4
                    } else if i <= 2 {
                        EchoCost::Cost3
                    } else {
                        EchoCost::Cost1
                    },
                    sonata_set: set_name.to_string(),
                    main_stat_kind: if i == 0 {
                        MainStatKind::CritRate
                    } else {
                        MainStatKind::AtkPct
                    },
                    main_stat_value: if i == 0 {
                        0.22
                    } else if i <= 2 {
                        0.30
                    } else {
                        0.18
                    },
                    substats: vec![],
                    locked_by_resonator: None,
                    quantity: 1,
                })
                .collect()
        };

        let make_member = |id: &str,
                           name: &str,
                           element: Element,
                           tags: Vec<ArchetypeTag>,
                           echoes: Vec<Echo>|
         -> CanonicalTeamMemberInput {
            CanonicalTeamMemberInput {
                resonator_lvl90: dummy_resonator(id, name, element),
                weapon_lvl90: dummy_weapon("wpn", 0.25),
                level: 90,
                weapon_level: 90,
                sequence_node: 0,
                sequence_buffs: ActiveBuffs::default(),
                forte_levels: [10; 5],
                forte_bonus_nodes_unlocked: 10,
                echoes,
                profile: CanonicalRotationProfile {
                    resonator_id: id.to_string(),
                    archetype_tags: tags,
                    base_field_time_secs: 8.0,
                    quickswap_field_time_secs: 8.0,
                    quickswap_mv_multiplier: 1.0,
                    er_requirement_base_pct: 100.0,
                    self_passives: ActiveBuffs::default(),
                    stat_conversions: vec![],
                    outro_rule: TargetedOutroRule::default(),
                    negative_status: None,
                    actions: vec![CanonicalRotationAction {
                        label: "Hit".to_string(),
                        damage_kind: DamageKind::Skill,
                        forte_tree: Some(1),
                        scaling_stat: ScalingStat::Atk,
                        mv_lvl10: 30.0,
                        hits: 1,
                        self_buffs: ActiveBuffs::default(),
                        scales_with_coordinated_stacks: false,
                        coordinated_stack_mv_bonus: 0.0,
                    }],
                },
                extra_buffs: ActiveBuffs::default(),
            }
        };

        // 1. Electro Main DPS + Electro Sub-DPS (Flash of Electric Reflection) + Healer (Flower of Tinged Yearning)
        let electro_carry = make_member(
            "hsin",
            "Hsin",
            Element::Electro,
            vec![ArchetypeTag::MainDps],
            vec![],
        );
        let electro_sub_bare = make_member(
            "suoming",
            "Suoming",
            Element::Electro,
            vec![ArchetypeTag::SubDps],
            vec![],
        );
        let electro_sub_fer = make_member(
            "suoming",
            "Suoming",
            Element::Electro,
            vec![ArchetypeTag::SubDps],
            mk_five("fer", "Flash of Electric Reflection"),
        );
        let healer_bare = make_member(
            "healer",
            "Healer",
            Element::Spectro,
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            vec![],
        );
        let healer_fty = make_member(
            "healer",
            "Healer",
            Element::Spectro,
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            mk_five("fty", "Flower of Tinged Yearning"),
        );

        let sim_bare = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![electro_carry.clone(), electro_sub_bare, healer_bare],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("bare team");

        let sim_buffed = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![electro_carry, electro_sub_fer.clone(), healer_fty],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("buffed team");

        assert!(
            sim_buffed.member_contributions[0].total_damage
                > sim_bare.member_contributions[0].total_damage * 1.30,
            "Electro carry must receive +25% Electro DMG (Flash of Electric Reflection) + +25% ATK (Flower of Tinged Yearning Unison)"
        );
        assert!(sim_buffed
            .active_synergies
            .iter()
            .any(|s| s.contains("Flower of Tinged Yearning 5p") && s.contains("+25% ATK")));
        assert!(sim_buffed.active_synergies.iter().any(|s| s
            .contains("Flash of Electric Reflection 5p")
            && s.contains("+25% Electro DMG")));

        // 2. Non-Electro carry must NOT receive Flash of Electric Reflection's +25% Electro DMG Outro buff
        let aero_carry = make_member(
            "aero_carry",
            "Aero Carry",
            Element::Aero,
            vec![ArchetypeTag::MainDps],
            vec![],
        );
        let sim_off_el = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: vec![aero_carry, electro_sub_fer],
            rotation_style: RotationStyle::Standard,
            enemy: EnemyProfile::standard(100, 0.10),
            apply_loadout_passives: true,
        })
        .expect("off-element team");
        assert!(!sim_off_el
            .active_synergies
            .iter()
            .any(|s| s.contains("Flash of Electric Reflection")));
    }
}
