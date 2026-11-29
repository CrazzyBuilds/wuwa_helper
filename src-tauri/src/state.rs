//! Shared Tauri managed application state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use wuwa_data::static_data::StaticDataset;
use wuwa_data::storage::SqliteRepository;
use wuwa_domain::telemetry::{
    EndgameMode, FrameTelemetrySample, InputEvent, LiveOverlaySnapshot,
};

use crate::error::IpcError;

/// SQLite `app_settings` key for the saved overlay window physical X coordinate.
pub const OVERLAY_POS_X_KEY: &str = "overlay_pos_x";
/// SQLite `app_settings` key for the saved overlay window physical Y coordinate.
pub const OVERLAY_POS_Y_KEY: &str = "overlay_pos_y";

/// Collected telemetry payload produced when a live telemetry session stops.
#[derive(Debug, Clone)]
pub struct CollectedLiveTelemetry {
    /// Endgame mode configured for the run.
    pub mode: EndgameMode,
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
    telemetry_stop: Mutex<Option<Arc<AtomicBool>>>,
    telemetry_worker: Mutex<Option<JoinHandle<CollectedLiveTelemetry>>>,
    scanner_stop: Mutex<Option<Arc<AtomicBool>>>,
    scanner_worker: Mutex<Option<JoinHandle<()>>>,
    latest_overlay_snapshot: Mutex<Option<LiveOverlaySnapshot>>,
}

impl AppState {
    /// Creates a new [`AppState`] wrapping a local SQLite repository and loaded static dataset.
    #[must_use]
    pub fn new(repo: SqliteRepository, dataset: StaticDataset) -> Self {
        Self {
            repo: Mutex::new(repo),
            dataset,
            overlay_locked: Mutex::new(true),
            telemetry_stop: Mutex::new(None),
            telemetry_worker: Mutex::new(None),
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

    /// Registers a newly spawned live telemetry worker and its stop flag.
    pub fn register_telemetry_worker(
        &self,
        stop_flag: Arc<AtomicBool>,
        join_handle: JoinHandle<CollectedLiveTelemetry>,
    ) -> Result<(), IpcError> {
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
        *stop_guard = Some(stop_flag);
        *worker_guard = Some(join_handle);
        Ok(())
    }

    /// Stops and joins the active live telemetry worker, returning its collected telemetry if running.
    pub fn stop_telemetry_worker(&self) -> Result<Option<CollectedLiveTelemetry>, IpcError> {
        let stop_flag = {
            let mut guard = self.telemetry_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_stop mutex poisoned: {err}"),
                )
            })?;
            guard.take()
        };

        let Some(flag) = stop_flag else {
            return Ok(None);
        };
        flag.store(true, Ordering::SeqCst);

        let handle = {
            let mut guard = self.telemetry_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("telemetry_worker mutex poisoned: {err}"),
                )
            })?;
            guard.take()
        };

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

    /// Registers a newly spawned passive Echo scanner worker and its stop flag.
    pub fn register_scanner_worker(
        &self,
        stop_flag: Arc<AtomicBool>,
        join_handle: JoinHandle<()>,
    ) -> Result<(), IpcError> {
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
        *stop_guard = Some(stop_flag);
        *worker_guard = Some(join_handle);
        Ok(())
    }

    /// Stops and joins the active passive Echo scanner worker.
    /// Returns `Ok(true)` if a worker was running and stopped, `Ok(false)` if none was active.
    pub fn stop_scanner_worker(&self) -> Result<bool, IpcError> {
        let stop_flag = {
            let mut guard = self.scanner_stop.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_stop mutex poisoned: {err}"),
                )
            })?;
            guard.take()
        };

        let Some(flag) = stop_flag else {
            return Ok(false);
        };
        flag.store(true, Ordering::SeqCst);

        let handle = {
            let mut guard = self.scanner_worker.lock().map_err(|err| {
                IpcError::new(
                    "STATE_LOCK_POISONED",
                    format!("scanner_worker mutex poisoned: {err}"),
                )
            })?;
            guard.take()
        };

        if let Some(join_handle) = handle {
            let _ = join_handle.join();
        }
        Ok(true)
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.telemetry_stop.lock() {
            if let Some(flag) = guard.take() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        if let Ok(mut guard) = self.scanner_stop.lock() {
            if let Some(flag) = guard.take() {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }
}
