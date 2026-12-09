//! Structured IPC error payload returned across the Tauri command boundary.

use std::fmt;

use serde::{Deserialize, Serialize};
use wuwa_capture::ports::CaptureError;
use wuwa_data::error::DataError;
use wuwa_domain::error::DomainError;

/// Typed error returned to the frontend from all Tauri IPC commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcError {
    /// Stable `SCREAMING_SNAKE_CASE` machine-readable error code.
    pub code: String,
    /// Human-readable error message with context.
    pub message: String,
}

impl IpcError {
    /// Constructs a new [`IpcError`] with a stable code and message.
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    /// Constructs an `INVALID_INPUT` [`IpcError`] with a human-readable message.
    #[must_use]
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new("INVALID_INPUT", message)
    }
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for IpcError {}

impl From<DomainError> for IpcError {
    fn from(err: DomainError) -> Self {
        let code = match &err {
            DomainError::InvalidStat { .. } => "INVALID_STAT",
            DomainError::InvalidLevel(_) => "INVALID_LEVEL",
            DomainError::InvalidStacks(_) => "INVALID_STACKS",
            DomainError::CostBudgetExceeded { .. } => "COST_BUDGET_EXCEEDED",
            DomainError::DuplicateSubstat { .. } => "DUPLICATE_SUBSTAT",
            DomainError::TooManySubstats { .. } => "TOO_MANY_SUBSTATS",
            DomainError::InvalidEchoConstraint(_) => "INVALID_ECHO_CONSTRAINT",
            DomainError::NoValidLoadout => "NO_VALID_LOADOUT",
            DomainError::InvalidInput(_) => "INVALID_INPUT",
        };
        Self::new(code, err.to_string())
    }
}

impl From<DataError> for IpcError {
    fn from(err: DataError) -> Self {
        match err {
            DataError::Domain(domain_err) => Self::from(domain_err),
            DataError::Io { .. } => Self::new("DATA_IO_ERROR", err.to_string()),
            DataError::Json { .. } => Self::new("DATA_JSON_ERROR", err.to_string()),
            DataError::Validation(_) => Self::new("DATA_VALIDATION", err.to_string()),
            DataError::Database(_) => Self::new("STORAGE_ERROR", err.to_string()),
            DataError::NotFound { .. } => Self::new("NOT_FOUND", err.to_string()),
        }
    }
}

impl From<CaptureError> for IpcError {
    fn from(err: CaptureError) -> Self {
        let code = match &err {
            CaptureError::Unavailable(_) => "CAPTURE_UNAVAILABLE",
            CaptureError::InvalidFrame { .. } => "INVALID_FRAME",
            CaptureError::OcrFailed(_) => "OCR_FAILED",
        };
        Self::new(code, err.to_string())
    }
}

impl From<tauri::Error> for IpcError {
    fn from(err: tauri::Error) -> Self {
        Self::new("TAURI_RUNTIME_ERROR", err.to_string())
    }
}
