//! Direct damage calculation, Echo optimization, Roll Advisor, re-farm gain, weapon A/B, and team rotation commands.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tauri::State;
use wuwa_domain::damage::{calculate_direct_hit, DamageResult, DirectHitInput};
use wuwa_domain::echo::{
    analyze_weak_links, canonical_lv25_main_stat_value, evaluate_echo_tuning_advice,
    optimize_echoes, Echo, EchoTuningAdvice, EchoTuningAdviceInput, OptimizerConstraints,
    ScoredLoadout, SubstatKind, TuningStrategyProfile, WeakLinkReport,
};
use wuwa_domain::model::{EnemyProfile, ResonatorStats, WeaponStats};
use wuwa_domain::rotation::{
    compare_weapon_options_extended, estimate_refarm_gains, evaluate_team_rotation,
    optimize_echoes_for_dps, optimize_team_echoes_conflict_free, DpsOptimizeEchoesInput,
    DpsOptimizeEchoesResult, RefarmSlotEstimate, RotationStep, RotationSummary,
    TeamEchoAllocationInput, TeamEchoAllocationMemberInput, TeamEchoAllocationResult,
    TeamMemberBuild, TeamRotationInput, ToaClearTarget, WeaponComparisonResult, WeaponOption,
};
use wuwa_domain::stats::ActiveBuffs;

use super::{default_top_n, default_true, validate_sequence_node};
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

        optimize_echoes(&upgraded_inventory, &inner_constraints, |loadout| {
            if request.desired_substats.is_empty() {
                return 0.0;
            }
            loadout
                .iter()
                .map(|echo| {
                    if echo.substats.len() < 5 {
                        evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
                            current_substats: echo.substats.clone(),
                            desired_substats: request.desired_substats.clone(),
                            target_min_roll_value: None,
                            strategy: TuningStrategyProfile::Balanced,
                        })
                        .map_or_else(
                            |_| echo.roll_value_score(&request.desired_substats),
                            |advice| advice.expected_final_roll_value,
                        )
                    } else {
                        echo.roll_value_score(&request.desired_substats)
                    }
                })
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

/// Pure implementation for real expected-DPS Echo optimization using the Resonator's static
/// scaling stat and primary damage kind, returning full stat sheets and substat sensitivity.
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

    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    let domain_input = DpsOptimizeEchoesInput {
        resonator: resonator_def.base_stats_lvl90.clone(),
        weapon: weapon_stats.clone(),
        scaling_stat: resonator_def.scaling_stat,
        primary_damage_kind: resonator_def.primary_damage_kind,
        active_buffs: request.active_buffs.clone(),
        constraints: request.constraints.clone(),
        apply_loadout_passives: request.apply_loadout_passives,
        top_n: request.top_n,
    };

    optimize_echoes_for_dps(&inventory, &domain_input).map_err(IpcError::from)
}

/// Tauri command wrapper for real expected-DPS Echo optimization.
#[tauri::command]
pub fn optimize_echoes_dps(
    state: State<'_, AppState>,
    request: OptimizeEchoesDpsRequest,
) -> Result<DpsOptimizeEchoesResult, IpcError> {
    optimize_echoes_dps_impl(state.inner(), &request)
}

/// Pure implementation for conflict-free multi-character team Echo allocation over stored inventory.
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

    let dataset = state.dataset();
    let mut domain_members = Vec::with_capacity(request.members.len());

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

        domain_members.push(TeamEchoAllocationMemberInput {
            resonator: resonator_def.base_stats_lvl90.clone(),
            weapon: weapon_stats.clone(),
            scaling_stat: resonator_def.scaling_stat,
            primary_damage_kind: resonator_def.primary_damage_kind,
            constraints: member_req.constraints.clone(),
            active_buffs: member_req.active_buffs.clone(),
        });
    }

    let inventory = {
        let repo = state.lock_repo()?;
        repo.list_echoes()?
    };

    let domain_input = TeamEchoAllocationInput {
        members: domain_members,
        apply_loadout_passives: request.apply_loadout_passives,
        ignore_existing_team_locks: request.ignore_existing_team_locks,
    };

    optimize_team_echoes_conflict_free(&inventory, &domain_input).map_err(IpcError::from)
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

/// Tauri command wrapper for the Echo Roll Advisor probability engine.
#[tauri::command]
pub fn advise_echo_tuning(input: EchoTuningAdviceInput) -> Result<EchoTuningAdvice, IpcError> {
    advise_echo_tuning_impl(input)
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
