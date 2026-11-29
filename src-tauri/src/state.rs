//! Shared Tauri managed application state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use wuwa_capture::roi::HudCalibrationProfile;
use wuwa_data::static_data::StaticDataset;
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
/// Tauri event emitted to dashboard and overlay windows whenever [`OverlaySettings`] change.
pub const SETTINGS_OVERLAY_CHANGED_EVENT: &str = "settings://overlay-changed";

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

/// Persisted screen capture target, HUD aspect-ratio profile, and global shortcut settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureSettings {
    /// Capture target identifier (`"auto"`, `"window:<id>"`, or `"monitor:<id>"`).
    pub capture_target: String,
    /// HUD ROI aspect-ratio profile (`"16:9"` or `"21:9"`).
    pub hud_profile: String,
    /// Configured global shortcut bindings.
    pub hotkeys: HotkeyConfig,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            capture_target: "auto".to_string(),
            hud_profile: "16:9".to_string(),
            hotkeys: HotkeyConfig::default(),
        }
    }
}

/// Persisted visual appearance and metric visibility settings for the Overlay HUD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// Overlay card opacity in `0.45..=1.0` (default `0.90`).
    pub opacity: f64,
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
            opacity: 0.90,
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
    parsed.opacity = if parsed.opacity.is_finite() {
        parsed.opacity.clamp(0.45, 1.0)
    } else {
        OverlaySettings::default().opacity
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
}

/// Managed application state shared across Tauri IPC commands.
pub struct AppState {
    repo: Mutex<SqliteRepository>,
    dataset: StaticDataset,
    overlay_locked: Mutex<bool>,
    active_hotkeys: Mutex<HotkeyConfig>,
    telemetry_stop: Mutex<Option<Arc<AtomicBool>>>,
    telemetry_worker: Mutex<Option<JoinHandle<CollectedLiveTelemetry>>>,
    last_telemetry_request: Mutex<Option<StartLiveTelemetryRequest>>,
    scanner_stop: Mutex<Option<Arc<AtomicBool>>>,
    scanner_worker: Mutex<Option<JoinHandle<()>>>,
    latest_overlay_snapshot: Mutex<Option<LiveOverlaySnapshot>>,
}

impl AppState {
    /// Creates a new [`AppState`] wrapping a local SQLite repository and loaded static dataset.
    #[must_use]
    pub fn new(repo: SqliteRepository, dataset: StaticDataset) -> Self {
        let initial_hotkeys = parse_persisted_capture_settings(
            repo.get_setting(CAPTURE_SETTINGS_KEY).ok().flatten(),
        )
        .hotkeys;

        Self {
            repo: Mutex::new(repo),
            dataset,
            overlay_locked: Mutex::new(true),
            active_hotkeys: Mutex::new(initial_hotkeys),
            telemetry_stop: Mutex::new(None),
            telemetry_worker: Mutex::new(None),
            last_telemetry_request: Mutex::new(None),
            scanner_stop: Mutex::new(None),
            scanner_worker: Mutex::new(None),
            latest_overlay_snapshot: Mutex::new(None),
        }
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

    /// Returns `true` if the passive watch-and-scan Echo worker is currently active.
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
}
