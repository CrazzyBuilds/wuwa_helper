//! Direct damage calculation, Echo optimization, Roll Advisor, re-farm gain, weapon A/B, and team rotation commands.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tauri::State;
use wuwa_data::import::default_weapon_id_for_resonator;
use wuwa_data::static_data::ResonatorDefinition;
use wuwa_data::storage::SavedResonatorBuild;
use wuwa_domain::damage::{calculate_direct_hit, DamageResult, DirectHitInput};
use wuwa_domain::echo::{
    analyze_weak_links, canonical_lv25_main_stat_value, evaluate_echo_tuning_advice,
    normalize_species_key, optimize_echoes, Echo, EchoTuningAdvice, EchoTuningAdviceInput,
    OptimizerConstraints, ScoredLoadout, SubstatKind, SubstatRoll, TuningStrategyProfile,
    WeakLinkReport,
};
use wuwa_domain::model::{DamageKind, EnemyProfile, ResonatorStats, ScalingStat, WeaponStats};
use wuwa_domain::rotation::{
    apply_build_scaling_to_rotation_steps, compare_weapon_options_extended, estimate_refarm_gains,
    evaluate_team_rotation, evaluate_waveplate_upgrade_plan, optimize_echoes_for_dps,
    optimize_team_echoes_conflict_free, DpsOptimizeEchoesInput, DpsOptimizeEchoesResult,
    NegativeStatusProcSpec, RefarmSlotEstimate, RotationStep, RotationSummary,
    TeamEchoAllocationInput, TeamEchoAllocationMemberInput, TeamEchoAllocationResult,
    TeamMemberBuild, TeamRotationInput, ToaClearTarget, WaveplatePriorityInput,
    WaveplatePriorityReport, WeaponComparisonResult, WeaponOption,
};
use wuwa_domain::stats::{
    forte_bonus_nodes_buffs, forte_level_for_damage_kind, forte_skill_level_multiplier,
    scale_resonator_stats_for_level, scale_weapon_stats_for_level, ActiveBuffs,
};

use super::{default_top_n, default_true, validate_sequence_node, DEFAULT_TARGET_ROTATION_SECS};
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

/// Request payload for real expected-DPS Echo optimization over the stored inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizeEchoesDpsRequest {
    /// Static catalog ID of the target Resonator (e.g., `"jinhsi"`, `"cartethyia"`).
    pub resonator_id: String,
    /// Static catalog ID of the equipped Weapon (e.g., `"ages_of_harvest"`).
    pub weapon_id: String,
    /// Weapon Syntonization rank (`1..=5`).
    pub weapon_rank: u8,
    /// Hard optimizer constraints (cost budget, slots, Sonata sets, ER floor, locks).
    pub constraints: OptimizerConstraints,
    /// Optional additional active buffs (defaults to zeroed buffs).
    #[serde(default)]
    pub active_buffs: ActiveBuffs,
    /// Automatically evaluate & apply Sonata set bonuses and Main-Slot Echo passives (defaults to `true`).
    #[serde(default = "default_true")]
    pub apply_loadout_passives: bool,
    /// Number of highest-DPS loadouts to return (defaults to `5`).
    #[serde(default = "default_top_n")]
    pub top_n: usize,
}

/// Single team member specification for conflict-free team Echo optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamEchoAllocateMemberRequest {
    /// Static catalog ID of the target Resonator (e.g., `"phrolova"`, `"jinhsi"`).
    pub resonator_id: String,
    /// Static catalog ID of the equipped Weapon (e.g., `"lethean_elegy"`).
    pub weapon_id: String,
    /// Weapon Syntonization rank (`1..=5`).
    pub weapon_rank: u8,
    /// Hard optimizer constraints (cost budget, slots, Sonata sets, ER floor, locks).
    pub constraints: OptimizerConstraints,
    /// Optional additional active buffs (defaults to zeroed buffs).
    #[serde(default)]
    pub active_buffs: ActiveBuffs,
}

/// Request payload for multi-character conflict-free team Echo optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizeTeamEchoesRequest {
    /// `1..=3` team members ordered by descending Echo pick priority.
    pub members: Vec<TeamEchoAllocateMemberRequest>,
    /// Automatically evaluate & apply Sonata set bonuses and Main-Slot passives (defaults to `true`).
    #[serde(default = "default_true")]
    pub apply_loadout_passives: bool,
    /// Ignore existing locks held by members of this team to allow free redistribution (defaults to `true`).
    #[serde(default = "default_true")]
    pub ignore_existing_team_locks: bool,
}

