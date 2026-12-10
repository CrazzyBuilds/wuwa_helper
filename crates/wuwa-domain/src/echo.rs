//! Echo data models, 5-star Level 25 roll-value scoring, combinatorial optimizer, and weak-link analyzer.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;
use crate::model::{DamageKind, Element, ScalingStat};

/// Maximum number of substat lines a 5-star Echo can hold.
const MAX_ECHO_SUBSTATS: usize = 5;

/// Total distinct substat kinds in the Wuthering Waves 5-star Echo tuning pool.
const TOTAL_SUBSTAT_POOL: usize = 13;

/// Premium Tuners spent per unlocked substat slot (`+5`, `+10`, `+15`, `+20`, `+25`).
const TUNERS_PER_SLOT: u32 = 10;

/// Cumulative Echo EXP required to reach each tuning milestone (`+0, +5, +10, +15, +20, +25`).
const CUMULATIVE_ECHO_EXP: [u32; MAX_ECHO_SUBSTATS + 1] =
    [0, 4_400, 16_500, 39_600, 79_100, 142_600];

/// Total Echo EXP required to level a 5-star Echo from +0 to +25.
const MAX_ECHO_EXP: u32 = CUMULATIVE_ECHO_EXP[MAX_ECHO_SUBSTATS];

/// Echo EXP granted by one Premium Sealed Tube (gold tube).
const PREMIUM_TUBE_EXP: u32 = 5_000;

/// Floating-point tolerance when comparing Roll Value sums against a target benchmark.
const RV_EPSILON: f64 = 1e-9;

/// Default desired substats when the caller provides an empty preference list.
const DEFAULT_TUNING_DESIRED_SUBSTATS: [SubstatKind; 4] = [
    SubstatKind::CritRate,
    SubstatKind::CritDmg,
    SubstatKind::AtkPct,
    SubstatKind::EnergyRegen,
];

/// Candidate cap used to guarantee sub-500ms combinatorial optimization on large inventories
/// (150+ echoes) while preserving exact exhaustive branch-and-bound on smaller pools.
const LARGE_INVENTORY_CANDIDATE_CAP: usize = 24;

/// Floating-point tolerance when comparing accumulated Energy Regen against a threshold.
const ER_EPSILON: f64 = 1e-9;

/// Echo equip cost tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EchoCost {
    /// Cost-4 Echo (Calamity / Overlord).
    Cost4,
    /// Cost-3 Echo (Elite).
    Cost3,
    /// Cost-1 Echo (Common).
    Cost1,
}

impl EchoCost {
    /// Returns the numeric cost consumed against the 12-cost budget.
    #[must_use]
    pub const fn cost_value(self) -> u8 {
        match self {
            Self::Cost4 => 4,
            Self::Cost3 => 3,
            Self::Cost1 => 1,
        }
    }

    /// Returns the Lv25 5-star fixed secondary Flat ATK main stat for this cost tier.
    #[must_use]
    pub const fn fixed_secondary_flat_atk(self) -> f64 {
        match self {
            Self::Cost4 => 150.0,
            Self::Cost3 => 100.0,
            Self::Cost1 => 0.0,
        }
    }

    /// Returns the Lv25 5-star fixed secondary Flat HP main stat for this cost tier.
    #[must_use]
    pub const fn fixed_secondary_flat_hp(self) -> f64 {
        match self {
            Self::Cost1 => 2280.0,
            Self::Cost4 | Self::Cost3 => 0.0,
        }
    }
}

/// Echo primary main stat category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MainStatKind {
    /// Crit Rate%.
    CritRate,
    /// Crit DMG%.
    CritDmg,
    /// ATK%.
    AtkPct,
    /// HP%.
    HpPct,
    /// DEF%.
    DefPct,
    /// Healing Bonus%.
    HealingBonus,
    /// Energy Regen%.
    EnergyRegen,
    /// Elemental DMG% bonus for a specific element.
    ElementalDmg(Element),
}

/// Echo substat category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SubstatKind {
    /// Crit Rate%.
    CritRate,
    /// Crit DMG%.
    CritDmg,
    /// ATK%.
    AtkPct,
    /// HP%.
    HpPct,
    /// DEF%.
    DefPct,
    /// Flat ATK.
    FlatAtk,
    /// Flat HP.
    FlatHp,
    /// Flat DEF.
    FlatDef,
    /// Energy Regen%.
    EnergyRegen,
    /// Basic Attack DMG%.
    BasicDmgPct,
    /// Heavy Attack DMG%.
    HeavyDmgPct,
    /// Resonance Skill DMG%.
    SkillDmgPct,
    /// Resonance Liberation DMG%.
    LiberationDmgPct,
}

impl fmt::Display for SubstatKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::CritRate => "CritRate",
            Self::CritDmg => "CritDmg",
            Self::AtkPct => "AtkPct",
            Self::HpPct => "HpPct",
            Self::DefPct => "DefPct",
            Self::FlatAtk => "FlatAtk",
            Self::FlatHp => "FlatHp",
            Self::FlatDef => "FlatDef",
            Self::EnergyRegen => "EnergyRegen",
            Self::BasicDmgPct => "BasicDmgPct",
            Self::HeavyDmgPct => "HeavyDmgPct",
            Self::SkillDmgPct => "SkillDmgPct",
            Self::LiberationDmgPct => "LiberationDmgPct",
        };
        f.write_str(name)
    }
}

/// Minimum, median, and maximum possible roll values for a 5-star Level 25 Echo substat.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubstatRollBounds {
    /// Lowest possible substat roll.
    pub min: f64,
    /// Midpoint / median substat roll.
    pub median: f64,
    /// Highest possible substat roll.
    pub max: f64,
}

impl SubstatKind {
    /// Returns the Wuthering Waves 5-star Level 25 substat roll bounds (percentages as decimals),
    /// derived directly from [`Self::legal_roll_values`] (`min = first`, `max = last`, `median = mean`).
    #[must_use]
    pub const fn roll_bounds(self) -> SubstatRollBounds {
        let values = self.legal_roll_values();
        let min = values[0];
        let max = values[values.len() - 1];
        let mut sum = 0.0;
        let mut i = 0;
        while i < values.len() {
            sum += values[i];
            i += 1;
        }
        let median = sum / (values.len() as f64);
        SubstatRollBounds { min, median, max }
    }

    /// Returns the exact canonical Wuthering Waves 5-star Echo substat roll tiers
    /// (percentages as decimals, flat stats as raw numbers).
    #[must_use]
    pub const fn legal_roll_values(self) -> &'static [f64] {
        match self {
            Self::CritRate => &[0.063, 0.069, 0.075, 0.081, 0.087, 0.093, 0.099, 0.105],
            Self::CritDmg => &[0.126, 0.138, 0.150, 0.162, 0.174, 0.186, 0.198, 0.210],
            Self::AtkPct
            | Self::HpPct
            | Self::BasicDmgPct
            | Self::HeavyDmgPct
            | Self::SkillDmgPct
            | Self::LiberationDmgPct => &[0.064, 0.071, 0.079, 0.086, 0.094, 0.101, 0.109, 0.116],
            Self::DefPct => &[0.081, 0.090, 0.100, 0.109, 0.118, 0.128, 0.138, 0.147],
            Self::EnergyRegen => &[0.068, 0.076, 0.084, 0.092, 0.100, 0.108, 0.116, 0.124],
            Self::FlatAtk => &[30.0, 40.0, 50.0, 60.0],
            Self::FlatHp => &[320.0, 360.0, 390.0, 430.0, 470.0, 510.0, 540.0, 580.0],
            Self::FlatDef => &[40.0, 50.0, 60.0, 70.0],
        }
    }

    /// Conservatively snaps an OCR-parsed substat value to an exact canonical 5-star roll tier.
    ///
    /// - Values already within exact rounding tolerance (`0.0006` for `%`, `1.0` for flat) snap to
    ///   their matching legal tier.
    /// - Small single-digit OCR glitches within `0.003` (`0.3` percentage points) for `%` stats or
    ///   `2.0` for flat stats snap only when a **unique** nearest legal roll exists.
    /// - Ambiguous midpoints (e.g. `0.084` equidistant between `0.081` and `0.087`) or custom
    ///   out-of-range values return `None` so caller data is never silently mangled.
    #[must_use]
    pub fn snap_ocr_value(self, raw_value: f64) -> Option<f64> {
        if !raw_value.is_finite() {
            return None;
        }
        let is_flat = matches!(self, Self::FlatAtk | Self::FlatHp | Self::FlatDef);
        let exact_tol = if is_flat { 1.0 } else { 0.0006 };
        let glitch_tol = if is_flat { 2.0 } else { 0.003 };
        let eps = 1e-9;

        let mut best_val = 0.0_f64;
        let mut best_dist = f64::INFINITY;
        let mut second_dist = f64::INFINITY;

        for &tier in self.legal_roll_values() {
            let dist = (raw_value - tier).abs();
            if dist < best_dist {
                second_dist = best_dist;
                best_dist = dist;
                best_val = tier;
            } else if dist < second_dist {
                second_dist = dist;
            }
        }

        if best_dist <= exact_tol + eps {
            return Some(best_val);
        }

        if best_dist <= glitch_tol + eps && (second_dist - best_dist) > 1e-6 {
            return Some(best_val);
        }

        None
    }
}

/// Returns the exact expected Roll Value (`mean(values) / max(values)`) for a single newly
/// unlocked roll of `kind`, computed directly from [`SubstatKind::legal_roll_values`].
///
/// For example, `CritRate` (`6.3%..=10.5%`, mean `8.4%`) yields exactly `0.084 / 0.105 = 0.800`,
/// and `AtkPct` (`6.4%..=11.6%`, mean `9.0%`) yields `0.090 / 0.116 ≈ 0.7759`.
#[must_use]
pub fn expected_rv_for_substat(kind: SubstatKind) -> f64 {
    let values = kind.legal_roll_values();
    if values.is_empty() {
        return 0.0;
    }
    let max = values[values.len() - 1];
    if max <= 0.0 {
        return 0.0;
    }
    let mean = values.iter().copied().sum::<f64>() / (values.len() as f64);
    mean / max
}

/// Builds the default desired substat list for a Resonator's scaling stat (`Atk`/`Hp`/`Def`)
/// and primary damage kind (`Basic`/`Heavy`/`Skill`/`Liberation`/etc.).
#[must_use]
pub fn default_desired_substats_for(
    scaling_stat: ScalingStat,
    primary_damage_kind: DamageKind,
) -> Vec<SubstatKind> {
    let mut substats = vec![
        SubstatKind::CritRate,
        SubstatKind::CritDmg,
        scaling_substat_pct(scaling_stat),
        SubstatKind::EnergyRegen,
    ];
    if let Some(dmg_substat) = damage_kind_substat(primary_damage_kind) {
        substats.push(dmg_substat);
    }
    substats
}

/// A single tuned substat roll on an Echo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubstatRoll {
    /// Substat type.
    pub kind: SubstatKind,
    /// Rolled value (decimal for percentage stats, flat number for flat stats).
    pub value: f64,
}

impl SubstatRoll {
    /// Returns normalized roll quality in `0.0..=1.0`, where `0.0` is a min roll and `1.0` is a max roll.
    #[must_use]
    pub fn roll_quality(&self) -> f64 {
        let bounds = self.kind.roll_bounds();
        let span = bounds.max - bounds.min;
        if !self.value.is_finite() || span <= 0.0 {
            return 0.0;
        }
        ((self.value - bounds.min) / span).clamp(0.0, 1.0)
    }

    /// Returns Roll Value (RV) relative to the maximum roll for this substat (`1.0` = 1 max roll).
    #[must_use]
    pub fn roll_value(&self) -> f64 {
        let bounds = self.kind.roll_bounds();
        if !self.value.is_finite() || bounds.max <= 0.0 {
            return 0.0;
        }
        (self.value / bounds.max).max(0.0)
    }
}

const fn default_echo_quantity() -> u32 {
    1
}

/// A single Echo piece in a player's inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Echo {
    /// Unique inventory identifier.
    pub id: String,
    /// Echo species name (used for distinct-name Sonata set counting).
    pub name: String,
    /// Cost tier (4, 3, or 1).
    pub cost: EchoCost,
    /// Sonata set name (e.g., `"Celestial Light"`).
    pub sonata_set: String,
    /// Main stat category.
    pub main_stat_kind: MainStatKind,
    /// Main stat numeric value (decimal for percentages).
    pub main_stat_value: f64,
    /// Tuned substat rolls (at most 5, all distinct).
    pub substats: Vec<SubstatRoll>,
    /// Optional Resonator ID that exclusively locks this Echo.
    pub locked_by_resonator: Option<String>,
    /// Stack quantity of identical unlevelled (`+0`) Echoes in Backpack (defaults to `1`, must be `>= 1`).
    #[serde(default = "default_echo_quantity")]
    pub quantity: u32,
}

impl Echo {
    /// Validates Echo structural and canonical WuWa domain invariants:
    /// - `quantity >= 1`
    /// - legal `(cost, main_stat_kind)` combination and Lv0..=Lv25 main stat range
    /// - max 5 substats, no duplicate substat kinds, finite non-negative values
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.quantity < 1 {
            return Err(DomainError::InvalidInput(format!(
                "echo '{}' quantity must be >= 1 (got {})",
                self.id, self.quantity
            )));
        }
        if !self.main_stat_value.is_finite() || self.main_stat_value < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "main_stat_value",
                value: self.main_stat_value,
            });
        }
        let Some((min_main, max_main)) =
            legal_main_stat_range_for_cost(self.cost, self.main_stat_kind)
        else {
            return Err(DomainError::InvalidStat {
                field: "main_stat_kind",
                value: f64::from(self.cost.cost_value()),
            });
        };
        if self.main_stat_value < min_main - RV_EPSILON
            || self.main_stat_value > max_main + RV_EPSILON
        {
            return Err(DomainError::InvalidStat {
                field: "main_stat_value",
                value: self.main_stat_value,
            });
        }
        if self.substats.len() > MAX_ECHO_SUBSTATS {
            return Err(DomainError::TooManySubstats {
                echo_id: self.id.clone(),
                count: self.substats.len(),
            });
        }

        let mut seen = HashSet::with_capacity(self.substats.len());
        for roll in &self.substats {
            if !roll.value.is_finite() || roll.value < 0.0 {
                return Err(DomainError::InvalidStat {
                    field: "substat_value",
                    value: roll.value,
                });
            }
            if !seen.insert(roll.kind) {
                return Err(DomainError::DuplicateSubstat {
                    echo_id: self.id.clone(),
                    substat: roll.kind.to_string(),
                });
            }
        }
        Ok(())
    }

    /// Computes total Roll Value (RV) score across all substats matching `desired`.
    ///
    /// Each matching substat contributes `value / max_roll`, so `1.0` RV equals one maximum roll.
    #[must_use]
    pub fn roll_value_score(&self, desired: &[SubstatKind]) -> f64 {
        self.substats
            .iter()
            .filter(|roll| desired.contains(&roll.kind))
            .map(SubstatRoll::roll_value)
            .sum()
    }

    /// Returns total Energy Regen bonus contributed by this Echo (main stat + substat).
    #[must_use]
    pub fn energy_regen_bonus(&self) -> f64 {
        let main_er = if self.main_stat_kind == MainStatKind::EnergyRegen {
            self.main_stat_value
        } else {
            0.0
        };
        let sub_er: f64 = self
            .substats
            .iter()
            .filter(|roll| roll.kind == SubstatKind::EnergyRegen)
            .map(|roll| roll.value)
            .sum();
        main_er + sub_er
    }
}

/// Returns `true` if `kind` is a legal primary main stat for an Echo of cost tier `cost`.
#[must_use]
pub const fn is_legal_main_stat_for_cost(cost: EchoCost, kind: MainStatKind) -> bool {
    match cost {
        EchoCost::Cost4 => matches!(
            kind,
            MainStatKind::CritRate
                | MainStatKind::CritDmg
                | MainStatKind::HealingBonus
                | MainStatKind::AtkPct
                | MainStatKind::HpPct
                | MainStatKind::DefPct
        ),
        EchoCost::Cost3 => matches!(
            kind,
            MainStatKind::ElementalDmg(_)
                | MainStatKind::EnergyRegen
                | MainStatKind::AtkPct
                | MainStatKind::HpPct
                | MainStatKind::DefPct
        ),
        EchoCost::Cost1 => matches!(
            kind,
            MainStatKind::AtkPct | MainStatKind::HpPct | MainStatKind::DefPct
        ),
    }
}

/// Returns the canonical Lv0 through Lv25 primary main stat range `(min, max)` (as decimals,
/// with ±0.005 tolerance for intermediate steps) for `(cost, kind)`, or `None` if `(cost, kind)`
/// is illegal in Wuthering Waves.
///
/// Strictly rejects impossible weapon main stats such as 5-star Crit Rate `0.243` / `0.360`
/// or Crit DMG `0.486` / `0.720`.
#[must_use]
pub const fn legal_main_stat_range_for_cost(
    cost: EchoCost,
    kind: MainStatKind,
) -> Option<(f64, f64)> {
    if !is_legal_main_stat_for_cost(cost, kind) {
        return None;
    }
    let (lv0, lv25) = match (cost, kind) {
        (EchoCost::Cost4, MainStatKind::CritRate) => (0.044, 0.220),
        (EchoCost::Cost4, MainStatKind::CritDmg) => (0.088, 0.440),
        (EchoCost::Cost4, MainStatKind::HealingBonus) => (0.052, 0.264),
        (EchoCost::Cost4, MainStatKind::AtkPct | MainStatKind::HpPct) => (0.066, 0.330),
        (EchoCost::Cost4, MainStatKind::DefPct) => (0.083, 0.418),
        (EchoCost::Cost3, MainStatKind::ElementalDmg(_)) => (0.060, 0.300),
        (EchoCost::Cost3, MainStatKind::EnergyRegen) => (0.064, 0.320),
        (EchoCost::Cost3, MainStatKind::AtkPct | MainStatKind::HpPct) => (0.060, 0.300),
        (EchoCost::Cost3, MainStatKind::DefPct) => (0.076, 0.380),
        (EchoCost::Cost1, MainStatKind::AtkPct | MainStatKind::DefPct) => (0.036, 0.180),
        (EchoCost::Cost1, MainStatKind::HpPct) => (0.045, 0.228),
        _ => return None,
    };
    const TOL: f64 = 0.005;
    Some((lv0 - TOL, lv25 + TOL))
}

/// Normalizes an Echo species name into a canonical lowercase alphanumeric key
/// (folding common Latin diacritics like `é` -> `e`, stripping spaces/punctuation)
/// so `"Tambourinist"` vs `"tambourinist"` and `"Jué"` vs `"Jue"` match consistently.
#[must_use]
pub fn normalize_species_key(raw: &str) -> String {
    normalize_alnum_key(raw)
}

/// Normalizes a Sonata set name or ID into a canonical lowercase alphanumeric key
/// so `"dream_of_the_lost"` and `"Dream of the Lost"` match consistently.
#[must_use]
pub fn normalize_sonata_key(raw: &str) -> String {
    normalize_alnum_key(raw)
}

fn normalize_alnum_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        match ch {
            'a'..='z' | '0'..='9' => out.push(ch),
            'A'..='Z' => out.push(ch.to_ascii_lowercase()),
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => out.push('e'),
            'à' | 'â' | 'ä' | 'À' | 'Â' | 'Ä' => out.push('a'),
            'î' | 'ï' | 'Î' | 'Ï' => out.push('i'),
            'ô' | 'ö' | 'Ô' | 'Ö' => out.push('o'),
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => out.push('u'),
            'ç' | 'Ç' => out.push('c'),
            _ => {}
        }
    }
    out
}

/// Returns the canonical 5-star Level 25 primary main stat value for `(cost, kind)`.
#[must_use]
pub const fn canonical_lv25_main_stat_value(cost: EchoCost, kind: MainStatKind) -> f64 {
    match cost {
        EchoCost::Cost4 => match kind {
            MainStatKind::CritRate => 0.22,
            MainStatKind::CritDmg => 0.44,
            MainStatKind::HealingBonus => 0.264,
            MainStatKind::AtkPct | MainStatKind::HpPct => 0.33,
            MainStatKind::DefPct => 0.418,
            MainStatKind::ElementalDmg(_) => 0.30,
            MainStatKind::EnergyRegen => 0.32,
        },
        EchoCost::Cost3 => match kind {
            MainStatKind::ElementalDmg(_) => 0.30,
            MainStatKind::EnergyRegen => 0.32,
            MainStatKind::AtkPct | MainStatKind::HpPct => 0.30,
            MainStatKind::DefPct => 0.38,
            MainStatKind::CritRate => 0.22,
            MainStatKind::CritDmg => 0.44,
            MainStatKind::HealingBonus => 0.264,
        },
        EchoCost::Cost1 => match kind {
            MainStatKind::AtkPct => 0.18,
            MainStatKind::HpPct => 0.228,
            MainStatKind::DefPct => 0.18,
            MainStatKind::CritRate => 0.22,
            MainStatKind::CritDmg => 0.44,
            MainStatKind::HealingBonus => 0.264,
            MainStatKind::ElementalDmg(_) => 0.30,
            MainStatKind::EnergyRegen => 0.32,
        },
    }
}

/// Projects an unmaxed Echo (`+0..+20`, fewer than 5 substats) to its expected Level 25 main stat
/// and exact expected-value substat contributions by linearity of expectation.
///
/// Every missing desired substat `k` contributes `hit_prob * mean_roll(k)` where
/// `hit_prob = remaining_slots / remaining_pool`, so all missing desired substats receive their
/// exact marginal expectation (note: when an Echo has more missing desired substats than remaining
/// physical slots, the synthetic EV stat vector may hold more than 5 unique entries).
///
/// Echoes already at 5 substats (`+25`) are returned unchanged.
#[must_use]
pub fn project_echo_to_lv25_ev(echo: &Echo, desired_substats: &[SubstatKind]) -> Echo {
    if echo.substats.len() >= MAX_ECHO_SUBSTATS {
        return echo.clone();
    }

    let mut projected = echo.clone();
    projected.main_stat_value = projected
        .main_stat_value
        .max(canonical_lv25_main_stat_value(
            projected.cost,
            projected.main_stat_kind,
        ));

    let unlocked = projected.substats.len();
    let remaining = MAX_ECHO_SUBSTATS.saturating_sub(unlocked);
    let remaining_pool = TOTAL_SUBSTAT_POOL.saturating_sub(unlocked);
    if remaining == 0 || remaining_pool == 0 {
        return projected;
    }

    let mut existing: HashSet<SubstatKind> =
        projected.substats.iter().map(|roll| roll.kind).collect();
    let priority_desired: &[SubstatKind] = if desired_substats.is_empty() {
        &DEFAULT_TUNING_DESIRED_SUBSTATS
    } else {
        desired_substats
    };

    let hit_prob = (remaining as f64) / (remaining_pool as f64);
    for &kind in priority_desired {
        if existing.insert(kind) {
            let mean_roll = kind.roll_bounds().median;
            projected.substats.push(SubstatRoll {
                kind,
                value: hit_prob * mean_roll,
            });
        }
    }

    projected
}

/// Hard constraints and selection settings for the combinatorial Echo optimizer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptimizerConstraints {
    /// Maximum total Echo cost budget (default `12`).
    pub max_cost: u8,
    /// Maximum number of equipped Echo slots (default `5`).
    pub max_slots: usize,
    /// Optional required Sonata set `(set_name, distinct_piece_count)` (e.g., `("Celestial Light", 5)` or `("Shadow of Shattered Dreams", 1)`).
    pub required_sonata: Option<(String, u8)>,
    /// Optional secondary Sonata set name for mixed loadouts (e.g., `3p + 2p`, `2p + 2p`, or `1p + 2p + 2p`).
    #[serde(default)]
    pub secondary_sonata_set: Option<String>,
    /// Distinct piece count required for `secondary_sonata_set` (defaults to `2` when `secondary_sonata_set` is `Some`).
    #[serde(default)]
    pub secondary_sonata_pieces: Option<u8>,
    /// Optional tertiary Sonata set name for triple-split loadouts (e.g., `1p + 2p + 2p`).
    #[serde(default)]
    pub tertiary_sonata_set: Option<String>,
    /// Distinct piece count required for `tertiary_sonata_set` (defaults to `2` when `tertiary_sonata_set` is `Some`).
    #[serde(default)]
    pub tertiary_sonata_pieces: Option<u8>,
    /// Minimum total Energy Regen bonus required from equipped Echoes.
    pub min_energy_regen_bonus: f64,
    /// Target Resonator ID; permits unlocked echoes and echoes locked by this Resonator.
    pub resonator_id: Option<String>,
    /// Number of highest-scoring loadouts to return (default `5`).
    pub top_n: usize,
    /// When `true`, projects unmaxed Echoes (`+0..+20`) to expected Level 25 main stat & substat EV.
    #[serde(default)]
    pub project_unmaxed_to_25: bool,
}

impl Default for OptimizerConstraints {
    fn default() -> Self {
        Self {
            max_cost: 12,
            max_slots: 5,
            required_sonata: None,
            secondary_sonata_set: None,
            secondary_sonata_pieces: None,
            tertiary_sonata_set: None,
            tertiary_sonata_pieces: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 5,
            project_unmaxed_to_25: false,
        }
    }
}

/// A valid Echo loadout evaluated and ranked by [`optimize_echoes`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredLoadout {
    /// IDs of the selected Echoes in loadout order.
    pub echo_ids: Vec<String>,
    /// Sum of Echo costs in this loadout.
    pub total_cost: u8,
    /// Sum of Energy Regen bonuses across Echoes in this loadout.
    pub total_energy_regen_bonus: f64,
    /// Score returned by the caller-supplied evaluation function.
    pub score: f64,
}

/// Diagnostic report identifying upgrade headroom for a single Echo in a loadout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeakLinkReport {
    /// ID of the evaluated Echo.
    pub echo_id: String,
    /// Zero-based slot index of the Echo in the input loadout slice.
    pub slot_index: usize,
    /// Current Roll Value across desired substats.
    pub current_rv: f64,
    /// Maximum theoretical Roll Value for an Echo given the desired substats (`min(distinct_desired, 5)`).
    pub max_possible_rv: f64,
    /// Remaining upgrade headroom (`(max_possible_rv - current_rv).max(0.0)`).
    pub upgrade_headroom: f64,
}

/// Analyzes a loadout and ranks each Echo from weakest (largest upgrade headroom) to strongest.
#[must_use]
pub fn analyze_weak_links(loadout: &[&Echo], desired: &[SubstatKind]) -> Vec<WeakLinkReport> {
    let distinct_desired: HashSet<SubstatKind> = desired.iter().copied().collect();
    let max_possible_rv = distinct_desired.len().min(MAX_ECHO_SUBSTATS) as f64;

    let mut reports: Vec<WeakLinkReport> = loadout
        .iter()
        .enumerate()
        .map(|(slot_index, echo)| {
            let current_rv = echo.roll_value_score(desired);
            let upgrade_headroom = (max_possible_rv - current_rv).max(0.0);
            WeakLinkReport {
                echo_id: echo.id.clone(),
                slot_index,
                current_rv,
                max_possible_rv,
                upgrade_headroom,
            }
        })
        .collect();

    reports.sort_by(|a, b| {
        b.upgrade_headroom
            .total_cmp(&a.upgrade_headroom)
            .then_with(|| a.slot_index.cmp(&b.slot_index))
    });
    reports
}

struct Candidate<'a> {
    echo: &'a Echo,
    cost: u8,
    er_bonus: f64,
    primary_sonata_name_id: Option<usize>,
    secondary_sonata_name_id: Option<usize>,
    tertiary_sonata_name_id: Option<usize>,
    solo_score: f64,
}

struct DfsContext<'a, F> {
    candidates: &'a [Candidate<'a>],
    max_cost: u8,
    max_slots: usize,
    req_primary_count: u8,
    req_secondary_count: u8,
    req_tertiary_count: u8,
    min_er: f64,
    top_n: usize,
    suffix_min_cost: &'a [u8],
    suffix_primary_matches: &'a [u8],
    suffix_secondary_matches: &'a [u8],
    suffix_tertiary_matches: &'a [u8],
    suffix_max_er: &'a [Vec<f64>],
    score_fn: &'a F,
    primary_name_counts: Vec<u16>,
    secondary_name_counts: Vec<u16>,
    tertiary_name_counts: Vec<u16>,
    current: Vec<&'a Echo>,
    top: Vec<ScoredLoadout>,
}

/// Searches for the top `constraints.top_n` Echo loadouts maximizing `score_fn`.
///
/// # Rules & Pruning
/// - Validates every Echo in `inventory` before search.
/// - Excludes Echoes locked by a different Resonator.
/// - Enforces WuWa's distinct-name Sonata rule for both primary (`required_sonata`) and optional
///   secondary (`secondary_sonata_set` + `secondary_sonata_pieces`) sets: multiple Echoes sharing
///   the same `name` count as only **one** piece toward their Sonata set.
/// - Uses branch-and-bound DFS with suffix cost, suffix ER, and suffix Sonata pruning across all
///   valid cost archetypes (`4-3-3-1-1`, `4-4-1-1-1`, `3-3-3-3`, etc.).
/// - For small/medium pools (`<= 24` eligible candidates after exact filtering), search is 100%
///   exhaustive. For larger inventories (e.g., 150+ Echoes), candidates are stratified by cost,
///   distinct Sonata species (primary and secondary), solo marginal score, and Energy Regen to
///   guarantee sub-500ms latency.
pub fn optimize_echoes<F>(
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    score_fn: F,
) -> Result<Vec<ScoredLoadout>, DomainError>
where
    F: Fn(&[&Echo]) -> f64,
{
    optimize_echoes_with_desired_substats(
        inventory,
        constraints,
        &DEFAULT_TUNING_DESIRED_SUBSTATS,
        score_fn,
    )
}

