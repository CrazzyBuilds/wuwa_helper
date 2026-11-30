//! Typed Tauri IPC command handlers and pure testable implementations.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use image::codecs::png::PngEncoder;
use image::imageops::{resize, FilterType};
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wuwa_capture::platform::{
    default_frame_source_for_target, default_input_source_for_layout, default_ocr_engine,
    list_capture_targets as platform_list_capture_targets, platform_capture_capabilities,
    CaptureTargetInfo, PlatformCapabilities,
};
use wuwa_capture::ports::{CaptureError, Frame, FrameSource, OcrEngine};
use wuwa_capture::replay::{StubOcrEngine, SyntheticHudBuilder};
use wuwa_capture::roi::{
    crop_roi_rgba, detect_frame_change, detect_pause_modal, extract_telemetry_sample,
    extract_telemetry_sample_with_debug, preprocess_dark_panel_for_ocr,
    threshold_hud_timer_to_bw_padded, HudCalibrationProfile, NormalizedRect,
};
use wuwa_data::import::{
    export_inventory_snapshot, import_echoes_from_json, parse_discord_card_ocr, ImportItemIssue,
    ParsedDiscordCard,
};
use wuwa_data::static_data::{
    ResonatorDefinition, SonataSetDefinition, ToaFloorDefinition, WeaponDefinition,
};
use wuwa_data::storage::{
    validate_echo, validate_resonator_build, validate_team, CombatRunRecord, SavedResonatorBuild,
    SavedTeam,
};
use wuwa_domain::damage::{calculate_direct_hit, DamageResult, DirectHitInput};
use wuwa_domain::echo::{
    analyze_weak_links, evaluate_echo_tuning_advice, optimize_echoes, Echo, EchoTuningAdvice,
    EchoTuningAdviceInput, OptimizerConstraints, ScoredLoadout, SubstatKind, WeakLinkReport,
};
use wuwa_domain::model::{Element, EnemyProfile, ResonatorStats, WeaponStats};
use wuwa_domain::rotation::{
    compare_weapon_options_extended, estimate_refarm_gains, evaluate_team_rotation,
    optimize_echoes_for_dps, optimize_team_echoes_conflict_free, DpsOptimizeEchoesInput,
    DpsOptimizeEchoesResult, RefarmSlotEstimate, RotationStep, RotationSummary,
    TeamEchoAllocationInput, TeamEchoAllocationMemberInput, TeamEchoAllocationResult,
    TeamMemberBuild, TeamRotationInput, ToaClearTarget, WeaponComparisonResult, WeaponOption,
};
use wuwa_domain::stats::ActiveBuffs;
use wuwa_domain::telemetry::{
    analyze_combat_run, AutoRunController, AutoRunPhase, AutoRunTransition, CombatAction,
    DiagnosticVerdict, EndgameMode, ExecutionFinding, FrameTelemetrySample, InputEvent,
    KeyboardLayout, LiveOverlayConfig, LiveOverlaySnapshot, LiveOverlayTracker, RunAnalysisInput,
    RunDiagnosticReport,
};
use wuwa_domain::toa::{
    evaluate_toa_vigor_plan, ToaFloorAssignment, ToaVigorEvaluation, ToaVigorPlan,
};

use crate::error::IpcError;
use crate::state::{
    resolved_hud_profile, AppState, CaptureSettings, CollectedLiveTelemetry, HotkeyConfig,
    OverlaySettings, RoiOverrides, SavedStageBuffPreset, SETTINGS_OVERLAY_CHANGED_EVENT,
};

static RUN_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

const DEFAULT_TARGET_ROTATION_SECS: f64 = 25.0;
const WATCH_SCAN_CHANGE_THRESHOLD: f64 = 0.04;
const LIVE_INPUT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LIVE_FRAME_POLL_EVERY_TICKS: u32 = 5;
const WATCH_SCAN_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Event payload emitted on `"overlay://lock-changed"` whenever the overlay lock mode changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayLockChangedPayload {
    /// `true` when the overlay ignores cursor events (click-through); `false` when draggable.
    pub locked: bool,
}

/// Snapshot of overlay visibility, click-through lock status, and physical screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayStateResponse {
    /// Whether the overlay HUD window is currently visible.
    pub visible: bool,
    /// Whether the overlay window is locked (click-through).
    pub locked: bool,
    /// Saved or current physical X coordinate of the overlay window.
    pub x: Option<i32>,
    /// Saved or current physical Y coordinate of the overlay window.
    pub y: Option<i32>,
}

/// Event payload emitted on `"telemetry://status-changed"` when live telemetry starts or stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryStatusChangedPayload {
    /// Whether the live telemetry background worker is currently active.
    pub running: bool,
    /// Whether the live telemetry session is configured with Auto-Run mode enabled.
    pub auto_mode: bool,
}

/// Request payload for starting the live 0-Touch telemetry capture and overlay worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartLiveTelemetryRequest {
    /// Endgame mode being recorded (`Toa` or `WhiWa`).
    pub mode: EndgameMode,
    /// Optional static ToA floor ID used to populate boss HP, time limit, and floor name.
    pub floor_id: Option<String>,
    /// Optional explicit floor or stage display name override.
    pub floor_name: Option<String>,
    /// Optional saved team preset ID attached to persisted combat runs.
    pub team_id: Option<String>,
    /// Optional boss HP pool override.
    pub total_boss_hp: Option<f64>,
    /// Optional 3-star time limit override in seconds.
    pub three_star_time_limit_secs: Option<u32>,
    /// Optional theoretical team DPS benchmark from the optimizer/rotation engine.
    pub theoretical_team_dps: Option<f64>,
    /// Optional target rotation cycle duration in seconds (defaults to `25.0`).
    pub target_rotation_secs: Option<f64>,
    /// Optional display names for team slots 1..=3.
    pub member_names: Option<[String; 3]>,
    /// When `true`, drives the Auto-Start / Auto-Pause / Auto-Reset / Auto-Stop state machine.
    #[serde(default)]
    pub auto_mode: bool,
    /// Optional keyboard layout override (`Azerty` or `Qwerty`); defaults to persisted app setting.
    #[serde(default)]
    pub keyboard_layout: Option<KeyboardLayout>,
    /// Optional Whimpering Wastes Grade `S` target score (defaults to `2250` when `None` or `0`).
    #[serde(default)]
    pub whiwa_target_s_score: Option<u32>,
}

/// Complete static game catalog returned to the frontend from loaded versioned JSON data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticCatalogResponse {
    /// Version label derived from the static dataset directory (e.g., `"v1"`).
    pub schema_version: String,
    /// All Echo Sonata set definitions.
    pub sonata_sets: Vec<SonataSetDefinition>,
    /// All playable Resonator definitions.
    pub resonators: Vec<ResonatorDefinition>,
    /// All Weapon definitions across Syntonization ranks `1..=5`.
    pub weapons: Vec<WeaponDefinition>,
    /// All Tower of Adversity floor definitions.
    pub toa_floors: Vec<ToaFloorDefinition>,
}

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

fn default_true() -> bool {
    true
}

fn default_top_n() -> usize {
    5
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

/// Summary returned after importing Echoes from native or community JSON into SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportEchoesSummary {
    /// Auto-detected input format identifier (e.g., `"wuwa_helper_v1"`, `"community_json"`).
    pub source_format: String,
    /// Number of valid Echoes persisted to SQLite.
    pub imported_count: usize,
    /// IDs of all Echoes persisted to SQLite in import order.
    pub imported_ids: Vec<String>,
    /// Individual items that failed parsing or validation and were skipped.
    pub skipped: Vec<ImportItemIssue>,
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

/// Pure implementation for atomically equipping an Echo loadout onto a Resonator in SQLite.
pub fn equip_echo_loadout_impl(
    state: &AppState,
    resonator_id: &str,
    echo_ids: &[String],
) -> Result<usize, IpcError> {
    let mut repo = state.lock_repo()?;
    repo.equip_echo_loadout(resonator_id, echo_ids)
        .map_err(IpcError::from)
}

/// Tauri command wrapper for atomically equipping an Echo loadout onto a Resonator.
#[tauri::command(rename_all = "snake_case")]
pub fn equip_echo_loadout(
    state: State<'_, AppState>,
    resonator_id: String,
    echo_ids: Vec<String>,
) -> Result<usize, IpcError> {
    equip_echo_loadout_impl(state.inner(), &resonator_id, &echo_ids)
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
pub fn advise_echo_tuning_impl(
    input: EchoTuningAdviceInput,
) -> Result<EchoTuningAdvice, IpcError> {
    evaluate_echo_tuning_advice(&input).map_err(IpcError::from)
}

/// Tauri command wrapper for the Echo Roll Advisor probability engine.
#[tauri::command]
pub fn advise_echo_tuning(input: EchoTuningAdviceInput) -> Result<EchoTuningAdvice, IpcError> {
    advise_echo_tuning_impl(input)
}

/// Toggles the transparent overlay HUD window visibility while respecting its current lock mode.
pub fn toggle_overlay_window_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<bool, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new("WINDOW_NOT_FOUND", "overlay webview window is not registered")
    })?;

    let currently_visible = window.is_visible()?;
    if currently_visible {
        window.hide()?;
        Ok(false)
    } else {
        let locked = state.overlay_locked()?;
        let _ = window.set_content_protected(true);
        window.show()?;
        let _ = window.set_content_protected(true);
        window.set_ignore_cursor_events(locked)?;
        Ok(true)
    }
}

/// Toggles the transparent click-through overlay HUD window and returns its new visibility state.
#[tauri::command]
pub fn toggle_overlay_window(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    toggle_overlay_window_with_handle(state.inner(), &app)
}

/// Returns current overlay visibility, lock status, and screen coordinates.
pub fn get_overlay_state_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<OverlayStateResponse, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new("WINDOW_NOT_FOUND", "overlay webview window is not registered")
    })?;

    let visible = window.is_visible()?;
    let locked = state.overlay_locked()?;
    let (saved_x, saved_y) = state.load_overlay_position()?;
    let live_pos = window.outer_position().ok();
    let x = live_pos.map(|p| p.x).or(saved_x);
    let y = live_pos.map(|p| p.y).or(saved_y);

    Ok(OverlayStateResponse {
        visible,
        locked,
        x,
        y,
    })
}

/// Tauri command wrapper returning the overlay window's visibility, lock mode, and position.
#[tauri::command]
pub fn get_overlay_state(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<OverlayStateResponse, IpcError> {
    get_overlay_state_with_handle(state.inner(), &app)
}

/// Sets the overlay click-through lock mode, notifies both windows via `"overlay://lock-changed"`,
/// and returns the updated overlay state.
pub fn set_overlay_locked_with_handle(
    state: &AppState,
    app: &AppHandle,
    locked: bool,
) -> Result<OverlayStateResponse, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new("WINDOW_NOT_FOUND", "overlay webview window is not registered")
    })?;

    let _ = window.set_content_protected(true);
    window.set_ignore_cursor_events(locked)?;
    state.set_overlay_locked(locked)?;

    let payload = OverlayLockChangedPayload { locked };
    let _ = app.emit_to("overlay", "overlay://lock-changed", payload);
    let _ = app.emit_to("dashboard", "overlay://lock-changed", payload);

    get_overlay_state_with_handle(state, app)
}

/// Tauri command wrapper for toggling overlay click-through lock vs. drag mode.
#[tauri::command]
pub fn set_overlay_locked(
    state: State<'_, AppState>,
    app: AppHandle,
    locked: bool,
) -> Result<OverlayStateResponse, IpcError> {
    set_overlay_locked_with_handle(state.inner(), &app, locked)
}

/// Pure implementation for persisting overlay window `(x, y)` coordinates in SQLite `app_settings`.
pub fn save_overlay_position_impl(state: &AppState, x: i32, y: i32) -> Result<(), IpcError> {
    state.save_overlay_position(x, y)
}

/// Tauri command wrapper for persisting overlay window `(x, y)` coordinates.
#[tauri::command]
pub fn save_overlay_position(
    state: State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<(), IpcError> {
    save_overlay_position_impl(state.inner(), x, y)
}

/// Pure implementation returning the full loaded static catalog (Sonata sets, Resonators, Weapons, ToA floors).
#[must_use]
pub fn get_static_catalog_impl(state: &AppState) -> StaticCatalogResponse {
    let dataset = state.dataset();
    StaticCatalogResponse {
        schema_version: dataset.schema_version.clone(),
        sonata_sets: dataset.sonata_sets.clone(),
        resonators: dataset.resonators.clone(),
        weapons: dataset.weapons.clone(),
        toa_floors: dataset.toa_floors.clone(),
    }
}

/// Tauri command wrapper for retrieving the loaded static catalog.
#[tauri::command]
pub fn get_static_catalog(state: State<'_, AppState>) -> Result<StaticCatalogResponse, IpcError> {
    Ok(get_static_catalog_impl(state.inner()))
}

/// Pure implementation for listing all saved Resonator builds from SQLite.
pub fn list_resonator_builds_impl(state: &AppState) -> Result<Vec<SavedResonatorBuild>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_resonator_builds().map_err(IpcError::from)
}

/// Tauri command wrapper for listing all saved Resonator builds.
#[tauri::command]
pub fn list_resonator_builds(
    state: State<'_, AppState>,
) -> Result<Vec<SavedResonatorBuild>, IpcError> {
    list_resonator_builds_impl(state.inner())
}

/// Pure implementation for inserting or updating a saved Resonator build in SQLite.
pub fn upsert_resonator_build_impl(
    state: &AppState,
    build: &SavedResonatorBuild,
) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_resonator_build(build).map_err(IpcError::from)
}

/// Tauri command wrapper for inserting or updating a saved Resonator build.
#[tauri::command]
pub fn upsert_resonator_build(
    state: State<'_, AppState>,
    build: SavedResonatorBuild,
) -> Result<(), IpcError> {
    upsert_resonator_build_impl(state.inner(), &build)
}

/// Pure implementation for deleting a saved Resonator build by ID from SQLite.
pub fn delete_resonator_build_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_resonator_build(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting a saved Resonator build by ID.
#[tauri::command]
pub fn delete_resonator_build(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_resonator_build_impl(state.inner(), &id)
}

/// Pure implementation for listing all saved team presets from SQLite.
pub fn list_teams_impl(state: &AppState) -> Result<Vec<SavedTeam>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_teams().map_err(IpcError::from)
}

/// Tauri command wrapper for listing all saved team presets.
#[tauri::command]
pub fn list_teams(state: State<'_, AppState>) -> Result<Vec<SavedTeam>, IpcError> {
    list_teams_impl(state.inner())
}