/// Single Resonator assignment inside a transactional multi-member team Echo equip request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamEquipAssignment {
    /// Target Resonator ID receiving the Echo locks.
    pub resonator_id: String,
    /// Echo IDs to lock onto `resonator_id`.
    pub echo_ids: Vec<String>,
}

/// IPC request payload for evaluating a multi-character team rotation.
/// Defaults `apply_loadout_passives` to `true` when omitted by frontend callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluateTeamRotationRequest {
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
    /// Automatically evaluate & apply Sonata set bonuses and Main-Slot Echo passives (defaults to `true`).
    #[serde(default = "default_true")]
    pub apply_loadout_passives: bool,
    /// Optional per-member Resonance Chain sequence nodes (`0..=6`, indexed by member; defaults to `0`).
    #[serde(default)]
    pub member_sequences: Vec<u8>,
    /// Optional canonical Negative Status procs evaluated alongside direct hits
    /// (Spectro Frazzle, Aero Erosion, Havoc Bane DEF shred, Glacio Chafe, Electro Flare, Fusion Burst).
    #[serde(default)]
    pub negative_status_procs: Vec<NegativeStatusProcSpec>,
}

impl From<EvaluateTeamRotationRequest> for TeamRotationInput {
    fn from(req: EvaluateTeamRotationRequest) -> Self {
        Self {
            name: req.name,
            target_duration_secs: req.target_duration_secs,
            members: req.members,
            steps: req.steps,
            enemy: req.enemy,
            toa_target: req.toa_target,
            apply_loadout_passives: req.apply_loadout_passives,
            negative_status_procs: req.negative_status_procs,
        }
    }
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
    /// Automatically evaluate & apply Sonata set bonuses and Main-Slot Echo passives (defaults to `true`).
    #[serde(default = "default_true")]
    pub apply_loadout_passives: bool,
    /// Resonance Chain sequence node (`0..=6`) evaluated for Option A (defaults to `0`).
    #[serde(default)]
    pub option_a_sequence: u8,
    /// Resonance Chain sequence node (`0..=6`) evaluated for Option B (defaults to `0`).
    #[serde(default)]
    pub option_b_sequence: u8,
}

/// IPC request payload for exact combinatorial Echo tuning advice (`+0`..`+20` → `+25`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoTuningAdviceRequest {
    /// Substats already unlocked on the Echo (`0..=5` unique kinds, finite non-negative values).
    pub current_substats: Vec<SubstatRoll>,
    /// Target desired substats (defaults to `[CritRate, CritDmg, AtkPct, EnergyRegen]` if empty).
    #[serde(default)]
    pub desired_substats: Vec<SubstatKind>,
    /// Optional benchmark Roll Value of the player's currently equipped Echo in that slot.
    #[serde(default)]
    pub target_min_roll_value: Option<f64>,
    /// Personalized tuning & resource-economy strategy profile (defaults to `Balanced`).
    #[serde(default)]
    pub strategy: TuningStrategyProfile,
    /// Optional stack quantity of identical `+0` Echoes in stock (defaults to `1`, clamped `1..=999`).
    #[serde(default)]
    pub stock_quantity: Option<u32>,
}

impl From<EchoTuningAdviceRequest> for EchoTuningAdviceInput {
    fn from(req: EchoTuningAdviceRequest) -> Self {
        Self {
            current_substats: req.current_substats,
            desired_substats: req.desired_substats,
            target_min_roll_value: req.target_min_roll_value,
            strategy: req.strategy,
            stock_quantity: req.stock_quantity.unwrap_or(1).clamp(1, 999),
        }
    }
}

/// Request payload for evaluating ranked Waveplate upgrade ROI for a Resonator build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveplatePriorityRequest {
    /// Static catalog ID of the target Resonator (e.g., `"jinhsi"`, `"phrolova"`).
    pub resonator_id: String,
    /// Optional Weapon ID override (falls back to saved build weapon, then class default).
    #[serde(default)]
    pub weapon_id: Option<String>,
    /// Optional Weapon Syntonization rank override (`1..=5`, falls back to saved build rank or `1`).
    #[serde(default)]
    pub weapon_rank: Option<u8>,
    /// Optional target enemy level (`1..=120`, defaults to `100`).
    #[serde(default)]
    pub enemy_level: Option<u32>,
    /// Optional target enemy base resistance as a decimal (defaults to `0.10`).
    #[serde(default)]
    pub enemy_resistance: Option<f64>,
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

