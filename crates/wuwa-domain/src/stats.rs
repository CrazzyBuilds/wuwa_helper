//! Character stat aggregation across Resonator base stats, Weapons, Echoes, and active buffs.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::echo::{Echo, EchoCost, MainStatKind, SubstatKind};
use crate::error::DomainError;
use crate::model::{DamageKind, Element, ResonatorStats, ScalingStat, WeaponStats};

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
    /// Additive Echo Skill DMG% bonus as a decimal.
    pub echo_dmg_bonus: f64,
    /// Additive Coordinated Attack DMG% bonus as a decimal.
    pub coordinated_dmg_bonus: f64,
    /// Multiplicative All-Type Damage Amplification / Deepen bonus as a decimal.
    pub amplification_bonus: f64,
    /// Multiplicative Basic Attack Amplification bonus as a decimal.
    pub basic_amp: f64,
    /// Multiplicative Heavy Attack Amplification bonus as a decimal.
    pub heavy_amp: f64,
    /// Multiplicative Resonance Skill Amplification bonus as a decimal.
    pub skill_amp: f64,
    /// Multiplicative Resonance Liberation Amplification bonus as a decimal.
    pub liberation_amp: f64,
    /// Multiplicative Echo Skill Amplification bonus as a decimal.
    pub echo_amp: f64,
    /// Multiplicative Coordinated Attack Amplification bonus as a decimal.
    pub coordinated_amp: f64,
    /// Multiplicative Elemental Amplification bonus as a decimal (e.g., +20% Havoc/Fusion/Aero Amp).
    pub elemental_amp: f64,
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
        validate_finite("echo_dmg_bonus", self.echo_dmg_bonus)?;
        validate_finite("coordinated_dmg_bonus", self.coordinated_dmg_bonus)?;
        validate_finite("amplification_bonus", self.amplification_bonus)?;
        validate_finite("basic_amp", self.basic_amp)?;
        validate_finite("heavy_amp", self.heavy_amp)?;
        validate_finite("skill_amp", self.skill_amp)?;
        validate_finite("liberation_amp", self.liberation_amp)?;
        validate_finite("echo_amp", self.echo_amp)?;
        validate_finite("coordinated_amp", self.coordinated_amp)?;
        validate_finite("elemental_amp", self.elemental_amp)?;
        validate_non_negative("def_ignore", self.def_ignore)?;
        validate_finite("res_shred", self.res_shred)?;
        Ok(())
    }

    /// Adds every field from `other` into `self` additively.
    pub fn merge_add(&mut self, other: &ActiveBuffs) {
        self.atk_pct += other.atk_pct;
        self.flat_atk += other.flat_atk;
        self.hp_pct += other.hp_pct;
        self.flat_hp += other.flat_hp;
        self.def_pct += other.def_pct;
        self.flat_def += other.flat_def;
        self.crit_rate += other.crit_rate;
        self.crit_dmg += other.crit_dmg;
        self.energy_regen += other.energy_regen;
        self.elemental_dmg_bonus += other.elemental_dmg_bonus;
        self.basic_dmg_bonus += other.basic_dmg_bonus;
        self.heavy_dmg_bonus += other.heavy_dmg_bonus;
        self.skill_dmg_bonus += other.skill_dmg_bonus;
        self.liberation_dmg_bonus += other.liberation_dmg_bonus;
        self.echo_dmg_bonus += other.echo_dmg_bonus;
        self.coordinated_dmg_bonus += other.coordinated_dmg_bonus;
        self.amplification_bonus += other.amplification_bonus;
        self.basic_amp += other.basic_amp;
        self.heavy_amp += other.heavy_amp;
        self.skill_amp += other.skill_amp;
        self.liberation_amp += other.liberation_amp;
        self.echo_amp += other.echo_amp;
        self.coordinated_amp += other.coordinated_amp;
        self.elemental_amp += other.elemental_amp;
        self.def_ignore += other.def_ignore;
        self.res_shred += other.res_shred;
    }

    /// Returns `true` when every numeric buff field is `0.0`.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }
}

/// Summary of an activated Sonata set bonus (1-piece, 2-piece, 3-piece, or 5-piece) on an Echo loadout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveSetBonusSummary {
    /// Canonical display name of the Sonata set (e.g., `"Tidebreaking Courage"`).
    pub set_name: String,
    /// Number of distinct Echo species equipped belonging to this Sonata set.
    pub pieces_equipped: u8,
    /// Activated Sonata bonus tier (`1`, `2`, `3`, or `5`).
    pub tier_activated: u8,
    /// Human-readable description of the activated bonus (including conditional thresholds).
    pub description: String,
    /// Additive combat buffs granted by this Sonata set bonus.
    pub buffs: ActiveBuffs,
}

/// Passive combat bonus granted by the Echo slotted in Main Slot (Slot 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MainSlotEchoPassive {
    /// Echo species name (as equipped).
    pub echo_name: String,
    /// Human-readable description of the Main-Slot passive.
    pub description: String,
    /// Additive combat buffs granted by this Main-Slot Echo passive.
    pub buffs: ActiveBuffs,
}

