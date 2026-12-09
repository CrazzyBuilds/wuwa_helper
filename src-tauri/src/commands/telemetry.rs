//! Live 0-Touch telemetry worker, combat run history & diagnostics, demo simulation, and capture diagnostics commands.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wuwa_capture::platform::{
    default_frame_source_for_target, default_input_source_for_layout, default_ocr_engine,
};
use wuwa_capture::ports::{CaptureError, Frame, FrameSource, OcrEngine};
use wuwa_capture::replay::{MemoryFrameSource, StubOcrEngine, SyntheticHudBuilder};
use wuwa_capture::roi::{
    crop_roi_rgba, detect_active_slot, detect_forte_bonus_nodes, detect_pause_modal,
    detect_resonance_chain_sequence, extract_forte_screen_with_ocr, extract_stage_timer_with_debug,
    extract_telemetry_sample, extract_telemetry_sample_for_mode, extract_whiwa_score_for_mode,
    measure_boss_hp_pct, measure_concerto_pct, threshold_hud_timer_to_bw_padded,
    threshold_whiwa_score_to_bw_padded, ForteScreenDetection, HudCalibrationProfile,
    NormalizedRect,
};
use wuwa_data::storage::CombatRunRecord;
use wuwa_domain::telemetry::{
    analyze_combat_run, AutoRunController, AutoRunPhase, AutoRunTransition, CombatAction,
    DiagnosticVerdict, EndgameMode, ExecutionFinding, FrameTelemetrySample, InputActionSummary,
    InputEvent, KeyboardLayout, LiveOverlayConfig, LiveOverlaySnapshot, LiveOverlayTracker,
    RunAnalysisInput, RunDiagnosticReport,
};

use super::echoes::{test_echo_capture_diagnostics_with_dataset, EchoCaptureDiagnosticsResult};
use super::roster::{test_roster_capture_diagnostics_with_sources, RosterCaptureDiagnosticsResult};
use super::{
    compute_frame_mean_brightness, decode_base64_image_bytes, encode_rgba_to_png_data_url,
    DashboardCaptureExclusionGuard, DEFAULT_TARGET_ROTATION_SECS, MAX_IMAGE_BYTES,
};
use crate::error::IpcError;
use crate::state::{resolved_hud_profile, AppState, CaptureSettings, CollectedLiveTelemetry};

static RUN_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

const LIVE_INPUT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LIVE_FRAME_POLL_INTERVAL: Duration = Duration::from_millis(100);
const MAX_COMBAT_RUN_NOTE_CHARS: usize = 280;
const MAX_IN_MEMORY_SAMPLES: usize = 18_000;
const MAX_IN_MEMORY_INPUTS: usize = 100_000;
const BOSS_HP_MEDIAN_WINDOW: usize = 3;
const BOSS_HP_UPWARD_CONFIRM_STREAK: u8 = 4;
const BOSS_HP_MAX_SINGLE_STEP_DROP_PCT: f64 = 25.0;
const MIN_AUTO_RUN_REPORT_DURATION_SECS: f64 = 2.0;
pub(crate) const MAX_RECORDED_FRAMES: usize = 300;
pub(crate) const RECORDING_FRAME_INTERVAL_MS: u64 = 500;
const RECORDING_JPEG_QUALITY: u8 = 75;
const RECORDING_FPS: u32 = 2;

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
    /// When `true`, records sampled 2 fps JPEG frames + `inputs.json` into a replayable bundle
    /// under `<app_data_dir>/recordings/run_<unix_ms>_<toa|whiwa>/` upon run completion or stop.
    #[serde(default)]
    pub record_debug_bundle: bool,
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
    /// Active normalized ROI used to crop the Whimpering Wastes score counter.
    #[serde(default)]
    pub whiwa_score_roi: Option<NormalizedRect>,
    /// PNG data URL (`data:image/png;base64,...`) of the raw `whiwa_score` ROI crop.
    #[serde(default)]
    pub whiwa_score_crop_png_base64: Option<String>,
    /// PNG data URL (`data:image/png;base64,...`) of the thresholded B&W `whiwa_score` crop fed to OCR.
    #[serde(default)]
    pub whiwa_score_bw_png_base64: Option<String>,
    /// Trimmed raw OCR text read from the `whiwa_score` ROI, if any.
    #[serde(default)]
    pub raw_whiwa_score_ocr: Option<String>,
    /// Parsed Whimpering Wastes integer score from `whiwa_score` ROI, if recognized.
    #[serde(default)]
    pub parsed_whiwa_score: Option<u32>,
    /// Measured Boss HP bar fill percentage (`0.0..=100.0`), if detected on the frame.
    #[serde(default)]
    pub boss_hp_pct: Option<f64>,
    /// Detected active team slot (`1..=3`), if detected on the frame.
    #[serde(default)]
    pub active_slot: Option<u8>,
    /// Measured Concerto Energy gauge percentage (`0.0..=100.0`), if detected on the frame.
    #[serde(default)]
    pub concerto_pct: Option<f64>,
    /// Detected Resonance Chain sequence (`0..=6`) when capturing the Character Resonance Chain screen.
    #[serde(default)]
    pub resonance_chain_sequence: Option<u8>,
    /// Detected 16:9 Character Forte screen skill levels and unlocked bonus nodes, if on the Forte screen.
    #[serde(default)]
    pub forte_detection: Option<ForteScreenDetection>,
}

/// Complete offline diagnostic bundle produced from a single user-supplied screenshot (`.png`/`.jpg`/`.webp`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfflineImageDiagnosticResult {
    /// Combat HUD & CV diagnostics (Timer, WhiWa Score, Boss HP, Concerto, Slot, S0–S6, Forte, previews).
    pub capture: CaptureDiagnosticsResult,
    /// Echo details panel crop, preprocessed preview, raw OCR, and parsed Echoes.
    pub echo: EchoCaptureDiagnosticsResult,
    /// Character Menu Resonator / Weapon / S0–S6 / Forte diagnostics.
    pub roster: RosterCaptureDiagnosticsResult,
    /// Whether native OS OCR was active (`true` on Windows, `false` on CV-only Linux fallback).
    pub ocr_available: bool,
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