/// Pure implementation of direct-hit damage calculation.
pub fn compute_direct_damage_impl(input: DirectHitInput) -> Result<DamageResult, IpcError> {
    calculate_direct_hit(&input).map_err(IpcError::from)
}

/// Tauri command wrapper for direct-hit damage calculation.
#[tauri::command]
pub fn compute_direct_damage(input: DirectHitInput) -> Result<DamageResult, IpcError> {
    compute_direct_damage_impl(input)
}

/// Pure implementation for atomically equipping conflict-free Echo loadouts across a team in SQLite.
pub fn equip_team_echo_loadouts_impl(
    state: &AppState,
    assignments: &[TeamEquipAssignment],
) -> Result<usize, IpcError> {
    let pairs: Vec<(String, Vec<String>)> = assignments
        .iter()
        .map(|item| (item.resonator_id.clone(), item.echo_ids.clone()))
        .collect();
    let mut repo = state.lock_repo()?;
    repo.equip_team_echo_loadouts(&pairs)
        .map_err(IpcError::from)
}

/// Tauri command wrapper for atomically equipping conflict-free Echo loadouts across a team.
#[tauri::command]
pub fn equip_team_echo_loadouts(
    state: State<'_, AppState>,
    assignments: Vec<TeamEquipAssignment>,
) -> Result<usize, IpcError> {
    equip_team_echo_loadouts_impl(state.inner(), &assignments)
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

    let loadouts = if request.constraints.project_unmaxed_to_25 {
        let upgraded_inventory: Vec<Echo> = inventory
            .iter()
            .map(|echo| {
                if echo.substats.len() < 5 {
                    let mut cloned = echo.clone();
                    cloned.main_stat_value = cloned.main_stat_value.max(
                        canonical_lv25_main_stat_value(cloned.cost, cloned.main_stat_kind),
                    );
                    cloned
                } else {
                    echo.clone()
                }
            })
            .collect();
        let mut inner_constraints = request.constraints.clone();
        inner_constraints.project_unmaxed_to_25 = false;

        // Precompute projected Roll Value per Echo ONCE in O(N) before DFS instead of recomputing
        // combinatorial tuning expectations inside the hot DFS scoring closure.
        let projected_rv_by_id: HashMap<String, f64> = if request.desired_substats.is_empty() {
            HashMap::new()
        } else {
            upgraded_inventory
                .iter()
                .map(|echo| {
                    let rv = if echo.substats.len() < 5 {
                        evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
                            current_substats: echo.substats.clone(),
                            desired_substats: request.desired_substats.clone(),
                            target_min_roll_value: None,
                            strategy: TuningStrategyProfile::Balanced,
                            stock_quantity: echo.quantity.max(1),
                        })
                        .map_or_else(
                            |_| echo.roll_value_score(&request.desired_substats),
                            |advice| advice.expected_final_roll_value,
                        )
                    } else {
                        echo.roll_value_score(&request.desired_substats)
                    };
                    (echo.id.clone(), rv)
                })
                .collect()
        };

        optimize_echoes(&upgraded_inventory, &inner_constraints, |loadout| {
            if request.desired_substats.is_empty() {
                return 0.0;
            }
            loadout
                .iter()
                .map(|echo| projected_rv_by_id.get(&echo.id).copied().unwrap_or(0.0))
                .sum()
        })?
    } else {
        optimize_echoes(&inventory, &request.constraints, |loadout| {
            loadout
                .iter()
                .map(|echo| echo.roll_value_score(&request.desired_substats))
                .sum()
        })?
    };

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