/// Pure implementation for inserting or updating a saved team preset in SQLite.
pub fn upsert_team_impl(state: &AppState, team: &SavedTeam) -> Result<(), IpcError> {
    let repo = state.lock_repo()?;
    repo.upsert_team(team).map_err(IpcError::from)
}

/// Tauri command wrapper for inserting or updating a saved team preset.
#[tauri::command]
pub fn upsert_team(state: State<'_, AppState>, team: SavedTeam) -> Result<(), IpcError> {
    upsert_team_impl(state.inner(), &team)
}

/// Pure implementation for deleting a saved team preset by ID from SQLite.
pub fn delete_team_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_team(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting a saved team preset by ID.
#[tauri::command]
pub fn delete_team(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_team_impl(state.inner(), &id)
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
        if seq > 6 {
            return Err(IpcError::invalid_input(format!(
                "member_sequences[{idx}] must be in 0..=6 (got {seq})"
            )));
        }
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
    if request.option_a_sequence > 6 {
        return Err(IpcError::invalid_input(format!(
            "option_a_sequence must be in 0..=6 (got {})",
            request.option_a_sequence
        )));
    }
    if request.option_b_sequence > 6 {
        return Err(IpcError::invalid_input(format!(
            "option_b_sequence must be in 0..=6 (got {})",
            request.option_b_sequence
        )));
    }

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

/// Pure implementation for importing Echoes from native or community JSON into SQLite.
pub fn import_echoes_json_impl(
    state: &AppState,
    raw_json: &str,
) -> Result<ImportEchoesSummary, IpcError> {
    let parsed = import_echoes_from_json(raw_json)?;
    let imported_ids: Vec<String> = parsed.imported.iter().map(|echo| echo.id.clone()).collect();

    {
        let mut repo = state.lock_repo()?;
        repo.upsert_echoes_batch(&parsed.imported)?;
    }

    Ok(ImportEchoesSummary {
        source_format: parsed.source_format,
        imported_count: imported_ids.len(),
        imported_ids,
        skipped: parsed.skipped,
    })
}

/// Tauri command wrapper for importing Echoes from native or community JSON.
#[tauri::command(rename_all = "snake_case")]
pub fn import_echoes_json(
    state: State<'_, AppState>,
    raw_json: String,
) -> Result<ImportEchoesSummary, IpcError> {
    import_echoes_json_impl(state.inner(), &raw_json)
}

/// Pure implementation for exporting all stored Echoes and saved Resonator builds as native JSON.
pub fn export_inventory_json_impl(state: &AppState) -> Result<String, IpcError> {
    let (echoes, builds) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let builds = repo.list_resonator_builds()?;
        (echoes, builds)
    };

    export_inventory_snapshot(echoes, builds).map_err(IpcError::from)
}

/// Tauri command wrapper for exporting the full inventory snapshot as native JSON.
#[tauri::command]
pub fn export_inventory_json(state: State<'_, AppState>) -> Result<String, IpcError> {
    export_inventory_json_impl(state.inner())
}

/// Schema version tag for full profile backup & restore JSON files.
pub const FULL_PROFILE_SCHEMA_VERSION: &str = "wuwa_helper_profile_v1";

/// Complete portable backup of user inventory, builds, teams, and desktop settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FullProfileBackupV1 {
    /// Schema identifier (`"wuwa_helper_profile_v1"`).
    pub schema_version: String,
    /// All stored Echo inventory items.
    pub echoes: Vec<Echo>,
    /// All saved Resonator builds.
    pub resonator_builds: Vec<SavedResonatorBuild>,
    /// All saved team presets.
    pub teams: Vec<SavedTeam>,
    /// Configured physical keyboard layout (`Azerty` or `Qwerty`).
    pub keyboard_layout: KeyboardLayout,
    /// Configured capture target, HUD profile, and global hotkeys.
    pub capture_settings: CaptureSettings,
    /// Configured Overlay HUD appearance and metric visibility settings.
    pub overlay_settings: OverlaySettings,
    /// User-saved custom ToA patch stage / WhiWa token buff presets.
    #[serde(default)]
    pub custom_stage_buffs: Vec<SavedStageBuffPreset>,
    /// Persisted Tower of Adversity (ToA) Vigor planner configuration.
    #[serde(default)]
    pub toa_vigor_plan: Option<ToaVigorPlan>,
}

/// Persisted Tower of Adversity (ToA) Vigor plan paired with its deterministic evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorPlanResponse {
    /// Persisted or default ToA Vigor plan.
    pub plan: ToaVigorPlan,
    /// Deterministic Vigor usage, over-budget flags, resistance warnings, and crest totals.
    pub evaluation: ToaVigorEvaluation,
}

const HIGH_RESISTANCE_THRESHOLD: f64 = 0.35;

const CANONICAL_ELEMENTS: [Element; 6] = [
    Element::Glacio,
    Element::Fusion,
    Element::Electro,
    Element::Aero,
    Element::Spectro,
    Element::Havoc,
];

fn toa_floor_slot_id(tower: &str, floor: u8) -> Option<String> {
    if !(1..=4).contains(&floor) {
        return None;
    }
    let lower = tower.trim().to_ascii_lowercase();
    let prefix = if lower.contains("resonant") {
        "resonant"
    } else if lower.contains("echoing") {
        "echoing"
    } else if lower.contains("hazard") {
        "hazard"
    } else {
        return None;
    };
    Some(format!("{prefix}_f{floor}"))
}

fn build_toa_slot_resistances(state: &AppState) -> HashMap<String, Vec<Element>> {
    let mut map: HashMap<String, Vec<Element>> = HashMap::new();
    for floor_def in &state.dataset().toa_floors {
        let Some(slot_id) = toa_floor_slot_id(&floor_def.tower, floor_def.floor) else {
            continue;
        };
        let high_elements: Vec<Element> = CANONICAL_ELEMENTS
            .iter()
            .copied()
            .filter(|element| {
                floor_def
                    .resistances
                    .get(element)
                    .copied()
                    .is_some_and(|res| res.is_finite() && res >= HIGH_RESISTANCE_THRESHOLD)
            })
            .collect();
        if !high_elements.is_empty() {
            map.insert(slot_id, high_elements);
        }
    }
    map
}

fn build_resonator_elements(state: &AppState) -> HashMap<String, Element> {
    state
        .dataset()
        .resonators
        .iter()
        .map(|res| (res.id.clone(), res.element))
        .collect()
}

fn normalize_toa_vigor_plan(plan: ToaVigorPlan) -> ToaVigorPlan {
    let mut ordered_slot_ids: Vec<String> = Vec::with_capacity(plan.assignments.len());
    let mut by_slot: HashMap<String, ToaFloorAssignment> =
        HashMap::with_capacity(plan.assignments.len());

    for raw in plan.assignments {
        let slot_id = raw.slot_id.trim().to_string();
        if slot_id.is_empty() {
            continue;
        }
        let mut seen: HashSet<String> = HashSet::with_capacity(3);
        let mut resonator_ids: Vec<String> = Vec::with_capacity(3);
        for res_id in raw.resonator_ids {
            let trimmed = res_id.trim().to_string();
            if trimmed.is_empty() || !seen.insert(trimmed.clone()) {
                continue;
            }
            resonator_ids.push(trimmed);
            if resonator_ids.len() == 3 {
                break;
            }
        }
        if resonator_ids.is_empty() {
            by_slot.remove(&slot_id);
            continue;
        }
        let team_id = raw
            .team_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        let expected_crests = raw.expected_crests.min(3);
        if !by_slot.contains_key(&slot_id) {
            ordered_slot_ids.push(slot_id.clone());
        }
        by_slot.insert(
            slot_id.clone(),
            ToaFloorAssignment {
                slot_id,
                team_id,
                resonator_ids,
                expected_crests,
            },
        );
    }

    let assignments = ordered_slot_ids
        .into_iter()
        .filter_map(|slot_id| by_slot.remove(&slot_id))
        .collect();

    ToaVigorPlan {
        include_extended_hazard: plan.include_extended_hazard,
        assignments,
    }
}

fn evaluate_toa_plan_with_dataset(state: &AppState, plan: ToaVigorPlan) -> ToaVigorPlanResponse {
    let resonator_elements = build_resonator_elements(state);
    let slot_resistances = build_toa_slot_resistances(state);
    let evaluation = evaluate_toa_vigor_plan(&plan, &resonator_elements, &slot_resistances);
    ToaVigorPlanResponse { plan, evaluation }
}

/// Pure implementation returning the persisted [`ToaVigorPlan`] and its live evaluation.
pub fn get_toa_vigor_plan_impl(state: &AppState) -> Result<ToaVigorPlanResponse, IpcError> {
    let plan = state.load_toa_vigor_plan()?;
    Ok(evaluate_toa_plan_with_dataset(state, plan))
}

/// Tauri command wrapper returning the persisted ToA Vigor plan and its evaluation.
#[tauri::command]
pub fn get_toa_vigor_plan(state: State<'_, AppState>) -> Result<ToaVigorPlanResponse, IpcError> {
    get_toa_vigor_plan_impl(state.inner())
}

/// Pure implementation normalizing, persisting, and evaluating a [`ToaVigorPlan`].
pub fn save_toa_vigor_plan_impl(
    state: &AppState,
    plan: ToaVigorPlan,
) -> Result<ToaVigorPlanResponse, IpcError> {
    let normalized = normalize_toa_vigor_plan(plan);
    state.save_toa_vigor_plan(&normalized)?;
    Ok(evaluate_toa_plan_with_dataset(state, normalized))
}

/// Tauri command wrapper saving a ToA Vigor plan to SQLite and returning its fresh evaluation.
#[tauri::command]
pub fn save_toa_vigor_plan(
    state: State<'_, AppState>,
    plan: ToaVigorPlan,
) -> Result<ToaVigorPlanResponse, IpcError> {
    save_toa_vigor_plan_impl(state.inner(), plan)
}

/// Summary returned after restoring a [`FullProfileBackupV1`] JSON payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullProfileImportSummary {
    /// Number of Echoes restored into SQLite.
    pub imported_echoes: usize,
    /// Number of Resonator builds restored into SQLite.
    pub imported_builds: usize,
    /// Number of saved team presets restored into SQLite.
    pub imported_teams: usize,
    /// Number of custom patch stage / WhiWa token buff presets restored.
    #[serde(default)]
    pub imported_stage_buffs: usize,
    /// Whether keyboard layout, capture settings, and overlay settings were restored.
    pub settings_restored: bool,
    /// Non-fatal operational warnings encountered after restoring data (e.g., OS hotkey rebind notice).
    pub warnings: Vec<String>,
}

/// Validates and normalizes a [`SavedStageBuffPreset`] before persisting it.
pub fn validate_and_normalize_stage_buff_preset(
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    let id = preset.id.trim().to_string();
    if id.is_empty() {
        return Err(IpcError::invalid_input(
            "custom stage buff preset 'id' must not be empty",
        ));
    }

    let name = preset.name.trim().to_string();
    if name.is_empty() {
        return Err(IpcError::invalid_input(
            "custom stage buff preset 'name' must not be empty",
        ));
    }

    let raw_mode = preset.mode.trim();
    let mode = match raw_mode {
        "ToA" => "ToA".to_string(),
        "WhiWa" => "WhiWa".to_string(),
        _ => {
            return Err(IpcError::invalid_input(format!(
                "unsupported custom stage buff preset mode '{raw_mode}' (expected 'ToA' or 'WhiWa')"
            )));
        }
    };

    preset.buffs.validate()?;

    let patch_label = preset.patch_label.trim().to_string();
    let note = preset
        .note
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(SavedStageBuffPreset {
        id,
        name,
        mode,
        patch_label,
        note,
        buffs: preset.buffs,
    })
}

/// Pure implementation returning all persisted custom patch stage / WhiWa token buff presets.
pub fn list_custom_stage_buffs_impl(
    state: &AppState,
) -> Result<Vec<SavedStageBuffPreset>, IpcError> {
    state.load_custom_stage_buffs()
}

/// Tauri command wrapper returning all persisted custom patch stage / WhiWa token buff presets.
#[tauri::command]
pub fn list_custom_stage_buffs(
    state: State<'_, AppState>,
) -> Result<Vec<SavedStageBuffPreset>, IpcError> {
    list_custom_stage_buffs_impl(state.inner())
}

/// Pure implementation validating and upserting a [`SavedStageBuffPreset`].
pub fn upsert_custom_stage_buff_impl(
    state: &AppState,
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    let normalized = validate_and_normalize_stage_buff_preset(preset)?;
    let mut presets = state.load_custom_stage_buffs()?;
    if let Some(existing) = presets.iter_mut().find(|item| item.id == normalized.id) {
        *existing = normalized.clone();
    } else {
        presets.push(normalized.clone());
    }
    state.save_custom_stage_buffs(&presets)?;
    Ok(normalized)
}

/// Tauri command wrapper validating and upserting a custom patch stage / WhiWa token buff preset.
#[tauri::command]
pub fn upsert_custom_stage_buff(
    state: State<'_, AppState>,
    preset: SavedStageBuffPreset,
) -> Result<SavedStageBuffPreset, IpcError> {
    upsert_custom_stage_buff_impl(state.inner(), preset)
}

/// Pure implementation deleting a persisted custom stage buff preset by ID.
pub fn delete_custom_stage_buff_impl(
    state: &AppState,
    preset_id: &str,
) -> Result<bool, IpcError> {
    let target = preset_id.trim();
    if target.is_empty() {
        return Ok(false);
    }
    let mut presets = state.load_custom_stage_buffs()?;
    let before = presets.len();
    presets.retain(|item| item.id != target);
    if presets.len() == before {
        return Ok(false);
    }
    state.save_custom_stage_buffs(&presets)?;
    Ok(true)
}

/// Tauri command wrapper deleting a persisted custom stage buff preset by ID.
#[tauri::command(rename_all = "snake_case")]
pub fn delete_custom_stage_buff(
    state: State<'_, AppState>,
    preset_id: String,
) -> Result<bool, IpcError> {
    delete_custom_stage_buff_impl(state.inner(), &preset_id)
}