fn parse_stored_diagnostic_report(
    record: &CombatRunRecord,
) -> Result<RunDiagnosticReport, IpcError> {
    if let Some(first) = record.events.first() {
        if let Ok(mut full_report) = serde_json::from_value::<RunDiagnosticReport>(first.clone()) {
            full_report.run_id = Some(record.id.clone());
            return Ok(full_report);
        }

        if let Some(obj) = first.as_object() {
            if obj.get("kind").and_then(serde_json::Value::as_str) == Some("diagnostic_report_v1") {
                if let Some(report_val) = obj.get("report") {
                    if let Ok(mut full_report) =
                        serde_json::from_value::<RunDiagnosticReport>(report_val.clone())
                    {
                        full_report.run_id = Some(record.id.clone());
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
                    run_id: Some(record.id.clone()),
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
                    input_summary: InputActionSummary::default(),
                    note: record.note.clone(),
                    whiwa_timeline: Vec::new(),
                    rotation_cycles: Vec::new(),
                    concerto_summary: None,
                    recording_dir: None,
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

/// Pure implementation for updating (or clearing) a user note on a persisted combat run.
pub fn update_combat_run_note_impl(
    state: &AppState,
    run_id: &str,
    note: &str,
) -> Result<bool, IpcError> {
    let trimmed_id = run_id.trim();
    if trimmed_id.is_empty() {
        return Err(IpcError::invalid_input("run_id must not be empty"));
    }

    let trimmed_note = note.trim();
    if trimmed_note.chars().count() > MAX_COMBAT_RUN_NOTE_CHARS {
        return Err(IpcError::invalid_input(format!(
            "combat run note must be <= {MAX_COMBAT_RUN_NOTE_CHARS} characters"
        )));
    }

    let repo = state.lock_repo()?;
    repo.update_combat_run_note(trimmed_id, trimmed_note)
        .map_err(IpcError::from)
}

/// Tauri command wrapper for updating a user note on a persisted combat run.
#[tauri::command(rename_all = "snake_case")]
pub fn update_combat_run_note(
    state: State<'_, AppState>,
    run_id: String,
    note: String,
) -> Result<bool, IpcError> {
    update_combat_run_note_impl(state.inner(), &run_id, &note)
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
    report: &mut RunDiagnosticReport,
) -> Result<Option<String>, IpcError> {
    if !report.duration_secs.is_finite() || report.duration_secs <= 0.0 {
        return Ok(None);
    }

    let run_id = next_run_id(prefix);
    let mut persisted_report = report.clone();
    persisted_report.run_id = Some(run_id.clone());

    let report_value = serde_json::to_value(&persisted_report).map_err(|err| {
        IpcError::new(
            "SERIALIZATION_ERROR",
            format!("failed to serialize RunDiagnosticReport: {err}"),
        )
    })?;
    let events = vec![report_value];

    let record = CombatRunRecord {
        id: run_id.clone(),
        mode: endgame_mode_label(report.mode).to_string(),
        floor_id,
        team_id,
        duration_secs: report.duration_secs,
        boss_hp_remaining_pct: report.boss_hp_remaining_pct,
        observed_dps: report.observed_dps,
        theoretical_dps: report.theoretical_team_dps,
        required_dps: report.required_dps,
        events,
        note: report.note.clone(),
        created_at: String::new(),
    };

    let repo = state.lock_repo()?;
    repo.insert_combat_run(&record).map_err(IpcError::from)?;
    report.run_id = Some(run_id.clone());
    Ok(Some(run_id))
}

/// Runs a 30-second synthetic ToA telemetry simulation through the full CV ROI extraction,
/// `LiveOverlayTracker`, and `analyze_combat_run` pipeline, persists the run in SQLite,
/// and returns both the diagnostic report and final live overlay snapshot.
fn run_demo_telemetry_simulation_with_snapshot(
    state: &AppState,
    floor_id: Option<&str>,
    theoretical_team_dps: Option<f64>,
) -> Result<(RunDiagnosticReport, LiveOverlaySnapshot), IpcError> {
    let (active_floors, _) = state.active_toa_floors()?;
    let floor = match floor_id {
        Some(id) if !id.trim().is_empty() => {
            let trimmed = id.trim();
            active_floors
                .iter()
                .find(|entry| entry.id == trimmed)
                .cloned()
                .ok_or_else(|| {
                    IpcError::new("NOT_FOUND", format!("toa_floor '{trimmed}' not found"))
                })?
        }
        _ => active_floors
            .iter()
            .find(|entry| entry.id == "toa_v1_hazard_f1")
            .or_else(|| active_floors.first())
            .cloned()
            .ok_or_else(|| {
                IpcError::new(
                    "NOT_FOUND",
                    "no Tower of Adversity floors available in active dataset",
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
        mode: Some(EndgameMode::Toa),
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
        last_action: None,
        whiwa_score: None,
        timer_remaining_secs: None,
        raw_timer_ocr: None,
        concerto_pct: None,
        mode: Some(EndgameMode::Toa),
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

    let floor_name = format!(
        "{} Floor {} ({})",
        floor.tower, floor.floor, floor.boss_name
    );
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

    let mut report = analyze_combat_run(&analysis_input)?;
    let _ = persist_diagnostic_report(state, "demo", Some(floor.id.clone()), None, &mut report)?;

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
    mode: EndgameMode,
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
        last_action: None,
        whiwa_score: None,
        timer_remaining_secs,
        raw_timer_ocr,
        concerto_pct: None,
        mode: Some(mode),
    }
}

fn paused_overlay_snapshot(
    mode: EndgameMode,
    last_snapshot: Option<&LiveOverlaySnapshot>,
    confidence: f64,
    input_count: u32,
    last_action: Option<String>,
    timer_remaining_secs: Option<f64>,
    raw_timer_ocr: Option<String>,
) -> LiveOverlaySnapshot {
    if let Some(last) = last_snapshot {
        let mut paused = last.clone();
        paused.status = "PAUSED".to_string();
        paused.confidence = confidence;
        paused.input_count = input_count;
        if last_action.is_some() {
            paused.last_action = last_action;
        }
        if timer_remaining_secs.is_some() {
            paused.timer_remaining_secs = timer_remaining_secs;
        }
        paused.raw_timer_ocr = raw_timer_ocr;
        if paused.mode.is_none() {
            paused.mode = Some(mode);
        }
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
            last_action,
            whiwa_score: None,
            timer_remaining_secs,
            raw_timer_ocr,
            concerto_pct: None,
            mode: Some(mode),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct DebugRecordingMetadata {
    mode: String,
    fps: u32,
    frame_count: usize,
    input_count: usize,
    duration_secs: f64,
}

fn encode_frame_jpeg(frame: &Frame, quality: u8) -> Result<Vec<u8>, String> {
    let width = frame.width();
    let height = frame.height();
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut rgb = Vec::with_capacity(pixel_count.saturating_mul(3));
    for px in frame.rgba().as_chunks::<4>().0 {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    let mut out = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut out, quality);
    encoder
        .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|err| format!("failed to encode JPEG ({width}x{height}): {err}"))?;
    Ok(out)
}

/// Lightweight in-memory `2 fps` JPEG frame collector for 0-Touch debug recording bundles.
///
/// Encodes sampled frames (minimum `500ms` apart, capped at [`MAX_RECORDED_FRAMES`] = 300) into
/// memory with zero blocking disk I/O during combat, then flushes `frame_0001.jpg..`,
/// `inputs.json`, and `metadata.json` on completion or stop.
#[derive(Debug, Clone, Default)]
pub(crate) struct DebugRecordingCollector {
    frames: Vec<(u64, Vec<u8>)>,
    last_sampled_ts_ms: Option<u64>,
}

impl DebugRecordingCollector {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn from_recorded_frames(frames: Vec<(u64, Vec<u8>)>) -> Self {
        let last_sampled_ts_ms = frames.last().map(|(ts, _)| *ts);
        Self {
            frames,
            last_sampled_ts_ms,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub(crate) fn reset(&mut self) {
        self.frames.clear();
        self.last_sampled_ts_ms = None;
    }

    pub(crate) fn trim_after(&mut self, cutoff_ts_ms: u64) {
        self.frames.retain(|(ts, _)| *ts <= cutoff_ts_ms);
        self.last_sampled_ts_ms = self.frames.last().map(|(ts, _)| *ts);
    }

    pub(crate) fn take_for_finalize(&mut self) -> Self {
        Self {
            frames: std::mem::take(&mut self.frames),
            last_sampled_ts_ms: self.last_sampled_ts_ms.take(),
        }
    }

    pub(crate) fn into_recorded_frames(self) -> Vec<(u64, Vec<u8>)> {
        self.frames
    }

    /// Samples `frame` at max `2 fps` (`>= 500ms` interval) up to [`MAX_RECORDED_FRAMES`],
    /// encoding it directly to JPEG (quality 75) in memory.
    pub(crate) fn record_frame(&mut self, frame: &Frame, timestamp_ms: u64) -> bool {
        if self.frames.len() >= MAX_RECORDED_FRAMES {
            return false;
        }
        if let Some(last_ts) = self.last_sampled_ts_ms {
            if timestamp_ms.saturating_sub(last_ts) < RECORDING_FRAME_INTERVAL_MS {
                return false;
            }
        }
        let Ok(jpeg_bytes) = encode_frame_jpeg(frame, RECORDING_JPEG_QUALITY) else {
            return false;
        };
        self.last_sampled_ts_ms = Some(timestamp_ms);
        self.frames.push((timestamp_ms, jpeg_bytes));
        true
    }

    /// Flushes recorded JPEG frames, normalized `inputs.json`, and `metadata.json` to
    /// `<base_dir>/recordings/run_<unix_ms>_<toa|whiwa>/` and returns the created folder path.
    pub(crate) fn finalize_to_dir(
        &self,
        base_dir: &Path,
        mode: EndgameMode,
        inputs: &[InputEvent],
        duration_secs: f64,
    ) -> Result<PathBuf, String> {
        if self.frames.is_empty() {
            return Err("cannot finalize debug recording bundle with 0 frames".to_string());
        }

        let mode_slug = match mode {
            EndgameMode::Toa => "toa",
            EndgameMode::WhiWa => "whiwa",
        };
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let recordings_root = base_dir.join("recordings");
        fs::create_dir_all(&recordings_root).map_err(|err| {
            format!(
                "failed to create recordings directory '{}': {err}",
                recordings_root.display()
            )
        })?;

        let mut bundle_dir = recordings_root.join(format!("run_{unix_ms}_{mode_slug}"));
        if bundle_dir.exists() {
            let seq = RUN_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
            bundle_dir = recordings_root.join(format!("run_{unix_ms}_{seq}_{mode_slug}"));
        }
        fs::create_dir_all(&bundle_dir).map_err(|err| {
            format!(
                "failed to create recording bundle directory '{}': {err}",
                bundle_dir.display()
            )
        })?;

        for (idx, (_, jpeg)) in self.frames.iter().enumerate() {
            let frame_path = bundle_dir.join(format!("frame_{:04}.jpg", idx + 1));
            fs::write(&frame_path, jpeg).map_err(|err| {
                format!(
                    "failed to write recorded frame '{}': {err}",
                    frame_path.display()
                )
            })?;
        }

        let origin_ts_ms = self.frames.first().map_or(0, |(ts, _)| *ts);
        let normalized_inputs: Vec<InputEvent> = inputs
            .iter()
            .map(|ev| InputEvent {
                timestamp_ms: ev.timestamp_ms.saturating_sub(origin_ts_ms),
                action: ev.action,
            })
            .collect();
        let inputs_json = serde_json::to_string_pretty(&normalized_inputs)
            .map_err(|err| format!("failed to serialize inputs.json: {err}"))?;
        let inputs_path = bundle_dir.join("inputs.json");
        fs::write(&inputs_path, inputs_json)
            .map_err(|err| format!("failed to write '{}': {err}", inputs_path.display()))?;

        let metadata = DebugRecordingMetadata {
            mode: mode_slug.to_string(),
            fps: RECORDING_FPS,
            frame_count: self.frames.len(),
            input_count: normalized_inputs.len(),
            duration_secs: if duration_secs.is_finite() && duration_secs >= 0.0 {
                duration_secs
            } else {
                0.0
            },
        };
        let metadata_json = serde_json::to_string_pretty(&metadata)
            .map_err(|err| format!("failed to serialize metadata.json: {err}"))?;
        let metadata_path = bundle_dir.join("metadata.json");
        fs::write(&metadata_path, metadata_json)
            .map_err(|err| format!("failed to write '{}': {err}", metadata_path.display()))?;

        Ok(bundle_dir)
    }
}

#[derive(Debug, Clone)]
pub(super) struct LiveTelemetryRunMeta {
    pub(super) mode: EndgameMode,
    pub(super) auto_mode: bool,
    pub(super) floor_id: Option<String>,
    pub(super) floor_name: String,
    pub(super) team_id: Option<String>,
    pub(super) total_boss_hp: Option<f64>,
    pub(super) three_star_time_limit_secs: Option<u32>,
    pub(super) theoretical_team_dps: Option<f64>,
    pub(super) target_rotation_secs: f64,
    pub(super) member_names: [String; 3],
    pub(super) whiwa_target_s_score: Option<u32>,
    pub(super) record_debug_bundle: bool,
}

impl LiveTelemetryRunMeta {
    fn into_collected(
        self,
        samples: Vec<FrameTelemetrySample>,
        inputs: Vec<InputEvent>,
        recorded_frames: Vec<(u64, Vec<u8>)>,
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
            recorded_frames,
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

pub(super) struct LiveFrameStepOutput {
    pub(super) snapshot: LiveOverlaySnapshot,
    pub(super) completed_attempt: Option<(Vec<FrameTelemetrySample>, Vec<InputEvent>)>,
    pub(super) completed_recording: Option<DebugRecordingCollector>,
}

fn smooth_live_boss_hp(
    window: &mut VecDeque<f64>,
    upward_streak: &mut u8,
    last_hp: Option<f64>,
    raw_clamped: f64,
) -> f64 {
    if window.len() >= BOSS_HP_MEDIAN_WINDOW {
        let _ = window.pop_front();
    }
    window.push_back(raw_clamped);

    let Some(prev_hp) = last_hp else {
        *upward_streak = 0;
        return raw_clamped;
    };

    if raw_clamped > prev_hp + 1e-6 {
        *upward_streak = upward_streak.saturating_add(1);
        if *upward_streak >= BOSS_HP_UPWARD_CONFIRM_STREAK && window.len() >= BOSS_HP_MEDIAN_WINDOW
        {
            let mut sorted = [window[0], window[1], window[2]];
            sorted.sort_by(f64::total_cmp);
            let median = sorted[1];
            *upward_streak = 0;
            median.min(raw_clamped)
        } else {
            prev_hp
        }
    } else {
        *upward_streak = 0;
        if prev_hp - raw_clamped > BOSS_HP_MAX_SINGLE_STEP_DROP_PCT {
            if window.len() < BOSS_HP_MEDIAN_WINDOW {
                prev_hp
            } else {
                let mut sorted = [window[0], window[1], window[2]];
                sorted.sort_by(f64::total_cmp);
                sorted[1].min(prev_hp)
            }
        } else {
            raw_clamped.min(prev_hp)
        }
    }
}

/// Deterministic processor shared by the live telemetry background loop and unit tests,
/// coordinating smoothed Boss HP, mode-aware [`AutoRunController`], pause-modal detection,
/// post-fight tail trimming, and [`LiveOverlayTracker`].
pub(super) struct LiveTelemetryProcessor {
    meta: LiveTelemetryRunMeta,
    overlay_config: LiveOverlayConfig,
    tracker: LiveOverlayTracker,
    auto_controller: AutoRunController,
    boss_hp_window: VecDeque<f64>,
    boss_hp_upward_streak: u8,
    last_smoothed_boss_hp: Option<f64>,
    last_snapshot: Option<LiveOverlaySnapshot>,
    recorder: Option<DebugRecordingCollector>,
    pub(super) samples: Vec<FrameTelemetrySample>,
    pub(super) inputs: Vec<InputEvent>,
}

impl LiveTelemetryProcessor {
    pub(super) fn new(meta: LiveTelemetryRunMeta) -> Self {
        let overlay_config = LiveOverlayConfig {
            total_boss_hp: meta.total_boss_hp,
            three_star_time_limit_secs: meta.three_star_time_limit_secs,
            target_rotation_secs: meta.target_rotation_secs,
            outro_buff_duration_secs: 14.0,
            mode: Some(meta.mode),
        };
        let tracker = LiveOverlayTracker::new(overlay_config.clone());
        let recorder = meta.record_debug_bundle.then(DebugRecordingCollector::new);
        Self {
            meta,
            overlay_config,
            tracker,
            auto_controller: AutoRunController::new(),
            boss_hp_window: VecDeque::with_capacity(BOSS_HP_MEDIAN_WINDOW),
            boss_hp_upward_streak: 0,
            last_smoothed_boss_hp: None,
            last_snapshot: None,
            recorder,
            samples: Vec::new(),
            inputs: Vec::new(),
        }
    }

    fn reset_boss_hp_smoother(&mut self) {
        self.boss_hp_window.clear();
        self.boss_hp_upward_streak = 0;
        self.last_smoothed_boss_hp = None;
    }

    pub(super) fn ingest_inputs(&mut self, events: Vec<InputEvent>) {
        if self.meta.auto_mode {
            if self.auto_controller.phase() == AutoRunPhase::Running {
                for mut ev in events {
                    ev.timestamp_ms = self.auto_controller.active_timestamp_ms(ev.timestamp_ms);
                    self.tracker.ingest_input(ev);
                    if self.inputs.len() < MAX_IN_MEMORY_INPUTS {
                        self.inputs.push(ev);
                    }
                }
            }
        } else {
            // Real WuWa rule: ToA/WhiWa runs continuously without pausing even if Escape modal is open.
            for ev in events {
                self.tracker.ingest_input(ev);
                if self.inputs.len() < MAX_IN_MEMORY_INPUTS {
                    self.inputs.push(ev);
                }
            }
        }
    }

    pub(super) fn ingest_frame(
        &mut self,
        frame: &Frame,
        profile: &HudCalibrationProfile,
        ocr: Option<&dyn OcrEngine>,
    ) -> LiveFrameStepOutput {
        let is_black_frame = compute_frame_mean_brightness(frame) < 3.0;
        let pause_modal_visible = detect_pause_modal(frame, profile.pause_modal);
        let (mut sample, raw_timer_ocr) =
            extract_telemetry_sample_for_mode(frame, profile, ocr, Some(self.meta.mode));
        let safe_conf = if is_black_frame {
            0.0
        } else if sample.confidence.is_finite() {
            sample.confidence.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let sanitized_timer = sample
            .timer_remaining_secs
            .filter(|t| t.is_finite() && *t >= 0.0);
        let smoothed_boss_hp = sample.boss_hp_pct.filter(|hp| hp.is_finite()).map(|raw| {
            let clamped = raw.clamp(0.0, 100.0);
            let smoothed = smooth_live_boss_hp(
                &mut self.boss_hp_window,
                &mut self.boss_hp_upward_streak,
                self.last_smoothed_boss_hp,
                clamped,
            );
            self.last_smoothed_boss_hp = Some(smoothed);
            smoothed
        });

        if self.meta.auto_mode {
            let whiwa_hud_visible =
                self.meta.mode == EndgameMode::WhiWa && sample.whiwa_score.is_some();
            // Capture pause offset BEFORE `update_for_mode` resets `accumulated_pause_ms` on completion.
            let pause_offset_ms = frame
                .timestamp_ms
                .saturating_sub(self.auto_controller.active_timestamp_ms(frame.timestamp_ms));
            let transition = self.auto_controller.update_for_mode(
                frame.timestamp_ms,
                sample.timer_remaining_secs,
                smoothed_boss_hp,
                pause_modal_visible,
                whiwa_hud_visible,
                self.meta.mode,
            );

            match transition {
                AutoRunTransition::ResetPreviousAndWaiting | AutoRunTransition::Completed => {
                    let completed_recording = if matches!(transition, AutoRunTransition::Completed)
                    {
                        if let Some(last_raw_ts) = self.auto_controller.last_active_combat_ts_ms() {
                            let cutoff_ts = last_raw_ts.saturating_sub(pause_offset_ms);
                            self.samples.retain(|s| s.timestamp_ms <= cutoff_ts);
                            self.inputs.retain(|ev| ev.timestamp_ms <= cutoff_ts);
                            if let Some(ref mut rec) = self.recorder {
                                rec.trim_after(cutoff_ts);
                            }
                        }
                        self.recorder
                            .as_mut()
                            .map(DebugRecordingCollector::take_for_finalize)
                            .filter(|rec| !rec.is_empty())
                    } else {
                        if let Some(ref mut rec) = self.recorder {
                            rec.reset();
                        }
                        None
                    };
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
                    self.reset_boss_hp_smoother();
                    self.tracker = LiveOverlayTracker::new(self.overlay_config.clone());
                    self.last_snapshot = None;
                    LiveFrameStepOutput {
                        snapshot: waiting_overlay_snapshot(
                            self.meta.mode,
                            safe_conf,
                            0,
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt,
                        completed_recording,
                    }
                }
                AutoRunTransition::Paused => LiveFrameStepOutput {
                    snapshot: paused_overlay_snapshot(
                        self.meta.mode,
                        self.last_snapshot.as_ref(),
                        safe_conf,
                        self.tracker.input_count(),
                        self.tracker.last_action().map(str::to_owned),
                        sanitized_timer,
                        raw_timer_ocr,
                    ),
                    completed_attempt: None,
                    completed_recording: None,
                },
                AutoRunTransition::Started
                | AutoRunTransition::Resumed
                | AutoRunTransition::None => match self.auto_controller.phase() {
                    AutoRunPhase::Waiting => LiveFrameStepOutput {
                        snapshot: waiting_overlay_snapshot(
                            self.meta.mode,
                            safe_conf,
                            0,
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt: None,
                        completed_recording: None,
                    },
                    AutoRunPhase::Paused => LiveFrameStepOutput {
                        snapshot: paused_overlay_snapshot(
                            self.meta.mode,
                            self.last_snapshot.as_ref(),
                            safe_conf,
                            self.tracker.input_count(),
                            self.tracker.last_action().map(str::to_owned),
                            sanitized_timer,
                            raw_timer_ocr,
                        ),
                        completed_attempt: None,
                        completed_recording: None,
                    },
                    AutoRunPhase::Running => {
                        sample.timestamp_ms = self
                            .auto_controller
                            .active_timestamp_ms(sample.timestamp_ms);
                        if is_black_frame {
                            sample.confidence = 0.0;
                        }
                        if let Some(ref mut rec) = self.recorder {
                            rec.record_frame(frame, sample.timestamp_ms);
                        }
                        let mut snapshot = self.tracker.ingest_sample(sample.clone());
                        snapshot.raw_timer_ocr = raw_timer_ocr;
                        if self.samples.len() < MAX_IN_MEMORY_SAMPLES {
                            self.samples.push(sample);
                        }
                        self.last_snapshot = Some(snapshot.clone());
                        LiveFrameStepOutput {
                            snapshot,
                            completed_attempt: None,
                            completed_recording: None,
                        }
                    }
                },
            }
        } else {
            // User-confirmed manual combat session: never pause on Escape modal (real WuWa clock
            // keeps ticking) and prevent mob-wave / no-boss-bar frames from freezing in DEGRADED,
            // while NEVER promoting black frames (DX12 fullscreen failure) to confident samples.
            if is_black_frame {
                sample.confidence = 0.0;
            } else if !sample.confidence.is_finite() || sample.confidence < 0.5 {
                sample.confidence = 0.6;
            }
            if let Some(ref mut rec) = self.recorder {
                rec.record_frame(frame, sample.timestamp_ms);
            }
            let mut snapshot = self.tracker.ingest_sample(sample.clone());
            snapshot.raw_timer_ocr = raw_timer_ocr;
            if self.samples.len() < MAX_IN_MEMORY_SAMPLES {
                self.samples.push(sample);
            }
            self.last_snapshot = Some(snapshot.clone());
            LiveFrameStepOutput {
                snapshot,
                completed_attempt: None,
                completed_recording: None,
            }
        }
    }

    pub(super) fn into_collected(self) -> CollectedLiveTelemetry {
        let recorded_frames = self
            .recorder
            .map_or_else(Vec::new, DebugRecordingCollector::into_recorded_frames);
        self.meta
            .into_collected(self.samples, self.inputs, recorded_frames)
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

/// Starts the live 0-Touch screen capture (~10 Hz) and dedicated read-only input polling
/// (`wuwa-input-50hz` at 50 Hz) threads, streaming `"telemetry://overlay-tick"` updates to both windows.
pub fn start_live_telemetry_with_handle(
    state: &AppState,
    app: &AppHandle,
    mut request: StartLiveTelemetryRequest,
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

    if let Some(limit) = request.three_star_time_limit_secs {
        if limit == 0 {
            return Err(IpcError::new(
                "INVALID_STAT",
                "three_star_time_limit_secs must be > 0",
            ));
        }
    }
    if let Some(dps) = request.theoretical_team_dps {
        if !dps.is_finite() || dps <= 0.0 {
            return Err(IpcError::new(
                "INVALID_STAT",
                format!("theoretical_team_dps must be finite and > 0.0 (got {dps})"),
            ));
        }
    }

    // Mode hygiene: strip stale ToA floor_id and total_boss_hp when launching Whimpering Wastes.
    if request.mode == EndgameMode::WhiWa {
        request.floor_id = None;
        request.total_boss_hp = None;
    } else if let Some(hp) = request.total_boss_hp {
        if !hp.is_finite() || hp <= 0.0 {
            return Err(IpcError::new(
                "INVALID_STAT",
                format!("total_boss_hp must be finite and > 0.0 (got {hp})"),
            ));
        }
    }

    let floor_def = match request.floor_id.as_deref() {
        Some(id) if !id.trim().is_empty() => {
            let trimmed = id.trim();
            let (active_floors, _) = state.active_toa_floors()?;
            let found = active_floors
                .into_iter()
                .find(|entry| entry.id == trimmed)
                .ok_or_else(|| {
                    IpcError::new("NOT_FOUND", format!("toa_floor '{trimmed}' not found"))
                })?;
            Some(found)
        }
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
            floor_def
                .as_ref()
                .map(|f| format!("{} Floor {} ({})", f.tower, f.floor, f.boss_name))
        })
        .unwrap_or_else(|| match request.mode {
            EndgameMode::Toa => "Tower of Adversity".to_string(),
            EndgameMode::WhiWa => "Whimpering Wastes".to_string(),
        });
    let total_boss_hp = if request.mode == EndgameMode::WhiWa {
        None
    } else {
        request
            .total_boss_hp
            .or_else(|| floor_def.as_ref().map(|f| f.total_hp))
    };
    let three_star_time_limit_secs = request
        .three_star_time_limit_secs
        .or_else(|| floor_def.as_ref().map(|f| f.three_star_time_limit_secs));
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

    let (input_tx, input_rx) = mpsc::channel::<InputEvent>();
    let input_stop = Arc::clone(&stop_flag);
    let input_handle = match thread::Builder::new()
        .name("wuwa-input-50hz".to_string())
        .spawn(move || {
            let mut next_tick = Instant::now();
            while !input_stop.load(Ordering::Relaxed) {
                if let Ok(events) = input_source.poll_events() {
                    for ev in events {
                        if input_tx.send(ev).is_err() {
                            return;
                        }
                    }
                }
                next_tick += LIVE_INPUT_POLL_INTERVAL;
                let now = Instant::now();
                if let Some(remaining) = next_tick.checked_duration_since(now) {
                    thread::sleep(remaining);
                } else {
                    next_tick = now;
                }
            }
        }) {
        Ok(handle) => handle,
        Err(err) => {
            state.release_telemetry_stop(&stop_flag);
            return Err(IpcError::new(
                "WORKER_SPAWN_FAILED",
                format!("failed to spawn 50 Hz input polling thread: {err}"),
            ));
        }
    };

    let input_handle = Arc::new(Mutex::new(Some(input_handle)));
    let worker_input_handle = Arc::clone(&input_handle);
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
        record_debug_bundle: request.record_debug_bundle,
    };

    let join_handle = match thread::Builder::new()
        .name("wuwa-live-telemetry".to_string())
        .spawn(move || {
            let profile = hud_profile;
            let mut processor = LiveTelemetryProcessor::new(meta);
            let mut next_frame_tick = Instant::now();

            while !worker_stop.load(Ordering::Relaxed) {
                let mut drained = Vec::new();
                while let Ok(ev) = input_rx.try_recv() {
                    drained.push(ev);
                }
                if !drained.is_empty() {
                    processor.ingest_inputs(drained);
                }

                if let Ok(Some(frame)) = frame_source.next_frame() {
                    let step = processor.ingest_frame(&frame, &profile, ocr_engine.as_deref());

                    if let Some((attempt_samples, attempt_inputs)) = step.completed_attempt {
                        let recording_inputs = attempt_inputs.clone();
                        let analysis_input = processor
                            .meta
                            .build_analysis_input(attempt_samples, attempt_inputs);
                        if let Ok(mut report) = analyze_combat_run(&analysis_input) {
                            if report.duration_secs.is_finite()
                                && report.duration_secs >= MIN_AUTO_RUN_REPORT_DURATION_SECS
                            {
                                if let Some(app_state) = worker_app.try_state::<AppState>() {
                                    if let Some(recorder) = step.completed_recording {
                                        if let Ok(dir) = recorder.finalize_to_dir(
                                            app_state.recordings_base_dir(),
                                            report.mode,
                                            &recording_inputs,
                                            report.duration_secs,
                                        ) {
                                            report.recording_dir = Some(dir.display().to_string());
                                        }
                                    }
                                    let _ = persist_diagnostic_report(
                                        app_state.inner(),
                                        "live",
                                        processor.meta.floor_id.clone(),
                                        processor.meta.team_id.clone(),
                                        &mut report,
                                    );
                                }
                                emit_run_completed(&worker_app, &report);
                            }
                        }
                    }

                    if let Some(app_state) = worker_app.try_state::<AppState>() {
                        let _ = app_state.set_latest_overlay_snapshot(Some(step.snapshot.clone()));
                    }
                    let _ =
                        worker_app.emit_to("overlay", "telemetry://overlay-tick", &step.snapshot);
                    let _ =
                        worker_app.emit_to("dashboard", "telemetry://overlay-tick", &step.snapshot);
                }

                next_frame_tick += LIVE_FRAME_POLL_INTERVAL;
                let now = Instant::now();
                if let Some(remaining) = next_frame_tick.checked_duration_since(now) {
                    thread::sleep(remaining);
                } else {
                    next_frame_tick = now;
                }
            }

            // Ensure the dedicated 50 Hz input thread exits and joins cleanly before returning.
            worker_stop.store(true, Ordering::SeqCst);
            if let Some(handle) = worker_input_handle
                .lock()
                .ok()
                .and_then(|mut guard| guard.take())
            {
                let _ = handle.join();
            }
            let mut tail_events = Vec::new();
            while let Ok(ev) = input_rx.try_recv() {
                tail_events.push(ev);
            }
            if !tail_events.is_empty() {
                processor.ingest_inputs(tail_events);
            }

            processor.into_collected()
        }) {
        Ok(handle) => handle,
        Err(err) => {
            stop_flag.store(true, Ordering::SeqCst);
            if let Some(handle) = input_handle.lock().ok().and_then(|mut guard| guard.take()) {
                let _ = handle.join();
            }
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

/// Stops the active live telemetry worker, emits `running = false` immediately once worker
/// threads stop, analyzes the recorded run, persists it to SQLite, emits completion events,
/// and returns the resulting [`RunDiagnosticReport`].
pub fn stop_live_telemetry_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<RunDiagnosticReport>, IpcError> {
    let Some(collected) = state.stop_telemetry_worker()? else {
        return Ok(None);
    };

    let auto_mode = collected.auto_mode;
    // Always broadcast `running = false` as soon as the worker threads have stopped so the UI
    // never stays stuck in "Running" if analysis or persistence subsequently returns an error.
    emit_telemetry_status(app, false, auto_mode);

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
        let mut analyzed = analyze_combat_run(&input)?;
        if !collected.recorded_frames.is_empty()
            && analyzed.duration_secs.is_finite()
            && analyzed.duration_secs > 0.0
        {
            let recorder = DebugRecordingCollector::from_recorded_frames(collected.recorded_frames);
            if let Ok(dir) = recorder.finalize_to_dir(
                state.recordings_base_dir(),
                analyzed.mode,
                &input.inputs,
                analyzed.duration_secs,
            ) {
                analyzed.recording_dir = Some(dir.display().to_string());
            }
        }
        let _ = persist_diagnostic_report(
            state,
            "live",
            collected.floor_id,
            collected.team_id,
            &mut analyzed,
        )?;
        if analyzed.duration_secs.is_finite() && analyzed.duration_secs > 0.0 {
            emit_run_completed(app, &analyzed);
        }
        Some(analyzed)
    };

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
        let active_floors = state
            .active_toa_floors()
            .map(|(floors, _)| floors)
            .unwrap_or_else(|_| state.dataset().toa_floors.clone());
        let default_floor = active_floors
            .iter()
            .find(|entry| entry.id == "toa_v1_hazard_f1")
            .or_else(|| active_floors.first());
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
            record_debug_bundle: false,
        }
    });

    start_live_telemetry_with_handle(state.inner(), app, request)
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

    let (crop_w, crop_h, crop_rgba) = crop_roi_rgba(&frame, profile.stage_timer)?;
    let timer_crop_png_base64 = encode_rgba_to_png_data_url(crop_w, crop_h, &crop_rgba)?;

    let (parsed_timer_secs, raw_timer_ocr, best_bw_frame) = match ocr {
        Some(engine) => extract_stage_timer_with_debug(&frame, profile.stage_timer, engine, None),
        None => (None, None, None),
    };

    let bw_frame = match best_bw_frame {
        Some(bw) => bw,
        None => threshold_hud_timer_to_bw_padded(
            crop_w,
            crop_h,
            &crop_rgba,
            185,
            55,
            24,
            frame.timestamp_ms,
        )?,
    };
    let timer_bw_png_base64 =
        encode_rgba_to_png_data_url(bw_frame.width(), bw_frame.height(), bw_frame.rgba())?;

    let (whiwa_crop_w, whiwa_crop_h, whiwa_crop_rgba) = crop_roi_rgba(&frame, profile.whiwa_score)?;
    let whiwa_score_crop_png_base64 =
        encode_rgba_to_png_data_url(whiwa_crop_w, whiwa_crop_h, &whiwa_crop_rgba)?;
    let whiwa_bw_frame = threshold_whiwa_score_to_bw_padded(
        whiwa_crop_w,
        whiwa_crop_h,
        &whiwa_crop_rgba,
        frame.timestamp_ms,
    )?;
    let whiwa_score_bw_png_base64 = encode_rgba_to_png_data_url(
        whiwa_bw_frame.width(),
        whiwa_bw_frame.height(),
        whiwa_bw_frame.rgba(),
    )?;
    let (parsed_whiwa_score, raw_whiwa_score_ocr) = match ocr {
        Some(engine) => extract_whiwa_score_for_mode(&frame, profile.whiwa_score, engine, None),
        None => (None, None),
    };

    let (boss_hp_pct, _) = measure_boss_hp_pct(&frame, profile.boss_hp_bar);
    let (active_slot, _) = detect_active_slot(&frame, &profile);
    let (concerto_pct, _) = measure_concerto_pct(&frame, profile.concerto_gauge);
    let resonance_chain_sequence = detect_resonance_chain_sequence(&frame);
    let forte_detection = match ocr {
        Some(engine) => extract_forte_screen_with_ocr(&frame, engine),
        None => detect_forte_bonus_nodes(&frame).map(|(bonus_nodes_unlocked, bonus_node_flags)| {
            ForteScreenDetection {
                skill_levels: [1; 5],
                parsed_skill_mask: [false; 5],
                bonus_nodes_unlocked,
                bonus_node_flags,
            }
        }),
    };

    Ok(CaptureDiagnosticsResult {
        capture_target: settings.capture_target.clone(),
        hud_profile: settings.hud_profile.clone(),
        frame_width: frame.width(),
        frame_height: frame.height(),
        mean_brightness,
        is_likely_black_frame,
        timer_roi: profile.stage_timer,
        raw_timer_ocr,
        parsed_timer_secs,
        pause_modal_visible,
        timer_crop_png_base64,
        timer_bw_png_base64,
        whiwa_score_roi: Some(profile.whiwa_score),
        whiwa_score_crop_png_base64: Some(whiwa_score_crop_png_base64),
        whiwa_score_bw_png_base64: Some(whiwa_score_bw_png_base64),
        raw_whiwa_score_ocr,
        parsed_whiwa_score,
        boss_hp_pct,
        active_slot,
        concerto_pct,
        resonance_chain_sequence,
        forte_detection,
    })
}

/// Captures a single frame using the persisted capture target and HUD profile and returns
/// frame brightness, timer OCR readout, and PNG previews of the `stage_timer` crop and B&W filter.
pub fn test_capture_diagnostics_impl(
    state: &AppState,
) -> Result<CaptureDiagnosticsResult, IpcError> {
    let settings = state.load_capture_settings().unwrap_or_default();
    let mut frame_source = default_frame_source_for_target(Some(settings.capture_target.as_str()))?;
    let ocr = default_ocr_engine().ok();
    test_capture_diagnostics_with_sources(frame_source.as_mut(), ocr.as_deref(), &settings)
}

/// Tauri command wrapper running 1-click visual & OCR capture diagnostics.
#[tauri::command]
pub fn test_capture_diagnostics(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<CaptureDiagnosticsResult, IpcError> {
    let _capture_guard = DashboardCaptureExclusionGuard::acquire(&app, state.inner());
    test_capture_diagnostics_impl(state.inner())
}

/// Pure testable offline screenshot diagnostic pipeline decoding PNG/JPEG/WebP image bytes and
/// running the exact live Capture, Echo, and Roster diagnostic helpers against single-frame
/// [`MemoryFrameSource`] clones.
pub fn diagnose_image_bytes_with_ocr(
    state: &AppState,
    image_bytes: &[u8],
    ocr: &dyn OcrEngine,
    ocr_available: bool,
) -> Result<OfflineImageDiagnosticResult, IpcError> {
    if image_bytes.len() > MAX_IMAGE_BYTES {
        return Err(IpcError::new(
            "IMAGE_TOO_LARGE",
            format!(
                "image buffer exceeds maximum allowed size of {} MiB",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ),
        ));
    }

    let decoded = image::load_from_memory(image_bytes).map_err(|err| {
        IpcError::new(
            "INVALID_IMAGE",
            format!("unable to decode PNG/JPEG/WebP image buffer: {err}"),
        )
    })?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    let frame = Frame::try_new(0, width, height, rgba.into_raw())?;

    let settings = state.load_capture_settings().unwrap_or_default();
    let ocr_opt = ocr_available.then_some(ocr);

    let mut capture_source = MemoryFrameSource::new([frame.clone()]);
    let capture = test_capture_diagnostics_with_sources(&mut capture_source, ocr_opt, &settings)?;

    let mut echo_source = MemoryFrameSource::new([frame.clone()]);
    let echo = test_echo_capture_diagnostics_with_dataset(
        &mut echo_source,
        ocr_opt,
        &settings,
        Some(state.dataset()),
    )?;

    let mut roster_source = MemoryFrameSource::new([frame]);
    let roster = test_roster_capture_diagnostics_with_sources(
        &mut roster_source,
        ocr_opt,
        &settings,
        state.dataset(),
    )?;

    Ok(OfflineImageDiagnosticResult {
        capture,
        echo,
        roster,
        ocr_available,
    })
}

/// Pure implementation of [`diagnose_image_base64`] using the platform OCR engine when available
/// or falling back cleanly to CV-only diagnostics (`ocr_available = false`).
pub fn diagnose_image_base64_impl(
    state: &AppState,
    image_base64: &str,
) -> Result<OfflineImageDiagnosticResult, IpcError> {
    let bytes = decode_base64_image_bytes(image_base64)?;
    match default_ocr_engine() {
        Ok(engine) => diagnose_image_bytes_with_ocr(state, &bytes, engine.as_ref(), true),
        Err(_) => {
            let stub = StubOcrEngine::fixed("");
            diagnose_image_bytes_with_ocr(state, &bytes, &stub, false)
        }
    }
}

/// Tauri command running complete offline Capture, Echo, and Roster diagnostics on a user-supplied
/// base64-encoded PNG/JPEG/WebP screenshot (optional `data:image/...;base64,` prefix).
#[tauri::command(rename_all = "snake_case")]
pub fn diagnose_image_base64(
    state: State<'_, AppState>,
    image_base64: String,
) -> Result<OfflineImageDiagnosticResult, IpcError> {
    diagnose_image_base64_impl(state.inner(), &image_base64)
}