/// Applies an optional persisted [`SavedResonatorBuild`] to optimizer base stats and buffs,
/// returning `(scaled_resonator, scaled_weapon, merged_buffs, primary_forte_multiplier)`.
fn apply_saved_build_to_optimizer_inputs(
    resonator_def: &ResonatorDefinition,
    base_weapon_stats: &WeaponStats,
    base_buffs: &ActiveBuffs,
    saved_build: Option<&SavedResonatorBuild>,
) -> (ResonatorStats, WeaponStats, ActiveBuffs, f64) {
    let mut resonator = resonator_def.base_stats_lvl90.clone();
    let mut weapon = base_weapon_stats.clone();
    let mut buffs = base_buffs.clone();
    let mut forte_mult = 1.0;

    if let Some(build) = saved_build {
        resonator = scale_resonator_stats_for_level(&resonator_def.base_stats_lvl90, build.level);
        weapon = scale_weapon_stats_for_level(base_weapon_stats, build.weapon_level);

        if build.sequence_node > 0 {
            let mut seq_buffs = resonator_def.cumulative_sequence_buffs(build.sequence_node);
            if seq_buffs.energy_regen.abs() > 0.0 {
                resonator.base_energy_regen += seq_buffs.energy_regen;
                seq_buffs.energy_regen = 0.0;
            }
            buffs.merge_add(&seq_buffs);
        }

        if build.forte_bonus_nodes_unlocked > 0 {
            let node_buffs = forte_bonus_nodes_buffs(
                build.forte_bonus_nodes_unlocked,
                resonator_def.scaling_stat,
            );
            buffs.merge_add(&node_buffs);
        }

        let primary_lv =
            forte_level_for_damage_kind(build.forte_levels, resonator_def.primary_damage_kind);
        forte_mult = forte_skill_level_multiplier(primary_lv);
    }

    (resonator, weapon, buffs, forte_mult)
}

/// Pure implementation for real expected-DPS Echo optimization using the Resonator's static
/// scaling stat, primary damage kind, and any saved [`SavedResonatorBuild`] scaling from SQLite
/// (level, weapon level, sequence node, Forte levels, and unlocked Forte bonus nodes).
pub fn optimize_echoes_dps_impl(
    state: &AppState,
    request: &OptimizeEchoesDpsRequest,
) -> Result<DpsOptimizeEchoesResult, IpcError> {
    if !(1..=5).contains(&request.weapon_rank) {
        return Err(IpcError::invalid_input(format!(
            "weapon_rank must be in 1..=5 (got {})",
            request.weapon_rank
        )));
    }

    let dataset = state.dataset();
    let resonator_def = dataset.require_resonator(request.resonator_id.trim())?;
    let weapon_def = dataset.require_weapon(request.weapon_id.trim())?;
    let weapon_stats = weapon_def
        .stats_for_rank(request.weapon_rank)
        .ok_or_else(|| {
            IpcError::invalid_input(format!(
                "weapon '{}' has no stats for rank {}",
                weapon_def.id, request.weapon_rank
            ))
        })?;

    let (inventory, saved_build) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let build = repo
            .list_resonator_builds()?
            .into_iter()
            .find(|b| b.resonator_id.eq_ignore_ascii_case(&resonator_def.id));
        (echoes, build)
    };

    let (resonator, weapon, active_buffs, forte_mult) = apply_saved_build_to_optimizer_inputs(
        resonator_def,
        weapon_stats,
        &request.active_buffs,
        saved_build.as_ref(),
    );

    let domain_input = DpsOptimizeEchoesInput {
        resonator,
        weapon,
        scaling_stat: resonator_def.scaling_stat,
        primary_damage_kind: resonator_def.primary_damage_kind,
        active_buffs,
        constraints: request.constraints.clone(),
        apply_loadout_passives: request.apply_loadout_passives,
        top_n: request.top_n,
    };

    let mut result = optimize_echoes_for_dps(&inventory, &domain_input).map_err(IpcError::from)?;
    if (forte_mult - 1.0).abs() > f64::EPSILON {
        for loadout in &mut result.loadouts {
            loadout.expected_damage *= forte_mult;
        }
    }
    Ok(result)
}

/// Tauri command wrapper for real expected-DPS Echo optimization.
#[tauri::command]
pub fn optimize_echoes_dps(
    state: State<'_, AppState>,
    request: OptimizeEchoesDpsRequest,
) -> Result<DpsOptimizeEchoesResult, IpcError> {
    optimize_echoes_dps_impl(state.inner(), &request)
}