/// Pure implementation for exporting the complete user profile (Echoes, Builds, Teams, and settings)
/// as pretty-printed `wuwa_helper_profile_v1` JSON.
pub fn export_full_profile_json_impl(state: &AppState) -> Result<String, IpcError> {
    let (echoes, resonator_builds, teams) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let resonator_builds = repo.list_resonator_builds()?;
        let teams = repo.list_teams()?;
        (echoes, resonator_builds, teams)
    };

    let keyboard_layout = state.load_keyboard_layout()?;
    let capture_settings = state.load_capture_settings()?;
    let overlay_settings = state.load_overlay_settings()?;
    let custom_stage_buffs = state.load_custom_stage_buffs()?;
    let toa_vigor_plan = state.load_toa_vigor_plan()?;

    let backup = FullProfileBackupV1 {
        schema_version: FULL_PROFILE_SCHEMA_VERSION.to_string(),
        echoes,
        resonator_builds,
        teams,
        keyboard_layout,
        capture_settings,
        overlay_settings,
        custom_stage_buffs,
        toa_vigor_plan: Some(toa_vigor_plan),
    };

    serde_json::to_string_pretty(&backup).map_err(|err| {
        IpcError::new(
            "SERIALIZATION_ERROR",
            format!("failed to serialize full profile backup: {err}"),
        )
    })
}

/// Tauri command wrapper for exporting the complete user profile backup JSON.
#[tauri::command]
pub fn export_full_profile_json(state: State<'_, AppState>) -> Result<String, IpcError> {
    export_full_profile_json_impl(state.inner())
}

fn import_full_profile_json_core(
    state: &AppState,
    json_payload: &str,
) -> Result<(FullProfileImportSummary, CaptureSettings, OverlaySettings), IpcError> {
    let backup: FullProfileBackupV1 = serde_json::from_str(json_payload).map_err(|err| {
        IpcError::invalid_input(format!("invalid full profile JSON payload: {err}"))
    })?;

    if backup.schema_version != FULL_PROFILE_SCHEMA_VERSION {
        return Err(IpcError::invalid_input(format!(
            "unsupported profile schema_version '{}' (expected '{FULL_PROFILE_SCHEMA_VERSION}')",
            backup.schema_version
        )));
    }

    // Validate all settings and entities strictly BEFORE mutating SQLite or AppState.
    let normalized_capture = validate_and_normalize_capture_settings(backup.capture_settings)?;
    validate_overlay_settings(&backup.overlay_settings)?;

    let mut normalized_stage_buffs = Vec::with_capacity(backup.custom_stage_buffs.len());
    for preset in backup.custom_stage_buffs {
        normalized_stage_buffs.push(validate_and_normalize_stage_buff_preset(preset)?);
    }

    for echo in &backup.echoes {
        validate_echo(echo)?;
    }
    for build in &backup.resonator_builds {
        validate_resonator_build(build)?;
    }
    for team in &backup.teams {
        validate_team(team)?;
    }

    {
        let mut repo = state.lock_repo()?;
        repo.upsert_echoes_batch(&backup.echoes)?;
        for build in &backup.resonator_builds {
            repo.upsert_resonator_build(build)?;
        }
        for team in &backup.teams {
            repo.upsert_team(team)?;
        }
    }

    if !normalized_stage_buffs.is_empty() {
        let mut merged_stage_buffs = state.load_custom_stage_buffs()?;
        for preset in &normalized_stage_buffs {
            if let Some(existing) = merged_stage_buffs
                .iter_mut()
                .find(|item| item.id == preset.id)
            {
                *existing = preset.clone();
            } else {
                merged_stage_buffs.push(preset.clone());
            }
        }
        state.save_custom_stage_buffs(&merged_stage_buffs)?;
    }

    state.save_keyboard_layout(backup.keyboard_layout)?;
    state.save_capture_settings(&normalized_capture)?;
    state.save_overlay_settings(&backup.overlay_settings)?;
    if let Some(plan) = backup.toa_vigor_plan {
        let normalized_plan = normalize_toa_vigor_plan(plan);
        state.save_toa_vigor_plan(&normalized_plan)?;
    }

    let summary = FullProfileImportSummary {
        imported_echoes: backup.echoes.len(),
        imported_builds: backup.resonator_builds.len(),
        imported_teams: backup.teams.len(),
        imported_stage_buffs: normalized_stage_buffs.len(),
        settings_restored: true,
        warnings: Vec::new(),
    };

    Ok((summary, normalized_capture, backup.overlay_settings))
}

/// Pure testable implementation for validating and restoring a complete `wuwa_helper_profile_v1` backup.
pub fn import_full_profile_json_impl(
    state: &AppState,
    json_payload: &str,
) -> Result<FullProfileImportSummary, IpcError> {
    let (summary, _, _) = import_full_profile_json_core(state, json_payload)?;
    Ok(summary)
}

/// Tauri command wrapper for importing a complete `wuwa_helper_profile_v1` backup JSON,
/// safely re-registering global hotkeys and broadcasting settings updates.
#[tauri::command(rename_all = "snake_case")]
pub fn import_full_profile_json(
    state: State<'_, AppState>,
    app: AppHandle,
    json_payload: String,
) -> Result<FullProfileImportSummary, IpcError> {
    let (mut summary, capture_settings, overlay_settings) =
        import_full_profile_json_core(state.inner(), &json_payload)?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Err(err) = apply_global_hotkeys(&app, &capture_settings.hotkeys) {
        summary.warnings.push(format!(
            "Global hotkeys were saved but could not be re-registered immediately: {}",
            err.message
        ));
    }

    let _ = app.emit_to(
        "dashboard",
        "settings://hotkeys-changed",
        &capture_settings.hotkeys,
    );
    let _ = app.emit_to(
        "overlay",
        "settings://hotkeys-changed",
        &capture_settings.hotkeys,
    );
    let _ = app.emit_to(
        "dashboard",
        SETTINGS_OVERLAY_CHANGED_EVENT,
        &overlay_settings,
    );
    let _ = app.emit_to("overlay", SETTINGS_OVERLAY_CHANGED_EVENT, &overlay_settings);

    Ok(summary)
}

/// Pure implementation for parsing OCR text extracted from a WuWa Discord Bot build card.
pub fn parse_discord_card_ocr_impl(raw_text: &str) -> Result<ParsedDiscordCard, IpcError> {
    parse_discord_card_ocr(raw_text).map_err(IpcError::from)
}

/// Tauri command wrapper for parsing OCR text from a WuWa Discord Bot build card.
#[tauri::command(rename_all = "snake_case")]
pub fn parse_discord_card_ocr_cmd(raw_text: String) -> Result<ParsedDiscordCard, IpcError> {
    parse_discord_card_ocr_impl(&raw_text)
}

/// Pure implementation returning the current platform's 0-Touch capture capabilities.
#[must_use]
pub fn get_capture_capabilities_impl() -> PlatformCapabilities {
    platform_capture_capabilities()
}

/// Tauri command wrapper returning the current platform's 0-Touch capture capabilities.
#[tauri::command]
pub fn get_capture_capabilities() -> PlatformCapabilities {
    get_capture_capabilities_impl()
}

/// Pure implementation enumerating available screen capture targets (monitors and windows).
#[must_use]
pub fn list_capture_targets_impl() -> Vec<CaptureTargetInfo> {
    platform_list_capture_targets()
}

/// Tauri command wrapper enumerating available screen capture targets (monitors and windows).
#[tauri::command]
pub fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    list_capture_targets_impl()
}

/// Parsed desktop global shortcuts validated from a [`HotkeyConfig`].
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedHotkeys {
    /// Shortcut toggling live telemetry.
    pub toggle_run: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut toggling overlay visibility.
    pub toggle_overlay: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut toggling overlay lock/drag mode.
    pub toggle_overlay_lock: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut triggering one-shot Echo screen OCR scan.
    pub scan_echo: tauri_plugin_global_shortcut::Shortcut,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn parse_single_shortcut(
    field: &str,
    raw: &str,
) -> Result<tauri_plugin_global_shortcut::Shortcut, IpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(IpcError::new(
            "INVALID_SHORTCUT",
            format!("global shortcut for '{field}' must not be empty"),
        ));
    }
    trimmed
        .parse::<tauri_plugin_global_shortcut::Shortcut>()
        .map_err(|err| {
            IpcError::new(
                "INVALID_SHORTCUT",
                format!("invalid global shortcut '{trimmed}' for '{field}': {err}"),
            )
        })
}

/// Validates all 4 configured global shortcut strings and rejects duplicate bindings.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn validate_hotkey_config(config: &HotkeyConfig) -> Result<ParsedHotkeys, IpcError> {
    let toggle_run = parse_single_shortcut("toggle_run", &config.toggle_run)?;
    let toggle_overlay = parse_single_shortcut("toggle_overlay", &config.toggle_overlay)?;
    let toggle_overlay_lock =
        parse_single_shortcut("toggle_overlay_lock", &config.toggle_overlay_lock)?;
    let scan_echo = parse_single_shortcut("scan_echo", &config.scan_echo)?;

    let entries = [
        ("toggle_run", config.toggle_run.trim(), toggle_run),
        ("toggle_overlay", config.toggle_overlay.trim(), toggle_overlay),
        (
            "toggle_overlay_lock",
            config.toggle_overlay_lock.trim(),
            toggle_overlay_lock,
        ),
        ("scan_echo", config.scan_echo.trim(), scan_echo),
    ];

    let mut seen: HashMap<u32, &str> = HashMap::with_capacity(entries.len());
    for (field, label, shortcut) in entries {
        if let Some(prev_field) = seen.insert(shortcut.id(), field) {
            return Err(IpcError::new(
                "INVALID_SHORTCUT",
                format!(
                    "duplicate global shortcut '{label}' assigned to both '{prev_field}' and '{field}'"
                ),
            ));
        }
    }

    Ok(ParsedHotkeys {
        toggle_run,
        toggle_overlay,
        toggle_overlay_lock,
        scan_echo,
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn restore_previous_hotkeys(
    app: &AppHandle,
    global_shortcut: &tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>,
) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(prev) = state.active_hotkeys() else {
        return;
    };
    let Ok(prev_parsed) = validate_hotkey_config(&prev) else {
        return;
    };
    for prev_sc in [
        prev_parsed.toggle_run,
        prev_parsed.toggle_overlay,
        prev_parsed.toggle_overlay_lock,
        prev_parsed.scan_echo,
    ] {
        let _ = global_shortcut.register(prev_sc);
    }
}

/// Validates and dynamically re-registers all 4 global shortcuts via `tauri-plugin-global-shortcut`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn apply_global_hotkeys(app: &AppHandle, config: &HotkeyConfig) -> Result<(), IpcError> {
    let parsed = validate_hotkey_config(config)?;

    let Some(global_shortcut) =
        app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>()
    else {
        return Ok(());
    };

    global_shortcut.unregister_all().map_err(|err| {
        IpcError::new(
            "INVALID_SHORTCUT",
            format!("failed to unregister previous global shortcuts: {err}"),
        )
    })?;

    let bindings = [
        ("toggle_run", config.toggle_run.trim(), parsed.toggle_run),
        (
            "toggle_overlay",
            config.toggle_overlay.trim(),
            parsed.toggle_overlay,
        ),
        (
            "toggle_overlay_lock",
            config.toggle_overlay_lock.trim(),
            parsed.toggle_overlay_lock,
        ),
        ("scan_echo", config.scan_echo.trim(), parsed.scan_echo),
    ];

    for (field, label, shortcut) in bindings {
        if let Err(err) = global_shortcut.register(shortcut) {
            let _ = global_shortcut.unregister_all();
            restore_previous_hotkeys(app, global_shortcut.inner());
            return Err(IpcError::new(
                "INVALID_SHORTCUT",
                format!("failed to register global shortcut '{label}' for '{field}': {err}"),
            ));
        }
    }

    Ok(())
}

fn validate_and_normalize_roi_override(
    label: &str,
    rect: Option<NormalizedRect>,
) -> Result<Option<NormalizedRect>, IpcError> {
    let Some(rect) = rect else {
        return Ok(None);
    };
    if !rect.x.is_finite() || !rect.y.is_finite() || !rect.w.is_finite() || !rect.h.is_finite() {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' coordinates must be finite numbers"
        )));
    }
    if !(0.0..1.0).contains(&rect.x) || !(0.0..1.0).contains(&rect.y) {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' origin (x={}, y={}) must be in [0.0, 1.0)",
            rect.x, rect.y
        )));
    }
    if !(0.01..=1.0).contains(&rect.w) || !(0.01..=1.0).contains(&rect.h) {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' size (w={}, h={}) must be in [0.01, 1.0]",
            rect.w, rect.h
        )));
    }
    let w = if rect.x + rect.w > 1.0 {
        1.0 - rect.x
    } else {
        rect.w
    };
    let h = if rect.y + rect.h > 1.0 {
        1.0 - rect.y
    } else {
        rect.h
    };
    if w < 0.01 || h < 0.01 {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' extends past frame bounds (x={}, y={}, w={}, h={})",
            rect.x, rect.y, rect.w, rect.h
        )));
    }
    Ok(Some(NormalizedRect {
        x: rect.x,
        y: rect.y,
        w,
        h,
    }))
}

fn validate_and_normalize_capture_settings(
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let raw_target = settings.capture_target.trim();
    let capture_target = if raw_target.is_empty() || raw_target.eq_ignore_ascii_case("auto") {
        "auto".to_string()
    } else if let Some(id_str) = raw_target.strip_prefix("window:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            IpcError::new(
                "INVALID_INPUT",
                format!("invalid capture_target '{raw_target}' (expected 'window:<u32>')"),
            )
        })?;
        format!("window:{id}")
    } else if let Some(id_str) = raw_target.strip_prefix("monitor:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            IpcError::new(
                "INVALID_INPUT",
                format!("invalid capture_target '{raw_target}' (expected 'monitor:<u32>')"),
            )
        })?;
        format!("monitor:{id}")
    } else {
        return Err(IpcError::new(
            "INVALID_INPUT",
            format!(
                "unsupported capture_target '{raw_target}' (expected 'auto', 'window:<id>', or 'monitor:<id>')"
            ),
        ));
    };

    let raw_profile = settings.hud_profile.trim();
    let hud_profile = match raw_profile {
        "16:9" => "16:9".to_string(),
        "21:9" => "21:9".to_string(),
        _ => {
            return Err(IpcError::new(
                "INVALID_INPUT",
                format!("unsupported hud_profile '{raw_profile}' (expected '16:9' or '21:9')"),
            ));
        }
    };

    let hotkeys = HotkeyConfig {
        toggle_run: settings.hotkeys.toggle_run.trim().to_string(),
        toggle_overlay: settings.hotkeys.toggle_overlay.trim().to_string(),
        toggle_overlay_lock: settings.hotkeys.toggle_overlay_lock.trim().to_string(),
        scan_echo: settings.hotkeys.scan_echo.trim().to_string(),
    };

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = validate_hotkey_config(&hotkeys)?;
    }

    let roi_overrides = RoiOverrides {
        stage_timer: validate_and_normalize_roi_override(
            "stage_timer",
            settings.roi_overrides.stage_timer,
        )?,
        echo_details_panel: validate_and_normalize_roi_override(
            "echo_details_panel",
            settings.roi_overrides.echo_details_panel,
        )?,
    };

    Ok(CaptureSettings {
        capture_target,
        hud_profile,
        hotkeys,
        roi_overrides,
    })
}

