//! Multi-mode Account Progression Roadmap, Net Waveplate/Material Deduction,
//! and Mathematical Echo Stopping Criteria (`SufficientStop` / `TuneOwnedStock` / `RefarmPriority`).
//!
//! Evaluates all next-milestone upgrades (Weapon Level, Resonator Level, individual Forte Skill
//! trees, Forte Bonus Nodes, owned `+0` Echo tuning stock, and Tacet Field Echo re-farming) on
//! **true Team DPS** via [`crate::theorycraft::simulate_canonical_team`], sequentially deducts
//! the user's real material stock (`Quick` or `Detailed` inventory mode) without double-counting,
//! and enforces mathematical Echo stopping thresholds so players know exactly when an Echo slot
//! is "good enough" to move on to the next character or ToA team.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::account_solver::{
    solve_account_teams, AccountResonatorEntry, AccountSolverInput, AccountTeamSolverConstraints,
    AccountTeamSortMetric, AccountWeaponCandidate, GearSharingPolicy, RecommendedTeamSummary,
};
use crate::echo::{
    canonical_lv25_main_stat_value, classify_slot_farm_source, default_desired_substats_for,
    evaluate_echo_tuning_advice, evaluate_echo_upgrade_strategy_row, normalize_sonata_key,
    recommend_auto_policy, Echo, EchoCost, EchoFarmDifficulty, EchoFarmSource,
    EchoStrategyComparisonInput, EchoStrategyComparisonRow, EchoTuningAdviceInput, EchoUpgradeGoal,
    EchoUpgradePolicy, MainStatKind, SubstatKind, SubstatRoll, TuningStrategyProfile,
};
use crate::error::DomainError;
use crate::model::{DamageKind, Element, EnemyProfile, ScalingStat};
use crate::stats::ActiveBuffs;
use crate::theorycraft::{
    simulate_canonical_team, ArchetypeTag, CanonicalTeamMemberInput, CanonicalTeamSimulationInput,
    RotationStyle, StatConversionRule,
};

/// Floating-point comparison epsilon.
const EPSILON: f64 = 1e-9;

/// Natural daily Waveplate regeneration in Wuthering Waves (240 WP / 24h).
const WAVEPLATES_PER_DAY: f64 = 240.0;

/// Waveplate cost per Tacet Field run.
const TACET_FIELD_WP_PER_RUN: f64 = 60.0;

/// Average Premium Sealed Tubes (5,000 Echo EXP each) dropped per 60-WP Tacet Field run (SOL3 Phase 7/8).
const TUBES_PER_TACET_RUN: u64 = 4;

/// Average Premium Tuners dropped per 60-WP Tacet Field run (SOL3 Phase 7/8).
const TUNERS_PER_TACET_RUN: u64 = 20;

/// Average Shell Credits farmed per Waveplate in Simulation Training (~84,000 per 40 WP).
const SHELL_CREDITS_PER_WP: f64 = 2_100.0;

/// Average Waveplates per Premium Resonance Potion (20,000 Resonator EXP) in Simulation Training.
const WP_PER_RESONATOR_POTION: f64 = 9.0;

/// Average Waveplates per Premium Energy Core (20,000 Weapon EXP) in Simulation Training.
const WP_PER_WEAPON_CORE: f64 = 9.0;

/// Average Waveplates per Gold-equivalent Forgery material (~2.2 Gold eq. per 40 WP).
const WP_PER_FORGERY_GOLD: f64 = 18.0;

/// Average Waveplates per Weekly Boss material (3 drops per 60 WP).
const WP_PER_WEEKLY_BOSS_MAT: f64 = 20.0;

/// Minimum Team DPS gain (%) for an individual Forte skill tree upgrade to be recommended.
const MIN_FORTE_TREE_GAIN_PCT: f64 = 0.15;

/// Minimum Team DPS gain (%) for Weapon/Resonator/Forte-node upgrades to be recommended.
const MIN_GENERAL_UPGRADE_GAIN_PCT: f64 = 0.10;

/// Minimum combined upgrade probability (%) for owned `+0` Echo stock to be prioritized over Tacet Field re-farm.
const MIN_STOCK_TUNE_PROBABILITY_PCT: f64 = 20.0;

/// Canonical reference Waveplate cost for acquiring a 75th-percentile replacement Echo in an empty slot.
const REFARM_WP_EMPTY_SLOT: f64 = 240.0;

/// Canonical reference Waveplate cost for upgrading an existing Cost-4 Echo to a P75 replacement.
const REFARM_WP_COST4: f64 = 600.0;

/// Canonical reference Waveplate cost for upgrading an existing Cost-1 Echo to a P75 replacement.
const REFARM_WP_COST1: f64 = 660.0;

/// Canonical reference Waveplate cost for upgrading an existing Cost-3 Echo to a P75 replacement.
const REFARM_WP_COST3: f64 = 840.0;

/// Planning mode governing target teams and action prioritization in [`generate_account_roadmap`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountRoadmapMode {
    /// Focus all upgrades on a single selected team (or the account's best team), ordered by pure ROI.
    FocusTeam,
    /// Target disjoint ToA teams and prioritize unready teams (lowest readiness first) until clear-ready.
    #[default]
    ToaMultiTeam,
    /// Optimize aggregated Team DPS gain per Waveplate across all disjoint account teams.
    GlobalAccount,
}

/// Stopping-criteria strictness profile determining when an Echo slot is considered "sufficient".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoStoppingProfile {
    /// Stops early (`< 1.0%` Team DPS / 1000 WP) to conserve Waveplates and build wider rosters faster.
    ResourceSaver,
    /// Balanced diminishing-returns threshold (`< 0.5%` Team DPS / 1000 WP).
    #[default]
    Balanced,
    /// High-investment min-max threshold (`< 0.25%` Team DPS / 1000 WP).
    MinMax,
}

impl EchoStoppingProfile {
    /// Returns the marginal Team DPS gain threshold (`% / 1000 WP`) below which an existing Echo
    /// slot is marked [`EchoSlotVerdict::SufficientStop`].
    #[must_use]
    pub const fn stopping_threshold_pct_per_1000_wp(self) -> f64 {
        match self {
            Self::ResourceSaver => 1.0,
            Self::Balanced => 0.5,
            Self::MinMax => 0.25,
        }
    }

    const fn tuning_strategy(self) -> TuningStrategyProfile {
        match self {
            Self::ResourceSaver => TuningStrategyProfile::SaveExp,
            Self::Balanced => TuningStrategyProfile::Balanced,
            Self::MinMax => TuningStrategyProfile::MinMaxDoubleCrit,
        }
    }
}

/// Category of an actionable progression step in [`AccountRoadmapReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadmapActionKind {
    /// Leveling an assigned Weapon to its next milestone (`70 / 80 / 90`).
    WeaponLevel,
    /// Leveling a specific Forte skill tree (`Normal`, `Skill`, `Forte`, `Liberation`, `Intro`).
    ForteSkill,
    /// Unlocking remaining Forte stat & inherent passive bonus nodes (`→ 10/10`).
    ForteBonusNodes,
    /// Leveling & ascending a Resonator to their next milestone (`70 / 80 / 90`).
    ResonatorLevel,
    /// Tuning compatible `+0` Echoes already owned in inventory before spending Tacet Field Waveplates.
    EchoTuneStock,
    /// Re-farming a weak or missing Echo slot (Tacet Field / Overworld Boss).
    EchoRefarm,
}

/// Mathematical stopping-criteria verdict for one Echo slot (`1..=5`) of a team member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoSlotVerdict {
    /// Diminishing returns reached or Support already functional — stop investing in this slot.
    SufficientStop,
    /// Compatible `+0` Echoes already sit in inventory with viable upgrade odds — tune stock first.
    TuneOwnedStock,
    /// Genuine weak link with high marginal Team DPS gain per 1000 WP — re-farm priority.
    RefarmPriority,
}

/// Granularity mode mirroring `wuwa_data::storage::ResourceInventoryMode`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadmapResourceInventoryMode {
    /// Uses generic Forgery gold boxes and generic weekly boss materials.
    #[default]
    Quick,
    /// Deducts class-specific Forgery gold buckets first, then falls back to generic stock.
    Detailed,
}

impl RoadmapResourceInventoryMode {
    /// Returns the canonical wire label (`"quick"` or `"detailed"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "quick",
            Self::Detailed => "detailed",
        }
    }
}

/// Owned account material inventory supplied to [`generate_account_roadmap`] for net-cost deduction.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountResourceStock {
    /// Active inventory granularity mode (`"quick"` or `"detailed"`).
    pub mode: RoadmapResourceInventoryMode,
    /// Available Shell Credits.
    pub shell_credits: u64,
    /// Premium Resonance Potion equivalents (20,000 Resonator EXP each).
    pub resonator_exp: u64,
    /// Premium Energy Core equivalents (20,000 Weapon EXP each).
    pub weapon_exp: u64,
    /// Premium Sealed Tube equivalents (5,000 Echo EXP each).
    pub echo_exp: u64,
    /// Available Premium Tuners.
    pub premium_tuners: u64,
    /// Available Crystal Solvents (60 Waveplates each).
    pub crystal_solvents: u32,
    /// Generic gold-tier Forgery equivalents.
    pub generic_forgery_gold: u32,
    /// Generic weekly boss challenge materials.
    pub generic_weekly_boss_mats: u32,
    /// Gold-tier Forgery equivalents keyed by weapon class (Detailed mode).
    pub forgery_gold_by_weapon_type: BTreeMap<String, u32>,
    /// Weekly boss materials keyed by canonical identifier (Detailed mode).
    pub weekly_boss_mats_by_key: BTreeMap<String, u32>,
    /// Overworld boss ascension materials keyed by canonical identifier (Detailed mode).
    pub overworld_boss_mats_by_key: BTreeMap<String, u32>,
    /// Regional ascension flowers keyed by canonical identifier (Detailed mode).
    pub ascension_flowers_by_key: BTreeMap<String, u32>,
}

/// Complete domain input for [`generate_account_roadmap`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRoadmapInput {
    /// Owned Resonators in the account.
    pub resonators: Vec<AccountResonatorEntry>,
    /// Owned (or synthesized virtual) Weapons available for conflict-free assignment.
    pub owned_weapons: Vec<AccountWeaponCandidate>,
    /// Optional explicit owned weapon count for solver metadata consistency.
    #[serde(default)]
    pub reported_owned_weapon_count: Option<usize>,
    /// Owned Echoes (including `+0` stacks with `quantity >= 1`).
    pub echoes: Vec<Echo>,
    /// Current material inventory stock used for sequential net Waveplate deduction.
    #[serde(default)]
    pub resources: AccountResourceStock,
    /// Roadmap planning mode (`FocusTeam`, `ToaMultiTeam`, or `GlobalAccount`).
    #[serde(default)]
    pub mode: AccountRoadmapMode,
    /// Explicit member IDs (`1..=3`) targeted in [`AccountRoadmapMode::FocusTeam`].
    #[serde(default)]
    pub focus_member_ids: Vec<String>,
    /// Rotation execution style (`Standard` or `Quickswap`).
    #[serde(default)]
    pub rotation_style: RotationStyle,
    /// Gear sharing policy across disjoint teams (`ToaSwapBetweenTeams` or `StrictNoShare`).
    #[serde(default)]
    pub gear_sharing_policy: GearSharingPolicy,
    /// Echo stopping-criteria profile (`ResourceSaver`, `Balanced`, or `MinMax`).
    #[serde(default)]
    pub stopping_profile: EchoStoppingProfile,
    /// Echo upgrade cutoff strategy (`Auto`, `UltraEcoPlus5`, `EcoPlus10`, `BalancedPlus15`, `FastPlus20`, `RushPlus25`).
    #[serde(default)]
    pub echo_upgrade_policy: EchoUpgradePolicy,
    /// Optional Sonata set farm source mapping keyed by Sonata ID or display name.
    #[serde(default)]
    pub sonata_farm_sources: HashMap<String, EchoFarmSource>,
    /// Target disjoint team count (`None` = Auto max viable up to 4; `Some(k)` clamped `1..=6`).
    #[serde(default)]
    pub target_team_count: Option<usize>,
    /// Target clear DPS baseline before safety margin (must be `> 0.0`, default `38_000.0`).
    pub target_clear_dps: f64,
    /// Comfort safety margin percentage above `target_clear_dps` (clamped `0.0..=100.0`, default `15.0`).
    pub safety_margin_pct: f64,
    /// Target enemy defensive and resistance profile.
    pub enemy: EnemyProfile,
    /// Pre-existing informational warnings propagated from the storage/catalog layer.
    #[serde(default)]
    pub initial_warnings: Vec<String>,
}

/// Missing or required progression materials for one roadmap action or the consolidated shopping list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoadmapMaterialRequirement {
    /// Required/missing Shell Credits.
    pub shell_credits: u64,
    /// Required/missing Premium Resonance Potions (20,000 Resonator EXP each).
    pub resonator_exp: u64,
    /// Required/missing Premium Energy Cores (20,000 Weapon EXP each).
    pub weapon_exp: u64,
    /// Required/missing Premium Sealed Tubes (5,000 Echo EXP each).
    pub echo_exp: u64,
    /// Required/missing Premium Tuners.
    pub premium_tuners: u64,
    /// Required/missing Gold-tier Forgery material equivalents.
    pub forgery_gold: u32,
    /// Weapon class for Forgery materials when specific to one class (e.g., `"Rectifier"`).
    pub forgery_weapon_type: Option<String>,
    /// Required/missing Weekly Boss challenge materials.
    pub weekly_boss_mats: u32,
    /// Estimated Tacet Field runs (`60 WP` each).
    pub tacet_field_runs: u32,
}

/// One ranked progression step with true Team DPS gain, gross vs net Waveplates, and missing materials.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadmapActionItem {
    /// 1-based execution priority rank.
    pub rank: usize,
    /// Canonical key of the team receiving this upgrade.
    pub team_key: String,
    /// Display name of the team receiving this upgrade.
    pub team_name: String,
    /// Target Resonator ID.
    pub resonator_id: String,
    /// Target Resonator display name.
    pub resonator_name: String,
    /// Category of upgrade.
    pub kind: RoadmapActionKind,
    /// Concise French action title (e.g., `"Monter Lethean Elegy Lv.80 → 90"`).
    pub title: String,
    /// Clear French explanation of the upgrade's impact and rationale.
    pub detail: String,
    /// Current state label (e.g., `"Nv.80"`, `"7/10"`, `"RV 28 %"`).
    pub current_state: String,
    /// Target state label (e.g., `"Nv.90"`, `"9/10"`, `"Stock +0 (×4)"`).
    pub target_state: String,
    /// True simulated Team DPS gain (`+DPS`).
    pub team_dps_gain: f64,
    /// True simulated Team DPS gain percentage (`+%`).
    pub team_dps_gain_pct: f64,
    /// Gross Waveplate cost before deducting owned material stock.
    pub gross_waveplates: f64,
    /// Net Waveplate cost after deducting remaining owned material stock (`>= 0.0`).
    pub net_waveplates: f64,
    /// Return on investment (`team_dps_gain_pct / (net_waveplates.max(20.0) / 100.0)`).
    pub roi_pct_per_100_wp: f64,
    /// Net missing materials remaining to farm after sequential stock deduction.
    pub materials_missing: RoadmapMaterialRequirement,
    /// Estimated natural regen days required (`net_waveplates / 240.0`).
    pub estimated_days: f64,
}

/// Per-slot Echo diagnostic evaluating Roll Value, marginal Team DPS/1000 WP, owned `+0` stock, and stop verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoSlotDiagnostic {
    /// Canonical team key.
    pub team_key: String,
    /// Display team name.
    pub team_name: String,
    /// Owner Resonator ID.
    pub resonator_id: String,
    /// Owner Resonator display name.
    pub resonator_name: String,
    /// Resonator combat role label.
    pub role: String,
    /// 1-based slot index (`1..=5`).
    pub slot_index: usize,
    /// Equipped Echo ID, or `None` if this slot is currently empty.
    pub echo_id: Option<String>,
    /// Equipped Echo name, or a French missing-slot placeholder (e.g., `"Emplacement Cost 3 vide"`).
    pub echo_name: String,
    /// Echo cost tier (`4`, `3`, or `1`).
    pub cost: u8,
    /// Active or recommended Sonata set name.
    pub sonata_set: String,
    /// Normalized desired-substat Roll Value percentage (`0.0..=100.0`).
    pub roll_value_pct: f64,
    /// Stopping-criteria verdict (`SufficientStop`, `TuneOwnedStock`, or `RefarmPriority`).
    pub verdict: EchoSlotVerdict,
    /// Clear French explanation justifying the verdict.
    pub reason: String,
    /// Marginal Team DPS gain percentage per 1,000 Waveplates for a realistic P75 slot replacement.
    pub marginal_team_dps_gain_pct_per_1000_wp: f64,
    /// Total quantity of compatible `+0` Echoes owned in inventory for this slot.
    pub matching_plus0_stock_count: u32,
    /// Combined probability (`0.0..=100.0`) that at least one owned `+0` Echo upgrades this slot.
    pub stock_upgrade_probability_pct: Option<f64>,
}

/// Team-level readiness progress against the target clear DPS threshold + Echo maturity counters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadmapTeamReadiness {
    /// Canonical team key.
    pub team_key: String,
    /// Display team name.
    pub team_name: String,
    /// Ordered member Resonator IDs.
    pub member_ids: Vec<String>,
    /// Current simulated Team DPS.
    pub current_dps: f64,
    /// Projected potential Team DPS.
    pub potential_dps: f64,
    /// Target comfortable clear DPS (`target_clear_dps * (1 + safety_margin_pct / 100)`).
    pub target_ready_dps: f64,
    /// Percentage progress toward `target_ready_dps` (`0.0..=100.0`).
    pub readiness_pct: f64,
    /// `true` when `current_dps >= target_ready_dps`.
    pub is_ready: bool,
    /// Number of Echo slots across this team marked [`EchoSlotVerdict::SufficientStop`].
    pub sufficient_echo_slots: usize,
    /// Total Echo slots across this team (`members.len() * 5`).
    pub total_echo_slots: usize,
    /// Concise French summary of the #1 recommended next focus for this team.
    pub recommended_next_focus: String,
}

