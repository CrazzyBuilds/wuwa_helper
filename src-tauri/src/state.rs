//! Shared Tauri managed application state.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use wuwa_capture::roi::{
    match_sidebar_portrait_signature, sidebar_fingerprint_changed, HudCalibrationProfile,
    NormalizedRect, SidebarPortraitSignature,
};
use wuwa_data::static_data::{StaticDataset, ToaFloorDefinition};
use wuwa_data::storage::SqliteRepository;
use wuwa_domain::stats::ActiveBuffs;
use wuwa_domain::telemetry::{
    EndgameMode, FrameTelemetrySample, InputEvent, KeyboardLayout, LiveOverlaySnapshot,
};
use wuwa_domain::toa::ToaVigorPlan;

use crate::commands::StartLiveTelemetryRequest;
use crate::error::IpcError;

/// SQLite `app_settings` key for the saved overlay window physical X coordinate.
pub const OVERLAY_POS_X_KEY: &str = "overlay_pos_x";
/// SQLite `app_settings` key for the saved overlay window physical Y coordinate.
pub const OVERLAY_POS_Y_KEY: &str = "overlay_pos_y";
/// SQLite `app_settings` key for the configured keyboard layout (`"azerty"` or `"qwerty"`).
pub const KEYBOARD_LAYOUT_KEY: &str = "keyboard_layout";
/// SQLite `app_settings` key for persisted JSON capture, HUD profile, and hotkey settings.
pub const CAPTURE_SETTINGS_KEY: &str = "capture_settings_json";
/// SQLite `app_settings` key for persisted JSON Overlay HUD appearance settings.
pub const OVERLAY_SETTINGS_KEY: &str = "overlay_settings_json";
/// SQLite `app_settings` key for persisted JSON user-saved custom patch stage / WhiWa token buff presets.
pub const CUSTOM_STAGE_BUFFS_KEY: &str = "custom_stage_buffs_json";
/// SQLite `app_settings` key for persisted JSON Tower of Adversity (ToA) Vigor plan.
pub const TOA_VIGOR_PLAN_KEY: &str = "toa_vigor_plan_json";
/// SQLite `app_settings` key for persisted JSON custom Tower of Adversity (ToA) cycle override.
pub const CUSTOM_TOA_CYCLE_KEY: &str = "custom_toa_cycle_json";
/// SQLite `app_settings` key for the opt-in local visual asset pack directory path.
pub const LOCAL_ASSETS_DIR_KEY: &str = "local_assets_dir";
/// Maximum number of floors allowed in an imported custom ToA cycle JSON payload.
pub const MAX_CUSTOM_TOA_FLOORS: usize = 24;
/// Tauri event emitted to dashboard and overlay windows whenever [`OverlaySettings`] change.
pub const SETTINGS_OVERLAY_CHANGED_EVENT: &str = "settings://overlay-changed";
/// Maximum lifetime for `last_scanned_resonator_id` before stale cross-screen association expires.
pub const LAST_SCANNED_RESONATOR_TTL: Duration = Duration::from_secs(60);

/// Snapshot of live runtime background worker status and latest overlay state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuntimeStatus {
    /// Whether the live telemetry background worker is currently active.
    pub telemetry_running: bool,
    /// Currently active passive Watch & Scan mode (`Some("echoes")`, `Some("roster")`, `Some("weapons")`, or `None`).
    pub active_watch_scanner: Option<String>,
    /// Most recent live or demo overlay snapshot, if any.
    pub latest_overlay_snapshot: Option<LiveOverlaySnapshot>,
}

/// User-saved custom ToA patch stage buff or Whimpering Wastes token buff preset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStageBuffPreset {
    /// Stable unique preset identifier.
    pub id: String,
    /// Human-readable display name (e.g., `"Patch 2.8 — Hazard F1 Havoc +30%"`).
    pub name: String,
    /// Endgame mode tag (`"ToA"` or `"WhiWa"`).
    pub mode: String,
    /// Patch or cycle label (e.g., `"2.8"` or `"Cycle Nov 2026"`).
    pub patch_label: String,
    /// Optional descriptive note for the stage buff or WhiWa token effect.
    #[serde(default)]
    pub note: Option<String>,
    /// Numeric combat buff modifiers applied during simulation.
    #[serde(default)]
    pub buffs: ActiveBuffs,
}

/// User-configurable global hotkey accelerator strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    /// Global shortcut to start/stop live telemetry (default `"F7"`).
    pub toggle_run: String,
    /// Global shortcut to show/hide the overlay HUD (default `"F8"`).
    pub toggle_overlay: String,
    /// Global shortcut to toggle overlay click-through lock vs. drag mode (default `"F9"`).
    pub toggle_overlay_lock: String,
    /// Global shortcut to trigger one-shot Echo screen OCR scan (default `"F10"`).
    pub scan_echo: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_run: "F7".to_string(),
            toggle_overlay: "F8".to_string(),
            toggle_overlay_lock: "F9".to_string(),
            scan_echo: "F10".to_string(),
        }
    }
}

/// Optional per-ROI normalized rectangle overrides persisted inside [`CaptureSettings`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoiOverrides {
    /// Optional custom normalized rectangle for the stage countdown timer ROI.
    pub stage_timer: Option<NormalizedRect>,
    /// Optional custom normalized rectangle for the Echo details panel ROI.
    pub echo_details_panel: Option<NormalizedRect>,
    /// Optional custom normalized rectangle for the Character Menu Resonator/Weapon panel ROI.
    #[serde(default)]
    pub resonator_panel: Option<NormalizedRect>,
    /// Optional custom normalized rectangle for the Whimpering Wastes score ROI.
    #[serde(default)]
    pub whiwa_score: Option<NormalizedRect>,
}

/// Persisted screen capture target, HUD aspect-ratio profile, global shortcut, and ROI settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureSettings {
    /// Capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// HUD ROI aspect-ratio profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Configured global shortcut bindings.
    pub hotkeys: HotkeyConfig,
    /// Optional user-calibrated ROI overrides applied on top of the active HUD profile.
    #[serde(default)]
    pub roi_overrides: RoiOverrides,
    /// Optional custom in-game Rover nickname used to recognize Rover on Overview screens.
    #[serde(default)]
    pub rover_nickname: Option<String>,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            capture_target: "auto".to_string(),
            hud_profile: "16:9".to_string(),
            hotkeys: HotkeyConfig::default(),
            roi_overrides: RoiOverrides::default(),
            rover_nickname: None,
        }
    }
}

/// Normalizes a persisted or incoming Overlay HUD mode key (`"auto"`, `"toa"`, `"whiwa"`, `"scan"`).
#[must_use]
pub fn normalize_overlay_hud_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "toa" => "toa".to_string(),
        "whiwa" => "whiwa".to_string(),
        "scan" => "scan".to_string(),
        _ => "auto".to_string(),
    }
}

fn default_overlay_hud_mode() -> String {
    "auto".to_string()
}

fn default_overlay_scale() -> f64 {
    1.0
}