/// Pure implementation returning persisted capture target, HUD profile, and hotkey settings.
pub fn get_capture_settings_impl(state: &AppState) -> Result<CaptureSettings, IpcError> {
    state.load_capture_settings()
}

/// Tauri command wrapper returning persisted capture target, HUD profile, and hotkey settings.
#[tauri::command]
pub fn get_capture_settings(state: State<'_, AppState>) -> Result<CaptureSettings, IpcError> {
    get_capture_settings_impl(state.inner())
}

/// Pure testable implementation validating and persisting [`CaptureSettings`] in SQLite.
pub fn update_capture_settings_impl(
    state: &AppState,
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let normalized = validate_and_normalize_capture_settings(settings)?;
    state.save_capture_settings(&normalized)?;
    Ok(normalized)
}

/// Tauri command wrapper validating, dynamically applying global hotkeys, persisting
/// [`CaptureSettings`] in SQLite, and broadcasting `"settings://hotkeys-changed"`.
#[tauri::command]
pub fn update_capture_settings(
    state: State<'_, AppState>,
    app: AppHandle,
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let normalized = validate_and_normalize_capture_settings(settings)?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    apply_global_hotkeys(&app, &normalized.hotkeys)?;

    state.save_capture_settings(&normalized)?;
    let _ = app.emit_to("dashboard", "settings://hotkeys-changed", &normalized.hotkeys);
    let _ = app.emit_to("overlay", "settings://hotkeys-changed", &normalized.hotkeys);
    Ok(normalized)
}

/// Validates [`OverlaySettings`] fields (opacity must be finite and within `0.45..=1.0`).
pub fn validate_overlay_settings(settings: &OverlaySettings) -> Result<(), IpcError> {
    if !settings.opacity.is_finite() || !(0.45..=1.0).contains(&settings.opacity) {
        return Err(IpcError::invalid_input(format!(
            "overlay opacity must be finite and in 0.45..=1.0 (got {})",
            settings.opacity
        )));
    }
    Ok(())
}

/// Pure implementation returning persisted [`OverlaySettings`].
pub fn get_overlay_settings_impl(state: &AppState) -> Result<OverlaySettings, IpcError> {
    state.load_overlay_settings()
}

/// Tauri command wrapper returning persisted [`OverlaySettings`].
#[tauri::command]
pub fn get_overlay_settings(state: State<'_, AppState>) -> Result<OverlaySettings, IpcError> {
    get_overlay_settings_impl(state.inner())
}

/// Pure testable implementation validating and persisting [`OverlaySettings`] in SQLite.
pub fn update_overlay_settings_impl(
    state: &AppState,
    settings: OverlaySettings,
) -> Result<OverlaySettings, IpcError> {
    validate_overlay_settings(&settings)?;
    state.save_overlay_settings(&settings)?;
    Ok(settings)
}

/// Tauri command wrapper validating, persisting [`OverlaySettings`] in SQLite,
/// and broadcasting [`SETTINGS_OVERLAY_CHANGED_EVENT`] to `"dashboard"` and `"overlay"`.
#[tauri::command]
pub fn update_overlay_settings(
    state: State<'_, AppState>,
    app: AppHandle,
    settings: OverlaySettings,
) -> Result<OverlaySettings, IpcError> {
    let saved = update_overlay_settings_impl(state.inner(), settings)?;
    let _ = app.emit_to("dashboard", SETTINGS_OVERLAY_CHANGED_EVENT, &saved);
    let _ = app.emit_to("overlay", SETTINGS_OVERLAY_CHANGED_EVENT, &saved);
    Ok(saved)
}

/// Pure implementation returning the persisted keyboard layout (`Azerty` by default).
pub fn get_keyboard_layout_impl(state: &AppState) -> Result<KeyboardLayout, IpcError> {
    state.load_keyboard_layout()
}

/// Tauri command wrapper returning the persisted physical keyboard layout.
#[tauri::command]
pub fn get_keyboard_layout(state: State<'_, AppState>) -> Result<KeyboardLayout, IpcError> {
    get_keyboard_layout_impl(state.inner())
}

/// Pure implementation persisting the user's physical keyboard layout (`Azerty` or `Qwerty`).
pub fn set_keyboard_layout_impl(
    state: &AppState,
    layout: KeyboardLayout,
) -> Result<KeyboardLayout, IpcError> {
    state.save_keyboard_layout(layout)?;
    Ok(layout)
}

/// Tauri command wrapper persisting the user's physical keyboard layout (`Azerty` or `Qwerty`).
#[tauri::command]
pub fn set_keyboard_layout(
    state: State<'_, AppState>,
    layout: KeyboardLayout,
) -> Result<KeyboardLayout, IpcError> {
    set_keyboard_layout_impl(state.inner(), layout)
}

/// Pure implementation for listing persisted combat run records newest-first.
pub fn list_combat_runs_impl(
    state: &AppState,
    limit: usize,
) -> Result<Vec<CombatRunRecord>, IpcError> {
    let repo = state.lock_repo()?;
    repo.list_combat_runs(limit).map_err(IpcError::from)
}

/// Tauri command wrapper for listing persisted combat runs newest-first.
#[tauri::command]
pub fn list_combat_runs(
    state: State<'_, AppState>,
    limit: usize,
) -> Result<Vec<CombatRunRecord>, IpcError> {
    list_combat_runs_impl(state.inner(), limit)
}

fn parse_stored_diagnostic_report(record: &CombatRunRecord) -> Result<RunDiagnosticReport, IpcError> {
    if let Some(first) = record.events.first() {
        if let Ok(full_report) = serde_json::from_value::<RunDiagnosticReport>(first.clone()) {
            return Ok(full_report);
        }

        if let Some(obj) = first.as_object() {
            if obj.get("kind").and_then(serde_json::Value::as_str) == Some("diagnostic_report_v1") {
                if let Some(report_val) = obj.get("report") {
                    if let Ok(full_report) =
                        serde_json::from_value::<RunDiagnosticReport>(report_val.clone())
                    {
                        return Ok(full_report);
                    }
                }
            }

            // Backward-compatible fallback for runs saved before full RunDiagnosticReport persistence.
            if obj.get("kind").and_then(serde_json::Value::as_str) == Some("summary") {
                let mode = if record.mode == "whimpering_wastes" {
                    EndgameMode::WhiWa
                } else {
                    EndgameMode::Toa
                };
                let floor_name = obj
                    .get("floor_name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| record.floor_id.clone())
                    .unwrap_or_else(|| record.mode.clone());
                let verdict = obj
                    .get("verdict")
                    .cloned()
                    .and_then(|v| serde_json::from_value::<DiagnosticVerdict>(v).ok())
                    .unwrap_or(DiagnosticVerdict::InsufficientData);
                let summary_message = obj
                    .get("summary_message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Rapport historique (résumé uniquement).")
                    .to_string();
                let execution_efficiency_pct = obj
                    .get("execution_efficiency_pct")
                    .and_then(serde_json::Value::as_f64);
                let pace_delta_secs = obj
                    .get("pace_delta_secs")
                    .and_then(serde_json::Value::as_f64);
                let measured_avg_rotation_secs = obj
                    .get("measured_avg_rotation_secs")
                    .and_then(serde_json::Value::as_f64);
                let downtime_secs = obj
                    .get("downtime_secs")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let dodge_count = obj
                    .get("dodge_count")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                let findings = record
                    .events
                    .iter()
                    .skip(1)
                    .filter_map(|val| serde_json::from_value::<ExecutionFinding>(val.clone()).ok())
                    .collect();

                return Ok(RunDiagnosticReport {
                    mode,
                    floor_name,
                    duration_secs: record.duration_secs,
                    boss_hp_remaining_pct: record.boss_hp_remaining_pct,
                    observed_dps: record.observed_dps,
                    theoretical_team_dps: record.theoretical_dps,
                    required_dps: record.required_dps,
                    execution_efficiency_pct,
                    pace_delta_secs,
                    measured_avg_rotation_secs,
                    target_rotation_secs: DEFAULT_TARGET_ROTATION_SECS,
                    downtime_secs,
                    dodge_count,
                    total_inputs: 0,
                    field_segments: Vec::new(),
                    field_shares: Vec::new(),
                    timeline: Vec::new(),
                    findings,
                    verdict,
                    summary_message,
                    whiwa_summary: None,
                });
            }
        }
    }

    Err(IpcError::new(
        "INVALID_REPORT_DATA",
        format!(
            "combat run '{}' does not contain a stored RunDiagnosticReport payload",
            record.id
        ),
    ))
}

/// Pure implementation for retrieving the full [`RunDiagnosticReport`] of a persisted combat run.
pub fn get_combat_run_report_impl(
    state: &AppState,
    id: &str,
) -> Result<RunDiagnosticReport, IpcError> {
    let record = {
        let repo = state.lock_repo()?;
        repo.get_combat_run(id)?
    }
    .ok_or_else(|| IpcError::new("NOT_FOUND", format!("combat run '{id}' not found")))?;

    parse_stored_diagnostic_report(&record)
}

/// Tauri command wrapper for retrieving a persisted combat run's full diagnostic report.
#[tauri::command]
pub fn get_combat_run_report(
    state: State<'_, AppState>,
    id: String,
) -> Result<RunDiagnosticReport, IpcError> {
    get_combat_run_report_impl(state.inner(), &id)
}

/// Pure implementation for deleting a persisted combat run by ID from SQLite.
pub fn delete_combat_run_impl(state: &AppState, id: &str) -> Result<bool, IpcError> {
    let repo = state.lock_repo()?;
    repo.delete_combat_run(id).map_err(IpcError::from)
}

/// Tauri command wrapper for deleting a persisted combat run by ID.
#[tauri::command]
pub fn delete_combat_run(state: State<'_, AppState>, id: String) -> Result<bool, IpcError> {
    delete_combat_run_impl(state.inner(), &id)
}

/// Pure implementation for running offline "Build vs Skill" combat telemetry diagnostics.
pub fn analyze_combat_run_impl(input: &RunAnalysisInput) -> Result<RunDiagnosticReport, IpcError> {
    analyze_combat_run(input).map_err(IpcError::from)
}

/// Tauri command wrapper for offline combat run telemetry analysis.
#[tauri::command]
pub fn analyze_combat_run_cmd(input: RunAnalysisInput) -> Result<RunDiagnosticReport, IpcError> {
    analyze_combat_run_impl(&input)
}

fn next_run_id(prefix: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let seq = RUN_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{millis}-{seq}")
}

const fn endgame_mode_label(mode: EndgameMode) -> &'static str {
    match mode {
        EndgameMode::Toa => "tower_of_adversity",
        EndgameMode::WhiWa => "whimpering_wastes",
    }
}

fn persist_diagnostic_report(
    state: &AppState,
    prefix: &str,
    floor_id: Option<String>,
    team_id: Option<String>,
    report: &RunDiagnosticReport,
) -> Result<(), IpcError> {
    if !report.duration_secs.is_finite() || report.duration_secs <= 0.0 {
        return Ok(());
    }

    let report_value = serde_json::to_value(report).map_err(|err| {
        IpcError::new(
            "SERIALIZATION_ERROR",
            format!("failed to serialize RunDiagnosticReport: {err}"),
        )
    })?;
    let events = vec![report_value];

    let record = CombatRunRecord {
        id: next_run_id(prefix),
        mode: endgame_mode_label(report.mode).to_string(),
        floor_id,
        team_id,
        duration_secs: report.duration_secs,
        boss_hp_remaining_pct: report.boss_hp_remaining_pct,
        observed_dps: report.observed_dps,
        theoretical_dps: report.theoretical_team_dps,
        required_dps: report.required_dps,
        events,
        created_at: String::new(),
    };

    let repo = state.lock_repo()?;
    repo.insert_combat_run(&record).map_err(IpcError::from)
}