/// Concrete farming and tuning plan for one non-sufficient Echo slot in the active roadmap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoFarmSlotPlan {
    /// Target Resonator ID.
    pub resonator_id: String,
    /// Target Resonator display name.
    pub resonator_name: String,
    /// 1-based index of the team inside `AccountRoadmapReport::teams`.
    pub team_index: usize,
    /// 1-based Echo slot index (`1..=5`).
    pub slot_index: usize,
    /// Echo cost tier (`Cost4`, `Cost3`, `Cost1`).
    pub cost: EchoCost,
    /// Target Sonata set name or canonical ID.
    pub sonata_set: String,
    /// Target primary main stat for this slot.
    pub target_main_stat: MainStatKind,
    /// Current Roll Value percentage (`0.0..=100.0`, `0.0` when slot is empty).
    pub current_rv_pct: f64,
    /// Stopping-criteria verdict (`tune_owned_stock` or `refarm_priority`).
    pub verdict: EchoSlotVerdict,
    /// Classified Echo acquisition source.
    pub farm_source: EchoFarmSource,
    /// Classified acquisition difficulty for a matching `+0` Echo.
    pub farm_difficulty: EchoFarmDifficulty,
    /// Target substat completion goal for this slot.
    pub upgrade_goal: EchoUpgradeGoal,
    /// Concrete cutoff policy applied to this slot (explicit user choice or `Auto` selection).
    pub recommended_policy: EchoUpgradePolicy,
    /// Concise French tuning rule for this slot's policy and goal.
    pub tuning_rule_fr: String,
    /// Quantity of compatible `+0` Echoes already owned in inventory.
    pub owned_plus0_count: u32,
    /// Expected number of `+0` Echoes needed to finish this slot under `recommended_policy`.
    pub expected_echoes_needed: f64,
    /// Expected net Echo EXP consumed (after 75% salvage refund on failed pieces).
    pub expected_net_echo_exp: u64,
    /// Expected net Premium Tuners consumed (after 30% salvage refund on failed pieces).
    pub expected_net_tuners: u64,
    /// Expected Waveplates spent farming missing `+0` Echoes (`0` for `tune_owned_stock`, Boss, and Nightmare Nest).
    pub expected_waveplates: u32,
    /// Expected real-time minutes spent farming missing `+0` Echoes.
    pub expected_farm_minutes: f64,
    /// Marginal Team DPS gain percentage per 1,000 Waveplates for this slot.
    pub marginal_team_dps_pct_per_1000_wp: f64,
}

/// One actionable farming routine grouping slots sharing the same acquisition cadence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoFarmRoutineGroup {
    /// Stable group key (`"tune_owned_stock"`, `"nightmare_nest"`, `"nightmare_boss"`, `"tacet_field_gateways"`, `"overworld_route"`).
    pub group_key: String,
    /// Concise French group title.
    pub title_fr: String,
    /// Concise French subtitle explaining the routine and recommended cutoff approach.
    pub subtitle_fr: String,
    /// Short Waveplate badge label (e.g., `"0 WP"`, `"60 WP / run"`).
    pub waveplates_label: String,
    /// Sum of `expected_echoes_needed` across all slots in this group.
    pub total_expected_plus0_echoes: f64,
    /// Sum of `expected_waveplates` across all slots in this group.
    pub total_expected_waveplates: u32,
    /// Sum of `expected_farm_minutes` across all slots in this group.
    pub total_expected_farm_minutes: f64,
    /// Ordered Echo slots belonging to this routine group.
    pub slots: Vec<EchoFarmSlotPlan>,
}

/// Complete Echo farming plan & 5-cutoff strategy simulator aggregated across all non-sufficient
/// Echo slots of the active account roadmap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoFarmingPlanReport {
    /// Upgrade policy requested by the user (`auto` or one of the 5 concrete cutoff policies).
    pub selected_policy: EchoUpgradePolicy,
    /// Side-by-side comparison of all 5 concrete cutoff policies aggregated over all active slots.
    pub strategy_overview: Vec<EchoStrategyComparisonRow>,
    /// Non-sufficient Echo slots grouped into actionable farming routines (0-WP routines first).
    pub routine_groups: Vec<EchoFarmRoutineGroup>,
    /// Total count of non-sufficient Echo slots (`TuneOwnedStock` + `RefarmPriority`).
    pub total_slots_to_farm: usize,
    /// Total expected `+0` Echoes needed across all slots under `selected_policy`.
    pub total_expected_plus0_echoes: f64,
    /// Total expected net Echo EXP needed across all slots under `selected_policy`.
    pub total_expected_net_echo_exp: u64,
    /// Total expected net Premium Tuners needed across all slots under `selected_policy`.
    pub total_expected_net_tuners: u64,
    /// Total expected Waveplates to acquire missing `+0` Echoes under `selected_policy`.
    pub total_expected_waveplates: u32,
    /// Total expected real-time farming minutes under `selected_policy`.
    pub total_expected_farm_minutes: f64,
    /// Player's available Echo EXP stock in raw EXP (`resources.echo_exp * 5_000`).
    pub stock_echo_exp_available: u64,
    /// Player's available Premium Tuners stock (`resources.premium_tuners`).
    pub stock_tuners_available: u64,
    /// Percentage of `total_expected_net_echo_exp` covered by current stock (`0.0..=100.0`).
    pub stock_echo_exp_coverage_pct: f64,
    /// Percentage of `total_expected_net_tuners` covered by current stock (`0.0..=100.0`).
    pub stock_tuners_coverage_pct: f64,
}

/// Internal slot metadata captured during Echo slot evaluation to construct [`EchoFarmingPlanReport`].
#[derive(Debug, Clone)]
struct PendingEchoFarmSlot {
    resonator_id: String,
    resonator_name: String,
    team_index: usize,
    slot_index: usize,
    cost: EchoCost,
    sonata_set: String,
    sonata_key: String,
    target_main_stat: MainStatKind,
    current_rv_pct: f64,
    verdict: EchoSlotVerdict,
    is_pure_support: bool,
    desired_substats: Vec<SubstatKind>,
    owned_plus0_count: u32,
    marginal_team_dps_pct_per_1000_wp: f64,
}

/// Complete multi-mode Account Roadmap report returned to the UI and IPC callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRoadmapReport {
    /// Selected planning mode.
    pub mode: AccountRoadmapMode,
    /// Selected rotation style.
    pub rotation_style: RotationStyle,
    /// Selected gear sharing policy.
    pub gear_sharing_policy: GearSharingPolicy,
    /// Selected Echo stopping profile.
    pub stopping_profile: EchoStoppingProfile,
    /// Active stopping threshold (`% Team DPS / 1000 WP`).
    pub stopping_threshold_pct_per_1000_wp: f64,
    /// Active resource inventory granularity mode (`"quick"` or `"detailed"`).
    pub resource_inventory_mode: String,
    /// Target comfortable clear DPS (`target_clear_dps * (1 + safety_margin_pct / 100)`).
    pub target_ready_dps: f64,
    /// Readiness breakdown for every targeted team.
    pub teams: Vec<RoadmapTeamReadiness>,
    /// Ordered progression roadmap with sequential net Waveplate/material deduction.
    pub actions: Vec<RoadmapActionItem>,
    /// Full 5-slot Echo diagnostics for every member of every targeted team.
    pub echo_diagnostics: Vec<EchoSlotDiagnostic>,
    /// Count of Echo slots marked [`EchoSlotVerdict::SufficientStop`].
    pub stopped_echo_count: usize,
    /// Count of Echo slots marked [`EchoSlotVerdict::TuneOwnedStock`].
    pub tune_stock_echo_count: usize,
    /// Count of Echo slots marked [`EchoSlotVerdict::RefarmPriority`].
    pub refarm_echo_count: usize,
    /// Sum of gross Waveplates across all actions.
    pub total_gross_waveplates: f64,
    /// Sum of net Waveplates across all actions after stock deduction.
    pub total_net_waveplates: f64,
    /// Estimated total days of natural Waveplate regen (`total_net_waveplates / 240.0`).
    pub total_estimated_days: f64,
    /// Consolidated shopping list summing `materials_missing` across all actions.
    pub shopping_list: RoadmapMaterialRequirement,
    /// Full account Echo farming plan & 5-cutoff Markov strategy simulator across all non-sufficient slots.
    pub echo_farming_plan: EchoFarmingPlanReport,
    /// Non-fatal informational notes and warnings in French.
    pub warnings: Vec<String>,
}

/// Internal candidate action before sequential stock deduction and final ranking.
#[derive(Debug, Clone)]
struct CandidateAction {
    team_key: String,
    team_name: String,
    team_is_ready: bool,
    team_readiness_pct: f64,
    resonator_id: String,
    resonator_name: String,
    kind: RoadmapActionKind,
    title: String,
    detail: String,
    current_state: String,
    target_state: String,
    team_dps_gain: f64,
    team_dps_gain_pct: f64,
    gross_materials: RoadmapMaterialRequirement,
    /// Extra non-deductible Waveplates (e.g., overworld ascension boss runs not covered by Quick/Detailed EXP stock).
    base_extra_wp: f64,
    /// Minimum Tacet Field runs required to acquire raw Echo drops even when Tubes/Tuners are in stock.
    min_tacet_runs_for_drop: u32,
    gross_waveplates: f64,
    /// Optional deduplication key for shared Weapons/Echoes under `ToaSwapBetweenTeams`.
    dedup_key: Option<String>,
}

/// Generates a multi-mode Account Progression Roadmap with true Team-DPS evaluation,
/// sequential net Waveplate/material deduction, and mathematical Echo stopping diagnostics.
pub fn generate_account_roadmap(
    input: &AccountRoadmapInput,
) -> Result<AccountRoadmapReport, DomainError> {
    input.enemy.validate()?;

    if !input.target_clear_dps.is_finite() || input.target_clear_dps <= 0.0 {
        return Err(DomainError::InvalidStat {
            field: "target_clear_dps",
            value: input.target_clear_dps,
        });
    }
    if !input.safety_margin_pct.is_finite() {
        return Err(DomainError::InvalidStat {
            field: "safety_margin_pct",
            value: input.safety_margin_pct,
        });
    }

    let safety_margin_pct = input.safety_margin_pct.clamp(0.0, 100.0);
    let target_ready_dps = input.target_clear_dps * (1.0 + safety_margin_pct / 100.0);
    let stopping_threshold = input.stopping_profile.stopping_threshold_pct_per_1000_wp();
    let mut warnings = input.initial_warnings.clone();

    if input.resonators.is_empty() {
        warnings.push(
            "Aucun résonateur enregistré dans votre compte. Importez ou ajoutez vos résonateurs dans Mon Compte pour générer une roadmap.".to_string(),
        );
        return Ok(empty_report(input, target_ready_dps, warnings));
    }

    // Build lookup indexes over owned Resonators, Weapons, and validated Echoes.
    let mut resonator_by_id: HashMap<String, &AccountResonatorEntry> =
        HashMap::with_capacity(input.resonators.len());
    let mut unique_resonator_count = 0usize;
    for entry in &input.resonators {
        let key = entry.resonator_lvl90.id.trim().to_ascii_lowercase();
        if !key.is_empty() && resonator_by_id.insert(key, entry).is_none() {
            unique_resonator_count += 1;
        }
    }

    let valid_echoes: Vec<&Echo> = input
        .echoes
        .iter()
        .filter(|echo| echo.validate().is_ok())
        .collect();
    let echo_by_id: HashMap<&str, &Echo> = valid_echoes
        .iter()
        .copied()
        .map(|echo| (echo.id.as_str(), echo))
        .collect();

    let owned_weapon_by_id: HashMap<&str, &AccountWeaponCandidate> = input
        .owned_weapons
        .iter()
        .filter_map(|w| w.owned_weapon_id.as_deref().map(|id| (id, w)))
        .collect();

    // 1. Select target team(s) according to the active Roadmap Mode.
    let selected_teams = select_target_teams(
        input,
        &resonator_by_id,
        unique_resonator_count,
        &mut warnings,
    )?;

    if selected_teams.is_empty() {
        warnings.push(
            "Impossible de former une équipe exploitable à partir de votre compte actuel."
                .to_string(),
        );
        return Ok(empty_report(input, target_ready_dps, warnings));
    }

    if input.resources.crystal_solvents > 0 {
        let solvent_wp = u64::from(input.resources.crystal_solvents) * 60;
        warnings.push(format!(
            "Réserve disponible : {} Solvant(s) de cristal (= {} Waveplates immédiates, non déduites automatiquement du total net).",
            input.resources.crystal_solvents, solvent_wp
        ));
    }

    // 2. Evaluate all candidate upgrades and 5-slot Echo diagnostics per selected team.
    let mut candidate_actions: Vec<CandidateAction> = Vec::new();
    let mut echo_diagnostics: Vec<EchoSlotDiagnostic> = Vec::new();
    let mut pending_echo_farm_slots: Vec<PendingEchoFarmSlot> = Vec::new();
    let mut team_readiness_base: Vec<RoadmapTeamReadiness> =
        Vec::with_capacity(selected_teams.len());

    for (team_zero, team) in selected_teams.iter().enumerate() {
        let team_index = team_zero + 1;
        let readiness_pct = ((team.current_dps / target_ready_dps) * 100.0).clamp(0.0, 100.0);
        let is_ready = team.current_dps + 1e-6 >= target_ready_dps;

        let mut resolved_entries: Vec<&AccountResonatorEntry> =
            Vec::with_capacity(team.members.len());
        let mut resolved_weapons: Vec<AccountWeaponCandidate> =
            Vec::with_capacity(team.members.len());
        let mut resolved_echoes: Vec<Vec<Echo>> = Vec::with_capacity(team.members.len());
        let mut sim_members: Vec<CanonicalTeamMemberInput> = Vec::with_capacity(team.members.len());

        for member in &team.members {
            let key = member.resonator_id.trim().to_ascii_lowercase();
            let Some(&entry) = resonator_by_id.get(&key) else {
                continue;
            };
            let weapon =
                resolve_member_weapon(member, entry, &owned_weapon_by_id, &input.owned_weapons);
            let echoes: Vec<Echo> = member
                .assigned_echo_ids
                .iter()
                .filter_map(|id| echo_by_id.get(id.as_str()).copied().cloned())
                .collect();

            let sim_input = build_canonical_member_input(entry, &weapon, &echoes);
            resolved_entries.push(entry);
            resolved_weapons.push(weapon);
            resolved_echoes.push(echoes);
            sim_members.push(sim_input);
        }

        if sim_members.is_empty() {
            continue;
        }

        let baseline_sim = simulate_canonical_team(&CanonicalTeamSimulationInput {
            members: sim_members.clone(),
            rotation_style: input.rotation_style,
            enemy: input.enemy,
            apply_loadout_passives: true,
        })?;
        let baseline_team_dps = baseline_sim.team_dps;
        let team_start_diag_idx = echo_diagnostics.len();

        for (pos, entry) in resolved_entries.iter().enumerate() {
            let weapon = &resolved_weapons[pos];
            let member_echoes = &resolved_echoes[pos];
            let contrib = &baseline_sim.member_contributions[pos];

            // 2a. Weapon Level next milestone (< 90 -> 70 / 80 / 90)
            evaluate_weapon_level_upgrade(
                team,
                is_ready,
                readiness_pct,
                entry,
                weapon,
                pos,
                &sim_members,
                baseline_team_dps,
                input,
                &mut candidate_actions,
            )?;

            // 2b. Resonator Level next milestone (< 90 -> 70 / 80 / 90)
            evaluate_resonator_level_upgrade(
                team,
                is_ready,
                readiness_pct,
                entry,
                pos,
                &sim_members,
                baseline_team_dps,
                input,
                &mut candidate_actions,
            )?;

            // 2c. Individual Forte Skill Trees (Normal, Skill, Forte, Liberation, Intro)
            evaluate_forte_skill_upgrades(
                team,
                is_ready,
                readiness_pct,
                entry,
                pos,
                &sim_members,
                baseline_team_dps,
                input,
                &mut candidate_actions,
            )?;

            // 2d. Forte Bonus Nodes (< 10 -> 10)
            evaluate_forte_bonus_nodes_upgrade(
                team,
                is_ready,
                readiness_pct,
                entry,
                pos,
                &sim_members,
                baseline_team_dps,
                input,
                &mut candidate_actions,
            )?;

            // 2e. 5-Slot Echo Diagnostics & Stopping Criteria
            evaluate_member_echo_slots(
                team,
                team_index,
                is_ready,
                readiness_pct,
                entry,
                weapon,
                member_echoes,
                contrib.dps_share_pct,
                contrib.er_deficit_pct,
                pos,
                &sim_members,
                baseline_team_dps,
                &valid_echoes,
                input,
                stopping_threshold,
                &mut echo_diagnostics,
                &mut pending_echo_farm_slots,
                &mut candidate_actions,
            )?;
        }

        let team_diags = &echo_diagnostics[team_start_diag_idx..];
        let total_echo_slots = team_diags.len();
        let sufficient_echo_slots = team_diags
            .iter()
            .filter(|d| d.verdict == EchoSlotVerdict::SufficientStop)
            .count();

        team_readiness_base.push(RoadmapTeamReadiness {
            team_key: team.team_key.clone(),
            team_name: team.suggested_name.clone(),
            member_ids: team
                .members
                .iter()
                .map(|m| m.resonator_id.clone())
                .collect(),
            current_dps: team.current_dps,
            potential_dps: team.potential_dps,
            target_ready_dps,
            readiness_pct: round_two_decimals(readiness_pct),
            is_ready,
            sufficient_echo_slots,
            total_echo_slots,
            recommended_next_focus: String::new(),
        });
    }

    // Deduplicate shared physical gear upgrades (e.g., same weapon/echo shared across 2 ToA teams).
    let deduplicated_candidates = deduplicate_shared_gear_candidates(candidate_actions, input.mode);

    // 3. Greedy sequential prioritization & stock deduction (guarantees zero double-counting of stock).
    let (actions, shopping_list) =
        schedule_and_deduct_stock(deduplicated_candidates, &input.resources, input.mode);

    // Fill `recommended_next_focus` for each team from the highest-ranked action belonging to that team.
    for team_info in &mut team_readiness_base {
        if let Some(first_action) = actions.iter().find(|a| a.team_key == team_info.team_key) {
            team_info.recommended_next_focus = format!(
                "{} (+{:.1} % DPS équipe)",
                first_action.title, first_action.team_dps_gain_pct
            );
        } else if team_info.is_ready {
            team_info.recommended_next_focus =
                "Équipe prête ✓ — aucune priorité critique restante".to_string();
        } else {
            team_info.recommended_next_focus =
                "Progression de base complétée — optimiser les Échos ou la synergie d'équipe"
                    .to_string();
        }
    }

    let stopped_echo_count = echo_diagnostics
        .iter()
        .filter(|d| d.verdict == EchoSlotVerdict::SufficientStop)
        .count();
    let tune_stock_echo_count = echo_diagnostics
        .iter()
        .filter(|d| d.verdict == EchoSlotVerdict::TuneOwnedStock)
        .count();
    let refarm_echo_count = echo_diagnostics
        .iter()
        .filter(|d| d.verdict == EchoSlotVerdict::RefarmPriority)
        .count();

    let total_gross_waveplates =
        round_two_decimals(actions.iter().map(|a| a.gross_waveplates).sum());
    let total_net_waveplates = round_two_decimals(actions.iter().map(|a| a.net_waveplates).sum());
    let total_estimated_days = round_two_decimals(total_net_waveplates / WAVEPLATES_PER_DAY);
    let echo_farming_plan = build_echo_farming_plan(&pending_echo_farm_slots, input);

    Ok(AccountRoadmapReport {
        mode: input.mode,
        rotation_style: input.rotation_style,
        gear_sharing_policy: input.gear_sharing_policy,
        stopping_profile: input.stopping_profile,
        stopping_threshold_pct_per_1000_wp: stopping_threshold,
        resource_inventory_mode: input.resources.mode.as_str().to_string(),
        target_ready_dps: round_two_decimals(target_ready_dps),
        teams: team_readiness_base,
        actions,
        echo_diagnostics,
        stopped_echo_count,
        tune_stock_echo_count,
        refarm_echo_count,
        total_gross_waveplates,
        total_net_waveplates,
        total_estimated_days,
        shopping_list,
        echo_farming_plan,
        warnings,
    })
}

