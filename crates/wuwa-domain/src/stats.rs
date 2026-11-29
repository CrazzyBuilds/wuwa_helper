//! Character stat aggregation across Resonator base stats, Weapons, Echoes, and active buffs.

use serde::{Deserialize, Serialize};

use crate::echo::{Echo, MainStatKind, SubstatKind};
use crate::error::DomainError;
use crate::model::{DamageKind, ResonatorStats, ScalingStat, WeaponStats};

/// Temporary or team-wide combat buffs active during a rotation step.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveBuffs {
    /// Additive ATK% buff as a decimal (e.g., `0.20` for +20% ATK).
    pub atk_pct: f64,
    /// Flat ATK buff.
    pub flat_atk: f64,
    /// Additive HP% buff as a decimal.
    pub hp_pct: f64,
    /// Flat HP buff.
    pub flat_hp: f64,
    /// Additive DEF% buff as a decimal.
    pub def_pct: f64,
    /// Flat DEF buff.
    pub flat_def: f64,
    /// Additive Crit Rate buff as a decimal.
    pub crit_rate: f64,
    /// Additive Crit DMG buff as a decimal.
    pub crit_dmg: f64,
    /// Additive Energy Regen buff as a decimal.
    pub energy_regen: f64,
    /// Additive Elemental / All-Type DMG% bonus as a decimal.
    pub elemental_dmg_bonus: f64,
    /// Additive Basic Attack DMG% bonus as a decimal.
    pub basic_dmg_bonus: f64,
    /// Additive Heavy Attack DMG% bonus as a decimal.
    pub heavy_dmg_bonus: f64,
    /// Additive Resonance Skill DMG% bonus as a decimal.
    pub skill_dmg_bonus: f64,
    /// Additive Resonance Liberation DMG% bonus as a decimal.
    pub liberation_dmg_bonus: f64,
    /// Multiplicative Damage Amplification / Deepen bonus as a decimal.
    pub amplification_bonus: f64,
    /// Fractional enemy DEF ignore granted by this buff (must be `>= 0.0`).
    pub def_ignore: f64,
    /// Enemy elemental resistance shred applied by this buff.
    pub res_shred: f64,
}

impl ActiveBuffs {
    /// Validates that all buff values are finite and `def_ignore` is non-negative.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_finite("atk_pct", self.atk_pct)?;
        validate_finite("flat_atk", self.flat_atk)?;
        validate_finite("hp_pct", self.hp_pct)?;
        validate_finite("flat_hp", self.flat_hp)?;
        validate_finite("def_pct", self.def_pct)?;
        validate_finite("flat_def", self.flat_def)?;
        validate_finite("crit_rate", self.crit_rate)?;
        validate_finite("crit_dmg", self.crit_dmg)?;
        validate_finite("energy_regen", self.energy_regen)?;
        validate_finite("elemental_dmg_bonus", self.elemental_dmg_bonus)?;
        validate_finite("basic_dmg_bonus", self.basic_dmg_bonus)?;
        validate_finite("heavy_dmg_bonus", self.heavy_dmg_bonus)?;
        validate_finite("skill_dmg_bonus", self.skill_dmg_bonus)?;
        validate_finite("liberation_dmg_bonus", self.liberation_dmg_bonus)?;
        validate_finite("amplification_bonus", self.amplification_bonus)?;
        validate_non_negative("def_ignore", self.def_ignore)?;
        validate_finite("res_shred", self.res_shred)?;
        Ok(())
    }
}