/// Runs a 30-second synthetic ToA telemetry simulation through the full CV ROI extraction,
/// `LiveOverlayTracker`, and `analyze_combat_run` pipeline, persists the run in SQLite,
/// and returns both the diagnostic report and final live overlay snapshot.
fn run_demo_telemetry_simulation_with_snapshot(
    state: &AppState,
    floor_id: Option<&str>,
    theoretical_team_dps: Option<f64>,
) -> Result<(RunDiagnosticReport, LiveOverlaySnapshot), IpcError> {
    let floor = match floor_id {
        Some(id) if !id.trim().is_empty() => state.dataset().require_toa_floor(id)?,
        _ => state
            .dataset()
            .toa_floor("toa_v1_hazard_f1")
            .or_else(|| state.dataset().toa_floors.first())
            .ok_or_else(|| {
                IpcError::new(
                    "NOT_FOUND",
                    "no Tower of Adversity floors available in static dataset",
                )
            })?,
    };

    let required_dps = floor.required_dps();
    let effective_theoretical_dps = theoretical_team_dps.unwrap_or((required_dps * 1.25).round());

    let profile = HudCalibrationProfile::default_16_9();
    let mut samples = Vec::with_capacity(31);
    let mut inputs = Vec::new();

    for sec in 0..=30u64 {
        let ts_ms = sec * 1_000;
        let hp_pct = 100.0 - (sec as f64 / 30.0) * 18.0;
        let active_slot: u8 = if sec < 11 {
            1
        } else if sec < 20 {
            2
        } else if sec < 29 {
            3
        } else {
            1
        };

        let frame = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(ts_ms)
            .boss_hp_pct(hp_pct)
            .active_slot(active_slot)
            .build()?;

        let rem_secs = floor.three_star_time_limit_secs.saturating_sub(sec as u32);
        let timer_text = format!("{:02}:{:02}", rem_secs / 60, rem_secs % 60);
        let ocr = StubOcrEngine::fixed(timer_text);

        let mut sample = extract_telemetry_sample(&frame, &profile, Some(&ocr));
        sample.concerto_pct = Some(if sec == 10 || sec == 19 || sec == 28 {
            96.0
        } else {
            42.0
        });
        samples.push(sample);

        match sec {
            0 => {
                inputs.push(InputEvent {
                    timestamp_ms: ts_ms,
                    action: CombatAction::Skill,
                });
                inputs.push(InputEvent {
                    timestamp_ms: ts_ms + 400,
                    action: CombatAction::Liberation,
                });
            }
            11 => inputs.push(InputEvent {
                timestamp_ms: ts_ms,
                action: CombatAction::Swap(2),
            }),
            20 => inputs.push(InputEvent {
                timestamp_ms: ts_ms,
                action: CombatAction::Swap(3),
            }),
            29 => inputs.push(InputEvent {
                timestamp_ms: ts_ms,
                action: CombatAction::Swap(1),
            }),
            5 | 16 => inputs.push(InputEvent {
                timestamp_ms: ts_ms,
                action: CombatAction::Dodge,
            }),
            13 | 24 => {
                // Intentional brief cadence pause to make downtime telemetry realistic.
            }
            _ => inputs.push(InputEvent {
                timestamp_ms: ts_ms,
                action: if sec.is_multiple_of(4) {
                    CombatAction::Skill
                } else if sec.is_multiple_of(7) {
                    CombatAction::Echo
                } else {
                    CombatAction::BasicAttack
                },
            }),
        }
    }

    let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
        total_boss_hp: Some(floor.total_hp),
        three_star_time_limit_secs: Some(floor.three_star_time_limit_secs),
        target_rotation_secs: DEFAULT_TARGET_ROTATION_SECS,
        outro_buff_duration_secs: 14.0,
    });

    let mut input_cursor = 0usize;
    let mut final_snapshot = LiveOverlaySnapshot {
        status: "DEGRADED".to_string(),
        elapsed_secs: 0.0,
        boss_hp_pct: None,
        active_slot: 1,
        rolling_dps: 0.0,
        cumulative_dps: 0.0,
        pace_delta_secs: None,
        current_rotation_secs: 0.0,
        outro_buff_remaining_secs: 0.0,
        confidence: 0.0,
        input_count: 0,
        timer_remaining_secs: None,
        raw_timer_ocr: None,
    };

    for sample in &samples {
        while let Some(ev) = inputs.get(input_cursor) {
            if ev.timestamp_ms <= sample.timestamp_ms {
                tracker.ingest_input(*ev);
                input_cursor += 1;
            } else {
                break;
            }
        }
        final_snapshot = tracker.ingest_sample(sample.clone());
    }

    state.set_latest_overlay_snapshot(Some(final_snapshot.clone()))?;

    let floor_name = format!("{} Floor {} ({})", floor.tower, floor.floor, floor.boss_name);
    let analysis_input = RunAnalysisInput {
        mode: EndgameMode::Toa,
        floor_name,
        total_boss_hp: Some(floor.total_hp),
        three_star_time_limit_secs: Some(floor.three_star_time_limit_secs),
        theoretical_team_dps: Some(effective_theoretical_dps),
        target_rotation_secs: DEFAULT_TARGET_ROTATION_SECS,
        member_names: [
            "Jinhsi".to_string(),
            "Zhezhi".to_string(),
            "Shorekeeper".to_string(),
        ],
        samples,
        inputs,
        whiwa_target_s_score: None,
    };

    let report = analyze_combat_run(&analysis_input)?;
    persist_diagnostic_report(state, "demo", Some(floor.id.clone()), None, &report)?;

    Ok((report, final_snapshot))
}

/// Pure testable implementation of the 30-second synthetic ToA demo telemetry simulation.
pub fn run_demo_telemetry_simulation_impl(
    state: &AppState,
    floor_id: Option<&str>,
    theoretical_team_dps: Option<f64>,
) -> Result<RunDiagnosticReport, IpcError> {
    let (report, _) =
        run_demo_telemetry_simulation_with_snapshot(state, floor_id, theoretical_team_dps)?;
    Ok(report)
}

/// Tauri command wrapper for running a 30-second synthetic ToA telemetry simulation,
/// persisting it to SQLite, and broadcasting the final overlay tick snapshot.
#[tauri::command(rename_all = "snake_case")]
pub fn run_demo_telemetry_simulation(
    state: State<'_, AppState>,
    app: AppHandle,
    floor_id: Option<String>,
    theoretical_team_dps: Option<f64>,
) -> Result<RunDiagnosticReport, IpcError> {
    let (report, snapshot) = run_demo_telemetry_simulation_with_snapshot(
        state.inner(),
        floor_id.as_deref(),
        theoretical_team_dps,
    )?;
    let _ = app.emit_to("overlay", "telemetry://overlay-tick", &snapshot);
    let _ = app.emit_to("dashboard", "telemetry://overlay-tick", &snapshot);
    Ok(report)
}

fn waiting_overlay_snapshot(
    confidence: f64,
    input_count: u32,
    timer_remaining_secs: Option<f64>,
    raw_timer_ocr: Option<String>,
) -> LiveOverlaySnapshot {
    LiveOverlaySnapshot {
        status: "WAITING".to_string(),
        elapsed_secs: 0.0,
        boss_hp_pct: None,
        active_slot: 1,
        rolling_dps: 0.0,
        cumulative_dps: 0.0,
        pace_delta_secs: None,
        current_rotation_secs: 0.0,
        outro_buff_remaining_secs: 0.0,
        confidence,
        input_count,
        timer_remaining_secs,
        raw_timer_ocr,
    }
}

fn paused_overlay_snapshot(
    last_snapshot: Option<&LiveOverlaySnapshot>,
    confidence: f64,
    input_count: u32,
    timer_remaining_secs: Option<f64>,
    raw_timer_ocr: Option<String>,
) -> LiveOverlaySnapshot {
    if let Some(last) = last_snapshot {
        let mut paused = last.clone();
        paused.status = "PAUSED".to_string();
        paused.confidence = confidence;
        paused.input_count = input_count;
        if timer_remaining_secs.is_some() {
            paused.timer_remaining_secs = timer_remaining_secs;
        }
        paused.raw_timer_ocr = raw_timer_ocr;
        paused
    } else {
        LiveOverlaySnapshot {
            status: "PAUSED".to_string(),
            elapsed_secs: 0.0,
            boss_hp_pct: None,
            active_slot: 1,
            rolling_dps: 0.0,
            cumulative_dps: 0.0,
            pace_delta_secs: None,
            current_rotation_secs: 0.0,
            outro_buff_remaining_secs: 0.0,
            confidence,
            input_count,
            timer_remaining_secs,
            raw_timer_ocr,
        }
    }
}

#[derive(Debug, Clone)]
struct LiveTelemetryRunMeta {
    mode: EndgameMode,
    auto_mode: bool,
    floor_id: Option<String>,
    floor_name: String,
    team_id: Option<String>,
    total_boss_hp: Option<f64>,
    three_star_time_limit_secs: Option<u32>,
    theoretical_team_dps: Option<f64>,
    target_rotation_secs: f64,
    member_names: [String; 3],
    whiwa_target_s_score: Option<u32>,
}

impl LiveTelemetryRunMeta {
    fn into_collected(
        self,
        samples: Vec<FrameTelemetrySample>,
        inputs: Vec<InputEvent>,
    ) -> CollectedLiveTelemetry {
        CollectedLiveTelemetry {
            mode: self.mode,
            auto_mode: self.auto_mode,
            floor_id: self.floor_id,
            floor_name: self.floor_name,
            team_id: self.team_id,
            total_boss_hp: self.total_boss_hp,
            three_star_time_limit_secs: self.three_star_time_limit_secs,
            theoretical_team_dps: self.theoretical_team_dps,
            target_rotation_secs: self.target_rotation_secs,
            member_names: self.member_names,
            whiwa_target_s_score: self.whiwa_target_s_score,
            samples,
            inputs,
        }
    }

    fn build_analysis_input(
        &self,
        samples: Vec<FrameTelemetrySample>,
        inputs: Vec<InputEvent>,
    ) -> RunAnalysisInput {
        RunAnalysisInput {
            mode: self.mode,
            floor_name: self.floor_name.clone(),
            total_boss_hp: self.total_boss_hp,
            three_star_time_limit_secs: self.three_star_time_limit_secs,
            theoretical_team_dps: self.theoretical_team_dps,
            target_rotation_secs: self.target_rotation_secs,
            member_names: self.member_names.clone(),
            samples,
            inputs,
            whiwa_target_s_score: self.whiwa_target_s_score,
        }
    }
}

struct LiveFrameStepOutput {
    snapshot: LiveOverlaySnapshot,
    completed_attempt: Option<(Vec<FrameTelemetrySample>, Vec<InputEvent>)>,
}

/// Deterministic processor shared by the live telemetry background loop and unit tests,
/// coordinating [`AutoRunController`], pause-modal detection, and [`LiveOverlayTracker`].
struct LiveTelemetryProcessor {
    meta: LiveTelemetryRunMeta,
    overlay_config: LiveOverlayConfig,
    tracker: LiveOverlayTracker,
    auto_controller: AutoRunController,
    manual_paused: bool,
    manual_pause_started_ms: Option<u64>,
    manual_accumulated_pause_ms: u64,
    last_snapshot: Option<LiveOverlaySnapshot>,
    samples: Vec<FrameTelemetrySample>,
    inputs: Vec<InputEvent>,
}

impl LiveTelemetryProcessor {
    fn new(meta: LiveTelemetryRunMeta) -> Self {
        let overlay_config = LiveOverlayConfig {
            total_boss_hp: meta.total_boss_hp,
            three_star_time_limit_secs: meta.three_star_time_limit_secs,
            target_rotation_secs: meta.target_rotation_secs,
            outro_buff_duration_secs: 14.0,
        };
        let tracker = LiveOverlayTracker::new(overlay_config.clone());
        Self {
            meta,
            overlay_config,
            tracker,
            auto_controller: AutoRunController::new(),
            manual_paused: false,
            manual_pause_started_ms: None,
            manual_accumulated_pause_ms: 0,
            last_snapshot: None,
            samples: Vec::new(),
            inputs: Vec::new(),
        }
    }

    fn ingest_inputs(&mut self, events: Vec<InputEvent>) {
        if self.meta.auto_mode {
            if self.auto_controller.phase() == AutoRunPhase::Running {
                for mut ev in events {
                    ev.timestamp_ms = self.auto_controller.active_timestamp_ms(ev.timestamp_ms);
                    self.tracker.ingest_input(ev);
                    self.inputs.push(ev);
                }
            }
        } else if !self.manual_paused {
            for mut ev in events {
                ev.timestamp_ms = ev
                    .timestamp_ms
                    .saturating_sub(self.manual_accumulated_pause_ms);
                self.tracker.ingest_input(ev);
                self.inputs.push(ev);
            }
        }
    }