/// Pure implementation for conflict-free multi-character team Echo allocation over stored inventory,
/// applying each member's saved [`SavedResonatorBuild`] scaling from SQLite when present.
pub fn optimize_team_echoes_impl(
    state: &AppState,
    request: &OptimizeTeamEchoesRequest,
) -> Result<TeamEchoAllocationResult, IpcError> {
    if request.members.is_empty() || request.members.len() > 3 {
        return Err(IpcError::invalid_input(format!(
            "optimize_team_echoes requires 1..=3 members (got {})",
            request.members.len()
        )));
    }

    let (inventory, builds_by_id) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let builds: HashMap<String, SavedResonatorBuild> = repo
            .list_resonator_builds()?
            .into_iter()
            .map(|b| (b.resonator_id.to_ascii_lowercase(), b))
            .collect();
        (echoes, builds)
    };

    let dataset = state.dataset();
    let mut domain_members = Vec::with_capacity(request.members.len());
    let mut member_forte_mults = Vec::with_capacity(request.members.len());

    for member_req in &request.members {
        if !(1..=5).contains(&member_req.weapon_rank) {
            return Err(IpcError::invalid_input(format!(
                "weapon_rank must be in 1..=5 for resonator '{}' (got {})",
                member_req.resonator_id, member_req.weapon_rank
            )));
        }

        let resonator_def = dataset.require_resonator(member_req.resonator_id.trim())?;
        let weapon_def = dataset.require_weapon(member_req.weapon_id.trim())?;
        let weapon_stats = weapon_def
            .stats_for_rank(member_req.weapon_rank)
            .ok_or_else(|| {
                IpcError::invalid_input(format!(
                    "weapon '{}' has no stats for rank {}",
                    weapon_def.id, member_req.weapon_rank
                ))
            })?;

        let saved_build = builds_by_id.get(&resonator_def.id.to_ascii_lowercase());
        let (resonator, weapon, active_buffs, forte_mult) = apply_saved_build_to_optimizer_inputs(
            resonator_def,
            weapon_stats,
            &member_req.active_buffs,
            saved_build,
        );
        member_forte_mults.push(forte_mult);

        domain_members.push(TeamEchoAllocationMemberInput {
            resonator,
            weapon,
            scaling_stat: resonator_def.scaling_stat,
            primary_damage_kind: resonator_def.primary_damage_kind,
            constraints: member_req.constraints.clone(),
            active_buffs,
        });
    }

    let domain_input = TeamEchoAllocationInput {
        members: domain_members,
        apply_loadout_passives: request.apply_loadout_passives,
        ignore_existing_team_locks: request.ignore_existing_team_locks,
    };

    let mut result =
        optimize_team_echoes_conflict_free(&inventory, &domain_input).map_err(IpcError::from)?;
    for (alloc, forte_mult) in result.allocations.iter_mut().zip(member_forte_mults) {
        if (forte_mult - 1.0).abs() > f64::EPSILON {
            if let Some(ref mut loadout) = alloc.loadout {
                loadout.expected_damage *= forte_mult;
            }
        }
    }
    Ok(result)
}

/// Tauri command wrapper for conflict-free multi-character team Echo allocation.
#[tauri::command]
pub fn optimize_team_echoes(
    state: State<'_, AppState>,
    request: OptimizeTeamEchoesRequest,
) -> Result<TeamEchoAllocationResult, IpcError> {
    optimize_team_echoes_impl(state.inner(), &request)
}

/// Pure implementation for exact combinatorial Echo tuning probability advice (`+0`..`+20` → `+25`).
pub fn advise_echo_tuning_impl(input: EchoTuningAdviceInput) -> Result<EchoTuningAdvice, IpcError> {
    evaluate_echo_tuning_advice(&input).map_err(IpcError::from)
}

/// Pure implementation accepting an IPC [`EchoTuningAdviceRequest`] with optional `stock_quantity`
/// (defaulting to `1`, clamped `1..=999`) and forwarding it into [`evaluate_echo_tuning_advice`].
pub fn advise_echo_tuning_request_impl(
    request: EchoTuningAdviceRequest,
) -> Result<EchoTuningAdvice, IpcError> {
    advise_echo_tuning_impl(request.into())
}

/// Tauri command wrapper for the Echo Roll Advisor probability engine.
#[tauri::command]
pub fn advise_echo_tuning(input: EchoTuningAdviceRequest) -> Result<EchoTuningAdvice, IpcError> {
    advise_echo_tuning_request_impl(input)
}