/// Variant of [`optimize_echoes`] that projects unmaxed Echoes (`+0..+20`) using the caller's
/// resonator-specific `desired_substats` (e.g., `HpPct` / `DefPct` for HP/DEF scalers) whenever
/// `constraints.project_unmaxed_to_25` is enabled.
pub fn optimize_echoes_with_desired_substats<F>(
    inventory: &[Echo],
    constraints: &OptimizerConstraints,
    desired_substats: &[SubstatKind],
    score_fn: F,
) -> Result<Vec<ScoredLoadout>, DomainError>
where
    F: Fn(&[&Echo]) -> f64,
{
    for echo in inventory {
        echo.validate()?;
    }

    if !constraints.min_energy_regen_bonus.is_finite() {
        return Err(DomainError::InvalidStat {
            field: "min_energy_regen_bonus",
            value: constraints.min_energy_regen_bonus,
        });
    }

    let (req_sonata_set, req_sonata_count) = match &constraints.required_sonata {
        Some((set, count)) if *count > 0 => {
            if *count > 5 {
                return Err(DomainError::InvalidEchoConstraint(format!(
                    "required_sonata piece count must be in 1..=5 (got {count})"
                )));
            }
            (Some(set.trim()), *count)
        }
        _ => (None, 0),
    };

    let (sec_sonata_set, sec_sonata_count) = match &constraints.secondary_sonata_set {
        Some(set) => {
            let trimmed = set.trim();
            if trimmed.is_empty() {
                return Err(DomainError::InvalidEchoConstraint(
                    "secondary_sonata_set must not be empty".to_string(),
                ));
            }
            let pieces = constraints.secondary_sonata_pieces.unwrap_or(2);
            if !(2..=5).contains(&pieces) {
                return Err(DomainError::InvalidEchoConstraint(format!(
                    "secondary_sonata_pieces must be in 2..=5 (got {pieces})"
                )));
            }
            if let Some(primary) = req_sonata_set {
                if normalize_sonata_key(primary) == normalize_sonata_key(trimmed) {
                    return Err(DomainError::InvalidEchoConstraint(format!(
                        "secondary_sonata_set '{trimmed}' cannot match primary Sonata set '{primary}'"
                    )));
                }
                if u16::from(req_sonata_count) + u16::from(pieces) > 5 {
                    return Err(DomainError::InvalidEchoConstraint(format!(
                        "primary ({req_sonata_count}p) + secondary ({pieces}p) Sonata pieces exceed 5 slots"
                    )));
                }
            }
            (Some(trimmed), pieces)
        }
        None => (None, 0),
    };

    let (ter_sonata_set, ter_sonata_count) = match &constraints.tertiary_sonata_set {
        Some(set) => {
            let trimmed = set.trim();
            if trimmed.is_empty() {
                return Err(DomainError::InvalidEchoConstraint(
                    "tertiary_sonata_set must not be empty".to_string(),
                ));
            }
            let pieces = constraints.tertiary_sonata_pieces.unwrap_or(2);
            if !(1..=5).contains(&pieces) {
                return Err(DomainError::InvalidEchoConstraint(format!(
                    "tertiary_sonata_pieces must be in 1..=5 (got {pieces})"
                )));
            }
            if let Some(primary) = req_sonata_set {
                if normalize_sonata_key(primary) == normalize_sonata_key(trimmed) {
                    return Err(DomainError::InvalidEchoConstraint(format!(
                        "tertiary_sonata_set '{trimmed}' cannot match primary Sonata set '{primary}'"
                    )));
                }
            }
            if let Some(secondary) = sec_sonata_set {
                if normalize_sonata_key(secondary) == normalize_sonata_key(trimmed) {
                    return Err(DomainError::InvalidEchoConstraint(format!(
                        "tertiary_sonata_set '{trimmed}' cannot match secondary Sonata set '{secondary}'"
                    )));
                }
            }
            let total_three =
                u16::from(req_sonata_count) + u16::from(sec_sonata_count) + u16::from(pieces);
            if total_three > 5 {
                return Err(DomainError::InvalidEchoConstraint(format!(
                    "primary ({req_sonata_count}p) + secondary ({sec_sonata_count}p) + tertiary ({pieces}p) Sonata pieces exceed 5 slots"
                )));
            }
            (Some(trimmed), pieces)
        }
        None => (None, 0),
    };

    if constraints.max_slots == 0 || constraints.top_n == 0 || constraints.max_cost == 0 {
        return Err(DomainError::NoValidLoadout);
    }

    let total_required_sonata_pieces = usize::from(req_sonata_count)
        + usize::from(sec_sonata_count)
        + usize::from(ter_sonata_count);
    if total_required_sonata_pieces > constraints.max_slots {
        return Err(DomainError::NoValidLoadout);
    }

    let all_slots_must_match_sonata =
        total_required_sonata_pieces > 0 && total_required_sonata_pieces == constraints.max_slots;

    let projected_inventory = if constraints.project_unmaxed_to_25 {
        Some(
            inventory
                .iter()
                .map(|echo| project_echo_to_lv25_ev(echo, desired_substats))
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let effective_inventory = projected_inventory.as_deref().unwrap_or(inventory);

    // 1. Exact filtering: resonator lock, single-echo cost, and exact full-slot Sonata filter.
    let mut eligible: Vec<&Echo> = effective_inventory
        .iter()
        .filter(|echo| is_echo_unlocked_for(echo, constraints.resonator_id.as_deref()))
        .filter(|echo| echo.cost.cost_value() <= constraints.max_cost)
        .filter(|echo| {
            if all_slots_must_match_sonata {
                sonata_matches(echo, req_sonata_set)
                    || sonata_matches(echo, sec_sonata_set)
                    || sonata_matches(echo, ter_sonata_set)
            } else {
                true
            }
        })
        .collect();

    if eligible.is_empty() {
        return Err(DomainError::NoValidLoadout);
    }

    // 2. For large candidate pools, stratify down to a compact high-potential candidate set.
    if eligible.len() > LARGE_INVENTORY_CANDIDATE_CAP {
        eligible = prune_large_candidate_pool(
            &eligible,
            req_sonata_set,
            req_sonata_count,
            sec_sonata_set,
            sec_sonata_count,
            ter_sonata_set,
            ter_sonata_count,
            constraints.max_cost,
            constraints.max_slots,
            constraints.min_energy_regen_bonus,
            &score_fn,
        );
    }

    // 3. Build compact Candidate structs with integer Sonata species IDs for O(1) distinct tracking.
    let mut primary_name_to_id: HashMap<String, usize> = HashMap::new();
    let mut secondary_name_to_id: HashMap<String, usize> = HashMap::new();
    let mut tertiary_name_to_id: HashMap<String, usize> = HashMap::new();
    let mut candidates: Vec<Candidate<'_>> = eligible
        .into_iter()
        .map(|echo| {
            let species_key = normalize_species_key(&echo.name);
            let primary_sonata_name_id = if sonata_matches(echo, req_sonata_set) {
                let next_id = primary_name_to_id.len();
                Some(
                    *primary_name_to_id
                        .entry(species_key.clone())
                        .or_insert(next_id),
                )
            } else {
                None
            };
            let secondary_sonata_name_id = if sonata_matches(echo, sec_sonata_set) {
                let next_id = secondary_name_to_id.len();
                Some(
                    *secondary_name_to_id
                        .entry(species_key.clone())
                        .or_insert(next_id),
                )
            } else {
                None
            };
            let tertiary_sonata_name_id = if sonata_matches(echo, ter_sonata_set) {
                let next_id = tertiary_name_to_id.len();
                Some(*tertiary_name_to_id.entry(species_key).or_insert(next_id))
            } else {
                None
            };
            let raw_solo = score_fn(&[echo]);
            let solo_score = if raw_solo.is_finite() {
                raw_solo
            } else {
                f64::NEG_INFINITY
            };
            Candidate {
                echo,
                cost: echo.cost.cost_value(),
                er_bonus: echo.energy_regen_bonus(),
                primary_sonata_name_id,
                secondary_sonata_name_id,
                tertiary_sonata_name_id,
                solo_score,
            }
        })
        .collect();

    // Quick infeasibility check: distinct Sonata species available across all candidates.
    if primary_name_to_id.len() < usize::from(req_sonata_count)
        || secondary_name_to_id.len() < usize::from(sec_sonata_count)
        || tertiary_name_to_id.len() < usize::from(ter_sonata_count)
    {
        return Err(DomainError::NoValidLoadout);
    }

    // Order by descending cost, then Sonata match, then solo score, then ID for determinism.
    candidates.sort_by(|a, b| {
        let a_matches = a.primary_sonata_name_id.is_some()
            || a.secondary_sonata_name_id.is_some()
            || a.tertiary_sonata_name_id.is_some();
        let b_matches = b.primary_sonata_name_id.is_some()
            || b.secondary_sonata_name_id.is_some()
            || b.tertiary_sonata_name_id.is_some();
        b.cost
            .cmp(&a.cost)
            .then_with(|| b_matches.cmp(&a_matches))
            .then_with(|| b.solo_score.total_cmp(&a.solo_score))
            .then_with(|| a.echo.id.cmp(&b.echo.id))
    });

    // 4. Precompute suffix upper/lower bounds for O(1) branch-and-bound pruning.
    let n = candidates.len();
    let mut suffix_min_cost = vec![u8::MAX; n + 1];
    let mut suffix_primary_matches = vec![0u8; n + 1];
    let mut suffix_secondary_matches = vec![0u8; n + 1];
    let mut suffix_tertiary_matches = vec![0u8; n + 1];
    let mut suffix_max_er = vec![vec![0.0_f64; constraints.max_slots + 1]; n + 1];

    let mut sorted_ers: Vec<f64> = Vec::with_capacity(n);
    for i in (0..n).rev() {
        suffix_min_cost[i] = suffix_min_cost[i + 1].min(candidates[i].cost);
        let inc_primary = u8::from(candidates[i].primary_sonata_name_id.is_some());
        suffix_primary_matches[i] = suffix_primary_matches[i + 1].saturating_add(inc_primary);
        let inc_secondary = u8::from(candidates[i].secondary_sonata_name_id.is_some());
        suffix_secondary_matches[i] = suffix_secondary_matches[i + 1].saturating_add(inc_secondary);
        let inc_tertiary = u8::from(candidates[i].tertiary_sonata_name_id.is_some());
        suffix_tertiary_matches[i] = suffix_tertiary_matches[i + 1].saturating_add(inc_tertiary);

        let er = candidates[i].er_bonus.max(0.0);
        let pos = sorted_ers.partition_point(|&x| x > er);
        sorted_ers.insert(pos, er);

        let mut running = 0.0;
        for (k, slot) in suffix_max_er[i].iter_mut().enumerate().skip(1) {
            if let Some(&val) = sorted_ers.get(k - 1) {
                running += val;
            }
            *slot = running;
        }
    }

    // 5. Run pruned combination DFS.
    let mut ctx = DfsContext {
        candidates: &candidates,
        max_cost: constraints.max_cost,
        max_slots: constraints.max_slots,
        req_primary_count: req_sonata_count,
        req_secondary_count: sec_sonata_count,
        req_tertiary_count: ter_sonata_count,
        min_er: constraints.min_energy_regen_bonus,
        top_n: constraints.top_n,
        suffix_min_cost: &suffix_min_cost,
        suffix_primary_matches: &suffix_primary_matches,
        suffix_secondary_matches: &suffix_secondary_matches,
        suffix_tertiary_matches: &suffix_tertiary_matches,
        suffix_max_er: &suffix_max_er,
        score_fn: &score_fn,
        primary_name_counts: vec![0; primary_name_to_id.len()],
        secondary_name_counts: vec![0; secondary_name_to_id.len()],
        tertiary_name_counts: vec![0; tertiary_name_to_id.len()],
        current: Vec::with_capacity(constraints.max_slots),
        top: Vec::with_capacity(constraints.top_n + 1),
    };

    dfs_search(0, 0, 0.0, 0, 0, 0, &mut ctx);

    if ctx.top.is_empty() {
        Err(DomainError::NoValidLoadout)
    } else {
        Ok(ctx.top)
    }
}

fn sonata_matches(echo: &Echo, target_set: Option<&str>) -> bool {
    target_set.is_some_and(|set| {
        let target_key = normalize_sonata_key(set);
        !target_key.is_empty() && normalize_sonata_key(&echo.sonata_set) == target_key
    })
}

fn is_echo_unlocked_for(echo: &Echo, resonator_id: Option<&str>) -> bool {
    match (&echo.locked_by_resonator, resonator_id) {
        (None, _) => true,
        (Some(owner), Some(target)) => {
            let owner_key = normalize_alnum_key(owner);
            let target_key = normalize_alnum_key(target);
            !owner_key.is_empty() && owner_key == target_key
        }
        (Some(_), None) => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn prune_large_candidate_pool<'a, F>(
    eligible: &[&'a Echo],
    req_sonata_set: Option<&str>,
    req_sonata_count: u8,
    sec_sonata_set: Option<&str>,
    sec_sonata_count: u8,
    ter_sonata_set: Option<&str>,
    ter_sonata_count: u8,
    max_cost: u8,
    max_slots: usize,
    min_er: f64,
    score_fn: &F,
) -> Vec<&'a Echo>
where
    F: Fn(&[&Echo]) -> f64,
{
    struct ScoredEcho<'a> {
        echo: &'a Echo,
        solo_score: f64,
        er_bonus: f64,
        matches_primary: bool,
        matches_secondary: bool,
        matches_tertiary: bool,
    }

    let scored: Vec<ScoredEcho<'a>> = eligible
        .iter()
        .map(|&echo| {
            let raw = score_fn(&[echo]);
            let solo_score = if raw.is_finite() {
                raw
            } else {
                f64::NEG_INFINITY
            };
            ScoredEcho {
                echo,
                solo_score,
                er_bonus: echo.energy_regen_bonus(),
                matches_primary: sonata_matches(echo, req_sonata_set),
                matches_secondary: sonata_matches(echo, sec_sonata_set),
                matches_tertiary: sonata_matches(echo, ter_sonata_set),
            }
        })
        .collect();

    let mut chosen_ids: HashSet<&str> = HashSet::with_capacity(LARGE_INVENTORY_CANDIDATE_CAP);
    let mut selected: Vec<&'a Echo> = Vec::with_capacity(LARGE_INVENTORY_CANDIDATE_CAP);

    fn try_add<'a>(
        selected: &mut Vec<&'a Echo>,
        chosen_ids: &mut HashSet<&'a str>,
        echo: &'a Echo,
    ) -> bool {
        if selected.len() < LARGE_INVENTORY_CANDIDATE_CAP && chosen_ids.insert(echo.id.as_str()) {
            selected.push(echo);
            true
        } else {
            false
        }
    }

    let has_any_sonata =
        req_sonata_set.is_some() || sec_sonata_set.is_some() || ter_sonata_set.is_some();

    // Pass 1: When an Energy Regen threshold is active, reserve enough highest-ER candidates per
    // cost tier (up to the maximum equippable slots in that tier) so cumulative ER comfortably
    // covers `min_er` even if 3-5 ER echoes in a single tier are required.
    if min_er > 0.0 {
        for cost in [EchoCost::Cost4, EchoCost::Cost3, EchoCost::Cost1] {
            let tier_slot_cap = usize::from(max_cost / cost.cost_value()).min(max_slots);
            if tier_slot_cap == 0 {
                continue;
            }
            let mut tier: Vec<&ScoredEcho<'a>> = scored
                .iter()
                .filter(|s| s.echo.cost == cost && s.er_bonus > 0.0)
                .collect();
            tier.sort_by(|a, b| {
                let a_match = a.matches_primary || a.matches_secondary || a.matches_tertiary;
                let b_match = b.matches_primary || b.matches_secondary || b.matches_tertiary;
                b.er_bonus
                    .total_cmp(&a.er_bonus)
                    .then_with(|| b_match.cmp(&a_match))
                    .then_with(|| b.solo_score.total_cmp(&a.solo_score))
                    .then_with(|| a.echo.id.cmp(&b.echo.id))
            });

            let mut added_er = 0usize;
            let mut tier_cum_er = 0.0_f64;
            let mut seen_er_primary_names: HashSet<String> = HashSet::new();
            let mut seen_er_secondary_names: HashSet<String> = HashSet::new();
            let mut seen_er_tertiary_names: HashSet<String> = HashSet::new();

            // Prefer distinct matching Sonata species with ER first if a Sonata set is required.
            if has_any_sonata {
                for item in &tier {
                    if added_er >= tier_slot_cap
                        || (added_er >= 2 && tier_cum_er + ER_EPSILON >= min_er)
                    {
                        break;
                    }
                    let species_key = normalize_species_key(&item.echo.name);
                    let is_new_sonata_species = (item.matches_primary
                        && seen_er_primary_names.insert(species_key.clone()))
                        || (item.matches_secondary
                            && seen_er_secondary_names.insert(species_key.clone()))
                        || (item.matches_tertiary && seen_er_tertiary_names.insert(species_key));
                    if is_new_sonata_species && try_add(&mut selected, &mut chosen_ids, item.echo) {
                        added_er += 1;
                        tier_cum_er += item.er_bonus;
                    }
                }
            }

            // Fill remaining ER headroom in this tier from highest-ER candidates overall.
            for item in &tier {
                if added_er >= tier_slot_cap
                    || (added_er >= 2 && tier_cum_er + ER_EPSILON >= min_er)
                {
                    break;
                }
                if try_add(&mut selected, &mut chosen_ids, item.echo) {
                    added_er += 1;
                    tier_cum_er += item.er_bonus;
                }
            }
        }
    }

    // Pass 2: Ensure best-scoring representative for distinct Sonata species across cost tiers
    // for primary, secondary, and tertiary Sonata sets (interleaved across sets and tiers so
    // none crowds out the others).
    if has_any_sonata {
        let mut seen_primary: HashSet<String> = selected
            .iter()
            .filter(|e| sonata_matches(e, req_sonata_set))
            .map(|e| normalize_species_key(&e.name))
            .collect();
        let mut seen_secondary: HashSet<String> = selected
            .iter()
            .filter(|e| sonata_matches(e, sec_sonata_set))
            .map(|e| normalize_species_key(&e.name))
            .collect();
        let mut seen_tertiary: HashSet<String> = selected
            .iter()
            .filter(|e| sonata_matches(e, ter_sonata_set))
            .map(|e| normalize_species_key(&e.name))
            .collect();

        let primary_tier_limit = usize::from(req_sonata_count).max(4);
        let secondary_tier_limit = usize::from(sec_sonata_count).max(3);
        let tertiary_tier_limit = usize::from(ter_sonata_count).max(3);

        let mut primary_tiers: [Vec<&ScoredEcho<'a>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut secondary_tiers: [Vec<&ScoredEcho<'a>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut tertiary_tiers: [Vec<&ScoredEcho<'a>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for item in &scored {
            let idx = match item.echo.cost {
                EchoCost::Cost4 => 0,
                EchoCost::Cost3 => 1,
                EchoCost::Cost1 => 2,
            };
            if item.matches_primary {
                primary_tiers[idx].push(item);
            } else if item.matches_secondary {
                secondary_tiers[idx].push(item);
            } else if item.matches_tertiary {
                tertiary_tiers[idx].push(item);
            }
        }
        for list in primary_tiers
            .iter_mut()
            .chain(secondary_tiers.iter_mut())
            .chain(tertiary_tiers.iter_mut())
        {
            list.sort_by(|a, b| {
                b.solo_score
                    .total_cmp(&a.solo_score)
                    .then_with(|| a.echo.id.cmp(&b.echo.id))
            });
        }

        let mut p_cursors = [0usize; 3];
        let mut s_cursors = [0usize; 3];
        let mut t_cursors = [0usize; 3];
        let mut p_added = [0usize; 3];
        let mut s_added = [0usize; 3];
        let mut t_added = [0usize; 3];

        while selected.len() < LARGE_INVENTORY_CANDIDATE_CAP {
            let mut progressed = false;
            for tier_idx in 0..3 {
                if req_sonata_set.is_some() && p_added[tier_idx] < primary_tier_limit {
                    while p_cursors[tier_idx] < primary_tiers[tier_idx].len() {
                        let item = primary_tiers[tier_idx][p_cursors[tier_idx]];
                        p_cursors[tier_idx] += 1;
                        if seen_primary.insert(normalize_species_key(&item.echo.name))
                            && try_add(&mut selected, &mut chosen_ids, item.echo)
                        {
                            p_added[tier_idx] += 1;
                            progressed = true;
                            break;
                        }
                    }
                }
                if selected.len() >= LARGE_INVENTORY_CANDIDATE_CAP {
                    break;
                }
                if sec_sonata_set.is_some() && s_added[tier_idx] < secondary_tier_limit {
                    while s_cursors[tier_idx] < secondary_tiers[tier_idx].len() {
                        let item = secondary_tiers[tier_idx][s_cursors[tier_idx]];
                        s_cursors[tier_idx] += 1;
                        if seen_secondary.insert(normalize_species_key(&item.echo.name))
                            && try_add(&mut selected, &mut chosen_ids, item.echo)
                        {
                            s_added[tier_idx] += 1;
                            progressed = true;
                            break;
                        }
                    }
                }
                if selected.len() >= LARGE_INVENTORY_CANDIDATE_CAP {
                    break;
                }
                if ter_sonata_set.is_some() && t_added[tier_idx] < tertiary_tier_limit {
                    while t_cursors[tier_idx] < tertiary_tiers[tier_idx].len() {
                        let item = tertiary_tiers[tier_idx][t_cursors[tier_idx]];
                        t_cursors[tier_idx] += 1;
                        if seen_tertiary.insert(normalize_species_key(&item.echo.name))
                            && try_add(&mut selected, &mut chosen_ids, item.echo)
                        {
                            t_added[tier_idx] += 1;
                            progressed = true;
                            break;
                        }
                    }
                }
                if selected.len() >= LARGE_INVENTORY_CANDIDATE_CAP {
                    break;
                }
            }
            if !progressed {
                break;
            }
        }
    }

    // Pass 3: Main-stat diversity — preserve the highest-scoring candidate per
    // `(cost, main_stat_kind)` so non-linear damage scoring retains e.g. both CritRate and
    // CritDmg Cost-4 options.
    {
        let mut best_per_main_stat: HashMap<(EchoCost, MainStatKind), &ScoredEcho<'a>> =
            HashMap::new();
        for item in &scored {
            let key = (item.echo.cost, item.echo.main_stat_kind);
            best_per_main_stat
                .entry(key)
                .and_modify(|existing| {
                    let item_match =
                        item.matches_primary || item.matches_secondary || item.matches_tertiary;
                    let existing_match = existing.matches_primary
                        || existing.matches_secondary
                        || existing.matches_tertiary;
                    let better = item
                        .solo_score
                        .total_cmp(&existing.solo_score)
                        .then_with(|| item_match.cmp(&existing_match))
                        .then_with(|| existing.echo.id.cmp(&item.echo.id))
                        == Ordering::Greater;
                    if better {
                        *existing = item;
                    }
                })
                .or_insert(item);
        }

        let mut diverse: Vec<&ScoredEcho<'a>> = best_per_main_stat.into_values().collect();
        diverse.sort_by(|a, b| {
            let a_match = a.matches_primary || a.matches_secondary || a.matches_tertiary;
            let b_match = b.matches_primary || b.matches_secondary || b.matches_tertiary;
            b.solo_score
                .total_cmp(&a.solo_score)
                .then_with(|| b_match.cmp(&a_match))
                .then_with(|| a.echo.id.cmp(&b.echo.id))
        });
        for item in diverse {
            if selected.len() >= LARGE_INVENTORY_CANDIDATE_CAP {
                break;
            }
            try_add(&mut selected, &mut chosen_ids, item.echo);
        }
    }

    // Pass 4: Round-robin top solo-scoring echoes across cost tiers until cap is filled.
    let mut tier_lists: [Vec<&ScoredEcho<'a>>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for item in &scored {
        let idx = match item.echo.cost {
            EchoCost::Cost4 => 0,
            EchoCost::Cost3 => 1,
            EchoCost::Cost1 => 2,
        };
        tier_lists[idx].push(item);
    }
    for list in &mut tier_lists {
        list.sort_by(|a, b| {
            let a_match = a.matches_primary || a.matches_secondary || a.matches_tertiary;
            let b_match = b.matches_primary || b.matches_secondary || b.matches_tertiary;
            b.solo_score
                .total_cmp(&a.solo_score)
                .then_with(|| b_match.cmp(&a_match))
                .then_with(|| a.echo.id.cmp(&b.echo.id))
        });
    }

    let mut cursors = [0usize; 3];
    while selected.len() < LARGE_INVENTORY_CANDIDATE_CAP {
        let mut progressed = false;
        for tier_idx in 0..3 {
            while cursors[tier_idx] < tier_lists[tier_idx].len() {
                let item = tier_lists[tier_idx][cursors[tier_idx]];
                cursors[tier_idx] += 1;
                if try_add(&mut selected, &mut chosen_ids, item.echo) {
                    progressed = true;
                    break;
                }
            }
            if selected.len() >= LARGE_INVENTORY_CANDIDATE_CAP {
                break;
            }
        }
        if !progressed {
            break;
        }
    }

    selected
}

fn dfs_search<'a, F>(
    start: usize,
    current_cost: u8,
    current_er: f64,
    distinct_primary: u8,
    distinct_secondary: u8,
    distinct_tertiary: u8,
    ctx: &mut DfsContext<'a, F>,
) where
    F: Fn(&[&Echo]) -> f64,
{
    if !ctx.current.is_empty()
        && distinct_primary >= ctx.req_primary_count
        && distinct_secondary >= ctx.req_secondary_count
        && distinct_tertiary >= ctx.req_tertiary_count
        && current_er + ER_EPSILON >= ctx.min_er
    {
        let score = (ctx.score_fn)(&ctx.current);
        if score.is_finite() {
            let loadout = ScoredLoadout {
                echo_ids: ctx.current.iter().map(|e| e.id.clone()).collect(),
                total_cost: current_cost,
                total_energy_regen_bonus: current_er,
                score,
            };
            insert_top_loadout(&mut ctx.top, loadout, ctx.top_n);
        }
    }

    let rem_slots = ctx.max_slots - ctx.current.len();
    if rem_slots == 0 || start >= ctx.candidates.len() {
        return;
    }

    let rem_cost = ctx.max_cost - current_cost;
    if rem_cost < ctx.suffix_min_cost[start] {
        return;
    }

    let needed_primary = ctx.req_primary_count.saturating_sub(distinct_primary);
    let needed_secondary = ctx.req_secondary_count.saturating_sub(distinct_secondary);
    let needed_tertiary = ctx.req_tertiary_count.saturating_sub(distinct_tertiary);
    let total_needed =
        usize::from(needed_primary) + usize::from(needed_secondary) + usize::from(needed_tertiary);
    if total_needed > rem_slots {
        return;
    }

    let must_advance_sonata = total_needed > 0 && total_needed == rem_slots;

    for i in start..ctx.candidates.len() {
        if needed_primary > ctx.suffix_primary_matches[i]
            || needed_secondary > ctx.suffix_secondary_matches[i]
            || needed_tertiary > ctx.suffix_tertiary_matches[i]
        {
            break;
        }
        if current_er + ctx.suffix_max_er[i][rem_slots] + ER_EPSILON < ctx.min_er {
            break;
        }

        let cand = &ctx.candidates[i];
        if cand.cost > rem_cost {
            continue;
        }

        let added_primary = matches!(
            cand.primary_sonata_name_id,
            Some(nid) if ctx.primary_name_counts[nid] == 0
        );
        let added_secondary = matches!(
            cand.secondary_sonata_name_id,
            Some(nid) if ctx.secondary_name_counts[nid] == 0
        );
        let added_tertiary = matches!(
            cand.tertiary_sonata_name_id,
            Some(nid) if ctx.tertiary_name_counts[nid] == 0
        );

        if must_advance_sonata
            && !((added_primary && needed_primary > 0)
                || (added_secondary && needed_secondary > 0)
                || (added_tertiary && needed_tertiary > 0))
        {
            continue;
        }

        ctx.current.push(cand.echo);
        if let Some(nid) = cand.primary_sonata_name_id {
            ctx.primary_name_counts[nid] += 1;
        }
        if let Some(nid) = cand.secondary_sonata_name_id {
            ctx.secondary_name_counts[nid] += 1;
        }
        if let Some(nid) = cand.tertiary_sonata_name_id {
            ctx.tertiary_name_counts[nid] += 1;
        }

        dfs_search(
            i + 1,
            current_cost + cand.cost,
            current_er + cand.er_bonus,
            distinct_primary + u8::from(added_primary),
            distinct_secondary + u8::from(added_secondary),
            distinct_tertiary + u8::from(added_tertiary),
            ctx,
        );

        if let Some(nid) = cand.primary_sonata_name_id {
            ctx.primary_name_counts[nid] -= 1;
        }
        if let Some(nid) = cand.secondary_sonata_name_id {
            ctx.secondary_name_counts[nid] -= 1;
        }
        if let Some(nid) = cand.tertiary_sonata_name_id {
            ctx.tertiary_name_counts[nid] -= 1;
        }
        ctx.current.pop();
    }
}

fn insert_top_loadout(top: &mut Vec<ScoredLoadout>, candidate: ScoredLoadout, top_n: usize) {
    let pos =
        top.partition_point(|existing| compare_loadouts(existing, &candidate) == Ordering::Less);
    if pos < top_n {
        top.insert(pos, candidate);
        if top.len() > top_n {
            top.pop();
        }
    }
}

fn compare_loadouts(a: &ScoredLoadout, b: &ScoredLoadout) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then_with(|| a.echo_ids.cmp(&b.echo_ids))
}

/// Actionable tuning recommendation for an in-progress 5-star Echo (`+0` to `+25`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TuningAdviceVerdict {
    /// Continuer à monter cet Écho.
    Roll,
    /// Risqué / dépend de vos réserves de Tuners et Tubes.
    Risky,
    /// Recycler / ne pas investir davantage.
    Trash,
    /// Déjà +25 (5/5 substats débloquées).
    Complete,
}