    fn ingest_frame(
        &mut self,
        frame: &Frame,
        profile: &HudCalibrationProfile,
        ocr: Option<&dyn OcrEngine>,
    ) -> LiveFrameStepOutput {
        let pause_modal_visible = detect_pause_modal(frame, profile.pause_modal);
        let (mut sample, raw_timer_ocr) = extract_telemetry_sample_with_debug(frame, profile, ocr);
        let safe_conf = if sample.confidence.is_finite() {
            sample.confidence.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let sanitized_timer = sample
            .timer_remaining_secs
            .filter(|t| t.is_finite() && *t >= 0.0);

        if self.meta.auto_mode {
            let transition = self.auto_controller.update(
                frame.timestamp_ms,
                sample.timer_remaining_secs,
                sample.boss_hp_pct,
                pause_modal_visible,
            );

            match transition {
                AutoRunTransition::ResetPreviousAndWaiting | AutoRunTransition::Completed => {
                    let completed_attempt = if self.samples.len() >= 2 {
                        Some((
                            std::mem::take(&mut self.samples),
                            std::mem::take(&mut self.inputs),
                        ))
                    } else {
                        self.samples.clear();
                        self.inputs.clear();
                        None
                    };
                    self.tracker = LiveOverlayTracker::new(self.overlay_config.clone());
                    self.last_snapshot = None;
                    LiveFrameStepOutput {
                        snapshot: waiting_overlay_snapshot(
                            safe_conf,
                            0,
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt,
                    }
                }
                AutoRunTransition::Paused => LiveFrameStepOutput {
                    snapshot: paused_overlay_snapshot(
                        self.last_snapshot.as_ref(),
                        safe_conf,
                        self.tracker.input_count(),
                        sanitized_timer,
                        raw_timer_ocr,
                    ),
                    completed_attempt: None,
                },
                AutoRunTransition::Started
                | AutoRunTransition::Resumed
                | AutoRunTransition::None => match self.auto_controller.phase() {
                    AutoRunPhase::Waiting => LiveFrameStepOutput {
                        snapshot: waiting_overlay_snapshot(
                            safe_conf,
                            0,
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt: None,
                    },
                    AutoRunPhase::Paused => LiveFrameStepOutput {
                        snapshot: paused_overlay_snapshot(
                            self.last_snapshot.as_ref(),
                            safe_conf,
                            self.tracker.input_count(),
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt: None,
                    },
                    AutoRunPhase::Running => {
                        sample.timestamp_ms =
                            self.auto_controller.active_timestamp_ms(sample.timestamp_ms);
                        let mut snapshot = self.tracker.ingest_sample(sample.clone());
                        snapshot.raw_timer_ocr = raw_timer_ocr;
                        self.samples.push(sample);
                        self.last_snapshot = Some(snapshot.clone());
                        LiveFrameStepOutput {
                            snapshot,
                            completed_attempt: None,
                        }
                    }
                },
            }
        } else if pause_modal_visible {
            if !self.manual_paused {
                self.manual_paused = true;
                self.manual_pause_started_ms = Some(frame.timestamp_ms);
            }
            LiveFrameStepOutput {
                snapshot: paused_overlay_snapshot(
                    self.last_snapshot.as_ref(),
                    safe_conf,
                    self.tracker.input_count(),
                    sanitized_timer,
                    raw_timer_ocr,
                ),
                completed_attempt: None,
            }
        } else {
            if self.manual_paused {
                self.manual_paused = false;
                if let Some(start_ms) = self.manual_pause_started_ms.take() {
                    self.manual_accumulated_pause_ms = self
                        .manual_accumulated_pause_ms
                        .saturating_add(frame.timestamp_ms.saturating_sub(start_ms));
                }
            }
            // User-confirmed manual combat session: prevent mob-wave / no-boss-bar frames
            // from freezing LiveOverlayTracker in DEGRADED.
            if !sample.confidence.is_finite() || sample.confidence < 0.5 {
                sample.confidence = 0.6;
            }
            sample.timestamp_ms = sample
                .timestamp_ms
                .saturating_sub(self.manual_accumulated_pause_ms);
            let mut snapshot = self.tracker.ingest_sample(sample.clone());
            snapshot.raw_timer_ocr = raw_timer_ocr;
            self.samples.push(sample);
            self.last_snapshot = Some(snapshot.clone());
            LiveFrameStepOutput {
                snapshot,
                completed_attempt: None,
            }
        }
    }

    fn into_collected(self) -> CollectedLiveTelemetry {
        self.meta.into_collected(self.samples, self.inputs)
    }
}

fn emit_telemetry_status(app: &AppHandle, running: bool, auto_mode: bool) {
    let payload = TelemetryStatusChangedPayload { running, auto_mode };
    let _ = app.emit_to("dashboard", "telemetry://status-changed", payload);
    let _ = app.emit_to("overlay", "telemetry://status-changed", payload);
}

fn emit_run_completed(app: &AppHandle, report: &RunDiagnosticReport) {
    let _ = app.emit_to("dashboard", "telemetry://run-completed", report);
    let _ = app.emit_to("overlay", "telemetry://run-completed", report);
}

/// Starts the live 0-Touch screen capture (~10 Hz) and read-only input polling (~50 Hz)
/// background thread, streaming `"telemetry://overlay-tick"` updates to both windows.
pub fn start_live_telemetry_with_handle(
    state: &AppState,
    app: &AppHandle,
    request: StartLiveTelemetryRequest,
) -> Result<bool, IpcError> {
    let target_rotation_secs = request
        .target_rotation_secs
        .unwrap_or(DEFAULT_TARGET_ROTATION_SECS);
    if !target_rotation_secs.is_finite() || target_rotation_secs <= 0.0 {
        return Err(IpcError::new(
            "INVALID_STAT",
            format!("target_rotation_secs must be finite and > 0.0 (got {target_rotation_secs})"),
        ));
    }

    let floor_def = match request.floor_id.as_deref() {
        Some(id) if !id.trim().is_empty() => Some(state.dataset().require_toa_floor(id)?),
        _ => None,
    };

    let keyboard_layout = match request.keyboard_layout {
        Some(layout) => layout,
        None => state.load_keyboard_layout()?,
    };

    state.set_last_telemetry_request(request.clone())?;

    let floor_name = request
        .floor_name
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            floor_def.map(|f| format!("{} Floor {} ({})", f.tower, f.floor, f.boss_name))
        })
        .unwrap_or_else(|| match request.mode {
            EndgameMode::Toa => "Tower of Adversity".to_string(),
            EndgameMode::WhiWa => "Whimpering Wastes".to_string(),
        });
    let total_boss_hp = request
        .total_boss_hp
        .or_else(|| floor_def.map(|f| f.total_hp));
    let three_star_time_limit_secs = request
        .three_star_time_limit_secs
        .or_else(|| floor_def.map(|f| f.three_star_time_limit_secs));
    let member_names = request.member_names.unwrap_or_else(|| {
        [
            "Slot 1".to_string(),
            "Slot 2".to_string(),
            "Slot 3".to_string(),
        ]
    });

    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let hud_profile = resolved_hud_profile(&capture_settings);

    let Some(stop_flag) = state.try_reserve_telemetry_stop()? else {
        return Ok(false);
    };

    let mut frame_source =
        match default_frame_source_for_target(Some(capture_settings.capture_target.as_str())) {
            Ok(source) => source,
            Err(err) => {
                state.release_telemetry_stop(&stop_flag);
                return Err(IpcError::from(err));
            }
        };
    let mut input_source = match default_input_source_for_layout(keyboard_layout) {
        Ok(source) => source,
        Err(err) => {
            state.release_telemetry_stop(&stop_flag);
            return Err(IpcError::from(err));
        }
    };
    let ocr_engine = default_ocr_engine().ok();

    let worker_stop = Arc::clone(&stop_flag);
    let worker_app = app.clone();
    let auto_mode = request.auto_mode;
    let meta = LiveTelemetryRunMeta {
        mode: request.mode,
        auto_mode,
        floor_id: request.floor_id,
        floor_name,
        team_id: request.team_id,
        total_boss_hp,
        three_star_time_limit_secs,
        theoretical_team_dps: request.theoretical_team_dps,
        target_rotation_secs,
        member_names,
        whiwa_target_s_score: request.whiwa_target_s_score,
    };

    let join_handle = match thread::Builder::new()
        .name("wuwa-live-telemetry".to_string())
        .spawn(move || {
            let profile = hud_profile;
            let mut processor = LiveTelemetryProcessor::new(meta);
            let mut tick: u32 = 0;

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(events) = input_source.poll_events() {
                    processor.ingest_inputs(events);
                }

                if tick.is_multiple_of(LIVE_FRAME_POLL_EVERY_TICKS) {
                    if let Ok(Some(frame)) = frame_source.next_frame() {
                        let step = processor.ingest_frame(&frame, &profile, ocr_engine.as_deref());

                        if let Some((attempt_samples, attempt_inputs)) = step.completed_attempt {
                            let analysis_input = processor
                                .meta
                                .build_analysis_input(attempt_samples, attempt_inputs);
                            if let Ok(report) = analyze_combat_run(&analysis_input) {
                                if let Some(app_state) = worker_app.try_state::<AppState>() {
                                    let _ = persist_diagnostic_report(
                                        app_state.inner(),
                                        "live",
                                        processor.meta.floor_id.clone(),
                                        processor.meta.team_id.clone(),
                                        &report,
                                    );
                                }
                                emit_run_completed(&worker_app, &report);
                            }
                        }

                        if let Some(app_state) = worker_app.try_state::<AppState>() {
                            let _ =
                                app_state.set_latest_overlay_snapshot(Some(step.snapshot.clone()));
                        }
                        let _ =
                            worker_app.emit_to("overlay", "telemetry://overlay-tick", &step.snapshot);
                        let _ = worker_app.emit_to(
                            "dashboard",
                            "telemetry://overlay-tick",
                            &step.snapshot,
                        );
                    }
                }

                tick = tick.wrapping_add(1);
                thread::sleep(LIVE_INPUT_POLL_INTERVAL);
            }

            processor.into_collected()
        }) {
        Ok(handle) => handle,
        Err(err) => {
            state.release_telemetry_stop(&stop_flag);
            return Err(IpcError::new(
                "WORKER_SPAWN_FAILED",
                format!("failed to spawn live telemetry worker thread: {err}"),
            ));
        }
    };

    state.attach_telemetry_worker(&stop_flag, join_handle)?;
    emit_telemetry_status(app, true, auto_mode);
    Ok(true)
}

/// Tauri command wrapper starting live 0-Touch telemetry capture and overlay streaming.
#[tauri::command]
pub fn start_live_telemetry(
    state: State<'_, AppState>,
    app: AppHandle,
    request: StartLiveTelemetryRequest,
) -> Result<bool, IpcError> {
    start_live_telemetry_with_handle(state.inner(), &app, request)
}

/// Stops the active live telemetry worker, analyzes the recorded run, persists it to SQLite,
/// emits status/completion events, and returns the resulting [`RunDiagnosticReport`].
pub fn stop_live_telemetry_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<RunDiagnosticReport>, IpcError> {
    let Some(collected) = state.stop_telemetry_worker()? else {
        return Ok(None);
    };

    let auto_mode = collected.auto_mode;
    let has_samples = !collected.samples.is_empty();
    let input = RunAnalysisInput {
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
    };

    let report = if auto_mode && !has_samples {
        None
    } else {
        let analyzed = analyze_combat_run(&input)?;
        persist_diagnostic_report(
            state,
            "live",
            collected.floor_id,
            collected.team_id,
            &analyzed,
        )?;
        if analyzed.duration_secs.is_finite() && analyzed.duration_secs > 0.0 {
            emit_run_completed(app, &analyzed);
        }
        Some(analyzed)
    };

    emit_telemetry_status(app, false, auto_mode);
    Ok(report)
}

/// Tauri command wrapper stopping the active live telemetry worker.
#[tauri::command]
pub fn stop_live_telemetry(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Option<RunDiagnosticReport>, IpcError> {
    stop_live_telemetry_with_handle(state.inner(), &app)
}

/// Toggles live 0-Touch telemetry capture from the global `F7` hotkey.
///
/// Stops and finalizes the active session if running; otherwise starts a new session using
/// the last configured [`StartLiveTelemetryRequest`] (or sensible ToA defaults in Auto-Run mode).
pub fn toggle_live_telemetry_from_hotkey(app: &AppHandle) -> Result<bool, IpcError> {
    let state = app.try_state::<AppState>().ok_or_else(|| {
        IpcError::new(
            "STATE_UNAVAILABLE",
            "application state is not registered on AppHandle",
        )
    })?;

    if state.is_telemetry_running()? {
        let _ = stop_live_telemetry_with_handle(state.inner(), app)?;
        return Ok(false);
    }

    let request = state.last_telemetry_request()?.unwrap_or_else(|| {
        let default_floor = state
            .dataset()
            .toa_floor("toa_v1_hazard_f1")
            .or_else(|| state.dataset().toa_floors.first());
        StartLiveTelemetryRequest {
            mode: EndgameMode::Toa,
            floor_id: default_floor.map(|f| f.id.clone()),
            floor_name: None,
            team_id: None,
            total_boss_hp: None,
            three_star_time_limit_secs: None,
            theoretical_team_dps: None,
            target_rotation_secs: Some(DEFAULT_TARGET_ROTATION_SECS),
            member_names: None,
            auto_mode: true,
            keyboard_layout: None,
            whiwa_target_s_score: None,
        }
    });

    start_live_telemetry_with_handle(state.inner(), app, request)
}

/// Pure testable helper decoding an encoded PNG/JPEG/WebP byte buffer into an RGBA8 [`Frame`],
/// running the supplied [`OcrEngine`], and parsing a WuWa Discord Bot build card.
pub fn scan_image_bytes_with_ocr(
    bytes: &[u8],
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let decoded = image::load_from_memory(bytes).map_err(|err| {
        IpcError::new(
            "INVALID_IMAGE",
            format!("unable to decode PNG/JPEG/WebP image buffer: {err}"),
        )
    })?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let frame = Frame::try_new(0, width, height, rgba.into_raw())?;
    let raw_text = ocr.read_text(&frame)?;
    parse_discord_card_ocr(&raw_text).map_err(IpcError::from)
}

/// Tauri command decoding a base64-encoded PNG/JPEG/WebP build card screenshot, running native
/// OS OCR, and parsing the Resonator, Weapon, and Echoes.
#[tauri::command(rename_all = "snake_case")]
pub fn scan_image_base64_discord_card(
    image_base64: String,
) -> Result<ParsedDiscordCard, IpcError> {
    let trimmed = image_base64.trim();
    let raw_payload = if let Some(comma_idx) = trimmed.find(',') {
        if trimmed[..comma_idx].starts_with("data:") {
            &trimmed[comma_idx + 1..]
        } else {
            trimmed
        }
    } else {
        trimmed
    };

    let cleaned: String = raw_payload
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err(IpcError::new(
            "INVALID_BASE64",
            "image_base64 payload must not be empty",
        ));
    }

    let bytes = BASE64_STANDARD.decode(&cleaned).map_err(|err| {
        IpcError::new(
            "INVALID_BASE64",
            format!("failed to decode base64 image payload: {err}"),
        )
    })?;

    let ocr = default_ocr_engine()?;
    scan_image_bytes_with_ocr(&bytes, ocr.as_ref())
}

fn default_stage_timer_roi() -> NormalizedRect {
    HudCalibrationProfile::default_16_9().stage_timer
}

/// Visual & OCR capture diagnostic snapshot returned by [`test_capture_diagnostics`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureDiagnosticsResult {
    /// Active capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// Active HUD calibration profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Captured full frame width in pixels.
    pub frame_width: u32,
    /// Captured full frame height in pixels.
    pub frame_height: u32,
    /// Mean Rec.709 frame luminance across `[0.0..=255.0]` (values `< 3.0` indicate a black frame).
    pub mean_brightness: f64,
    /// `true` when `mean_brightness < 3.0` (e.g., DX12 exclusive fullscreen or blocked capture).
    pub is_likely_black_frame: bool,
    /// Active normalized ROI used to crop the stage timer.
    #[serde(default = "default_stage_timer_roi")]
    pub timer_roi: NormalizedRect,
    /// Trimmed raw timer OCR string read from the `stage_timer` ROI, if any.
    pub raw_timer_ocr: Option<String>,
    /// Parsed remaining stage timer in seconds, if recognized.
    pub parsed_timer_secs: Option<f64>,
    /// Whether Wuthering Waves' bright-white Leave / Exit Confirmation modal was detected.
    pub pause_modal_visible: bool,
    /// PNG data URL (`data:image/png;base64,...`) of the exact cropped `stage_timer` ROI.
    pub timer_crop_png_base64: String,
    /// PNG data URL (`data:image/png;base64,...`) of the preprocessed B&W timer image fed to OCR.
    pub timer_bw_png_base64: String,
}

/// Visual & OCR Echo panel diagnostic snapshot returned by [`test_echo_capture_diagnostics`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoCaptureDiagnosticsResult {
    /// Active capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// Active HUD calibration profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Captured full frame width in pixels.
    pub frame_width: u32,
    /// Captured full frame height in pixels.
    pub frame_height: u32,
    /// Mean Rec.709 frame luminance across `[0.0..=255.0]` (values `< 3.0` indicate a black frame).
    pub mean_brightness: f64,
    /// `true` when `mean_brightness < 3.0` (e.g., DX12 exclusive fullscreen or blocked capture).
    pub is_likely_black_frame: bool,
    /// Active normalized ROI used to crop the Echo details panel.
    pub echo_roi: NormalizedRect,
    /// PNG data URL (`data:image/png;base64,...`) of the exact cropped `echo_details_panel` ROI.
    pub echo_crop_png_base64: String,
    /// PNG data URL (`data:image/png;base64,...`) of the `preprocess_dark_panel_for_ocr` output.
    pub echo_preprocessed_png_base64: String,
    /// Raw OCR text produced during Echo panel analysis, if available.
    pub raw_ocr_text: Option<String>,
    /// Parsed Echo card from dual-pass Echo OCR, if OCR succeeded.
    pub parsed_card: Option<ParsedDiscordCard>,
}

const ECHO_DIAG_PREVIEW_MAX_DIM: u32 = 480;