/// Complete breakdown of automatic Echo loadout passives (Sonata set bonuses + Main-Slot passive).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EchoLoadoutPassiveBreakdown {
    /// Activated Sonata set bonuses sorted deterministically by `(-tier_activated, set_name)`.
    pub sonata_bonuses: Vec<ActiveSetBonusSummary>,
    /// Activated Main-Slot (Slot 1) Echo passive, if any.
    pub main_slot_passive: Option<MainSlotEchoPassive>,
    /// Combined additive buffs from all activated Sonata bonuses and the Main-Slot Echo passive.
    pub combined_buffs: ActiveBuffs,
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
    /// Total Echo Skill DMG% bonus as a decimal.
    #[serde(default)]
    pub echo_dmg_bonus: f64,
    /// Total Coordinated Attack DMG% bonus as a decimal.
    #[serde(default)]
    pub coordinated_dmg_bonus: f64,
    /// Total All-Type Damage Amplification / Deepen bonus as a decimal.
    pub amplification_bonus: f64,
    /// Total Basic Attack Amplification bonus as a decimal.
    #[serde(default)]
    pub basic_amp: f64,
    /// Total Heavy Attack Amplification bonus as a decimal.
    #[serde(default)]
    pub heavy_amp: f64,
    /// Total Resonance Skill Amplification bonus as a decimal.
    #[serde(default)]
    pub skill_amp: f64,
    /// Total Resonance Liberation Amplification bonus as a decimal.
    #[serde(default)]
    pub liberation_amp: f64,
    /// Total Echo Skill Amplification bonus as a decimal.
    #[serde(default)]
    pub echo_amp: f64,
    /// Total Coordinated Attack Amplification bonus as a decimal.
    #[serde(default)]
    pub coordinated_amp: f64,
    /// Total Elemental Amplification bonus as a decimal.
    #[serde(default)]
    pub elemental_amp: f64,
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
    /// Returns `0.0` for `Intro` and `Outro` damage kinds.
    #[must_use]
    pub fn skill_type_dmg_bonus(&self, kind: DamageKind) -> f64 {
        match kind {
            DamageKind::Basic => self.basic_dmg_bonus,
            DamageKind::Heavy => self.heavy_dmg_bonus,
            DamageKind::Skill => self.skill_dmg_bonus,
            DamageKind::Liberation => self.liberation_dmg_bonus,
            DamageKind::Echo => self.echo_dmg_bonus,
            DamageKind::Coordinated => self.coordinated_dmg_bonus,
            DamageKind::Intro | DamageKind::Outro => 0.0,
        }
    }

    /// Returns the total multiplicative Damage Amplification / Deepen bonus for `kind`:
    /// `amplification_bonus + elemental_amp + kind_amp`.
    #[must_use]
    pub fn amplification_for(&self, kind: DamageKind) -> f64 {
        let kind_amp = match kind {
            DamageKind::Basic => self.basic_amp,
            DamageKind::Heavy => self.heavy_amp,
            DamageKind::Skill => self.skill_amp,
            DamageKind::Liberation => self.liberation_amp,
            DamageKind::Echo => self.echo_amp,
            DamageKind::Coordinated => self.coordinated_amp,
            DamageKind::Intro | DamageKind::Outro => 0.0,
        };
        self.amplification_bonus + self.elemental_amp + kind_amp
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
    /// Summed HP% from Weapon and Echoes.
    pub hp_pct: f64,
    /// Summed Flat HP from Echoes.
    pub flat_hp: f64,
    /// Summed DEF% from Weapon and Echoes.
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
        let mut hp_pct = weapon.hp_pct;
        let mut flat_hp = 0.0;
        let mut def_pct = weapon.def_pct;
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
            echo_dmg_bonus: buffs.echo_dmg_bonus,
            coordinated_dmg_bonus: buffs.coordinated_dmg_bonus,
            amplification_bonus: buffs.amplification_bonus,
            basic_amp: buffs.basic_amp,
            heavy_amp: buffs.heavy_amp,
            skill_amp: buffs.skill_amp,
            liberation_amp: buffs.liberation_amp,
            echo_amp: buffs.echo_amp,
            coordinated_amp: buffs.coordinated_amp,
            elemental_amp: buffs.elemental_amp,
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

/// Floating-point tolerance for ER threshold activation checks (e.g., Tidebreaking Courage 250% ER).
const SONATA_ER_THRESHOLD_EPSILON: f64 = 1e-9;

/// Normalizes a Sonata set name or ID into a canonical snake_case key so both
/// `"Dream of the Lost"` and `"dream_of_the_lost"` (or `"Sun-sinking Eclipse"` and
/// `"sun_sinking_eclipse"`) map identically.
fn normalize_sonata_key(raw: &str) -> String {
    let mut key = String::with_capacity(raw.len());
    let mut prev_sep = true;
    for ch in raw.trim().chars() {
        if matches!(ch, '\'' | '’') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep {
            key.push('_');
            prev_sep = true;
        }
    }
    if key.ends_with('_') {
        key.pop();
    }
    key
}

/// Normalizes an Echo name for Main-Slot passive matching (lowercase, trims whitespace,
/// normalizes `'é'` -> `'e'`, replaces `:`/`-`/`_` with spaces, collapses repeated spaces).
fn normalize_echo_passive_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.trim().chars() {
        let mapped = match ch {
            'é' | 'É' | 'è' | 'È' | 'ê' | 'Ê' => 'e',
            ':' | '-' | '_' => ' ',
            other => other.to_ascii_lowercase(),
        };
        if mapped.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Returns `true` when `raw` names or identifies a 1-piece Sonata set
/// (e.g., `"Shadow of Shattered Dreams"` / `"shadow_of_shattered_dreams"`).
#[must_use]
pub fn is_one_piece_sonata_set(raw: &str) -> bool {
    normalize_sonata_key(raw) == "shadow_of_shattered_dreams"
}

/// Evaluates all activated Sonata set bonuses (1p, 2p, 3p, 5p) for an Echo loadout.
///
/// Follows Wuthering Waves rules: only **distinct Echo species** (`echo.name`, case-insensitive)
/// count toward a Sonata set's piece threshold, and elemental DMG% bonuses only apply when
/// `element` matches the Sonata set's element.
///
/// `base_total_er` is the Resonator's total Energy Regen before Sonata bonuses (e.g., `2.40` for
/// 240% ER), used to check conditional thresholds such as Tidebreaking Courage's `>= 250% ER`.
///
/// Returned summaries are sorted deterministically by `(-tier_activated, set_name)`.
#[must_use]
pub fn evaluate_sonata_set_bonuses(
    echoes: &[&Echo],
    element: Element,
    base_total_er: f64,
) -> (ActiveBuffs, Vec<ActiveSetBonusSummary>) {
    let mut species_by_set: HashMap<String, HashSet<String>> = HashMap::new();
    for echo in echoes {
        let set_key = normalize_sonata_key(&echo.sonata_set);
        if set_key.is_empty() {
            continue;
        }
        let species = echo.name.trim().to_ascii_lowercase();
        if species.is_empty() {
            continue;
        }
        species_by_set.entry(set_key).or_default().insert(species);
    }

    let mut total_buffs = ActiveBuffs::default();
    let mut summaries: Vec<ActiveSetBonusSummary> = Vec::new();

    for (set_key, species_set) in species_by_set {
        let pieces = u8::try_from(species_set.len()).unwrap_or(u8::MAX);
        if let Some(summary) = evaluate_single_sonata_set(&set_key, pieces, element, base_total_er)
        {
            total_buffs.merge_add(&summary.buffs);
            summaries.push(summary);
        }
    }

    summaries.sort_by(|a, b| {
        b.tier_activated
            .cmp(&a.tier_activated)
            .then_with(|| a.set_name.cmp(&b.set_name))
    });

    (total_buffs, summaries)
}

fn evaluate_single_sonata_set(
    set_key: &str,
    pieces: u8,
    element: Element,
    base_total_er: f64,
) -> Option<ActiveSetBonusSummary> {
    let mut buffs = ActiveBuffs::default();

    let (set_name, tier_activated, description) = match set_key {
        "celestial_light" => {
            if pieces >= 5 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Celestial Light",
                    5,
                    "5p: +40% Spectro DMG (+10% 2p + 30% Intro)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Celestial Light", 2, "2p: +10% Spectro DMG".to_string())
            } else {
                return None;
            }
        }
        "freezing_frost" => {
            if pieces >= 5 {
                if element == Element::Glacio {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Freezing Frost",
                    5,
                    "5p: +40% Glacio DMG (+10% 2p + 30% à 3 stacks)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Glacio {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Freezing Frost", 2, "2p: +10% Glacio DMG".to_string())
            } else {
                return None;
            }
        }
        "molten_rift" => {
            if pieces >= 5 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Molten Rift",
                    5,
                    "5p: +40% Fusion DMG (+10% 2p + 30% Skill)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Molten Rift", 2, "2p: +10% Fusion DMG".to_string())
            } else {
                return None;
            }
        }
        "void_thunder" => {
            if pieces >= 5 {
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Void Thunder",
                    5,
                    "5p: +40% Electro DMG (+10% 2p + 30% à 2 stacks)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Void Thunder", 2, "2p: +10% Electro DMG".to_string())
            } else {
                return None;
            }
        }
        "sierra_gale" => {
            if pieces >= 5 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Sierra Gale",
                    5,
                    "5p: +40% Aero DMG (+10% 2p + 30% Intro)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Sierra Gale", 2, "2p: +10% Aero DMG".to_string())
            } else {
                return None;
            }
        }
        "sun_sinking_eclipse" => {
            if pieces >= 5 {
                if element == Element::Havoc {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Sun-sinking Eclipse",
                    5,
                    "5p: +40% Havoc DMG (+10% 2p + 30% à 4 stacks)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Havoc {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Sun-sinking Eclipse", 2, "2p: +10% Havoc DMG".to_string())
            } else {
                return None;
            }
        }
        "eternal_radiance" => {
            if pieces >= 5 {
                buffs.crit_rate = 0.20;
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.25;
                }
                (
                    "Eternal Radiance",
                    5,
                    "5p: +25% Spectro DMG, +20% Crit Rate (Spectro Frazzle)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Eternal Radiance", 2, "2p: +10% Spectro DMG".to_string())
            } else {
                return None;
            }
        }
        "windward_pilgrimage" => {
            if pieces >= 5 {
                buffs.crit_rate = 0.10;
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Windward Pilgrimage",
                    5,
                    "5p: +40% Aero DMG, +10% Crit Rate (Aero Erosion)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Windward Pilgrimage", 2, "2p: +10% Aero DMG".to_string())
            } else {
                return None;
            }
        }
        "midnight_veil" => {
            if pieces >= 5 {
                if element == Element::Havoc {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Midnight Veil",
                    5,
                    "5p: +10% Havoc DMG + Outro (+15% Havoc DMG au Résonateur entrant)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Havoc {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Midnight Veil", 2, "2p: +10% Havoc DMG".to_string())
            } else {
                return None;
            }
        }
        "gusts_of_welkin" => {
            if pieces >= 5 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Gusts of Welkin",
                    5,
                    "5p: +40% Aero DMG (+10% 2p + 15% équipe + 15% perso)".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Gusts of Welkin", 2, "2p: +10% Aero DMG".to_string())
            } else {
                return None;
            }
        }
        "frosty_resolve" => {
            if pieces >= 5 {
                buffs.skill_dmg_bonus = 0.48;
                if element == Element::Glacio {
                    buffs.elemental_dmg_bonus = 0.225;
                }
                (
                    "Frosty Resolve",
                    5,
                    "5p: +48% Skill DMG (2 stacks), +22.5% Glacio DMG".to_string(),
                )
            } else if pieces >= 2 {
                buffs.skill_dmg_bonus = 0.12;
                ("Frosty Resolve", 2, "2p: +12% Skill DMG".to_string())
            } else {
                return None;
            }
        }
        "dream_of_the_lost" => {
            if pieces >= 3 {
                buffs.crit_rate = 0.20;
                buffs.echo_dmg_bonus = 0.35;
                (
                    "Dream of the Lost",
                    3,
                    "3p: +20% Crit Rate, +35% Echo Skill DMG (0 Énergie)".to_string(),
                )
            } else {
                return None;
            }
        }
        "crown_of_valor" => {
            if pieces >= 3 {
                buffs.atk_pct = 0.30;
                buffs.crit_dmg = 0.20;
                (
                    "Crown of Valor",
                    3,
                    "3p: +30% ATK, +20% Crit DMG (5 stacks Bouclier)".to_string(),
                )
            } else {
                return None;
            }
        }
        "tidebreaking_courage" => {
            if pieces >= 5 {
                buffs.energy_regen = 0.10;
                buffs.atk_pct = 0.15;
                let er_after_2p = base_total_er + 0.10;
                let desc = if er_after_2p >= 2.50 - SONATA_ER_THRESHOLD_EPSILON {
                    buffs.elemental_dmg_bonus = 0.30;
                    "5p: +10% ER, +15% ATK, +30% Elemental DMG (≥250% ER actif)".to_string()
                } else {
                    format!(
                        "5p: +10% ER, +15% ATK (seuil ≥250% ER non atteint : {:.1}% — +30% DMG inactif)",
                        er_after_2p * 100.0
                    )
                };
                ("Tidebreaking Courage", 5, desc)
            } else if pieces >= 2 {
                buffs.energy_regen = 0.10;
                ("Tidebreaking Courage", 2, "2p: +10% ER".to_string())
            } else {
                return None;
            }
        }
        "moonlit_clouds" => {
            if pieces >= 5 {
                buffs.energy_regen = 0.10;
                (
                    "Moonlit Clouds",
                    5,
                    "5p: +10% ER + Outro (+22.5% ATK au Résonateur suivant)".to_string(),
                )
            } else if pieces >= 2 {
                buffs.energy_regen = 0.10;
                ("Moonlit Clouds", 2, "2p: +10% ER".to_string())
            } else {
                return None;
            }
        }
        "empyrean_anthem" => {
            if pieces >= 5 {
                buffs.energy_regen = 0.10;
                buffs.coordinated_dmg_bonus = 0.80;
                (
                    "Empyrean Anthem",
                    5,
                    "5p: +10% ER + 80% Coordinated DMG & +20% ATK au perso actif".to_string(),
                )
            } else if pieces >= 2 {
                buffs.energy_regen = 0.10;
                ("Empyrean Anthem", 2, "2p: +10% ER".to_string())
            } else {
                return None;
            }
        }
        "lingering_tunes" => {
            if pieces >= 5 {
                buffs.atk_pct = 0.30;
                (
                    "Lingering Tunes",
                    5,
                    "5p: +30% ATK (+10% 2p + 20% à 4 stacks) + Outro DMG +60%".to_string(),
                )
            } else if pieces >= 2 {
                buffs.atk_pct = 0.10;
                ("Lingering Tunes", 2, "2p: +10% ATK".to_string())
            } else {
                return None;
            }
        }
        "rejuvenating_glow" => {
            if pieces >= 5 {
                buffs.atk_pct = 0.15;
                (
                    "Rejuvenating Glow",
                    5,
                    "5p: +10% Healing Bonus, +15% ATK (équipe)".to_string(),
                )
            } else if pieces >= 2 {
                ("Rejuvenating Glow", 2, "2p: +10% Healing Bonus".to_string())
            } else {
                return None;
            }
        }
        "flaming_clawprint" => {
            if pieces >= 5 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.25;
                }
                buffs.liberation_dmg_bonus = 0.20;
                (
                    "Flaming Clawprint",
                    5,
                    "5p: +25% Fusion DMG (+10% 2p + 15% équipe), +20% Liberation DMG".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Flaming Clawprint", 2, "2p: +10% Fusion DMG".to_string())
            } else {
                return None;
            }
        }
        "law_of_harmony" => {
            if pieces >= 3 {
                buffs.heavy_dmg_bonus = 0.30;
                buffs.echo_dmg_bonus = 0.16;
                (
                    "Law of Harmony",
                    3,
                    "3p: +30% Heavy DMG, +16% Echo Skill DMG équipe (4 stacks)".to_string(),
                )
            } else {
                return None;
            }
        }
        "flamewings_shadow" => {
            if pieces >= 3 {
                buffs.crit_rate = 0.20;
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.16;
                }
                (
                    "Flamewing's Shadow",
                    3,
                    "3p: +20% Crit Rate (Heavy/Echo), +16% Fusion DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        "thread_of_severed_fate" => {
            if pieces >= 3 {
                buffs.atk_pct = 0.20;
                buffs.liberation_dmg_bonus = 0.30;
                (
                    "Thread of Severed Fate",
                    3,
                    "3p: +20% ATK, +30% Liberation DMG (Havoc Bane)".to_string(),
                )
            } else {
                return None;
            }
        }
        "pact_of_neonlight_leap" => {
            if pieces >= 5 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Pact of Neonlight Leap",
                    5,
                    "5p: +10% Spectro DMG + Outro (jusqu'à +22.5% ATK au Résonateur entrant)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Pact of Neonlight Leap",
                    2,
                    "2p: +10% Spectro DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        "halo_of_starry_radiance" => {
            if pieces >= 5 {
                buffs.atk_pct = 0.15;
                (
                    "Halo of Starry Radiance",
                    5,
                    "5p: +10% Healing Bonus, +15% ATK équipe (Off-Tune)".to_string(),
                )
            } else if pieces >= 2 {
                (
                    "Halo of Starry Radiance",
                    2,
                    "2p: +10% Healing Bonus".to_string(),
                )
            } else {
                return None;
            }
        }
        "rite_of_gilded_revelation" => {
            if pieces >= 5 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Rite of Gilded Revelation",
                    5,
                    "5p: +40% Spectro DMG (+10% 2p + 30% stacks Basic) & Basic/Lib renforcés"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Spectro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Rite of Gilded Revelation",
                    2,
                    "2p: +10% Spectro DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        "song_of_feathered_trace" => {
            if pieces >= 5 {
                buffs.energy_regen = 0.10;
                buffs.crit_rate = 0.10;
                buffs.heavy_dmg_bonus = 0.15;
                (
                    "Song of Feathered Trace",
                    5,
                    "5p: +10% ER, +10% Crit Rate, +15% Heavy DMG (Havoc Bane; Glacio Chafe: +ATK équipe)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                buffs.energy_regen = 0.10;
                ("Song of Feathered Trace", 2, "2p: +10% ER".to_string())
            } else {
                return None;
            }
        }
        "sound_of_true_name" => {
            if pieces >= 5 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.25;
                }
                buffs.crit_rate = 0.20;
                (
                    "Sound of True Name",
                    5,
                    "5p: +25% Aero DMG (+10% 2p + 15% Echo Skill), +20% Crit Rate (Echo Skill)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Sound of True Name", 2, "2p: +10% Aero DMG".to_string())
            } else {
                return None;
            }
        }
        "trailblazing_star" => {
            if pieces >= 5 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.30;
                }
                buffs.crit_rate = 0.20;
                (
                    "Trailblazing Star",
                    5,
                    "5p: +30% Fusion DMG (+10% 2p + 20% Fusion Burst/Tune Rupture), +20% Crit Rate"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Trailblazing Star", 2, "2p: +10% Fusion DMG".to_string())
            } else {
                return None;
            }
        }
        "wishes_of_quiet_snowfall" => {
            if pieces >= 5 {
                if element == Element::Glacio {
                    buffs.elemental_dmg_bonus = 0.20;
                }
                buffs.crit_rate = 0.25;
                (
                    "Wishes of Quiet Snowfall",
                    5,
                    "5p: +20% Glacio DMG (+10% 2p + 10% Glacio Chafe), +25% Crit Rate (Liberation; Outro: +25% Glacio DMG entrant)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Glacio {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Wishes of Quiet Snowfall",
                    2,
                    "2p: +10% Glacio DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        "reel_of_spliced_memories" => {
            if pieces >= 5 {
                buffs.atk_pct = 0.10;
                buffs.elemental_dmg_bonus = 0.20;
                (
                    "Reel of Spliced Memories",
                    5,
                    "5p: +10% ATK, +20% Tune Break Boost équipe (Tune Rupture/Strain, 30s)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                buffs.atk_pct = 0.10;
                ("Reel of Spliced Memories", 2, "2p: +10% ATK".to_string())
            } else {
                return None;
            }
        }
        "shadow_of_shattered_dreams" => {
            if pieces >= 1 {
                buffs.basic_dmg_bonus = 0.35;
                buffs.heavy_dmg_bonus = 0.35;
                (
                    "Shadow of Shattered Dreams",
                    1,
                    "1p: +35% Basic Attack DMG, +35% Heavy Attack DMG (Hack - Shifting)"
                        .to_string(),
                )
            } else {
                return None;
            }
        }
        "heart_of_evils_purge" => {
            if pieces >= 5 {
                buffs.crit_dmg = 0.20;
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.40;
                }
                (
                    "Heart of Evil's Purge",
                    5,
                    "5p: +40% Aero DMG (+10% 2p + 30% Tune Strain), +20% Crit DMG".to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Aero {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                ("Heart of Evil's Purge", 2, "2p: +10% Aero DMG".to_string())
            } else {
                return None;
            }
        }
        "lamp_of_nether_road" => {
            if pieces >= 5 {
                buffs.hp_pct = 0.10;
                buffs.crit_rate = 0.20;
                if element == Element::Fusion {
                    buffs.elemental_dmg_bonus = 0.15;
                }
                (
                    "Lamp of Nether Road",
                    5,
                    "5p: +10% HP, +20% Crit Rate (4 stacks Bouclier), +15% Fusion DMG".to_string(),
                )
            } else if pieces >= 2 {
                buffs.hp_pct = 0.10;
                ("Lamp of Nether Road", 2, "2p: +10% HP".to_string())
            } else {
                return None;
            }
        }
        "flower_of_tinged_yearning" => {
            if pieces >= 5 {
                buffs.atk_pct = 0.10;
                (
                    "Flower of Tinged Yearning",
                    5,
                    "5p: +10% Healing Bonus, +10% ATK équipe (+15% bonus Unison)".to_string(),
                )
            } else if pieces >= 2 {
                (
                    "Flower of Tinged Yearning",
                    2,
                    "2p: +10% Healing Bonus".to_string(),
                )
            } else {
                return None;
            }
        }
        "heart_of_sworn_vigil" => {
            if pieces >= 5 {
                buffs.crit_rate = 0.20;
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.35;
                }
                (
                    "Heart of Sworn Vigil",
                    5,
                    "5p: +35% Electro DMG (+10% 2p + 25% Electro Flare/Unison), +20% Crit Rate"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Heart of Sworn Vigil",
                    2,
                    "2p: +10% Electro DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        "flash_of_electric_reflection" => {
            if pieces >= 5 {
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.20;
                }
                (
                    "Flash of Electric Reflection",
                    5,
                    "5p: +20% Electro DMG (+10% 2p + 10% Electro Flare) + Outro (+25% Electro DMG entrant)"
                        .to_string(),
                )
            } else if pieces >= 2 {
                if element == Element::Electro {
                    buffs.elemental_dmg_bonus = 0.10;
                }
                (
                    "Flash of Electric Reflection",
                    2,
                    "2p: +10% Electro DMG".to_string(),
                )
            } else {
                return None;
            }
        }
        _ => return None,
    };

    Some(ActiveSetBonusSummary {
        set_name: set_name.to_string(),
        pieces_equipped: pieces,
        tier_activated,
        description,
        buffs,
    })
}

/// Evaluates the Main-Slot (Slot 1) passive combat bonus for a single Echo.
///
/// Returns `None` if `main_echo` is `None` or if the Echo does not have a known Main-Slot
/// stat passive. Elemental DMG% bonuses only apply when `element` matches the Echo's passive.
#[must_use]
pub fn evaluate_main_slot_echo_passive(
    main_echo: Option<&Echo>,
    element: Element,
    resonator_id: Option<&str>,
) -> Option<MainSlotEchoPassive> {
    let echo = main_echo?;
    let key = normalize_echo_passive_name(&echo.name);
    let mut buffs = ActiveBuffs::default();

    let description = match key.as_str() {
        "sentry construct" => {
            if element == Element::Glacio {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.skill_dmg_bonus = 0.12;
            "+12% Glacio DMG, +12% Skill DMG".to_string()
        }
        "lorelei" => {
            if element == Element::Havoc {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.basic_dmg_bonus = 0.12;
            "+12% Havoc DMG, +12% Basic DMG".to_string()
        }
        "dragon of dirge" => {
            if element == Element::Fusion {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.basic_dmg_bonus = 0.12;
            "+12% Fusion DMG, +12% Basic DMG".to_string()
        }
        "reminiscence fenrico" | "fenrico" => {
            if element == Element::Aero {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.heavy_dmg_bonus = 0.12;
            "+12% Aero DMG, +12% Heavy DMG".to_string()
        }
        "reminiscence fleurdelys" | "fleurdelys" => {
            let is_signature_user = resonator_id.is_some_and(|id| {
                let normalized = normalize_sonata_key(id);
                matches!(normalized.as_str(), "cartethyia" | "rover_aero")
            });
            if element == Element::Aero {
                if is_signature_user {
                    buffs.elemental_dmg_bonus = 0.20;
                    "+20% Aero DMG (bonus Cartethyia / Aero Rover)".to_string()
                } else {
                    buffs.elemental_dmg_bonus = 0.10;
                    "+10% Aero DMG".to_string()
                }
            } else {
                "+10% Aero DMG (+20% sur Cartethyia / Aero Rover, hors élément)".to_string()
            }
        }
        "fallacy of no return" => {
            buffs.energy_regen = 0.10;
            buffs.atk_pct = 0.10;
            "+10% ER, +10% ATK".to_string()
        }
        "nightmare crownless" => {
            if element == Element::Havoc {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.basic_dmg_bonus = 0.12;
            "+12% Havoc DMG, +12% Basic DMG".to_string()
        }
        "nightmare inferno rider" => {
            if element == Element::Fusion {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.skill_dmg_bonus = 0.12;
            "+12% Fusion DMG, +12% Skill DMG".to_string()
        }
        "nightmare thundering mephis" => {
            if element == Element::Electro {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.liberation_dmg_bonus = 0.12;
            "+12% Electro DMG, +12% Liberation DMG".to_string()
        }
        "nightmare tempest mephis" => {
            if element == Element::Electro {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.skill_dmg_bonus = 0.12;
            "+12% Electro DMG, +12% Skill DMG".to_string()
        }
        "nightmare mourning aix" => {
            if element == Element::Spectro {
                buffs.elemental_dmg_bonus = 0.12;
            }
            "+12% Spectro DMG".to_string()
        }
        "nightmare feilian beringal" => {
            if element == Element::Aero {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.heavy_dmg_bonus = 0.12;
            "+12% Aero DMG, +12% Heavy DMG".to_string()
        }
        "nightmare impermanence heron" => {
            if element == Element::Havoc {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.heavy_dmg_bonus = 0.12;
            "+12% Havoc DMG, +12% Heavy DMG".to_string()
        }
        "nightmare lampylumen myriad" => {
            if element == Element::Glacio {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.skill_dmg_bonus = 0.12;
            "+12% Glacio DMG, +12% Skill DMG".to_string()
        }
        "nightmare hecate" => {
            if element == Element::Havoc {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.skill_dmg_bonus = 0.12;
            "+12% Havoc DMG, +12% Skill DMG (synergie Echo/Skill)".to_string()
        }
        "nightmare kelpie" => {
            if matches!(element, Element::Glacio | Element::Aero) {
                buffs.elemental_dmg_bonus = 0.12;
            }
            "+12% Glacio / Aero DMG".to_string()
        }
        "jue" => {
            buffs.skill_dmg_bonus = 0.16;
            "+16% Skill DMG".to_string()
        }
        "capitaneus" => {
            if element == Element::Spectro {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.heavy_dmg_bonus = 0.12;
            "+12% Spectro DMG, +12% Heavy DMG".to_string()
        }
        "lioness of glory" => {
            if element == Element::Fusion {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.liberation_dmg_bonus = 0.12;
            "+12% Fusion DMG, +12% Liberation DMG".to_string()
        }
        "the false sovereign" | "false sovereign" => {
            if element == Element::Electro {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.heavy_dmg_bonus = 0.12;
            "+12% Electro DMG, +12% Heavy DMG".to_string()
        }
        "lady of the sea" => {
            if element == Element::Aero {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.liberation_dmg_bonus = 0.12;
            "+12% Aero DMG, +12% Liberation DMG".to_string()
        }
        "corrosaurus" => {
            if element == Element::Fusion {
                buffs.elemental_dmg_bonus = 0.12;
            }
            buffs.echo_dmg_bonus = 0.20;
            "+12% Fusion DMG, +20% Echo Skill DMG".to_string()
        }
        "reminiscence nightmare adam smasher" | "nightmare adam smasher" | "adam smasher" => {
            buffs.crit_rate = 0.15;
            "+15% Crit Rate (Main-Slot Adam Smasher)".to_string()
        }
        _ => return None,
    };

    Some(MainSlotEchoPassive {
        echo_name: echo.name.clone(),
        description,
        buffs,
    })
}

fn passive_buffs_relevance_score(buffs: &ActiveBuffs) -> f64 {
    buffs.atk_pct.max(0.0)
        + buffs.hp_pct.max(0.0)
        + buffs.def_pct.max(0.0)
        + buffs.crit_rate.max(0.0)
        + buffs.crit_dmg.max(0.0)
        + buffs.energy_regen.max(0.0)
        + buffs.elemental_dmg_bonus.max(0.0)
        + buffs.basic_dmg_bonus.max(0.0)
        + buffs.heavy_dmg_bonus.max(0.0)
        + buffs.skill_dmg_bonus.max(0.0)
        + buffs.liberation_dmg_bonus.max(0.0)
        + buffs.echo_dmg_bonus.max(0.0)
        + buffs.coordinated_dmg_bonus.max(0.0)
        + buffs.amplification_bonus.max(0.0)
        + buffs.basic_amp.max(0.0)
        + buffs.heavy_amp.max(0.0)
        + buffs.skill_amp.max(0.0)
        + buffs.liberation_amp.max(0.0)
        + buffs.echo_amp.max(0.0)
        + buffs.coordinated_amp.max(0.0)
        + buffs.elemental_amp.max(0.0)
        + buffs.def_ignore.max(0.0)
        + buffs.res_shred.max(0.0)
}

/// Selects the best Main-Slot (Slot 1) Echo from a loadout.
///
/// Priority (passive bonus relevance first, then Cost-4 tie-breaker):
/// 1. Echo with the highest active non-zero Main-Slot passive bonus for `element`/`resonator_id`
///    (Cost-3 `Capitaneus` / `Corrosaurus` strictly beat passive-less or off-element Cost-4s!).
/// 2. Cost-4 tie-breaker when two Echoes have equal passive bonus magnitude (within `1e-9`).
/// 3. Known Main-Slot passive (even if off-element) before passive-less Cost-4 Echoes.
/// 4. First Cost-4 Echo if no Echo has a known passive; `None` if neither passive nor Cost-4 exists.
#[must_use]
pub fn select_best_main_slot_echo<'a>(
    echoes: &[&'a Echo],
    element: Element,
    resonator_id: Option<&str>,
) -> Option<&'a Echo> {
    let mut best: Option<(&'a Echo, bool, f64, bool, bool)> = None;

    for &echo in echoes {
        let passive = evaluate_main_slot_echo_passive(Some(echo), element, resonator_id);
        let is_cost4 = echo.cost == EchoCost::Cost4;
        let has_known = passive.is_some();
        if !has_known && !is_cost4 {
            continue;
        }
        let score = passive
            .as_ref()
            .map_or(0.0, |p| passive_buffs_relevance_score(&p.buffs));
        let has_nonzero = passive.as_ref().is_some_and(|p| !p.buffs.is_zero());

        let is_better = match best {
            None => true,
            Some((_, best_nonzero, best_score, best_c4, best_known)) => {
                if has_nonzero != best_nonzero {
                    has_nonzero
                } else if (score - best_score).abs() > SONATA_ER_THRESHOLD_EPSILON {
                    score > best_score
                } else if is_cost4 != best_c4 {
                    is_cost4
                } else {
                    has_known && !best_known
                }
            }
        };

        if is_better {
            best = Some((echo, has_nonzero, score, is_cost4, has_known));
        }
    }

    best.map(|(echo, ..)| echo)
}

/// Evaluates both the best Main-Slot Echo passive and activated Sonata set bonuses for a loadout,
/// combining their buffs cleanly into an [`EchoLoadoutPassiveBreakdown`].
///
/// Main-Slot passive ER bonuses (e.g., `Fallacy of No Return` +10% ER) are evaluated **before**
/// Sonata threshold checks so conditional sets like `Tidebreaking Courage` (`>= 250% ER`) account
/// for Main-Slot Energy Regen accurately.
#[must_use]
pub fn evaluate_echo_loadout_passives(
    echoes: &[&Echo],
    element: Element,
    base_total_er: f64,
    resonator_id: Option<&str>,
) -> EchoLoadoutPassiveBreakdown {
    let main_echo = select_best_main_slot_echo(echoes, element, resonator_id);
    let main_slot_passive = evaluate_main_slot_echo_passive(main_echo, element, resonator_id);
    let main_slot_er = main_slot_passive
        .as_ref()
        .map_or(0.0, |passive| passive.buffs.energy_regen);

    let (mut combined_buffs, sonata_bonuses) =
        evaluate_sonata_set_bonuses(echoes, element, base_total_er + main_slot_er);
    if let Some(ref passive) = main_slot_passive {
        combined_buffs.merge_add(&passive.buffs);
    }

    EchoLoadoutPassiveBreakdown {
        sonata_bonuses,
        main_slot_passive,
        combined_buffs,
    }
}

/// Piecewise-linear interpolation helper over sorted `(level, scale)` anchor points.
fn interpolate_level_curve(level: u8, anchors: &[(u8, f64)]) -> f64 {
    let first = anchors[0];
    let last = anchors[anchors.len() - 1];
    let clamped = level.clamp(first.0, last.0);
    for pair in anchors.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if clamped <= x1 {
            if clamped == x0 {
                return y0;
            }
            if clamped == x1 {
                return y1;
            }
            let t = f64::from(clamped - x0) / f64::from(x1 - x0);
            return y0 + t * (y1 - y0);
        }
    }
    last.1
}

/// Returns the Wuthering Waves Resonator base stat scaling factor (`base_atk`, `base_hp`,
/// `base_def`) relative to Lv.90 (`1.0`), clamped to `1..=90`.
///
/// Anchor points: `Lv.1 = 0.12`, `Lv.50 = 0.565`, `Lv.60 = 0.675`, `Lv.70 = 0.785`,
/// `Lv.80 = 0.895`, `Lv.90 = 1.000`.
#[must_use]
pub fn resonator_level_stat_scale(level: u8) -> f64 {
    const ANCHORS: [(u8, f64); 6] = [
        (1, 0.120),
        (50, 0.565),
        (60, 0.675),
        (70, 0.785),
        (80, 0.895),
        (90, 1.000),
    ];
    interpolate_level_curve(level, &ANCHORS)
}

/// Returns the Wuthering Waves Weapon stat scaling factor (`base_atk` and secondary main stat)
/// relative to Lv.90 (`1.0`), clamped to `1..=90`.
///
/// Anchor points: `Lv.1 = 0.14`, `Lv.70 = 0.775`, `Lv.80 = 0.890`, `Lv.90 = 1.000`.
#[must_use]
pub fn weapon_level_stat_scale(level: u8) -> f64 {
    const ANCHORS: [(u8, f64); 4] = [(1, 0.140), (70, 0.775), (80, 0.890), (90, 1.000)];
    interpolate_level_curve(level, &ANCHORS)
}

/// Scales a Lv.90 [`ResonatorStats`] profile to `level` (`1..=120`, stat curve clamped to `1..=90`).
///
/// Base Crit Rate, Crit DMG, and Energy Regen do not scale with Resonator level in WuWa and are
/// preserved unchanged.
#[must_use]
pub fn scale_resonator_stats_for_level(base_lvl90: &ResonatorStats, level: u8) -> ResonatorStats {
    let clamped_level = level.clamp(1, 120);
    let scale = resonator_level_stat_scale(clamped_level);
    ResonatorStats {
        level: clamped_level,
        base_atk: base_lvl90.base_atk * scale,
        base_hp: base_lvl90.base_hp * scale,
        base_def: base_lvl90.base_def * scale,
        ..base_lvl90.clone()
    }
}

/// Scales a Lv.90 [`WeaponStats`] profile to `level` (`1..=90`).
///
/// Weapon base ATK and level-scaled secondary stats scale by [`weapon_level_stat_scale`];
/// passive `dmg_bonus` depends on Syntonization rank rather than weapon level and is preserved.
#[must_use]
pub fn scale_weapon_stats_for_level(base_lvl90: &WeaponStats, level: u8) -> WeaponStats {
    let scale = weapon_level_stat_scale(level);
    WeaponStats {
        base_atk: base_lvl90.base_atk * scale,
        atk_pct: base_lvl90.atk_pct * scale,
        hp_pct: base_lvl90.hp_pct * scale,
        def_pct: base_lvl90.def_pct * scale,
        crit_rate: base_lvl90.crit_rate * scale,
        crit_dmg: base_lvl90.crit_dmg * scale,
        energy_regen: base_lvl90.energy_regen * scale,
        ..base_lvl90.clone()
    }
}

/// Returns the Wuthering Waves Forte skill level damage multiplier relative to Lv.10 (`1.0`),
/// clamped to `1..=10` (canonical `1.988x` Lv.1 → Lv.10 progression).
#[must_use]
pub fn forte_skill_level_multiplier(level: u8) -> f64 {
    const CURVE: [f64; 10] = [
        0.503, 0.544, 0.585, 0.642, 0.683, 0.731, 0.796, 0.861, 0.927, 1.000,
    ];
    let idx = usize::from(level.clamp(1, 10)) - 1;
    CURVE[idx]
}

/// Models the passive stat/damage bonuses granted by `0..=10` unlocked Forte tree nodes:
/// - Nodes `1..=8` (4 minor + 4 major stat nodes): `+1.5%` primary scaling stat (`atk_pct`,
///   `hp_pct`, or `def_pct`) per node, totaling `+12%` at 8 unlocked stat nodes.
/// - Nodes `9..=10` (2 Inherent Skill nodes): `+5%` general `elemental_dmg_bonus` each,
///   totaling `+10%` DMG bonus when both Inherent Skills are unlocked.
#[must_use]
pub fn forte_bonus_nodes_buffs(unlocked_nodes: u8, scaling_stat: ScalingStat) -> ActiveBuffs {
    let clamped = unlocked_nodes.min(10);
    let stat_nodes = clamped.min(8);
    let inherent_nodes = clamped.saturating_sub(8);

    let stat_bonus = f64::from(stat_nodes) * 0.015;
    let mut buffs = ActiveBuffs::default();
    match scaling_stat {
        ScalingStat::Atk => buffs.atk_pct = stat_bonus,
        ScalingStat::Hp => buffs.hp_pct = stat_bonus,
        ScalingStat::Def => buffs.def_pct = stat_bonus,
    }
    buffs.elemental_dmg_bonus = f64::from(inherent_nodes) * 0.05;
    buffs
}

/// Maps a [`DamageKind`] to the corresponding Forte skill level from
/// `[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`.
///
/// `Outro` and `Echo` damage are unaffected by Forte talent levels and return `10` (`1.0x`).
#[must_use]
pub const fn forte_level_for_damage_kind(levels: [u8; 5], kind: DamageKind) -> u8 {
    match kind {
        DamageKind::Basic | DamageKind::Heavy => levels[0],
        DamageKind::Skill => levels[1],
        DamageKind::Coordinated => levels[2],
        DamageKind::Liberation => levels[3],
        DamageKind::Intro => levels[4],
        DamageKind::Outro | DamageKind::Echo => 10,
    }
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
    validate_finite("weapon.hp_pct", weapon.hp_pct)?;
    validate_finite("weapon.def_pct", weapon.def_pct)?;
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
    use crate::echo::SubstatRoll;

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
            hp_pct: 0.0,
            def_pct: 0.0,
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
            quantity: 1,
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
            quantity: 1,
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
            quantity: 1,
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
            echo_dmg_bonus: 0.35,
            coordinated_dmg_bonus: 0.80,
            amplification_bonus: 0.45,
            basic_amp: 0.38,
            heavy_amp: 0.25,
            skill_amp: 0.25,
            liberation_amp: 0.25,
            echo_amp: 0.20,
            coordinated_amp: 0.15,
            elemental_amp: 0.20,
            def_ignore: 0.18,
            res_shred: 0.10,
        };

        let stats =
            aggregate_character_stats(&resonator, &weapon, &[&echo_4, &echo_3, &echo_1], &buffs)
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
        assert!(approx_eq(
            stats.scaling_stat_value(ScalingStat::Atk),
            stats.atk,
            1e-9
        ));
        assert!(approx_eq(
            stats.scaling_stat_value(ScalingStat::Hp),
            stats.hp,
            1e-9
        ));
        assert!(approx_eq(
            stats.scaling_stat_value(ScalingStat::Def),
            stats.def,
            1e-9
        ));

        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Basic),
            0.12,
            1e-9
        ));
        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Heavy),
            0.14,
            1e-9
        ));
        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Skill),
            0.30,
            1e-9
        ));
        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Liberation),
            0.20,
            1e-9
        ));
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Intro), 0.0);
        assert_eq!(stats.skill_type_dmg_bonus(DamageKind::Outro), 0.0);
        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Echo),
            0.35,
            1e-9
        ));
        assert!(approx_eq(
            stats.skill_type_dmg_bonus(DamageKind::Coordinated),
            0.80,
            1e-9
        ));
        // Amplification per damage kind = amplification_bonus (0.45) + elemental_amp (0.20) + kind_amp
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Basic),
            0.45 + 0.20 + 0.38,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Heavy),
            0.45 + 0.20 + 0.25,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Skill),
            0.45 + 0.20 + 0.25,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Liberation),
            0.45 + 0.20 + 0.25,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Echo),
            0.45 + 0.20 + 0.20,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Coordinated),
            0.45 + 0.20 + 0.15,
            1e-9
        ));
        assert!(approx_eq(
            stats.amplification_for(DamageKind::Intro),
            0.45 + 0.20,
            1e-9
        ));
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
            quantity: 1,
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
            quantity: 1,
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
            quantity: 1,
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
            hp_pct: 0.0,
            def_pct: 0.0,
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
            main_stat_kind: MainStatKind::DefPct,
            main_stat_value: 0.18,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 1,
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

    fn test_echo(id: &str, name: &str, cost: EchoCost, sonata_set: &str) -> Echo {
        Echo {
            id: id.to_string(),
            name: name.to_string(),
            cost,
            sonata_set: sonata_set.to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![],
            locked_by_resonator: None,
            quantity: 1,
        }
    }

    #[test]
    fn active_buffs_merge_add_sums_all_fields() {
        let mut a = ActiveBuffs {
            atk_pct: 0.10,
            flat_atk: 50.0,
            hp_pct: 0.05,
            flat_hp: 200.0,
            def_pct: 0.08,
            flat_def: 30.0,
            crit_rate: 0.10,
            crit_dmg: 0.20,
            energy_regen: 0.10,
            elemental_dmg_bonus: 0.15,
            basic_dmg_bonus: 0.05,
            heavy_dmg_bonus: 0.06,
            skill_dmg_bonus: 0.07,
            liberation_dmg_bonus: 0.08,
            echo_dmg_bonus: 0.20,
            coordinated_dmg_bonus: 0.40,
            amplification_bonus: 0.15,
            basic_amp: 0.10,
            heavy_amp: 0.11,
            skill_amp: 0.12,
            liberation_amp: 0.13,
            echo_amp: 0.14,
            coordinated_amp: 0.15,
            elemental_amp: 0.20,
            def_ignore: 0.10,
            res_shred: 0.05,
        };
        let b = ActiveBuffs {
            atk_pct: 0.20,
            flat_atk: 100.0,
            hp_pct: 0.15,
            flat_hp: 300.0,
            def_pct: 0.12,
            flat_def: 45.0,
            crit_rate: 0.125,
            crit_dmg: 0.25,
            energy_regen: 0.10,
            elemental_dmg_bonus: 0.30,
            basic_dmg_bonus: 0.12,
            heavy_dmg_bonus: 0.12,
            skill_dmg_bonus: 0.16,
            liberation_dmg_bonus: 0.12,
            echo_dmg_bonus: 0.16,
            coordinated_dmg_bonus: 0.40,
            amplification_bonus: 0.20,
            basic_amp: 0.28,
            heavy_amp: 0.14,
            skill_amp: 0.13,
            liberation_amp: 0.12,
            echo_amp: 0.06,
            coordinated_amp: 0.10,
            elemental_amp: 0.03,
            def_ignore: 0.08,
            res_shred: 0.10,
        };
        a.merge_add(&b);
        assert!(approx_eq(a.atk_pct, 0.30, 1e-9));
        assert!(approx_eq(a.flat_atk, 150.0, 1e-9));
        assert!(approx_eq(a.hp_pct, 0.20, 1e-9));
        assert!(approx_eq(a.flat_hp, 500.0, 1e-9));
        assert!(approx_eq(a.def_pct, 0.20, 1e-9));
        assert!(approx_eq(a.flat_def, 75.0, 1e-9));
        assert!(approx_eq(a.crit_rate, 0.225, 1e-9));
        assert!(approx_eq(a.crit_dmg, 0.45, 1e-9));
        assert!(approx_eq(a.energy_regen, 0.20, 1e-9));
        assert!(approx_eq(a.elemental_dmg_bonus, 0.45, 1e-9));
        assert!(approx_eq(a.basic_dmg_bonus, 0.17, 1e-9));
        assert!(approx_eq(a.heavy_dmg_bonus, 0.18, 1e-9));
        assert!(approx_eq(a.skill_dmg_bonus, 0.23, 1e-9));
        assert!(approx_eq(a.liberation_dmg_bonus, 0.20, 1e-9));
        assert!(approx_eq(a.echo_dmg_bonus, 0.36, 1e-9));
        assert!(approx_eq(a.coordinated_dmg_bonus, 0.80, 1e-9));
        assert!(approx_eq(a.amplification_bonus, 0.35, 1e-9));
        assert!(approx_eq(a.basic_amp, 0.38, 1e-9));
        assert!(approx_eq(a.heavy_amp, 0.25, 1e-9));
        assert!(approx_eq(a.skill_amp, 0.25, 1e-9));
        assert!(approx_eq(a.liberation_amp, 0.25, 1e-9));
        assert!(approx_eq(a.echo_amp, 0.20, 1e-9));
        assert!(approx_eq(a.coordinated_amp, 0.25, 1e-9));
        assert!(approx_eq(a.elemental_amp, 0.23, 1e-9));
        assert!(approx_eq(a.def_ignore, 0.18, 1e-9));
        assert!(approx_eq(a.res_shred, 0.15, 1e-9));
    }

    #[test]
    fn sonata_3p_dream_of_the_lost_plus_2p_sun_sinking_eclipse() {
        let e1 = test_echo(
            "e1",
            "Nightmare: Hecate",
            EchoCost::Cost4,
            "Dream of the Lost",
        );
        let e2 = test_echo("e2", "Tambourinist", EchoCost::Cost3, "dream_of_the_lost");
        let e3 = test_echo("e3", "Havoc Warrior", EchoCost::Cost1, "Dream of the Lost");
        let e4 = test_echo(
            "e4",
            "Havoc Dreadmane",
            EchoCost::Cost3,
            "Sun-sinking Eclipse",
        );
        let e5 = test_echo("e5", "Roseshroom", EchoCost::Cost1, "sun_sinking_eclipse");

        let (buffs, summaries) =
            evaluate_sonata_set_bonuses(&[&e1, &e2, &e3, &e4, &e5], Element::Havoc, 1.20);

        assert!(approx_eq(buffs.crit_rate, 0.20, 1e-9));
        assert!(approx_eq(buffs.echo_dmg_bonus, 0.35, 1e-9));
        assert!(approx_eq(buffs.elemental_dmg_bonus, 0.10, 1e-9));
        assert_eq!(summaries.len(), 2);
        // Sorted by (-tier_activated, set_name) => 3p Dream of the Lost first, then 2p Sun-sinking Eclipse
        assert_eq!(summaries[0].set_name, "Dream of the Lost");
        assert_eq!(summaries[0].pieces_equipped, 3);
        assert_eq!(summaries[0].tier_activated, 3);
        assert_eq!(summaries[1].set_name, "Sun-sinking Eclipse");
        assert_eq!(summaries[1].pieces_equipped, 2);
        assert_eq!(summaries[1].tier_activated, 2);
    }

    #[test]
    fn sonata_distinct_species_rule_ignores_duplicate_echo_names() {
        let dup1 = test_echo("e1", "Tambourinist", EchoCost::Cost3, "Dream of the Lost");
        let dup2 = test_echo("e2", "tambourinist", EchoCost::Cost3, "Dream of the Lost");
        let dup3 = test_echo(
            "e3",
            "  TAMBOURINIST ",
            EchoCost::Cost3,
            "Dream of the Lost",
        );

        let (buffs, summaries) =
            evaluate_sonata_set_bonuses(&[&dup1, &dup2, &dup3], Element::Havoc, 1.00);

        // 3 identical-name echoes count as only 1 distinct species => no 3p bonus activated!
        assert!(buffs.is_zero());
        assert!(summaries.is_empty());
    }

    #[test]
    fn sonata_tidebreaking_courage_5p_er_250_threshold_activation() {
        let e1 = test_echo(
            "e1",
            "Dragon of Dirge",
            EchoCost::Cost4,
            "Tidebreaking Courage",
        );
        let e2 = test_echo("e2", "Hurriclaw", EchoCost::Cost3, "Tidebreaking Courage");
        let e3 = test_echo(
            "e3",
            "Questless Knight",
            EchoCost::Cost3,
            "Tidebreaking Courage",
        );
        let e4 = test_echo("e4", "Fae Ignis", EchoCost::Cost1, "Tidebreaking Courage");
        let e5 = test_echo(
            "e5",
            "Nimbus Wraith",
            EchoCost::Cost1,
            "Tidebreaking Courage",
        );
        let loadout = [&e1, &e2, &e3, &e4, &e5];

        // Below 250% ER after +10% 2p bonus (239% + 10% = 249% < 250%)
        let (buffs_low, sum_low) = evaluate_sonata_set_bonuses(&loadout, Element::Fusion, 2.39);
        assert!(approx_eq(buffs_low.energy_regen, 0.10, 1e-9));
        assert!(approx_eq(buffs_low.atk_pct, 0.15, 1e-9));
        assert!(approx_eq(buffs_low.elemental_dmg_bonus, 0.0, 1e-9));
        assert_eq!(sum_low.len(), 1);
        assert_eq!(sum_low[0].tier_activated, 5);
        assert!(sum_low[0].description.contains("non atteint"));

        // Exactly 240% base ER + 10% from 2p = 250% ER => activates +30% Elemental DMG!
        let (buffs_high, sum_high) = evaluate_sonata_set_bonuses(&loadout, Element::Fusion, 2.40);
        assert!(approx_eq(buffs_high.energy_regen, 0.10, 1e-9));
        assert!(approx_eq(buffs_high.atk_pct, 0.15, 1e-9));
        assert!(approx_eq(buffs_high.elemental_dmg_bonus, 0.30, 1e-9));
        assert_eq!(sum_high.len(), 1);
        assert!(sum_high[0].description.contains("≥250% ER actif"));
    }

    #[test]
    fn sonata_crown_of_valor_3p_grants_atk_and_crit_dmg() {
        let e1 = test_echo("e1", "Echo A", EchoCost::Cost4, "Crown of Valor");
        let e2 = test_echo("e2", "Echo B", EchoCost::Cost3, "Crown of Valor");
        let e3 = test_echo("e3", "Echo C", EchoCost::Cost1, "crown_of_valor");

        // 2 pieces should NOT activate Crown of Valor (3-piece set)
        let (buffs_2, sum_2) = evaluate_sonata_set_bonuses(&[&e1, &e2], Element::Electro, 1.00);
        assert!(buffs_2.is_zero());
        assert!(sum_2.is_empty());

        // 3 distinct pieces activate +30% ATK & +20% Crit DMG
        let (buffs_3, sum_3) =
            evaluate_sonata_set_bonuses(&[&e1, &e2, &e3], Element::Electro, 1.00);
        assert!(approx_eq(buffs_3.atk_pct, 0.30, 1e-9));
        assert!(approx_eq(buffs_3.crit_dmg, 0.20, 1e-9));
        assert_eq!(sum_3.len(), 1);
        assert_eq!(sum_3[0].tier_activated, 3);
    }

    #[test]
    fn sonata_all_elemental_and_specialized_sets_respect_element_matching() {
        let mk5 = |set: &str| {
            [
                test_echo("1", "A", EchoCost::Cost4, set),
                test_echo("2", "B", EchoCost::Cost3, set),
                test_echo("3", "C", EchoCost::Cost3, set),
                test_echo("4", "D", EchoCost::Cost1, set),
                test_echo("5", "E", EchoCost::Cost1, set),
            ]
        };

        // Frosty Resolve 5p on Glacio vs off-element
        let frosty = mk5("Frosty Resolve");
        let refs: Vec<&Echo> = frosty.iter().collect();
        let (glacio_b, _) = evaluate_sonata_set_bonuses(&refs, Element::Glacio, 1.0);
        assert!(approx_eq(glacio_b.skill_dmg_bonus, 0.48, 1e-9));
        assert!(approx_eq(glacio_b.elemental_dmg_bonus, 0.225, 1e-9));
        let (spectro_b, _) = evaluate_sonata_set_bonuses(&refs, Element::Spectro, 1.0);
        assert!(approx_eq(spectro_b.skill_dmg_bonus, 0.48, 1e-9));
        assert!(approx_eq(spectro_b.elemental_dmg_bonus, 0.0, 1e-9));

        // Eternal Radiance 5p: +25% Spectro DMG + 20% CR
        let eternal = mk5("Eternal Radiance");
        let refs: Vec<&Echo> = eternal.iter().collect();
        let (et_b, _) = evaluate_sonata_set_bonuses(&refs, Element::Spectro, 1.0);
        assert!(approx_eq(et_b.elemental_dmg_bonus, 0.25, 1e-9));
        assert!(approx_eq(et_b.crit_rate, 0.20, 1e-9));

        // Windward Pilgrimage 5p: +40% Aero DMG + 10% CR
        let windward = mk5("Windward Pilgrimage");
        let refs: Vec<&Echo> = windward.iter().collect();
        let (wp_b, _) = evaluate_sonata_set_bonuses(&refs, Element::Aero, 1.0);
        assert!(approx_eq(wp_b.elemental_dmg_bonus, 0.40, 1e-9));
        assert!(approx_eq(wp_b.crit_rate, 0.10, 1e-9));

        // Gusts of Welkin 5p: +40% Aero DMG
        let welkin = mk5("Gusts of Welkin");
        let refs: Vec<&Echo> = welkin.iter().collect();
        let (gw_b, _) = evaluate_sonata_set_bonuses(&refs, Element::Aero, 1.0);
        assert!(approx_eq(gw_b.elemental_dmg_bonus, 0.40, 1e-9));

        // Rejuvenating Glow 5p: +15% ATK
        let rejuv = mk5("Rejuvenating Glow");
        let refs: Vec<&Echo> = rejuv.iter().collect();
        let (rg_b, rg_s) = evaluate_sonata_set_bonuses(&refs, Element::Spectro, 1.0);
        assert!(approx_eq(rg_b.atk_pct, 0.15, 1e-9));
        assert_eq!(rg_s[0].tier_activated, 5);

        // Midnight Veil 5p: +10% Havoc DMG self + 5p summary emitted
        let veil = mk5("Midnight Veil");
        let refs: Vec<&Echo> = veil.iter().collect();
        let (mv_b, mv_s) = evaluate_sonata_set_bonuses(&refs, Element::Havoc, 1.0);
        assert!(approx_eq(mv_b.elemental_dmg_bonus, 0.10, 1e-9));
        assert_eq!(mv_s[0].tier_activated, 5);
    }

    #[test]
    fn main_slot_fleurdelys_grants_20pct_on_cartethyia_and_rover_aero_vs_10pct_on_jiyan() {
        let fleur = test_echo(
            "e_fleur",
            "Reminiscence: Fleurdelys",
            EchoCost::Cost4,
            "Windward Pilgrimage",
        );

        let cart = evaluate_main_slot_echo_passive(Some(&fleur), Element::Aero, Some("cartethyia"))
            .expect("fleurdelys passive");
        assert!(approx_eq(cart.buffs.elemental_dmg_bonus, 0.20, 1e-9));

        let rover =
            evaluate_main_slot_echo_passive(Some(&fleur), Element::Aero, Some("rover_aero"))
                .expect("fleurdelys passive on rover_aero");
        assert!(approx_eq(rover.buffs.elemental_dmg_bonus, 0.20, 1e-9));

        let jiyan = evaluate_main_slot_echo_passive(Some(&fleur), Element::Aero, Some("jiyan"))
            .expect("fleurdelys passive on jiyan");
        assert!(approx_eq(jiyan.buffs.elemental_dmg_bonus, 0.10, 1e-9));

        // Off-element gets 0% elemental bonus
        let off_el =
            evaluate_main_slot_echo_passive(Some(&fleur), Element::Havoc, Some("cartethyia"))
                .expect("fleurdelys passive off-element");
        assert!(approx_eq(off_el.buffs.elemental_dmg_bonus, 0.0, 1e-9));
    }

    #[test]
    fn main_slot_fenrico_sentry_construct_and_selector_priorities() {
        let fenrico = test_echo(
            "e_fen",
            "Reminiscence: Fenrico",
            EchoCost::Cost4,
            "Sierra Gale",
        );
        let fen_p = evaluate_main_slot_echo_passive(Some(&fenrico), Element::Aero, Some("jiyan"))
            .expect("fenrico passive");
        assert!(approx_eq(fen_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(fen_p.buffs.heavy_dmg_bonus, 0.12, 1e-9));

        let sentry = test_echo(
            "e_sen",
            "Sentry Construct",
            EchoCost::Cost4,
            "Frosty Resolve",
        );
        let sen_p =
            evaluate_main_slot_echo_passive(Some(&sentry), Element::Glacio, Some("carlotta"))
                .expect("sentry passive");
        assert!(approx_eq(sen_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(sen_p.buffs.skill_dmg_bonus, 0.12, 1e-9));

        // Jué with diacritic and Nightmare: Kelpie dual-element
        let jue = test_echo("e_jue", "Jué", EchoCost::Cost4, "Celestial Light");
        let jue_p = evaluate_main_slot_echo_passive(Some(&jue), Element::Spectro, Some("jinhsi"))
            .expect("jue passive");
        assert!(approx_eq(jue_p.buffs.skill_dmg_bonus, 0.16, 1e-9));

        let kelpie = test_echo(
            "e_kelp",
            "Nightmare: Kelpie",
            EchoCost::Cost4,
            "Gusts of Welkin",
        );
        let kelp_glacio = evaluate_main_slot_echo_passive(Some(&kelpie), Element::Glacio, None)
            .expect("kelpie glacio");
        assert!(approx_eq(kelp_glacio.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        let kelp_aero = evaluate_main_slot_echo_passive(Some(&kelpie), Element::Aero, None)
            .expect("kelpie aero");
        assert!(approx_eq(kelp_aero.buffs.elemental_dmg_bonus, 0.12, 1e-9));

        // Selector falls back to Cost-3 Capitaneus when no Cost-4 is equipped
        let cap = test_echo("e_cap", "Capitaneus", EchoCost::Cost3, "Eternal Radiance");
        let filler = test_echo("e_c1", "Clang Bang", EchoCost::Cost1, "Eternal Radiance");
        let selected = select_best_main_slot_echo(&[&filler, &cap], Element::Spectro, Some("zani"));
        assert_eq!(selected.map(|e| e.id.as_str()), Some("e_cap"));

        let breakdown =
            evaluate_echo_loadout_passives(&[&filler, &cap], Element::Spectro, 1.0, Some("zani"));
        assert!(approx_eq(
            breakdown.combined_buffs.elemental_dmg_bonus,
            0.22,
            1e-9
        )); // 10% 2p + 12% Capitaneus
        assert!(approx_eq(
            breakdown.combined_buffs.heavy_dmg_bonus,
            0.12,
            1e-9
        ));
    }

    #[test]
    fn weapon_hp_pct_and_def_pct_boost_aggregated_hp_and_def_and_validate_finiteness() {
        let cartethyia = ResonatorStats {
            id: "cartethyia".to_string(),
            name: "Cartethyia".to_string(),
            element: Element::Aero,
            level: 90,
            base_atk: 312.5,
            base_hp: 14800.0,
            base_def: 611.0,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.50,
            base_energy_regen: 1.00,
        };

        let defiers_thorn = WeaponStats {
            id: "defiers_thorn".to_string(),
            name: "Defier's Thorn".to_string(),
            base_atk: 412.5,
            atk_pct: 0.0,
            hp_pct: 0.89,
            def_pct: 0.15,
            crit_rate: 0.0,
            crit_dmg: 0.0,
            energy_regen: 0.0,
            dmg_bonus: 0.28,
        };

        let stats =
            aggregate_character_stats(&cartethyia, &defiers_thorn, &[], &ActiveBuffs::default())
                .expect("valid HP% weapon");

        // HP = 14800 * (1 + 0.89) = 27972.0
        assert!(approx_eq(stats.hp, 14800.0 * 1.89, 1e-9));
        // DEF = 611 * (1 + 0.15) = 702.65
        assert!(approx_eq(stats.def, 611.0 * 1.15, 1e-9));

        let mut bad_hp_wpn = defiers_thorn.clone();
        bad_hp_wpn.hp_pct = f64::NAN;
        assert!(matches!(
            aggregate_character_stats(&cartethyia, &bad_hp_wpn, &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidStat {
                field: "weapon.hp_pct",
                ..
            })
        ));

        let mut bad_def_wpn = defiers_thorn;
        bad_def_wpn.def_pct = f64::INFINITY;
        assert!(matches!(
            aggregate_character_stats(&cartethyia, &bad_def_wpn, &[], &ActiveBuffs::default()),
            Err(DomainError::InvalidStat {
                field: "weapon.def_pct",
                ..
            })
        ));
    }

    #[test]
    fn sonata_2_4_to_3_0_new_3p_and_5p_sets_apply_expected_buffs() {
        let mk_n = |set: &str, count: usize| -> Vec<Echo> {
            let names = ["Echo A", "Echo B", "Echo C", "Echo D", "Echo E"];
            (0..count)
                .map(|i| test_echo(&format!("e{i}"), names[i], EchoCost::Cost3, set))
                .collect()
        };

        // Flaming Clawprint 5p: +25% Fusion DMG (matching) + 20% Liberation DMG
        let claw5 = mk_n("Flaming Clawprint", 5);
        let refs: Vec<&Echo> = claw5.iter().collect();
        let (fc_fusion, fc_sum) = evaluate_sonata_set_bonuses(&refs, Element::Fusion, 1.3);
        assert!(approx_eq(fc_fusion.elemental_dmg_bonus, 0.25, 1e-9));
        assert!(approx_eq(fc_fusion.liberation_dmg_bonus, 0.20, 1e-9));
        assert_eq!(fc_sum[0].set_name, "Flaming Clawprint");
        assert_eq!(fc_sum[0].tier_activated, 5);
        // Off-element still gets +20% Liberation DMG, 0% Fusion DMG
        let (fc_aero, _) = evaluate_sonata_set_bonuses(&refs, Element::Aero, 1.3);
        assert!(approx_eq(fc_aero.elemental_dmg_bonus, 0.0, 1e-9));
        assert!(approx_eq(fc_aero.liberation_dmg_bonus, 0.20, 1e-9));

        // Law of Harmony 3p: no 2p bonus; 3p grants +30% Heavy DMG
        let law2 = mk_n("Law of Harmony", 2);
        let refs2: Vec<&Echo> = law2.iter().collect();
        let (lh_2, lh_2s) = evaluate_sonata_set_bonuses(&refs2, Element::Aero, 1.2);
        assert!(lh_2.is_zero());
        assert!(lh_2s.is_empty());
        let law3 = mk_n("Law of Harmony", 3);
        let refs3: Vec<&Echo> = law3.iter().collect();
        let (lh_3, lh_3s) = evaluate_sonata_set_bonuses(&refs3, Element::Aero, 1.2);
        assert!(approx_eq(lh_3.heavy_dmg_bonus, 0.30, 1e-9));
        assert!(approx_eq(lh_3.echo_dmg_bonus, 0.16, 1e-9));
        assert_eq!(lh_3s[0].set_name, "Law of Harmony");
        assert_eq!(lh_3s[0].tier_activated, 3);

        // Flamewing's Shadow 3p (mixing display name with apostrophe + snake_case ID!) + 2p Molten Rift
        let fs1 = test_echo("fs1", "Corrosaurus", EchoCost::Cost3, "Flamewing's Shadow");
        let fs2 = test_echo("fs2", "Cinder Hound", EchoCost::Cost3, "flamewings_shadow");
        let fs3 = test_echo("fs3", "Pyro Sprite", EchoCost::Cost1, "Flamewing's Shadow");
        let mr1 = test_echo("mr1", "Inferno Rider", EchoCost::Cost4, "Molten Rift");
        let mr2 = test_echo("mr2", "Fusion Prism", EchoCost::Cost1, "molten_rift");
        let (fs_buffs, fs_sum) =
            evaluate_sonata_set_bonuses(&[&fs1, &fs2, &fs3, &mr1, &mr2], Element::Fusion, 1.15);
        assert!(approx_eq(fs_buffs.crit_rate, 0.20, 1e-9));
        assert!(approx_eq(fs_buffs.elemental_dmg_bonus, 0.26, 1e-9)); // 16% Flamewing's Shadow + 10% Molten Rift
        assert_eq!(fs_sum.len(), 2);
        assert_eq!(fs_sum[0].set_name, "Flamewing's Shadow");
        assert_eq!(fs_sum[0].tier_activated, 3);
        assert_eq!(fs_sum[1].set_name, "Molten Rift");
        assert_eq!(fs_sum[1].tier_activated, 2);

        // Thread of Severed Fate 3p: +20% ATK & +30% Liberation DMG
        let tsf = mk_n("Thread of Severed Fate", 3);
        let refs: Vec<&Echo> = tsf.iter().collect();
        let (tsf_b, tsf_s) = evaluate_sonata_set_bonuses(&refs, Element::Havoc, 1.3);
        assert!(approx_eq(tsf_b.atk_pct, 0.20, 1e-9));
        assert!(approx_eq(tsf_b.liberation_dmg_bonus, 0.30, 1e-9));
        assert_eq!(tsf_s[0].set_name, "Thread of Severed Fate");
        assert_eq!(tsf_s[0].tier_activated, 3);

        // Pact of Neonlight Leap 5p: +10% Spectro DMG self + Outro description
        let pact = mk_n("Pact of Neonlight Leap", 5);
        let refs: Vec<&Echo> = pact.iter().collect();
        let (pn_b, pn_s) = evaluate_sonata_set_bonuses(&refs, Element::Spectro, 1.35);
        assert!(approx_eq(pn_b.elemental_dmg_bonus, 0.10, 1e-9));
        assert_eq!(pn_s[0].tier_activated, 5);

        // Halo of Starry Radiance 5p: +15% ATK teamwide
        let halo = mk_n("Halo of Starry Radiance", 5);
        let refs: Vec<&Echo> = halo.iter().collect();
        let (hr_b, hr_s) = evaluate_sonata_set_bonuses(&refs, Element::Fusion, 2.4);
        assert!(approx_eq(hr_b.atk_pct, 0.15, 1e-9));
        assert_eq!(hr_s[0].tier_activated, 5);

        // Rite of Gilded Revelation 5p: +40% Spectro DMG (matching) vs 0% off-element
        let rite = mk_n("Rite of Gilded Revelation", 5);
        let refs: Vec<&Echo> = rite.iter().collect();
        let (rg_spec, rg_s) = evaluate_sonata_set_bonuses(&refs, Element::Spectro, 1.2);
        assert!(approx_eq(rg_spec.elemental_dmg_bonus, 0.40, 1e-9));
        assert_eq!(rg_s[0].set_name, "Rite of Gilded Revelation");
        assert_eq!(rg_s[0].tier_activated, 5);
        let (rg_havoc, _) = evaluate_sonata_set_bonuses(&refs, Element::Havoc, 1.2);
        assert!(approx_eq(rg_havoc.elemental_dmg_bonus, 0.0, 1e-9));
    }

    #[test]
    fn main_slot_2_4_to_2_7_bosses_lioness_sovereign_lady_and_corrosaurus() {
        let lioness = test_echo(
            "e_lion",
            "Lioness of Glory",
            EchoCost::Cost4,
            "Flaming Clawprint",
        );
        let lion_p = evaluate_main_slot_echo_passive(Some(&lioness), Element::Fusion, Some("lupa"))
            .expect("lioness passive");
        assert!(approx_eq(lion_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(lion_p.buffs.liberation_dmg_bonus, 0.12, 1e-9));

        let sovereign = test_echo(
            "e_sov",
            "The False Sovereign",
            EchoCost::Cost4,
            "Crown of Valor",
        );
        let sov_p =
            evaluate_main_slot_echo_passive(Some(&sovereign), Element::Electro, Some("augusta"))
                .expect("false sovereign passive");
        assert!(approx_eq(sov_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(sov_p.buffs.heavy_dmg_bonus, 0.12, 1e-9));
        // Short alias "False Sovereign" also matches
        let sov_short = test_echo(
            "e_sov2",
            "False Sovereign",
            EchoCost::Cost4,
            "Crown of Valor",
        );
        let sov_short_p =
            evaluate_main_slot_echo_passive(Some(&sov_short), Element::Electro, Some("augusta"))
                .expect("short false sovereign passive");
        assert!(approx_eq(sov_short_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(sov_short_p.buffs.heavy_dmg_bonus, 0.12, 1e-9));

        let lady = test_echo(
            "e_lady",
            "Lady of the Sea",
            EchoCost::Cost4,
            "Crown of Valor",
        );
        let lady_p = evaluate_main_slot_echo_passive(Some(&lady), Element::Aero, Some("iuno"))
            .expect("lady of the sea passive");
        assert!(approx_eq(lady_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(lady_p.buffs.liberation_dmg_bonus, 0.12, 1e-9));

        let corro = test_echo(
            "e_corro",
            "Corrosaurus",
            EchoCost::Cost3,
            "Flamewing's Shadow",
        );
        let corro_p =
            evaluate_main_slot_echo_passive(Some(&corro), Element::Fusion, Some("galbrena"))
                .expect("corrosaurus passive");
        assert!(approx_eq(corro_p.buffs.elemental_dmg_bonus, 0.12, 1e-9));
        assert!(approx_eq(corro_p.buffs.echo_dmg_bonus, 0.20, 1e-9));
        assert!(corro_p.description.contains("+20% Echo Skill DMG"));
        // Off-element Corrosaurus gives 0% elemental bonus but still +20% Echo Skill DMG
        let corro_off = evaluate_main_slot_echo_passive(Some(&corro), Element::Glacio, None)
            .expect("corro off");
        assert!(approx_eq(corro_off.buffs.elemental_dmg_bonus, 0.0, 1e-9));
        assert!(approx_eq(corro_off.buffs.echo_dmg_bonus, 0.20, 1e-9));
    }

    #[test]
    fn lingering_tunes_empyrean_anthem_main_slot_priority_and_tidebreaking_fallacy_er() {
        // 1. Lingering Tunes 2p (+10% ATK) and 5p (+30% ATK total = +10% 2p + 20% 4 stacks)
        let lt: Vec<Echo> = [
            "Mech Abomination",
            "Chasm Guardian",
            "Autopuppet",
            "Zig Zag",
            "Traffic Illuminator",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, name)| test_echo(&format!("lt_{i}"), name, EchoCost::Cost3, "Lingering Tunes"))
        .collect();
        let (lt2, lt2_s) = evaluate_sonata_set_bonuses(&[&lt[0], &lt[1]], Element::Electro, 1.0);
        assert!(approx_eq(lt2.atk_pct, 0.10, 1e-9));
        assert_eq!(lt2_s[0].set_name, "Lingering Tunes");
        assert_eq!(lt2_s[0].tier_activated, 2);

        let lt5_refs: Vec<&Echo> = lt.iter().collect();
        let (lt5, lt5_s) = evaluate_sonata_set_bonuses(&lt5_refs, Element::Electro, 1.0);
        assert!(approx_eq(lt5.atk_pct, 0.30, 1e-9));
        assert_eq!(lt5_s[0].tier_activated, 5);
        assert!(lt5_s[0].description.contains("Outro DMG +60%"));

        // 2. Empyrean Anthem 5p grants +10% ER and +80% Coordinated DMG
        let ea: Vec<Echo> = ["Hecate", "Chasm", "Rocksteady", "Whiff", "Fission"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                test_echo(&format!("ea_{i}"), name, EchoCost::Cost3, "Empyrean Anthem")
            })
            .collect();
        let ea_refs: Vec<&Echo> = ea.iter().collect();
        let (ea5, _) = evaluate_sonata_set_bonuses(&ea_refs, Element::Glacio, 1.2);
        assert!(approx_eq(ea5.energy_regen, 0.10, 1e-9));
        assert!(approx_eq(ea5.coordinated_dmg_bonus, 0.80, 1e-9));

        // 3. select_best_main_slot_echo NEVER prefers a passive-less Cost-4 over Cost-3 with active passive
        let passive_less_c4 =
            test_echo("c4_none", "Dreamless", EchoCost::Cost4, "Eternal Radiance");
        let capitaneus = test_echo("c3_cap", "Capitaneus", EchoCost::Cost3, "Eternal Radiance");
        let chosen = select_best_main_slot_echo(
            &[&passive_less_c4, &capitaneus],
            Element::Spectro,
            Some("zani"),
        );
        assert_eq!(chosen.map(|e| e.id.as_str()), Some("c3_cap"));

        let inferno_c4 = test_echo(
            "c4_inf",
            "Inferno Rider",
            EchoCost::Cost4,
            "Flamewing's Shadow",
        );
        let corrosaurus = test_echo(
            "c3_corro",
            "Corrosaurus",
            EchoCost::Cost3,
            "Flamewing's Shadow",
        );
        let chosen_fusion = select_best_main_slot_echo(
            &[&inferno_c4, &corrosaurus],
            Element::Fusion,
            Some("galbrena"),
        );
        assert_eq!(chosen_fusion.map(|e| e.id.as_str()), Some("c3_corro"));

        // Off-element Cost-4 (0 bonus) loses to on-element Cost-3 Capitaneus (+24%)
        let off_c4 = test_echo(
            "c4_off",
            "Nightmare: Mourning Aix",
            EchoCost::Cost4,
            "Molten Rift",
        );
        let chosen_vs_off =
            select_best_main_slot_echo(&[&off_c4, &corrosaurus], Element::Fusion, None);
        assert_eq!(chosen_vs_off.map(|e| e.id.as_str()), Some("c3_corro"));

        // Equal passive magnitude tie-breaks to Cost-4 (Fallacy +20% vs off-element Corrosaurus +20%)
        let fallacy = test_echo(
            "c4_fal",
            "Fallacy of No Return",
            EchoCost::Cost4,
            "Rejuvenating Glow",
        );
        let chosen_tie =
            select_best_main_slot_echo(&[&corrosaurus, &fallacy], Element::Spectro, None);
        assert_eq!(chosen_tie.map(|e| e.id.as_str()), Some("c4_fal"));

        // 4. Tidebreaking Courage 250% ER threshold counts Fallacy of No Return (+10% ER) BEFORE check!
        let tc1 = test_echo(
            "tc1",
            "Fallacy of No Return",
            EchoCost::Cost4,
            "Tidebreaking Courage",
        );
        let tc2 = test_echo("tc2", "Hurriclaw", EchoCost::Cost3, "Tidebreaking Courage");
        let tc3 = test_echo(
            "tc3",
            "Questless Knight",
            EchoCost::Cost3,
            "Tidebreaking Courage",
        );
        let tc4 = test_echo("tc4", "Fae Ignis", EchoCost::Cost1, "Tidebreaking Courage");
        let tc5 = test_echo(
            "tc5",
            "Nimbus Wraith",
            EchoCost::Cost1,
            "Tidebreaking Courage",
        );
        // Base ER = 2.30 + Fallacy 0.10 + Tidebreaking 2p 0.10 = 2.50 => +30% Elemental DMG activates!
        let breakdown = evaluate_echo_loadout_passives(
            &[&tc1, &tc2, &tc3, &tc4, &tc5],
            Element::Fusion,
            2.30,
            Some("brant"),
        );
        assert!(approx_eq(breakdown.combined_buffs.energy_regen, 0.20, 1e-9));
        assert!(approx_eq(breakdown.combined_buffs.atk_pct, 0.25, 1e-9)); // 15% TC + 10% Fallacy
        assert!(approx_eq(
            breakdown.combined_buffs.elemental_dmg_bonus,
            0.30,
            1e-9
        ));
        assert!(breakdown.sonata_bonuses[0]
            .description
            .contains("≥250% ER actif"));
    }

    #[test]
    fn resonator_weapon_and_forte_scaling_helpers_match_wuwa_curves() {
        // Resonator level stat curve anchors + clamping
        assert!(approx_eq(resonator_level_stat_scale(1), 0.120, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(0), 0.120, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(50), 0.565, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(60), 0.675, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(70), 0.785, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(80), 0.895, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(90), 1.000, 1e-9));
        assert!(approx_eq(resonator_level_stat_scale(120), 1.000, 1e-9));
        assert!(resonator_level_stat_scale(75) > resonator_level_stat_scale(70));
        assert!(resonator_level_stat_scale(75) < resonator_level_stat_scale(80));

        // Weapon level stat curve anchors + clamping
        assert!(approx_eq(weapon_level_stat_scale(1), 0.140, 1e-9));
        assert!(approx_eq(weapon_level_stat_scale(70), 0.775, 1e-9));
        assert!(approx_eq(weapon_level_stat_scale(80), 0.890, 1e-9));
        assert!(approx_eq(weapon_level_stat_scale(90), 1.000, 1e-9));
        assert!(approx_eq(weapon_level_stat_scale(100), 1.000, 1e-9));

        // Forte skill level multiplier curve (Lv.1..10)
        assert!(approx_eq(forte_skill_level_multiplier(1), 0.503, 1e-9));
        assert!(approx_eq(forte_skill_level_multiplier(6), 0.731, 1e-9));
        assert!(approx_eq(forte_skill_level_multiplier(10), 1.000, 1e-9));
        assert!(approx_eq(forte_skill_level_multiplier(0), 0.503, 1e-9));
        assert!(approx_eq(forte_skill_level_multiplier(15), 1.000, 1e-9));
        for lv in 1..10 {
            assert!(forte_skill_level_multiplier(lv + 1) > forte_skill_level_multiplier(lv));
        }

        // Forte bonus nodes (0..=10)
        let n0 = forte_bonus_nodes_buffs(0, ScalingStat::Atk);
        assert!(n0.is_zero());
        let n8_hp = forte_bonus_nodes_buffs(8, ScalingStat::Hp);
        assert!(approx_eq(n8_hp.hp_pct, 0.12, 1e-9));
        assert!(approx_eq(n8_hp.elemental_dmg_bonus, 0.0, 1e-9));
        let n10_def = forte_bonus_nodes_buffs(10, ScalingStat::Def);
        assert!(approx_eq(n10_def.def_pct, 0.12, 1e-9));
        assert!(approx_eq(n10_def.elemental_dmg_bonus, 0.10, 1e-9));

        // DamageKind -> Forte skill level mapping
        let levels = [6, 8, 10, 9, 5];
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Basic), 6);
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Heavy), 6);
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Skill), 8);
        assert_eq!(
            forte_level_for_damage_kind(levels, DamageKind::Coordinated),
            10
        );
        assert_eq!(
            forte_level_for_damage_kind(levels, DamageKind::Liberation),
            9
        );
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Intro), 5);
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Outro), 10);
        assert_eq!(forte_level_for_damage_kind(levels, DamageKind::Echo), 10);

        // Resonator & Weapon stat scaling helpers
        let res80 = scale_resonator_stats_for_level(&sample_resonator(), 80);
        assert_eq!(res80.level, 80);
        assert!(approx_eq(res80.base_atk, 412.0 * 0.895, 1e-9));
        assert!(approx_eq(res80.base_crit_rate, 0.05, 1e-9));

        let wpn80 = scale_weapon_stats_for_level(&sample_weapon(), 80);
        assert!(approx_eq(wpn80.base_atk, 588.0 * 0.890, 1e-9));
        assert!(approx_eq(wpn80.crit_rate, 0.243 * 0.890, 1e-9));
        assert!(approx_eq(wpn80.dmg_bonus, 0.12, 1e-9)); // passive preserved
    }

    #[test]
    fn sonata_song_of_feathered_trace_2p_and_5p_buffs() {
        let e1 = test_echo(
            "sft-1",
            "Thousand-Puppet Pavilion",
            EchoCost::Cost4,
            "Song of Feathered Trace",
        );
        let e2 = test_echo(
            "sft-2",
            "Fog Lionarch",
            EchoCost::Cost3,
            "Song of Feathered Trace",
        );
        let e3 = test_echo(
            "sft-3",
            "Fog Lionarch: Body",
            EchoCost::Cost3,
            "Song of Feathered Trace",
        );
        let e4 = test_echo(
            "sft-4",
            "Smolder",
            EchoCost::Cost1,
            "Song of Feathered Trace",
        );
        let e5 = test_echo(
            "sft-5",
            "Phantom: Smolder",
            EchoCost::Cost1,
            "Song of Feathered Trace",
        );

        let (buffs_2p, summaries_2p) =
            evaluate_sonata_set_bonuses(&[&e1, &e2], Element::Havoc, 1.0);
        assert_eq!(summaries_2p.len(), 1);
        assert_eq!(summaries_2p[0].tier_activated, 2);
        assert!(approx_eq(buffs_2p.energy_regen, 0.10, 1e-9));
        assert!(approx_eq(buffs_2p.crit_rate, 0.0, 1e-9));
        assert!(approx_eq(buffs_2p.heavy_dmg_bonus, 0.0, 1e-9));

        let (buffs_5p, summaries_5p) =
            evaluate_sonata_set_bonuses(&[&e1, &e2, &e3, &e4, &e5], Element::Havoc, 1.0);
        assert_eq!(summaries_5p.len(), 1);
        assert_eq!(summaries_5p[0].tier_activated, 5);
        assert!(approx_eq(buffs_5p.energy_regen, 0.10, 1e-9));
        assert!(approx_eq(buffs_5p.crit_rate, 0.10, 1e-9));
        assert!(approx_eq(buffs_5p.heavy_dmg_bonus, 0.15, 1e-9));
        assert!(summaries_5p[0].description.contains("Havoc Bane"));
        assert!(summaries_5p[0].description.contains("Glacio Chafe"));
    }

    #[test]
    fn sonata_3_2_to_3_8_four_new_sets_2p_and_5p_buffs() {
        let mk_five = |set_name: &str| -> Vec<Echo> {
            ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"]
                .into_iter()
                .enumerate()
                .map(|(idx, species)| {
                    test_echo(
                        &format!("new_{set_name}_{idx}"),
                        species,
                        if idx == 0 {
                            EchoCost::Cost4
                        } else if idx <= 2 {
                            EchoCost::Cost3
                        } else {
                            EchoCost::Cost1
                        },
                        set_name,
                    )
                })
                .collect()
        };

        // 1. Sound of True Name (Aero): 2p +10% Aero DMG; 5p +25% Aero DMG, +20% Crit Rate
        let stn = mk_five("Sound of True Name");
        let stn_2p = evaluate_echo_loadout_passives(&[&stn[0], &stn[1]], Element::Aero, 1.0, None);
        assert_eq!(stn_2p.sonata_bonuses[0].set_name, "Sound of True Name");
        assert_eq!(stn_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(
            stn_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        assert!(approx_eq(stn_2p.combined_buffs.crit_rate, 0.0, 1e-9));

        let stn_refs: Vec<&Echo> = stn.iter().collect();
        let stn_5p = evaluate_echo_loadout_passives(&stn_refs, Element::Aero, 1.0, None);
        assert_eq!(stn_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(
            stn_5p.combined_buffs.elemental_dmg_bonus,
            0.25,
            1e-9
        ));
        assert!(approx_eq(stn_5p.combined_buffs.crit_rate, 0.20, 1e-9));
        let stn_off = evaluate_echo_loadout_passives(&stn_refs, Element::Havoc, 1.0, None);
        assert!(approx_eq(
            stn_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
        assert!(approx_eq(stn_off.combined_buffs.crit_rate, 0.20, 1e-9));

        // 2. Trailblazing Star (Fusion): 2p +10% Fusion DMG; 5p +30% Fusion DMG, +20% Crit Rate
        let ts = mk_five("Trailblazing Star");
        let ts_2p = evaluate_echo_loadout_passives(&[&ts[0], &ts[1]], Element::Fusion, 1.0, None);
        assert_eq!(ts_2p.sonata_bonuses[0].set_name, "Trailblazing Star");
        assert_eq!(ts_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(
            ts_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        assert!(approx_eq(ts_2p.combined_buffs.crit_rate, 0.0, 1e-9));

        let ts_refs: Vec<&Echo> = ts.iter().collect();
        let ts_5p = evaluate_echo_loadout_passives(&ts_refs, Element::Fusion, 1.0, None);
        assert_eq!(ts_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(
            ts_5p.combined_buffs.elemental_dmg_bonus,
            0.30,
            1e-9
        ));
        assert!(approx_eq(ts_5p.combined_buffs.crit_rate, 0.20, 1e-9));
        let ts_off = evaluate_echo_loadout_passives(&ts_refs, Element::Spectro, 1.0, None);
        assert!(approx_eq(
            ts_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
        assert!(approx_eq(ts_off.combined_buffs.crit_rate, 0.20, 1e-9));

        // 3. Wishes of Quiet Snowfall (Glacio): 2p +10% Glacio DMG; 5p +20% Glacio DMG, +25% Crit Rate
        let wqs = mk_five("Wishes of Quiet Snowfall");
        let wqs_2p =
            evaluate_echo_loadout_passives(&[&wqs[0], &wqs[1]], Element::Glacio, 1.0, None);
        assert_eq!(
            wqs_2p.sonata_bonuses[0].set_name,
            "Wishes of Quiet Snowfall"
        );
        assert_eq!(wqs_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(
            wqs_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        assert!(approx_eq(wqs_2p.combined_buffs.crit_rate, 0.0, 1e-9));

        let wqs_refs: Vec<&Echo> = wqs.iter().collect();
        let wqs_5p = evaluate_echo_loadout_passives(&wqs_refs, Element::Glacio, 1.0, None);
        assert_eq!(wqs_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(
            wqs_5p.combined_buffs.elemental_dmg_bonus,
            0.20,
            1e-9
        ));
        assert!(approx_eq(wqs_5p.combined_buffs.crit_rate, 0.25, 1e-9));
        let wqs_off = evaluate_echo_loadout_passives(&wqs_refs, Element::Electro, 1.0, None);
        assert!(approx_eq(
            wqs_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
        assert!(approx_eq(wqs_off.combined_buffs.crit_rate, 0.25, 1e-9));

        // 4. Reel of Spliced Memories (universal): 2p +10% ATK; 5p +10% ATK, +20% Tune Break Boost DMG
        let rsm = mk_five("Reel of Spliced Memories");
        let rsm_2p = evaluate_echo_loadout_passives(&[&rsm[0], &rsm[1]], Element::Aero, 1.0, None);
        assert_eq!(
            rsm_2p.sonata_bonuses[0].set_name,
            "Reel of Spliced Memories"
        );
        assert_eq!(rsm_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(rsm_2p.combined_buffs.atk_pct, 0.10, 1e-9));
        assert!(approx_eq(
            rsm_2p.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));

        let rsm_refs: Vec<&Echo> = rsm.iter().collect();
        let rsm_5p = evaluate_echo_loadout_passives(&rsm_refs, Element::Aero, 1.0, None);
        assert_eq!(rsm_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(rsm_5p.combined_buffs.atk_pct, 0.10, 1e-9));
        assert!(approx_eq(
            rsm_5p.combined_buffs.elemental_dmg_bonus,
            0.20,
            1e-9
        ));
    }

    #[test]
    fn sonata_1p_plus_2p_plus_2p_and_adam_smasher_main_slot_passive() {
        assert!(is_one_piece_sonata_set("Shadow of Shattered Dreams"));
        assert!(is_one_piece_sonata_set("shadow_of_shattered_dreams"));
        assert!(!is_one_piece_sonata_set("Dream of the Lost"));
        assert!(!is_one_piece_sonata_set("Void Thunder"));

        let adam = test_echo(
            "adam-c4",
            "Reminiscence - Nightmare: Adam Smasher",
            EchoCost::Cost4,
            "Shadow of Shattered Dreams",
        );
        let vt1 = test_echo("vt-c3-a", "Flautist", EchoCost::Cost3, "Void Thunder");
        let vt2 = test_echo(
            "vt-c3-b",
            "Violet-Feathered Heron",
            EchoCost::Cost3,
            "Void Thunder",
        );
        let lt1 = test_echo("lt-c1-a", "Zig Zag", EchoCost::Cost1, "Lingering Tunes");
        let lt2 = test_echo("lt-c1-b", "Whiff Whaff", EchoCost::Cost1, "Lingering Tunes");

        let loadout = [&adam, &vt1, &vt2, &lt1, &lt2];
        let breakdown = evaluate_echo_loadout_passives(&loadout, Element::Electro, 1.0, None);

        assert_eq!(breakdown.sonata_bonuses.len(), 3);
        let shattered = breakdown
            .sonata_bonuses
            .iter()
            .find(|s| s.set_name == "Shadow of Shattered Dreams")
            .expect("1p Shadow of Shattered Dreams active");
        assert_eq!(shattered.tier_activated, 1);
        assert_eq!(shattered.pieces_equipped, 1);
        assert!(approx_eq(shattered.buffs.basic_dmg_bonus, 0.35, 1e-9));
        assert!(approx_eq(shattered.buffs.heavy_dmg_bonus, 0.35, 1e-9));

        let vt = breakdown
            .sonata_bonuses
            .iter()
            .find(|s| s.set_name == "Void Thunder")
            .expect("2p Void Thunder active");
        assert_eq!(vt.tier_activated, 2);
        assert!(approx_eq(vt.buffs.elemental_dmg_bonus, 0.10, 1e-9));

        let lt = breakdown
            .sonata_bonuses
            .iter()
            .find(|s| s.set_name == "Lingering Tunes")
            .expect("2p Lingering Tunes active");
        assert_eq!(lt.tier_activated, 2);
        assert!(approx_eq(lt.buffs.atk_pct, 0.10, 1e-9));

        let main = breakdown
            .main_slot_passive
            .as_ref()
            .expect("Adam Smasher main-slot passive active");
        assert!(approx_eq(main.buffs.crit_rate, 0.15, 1e-9));

        // Combined totals: +35% Basic, +35% Heavy, +10% Electro, +10% ATK, +15% Crit Rate
        assert!(approx_eq(
            breakdown.combined_buffs.basic_dmg_bonus,
            0.35,
            1e-9
        ));
        assert!(approx_eq(
            breakdown.combined_buffs.heavy_dmg_bonus,
            0.35,
            1e-9
        ));
        assert!(approx_eq(
            breakdown.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        assert!(approx_eq(breakdown.combined_buffs.atk_pct, 0.10, 1e-9));
        assert!(approx_eq(breakdown.combined_buffs.crit_rate, 0.15, 1e-9));
    }

    #[test]
    fn sonata_3_5_to_3_8_five_new_5p_sets_exact_buffs_and_element_gating() {
        let mk_five = |set_name: &str| -> Vec<Echo> {
            ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"]
                .into_iter()
                .enumerate()
                .map(|(idx, species)| {
                    test_echo(
                        &format!("s35_{set_name}_{idx}"),
                        species,
                        if idx == 0 {
                            EchoCost::Cost4
                        } else if idx <= 2 {
                            EchoCost::Cost3
                        } else {
                            EchoCost::Cost1
                        },
                        set_name,
                    )
                })
                .collect()
        };

        // 1. Heart of Evil's Purge (Aero): 2p +10% Aero; 5p +40% Aero, +20% Crit DMG
        let hoep = mk_five("Heart of Evil's Purge");
        let hoep_2p =
            evaluate_echo_loadout_passives(&[&hoep[0], &hoep[1]], Element::Aero, 1.0, None);
        assert_eq!(hoep_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(
            hoep_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        let hoep_refs: Vec<&Echo> = hoep.iter().collect();
        let hoep_5p = evaluate_echo_loadout_passives(&hoep_refs, Element::Aero, 1.0, None);
        assert_eq!(hoep_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(
            hoep_5p.combined_buffs.elemental_dmg_bonus,
            0.40,
            1e-9
        ));
        assert!(approx_eq(hoep_5p.combined_buffs.crit_dmg, 0.20, 1e-9));
        let hoep_off = evaluate_echo_loadout_passives(&hoep_refs, Element::Electro, 1.0, None);
        assert!(approx_eq(
            hoep_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
        assert!(approx_eq(hoep_off.combined_buffs.crit_dmg, 0.20, 1e-9));

        // 2. Lamp of Nether Road (Fusion): 2p +10% HP; 5p +10% HP, +20% Crit Rate, +15% Fusion
        let lnr = mk_five("Lamp of Nether Road");
        let lnr_2p =
            evaluate_echo_loadout_passives(&[&lnr[0], &lnr[1]], Element::Fusion, 1.0, None);
        assert!(approx_eq(lnr_2p.combined_buffs.hp_pct, 0.10, 1e-9));
        let lnr_refs: Vec<&Echo> = lnr.iter().collect();
        let lnr_5p = evaluate_echo_loadout_passives(&lnr_refs, Element::Fusion, 1.0, None);
        assert!(approx_eq(lnr_5p.combined_buffs.hp_pct, 0.10, 1e-9));
        assert!(approx_eq(lnr_5p.combined_buffs.crit_rate, 0.20, 1e-9));
        assert!(approx_eq(
            lnr_5p.combined_buffs.elemental_dmg_bonus,
            0.15,
            1e-9
        ));
        let lnr_off = evaluate_echo_loadout_passives(&lnr_refs, Element::Glacio, 1.0, None);
        assert!(approx_eq(
            lnr_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
        assert!(approx_eq(lnr_off.combined_buffs.crit_rate, 0.20, 1e-9));

        // 3. Flower of Tinged Yearning (Healer): 2p Healing Bonus; 5p +10% ATK self (+ teamwide in theorycraft)
        let fty = mk_five("Flower of Tinged Yearning");
        let fty_2p =
            evaluate_echo_loadout_passives(&[&fty[0], &fty[1]], Element::Spectro, 1.0, None);
        assert_eq!(fty_2p.sonata_bonuses[0].tier_activated, 2);
        assert!(approx_eq(fty_2p.combined_buffs.atk_pct, 0.0, 1e-9));
        let fty_refs: Vec<&Echo> = fty.iter().collect();
        let fty_5p = evaluate_echo_loadout_passives(&fty_refs, Element::Spectro, 1.0, None);
        assert_eq!(fty_5p.sonata_bonuses[0].tier_activated, 5);
        assert!(approx_eq(fty_5p.combined_buffs.atk_pct, 0.10, 1e-9));

        // 4. Heart of Sworn Vigil (Electro): 2p +10% Electro; 5p +35% Electro, +20% Crit Rate
        let hsv = mk_five("Heart of Sworn Vigil");
        let hsv_2p =
            evaluate_echo_loadout_passives(&[&hsv[0], &hsv[1]], Element::Electro, 1.0, None);
        assert!(approx_eq(
            hsv_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        let hsv_refs: Vec<&Echo> = hsv.iter().collect();
        let hsv_5p = evaluate_echo_loadout_passives(&hsv_refs, Element::Electro, 1.0, None);
        assert!(approx_eq(
            hsv_5p.combined_buffs.elemental_dmg_bonus,
            0.35,
            1e-9
        ));
        assert!(approx_eq(hsv_5p.combined_buffs.crit_rate, 0.20, 1e-9));
        let hsv_off = evaluate_echo_loadout_passives(&hsv_refs, Element::Havoc, 1.0, None);
        assert!(approx_eq(
            hsv_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));

        // 5. Flash of Electric Reflection (Electro): 2p +10% Electro; 5p +20% Electro self (+ Outro in theorycraft)
        let fer = mk_five("Flash of Electric Reflection");
        let fer_2p =
            evaluate_echo_loadout_passives(&[&fer[0], &fer[1]], Element::Electro, 1.0, None);
        assert!(approx_eq(
            fer_2p.combined_buffs.elemental_dmg_bonus,
            0.10,
            1e-9
        ));
        let fer_refs: Vec<&Echo> = fer.iter().collect();
        let fer_5p = evaluate_echo_loadout_passives(&fer_refs, Element::Electro, 1.0, None);
        assert!(approx_eq(
            fer_5p.combined_buffs.elemental_dmg_bonus,
            0.20,
            1e-9
        ));
        let fer_off = evaluate_echo_loadout_passives(&fer_refs, Element::Aero, 1.0, None);
        assert!(approx_eq(
            fer_off.combined_buffs.elemental_dmg_bonus,
            0.0,
            1e-9
        ));
    }
}