/// Personalized Echo tuning & resource-economy strategy profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TuningStrategyProfile {
    /// Équilibré (+10 → +15) : règle communautaire optimale 2 rolls puis 3e roll si prometteur.
    #[default]
    Balanced,
    /// Économe en EXP / Tubes : coupe vite à +10 sans Crit pour éviter le palier +20→+25 (44,5 % de l'EXP).
    SaveExp,
    /// Économe en Tuners : réserve les Tuners au-delà de +10 aux pièces déjà dotées de Crit ou 2+ utiles.
    SaveTuners,
    /// Min-Max Double Crit : exige un vrai potentiel Double Crit dès +10/+15.
    MinMaxDoubleCrit,
    /// Build Rapide : tolère une pièce 1 Crit + bonnes substats jusqu'à +25 pour rendre un perso jouable vite.
    FastBuild,
}

impl TuningStrategyProfile {
    const fn label_fr(self) -> &'static str {
        match self {
            Self::Balanced => "Équilibré",
            Self::SaveExp => "Économe EXP",
            Self::SaveTuners => "Économe Tuners",
            Self::MinMaxDoubleCrit => "Min-Max Double Crit",
            Self::FastBuild => "Build Rapide",
        }
    }
}

/// Input parameters for evaluating exact combinatorial tuning odds up to `+25`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoTuningAdviceInput {
    /// Substats already unlocked on the Echo (`0..=5` unique kinds, finite non-negative values).
    pub current_substats: Vec<SubstatRoll>,
    /// Target desired substats (defaults to `[CritRate, CritDmg, AtkPct, EnergyRegen]` if empty).
    #[serde(default)]
    pub desired_substats: Vec<SubstatKind>,
    /// Optional benchmark Roll Value of the player's currently equipped Echo in that slot.
    #[serde(default)]
    pub target_min_roll_value: Option<f64>,
    /// Personalized tuning & resource-economy strategy profile (defaults to `Balanced`).
    #[serde(default)]
    pub strategy: TuningStrategyProfile,
    /// Stack quantity of identical unlevelled (`+0`) Echoes in stock (defaults to `1`, clamped to `>= 1`).
    #[serde(default = "default_echo_quantity")]
    pub stock_quantity: u32,
}

impl Default for EchoTuningAdviceInput {
    fn default() -> Self {
        Self {
            current_substats: Vec::new(),
            desired_substats: Vec::new(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            stock_quantity: 1,
        }
    }
}

/// Exact combinatorial tuning probabilities, resource cost, and verdict for a 5-star Echo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoTuningAdvice {
    /// Number of unlocked substat slots (`0..=5`).
    pub unlocked_slots: u8,
    /// Number of remaining substat slots until `+25` (`0..=5`).
    pub remaining_slots: u8,
    /// Current Roll Value across desired substats.
    pub current_roll_value: f64,
    /// Exact expected final Roll Value at `+25` via linearity of expectation using
    /// [`expected_rv_for_substat`] over all remaining desired substats.
    pub expected_final_roll_value: f64,
    /// Exact hypergeometric probability (`0.0..=100.0`) of finishing at `+25` with both `CritRate` and `CritDmg`.
    pub double_crit_probability_pct: f64,
    /// Exact hypergeometric probability (`0.0..=100.0`) of finishing at `+25` with at least one Crit substat.
    pub at_least_one_crit_probability_pct: f64,
    /// Exact hypergeometric probability (`0.0..=100.0`) of finishing at `+25` with at least 3 desired substats.
    pub hit_3_plus_desired_probability_pct: f64,
    /// Exact probability (`0.0..=100.0`) of reaching `target_min_roll_value` at `+25` using the
    /// exact mean expected RV per newly unlocked desired substat.
    pub beat_target_rv_probability_pct: Option<f64>,
    /// Premium Tuners required to tune all remaining substat slots (`10` per slot).
    pub remaining_tuners: u32,
    /// Remaining Echo EXP required to reach `+25`.
    pub remaining_echo_exp: u32,
    /// Estimated Premium Sealed Tubes (`5,000` EXP each, rounded up) required to reach `+25`.
    pub remaining_premium_tubes: u32,
    /// Actionable verdict (`Roll`, `Risky`, `Trash`, or `Complete`).
    pub verdict: TuningAdviceVerdict,
    /// Concise French recommendation explaining exact odds and next step.
    pub rationale: String,
    /// Selected tuning strategy profile used for checkpoint & verdict decisions.
    #[serde(default)]
    pub strategy: TuningStrategyProfile,
    /// Recommended next tuning milestone (`0` = Recycler, `5`, `10`, `15`, `20`, `25`).
    #[serde(default)]
    pub recommended_next_level: u8,
    /// Incremental Echo EXP from current level (`unlocked * 5`) to `recommended_next_level` (`0` if `Trash` or `Complete`).
    #[serde(default)]
    pub next_step_exp: u32,
    /// Incremental Tuners to `recommended_next_level` (`0` if `Trash` or `Complete`).
    #[serde(default)]
    pub next_step_tuners: u32,
    /// Cumulative Echo EXP already invested up to current level.
    #[serde(default)]
    pub invested_echo_exp: u32,
    /// Cumulative Premium Tuners already invested up to current level.
    #[serde(default)]
    pub invested_tuners: u32,
    /// Net Echo EXP lost if recycled right now (25% net loss after 75% EXP recycle refund).
    #[serde(default)]
    pub net_exp_loss_if_recycled_now: u32,
    /// Net Premium Tuners lost if recycled right now (70% net loss after 30% Tuner recycle refund).
    #[serde(default)]
    pub net_tuners_loss_if_recycled_now: u32,
    /// Concise French guidance specific to the selected strategy profile and next checkpoint.
    #[serde(default)]
    pub strategy_note: String,
    /// Stack quantity of identical Echoes evaluated (`>= 1`).
    #[serde(default = "default_echo_quantity")]
    pub stock_quantity: u32,
    /// Combined probability (`0.0..=100.0`) that at least one Echo in a stack (`stock_quantity > 1`)
    /// beats `target_min_roll_value` (`(1 - (1 - p)^q) * 100`), or `None` when `stock_quantity == 1`.
    #[serde(default)]
    pub stock_beat_target_probability_pct: Option<f64>,
    /// Expected number of independent Echo rolls needed to beat `target_min_roll_value` (`1 / p`,
    /// capped at `999.0`), or `None` when no target is set or `p <= 0.001`.
    #[serde(default)]
    pub expected_echoes_needed_to_beat_target: Option<f64>,
    /// Concise French stock summary when `stock_quantity > 1` and a target RV is specified.
    #[serde(default)]
    pub stock_verdict: Option<String>,
}

fn round_two_decimals(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Computes stacked `+0` stock roll odds from a single-echo target probability (`0.0..=100.0`)
/// and a stack quantity (clamped to `>= 1`).
///
/// Returns `(stock_quantity, stock_beat_target_probability_pct, expected_echoes_needed_to_beat_target, stock_verdict)`.
#[must_use]
pub fn compute_stock_beat_target_metrics(
    beat_target_rv_probability_pct: Option<f64>,
    stock_quantity: u32,
) -> (u32, Option<f64>, Option<f64>, Option<String>) {
    let q = stock_quantity.max(1);
    let Some(p_pct) = beat_target_rv_probability_pct else {
        return (q, None, None, None);
    };
    let p = (p_pct / 100.0).clamp(0.0, 1.0);
    let expected_echoes_needed = if p > 0.001 {
        Some(round_two_decimals((1.0 / p).min(999.0)))
    } else {
        None
    };
    if q <= 1 {
        return (q, None, expected_echoes_needed, None);
    }
    let combined = round_two_decimals((1.0 - (1.0 - p).powi(q.min(999) as i32)) * 100.0);
    let verdict = if let Some(exp) = expected_echoes_needed {
        format!(
            "Stock ×{q} : {combined:.1}% de chances d'obtenir au moins une pièce au-dessus de la cible (moyenne ~{exp:.1} pièces)."
        )
    } else {
        format!("Stock ×{q} : cible quasi inatteignable avec ce main stat/profil.")
    };
    (q, Some(combined), expected_echoes_needed, Some(verdict))
}

/// Convenience helper evaluating [`evaluate_echo_tuning_advice`] directly from an [`Echo`],
/// propagating `echo.quantity.max(1)` into stacked stock roll probability metrics.
pub fn evaluate_echo_tuning_advice_for_echo(
    echo: &Echo,
    desired_substats: Vec<SubstatKind>,
    target_min_roll_value: Option<f64>,
    strategy: TuningStrategyProfile,
) -> Result<EchoTuningAdvice, DomainError> {
    evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
        current_substats: echo.substats.clone(),
        desired_substats,
        target_min_roll_value,
        strategy,
        stock_quantity: echo.quantity.max(1),
    })
}

/// Computes the exact binomial coefficient `C(n, k)` without overflow for small combinatorics (`n <= 13`).
#[must_use]
pub fn comb(n: u64, k: u64) -> u64 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut result: u64 = 1;
    for i in 1..=k {
        result = result.saturating_mul(n - k + i) / i;
    }
    result
}

fn hypergeometric_probability(
    successes_in_pool: usize,
    failures_in_pool: usize,
    draws: usize,
    hits: usize,
    total_outcomes: u64,
) -> f64 {
    if total_outcomes == 0 || hits > draws {
        return 0.0;
    }
    let ways_hits = comb(successes_in_pool as u64, hits as u64);
    let ways_misses = comb(failures_in_pool as u64, (draws - hits) as u64);
    ways_hits.saturating_mul(ways_misses) as f64 / total_outcomes as f64
}

/// Evaluates exact combinatorial tuning probabilities (`+0`/`+5`/`+10`/`+15`/`+20` → `+25`)
/// for a 5-star Wuthering Waves Echo drawn without replacement from the 13-substat pool.
pub fn evaluate_echo_tuning_advice(
    input: &EchoTuningAdviceInput,
) -> Result<EchoTuningAdvice, DomainError> {
    if input.current_substats.len() > MAX_ECHO_SUBSTATS {
        return Err(DomainError::TooManySubstats {
            echo_id: "tuning_advisor".to_string(),
            count: input.current_substats.len(),
        });
    }

    let mut current_kinds: HashSet<SubstatKind> =
        HashSet::with_capacity(input.current_substats.len());
    for roll in &input.current_substats {
        if !roll.value.is_finite() || roll.value < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "substat_value",
                value: roll.value,
            });
        }
        if !current_kinds.insert(roll.kind) {
            return Err(DomainError::DuplicateSubstat {
                echo_id: "tuning_advisor".to_string(),
                substat: roll.kind.to_string(),
            });
        }
    }

    if let Some(target) = input.target_min_roll_value {
        if !target.is_finite() || target < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "target_min_roll_value",
                value: target,
            });
        }
    }

    let desired_set: HashSet<SubstatKind> = if input.desired_substats.is_empty() {
        DEFAULT_TUNING_DESIRED_SUBSTATS.into_iter().collect()
    } else {
        input.desired_substats.iter().copied().collect()
    };

    let unlocked = input.current_substats.len();
    let remaining = MAX_ECHO_SUBSTATS - unlocked;
    let remaining_pool = TOTAL_SUBSTAT_POOL - unlocked;
    let total_outcomes = comb(remaining_pool as u64, remaining as u64);

    let current_roll_value: f64 = input
        .current_substats
        .iter()
        .filter(|roll| desired_set.contains(&roll.kind))
        .map(SubstatRoll::roll_value)
        .sum();

    let current_desired_hits = input
        .current_substats
        .iter()
        .filter(|roll| desired_set.contains(&roll.kind))
        .count();
    let missing_desired: Vec<SubstatKind> = desired_set
        .iter()
        .copied()
        .filter(|kind| !current_kinds.contains(kind))
        .collect();
    let missing_desired_count = missing_desired.len();
    let non_desired_in_pool = remaining_pool.saturating_sub(missing_desired_count);

    let mean_rv_per_new_desired = if missing_desired.is_empty() {
        0.0
    } else {
        missing_desired
            .iter()
            .copied()
            .map(expected_rv_for_substat)
            .sum::<f64>()
            / (missing_desired_count as f64)
    };

    let expected_new_desired_hits = if remaining_pool > 0 {
        (remaining as f64) * (missing_desired_count as f64) / (remaining_pool as f64)
    } else {
        0.0
    };
    let expected_final_roll_value =
        current_roll_value + expected_new_desired_hits * mean_rv_per_new_desired;

    let has_cr = current_kinds.contains(&SubstatKind::CritRate);
    let has_cd = current_kinds.contains(&SubstatKind::CritDmg);
    let current_crits = usize::from(has_cr) + usize::from(has_cd);

    let double_crit_prob = match (has_cr, has_cd) {
        (true, true) => 1.0,
        (true, false) | (false, true) => {
            if remaining == 0 {
                0.0
            } else {
                comb((remaining_pool - 1) as u64, (remaining - 1) as u64) as f64
                    / total_outcomes as f64
            }
        }
        (false, false) => {
            if remaining < 2 {
                0.0
            } else {
                comb((remaining_pool - 2) as u64, (remaining - 2) as u64) as f64
                    / total_outcomes as f64
            }
        }
    };
    let double_crit_probability_pct = (double_crit_prob * 100.0).clamp(0.0, 100.0);

    let at_least_one_crit_prob = if has_cr || has_cd {
        1.0
    } else {
        let zero_crit_ways = comb((remaining_pool - 2) as u64, remaining as u64);
        1.0 - (zero_crit_ways as f64 / total_outcomes as f64)
    };
    let at_least_one_crit_probability_pct = (at_least_one_crit_prob * 100.0).clamp(0.0, 100.0);

    let hit_3_plus_prob: f64 = (0..=remaining)
        .filter(|&j| current_desired_hits + j >= 3)
        .map(|j| {
            hypergeometric_probability(
                missing_desired_count,
                non_desired_in_pool,
                remaining,
                j,
                total_outcomes,
            )
        })
        .sum();
    let hit_3_plus_desired_probability_pct = (hit_3_plus_prob * 100.0).clamp(0.0, 100.0);

    let beat_target_rv_probability_pct = input.target_min_roll_value.map(|target| {
        let prob: f64 = (0..=remaining)
            .filter(|&j| {
                current_roll_value + (j as f64) * mean_rv_per_new_desired + RV_EPSILON >= target
            })
            .map(|j| {
                hypergeometric_probability(
                    missing_desired_count,
                    non_desired_in_pool,
                    remaining,
                    j,
                    total_outcomes,
                )
            })
            .sum();
        (prob * 100.0).clamp(0.0, 100.0)
    });

    let strategy = input.strategy;
    let remaining_tuners = (remaining as u32) * TUNERS_PER_SLOT;
    let invested_echo_exp = CUMULATIVE_ECHO_EXP
        .get(unlocked)
        .copied()
        .unwrap_or(MAX_ECHO_EXP);
    let invested_tuners = (unlocked as u32) * TUNERS_PER_SLOT;
    let remaining_echo_exp = MAX_ECHO_EXP.saturating_sub(invested_echo_exp);
    let remaining_premium_tubes = remaining_echo_exp.div_ceil(PREMIUM_TUBE_EXP);
    let net_exp_loss_if_recycled_now =
        invested_echo_exp.saturating_sub(invested_echo_exp * 75 / 100);
    let net_tuners_loss_if_recycled_now =
        invested_tuners.saturating_sub(invested_tuners * 30 / 100);

    let (verdict, recommended_next_level): (TuningAdviceVerdict, u8) = match unlocked {
        5 => (TuningAdviceVerdict::Complete, 25),
        0 => match strategy {
            TuningStrategyProfile::Balanced => (TuningAdviceVerdict::Risky, 10),
            TuningStrategyProfile::FastBuild | TuningStrategyProfile::MinMaxDoubleCrit => {
                (TuningAdviceVerdict::Roll, 10)
            }
            TuningStrategyProfile::SaveExp | TuningStrategyProfile::SaveTuners => {
                (TuningAdviceVerdict::Roll, 5)
            }
        },
        1 => {
            if current_crits >= 1 || current_desired_hits >= 1 {
                (TuningAdviceVerdict::Roll, 10)
            } else {
                match strategy {
                    TuningStrategyProfile::FastBuild => (TuningAdviceVerdict::Roll, 10),
                    TuningStrategyProfile::Balanced
                    | TuningStrategyProfile::SaveExp
                    | TuningStrategyProfile::SaveTuners
                    | TuningStrategyProfile::MinMaxDoubleCrit => (TuningAdviceVerdict::Risky, 10),
                }
            }
        }
        2 => {
            if current_crits >= 2 {
                (TuningAdviceVerdict::Roll, 25)
            } else if current_crits == 1 {
                let next_lv = if strategy == TuningStrategyProfile::FastBuild {
                    25
                } else {
                    15
                };
                (TuningAdviceVerdict::Roll, next_lv)
            } else if current_desired_hits == 0 {
                (TuningAdviceVerdict::Trash, 0)
            } else if current_desired_hits == 1 {
                match strategy {
                    TuningStrategyProfile::SaveExp
                    | TuningStrategyProfile::SaveTuners
                    | TuningStrategyProfile::MinMaxDoubleCrit => (TuningAdviceVerdict::Trash, 0),
                    TuningStrategyProfile::Balanced => (TuningAdviceVerdict::Risky, 15),
                    TuningStrategyProfile::FastBuild => (TuningAdviceVerdict::Roll, 15),
                }
            } else {
                match strategy {
                    TuningStrategyProfile::SaveExp | TuningStrategyProfile::MinMaxDoubleCrit => {
                        (TuningAdviceVerdict::Risky, 15)
                    }
                    TuningStrategyProfile::Balanced
                    | TuningStrategyProfile::FastBuild
                    | TuningStrategyProfile::SaveTuners => (TuningAdviceVerdict::Roll, 15),
                }
            }
        }
        3 => {
            if current_crits >= 2 {
                (TuningAdviceVerdict::Roll, 25)
            } else if current_crits == 1 {
                let next_lv = if strategy == TuningStrategyProfile::FastBuild {
                    25
                } else {
                    20
                };
                (TuningAdviceVerdict::Roll, next_lv)
            } else if strategy == TuningStrategyProfile::FastBuild && current_desired_hits >= 2 {
                (TuningAdviceVerdict::Risky, 20)
            } else {
                (TuningAdviceVerdict::Trash, 0)
            }
        }
        4 => {
            if current_crits >= 2 {
                (TuningAdviceVerdict::Roll, 25)
            } else if current_crits == 1 {
                if current_desired_hits >= 2 {
                    match strategy {
                        TuningStrategyProfile::SaveExp => (TuningAdviceVerdict::Risky, 25),
                        TuningStrategyProfile::Balanced
                        | TuningStrategyProfile::FastBuild
                        | TuningStrategyProfile::MinMaxDoubleCrit
                        | TuningStrategyProfile::SaveTuners => (TuningAdviceVerdict::Roll, 25),
                    }
                } else {
                    match strategy {
                        TuningStrategyProfile::SaveExp => (TuningAdviceVerdict::Trash, 0),
                        TuningStrategyProfile::FastBuild => (TuningAdviceVerdict::Roll, 25),
                        TuningStrategyProfile::Balanced
                        | TuningStrategyProfile::SaveTuners
                        | TuningStrategyProfile::MinMaxDoubleCrit => {
                            (TuningAdviceVerdict::Risky, 25)
                        }
                    }
                }
            } else {
                (TuningAdviceVerdict::Trash, 0)
            }
        }
        _ => (TuningAdviceVerdict::Complete, 25),
    };

    let (next_step_exp, next_step_tuners) = if matches!(
        verdict,
        TuningAdviceVerdict::Trash | TuningAdviceVerdict::Complete
    ) || recommended_next_level == 0
    {
        (0, 0)
    } else {
        let target_slots = usize::from(recommended_next_level / 5).min(MAX_ECHO_SUBSTATS);
        let target_exp = CUMULATIVE_ECHO_EXP
            .get(target_slots)
            .copied()
            .unwrap_or(MAX_ECHO_EXP);
        let step_exp = target_exp.saturating_sub(invested_echo_exp);
        let step_tuners = (target_slots.saturating_sub(unlocked) as u32) * TUNERS_PER_SLOT;
        (step_exp, step_tuners)
    };

    let level = unlocked * 5;
    let slot_label = if remaining == 1 {
        "1 slot restant".to_string()
    } else {
        format!("{remaining} slots restants")
    };
    let crit_label = match current_crits {
        0 => "sans aucun Crit".to_string(),
        1 => "avec 1 Crit".to_string(),
        _ => "déjà Double Crit".to_string(),
    };

    let rationale = match verdict {
        TuningAdviceVerdict::Complete => format!(
            "+{level} complet (5/5 substats, {current_crits}/2 Crit, RV {current_roll_value:.2}) : aucun investissement supplémentaire requis."
        ),
        TuningAdviceVerdict::Roll => {
            if current_crits == 2 {
                format!(
                    "+{level} {crit_label} ({slot_label}) : 100.0% de Double Crit → Terminer jusqu'à +25 ({remaining_tuners} Tuners · {remaining_premium_tubes} Tubes Or)."
                )
            } else {
                format!(
                    "+{level} {crit_label} ({slot_label}) : {double_crit_probability_pct:.1}% de Double Crit ({at_least_one_crit_probability_pct:.1}% d'au moins 1 Crit) → Continuer jusqu'à +{recommended_next_level} ({next_step_tuners} Tuners · {next_step_exp} EXP)."
                )
            }
        }
        TuningAdviceVerdict::Risky => format!(
            "+{level} {crit_label} ({slot_label}) : {double_crit_probability_pct:.1}% de Double Crit ({hit_3_plus_desired_probability_pct:.1}% d'atteindre ≥3 substats utiles) → Risqué jusqu'à +{recommended_next_level} ({next_step_tuners} Tuners · {next_step_exp} EXP ; recyclage : 75% EXP / 30% Tuners remboursés)."
        ),
        TuningAdviceVerdict::Trash => format!(
            "+{level} {crit_label} ({slot_label}) : seulement {double_crit_probability_pct:.1}% de Double Crit → Recycler pour économiser {remaining_tuners} Tuners et {remaining_premium_tubes} Tubes Or (perte nette : {net_exp_loss_if_recycled_now} EXP · {net_tuners_loss_if_recycled_now} Tuners) !"
        ),
    };

    let profile_label = strategy.label_fr();
    let strategy_note = match verdict {
        TuningAdviceVerdict::Complete => format!(
            "{profile_label} : Écho déjà +25 ({current_crits}/2 Crit). En recyclage fodder (75 % EXP / 30 % Tuners remboursés), perte nette : {net_exp_loss_if_recycled_now} EXP · {net_tuners_loss_if_recycled_now} Tuners."
        ),
        TuningAdviceVerdict::Trash => format!(
            "{profile_label} : couper à +{level} et recycler maintenant (75 % EXP / 30 % Tuners remboursés → perte nette {net_exp_loss_if_recycled_now} EXP · {net_tuners_loss_if_recycled_now} Tuners, économie de {remaining_echo_exp} EXP · {remaining_tuners} Tuners)."
        ),
        TuningAdviceVerdict::Roll | TuningAdviceVerdict::Risky if unlocked == 4 => {
            let wall_hint = if current_crits >= 2 {
                "Double Crit sécurisé → terminer +25"
            } else if verdict == TuningAdviceVerdict::Risky {
                "dernier slot risqué — vérifier ta réserve de Tubes Or"
            } else {
                "profil favorable → tenter le dernier roll +25"
            };
            format!(
                "{profile_label} : palier +20→+25 coûte 63 500 EXP (44,5 % du total) + {next_step_tuners} Tuners — {wall_hint} (perte nette si recyclé maintenant : {net_exp_loss_if_recycled_now} EXP · {net_tuners_loss_if_recycled_now} Tuners)."
            )
        }
        TuningAdviceVerdict::Roll | TuningAdviceVerdict::Risky if unlocked == 0 => format!(
            "{profile_label} : monter au palier +{recommended_next_level} ({next_step_exp} EXP · {next_step_tuners} Tuners) pour tester les premiers rolls avant de réévaluer."
        ),
        TuningAdviceVerdict::Roll | TuningAdviceVerdict::Risky => format!(
            "{profile_label} : prochain checkpoint +{recommended_next_level} (+{next_step_exp} EXP · +{next_step_tuners} Tuners ; si recyclé maintenant : perte nette {net_exp_loss_if_recycled_now} EXP · {net_tuners_loss_if_recycled_now} Tuners)."
        ),
    };

    let (
        stock_quantity,
        stock_beat_target_probability_pct,
        expected_echoes_needed_to_beat_target,
        stock_verdict,
    ) = compute_stock_beat_target_metrics(beat_target_rv_probability_pct, input.stock_quantity);

    Ok(EchoTuningAdvice {
        unlocked_slots: unlocked as u8,
        remaining_slots: remaining as u8,
        current_roll_value,
        expected_final_roll_value,
        double_crit_probability_pct,
        at_least_one_crit_probability_pct,
        hit_3_plus_desired_probability_pct,
        beat_target_rv_probability_pct,
        remaining_tuners,
        remaining_echo_exp,
        remaining_premium_tubes,
        verdict,
        rationale,
        strategy,
        recommended_next_level,
        next_step_exp,
        next_step_tuners,
        invested_echo_exp,
        invested_tuners,
        net_exp_loss_if_recycled_now,
        net_tuners_loss_if_recycled_now,
        strategy_note,
        stock_quantity,
        stock_beat_target_probability_pct,
        expected_echoes_needed_to_beat_target,
        stock_verdict,
    })
}

/// High-level inventory triage verdict for an Echo piece (Data Merge / Keep / Upgrade Advisor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EchoTriageVerdict {
    /// Excellente pièce — à garder / équiper.
    Keep,
    /// Pas encore +25 — bon socle main stat + set, à monter/tester.
    UpgradeCandidate,
    /// Pièce correcte / 2p flex / utile en dépannage.
    Situational,
    /// Recyclable au Data Merge (main stat incompatible avec le set Sonata ou +25 faible sans Crit).
    Discard,
}

impl EchoTriageVerdict {
    const fn sort_priority(self) -> u8 {
        match self {
            Self::Keep => 0,
            Self::UpgradeCandidate => 1,
            Self::Situational => 2,
            Self::Discard => 3,
        }
    }
}

/// Lightweight Resonator profile consumed by [`triage_echo_inventory`] so `wuwa-domain` stays pure
/// with zero dependency on `wuwa-data`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EchoResonatorProfile {
    /// Stable unique Resonator ID (e.g., `"phrolova"`).
    pub id: String,
    /// Display name (e.g., `"Phrolova"`).
    pub name: String,
    /// Resonator's elemental attribute.
    pub element: Element,
    /// Primary stat scaling this Resonator's kit (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Primary damage classification of this Resonator's main damage profile.
    pub primary_damage_kind: DamageKind,
    /// Whether this Resonator plays a Support / Healer role.
    pub is_support: bool,
    /// Preferred Sonata set display names (primary + optional secondary).
    pub preferred_sonata_names: Vec<String>,
    /// Priority substat kinds recommended for this Resonator.
    pub preferred_substats: Vec<SubstatKind>,
}

/// Per-Resonator compatibility score for a single Echo piece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoResonatorFit {
    /// Stable Resonator ID.
    pub resonator_id: String,
    /// Resonator display name.
    pub resonator_name: String,
    /// Compatibility score in `0.0..=100.0`.
    pub fit_score: f64,
    /// Concise French tag summarizing why this Resonator matches.
    pub reason: String,
}

/// Smart triage evaluation for a single Echo in the player's inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoTriageItem {
    /// Unique Echo inventory identifier.
    pub echo_id: String,
    /// Echo species display name.
    pub echo_name: String,
    /// Recommended inventory action (`Keep`, `UpgradeCandidate`, `Situational`, `Discard`).
    pub verdict: EchoTriageVerdict,
    /// Overall Echo quality score in `0.0..=100.0`.
    pub quality_score: f64,
    /// Whether the Echo's main stat is coherent with its Sonata set.
    pub main_stat_matches_sonata: bool,
    /// Whether the Echo has both `CritRate` and `CritDmg` substats unlocked.
    pub has_double_crit: bool,
    /// Up to top 3 matching Resonators sorted descending by `fit_score`.
    pub top_fits: Vec<EchoResonatorFit>,
    /// Concise French explanation of the Keep/Upgrade/Situational/Discard verdict.
    pub reason: String,
}

/// Aggregated smart triage report across the player's Echo inventory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoTriageSummary {
    /// Total number of Echoes evaluated.
    pub total_evaluated: usize,
    /// Number of Echoes marked [`EchoTriageVerdict::Keep`].
    pub keep_count: usize,
    /// Number of Echoes marked [`EchoTriageVerdict::UpgradeCandidate`].
    pub upgrade_count: usize,
    /// Number of Echoes marked [`EchoTriageVerdict::Situational`].
    pub situational_count: usize,
    /// Number of Echoes marked [`EchoTriageVerdict::Discard`].
    pub discard_count: usize,
    /// Evaluated Echo items sorted by `(verdict_priority, -quality_score, echo_name)`.
    pub items: Vec<EchoTriageItem>,
}