fn infer_damage_kind_for_skill_key(skill_key: &str, fallback_kind: DamageKind) -> DamageKind {
    let lower = skill_key.to_ascii_lowercase();
    if lower.contains("liberation") || lower.contains("burst") {
        return DamageKind::Liberation;
    }
    if lower.contains("intro") {
        return DamageKind::Intro;
    }
    if lower.contains("outro") {
        return DamageKind::Outro;
    }
    if lower.contains("heavy") {
        return DamageKind::Heavy;
    }
    if lower.contains("basic") {
        return DamageKind::Basic;
    }
    if lower.contains("coordinated") {
        return DamageKind::Coordinated;
    }
    if lower.contains("echo") {
        return DamageKind::Echo;
    }
    if lower.contains("skill")
        || lower.contains("epiphany")
        || lower.contains("incarnation")
        || lower.contains("ephemeral")
    {
        return DamageKind::Skill;
    }
    fallback_kind
}

fn infer_scaling_stat_for_skill_key(skill_key: &str, default_scaling: ScalingStat) -> ScalingStat {
    let lower = skill_key.to_ascii_lowercase();
    if lower.contains("_hp") || lower.contains("hp_scaling") {
        return ScalingStat::Hp;
    }
    if lower.contains("_def") || lower.contains("def_scaling") {
        return ScalingStat::Def;
    }
    default_scaling
}