fn empty_report(
    input: &AccountRoadmapInput,
    target_ready_dps: f64,
    warnings: Vec<String>,
) -> AccountRoadmapReport {
    AccountRoadmapReport {
        mode: input.mode,
        rotation_style: input.rotation_style,
        gear_sharing_policy: input.gear_sharing_policy,
        stopping_profile: input.stopping_profile,
        stopping_threshold_pct_per_1000_wp: input
            .stopping_profile
            .stopping_threshold_pct_per_1000_wp(),
        resource_inventory_mode: input.resources.mode.as_str().to_string(),
        target_ready_dps: round_two_decimals(target_ready_dps),
        teams: Vec::new(),
        actions: Vec::new(),
        echo_diagnostics: Vec::new(),
        stopped_echo_count: 0,
        tune_stock_echo_count: 0,
        refarm_echo_count: 0,
        total_gross_waveplates: 0.0,
        total_net_waveplates: 0.0,
        total_estimated_days: 0.0,
        shopping_list: RoadmapMaterialRequirement::default(),
        echo_farming_plan: build_echo_farming_plan(&[], input),
        warnings,
    }
}

fn select_target_teams(
    input: &AccountRoadmapInput,
    resonator_by_id: &HashMap<String, &AccountResonatorEntry>,
    unique_resonator_count: usize,
    warnings: &mut Vec<String>,
) -> Result<Vec<RecommendedTeamSummary>, DomainError> {
    match input.mode {
        AccountRoadmapMode::FocusTeam => {
            let mut seen_focus: HashSet<String> = HashSet::new();
            let mut focused_entries: Vec<AccountResonatorEntry> = Vec::new();
            for raw_id in &input.focus_member_ids {
                let key = raw_id.trim().to_ascii_lowercase();
                if key.is_empty() || !seen_focus.insert(key.clone()) {
                    continue;
                }
                if let Some(&entry) = resonator_by_id.get(&key) {
                    if focused_entries.len() < 3 {
                        focused_entries.push(entry.clone());
                    }
                } else {
                    warnings.push(format!(
                        "Résonateur ciblé introuvable dans votre compte : {raw_id}."
                    ));
                }
            }

            if !focused_entries.is_empty() {
                let focused_solver_input = AccountSolverInput {
                    resonators: focused_entries,
                    owned_weapons: input.owned_weapons.clone(),
                    reported_owned_weapon_count: input.reported_owned_weapon_count,
                    echoes: input.echoes.clone(),
                    constraints: AccountTeamSolverConstraints {
                        rotation_style: input.rotation_style,
                        gear_sharing_policy: input.gear_sharing_policy,
                        sort_by: AccountTeamSortMetric::CurrentDps,
                        top_n: 1,
                        max_disjoint_teams: Some(1),
                        enemy: input.enemy,
                        required_elements: Vec::new(),
                        excluded_elements: Vec::new(),
                        pinned_resonator_ids: Vec::new(),
                        ..AccountTeamSolverConstraints::default()
                    },
                    initial_warnings: Vec::new(),
                };
                let solved = solve_account_teams(&focused_solver_input)?;
                return Ok(solved.best_team.into_iter().collect());
            }

            if !input.focus_member_ids.is_empty() {
                warnings.push(
                    "Aucun des résonateurs ciblés n'a été trouvé ; bascule automatique sur la meilleure équipe du compte.".to_string(),
                );
            }

            let full_solver_input = build_full_solver_input(input, Some(1));
            let solved = solve_account_teams(&full_solver_input)?;
            Ok(solved.best_team.into_iter().collect())
        }
        AccountRoadmapMode::ToaMultiTeam | AccountRoadmapMode::GlobalAccount => {
            let target_k = match input.target_team_count {
                Some(k) => k.clamp(1, 6),
                None => (unique_resonator_count / 3).clamp(1, 4),
            };
            let full_solver_input = build_full_solver_input(input, Some(target_k));
            let solved = solve_account_teams(&full_solver_input)?;
            if !solved.disjoint_teams.is_empty() {
                Ok(solved.disjoint_teams)
            } else {
                Ok(solved.best_team.into_iter().collect())
            }
        }
    }
}

fn build_full_solver_input(
    input: &AccountRoadmapInput,
    max_disjoint_teams: Option<usize>,
) -> AccountSolverInput {
    AccountSolverInput {
        resonators: input.resonators.clone(),
        owned_weapons: input.owned_weapons.clone(),
        reported_owned_weapon_count: input.reported_owned_weapon_count,
        echoes: input.echoes.clone(),
        constraints: AccountTeamSolverConstraints {
            rotation_style: input.rotation_style,
            gear_sharing_policy: input.gear_sharing_policy,
            sort_by: AccountTeamSortMetric::CurrentDps,
            top_n: 5,
            max_disjoint_teams,
            enemy: input.enemy,
            required_elements: Vec::new(),
            excluded_elements: Vec::new(),
            pinned_resonator_ids: Vec::new(),
            ..AccountTeamSolverConstraints::default()
        },
        initial_warnings: Vec::new(),
    }
}

fn resolve_member_weapon(
    member: &crate::account_solver::RecommendedMemberAssignment,
    entry: &AccountResonatorEntry,
    owned_weapon_by_id: &HashMap<&str, &AccountWeaponCandidate>,
    owned_weapons: &[AccountWeaponCandidate],
) -> AccountWeaponCandidate {
    if let Some(ref oid) = member.assigned_owned_weapon_id {
        if let Some(&wpn) = owned_weapon_by_id.get(oid.as_str()) {
            return wpn.clone();
        }
    }
    if let Some(wpn) = owned_weapons.iter().find(|w| {
        w.weapon_id.eq_ignore_ascii_case(&member.assigned_weapon_id)
            && w.level == member.assigned_weapon_level
            && w.rank == member.assigned_weapon_rank
    }) {
        return wpn.clone();
    }
    entry.fallback_weapon.clone()
}

fn build_canonical_member_input(
    entry: &AccountResonatorEntry,
    weapon: &AccountWeaponCandidate,
    echoes: &[Echo],
) -> CanonicalTeamMemberInput {
    let mut res_lvl90 = entry.resonator_lvl90.clone();
    let mut seq_buffs = entry.sequence_buffs.clone();
    if seq_buffs.energy_regen.abs() > EPSILON {
        res_lvl90.base_energy_regen += seq_buffs.energy_regen;
        seq_buffs.energy_regen = 0.0;
    }

    CanonicalTeamMemberInput {
        resonator_lvl90: res_lvl90,
        weapon_lvl90: weapon.stats_lvl90.clone(),
        level: entry.level.clamp(1, 120),
        weapon_level: weapon.level.clamp(1, 90),
        sequence_node: entry.sequence_node.min(6),
        sequence_buffs: seq_buffs,
        forte_levels: entry.forte_levels.map(|lv| lv.clamp(1, 10)),
        forte_bonus_nodes_unlocked: entry.forte_bonus_nodes_unlocked.min(10),
        echoes: echoes.to_vec(),
        profile: entry.profile.clone(),
        extra_buffs: ActiveBuffs::default(),
    }
}