/// Persisted visual appearance and metric visibility settings for the Overlay HUD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// Overlay HUD presentation mode (`"auto"`, `"toa"`, `"whiwa"`, or `"scan"`).
    #[serde(default = "default_overlay_hud_mode")]
    pub hud_mode: String,
    /// Overlay card opacity in `0.45..=1.0` (default `0.90`).
    pub opacity: f64,
    /// Overlay UI scale factor in `0.75..=1.35` (default `1.0`).
    #[serde(default = "default_overlay_scale")]
    pub scale: f64,
    /// Ultra-compact minimal pill presentation mode (default `false`).
    #[serde(default)]
    pub minimal: bool,
    /// Compact density mode (default `false`).
    pub compact: bool,
    /// Show the 3-star pace delta tile (default `true`).
    pub show_pace: bool,
    /// Show the rolling DPS tile (default `true`).
    pub show_dps: bool,
    /// Show the boss HP tile (default `true`).
    pub show_boss_hp: bool,
    /// Show the rotation timer tile (default `true`).
    pub show_rotation: bool,
    /// Show the Outro buff remaining tile (default `true`).
    pub show_outro: bool,
    /// Show the active character slot badge (default `true`).
    pub show_active_slot: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            hud_mode: default_overlay_hud_mode(),
            opacity: 0.90,
            scale: default_overlay_scale(),
            minimal: false,
            compact: false,
            show_pace: true,
            show_dps: true,
            show_boss_hp: true,
            show_rotation: true,
            show_outro: true,
            show_active_slot: true,
        }
    }
}

fn parse_persisted_overlay_settings(raw: Option<String>) -> OverlaySettings {
    let Some(json) = raw else {
        return OverlaySettings::default();
    };
    let Ok(mut parsed) = serde_json::from_str::<OverlaySettings>(&json) else {
        return OverlaySettings::default();
    };
    parsed.hud_mode = normalize_overlay_hud_mode(&parsed.hud_mode);
    parsed.opacity = if parsed.opacity.is_finite() {
        parsed.opacity.clamp(0.45, 1.0)
    } else {
        OverlaySettings::default().opacity
    };
    parsed.scale = if parsed.scale.is_finite() {
        parsed.scale.clamp(0.75, 1.35)
    } else {
        default_overlay_scale()
    };
    parsed
}

/// Resolves the [`HudCalibrationProfile`] for the configured HUD aspect-ratio profile key.
#[must_use]
pub fn hud_calibration_for_profile(name: &str) -> HudCalibrationProfile {
    if name.trim() == "21:9" {
        HudCalibrationProfile::default_21_9()
    } else {
        HudCalibrationProfile::default_16_9()
    }
}

fn sanitize_roi_override(rect: NormalizedRect) -> Option<NormalizedRect> {
    if !rect.x.is_finite() || !rect.y.is_finite() || !rect.w.is_finite() || !rect.h.is_finite() {
        return None;
    }
    if rect.x < 0.0 || rect.x >= 1.0 || rect.y < 0.0 || rect.y >= 1.0 {
        return None;
    }
    if rect.w < 0.01 || rect.h < 0.01 {
        return None;
    }
    if rect.x + rect.w > 1.0 + 1e-6 || rect.y + rect.h > 1.0 + 1e-6 {
        return None;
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
    if w >= 0.01 && h >= 0.01 {
        Some(NormalizedRect {
            x: rect.x,
            y: rect.y,
            w,
            h,
        })
    } else {
        None
    }
}

/// Resolves the effective [`HudCalibrationProfile`] for `settings`, starting from the active
/// aspect-ratio profile (`16:9` or `21:9`) and applying any valid user-configured [`RoiOverrides`].
#[must_use]
pub fn resolved_hud_profile(settings: &CaptureSettings) -> HudCalibrationProfile {
    let mut profile = hud_calibration_for_profile(&settings.hud_profile);
    if let Some(custom_timer) = settings
        .roi_overrides
        .stage_timer
        .and_then(sanitize_roi_override)
    {
        profile.stage_timer = custom_timer;
    }
    if let Some(custom_echo) = settings
        .roi_overrides
        .echo_details_panel
        .and_then(sanitize_roi_override)
    {
        profile.echo_details_panel = custom_echo;
    }
    if let Some(custom_resonator) = settings
        .roi_overrides
        .resonator_panel
        .and_then(sanitize_roi_override)
    {
        profile.resonator_panel = custom_resonator;
    }
    if let Some(custom_whiwa) = settings
        .roi_overrides
        .whiwa_score
        .and_then(sanitize_roi_override)
    {
        profile.whiwa_score = custom_whiwa;
    }
    profile
}

fn parse_persisted_capture_settings(raw: Option<String>) -> CaptureSettings {
    let Some(json) = raw else {
        return CaptureSettings::default();
    };
    let Ok(mut parsed) = serde_json::from_str::<CaptureSettings>(&json) else {
        return CaptureSettings::default();
    };
    let trimmed_target = parsed.capture_target.trim();
    parsed.capture_target = if trimmed_target.is_empty() {
        "auto".to_string()
    } else {
        trimmed_target.to_string()
    };
    let trimmed_profile = parsed.hud_profile.trim();
    parsed.hud_profile = if trimmed_profile == "21:9" {
        "21:9".to_string()
    } else {
        "16:9".to_string()
    };
    parsed.rover_nickname = parsed
        .rover_nickname
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    parsed
}

fn parse_persisted_custom_stage_buffs(raw: Option<String>) -> Vec<SavedStageBuffPreset> {
    let Some(json) = raw else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<SavedStageBuffPreset>>(&json).unwrap_or_default()
}

fn parse_persisted_toa_vigor_plan(raw: Option<String>) -> ToaVigorPlan {
    let Some(json) = raw else {
        return ToaVigorPlan::default();
    };
    serde_json::from_str::<ToaVigorPlan>(&json).unwrap_or_default()
}

/// Strictly validates a user-imported custom Tower of Adversity (ToA) cycle floor list.
pub fn validate_custom_toa_floors(floors: &[ToaFloorDefinition]) -> Result<(), IpcError> {
    if floors.is_empty() {
        return Err(IpcError::invalid_input(
            "custom ToA cycle must contain at least 1 floor",
        ));
    }
    if floors.len() > MAX_CUSTOM_TOA_FLOORS {
        return Err(IpcError::invalid_input(format!(
            "custom ToA cycle must contain at most {MAX_CUSTOM_TOA_FLOORS} floors (got {})",
            floors.len()
        )));
    }

    let mut seen_ids: HashSet<&str> = HashSet::with_capacity(floors.len());
    for (idx, floor) in floors.iter().enumerate() {
        let id = floor.id.trim();
        if id.is_empty() {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor #{idx}: 'id' must not be empty"
            )));
        }
        if !seen_ids.insert(id) {
            return Err(IpcError::invalid_input(format!(
                "custom ToA cycle contains duplicate floor id '{id}'"
            )));
        }
        if floor.cycle_id.trim().is_empty() {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'cycle_id' must not be empty"
            )));
        }
        if floor.tower.trim().is_empty() {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'tower' must not be empty"
            )));
        }
        if floor.boss_name.trim().is_empty() {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'boss_name' must not be empty"
            )));
        }
        if floor.floor == 0 {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'floor' must be >= 1"
            )));
        }
        if !(1..=120).contains(&floor.enemy_level) {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'enemy_level' must be in 1..=120 (got {})",
                floor.enemy_level
            )));
        }
        if !floor.total_hp.is_finite() || floor.total_hp <= 0.0 {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'total_hp' must be finite and > 0.0 (got {})",
                floor.total_hp
            )));
        }
        if floor.three_star_time_limit_secs == 0 {
            return Err(IpcError::invalid_input(format!(
                "custom ToA floor '{id}': 'three_star_time_limit_secs' must be > 0"
            )));
        }
        for (element, &res) in &floor.resistances {
            if !res.is_finite() || !(0.0..=1.0).contains(&res) {
                return Err(IpcError::invalid_input(format!(
                    "custom ToA floor '{id}': resistance for {element:?} must be finite and in 0.0..=1.0 (got {res})"
                )));
            }
        }
        if let Some(ref note) = floor.stage_buff_note {
            if note.trim().is_empty() {
                return Err(IpcError::invalid_input(format!(
                    "custom ToA floor '{id}': 'stage_buff_note' must not be blank when present"
                )));
            }
        }
        floor.stage_buffs.validate()?;
    }

    Ok(())
}