/// Final aggregated combat statistics for a Resonator with equipped Weapon, Echoes, and Buffs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AggregatedStats {
    /// Total effective Attack.
    pub atk: f64,
    /// Total effective Max HP.
    pub hp: f64,
    /// Total effective Defense.
    pub def: f64,
    /// Total Crit Rate as a decimal.
    pub crit_rate: f64,
    /// Total Crit DMG multiplier as a decimal (e.g., `2.50` for 250% Crit DMG).
    pub crit_dmg_multiplier: f64,
    /// Total Energy Regen as a decimal (e.g., `1.30` for 130%).
    pub energy_regen: f64,
    /// Total matching Elemental + All-Type DMG% bonus as a decimal.
    pub elemental_dmg_bonus: f64,
    /// Total Basic Attack DMG% bonus as a decimal.
    pub basic_dmg_bonus: f64,
    /// Total Heavy Attack DMG% bonus as a decimal.
    pub heavy_dmg_bonus: f64,
    /// Total Resonance Skill DMG% bonus as a decimal.
    pub skill_dmg_bonus: f64,
    /// Total Resonance Liberation DMG% bonus as a decimal.
    pub liberation_dmg_bonus: f64,
    /// Total Damage Amplification / Deepen bonus as a decimal.
    pub amplification_bonus: f64,
    /// Total DEF ignore from active buffs.
    pub def_ignore: f64,
    /// Total resistance shred from active buffs.
    pub res_shred: f64,
}

impl AggregatedStats {
    /// Returns the total effective stat value corresponding to the given [`ScalingStat`].
    #[must_use]
    pub fn scaling_stat_value(&self, scaling: ScalingStat) -> f64 {
        match scaling {
            ScalingStat::Atk => self.atk,
            ScalingStat::Hp => self.hp,
            ScalingStat::Def => self.def,
        }
    }

    /// Returns the additive skill-type DMG% bonus matching the given [`DamageKind`].
    ///
    /// Returns `0.0` for `Intro`, `Outro`, `Echo`, and `Coordinated` damage kinds.
    #[must_use]
    pub fn skill_type_dmg_bonus(&self, kind: DamageKind) -> f64 {
        match kind {
            DamageKind::Basic => self.basic_dmg_bonus,
            DamageKind::Heavy => self.heavy_dmg_bonus,
            DamageKind::Skill => self.skill_dmg_bonus,
            DamageKind::Liberation => self.liberation_dmg_bonus,
            DamageKind::Intro | DamageKind::Outro | DamageKind::Echo | DamageKind::Coordinated => {
                0.0
            }
        }
    }
}

/// Pre-summed unbuffed character stats from Resonator, Weapon, and Echo loadout.
///
/// Allows evaluating multiple [`ActiveBuffs`] snapshots (e.g., across rotation steps or inside
/// the Echo optimizer hot path) with zero heap allocations and without re-summing or re-validating
/// Echoes on every step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnbuffedStatTotals {
    /// Combined Resonator + Weapon base ATK.
    pub total_base_atk: f64,
    /// Resonator base HP.
    pub base_hp: f64,
    /// Resonator base DEF.
    pub base_def: f64,
    /// Summed ATK% from Weapon and Echoes.
    pub atk_pct: f64,
    /// Summed Flat ATK from Echoes.
    pub flat_atk: f64,
    /// Summed HP% from Echoes.
    pub hp_pct: f64,
    /// Summed Flat HP from Echoes.
    pub flat_hp: f64,
    /// Summed DEF% from Echoes.
    pub def_pct: f64,
    /// Summed Flat DEF from Echoes.
    pub flat_def: f64,
    /// Summed Crit Rate from Resonator base, Weapon, and Echoes.
    pub crit_rate: f64,
    /// Summed Crit DMG multiplier from Resonator base, Weapon, and Echoes.
    pub crit_dmg: f64,
    /// Summed Energy Regen from Resonator base, Weapon, and Echoes.
    pub energy_regen: f64,
    /// Summed matching Elemental + Weapon DMG% bonus.
    pub elemental_dmg_bonus: f64,
    /// Summed Basic Attack DMG% bonus from Echoes.
    pub basic_dmg_bonus: f64,
    /// Summed Heavy Attack DMG% bonus from Echoes.
    pub heavy_dmg_bonus: f64,
    /// Summed Resonance Skill DMG% bonus from Echoes.
    pub skill_dmg_bonus: f64,
    /// Summed Resonance Liberation DMG% bonus from Echoes.
    pub liberation_dmg_bonus: f64,
}

impl UnbuffedStatTotals {
    /// Validates Resonator, Weapon, and every Echo once, then sums unbuffed stat totals.
    pub fn from_loadout(
        resonator: &ResonatorStats,
        weapon: &WeaponStats,
        echoes: &[&Echo],
    ) -> Result<Self, DomainError> {
        validate_resonator(resonator)?;
        validate_weapon(weapon)?;
        for echo in echoes {
            echo.validate()?;
        }
        Ok(Self::from_loadout_unchecked(resonator, weapon, echoes))
    }