fn round_one_decimal(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    ((value.clamp(0.0, 100.0)) * 10.0).round() / 10.0
}

fn element_label(element: Element) -> &'static str {
    match element {
        Element::Glacio => "Glacio",
        Element::Fusion => "Fusion",
        Element::Electro => "Electro",
        Element::Aero => "Aero",
        Element::Spectro => "Spectro",
        Element::Havoc => "Havoc",
    }
}

fn lookup_sonata_element(
    sonata_elements: &HashMap<String, Option<Element>>,
    sonata_name: &str,
) -> Option<Element> {
    let trimmed = sonata_name.trim();
    if let Some(&el) = sonata_elements.get(trimmed) {
        return el;
    }
    sonata_elements
        .iter()
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(trimmed))
        .and_then(|(_, &el)| el)
}

fn is_healing_sonata(sonata_name: &str) -> bool {
    let trimmed = sonata_name.trim();
    trimmed.eq_ignore_ascii_case("Rejuvenating Glow")
        || trimmed.eq_ignore_ascii_case("Halo of Starry Radiance")
}

fn is_universal_2p_sonata(sonata_name: &str) -> bool {
    let trimmed = sonata_name.trim();
    trimmed.eq_ignore_ascii_case("Moonlit Clouds")
        || trimmed.eq_ignore_ascii_case("Empyrean Anthem")
        || trimmed.eq_ignore_ascii_case("Tidebreaking Courage")
}

fn profile_prefers_sonata(profile: &EchoResonatorProfile, sonata_name: &str) -> bool {
    let trimmed = sonata_name.trim();
    profile
        .preferred_sonata_names
        .iter()
        .any(|preferred| preferred.trim().eq_ignore_ascii_case(trimmed))
}

const fn scaling_substat_pct(stat: ScalingStat) -> SubstatKind {
    match stat {
        ScalingStat::Atk => SubstatKind::AtkPct,
        ScalingStat::Hp => SubstatKind::HpPct,
        ScalingStat::Def => SubstatKind::DefPct,
    }
}

const fn scaling_substat_flat(stat: ScalingStat) -> SubstatKind {
    match stat {
        ScalingStat::Atk => SubstatKind::FlatAtk,
        ScalingStat::Hp => SubstatKind::FlatHp,
        ScalingStat::Def => SubstatKind::FlatDef,
    }
}

const fn scaling_main_stat(stat: ScalingStat) -> MainStatKind {
    match stat {
        ScalingStat::Atk => MainStatKind::AtkPct,
        ScalingStat::Hp => MainStatKind::HpPct,
        ScalingStat::Def => MainStatKind::DefPct,
    }
}

const fn damage_kind_substat(kind: DamageKind) -> Option<SubstatKind> {
    match kind {
        DamageKind::Basic => Some(SubstatKind::BasicDmgPct),
        DamageKind::Heavy => Some(SubstatKind::HeavyDmgPct),
        DamageKind::Skill => Some(SubstatKind::SkillDmgPct),
        DamageKind::Liberation => Some(SubstatKind::LiberationDmgPct),
        DamageKind::Intro | DamageKind::Outro | DamageKind::Echo | DamageKind::Coordinated => None,
    }
}

fn check_main_stat_sonata_coherence(
    echo: &Echo,
    resonators: &[EchoResonatorProfile],
    sonata_element: Option<Element>,
) -> (bool, Option<String>) {
    match echo.main_stat_kind {
        MainStatKind::ElementalDmg(el) => {
            if let Some(set_el) = sonata_element {
                if set_el != el {
                    return (
                        false,
                        Some(format!(
                            "Main stat {} DMG incompatible avec le set {} ({})",
                            element_label(el),
                            element_label(set_el),
                            echo.sonata_set
                        )),
                    );
                }
            }
            if echo.cost == EchoCost::Cost4 || echo.cost == EchoCost::Cost1 {
                return (
                    false,
                    Some(format!(
                        "Main stat {} DMG inhabituelle pour un Cost {}",
                        element_label(el),
                        echo.cost.cost_value()
                    )),
                );
            }
        }
        MainStatKind::HealingBonus => {
            if !is_healing_sonata(&echo.sonata_set) {
                return (
                    false,
                    Some(format!(
                        "Bonus Soin incompatible avec le set offensif {}",
                        echo.sonata_set
                    )),
                );
            }
        }
        MainStatKind::DefPct => {
            if !resonators.is_empty()
                && !resonators.iter().any(|r| {
                    r.scaling_stat == ScalingStat::Def
                        && profile_prefers_sonata(r, &echo.sonata_set)
                })
            {
                return (
                    false,
                    Some(format!(
                        "Main stat DEF% (Cost {}) sans Résonateur DEF compatible sur {}",
                        echo.cost.cost_value(),
                        echo.sonata_set
                    )),
                );
            }
        }
        MainStatKind::HpPct => {
            let has_hp_user = resonators.iter().any(|r| {
                r.scaling_stat == ScalingStat::Hp && profile_prefers_sonata(r, &echo.sonata_set)
            });
            if !resonators.is_empty() && !has_hp_user && !is_healing_sonata(&echo.sonata_set) {
                return (
                    false,
                    Some(format!(
                        "Main stat HP% (Cost {}) sans Résonateur HP compatible sur {}",
                        echo.cost.cost_value(),
                        echo.sonata_set
                    )),
                );
            }
        }
        MainStatKind::CritRate
        | MainStatKind::CritDmg
        | MainStatKind::AtkPct
        | MainStatKind::EnergyRegen => {}
    }

    (true, None)
}

struct ResonatorFitEvaluation<'a> {
    profile: &'a EchoResonatorProfile,
    fit: EchoResonatorFit,
    sonata_score: f64,
    main_stat_score: f64,
}

fn score_echo_for_resonator<'a>(
    echo: &Echo,
    profile: &'a EchoResonatorProfile,
    sonata_element: Option<Element>,
    has_cr: bool,
    has_cd: bool,
) -> Option<ResonatorFitEvaluation<'a>> {
    // Hard element mismatch on Cost-3 Elemental DMG main stat.
    if let MainStatKind::ElementalDmg(el) = echo.main_stat_kind {
        if el != profile.element {
            return None;
        }
    }

    let is_preferred_sonata = profile_prefers_sonata(profile, &echo.sonata_set);

    // Hard element mismatch on elemental Sonata set (unless explicitly preferred).
    if let Some(set_el) = sonata_element {
        if set_el != profile.element && !is_preferred_sonata {
            return None;
        }
    }

    // 1. Sonata match (0..=35).
    let (sonata_score, sonata_tag) = if is_preferred_sonata {
        (35.0, Some("Set BiS"))
    } else if let Some(set_el) = sonata_element {
        if set_el == profile.element {
            (18.0, Some("Set 2p élément"))
        } else {
            (0.0, None)
        }
    } else if is_healing_sonata(&echo.sonata_set) {
        if profile.is_support {
            (15.0, Some("Set Support"))
        } else {
            (0.0, None)
        }
    } else if is_universal_2p_sonata(&echo.sonata_set) {
        (10.0, Some("Set 2p flex"))
    } else {
        (5.0, None)
    };

    if sonata_score <= 0.0 {
        return None;
    }

    // 2. Main stat match (0..=30).
    let expected_scaling_main = scaling_main_stat(profile.scaling_stat);
    let prefers_cr = profile.preferred_substats.contains(&SubstatKind::CritRate);
    let prefers_cd = profile.preferred_substats.contains(&SubstatKind::CritDmg);
    let er_is_top_priority = profile.preferred_substats.first() == Some(&SubstatKind::EnergyRegen);
    let prefers_er = profile
        .preferred_substats
        .contains(&SubstatKind::EnergyRegen);

    let main_stat_score: f64 = match echo.cost {
        EchoCost::Cost4 => {
            if profile.is_support {
                match echo.main_stat_kind {
                    MainStatKind::HealingBonus => 30.0,
                    MainStatKind::CritDmg if prefers_cd => 28.0,
                    MainStatKind::CritRate if prefers_cr => 28.0,
                    kind if kind == expected_scaling_main => 26.0,
                    MainStatKind::CritRate | MainStatKind::CritDmg => 14.0,
                    _ => 0.0,
                }
            } else {
                match echo.main_stat_kind {
                    MainStatKind::CritRate | MainStatKind::CritDmg => 30.0,
                    kind if kind == expected_scaling_main => 15.0,
                    _ => 0.0,
                }
            }
        }
        EchoCost::Cost3 => {
            if profile.is_support {
                match echo.main_stat_kind {
                    MainStatKind::EnergyRegen => 30.0,
                    kind if kind == expected_scaling_main => 24.0,
                    MainStatKind::ElementalDmg(el) if el == profile.element => 18.0,
                    _ => 0.0,
                }
            } else {
                match echo.main_stat_kind {
                    MainStatKind::ElementalDmg(el) if el == profile.element => 30.0,
                    MainStatKind::EnergyRegen if er_is_top_priority => 30.0,
                    kind if kind == expected_scaling_main => 24.0,
                    MainStatKind::EnergyRegen if prefers_er => 20.0,
                    MainStatKind::EnergyRegen => 8.0,
                    _ => 0.0,
                }
            }
        }
        EchoCost::Cost1 => {
            if echo.main_stat_kind == expected_scaling_main {
                30.0
            } else {
                0.0
            }
        }
    };

    if main_stat_score <= 0.0 {
        return None;
    }

    // 3. Substat quality (0..=35).
    let scaling_pct = scaling_substat_pct(profile.scaling_stat);
    let scaling_flat = scaling_substat_flat(profile.scaling_stat);
    let dmg_kind_sub = damage_kind_substat(profile.primary_damage_kind);
    let has_double_crit = has_cr && has_cd;
    let has_er = echo
        .substats
        .iter()
        .any(|roll| roll.kind == SubstatKind::EnergyRegen);
    let has_scaling_pct = echo.substats.iter().any(|roll| roll.kind == scaling_pct);

    let mut weighted_sum = 0.0_f64;
    let mut matched_preferred_count = 0usize;

    for roll in &echo.substats {
        let in_preferred = profile.preferred_substats.contains(&roll.kind);
        let weight = if profile.is_support {
            if roll.kind == SubstatKind::EnergyRegen {
                1.40
            } else if roll.kind == scaling_pct {
                1.20
            } else if in_preferred {
                1.00
            } else if roll.kind == scaling_flat {
                0.40
            } else if Some(roll.kind) == dmg_kind_sub {
                0.45
            } else {
                0.0
            }
        } else if roll.kind == SubstatKind::CritRate || roll.kind == SubstatKind::CritDmg {
            1.35
        } else if roll.kind == SubstatKind::EnergyRegen && er_is_top_priority {
            1.30
        } else if roll.kind == scaling_pct || Some(roll.kind) == dmg_kind_sub {
            1.00
        } else if roll.kind == SubstatKind::EnergyRegen && prefers_er {
            0.95
        } else if in_preferred {
            0.85
        } else if roll.kind == scaling_flat {
            0.35
        } else {
            0.0
        };

        if weight > 0.0 {
            if weight >= 0.85 {
                matched_preferred_count += 1;
            }
            weighted_sum += weight * (0.45 + 0.55 * roll.roll_quality());
        }
    }

    let mut substat_score = (weighted_sum / 3.6).clamp(0.0, 1.0) * 28.0;
    if !profile.is_support && has_double_crit {
        substat_score += 7.0;
    } else if profile.is_support {
        if has_er {
            substat_score += 4.0;
        }
        if has_scaling_pct {
            substat_score += 3.0;
        }
    }
    substat_score = substat_score.clamp(0.0, 35.0);

    let fit_score = round_one_decimal((sonata_score + main_stat_score + substat_score).min(100.0));
    if fit_score < 30.0 {
        return None;
    }

    let mut tags: Vec<String> = Vec::with_capacity(3);
    if let Some(tag) = sonata_tag {
        tags.push(tag.to_string());
    }
    if main_stat_score >= 28.0 {
        tags.push("Main Stat idéale".to_string());
    } else if main_stat_score >= 15.0 {
        tags.push("Main Stat viable".to_string());
    }
    if !profile.is_support && has_double_crit {
        tags.push("Double Crit".to_string());
    } else if profile.is_support && has_er && has_scaling_pct {
        tags.push("ER + Stat clé".to_string());
    } else if !profile.is_support && (has_cr || has_cd) {
        tags.push("1 Crit".to_string());
    } else if profile.is_support && has_er {
        tags.push("Energy Regen".to_string());
    } else if matched_preferred_count >= 2 {
        tags.push(format!("{matched_preferred_count} substats utiles"));
    }

    let reason = if tags.is_empty() {
        "Compatibilité partielle".to_string()
    } else {
        tags.join(" + ")
    };

    Some(ResonatorFitEvaluation {
        profile,
        fit: EchoResonatorFit {
            resonator_id: profile.id.clone(),
            resonator_name: profile.name.clone(),
            fit_score,
            reason,
        },
        sonata_score,
        main_stat_score,
    })
}

fn compute_completed_quality_score(
    echo: &Echo,
    best_profile: Option<&EchoResonatorProfile>,
    sonata_score: f64,
    main_stat_score: f64,
    has_cr: bool,
    has_cd: bool,
) -> f64 {
    let has_double_crit = has_cr && has_cd;
    let is_support = best_profile.is_some_and(|p| p.is_support);
    let base_ratio = ((sonata_score + main_stat_score) / 65.0).clamp(0.0, 1.0);

    if is_support {
        let Some(profile) = best_profile else {
            return round_one_decimal(base_ratio * 30.0);
        };
        let base_score = base_ratio * 30.0;
        let scaling_pct = scaling_substat_pct(profile.scaling_stat);
        let scaling_flat = scaling_substat_flat(profile.scaling_stat);

        let er_score = echo
            .substats
            .iter()
            .find(|r| r.kind == SubstatKind::EnergyRegen)
            .map_or(0.0, |r| 24.0 + 11.0 * r.roll_quality());
        let scaling_score = echo
            .substats
            .iter()
            .find(|r| r.kind == scaling_pct)
            .map_or(0.0, |r| 16.0 + 9.0 * r.roll_quality());
        let other_score: f64 = echo
            .substats
            .iter()
            .filter(|r| r.kind != SubstatKind::EnergyRegen && r.kind != scaling_pct)
            .map(|r| {
                if profile.preferred_substats.contains(&r.kind) {
                    6.0 + 5.0 * r.roll_quality()
                } else if r.kind == scaling_flat {
                    2.5 + 2.0 * r.roll_quality()
                } else {
                    0.0
                }
            })
            .sum::<f64>()
            .min(20.0);

        let substat_total = (er_score + scaling_score + other_score).min(70.0);
        return round_one_decimal(base_score + substat_total);
    }

    let base_score = if best_profile.is_some() {
        base_ratio * 25.0
    } else {
        15.0
    };

    let cr_quality = echo
        .substats
        .iter()
        .find(|r| r.kind == SubstatKind::CritRate)
        .map(SubstatRoll::roll_quality);
    let cd_quality = echo
        .substats
        .iter()
        .find(|r| r.kind == SubstatKind::CritDmg)
        .map(SubstatRoll::roll_quality);

    let crit_score = match (cr_quality, cd_quality) {
        (Some(q_cr), Some(q_cd)) => 28.0 + 17.0 * ((q_cr + q_cd) * 0.5),
        (Some(q), None) | (None, Some(q)) => 12.0 + 8.0 * q,
        (None, None) => 0.0,
    };

    let other_score: f64 = echo
        .substats
        .iter()
        .filter(|r| r.kind != SubstatKind::CritRate && r.kind != SubstatKind::CritDmg)
        .map(|r| {
            if let Some(profile) = best_profile {
                let scaling_pct = scaling_substat_pct(profile.scaling_stat);
                let scaling_flat = scaling_substat_flat(profile.scaling_stat);
                let dmg_kind_sub = damage_kind_substat(profile.primary_damage_kind);
                if r.kind == scaling_pct || Some(r.kind) == dmg_kind_sub {
                    6.5 + 4.5 * r.roll_quality()
                } else if profile.preferred_substats.contains(&r.kind) {
                    5.5 + 4.0 * r.roll_quality()
                } else if r.kind == scaling_flat {
                    2.0 + 1.5 * r.roll_quality()
                } else {
                    0.0
                }
            } else if matches!(
                r.kind,
                SubstatKind::AtkPct
                    | SubstatKind::EnergyRegen
                    | SubstatKind::BasicDmgPct
                    | SubstatKind::HeavyDmgPct
                    | SubstatKind::SkillDmgPct
                    | SubstatKind::LiberationDmgPct
            ) {
                5.5 + 4.0 * r.roll_quality()
            } else {
                0.0
            }
        })
        .sum::<f64>()
        .min(30.0);

    let mut total = base_score + crit_score + other_score;
    // A +25 DPS piece with 0 Crit rolls cannot cross the Keep threshold unless it is an extreme outlier,
    // and with weak/dead substats remains below 45 (Discard).
    if !has_double_crit && !has_cr && !has_cd {
        total = total.min(44.0);
    }
    round_one_decimal(total)
}

fn triage_single_echo(
    echo: &Echo,
    resonators: &[EchoResonatorProfile],
    sonata_elements: &HashMap<String, Option<Element>>,
) -> EchoTriageItem {
    let sonata_element = lookup_sonata_element(sonata_elements, &echo.sonata_set);
    let (main_stat_matches_sonata, mismatch_reason) =
        check_main_stat_sonata_coherence(echo, resonators, sonata_element);

    let is_locked = echo
        .locked_by_resonator
        .as_deref()
        .is_some_and(|owner| !owner.trim().is_empty());
    let has_cr = echo
        .substats
        .iter()
        .any(|roll| roll.kind == SubstatKind::CritRate);
    let has_cd = echo
        .substats
        .iter()
        .any(|roll| roll.kind == SubstatKind::CritDmg);
    let has_double_crit = has_cr && has_cd;
    let is_maxed = echo.substats.len() >= MAX_ECHO_SUBSTATS;

    let mut evaluations: Vec<ResonatorFitEvaluation<'_>> = resonators
        .iter()
        .filter_map(|profile| {
            score_echo_for_resonator(echo, profile, sonata_element, has_cr, has_cd)
        })
        .collect();

    evaluations.sort_by(|a, b| {
        b.fit
            .fit_score
            .total_cmp(&a.fit.fit_score)
            .then_with(|| a.fit.resonator_name.cmp(&b.fit.resonator_name))
            .then_with(|| a.fit.resonator_id.cmp(&b.fit.resonator_id))
    });

    let best_eval = evaluations.first();
    let best_profile = best_eval.map(|eval| eval.profile);
    let best_fit_score = best_eval.map_or(0.0, |eval| eval.fit.fit_score);
    let best_sonata_score = best_eval.map_or(0.0, |eval| eval.sonata_score);
    let best_main_stat_score = best_eval.map_or(0.0, |eval| eval.main_stat_score);
    let best_is_support = best_profile.is_some_and(|profile| profile.is_support);

    let top_fits: Vec<EchoResonatorFit> = evaluations
        .iter()
        .take(3)
        .map(|eval| eval.fit.clone())
        .collect();

    let (verdict, quality_score, reason) = if !main_stat_matches_sonata {
        let base_msg = mismatch_reason
            .unwrap_or_else(|| format!("Main stat incompatible avec le set {}", echo.sonata_set));
        let score = round_one_decimal((best_fit_score * 0.25).clamp(0.0, 20.0));
        if is_locked {
            (
                EchoTriageVerdict::Situational,
                score,
                format!("{base_msg} (verrouillé sur un Résonateur — vérifier avant de recycler)."),
            )
        } else {
            (
                EchoTriageVerdict::Discard,
                score,
                format!("{base_msg} — recyclable au Data Merge."),
            )
        }
    } else if is_maxed {
        let score = compute_completed_quality_score(
            echo,
            best_profile,
            best_sonata_score,
            best_main_stat_score,
            has_cr,
            has_cd,
        );
        if has_double_crit || score >= 70.0 {
            let reason = if has_double_crit {
                format!("+25 Double Crit solide ({score:.0}/100) — à garder / équiper.")
            } else if best_is_support {
                format!("+25 excellent pour Support ({score:.0}/100, ER / stat clé) — à garder.")
            } else {
                format!("+25 haute qualité ({score:.0}/100) — à garder.")
            };
            (EchoTriageVerdict::Keep, score, reason)
        } else if score >= 45.0 {
            let crit_count = usize::from(has_cr) + usize::from(has_cd);
            let reason = if best_is_support {
                format!("+25 correct pour Support ({score:.0}/100) — utile en dépannage.")
            } else {
                format!(
                    "+25 correct ({crit_count}/2 Crit, {score:.0}/100) — utile en 2p flex ou dépannage."
                )
            };
            (EchoTriageVerdict::Situational, score, reason)
        } else if is_locked {
            (
                EchoTriageVerdict::Situational,
                score,
                format!(
                    "+25 faible ({score:.0}/100) mais verrouillé sur un Résonateur — à remplacer dès que possible."
                ),
            )
        } else {
            let reason = if best_is_support {
                format!(
                    "+25 faible sans ER/stats clés ({score:.0}/100) — recyclable au Data Merge."
                )
            } else {
                format!("+25 faible sans Crit ({score:.0}/100) — recyclable au Data Merge.")
            };
            (EchoTriageVerdict::Discard, score, reason)
        }
    } else {
        // Partially tuned Echo (+0..+20, < 5 substats).
        let level = echo.substats.len() * 5;
        let remaining = MAX_ECHO_SUBSTATS.saturating_sub(echo.substats.len());
        let desired_substats = best_profile
            .map(|profile| profile.preferred_substats.clone())
            .unwrap_or_default();

        let tuning_advice = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: echo.substats.clone(),
            desired_substats,
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            stock_quantity: echo.quantity.max(1),
        })
        .ok();
        let tuning_verdict = tuning_advice.as_ref().map(|advice| advice.verdict);
        let double_crit_pct = tuning_advice
            .as_ref()
            .map_or(0.0, |advice| advice.double_crit_probability_pct);

        let is_pure_support = best_profile.is_some_and(|profile| {
            profile.is_support && !profile.preferred_substats.contains(&SubstatKind::CritRate)
        });

        if is_pure_support {
            let scaling_pct =
                best_profile.map_or(SubstatKind::HpPct, |p| scaling_substat_pct(p.scaling_stat));
            let has_er = echo
                .substats
                .iter()
                .any(|r| r.kind == SubstatKind::EnergyRegen);
            let has_scaling_pct = echo.substats.iter().any(|r| r.kind == scaling_pct);
            let support_is_trash = remaining <= 1 && !has_er && !has_scaling_pct;

            if best_fit_score >= 55.0 && !support_is_trash {
                let score = round_one_decimal(
                    (best_fit_score + if has_er && has_scaling_pct { 10.0 } else { 0.0 }).min(95.0),
                );
                let reason = if has_er && has_scaling_pct {
                    format!("+{level} Support déjà ER + stat clé — terminer jusqu'à +25.")
                } else {
                    format!(
                        "+{level} bon socle Support (set + main stat) — à monter/tester ({remaining} slot(s) restant(s))."
                    )
                };
                (EchoTriageVerdict::UpgradeCandidate, score, reason)
            } else if support_is_trash {
                let score = round_one_decimal((best_fit_score * 0.5).clamp(0.0, 35.0));
                if is_locked {
                    (
                        EchoTriageVerdict::Situational,
                        score,
                        format!(
                            "+{level} sans ER ni stat clé mais verrouillé — envisager de recycler."
                        ),
                    )
                } else {
                    (
                        EchoTriageVerdict::Discard,
                        score,
                        format!(
                            "+{level} sans ER ni stat clé avec {remaining} slot restant — recyclable au Data Merge."
                        ),
                    )
                }
            } else {
                let score = round_one_decimal(best_fit_score.clamp(0.0, 65.0));
                (
                    EchoTriageVerdict::Situational,
                    score,
                    format!(
                        "+{level} Support correct en dépannage ({remaining} slot(s) restant(s))."
                    ),
                )
            }
        } else if best_fit_score >= 55.0 && tuning_verdict != Some(TuningAdviceVerdict::Trash) {
            let bonus = if has_double_crit {
                12.0
            } else if has_cr || has_cd {
                5.0
            } else {
                0.0
            };
            let score = round_one_decimal((best_fit_score + bonus).min(95.0));
            let reason = if has_double_crit {
                format!(
                    "+{level} déjà Double Crit ({remaining} slot(s) restant(s)) — terminer jusqu'à +25 !"
                )
            } else {
                format!(
                    "+{level} bon socle set + main stat ({double_crit_pct:.1}% Double Crit) — à monter/tester."
                )
            };
            (EchoTriageVerdict::UpgradeCandidate, score, reason)
        } else if tuning_verdict == Some(TuningAdviceVerdict::Trash) {
            let score = round_one_decimal((best_fit_score * 0.5).clamp(0.0, 38.0));
            if is_locked {
                (
                    EchoTriageVerdict::Situational,
                    score,
                    format!(
                        "+{level} faibles chances de Double Crit ({double_crit_pct:.1}%) mais verrouillé — éviter d'investir davantage."
                    ),
                )
            } else {
                (
                    EchoTriageVerdict::Discard,
                    score,
                    format!(
                        "+{level} faibles chances de Double Crit ({double_crit_pct:.1}%) — recycler au Data Merge pour économiser vos Tuners."
                    ),
                )
            }
        } else {
            let score = round_one_decimal(best_fit_score.clamp(0.0, 65.0));
            (
                EchoTriageVerdict::Situational,
                score,
                format!(
                    "+{level} pièce correcte / 2p flex ({remaining} slot(s) restant(s)) — à garder en dépannage."
                ),
            )
        }
    };

    EchoTriageItem {
        echo_id: echo.id.clone(),
        echo_name: echo.name.clone(),
        verdict,
        quality_score,
        main_stat_matches_sonata,
        has_double_crit,
        top_fits,
        reason,
    }
}

/// Evaluates an entire Echo inventory for Data Merge / Keep / Upgrade triage and ranks top
/// matching Resonators (up to 3 per Echo) across the provided Resonator profiles and Sonata set
/// element mappings.
#[must_use]
pub fn triage_echo_inventory(
    echoes: &[Echo],
    resonators: &[EchoResonatorProfile],
    sonata_elements: &HashMap<String, Option<Element>>,
) -> EchoTriageSummary {
    let mut items: Vec<EchoTriageItem> = echoes
        .iter()
        .map(|echo| triage_single_echo(echo, resonators, sonata_elements))
        .collect();

    items.sort_by(|a, b| {
        a.verdict
            .sort_priority()
            .cmp(&b.verdict.sort_priority())
            .then_with(|| b.quality_score.total_cmp(&a.quality_score))
            .then_with(|| a.echo_name.cmp(&b.echo_name))
            .then_with(|| a.echo_id.cmp(&b.echo_id))
    });

    let mut keep_count = 0usize;
    let mut upgrade_count = 0usize;
    let mut situational_count = 0usize;
    let mut discard_count = 0usize;

    for item in &items {
        match item.verdict {
            EchoTriageVerdict::Keep => keep_count += 1,
            EchoTriageVerdict::UpgradeCandidate => upgrade_count += 1,
            EchoTriageVerdict::Situational => situational_count += 1,
            EchoTriageVerdict::Discard => discard_count += 1,
        }
    }

    EchoTriageSummary {
        total_evaluated: items.len(),
        keep_count,
        upgrade_count,
        situational_count,
        discard_count,
        items,
    }
}

/// Primary farming source for obtaining `+0` Echoes of a given Sonata set or Cost tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoFarmSource {
    /// 2.5–3.8 Nightmare Nest daily wave farm (0 WP, ~2 min/day, abundant `+0` Echoes).
    NightmareNest,
    /// Infinite 0-WP Overlord / Calamity / Nightmare boss loop (all Cost-4 Echoes & 1-piece sets).
    NightmareBoss,
    /// 1.x–2.4 Tacet Field or Thousand Gateways domain farm (60 WP / run).
    TacetFieldOrGateways,
    /// Targeted 0-WP overworld mob farming route.
    OverworldRoute,
}

impl EchoFarmSource {
    /// Parses a canonical `snake_case` farm source string from `sonata_sets.json`.
    #[must_use]
    pub fn from_str_key(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nightmare_nest" => Some(Self::NightmareNest),
            "nightmare_boss" => Some(Self::NightmareBoss),
            "tacet_field_or_gateways" => Some(Self::TacetFieldOrGateways),
            "overworld_route" => Some(Self::OverworldRoute),
            _ => None,
        }
    }
}

/// Relative difficulty of acquiring a matching `+0` Echo (right Sonata + right Main Stat).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoFarmDifficulty {
    /// 0-WP Nightmare Boss or Nightmare Nest (~0.9–1.8 min per matching `+0`).
    VeryEasy,
    /// Common Cost-1 or non-elemental Cost-3 Tacet Field drops (~1.5 min / ~22 WP per matching `+0`).
    Easy,
    /// Moderate overworld route or mid-rarity drops (~3.0 min per matching `+0`).
    Moderate,
    /// Rare legacy Cost-3 Elemental DMG% or long overworld routes (~3.5–6.0 min / ~45 WP per matching `+0`).
    Hard,
}

/// Echo leveling & tuning cutoff strategy evaluated by the exact 5-cutoff Markov DP simulator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoUpgradePolicy {
    /// Automatically selects the optimal concrete policy per slot based on farm difficulty & stock.
    #[default]
    Auto,
    /// Cut at `+5` without an early hit (minimal EXP/Tuners, highest `+0` Echo consumption).
    UltraEcoPlus5,
    /// Cut at `+10` without an early Crit / useful hit (strong EXP/Tuner savings for Boss/Nest).
    EcoPlus10,
    /// Keep `+10` if Crit or useful substat, then cut at `+15` without Crit (balanced default).
    BalancedPlus15,
    /// Push through `+20` and only prune mathematically impossible states (best for rare Cost-3 Elemental).
    FastPlus20,
    /// Never stop early — roll every `+0` Echo straight to `+25` (minimum `+0` pieces, highest EXP/Tuner cost).
    RushPlus25,
}