/// Collected telemetry payload produced when a live telemetry session stops.
#[derive(Debug, Clone)]
pub struct CollectedLiveTelemetry {
    /// Endgame mode configured for the run.
    pub mode: EndgameMode,
    /// Whether the session ran with the Auto-Run state machine enabled.
    pub auto_mode: bool,
    /// Optional static floor identifier.
    pub floor_id: Option<String>,
    /// Human-readable floor or stage name.
    pub floor_name: String,
    /// Optional saved team identifier.
    pub team_id: Option<String>,
    /// Optional boss HP pool used for DPS calculation.
    pub total_boss_hp: Option<f64>,
    /// Optional 3-star time limit in seconds.
    pub three_star_time_limit_secs: Option<u32>,
    /// Optional theoretical team DPS benchmark.
    pub theoretical_team_dps: Option<f64>,
    /// Target rotation duration in seconds.
    pub target_rotation_secs: f64,
    /// Display names for team slots 1..=3.
    pub member_names: [String; 3],
    /// Optional Whimpering Wastes Grade `S` target score.
    pub whiwa_target_s_score: Option<u32>,
    /// Telemetry frame samples captured during the live session.
    pub samples: Vec<FrameTelemetrySample>,
    /// Combat input events logged during the live session.
    pub inputs: Vec<InputEvent>,
    /// Sampled 2 fps JPEG frames (`(timestamp_ms, jpeg_bytes)`) recorded when `record_debug_bundle` is enabled.
    pub recorded_frames: Vec<(u64, Vec<u8>)>,
}

type LastScannedResonator = (String, Instant, Option<[u8; 64]>);

/// Managed application state shared across Tauri IPC commands.
pub struct AppState {
    repo: Mutex<SqliteRepository>,
    dataset: StaticDataset,
    recordings_base_dir: PathBuf,
    overlay_locked: Mutex<bool>,
    active_hotkeys: Mutex<HotkeyConfig>,
    telemetry_stop: Mutex<Option<Arc<AtomicBool>>>,
    telemetry_worker: Mutex<Option<JoinHandle<CollectedLiveTelemetry>>>,
    last_telemetry_request: Mutex<Option<StartLiveTelemetryRequest>>,
    scanner_stop: Mutex<Option<Arc<AtomicBool>>>,
    scanner_worker: Mutex<Option<JoinHandle<()>>>,
    active_watch_scanner: Mutex<Option<String>>,
    latest_overlay_snapshot: Mutex<Option<LiveOverlaySnapshot>>,
    last_scanned_resonator_id: Mutex<Option<LastScannedResonator>>,
    sidebar_portrait_cache: Mutex<HashMap<String, SidebarPortraitSignature>>,
    dashboard_capture_exclusion_count: Arc<AtomicUsize>,
}

impl AppState {
    /// Creates a new [`AppState`] wrapping a local SQLite repository and loaded static dataset,
    /// storing debug recording bundles under a temporary directory (ideal for in-memory tests).
    #[must_use]
    pub fn new(repo: SqliteRepository, dataset: StaticDataset) -> Self {
        Self::with_recordings_base_dir(
            repo,
            dataset,
            std::env::temp_dir().join("wuwa-helper-recordings"),
        )
    }