fn format_skill_step_label(skill_key: &str) -> String {
    skill_key
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_canonical_rotation_steps(resonator_def: &ResonatorDefinition) -> Vec<RotationStep> {
    let entries: Vec<(&String, f64)> = resonator_def
        .skill_multipliers
        .iter()
        .filter(|(_, &mult)| mult.is_finite() && mult > 0.0)
        .map(|(k, &v)| (k, v))
        .collect();

    if entries.is_empty() {
        return vec![RotationStep {
            resonator_id: resonator_def.id.clone(),
            label: format!("{} Standard Rotation", resonator_def.name),
            damage_kind: resonator_def.primary_damage_kind,
            scaling_stat: resonator_def.scaling_stat,
            skill_multiplier: 10.0,
            hits: 1,
            flat_damage_bonus: 0.0,
            step_buffs: ActiveBuffs::default(),
            negative_status: None,
        }];
    }

    entries
        .into_iter()
        .map(|(skill_key, multiplier)| {
            let is_per_stack = skill_key.to_ascii_lowercase().contains("per_");
            RotationStep {
                resonator_id: resonator_def.id.clone(),
                label: format_skill_step_label(skill_key),
                damage_kind: infer_damage_kind_for_skill_key(
                    skill_key,
                    resonator_def.primary_damage_kind,
                ),
                scaling_stat: infer_scaling_stat_for_skill_key(
                    skill_key,
                    resonator_def.scaling_stat,
                ),
                skill_multiplier: multiplier,
                hits: if is_per_stack { 20 } else { 1 },
                flat_damage_bonus: 0.0,
                step_buffs: ActiveBuffs::default(),
                negative_status: None,
            }
        })
        .collect()
}

/// Pure implementation evaluating all applicable next-milestone Waveplate upgrades for a Resonator
/// (Resonator level, Weapon level, Forte skills, Forte bonus nodes, and Echo Weak-Link re-farm)
/// ranked by true solo rotation DPS ROI (`dps_gain_per_100_wp`).
pub fn evaluate_waveplate_priority_impl(
    state: &AppState,
    request: WaveplatePriorityRequest,
) -> Result<WaveplatePriorityReport, IpcError> {
    let dataset = state.dataset();
    let resonator_def = dataset.require_resonator(request.resonator_id.trim())?;

    let (all_echoes, saved_build) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let build = repo
            .list_resonator_builds()?
            .into_iter()
            .find(|b| b.resonator_id.eq_ignore_ascii_case(&resonator_def.id));
        (echoes, build)
    };

    let resolved_weapon_id = request
        .weapon_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| {
            saved_build
                .as_ref()
                .and_then(|b| b.weapon_id.as_deref())
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
        })
        .or_else(|| default_weapon_id_for_resonator(&resonator_def.id, dataset))
        .ok_or_else(|| {
            IpcError::new(
                "NOT_FOUND",
                format!(
                    "no weapon found for resonator '{}' in request, saved build, or static catalog",
                    resonator_def.id
                ),
            )
        })?;

    let weapon_rank = if let Some(explicit_rank) = request.weapon_rank {
        if !(1..=5).contains(&explicit_rank) {
            return Err(IpcError::invalid_input(format!(
                "weapon_rank must be in 1..=5 (got {explicit_rank})"
            )));
        }
        explicit_rank
    } else {
        saved_build
            .as_ref()
            .map_or(1, |b| b.weapon_rank.clamp(1, 5))
    };

    let weapon_def = dataset.require_weapon(&resolved_weapon_id)?;
    let weapon_lvl90 = weapon_def
        .stats_for_rank(weapon_rank)
        .ok_or_else(|| {
            IpcError::invalid_input(format!(
                "weapon '{}' has no stats for rank {}",
                weapon_def.id, weapon_rank
            ))
        })?
        .clone();

    let enemy_level_u32 = request.enemy_level.unwrap_or(100);
    if !(1..=120).contains(&enemy_level_u32) {
        return Err(IpcError::invalid_input(format!(
            "enemy_level must be in 1..=120 (got {enemy_level_u32})"
        )));
    }
    let enemy_level = u8::try_from(enemy_level_u32).unwrap_or(100);
    let enemy_resistance = request.enemy_resistance.unwrap_or(0.10);
    let enemy = EnemyProfile::try_new(enemy_level, enemy_resistance).map_err(IpcError::from)?;

    let target_id_key = normalize_species_key(&resonator_def.id);
    let target_name_key = normalize_species_key(&resonator_def.name);
    let mut equipped_echoes: Vec<Echo> = all_echoes
        .into_iter()
        .filter(|e| {
            e.locked_by_resonator.as_deref().is_some_and(|owner| {
                let owner_key = normalize_species_key(owner);
                owner_key == target_id_key || owner_key == target_name_key
            })
        })
        .collect();
    equipped_echoes.sort_by(|a, b| {
        b.cost
            .cost_value()
            .cmp(&a.cost.cost_value())
            .then_with(|| a.id.cmp(&b.id))
    });
    equipped_echoes.truncate(5);

    let current_level = saved_build.as_ref().map_or(90, |b| b.level.clamp(1, 90));
    let current_weapon_level = saved_build
        .as_ref()
        .map_or(90, |b| b.weapon_level.clamp(1, 90));
    let current_forte_levels = saved_build
        .as_ref()
        .map_or([10; 5], |b| b.forte_levels.map(|lv| lv.clamp(1, 10)));
    let current_forte_bonus_nodes = saved_build
        .as_ref()
        .map_or(10, |b| b.forte_bonus_nodes_unlocked.min(10));
    let sequence_node = saved_build.as_ref().map_or(0, |b| b.sequence_node.min(6));

    let mut resonator_lvl90 = resonator_def.base_stats_lvl90.clone();
    let mut extra_buffs = ActiveBuffs::default();
    if sequence_node > 0 {
        let mut seq_buffs = resonator_def.cumulative_sequence_buffs(sequence_node);
        if seq_buffs.energy_regen.abs() > 0.0 {
            resonator_lvl90.base_energy_regen += seq_buffs.energy_regen;
            seq_buffs.energy_regen = 0.0;
        }
        extra_buffs.merge_add(&seq_buffs);
    }

    let rotation_steps = build_canonical_rotation_steps(resonator_def);
    let input = WaveplatePriorityInput {
        resonator_lvl90,
        weapon_lvl90,
        scaling_stat: resonator_def.scaling_stat,
        current_level,
        current_weapon_level,
        current_forte_levels,
        current_forte_bonus_nodes,
        echoes: equipped_echoes,
        rotation_steps,
        rotation_duration_secs: DEFAULT_TARGET_ROTATION_SECS,
        extra_buffs,
        enemy,
        desired_substats: resonator_def.recommended_substats.clone(),
    };

    evaluate_waveplate_upgrade_plan(&input).map_err(IpcError::from)
}

/// Tauri command wrapper for the Waveplate Upgrade Priority Planner.
#[tauri::command(rename_all = "snake_case")]
pub fn evaluate_waveplate_priority(
    state: State<'_, AppState>,
    request: WaveplatePriorityRequest,
) -> Result<WaveplatePriorityReport, IpcError> {
    evaluate_waveplate_priority_impl(state.inner(), request)
}

/// Pure implementation for evaluating a full multi-character team rotation.
pub fn evaluate_team_rotation_impl(input: &TeamRotationInput) -> Result<RotationSummary, IpcError> {
    evaluate_team_rotation(input).map_err(IpcError::from)
}

