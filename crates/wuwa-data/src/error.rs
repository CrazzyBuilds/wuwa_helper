//! Error types for `wuwa-data` static dataset loading and SQLite persistence.

use std::path::PathBuf;

use thiserror::Error;
use wuwa_domain::error::DomainError;

/// Errors returned when loading static JSON game datasets or accessing local SQLite storage.
#[derive(Debug, Error)]
pub enum DataError {
    /// Filesystem I/O failure while reading or opening a path.
    #[error("I/O error for '{}': {source}", path.display())]
    Io {
        /// Path involved in the I/O operation.
        path: PathBuf,
        /// Underlying operating-system error.
        #[source]
        source: std::io::Error,
    },

    /// JSON serialization or deserialization failure.
    #[error("JSON error for '{}': {source}", path.display())]
    Json {
        /// File path or logical storage location associated with the JSON payload.
        path: PathBuf,
        /// Underlying `serde_json` error.
        #[source]
        source: serde_json::Error,
    },

    /// Dataset or storage invariant validation failure.
    #[error("validation error: {0}")]
    Validation(String),

    /// Propagated core domain invariant failure from `wuwa-domain`.
    #[error("domain error: {0}")]
    Domain(#[from] DomainError),

    /// Underlying SQLite database error.
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    /// Requested entity could not be found by identifier.
    #[error("{entity} not found: '{id}'")]
    NotFound {
        /// Kind of entity that was looked up (e.g., `"resonator"`, `"weapon"`).
        entity: &'static str,
        /// Identifier that was not found.
        id: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages_include_relevant_context() {
        let io_err = DataError::Io {
            path: PathBuf::from("data/v1/resonators.json"),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "missing file"),
        };
        assert!(io_err.to_string().contains("data/v1/resonators.json"));

        let json_source =
            serde_json::from_str::<serde_json::Value>("{bad").expect_err("invalid json");
        let json_err = DataError::Json {
            path: PathBuf::from("data/v1/weapons.json"),
            source: json_source,
        };
        assert!(json_err.to_string().contains("data/v1/weapons.json"));

        let val_err = DataError::Validation("duplicate id 'jinhsi'".to_string());
        assert!(val_err.to_string().contains("jinhsi"));

        let dom_err = DataError::from(DomainError::InvalidLevel(0));
        assert!(dom_err.to_string().contains("invalid level: 0"));

        let not_found = DataError::NotFound {
            entity: "resonator",
            id: "unknown".to_string(),
        };
        assert!(not_found.to_string().contains("resonator"));
        assert!(not_found.to_string().contains("unknown"));
    }
}