impl EchoUpgradePolicy {
    /// The 5 concrete (non-`Auto`) cutoff policies in ascending resource-intensity order.
    pub const CONCRETE_POLICIES: [Self; 5] = [
        Self::UltraEcoPlus5,
        Self::EcoPlus10,
        Self::BalancedPlus15,
        Self::FastPlus20,
        Self::RushPlus25,
    ];

    /// Concise French display label for UI tables and badges.
    #[must_use]
    pub const fn label_fr(self) -> &'static str {
        match self {
            Self::Auto => "Auto (adaptatif)",
            Self::UltraEcoPlus5 => "Ultra-Éco (+5)",
            Self::EcoPlus10 => "Éco (+10)",
            Self::BalancedPlus15 => "Équilibré (+15)",
            Self::FastPlus20 => "Rapide (+20)",
            Self::RushPlus25 => "Rush (+25)",
        }
    }

    /// Short cutoff level label (`"Auto"`, `"+5"`, `"+10"`, `"+15"`, `"+20"`, `"+25"`).
    #[must_use]
    pub const fn cutoff_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::UltraEcoPlus5 => "+5",
            Self::EcoPlus10 => "+10",
            Self::BalancedPlus15 => "+15",
            Self::FastPlus20 => "+20",
            Self::RushPlus25 => "+25",
        }
    }

    /// Concise French stopping rule describing when to recycle an Echo under this policy & goal.
    #[must_use]
    pub const fn tuning_rule_fr(self, goal: EchoUpgradeGoal) -> &'static str {
        match (self, goal) {
            (Self::Auto, _) => {
                "Sélection automatique selon la source de farm (Boss/Nid/Tacet) et votre stock EXP/Tuners."
            }
            (Self::UltraEcoPlus5, EchoUpgradeGoal::DoubleCrit) => {
                "+5 : garder uniquement si Crit (sinon recycler). +15 : garder si ≥1 Crit. Couper si objectif impossible."
            }
            (Self::UltraEcoPlus5, EchoUpgradeGoal::DoubleCritPlusOne) => {
                "+5 : garder uniquement si Crit (sinon recycler). +15 : garder si ≥1 Crit et objectif atteignable."
            }
            (Self::UltraEcoPlus5, EchoUpgradeGoal::ThreeUseful) => {
                "+5 : garder uniquement si substat utile (sinon recycler). +15 : garder si ≥2 substats utiles."
            }
            (Self::EcoPlus10, EchoUpgradeGoal::DoubleCrit) => {
                "+10 : garder uniquement si ≥1 Crit (sinon recycler). +15 : continuer tant que le Double Crit reste atteignable."
            }
            (Self::EcoPlus10, EchoUpgradeGoal::DoubleCritPlusOne) => {
                "+10 : garder uniquement si ≥1 Crit (sinon recycler). +15 : continuer si ≥1 Crit et objectif atteignable."
            }
            (Self::EcoPlus10, EchoUpgradeGoal::ThreeUseful) => {
                "+10 : garder si ≥1 substat utile (sinon recycler). +15 : garder si ≥2 substats utiles."
            }
            (Self::BalancedPlus15, EchoUpgradeGoal::DoubleCrit | EchoUpgradeGoal::DoubleCritPlusOne) => {
                "+10 : garder si Crit ou substat utile. +15 : couper si 0 Crit. Toujours couper si objectif impossible."
            }
            (Self::BalancedPlus15, EchoUpgradeGoal::ThreeUseful) => {
                "+10 : garder si ≥1 substat utile (sinon recycler). +15/+20 : continuer tant que ≥3 utiles reste atteignable."
            }
            (Self::FastPlus20, EchoUpgradeGoal::DoubleCrit) => {
                "Pousser jusqu'à +20/+25 : recycler uniquement à +20 si 0 Crit (Double Crit mathématiquement impossible)."
            }
            (Self::FastPlus20, EchoUpgradeGoal::DoubleCritPlusOne) => {
                "Pousser jusqu'à +20/+25 : recycler uniquement quand Double Crit + 1 utile devient mathématiquement impossible."
            }
            (Self::FastPlus20, EchoUpgradeGoal::ThreeUseful) => {
                "Pousser jusqu'à +20/+25 : recycler uniquement quand atteindre 3 substats utiles devient impossible."
            }
            (Self::RushPlus25, _) => {
                "Monter chaque pièce +0 directement jusqu'à +25 sans jamais couper avant la fin."
            }
        }
    }
}

/// Substat completion goal evaluated by [`compare_echo_upgrade_strategies`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoUpgradeGoal {
    /// Both `CritRate` and `CritDmg` unlocked among the 5 substats.
    #[default]
    DoubleCrit,
    /// Both `CritRate` and `CritDmg` plus at least 1 other desired substat.
    DoubleCritPlusOne,
    /// At least 3 desired substats unlocked (ideal for Healers / Supports such as Shorekeeper & Verina).
    ThreeUseful,
}

fn default_other_desired_count() -> usize {
    3
}

fn default_farm_difficulty() -> EchoFarmDifficulty {
    EchoFarmDifficulty::Moderate
}

fn default_minutes_per_plus0() -> f64 {
    2.0
}

/// Input parameters for the exact 5-cutoff Markov Echo upgrade strategy comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoStrategyComparisonInput {
    /// Target substat completion criterion (`double_crit`, `double_crit_plus_one`, or `three_useful`).
    #[serde(default)]
    pub goal: EchoUpgradeGoal,
    /// Number of other desired substats besides Crit Rate & Crit DMG (`0..=11`, default `3`).
    #[serde(default = "default_other_desired_count")]
    pub other_desired_count: usize,
    /// Optional explicit total count of useful substats for `ThreeUseful` (`3..=13`; defaults to `(2 + other_desired_count).clamp(3, 13)`).
    #[serde(default)]
    pub useful_substat_count: Option<usize>,
    /// Acquisition difficulty of a matching `+0` Echo for this slot.
    #[serde(default = "default_farm_difficulty")]
    pub farm_difficulty: EchoFarmDifficulty,
    /// Estimated real-time minutes to farm one matching `+0` Echo.
    #[serde(default = "default_minutes_per_plus0")]
    pub minutes_per_good_plus0: f64,
    /// Estimated Waveplates spent to acquire one matching `+0` Echo (`0` for Boss / Nightmare Nest).
    #[serde(default)]
    pub waveplates_per_good_plus0: u32,
    /// Available Echo EXP in raw EXP points (e.g., `premium_tubes * 5_000`).
    #[serde(default)]
    pub stock_echo_exp: u64,
    /// Available Premium Tuners.
    #[serde(default)]
    pub stock_tuners: u64,
    /// Number of compatible `+0` Echoes already owned in inventory for this slot.
    #[serde(default)]
    pub owned_plus0_count: u32,
}

impl Default for EchoStrategyComparisonInput {
    fn default() -> Self {
        Self {
            goal: EchoUpgradeGoal::DoubleCrit,
            other_desired_count: default_other_desired_count(),
            useful_substat_count: None,
            farm_difficulty: default_farm_difficulty(),
            minutes_per_good_plus0: default_minutes_per_plus0(),
            waveplates_per_good_plus0: 0,
            stock_echo_exp: 0,
            stock_tuners: 0,
            owned_plus0_count: 0,
        }
    }
}

/// Exact analytical expected-cost metrics for one concrete upgrade cutoff policy (`+5`..`+25`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoStrategyComparisonRow {
    /// Concrete cutoff policy evaluated.
    pub policy: EchoUpgradePolicy,
    /// Concise French display label (e.g., `"Éco (+10)"`).
    pub label_fr: String,
    /// Short cutoff level badge (e.g., `"+5"`, `"+10"`, `"+15"`, `"+20"`, `"+25"`).
    pub cutoff_label: String,
    /// Concise French stopping rule for this policy and goal.
    pub rule_fr: String,
    /// Exact probability (`0.0..=100.0`) that a single `+0` Echo finishes and satisfies the goal.
    pub success_probability_pct: f64,
    /// Expected number of `+0` Echoes rolled per kept Echo (`1 / p_succ`, rounded to 2 decimals).
    pub expected_echoes_needed: f64,
    /// Expected net Echo EXP consumed per finished Echo (after 75% salvage refund on failed pieces).
    pub expected_net_echo_exp: u64,
    /// Expected net Premium Sealed Tubes (`ceil(expected_net_echo_exp / 5_000)`).
    pub expected_net_premium_tubes: u64,
    /// Expected net Premium Tuners consumed per finished Echo (after 30% salvage refund on failed pieces).
    pub expected_net_tuners: u64,
    /// Expected Waveplates spent acquiring the required `+0` Echoes.
    pub expected_waveplates: u32,
    /// Expected real-time minutes spent acquiring the required `+0` Echoes (rounded to 1 decimal).
    pub expected_farm_minutes: f64,
    /// Whether this row matches the active `Auto` recommendation.
    pub is_recommended: bool,
}

/// Complete side-by-side comparison across all 5 concrete cutoff policies plus the `Auto` recommendation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EchoStrategyComparisonReport {
    /// Target substat completion goal evaluated.
    pub goal: EchoUpgradeGoal,
    /// Farm difficulty used for `Auto` policy selection.
    pub farm_difficulty: EchoFarmDifficulty,
    /// Concrete policy selected by [`recommend_auto_policy`].
    pub recommended_policy: EchoUpgradePolicy,
    /// Concise French rationale explaining why `recommended_policy` was selected.
    pub recommendation_reason_fr: String,
    /// Ordered comparison rows for the 5 concrete policies (`+5`, `+10`, `+15`, `+20`, `+25`).
    pub rows: Vec<EchoStrategyComparisonRow>,
}

fn round_1dp_non_negative(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    (value * 10.0).round() / 10.0
}

fn infer_sonata_farm_source_from_name(sonata_name: &str) -> EchoFarmSource {
    match normalize_sonata_key(sonata_name).as_str() {
        "shadowofshattereddreams" => EchoFarmSource::NightmareBoss,
        "dreamofthelost"
        | "crownofvalor"
        | "lawofharmony"
        | "flamewingsshadow"
        | "threadofseveredfate"
        | "pactofneonlightleap"
        | "haloofstarryradiance"
        | "riteofgildedrevelation"
        | "songoffeatheredtrace"
        | "soundoftruename"
        | "trailblazingstar"
        | "wishesofquietsnowfall"
        | "reelofsplicedmemories"
        | "heartofevilspurge"
        | "lampofnetherroad"
        | "floweroftingedyearning"
        | "heartofswornvigil"
        | "flashofelectricreflection" => EchoFarmSource::NightmareNest,
        _ => EchoFarmSource::TacetFieldOrGateways,
    }
}

/// Classifies the acquisition source, difficulty, real-time minutes, and Waveplates per matching
/// `+0` Echo for a target `(sonata_name, cost, main_stat)` slot.
///
/// Returns `(source, difficulty, minutes_per_good_plus0, waveplates_per_good_plus0)`:
/// - Any `Cost4` Echo -> `(NightmareBoss, VeryEasy, 1.8, 0)` (0-WP boss loop, 1/2 pity, ~1/6 main stat).
/// - `NightmareNest` sets (`Cost3`/`Cost1`) -> `(NightmareNest, VeryEasy, 0.9, 0)` (0-WP daily nest waves).
/// - `TacetFieldOrGateways` `Cost3` Elemental DMG% -> `(TacetFieldOrGateways, Hard, 3.5, 45)`
///   (specific 1/10 main stat across a 2-set Tacet Field / Thousand Gateways drop pool).
/// - `TacetFieldOrGateways` `Cost3` ER/ATK/HP/DEF or `Cost1` -> `(TacetFieldOrGateways, Easy, 1.5, 22)`.
/// - `OverworldRoute` `Cost3` Elemental DMG% -> `(OverworldRoute, Hard, 6.0, 0)`,
///   other `OverworldRoute` -> `(OverworldRoute, Moderate, 3.0, 0)`.
#[must_use]
pub fn classify_slot_farm_source(
    sonata_name: &str,
    cost: EchoCost,
    main_stat: &MainStatKind,
    sonata_farm_source: Option<EchoFarmSource>,
) -> (EchoFarmSource, EchoFarmDifficulty, f64, u32) {
    if cost == EchoCost::Cost4 {
        return (
            EchoFarmSource::NightmareBoss,
            EchoFarmDifficulty::VeryEasy,
            1.8,
            0,
        );
    }

    let resolved_source =
        sonata_farm_source.unwrap_or_else(|| infer_sonata_farm_source_from_name(sonata_name));

    match resolved_source {
        EchoFarmSource::NightmareNest => (
            EchoFarmSource::NightmareNest,
            EchoFarmDifficulty::VeryEasy,
            0.9,
            0,
        ),
        EchoFarmSource::NightmareBoss => (
            EchoFarmSource::NightmareBoss,
            EchoFarmDifficulty::VeryEasy,
            1.8,
            0,
        ),
        EchoFarmSource::TacetFieldOrGateways => {
            if cost == EchoCost::Cost3 && matches!(main_stat, MainStatKind::ElementalDmg(_)) {
                (
                    EchoFarmSource::TacetFieldOrGateways,
                    EchoFarmDifficulty::Hard,
                    3.5,
                    45,
                )
            } else {
                (
                    EchoFarmSource::TacetFieldOrGateways,
                    EchoFarmDifficulty::Easy,
                    1.5,
                    22,
                )
            }
        }
        EchoFarmSource::OverworldRoute => {
            if cost == EchoCost::Cost3 && matches!(main_stat, MainStatKind::ElementalDmg(_)) {
                (
                    EchoFarmSource::OverworldRoute,
                    EchoFarmDifficulty::Hard,
                    6.0,
                    0,
                )
            } else {
                (
                    EchoFarmSource::OverworldRoute,
                    EchoFarmDifficulty::Moderate,
                    3.0,
                    0,
                )
            }
        }
    }
}

/// Recommends the optimal concrete [`EchoUpgradePolicy`] for `Auto` mode based on `+0` acquisition
/// difficulty, available Echo EXP (raw EXP points), available Premium Tuners, and owned `+0` stock.
///
/// Never returns `Auto` or blindly `RushPlus25` (pruning mathematically impossible `+20` states in
/// `FastPlus20` is strictly free savings at identical Echo count).
#[must_use]
pub fn recommend_auto_policy(
    farm_difficulty: EchoFarmDifficulty,
    stock_echo_exp: u64,
    stock_tuners: u64,
    owned_plus0_count: u32,
) -> EchoUpgradePolicy {
    if stock_tuners < 150 || stock_echo_exp < 250_000 {
        if farm_difficulty == EchoFarmDifficulty::VeryEasy || owned_plus0_count >= 6 {
            EchoUpgradePolicy::UltraEcoPlus5
        } else {
            EchoUpgradePolicy::EcoPlus10
        }
    } else if stock_tuners >= 500 && stock_echo_exp >= 1_000_000 {
        match farm_difficulty {
            EchoFarmDifficulty::VeryEasy => EchoUpgradePolicy::BalancedPlus15,
            EchoFarmDifficulty::Easy | EchoFarmDifficulty::Moderate | EchoFarmDifficulty::Hard => {
                EchoUpgradePolicy::FastPlus20
            }
        }
    } else {
        match farm_difficulty {
            EchoFarmDifficulty::VeryEasy => EchoUpgradePolicy::EcoPlus10,
            EchoFarmDifficulty::Easy | EchoFarmDifficulty::Moderate => {
                EchoUpgradePolicy::BalancedPlus15
            }
            EchoFarmDifficulty::Hard => EchoUpgradePolicy::FastPlus20,
        }
    }
}

fn auto_recommendation_reason_fr(
    policy: EchoUpgradePolicy,
    farm_difficulty: EchoFarmDifficulty,
    stock_echo_exp: u64,
    stock_tuners: u64,
    owned_plus0_count: u32,
) -> String {
    let low_stock = stock_tuners < 150 || stock_echo_exp < 250_000;
    let abundant_stock = stock_tuners >= 500 && stock_echo_exp >= 1_000_000;
    match policy {
        EchoUpgradePolicy::UltraEcoPlus5 => {
            if owned_plus0_count >= 6 && farm_difficulty != EchoFarmDifficulty::VeryEasy {
                format!(
                    "Stock EXP/Tuners serré avec ×{owned_plus0_count} pièces +0 déjà en sac → couper dès +5 maximise chaque Tube Or et Tuner."
                )
            } else {
                "Source gratuite/abondante (Boss ou Nid) + stock EXP/Tuners serré → couper dès +5 économise un maximum de ressources.".to_string()
            }
        }
        EchoUpgradePolicy::EcoPlus10 => {
            if low_stock {
                "Stock EXP/Tuners limité → couper à +10 sécurise les ressources sans gaspiller trop de pièces +0.".to_string()
            } else {
                "Source gratuite/abondante (Boss ou Nid) + stock modéré → couper à +10 offre le meilleur compromis EXP / temps de farm.".to_string()
            }
        }
        EchoUpgradePolicy::BalancedPlus15 => {
            if abundant_stock {
                "Réserve EXP/Tuners abondante sur une source gratuite (Boss/Nid) → palier +15 accélère le build sans brûler inutilement le stock.".to_string()
            } else {
                "Source Tacet Field / Overworld modérée + stock intermédiaire → palier +15 équilibre EXP, Tuners et Waveplates.".to_string()
            }
        }
        EchoUpgradePolicy::FastPlus20 => {
            if farm_difficulty == EchoFarmDifficulty::Hard {
                "Pièce rare (Cost 3 Élément Tacet Field / route longue) → pousser jusqu'à +20 en coupant uniquement les états impossibles économise les pièces +0.".to_string()
            } else {
                "Stock EXP/Tuners abondant → pousser jusqu'à +20 (coupure uniquement si impossible) minimise le nombre de pièces +0 nécessaires.".to_string()
            }
        }
        EchoUpgradePolicy::Auto | EchoUpgradePolicy::RushPlus25 => {
            "Stratégie sélectionnée selon votre stock et la source de farm.".to_string()
        }
    }
}

/// Evaluates the exact hypergeometric Markov chain over the 13-substat pool without replacement
/// for a single concrete [`EchoUpgradePolicy`] (treating `Auto` via [`recommend_auto_policy`]).
#[must_use]
pub fn evaluate_echo_upgrade_strategy_row(
    input: &EchoStrategyComparisonInput,
    policy: EchoUpgradePolicy,
    is_recommended: bool,
) -> EchoStrategyComparisonRow {
    let concrete = if policy == EchoUpgradePolicy::Auto {
        recommend_auto_policy(
            input.farm_difficulty,
            input.stock_echo_exp,
            input.stock_tuners,
            input.owned_plus0_count,
        )
    } else {
        policy
    };

    let (p_succ, fail_at) = match input.goal {
        EchoUpgradeGoal::ThreeUseful => {
            let useful_total = input
                .useful_substat_count
                .unwrap_or_else(|| (2 + input.other_desired_count).clamp(3, TOTAL_SUBSTAT_POOL))
                .min(TOTAL_SUBSTAT_POOL);
            markov_dp_three_useful(concrete, useful_total)
        }
        EchoUpgradeGoal::DoubleCrit | EchoUpgradeGoal::DoubleCritPlusOne => {
            let other_desired = input.other_desired_count.min(TOTAL_SUBSTAT_POOL - 2);
            markov_dp_crit_goal(concrete, input.goal, other_desired)
        }
    };

    let min_per_plus0 = if input.minutes_per_good_plus0.is_finite() {
        input.minutes_per_good_plus0.max(0.0)
    } else {
        0.0
    };

    if p_succ <= 1e-12 {
        return EchoStrategyComparisonRow {
            policy: concrete,
            label_fr: concrete.label_fr().to_string(),
            cutoff_label: concrete.cutoff_label().to_string(),
            rule_fr: concrete.tuning_rule_fr(input.goal).to_string(),
            success_probability_pct: 0.0,
            expected_echoes_needed: 0.0,
            expected_net_echo_exp: 0,
            expected_net_premium_tubes: 0,
            expected_net_tuners: 0,
            expected_waveplates: 0,
            expected_farm_minutes: 0.0,
            is_recommended,
        };
    }

    // Salvage refund on failed Echoes: 75% EXP refunded (25% net EXP lost) & 30% Tuners refunded
    // (70% net Tuners lost). Kept +25 Echoes pay 100% of +25 EXP (142,600) and Tuners (50).
    let mut e_exp_per_attempt = p_succ * f64::from(MAX_ECHO_EXP);
    let mut e_tuners_per_attempt = p_succ * f64::from((MAX_ECHO_SUBSTATS as u32) * TUNERS_PER_SLOT);

    for step in 1..=MAX_ECHO_SUBSTATS {
        let cum_exp = CUMULATIVE_ECHO_EXP[step];
        let cum_tuners = (step as u32) * TUNERS_PER_SLOT;
        let net_fail_exp = (f64::from(cum_exp) * 0.25).round();
        let net_fail_tuners = (f64::from(cum_tuners) * 0.70).round();
        e_exp_per_attempt += fail_at[step] * net_fail_exp;
        e_tuners_per_attempt += fail_at[step] * net_fail_tuners;
    }

    // Exact Wald's identity for geometric trials until first kept Echo.
    let expected_echoes_raw = 1.0 / p_succ;
    let expected_net_echo_exp = (e_exp_per_attempt / p_succ).round().max(0.0) as u64;
    let expected_net_premium_tubes = expected_net_echo_exp.div_ceil(u64::from(PREMIUM_TUBE_EXP));
    let expected_net_tuners = (e_tuners_per_attempt / p_succ).round().max(0.0) as u64;
    let expected_waveplates = (expected_echoes_raw * f64::from(input.waveplates_per_good_plus0))
        .round()
        .max(0.0) as u32;
    let expected_farm_minutes = round_1dp_non_negative(expected_echoes_raw * min_per_plus0);

    EchoStrategyComparisonRow {
        policy: concrete,
        label_fr: concrete.label_fr().to_string(),
        cutoff_label: concrete.cutoff_label().to_string(),
        rule_fr: concrete.tuning_rule_fr(input.goal).to_string(),
        success_probability_pct: round_two_decimals((p_succ * 100.0).clamp(0.0, 100.0)),
        expected_echoes_needed: round_two_decimals(expected_echoes_raw),
        expected_net_echo_exp,
        expected_net_premium_tubes,
        expected_net_tuners,
        expected_waveplates,
        expected_farm_minutes,
        is_recommended,
    }
}

/// Exact hypergeometric Markov DP for `DoubleCrit` and `DoubleCritPlusOne`.
/// Tracks `(crit_hits in 0..=2, other_desired_hits in 0..=5)` over the 13-substat pool.
fn markov_dp_crit_goal(
    policy: EchoUpgradePolicy,
    goal: EchoUpgradeGoal,
    other_desired_total: usize,
) -> (f64, [f64; MAX_ECHO_SUBSTATS + 1]) {
    let mut dist = [[0.0_f64; MAX_ECHO_SUBSTATS + 1]; 3];
    dist[0][0] = 1.0;
    let mut fail_at = [0.0_f64; MAX_ECHO_SUBSTATS + 1];
    let junk_total = TOTAL_SUBSTAT_POOL - 2 - other_desired_total;

    for (step, fail_slot) in fail_at.iter_mut().enumerate().skip(1) {
        let mut next = [[0.0_f64; MAX_ECHO_SUBSTATS + 1]; 3];
        let prev_step = step - 1;
        let remaining_pool = (TOTAL_SUBSTAT_POOL - prev_step) as f64;

        for (c, row) in dist.iter().enumerate() {
            for (o, &prob) in row.iter().enumerate() {
                if prob <= 0.0 || c + o > prev_step {
                    continue;
                }
                let junk_drawn = prev_step - c - o;
                if junk_drawn > junk_total {
                    continue;
                }
                let rem_crit = 2 - c;
                let rem_other = other_desired_total.saturating_sub(o);
                let rem_junk = junk_total - junk_drawn;

                if rem_crit > 0 && c < 2 {
                    next[c + 1][o] += prob * (rem_crit as f64) / remaining_pool;
                }
                if rem_other > 0 && o < MAX_ECHO_SUBSTATS {
                    next[c][o + 1] += prob * (rem_other as f64) / remaining_pool;
                }
                if rem_junk > 0 {
                    next[c][o] += prob * (rem_junk as f64) / remaining_pool;
                }
            }
        }

        if step == MAX_ECHO_SUBSTATS {
            dist = next;
            break;
        }

        let remaining_rolls = MAX_ECHO_SUBSTATS - step;
        let mut kept = [[0.0_f64; MAX_ECHO_SUBSTATS + 1]; 3];
        for (c, row) in next.iter().enumerate() {
            for (o, &prob) in row.iter().enumerate() {
                if prob <= 0.0 {
                    continue;
                }
                let reachable = match goal {
                    EchoUpgradeGoal::DoubleCrit => c + remaining_rolls >= 2,
                    EchoUpgradeGoal::DoubleCritPlusOne => {
                        let need_c = 2 - c;
                        let need_o = usize::from(o == 0);
                        other_desired_total >= 1 && (need_c + need_o <= remaining_rolls)
                    }
                    EchoUpgradeGoal::ThreeUseful => true,
                };

                let keep_rolling = match policy {
                    EchoUpgradePolicy::RushPlus25 => true,
                    EchoUpgradePolicy::FastPlus20 => reachable,
                    EchoUpgradePolicy::BalancedPlus15 => {
                        reachable && !(step == 2 && c == 0 && o == 0) && !(step == 3 && c == 0)
                    }
                    EchoUpgradePolicy::EcoPlus10 => {
                        reachable && !(step == 2 && c == 0) && !(step == 3 && c == 0)
                    }
                    EchoUpgradePolicy::UltraEcoPlus5 => {
                        reachable && !(step == 1 && c == 0) && !(step == 3 && c == 0)
                    }
                    EchoUpgradePolicy::Auto => reachable,
                };

                if keep_rolling {
                    kept[c][o] += prob;
                } else {
                    *fail_slot += prob;
                }
            }
        }
        dist = kept;
    }

    let mut p_succ = 0.0_f64;
    for (c, row) in dist.iter().enumerate() {
        for (o, &prob) in row.iter().enumerate() {
            if prob <= 0.0 {
                continue;
            }
            let satisfied = match goal {
                EchoUpgradeGoal::DoubleCrit => c == 2,
                EchoUpgradeGoal::DoubleCritPlusOne => c == 2 && o >= 1,
                EchoUpgradeGoal::ThreeUseful => c + o >= 3,
            };
            if satisfied {
                p_succ += prob;
            } else {
                fail_at[MAX_ECHO_SUBSTATS] += prob;
            }
        }
    }

    (p_succ, fail_at)
}

/// Exact hypergeometric Markov DP for `ThreeUseful` (tracking `useful_hits in 0..=5` out of `U`).
fn markov_dp_three_useful(
    policy: EchoUpgradePolicy,
    useful_total: usize,
) -> (f64, [f64; MAX_ECHO_SUBSTATS + 1]) {
    let mut dist = [0.0_f64; MAX_ECHO_SUBSTATS + 1];
    dist[0] = 1.0;
    let mut fail_at = [0.0_f64; MAX_ECHO_SUBSTATS + 1];
    let junk_total = TOTAL_SUBSTAT_POOL.saturating_sub(useful_total);

    for (step, fail_slot) in fail_at.iter_mut().enumerate().skip(1) {
        let mut next = [0.0_f64; MAX_ECHO_SUBSTATS + 1];
        let prev_step = step - 1;
        let remaining_pool = (TOTAL_SUBSTAT_POOL - prev_step) as f64;

        for (u, &prob) in dist.iter().enumerate() {
            if prob <= 0.0 || u > prev_step {
                continue;
            }
            let junk_drawn = prev_step - u;
            if junk_drawn > junk_total {
                continue;
            }
            let rem_useful = useful_total.saturating_sub(u);
            let rem_junk = junk_total - junk_drawn;

            if rem_useful > 0 && u < MAX_ECHO_SUBSTATS {
                next[u + 1] += prob * (rem_useful as f64) / remaining_pool;
            }
            if rem_junk > 0 {
                next[u] += prob * (rem_junk as f64) / remaining_pool;
            }
        }

        if step == MAX_ECHO_SUBSTATS {
            dist = next;
            break;
        }

        let remaining_rolls = MAX_ECHO_SUBSTATS - step;
        let mut kept = [0.0_f64; MAX_ECHO_SUBSTATS + 1];
        for (u, &prob) in next.iter().enumerate() {
            if prob <= 0.0 {
                continue;
            }
            let reachable = useful_total >= 3 && (u + remaining_rolls >= 3);
            let keep_rolling = match policy {
                EchoUpgradePolicy::RushPlus25 => true,
                EchoUpgradePolicy::FastPlus20 => reachable,
                EchoUpgradePolicy::BalancedPlus15 => reachable && !(step == 2 && u == 0),
                EchoUpgradePolicy::EcoPlus10 => {
                    reachable && !(step == 2 && u == 0) && !(step == 3 && u < 2)
                }
                EchoUpgradePolicy::UltraEcoPlus5 => {
                    reachable && !(step == 1 && u == 0) && !(step == 3 && u < 2)
                }
                EchoUpgradePolicy::Auto => reachable,
            };

            if keep_rolling {
                kept[u] += prob;
            } else {
                *fail_slot += prob;
            }
        }
        dist = kept;
    }

    let mut p_succ = 0.0_f64;
    for (u, &prob) in dist.iter().enumerate() {
        if u >= 3 {
            p_succ += prob;
        } else {
            fail_at[MAX_ECHO_SUBSTATS] += prob;
        }
    }

    (p_succ, fail_at)
}