    /// Sums unbuffed stat totals from pre-validated Resonator, Weapon, and Echo slices
    /// without performing any heap allocations or redundant validation.
    #[must_use]
    pub fn from_loadout_unchecked(
        resonator: &ResonatorStats,
        weapon: &WeaponStats,
        echoes: &[&Echo],
    ) -> Self {
        let mut atk_pct = weapon.atk_pct;
        let mut flat_atk = 0.0;
        let mut hp_pct = 0.0;
        let mut flat_hp = 0.0;
        let mut def_pct = 0.0;
        let mut flat_def = 0.0;
        let mut echo_cr = 0.0;
        let mut echo_cd = 0.0;
        let mut echo_er = 0.0;
        let mut elemental_dmg_bonus = weapon.dmg_bonus;
        let mut basic_dmg_bonus = 0.0;
        let mut heavy_dmg_bonus = 0.0;
        let mut skill_dmg_bonus = 0.0;
        let mut liberation_dmg_bonus = 0.0;

        for echo in echoes {
            flat_atk += echo.cost.fixed_secondary_flat_atk();
            flat_hp += echo.cost.fixed_secondary_flat_hp();

            match echo.main_stat_kind {
                MainStatKind::CritRate => echo_cr += echo.main_stat_value,
                MainStatKind::CritDmg => echo_cd += echo.main_stat_value,
                MainStatKind::AtkPct => atk_pct += echo.main_stat_value,
                MainStatKind::HpPct => hp_pct += echo.main_stat_value,
                MainStatKind::DefPct => def_pct += echo.main_stat_value,
                MainStatKind::EnergyRegen => echo_er += echo.main_stat_value,
                MainStatKind::ElementalDmg(element) => {
                    if element == resonator.element {
                        elemental_dmg_bonus += echo.main_stat_value;
                    }
                }
                MainStatKind::HealingBonus => {}
            }

            for roll in &echo.substats {
                match roll.kind {
                    SubstatKind::CritRate => echo_cr += roll.value,
                    SubstatKind::CritDmg => echo_cd += roll.value,
                    SubstatKind::AtkPct => atk_pct += roll.value,
                    SubstatKind::HpPct => hp_pct += roll.value,
                    SubstatKind::DefPct => def_pct += roll.value,
                    SubstatKind::FlatAtk => flat_atk += roll.value,
                    SubstatKind::FlatHp => flat_hp += roll.value,
                    SubstatKind::FlatDef => flat_def += roll.value,
                    SubstatKind::EnergyRegen => echo_er += roll.value,
                    SubstatKind::BasicDmgPct => basic_dmg_bonus += roll.value,
                    SubstatKind::HeavyDmgPct => heavy_dmg_bonus += roll.value,
                    SubstatKind::SkillDmgPct => skill_dmg_bonus += roll.value,
                    SubstatKind::LiberationDmgPct => liberation_dmg_bonus += roll.value,
                }
            }
        }

        Self {
            total_base_atk: resonator.base_atk + weapon.base_atk,
            base_hp: resonator.base_hp,
            base_def: resonator.base_def,
            atk_pct,
            flat_atk,
            hp_pct,
            flat_hp,
            def_pct,
            flat_def,
            crit_rate: resonator.base_crit_rate + weapon.crit_rate + echo_cr,
            crit_dmg: resonator.base_crit_dmg + weapon.crit_dmg + echo_cd,
            energy_regen: resonator.base_energy_regen + weapon.energy_regen + echo_er,
            elemental_dmg_bonus,
            basic_dmg_bonus,
            heavy_dmg_bonus,
            skill_dmg_bonus,
            liberation_dmg_bonus,
        }
    }

