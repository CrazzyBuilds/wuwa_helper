//! Core Wuthering Waves domain models: elements, scaling stats, enemies, resonators, and weapons.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Elemental attribute in Wuthering Waves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Element {
    /// Glacio (ice).
    Glacio,
    /// Fusion (fire).
    Fusion,
    /// Electro (lightning).
    Electro,
    /// Aero (wind).
    Aero,
    /// Spectro (light).
    Spectro,
    /// Havoc (dark).
    Havoc,
}

/// Primary stat used to scale an ability's base damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScalingStat {
    /// Scales with Attack.
    Atk,
    /// Scales with Max HP.
    Hp,
    /// Scales with Defense.
    Def,
}

/// Ability damage classification used for skill-type DMG bonuses and amplification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DamageKind {
    /// Basic Attack damage.
    Basic,
    /// Heavy Attack damage.
    Heavy,
    /// Resonance Skill damage.
    Skill,
    /// Resonance Liberation damage.
    Liberation,
    /// Intro Skill damage.
    Intro,
    /// Outro Skill damage.
    Outro,
    /// Echo Skill damage.
    Echo,
    /// Coordinated Attack damage.
    Coordinated,
}

/// Target enemy combat profile for defense and resistance calculations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EnemyProfile {
    /// Enemy level (`1..=120`).
    pub level: u8,
    /// Enemy base elemental resistance as a decimal (e.g., `0.10` for 10%).
    pub base_resistance: f64,
    /// Total resistance shred applied to the enemy as a decimal (e.g., `0.10` for 10% shred).
    pub resistance_shred: f64,
    /// Fractional DEF ignore from the attacker's hit (e.g., `0.18` for 18%).
    pub def_ignore: f64,
    /// Fractional DEF reduction debuff applied to the enemy (e.g., `0.20` for 20%).
    pub def_reduction: f64,
}

impl EnemyProfile {
    /// Creates a standard enemy profile with zero resistance shred, DEF ignore, and DEF reduction.
    #[must_use]
    pub fn standard(level: u8, base_resistance: f64) -> Self {
        Self {
            level,
            base_resistance,
            resistance_shred: 0.0,
            def_ignore: 0.0,
            def_reduction: 0.0,
        }
    }

    /// Creates and validates a standard enemy profile (`level` in `1..=120`, finite `base_resistance`).
    pub fn try_new(level: u8, base_resistance: f64) -> Result<Self, DomainError> {
        let profile = Self::standard(level, base_resistance);
        profile.validate()?;
        Ok(profile)
    }

    /// Validates that level is in `1..=120` and all numeric resistance/DEF fields are finite.
    pub fn validate(&self) -> Result<(), DomainError> {
        if !(1..=120).contains(&self.level) {
            return Err(DomainError::InvalidLevel(self.level));
        }
        if !self.base_resistance.is_finite() {
            return Err(DomainError::InvalidStat {
                field: "base_resistance",
                value: self.base_resistance,
            });
        }
        if !self.resistance_shred.is_finite() {
            return Err(DomainError::InvalidStat {
                field: "resistance_shred",
                value: self.resistance_shred,
            });
        }
        if !self.def_ignore.is_finite() || self.def_ignore < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "def_ignore",
                value: self.def_ignore,
            });
        }
        if !self.def_reduction.is_finite() || self.def_reduction < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "def_reduction",
                value: self.def_reduction,
            });
        }
        Ok(())
    }

    /// Computes enemy base defense: `8 * level + 792`.
    #[must_use]
    pub fn defense(&self) -> f64 {
        8.0 * f64::from(self.level) + 792.0
    }

    /// Computes effective enemy resistance after resistance shred.
    #[must_use]
    pub fn effective_resistance(&self) -> f64 {
        self.base_resistance - self.resistance_shred
    }
}

/// Base statistics of a playable Resonator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResonatorStats {
    /// Stable unique identifier (e.g., `"jinhsi"`).
    pub id: String,
    /// Display name (e.g., `"Jinhsi"`).
    pub name: String,
    /// Resonator's elemental attribute.
    pub element: Element,
    /// Character level (`1..=90`, or up to `120` for trials).
    pub level: u8,
    /// Base ATK at current level/ascension.
    pub base_atk: f64,
    /// Base HP at current level/ascension.
    pub base_hp: f64,
    /// Base DEF at current level/ascension.
    pub base_def: f64,
    /// Base Crit Rate as a decimal (typically `0.05`).
    pub base_crit_rate: f64,
    /// Base Crit DMG multiplier as a decimal (typically `1.50` for 150% in-game Crit DMG).
    pub base_crit_dmg: f64,
    /// Base Energy Regen as a decimal (typically `1.00` for 100%).
    pub base_energy_regen: f64,
}

/// Statistics of an equipped Weapon.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WeaponStats {
    /// Stable unique identifier (e.g., `"ages_of_harvest"`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Weapon base ATK added to resonator base ATK.
    pub base_atk: f64,
    /// Bonus ATK% as a decimal.
    pub atk_pct: f64,
    /// Bonus HP% as a decimal (e.g., `0.89` for +89% HP on HP-scaling weapons).
    #[serde(default)]
    pub hp_pct: f64,
    /// Bonus DEF% as a decimal.
    #[serde(default)]
    pub def_pct: f64,
    /// Bonus Crit Rate as a decimal.
    pub crit_rate: f64,
    /// Bonus Crit DMG as a decimal.
    pub crit_dmg: f64,
    /// Bonus Energy Regen as a decimal.
    pub energy_regen: f64,
    /// Passive all-type/elemental DMG bonus as a decimal.
    pub dmg_bonus: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemy_profile_defense_matches_wuwa_formula() {
        let lvl90 = EnemyProfile::try_new(90, 0.10).expect("valid level 90 enemy");
        assert!((lvl90.defense() - 1512.0).abs() < 1e-9);
        assert!((lvl90.effective_resistance() - 0.10).abs() < 1e-9);

        let lvl100 = EnemyProfile::standard(100, 0.20);
        assert!((lvl100.defense() - 1592.0).abs() < 1e-9);
    }

    #[test]
    fn enemy_profile_validation_rejects_invalid_level_and_non_finite_stats() {
        assert_eq!(
            EnemyProfile::try_new(0, 0.10),
            Err(DomainError::InvalidLevel(0))
        );
        assert_eq!(
            EnemyProfile::try_new(121, 0.10),
            Err(DomainError::InvalidLevel(121))
        );
        assert!(matches!(
            EnemyProfile::try_new(90, f64::NAN),
            Err(DomainError::InvalidStat {
                field: "base_resistance",
                ..
            })
        ));
        assert!(matches!(
            EnemyProfile::try_new(90, f64::INFINITY),
            Err(DomainError::InvalidStat {
                field: "base_resistance",
                ..
            })
        ));

        let mut bad = EnemyProfile::standard(90, 0.10);
        bad.def_ignore = f64::NAN;
        assert!(matches!(
            bad.validate(),
            Err(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            })
        ));

        let mut neg_ignore = EnemyProfile::standard(90, 0.10);
        neg_ignore.def_ignore = -0.10;
        assert!(matches!(
            neg_ignore.validate(),
            Err(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            })
        ));

        let mut neg_reduction = EnemyProfile::standard(90, 0.10);
        neg_reduction.def_reduction = -0.05;
        assert!(matches!(
            neg_reduction.validate(),
            Err(DomainError::InvalidStat {
                field: "def_reduction",
                ..
            })
        ));
    }
}