/// Computes an exact analytical comparison across all 5 concrete Echo upgrade cutoff strategies
/// (`+5`, `+10`, `+15`, `+20`, `+25`) plus the adaptive `Auto` recommendation.
#[must_use]
pub fn compare_echo_upgrade_strategies(
    input: &EchoStrategyComparisonInput,
) -> EchoStrategyComparisonReport {
    let recommended_policy = recommend_auto_policy(
        input.farm_difficulty,
        input.stock_echo_exp,
        input.stock_tuners,
        input.owned_plus0_count,
    );
    let recommendation_reason_fr = auto_recommendation_reason_fr(
        recommended_policy,
        input.farm_difficulty,
        input.stock_echo_exp,
        input.stock_tuners,
        input.owned_plus0_count,
    );

    let rows = EchoUpgradePolicy::CONCRETE_POLICIES
        .into_iter()
        .map(|policy| {
            evaluate_echo_upgrade_strategy_row(input, policy, policy == recommended_policy)
        })
        .collect();

    EchoStrategyComparisonReport {
        goal: input.goal,
        farm_difficulty: input.farm_difficulty,
        recommended_policy,
        recommendation_reason_fr,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn make_echo(
        id: &str,
        name: &str,
        cost: EchoCost,
        sonata: &str,
        main_stat_kind: MainStatKind,
        main_stat_value: f64,
        substats: Vec<SubstatRoll>,
    ) -> Echo {
        Echo {
            id: id.to_string(),
            name: name.to_string(),
            cost,
            sonata_set: sonata.to_string(),
            main_stat_kind,
            main_stat_value,
            substats,
            locked_by_resonator: None,
            quantity: 1,
        }
    }

    #[test]
    fn substat_roll_bounds_and_quality_scoring() {
        let cr_min = SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.063,
        };
        let cr_mid = SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.084,
        };
        let cr_max = SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.105,
        };

        assert!((cr_min.roll_quality() - 0.0).abs() < 1e-9);
        assert!((cr_mid.roll_quality() - 0.5).abs() < 1e-9);
        assert!((cr_max.roll_quality() - 1.0).abs() < 1e-9);
        assert!((cr_max.roll_value() - 1.0).abs() < 1e-9);
        assert!((cr_min.roll_value() - (0.063 / 0.105)).abs() < 1e-9);

        // Verify all roll bounds satisfy min < median < max
        let all_kinds = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::HpPct,
            SubstatKind::DefPct,
            SubstatKind::FlatAtk,
            SubstatKind::FlatHp,
            SubstatKind::FlatDef,
            SubstatKind::EnergyRegen,
            SubstatKind::BasicDmgPct,
            SubstatKind::HeavyDmgPct,
            SubstatKind::SkillDmgPct,
            SubstatKind::LiberationDmgPct,
        ];
        // Verify every SubstatKind's roll_bounds derives directly from legal_roll_values()
        for kind in all_kinds {
            let b = kind.roll_bounds();
            let values = kind.legal_roll_values();
            let expected_mean: f64 = values.iter().sum::<f64>() / (values.len() as f64);
            assert!(
                b.min < b.median && b.median < b.max,
                "invalid bounds for {kind}"
            );
            assert!(
                (b.min - values[0]).abs() < 1e-12,
                "min mismatch for {kind}: {} vs {}",
                b.min,
                values[0]
            );
            assert!(
                (b.max - values[values.len() - 1]).abs() < 1e-12,
                "max mismatch for {kind}: {} vs {}",
                b.max,
                values[values.len() - 1]
            );
            assert!(
                (b.median - expected_mean).abs() < 1e-12,
                "median mismatch for {kind}: {} vs {expected_mean}",
                b.median
            );
        }

        // Verify canonical corrected bounds (EnergyRegen, BasicDmgPct, FlatAtk, FlatDef)
        let er = SubstatKind::EnergyRegen.roll_bounds();
        assert!((er.min - 0.068).abs() < 1e-12);
        assert!((er.median - 0.096).abs() < 1e-12);
        assert!((er.max - 0.124).abs() < 1e-12);

        let basic = SubstatKind::BasicDmgPct.roll_bounds();
        assert!((basic.min - 0.064).abs() < 1e-12);
        assert!((basic.median - 0.090).abs() < 1e-12);
        assert!((basic.max - 0.116).abs() < 1e-12);

        let flat_atk = SubstatKind::FlatAtk.roll_bounds();
        assert!((flat_atk.min - 30.0).abs() < 1e-12);
        assert!((flat_atk.median - 45.0).abs() < 1e-12);
        assert!((flat_atk.max - 60.0).abs() < 1e-12);

        let flat_def = SubstatKind::FlatDef.roll_bounds();
        assert!((flat_def.min - 40.0).abs() < 1e-12);
        assert!((flat_def.median - 55.0).abs() < 1e-12);
        assert!((flat_def.max - 70.0).abs() < 1e-12);
    }

    #[test]
    fn echo_validation_enforces_legal_main_stats_and_ranges_per_cost() {
        // Illegal (cost, main_stat_kind) pairs rejected
        let cost1_cd = make_echo(
            "bad_c1_cd",
            "Excarat",
            EchoCost::Cost1,
            "Dream of the Lost",
            MainStatKind::CritDmg,
            0.44,
            vec![],
        );
        assert!(matches!(
            cost1_cd.validate(),
            Err(DomainError::InvalidStat {
                field: "main_stat_kind",
                ..
            })
        ));
        assert!(!is_legal_main_stat_for_cost(
            EchoCost::Cost1,
            MainStatKind::CritDmg
        ));
        assert!(!is_legal_main_stat_for_cost(
            EchoCost::Cost3,
            MainStatKind::CritRate
        ));
        assert!(!is_legal_main_stat_for_cost(
            EchoCost::Cost4,
            MainStatKind::ElementalDmg(Element::Havoc)
        ));
        assert!(!is_legal_main_stat_for_cost(
            EchoCost::Cost4,
            MainStatKind::EnergyRegen
        ));

        // Weapon-like Crit. Rate (24.3% / 36.0%) on Cost4 strictly rejected
        for weapon_cr in [0.243, 0.360] {
            let fake_weapon = make_echo(
                "fake_wpn",
                "Lethean Elegy",
                EchoCost::Cost4,
                "Unknown",
                MainStatKind::CritRate,
                weapon_cr,
                vec![],
            );
            assert!(
                matches!(
                    fake_weapon.validate(),
                    Err(DomainError::InvalidStat {
                        field: "main_stat_value",
                        ..
                    })
                ),
                "weapon CritRate {weapon_cr} must fail Echo::validate()"
            );
        }

        // Canonical Lv0..=Lv25 Cost4 CritRate accepted
        let (min_cr, max_cr) =
            legal_main_stat_range_for_cost(EchoCost::Cost4, MainStatKind::CritRate)
                .expect("Cost4 CritRate range");
        assert!(min_cr <= 0.044 && (0.220..0.243).contains(&max_cr));
        let lv0_ok = make_echo(
            "lv0_ok",
            "Reminiscence: Fenrico",
            EchoCost::Cost4,
            "Dream of the Lost",
            MainStatKind::CritRate,
            0.044,
            vec![],
        );
        assert!(lv0_ok.validate().is_ok());
    }

    #[test]
    fn optimizer_normalizes_resonator_locks_species_and_sonata_keys() {
        let mut e1 = make_echo(
            "e1",
            "Tambourinist",
            EchoCost::Cost3,
            "dream_of_the_lost",
            MainStatKind::ElementalDmg(Element::Havoc),
            0.30,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.087,
            }],
        );
        e1.locked_by_resonator = Some("Phrolova".to_string());

        // Same species differing only in case must NOT count as a second Sonata piece
        let mut e2 = make_echo(
            "e2",
            "tambourinist",
            EchoCost::Cost3,
            "Dream of the Lost",
            MainStatKind::ElementalDmg(Element::Havoc),
            0.30,
            vec![SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.186,
            }],
        );
        e2.locked_by_resonator = Some("phrolova".to_string());

        let mut e3 = make_echo(
            "e3",
            "Reminiscence: Fenrico",
            EchoCost::Cost4,
            "Dream of the Lost",
            MainStatKind::CritRate,
            0.22,
            vec![SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.198,
            }],
        );
        e3.locked_by_resonator = Some("Phrolova".to_string());

        assert_eq!(normalize_species_key("Tambourinist"), "tambourinist");
        assert_eq!(normalize_species_key("Jué"), "jue");
        assert_eq!(
            normalize_sonata_key("dream_of_the_lost"),
            normalize_sonata_key("Dream of the Lost")
        );

        let constraints_3p = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Dream of the Lost".to_string(), 3)),
            resonator_id: Some("phrolova".to_string()),
            ..OptimizerConstraints::default()
        };
        // Only 2 distinct species (Tambourinist + Fenrico), so 3p must fail
        assert_eq!(
            optimize_echoes(
                &[e1.clone(), e2.clone(), e3.clone()],
                &constraints_3p,
                |_| { 1.0 }
            ),
            Err(DomainError::NoValidLoadout)
        );

        // 2p succeeds even though e1 was locked to "Phrolova" and query asks for "phrolova"
        // and e1 has sonata_set = "dream_of_the_lost" while constraint asks for "Dream of the Lost"
        let constraints_2p = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Dream of the Lost".to_string(), 2)),
            resonator_id: Some("phrolova".to_string()),
            ..OptimizerConstraints::default()
        };
        let loadouts = optimize_echoes(&[e1, e2, e3], &constraints_2p, |loadout| {
            loadout.len() as f64
        })
        .expect("2p loadout should succeed with normalized lock/sonata/species");
        assert!(!loadouts.is_empty());
        assert!(loadouts[0].echo_ids.iter().any(|id| id == "e3"));
    }

    #[test]
    fn echo_validation_catches_duplicates_and_too_many_substats() {
        let dup = make_echo(
            "e_dup",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
            ],
        );
        assert_eq!(
            dup.validate(),
            Err(DomainError::DuplicateSubstat {
                echo_id: "e_dup".to_string(),
                substat: "CritRate".to_string(),
            })
        );

        let too_many = make_echo(
            "e_six",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.086,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.10,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.09,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 40.0,
                },
            ],
        );
        assert_eq!(
            too_many.validate(),
            Err(DomainError::TooManySubstats {
                echo_id: "e_six".to_string(),
                count: 6,
            })
        );
    }

    #[test]
    fn echo_rv_score_and_energy_regen_bonus() {
        let echo = make_echo(
            "e1",
            "Mourning Aix",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::EnergyRegen,
            0.32,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.10,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.147,
                },
            ],
        );

        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];
        assert!((echo.roll_value_score(&desired) - 2.0).abs() < 1e-9);
        assert!((echo.energy_regen_bonus() - 0.42).abs() < 1e-9);
    }

    #[test]
    fn optimizer_enforces_distinct_sonata_names_and_resonator_locks() {
        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];
        let mut locked_other = make_echo(
            "c4_locked",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                },
            ],
        );
        locked_other.locked_by_resonator = Some("rover".to_string());

        let mut locked_self = make_echo(
            "c4_self",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.084,
            }],
        );
        locked_self.locked_by_resonator = Some("jinhsi".to_string());

        // Two Cost3 echoes with the SAME species name ("Cyan-Feathered Heron") cannot both count
        // toward a 5-piece Sonata set!
        let inventory = vec![
            locked_other,
            locked_self,
            make_echo(
                "c3_heron_a",
                "Cyan-Feathered Heron",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                }],
            ),
            make_echo(
                "c3_heron_b",
                "Cyan-Feathered Heron",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                }],
            ),
            make_echo(
                "c3_rocksteady",
                "Rocksteady Guardian",
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                }],
            ),
            make_echo(
                "c1_clang",
                "Clang Bang",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.090,
                }],
            ),
            make_echo(
                "c1_zig",
                "Zig Zag",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.180,
                }],
            ),
        ];

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.0,
            resonator_id: Some("jinhsi".to_string()),
            top_n: 3,
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("should find valid 5pc loadout");

        // Best loadout must exclude `c4_locked`, include `c4_self`, and pick only ONE Heron + Rocksteady.
        let best = &results[0];
        assert_eq!(best.total_cost, 12);
        assert_eq!(best.echo_ids.len(), 5);
        assert!(best.echo_ids.contains(&"c4_self".to_string()));
        assert!(!best.echo_ids.contains(&"c4_locked".to_string()));
        assert!(best.echo_ids.contains(&"c3_rocksteady".to_string()));
        let heron_count = best
            .echo_ids
            .iter()
            .filter(|id| id.starts_with("c3_heron"))
            .count();
        assert_eq!(heron_count, 1);
    }

    #[test]
    fn optimizer_supports_44111_and_energy_regen_threshold() {
        let inventory = vec![
            make_echo(
                "c4_a",
                "Jue",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritRate,
                0.22,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                }],
            ),
            make_echo(
                "c4_b",
                "Mourning Aix",
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritDmg,
                0.44,
                vec![SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.120,
                }],
            ),
            make_echo(
                "c1_a",
                "Clang Bang",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.100,
                }],
            ),
            make_echo(
                "c1_b",
                "Zig Zag",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                }],
            ),
            make_echo(
                "c1_c",
                "Traffic Illuminator",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.080,
                }],
            ),
        ];

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.25,
            resonator_id: None,
            top_n: 5,
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.len() as f64 * 10.0
        })
        .expect("4-4-1-1-1 loadout satisfies 12 cost and 0.30 ER");

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].total_cost, 11);
        assert!((results[0].total_energy_regen_bonus - 0.30).abs() < 1e-9);

        // Impossible ER requirement returns NoValidLoadout
        let impossible = OptimizerConstraints {
            min_energy_regen_bonus: 0.50,
            ..constraints
        };
        assert_eq!(
            optimize_echoes(&inventory, &impossible, |_| 1.0),
            Err(DomainError::NoValidLoadout)
        );
    }

    #[test]
    fn optimizer_benchmark_150_echoes_under_500ms_debug() {
        let sets = ["Celestial Light", "Freezing Frost", "Molten Rift"];
        let mut inventory = Vec::with_capacity(150);

        for i in 0..150usize {
            let cost = match i % 5 {
                0 => EchoCost::Cost4,
                1 | 2 => EchoCost::Cost3,
                _ => EchoCost::Cost1,
            };
            let set = sets[i % sets.len()];
            let species = format!("Species_{}_{}", cost.cost_value(), i % 12);
            let cr = 0.063 + ((i % 8) as f64) * 0.006;
            let cd = 0.126 + (((i * 3) % 8) as f64) * 0.012;
            let er = if i % 4 == 0 { 0.10 } else { 0.0 };

            let mut subs = vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: cr,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: cd,
                },
            ];
            if er > 0.0 {
                subs.push(SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: er,
                });
            }

            inventory.push(make_echo(
                &format!("echo_{i:03}"),
                &species,
                cost,
                set,
                MainStatKind::AtkPct,
                0.18,
                subs,
            ));
        }

        let desired = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::EnergyRegen,
        ];
        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.20,
            resonator_id: None,
            top_n: 5,
            ..OptimizerConstraints::default()
        };

        let start = Instant::now();
        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("should find optimal loadouts from 150-echo pool");
        let elapsed = start.elapsed();

        assert!(!results.is_empty());
        assert!(results.len() <= 5);
        for loadout in &results {
            assert!(loadout.total_cost <= 12);
            assert!(loadout.total_energy_regen_bonus + ER_EPSILON >= 0.20);
        }
        assert!(
            elapsed.as_millis() < 500,
            "150-echo optimization took {}ms (budget < 500ms)",
            elapsed.as_millis()
        );
    }

    #[test]
    fn weak_link_analyzer_ranks_highest_headroom_first() {
        let desired = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
        ];

        let strong = make_echo(
            "strong",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.116,
                },
            ],
        );
        let medium = make_echo(
            "medium",
            "Heron",
            EchoCost::Cost3,
            "Celestial Light",
            MainStatKind::ElementalDmg(Element::Spectro),
            0.30,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        );
        let weak = make_echo(
            "weak",
            "Clang",
            EchoCost::Cost1,
            "Celestial Light",
            MainStatKind::AtkPct,
            0.18,
            vec![SubstatRoll {
                kind: SubstatKind::DefPct,
                value: 0.147,
            }],
        );

        let loadout = [&strong, &medium, &weak];
        let report = analyze_weak_links(&loadout, &desired);

        assert_eq!(report.len(), 3);
        assert_eq!(report[0].echo_id, "weak");
        assert_eq!(report[0].slot_index, 2);
        assert!((report[0].max_possible_rv - 4.0).abs() < 1e-9);
        assert!((report[0].upgrade_headroom - 4.0).abs() < 1e-9);

        assert_eq!(report[1].echo_id, "medium");
        assert_eq!(report[1].slot_index, 1);
        assert!((report[1].upgrade_headroom - (4.0 - 0.6)).abs() < 1e-9);

        assert_eq!(report[2].echo_id, "strong");
        assert_eq!(report[2].slot_index, 0);
        assert!((report[2].upgrade_headroom - 1.0).abs() < 1e-9);
    }

    #[test]
    fn weak_link_analyzer_deduplicates_desired_and_caps_at_five() {
        let echo = make_echo(
            "e1",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.105,
            }],
        );

        // 7 distinct substats (plus a duplicate) should cap max_possible_rv at 5.0
        let desired = [
            SubstatKind::CritRate,
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
            SubstatKind::SkillDmgPct,
            SubstatKind::BasicDmgPct,
            SubstatKind::FlatAtk,
        ];
        let report = analyze_weak_links(&[&echo], &desired);
        assert_eq!(report.len(), 1);
        assert!((report[0].max_possible_rv - 5.0).abs() < 1e-9);
        assert!((report[0].current_rv - 1.0).abs() < 1e-9);
        assert!((report[0].upgrade_headroom - 4.0).abs() < 1e-9);
    }

    #[test]
    fn optimizer_rejects_invalid_inputs_and_empty_inventory() {
        let valid_constraints = OptimizerConstraints::default();
        assert_eq!(
            optimize_echoes(&[], &valid_constraints, |_| 1.0),
            Err(DomainError::NoValidLoadout)
        );

        let bad_constraints = OptimizerConstraints {
            min_energy_regen_bonus: f64::NAN,
            ..OptimizerConstraints::default()
        };
        assert!(matches!(
            optimize_echoes(&[], &bad_constraints, |_| 1.0),
            Err(DomainError::InvalidStat {
                field: "min_energy_regen_bonus",
                ..
            })
        ));

        let bad_echo = make_echo(
            "bad",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            -0.5,
            vec![],
        );
        assert!(matches!(
            optimize_echoes(&[bad_echo], &valid_constraints, |_| 1.0),
            Err(DomainError::InvalidStat {
                field: "main_stat_value",
                ..
            })
        ));
    }

    #[test]
    fn optimizer_unconstrained_150_echoes_under_500ms_debug() {
        let mut inventory = Vec::with_capacity(150);
        for i in 0..150usize {
            let cost = match i % 5 {
                0 => EchoCost::Cost4,
                1 | 2 => EchoCost::Cost3,
                _ => EchoCost::Cost1,
            };
            inventory.push(make_echo(
                &format!("u_{i:03}"),
                &format!("Echo_{i}"),
                cost,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.063 + ((i % 8) as f64) * 0.006,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.126 + (((i * 5) % 8) as f64) * 0.012,
                    },
                ],
            ));
        }

        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];
        let constraints = OptimizerConstraints::default();

        let start = Instant::now();
        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("should find optimal loadouts");
        let elapsed = start.elapsed();

        assert_eq!(results.len(), 5);
        assert!(results[0].score >= results[4].score);
        assert!(
            elapsed.as_millis() < 500,
            "unconstrained 150-echo optimization took {}ms (budget < 500ms)",
            elapsed.as_millis()
        );
    }

    #[test]
    fn optimizer_large_pool_retains_three_cost1_er_echoes_for_er_threshold() {
        // >30 eligible echoes so large-pool pruning activates.
        // 30 high-Crit echoes have 0 ER; only 3 low-Crit Cost-1 echoes carry 0.10 ER each.
        // Reaching min_energy_regen_bonus = 0.28 requires ALL 3 Cost-1 ER echoes.
        let mut inventory = Vec::with_capacity(33);

        for i in 0..10usize {
            inventory.push(make_echo(
                &format!("c4_crit_{i}"),
                &format!("Overlord_{i}"),
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritRate,
                0.22,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ));
        }
        for i in 0..10usize {
            inventory.push(make_echo(
                &format!("c3_crit_{i}"),
                &format!("Elite_{i}"),
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ));
        }
        for i in 0..10usize {
            inventory.push(make_echo(
                &format!("c1_crit_{i}"),
                &format!("CommonCrit_{i}"),
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ));
        }
        for i in 0..3usize {
            inventory.push(make_echo(
                &format!("c1_er_{i}"),
                &format!("CommonEr_{i}"),
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.10,
                }],
            ));
        }

        let crit_only = [SubstatKind::CritRate, SubstatKind::CritDmg];
        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Celestial Light".to_string(), 5)),
            min_energy_regen_bonus: 0.28,
            resonator_id: None,
            top_n: 3,
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&crit_only)).sum()
        })
        .expect("all 3 Cost-1 ER echoes must survive large-pool pruning");

        let best = &results[0];
        assert!(best.total_energy_regen_bonus + ER_EPSILON >= 0.28);
        for i in 0..3usize {
            assert!(
                best.echo_ids.contains(&format!("c1_er_{i}")),
                "missing required Cost-1 ER echo c1_er_{i} in {:?}",
                best.echo_ids
            );
        }
    }

    #[test]
    fn optimizer_large_pool_preserves_main_stat_diversity_for_nonlinear_scoring() {
        // 35 eligible echoes: 15 Cost-4 CritRate echoes with higher solo score, 1 Cost-4 CritDmg
        // echo with slightly lower solo score, plus Cost-3/Cost-1 fillers.
        // Non-linear scorer starts with 0.85 base Crit Rate (clamped at 1.0), so CritDmg Cost-4
        // strictly outperforms CritRate Cost-4 in a full loadout.
        let mut inventory = Vec::with_capacity(36);

        for i in 0..15usize {
            inventory.push(make_echo(
                &format!("c4_cr_{i}"),
                &format!("BossCR_{i}"),
                EchoCost::Cost4,
                "Celestial Light",
                MainStatKind::CritRate,
                0.22,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                }],
            ));
        }
        inventory.push(make_echo(
            "c4_cd_best",
            "BossCD",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritDmg,
            0.44,
            vec![SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.064,
            }],
        ));
        for i in 0..10usize {
            inventory.push(make_echo(
                &format!("c3_{i}"),
                &format!("Elite_{i}"),
                EchoCost::Cost3,
                "Celestial Light",
                MainStatKind::ElementalDmg(Element::Spectro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                }],
            ));
        }
        for i in 0..10usize {
            inventory.push(make_echo(
                &format!("c1_{i}"),
                &format!("Common_{i}"),
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                }],
            ));
        }

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 3,
            ..OptimizerConstraints::default()
        };

        // Solo evaluation favors CritRate main stat (base_cr = 0.05 for 1 echo vs 0.85 full team),
        // while 5-echo loadout evaluation has high CritRate so CritDmg Cost-4 wins!
        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            let mut cr = if loadout.len() == 1 { 0.05 } else { 0.85 };
            let mut cd = 1.50;
            for e in loadout {
                match e.main_stat_kind {
                    MainStatKind::CritRate => cr += e.main_stat_value,
                    MainStatKind::CritDmg => cd += e.main_stat_value,
                    _ => {}
                }
                for s in &e.substats {
                    match s.kind {
                        SubstatKind::CritRate => cr += s.value,
                        SubstatKind::CritDmg => cd += s.value,
                        _ => {}
                    }
                }
            }
            1.0 + cr.clamp(0.0, 1.0) * (cd - 1.0)
        })
        .expect("should find optimal loadout");

        assert!(
            results[0].echo_ids.contains(&"c4_cd_best".to_string()),
            "CritDmg Cost-4 should survive pruning via main-stat diversity, got {:?}",
            results[0].echo_ids
        );
    }

    #[test]
    fn optimizer_supports_3p_plus_2p_mixed_sonata_with_distinct_species_and_validation() {
        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];

        // Phrolova 3p Dream of the Lost + 2p Sun-sinking Eclipse inventory.
        // Includes duplicate Sun-sinking Eclipse species ("Tambourinist") with higher RV that
        // MUST NOT both count as 2 pieces of the secondary set!
        let inventory = vec![
            make_echo(
                "dotl_c4",
                "Reminiscence: Fenrico",
                EchoCost::Cost4,
                "Dream of the Lost",
                MainStatKind::CritDmg,
                0.44,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ),
            make_echo(
                "dotl_c3",
                "Nightmare: Tambourinist",
                EchoCost::Cost3,
                "Dream of the Lost",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                }],
            ),
            make_echo(
                "dotl_c1",
                "Nightmare: Havoc Warrior",
                EchoCost::Cost1,
                "Dream of the Lost",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.186,
                }],
            ),
            make_echo(
                "sse_c3_dup_a",
                "Tambourinist",
                EchoCost::Cost3,
                "Sun-sinking Eclipse",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ),
            make_echo(
                "sse_c3_dup_b",
                "Tambourinist",
                EchoCost::Cost3,
                "Sun-sinking Eclipse",
                MainStatKind::ElementalDmg(Element::Havoc),
                0.30,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ),
            make_echo(
                "sse_c1_distinct",
                "Havoc Dreadmane",
                EchoCost::Cost1,
                "Sun-sinking Eclipse",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                }],
            ),
            make_echo(
                "off_c1_godroll",
                "Zig Zag",
                EchoCost::Cost1,
                "Celestial Light",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ),
        ];

        // Default secondary_sonata_pieces = None => defaults to 2p.
        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Dream of the Lost".to_string(), 3)),
            secondary_sonata_set: Some("Sun-sinking Eclipse".to_string()),
            secondary_sonata_pieces: None,
            min_energy_regen_bonus: 0.0,
            resonator_id: None,
            top_n: 3,
            project_unmaxed_to_25: false,
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("3p Dream of the Lost + 2p Sun-sinking Eclipse should succeed");

        let best = &results[0];
        assert_eq!(best.echo_ids.len(), 5);
        assert_eq!(best.total_cost, 12);
        assert!(best.echo_ids.contains(&"dotl_c4".to_string()));
        assert!(best.echo_ids.contains(&"dotl_c3".to_string()));
        assert!(best.echo_ids.contains(&"dotl_c1".to_string()));
        // Must pick sse_c1_distinct + ONLY ONE Tambourinist (distinct species on secondary set!)
        assert!(best.echo_ids.contains(&"sse_c1_distinct".to_string()));
        let tamb_count = best
            .echo_ids
            .iter()
            .filter(|id| id.starts_with("sse_c3_dup_"))
            .count();
        assert_eq!(tamb_count, 1);
        assert!(!best.echo_ids.contains(&"off_c1_godroll".to_string()));

        // Reject invalid 3p + 3p (> 5 slots)
        let too_many_pieces = OptimizerConstraints {
            secondary_sonata_pieces: Some(3),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &too_many_pieces, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        // Reject secondary_sonata_pieces < 2
        let too_few_pieces = OptimizerConstraints {
            secondary_sonata_pieces: Some(1),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &too_few_pieces, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        // Reject secondary equal to primary (case-insensitively)
        let same_set = OptimizerConstraints {
            required_sonata: Some(("Dream of the Lost".to_string(), 3)),
            secondary_sonata_set: Some("dream of the lost".to_string()),
            secondary_sonata_pieces: Some(2),
            ..constraints
        };
        assert!(matches!(
            optimize_echoes(&inventory, &same_set, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));
    }

    #[test]
    fn optimizer_large_pool_preserves_secondary_sonata_species_for_3p_2p() {
        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];
        let mut inventory = Vec::with_capacity(40);

        // 30 high-RV Dream of the Lost echoes (> candidate cap 24)
        for i in 0..30usize {
            let cost = match i % 3 {
                0 => EchoCost::Cost4,
                1 => EchoCost::Cost3,
                _ => EchoCost::Cost1,
            };
            inventory.push(make_echo(
                &format!("dotl_{i:02}"),
                &format!("DotL_Species_{i}"),
                cost,
                "Dream of the Lost",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ));
        }

        // Only 2 modest Sun-sinking Eclipse echoes (Cost3 + Cost1)
        inventory.push(make_echo(
            "sse_c3",
            "Tambourinist",
            EchoCost::Cost3,
            "Sun-sinking Eclipse",
            MainStatKind::ElementalDmg(Element::Havoc),
            0.30,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        ));
        inventory.push(make_echo(
            "sse_c1",
            "Havoc Dreadmane",
            EchoCost::Cost1,
            "Sun-sinking Eclipse",
            MainStatKind::AtkPct,
            0.18,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        ));

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Dream of the Lost".to_string(), 3)),
            secondary_sonata_set: Some("Sun-sinking Eclipse".to_string()),
            secondary_sonata_pieces: Some(2),
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("large pool pruning must retain secondary Sonata species");

        assert!(results[0].echo_ids.contains(&"sse_c3".to_string()));
        assert!(results[0].echo_ids.contains(&"sse_c1".to_string()));
    }

    #[test]
    fn comb_exact_binomial_coefficients() {
        assert_eq!(comb(0, 0), 1);
        assert_eq!(comb(13, 0), 1);
        assert_eq!(comb(13, 13), 1);
        assert_eq!(comb(13, 5), 1287);
        assert_eq!(comb(12, 4), 495);
        assert_eq!(comb(11, 3), 165);
        assert_eq!(comb(10, 2), 45);
        assert_eq!(comb(8, 2), 28);
        assert_eq!(comb(5, 6), 0);
    }

    #[test]
    fn tuning_advisor_exact_combinatorial_probabilities_and_verdicts() {
        // +0 (0/5 substats, r=5, pool=13): Double Crit = 20/156 = 12.8205%
        let plus0 = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![],
            desired_substats: vec![], // defaults to [CritRate, CritDmg, AtkPct, EnergyRegen]
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+0 advice");
        assert_eq!(plus0.unlocked_slots, 0);
        assert_eq!(plus0.remaining_slots, 5);
        assert!((plus0.double_crit_probability_pct - (20.0 / 156.0 * 100.0)).abs() < 1e-9);
        assert!((plus0.at_least_one_crit_probability_pct - (825.0 / 1287.0 * 100.0)).abs() < 1e-9);
        // Hypergeometric P(j >= 3) with M=4 desired in N=13, n=5 draws:
        // (C(4,3)*C(9,2) + C(4,4)*C(9,1)) / C(13,5) = (4*36 + 1*9) / 1287 = 153 / 1287
        assert!((plus0.hit_3_plus_desired_probability_pct - (153.0 / 1287.0 * 100.0)).abs() < 1e-9);
        assert!((plus0.current_roll_value - 0.0).abs() < 1e-12);
        let expected_plus0_rv = (5.0 / 13.0)
            * (expected_rv_for_substat(SubstatKind::CritRate)
                + expected_rv_for_substat(SubstatKind::CritDmg)
                + expected_rv_for_substat(SubstatKind::AtkPct)
                + expected_rv_for_substat(SubstatKind::EnergyRegen));
        assert!((plus0.expected_final_roll_value - expected_plus0_rv).abs() < 1e-9);
        assert_eq!(plus0.beat_target_rv_probability_pct, None);
        assert_eq!(plus0.remaining_tuners, 50);
        assert_eq!(plus0.remaining_echo_exp, 142_600);
        assert_eq!(plus0.remaining_premium_tubes, 29);
        assert_eq!(plus0.verdict, TuningAdviceVerdict::Risky);

        // +5 with 0 Crit (1/5 substats, r=4, pool=12): Double Crit = 12/132 = 9.0909% -> Risky
        let plus5_no_crit = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 55.0,
            }],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::EnergyRegen,
            ],
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+5 no crit advice");
        assert_eq!(plus5_no_crit.unlocked_slots, 1);
        assert_eq!(plus5_no_crit.remaining_slots, 4);
        assert!((plus5_no_crit.double_crit_probability_pct - (12.0 / 132.0 * 100.0)).abs() < 1e-9);
        assert_eq!(plus5_no_crit.remaining_tuners, 40);
        assert_eq!(plus5_no_crit.remaining_echo_exp, 138_200);
        assert_eq!(plus5_no_crit.remaining_premium_tubes, 28);
        assert_eq!(plus5_no_crit.verdict, TuningAdviceVerdict::Risky);

        // +10 with 1 Crit (2/5 substats, r=3, pool=11): Double Crit = 3/11 = 27.2727% -> Roll
        let plus10_one_crit = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084, // RV = 0.8
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 450.0,
                },
            ],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::EnergyRegen,
            ],
            target_min_roll_value: Some(1.8), // needs j >= 2 desired hits (0.8 + 1*~0.783 < 1.8 <= 0.8 + 2*~0.783)
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+10 1 crit advice");
        assert_eq!(plus10_one_crit.unlocked_slots, 2);
        assert_eq!(plus10_one_crit.remaining_slots, 3);
        assert!((plus10_one_crit.double_crit_probability_pct - (3.0 / 11.0 * 100.0)).abs() < 1e-9);
        assert!((plus10_one_crit.at_least_one_crit_probability_pct - 100.0).abs() < 1e-9);
        // Remaining pool = 11, missing desired = 3 (CD, ATK%, ER), non-desired = 8, draws = 3.
        // P(j >= 2) = (C(3,2)*C(8,1) + C(3,3)*C(8,0)) / C(11,3) = (24 + 1) / 165 = 25 / 165
        let expected_j_ge_2 = 25.0 / 165.0 * 100.0;
        assert!(
            (plus10_one_crit.hit_3_plus_desired_probability_pct - expected_j_ge_2).abs() < 1e-9
        );
        assert!(
            (plus10_one_crit
                .beat_target_rv_probability_pct
                .expect("target rv prob")
                - expected_j_ge_2)
                .abs()
                < 1e-9
        );
        assert!((plus10_one_crit.current_roll_value - 0.8).abs() < 1e-9);
        let expected_plus10_rv = 0.8
            + (3.0 / 11.0)
                * (expected_rv_for_substat(SubstatKind::CritDmg)
                    + expected_rv_for_substat(SubstatKind::AtkPct)
                    + expected_rv_for_substat(SubstatKind::EnergyRegen));
        assert!((plus10_one_crit.expected_final_roll_value - expected_plus10_rv).abs() < 1e-9);
        assert_eq!(plus10_one_crit.remaining_tuners, 30);
        assert_eq!(plus10_one_crit.remaining_echo_exp, 126_100);
        assert_eq!(plus10_one_crit.remaining_premium_tubes, 26);
        assert_eq!(plus10_one_crit.verdict, TuningAdviceVerdict::Roll);

        // +15 with 0 Crit (3/5 substats, r=2, pool=10): Double Crit = 2/90 = 2.2222% -> Trash
        let plus15_zero_crit = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 450.0,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.114,
                },
            ],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::EnergyRegen,
            ],
            target_min_roll_value: Some(2.0), // impossible with max j=2 -> max expected RV ≈ 1.575 < 2.0
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+15 0 crit advice");
        assert_eq!(plus15_zero_crit.unlocked_slots, 3);
        assert_eq!(plus15_zero_crit.remaining_slots, 2);
        assert!((plus15_zero_crit.double_crit_probability_pct - (2.0 / 90.0 * 100.0)).abs() < 1e-9);
        assert!(
            (plus15_zero_crit.at_least_one_crit_probability_pct - (17.0 / 45.0 * 100.0)).abs()
                < 1e-9
        );
        assert_eq!(plus15_zero_crit.beat_target_rv_probability_pct, Some(0.0));
        assert_eq!(plus15_zero_crit.remaining_tuners, 20);
        assert_eq!(plus15_zero_crit.remaining_echo_exp, 103_000);
        assert_eq!(plus15_zero_crit.remaining_premium_tubes, 21);
        assert_eq!(plus15_zero_crit.verdict, TuningAdviceVerdict::Trash);
        assert!(plus15_zero_crit.rationale.contains("+15"));
        assert!(plus15_zero_crit.rationale.contains("2.2%"));

        // +20 with 2 Crits (4/5 substats, r=1, pool=9): Double Crit = 100.0% -> Roll
        let plus20_double_crit = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 450.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 55.0,
                },
            ],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::EnergyRegen,
            ],
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 double crit advice");
        assert_eq!(plus20_double_crit.unlocked_slots, 4);
        assert_eq!(plus20_double_crit.remaining_slots, 1);
        assert!((plus20_double_crit.double_crit_probability_pct - 100.0).abs() < 1e-9);
        assert!((plus20_double_crit.at_least_one_crit_probability_pct - 100.0).abs() < 1e-9);
        assert_eq!(plus20_double_crit.remaining_tuners, 10);
        assert_eq!(plus20_double_crit.remaining_echo_exp, 63_500);
        assert_eq!(plus20_double_crit.remaining_premium_tubes, 13);
        assert_eq!(plus20_double_crit.verdict, TuningAdviceVerdict::Roll);

        // +25 (5/5 substats, r=0): Complete, 0 tuners, 0 tubes
        let plus25_complete = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.090,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.096,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
            ],
            desired_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
                SubstatKind::EnergyRegen,
            ],
            target_min_roll_value: Some(2.5),
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect("+25 complete advice");
        assert_eq!(plus25_complete.unlocked_slots, 5);
        assert_eq!(plus25_complete.remaining_slots, 0);
        assert!((plus25_complete.double_crit_probability_pct - 100.0).abs() < 1e-9);
        assert!((plus25_complete.hit_3_plus_desired_probability_pct - 100.0).abs() < 1e-9);
        assert_eq!(plus25_complete.beat_target_rv_probability_pct, Some(100.0));
        assert!(
            (plus25_complete.expected_final_roll_value - plus25_complete.current_roll_value).abs()
                < 1e-12
        );
        assert_eq!(plus25_complete.remaining_tuners, 0);
        assert_eq!(plus25_complete.remaining_echo_exp, 0);
        assert_eq!(plus25_complete.remaining_premium_tubes, 0);
        assert_eq!(plus25_complete.verdict, TuningAdviceVerdict::Complete);
    }

    #[test]
    fn tuning_advisor_rejects_invalid_inputs() {
        // Duplicate substats
        let dup_err = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
            ],
            desired_substats: vec![SubstatKind::CritRate, SubstatKind::CritDmg],
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect_err("duplicate substat must fail");
        assert!(matches!(dup_err, DomainError::DuplicateSubstat { .. }));

        // More than 5 substats
        let too_many_err = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.090,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.096,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 450.0,
                },
            ],
            desired_substats: vec![],
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect_err("6 substats must fail");
        assert!(matches!(
            too_many_err,
            DomainError::TooManySubstats { count: 6, .. }
        ));

        // Negative substat value
        let neg_err = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: -0.05,
            }],
            desired_substats: vec![],
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect_err("negative substat value must fail");
        assert!(matches!(
            neg_err,
            DomainError::InvalidStat {
                field: "substat_value",
                ..
            }
        ));

        // Non-finite target RV
        let bad_target = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![],
            desired_substats: vec![],
            target_min_roll_value: Some(f64::NAN),
            strategy: TuningStrategyProfile::default(),
            ..EchoTuningAdviceInput::default()
        })
        .expect_err("NaN target RV must fail");
        assert!(matches!(
            bad_target,
            DomainError::InvalidStat {
                field: "target_min_roll_value",
                ..
            }
        ));
    }

    fn sample_triage_resonators() -> Vec<EchoResonatorProfile> {
        vec![
            EchoResonatorProfile {
                id: "jinhsi".to_string(),
                name: "Jinhsi".to_string(),
                element: Element::Spectro,
                scaling_stat: ScalingStat::Atk,
                primary_damage_kind: DamageKind::Skill,
                is_support: false,
                preferred_sonata_names: vec!["Celestial Light".to_string()],
                preferred_substats: vec![
                    SubstatKind::CritRate,
                    SubstatKind::CritDmg,
                    SubstatKind::AtkPct,
                    SubstatKind::SkillDmgPct,
                    SubstatKind::EnergyRegen,
                ],
            },
            EchoResonatorProfile {
                id: "phrolova".to_string(),
                name: "Phrolova".to_string(),
                element: Element::Havoc,
                scaling_stat: ScalingStat::Atk,
                primary_damage_kind: DamageKind::Skill,
                is_support: false,
                preferred_sonata_names: vec![
                    "Dream of the Lost".to_string(),
                    "Sun-sinking Eclipse".to_string(),
                ],
                preferred_substats: vec![
                    SubstatKind::CritRate,
                    SubstatKind::CritDmg,
                    SubstatKind::AtkPct,
                    SubstatKind::SkillDmgPct,
                ],
            },
            EchoResonatorProfile {
                id: "cartethyia".to_string(),
                name: "Cartethyia".to_string(),
                element: Element::Aero,
                scaling_stat: ScalingStat::Hp,
                primary_damage_kind: DamageKind::Basic,
                is_support: false,
                preferred_sonata_names: vec!["Windward Pilgrimage".to_string()],
                preferred_substats: vec![
                    SubstatKind::CritRate,
                    SubstatKind::CritDmg,
                    SubstatKind::HpPct,
                    SubstatKind::BasicDmgPct,
                    SubstatKind::EnergyRegen,
                ],
            },
            EchoResonatorProfile {
                id: "mornye".to_string(),
                name: "Mornye".to_string(),
                element: Element::Fusion,
                scaling_stat: ScalingStat::Def,
                primary_damage_kind: DamageKind::Liberation,
                is_support: true,
                preferred_sonata_names: vec!["Halo of Starry Radiance".to_string()],
                preferred_substats: vec![
                    SubstatKind::EnergyRegen,
                    SubstatKind::DefPct,
                    SubstatKind::CritDmg,
                ],
            },
            EchoResonatorProfile {
                id: "changli".to_string(),
                name: "Changli".to_string(),
                element: Element::Fusion,
                scaling_stat: ScalingStat::Atk,
                primary_damage_kind: DamageKind::Skill,
                is_support: false,
                preferred_sonata_names: vec!["Molten Rift".to_string()],
                preferred_substats: vec![
                    SubstatKind::CritRate,
                    SubstatKind::CritDmg,
                    SubstatKind::AtkPct,
                    SubstatKind::SkillDmgPct,
                    SubstatKind::EnergyRegen,
                ],
            },
            EchoResonatorProfile {
                id: "shorekeeper".to_string(),
                name: "Shorekeeper".to_string(),
                element: Element::Spectro,
                scaling_stat: ScalingStat::Hp,
                primary_damage_kind: DamageKind::Intro,
                is_support: true,
                preferred_sonata_names: vec!["Rejuvenating Glow".to_string()],
                preferred_substats: vec![
                    SubstatKind::EnergyRegen,
                    SubstatKind::HpPct,
                    SubstatKind::CritDmg,
                ],
            },
        ]
    }

    fn sample_sonata_elements() -> HashMap<String, Option<Element>> {
        HashMap::from([
            ("Celestial Light".to_string(), Some(Element::Spectro)),
            ("Molten Rift".to_string(), Some(Element::Fusion)),
            ("Dream of the Lost".to_string(), None),
            ("Sun-sinking Eclipse".to_string(), Some(Element::Havoc)),
            ("Windward Pilgrimage".to_string(), Some(Element::Aero)),
            ("Halo of Starry Radiance".to_string(), None),
            ("Rejuvenating Glow".to_string(), None),
        ])
    }

    #[test]
    fn triage_discards_off_element_cost3_and_warns_if_locked() {
        let resonators = sample_triage_resonators();
        let sonata_elements = sample_sonata_elements();

        let unlocked_mismatch = make_echo(
            "off-elem-1",
            "Violet-Feathered Heron",
            EchoCost::Cost3,
            "Molten Rift",
            MainStatKind::ElementalDmg(Element::Aero),
            0.30,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.186,
                },
            ],
        );

        let mut locked_mismatch = unlocked_mismatch.clone();
        locked_mismatch.id = "off-elem-locked".to_string();
        locked_mismatch.locked_by_resonator = Some("changli".to_string());

        let summary = triage_echo_inventory(
            &[unlocked_mismatch, locked_mismatch],
            &resonators,
            &sonata_elements,
        );

        assert_eq!(summary.total_evaluated, 2);
        assert_eq!(summary.discard_count, 1);
        assert_eq!(summary.situational_count, 1);

        let discarded = summary
            .items
            .iter()
            .find(|item| item.echo_id == "off-elem-1")
            .expect("unlocked mismatch item");
        assert_eq!(discarded.verdict, EchoTriageVerdict::Discard);
        assert!(!discarded.main_stat_matches_sonata);
        assert!(discarded.top_fits.is_empty());

        let locked = summary
            .items
            .iter()
            .find(|item| item.echo_id == "off-elem-locked")
            .expect("locked mismatch item");
        assert_eq!(locked.verdict, EchoTriageVerdict::Situational);
        assert!(!locked.main_stat_matches_sonata);
        assert!(locked.reason.contains("verrouillé"));
    }

    #[test]
    fn triage_keeps_double_crit_dream_of_the_lost_for_phrolova() {
        let resonators = sample_triage_resonators();
        let sonata_elements = sample_sonata_elements();

        let phrolova_piece = make_echo(
            "hecate-1",
            "Hecate",
            EchoCost::Cost4,
            "Dream of the Lost",
            MainStatKind::CritDmg,
            0.44,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.198,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.094,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.101,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
            ],
        );

        let summary = triage_echo_inventory(&[phrolova_piece], &resonators, &sonata_elements);
        assert_eq!(summary.keep_count, 1);
        let item = &summary.items[0];
        assert_eq!(item.verdict, EchoTriageVerdict::Keep);
        assert!(item.has_double_crit);
        assert!(item.main_stat_matches_sonata);
        assert!(item.quality_score >= 80.0);
        assert!(!item.top_fits.is_empty());
        assert_eq!(item.top_fits[0].resonator_id, "phrolova");
        assert!(item.top_fits[0].fit_score >= 90.0);
    }

    #[test]
    fn triage_matches_hp_cost1_windward_to_cartethyia_and_def_cost1_halo_to_mornye() {
        let resonators = sample_triage_resonators();
        let sonata_elements = sample_sonata_elements();

        let cartethyia_base = make_echo(
            "cart-hp-0",
            "Whisperin Core",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::HpPct,
            0.228,
            vec![],
        );

        let cartethyia_maxed = make_echo(
            "cart-hp-25",
            "Galespirit",
            EchoCost::Cost1,
            "Windward Pilgrimage",
            MainStatKind::HpPct,
            0.228,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.087,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.174,
                },
                SubstatRoll {
                    kind: SubstatKind::HpPct,
                    value: 0.094,
                },
                SubstatRoll {
                    kind: SubstatKind::BasicDmgPct,
                    value: 0.094,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 430.0,
                },
            ],
        );

        let mornye_piece = make_echo(
            "mornye-def-25",
            "Starlight Sprite",
            EchoCost::Cost1,
            "Halo of Starry Radiance",
            MainStatKind::DefPct,
            0.18,
            vec![
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.124,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.128,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 390.0,
                },
            ],
        );

        let orphan_def = make_echo(
            "orphan-def-1",
            "Fusion Prism",
            EchoCost::Cost1,
            "Molten Rift",
            MainStatKind::DefPct,
            0.18,
            vec![],
        );

        let summary = triage_echo_inventory(
            &[cartethyia_base, cartethyia_maxed, mornye_piece, orphan_def],
            &resonators,
            &sonata_elements,
        );

        assert_eq!(summary.total_evaluated, 4);
        assert_eq!(summary.keep_count, 2);
        assert_eq!(summary.upgrade_count, 1);
        assert_eq!(summary.discard_count, 1);

        let cart_upgrade = summary
            .items
            .iter()
            .find(|i| i.echo_id == "cart-hp-0")
            .expect("cartethyia +0 item");
        assert_eq!(cart_upgrade.verdict, EchoTriageVerdict::UpgradeCandidate);
        assert_eq!(cart_upgrade.top_fits[0].resonator_id, "cartethyia");

        let cart_keep = summary
            .items
            .iter()
            .find(|i| i.echo_id == "cart-hp-25")
            .expect("cartethyia +25 item");
        assert_eq!(cart_keep.verdict, EchoTriageVerdict::Keep);
        assert_eq!(cart_keep.top_fits[0].resonator_id, "cartethyia");

        let mornye_item = summary
            .items
            .iter()
            .find(|i| i.echo_id == "mornye-def-25")
            .expect("mornye +25 item");
        assert_eq!(mornye_item.verdict, EchoTriageVerdict::Keep);
        assert_eq!(mornye_item.top_fits[0].resonator_id, "mornye");

        let orphan_item = summary
            .items
            .iter()
            .find(|i| i.echo_id == "orphan-def-1")
            .expect("orphan def item");
        assert_eq!(orphan_item.verdict, EchoTriageVerdict::Discard);
        assert!(!orphan_item.main_stat_matches_sonata);
    }

    #[test]
    fn triage_discards_weak_maxed_zero_crit_dps_piece_and_healing_on_offensive_set() {
        let resonators = sample_triage_resonators();
        let sonata_elements = sample_sonata_elements();

        let weak_dps = make_echo(
            "weak-jue-25",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::HpPct,
                    value: 0.086,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.109,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 390.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 40.0,
                },
                SubstatRoll {
                    kind: SubstatKind::BasicDmgPct,
                    value: 0.079,
                },
            ],
        );

        let healing_on_dps = make_echo(
            "heal-molten",
            "Inferno Rider",
            EchoCost::Cost4,
            "Molten Rift",
            MainStatKind::HealingBonus,
            0.264,
            vec![],
        );

        let summary =
            triage_echo_inventory(&[weak_dps, healing_on_dps], &resonators, &sonata_elements);
        assert_eq!(summary.discard_count, 2);

        let weak_item = summary
            .items
            .iter()
            .find(|i| i.echo_id == "weak-jue-25")
            .expect("weak dps item");
        assert_eq!(weak_item.verdict, EchoTriageVerdict::Discard);
        assert!(!weak_item.has_double_crit);
        assert!(weak_item.quality_score < 45.0);

        let heal_item = summary
            .items
            .iter()
            .find(|i| i.echo_id == "heal-molten")
            .expect("healing on dps item");
        assert_eq!(heal_item.verdict, EchoTriageVerdict::Discard);
        assert!(!heal_item.main_stat_matches_sonata);
    }

    #[test]
    fn substat_legal_roll_values_cover_all_13_kinds_and_snap_ocr_conservatively() {
        let all_kinds = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::HpPct,
            SubstatKind::DefPct,
            SubstatKind::FlatAtk,
            SubstatKind::FlatHp,
            SubstatKind::FlatDef,
            SubstatKind::EnergyRegen,
            SubstatKind::BasicDmgPct,
            SubstatKind::HeavyDmgPct,
            SubstatKind::SkillDmgPct,
            SubstatKind::LiberationDmgPct,
        ];

        for kind in all_kinds {
            let tiers = kind.legal_roll_values();
            assert!(!tiers.is_empty(), "{kind:?} must have legal roll tiers");
            // Strictly ascending tiers, and every exact tier snaps to itself.
            for pair in tiers.windows(2) {
                assert!(
                    pair[0] < pair[1],
                    "{kind:?} tiers must be strictly ascending"
                );
            }
            for &tier in tiers {
                assert_eq!(
                    kind.snap_ocr_value(tier),
                    Some(tier),
                    "{kind:?} exact tier {tier} must snap to itself"
                );
            }
        }

        // Exact tier counts match canonical 5-star WuWa tables.
        assert_eq!(SubstatKind::CritRate.legal_roll_values().len(), 8);
        assert_eq!(SubstatKind::CritDmg.legal_roll_values().len(), 8);
        assert_eq!(
            SubstatKind::FlatAtk.legal_roll_values(),
            &[30.0, 40.0, 50.0, 60.0]
        );
        assert_eq!(
            SubstatKind::FlatDef.legal_roll_values(),
            &[40.0, 50.0, 60.0, 70.0]
        );
        assert_eq!(
            SubstatKind::FlatHp.legal_roll_values(),
            &[320.0, 360.0, 390.0, 430.0, 470.0, 510.0, 540.0, 580.0]
        );

        // Small unique OCR glitches snap cleanly.
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(0.082), Some(0.081));
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(0.104), Some(0.105));
        assert_eq!(SubstatKind::AtkPct.snap_ocr_value(0.080), Some(0.079));
        assert_eq!(SubstatKind::FlatHp.snap_ocr_value(321.0), Some(320.0));
        assert_eq!(SubstatKind::FlatHp.snap_ocr_value(472.0), Some(470.0));
        assert_eq!(SubstatKind::FlatAtk.snap_ocr_value(51.0), Some(50.0));

        // Equidistant midpoints, custom values, and non-finite inputs must NOT be mangled.
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(0.084), None);
        assert_eq!(SubstatKind::CritDmg.snap_ocr_value(0.168), None);
        assert_eq!(SubstatKind::FlatHp.snap_ocr_value(450.0), None);
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(0.22), None);
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(f64::NAN), None);
        assert_eq!(SubstatKind::CritRate.snap_ocr_value(f64::INFINITY), None);
    }

    #[test]
    fn tuning_strategy_profiles_diverge_on_plus10_and_plus20_with_exact_net_recycle_math() {
        let desired = vec![
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
        ];

        // +0 checkpoints: Balanced/FastBuild -> +10 (16,500 EXP / 20 Tuners); SaveExp/SaveTuners -> +5 (4,400 EXP / 10 Tuners)
        let plus0_save_exp = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![],
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::SaveExp,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+0 save exp");
        assert_eq!(plus0_save_exp.verdict, TuningAdviceVerdict::Roll);
        assert_eq!(plus0_save_exp.recommended_next_level, 5);
        assert_eq!(plus0_save_exp.next_step_exp, 4_400);
        assert_eq!(plus0_save_exp.next_step_tuners, 10);
        assert_eq!(plus0_save_exp.invested_echo_exp, 0);
        assert_eq!(plus0_save_exp.invested_tuners, 0);
        assert_eq!(plus0_save_exp.net_exp_loss_if_recycled_now, 0);
        assert_eq!(plus0_save_exp.net_tuners_loss_if_recycled_now, 0);

        let plus0_fast = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: vec![],
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::FastBuild,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+0 fast build");
        assert_eq!(plus0_fast.verdict, TuningAdviceVerdict::Roll);
        assert_eq!(plus0_fast.recommended_next_level, 10);
        assert_eq!(plus0_fast.next_step_exp, 16_500);
        assert_eq!(plus0_fast.next_step_tuners, 20);

        // +10 with 0 Crit & 1 desired (ATK% + Flat HP):
        // SaveExp / SaveTuners / MinMaxDoubleCrit -> Trash (0); Balanced -> Risky (+15); FastBuild -> Roll (+15)
        let plus10_subs = vec![
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.090,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 430.0,
            },
        ];

        for strict_profile in [
            TuningStrategyProfile::SaveExp,
            TuningStrategyProfile::SaveTuners,
            TuningStrategyProfile::MinMaxDoubleCrit,
        ] {
            let res = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
                current_substats: plus10_subs.clone(),
                desired_substats: desired.clone(),
                target_min_roll_value: None,
                strategy: strict_profile,
                ..EchoTuningAdviceInput::default()
            })
            .expect("+10 strict profile");
            assert_eq!(res.strategy, strict_profile);
            assert_eq!(res.verdict, TuningAdviceVerdict::Trash);
            assert_eq!(res.recommended_next_level, 0);
            assert_eq!(res.next_step_exp, 0);
            assert_eq!(res.next_step_tuners, 0);
            assert_eq!(res.invested_echo_exp, 16_500);
            assert_eq!(res.invested_tuners, 20);
            // 75% EXP refund -> 25% net loss (16,500 - 12,375 = 4,125)
            assert_eq!(res.net_exp_loss_if_recycled_now, 4_125);
            // 30% Tuner refund -> 70% net loss (20 - 6 = 14)
            assert_eq!(res.net_tuners_loss_if_recycled_now, 14);
            assert!(!res.strategy_note.is_empty());
        }

        let plus10_balanced = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus10_subs.clone(),
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::Balanced,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+10 balanced");
        assert_eq!(plus10_balanced.verdict, TuningAdviceVerdict::Risky);
        assert_eq!(plus10_balanced.recommended_next_level, 15);
        assert_eq!(plus10_balanced.next_step_exp, 39_600 - 16_500);
        assert_eq!(plus10_balanced.next_step_tuners, 10);

        let plus10_fast = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus10_subs,
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::FastBuild,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+10 fast build");
        assert_eq!(plus10_fast.verdict, TuningAdviceVerdict::Roll);
        assert_eq!(plus10_fast.recommended_next_level, 15);
        assert_eq!(plus10_fast.next_step_exp, 23_100);
        assert_eq!(plus10_fast.next_step_tuners, 10);

        // +20 with 1 Crit & 1 desired (CritRate + 3 dead stats) — brutal 63,500 EXP wall:
        // SaveExp -> Trash (0); Balanced/SaveTuners/MinMax -> Risky (+25); FastBuild -> Roll (+25)
        let plus20_one_crit_only = vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.087,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 390.0,
            },
            SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 50.0,
            },
            SubstatRoll {
                kind: SubstatKind::DefPct,
                value: 0.109,
            },
        ];

        let p20_save_exp = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus20_one_crit_only.clone(),
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::SaveExp,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 save exp");
        assert_eq!(p20_save_exp.verdict, TuningAdviceVerdict::Trash);
        assert_eq!(p20_save_exp.recommended_next_level, 0);
        assert_eq!(p20_save_exp.next_step_exp, 0);
        assert_eq!(p20_save_exp.next_step_tuners, 0);
        assert_eq!(p20_save_exp.invested_echo_exp, 79_100);
        assert_eq!(p20_save_exp.invested_tuners, 40);
        // 79,100 - (79,100 * 75 / 100) = 79,100 - 59,325 = 19,775
        assert_eq!(p20_save_exp.net_exp_loss_if_recycled_now, 19_775);
        // 40 - (40 * 30 / 100) = 40 - 12 = 28
        assert_eq!(p20_save_exp.net_tuners_loss_if_recycled_now, 28);

        let p20_balanced = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus20_one_crit_only.clone(),
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::Balanced,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 balanced");
        assert_eq!(p20_balanced.verdict, TuningAdviceVerdict::Risky);
        assert_eq!(p20_balanced.recommended_next_level, 25);
        assert_eq!(p20_balanced.next_step_exp, 63_500);
        assert_eq!(p20_balanced.next_step_tuners, 10);
        assert!(p20_balanced.strategy_note.contains("63 500"));

        let p20_fast = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus20_one_crit_only,
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::FastBuild,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 fast build");
        assert_eq!(p20_fast.verdict, TuningAdviceVerdict::Roll);
        assert_eq!(p20_fast.recommended_next_level, 25);
        assert_eq!(p20_fast.next_step_exp, 63_500);
        assert_eq!(p20_fast.next_step_tuners, 10);

        // +20 with 1 Crit & 2 desired -> SaveExp warns Risky (+25), Balanced/FastBuild/MinMax -> Roll (+25)
        let plus20_one_crit_two_desired = vec![
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.087,
            },
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.094,
            },
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 390.0,
            },
            SubstatRoll {
                kind: SubstatKind::FlatDef,
                value: 50.0,
            },
        ];
        let p20_two_save = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus20_one_crit_two_desired.clone(),
            desired_substats: desired.clone(),
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::SaveExp,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 1 crit 2 desired save exp");
        assert_eq!(p20_two_save.verdict, TuningAdviceVerdict::Risky);
        assert_eq!(p20_two_save.recommended_next_level, 25);
        assert_eq!(p20_two_save.next_step_exp, 63_500);

        let p20_two_balanced = evaluate_echo_tuning_advice(&EchoTuningAdviceInput {
            current_substats: plus20_one_crit_two_desired,
            desired_substats: desired,
            target_min_roll_value: None,
            strategy: TuningStrategyProfile::Balanced,
            ..EchoTuningAdviceInput::default()
        })
        .expect("+20 1 crit 2 desired balanced");
        assert_eq!(p20_two_balanced.verdict, TuningAdviceVerdict::Roll);
        assert_eq!(p20_two_balanced.recommended_next_level, 25);
    }

    #[test]
    fn project_unmaxed_to_25_lets_promising_plus10_double_crit_beat_mediocre_plus25_in_optimize_echoes(
    ) {
        let desired = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
        ];

        // Canonical Lv25 main stat sanity check
        assert!(
            (canonical_lv25_main_stat_value(EchoCost::Cost4, MainStatKind::CritRate) - 0.22).abs()
                < 1e-12
        );
        assert!(
            (canonical_lv25_main_stat_value(EchoCost::Cost4, MainStatKind::CritDmg) - 0.44).abs()
                < 1e-12
        );
        assert!(
            (canonical_lv25_main_stat_value(
                EchoCost::Cost3,
                MainStatKind::ElementalDmg(Element::Spectro)
            ) - 0.30)
                .abs()
                < 1e-12
        );
        assert!(
            (canonical_lv25_main_stat_value(EchoCost::Cost1, MainStatKind::HpPct) - 0.228).abs()
                < 1e-12
        );

        // +10 Double Crit Echo (current RV = 0.084/0.105 + 0.168/0.210 = 1.60, main stat Lv10 = 11.8%)
        let promising_plus10 = make_echo(
            "jue-plus10",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.118,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
            ],
        );

        let projected = project_echo_to_lv25_ev(&promising_plus10, &desired);
        assert!(projected.validate().is_ok());
        assert!((projected.main_stat_value - 0.22).abs() < 1e-12);
        assert!(projected.substats.len() <= MAX_ECHO_SUBSTATS);
        assert!(projected.roll_value_score(&desired) > promising_plus10.roll_value_score(&desired));

        // Mediocre +25 Echo (current RV = 0.063/0.105 + 0.071/0.116 + 0.076/0.149 = 0.60 + 0.612 + 0.510 = 1.722 > 1.60)
        let mediocre_plus25 = make_echo(
            "jue-plus25",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.22,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.063,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.071,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.076,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 360.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
            ],
        );

        let inventory = vec![promising_plus10, mediocre_plus25];

        // Exact mode (default: project_unmaxed_to_25 = false): mediocre +25 wins (1.722 > 1.60)
        let exact_constraints = OptimizerConstraints {
            max_cost: 4,
            max_slots: 1,
            top_n: 2,
            ..OptimizerConstraints::default()
        };
        let exact = optimize_echoes(&inventory, &exact_constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("exact optimize");
        assert_eq!(exact[0].echo_ids, vec!["jue-plus25".to_string()]);

        // Projected Lv25 EV mode (project_unmaxed_to_25 = true): promising +10 Double Crit wins!
        let projected_constraints = OptimizerConstraints {
            project_unmaxed_to_25: true,
            ..exact_constraints
        };
        let proj_res = optimize_echoes(&inventory, &projected_constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("projected optimize");
        assert_eq!(proj_res[0].echo_ids, vec!["jue-plus10".to_string()]);
        assert!(proj_res[0].score > proj_res[1].score);
    }

    #[test]
    fn exact_expected_rv_and_untruncated_plus20_ev_projection() {
        // (a) expected_rv_for_substat(CritRate) = mean(6.3..10.5) / 10.5 = 0.084 / 0.105 = 0.800
        assert!((expected_rv_for_substat(SubstatKind::CritRate) - 0.800).abs() < 1e-12);
        assert!((expected_rv_for_substat(SubstatKind::CritDmg) - 0.800).abs() < 1e-12);
        assert!((expected_rv_for_substat(SubstatKind::AtkPct) - (0.090 / 0.116)).abs() < 1e-12);
        assert!(
            (expected_rv_for_substat(SubstatKind::EnergyRegen) - (0.096 / 0.124)).abs() < 1e-12
        );

        // (b) A +20 echo (4/5 substats, 1 remaining slot, remaining pool = 9) missing
        // CritRate + CritDmg + AtkPct MUST receive EV for ALL 3 missing desired stats!
        let plus20_echo = make_echo(
            "plus20-no-crit",
            "Jue",
            EchoCost::Cost4,
            "Celestial Light",
            MainStatKind::CritRate,
            0.185,
            vec![
                SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: 390.0,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.109,
                },
                SubstatRoll {
                    kind: SubstatKind::BasicDmgPct,
                    value: 0.079,
                },
            ],
        );
        let desired = [
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
        ];
        let projected = project_echo_to_lv25_ev(&plus20_echo, &desired);
        assert!((projected.main_stat_value - 0.22).abs() < 1e-12);
        assert_eq!(projected.substats.len(), 7); // 4 existing + all 3 missing desired!

        let hit_prob = 1.0 / 9.0;
        for kind in desired {
            let roll = projected
                .substats
                .iter()
                .find(|r| r.kind == kind)
                .unwrap_or_else(|| panic!("missing EV projection for {kind:?}"));
            let expected_val = hit_prob * kind.roll_bounds().median;
            assert!(
                (roll.value - expected_val).abs() < 1e-12,
                "EV for {kind:?}: got {}, expected {expected_val}",
                roll.value
            );
        }

        // Verify HP-scaler desired substats work in optimize_echoes_with_desired_substats
        let hp_desired = default_desired_substats_for(ScalingStat::Hp, DamageKind::Basic);
        assert!(hp_desired.contains(&SubstatKind::HpPct));
        assert!(!hp_desired.contains(&SubstatKind::AtkPct));

        let hp_plus20 = make_echo(
            "hp-plus20",
            "Reminiscence: Fleurdelys",
            EchoCost::Cost4,
            "Windward Pilgrimage",
            MainStatKind::CritRate,
            0.185,
            vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.087,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.174,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatDef,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.109,
                },
            ],
        );
        let constraints = OptimizerConstraints {
            max_cost: 4,
            max_slots: 1,
            top_n: 1,
            project_unmaxed_to_25: true,
            ..OptimizerConstraints::default()
        };
        let saw_hp_ev = std::cell::Cell::new(false);
        let res = optimize_echoes_with_desired_substats(
            &[hp_plus20],
            &constraints,
            &hp_desired,
            |loadout| {
                if loadout[0]
                    .substats
                    .iter()
                    .any(|r| r.kind == SubstatKind::HpPct && r.value > 0.0)
                {
                    saw_hp_ev.set(true);
                }
                loadout[0].roll_value_score(&hp_desired)
            },
        )
        .expect("hp scaler projection succeeds");
        assert_eq!(res.len(), 1);
        assert!(
            saw_hp_ev.get(),
            "HP scaler projection must project HpPct EV"
        );
    }

    #[test]
    fn echo_quantity_defaults_to_one_and_rejects_zero() {
        assert_eq!(default_echo_quantity(), 1);

        let mut stacked = make_echo(
            "stacked-1",
            "Thousand-Puppet Pavilion",
            EchoCost::Cost4,
            "Song of Feathered Trace",
            MainStatKind::CritRate,
            0.044,
            Vec::new(),
        );
        assert_eq!(stacked.quantity, 1);
        assert!(stacked.validate().is_ok());

        stacked.quantity = 4;
        assert!(stacked.validate().is_ok());

        stacked.quantity = 0;
        assert!(matches!(
            stacked.validate(),
            Err(DomainError::InvalidInput(msg)) if msg.contains("quantity")
        ));
    }

    #[test]
    fn stacked_stock_tuning_probability_handles_single_stack_multi_stack_and_unreachable_target() {
        // Direct math check: quantity == 1 keeps stock_beat_target_probability_pct == None
        let (q1, prob1, exp1, verdict1) = compute_stock_beat_target_metrics(Some(30.0), 1);
        assert_eq!(q1, 1);
        assert_eq!(prob1, None);
        assert!((exp1.expect("expected echoes for 30%") - 3.33).abs() < 1e-9);
        assert_eq!(verdict1, None);

        // quantity == 0 clamps to 1
        let (q0, prob0, _, verdict0) = compute_stock_beat_target_metrics(Some(30.0), 0);
        assert_eq!(q0, 1);
        assert_eq!(prob0, None);
        assert_eq!(verdict0, None);

        // quantity == 4 with single-echo p = 30% -> 1 - 0.7^4 = 75.99%, expected = 3.33
        let (q4, prob4, exp4, verdict4) = compute_stock_beat_target_metrics(Some(30.0), 4);
        assert_eq!(q4, 4);
        assert!((prob4.expect("combined prob") - 75.99).abs() < 1e-9);
        assert!((exp4.expect("expected echoes") - 3.33).abs() < 1e-9);
        let v4 = verdict4.expect("stock verdict for q=4");
        assert!(v4.contains("Stock ×4"));
        assert!(v4.contains("76.0%"));
        assert!(v4.contains("3.3"));

        // Unreachable target (p <= 0.001)
        let (qu, prob_u, exp_u, verdict_u) = compute_stock_beat_target_metrics(Some(0.05), 5);
        assert_eq!(qu, 5);
        assert!(prob_u.is_some());
        assert_eq!(exp_u, None);
        assert!(verdict_u
            .expect("unreachable verdict")
            .contains("quasi inatteignable"));

        // End-to-end via Echo helper: quantity == 1 vs quantity == 4 on a +0 Echo
        let mut echo = make_echo(
            "stack-opt",
            "Thousand-Puppet Pavilion",
            EchoCost::Cost4,
            "Song of Feathered Trace",
            MainStatKind::CritRate,
            0.044,
            Vec::new(),
        );
        let desired = vec![
            SubstatKind::CritRate,
            SubstatKind::CritDmg,
            SubstatKind::AtkPct,
            SubstatKind::EnergyRegen,
        ];
        let single_advice = evaluate_echo_tuning_advice_for_echo(
            &echo,
            desired.clone(),
            Some(2.0),
            TuningStrategyProfile::Balanced,
        )
        .expect("single echo tuning advice");
        assert_eq!(single_advice.stock_quantity, 1);
        assert_eq!(single_advice.stock_beat_target_probability_pct, None);
        assert_eq!(single_advice.stock_verdict, None);
        let single_p = single_advice
            .beat_target_rv_probability_pct
            .expect("single beat target pct");
        assert!(single_p > 0.0 && single_p < 100.0);

        echo.quantity = 4;
        let stack_advice = evaluate_echo_tuning_advice_for_echo(
            &echo,
            desired,
            Some(2.0),
            TuningStrategyProfile::Balanced,
        )
        .expect("stacked echo tuning advice");
        assert_eq!(stack_advice.stock_quantity, 4);
        let combined_p = stack_advice
            .stock_beat_target_probability_pct
            .expect("combined stack probability");
        let expected_combined =
            round_two_decimals((1.0 - (1.0 - single_p / 100.0).powi(4)) * 100.0);
        assert!((combined_p - expected_combined).abs() < 1e-9);
        assert!(combined_p > single_p);
        assert!(stack_advice
            .expected_echoes_needed_to_beat_target
            .is_some_and(|e| e > 1.0));
        assert!(stack_advice
            .stock_verdict
            .as_deref()
            .is_some_and(|v| v.contains("Stock ×4")));
    }

    #[test]
    fn optimizer_supports_1p_plus_2p_plus_2p_triple_split_with_distinct_species_and_validation() {
        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];

        let inventory = vec![
            // 1p Shadow of Shattered Dreams (Cost 4)
            make_echo(
                "sosd_c4",
                "Reminiscence - Nightmare: Adam Smasher",
                EchoCost::Cost4,
                "Shadow of Shattered Dreams",
                MainStatKind::CritDmg,
                0.44,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.093,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.186,
                    },
                ],
            ),
            // Two duplicate-species Void Thunder Cost-3 (only ONE may count toward 2p!)
            make_echo(
                "vt_c3_dup_1",
                "Flautist",
                EchoCost::Cost3,
                "Void Thunder",
                MainStatKind::ElementalDmg(Element::Electro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                }],
            ),
            make_echo(
                "vt_c3_dup_2",
                "flautist",
                EchoCost::Cost3,
                "Void Thunder",
                MainStatKind::ElementalDmg(Element::Electro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                }],
            ),
            // Distinct Void Thunder Cost-3
            make_echo(
                "vt_c3_distinct",
                "Violet-Feathered Heron",
                EchoCost::Cost3,
                "Void Thunder",
                MainStatKind::ElementalDmg(Element::Electro),
                0.30,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.075,
                }],
            ),
            // Two duplicate-species Lingering Tunes Cost-1 (only ONE may count toward 2p!)
            make_echo(
                "lt_c1_dup_1",
                "Zig Zag",
                EchoCost::Cost1,
                "Lingering Tunes",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.105,
                }],
            ),
            make_echo(
                "lt_c1_dup_2",
                "zig zag",
                EchoCost::Cost1,
                "Lingering Tunes",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.210,
                }],
            ),
            // Distinct Lingering Tunes Cost-1
            make_echo(
                "lt_c1_distinct",
                "Whiff Whaff",
                EchoCost::Cost1,
                "Lingering Tunes",
                MainStatKind::AtkPct,
                0.18,
                vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.069,
                }],
            ),
            // Godroll off-set trap that must be excluded by 1+2+2=5 exact slot constraint
            make_echo(
                "off_c1_godroll",
                "Off Set Trap",
                EchoCost::Cost1,
                "Moonlit Clouds",
                MainStatKind::AtkPct,
                0.18,
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ),
        ];

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Shadow of Shattered Dreams".to_string(), 1)),
            secondary_sonata_set: Some("Void Thunder".to_string()),
            secondary_sonata_pieces: Some(2),
            tertiary_sonata_set: Some("Lingering Tunes".to_string()),
            tertiary_sonata_pieces: Some(2),
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("1p+2p+2p triple split should solve cleanly");

        let best = &results[0];
        assert_eq!(best.echo_ids.len(), 5);
        assert_eq!(best.total_cost, 12);
        assert!(best.echo_ids.contains(&"sosd_c4".to_string()));
        assert!(best.echo_ids.contains(&"vt_c3_distinct".to_string()));
        assert_eq!(
            best.echo_ids
                .iter()
                .filter(|id| id.starts_with("vt_c3_dup_"))
                .count(),
            1
        );
        assert!(best.echo_ids.contains(&"lt_c1_distinct".to_string()));
        assert_eq!(
            best.echo_ids
                .iter()
                .filter(|id| id.starts_with("lt_c1_dup_"))
                .count(),
            1
        );
        assert!(!best.echo_ids.contains(&"off_c1_godroll".to_string()));

        // Validation: reject primary + secondary + tertiary > 5
        let over_5 = OptimizerConstraints {
            required_sonata: Some(("Shadow of Shattered Dreams".to_string(), 2)),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &over_5, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        // Validation: reject duplicate tertiary == secondary
        let dup_sec_ter = OptimizerConstraints {
            tertiary_sonata_set: Some("void_thunder".to_string()),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &dup_sec_ter, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        // Validation: reject duplicate tertiary == primary
        let dup_pri_ter = OptimizerConstraints {
            tertiary_sonata_set: Some("shadow_of_shattered_dreams".to_string()),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &dup_pri_ter, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));

        // Validation: reject empty tertiary_sonata_set and 0 tertiary pieces
        let empty_ter = OptimizerConstraints {
            tertiary_sonata_set: Some("   ".to_string()),
            ..constraints.clone()
        };
        assert!(matches!(
            optimize_echoes(&inventory, &empty_ter, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));
        let zero_ter = OptimizerConstraints {
            tertiary_sonata_pieces: Some(0),
            ..constraints
        };
        assert!(matches!(
            optimize_echoes(&inventory, &zero_ter, |_| 1.0),
            Err(DomainError::InvalidEchoConstraint(_))
        ));
    }

    #[test]
    fn optimizer_large_pool_preserves_all_three_sonata_sets_for_1p_2p_2p() {
        let desired = [SubstatKind::CritRate, SubstatKind::CritDmg];
        let mut inventory = Vec::with_capacity(42);

        // 30 high-RV Void Thunder echoes (> candidate cap 24) that would drown out 1p & tertiary
        // if Pass 2 pruning did not interleave all three Sonata sets.
        for i in 0..30usize {
            let cost = match i % 3 {
                0 => EchoCost::Cost4,
                1 => EchoCost::Cost3,
                _ => EchoCost::Cost1,
            };
            inventory.push(make_echo(
                &format!("vt_flood_{i}"),
                &format!("VT Species {i}"),
                cost,
                "Void Thunder",
                match cost {
                    EchoCost::Cost4 => MainStatKind::CritRate,
                    EchoCost::Cost3 => MainStatKind::ElementalDmg(Element::Electro),
                    EchoCost::Cost1 => MainStatKind::AtkPct,
                },
                canonical_lv25_main_stat_value(
                    cost,
                    match cost {
                        EchoCost::Cost4 => MainStatKind::CritRate,
                        EchoCost::Cost3 => MainStatKind::ElementalDmg(Element::Electro),
                        EchoCost::Cost1 => MainStatKind::AtkPct,
                    },
                ),
                vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.105,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.210,
                    },
                ],
            ));
        }

        // Modest 1p Shadow of Shattered Dreams Cost-4 + 2 distinct Lingering Tunes Cost-1
        inventory.push(make_echo(
            "adam_c4",
            "Reminiscence - Nightmare: Adam Smasher",
            EchoCost::Cost4,
            "Shadow of Shattered Dreams",
            MainStatKind::CritDmg,
            0.44,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        ));
        inventory.push(make_echo(
            "lt_c1_a",
            "Zig Zag",
            EchoCost::Cost1,
            "Lingering Tunes",
            MainStatKind::AtkPct,
            0.18,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        ));
        inventory.push(make_echo(
            "lt_c1_b",
            "Whiff Whaff",
            EchoCost::Cost1,
            "Lingering Tunes",
            MainStatKind::AtkPct,
            0.18,
            vec![SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.063,
            }],
        ));

        let constraints = OptimizerConstraints {
            max_cost: 12,
            max_slots: 5,
            required_sonata: Some(("Shadow of Shattered Dreams".to_string(), 1)),
            secondary_sonata_set: Some("Void Thunder".to_string()),
            secondary_sonata_pieces: Some(2),
            tertiary_sonata_set: Some("Lingering Tunes".to_string()),
            tertiary_sonata_pieces: Some(2),
            ..OptimizerConstraints::default()
        };

        let results = optimize_echoes(&inventory, &constraints, |loadout| {
            loadout.iter().map(|e| e.roll_value_score(&desired)).sum()
        })
        .expect("large pool 1p+2p+2p must preserve primary, secondary, and tertiary sets");

        let best = &results[0];
        assert_eq!(best.echo_ids.len(), 5);
        assert!(best.total_cost <= 12);
        assert!(best.echo_ids.contains(&"adam_c4".to_string()));
        assert!(best.echo_ids.contains(&"lt_c1_a".to_string()));
        assert!(best.echo_ids.contains(&"lt_c1_b".to_string()));
        assert_eq!(
            best.echo_ids
                .iter()
                .filter(|id| id.starts_with("vt_flood_"))
                .count(),
            2
        );
    }

    #[test]
    fn markov_double_crit_exact_hypergeometric_and_strict_monotonicity() {
        let input = EchoStrategyComparisonInput {
            goal: EchoUpgradeGoal::DoubleCrit,
            other_desired_count: 3,
            useful_substat_count: None,
            farm_difficulty: EchoFarmDifficulty::Hard,
            minutes_per_good_plus0: 3.5,
            waveplates_per_good_plus0: 45,
            stock_echo_exp: 400_000,
            stock_tuners: 250,
            owned_plus0_count: 0,
        };
        let report = compare_echo_upgrade_strategies(&input);
        assert_eq!(report.rows.len(), 5);
        assert_eq!(report.recommended_policy, EchoUpgradePolicy::FastPlus20);

        // Exact hypergeometric probability: C(2,2) * C(11,3) / C(13,5) = 165 / 1287 ≈ 12.8205%
        let exact_p = (comb(2, 2) * comb(11, 3)) as f64 / comb(13, 5) as f64;
        assert!((exact_p - (165.0 / 1287.0)).abs() < 1e-12);
        let rush = &report.rows[4];
        let fast = &report.rows[3];
        assert_eq!(rush.policy, EchoUpgradePolicy::RushPlus25);
        assert_eq!(fast.policy, EchoUpgradePolicy::FastPlus20);
        assert!((rush.success_probability_pct - 12.82).abs() < 1e-6);
        assert!((rush.expected_echoes_needed - 7.80).abs() < 1e-6);
        // FastPlus20 prunes only mathematically impossible states -> identical p_succ & echoes,
        // strictly lower EXP and Tuners!
        assert!((fast.success_probability_pct - rush.success_probability_pct).abs() < 1e-6);
        assert!((fast.expected_echoes_needed - rush.expected_echoes_needed).abs() < 1e-6);

        // Strict monotonicity in net EXP and net Tuners: +5 < +10 < +15 < +20 < +25
        for pair in report.rows.windows(2) {
            assert!(
                pair[0].expected_net_echo_exp < pair[1].expected_net_echo_exp,
                "expected net EXP to strictly increase: {:?} ({}) vs {:?} ({})",
                pair[0].policy,
                pair[0].expected_net_echo_exp,
                pair[1].policy,
                pair[1].expected_net_echo_exp
            );
            assert!(
                pair[0].expected_net_tuners < pair[1].expected_net_tuners,
                "expected net Tuners to strictly increase: {:?} ({}) vs {:?} ({})",
                pair[0].policy,
                pair[0].expected_net_tuners,
                pair[1].policy,
                pair[1].expected_net_tuners
            );
        }

        // Strict reverse monotonicity in expected_echoes_needed from +5 down to +20, then == +25
        assert!(report.rows[0].expected_echoes_needed > report.rows[1].expected_echoes_needed);
        assert!(report.rows[1].expected_echoes_needed > report.rows[2].expected_echoes_needed);
        assert!(report.rows[2].expected_echoes_needed > report.rows[3].expected_echoes_needed);
        assert!(
            (report.rows[3].expected_echoes_needed - report.rows[4].expected_echoes_needed).abs()
                < 1e-6
        );
    }

    #[test]
    fn markov_double_crit_plus_one_and_three_useful_conservation_and_ordering() {
        for goal in [
            EchoUpgradeGoal::DoubleCritPlusOne,
            EchoUpgradeGoal::ThreeUseful,
        ] {
            let input = EchoStrategyComparisonInput {
                goal,
                other_desired_count: 3,
                useful_substat_count: Some(4),
                farm_difficulty: EchoFarmDifficulty::Moderate,
                minutes_per_good_plus0: 2.0,
                waveplates_per_good_plus0: 22,
                stock_echo_exp: 500_000,
                stock_tuners: 300,
                owned_plus0_count: 0,
            };
            let report = compare_echo_upgrade_strategies(&input);
            assert_eq!(report.rows.len(), 5);
            for pair in report.rows.windows(2) {
                assert!(
                    pair[0].expected_net_echo_exp < pair[1].expected_net_echo_exp,
                    "goal {:?}: EXP should strictly increase from {:?} to {:?}",
                    goal,
                    pair[0].policy,
                    pair[1].policy
                );
                assert!(
                    pair[0].expected_echoes_needed >= pair[1].expected_echoes_needed,
                    "goal {:?}: echoes should decrease from {:?} to {:?}",
                    goal,
                    pair[0].policy,
                    pair[1].policy
                );
            }
            // Verify probability conservation (p_succ + sum(fail_at) == 1.0) on every policy
            for policy in EchoUpgradePolicy::CONCRETE_POLICIES {
                let (p_succ, fail_at) = match goal {
                    EchoUpgradeGoal::ThreeUseful => markov_dp_three_useful(policy, 4),
                    _ => markov_dp_crit_goal(policy, goal, 3),
                };
                let total_prob: f64 = p_succ + fail_at.iter().sum::<f64>();
                assert!(
                    (total_prob - 1.0).abs() < 1e-12,
                    "probability conservation violated for {:?}/{:?}: {}",
                    goal,
                    policy,
                    total_prob
                );
            }
        }
    }

    #[test]
    fn recommend_auto_policy_adapts_to_stock_and_farm_difficulty() {
        // Low stock + VeryEasy (Boss/Nest) -> UltraEcoPlus5
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::VeryEasy, 100_000, 80, 0),
            EchoUpgradePolicy::UltraEcoPlus5
        );
        // Low stock + Hard but >= 6 owned +0 -> UltraEcoPlus5
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Hard, 100_000, 80, 6),
            EchoUpgradePolicy::UltraEcoPlus5
        );
        // Low stock + Hard with few owned +0 -> EcoPlus10
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Hard, 100_000, 80, 2),
            EchoUpgradePolicy::EcoPlus10
        );
        // Moderate stock -> VeryEasy: EcoPlus10, Easy/Moderate: BalancedPlus15, Hard: FastPlus20
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::VeryEasy, 400_000, 250, 0),
            EchoUpgradePolicy::EcoPlus10
        );
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Easy, 400_000, 250, 0),
            EchoUpgradePolicy::BalancedPlus15
        );
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Moderate, 400_000, 250, 0),
            EchoUpgradePolicy::BalancedPlus15
        );
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Hard, 400_000, 250, 0),
            EchoUpgradePolicy::FastPlus20
        );
        // Abundant stock -> VeryEasy: BalancedPlus15, others: FastPlus20 (never RushPlus25)
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::VeryEasy, 1_500_000, 800, 0),
            EchoUpgradePolicy::BalancedPlus15
        );
        assert_eq!(
            recommend_auto_policy(EchoFarmDifficulty::Hard, 1_500_000, 800, 0),
            EchoUpgradePolicy::FastPlus20
        );
    }

    #[test]
    fn classify_slot_farm_source_covers_boss_nest_tacet_and_overworld() {
        // Any Cost-4 is NightmareBoss / VeryEasy / 0 WP
        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Celestial Light",
            EchoCost::Cost4,
            &MainStatKind::CritRate,
            Some(EchoFarmSource::TacetFieldOrGateways),
        );
        assert_eq!(src, EchoFarmSource::NightmareBoss);
        assert_eq!(diff, EchoFarmDifficulty::VeryEasy);
        assert!((mins - 1.8).abs() < 1e-6);
        assert_eq!(wp, 0);

        // Nightmare Nest Cost-3 Elemental is still VeryEasy / 0 WP
        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Dream of the Lost",
            EchoCost::Cost3,
            &MainStatKind::ElementalDmg(Element::Havoc),
            Some(EchoFarmSource::NightmareNest),
        );
        assert_eq!(src, EchoFarmSource::NightmareNest);
        assert_eq!(diff, EchoFarmDifficulty::VeryEasy);
        assert!((mins - 0.9).abs() < 1e-6);
        assert_eq!(wp, 0);

        // Legacy Tacet Field Cost-3 Elemental is Hard / 45 WP
        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Sun-sinking Eclipse",
            EchoCost::Cost3,
            &MainStatKind::ElementalDmg(Element::Havoc),
            Some(EchoFarmSource::TacetFieldOrGateways),
        );
        assert_eq!(src, EchoFarmSource::TacetFieldOrGateways);
        assert_eq!(diff, EchoFarmDifficulty::Hard);
        assert!((mins - 3.5).abs() < 1e-6);
        assert_eq!(wp, 45);

        // Legacy Tacet Field Cost-1 ATK% is Easy / 22 WP
        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Sun-sinking Eclipse",
            EchoCost::Cost1,
            &MainStatKind::AtkPct,
            Some(EchoFarmSource::TacetFieldOrGateways),
        );
        assert_eq!(src, EchoFarmSource::TacetFieldOrGateways);
        assert_eq!(diff, EchoFarmDifficulty::Easy);
        assert!((mins - 1.5).abs() < 1e-6);
        assert_eq!(wp, 22);

        // Overworld Route Cost-3 Elemental -> Hard 6.0 min 0 WP; Cost-1 -> Moderate 3.0 min 0 WP
        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Celestial Light",
            EchoCost::Cost3,
            &MainStatKind::ElementalDmg(Element::Spectro),
            Some(EchoFarmSource::OverworldRoute),
        );
        assert_eq!(src, EchoFarmSource::OverworldRoute);
        assert_eq!(diff, EchoFarmDifficulty::Hard);
        assert!((mins - 6.0).abs() < 1e-6);
        assert_eq!(wp, 0);

        let (src, diff, mins, wp) = classify_slot_farm_source(
            "Celestial Light",
            EchoCost::Cost1,
            &MainStatKind::AtkPct,
            Some(EchoFarmSource::OverworldRoute),
        );
        assert_eq!(src, EchoFarmSource::OverworldRoute);
        assert_eq!(diff, EchoFarmDifficulty::Moderate);
        assert!((mins - 3.0).abs() < 1e-6);
        assert_eq!(wp, 0);
    }
}