fn compute_frame_mean_brightness(frame: &Frame) -> f64 {
    let pixel_count = u64::from(frame.width()) * u64::from(frame.height());
    if pixel_count == 0 {
        return 0.0;
    }

    let mut sum = 0.0f64;
    for px in frame.rgba().as_chunks::<4>().0 {
        sum += 0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2]);
    }
    (sum / pixel_count as f64).clamp(0.0, 255.0)
}

fn encode_rgba_to_png_data_url(width: u32, height: u32, rgba: &[u8]) -> Result<String, IpcError> {
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|err| {
            IpcError::new(
                "IMAGE_ENCODE_FAILED",
                format!("failed to encode diagnostic PNG ({width}x{height}): {err}"),
            )
        })?;
    Ok(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png_bytes)
    ))
}

fn encode_rgba_preview_png_data_url(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_dim: u32,
) -> Result<String, IpcError> {
    if width <= max_dim && height <= max_dim {
        return encode_rgba_to_png_data_url(width, height, rgba);
    }

    let img = RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or_else(|| {
        IpcError::new(
            "IMAGE_ENCODE_FAILED",
            format!("invalid RGBA buffer size for preview ({width}x{height})"),
        )
    })?;
    let longest = f64::from(width.max(height));
    let scale = f64::from(max_dim) / longest;
    let target_w = ((f64::from(width) * scale).round() as u32).max(1);
    let target_h = ((f64::from(height) * scale).round() as u32).max(1);
    let resized = resize(&img, target_w, target_h, FilterType::Triangle);
    encode_rgba_to_png_data_url(target_w, target_h, resized.as_raw())
}

/// Pure testable implementation of 1-click visual & OCR capture diagnostics.
pub fn test_capture_diagnostics_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
) -> Result<CaptureDiagnosticsResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let profile = resolved_hud_profile(settings);
    let mean_brightness = compute_frame_mean_brightness(&frame);
    let is_likely_black_frame = mean_brightness < 3.0;
    let pause_modal_visible = detect_pause_modal(&frame, profile.pause_modal);
    let (sample, raw_timer_ocr) = extract_telemetry_sample_with_debug(&frame, &profile, ocr);

    let (crop_w, crop_h, crop_rgba) = crop_roi_rgba(&frame, profile.stage_timer)?;
    let timer_crop_png_base64 = encode_rgba_to_png_data_url(crop_w, crop_h, &crop_rgba)?;

    let bw_frame = threshold_hud_timer_to_bw_padded(
        crop_w,
        crop_h,
        &crop_rgba,
        185,
        55,
        24,
        frame.timestamp_ms,
    )?;
    let timer_bw_png_base64 =
        encode_rgba_to_png_data_url(bw_frame.width(), bw_frame.height(), bw_frame.rgba())?;

    Ok(CaptureDiagnosticsResult {
        capture_target: settings.capture_target.clone(),
        hud_profile: settings.hud_profile.clone(),
        frame_width: frame.width(),
        frame_height: frame.height(),
        mean_brightness,
        is_likely_black_frame,
        timer_roi: profile.stage_timer,
        raw_timer_ocr,
        parsed_timer_secs: sample.timer_remaining_secs,
        pause_modal_visible,
        timer_crop_png_base64,
        timer_bw_png_base64,
    })
}

/// Captures a single frame using the persisted capture target and HUD profile and returns
/// frame brightness, timer OCR readout, and PNG previews of the `stage_timer` crop and B&W filter.
pub fn test_capture_diagnostics_impl(state: &AppState) -> Result<CaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_capture_diagnostics_with_sources(frame_source.as_mut(), ocr.as_deref(), &settings)
}

/// Tauri command wrapper running 1-click visual & OCR capture diagnostics.
#[tauri::command]
pub fn test_capture_diagnostics(
    state: State<'_, AppState>,
) -> Result<CaptureDiagnosticsResult, IpcError> {
    test_capture_diagnostics_impl(state.inner())
}

fn score_parsed_echo_card(card: &ParsedDiscordCard) -> isize {
    let total_substats: usize = card.echoes.iter().map(|echo| echo.substats.len()).sum();
    let positive = card
        .echoes
        .len()
        .saturating_mul(100)
        .saturating_add(total_substats.saturating_mul(10));
    let positive_i = isize::try_from(positive).unwrap_or(isize::MAX);
    let warnings_i = isize::try_from(card.warnings.len()).unwrap_or(isize::MAX);
    positive_i.saturating_sub(warnings_i)
}

/// Runs dual-pass Echo panel OCR using a precomputed dark-on-white preprocessed [`Frame`]
/// (Pass 1: preprocessed panel; Pass 2: raw RGBA crop when Pass 1 produced 0 echoes, `< 5`
/// substats on the first echo, or any warnings) and returns the higher-scoring parsed card.
fn scan_echo_panel_dual_pass_with_preprocessed(
    w: u32,
    h: u32,
    rgba: &[u8],
    preprocessed: &Frame,
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let pass1_ocr = ocr.read_text(preprocessed);
    let pass1_parsed = match &pass1_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text)),
        Err(_) => None,
    };

    if let Some(Ok(card1)) = &pass1_parsed {
        let is_complete_pass1 = !card1.echoes.is_empty()
            && card1.echoes[0].substats.len() >= 5
            && card1.warnings.is_empty();
        if is_complete_pass1 {
            return Ok(card1.clone());
        }
    }

    let raw_crop = Frame::try_new(timestamp_ms, w, h, rgba.to_vec())?;
    let pass2_ocr = ocr.read_text(&raw_crop);
    let pass2_parsed = match &pass2_ocr {
        Ok(text) => Some(parse_discord_card_ocr(text)),
        Err(_) => None,
    };

    match (pass1_parsed, pass2_parsed) {
        (Some(Ok(c1)), Some(Ok(c2))) => {
            if score_parsed_echo_card(&c1) >= score_parsed_echo_card(&c2) {
                Ok(c1)
            } else {
                Ok(c2)
            }
        }
        (Some(Ok(c1)), _) => Ok(c1),
        (_, Some(Ok(c2))) => Ok(c2),
        (Some(Err(parse_err)), _) => Err(IpcError::from(parse_err)),
        (_, Some(Err(parse_err))) => Err(IpcError::from(parse_err)),
        (None, None) => match pass1_ocr {
            Err(ocr_err) => Err(IpcError::from(ocr_err)),
            Ok(_) => match pass2_ocr {
                Err(ocr_err) => Err(IpcError::from(ocr_err)),
                Ok(_) => Err(IpcError::new(
                    "OCR_FAILED",
                    "echo panel OCR returned no readable text",
                )),
            },
        },
    }
}

/// Runs dual-pass Echo panel OCR (Pass 1: dark-on-white contrast-inverted panel; Pass 2: raw RGBA
/// crop when Pass 1 produced 0 echoes, `< 5` substats on the first echo, or any warnings) and
/// returns the higher-scoring parsed card.
fn scan_echo_panel_dual_pass(
    w: u32,
    h: u32,
    rgba: &[u8],
    timestamp_ms: u64,
    ocr: &dyn OcrEngine,
) -> Result<ParsedDiscordCard, IpcError> {
    let preprocessed = preprocess_dark_panel_for_ocr(w, h, rgba, 16, timestamp_ms)?;
    scan_echo_panel_dual_pass_with_preprocessed(w, h, rgba, &preprocessed, timestamp_ms, ocr)
}

/// Pure testable implementation of 1-click visual & OCR Echo panel capture diagnostics.
pub fn test_echo_capture_diagnostics_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: Option<&dyn OcrEngine>,
    settings: &CaptureSettings,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let profile = resolved_hud_profile(settings);
    let echo_roi = profile.echo_details_panel;
    let mean_brightness = compute_frame_mean_brightness(&frame);
    let is_likely_black_frame = mean_brightness < 3.0;

    let (crop_w, crop_h, crop_rgba) = crop_roi_rgba(&frame, echo_roi)?;
    let preprocessed =
        preprocess_dark_panel_for_ocr(crop_w, crop_h, &crop_rgba, 16, frame.timestamp_ms)?;

    let echo_crop_png_base64 =
        encode_rgba_preview_png_data_url(crop_w, crop_h, &crop_rgba, ECHO_DIAG_PREVIEW_MAX_DIM)?;
    let echo_preprocessed_png_base64 = encode_rgba_preview_png_data_url(
        preprocessed.width(),
        preprocessed.height(),
        preprocessed.rgba(),
        ECHO_DIAG_PREVIEW_MAX_DIM,
    )?;

    let (raw_ocr_text, parsed_card) = match ocr {
        Some(engine) => match scan_echo_panel_dual_pass_with_preprocessed(
            crop_w,
            crop_h,
            &crop_rgba,
            &preprocessed,
            frame.timestamp_ms,
            engine,
        ) {
            Ok(card) => {
                let raw = card
                    .raw_ocr_text
                    .clone()
                    .filter(|text| !text.trim().is_empty());
                (raw, Some(card))
            }
            Err(_) => (None, None),
        },
        None => (None, None),
    };

    Ok(EchoCaptureDiagnosticsResult {
        capture_target: settings.capture_target.clone(),
        hud_profile: settings.hud_profile.clone(),
        frame_width: frame.width(),
        frame_height: frame.height(),
        mean_brightness,
        is_likely_black_frame,
        echo_roi,
        echo_crop_png_base64,
        echo_preprocessed_png_base64,
        raw_ocr_text,
        parsed_card,
    })
}

/// Captures a single frame using the persisted capture settings and returns brightness,
/// Echo ROI crop/preprocessed PNG previews, raw OCR text, and parsed Echo card.
pub fn test_echo_capture_diagnostics_impl(
    state: &AppState,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_echo_capture_diagnostics_with_sources(frame_source.as_mut(), ocr.as_deref(), &settings)
}

/// Tauri command wrapper running 1-click visual & OCR Echo capture diagnostics.
#[tauri::command]
pub fn test_echo_capture_diagnostics(
    state: State<'_, AppState>,
) -> Result<EchoCaptureDiagnosticsResult, IpcError> {
    test_echo_capture_diagnostics_impl(state.inner())
}

/// Pure testable helper capturing one frame, cropping the Echo details panel ROI, running dual-pass
/// OCR (dark-on-white preprocessed + raw RGBA fallback), and parsing the Echo card.
pub fn scan_screen_echo_with_sources(
    frame_source: &mut dyn FrameSource,
    ocr: &dyn OcrEngine,
    profile: &HudCalibrationProfile,
) -> Result<ParsedDiscordCard, IpcError> {
    let frame = frame_source.next_frame()?.ok_or_else(|| {
        IpcError::from(CaptureError::Unavailable(
            "no screen frame available from capture source".to_string(),
        ))
    })?;

    let (w, h, rgba) = crop_roi_rgba(&frame, profile.echo_details_panel)?;
    scan_echo_panel_dual_pass(w, h, &rgba, frame.timestamp_ms, ocr)
}

/// Captures a single screen frame using the persisted capture target and HUD profile
/// and parses the Echo details panel.
pub fn scan_screen_echo_once_impl(state: &AppState) -> Result<ParsedDiscordCard, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine()?;
    let profile = resolved_hud_profile(&settings);
    scan_screen_echo_with_sources(frame_source.as_mut(), ocr.as_ref(), &profile)
}

/// Tauri command wrapper capturing and parsing the currently visible Echo details panel once.
#[tauri::command]
pub fn scan_screen_echo_once(state: State<'_, AppState>) -> Result<ParsedDiscordCard, IpcError> {
    scan_screen_echo_once_impl(state.inner())
}

fn echo_dedup_signature(echo: &Echo) -> String {
    let main_scaled = (echo.main_stat_value * 10_000.0).round() as i64;
    let substats_sig: Vec<(String, i64)> = echo
        .substats
        .iter()
        .map(|s| (format!("{:?}", s.kind), (s.value * 10_000.0).round() as i64))
        .collect();
    format!(
        "{}|{:?}|{}|{:?}|{}|{:?}",
        echo.name.trim().to_ascii_lowercase(),
        echo.cost,
        echo.sonata_set.trim().to_ascii_lowercase(),
        echo.main_stat_kind,
        main_scaled,
        substats_sig
    )
}

