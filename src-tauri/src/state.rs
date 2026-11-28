//! Shared Tauri managed application state.

use std::sync::{Mutex, MutexGuard};

use wuwa_data::static_data::StaticDataset;
use wuwa_data::storage::SqliteRepository;

use crate::error::IpcError;

/// Managed application state shared across Tauri IPC commands.
pub struct AppState {
    repo: Mutex<SqliteRepository>,
    dataset: StaticDataset,
}

impl AppState {
    /// Creates a new [`AppState`] wrapping a local SQLite repository and loaded static dataset.
    #[must_use]
    pub fn new(repo: SqliteRepository, dataset: StaticDataset) -> Self {
        Self {
            repo: Mutex::new(repo),
            dataset,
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
}