    /// Applies pre-validated [`ActiveBuffs`] onto these unbuffed totals with zero allocations.
    #[must_use]
    pub fn with_buffs(&self, buffs: &ActiveBuffs) -> AggregatedStats {
        let atk = (self.total_base_atk * (1.0 + self.atk_pct + buffs.atk_pct)
            + self.flat_atk
            + buffs.flat_atk)
            .max(0.0);
        let hp = (self.base_hp * (1.0 + self.hp_pct + buffs.hp_pct) + self.flat_hp + buffs.flat_hp)
            .max(0.0);
        let def =
            (self.base_def * (1.0 + self.def_pct + buffs.def_pct) + self.flat_def + buffs.flat_def)
                .max(0.0);

        AggregatedStats {
            atk,
            hp,
            def,
            crit_rate: self.crit_rate + buffs.crit_rate,
            crit_dmg_multiplier: self.crit_dmg + buffs.crit_dmg,
            energy_regen: self.energy_regen + buffs.energy_regen,
            elemental_dmg_bonus: self.elemental_dmg_bonus + buffs.elemental_dmg_bonus,
            basic_dmg_bonus: self.basic_dmg_bonus + buffs.basic_dmg_bonus,
            heavy_dmg_bonus: self.heavy_dmg_bonus + buffs.heavy_dmg_bonus,
            skill_dmg_bonus: self.skill_dmg_bonus + buffs.skill_dmg_bonus,
            liberation_dmg_bonus: self.liberation_dmg_bonus + buffs.liberation_dmg_bonus,
            amplification_bonus: buffs.amplification_bonus,
            def_ignore: buffs.def_ignore,
            res_shred: buffs.res_shred,
        }
    }

    /// Validates `buffs` and applies them onto these unbuffed totals.
    pub fn try_with_buffs(&self, buffs: &ActiveBuffs) -> Result<AggregatedStats, DomainError> {
        buffs.validate()?;
        Ok(self.with_buffs(buffs))
    }
}

/// Aggregates total combat stats from a Resonator, Weapon, Echo loadout, and active buffs.
///
/// # Wuthering Waves Rules
/// - `total_base_atk = resonator.base_atk + weapon.base_atk`.
/// - `MainStatKind::ElementalDmg(el)` only adds to `elemental_dmg_bonus` when `el == resonator.element`.
/// - `weapon.dmg_bonus` adds to `elemental_dmg_bonus` (all-DMG additive bracket).
pub fn aggregate_character_stats(
    resonator: &ResonatorStats,
    weapon: &WeaponStats,
    echoes: &[&Echo],
    buffs: &ActiveBuffs,
) -> Result<AggregatedStats, DomainError> {
    let totals = UnbuffedStatTotals::from_loadout(resonator, weapon, echoes)?;
    totals.try_with_buffs(buffs)
}

pub(crate) fn validate_resonator(resonator: &ResonatorStats) -> Result<(), DomainError> {
    if !(1..=120).contains(&resonator.level) {
        return Err(DomainError::InvalidLevel(resonator.level));
    }
    validate_non_negative("base_atk", resonator.base_atk)?;
    validate_non_negative("base_hp", resonator.base_hp)?;
    validate_non_negative("base_def", resonator.base_def)?;
    validate_non_negative("base_crit_rate", resonator.base_crit_rate)?;
    if !resonator.base_crit_dmg.is_finite() || resonator.base_crit_dmg < 1.0 {
        return Err(DomainError::InvalidStat {
            field: "base_crit_dmg",
            value: resonator.base_crit_dmg,
        });
    }
    validate_non_negative("base_energy_regen", resonator.base_energy_regen)?;
    Ok(())
}

pub(crate) fn validate_weapon(weapon: &WeaponStats) -> Result<(), DomainError> {
    validate_non_negative("weapon.base_atk", weapon.base_atk)?;
    validate_finite("weapon.atk_pct", weapon.atk_pct)?;
    validate_finite("weapon.crit_rate", weapon.crit_rate)?;
    validate_finite("weapon.crit_dmg", weapon.crit_dmg)?;
    validate_finite("weapon.energy_regen", weapon.energy_regen)?;
    validate_finite("weapon.dmg_bonus", weapon.dmg_bonus)?;
    Ok(())
}