/// Starts a passive 4 Hz watch-and-scan worker monitoring the Echo details panel ROI.
///
/// Whenever `detect_frame_change(prev, curr, roi) > 0.04` followed by 1 stabilization tick,
/// runs OCR and emits `"scanner://echo-detected"` to `"dashboard"` for unseen Echoes.
#[tauri::command]
pub fn start_watch_and_scan_echoes(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<bool, IpcError> {
    let capture_settings = state.load_capture_settings().unwrap_or_default();
    let echo_roi = resolved_hud_profile(&capture_settings).echo_details_panel;

    let Some(stop_flag) = state.try_reserve_scanner_stop()? else {
        return Ok(false);
    };

    let mut frame_source =
        match default_frame_source_for_target(Some(capture_settings.capture_target.as_str())) {
            Ok(source) => source,
            Err(err) => {
                state.release_scanner_stop(&stop_flag);
                return Err(IpcError::from(err));
            }
        };
    let ocr = match default_ocr_engine() {
        Ok(engine) => engine,
        Err(err) => {
            state.release_scanner_stop(&stop_flag);
            return Err(IpcError::from(err));
        }
    };

    let worker_stop = Arc::clone(&stop_flag);
    let worker_app = app.clone();

    let join_handle = match thread::Builder::new()
        .name("wuwa-watch-scan-echoes".to_string())
        .spawn(move || {
            let roi = echo_roi;
            let mut prev_frame: Option<Frame> = None;
            let mut pending_stable_scan = false;
            let mut seen_signatures: HashSet<String> = HashSet::new();

            while !worker_stop.load(Ordering::Relaxed) {
                if let Ok(Some(curr_frame)) = frame_source.next_frame() {
                    if let Some(ref prev) = prev_frame {
                        if let Ok(change) = detect_frame_change(prev, &curr_frame, roi) {
                            if change > WATCH_SCAN_CHANGE_THRESHOLD {
                                pending_stable_scan = true;
                            } else if pending_stable_scan {
                                pending_stable_scan = false;
                                if let Ok((w, h, rgba)) = crop_roi_rgba(&curr_frame, roi) {
                                    if let Ok(mut parsed) = scan_echo_panel_dual_pass(
                                        w,
                                        h,
                                        &rgba,
                                        curr_frame.timestamp_ms,
                                        ocr.as_ref(),
                                    ) {
                                        parsed.echoes.retain(|echo| {
                                            seen_signatures.insert(echo_dedup_signature(echo))
                                        });
                                        if !parsed.echoes.is_empty() {
                                            let _ = worker_app.emit_to(
                                                "dashboard",
                                                "scanner://echo-detected",
                                                &parsed,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        pending_stable_scan = true;
                    }
                    prev_frame = Some(curr_frame);
                }

                thread::sleep(WATCH_SCAN_POLL_INTERVAL);
            }
        }) {
        Ok(handle) => handle,
        Err(err) => {
            state.release_scanner_stop(&stop_flag);
            return Err(IpcError::new(
                "WORKER_SPAWN_FAILED",
                format!("failed to spawn watch-and-scan echo worker thread: {err}"),
            ));
        }
    };

    state.attach_scanner_worker(&stop_flag, join_handle)?;
    Ok(true)
}

/// Stops the passive watch-and-scan Echo background thread if running.
#[tauri::command]
pub fn stop_watch_and_scan_echoes(state: State<'_, AppState>) -> Result<bool, IpcError> {
    state.stop_scanner_worker()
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
    use wuwa_domain::stats::ActiveBuffs;

    use super::*;
    use crate::state::hud_calibration_for_profile;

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
        assert_eq!(
            IpcError::from(DomainError::InvalidEchoConstraint("3p + 3p".to_string())).code,
            "INVALID_ECHO_CONSTRAINT"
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
            weapon_rank: 1,
            updated_at: "2026-11-28T12:00:00.000Z".to_string(),
        };
        upsert_resonator_build_impl(&state, &build).expect("insert build");

        build.sequence_node = 2;
        build.weapon_rank = 3;
        upsert_resonator_build_impl(&state, &build).expect("update build");

        let builds = list_resonator_builds_impl(&state).expect("list builds");
        assert_eq!(builds, vec![build.clone()]);

        assert!(delete_resonator_build_impl(&state, "build-jinhsi").expect("delete build"));
        assert!(
            !delete_resonator_build_impl(&state, "build-jinhsi").expect("delete missing build")
        );
        assert!(list_resonator_builds_impl(&state)
            .expect("list builds after delete")
            .is_empty());

        let invalid_build = SavedResonatorBuild {
            level: 0,
            ..build
        };
        let err = upsert_resonator_build_impl(&state, &invalid_build)
            .expect_err("level 0 build must fail");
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
        assert!(result.option_a.best_loadout.echo_ids.contains(&"jue-cd".to_string()));
        assert!(result.option_b.best_loadout.echo_ids.contains(&"jue-cr".to_string()));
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
            weapon_rank: 1,
            updated_at: "2026-11-28T12:00:00.000Z".to_string(),
        };
        upsert_resonator_build_impl(&state, &build).expect("upsert build");

        let exported_json = export_inventory_json_impl(&state).expect("export snapshot");
        assert!(exported_json.contains("\"schema_version\": 1"));
        assert!(exported_json.contains("\"imp-1\""));
        assert!(exported_json.contains("\"build-1\""));

        let fresh_state = test_state();
        let reimport = import_echoes_json_impl(&fresh_state, &exported_json)
            .expect("reimport exported snapshot");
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

        let missing_err =
            run_demo_telemetry_simulation_impl(&state, Some("nonexistent_floor"), None)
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
        assert_eq!(legacy_report.verdict, DiagnosticVerdict::SkillIssueClearable);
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
        let png_bytes = include_bytes!("../icons/icon.png");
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

        let parsed = scan_screen_echo_with_sources(&mut source, &ocr, &profile)
            .expect("screen echo scan");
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
    fn live_telemetry_processor_auto_mode_drives_start_pause_resume_reset_and_complete() {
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

        // Timer decrements -> Started & ACTIVE!
        let f1 = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(2_000)
            .boss_hp_pct(100.0)
            .active_slot(1)
            .build()
            .expect("f1");
        let s1 = proc.ingest_frame(&f1, &profile, Some(&StubOcrEngine::fixed("04:59:50")));
        assert_eq!(s1.snapshot.status, "ACTIVE");
        assert_eq!(proc.samples.len(), 1);

        // Combat progresses for 5s -> HP drops to 80%.
        let f2 = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(7_000)
            .boss_hp_pct(80.0)
            .active_slot(1)
            .build()
            .expect("f2");
        let s2 = proc.ingest_frame(&f2, &profile, Some(&StubOcrEngine::fixed("04:54:50")));
        assert_eq!(s2.snapshot.status, "ACTIVE");
        assert!((s2.snapshot.elapsed_secs - 5.0).abs() < 1e-6);

        // White Leave/Exit modal appears -> PAUSED, inputs ignored!
        let f_pause = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(8_000)
            .boss_hp_pct(80.0)
            .active_slot(1)
            .fill_rect(profile.pause_modal, [245, 245, 245, 255])
            .build()
            .expect("f_pause");
        let s_pause = proc.ingest_frame(&f_pause, &profile, Some(&StubOcrEngine::fixed("04:54:50")));
        assert_eq!(s_pause.snapshot.status, "PAUSED");
        proc.ingest_inputs(vec![InputEvent {
            timestamp_ms: 12_000,
            action: CombatAction::Echo,
        }]);
        assert!(proc.inputs.is_empty());

        // Resumes at 18_000 (10s pause excised!) -> active timestamp is 8_000 (elapsed 6s, not 16s!).
        let f_resume = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(18_000)
            .boss_hp_pct(75.0)
            .active_slot(1)
            .build()
            .expect("f_resume");
        let s_resume =
            proc.ingest_frame(&f_resume, &profile, Some(&StubOcrEngine::fixed("04:53:50")));
        assert_eq!(s_resume.snapshot.status, "ACTIVE");
        assert!((s_resume.snapshot.elapsed_secs - 6.0).abs() < 1e-6);

        // Reset detected when timer jumps back up 04:53:50 -> 05:00:00 -> emits previous attempt & WAITING!
        let f_reset = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(20_000)
            .boss_hp_pct(100.0)
            .active_slot(1)
            .build()
            .expect("f_reset");
        let s_reset =
            proc.ingest_frame(&f_reset, &profile, Some(&StubOcrEngine::fixed("05:00:00")));
        assert_eq!(s_reset.snapshot.status, "WAITING");
        let (prev_samples, _) = s_reset
            .completed_attempt
            .expect("previous attempt must be emitted on reset");
        assert_eq!(prev_samples.len(), 3);
        assert!(proc.samples.is_empty());
    }

    #[test]
    fn live_telemetry_processor_manual_mode_honors_pause_modal_and_excises_pause_duration() {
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
        };
        let mut proc = LiveTelemetryProcessor::new(meta);

        let f0 = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(1_000)
            .boss_hp_pct(100.0)
            .active_slot(1)
            .build()
            .expect("f0");
        assert_eq!(proc.ingest_frame(&f0, &profile, None).snapshot.status, "ACTIVE");

        let f_modal = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(3_000)
            .fill_rect(profile.pause_modal, [242, 244, 246, 255])
            .build()
            .expect("f_modal");
        assert_eq!(
            proc.ingest_frame(&f_modal, &profile, None).snapshot.status,
            "PAUSED"
        );
        proc.ingest_inputs(vec![InputEvent {
            timestamp_ms: 5_000,
            action: CombatAction::Skill,
        }]);
        assert!(proc.inputs.is_empty());

        // Modal closes at 13_000 => 10_000ms paused excised => active ts 3_000 (elapsed 2.0s!).
        let f_after = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(13_000)
            .boss_hp_pct(90.0)
            .active_slot(1)
            .build()
            .expect("f_after");
        let after = proc.ingest_frame(&f_after, &profile, None);
        assert_eq!(after.snapshot.status, "ACTIVE");
        assert!((after.snapshot.elapsed_secs - 2.0).abs() < 1e-6);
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
        };
        let saved = update_capture_settings_impl(&state, custom).expect("save valid settings");
        assert_eq!(saved.capture_target, "window:4242");
        assert_eq!(saved.hud_profile, "21:9");
        assert_eq!(saved.hotkeys.toggle_run, "Ctrl+Shift+F7");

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
        let err = update_capture_settings_impl(&state, bad_shortcut)
            .expect_err("invalid shortcut must fail");
        assert_eq!(err.code, "INVALID_SHORTCUT");

        // Empty shortcut rejected
        let empty_shortcut = CaptureSettings {
            hotkeys: HotkeyConfig {
                scan_echo: "   ".to_string(),
                ..saved.hotkeys.clone()
            },
            ..saved.clone()
        };
        let err = update_capture_settings_impl(&state, empty_shortcut)
            .expect_err("blank shortcut must fail");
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
            sample_echo("p1", "Reminiscence: Fenrico", EchoCost::Cost4, "Dream of the Lost", 0.095, 0.190),
            sample_echo("p2", "Nightmare: Tambourinist", EchoCost::Cost3, "Dream of the Lost", 0.084, 0.168),
            sample_echo("p3", "Nightmare: Havoc Warrior", EchoCost::Cost1, "Dream of the Lost", 0.084, 0.168),
            sample_echo("s1", "Tambourinist", EchoCost::Cost3, "Sun-sinking Eclipse", 0.084, 0.168),
            sample_echo("s2", "Havoc Dreadmane", EchoCost::Cost1, "Sun-sinking Eclipse", 0.084, 0.168),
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
            },
            desired_substats: vec![SubstatKind::CritRate, SubstatKind::CritDmg],
        };

        let opt_res =
            optimize_echo_loadout_impl(&state, &opt_req).expect("3p+2p optimize should succeed");
        assert_eq!(opt_res.loadouts.len(), 1);
        assert_eq!(opt_res.loadouts[0].echo_ids.len(), 5);

        let equipped_count =
            equip_echo_loadout_impl(&state, "phrolova", &opt_res.loadouts[0].echo_ids)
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
            opacity: 0.72,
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
        for bad_opacity in [0.44, 0.0, -0.5, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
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
            weapon_rank: 1,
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
            },
        };
        update_capture_settings_impl(&source_state, capture.clone()).expect("seed capture");
        let overlay = OverlaySettings {
            opacity: 0.78,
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
        let saved_toa = upsert_custom_stage_buff_impl(&state, toa_preset)
            .expect("upsert ToA stage buff preset");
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
        upsert_custom_stage_buff_impl(&state, whiwa_preset.clone())
            .expect("upsert WhiWa token preset");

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
    fn evaluate_team_rotation_and_compare_weapons_return_active_passives_and_default_enabled_over_ipc(
    ) {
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
        assert_eq!(member_passives.sonata_bonuses[0].set_name, "Celestial Light");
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
        assert!(hazard_f1_slot.resistant_elements.contains(&Element::Spectro));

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
        let bright_frame = SyntheticHudBuilder::new(640, 360, profile.clone())
            .timestamp_ms(1_500)
            .background([60, 70, 90, 255])
            .boss_hp_pct(80.0)
            .build()
            .expect("bright frame");
        let black_frame = Frame::try_new(2_000, 640, 360, vec![0u8; 640 * 360 * 4])
            .expect("black frame");

        let mut source = MemoryFrameSource::new([bright_frame, black_frame]);
        let ocr = StubOcrEngine::fixed("04:52:03");

        let custom_timer_roi = NormalizedRect {
            x: 0.42,
            y: 0.09,
            w: 0.15,
            h: 0.07,
        };
        let settings_ok = CaptureSettings {
            capture_target: "auto".to_string(),
            hud_profile: "16:9".to_string(),
            roi_overrides: RoiOverrides {
                stage_timer: Some(custom_timer_roi),
                echo_details_panel: None,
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
        let valid = CaptureSettings {
            roi_overrides: RoiOverrides {
                stage_timer: Some(timer_override),
                echo_details_panel: Some(echo_override),
            },
            ..CaptureSettings::default()
        };
        let saved = update_capture_settings_impl(&state, valid).expect("save valid roi overrides");
        assert_eq!(saved.roi_overrides.stage_timer, Some(timer_override));
        assert_eq!(saved.roi_overrides.echo_details_panel, Some(echo_override));

        let reloaded = get_capture_settings_impl(&state).expect("reload roi overrides");
        assert_eq!(reloaded, saved);
        let resolved = resolved_hud_profile(&reloaded);
        assert_eq!(resolved.stage_timer, timer_override);
        assert_eq!(resolved.echo_details_panel, echo_override);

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
                    echo_details_panel: None,
                },
                ..CaptureSettings::default()
            };
            let err = update_capture_settings_impl(&state, bad_timer)
                .expect_err("invalid stage_timer override must fail");
            assert_eq!(err.code, "INVALID_INPUT");

            let bad_echo = CaptureSettings {
                roi_overrides: RoiOverrides {
                    stage_timer: None,
                    echo_details_panel: Some(bad_rect),
                },
                ..CaptureSettings::default()
            };
            let err = update_capture_settings_impl(&state, bad_echo)
                .expect_err("invalid echo_details_panel override must fail");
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
        let black_frame = Frame::try_new(4_000, 640, 360, vec![0u8; 640 * 360 * 4])
            .expect("black frame");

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
            },
            ..CaptureSettings::default()
        };

        let diag_ok =
            test_echo_capture_diagnostics_with_sources(&mut source, Some(&ocr), &settings_ok)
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
        let diag_black =
            test_echo_capture_diagnostics_with_sources(&mut source, None, &settings_black)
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
        use wuwa_domain::echo::{SubstatRoll, TuningAdviceVerdict};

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
        })
        .expect_err("duplicate substats must return IpcError");
        assert_eq!(err.code, "DUPLICATE_SUBSTAT");
    }

    #[test]
    fn optimize_team_echoes_and_equip_team_loadouts_roundtrip_conflict_free() {
        use wuwa_domain::echo::{EchoCost, MainStatKind, SubstatRoll};

        let state = test_state();

        let seed_echo = |id: &str, name: &str, cost: EchoCost, main_stat: MainStatKind, val: f64, cr: f64, locked: Option<&str>| Echo {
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
        };

        let echoes = vec![
            seed_echo("te-1", "Jue", EchoCost::Cost4, MainStatKind::CritRate, 0.22, 0.105, Some("zhezhi")),
            seed_echo("te-2", "Mourning Aix", EchoCost::Cost4, MainStatKind::CritDmg, 0.44, 0.084, None),
            seed_echo("te-3", "Lightcrusher", EchoCost::Cost3, MainStatKind::ElementalDmg(Element::Spectro), 0.30, 0.075, None),
            seed_echo("te-4", "Rocksteady Guardian", EchoCost::Cost3, MainStatKind::ElementalDmg(Element::Glacio), 0.30, 0.063, None),
            seed_echo("te-ext", "Dreamless", EchoCost::Cost4, MainStatKind::CritRate, 0.22, 0.105, Some("changli")),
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
}