fn simulate_variant_dps(
    members: &[CanonicalTeamMemberInput],
    input: &AccountRoadmapInput,
) -> Result<f64, DomainError> {
    let sim = simulate_canonical_team(&CanonicalTeamSimulationInput {
        members: members.to_vec(),
        rotation_style: input.rotation_style,
        enemy: input.enemy,
        apply_loadout_passives: true,
    })?;
    Ok(sim.team_dps)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_weapon_level_upgrade(
    team: &RecommendedTeamSummary,
    team_is_ready: bool,
    team_readiness_pct: f64,
    entry: &AccountResonatorEntry,
    weapon: &AccountWeaponCandidate,
    member_pos: usize,
    base_members: &[CanonicalTeamMemberInput],
    baseline_team_dps: f64,
    input: &AccountRoadmapInput,
    out: &mut Vec<CandidateAction>,
) -> Result<(), DomainError> {
    let current_lv = weapon.level.clamp(1, 90);
    if current_lv >= 90 {
        return Ok(());
    }

    let (target_lv, weapon_exp, forgery_gold, shell_credits) = if current_lv < 70 {
        let span = f64::from(70 - current_lv) / 30.0;
        let scale = span.clamp(0.35, 1.4);
        (
            70_u8,
            (24.0 * scale).round() as u64,
            (6.0 * scale.min(1.0)).round().max(2.0) as u32,
            (180_000.0 * scale).round() as u64,
        )
    } else if current_lv < 80 {
        let scale = (f64::from(80 - current_lv) / 10.0).clamp(0.25, 1.0);
        (
            80_u8,
            (16.0 * scale).round().max(4.0) as u64,
            8_u32,
            (220_000.0 * scale).round() as u64,
        )
    } else {
        let scale = (f64::from(90 - current_lv) / 10.0).clamp(0.25, 1.0);
        (
            90_u8,
            (23.0 * scale).round().max(6.0) as u64,
            12_u32,
            (320_000.0 * scale).round() as u64,
        )
    };

    let mut variant = base_members.to_vec();
    variant[member_pos].weapon_level = target_lv;
    let new_dps = simulate_variant_dps(&variant, input)?;
    let gain_dps = (new_dps - baseline_team_dps).max(0.0);
    let gain_pct = pct_gain(gain_dps, baseline_team_dps);

    if gain_pct < MIN_GENERAL_UPGRADE_GAIN_PCT {
        return Ok(());
    }

    let gross_materials = RoadmapMaterialRequirement {
        shell_credits,
        resonator_exp: 0,
        weapon_exp,
        echo_exp: 0,
        premium_tuners: 0,
        forgery_gold,
        forgery_weapon_type: Some(weapon.weapon_type.clone()),
        weekly_boss_mats: 0,
        tacet_field_runs: 0,
    };
    let gross_waveplates = estimate_waveplates_for_materials(&gross_materials, 0.0, 0);

    let dedup_key = weapon
        .owned_weapon_id
        .as_ref()
        .map(|oid| format!("wpn:{oid}:{target_lv}"));

    out.push(CandidateAction {
        team_key: team.team_key.clone(),
        team_name: team.suggested_name.clone(),
        team_is_ready,
        team_readiness_pct,
        resonator_id: entry.resonator_lvl90.id.clone(),
        resonator_name: entry.resonator_lvl90.name.clone(),
        kind: RoadmapActionKind::WeaponLevel,
        title: format!(
            "Monter {} Lv.{} → {}",
            weapon.weapon_name, current_lv, target_lv
        ),
        detail: format!(
            "Passer {} (portée par {}) au Lv.{} augmente son ATK de base et sa stat secondaire pour +{:.2} % DPS d'équipe sans RNG.",
            weapon.weapon_name, entry.resonator_lvl90.name, target_lv, gain_pct
        ),
        current_state: format!("Lv.{current_lv}"),
        target_state: format!("Lv.{target_lv}"),
        team_dps_gain: gain_dps,
        team_dps_gain_pct: gain_pct,
        gross_materials,
        base_extra_wp: 0.0,
        min_tacet_runs_for_drop: 0,
        gross_waveplates,
        dedup_key,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn evaluate_resonator_level_upgrade(
    team: &RecommendedTeamSummary,
    team_is_ready: bool,
    team_readiness_pct: f64,
    entry: &AccountResonatorEntry,
    member_pos: usize,
    base_members: &[CanonicalTeamMemberInput],
    baseline_team_dps: f64,
    input: &AccountRoadmapInput,
    out: &mut Vec<CandidateAction>,
) -> Result<(), DomainError> {
    let current_lv = entry.level.clamp(1, 90);
    if current_lv >= 90 {
        return Ok(());
    }

    let (target_lv, resonator_exp, shell_credits, boss_ascension_wp) = if current_lv < 70 {
        let scale = (f64::from(70 - current_lv) / 30.0).clamp(0.35, 1.4);
        (
            70_u8,
            (28.0 * scale).round() as u64,
            (220_000.0 * scale).round() as u64,
            180.0,
        )
    } else if current_lv < 80 {
        let scale = (f64::from(80 - current_lv) / 10.0).clamp(0.25, 1.0);
        (
            80_u8,
            (22.0 * scale).round().max(5.0) as u64,
            (240_000.0 * scale).round() as u64,
            240.0,
        )
    } else {
        let scale = (f64::from(90 - current_lv) / 10.0).clamp(0.25, 1.0);
        (
            90_u8,
            (36.0 * scale).round().max(8.0) as u64,
            (350_000.0 * scale).round() as u64,
            180.0,
        )
    };

    let mut variant = base_members.to_vec();
    variant[member_pos].level = target_lv;
    let new_dps = simulate_variant_dps(&variant, input)?;
    let gain_dps = (new_dps - baseline_team_dps).max(0.0);
    let gain_pct = pct_gain(gain_dps, baseline_team_dps);

    if gain_pct < MIN_GENERAL_UPGRADE_GAIN_PCT {
        return Ok(());
    }

    let gross_materials = RoadmapMaterialRequirement {
        shell_credits,
        resonator_exp,
        weapon_exp: 0,
        echo_exp: 0,
        premium_tuners: 0,
        forgery_gold: 0,
        forgery_weapon_type: None,
        weekly_boss_mats: 0,
        tacet_field_runs: 0,
    };
    let gross_waveplates =
        estimate_waveplates_for_materials(&gross_materials, boss_ascension_wp, 0);

    out.push(CandidateAction {
        team_key: team.team_key.clone(),
        team_name: team.suggested_name.clone(),
        team_is_ready,
        team_readiness_pct,
        resonator_id: entry.resonator_lvl90.id.clone(),
        resonator_name: entry.resonator_lvl90.name.clone(),
        kind: RoadmapActionKind::ResonatorLevel,
        title: format!(
            "Monter {} Lv.{} → {}",
            entry.resonator_lvl90.name, current_lv, target_lv
        ),
        detail: format!(
            "L'ascension et le niveau {} améliorent les stats de base et le multiplicateur de DEF ennemie (+{:.2} % DPS d'équipe).",
            target_lv, gain_pct
        ),
        current_state: format!("Lv.{current_lv}"),
        target_state: format!("Lv.{target_lv}"),
        team_dps_gain: gain_dps,
        team_dps_gain_pct: gain_pct,
        gross_materials,
        base_extra_wp: boss_ascension_wp,
        min_tacet_runs_for_drop: 0,
        gross_waveplates,
        dedup_key: None,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn evaluate_forte_skill_upgrades(
    team: &RecommendedTeamSummary,
    team_is_ready: bool,
    team_readiness_pct: f64,
    entry: &AccountResonatorEntry,
    member_pos: usize,
    base_members: &[CanonicalTeamMemberInput],
    baseline_team_dps: f64,
    input: &AccountRoadmapInput,
    out: &mut Vec<CandidateAction>,
) -> Result<(), DomainError> {
    const FORTE_TREE_LABELS: [&str; 5] = [
        "Attaque Normale",
        "Compétence (E)",
        "Forte Circuit",
        "Libération (R)",
        "Intro",
    ];

    for (tree_idx, tree_label) in FORTE_TREE_LABELS.iter().enumerate() {
        let current_lv = entry.forte_levels[tree_idx].clamp(1, 10);
        if current_lv >= 10 {
            continue;
        }

        let (target_lv, forgery_gold, weekly_boss_mats, shell_credits) = if current_lv < 6 {
            let steps = u32::from(6 - current_lv);
            (6_u8, steps.clamp(1, 4), 0_u32, u64::from(steps) * 18_000)
        } else if current_lv < 8 {
            let steps = u32::from(8 - current_lv);
            (8_u8, steps * 4, steps, u64::from(steps) * 70_000)
        } else if current_lv < 9 {
            (9_u8, 6_u32, 1_u32, 100_000_u64)
        } else {
            (10_u8, 9_u32, 1_u32, 120_000_u64)
        };

        let mut variant = base_members.to_vec();
        variant[member_pos].forte_levels[tree_idx] = target_lv;
        let new_dps = simulate_variant_dps(&variant, input)?;
        let gain_dps = (new_dps - baseline_team_dps).max(0.0);
        let gain_pct = pct_gain(gain_dps, baseline_team_dps);

        // Skip negligible trees (e.g., Intro or Basic Attack on pure supports).
        if gain_pct < MIN_FORTE_TREE_GAIN_PCT {
            continue;
        }

        let gross_materials = RoadmapMaterialRequirement {
            shell_credits,
            resonator_exp: 0,
            weapon_exp: 0,
            echo_exp: 0,
            premium_tuners: 0,
            forgery_gold,
            forgery_weapon_type: Some(entry.weapon_type.clone()),
            weekly_boss_mats,
            tacet_field_runs: 0,
        };
        let gross_waveplates = estimate_waveplates_for_materials(&gross_materials, 0.0, 0);

        out.push(CandidateAction {
            team_key: team.team_key.clone(),
            team_name: team.suggested_name.clone(),
            team_is_ready,
            team_readiness_pct,
            resonator_id: entry.resonator_lvl90.id.clone(),
            resonator_name: entry.resonator_lvl90.name.clone(),
            kind: RoadmapActionKind::ForteSkill,
            title: format!(
                "{} : {} {} → {}",
                entry.resonator_lvl90.name, tree_label, current_lv, target_lv
            ),
            detail: format!(
                "Augmenter l'arbre {} de {} à {} accroît directement les multiplicateurs de rotation (+{:.2} % DPS d'équipe).",
                tree_label, current_lv, target_lv, gain_pct
            ),
            current_state: format!("Nv.{current_lv}"),
            target_state: format!("Nv.{target_lv}"),
            team_dps_gain: gain_dps,
            team_dps_gain_pct: gain_pct,
            gross_materials,
            base_extra_wp: 0.0,
            min_tacet_runs_for_drop: 0,
            gross_waveplates,
            dedup_key: None,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn evaluate_forte_bonus_nodes_upgrade(
    team: &RecommendedTeamSummary,
    team_is_ready: bool,
    team_readiness_pct: f64,
    entry: &AccountResonatorEntry,
    member_pos: usize,
    base_members: &[CanonicalTeamMemberInput],
    baseline_team_dps: f64,
    input: &AccountRoadmapInput,
    out: &mut Vec<CandidateAction>,
) -> Result<(), DomainError> {
    let current_nodes = entry.forte_bonus_nodes_unlocked.min(10);
    if current_nodes >= 10 {
        return Ok(());
    }

    let missing_nodes = 10 - current_nodes;
    let mut variant = base_members.to_vec();
    variant[member_pos].forte_bonus_nodes_unlocked = 10;
    let new_dps = simulate_variant_dps(&variant, input)?;
    let gain_dps = (new_dps - baseline_team_dps).max(0.0);
    let gain_pct = pct_gain(gain_dps, baseline_team_dps);

    if gain_pct < MIN_GENERAL_UPGRADE_GAIN_PCT {
        return Ok(());
    }

    let gross_materials = RoadmapMaterialRequirement {
        shell_credits: u64::from(missing_nodes) * 35_000,
        resonator_exp: 0,
        weapon_exp: 0,
        echo_exp: 0,
        premium_tuners: 0,
        forgery_gold: u32::from(missing_nodes) * 2,
        forgery_weapon_type: Some(entry.weapon_type.clone()),
        weekly_boss_mats: u32::from(missing_nodes.div_ceil(3)),
        tacet_field_runs: 0,
    };
    let gross_waveplates = estimate_waveplates_for_materials(&gross_materials, 0.0, 0);

    out.push(CandidateAction {
        team_key: team.team_key.clone(),
        team_name: team.suggested_name.clone(),
        team_is_ready,
        team_readiness_pct,
        resonator_id: entry.resonator_lvl90.id.clone(),
        resonator_name: entry.resonator_lvl90.name.clone(),
        kind: RoadmapActionKind::ForteBonusNodes,
        title: format!(
            "{} : Débloquer {} nœuds bonus Forte ({}/10 → 10/10)",
            entry.resonator_lvl90.name, missing_nodes, current_nodes
        ),
        detail: format!(
            "Débloque les {} nœuds de stats permanentes et passifs inhérents restants (+{:.2} % DPS d'équipe).",
            missing_nodes, gain_pct
        ),
        current_state: format!("{current_nodes}/10"),
        target_state: "10/10".to_string(),
        team_dps_gain: gain_dps,
        team_dps_gain_pct: gain_pct,
        gross_materials,
        base_extra_wp: 0.0,
        min_tacet_runs_for_drop: 0,
        gross_waveplates,
        dedup_key: None,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn evaluate_member_echo_slots(
    team: &RecommendedTeamSummary,
    team_index: usize,
    team_is_ready: bool,
    team_readiness_pct: f64,
    entry: &AccountResonatorEntry,
    weapon: &AccountWeaponCandidate,
    member_echoes: &[Echo],
    dps_share_pct: f64,
    er_deficit_pct: f64,
    member_pos: usize,
    base_members: &[CanonicalTeamMemberInput],
    baseline_team_dps: f64,
    valid_inventory_echoes: &[&Echo],
    input: &AccountRoadmapInput,
    stopping_threshold: f64,
    diagnostics_out: &mut Vec<EchoSlotDiagnostic>,
    pending_farm_slots_out: &mut Vec<PendingEchoFarmSlot>,
    actions_out: &mut Vec<CandidateAction>,
) -> Result<(), DomainError> {
    let desired_substats = if entry.recommended_substats.is_empty() {
        default_desired_substats_for(entry.scaling_stat, entry.primary_damage_kind)
    } else {
        entry.recommended_substats.clone()
    };
    let max_possible_rv = desired_substats
        .iter()
        .copied()
        .collect::<HashSet<_>>()
        .len()
        .clamp(1, 5) as f64;

    let is_pure_support = is_support_member(entry);
    let is_support_or_low_share =
        is_pure_support || (!entry.profile.has_tag(ArchetypeTag::MainDps) && dps_share_pct < 12.0);
    let support_er_satisfied_full =
        is_support_or_low_share && er_deficit_pct <= 0.1 && member_echoes.len() >= 5;

    let primary_sonata_display = entry
        .recommended_sonata_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_sonata_for_element(entry.resonator_lvl90.element));
    let primary_sonata_key = normalize_sonata_key(primary_sonata_display);
    let secondary_sonata_key = entry
        .recommended_secondary_sonata_id
        .as_deref()
        .map(normalize_sonata_key)
        .filter(|k| !k.is_empty());
    let tertiary_sonata_key = entry
        .recommended_tertiary_sonata_id
        .as_deref()
        .map(normalize_sonata_key)
        .filter(|k| !k.is_empty());

    let missing_costs = infer_missing_slot_costs(entry, member_echoes);
    let mut missing_cursor = 0usize;

    let resonator_id_lower = entry.resonator_lvl90.id.trim().to_ascii_lowercase();
    let resonator_name_lower = entry.resonator_lvl90.name.trim().to_ascii_lowercase();

    for slot_zero in 0..5 {
        let slot_index = slot_zero + 1;
        let existing_echo = member_echoes.get(slot_zero);

        let (slot_cost, slot_sonata_display, slot_sonata_key, echo_id, echo_name, current_rv) =
            if let Some(echo) = existing_echo {
                let echo_set_key = normalize_sonata_key(&echo.sonata_set);
                let is_on_recommended_set = echo_set_key == primary_sonata_key
                    || secondary_sonata_key
                        .as_deref()
                        .is_some_and(|sec| echo_set_key == sec)
                    || tertiary_sonata_key
                        .as_deref()
                        .is_some_and(|ter| echo_set_key == ter);
                let target_sonata = if is_on_recommended_set {
                    echo.sonata_set.clone()
                } else {
                    primary_sonata_display.to_string()
                };
                let target_key = normalize_sonata_key(&target_sonata);
                (
                    echo.cost,
                    target_sonata,
                    target_key,
                    Some(echo.id.clone()),
                    echo.name.clone(),
                    echo.roll_value_score(&desired_substats),
                )
            } else {
                let cost = missing_costs
                    .get(missing_cursor)
                    .copied()
                    .unwrap_or(EchoCost::Cost1);
                missing_cursor += 1;
                (
                    cost,
                    primary_sonata_display.to_string(),
                    primary_sonata_key.clone(),
                    None,
                    format!("Emplacement Cost {} vide", cost.cost_value()),
                    0.0,
                )
            };

        let roll_value_pct = if existing_echo.is_some() {
            round_two_decimals(((current_rv / max_possible_rv) * 100.0).clamp(0.0, 100.0))
        } else {
            0.0
        };

        // Construct realistic 75th-percentile replacement Echo and measure true Team DPS gain.
        let replacement = build_p75_replacement_echo(
            entry,
            weapon,
            member_echoes,
            slot_zero,
            slot_cost,
            &slot_sonata_display,
            is_pure_support,
            er_deficit_pct,
        );
        let mut variant = base_members.to_vec();
        if slot_zero < variant[member_pos].echoes.len() {
            variant[member_pos].echoes[slot_zero] = replacement.clone();
        } else {
            variant[member_pos].echoes.push(replacement.clone());
        }
        let replaced_dps = simulate_variant_dps(&variant, input)?;
        let delta_dps = (replaced_dps - baseline_team_dps).max(0.0);
        let delta_pct = pct_gain(delta_dps, baseline_team_dps);

        let refarm_reference_wp = if existing_echo.is_none() {
            REFARM_WP_EMPTY_SLOT
        } else {
            match slot_cost {
                EchoCost::Cost4 => REFARM_WP_COST4,
                EchoCost::Cost1 => REFARM_WP_COST1,
                EchoCost::Cost3 => REFARM_WP_COST3,
            }
        };
        let marginal_per_1000_wp = round_two_decimals(delta_pct * (1000.0 / refarm_reference_wp));

        // Count compatible owned `+0` Echo stacks in inventory and compute exact combined odds.
        let matching_plus0_stock_count = count_matching_plus0_stock(
            valid_inventory_echoes,
            slot_cost,
            &slot_sonata_key,
            entry,
            is_pure_support,
            er_deficit_pct,
            &resonator_id_lower,
            &resonator_name_lower,
        );

        let stock_upgrade_probability_pct = if matching_plus0_stock_count > 0 {
            let target_rv = if existing_echo.is_some() && current_rv > 0.05 {
                (current_rv + 0.10).min(max_possible_rv)
            } else {
                1.2_f64.min(max_possible_rv)
            };
            evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
                current_substats: Vec::new(),
                desired_substats: desired_substats.clone(),
                target_min_roll_value: Some(target_rv),
                strategy: input.stopping_profile.tuning_strategy(),
                stock_quantity: matching_plus0_stock_count,
            })
            .ok()
            .and_then(|advice| {
                if matching_plus0_stock_count > 1 {
                    advice
                        .stock_beat_target_probability_pct
                        .or(advice.beat_target_rv_probability_pct)
                } else {
                    advice.beat_target_rv_probability_pct
                }
            })
        } else {
            None
        };

        let existing_main_stat_valid = existing_echo.is_some_and(|e| {
            is_valid_main_stat_for_member(e.cost, e.main_stat_kind, entry, is_pure_support, true)
        });

        // Apply the 4 mathematical stopping-criteria rules.
        let (verdict, reason) = if support_er_satisfied_full && existing_main_stat_valid {
            (
                EchoSlotVerdict::SufficientStop,
                "Support déjà fonctionnel (ER atteinte, part DPS < 12 %) — stop ici, passe aux DPS"
                    .to_string(),
            )
        } else if existing_echo.is_some() && marginal_per_1000_wp < stopping_threshold {
            (
                EchoSlotVerdict::SufficientStop,
                format!(
                    "Rendements décroissants ({marginal_per_1000_wp:.2} % < {stopping_threshold:.2} % DPS / 1000 WP) — Écho suffisant, passe au perso ou à la team suivante"
                ),
            )
        } else if matching_plus0_stock_count > 0
            && stock_upgrade_probability_pct.unwrap_or(0.0) >= MIN_STOCK_TUNE_PROBABILITY_PCT
        {
            let prob = stock_upgrade_probability_pct.unwrap_or(0.0);
            (
                EchoSlotVerdict::TuneOwnedStock,
                format!(
                    "{matching_plus0_stock_count} Échos +0 compatibles en stock (P ≈ {prob:.1} %) — tuner avant de farmer Tacet Field"
                ),
            )
        } else {
            (
                EchoSlotVerdict::RefarmPriority,
                format!(
                    "Maillon faible (+{marginal_per_1000_wp:.2} % DPS équipe / 1000 WP) — à re-farmer en priorité"
                ),
            )
        };

        // Emit actionable roadmap items for `TuneOwnedStock` and `RefarmPriority`.
        match verdict {
            EchoSlotVerdict::SufficientStop => {}
            EchoSlotVerdict::TuneOwnedStock => {
                let prob = stock_upgrade_probability_pct.unwrap_or(20.0);
                let expected_gain_factor = (prob / 100.0).clamp(0.35, 1.0);
                let action_gain_dps = delta_dps * expected_gain_factor;
                let action_gain_pct = delta_pct * expected_gain_factor;
                if action_gain_pct > 0.05 {
                    let gross_materials = RoadmapMaterialRequirement {
                        shell_credits: 40_000,
                        resonator_exp: 0,
                        weapon_exp: 0,
                        echo_exp: 14,
                        premium_tuners: 40,
                        forgery_gold: 0,
                        forgery_weapon_type: None,
                        weekly_boss_mats: 0,
                        tacet_field_runs: 0,
                    };
                    let gross_waveplates =
                        estimate_waveplates_for_materials(&gross_materials, 0.0, 0);
                    let dedup_key = echo_id.as_ref().map(|eid| format!("echo_tune:{eid}"));
                    actions_out.push(CandidateAction {
                        team_key: team.team_key.clone(),
                        team_name: team.suggested_name.clone(),
                        team_is_ready,
                        team_readiness_pct,
                        resonator_id: entry.resonator_lvl90.id.clone(),
                        resonator_name: entry.resonator_lvl90.name.clone(),
                        kind: RoadmapActionKind::EchoTuneStock,
                        title: format!(
                            "{} : Tuner stock +0 Cost {} {} (×{})",
                            entry.resonator_lvl90.name,
                            slot_cost.cost_value(),
                            slot_sonata_display,
                            matching_plus0_stock_count
                        ),
                        detail: format!(
                            "Slot {slot_index} ({echo_name}, RV {roll_value_pct:.0} %) : {matching_plus0_stock_count} Écho(s) +0 compatibles en sac (P ≈ {prob:.1} %) pour un gain estimé de +{action_gain_pct:.2} % DPS d'équipe avant de dépenser des Waveplates en Tacet Field."
                        ),
                        current_state: if existing_echo.is_some() {
                            format!("Slot {slot_index} · RV {roll_value_pct:.0} %")
                        } else {
                            format!("Slot {slot_index} vide")
                        },
                        target_state: format!("Stock +0 (×{matching_plus0_stock_count})"),
                        team_dps_gain: action_gain_dps,
                        team_dps_gain_pct: action_gain_pct,
                        gross_materials,
                        base_extra_wp: 0.0,
                        min_tacet_runs_for_drop: 0,
                        gross_waveplates,
                        dedup_key,
                    });
                }
            }
            EchoSlotVerdict::RefarmPriority => {
                if delta_pct > 0.05 {
                    let (base_runs, echo_exp, premium_tuners, shell_credits, min_drop_runs) =
                        if existing_echo.is_none() {
                            (4_u32, 16_u64, 50_u64, 60_000_u64, 2_u32)
                        } else {
                            match slot_cost {
                                // Cost-4 Boss echoes are farmable free in overworld; WP goes to EXP/Tuners.
                                EchoCost::Cost4 => (10_u32, 40_u64, 100_u64, 100_000_u64, 0_u32),
                                EchoCost::Cost1 => (11_u32, 44_u64, 110_u64, 110_000_u64, 5_u32),
                                EchoCost::Cost3 => (14_u32, 48_u64, 120_u64, 130_000_u64, 7_u32),
                            }
                        };
                    let gross_materials = RoadmapMaterialRequirement {
                        shell_credits,
                        resonator_exp: 0,
                        weapon_exp: 0,
                        echo_exp,
                        premium_tuners,
                        forgery_gold: 0,
                        forgery_weapon_type: None,
                        weekly_boss_mats: 0,
                        tacet_field_runs: base_runs,
                    };
                    let gross_waveplates =
                        estimate_waveplates_for_materials(&gross_materials, 0.0, min_drop_runs);
                    let dedup_key = echo_id.as_ref().map(|eid| format!("echo_refarm:{eid}"));
                    actions_out.push(CandidateAction {
                        team_key: team.team_key.clone(),
                        team_name: team.suggested_name.clone(),
                        team_is_ready,
                        team_readiness_pct,
                        resonator_id: entry.resonator_lvl90.id.clone(),
                        resonator_name: entry.resonator_lvl90.name.clone(),
                        kind: RoadmapActionKind::EchoRefarm,
                        title: if existing_echo.is_some() {
                            format!(
                                "{} : Re-farmer Slot {} Cost {} ({})",
                                entry.resonator_lvl90.name,
                                slot_index,
                                slot_cost.cost_value(),
                                slot_sonata_display
                            )
                        } else {
                            format!(
                                "{} : Équiper Slot {} Cost {} ({})",
                                entry.resonator_lvl90.name,
                                slot_index,
                                slot_cost.cost_value(),
                                slot_sonata_display
                            )
                        },
                        detail: format!(
                            "Maillon faible ({echo_name}, RV {roll_value_pct:.0} %) : un remplacement P75 ({slot_sonata_display}) apporte +{delta_pct:.2} % DPS d'équipe (+{marginal_per_1000_wp:.2} % / 1000 WP)."
                        ),
                        current_state: if existing_echo.is_some() {
                            format!("Slot {slot_index} · RV {roll_value_pct:.0} %")
                        } else {
                            format!("Slot {slot_index} vide")
                        },
                        target_state: "Remplacement P75 (2 Crit + utile)".to_string(),
                        team_dps_gain: delta_dps,
                        team_dps_gain_pct: delta_pct,
                        gross_materials,
                        base_extra_wp: 0.0,
                        min_tacet_runs_for_drop: min_drop_runs,
                        gross_waveplates,
                        dedup_key,
                    });
                }
            }
        }

        if verdict != EchoSlotVerdict::SufficientStop {
            pending_farm_slots_out.push(PendingEchoFarmSlot {
                resonator_id: entry.resonator_lvl90.id.clone(),
                resonator_name: entry.resonator_lvl90.name.clone(),
                team_index,
                slot_index,
                cost: slot_cost,
                sonata_set: slot_sonata_display.clone(),
                sonata_key: slot_sonata_key,
                target_main_stat: replacement.main_stat_kind,
                current_rv_pct: roll_value_pct,
                verdict,
                is_pure_support,
                desired_substats: desired_substats.clone(),
                owned_plus0_count: matching_plus0_stock_count,
                marginal_team_dps_pct_per_1000_wp: marginal_per_1000_wp,
            });
        }

        diagnostics_out.push(EchoSlotDiagnostic {
            team_key: team.team_key.clone(),
            team_name: team.suggested_name.clone(),
            resonator_id: entry.resonator_lvl90.id.clone(),
            resonator_name: entry.resonator_lvl90.name.clone(),
            role: entry.role.clone(),
            slot_index,
            echo_id,
            echo_name,
            cost: slot_cost.cost_value(),
            sonata_set: existing_echo
                .map(|e| e.sonata_set.clone())
                .unwrap_or(slot_sonata_display),
            roll_value_pct,
            verdict,
            reason,
            marginal_team_dps_gain_pct_per_1000_wp: marginal_per_1000_wp,
            matching_plus0_stock_count,
            stock_upgrade_probability_pct,
        });
    }

    Ok(())
}

fn is_support_member(entry: &AccountResonatorEntry) -> bool {
    let role_lower = entry.role.to_ascii_lowercase();
    let role_is_support = role_lower.contains("support") || role_lower.contains("healer");
    let tag_is_pure_support = !entry.profile.has_tag(ArchetypeTag::MainDps)
        && !entry.profile.has_tag(ArchetypeTag::SubDps)
        && (entry.profile.has_tag(ArchetypeTag::Support)
            || entry.profile.has_tag(ArchetypeTag::Healer));
    role_is_support || tag_is_pure_support
}

fn infer_missing_slot_costs(entry: &AccountResonatorEntry, equipped: &[Echo]) -> Vec<EchoCost> {
    let desired: [EchoCost; 5] = if entry.recommended_layout == "4-4-1-1-1" {
        [
            EchoCost::Cost4,
            EchoCost::Cost4,
            EchoCost::Cost1,
            EchoCost::Cost1,
            EchoCost::Cost1,
        ]
    } else {
        [
            EchoCost::Cost4,
            EchoCost::Cost3,
            EchoCost::Cost3,
            EchoCost::Cost1,
            EchoCost::Cost1,
        ]
    };

    let mut c4 = equipped
        .iter()
        .filter(|e| e.cost == EchoCost::Cost4)
        .count();
    let mut c3 = equipped
        .iter()
        .filter(|e| e.cost == EchoCost::Cost3)
        .count();
    let mut c1 = equipped
        .iter()
        .filter(|e| e.cost == EchoCost::Cost1)
        .count();

    let mut missing = Vec::new();
    for &cost in &desired {
        match cost {
            EchoCost::Cost4 if c4 > 0 => c4 -= 1,
            EchoCost::Cost3 if c3 > 0 => c3 -= 1,
            EchoCost::Cost1 if c1 > 0 => c1 -= 1,
            other => missing.push(other),
        }
    }
    missing
}

#[allow(clippy::too_many_arguments)]
fn build_p75_replacement_echo(
    entry: &AccountResonatorEntry,
    weapon: &AccountWeaponCandidate,
    member_echoes: &[Echo],
    slot_zero: usize,
    cost: EchoCost,
    sonata_set: &str,
    is_pure_support: bool,
    er_deficit_pct: f64,
) -> Echo {
    let existing = member_echoes.get(slot_zero);
    let needs_er_c3 = er_deficit_pct > 0.1
        || entry.profile.er_requirement_base_pct >= 175.0
        || entry.profile.stat_conversions.iter().any(|c| {
            matches!(
                c,
                StatConversionRule::ErToTeamCrit { .. }
                    | StatConversionRule::ErToSelfFlatAtk { .. }
            )
        });

    let main_stat_kind = match cost {
        EchoCost::Cost4 => {
            if is_pure_support {
                match entry.scaling_stat {
                    ScalingStat::Hp => MainStatKind::HpPct,
                    ScalingStat::Def => MainStatKind::DefPct,
                    ScalingStat::Atk => MainStatKind::AtkPct,
                }
            } else if let Some(e) = existing {
                if matches!(
                    e.main_stat_kind,
                    MainStatKind::CritRate | MainStatKind::CritDmg
                ) {
                    e.main_stat_kind
                } else if weapon.stats_lvl90.crit_rate >= 0.20 {
                    MainStatKind::CritDmg
                } else {
                    MainStatKind::CritRate
                }
            } else if weapon.stats_lvl90.crit_rate >= 0.20 {
                MainStatKind::CritDmg
            } else {
                MainStatKind::CritRate
            }
        }
        EchoCost::Cost3 => {
            if needs_er_c3 {
                MainStatKind::EnergyRegen
            } else {
                MainStatKind::ElementalDmg(entry.resonator_lvl90.element)
            }
        }
        EchoCost::Cost1 => match entry.scaling_stat {
            ScalingStat::Atk => MainStatKind::AtkPct,
            ScalingStat::Hp => MainStatKind::HpPct,
            ScalingStat::Def => MainStatKind::DefPct,
        },
    };
    let main_stat_value = canonical_lv25_main_stat_value(cost, main_stat_kind);

    // Ensure unique species name relative to the other 4 slots so Sonata 5pc/3pc counting is preserved.
    let other_species: HashSet<String> = member_echoes
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != slot_zero)
        .map(|(_, e)| e.name.trim().to_ascii_lowercase())
        .collect();
    let name = if let Some(e) = existing {
        if !other_species.contains(&e.name.trim().to_ascii_lowercase()) {
            e.name.clone()
        } else {
            format!("__p75_repl_{}_{}", entry.resonator_lvl90.id, slot_zero + 1)
        }
    } else {
        format!("__p75_repl_{}_{}", entry.resonator_lvl90.id, slot_zero + 1)
    };

    let scaling_sub = match entry.scaling_stat {
        ScalingStat::Atk => SubstatRoll {
            kind: SubstatKind::AtkPct,
            value: 0.094,
        },
        ScalingStat::Hp => SubstatRoll {
            kind: SubstatKind::HpPct,
            value: 0.094,
        },
        ScalingStat::Def => SubstatRoll {
            kind: SubstatKind::DefPct,
            value: 0.118,
        },
    };
    let dmg_kind_sub = match entry.primary_damage_kind {
        DamageKind::Basic => SubstatKind::BasicDmgPct,
        DamageKind::Heavy => SubstatKind::HeavyDmgPct,
        DamageKind::Liberation => SubstatKind::LiberationDmgPct,
        _ => SubstatKind::SkillDmgPct,
    };

    // Realistic 75th-percentile Lv.25 substat profile (2 solid Crit rolls + 1 useful scaling/ER roll
    // + 1 medium bonus substat for DPS, or ER + scaling for Supports).
    let substats = if is_pure_support {
        vec![
            SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.108,
            },
            scaling_sub,
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.075,
            },
        ]
    } else if er_deficit_pct > 0.1 {
        vec![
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
                value: 0.100,
            },
            scaling_sub,
        ]
    } else {
        vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.087,
            },
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.174,
            },
            scaling_sub,
            SubstatRoll {
                kind: dmg_kind_sub,
                value: 0.086,
            },
        ]
    };

    Echo {
        id: format!("__p75_slot_{}_{}", entry.resonator_lvl90.id, slot_zero + 1),
        name,
        cost,
        sonata_set: sonata_set.to_string(),
        main_stat_kind,
        main_stat_value,
        substats,
        locked_by_resonator: None,
        quantity: 1,
    }
}

#[allow(clippy::too_many_arguments)]
fn count_matching_plus0_stock(
    valid_echoes: &[&Echo],
    slot_cost: EchoCost,
    target_sonata_key: &str,
    entry: &AccountResonatorEntry,
    is_pure_support: bool,
    er_deficit_pct: f64,
    resonator_id_lower: &str,
    resonator_name_lower: &str,
) -> u32 {
    let allow_er_c3 = is_pure_support
        || er_deficit_pct > 0.1
        || entry.profile.er_requirement_base_pct >= 140.0
        || entry.profile.stat_conversions.iter().any(|c| {
            matches!(
                c,
                StatConversionRule::ErToTeamCrit { .. }
                    | StatConversionRule::ErToSelfFlatAtk { .. }
            )
        });

    valid_echoes
        .iter()
        .filter(|e| e.substats.is_empty())
        .filter(|e| e.cost == slot_cost)
        .filter(|e| normalize_sonata_key(&e.sonata_set) == target_sonata_key)
        .filter(|e| {
            e.locked_by_resonator.as_deref().is_none_or(|owner| {
                let o = owner.trim().to_ascii_lowercase();
                o.is_empty() || o == resonator_id_lower || o == resonator_name_lower
            })
        })
        .filter(|e| {
            is_valid_main_stat_for_member(
                e.cost,
                e.main_stat_kind,
                entry,
                is_pure_support,
                allow_er_c3,
            )
        })
        .map(|e| e.quantity.max(1))
        .fold(0_u32, u32::saturating_add)
}

fn is_valid_main_stat_for_member(
    cost: EchoCost,
    main_stat: MainStatKind,
    entry: &AccountResonatorEntry,
    is_pure_support: bool,
    allow_er_c3: bool,
) -> bool {
    let scaling_main = match entry.scaling_stat {
        ScalingStat::Atk => MainStatKind::AtkPct,
        ScalingStat::Hp => MainStatKind::HpPct,
        ScalingStat::Def => MainStatKind::DefPct,
    };
    match cost {
        EchoCost::Cost4 => {
            if is_pure_support {
                matches!(
                    main_stat,
                    MainStatKind::HealingBonus | MainStatKind::CritRate | MainStatKind::CritDmg
                ) || main_stat == scaling_main
            } else {
                matches!(main_stat, MainStatKind::CritRate | MainStatKind::CritDmg)
            }
        }
        EchoCost::Cost3 => {
            main_stat == MainStatKind::ElementalDmg(entry.resonator_lvl90.element)
                || main_stat == scaling_main
                || (allow_er_c3 && main_stat == MainStatKind::EnergyRegen)
        }
        EchoCost::Cost1 => main_stat == scaling_main,
    }
}

fn default_sonata_for_element(element: Element) -> &'static str {
    match element {
        Element::Spectro => "Celestial Light",
        Element::Glacio => "Freezing Frost",
        Element::Fusion => "Molten Rift",
        Element::Electro => "Void Thunder",
        Element::Aero => "Sierra Gale",
        Element::Havoc => "Sun-sinking Eclipse",
    }
}

fn deduplicate_shared_gear_candidates(
    candidates: Vec<CandidateAction>,
    mode: AccountRoadmapMode,
) -> Vec<CandidateAction> {
    let mut best_by_key: HashMap<String, CandidateAction> = HashMap::new();
    let mut result: Vec<CandidateAction> = Vec::with_capacity(candidates.len());

    for cand in candidates {
        let Some(ref key) = cand.dedup_key else {
            result.push(cand);
            continue;
        };
        let replace = match best_by_key.get(key) {
            None => true,
            Some(existing) => is_candidate_preferred(&cand, existing, mode),
        };
        if replace {
            best_by_key.insert(key.clone(), cand);
        }
    }

    let mut deduped_values: Vec<CandidateAction> = best_by_key.into_values().collect();
    deduped_values.sort_by(|a, b| a.dedup_key.cmp(&b.dedup_key));
    result.extend(deduped_values);
    result
}

fn is_candidate_preferred(
    a: &CandidateAction,
    b: &CandidateAction,
    mode: AccountRoadmapMode,
) -> bool {
    let a_roi = compute_roi(a.team_dps_gain_pct, a.gross_waveplates);
    let b_roi = compute_roi(b.team_dps_gain_pct, b.gross_waveplates);
    compare_action_priority(a, a_roi, b, b_roi, mode) == Ordering::Less
}

/// Converts a material requirement into Waveplates, avoiding double-counting Echo EXP & Tuners
/// because Tacet Fields drop both simultaneously (`60 WP` → `4` Tubes + `20` Tuners).
fn estimate_waveplates_for_materials(
    req: &RoadmapMaterialRequirement,
    extra_base_wp: f64,
    min_tacet_runs_for_drop: u32,
) -> f64 {
    let sc_wp = (req.shell_credits as f64) / SHELL_CREDITS_PER_WP;
    let res_exp_wp = (req.resonator_exp as f64) * WP_PER_RESONATOR_POTION;
    let wpn_exp_wp = (req.weapon_exp as f64) * WP_PER_WEAPON_CORE;
    let forgery_wp = f64::from(req.forgery_gold) * WP_PER_FORGERY_GOLD;
    let weekly_wp = f64::from(req.weekly_boss_mats) * WP_PER_WEEKLY_BOSS_MAT;

    let runs_for_tubes = req.echo_exp.div_ceil(TUBES_PER_TACET_RUN) as u32;
    let runs_for_tuners = req.premium_tuners.div_ceil(TUNERS_PER_TACET_RUN) as u32;
    let effective_tacet_runs = req
        .tacet_field_runs
        .max(min_tacet_runs_for_drop)
        .max(runs_for_tubes)
        .max(runs_for_tuners);
    let tacet_wp = f64::from(effective_tacet_runs) * TACET_FIELD_WP_PER_RUN;

    let total = sc_wp + res_exp_wp + wpn_exp_wp + forgery_wp + weekly_wp + tacet_wp + extra_base_wp;
    round_two_decimals(total.max(0.0))
}

/// Computes net missing materials and net Waveplates by previewing or mutating `stock`.
fn deduct_materials_from_stock(
    gross: &RoadmapMaterialRequirement,
    extra_base_wp: f64,
    min_tacet_runs_for_drop: u32,
    stock: &mut AccountResourceStock,
) -> (RoadmapMaterialRequirement, f64) {
    let used_sc = stock.shell_credits.min(gross.shell_credits);
    stock.shell_credits -= used_sc;
    let missing_sc = gross.shell_credits - used_sc;

    let used_res_exp = stock.resonator_exp.min(gross.resonator_exp);
    stock.resonator_exp -= used_res_exp;
    let missing_res_exp = gross.resonator_exp - used_res_exp;

    let used_wpn_exp = stock.weapon_exp.min(gross.weapon_exp);
    stock.weapon_exp -= used_wpn_exp;
    let missing_wpn_exp = gross.weapon_exp - used_wpn_exp;

    let used_echo_exp = stock.echo_exp.min(gross.echo_exp);
    stock.echo_exp -= used_echo_exp;
    let missing_echo_exp = gross.echo_exp - used_echo_exp;

    let used_tuners = stock.premium_tuners.min(gross.premium_tuners);
    stock.premium_tuners -= used_tuners;
    let missing_tuners = gross.premium_tuners - used_tuners;

    // Forgery deduction: Detailed checks weapon-class bucket first then generic; Quick checks generic only.
    let mut remaining_forgery = gross.forgery_gold;
    if remaining_forgery > 0 && stock.mode == RoadmapResourceInventoryMode::Detailed {
        if let Some(ref wt) = gross.forgery_weapon_type {
            let matching_key = stock
                .forgery_gold_by_weapon_type
                .keys()
                .find(|k| k.eq_ignore_ascii_case(wt))
                .cloned();
            if let Some(k) = matching_key {
                if let Some(bucket) = stock.forgery_gold_by_weapon_type.get_mut(&k) {
                    let used = (*bucket).min(remaining_forgery);
                    *bucket -= used;
                    remaining_forgery -= used;
                }
            }
        }
    }
    if remaining_forgery > 0 {
        let used = stock.generic_forgery_gold.min(remaining_forgery);
        stock.generic_forgery_gold -= used;
        remaining_forgery -= used;
    }

    // Weekly boss mats deduction: generic first, plus Detailed per-key pool in Detailed mode.
    let mut remaining_weekly = gross.weekly_boss_mats;
    if remaining_weekly > 0 {
        let used = stock.generic_weekly_boss_mats.min(remaining_weekly);
        stock.generic_weekly_boss_mats -= used;
        remaining_weekly -= used;
    }
    if remaining_weekly > 0 && stock.mode == RoadmapResourceInventoryMode::Detailed {
        for bucket in stock.weekly_boss_mats_by_key.values_mut() {
            if remaining_weekly == 0 {
                break;
            }
            let used = (*bucket).min(remaining_weekly);
            *bucket -= used;
            remaining_weekly -= used;
        }
    }

    let runs_for_missing_tubes = missing_echo_exp.div_ceil(TUBES_PER_TACET_RUN) as u32;
    let runs_for_missing_tuners = missing_tuners.div_ceil(TUNERS_PER_TACET_RUN) as u32;
    let missing_tacet_runs = min_tacet_runs_for_drop
        .max(runs_for_missing_tubes)
        .max(runs_for_missing_tuners);

    let missing = RoadmapMaterialRequirement {
        shell_credits: missing_sc,
        resonator_exp: missing_res_exp,
        weapon_exp: missing_wpn_exp,
        echo_exp: missing_echo_exp,
        premium_tuners: missing_tuners,
        forgery_gold: remaining_forgery,
        forgery_weapon_type: if remaining_forgery > 0 {
            gross.forgery_weapon_type.clone()
        } else {
            None
        },
        weekly_boss_mats: remaining_weekly,
        tacet_field_runs: missing_tacet_runs,
    };

    let net_wp =
        estimate_waveplates_for_materials(&missing, extra_base_wp, min_tacet_runs_for_drop);
    (missing, net_wp)
}

fn preview_net_waveplates(cand: &CandidateAction, stock: &AccountResourceStock) -> f64 {
    let mut clone = stock.clone();
    let (_, net_wp) = deduct_materials_from_stock(
        &cand.gross_materials,
        cand.base_extra_wp,
        cand.min_tacet_runs_for_drop,
        &mut clone,
    );
    net_wp
}

fn compute_roi(team_dps_gain_pct: f64, net_waveplates: f64) -> f64 {
    round_two_decimals(team_dps_gain_pct / (net_waveplates.max(20.0) / 100.0))
}

/// Returns `Ordering::Less` when candidate `a` should be scheduled BEFORE candidate `b`.
fn compare_action_priority(
    a: &CandidateAction,
    a_roi: f64,
    b: &CandidateAction,
    b_roi: f64,
    mode: AccountRoadmapMode,
) -> Ordering {
    if mode == AccountRoadmapMode::ToaMultiTeam {
        // 1. Unready teams ALWAYS come before ready teams.
        let ready_ord = a.team_is_ready.cmp(&b.team_is_ready);
        if ready_ord != Ordering::Equal {
            return ready_ord;
        }
        // 2. Among unready teams, prioritize the team with the lowest readiness_pct first.
        if !a.team_is_ready && !b.team_is_ready && a.team_key != b.team_key {
            let readiness_diff = a.team_readiness_pct - b.team_readiness_pct;
            if readiness_diff.abs() > 0.05 {
                return a.team_readiness_pct.total_cmp(&b.team_readiness_pct);
            }
        }
    }

    // Primary ROI sort (descending), deterministic tie-breakers.
    b_roi
        .total_cmp(&a_roi)
        .then_with(|| b.team_dps_gain_pct.total_cmp(&a.team_dps_gain_pct))
        .then_with(|| a.team_key.cmp(&b.team_key))
        .then_with(|| a.resonator_id.cmp(&b.resonator_id))
        .then_with(|| a.title.cmp(&b.title))
}

fn schedule_and_deduct_stock(
    mut remaining: Vec<CandidateAction>,
    initial_stock: &AccountResourceStock,
    mode: AccountRoadmapMode,
) -> (Vec<RoadmapActionItem>, RoadmapMaterialRequirement) {
    let mut working_stock = initial_stock.clone();
    let mut scheduled: Vec<RoadmapActionItem> = Vec::with_capacity(remaining.len());
    let mut shopping = RoadmapMaterialRequirement::default();
    let mut missing_forgery_types: HashSet<String> = HashSet::new();

    while !remaining.is_empty() {
        let mut best_idx = 0usize;
        let mut best_roi = compute_roi(
            remaining[0].team_dps_gain_pct,
            preview_net_waveplates(&remaining[0], &working_stock),
        );

        for (idx, cand) in remaining.iter().enumerate().skip(1) {
            let net_wp = preview_net_waveplates(cand, &working_stock);
            let roi = compute_roi(cand.team_dps_gain_pct, net_wp);
            if compare_action_priority(cand, roi, &remaining[best_idx], best_roi, mode)
                == Ordering::Less
            {
                best_idx = idx;
                best_roi = roi;
            }
        }

        let chosen = remaining.swap_remove(best_idx);
        let (materials_missing, net_waveplates) = deduct_materials_from_stock(
            &chosen.gross_materials,
            chosen.base_extra_wp,
            chosen.min_tacet_runs_for_drop,
            &mut working_stock,
        );
        let roi_pct_per_100_wp = compute_roi(chosen.team_dps_gain_pct, net_waveplates);
        let estimated_days = round_two_decimals(net_waveplates / WAVEPLATES_PER_DAY);

        shopping.shell_credits = shopping
            .shell_credits
            .saturating_add(materials_missing.shell_credits);
        shopping.resonator_exp = shopping
            .resonator_exp
            .saturating_add(materials_missing.resonator_exp);
        shopping.weapon_exp = shopping
            .weapon_exp
            .saturating_add(materials_missing.weapon_exp);
        shopping.echo_exp = shopping.echo_exp.saturating_add(materials_missing.echo_exp);
        shopping.premium_tuners = shopping
            .premium_tuners
            .saturating_add(materials_missing.premium_tuners);
        shopping.forgery_gold = shopping
            .forgery_gold
            .saturating_add(materials_missing.forgery_gold);
        if materials_missing.forgery_gold > 0 {
            if let Some(ref wt) = materials_missing.forgery_weapon_type {
                missing_forgery_types.insert(wt.clone());
            }
        }
        shopping.weekly_boss_mats = shopping
            .weekly_boss_mats
            .saturating_add(materials_missing.weekly_boss_mats);
        shopping.tacet_field_runs = shopping
            .tacet_field_runs
            .saturating_add(materials_missing.tacet_field_runs);

        let rank = scheduled.len() + 1;
        scheduled.push(RoadmapActionItem {
            rank,
            team_key: chosen.team_key,
            team_name: chosen.team_name,
            resonator_id: chosen.resonator_id,
            resonator_name: chosen.resonator_name,
            kind: chosen.kind,
            title: chosen.title,
            detail: chosen.detail,
            current_state: chosen.current_state,
            target_state: chosen.target_state,
            team_dps_gain: round_two_decimals(chosen.team_dps_gain),
            team_dps_gain_pct: round_two_decimals(chosen.team_dps_gain_pct),
            gross_waveplates: chosen.gross_waveplates,
            net_waveplates,
            roi_pct_per_100_wp,
            materials_missing,
            estimated_days,
        });
    }

    if missing_forgery_types.len() == 1 {
        shopping.forgery_weapon_type = missing_forgery_types.into_iter().next();
    }

    (scheduled, shopping)
}

fn pct_gain(gain: f64, baseline: f64) -> f64 {
    if baseline > 1e-6 {
        (gain / baseline) * 100.0
    } else {
        0.0
    }
}

fn round_two_decimals(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round_one_decimal(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    (value * 10.0).round() / 10.0
}

const PREMIUM_TUBE_ECHO_EXP: u64 = 5_000;

fn build_echo_farming_plan(
    pending_slots: &[PendingEchoFarmSlot],
    input: &AccountRoadmapInput,
) -> EchoFarmingPlanReport {
    let stock_echo_exp_available = input
        .resources
        .echo_exp
        .saturating_mul(PREMIUM_TUBE_ECHO_EXP);
    let stock_tuners_available = input.resources.premium_tuners;

    let normalized_sources: HashMap<String, EchoFarmSource> = input
        .sonata_farm_sources
        .iter()
        .map(|(k, &v)| (normalize_sonata_key(k), v))
        .collect();

    let mut tune_owned_slots: Vec<EchoFarmSlotPlan> = Vec::new();
    let mut nightmare_nest_slots: Vec<EchoFarmSlotPlan> = Vec::new();
    let mut nightmare_boss_slots: Vec<EchoFarmSlotPlan> = Vec::new();
    let mut tacet_field_slots: Vec<EchoFarmSlotPlan> = Vec::new();
    let mut overworld_slots: Vec<EchoFarmSlotPlan> = Vec::new();

    // Aggregators across all 5 concrete policies for `strategy_overview`.
    let mut ov_p_succ_sum = [0.0_f64; 5];
    let mut ov_echoes_sum = [0.0_f64; 5];
    let mut ov_exp_sum = [0_u64; 5];
    let mut ov_tuners_sum = [0_u64; 5];
    let mut ov_wp_sum = [0_u32; 5];
    let mut ov_mins_sum = [0.0_f64; 5];
    let mut policy_votes = [0usize; 5];

    let mut total_expected_plus0_echoes = 0.0_f64;
    let mut total_expected_net_echo_exp = 0_u64;
    let mut total_expected_net_tuners = 0_u64;
    let mut total_expected_waveplates = 0_u32;
    let mut total_expected_farm_minutes = 0.0_f64;

    for slot in pending_slots {
        let sonata_src = normalized_sources.get(&slot.sonata_key).copied();
        let (farm_source, farm_difficulty, min_per_plus0, wp_per_plus0) = classify_slot_farm_source(
            &slot.sonata_set,
            slot.cost,
            &slot.target_main_stat,
            sonata_src,
        );

        let upgrade_goal = if slot.is_pure_support {
            EchoUpgradeGoal::ThreeUseful
        } else if input.stopping_profile == EchoStoppingProfile::MinMax {
            EchoUpgradeGoal::DoubleCritPlusOne
        } else {
            EchoUpgradeGoal::DoubleCrit
        };

        let distinct_desired: HashSet<SubstatKind> =
            slot.desired_substats.iter().copied().collect();
        let other_desired_count = distinct_desired
            .iter()
            .filter(|k| !matches!(k, SubstatKind::CritRate | SubstatKind::CritDmg))
            .count()
            .clamp(1, 11);
        let useful_substat_count = distinct_desired.len().clamp(3, 13);

        let recommended_policy = if input.echo_upgrade_policy == EchoUpgradePolicy::Auto {
            recommend_auto_policy(
                farm_difficulty,
                stock_echo_exp_available,
                stock_tuners_available,
                slot.owned_plus0_count,
            )
        } else {
            input.echo_upgrade_policy
        };

        if let Some(vote_idx) = EchoUpgradePolicy::CONCRETE_POLICIES
            .iter()
            .position(|&p| p == recommended_policy)
        {
            policy_votes[vote_idx] += 1;
        }

        let comp_input = EchoStrategyComparisonInput {
            goal: upgrade_goal,
            other_desired_count,
            useful_substat_count: Some(useful_substat_count),
            farm_difficulty,
            minutes_per_good_plus0: min_per_plus0,
            waveplates_per_good_plus0: wp_per_plus0,
            stock_echo_exp: stock_echo_exp_available,
            stock_tuners: stock_tuners_available,
            owned_plus0_count: slot.owned_plus0_count,
        };

        let mut active_row_opt = None;
        for (idx, &concrete_pol) in EchoUpgradePolicy::CONCRETE_POLICIES.iter().enumerate() {
            let row = evaluate_echo_upgrade_strategy_row(
                &comp_input,
                concrete_pol,
                concrete_pol == recommended_policy,
            );
            let (slot_wp, slot_mins) = if slot.verdict == EchoSlotVerdict::TuneOwnedStock {
                (0_u32, 0.0_f64)
            } else {
                let missing_plus0 =
                    (row.expected_echoes_needed - f64::from(slot.owned_plus0_count)).max(0.0);
                let wp = (missing_plus0 * f64::from(wp_per_plus0)).round().max(0.0) as u32;
                let mins = round_one_decimal(missing_plus0 * min_per_plus0);
                (wp, mins)
            };

            ov_p_succ_sum[idx] += row.success_probability_pct;
            ov_echoes_sum[idx] += row.expected_echoes_needed;
            ov_exp_sum[idx] = ov_exp_sum[idx].saturating_add(row.expected_net_echo_exp);
            ov_tuners_sum[idx] = ov_tuners_sum[idx].saturating_add(row.expected_net_tuners);
            ov_wp_sum[idx] = ov_wp_sum[idx].saturating_add(slot_wp);
            ov_mins_sum[idx] += slot_mins;

            if concrete_pol == recommended_policy {
                active_row_opt = Some((row, slot_wp, slot_mins));
            }
        }

        let (active_row, slot_wp, slot_mins) = active_row_opt.unwrap_or_else(|| {
            let fallback_row =
                evaluate_echo_upgrade_strategy_row(&comp_input, recommended_policy, true);
            (fallback_row, 0, 0.0)
        });

        total_expected_plus0_echoes += active_row.expected_echoes_needed;
        total_expected_net_echo_exp =
            total_expected_net_echo_exp.saturating_add(active_row.expected_net_echo_exp);
        total_expected_net_tuners =
            total_expected_net_tuners.saturating_add(active_row.expected_net_tuners);
        total_expected_waveplates = total_expected_waveplates.saturating_add(slot_wp);
        total_expected_farm_minutes += slot_mins;

        let slot_plan = EchoFarmSlotPlan {
            resonator_id: slot.resonator_id.clone(),
            resonator_name: slot.resonator_name.clone(),
            team_index: slot.team_index,
            slot_index: slot.slot_index,
            cost: slot.cost,
            sonata_set: slot.sonata_set.clone(),
            target_main_stat: slot.target_main_stat,
            current_rv_pct: slot.current_rv_pct,
            verdict: slot.verdict,
            farm_source,
            farm_difficulty,
            upgrade_goal,
            recommended_policy,
            tuning_rule_fr: recommended_policy.tuning_rule_fr(upgrade_goal).to_string(),
            owned_plus0_count: slot.owned_plus0_count,
            expected_echoes_needed: active_row.expected_echoes_needed,
            expected_net_echo_exp: active_row.expected_net_echo_exp,
            expected_net_tuners: active_row.expected_net_tuners,
            expected_waveplates: slot_wp,
            expected_farm_minutes: slot_mins,
            marginal_team_dps_pct_per_1000_wp: slot.marginal_team_dps_pct_per_1000_wp,
        };

        if slot.verdict == EchoSlotVerdict::TuneOwnedStock {
            tune_owned_slots.push(slot_plan);
        } else {
            match farm_source {
                EchoFarmSource::NightmareNest => nightmare_nest_slots.push(slot_plan),
                EchoFarmSource::NightmareBoss => nightmare_boss_slots.push(slot_plan),
                EchoFarmSource::TacetFieldOrGateways => tacet_field_slots.push(slot_plan),
                EchoFarmSource::OverworldRoute => overworld_slots.push(slot_plan),
            }
        }
    }

    let overview_recommended_policy = if input.echo_upgrade_policy != EchoUpgradePolicy::Auto {
        input.echo_upgrade_policy
    } else if pending_slots.is_empty() {
        recommend_auto_policy(
            EchoFarmDifficulty::Moderate,
            stock_echo_exp_available,
            stock_tuners_available,
            0,
        )
    } else {
        let mut best_idx = 0usize;
        for idx in 1..5 {
            if policy_votes[idx] > policy_votes[best_idx] {
                best_idx = idx;
            }
        }
        EchoUpgradePolicy::CONCRETE_POLICIES[best_idx]
    };

    let overview_goal = if input.stopping_profile == EchoStoppingProfile::MinMax {
        EchoUpgradeGoal::DoubleCritPlusOne
    } else {
        EchoUpgradeGoal::DoubleCrit
    };
    let slot_count_f = pending_slots.len() as f64;
    let strategy_overview: Vec<EchoStrategyComparisonRow> = EchoUpgradePolicy::CONCRETE_POLICIES
        .into_iter()
        .enumerate()
        .map(|(idx, policy)| {
            let avg_p_succ = if pending_slots.is_empty() {
                evaluate_echo_upgrade_strategy_row(
                    &EchoStrategyComparisonInput {
                        goal: overview_goal,
                        ..EchoStrategyComparisonInput::default()
                    },
                    policy,
                    false,
                )
                .success_probability_pct
            } else {
                round_two_decimals(ov_p_succ_sum[idx] / slot_count_f)
            };
            EchoStrategyComparisonRow {
                policy,
                label_fr: policy.label_fr().to_string(),
                cutoff_label: policy.cutoff_label().to_string(),
                rule_fr: policy.tuning_rule_fr(overview_goal).to_string(),
                success_probability_pct: avg_p_succ,
                expected_echoes_needed: round_two_decimals(ov_echoes_sum[idx]),
                expected_net_echo_exp: ov_exp_sum[idx],
                expected_net_premium_tubes: ov_exp_sum[idx].div_ceil(PREMIUM_TUBE_ECHO_EXP),
                expected_net_tuners: ov_tuners_sum[idx],
                expected_waveplates: ov_wp_sum[idx],
                expected_farm_minutes: round_one_decimal(ov_mins_sum[idx]),
                is_recommended: policy == overview_recommended_policy,
            }
        })
        .collect();

    let mut routine_groups: Vec<EchoFarmRoutineGroup> = Vec::new();
    let specs: [(&str, &str, &str, &str, Vec<EchoFarmSlotPlan>); 5] = [
        (
            "tune_owned_stock",
            "Stock +0 à tuner en priorité",
            "Pièces +0 déjà dans votre sac avec de bonnes chances d'upgrade — à tester avant tout farm.",
            "0 WP",
            tune_owned_slots,
        ),
        (
            "nightmare_nest",
            "Nids de Cauchemar (2.5–3.8)",
            "Routine quotidienne gratuite (~2 min/jour) : vagues rapides, abondance d'Échos +0 (couper tôt à +5/+10).",
            "0 WP",
            nightmare_nest_slots,
        ),
        (
            "nightmare_boss",
            "Boss Cost 4 / Cauchemar",
            "Boucle boss gratuite (pity 1/2 drop, ~1,8 min par +0 utile) — couper tôt à +5/+10 pour économiser EXP et Tuners.",
            "0 WP",
            nightmare_boss_slots,
        ),
        (
            "tacet_field_gateways",
            "Tacet Fields & Thousand Gateways",
            "Sets 1.x–2.4 consommants des Waveplates (Cost 3 Élément rare → pousser +15/+20 pour ménager les pièces +0).",
            "60 WP / run",
            tacet_field_slots,
        ),
        (
            "overworld_route",
            "Route Overworld (0 WP)",
            "Farm ciblé sur la carte sans Waveplates (trajet plus long → éviter les coupures trop agressives).",
            "0 WP",
            overworld_slots,
        ),
    ];

    for (group_key, title_fr, subtitle_fr, waveplates_label, mut slots) in specs {
        if slots.is_empty() {
            continue;
        }
        slots.sort_by(|a, b| {
            b.marginal_team_dps_pct_per_1000_wp
                .total_cmp(&a.marginal_team_dps_pct_per_1000_wp)
                .then_with(|| a.team_index.cmp(&b.team_index))
                .then_with(|| a.resonator_id.cmp(&b.resonator_id))
                .then_with(|| a.slot_index.cmp(&b.slot_index))
        });
        let group_echoes = round_two_decimals(slots.iter().map(|s| s.expected_echoes_needed).sum());
        let group_wp = slots
            .iter()
            .map(|s| s.expected_waveplates)
            .fold(0_u32, u32::saturating_add);
        let group_mins = round_one_decimal(slots.iter().map(|s| s.expected_farm_minutes).sum());

        routine_groups.push(EchoFarmRoutineGroup {
            group_key: group_key.to_string(),
            title_fr: title_fr.to_string(),
            subtitle_fr: subtitle_fr.to_string(),
            waveplates_label: waveplates_label.to_string(),
            total_expected_plus0_echoes: group_echoes,
            total_expected_waveplates: group_wp,
            total_expected_farm_minutes: group_mins,
            slots,
        });
    }

    let stock_echo_exp_coverage_pct = if total_expected_net_echo_exp == 0 {
        100.0
    } else {
        round_two_decimals(
            ((stock_echo_exp_available as f64 / total_expected_net_echo_exp as f64) * 100.0)
                .clamp(0.0, 100.0),
        )
    };
    let stock_tuners_coverage_pct = if total_expected_net_tuners == 0 {
        100.0
    } else {
        round_two_decimals(
            ((stock_tuners_available as f64 / total_expected_net_tuners as f64) * 100.0)
                .clamp(0.0, 100.0),
        )
    };

    EchoFarmingPlanReport {
        selected_policy: input.echo_upgrade_policy,
        strategy_overview,
        routine_groups,
        total_slots_to_farm: pending_slots.len(),
        total_expected_plus0_echoes: round_two_decimals(total_expected_plus0_echoes),
        total_expected_net_echo_exp,
        total_expected_net_tuners,
        total_expected_waveplates,
        total_expected_farm_minutes: round_one_decimal(total_expected_farm_minutes),
        stock_echo_exp_available,
        stock_tuners_available,
        stock_echo_exp_coverage_pct,
        stock_tuners_coverage_pct,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ResonatorStats, WeaponStats};
    use crate::theorycraft::{
        CanonicalRotationAction, CanonicalRotationProfile, TargetedOutroRule,
    };

    fn make_weapon(
        owned_id: Option<&str>,
        id: &str,
        name: &str,
        weapon_type: &str,
        level: u8,
        cr: f64,
        er: f64,
    ) -> AccountWeaponCandidate {
        AccountWeaponCandidate {
            owned_weapon_id: owned_id.map(str::to_string),
            weapon_id: id.to_string(),
            weapon_name: name.to_string(),
            weapon_type: weapon_type.to_string(),
            rarity: 5,
            level,
            rank: 1,
            equipped_by_resonator: None,
            stats_lvl90: WeaponStats {
                id: id.to_string(),
                name: name.to_string(),
                base_atk: 587.0,
                atk_pct: 0.12,
                hp_pct: 0.0,
                def_pct: 0.0,
                crit_rate: cr,
                crit_dmg: 0.0,
                energy_regen: er,
                dmg_bonus: 0.24,
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_resonator(
        id: &str,
        name: &str,
        element: Element,
        role: &str,
        weapon_type: &str,
        level: u8,
        forte_levels: [u8; 5],
        forte_nodes: u8,
        sonata: &str,
        tags: Vec<ArchetypeTag>,
        mv_skill: f64,
        mv_lib: f64,
        er_req: f64,
        outro: TargetedOutroRule,
    ) -> AccountResonatorEntry {
        let fallback_weapon = make_weapon(
            None,
            &format!("fallback_{id}"),
            &format!("Fallback {name}"),
            weapon_type,
            90,
            0.243,
            if er_req > 150.0 { 0.518 } else { 0.0 },
        );
        AccountResonatorEntry {
            resonator_lvl90: ResonatorStats {
                id: id.to_string(),
                name: name.to_string(),
                element,
                level: 90,
                base_hp: 11_000.0,
                base_atk: 450.0,
                base_def: 1_100.0,
                base_crit_rate: 0.05,
                base_crit_dmg: 1.50,
                base_energy_regen: 1.0,
            },
            role: role.to_string(),
            weapon_type: weapon_type.to_string(),
            level,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels,
            forte_bonus_nodes_unlocked: forte_nodes,
            fallback_weapon,
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: DamageKind::Skill,
            recommended_layout: "4-3-3-1-1".to_string(),
            recommended_sonata_id: Some(sonata.to_string()),
            recommended_secondary_sonata_id: None,
            recommended_tertiary_sonata_id: None,
            recommended_sonata_pieces: Some(5),
            recommended_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::SkillDmgPct,
                SubstatKind::EnergyRegen,
            ],
            profile: CanonicalRotationProfile {
                resonator_id: id.to_string(),
                archetype_tags: tags,
                base_field_time_secs: if role == "Main DPS" { 12.0 } else { 6.0 },
                quickswap_field_time_secs: if role == "Main DPS" { 10.0 } else { 5.0 },
                quickswap_mv_multiplier: 1.0,
                er_requirement_base_pct: er_req,
                self_passives: ActiveBuffs::default(),
                stat_conversions: Vec::new(),
                outro_rule: outro,
                negative_status: None,
                actions: vec![
                    CanonicalRotationAction {
                        label: "Core Skill".to_string(),
                        damage_kind: DamageKind::Skill,
                        forte_tree: Some(2),
                        scaling_stat: ScalingStat::Atk,
                        mv_lvl10: mv_skill,
                        hits: 1,
                        self_buffs: ActiveBuffs::default(),
                        scales_with_coordinated_stacks: false,
                        coordinated_stack_mv_bonus: 0.0,
                    },
                    CanonicalRotationAction {
                        label: "Liberation".to_string(),
                        damage_kind: DamageKind::Liberation,
                        forte_tree: Some(3),
                        scaling_stat: ScalingStat::Atk,
                        mv_lvl10: mv_lib,
                        hits: 1,
                        self_buffs: ActiveBuffs::default(),
                        scales_with_coordinated_stacks: false,
                        coordinated_stack_mv_bonus: 0.0,
                    },
                    CanonicalRotationAction {
                        label: "Intro".to_string(),
                        damage_kind: DamageKind::Intro,
                        forte_tree: Some(4),
                        scaling_stat: ScalingStat::Atk,
                        mv_lvl10: 0.25,
                        hits: 1,
                        self_buffs: ActiveBuffs::default(),
                        scales_with_coordinated_stacks: false,
                        coordinated_stack_mv_bonus: 0.0,
                    },
                ],
            },
        }
    }

    fn make_5pc_echoes(
        prefix: &str,
        sonata: &str,
        element: Element,
        substats: Vec<SubstatRoll>,
        owner: Option<&str>,
    ) -> Vec<Echo> {
        let specs = [
            ("c4", "Boss", EchoCost::Cost4, MainStatKind::CritDmg, 0.44),
            (
                "c3a",
                "EliteA",
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(element),
                0.30,
            ),
            (
                "c3b",
                "EliteB",
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(element),
                0.30,
            ),
            (
                "c1a",
                "CommonA",
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
            (
                "c1b",
                "CommonB",
                EchoCost::Cost1,
                MainStatKind::AtkPct,
                0.18,
            ),
        ];
        specs
            .into_iter()
            .map(|(suffix, sp, cost, main_kind, main_val)| Echo {
                id: format!("{prefix}_{suffix}"),
                name: format!("{prefix}_{sp}"),
                cost,
                sonata_set: sonata.to_string(),
                main_stat_kind: main_kind,
                main_stat_value: main_val,
                substats: substats.clone(),
                locked_by_resonator: owner.map(str::to_string),
                quantity: 1,
            })
            .collect()
    }

    fn support_outro() -> TargetedOutroRule {
        TargetedOutroRule {
            is_teamwide: true,
            all_dmg_amp: 0.15,
            ..TargetedOutroRule::default()
        }
    }

    #[test]
    fn stopping_criteria_stops_strong_echoes_and_satisfied_supports_and_respects_profile_strictness(
    ) {
        let main_dps = make_resonator(
            "dps_a",
            "DPS Alpha",
            Element::Havoc,
            "Main DPS",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Sun-sinking Eclipse",
            vec![ArchetypeTag::MainDps],
            45.0,
            25.0,
            110.0,
            TargetedOutroRule::default(),
        );
        let sub_dps = make_resonator(
            "sub_a",
            "Sub Alpha",
            Element::Havoc,
            "Sub-DPS",
            "Sword",
            90,
            [10; 5],
            10,
            "Moonlit Clouds",
            vec![ArchetypeTag::SubDps],
            12.0,
            8.0,
            120.0,
            TargetedOutroRule {
                is_teamwide: false,
                target_element: Some(Element::Havoc),
                element_amp: 0.20,
                ..TargetedOutroRule::default()
            },
        );
        let support = make_resonator(
            "sup_a",
            "Support Alpha",
            Element::Spectro,
            "Support",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Rejuvenating Glow",
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            1.2,
            0.8,
            160.0,
            support_outro(),
        );

        let weapons = vec![
            make_weapon(
                Some("w_dps"),
                "sig_dps",
                "Sig Rectifier",
                "Rectifier",
                90,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_sub"),
                "sig_sub",
                "Sig Sword",
                "Sword",
                90,
                0.243,
                0.128,
            ),
            make_weapon(
                Some("w_sup"),
                "sig_sup",
                "Variation",
                "Rectifier",
                90,
                0.0,
                0.518,
            ),
        ];

        // Main DPS gets 4 GOD-ROLL Echoes + 1 moderate double-crit Echo (borderline between profiles).
        let god_subs = vec![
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
        let modest_subs = vec![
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
        ];

        let mut echoes = make_5pc_echoes(
            "dps",
            "Sun-sinking Eclipse",
            Element::Havoc,
            god_subs,
            Some("dps_a"),
        );
        // Make one Cost-3 piece modest so ResourceSaver stops it while MinMax refarms it.
        echoes[1].substats = modest_subs.clone();
        // Sub-DPS gets modest double-crit Echoes (small team DPS gain per slot).
        echoes.extend(make_5pc_echoes(
            "sub",
            "Moonlit Clouds",
            Element::Havoc,
            modest_subs,
            Some("sub_a"),
        ));
        // Support gets 5 ER-satisfying Echoes with zero Crit substats.
        let sup_subs = vec![
            SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.100,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 390.0,
            },
        ];
        echoes.extend(make_5pc_echoes(
            "sup",
            "Rejuvenating Glow",
            Element::Spectro,
            sup_subs,
            Some("sup_a"),
        ));

        let build_report = |profile: EchoStoppingProfile| {
            generate_account_roadmap(&AccountRoadmapInput {
                resonators: vec![main_dps.clone(), sub_dps.clone(), support.clone()],
                owned_weapons: weapons.clone(),
                reported_owned_weapon_count: Some(weapons.len()),
                echoes: echoes.clone(),
                resources: AccountResourceStock::default(),
                mode: AccountRoadmapMode::FocusTeam,
                focus_member_ids: vec![],
                rotation_style: RotationStyle::Standard,
                gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
                stopping_profile: profile,
                echo_upgrade_policy: EchoUpgradePolicy::Auto,
                sonata_farm_sources: HashMap::new(),
                target_team_count: Some(1),
                target_clear_dps: 38_000.0,
                safety_margin_pct: 15.0,
                enemy: EnemyProfile::standard(100, 0.10),
                initial_warnings: Vec::new(),
            })
            .expect("roadmap generation")
        };

        let saver = build_report(EchoStoppingProfile::ResourceSaver);
        let balanced = build_report(EchoStoppingProfile::Balanced);
        let minmax = build_report(EchoStoppingProfile::MinMax);

        assert!((saver.stopping_threshold_pct_per_1000_wp - 1.0).abs() < 1e-9);
        assert!((balanced.stopping_threshold_pct_per_1000_wp - 0.5).abs() < 1e-9);
        assert!((minmax.stopping_threshold_pct_per_1000_wp - 0.25).abs() < 1e-9);

        // Support's 5 slots must ALL be SufficientStop even in MinMax (ER satisfied + low DPS share).
        let sup_diags: Vec<&EchoSlotDiagnostic> = minmax
            .echo_diagnostics
            .iter()
            .filter(|d| d.resonator_id == "sup_a")
            .collect();
        assert_eq!(sup_diags.len(), 5);
        assert!(
            sup_diags
                .iter()
                .all(|d| d.verdict == EchoSlotVerdict::SufficientStop),
            "expected all 5 Support slots to be SufficientStop, got {:?}",
            sup_diags
        );

        // All 4 god-roll DPS Echoes must be SufficientStop even in MinMax.
        let dps_god_stopped = minmax
            .echo_diagnostics
            .iter()
            .filter(|d| d.resonator_id == "dps_a" && d.verdict == EchoSlotVerdict::SufficientStop)
            .count();
        assert!(dps_god_stopped >= 4);

        // Stricter ResourceSaver stops at least as many (and strictly more on modest pieces) than MinMax!
        assert!(
            saver.stopped_echo_count >= balanced.stopped_echo_count
                && balanced.stopped_echo_count >= minmax.stopped_echo_count
                && saver.stopped_echo_count > minmax.stopped_echo_count,
            "expected ResourceSaver ({}) > MinMax ({}) stopped echoes (balanced={})",
            saver.stopped_echo_count,
            minmax.stopped_echo_count,
            balanced.stopped_echo_count
        );
    }

    #[test]
    fn owned_plus0_echo_stock_triggers_tune_owned_stock_with_combined_probability() {
        let dps = make_resonator(
            "dps_stock",
            "Phrolova",
            Element::Havoc,
            "Main DPS",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Dream of the Lost",
            vec![ArchetypeTag::MainDps],
            50.0,
            25.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let weapons = vec![make_weapon(
            Some("w1"),
            "lethean_elegy",
            "Lethean Elegy",
            "Rectifier",
            90,
            0.243,
            0.0,
        )];

        // Equip 5 weak 0-crit Echoes on Dream of the Lost.
        let trash_subs = vec![
            SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 40.0,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 320.0,
            },
        ];
        let mut echoes = make_5pc_echoes(
            "phro",
            "Dream of the Lost",
            Element::Havoc,
            trash_subs,
            Some("dps_stock"),
        );

        // Add a stack of 5x `+0` Cost-3 Havoc DMG Echoes on Dream of the Lost in inventory!
        echoes.push(Echo {
            id: "stock_c3_havoc".to_string(),
            name: "Havoc_Stock_Elite".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Dream of the Lost".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
            main_stat_value: 0.060,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 5,
        });

        let single_roll_advice = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![],
            desired_substats: dps.recommended_substats.clone(),
            target_min_roll_value: Some(1.2),
            strategy: TuningStrategyProfile::Balanced,
            stock_quantity: 1,
        })
        .expect("single roll advice");
        let single_p = single_roll_advice
            .beat_target_rv_probability_pct
            .expect("single prob");

        let report = generate_account_roadmap(&AccountRoadmapInput {
            resonators: vec![dps],
            owned_weapons: weapons,
            reported_owned_weapon_count: Some(1),
            echoes,
            resources: AccountResourceStock {
                echo_exp: 200,
                premium_tuners: 500,
                shell_credits: 500_000,
                ..AccountResourceStock::default()
            },
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![],
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::Auto,
            sonata_farm_sources: HashMap::new(),
            target_team_count: Some(1),
            target_clear_dps: 38_000.0,
            safety_margin_pct: 15.0,
            enemy: EnemyProfile::standard(100, 0.10),
            initial_warnings: Vec::new(),
        })
        .expect("roadmap with +0 stock");

        let c3_diags: Vec<&EchoSlotDiagnostic> = report
            .echo_diagnostics
            .iter()
            .filter(|d| d.cost == 3)
            .collect();
        assert_eq!(c3_diags.len(), 2);
        for d in &c3_diags {
            assert_eq!(d.verdict, EchoSlotVerdict::TuneOwnedStock);
            assert_eq!(d.matching_plus0_stock_count, 5);
            let combined_p = d
                .stock_upgrade_probability_pct
                .expect("combined stock probability");
            assert!(
                combined_p > single_p,
                "combined stock probability ({combined_p}%) must exceed single-roll ({single_p}%)"
            );
        }

        // Must emit EchoTuneStock actions with 0 net WP when Tubes/Tuners/SC are in stock!
        let tune_actions: Vec<&RoadmapActionItem> = report
            .actions
            .iter()
            .filter(|a| a.kind == RoadmapActionKind::EchoTuneStock)
            .collect();
        assert!(!tune_actions.is_empty());
        assert_eq!(tune_actions[0].net_waveplates, 0.0);
        assert!(report.tune_stock_echo_count >= 2);
    }

    #[test]
    fn toa_multi_team_prioritizes_unready_team_ahead_of_already_ready_team() {
        // Team 1: Already super strong (Lv.90, Weapon Lv.80->90 minor polish available, > 60k DPS).
        // Team 2: Under-built (Lv.70, Weapon Lv.70, Forte 6) -> well below target_ready_dps!
        let t1_dps = make_resonator(
            "t1_dps",
            "Ready Carry",
            Element::Spectro,
            "Main DPS",
            "Broadblade",
            90,
            [9, 9, 9, 9, 9],
            10,
            "Celestial Light",
            vec![ArchetypeTag::MainDps],
            65.0,
            35.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let t1_sub = make_resonator(
            "t1_sub",
            "Ready Sub",
            Element::Glacio,
            "Sub-DPS",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Moonlit Clouds",
            vec![ArchetypeTag::SubDps],
            15.0,
            10.0,
            110.0,
            TargetedOutroRule {
                is_teamwide: false,
                target_damage_kind: Some(DamageKind::Skill),
                damage_kind_amp: 0.25,
                ..TargetedOutroRule::default()
            },
        );
        let t1_sup = make_resonator(
            "t1_sup",
            "Ready Sup",
            Element::Spectro,
            "Support",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Rejuvenating Glow",
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            1.0,
            1.0,
            140.0,
            support_outro(),
        );

        let t2_dps = make_resonator(
            "t2_dps",
            "Unready Carry",
            Element::Havoc,
            "Main DPS",
            "Sword",
            70,
            [6, 6, 6, 6, 6],
            4,
            "Sun-sinking Eclipse",
            vec![ArchetypeTag::MainDps],
            48.0,
            24.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let t2_sub = make_resonator(
            "t2_sub",
            "Unready Sub",
            Element::Havoc,
            "Sub-DPS",
            "Pistols",
            70,
            [6, 6, 6, 6, 6],
            4,
            "Moonlit Clouds",
            vec![ArchetypeTag::SubDps],
            12.0,
            8.0,
            110.0,
            TargetedOutroRule {
                is_teamwide: false,
                target_element: Some(Element::Havoc),
                element_amp: 0.20,
                ..TargetedOutroRule::default()
            },
        );
        let t2_sup = make_resonator(
            "t2_sup",
            "Unready Sup",
            Element::Aero,
            "Support",
            "Gauntlets",
            80,
            [6, 6, 6, 6, 6],
            6,
            "Rejuvenating Glow",
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            1.0,
            1.0,
            140.0,
            support_outro(),
        );

        let weapons = vec![
            make_weapon(
                Some("w_t1_dps"),
                "w_bb",
                "Ready Broadblade",
                "Broadblade",
                80,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_t1_sub"),
                "w_rec1",
                "Ready Sub Rect",
                "Rectifier",
                90,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_t1_sup"),
                "w_rec2",
                "Ready Sup Rect",
                "Rectifier",
                90,
                0.0,
                0.518,
            ),
            make_weapon(
                Some("w_t2_dps"),
                "w_sw",
                "Unready Sword",
                "Sword",
                70,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_t2_sub"),
                "w_pis",
                "Unready Pistols",
                "Pistols",
                70,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_t2_sup"),
                "w_gau",
                "Unready Gauntlets",
                "Gauntlets",
                80,
                0.0,
                0.518,
            ),
        ];

        let strong_subs = vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.093,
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
                kind: SubstatKind::EnergyRegen,
                value: 0.100,
            },
        ];
        let weak_subs = vec![SubstatRoll {
            kind: SubstatKind::FlatHp,
            value: 360.0,
        }];

        let mut echoes = Vec::new();
        echoes.extend(make_5pc_echoes(
            "e1",
            "Celestial Light",
            Element::Spectro,
            strong_subs.clone(),
            Some("t1_dps"),
        ));
        echoes.extend(make_5pc_echoes(
            "e2",
            "Moonlit Clouds",
            Element::Glacio,
            strong_subs.clone(),
            Some("t1_sub"),
        ));
        echoes.extend(make_5pc_echoes(
            "e3",
            "Rejuvenating Glow",
            Element::Spectro,
            strong_subs,
            Some("t1_sup"),
        ));
        echoes.extend(make_5pc_echoes(
            "e4",
            "Sun-sinking Eclipse",
            Element::Havoc,
            weak_subs.clone(),
            Some("t2_dps"),
        ));
        echoes.extend(make_5pc_echoes(
            "e5",
            "Moonlit Clouds",
            Element::Havoc,
            weak_subs.clone(),
            Some("t2_sub"),
        ));
        echoes.extend(make_5pc_echoes(
            "e6",
            "Rejuvenating Glow",
            Element::Aero,
            weak_subs,
            Some("t2_sup"),
        ));

        let report = generate_account_roadmap(&AccountRoadmapInput {
            resonators: vec![t1_dps, t1_sub, t1_sup, t2_dps, t2_sub, t2_sup],
            owned_weapons: weapons,
            reported_owned_weapon_count: Some(6),
            echoes,
            resources: AccountResourceStock::default(),
            mode: AccountRoadmapMode::ToaMultiTeam,
            focus_member_ids: vec![],
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::Auto,
            sonata_farm_sources: HashMap::new(),
            target_team_count: Some(2),
            target_clear_dps: 22_000.0,
            safety_margin_pct: 15.0, // target_ready_dps = 25_300
            enemy: EnemyProfile::standard(100, 0.10),
            initial_warnings: Vec::new(),
        })
        .expect("ToA multi-team roadmap");

        assert_eq!(report.teams.len(), 2);
        let ready_team = report
            .teams
            .iter()
            .find(|t| t.is_ready)
            .expect("one team must be ready");
        let unready_team = report
            .teams
            .iter()
            .find(|t| !t.is_ready)
            .expect("one team must be unready");

        let last_unready_rank = report
            .actions
            .iter()
            .filter(|a| a.team_key == unready_team.team_key)
            .map(|a| a.rank)
            .max()
            .expect("unready team must have actions");
        let first_ready_rank = report
            .actions
            .iter()
            .filter(|a| a.team_key == ready_team.team_key)
            .map(|a| a.rank)
            .min()
            .expect("ready team must have polish actions");

        assert!(
            last_unready_rank < first_ready_rank,
            "all unready team actions (max rank {last_unready_rank}) must precede ready team actions (min rank {first_ready_rank})"
        );
    }

    #[test]
    fn stock_deduction_quick_and_detailed_reduces_net_wp_without_double_counting() {
        let dps = make_resonator(
            "dps_mat",
            "Jinhsi",
            Element::Spectro,
            "Main DPS",
            "Broadblade",
            80,
            [7, 7, 7, 7, 7],
            6,
            "Celestial Light",
            vec![ArchetypeTag::MainDps],
            50.0,
            25.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let weapons = vec![make_weapon(
            Some("w_bb"),
            "ages_of_harvest",
            "Ages of Harvest",
            "Broadblade",
            80,
            0.243,
            0.0,
        )];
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
        ];
        let echoes = make_5pc_echoes(
            "jin",
            "Celestial Light",
            Element::Spectro,
            strong_subs,
            Some("dps_mat"),
        );

        let run_with_stock = |resources: AccountResourceStock| {
            generate_account_roadmap(&AccountRoadmapInput {
                resonators: vec![dps.clone()],
                owned_weapons: weapons.clone(),
                reported_owned_weapon_count: Some(1),
                echoes: echoes.clone(),
                resources,
                mode: AccountRoadmapMode::FocusTeam,
                focus_member_ids: vec![],
                rotation_style: RotationStyle::Standard,
                gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
                stopping_profile: EchoStoppingProfile::Balanced,
                echo_upgrade_policy: EchoUpgradePolicy::Auto,
                sonata_farm_sources: HashMap::new(),
                target_team_count: Some(1),
                target_clear_dps: 38_000.0,
                safety_margin_pct: 15.0,
                enemy: EnemyProfile::standard(100, 0.10),
                initial_warnings: Vec::new(),
            })
            .expect("roadmap with stock")
        };

        // 1. Baseline: zero stock.
        let empty = run_with_stock(AccountResourceStock::default());
        assert!(empty.actions.len() >= 4);
        assert!((empty.total_net_waveplates - empty.total_gross_waveplates).abs() < 1e-6);
        let total_gross_forgery = empty.shopping_list.forgery_gold;
        assert!(total_gross_forgery >= 16);

        // 2. Quick mode with limited stock (e.g., 10 generic forgery + 200k Shell Credits).
        //    Verify net WP drops AND total missing forgery == gross - 10 (no double-counting!).
        let quick = run_with_stock(AccountResourceStock {
            mode: RoadmapResourceInventoryMode::Quick,
            shell_credits: 200_000,
            generic_forgery_gold: 10,
            forgery_gold_by_weapon_type: BTreeMap::from([("Broadblade".to_string(), 99)]),
            ..AccountResourceStock::default()
        });
        assert_eq!(quick.resource_inventory_mode, "quick");
        assert!(quick.total_net_waveplates < empty.total_net_waveplates);
        // Quick mode ignores `forgery_gold_by_weapon_type` and only deducts the 10 generic!
        assert_eq!(quick.shopping_list.forgery_gold, total_gross_forgery - 10);

        // 3. Detailed mode with 12 Broadblade forgery + 4 generic forgery = 16 total deducted, no double counting.
        let detailed = run_with_stock(AccountResourceStock {
            mode: RoadmapResourceInventoryMode::Detailed,
            shell_credits: 200_000,
            generic_forgery_gold: 4,
            forgery_gold_by_weapon_type: BTreeMap::from([("Broadblade".to_string(), 12)]),
            ..AccountResourceStock::default()
        });
        assert_eq!(detailed.resource_inventory_mode, "detailed");
        assert_eq!(
            detailed.shopping_list.forgery_gold,
            total_gross_forgery.saturating_sub(16)
        );
        assert!(detailed.total_net_waveplates < quick.total_net_waveplates);
    }

    #[test]
    fn focus_team_mode_targets_only_selected_members() {
        let a = make_resonator(
            "res_a",
            "Alpha",
            Element::Spectro,
            "Main DPS",
            "Broadblade",
            75,
            [7; 5],
            6,
            "Celestial Light",
            vec![ArchetypeTag::MainDps],
            55.0,
            28.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let b = make_resonator(
            "res_b",
            "Beta",
            Element::Havoc,
            "Main DPS",
            "Sword",
            75,
            [7; 5],
            6,
            "Sun-sinking Eclipse",
            vec![ArchetypeTag::MainDps],
            45.0,
            22.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let c = make_resonator(
            "res_c",
            "Gamma",
            Element::Glacio,
            "Sub-DPS",
            "Rectifier",
            80,
            [8; 5],
            8,
            "Moonlit Clouds",
            vec![ArchetypeTag::SubDps],
            14.0,
            8.0,
            110.0,
            TargetedOutroRule::default(),
        );
        let d = make_resonator(
            "res_d",
            "Delta",
            Element::Spectro,
            "Support",
            "Rectifier",
            80,
            [8; 5],
            8,
            "Rejuvenating Glow",
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            1.0,
            1.0,
            140.0,
            support_outro(),
        );

        let report = generate_account_roadmap(&AccountRoadmapInput {
            resonators: vec![a, b, c, d],
            owned_weapons: vec![],
            reported_owned_weapon_count: Some(0),
            echoes: vec![],
            resources: AccountResourceStock::default(),
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec![
                "res_b".to_string(),
                "res_c".to_string(),
                "res_d".to_string(),
            ],
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::Auto,
            sonata_farm_sources: HashMap::new(),
            target_team_count: None,
            target_clear_dps: 38_000.0,
            safety_margin_pct: 15.0,
            enemy: EnemyProfile::standard(100, 0.10),
            initial_warnings: Vec::new(),
        })
        .expect("focus team roadmap");

        assert_eq!(report.mode, AccountRoadmapMode::FocusTeam);
        assert_eq!(report.teams.len(), 1);
        assert_eq!(report.teams[0].team_key, "res_b+res_c+res_d");
        assert!(report.actions.iter().all(|act| act.resonator_id != "res_a"));
        assert!(report
            .echo_diagnostics
            .iter()
            .all(|diag| diag.resonator_id != "res_a"));
    }

    #[test]
    fn echo_farming_plan_groups_routines_and_computes_stock_coverage() {
        // Team with a Nightmare Nest carry (Phrolova on Dream of the Lost) + a legacy Tacet Field
        // sub-DPS (Sun-sinking Eclipse) so all 4 routine groups appear:
        // tune_owned_stock, nightmare_nest, nightmare_boss, tacet_field_gateways!
        let nest_carry = make_resonator(
            "phro_plan",
            "Phrolova",
            Element::Havoc,
            "Main DPS",
            "Rectifier",
            90,
            [10; 5],
            10,
            "Dream of the Lost",
            vec![ArchetypeTag::MainDps],
            55.0,
            25.0,
            100.0,
            TargetedOutroRule::default(),
        );
        let legacy_sub = make_resonator(
            "havoc_sub",
            "Danjin",
            Element::Havoc,
            "Sub-DPS",
            "Sword",
            90,
            [10; 5],
            10,
            "Sun-sinking Eclipse",
            vec![ArchetypeTag::SubDps],
            32.0,
            18.0,
            100.0,
            TargetedOutroRule::default(),
        );

        let weapons = vec![
            make_weapon(
                Some("w_phro"),
                "lethean_elegy",
                "Lethean Elegy",
                "Rectifier",
                90,
                0.243,
                0.0,
            ),
            make_weapon(
                Some("w_sub"),
                "emerald_of_genesis",
                "Emerald of Genesis",
                "Sword",
                90,
                0.243,
                0.0,
            ),
        ];

        let trash_subs = vec![SubstatRoll {
            kind: SubstatKind::FlatDef,
            value: 40.0,
        }];
        let mut echoes = make_5pc_echoes(
            "phro",
            "Dream of the Lost",
            Element::Havoc,
            trash_subs.clone(),
            Some("phro_plan"),
        );
        echoes.extend(make_5pc_echoes(
            "danjin",
            "Sun-sinking Eclipse",
            Element::Havoc,
            trash_subs,
            Some("havoc_sub"),
        ));
        // Add 6x +0 Cost-1 Dream of the Lost stock -> triggers tune_owned_stock for Cost-1 slots
        // while Cost-3 stays in nightmare_nest and Cost-4 goes to nightmare_boss!
        echoes.push(Echo {
            id: "stock_nest_c1".to_string(),
            name: "Nest_C1_Stock".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Dream of the Lost".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.036,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 6,
        });

        let mut sonata_farm_sources = HashMap::new();
        sonata_farm_sources.insert(
            "dream_of_the_lost".to_string(),
            EchoFarmSource::NightmareNest,
        );
        sonata_farm_sources.insert(
            "sun_sinking_eclipse".to_string(),
            EchoFarmSource::TacetFieldOrGateways,
        );

        // Moderate stock: 80 Premium Sealed Tubes (= 400,000 Echo EXP) & 300 Tuners.
        let report = generate_account_roadmap(&AccountRoadmapInput {
            resonators: vec![nest_carry, legacy_sub],
            owned_weapons: weapons,
            reported_owned_weapon_count: Some(2),
            echoes,
            resources: AccountResourceStock {
                echo_exp: 80,
                premium_tuners: 300,
                ..AccountResourceStock::default()
            },
            mode: AccountRoadmapMode::FocusTeam,
            focus_member_ids: vec!["phro_plan".to_string(), "havoc_sub".to_string()],
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::StrictNoShare,
            stopping_profile: EchoStoppingProfile::Balanced,
            echo_upgrade_policy: EchoUpgradePolicy::Auto,
            sonata_farm_sources,
            target_team_count: Some(1),
            target_clear_dps: 38_000.0,
            safety_margin_pct: 15.0,
            enemy: EnemyProfile::standard(100, 0.10),
            initial_warnings: Vec::new(),
        })
        .expect("roadmap with echo farming plan");

        let plan = &report.echo_farming_plan;
        assert_eq!(plan.selected_policy, EchoUpgradePolicy::Auto);
        assert_eq!(plan.strategy_overview.len(), 5);
        assert_eq!(
            plan.total_slots_to_farm,
            report.tune_stock_echo_count + report.refarm_echo_count
        );
        assert!(plan.total_slots_to_farm >= 8);

        let group_keys: Vec<&str> = plan
            .routine_groups
            .iter()
            .map(|g| g.group_key.as_str())
            .collect();
        assert!(
            group_keys.contains(&"tune_owned_stock"),
            "expected tune_owned_stock group, got {group_keys:?}"
        );
        assert!(
            group_keys.contains(&"nightmare_nest"),
            "expected nightmare_nest group, got {group_keys:?}"
        );
        assert!(
            group_keys.contains(&"nightmare_boss"),
            "expected nightmare_boss group, got {group_keys:?}"
        );
        assert!(
            group_keys.contains(&"tacet_field_gateways"),
            "expected tacet_field_gateways group, got {group_keys:?}"
        );

        // Verify Auto picks EcoPlus10 for NightmareBoss/NightmareNest under moderate stock,
        // and FastPlus20 for Hard legacy Cost-3 Elemental!
        let nest_group = plan
            .routine_groups
            .iter()
            .find(|g| g.group_key == "nightmare_nest")
            .unwrap();
        assert_eq!(nest_group.total_expected_waveplates, 0);
        assert!(nest_group
            .slots
            .iter()
            .all(|s| s.recommended_policy == EchoUpgradePolicy::EcoPlus10));

        let tacet_group = plan
            .routine_groups
            .iter()
            .find(|g| g.group_key == "tacet_field_gateways")
            .unwrap();
        assert!(tacet_group.total_expected_waveplates > 0);
        let hard_c3 = tacet_group
            .slots
            .iter()
            .find(|s| s.cost == EchoCost::Cost3 && s.farm_difficulty == EchoFarmDifficulty::Hard)
            .expect("expected Hard Cost-3 Elemental slot in Tacet Field group");
        assert_eq!(hard_c3.recommended_policy, EchoUpgradePolicy::FastPlus20);

        // Verify stock coverage percentages match available stock / total expected!
        assert_eq!(plan.stock_echo_exp_available, 400_000);
        assert_eq!(plan.stock_tuners_available, 300);
        assert!(plan.stock_echo_exp_coverage_pct > 0.0 && plan.stock_echo_exp_coverage_pct < 100.0);
        assert!(plan.stock_tuners_coverage_pct > 0.0 && plan.stock_tuners_coverage_pct < 100.0);

        // Verify strategy_overview EXP is strictly monotonic across the 5 concrete policies!
        for pair in plan.strategy_overview.windows(2) {
            assert!(pair[0].expected_net_echo_exp < pair[1].expected_net_echo_exp);
        }
    }
}