    /// Creates a new [`AppState`] deriving `recordings_base_dir` from the parent directory of `db_path`.
    #[must_use]
    pub fn from_db_path(db_path: &Path, repo: SqliteRepository, dataset: StaticDataset) -> Self {
        let base_dir = db_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::temp_dir().join("wuwa-helper-recordings"));
        Self::with_recordings_base_dir(repo, dataset, base_dir)
    }

    /// Creates a new [`AppState`] with an explicit base directory for 0-Touch debug recordings.
    #[must_use]
    pub fn with_recordings_base_dir(
        repo: SqliteRepository,
        dataset: StaticDataset,
        recordings_base_dir: PathBuf,
    ) -> Self {
        let initial_hotkeys =
            parse_persisted_capture_settings(repo.get_setting(CAPTURE_SETTINGS_KEY).ok().flatten())
                .hotkeys;

        Self {
            repo: Mutex::new(repo),
            dataset,
            recordings_base_dir,
            overlay_locked: Mutex::new(true),
            active_hotkeys: Mutex::new(initial_hotkeys),
            telemetry_stop: Mutex::new(None),
            telemetry_worker: Mutex::new(None),
            last_telemetry_request: Mutex::new(None),
            scanner_stop: Mutex::new(None),
            scanner_worker: Mutex::new(None),
            active_watch_scanner: Mutex::new(None),
            latest_overlay_snapshot: Mutex::new(None),
            last_scanned_resonator_id: Mutex::new(None),
            sidebar_portrait_cache: Mutex::new(HashMap::new()),
            dashboard_capture_exclusion_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Returns the base directory under which `<base>/recordings/run_<ts>_<mode>/` bundles are saved.
    #[must_use]
    pub fn recordings_base_dir(&self) -> &Path {
        &self.recordings_base_dir
    }

    /// Returns a shared handle to the reference count of active dashboard capture-exclusion guards.
    #[must_use]
    pub fn dashboard_capture_exclusion_count(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.dashboard_capture_exclusion_count)
    }

    /// Returns the number of currently active dashboard capture-exclusion guards.
    #[must_use]
    pub fn active_dashboard_capture_exclusions(&self) -> usize {
        self.dashboard_capture_exclusion_count
            .load(Ordering::SeqCst)
    }

    /// Acquires the repository mutex guard, mapping a poisoned lock to a typed [`IpcError`].
    pub fn lock_repo(&self) -> Result<MutexGuard<'_, SqliteRepository>, IpcError> {
        self.repo.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("SQLite repository lock poisoned: {err}"),
            )
        })
    }

    /// Returns a shared reference to the loaded versioned static dataset.
    #[must_use]
    pub fn dataset(&self) -> &StaticDataset {
        &self.dataset
    }

    /// Returns whether the overlay window is currently click-through locked.
    pub fn overlay_locked(&self) -> Result<bool, IpcError> {
        self.overlay_locked
            .lock()
            .map(|guard| *guard)
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("overlay_locked mutex poisoned: {err}"),
                )
            })
    }

    /// Updates the tracked overlay lock state.
    pub fn set_overlay_locked(&self, locked: bool) -> Result<(), IpcError> {
        let mut guard = self.overlay_locked.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("overlay_locked mutex poisoned: {err}"),
            )
        })?;
        *guard = locked;
        Ok(())
    }

    /// Reads saved overlay window coordinates `(x, y)` from SQLite `app_settings`.
    pub fn load_overlay_position(&self) -> Result<(Option<i32>, Option<i32>), IpcError> {
        let repo = self.lock_repo()?;
        let x = repo
            .get_setting(OVERLAY_POS_X_KEY)?
            .and_then(|raw| raw.trim().parse::<i32>().ok());
        let y = repo
            .get_setting(OVERLAY_POS_Y_KEY)?
            .and_then(|raw| raw.trim().parse::<i32>().ok());
        Ok((x, y))
    }

    /// Persists overlay window coordinates `(x, y)` in SQLite `app_settings`.
    pub fn save_overlay_position(&self, x: i32, y: i32) -> Result<(), IpcError> {
        let repo = self.lock_repo()?;
        repo.set_setting(OVERLAY_POS_X_KEY, &x.to_string())?;
        repo.set_setting(OVERLAY_POS_Y_KEY, &y.to_string())?;
        Ok(())
    }

    /// Reads the configured physical [`KeyboardLayout`] from SQLite `app_settings`,
    /// defaulting to [`KeyboardLayout::Azerty`] when unset.
    pub fn load_keyboard_layout(&self) -> Result<KeyboardLayout, IpcError> {
        let repo = self.lock_repo()?;
        let layout = match repo
            .get_setting(KEYBOARD_LAYOUT_KEY)?
            .as_deref()
            .map(str::trim)
        {
            Some(raw) if raw.eq_ignore_ascii_case("qwerty") => KeyboardLayout::Qwerty,
            _ => KeyboardLayout::Azerty,
        };
        Ok(layout)
    }

    /// Persists the physical [`KeyboardLayout`] in SQLite `app_settings`.
    pub fn save_keyboard_layout(&self, layout: KeyboardLayout) -> Result<(), IpcError> {
        let repo = self.lock_repo()?;
        let value = match layout {
            KeyboardLayout::Azerty => "azerty",
            KeyboardLayout::Qwerty => "qwerty",
        };
        repo.set_setting(KEYBOARD_LAYOUT_KEY, value)?;
        Ok(())
    }

    /// Returns the currently active global [`HotkeyConfig`].
    pub fn active_hotkeys(&self) -> Result<HotkeyConfig, IpcError> {
        self.active_hotkeys
            .lock()
            .map(|guard| guard.clone())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("active_hotkeys mutex poisoned: {err}"),
                )
            })
    }

    /// Updates the in-memory active global [`HotkeyConfig`].
    pub fn set_active_hotkeys(&self, hotkeys: HotkeyConfig) -> Result<(), IpcError> {
        let mut guard = self.active_hotkeys.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("active_hotkeys mutex poisoned: {err}"),
            )
        })?;
        *guard = hotkeys;
        Ok(())
    }

    /// Loads persisted [`CaptureSettings`] from SQLite `app_settings`, safely falling back to
    /// [`CaptureSettings::default`] if absent or corrupted.
    pub fn load_capture_settings(&self) -> Result<CaptureSettings, IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(CAPTURE_SETTINGS_KEY)?;
        Ok(parse_persisted_capture_settings(raw))
    }

    /// Persists [`CaptureSettings`] into SQLite `app_settings` and updates `active_hotkeys`.
    pub fn save_capture_settings(&self, settings: &CaptureSettings) -> Result<(), IpcError> {
        let serialized = serde_json::to_string(settings).map_err(|err| {
            IpcError::new(
                "SERIALIZATION_ERROR",
                format!("failed to serialize CaptureSettings: {err}"),
            )
        })?;
        {
            let repo = self.lock_repo()?;
            repo.set_setting(CAPTURE_SETTINGS_KEY, &serialized)?;
        }
        self.set_active_hotkeys(settings.hotkeys.clone())
    }

    /// Loads persisted [`OverlaySettings`] from SQLite `app_settings`, safely falling back to
    /// [`OverlaySettings::default`] if absent or corrupted.
    pub fn load_overlay_settings(&self) -> Result<OverlaySettings, IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(OVERLAY_SETTINGS_KEY)?;
        Ok(parse_persisted_overlay_settings(raw))
    }

    /// Persists [`OverlaySettings`] into SQLite `app_settings`.
    pub fn save_overlay_settings(&self, settings: &OverlaySettings) -> Result<(), IpcError> {
        let serialized = serde_json::to_string(settings).map_err(|err| {
            IpcError::new(
                "SERIALIZATION_ERROR",
                format!("failed to serialize OverlaySettings: {err}"),
            )
        })?;
        let repo = self.lock_repo()?;
        repo.set_setting(OVERLAY_SETTINGS_KEY, &serialized)?;
        Ok(())
    }

    /// Loads persisted custom patch stage / WhiWa token buff presets from SQLite `app_settings`,
    /// safely falling back to an empty list when absent or corrupted.
    pub fn load_custom_stage_buffs(&self) -> Result<Vec<SavedStageBuffPreset>, IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(CUSTOM_STAGE_BUFFS_KEY)?;
        Ok(parse_persisted_custom_stage_buffs(raw))
    }

    /// Persists custom patch stage / WhiWa token buff presets into SQLite `app_settings`.
    pub fn save_custom_stage_buffs(
        &self,
        presets: &[SavedStageBuffPreset],
    ) -> Result<(), IpcError> {
        let serialized = serde_json::to_string(presets).map_err(|err| {
            IpcError::new(
                "SERIALIZATION_ERROR",
                format!("failed to serialize SavedStageBuffPreset list: {err}"),
            )
        })?;
        let repo = self.lock_repo()?;
        repo.set_setting(CUSTOM_STAGE_BUFFS_KEY, &serialized)?;
        Ok(())
    }

    /// Atomically loads, mutates, and persists custom patch stage buff presets under a single
    /// repository lock, preventing TOCTOU races between concurrent upsert/delete/import calls.
    pub fn modify_custom_stage_buffs<F, R>(&self, mutate: F) -> Result<R, IpcError>
    where
        F: FnOnce(&mut Vec<SavedStageBuffPreset>) -> (bool, R),
    {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(CUSTOM_STAGE_BUFFS_KEY)?;
        let mut presets = parse_persisted_custom_stage_buffs(raw);
        let (dirty, output) = mutate(&mut presets);
        if dirty {
            let serialized = serde_json::to_string(&presets).map_err(|err| {
                IpcError::new(
                    "SERIALIZATION_ERROR",
                    format!("failed to serialize SavedStageBuffPreset list: {err}"),
                )
            })?;
            repo.set_setting(CUSTOM_STAGE_BUFFS_KEY, &serialized)?;
        }
        Ok(output)
    }

    /// Loads the persisted [`ToaVigorPlan`] from SQLite `app_settings`, safely falling back to
    /// [`ToaVigorPlan::default`] when absent or corrupted.
    pub fn load_toa_vigor_plan(&self) -> Result<ToaVigorPlan, IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(TOA_VIGOR_PLAN_KEY)?;
        Ok(parse_persisted_toa_vigor_plan(raw))
    }

    /// Persists a [`ToaVigorPlan`] into SQLite `app_settings`.
    pub fn save_toa_vigor_plan(&self, plan: &ToaVigorPlan) -> Result<(), IpcError> {
        let serialized = serde_json::to_string(plan).map_err(|err| {
            IpcError::new(
                "SERIALIZATION_ERROR",
                format!("failed to serialize ToaVigorPlan: {err}"),
            )
        })?;
        let repo = self.lock_repo()?;
        repo.set_setting(TOA_VIGOR_PLAN_KEY, &serialized)?;
        Ok(())
    }

    /// Returns the currently active Tower of Adversity floor definitions along with a boolean
    /// indicating whether a user-imported custom ToA cycle override is active (`true`) or the
    /// bundled static dataset is being used (`false`).
    pub fn active_toa_floors(&self) -> Result<(Vec<ToaFloorDefinition>, bool), IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(CUSTOM_TOA_CYCLE_KEY)?;
        if let Some(json) = raw {
            if let Ok(parsed) = serde_json::from_str::<Vec<ToaFloorDefinition>>(&json) {
                if validate_custom_toa_floors(&parsed).is_ok() {
                    return Ok((parsed, true));
                }
            }
        }
        Ok((self.dataset.toa_floors.clone(), false))
    }

    /// Persists a validated custom Tower of Adversity cycle override into SQLite `app_settings`.
    pub fn save_custom_toa_cycle(&self, floors: &[ToaFloorDefinition]) -> Result<(), IpcError> {
        validate_custom_toa_floors(floors)?;
        let serialized = serde_json::to_string(floors).map_err(|err| {
            IpcError::new(
                "SERIALIZATION_ERROR",
                format!("failed to serialize custom ToA cycle: {err}"),
            )
        })?;
        let repo = self.lock_repo()?;
        repo.set_setting(CUSTOM_TOA_CYCLE_KEY, &serialized)?;
        Ok(())
    }

    /// Removes any persisted custom Tower of Adversity cycle override from SQLite `app_settings`.
    pub fn clear_custom_toa_cycle(&self) -> Result<(), IpcError> {
        let repo = self.lock_repo()?;
        let _ = repo.delete_setting(CUSTOM_TOA_CYCLE_KEY)?;
        Ok(())
    }

    /// Reads the configured opt-in local visual assets directory path from SQLite `app_settings`.
    pub fn load_local_assets_dir(&self) -> Result<Option<String>, IpcError> {
        let repo = self.lock_repo()?;
        let raw = repo.get_setting(LOCAL_ASSETS_DIR_KEY)?;
        Ok(raw
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()))
    }

    /// Persists or clears the opt-in local visual assets directory path in SQLite `app_settings`.
    pub fn save_local_assets_dir(&self, dir: Option<&str>) -> Result<(), IpcError> {
        let repo = self.lock_repo()?;
        match dir.map(str::trim).filter(|value| !value.is_empty()) {
            Some(path) => repo.set_setting(LOCAL_ASSETS_DIR_KEY, path)?,
            None => {
                let _ = repo.delete_setting(LOCAL_ASSETS_DIR_KEY)?;
            }
        }
        Ok(())
    }

    /// Returns the most recently used [`StartLiveTelemetryRequest`], if any.
    pub fn last_telemetry_request(&self) -> Result<Option<StartLiveTelemetryRequest>, IpcError> {
        self.last_telemetry_request
            .lock()
            .map(|guard| guard.clone())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("last_telemetry_request mutex poisoned: {err}"),
                )
            })
    }

    /// Stores the most recently used [`StartLiveTelemetryRequest`] so global hotkey `F7`
    /// can restart live telemetry with the user's configured floor, team, and mode.
    pub fn set_last_telemetry_request(
        &self,
        request: StartLiveTelemetryRequest,
    ) -> Result<(), IpcError> {
        let mut guard = self.last_telemetry_request.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("last_telemetry_request mutex poisoned: {err}"),
            )
        })?;
        *guard = Some(request);
        Ok(())
    }

    /// Stores the latest [`LiveOverlaySnapshot`] emitted by live or demo telemetry.
    pub fn set_latest_overlay_snapshot(
        &self,
        snapshot: Option<LiveOverlaySnapshot>,
    ) -> Result<(), IpcError> {
        let mut guard = self.latest_overlay_snapshot.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("latest_overlay_snapshot mutex poisoned: {err}"),
            )
        })?;
        *guard = snapshot;
        Ok(())
    }

    /// Returns the most recently stored [`LiveOverlaySnapshot`], if any.
    pub fn latest_overlay_snapshot(&self) -> Result<Option<LiveOverlaySnapshot>, IpcError> {
        self.latest_overlay_snapshot
            .lock()
            .map(|guard| guard.clone())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("latest_overlay_snapshot mutex poisoned: {err}"),
                )
            })
    }

    /// Returns the canonical ID of the most recently scanned Resonator (from Overview or
    /// `Equipped by <Resonator>`), used to associate subsequent Weapon / Resonance Chain / Forte
    /// scans within [`LAST_SCANNED_RESONATOR_TTL`] (`60s`). Returns `None` once expired.
    pub fn last_scanned_resonator_id(&self) -> Result<Option<String>, IpcError> {
        let (id, _) = self.last_scanned_resonator_for_sidebar(None)?;
        Ok(id)
    }

    /// Resolves the most recently scanned Resonator ID while guarding against character switches
    /// made on non-Overview Character Menu tabs (`Weapon`, `Forte`, `Resonance Chain`).
    ///
    /// Returns `(Some(id), false)` when a fresh entry exists and the right-sidebar portrait strip
    /// fingerprint matches `curr_fp` (or either fingerprint is absent).
    /// Returns `(None, true)` and clears the cached Resonator when both stored and current
    /// fingerprints are present and [`sidebar_fingerprint_changed`] detects a character switch.
    pub fn last_scanned_resonator_for_sidebar(
        &self,
        curr_fp: Option<&[u8; 64]>,
    ) -> Result<(Option<String>, bool), IpcError> {
        let mut guard = self.last_scanned_resonator_id.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("last_scanned_resonator_id mutex poisoned: {err}"),
            )
        })?;
        match guard.as_ref() {
            Some((id, recorded_at, stored_fp))
                if recorded_at.elapsed() <= LAST_SCANNED_RESONATOR_TTL =>
            {
                if let (Some(prev), Some(curr)) = (stored_fp.as_ref(), curr_fp) {
                    if sidebar_fingerprint_changed(prev, curr) {
                        *guard = None;
                        return Ok((None, true));
                    }
                }
                Ok((Some(id.clone()), false))
            }
            Some(_) => {
                *guard = None;
                Ok((None, false))
            }
            None => Ok((None, false)),
        }
    }

    /// Records the canonical ID of the most recently scanned Resonator with a fresh `60s` TTL.
    pub fn set_last_scanned_resonator_id(
        &self,
        resonator_id: Option<String>,
    ) -> Result<(), IpcError> {
        self.set_last_scanned_resonator_with_sidebar(resonator_id, None)
    }

    /// Records the canonical ID of the most recently scanned Resonator together with its optional
    /// Overview right-sidebar portrait strip fingerprint (`[u8; 64]`).
    pub fn set_last_scanned_resonator_with_sidebar(
        &self,
        resonator_id: Option<String>,
        sidebar_fp: Option<[u8; 64]>,
    ) -> Result<(), IpcError> {
        let mut guard = self.last_scanned_resonator_id.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("last_scanned_resonator_id mutex poisoned: {err}"),
            )
        })?;
        *guard = resonator_id.map(|id| (id, Instant::now(), sidebar_fp));
        Ok(())
    }

    /// Learns or updates the right-sidebar [`SidebarPortraitSignature`] associated with
    /// `resonator_id` so subsequent cross-tab scans (`Weapon`, `Forte`, `Resonance Chain`,
    /// `Echoes`) can automatically recognize this Resonator without re-visiting Overview.
    pub fn remember_sidebar_portrait(
        &self,
        resonator_id: &str,
        signature: SidebarPortraitSignature,
    ) -> Result<(), IpcError> {
        let trimmed = resonator_id.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let mut guard = self.sidebar_portrait_cache.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("sidebar_portrait_cache mutex poisoned: {err}"),
            )
        })?;
        guard.insert(trimmed.to_string(), signature);
        Ok(())
    }

    /// Queries the learned right-sidebar portrait cache for a confident match to `signature`.
    pub fn match_sidebar_portrait(
        &self,
        signature: &SidebarPortraitSignature,
    ) -> Result<Option<String>, IpcError> {
        let guard = self.sidebar_portrait_cache.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("sidebar_portrait_cache mutex poisoned: {err}"),
            )
        })?;
        if guard.is_empty() {
            return Ok(None);
        }
        let mut entries: Vec<(String, SidebarPortraitSignature)> =
            guard.iter().map(|(id, &sig)| (id.clone(), sig)).collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(match_sidebar_portrait_signature(signature, &entries).map(str::to_string))
    }

    /// Clears all learned right-sidebar portrait signatures.
    pub fn clear_sidebar_portrait_cache(&self) -> Result<(), IpcError> {
        let mut guard = self.sidebar_portrait_cache.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("sidebar_portrait_cache mutex poisoned: {err}"),
            )
        })?;
        guard.clear();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn set_last_scanned_resonator_id_at(
        &self,
        resonator_id: Option<String>,
        recorded_at: Instant,
    ) -> Result<(), IpcError> {
        let mut guard = self.last_scanned_resonator_id.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("last_scanned_resonator_id mutex poisoned: {err}"),
            )
        })?;
        *guard = resonator_id.map(|id| (id, recorded_at, None));
        Ok(())
    }

    /// Returns `true` if a live telemetry worker is currently registered.
    pub fn is_telemetry_running(&self) -> Result<bool, IpcError> {
        self.telemetry_stop
            .lock()
            .map(|guard| guard.is_some())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_stop mutex poisoned: {err}"),
                )
            })
    }

    /// Atomically checks and reserves the live telemetry worker slot under a single lock.
    ///
    /// Returns `Ok(Some(stop_flag))` when the slot was idle and is now reserved, or `Ok(None)`
    /// if another live telemetry worker is already running or being started.
    pub fn try_reserve_telemetry_stop(&self) -> Result<Option<Arc<AtomicBool>>, IpcError> {
        let mut stop_guard = self.telemetry_stop.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("telemetry_stop mutex poisoned: {err}"),
            )
        })?;
        if stop_guard.is_some() {
            return Ok(None);
        }
        let flag = Arc::new(AtomicBool::new(false));
        *stop_guard = Some(Arc::clone(&flag));
        Ok(Some(flag))
    }

    /// Releases a previously reserved live telemetry stop flag if startup fails before spawning.
    pub fn release_telemetry_stop(&self, expected_stop: &Arc<AtomicBool>) {
        if let Ok(mut stop_guard) = self.telemetry_stop.lock() {
            if stop_guard
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, expected_stop))
            {
                let _ = stop_guard.take();
            }
        }
    }

    /// Attaches a spawned live telemetry [`JoinHandle`] to its reserved stop flag.
    ///
    /// If `stop_telemetry_worker` ran concurrently while the thread was spawning, signals stop
    /// and joins the newly spawned thread cleanly so it never detaches.
    pub fn attach_telemetry_worker(
        &self,
        expected_stop: &Arc<AtomicBool>,
        join_handle: JoinHandle<CollectedLiveTelemetry>,
    ) -> Result<(), IpcError> {
        let attached = {
            let stop_guard = self.telemetry_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_stop mutex poisoned: {err}"),
                )
            })?;
            let mut worker_guard = self.telemetry_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_worker mutex poisoned: {err}"),
                )
            })?;
            if stop_guard
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, expected_stop))
            {
                *worker_guard = Some(join_handle);
                None
            } else {
                Some(join_handle)
            }
        };

        if let Some(unattached) = attached {
            expected_stop.store(true, Ordering::SeqCst);
            let _ = unattached.join();
        }
        Ok(())
    }

    /// Stops and joins the active live telemetry worker, returning its collected telemetry if running.
    pub fn stop_telemetry_worker(&self) -> Result<Option<CollectedLiveTelemetry>, IpcError> {
        let (stop_flag, handle) = {
            let mut stop_guard = self.telemetry_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_stop mutex poisoned: {err}"),
                )
            })?;
            let mut worker_guard = self.telemetry_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_worker mutex poisoned: {err}"),
                )
            })?;
            (stop_guard.take(), worker_guard.take())
        };

        let Some(flag) = stop_flag else {
            return Ok(None);
        };
        flag.store(true, Ordering::SeqCst);

        match handle {
            Some(join_handle) => join_handle.join().map(Some).map_err(|_| {
                IpcError::new(
                    "WORKER_PANICKED",
                    "live telemetry background thread terminated unexpectedly",
                )
            }),
            None => Ok(None),
        }
    }

    /// Returns `true` if the passive watch-and-scan worker is currently active.
    pub fn is_scanner_running(&self) -> Result<bool, IpcError> {
        self.scanner_stop
            .lock()
            .map(|guard| guard.is_some())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_stop mutex poisoned: {err}"),
                )
            })
    }

    /// Returns the currently active Watch & Scan scanner mode (`Some("echoes")`, `Some("roster")`, `Some("weapons")`, or `None`).
    pub fn active_watch_scanner(&self) -> Result<Option<String>, IpcError> {
        self.active_watch_scanner
            .lock()
            .map(|guard| guard.clone())
            .map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("active_watch_scanner mutex poisoned: {err}"),
                )
            })
    }

    /// Updates the tracked active Watch & Scan scanner mode (`Some("echoes")`, `Some("roster")`, `Some("weapons")`, or `None`).
    pub fn set_active_watch_scanner(&self, kind: Option<&str>) -> Result<(), IpcError> {
        let mut guard = self.active_watch_scanner.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("active_watch_scanner mutex poisoned: {err}"),
            )
        })?;
        *guard = kind.map(str::to_string);
        Ok(())
    }

    /// Atomically checks and reserves the passive scanner worker slot under a single lock,
    /// recording the active scanner kind (`"echoes"`, `"roster"`, or `"weapons"`) when provided.
    pub fn try_reserve_scanner_stop_for(
        &self,
        kind: &str,
    ) -> Result<Option<Arc<AtomicBool>>, IpcError> {
        let mut stop_guard = self.scanner_stop.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("scanner_stop mutex poisoned: {err}"),
            )
        })?;
        if stop_guard.is_some() {
            return Ok(None);
        }
        let flag = Arc::new(AtomicBool::new(false));
        *stop_guard = Some(Arc::clone(&flag));
        if let Ok(mut kind_guard) = self.active_watch_scanner.lock() {
            *kind_guard = Some(kind.to_string());
        }
        Ok(Some(flag))
    }

    /// Atomically checks and reserves the passive Echo scanner worker slot under a single lock.
    ///
    /// Returns `Ok(Some(stop_flag))` when idle and now reserved, or `Ok(None)` if already active.
    pub fn try_reserve_scanner_stop(&self) -> Result<Option<Arc<AtomicBool>>, IpcError> {
        let mut stop_guard = self.scanner_stop.lock().map_err(|err| {
            IpcError::new(
                "STATE_LOCK_POISONED",
                format!("scanner_stop mutex poisoned: {err}"),
            )
        })?;
        if stop_guard.is_some() {
            return Ok(None);
        }
        let flag = Arc::new(AtomicBool::new(false));
        *stop_guard = Some(Arc::clone(&flag));
        Ok(Some(flag))
    }

    /// Releases a previously reserved passive Echo scanner stop flag if startup fails before spawning.
    pub fn release_scanner_stop(&self, expected_stop: &Arc<AtomicBool>) {
        if let Ok(mut stop_guard) = self.scanner_stop.lock() {
            if stop_guard
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, expected_stop))
            {
                let _ = stop_guard.take();
                if let Ok(mut kind_guard) = self.active_watch_scanner.lock() {
                    *kind_guard = None;
                }
            }
        }
    }

    /// Attaches a spawned passive Echo scanner [`JoinHandle`] to its reserved stop flag.
    ///
    /// If `stop_scanner_worker` ran concurrently while the thread was spawning, signals stop
    /// and joins the newly spawned thread cleanly so it never detaches.
    pub fn attach_scanner_worker(
        &self,
        expected_stop: &Arc<AtomicBool>,
        join_handle: JoinHandle<()>,
    ) -> Result<(), IpcError> {
        let attached = {
            let stop_guard = self.scanner_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_stop mutex poisoned: {err}"),
                )
            })?;
            let mut worker_guard = self.scanner_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_worker mutex poisoned: {err}"),
                )
            })?;
            if stop_guard
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, expected_stop))
            {
                *worker_guard = Some(join_handle);
                None
            } else {
                Some(join_handle)
            }
        };

        if let Some(unattached) = attached {
            expected_stop.store(true, Ordering::SeqCst);
            let _ = unattached.join();
        }
        Ok(())
    }

    /// Stops and joins the active passive Echo scanner worker.
    /// Returns `Ok(true)` if a worker was running and stopped, `Ok(false)` if none was active.
    pub fn stop_scanner_worker(&self) -> Result<bool, IpcError> {
        let (stop_flag, handle) = {
            let mut stop_guard = self.scanner_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_stop mutex poisoned: {err}"),
                )
            })?;
            let mut worker_guard = self.scanner_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_worker mutex poisoned: {err}"),
                )
            })?;
            if let Ok(mut kind_guard) = self.active_watch_scanner.lock() {
                *kind_guard = None;
            }
            (stop_guard.take(), worker_guard.take())
        };

        let Some(flag) = stop_flag else {
            return Ok(false);
        };
        flag.store(true, Ordering::SeqCst);

        if let Some(join_handle) = handle {
            let _ = join_handle.join();
        }
        Ok(true)
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        let telemetry_handle = {
            let stop_flag = self
                .telemetry_stop
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Some(flag) = stop_flag {
                flag.store(true, Ordering::SeqCst);
            }
            self.telemetry_worker
                .lock()
                .ok()
                .and_then(|mut guard| guard.take())
        };

        let scanner_handle = {
            let stop_flag = self
                .scanner_stop
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());
            if let Ok(mut kind_guard) = self.active_watch_scanner.lock() {
                *kind_guard = None;
            }
            if let Some(flag) = stop_flag {
                flag.store(true, Ordering::SeqCst);
            }
            self.scanner_worker
                .lock()
                .ok()
                .and_then(|mut guard| guard.take())
        };

        if let Some(handle) = telemetry_handle {
            let _ = handle.join();
        }
        if let Some(handle) = scanner_handle {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::thread;
    use std::time::Duration;

    use super::*;

    fn test_state() -> AppState {
        let repo = SqliteRepository::open_in_memory().expect("in-memory sqlite repo");
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data/v1");
        let dataset = StaticDataset::load_from_dir(&data_dir).expect("load data/v1 static dataset");
        AppState::new(repo, dataset)
    }

    #[test]
    fn worker_slot_reservation_is_atomic_and_releases_cleanly() {
        let state = test_state();

        let first = state
            .try_reserve_telemetry_stop()
            .expect("reserve telemetry")
            .expect("slot should be free");
        assert!(state.is_telemetry_running().expect("running check"));
        assert!(state
            .try_reserve_telemetry_stop()
            .expect("second reserve")
            .is_none());

        state.release_telemetry_stop(&first);
        assert!(!state.is_telemetry_running().expect("released check"));
        assert!(state
            .try_reserve_telemetry_stop()
            .expect("re-reserve after release")
            .is_some());

        let scan_first = state
            .try_reserve_scanner_stop()
            .expect("reserve scanner")
            .expect("scanner slot free");
        assert!(state.is_scanner_running().expect("scanner running"));
        assert!(state
            .try_reserve_scanner_stop()
            .expect("second scanner reserve")
            .is_none());
        state.release_scanner_stop(&scan_first);
        assert!(!state.is_scanner_running().expect("scanner released"));

        let weapon_scan = state
            .try_reserve_scanner_stop_for("weapons")
            .expect("reserve weapons scanner")
            .expect("weapons scanner slot free");
        assert_eq!(
            state
                .active_watch_scanner()
                .expect("active weapons scanner")
                .as_deref(),
            Some("weapons")
        );
        assert!(state
            .try_reserve_scanner_stop_for("roster")
            .expect("contending scanner reserve")
            .is_none());
        assert!(state.stop_scanner_worker().expect("stop weapons scanner"));
        assert!(weapon_scan.load(Ordering::SeqCst));
        assert_eq!(
            state
                .active_watch_scanner()
                .expect("cleared weapons scanner"),
            None
        );
    }

    #[test]
    fn drop_signals_and_joins_active_worker_threads_deterministically() {
        let telemetry_exited = Arc::new(AtomicBool::new(false));
        let scanner_exited = Arc::new(AtomicBool::new(false));

        {
            let state = test_state();

            let t_stop = state
                .try_reserve_telemetry_stop()
                .expect("reserve telemetry")
                .expect("telemetry free");
            let t_stop_worker = Arc::clone(&t_stop);
            let t_exited_worker = Arc::clone(&telemetry_exited);
            let t_handle = thread::spawn(move || {
                while !t_stop_worker.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                t_exited_worker.store(true, Ordering::SeqCst);
                CollectedLiveTelemetry {
                    mode: EndgameMode::Toa,
                    auto_mode: false,
                    floor_id: None,
                    floor_name: "Test".to_string(),
                    team_id: None,
                    total_boss_hp: None,
                    three_star_time_limit_secs: None,
                    theoretical_team_dps: None,
                    target_rotation_secs: 25.0,
                    member_names: ["A".to_string(), "B".to_string(), "C".to_string()],
                    whiwa_target_s_score: None,
                    samples: Vec::new(),
                    inputs: Vec::new(),
                    recorded_frames: Vec::new(),
                }
            });
            state
                .attach_telemetry_worker(&t_stop, t_handle)
                .expect("attach telemetry");

            let s_stop = state
                .try_reserve_scanner_stop()
                .expect("reserve scanner")
                .expect("scanner free");
            let s_stop_worker = Arc::clone(&s_stop);
            let s_exited_worker = Arc::clone(&scanner_exited);
            let s_handle = thread::spawn(move || {
                while !s_stop_worker.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
                s_exited_worker.store(true, Ordering::SeqCst);
            });
            state
                .attach_scanner_worker(&s_stop, s_handle)
                .expect("attach scanner");
        }

        // AppState::drop must have signalled and joined both threads before returning.
        assert!(telemetry_exited.load(Ordering::SeqCst));
        assert!(scanner_exited.load(Ordering::SeqCst));
    }

    #[test]
    fn keyboard_layout_defaults_to_azerty_and_persists_in_sqlite() {
        let state = test_state();
        assert_eq!(
            state.load_keyboard_layout().expect("default layout"),
            KeyboardLayout::Azerty
        );

        state
            .save_keyboard_layout(KeyboardLayout::Qwerty)
            .expect("save qwerty");
        assert_eq!(
            state.load_keyboard_layout().expect("reloaded qwerty"),
            KeyboardLayout::Qwerty
        );

        state
            .save_keyboard_layout(KeyboardLayout::Azerty)
            .expect("save azerty");
        assert_eq!(
            state.load_keyboard_layout().expect("reloaded azerty"),
            KeyboardLayout::Azerty
        );
    }

    #[test]
    fn resolved_hud_profile_applies_valid_roi_overrides_and_ignores_invalid_ones() {
        let mut settings = CaptureSettings {
            hud_profile: "16:9".to_string(),
            roi_overrides: RoiOverrides {
                stage_timer: Some(NormalizedRect {
                    x: 0.42,
                    y: 0.08,
                    w: 0.16,
                    h: 0.07,
                }),
                echo_details_panel: Some(NormalizedRect {
                    x: 0.65,
                    y: 0.12,
                    w: 0.3500001,
                    h: 0.80,
                }),
                resonator_panel: Some(NormalizedRect {
                    x: 0.09,
                    y: 0.09,
                    w: 0.28,
                    h: 0.40,
                }),
                whiwa_score: Some(NormalizedRect {
                    x: 0.02,
                    y: 0.22,
                    w: 0.15,
                    h: 0.10,
                }),
            },
            ..CaptureSettings::default()
        };

        let resolved = resolved_hud_profile(&settings);
        assert_eq!(
            resolved.stage_timer,
            NormalizedRect {
                x: 0.42,
                y: 0.08,
                w: 0.16,
                h: 0.07,
            }
        );
        assert!((resolved.echo_details_panel.x - 0.65).abs() < 1e-6);
        assert!((resolved.echo_details_panel.y - 0.12).abs() < 1e-6);
        assert!(resolved.echo_details_panel.x + resolved.echo_details_panel.w <= 1.0);
        assert!((resolved.echo_details_panel.h - 0.80).abs() < 1e-6);
        assert!((resolved.resonator_panel.x - 0.09).abs() < 1e-6);
        assert!((resolved.resonator_panel.w - 0.28).abs() < 1e-6);
        assert!((resolved.whiwa_score.x - 0.02).abs() < 1e-6);
        assert!((resolved.whiwa_score.y - 0.22).abs() < 1e-6);
        assert_eq!(
            resolved.boss_hp_bar,
            HudCalibrationProfile::default_16_9().boss_hp_bar
        );

        // Invalid overrides (NaN, out-of-bounds, too small) fall back to the active profile default
        settings.hud_profile = "21:9".to_string();
        settings.roi_overrides = RoiOverrides {
            stage_timer: Some(NormalizedRect {
                x: f32::NAN,
                y: 0.05,
                w: 0.10,
                h: 0.05,
            }),
            echo_details_panel: Some(NormalizedRect {
                x: 0.80,
                y: 0.10,
                w: 0.35, // x + w = 1.15 > 1.0 + 1e-6
                h: 0.50,
            }),
            resonator_panel: Some(NormalizedRect {
                x: -0.1,
                y: 0.08,
                w: 0.25,
                h: 0.40,
            }),
            whiwa_score: Some(NormalizedRect {
                x: 0.01,
                y: 0.20,
                w: 0.005, // < 0.01
                h: 0.10,
            }),
        };
        let fallback = resolved_hud_profile(&settings);
        assert_eq!(
            fallback.stage_timer,
            HudCalibrationProfile::default_21_9().stage_timer
        );
        assert_eq!(
            fallback.echo_details_panel,
            HudCalibrationProfile::default_21_9().echo_details_panel
        );
        assert_eq!(
            fallback.resonator_panel,
            HudCalibrationProfile::default_21_9().resonator_panel
        );
        assert_eq!(
            fallback.whiwa_score,
            HudCalibrationProfile::default_21_9().whiwa_score
        );
    }

    #[test]
    fn legacy_capture_settings_json_without_roi_overrides_deserializes_cleanly() {
        let state = test_state();
        let legacy_json = r#"{
            "capture_target": "window:101",
            "hud_profile": "21:9",
            "hotkeys": {
                "toggle_run": "F7",
                "toggle_overlay": "F8",
                "toggle_overlay_lock": "F9",
                "scan_echo": "F10"
            }
        }"#;
        {
            let repo = state.lock_repo().expect("lock repo");
            repo.set_setting(CAPTURE_SETTINGS_KEY, legacy_json)
                .expect("write legacy json");
        }
        let loaded = state.load_capture_settings().expect("load legacy settings");
        assert_eq!(loaded.capture_target, "window:101");
        assert_eq!(loaded.hud_profile, "21:9");
        assert_eq!(loaded.roi_overrides, RoiOverrides::default());
        assert_eq!(loaded.rover_nickname, None);
    }
}
