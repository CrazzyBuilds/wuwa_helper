//! Error types for the `wuwa-domain` core engine.

use thiserror::Error;

/// Domain-level validation and optimization errors.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum DomainError {
    /// A numeric stat or parameter is non-finite or outside its valid domain.
    #[error("invalid stat '{field}': {value}")]
    InvalidStat {
        /// Name of the invalid stat field.
        field: &'static str,
        /// The offending numeric value.
        value: f64,
    },

    /// A resonator or enemy level is outside the valid range `1..=120`.
    #[error("invalid level: {0} (expected 1..=120)")]
    InvalidLevel(u8),

    /// A negative status stack count is zero or otherwise invalid.
    #[error("invalid stacks: {0} (expected >= 1)")]
    InvalidStacks(u32),

    /// An echo loadout exceeds the configured cost budget.
    #[error("echo cost budget exceeded: {actual} > {max}")]
    CostBudgetExceeded {
        /// Actual total cost of the loadout.
        actual: u8,
        /// Maximum permitted cost.
        max: u8,
    },

    /// An echo contains more than one substat roll of the same kind.
    #[error("duplicate substat '{substat}' on echo '{echo_id}'")]
    DuplicateSubstat {
        /// Identifier of the invalid echo.
        echo_id: String,
        /// Human-readable name of the duplicated substat.
        substat: String,
    },

    /// An echo contains more than the maximum allowed 5 substats.
    #[error("too many substats on echo '{echo_id}': {count} (max 5)")]
    TooManySubstats {
        /// Identifier of the invalid echo.
        echo_id: String,
        /// Actual number of substats present on the echo.
        count: usize,
    },

    /// An optimizer constraint is invalid or contradictory.
    #[error("invalid echo optimizer constraint: {0}")]
    InvalidEchoConstraint(String),

    /// No echo combination satisfies all optimizer constraints.
    #[error("no valid echo loadout satisfies constraints")]
    NoValidLoadout,

    /// A domain input parameter violates a structural or semantic invariant.
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_messages_include_context() {
        let err = DomainError::InvalidStat {
            field: "crit_dmg_multiplier",
            value: 0.5,
        };
        assert!(err.to_string().contains("crit_dmg_multiplier"));

        assert!(DomainError::InvalidLevel(0).to_string().contains("0"));
        assert!(DomainError::InvalidStacks(0).to_string().contains("0"));
        assert!(DomainError::CostBudgetExceeded {
            actual: 13,
            max: 12
        }
        .to_string()
        .contains("13 > 12"));
        assert!(DomainError::DuplicateSubstat {
            echo_id: "e1".to_string(),
            substat: "CritRate".to_string(),
        }
        .to_string()
        .contains("e1"));
        assert!(DomainError::TooManySubstats {
            echo_id: "e2".to_string(),
            count: 6,
        }
        .to_string()
        .contains("6"));
        assert!(
            DomainError::InvalidEchoConstraint("3p + 3p > 5".to_string())
                .to_string()
                .contains("3p + 3p > 5")
        );
        assert!(!DomainError::NoValidLoadout.to_string().is_empty());
        assert!(
            DomainError::InvalidInput("quantity must be >= 1".to_string())
                .to_string()
                .contains("quantity")
        );
    }
}