/// Pure implementation for evaluating a full multi-character team rotation with optional
/// per-member Resonance Chain sequence bonuses (`S0..=S6`) resolved from the static dataset.
pub fn evaluate_team_rotation_request_impl(
    state: &AppState,
    request: &EvaluateTeamRotationRequest,
) -> Result<RotationSummary, IpcError> {
    for (idx, &seq) in request.member_sequences.iter().enumerate() {
        validate_sequence_node(&format!("member_sequences[{idx}]"), seq)?;
    }

    let mut domain_input: TeamRotationInput = request.clone().into();
    if !request.member_sequences.is_empty() {
        let dataset = state.dataset();
        let mut seq_buffs_by_resonator: HashMap<String, ActiveBuffs> =
            HashMap::with_capacity(domain_input.members.len());

        for (idx, member) in domain_input.members.iter_mut().enumerate() {
            let seq = request.member_sequences.get(idx).copied().unwrap_or(0);
            if seq == 0 {
                continue;
            }
            if let Some(resonator_def) = dataset.resonator(member.resonator.id.trim()) {
                let mut seq_buffs = resonator_def.cumulative_sequence_buffs(seq);
                if seq_buffs.energy_regen.abs() > 0.0 {
                    member.resonator.base_energy_regen += seq_buffs.energy_regen;
                    seq_buffs.energy_regen = 0.0;
                }
                if !seq_buffs.is_zero() {
                    seq_buffs_by_resonator.insert(member.resonator.id.clone(), seq_buffs);
                }
            }
        }

        if !seq_buffs_by_resonator.is_empty() {
            for step in &mut domain_input.steps {
                if let Some(seq_buffs) = seq_buffs_by_resonator.get(&step.resonator_id) {
                    step.step_buffs.merge_add(seq_buffs);
                }
            }
        }
    }

    let saved_builds_by_id: HashMap<String, SavedResonatorBuild> = {
        let repo = state.lock_repo()?;
        repo.list_resonator_builds()?
            .into_iter()
            .map(|b| (b.resonator_id.to_ascii_lowercase(), b))
            .collect()
    };

    for member in &domain_input.members {
        if let Some(build) =
            saved_builds_by_id.get(&member.resonator.id.trim().to_ascii_lowercase())
        {
            domain_input.steps = apply_build_scaling_to_rotation_steps(
                &domain_input.steps,
                &member.resonator.id,
                Some(build.forte_levels),
                Some(build.forte_bonus_nodes_unlocked),
            );
        }
    }

    evaluate_team_rotation(&domain_input).map_err(IpcError::from)
}

/// Tauri command wrapper for evaluating a multi-character team rotation.
#[tauri::command]
pub fn evaluate_team_rotation_cmd(
    state: State<'_, AppState>,
    input: EvaluateTeamRotationRequest,
) -> Result<RotationSummary, IpcError> {
    evaluate_team_rotation_request_impl(state.inner(), &input)
}

/// Pure implementation for fair A/B weapon + sequence comparison with independent Echo re-optimization.
pub fn compare_weapons_ab_impl(
    state: &AppState,
    request: &CompareWeaponsRequest,
) -> Result<WeaponComparisonResult, IpcError> {
    validate_sequence_node("option_a_sequence", request.option_a_sequence)?;
    validate_sequence_node("option_b_sequence", request.option_b_sequence)?;

    let dataset = state.dataset();
    let resonator_def = dataset.resonator(request.resonator.id.trim());
    let option_a_seq_buffs = if request.option_a_sequence > 0 {
        resonator_def.map_or_else(ActiveBuffs::default, |res| {
            res.cumulative_sequence_buffs(request.option_a_sequence)
        })
    } else {
        ActiveBuffs::default()
    };
    let option_b_seq_buffs = if request.option_b_sequence > 0 {
        resonator_def.map_or_else(ActiveBuffs::default, |res| {
            res.cumulative_sequence_buffs(request.option_b_sequence)
        })
    } else {
        ActiveBuffs::default()
    };

    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    compare_weapon_options_extended(
        &request.resonator,
        &inventory,
        &request.constraints,
        &request.option_a,
        &request.option_b,
        &option_a_seq_buffs,
        &option_b_seq_buffs,
        &request.steps,
        request.duration_secs,
        &request.enemy,
        request.min_energy_regen,
        request.apply_loadout_passives,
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