fn validate_finite(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

fn validate_non_negative(field: &'static str, value: f64) -> Result<(), DomainError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(DomainError::InvalidStat { field, value })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{EchoCost, SubstatRoll};
    use crate::model::Element;

    fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn sample_resonator() -> ResonatorStats {
        ResonatorStats {
            id: "jinhsi".to_string(),
            name: "Jinhsi".to_string(),
            element: Element::Spectro,
            level: 90,
            base_atk: 412.0,
            base_hp: 10825.0,
            base_def: 1258.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        }
    }

    fn sample_weapon() -> WeaponStats {
        WeaponStats {
            id: "ages_of_harvest".to_string(),
            name: "Ages of Harvest".to_string(),
            base_atk: 588.0,
            atk_pct: 0.12,
            crit_rate: 0.243,
            crit_dmg: 0.0,
            energy_regen: 0.10,
            dmg_bonus: 0.12,
        }
    }

    #[test]
    fn aggregates_exact_atk_hp_def_crit_er_and_skill_bonuses() {
        let resonator = sample_resonator();
        let weapon = sample_weapon();

        let echo_4 = Echo {
            id: "e4".to_string(),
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
                    kind: SubstatKind::AtkPct,
                    value: 0.09,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.10,
                },
            ],
            locked_by_resonator: None,
        };

        let echo_3 = Echo {
            id: "e3".to_string(),
            name: "Cyan-Feathered Heron".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.10,
                },
                SubstatRoll {
                    kind: SubstatKind::HpPct,
                    value: 0.08,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 450.0,
                },
                SubstatRoll {
                    kind: SubstatKind::BasicDmgPct,
                    value: 0.07,
                },
            ],
            locked_by_resonator: None,
        };

        let echo_1 = Echo {
            id: "e1".to_string(),
            name: "Zig Zag".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: 0.18,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.10,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 60.0,
                },
                SubstatRoll {
                    kind: SubstatKind::HeavyDmgPct,
                    value: 0.08,
                },
                SubstatRoll {
                    kind: SubstatKind::LiberationDmgPct,
                    value: 0.09,
                },
            ],
            locked_by_resonator: None,
        };

        let buffs = ActiveBuffs {
            atk_pct: 0.25,
            flat_atk: 150.0,
            hp_pct: 0.10,
            flat_hp: 500.0,
            def_pct: 0.15,
            flat_def: 100.0,
            crit_rate: 0.125,
            crit_dmg: 0.25,
            energy_regen: 0.05,
            elemental_dmg_bonus: 0.15,
            basic_dmg_bonus: 0.05,
            heavy_dmg_bonus: 0.06,
            skill_dmg_bonus: 0.20,
            liberation_dmg_bonus: 0.11,
            amplification_bonus: 0.45,
            def_ignore: 0.18,
            res_shred: 0.10,
        };

        let stats = aggregate_character_stats(
            &resonator,
            &weapon,
            &[&echo_4, &echo_3, &echo_1],
            &buffs,
        )
        .expect("valid inputs");

        // Base ATK = 412 + 588 = 1000
        // ATK% = 0.12 (weapon) + 0.09 (e4 sub) + 0.18 (e1 main) + 0.25 (buff) = 0.64
        // Fixed secondary Flat ATK = 150 (Cost4) + 100 (Cost3) + 0 (Cost1) = 250
        // Flat ATK = 50 (e4 sub) + 250 (echo fixed secondary) + 150 (buff) = 450
        // Total ATK = 1000 * 1.64 + 450 = 2090
        assert!(approx_eq(stats.atk, 2090.0, 1e-9));

        // Fixed secondary Flat HP = 0 (Cost4) + 0 (Cost3) + 2280 (Cost1) = 2280
        // HP = 10825 * (1 + 0.08 + 0.10) + 450 + 2280 + 500 = 12773.5 + 3230 = 16003.5
        assert!(approx_eq(stats.hp, 16003.5, 1e-9));

        // DEF = 1258 * (1 + 0.10 + 0.15) + 60 + 100 = 1572.5 + 160 = 1732.5
        assert!(approx_eq(stats.def, 1732.5, 1e-9));

        // CR = 0.05 + 0.243 + 0.084 + 0.125 = 0.502
        assert!(approx_eq(stats.crit_rate, 0.502, 1e-9));

        // CD = 1.50 + 0.0 + 0.44 + 0.25 = 2.19
        assert!(approx_eq(stats.crit_dmg_multiplier, 2.19, 1e-9));

        // ER = 1.00 + 0.10 + 0.10 + 0.05 = 1.25
        assert!(approx_eq(stats.energy_regen, 1.25, 1e-9));

        // Elemental DMG = 0.12 (weapon) + 0.30 (Spectro e3) + 0.15 (buff) = 0.57
        assert!(approx_eq(stats.elemental_dmg_bonus, 0.57, 1e-9));

        // Skill-type bonuses
        assert!(approx_eq(stats.basic_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(stats.heavy_dmg_bonus, 0.14, 1e-9));
        assert!(approx_eq(stats.skill_dmg_bonus, 0.30, 1e-9));
        assert!(approx_eq(stats.liberation_dmg_bonus, 0.20, 1e-9));

        // Amplification / DEF ignore / RES shred
        assert!(approx_eq(stats.amplification_bonus, 0.45, 1e-9));
        assert!(approx_eq(stats.def_ignore, 0.18, 1e-9));
        assert!(approx_eq(stats.res_shred, 0.10, 1e-9));

        // Helpers
        assert!(approx_eq(stats.scaling_stat_value(ScalingStat::Atk), stats.atk, 1e-9));
        assert!(approx_eq(stats.scaling_stat_value(ScalingStat::Hp), stats.hp, 1e-9));
        assert!(approx_eq(stats.scaling_stat_value(ScalingStat::Def), stats.def, 1e-9));

        assert!(approx_eq(stats.skill_type_dmg_bonus(DamageKind::Basic), 0.12, 1e-9));
        assert!(approx_eq(stats.skill_type_dmg_bonus(DamageKind::Heavy), 0.14, 1e-9));
        assert!(approx_eq(stats.skill_type_dmg_bonus(DamageKind::Skill), 0.30, 1e-9));
        assert!(approx_eq(stats.skill_type_dmg_bonus(DamageKind::Liberation), 0.20, 1e-9));
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Intro), 0.0);
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Outro), 0.0);
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Echo), 0.0);
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Coordinated), 0.0);
    }

    #[test]
    fn elemental_main_stat_only_applies_when_matching_resonator_element() {
        let resonator = sample_resonator(); // Spectro
        let weapon = WeaponStats {
            dmg_bonus: 0.10,
            ..sample_weapon()
        };

        let matching = Echo {
            id: "spec".to_string(),
            name: "Aix".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![],
            locked_by_resonator: None,
        };
        let off_element = Echo {
            id: "glacio".to_string(),
            name: "Lumiscale".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Freezing Frost".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Glacio),
            main_stat_value: 0.30,
            substats: vec![],
            locked_by_resonator: None,
        };

        let stats = aggregate_character_stats(
            &resonator,
            &weapon,
            &[&matching, &off_element],
            &ActiveBuffs::default(),
        )
        .expect("valid");

        // Only 0.10 (weapon) + 0.30 (Spectro) = 0.40; Glacio 0.30 is ignored.
        assert!(approx_eq(stats.elemental_dmg_bonus, 0.40, 1e-9));
    }

    #[test]
    fn rejects_invalid_resonator_weapon_echo_and_buff_inputs() {
        let mut bad_res = sample_resonator();
        bad_res.base_atk = -10.0;
        assert!(matches!(
            aggregate_character_stats(&bad_res, &sample_weapon(), &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidStat {
                field: "base_atk",
                ..
            })
        ));

        let mut bad_lvl = sample_resonator();
        bad_lvl.level = 0;
        assert_eq!(
            aggregate_character_stats(&bad_lvl, &sample_weapon(), &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidLevel(0))
        );

        let mut bad_cd = sample_resonator();
        bad_cd.base_crit_dmg = 0.99;
        assert!(matches!(
            aggregate_character_stats(&bad_cd, &sample_weapon(), &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidStat {
                field: "base_crit_dmg",
                ..
            })
        ));

        let mut bad_wpn = sample_weapon();
        bad_wpn.base_atk = f64::NAN;
        assert!(matches!(
            aggregate_character_stats(&sample_resonator(), &bad_wpn, &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidStat {
                field: "weapon.base_atk",
                ..
            })
        ));

        let bad_echo = Echo {
            id: "bad".to_string(),
            name: "Bad".to_string(),
            cost: EchoCost::Cost1,
            sonata_set: "Test".to_string(),
            main_stat_kind: MainStatKind::AtkPct,
            main_stat_value: -0.1,
            substats: vec![],
            locked_by_resonator: None,
        };
        assert!(matches!(
            aggregate_character_stats(
                &sample_resonator(),
                &sample_weapon(),
                &[&bad_echo],
                &ActiveBuffs::default(),
            ),
            Err(DomainError::InvalidStat {
                field: "main_stat_value",
                ..
            })
        ));

        let neg_def_ignore = ActiveBuffs {
            def_ignore: -0.05,
            ..ActiveBuffs::default()
        };
        assert!(matches!(
            neg_def_ignore.validate(),
            Err(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            })
        ));

        let nan_buff = ActiveBuffs {
            amplification_bonus: f64::INFINITY,
            ..ActiveBuffs::default()
        };
        assert!(matches!(
            aggregate_character_stats(&sample_resonator(), &sample_weapon(), &[], &nan_buff),
            Err(DomainError::InvalidStat {
                field: "amplification_bonus",
                ..
            })
        ));
    }

    #[test]
    fn fixed_secondary_main_stats_match_43311_vs_44111_layouts() {
        let resonator = sample_resonator();
        let weapon = WeaponStats {
            id: "flat_wpn".to_string(),
            name: "Flat Weapon".to_string(),
            base_atk: 588.0,
            atk_pct: 0.0,
            crit_rate: 0.0,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.0,
        };

        let plain_echo = |id: &str, cost: EchoCost| Echo {
            id: id.to_string(),
            name: id.to_string(),
            cost,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.0,
            substats: vec![],
            locked_by_resonator: None,
        };

        let c4_a = plain_echo("c4_a", EchoCost::Cost4);
        let c4_b = plain_echo("c4_b", EchoCost::Cost4);
        let c3_a = plain_echo("c3_a", EchoCost::Cost3);
        let c3_b = plain_echo("c3_b", EchoCost::Cost3);
        let c1_a = plain_echo("c1_a", EchoCost::Cost1);
        let c1_b = plain_echo("c1_b", EchoCost::Cost1);
        let c1_c = plain_echo("c1_c", EchoCost::Cost1);

        // 4-3-3-1-1 => +150 + 100 + 100 = +350 Flat ATK, +2280 + 2280 = +4560 Flat HP
        let layout_43311 = UnbuffedStatTotals::from_loadout(
            &resonator,
            &weapon,
            &[&c4_a, &c3_a, &c3_b, &c1_a, &c1_b],
        )
        .expect("valid 4-3-3-1-1");
        assert!(approx_eq(layout_43311.flat_atk, 350.0, 1e-9));
        assert!(approx_eq(layout_43311.flat_hp, 4560.0, 1e-9));
        let stats_43311 = layout_43311.with_buffs(&ActiveBuffs::default());
        assert!(approx_eq(stats_43311.atk, 1000.0 + 350.0, 1e-9));
        assert!(approx_eq(stats_43311.hp, 10825.0 + 4560.0, 1e-9));

        // 4-4-1-1-1 => +150 + 150 = +300 Flat ATK, +2280 * 3 = +6840 Flat HP
        let layout_44111 = UnbuffedStatTotals::from_loadout(
            &resonator,
            &weapon,
            &[&c4_a, &c4_b, &c1_a, &c1_b, &c1_c],
        )
        .expect("valid 4-4-1-1-1");
        assert!(approx_eq(layout_44111.flat_atk, 300.0, 1e-9));
        assert!(approx_eq(layout_44111.flat_hp, 6840.0, 1e-9));
        let stats_44111 = layout_44111.with_buffs(&ActiveBuffs::default());
        assert!(approx_eq(stats_44111.atk, 1000.0 + 300.0, 1e-9));
        assert!(approx_eq(stats_44111.hp, 10825.0 + 6840.0, 1e-9));
    }
}
