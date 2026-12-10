//! Versioned static JSON game datasets and strict schema loader.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use wuwa_domain::echo::{EchoCost, EchoFarmSource, SubstatKind};
use wuwa_domain::error::DomainError;
use wuwa_domain::model::{DamageKind, Element, ResonatorStats, ScalingStat, WeaponStats};
use wuwa_domain::stats::ActiveBuffs;
use wuwa_domain::theorycraft::CanonicalRotationProfile;

use crate::error::DataError;

const SONATA_SETS_FILE: &str = "sonata_sets.json";
const RESONATORS_FILE: &str = "resonators.json";
const WEAPONS_FILE: &str = "weapons.json";
const TOA_FLOORS_FILE: &str = "toa_floors.json";
const ECHOES_FILE: &str = "echoes.json";
const ROTATIONS_FILE: &str = "rotations.json";

/// Canonical Wuthering Waves weapon class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WeaponType {
    /// Broadblade.
    Broadblade,
    /// Sword.
    Sword,
    /// Pistols.
    Pistols,
    /// Gauntlets.
    Gauntlets,
    /// Rectifier.
    Rectifier,
}

impl WeaponType {
    /// Returns the canonical display label matching `weapons.json` (e.g. `"Broadblade"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Broadblade => "Broadblade",
            Self::Sword => "Sword",
            Self::Pistols => "Pistols",
            Self::Gauntlets => "Gauntlets",
            Self::Rectifier => "Rectifier",
        }
    }
}

impl fmt::Display for WeaponType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Static definition of a Wuthering Waves Echo species.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EchoSpeciesDefinition {
    /// Stable unique identifier (e.g., `"reminiscence_fenrico"`).
    pub id: String,
    /// Canonical display name (e.g., `"Reminiscence: Fenrico"`).
    pub name: String,
    /// Equip cost tier (`1`, `3`, or `4`).
    pub cost: u8,
    /// Legal Sonata set IDs this Echo species can drop with (must exist in `sonata_sets.json`).
    pub sonata_set_ids: Vec<String>,
}

impl EchoSpeciesDefinition {
    /// Converts the numeric `cost` field (`1`, `3`, or `4`) into [`EchoCost`].
    #[must_use]
    pub const fn echo_cost(&self) -> Option<EchoCost> {
        match self.cost {
            1 => Some(EchoCost::Cost1),
            3 => Some(EchoCost::Cost3),
            4 => Some(EchoCost::Cost4),
            _ => None,
        }
    }
}

/// Static definition of a Wuthering Waves Echo Sonata set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SonataSetDefinition {
    /// Stable unique identifier (e.g., `"celestial_light"`).
    pub id: String,
    /// Display name (e.g., `"Celestial Light"`).
    pub name: String,
    /// Two-piece set bonus description.
    pub two_piece_effect: String,
    /// Five-piece set bonus description.
    pub five_piece_effect: String,
    /// Primary element boosted by this Sonata set, if element-specific.
    pub element_bonus: Option<Element>,
    /// Primary farming source for `+0` Echoes of this set (`"nightmare_nest"`, `"nightmare_boss"`, `"tacet_field_or_gateways"`, `"overworld_route"`).
    #[serde(default)]
    pub farm_source: Option<String>,
}

impl SonataSetDefinition {
    /// Returns `true` when this is a 1-piece Sonata set (e.g., `"Shadow of Shattered Dreams"`).
    #[must_use]
    pub fn is_one_piece_set(&self) -> bool {
        self.two_piece_effect.starts_with("1-Piece Set")
            || self.five_piece_effect.starts_with("1-Piece Set")
    }

    /// Returns `true` when this is a 3-piece Sonata set (e.g., `"Dream of the Lost"`).
    #[must_use]
    pub fn is_three_piece_set(&self) -> bool {
        self.two_piece_effect.starts_with("3-Piece Set")
            || self.five_piece_effect.starts_with("3-Piece Set")
    }

    /// Parses the optional `farm_source` metadata string into [`EchoFarmSource`].
    #[must_use]
    pub fn echo_farm_source(&self) -> Option<EchoFarmSource> {
        self.farm_source
            .as_deref()
            .and_then(EchoFarmSource::from_str_key)
    }
}

fn default_scaling_stat() -> ScalingStat {
    ScalingStat::Atk
}

fn default_primary_damage_kind() -> DamageKind {
    DamageKind::Skill
}

fn default_role() -> String {
    "Main DPS".to_string()
}

fn default_recommended_er_pct() -> f64 {
    120.0
}

fn default_recommended_layout() -> String {
    "4-3-3-1-1".to_string()
}

/// Static definition of a playable Resonator at Level 90 plus key skill multipliers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResonatorDefinition {
    /// Stable unique identifier (e.g., `"jinhsi"`).
    pub id: String,
    /// Display name (e.g., `"Jinhsi"`).
    pub name: String,
    /// Resonator's elemental attribute.
    pub element: Element,
    /// Star rarity (`1..=5`, typically 4 or 5).
    pub rarity: u8,
    /// Canonical weapon class wielded by this Resonator (e.g., `Broadblade`, `Rectifier`).
    #[serde(default)]
    pub weapon_type: Option<WeaponType>,
    /// Level-90 base statistics used by the damage engine.
    pub base_stats_lvl90: ResonatorStats,
    /// Named skill motion values / multipliers as non-negative decimals.
    pub skill_multipliers: BTreeMap<String, f64>,
    /// Optional summary note describing this Resonator's Outro buff applied to the next Resonator.
    #[serde(default)]
    pub outro_buff_note: Option<String>,
    /// Numeric Outro buffs applied to the incoming Main DPS (defaults to zeroed buffs).
    #[serde(default)]
    pub outro_buffs: ActiveBuffs,
    /// Primary stat scaling this Resonator's kit (defaults to `Atk`).
    #[serde(default = "default_scaling_stat")]
    pub scaling_stat: ScalingStat,
    /// Primary damage classification of this Resonator's main damage profile (defaults to `Skill`).
    #[serde(default = "default_primary_damage_kind")]
    pub primary_damage_kind: DamageKind,
    /// Combat role label (e.g., `"Main DPS"`, `"Sub-DPS"`, `"Support"`).
    #[serde(default = "default_role")]
    pub role: String,
    /// Recommended total Energy Regen percentage target (e.g., `120.0` for 120%).
    #[serde(default = "default_recommended_er_pct")]
    pub recommended_er_pct: f64,
    /// Recommended Echo cost layout (e.g., `"4-3-3-1-1"` or `"4-4-1-1-1"`).
    #[serde(default = "default_recommended_layout")]
    pub recommended_layout: String,
    /// Optional recommended primary Sonata set ID (must exist in `sonata_sets.json`).
    #[serde(default)]
    pub recommended_sonata_id: Option<String>,
    /// Optional recommended secondary Sonata set ID for mixed sets (must exist in `sonata_sets.json`).
    #[serde(default)]
    pub recommended_secondary_sonata_id: Option<String>,
    /// Optional recommended tertiary Sonata set ID for triple-split mixed sets (`1p + 2p + 2p`, must exist in `sonata_sets.json`).
    #[serde(default)]
    pub recommended_tertiary_sonata_id: Option<String>,
    /// Optional recommended piece count for the primary Sonata set (e.g., `Some(1)`, `Some(3)`, or `Some(5)`).
    #[serde(default)]
    pub recommended_sonata_pieces: Option<u8>,
    /// Priority substat kinds recommended for this Resonator.
    #[serde(default)]
    pub recommended_substats: Vec<SubstatKind>,
    /// Whether this Resonator's Outro buff persists team-wide across swaps (`true`) or ends on swap (`false`).
    #[serde(default)]
    pub outro_is_teamwide: bool,
    /// Incremental combat buffs granted by Resonance Chain sequence nodes (`1..=6`).
    #[serde(default)]
    pub sequence_bonuses: BTreeMap<u8, ActiveBuffs>,
    /// Concise summary notes for key Resonance Chain sequence nodes (`1..=6`).
    #[serde(default)]
    pub sequence_notes: BTreeMap<u8, String>,
}

impl ResonatorDefinition {
    /// Returns the cumulative combat buffs from all Resonance Chain sequence nodes `1..=sequence_node`
    /// (clamped to `0..=6`).
    #[must_use]
    pub fn cumulative_sequence_buffs(&self, sequence_node: u8) -> ActiveBuffs {
        let capped = sequence_node.min(6);
        let mut total = ActiveBuffs::default();
        for (&node, buffs) in &self.sequence_bonuses {
            if (1..=capped).contains(&node) {
                total.merge_add(buffs);
            }
        }
        total
    }
}

/// Weapon statistics for a specific Syntonization rank (`1..=5`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponRankStats {
    /// Syntonization rank (`1..=5`).
    pub rank: u8,
    /// Level-90 weapon stats at this rank.
    pub stats: WeaponStats,
}

/// Static definition of a Weapon across all 5 Syntonization ranks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponDefinition {
    /// Stable unique identifier (e.g., `"ages_of_harvest"`).
    pub id: String,
    /// Display name (e.g., `"Ages of Harvest"`).
    pub name: String,
    /// Weapon class (e.g., `"Broadblade"`, `"Sword"`, `"Rectifier"`).
    pub weapon_type: String,
    /// Star rarity (`1..=5`).
    pub rarity: u8,
    /// Contiguous rank entries for ranks `1..=5`.
    pub ranks: Vec<WeaponRankStats>,
}

impl WeaponDefinition {
    /// Returns the weapon statistics for the given Syntonization rank (`1..=5`), if present.
    #[must_use]
    pub fn stats_for_rank(&self, rank: u8) -> Option<&WeaponStats> {
        self.ranks
            .iter()
            .find(|entry| entry.rank == rank)
            .map(|entry| &entry.stats)
    }
}

/// Static definition of a Tower of Adversity (ToA) floor benchmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToaFloorDefinition {
    /// Stable unique floor identifier (e.g., `"toa_v1_hazard_f1"`).
    pub id: String,
    /// Tower rotation / cycle identifier (e.g., `"2026-11-toa"`).
    pub cycle_id: String,
    /// Tower wing name (e.g., `"Hazard Tower"`).
    pub tower: String,
    /// Floor number within the tower (`>= 1`).
    pub floor: u8,
    /// Primary boss encounter name.
    pub boss_name: String,
    /// Enemy level (`1..=120`).
    pub enemy_level: u8,
    /// Total boss / encounter HP pool required to clear.
    pub total_hp: f64,
    /// Time limit in seconds to achieve a 3-star clear (`> 0`).
    pub three_star_time_limit_secs: u32,
    /// Base elemental resistances keyed by [`Element`] as decimals (e.g., `0.10` = 10%).
    pub resistances: HashMap<Element, f64>,
    /// Optional patch/cycle stage buff note displayed in the Telemetry & ToA selector UI.
    #[serde(default)]
    pub stage_buff_note: Option<String>,
    /// Optional numeric stage buffs applied by this ToA floor (defaults to zeroed buffs).
    #[serde(default)]
    pub stage_buffs: ActiveBuffs,
}

impl ToaFloorDefinition {
    /// Computes the minimum sustained DPS required to 3-star this floor.
    #[must_use]
    pub fn required_dps(&self) -> f64 {
        if self.three_star_time_limit_secs == 0 {
            return 0.0;
        }
        self.total_hp / f64::from(self.three_star_time_limit_secs)
    }

    /// Returns the configured base resistance for `element`, if present.
    #[must_use]
    pub fn resistance_for(&self, element: Element) -> Option<f64> {
        self.resistances.get(&element).copied()
    }
}

/// Complete validated static game dataset loaded from a versioned directory (e.g., `data/v1/`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticDataset {
    /// Version label derived from the dataset directory name (e.g., `"v1"`).
    pub schema_version: String,
    /// All Echo Sonata set definitions.
    pub sonata_sets: Vec<SonataSetDefinition>,
    /// All playable Resonator definitions.
    pub resonators: Vec<ResonatorDefinition>,
    /// All Weapon definitions.
    pub weapons: Vec<WeaponDefinition>,
    /// All Tower of Adversity floor definitions.
    pub toa_floors: Vec<ToaFloorDefinition>,
    /// All canonical Echo species definitions (loaded from `echoes.json` when present).
    #[serde(default)]
    pub echoes: Vec<EchoSpeciesDefinition>,
    /// All canonical Resonator rotation profiles (loaded from `rotations.json`).
    #[serde(default)]
    pub rotation_profiles: Vec<CanonicalRotationProfile>,
}

impl StaticDataset {
    /// Loads and strictly validates all static JSON dataset files from `dir`.
    pub fn load_from_dir(dir: &Path) -> Result<Self, DataError> {
        let schema_version = dir
            .file_name()
            .and_then(OsStr::to_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                DataError::Validation(format!(
                    "cannot derive schema_version from dataset directory '{}'",
                    dir.display()
                ))
            })?;

        let sonata_sets: Vec<SonataSetDefinition> = read_json_file(&dir.join(SONATA_SETS_FILE))?;
        let resonators: Vec<ResonatorDefinition> = read_json_file(&dir.join(RESONATORS_FILE))?;
        let weapons: Vec<WeaponDefinition> = read_json_file(&dir.join(WEAPONS_FILE))?;
        let toa_floors: Vec<ToaFloorDefinition> = read_json_file(&dir.join(TOA_FLOORS_FILE))?;
        let echoes_path = dir.join(ECHOES_FILE);
        let echoes: Vec<EchoSpeciesDefinition> = if echoes_path.exists() {
            read_json_file(&echoes_path)?
        } else {
            Vec::new()
        };
        let rotation_profiles: Vec<CanonicalRotationProfile> =
            read_json_file(&dir.join(ROTATIONS_FILE))?;

        let dataset = Self {
            schema_version,
            sonata_sets,
            resonators,
            weapons,
            toa_floors,
            echoes,
            rotation_profiles,
        };
        dataset.validate()?;
        Ok(dataset)
    }

    /// Validates every entity and cross-field invariant in the dataset.
    pub fn validate(&self) -> Result<(), DataError> {
        validate_non_empty("static_dataset", "schema_version", &self.schema_version)?;
        validate_sonata_sets(&self.sonata_sets)?;
        validate_resonators(&self.resonators, &self.sonata_sets)?;
        validate_weapons(&self.weapons)?;
        validate_toa_floors(&self.toa_floors)?;
        validate_echoes(&self.echoes, &self.sonata_sets)?;
        validate_rotation_profiles(&self.rotation_profiles, &self.resonators)?;
        Ok(())
    }

    /// Looks up a Resonator by stable ID.
    #[must_use]
    pub fn resonator(&self, id: &str) -> Option<&ResonatorDefinition> {
        self.resonators.iter().find(|entry| entry.id == id)
    }

    /// Looks up a Weapon by stable ID.
    #[must_use]
    pub fn weapon(&self, id: &str) -> Option<&WeaponDefinition> {
        self.weapons.iter().find(|entry| entry.id == id)
    }

    /// Looks up a Sonata set by stable ID.
    #[must_use]
    pub fn sonata_set(&self, id: &str) -> Option<&SonataSetDefinition> {
        self.sonata_sets.iter().find(|entry| entry.id == id)
    }

    /// Looks up a Tower of Adversity floor by stable ID.
    #[must_use]
    pub fn toa_floor(&self, id: &str) -> Option<&ToaFloorDefinition> {
        self.toa_floors.iter().find(|entry| entry.id == id)
    }

    /// Looks up an Echo species by stable ID.
    #[must_use]
    pub fn echo_species(&self, id: &str) -> Option<&EchoSpeciesDefinition> {
        self.echoes.iter().find(|entry| entry.id == id)
    }

    /// Looks up a canonical rotation profile by Resonator ID.
    #[must_use]
    pub fn rotation_profile(&self, resonator_id: &str) -> Option<&CanonicalRotationProfile> {
        self.rotation_profiles
            .iter()
            .find(|entry| entry.resonator_id == resonator_id)
    }

    /// Returns all canonical rotation profiles in dataset order.
    #[must_use]
    pub fn rotation_profiles(&self) -> &[CanonicalRotationProfile] {
        &self.rotation_profiles
    }

    /// Looks up a Resonator by ID or returns [`DataError::NotFound`].
    pub fn require_resonator(&self, id: &str) -> Result<&ResonatorDefinition, DataError> {
        self.resonator(id).ok_or_else(|| DataError::NotFound {
            entity: "resonator",
            id: id.to_owned(),
        })
    }

    /// Looks up a Weapon by ID or returns [`DataError::NotFound`].
    pub fn require_weapon(&self, id: &str) -> Result<&WeaponDefinition, DataError> {
        self.weapon(id).ok_or_else(|| DataError::NotFound {
            entity: "weapon",
            id: id.to_owned(),
        })
    }

    /// Looks up a Sonata set by ID or returns [`DataError::NotFound`].
    pub fn require_sonata_set(&self, id: &str) -> Result<&SonataSetDefinition, DataError> {
        self.sonata_set(id).ok_or_else(|| DataError::NotFound {
            entity: "sonata_set",
            id: id.to_owned(),
        })
    }

    /// Looks up a Tower of Adversity floor by ID or returns [`DataError::NotFound`].
    pub fn require_toa_floor(&self, id: &str) -> Result<&ToaFloorDefinition, DataError> {
        self.toa_floor(id).ok_or_else(|| DataError::NotFound {
            entity: "toa_floor",
            id: id.to_owned(),
        })
    }

    /// Looks up an Echo species by ID or returns [`DataError::NotFound`].
    pub fn require_echo_species(&self, id: &str) -> Result<&EchoSpeciesDefinition, DataError> {
        self.echo_species(id).ok_or_else(|| DataError::NotFound {
            entity: "echo_species",
            id: id.to_owned(),
        })
    }

    /// Looks up a canonical rotation profile by Resonator ID or returns [`DataError::NotFound`].
    pub fn require_rotation_profile(
        &self,
        resonator_id: &str,
    ) -> Result<&CanonicalRotationProfile, DataError> {
        self.rotation_profile(resonator_id)
            .ok_or_else(|| DataError::NotFound {
                entity: "rotation_profile",
                id: resonator_id.to_owned(),
            })
    }
}

fn read_json_file<T: DeserializeOwned>(path: &Path) -> Result<T, DataError> {
    let raw = fs::read_to_string(path).map_err(|source| DataError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_str(&raw).map_err(|source| DataError::Json {
        path: path.to_path_buf(),
        source,
    })
}

fn validate_non_empty(entity: &str, field: &str, value: &str) -> Result<(), DataError> {
    if value.trim().is_empty() {
        return Err(DataError::Validation(format!(
            "{entity}.{field} must not be empty"
        )));
    }
    Ok(())
}

fn validate_unique_id<'a>(
    seen: &mut HashSet<&'a str>,
    entity: &str,
    id: &'a str,
) -> Result<(), DataError> {
    if !seen.insert(id) {
        return Err(DataError::Validation(format!(
            "duplicate {entity} id '{id}'"
        )));
    }
    Ok(())
}

fn validate_positive_finite(entity: &str, field: &str, value: f64) -> Result<(), DataError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(DataError::Validation(format!(
            "{entity}.{field} must be finite and > 0.0 (got {value})"
        )));
    }
    Ok(())
}

fn validate_non_negative_finite(entity: &str, field: &str, value: f64) -> Result<(), DataError> {
    if !value.is_finite() || value < 0.0 {
        return Err(DataError::Validation(format!(
            "{entity}.{field} must be finite and >= 0.0 (got {value})"
        )));
    }
    Ok(())
}

fn validate_level(level: u8) -> Result<(), DataError> {
    if !(1..=120).contains(&level) {
        return Err(DataError::Domain(DomainError::InvalidLevel(level)));
    }
    Ok(())
}

fn validate_rarity(entity: &str, rarity: u8) -> Result<(), DataError> {
    if !(1..=5).contains(&rarity) {
        return Err(DataError::Validation(format!(
            "{entity}.rarity must be in 1..=5 (got {rarity})"
        )));
    }
    Ok(())
}

fn validate_sonata_sets(sets: &[SonataSetDefinition]) -> Result<(), DataError> {
    let mut seen_ids = HashSet::with_capacity(sets.len());
    for set in sets {
        validate_non_empty("sonata_set", "id", &set.id)?;
        validate_unique_id(&mut seen_ids, "sonata_set", &set.id)?;
        validate_non_empty(&set.id, "name", &set.name)?;
        validate_non_empty(&set.id, "two_piece_effect", &set.two_piece_effect)?;
        validate_non_empty(&set.id, "five_piece_effect", &set.five_piece_effect)?;
        if let Some(ref raw_source) = set.farm_source {
            if EchoFarmSource::from_str_key(raw_source).is_none() {
                return Err(DataError::Validation(format!(
                    "sonata_set '{}': invalid farm_source '{raw_source}' (expected nightmare_nest, nightmare_boss, tacet_field_or_gateways, or overworld_route)",
                    set.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_resonators(
    resonators: &[ResonatorDefinition],
    sonata_sets: &[SonataSetDefinition],
) -> Result<(), DataError> {
    let sonata_ids: HashSet<&str> = sonata_sets.iter().map(|set| set.id.as_str()).collect();
    let mut seen_ids = HashSet::with_capacity(resonators.len());
    for resonator in resonators {
        validate_non_empty("resonator", "id", &resonator.id)?;
        validate_unique_id(&mut seen_ids, "resonator", &resonator.id)?;
        validate_non_empty(&resonator.id, "name", &resonator.name)?;
        validate_rarity(&resonator.id, resonator.rarity)?;
        validate_non_empty(&resonator.id, "role", &resonator.role)?;
        validate_non_empty(
            &resonator.id,
            "recommended_layout",
            &resonator.recommended_layout,
        )?;
        if !resonator.recommended_er_pct.is_finite() || resonator.recommended_er_pct < 100.0 {
            return Err(DataError::Validation(format!(
                "{}.recommended_er_pct must be finite and >= 100.0 (got {})",
                resonator.id, resonator.recommended_er_pct
            )));
        }
        if let Some(ref sonata_id) = resonator.recommended_sonata_id {
            if !sonata_ids.contains(sonata_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': unknown recommended_sonata_id '{sonata_id}'",
                    resonator.id
                )));
            }
        }
        if let Some(ref secondary_id) = resonator.recommended_secondary_sonata_id {
            if !sonata_ids.contains(secondary_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': unknown recommended_secondary_sonata_id '{secondary_id}'",
                    resonator.id
                )));
            }
            if resonator.recommended_sonata_id.as_deref() == Some(secondary_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': recommended_secondary_sonata_id '{secondary_id}' cannot equal recommended_sonata_id",
                    resonator.id
                )));
            }
        }
        if let Some(ref tertiary_id) = resonator.recommended_tertiary_sonata_id {
            if !sonata_ids.contains(tertiary_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': unknown recommended_tertiary_sonata_id '{tertiary_id}'",
                    resonator.id
                )));
            }
            if resonator.recommended_sonata_id.as_deref() == Some(tertiary_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': recommended_tertiary_sonata_id '{tertiary_id}' cannot equal recommended_sonata_id",
                    resonator.id
                )));
            }
            if resonator.recommended_secondary_sonata_id.as_deref() == Some(tertiary_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': recommended_tertiary_sonata_id '{tertiary_id}' cannot equal recommended_secondary_sonata_id",
                    resonator.id
                )));
            }
        }
        if let Some(pieces) = resonator.recommended_sonata_pieces {
            if !(1..=5).contains(&pieces) {
                return Err(DataError::Validation(format!(
                    "{}.recommended_sonata_pieces must be in 1..=5 (got {pieces})",
                    resonator.id
                )));
            }
        }

        let stats = &resonator.base_stats_lvl90;
        if stats.id != resonator.id {
            return Err(DataError::Validation(format!(
                "resonator '{}': base_stats_lvl90.id '{}' does not match id",
                resonator.id, stats.id
            )));
        }
        if stats.name != resonator.name {
            return Err(DataError::Validation(format!(
                "resonator '{}': base_stats_lvl90.name '{}' does not match name",
                resonator.id, stats.name
            )));
        }
        if stats.element != resonator.element {
            return Err(DataError::Validation(format!(
                "resonator '{}': base_stats_lvl90.element {:?} does not match element {:?}",
                resonator.id, stats.element, resonator.element
            )));
        }

        validate_level(stats.level)?;
        validate_positive_finite(&resonator.id, "base_atk", stats.base_atk)?;
        validate_positive_finite(&resonator.id, "base_hp", stats.base_hp)?;
        validate_positive_finite(&resonator.id, "base_def", stats.base_def)?;
        validate_non_negative_finite(&resonator.id, "base_crit_rate", stats.base_crit_rate)?;
        if !stats.base_crit_dmg.is_finite() || stats.base_crit_dmg < 1.0 {
            return Err(DataError::Validation(format!(
                "{}.base_crit_dmg must be finite and >= 1.0 (got {})",
                resonator.id, stats.base_crit_dmg
            )));
        }
        validate_positive_finite(&resonator.id, "base_energy_regen", stats.base_energy_regen)?;

        for (skill_name, multiplier) in &resonator.skill_multipliers {
            validate_non_empty(&resonator.id, "skill_multipliers.key", skill_name)?;
            validate_non_negative_finite(&resonator.id, skill_name, *multiplier)?;
        }

        if let Some(ref note) = resonator.outro_buff_note {
            validate_non_empty(&resonator.id, "outro_buff_note", note)?;
        }
        resonator.outro_buffs.validate()?;

        for (&node, buffs) in &resonator.sequence_bonuses {
            if !(1..=6).contains(&node) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': sequence_bonuses key must be in 1..=6 (got {node})",
                    resonator.id
                )));
            }
            buffs.validate()?;
        }

        for (&node, note) in &resonator.sequence_notes {
            if !(1..=6).contains(&node) {
                return Err(DataError::Validation(format!(
                    "resonator '{}': sequence_notes key must be in 1..=6 (got {node})",
                    resonator.id
                )));
            }
            validate_non_empty(&resonator.id, "sequence_notes", note)?;
        }
    }
    Ok(())
}

fn validate_weapons(weapons: &[WeaponDefinition]) -> Result<(), DataError> {
    let mut seen_ids = HashSet::with_capacity(weapons.len());
    for weapon in weapons {
        validate_non_empty("weapon", "id", &weapon.id)?;
        validate_unique_id(&mut seen_ids, "weapon", &weapon.id)?;
        validate_non_empty(&weapon.id, "name", &weapon.name)?;
        validate_non_empty(&weapon.id, "weapon_type", &weapon.weapon_type)?;
        validate_rarity(&weapon.id, weapon.rarity)?;

        if weapon.ranks.len() != 5 {
            return Err(DataError::Validation(format!(
                "weapon '{}' must define exactly 5 contiguous ranks 1..=5 (got {})",
                weapon.id,
                weapon.ranks.len()
            )));
        }

        for (idx, entry) in weapon.ranks.iter().enumerate() {
            let expected_rank = u8::try_from(idx + 1).map_err(|_| {
                DataError::Validation(format!("weapon '{}' rank index overflow", weapon.id))
            })?;
            if entry.rank != expected_rank {
                return Err(DataError::Validation(format!(
                    "weapon '{}' ranks must be contiguous 1..=5 (expected rank {}, got {})",
                    weapon.id, expected_rank, entry.rank
                )));
            }

            let stats = &entry.stats;
            if stats.id != weapon.id {
                return Err(DataError::Validation(format!(
                    "weapon '{}' rank {}: stats.id '{}' does not match id",
                    weapon.id, entry.rank, stats.id
                )));
            }
            if stats.name != weapon.name {
                return Err(DataError::Validation(format!(
                    "weapon '{}' rank {}: stats.name '{}' does not match name",
                    weapon.id, entry.rank, stats.name
                )));
            }

            validate_positive_finite(&weapon.id, "base_atk", stats.base_atk)?;
            validate_non_negative_finite(&weapon.id, "atk_pct", stats.atk_pct)?;
            validate_non_negative_finite(&weapon.id, "hp_pct", stats.hp_pct)?;
            validate_non_negative_finite(&weapon.id, "def_pct", stats.def_pct)?;
            validate_non_negative_finite(&weapon.id, "crit_rate", stats.crit_rate)?;
            validate_non_negative_finite(&weapon.id, "crit_dmg", stats.crit_dmg)?;
            validate_non_negative_finite(&weapon.id, "energy_regen", stats.energy_regen)?;
            validate_non_negative_finite(&weapon.id, "dmg_bonus", stats.dmg_bonus)?;
        }
    }
    Ok(())
}

fn validate_toa_floors(floors: &[ToaFloorDefinition]) -> Result<(), DataError> {
    let mut seen_ids = HashSet::with_capacity(floors.len());
    for floor in floors {
        validate_non_empty("toa_floor", "id", &floor.id)?;
        validate_unique_id(&mut seen_ids, "toa_floor", &floor.id)?;
        validate_non_empty(&floor.id, "cycle_id", &floor.cycle_id)?;
        validate_non_empty(&floor.id, "tower", &floor.tower)?;
        validate_non_empty(&floor.id, "boss_name", &floor.boss_name)?;
        if floor.floor == 0 {
            return Err(DataError::Validation(format!(
                "toa_floor '{}': floor must be >= 1",
                floor.id
            )));
        }
        validate_level(floor.enemy_level)?;
        validate_positive_finite(&floor.id, "total_hp", floor.total_hp)?;
        if floor.three_star_time_limit_secs == 0 {
            return Err(DataError::Validation(format!(
                "toa_floor '{}': three_star_time_limit_secs must be > 0",
                floor.id
            )));
        }
        for (element, resistance) in &floor.resistances {
            if !resistance.is_finite() || !(-1.0..=1.0).contains(resistance) {
                return Err(DataError::Validation(format!(
                    "toa_floor '{}': resistance for {element:?} must be finite and in -1.0..=1.0 (got {resistance})",
                    floor.id
                )));
            }
        }
        if let Some(ref note) = floor.stage_buff_note {
            validate_non_empty(&floor.id, "stage_buff_note", note)?;
        }
        floor.stage_buffs.validate()?;
    }
    Ok(())
}

fn validate_echoes(
    echoes: &[EchoSpeciesDefinition],
    sonata_sets: &[SonataSetDefinition],
) -> Result<(), DataError> {
    let sonata_ids: HashSet<&str> = sonata_sets.iter().map(|set| set.id.as_str()).collect();
    let mut seen_ids = HashSet::with_capacity(echoes.len());
    for echo in echoes {
        validate_non_empty("echo_species", "id", &echo.id)?;
        validate_unique_id(&mut seen_ids, "echo_species", &echo.id)?;
        validate_non_empty(&echo.id, "name", &echo.name)?;
        if echo.echo_cost().is_none() {
            return Err(DataError::Validation(format!(
                "echo_species '{}': cost must be 1, 3, or 4 (got {})",
                echo.id, echo.cost
            )));
        }
        if echo.sonata_set_ids.is_empty() {
            return Err(DataError::Validation(format!(
                "echo_species '{}': sonata_set_ids must not be empty",
                echo.id
            )));
        }
        let mut seen_sonatas = HashSet::with_capacity(echo.sonata_set_ids.len());
        for sonata_id in &echo.sonata_set_ids {
            if !sonata_ids.contains(sonata_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "echo_species '{}': unknown sonata_set_id '{sonata_id}'",
                    echo.id
                )));
            }
            if !seen_sonatas.insert(sonata_id.as_str()) {
                return Err(DataError::Validation(format!(
                    "echo_species '{}': duplicate sonata_set_id '{sonata_id}'",
                    echo.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_rotation_profiles(
    profiles: &[CanonicalRotationProfile],
    resonators: &[ResonatorDefinition],
) -> Result<(), DataError> {
    let resonator_ids: HashSet<&str> = resonators.iter().map(|r| r.id.as_str()).collect();
    let mut seen_ids = HashSet::with_capacity(profiles.len());

    for profile in profiles {
        validate_non_empty("rotation_profile", "resonator_id", &profile.resonator_id)?;
        validate_unique_id(&mut seen_ids, "rotation_profile", &profile.resonator_id)?;
        if !resonator_ids.contains(profile.resonator_id.as_str()) {
            return Err(DataError::Validation(format!(
                "rotation_profile '{}': unknown resonator_id not present in resonators.json",
                profile.resonator_id
            )));
        }
        if profile.actions.is_empty() {
            return Err(DataError::Validation(format!(
                "rotation_profile '{}': actions must not be empty",
                profile.resonator_id
            )));
        }
        profile.validate()?;
    }

    for resonator in resonators {
        if !seen_ids.contains(resonator.id.as_str()) {
            return Err(DataError::Validation(format!(
                "rotations.json missing canonical rotation_profile for resonator '{}'",
                resonator.id
            )));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn create(label: &str) -> Self {
            let unique = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "wuwa_data_test_{}_{}_{}",
                std::process::id(),
                label,
                unique
            ));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn real_v1_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/v1")
    }

    fn copy_v1_to_temp(label: &str) -> TempDirGuard {
        let guard = TempDirGuard::create(label);
        let src = real_v1_dir();
        for file in [
            SONATA_SETS_FILE,
            RESONATORS_FILE,
            WEAPONS_FILE,
            TOA_FLOORS_FILE,
            ECHOES_FILE,
            ROTATIONS_FILE,
        ] {
            fs::copy(src.join(file), guard.path().join(file)).expect("copy seed json");
        }
        guard
    }

    #[test]
    fn loads_real_v1_seed_dataset_and_lookup_helpers() {
        let dataset =
            StaticDataset::load_from_dir(&real_v1_dir()).expect("real data/v1 should load cleanly");

        assert_eq!(dataset.schema_version, "v1");
        assert_eq!(dataset.sonata_sets.len(), 36);
        assert_eq!(dataset.resonators.len(), 60);
        assert_eq!(dataset.weapons.len(), 111);
        assert_eq!(dataset.toa_floors.len(), 12);
        assert_eq!(dataset.echoes.len(), 157);
        assert_eq!(dataset.rotation_profiles().len(), 60);
        assert!(dataset.rotation_profile("jinhsi").is_some());
        assert!(dataset.require_rotation_profile("cartethyia").is_ok());
        assert!(matches!(
            dataset.require_rotation_profile("nonexistent"),
            Err(DataError::NotFound {
                entity: "rotation_profile",
                ..
            })
        ));
        for floor_id in [
            "toa_v1_resonant_f1",
            "toa_v1_resonant_f2",
            "toa_v1_resonant_f3",
            "toa_v1_resonant_f4",
            "toa_v1_echoing_f1",
            "toa_v1_echoing_f2",
            "toa_v1_echoing_f3",
            "toa_v1_echoing_f4",
            "toa_v1_hazard_f1",
            "toa_v1_hazard_f2",
            "toa_v1_hazard_f3",
            "toa_v1_hazard_f4",
        ] {
            assert!(
                dataset.toa_floor(floor_id).is_some(),
                "missing bundled ToA floor '{floor_id}'"
            );
        }
        assert!(dataset.resonator("suisui").is_some());
        assert!(dataset.resonator("yangyang_xuanling").is_some());
        assert!(dataset.weapon("firstlights_herald").is_some());
        assert!(dataset.weapon("azure_oath").is_some());
        for training_id in [
            "training_broadblade",
            "training_sword",
            "training_pistols",
            "training_gauntlets",
            "training_rectifier",
        ] {
            let training = dataset
                .require_weapon(training_id)
                .expect("training 1* starter weapon exists");
            assert_eq!(training.rarity, 1);
            assert_eq!(training.ranks.len(), 5);
        }
        let shadow_stepper = dataset
            .require_echo_species("shadow_stepper")
            .expect("shadow_stepper exists");
        assert_eq!(shadow_stepper.cost, 1);
        assert!(shadow_stepper
            .sonata_set_ids
            .iter()
            .any(|id| id == "trailblazing_star"));
        assert!(shadow_stepper
            .sonata_set_ids
            .iter()
            .any(|id| id == "sun_sinking_eclipse"));
        for echo_id in [
            "hyvatia",
            "reminiscence_suhsin_the_inevitable",
            "myriad_snare_rustfire_chassis",
            "glommoth",
            "iceglint_dancer",
            "ironhoof",
            "mining_reindeer",
            "nameless_explorer",
            "forbidden_bastion",
            "phantom_forbidden_bastion",
        ] {
            assert!(
                dataset.echo_species(echo_id).is_some(),
                "missing 3.x echo species '{echo_id}'"
            );
        }
        assert!(
            dataset.echoes.len() >= 100,
            "expected >= 100 echo species, got {}",
            dataset.echoes.len()
        );
        assert!(dataset.sonata_set("lingering_tunes").is_some());
        for res in &dataset.resonators {
            assert!(
                res.weapon_type.is_some(),
                "resonator '{}' missing weapon_type",
                res.id
            );
        }
        let fenrico = dataset
            .require_echo_species("reminiscence_fenrico")
            .expect("reminiscence_fenrico exists");
        assert_eq!(fenrico.cost, 4);
        assert_eq!(fenrico.echo_cost(), Some(EchoCost::Cost4));
        assert!(fenrico
            .sonata_set_ids
            .iter()
            .any(|id| id == "dream_of_the_lost"));

        let jinhsi = dataset.resonator("jinhsi").expect("jinhsi exists");
        assert_eq!(jinhsi.element, Element::Spectro);
        assert_eq!(jinhsi.base_stats_lvl90.level, 90);
        assert_eq!(jinhsi.scaling_stat, ScalingStat::Atk);
        assert_eq!(jinhsi.primary_damage_kind, DamageKind::Skill);
        assert!(jinhsi
            .skill_multipliers
            .contains_key("incarnation_epiphany_base"));

        let cartethyia = dataset.resonator("cartethyia").expect("cartethyia exists");
        assert_eq!(cartethyia.element, Element::Aero);
        assert_eq!(cartethyia.scaling_stat, ScalingStat::Hp);
        assert_eq!(cartethyia.primary_damage_kind, DamageKind::Basic);
        assert_eq!(cartethyia.recommended_layout, "4-4-1-1-1");
        assert_eq!(
            cartethyia.recommended_sonata_id.as_deref(),
            Some("windward_pilgrimage")
        );
        assert!(dataset.weapon("lethean_elegy").is_some());
        assert!(dataset.sonata_set("tidebreaking_courage").is_some());
        assert!(dataset.sonata_set("crown_of_valor").is_some());
        assert!(dataset.sonata_set("flaming_clawprint").is_some());
        assert!(dataset.sonata_set("flamewings_shadow").is_some());
        assert!(dataset.sonata_set("rite_of_gilded_revelation").is_some());
        assert!(dataset.sonata_set("sound_of_true_name").is_some());
        assert!(dataset.sonata_set("trailblazing_star").is_some());
        assert!(dataset.sonata_set("wishes_of_quiet_snowfall").is_some());
        assert!(dataset.sonata_set("reel_of_spliced_memories").is_some());
        let shattered = dataset
            .require_sonata_set("shadow_of_shattered_dreams")
            .expect("shadow_of_shattered_dreams exists");
        assert!(shattered.is_one_piece_set());
        let adam_smasher = dataset
            .require_echo_species("reminiscence_nightmare_adam_smasher")
            .expect("adam smasher exists");
        assert_eq!(adam_smasher.cost, 4);
        assert_eq!(
            adam_smasher.sonata_set_ids,
            vec!["shadow_of_shattered_dreams".to_string()]
        );
        for new_sonata_id in [
            "sound_of_true_name",
            "trailblazing_star",
            "wishes_of_quiet_snowfall",
            "reel_of_spliced_memories",
            "heart_of_evils_purge",
            "lamp_of_nether_road",
            "flower_of_tinged_yearning",
            "heart_of_sworn_vigil",
            "flash_of_electric_reflection",
        ] {
            assert!(
                dataset.sonata_set(new_sonata_id).is_some(),
                "missing sonata '{new_sonata_id}'"
            );
            for cost in [4_u8, 3_u8, 1_u8] {
                assert!(
                    dataset.echoes.iter().any(|e| e.cost == cost
                        && e.sonata_set_ids.iter().any(|id| id == new_sonata_id)),
                    "new sonata '{new_sonata_id}' must have at least one Cost {cost} Echo in echoes.json"
                );
            }
        }
        for (res_id, expected_sonata) in [
            ("sigrika", "sound_of_true_name"),
            ("aemeath", "trailblazing_star"),
            ("jingran", "trailblazing_star"),
            ("hiyuki", "wishes_of_quiet_snowfall"),
            ("lucilla", "wishes_of_quiet_snowfall"),
            ("qingxiao", "reel_of_spliced_memories"),
            ("rebecca", "shadow_of_shattered_dreams"),
            ("lucy", "shadow_of_shattered_dreams"),
            ("hsin", "heart_of_sworn_vigil"),
            ("suoming", "flash_of_electric_reflection"),
        ] {
            let res = dataset.require_resonator(res_id).expect("resonator exists");
            assert_eq!(
                res.recommended_sonata_id.as_deref(),
                Some(expected_sonata),
                "unexpected recommended_sonata_id for '{res_id}'"
            );
        }
        let rebecca = dataset.require_resonator("rebecca").expect("rebecca");
        assert_eq!(rebecca.recommended_sonata_pieces, Some(1));
        assert_eq!(
            rebecca.recommended_secondary_sonata_id.as_deref(),
            Some("void_thunder")
        );
        assert_eq!(
            rebecca.recommended_tertiary_sonata_id.as_deref(),
            Some("lingering_tunes")
        );
        let lucy = dataset.require_resonator("lucy").expect("lucy");
        assert_eq!(lucy.recommended_sonata_pieces, Some(1));
        assert_eq!(
            lucy.recommended_secondary_sonata_id.as_deref(),
            Some("celestial_light")
        );
        assert_eq!(
            lucy.recommended_tertiary_sonata_id.as_deref(),
            Some("lingering_tunes")
        );

        let mornye = dataset.resonator("mornye").expect("mornye exists");
        assert_eq!(mornye.element, Element::Fusion);
        assert_eq!(mornye.scaling_stat, ScalingStat::Def);
        assert!(mornye.outro_is_teamwide);
        assert!((mornye.recommended_er_pct - 240.0).abs() < 1e-9);
        assert_eq!(
            mornye.recommended_sonata_id.as_deref(),
            Some("halo_of_starry_radiance")
        );

        let starfield = dataset
            .weapon("starfield_calibrator")
            .expect("starfield_calibrator exists");
        let sf_r1 = starfield.stats_for_rank(1).expect("rank 1");
        let sf_r5 = starfield.stats_for_rank(5).expect("rank 5");
        assert!((sf_r1.def_pct - 0.16).abs() < 1e-9);
        assert!((sf_r5.def_pct - 0.32).abs() < 1e-9);
        assert!((sf_r1.energy_regen - 0.77).abs() < 1e-9);

        let aemeath = dataset.resonator("aemeath").expect("aemeath exists");
        assert_eq!(aemeath.element, Element::Fusion);
        assert_eq!(aemeath.primary_damage_kind, DamageKind::Liberation);
        let luuk = dataset
            .resonator("luuk_herssen")
            .expect("luuk_herssen exists");
        assert_eq!(luuk.element, Element::Spectro);
        assert_eq!(
            luuk.recommended_sonata_id.as_deref(),
            Some("rite_of_gilded_revelation")
        );
        let taoqi = dataset.resonator("taoqi").expect("taoqi exists");
        assert_eq!(taoqi.scaling_stat, ScalingStat::Def);
        let baizhi = dataset.resonator("baizhi").expect("baizhi exists");
        assert_eq!(baizhi.scaling_stat, ScalingStat::Hp);

        let phrolova = dataset.resonator("phrolova").expect("phrolova exists");
        assert_eq!(
            phrolova.recommended_sonata_id.as_deref(),
            Some("dream_of_the_lost")
        );
        assert_eq!(phrolova.recommended_sonata_pieces, Some(3));
        assert_eq!(
            phrolova.recommended_secondary_sonata_id.as_deref(),
            Some("sun_sinking_eclipse")
        );
        assert!((phrolova.recommended_er_pct - 100.0).abs() < 1e-9);
        assert_eq!(
            phrolova.outro_buff_note.as_deref(),
            Some("+20% Havoc / +25% Heavy Amp")
        );
        assert!((phrolova.outro_buffs.elemental_amp - 0.20).abs() < 1e-9);
        assert!((phrolova.outro_buffs.heavy_amp - 0.25).abs() < 1e-9);
        assert!(!phrolova.outro_is_teamwide);

        let sanhua = dataset.resonator("sanhua").expect("sanhua exists");
        assert_eq!(sanhua.outro_buff_note.as_deref(), Some("+38% Basic Amp"));
        assert!((sanhua.outro_buffs.basic_amp - 0.38).abs() < 1e-9);

        let shorekeeper = dataset
            .resonator("shorekeeper")
            .expect("shorekeeper exists");
        assert_eq!(shorekeeper.scaling_stat, ScalingStat::Hp);
        assert!(shorekeeper.outro_is_teamwide);
        assert!((shorekeeper.recommended_er_pct - 250.0).abs() < 1e-9);
        assert!(shorekeeper.outro_buff_note.is_some());
        assert!((shorekeeper.outro_buffs.crit_rate - 0.125).abs() < 1e-9);
        assert!((shorekeeper.outro_buffs.crit_dmg - 0.25).abs() < 1e-9);
        assert!((shorekeeper.outro_buffs.amplification_bonus - 0.15).abs() < 1e-9);

        let ages = dataset
            .weapon("ages_of_harvest")
            .expect("ages_of_harvest exists");
        assert_eq!(ages.ranks.len(), 5);
        let r1 = ages.stats_for_rank(1).expect("rank 1 stats");
        let r5 = ages.stats_for_rank(5).expect("rank 5 stats");
        assert!(r5.dmg_bonus > r1.dmg_bonus);
        assert!(ages.stats_for_rank(6).is_none());

        let celestial = dataset
            .sonata_set("celestial_light")
            .expect("celestial_light exists");
        assert_eq!(celestial.element_bonus, Some(Element::Spectro));

        let hazard_f1 = dataset
            .toa_floor("toa_v1_hazard_f1")
            .expect("hazard floor 1 exists");
        let expected_dps = hazard_f1.total_hp / f64::from(hazard_f1.three_star_time_limit_secs);
        assert!((hazard_f1.required_dps() - expected_dps).abs() < 1e-9);
        assert_eq!(hazard_f1.resistance_for(Element::Spectro), Some(0.4));
        assert!((hazard_f1.stage_buffs.atk_pct - 0.15).abs() < 1e-9);
        assert!((hazard_f1.stage_buffs.skill_dmg_bonus - 0.2).abs() < 1e-9);

        assert!(matches!(
            dataset.require_resonator("nonexistent"),
            Err(DataError::NotFound {
                entity: "resonator",
                ..
            })
        ));
        assert!(matches!(
            dataset.require_weapon("nonexistent"),
            Err(DataError::NotFound {
                entity: "weapon",
                ..
            })
        ));
        assert!(matches!(
            dataset.require_sonata_set("nonexistent"),
            Err(DataError::NotFound {
                entity: "sonata_set",
                ..
            })
        ));
        assert!(matches!(
            dataset.require_toa_floor("nonexistent"),
            Err(DataError::NotFound {
                entity: "toa_floor",
                ..
            })
        ));
        assert!(matches!(
            dataset.require_echo_species("nonexistent"),
            Err(DataError::NotFound {
                entity: "echo_species",
                ..
            })
        ));
    }

    #[test]
    fn loads_gracefully_without_echoes_file_and_rejects_invalid_echo_species() {
        let temp_no_echoes = copy_v1_to_temp("no_echoes");
        fs::remove_file(temp_no_echoes.path().join(ECHOES_FILE)).expect("remove echoes.json");
        let loaded = StaticDataset::load_from_dir(temp_no_echoes.path())
            .expect("dataset without echoes.json should load gracefully");
        assert!(loaded.echoes.is_empty());

        let temp_bad_cost = copy_v1_to_temp("bad_echo_cost");
        let mut echoes: Vec<EchoSpeciesDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_cost.path().join(ECHOES_FILE)).expect("read echoes"),
        )
        .expect("parse echoes");
        echoes[0].cost = 2;
        fs::write(
            temp_bad_cost.path().join(ECHOES_FILE),
            serde_json::to_string_pretty(&echoes).expect("serialize echoes"),
        )
        .expect("write bad echo cost");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_cost.path()),
            Err(DataError::Validation(msg)) if msg.contains("cost must be 1, 3, or 4")
        ));

        let temp_bad_sonata = copy_v1_to_temp("bad_echo_sonata");
        let mut echoes: Vec<EchoSpeciesDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_sonata.path().join(ECHOES_FILE)).expect("read echoes"),
        )
        .expect("parse echoes");
        echoes[0]
            .sonata_set_ids
            .push("nonexistent_sonata".to_string());
        fs::write(
            temp_bad_sonata.path().join(ECHOES_FILE),
            serde_json::to_string_pretty(&echoes).expect("serialize echoes"),
        )
        .expect("write bad echo sonata");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_sonata.path()),
            Err(DataError::Validation(msg)) if msg.contains("unknown sonata_set_id")
        ));
    }

    #[test]
    fn rejects_missing_directory_and_malformed_json() {
        let missing = Path::new("/tmp/wuwa_data_definitely_does_not_exist_v999");
        assert!(matches!(
            StaticDataset::load_from_dir(missing),
            Err(DataError::Io { .. })
        ));

        let temp = copy_v1_to_temp("malformed");
        fs::write(temp.path().join(SONATA_SETS_FILE), "{ not valid json")
            .expect("write malformed json");
        assert!(matches!(
            StaticDataset::load_from_dir(temp.path()),
            Err(DataError::Json { .. })
        ));
    }

    #[test]
    fn rejects_duplicate_ids_and_invalid_fields() {
        // Duplicate sonata set ID
        let temp_dup = copy_v1_to_temp("dup_sonata");
        let mut sets: Vec<SonataSetDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_dup.path().join(SONATA_SETS_FILE)).expect("read sonata"),
        )
        .expect("parse sonata");
        sets.push(sets[0].clone());
        fs::write(
            temp_dup.path().join(SONATA_SETS_FILE),
            serde_json::to_string_pretty(&sets).expect("serialize sonata"),
        )
        .expect("write dup sonata");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_dup.path()),
            Err(DataError::Validation(msg)) if msg.contains("duplicate sonata_set id")
        ));

        // Invalid enemy level (> 120)
        let temp_level = copy_v1_to_temp("bad_level");
        let mut floors: Vec<ToaFloorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_level.path().join(TOA_FLOORS_FILE)).expect("read floors"),
        )
        .expect("parse floors");
        floors[0].enemy_level = 121;
        fs::write(
            temp_level.path().join(TOA_FLOORS_FILE),
            serde_json::to_string_pretty(&floors).expect("serialize floors"),
        )
        .expect("write bad floors");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_level.path()),
            Err(DataError::Domain(DomainError::InvalidLevel(121)))
        ));

        // Zero time limit on ToA floor
        let temp_time = copy_v1_to_temp("zero_time");
        let mut floors: Vec<ToaFloorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_time.path().join(TOA_FLOORS_FILE)).expect("read floors"),
        )
        .expect("parse floors");
        floors[0].three_star_time_limit_secs = 0;
        fs::write(
            temp_time.path().join(TOA_FLOORS_FILE),
            serde_json::to_string_pretty(&floors).expect("serialize floors"),
        )
        .expect("write zero time floor");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_time.path()),
            Err(DataError::Validation(msg)) if msg.contains("three_star_time_limit_secs")
        ));

        // Non-contiguous weapon ranks
        let temp_ranks = copy_v1_to_temp("bad_ranks");
        let mut weapons: Vec<WeaponDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_ranks.path().join(WEAPONS_FILE)).expect("read weapons"),
        )
        .expect("parse weapons");
        weapons[0].ranks[3].rank = 5;
        fs::write(
            temp_ranks.path().join(WEAPONS_FILE),
            serde_json::to_string_pretty(&weapons).expect("serialize weapons"),
        )
        .expect("write bad ranks");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_ranks.path()),
            Err(DataError::Validation(msg)) if msg.contains("contiguous 1..=5")
        ));

        // Negative skill multiplier
        let temp_mult = copy_v1_to_temp("neg_mult");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_mult.path().join(RESONATORS_FILE)).expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0]
            .skill_multipliers
            .insert("broken_skill".to_string(), -0.5);
        fs::write(
            temp_mult.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write neg mult");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_mult.path()),
            Err(DataError::Validation(msg)) if msg.contains("broken_skill")
        ));

        // Negative stage_buffs.def_ignore rejected via ActiveBuffs::validate()
        let temp_buffs = copy_v1_to_temp("bad_stage_buffs");
        let mut floors: Vec<ToaFloorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_buffs.path().join(TOA_FLOORS_FILE)).expect("read floors"),
        )
        .expect("parse floors");
        floors[0].stage_buffs.def_ignore = -0.15;
        fs::write(
            temp_buffs.path().join(TOA_FLOORS_FILE),
            serde_json::to_string_pretty(&floors).expect("serialize floors"),
        )
        .expect("write bad stage buffs");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_buffs.path()),
            Err(DataError::Domain(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            }))
        ));

        // Blank outro_buff_note rejected
        let temp_outro_note = copy_v1_to_temp("blank_outro_note");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_outro_note.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].outro_buff_note = Some("   ".to_string());
        fs::write(
            temp_outro_note.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write blank outro note");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_outro_note.path()),
            Err(DataError::Validation(msg)) if msg.contains("outro_buff_note")
        ));

        // Negative outro_buffs.def_ignore rejected via ActiveBuffs::validate()
        let temp_outro_buff = copy_v1_to_temp("bad_outro_buffs");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_outro_buff.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].outro_buffs.def_ignore = -0.2;
        fs::write(
            temp_outro_buff.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad outro buffs");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_outro_buff.path()),
            Err(DataError::Domain(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            }))
        ));

        // Unknown recommended_sonata_id rejected
        let temp_bad_sonata = copy_v1_to_temp("bad_rec_sonata");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_sonata.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].recommended_sonata_id = Some("nonexistent_sonata".to_string());
        fs::write(
            temp_bad_sonata.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad rec sonata");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_sonata.path()),
            Err(DataError::Validation(msg)) if msg.contains("recommended_sonata_id")
        ));

        // recommended_er_pct < 100.0 rejected
        let temp_bad_er = copy_v1_to_temp("bad_rec_er");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_er.path().join(RESONATORS_FILE)).expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].recommended_er_pct = 90.0;
        fs::write(
            temp_bad_er.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad rec er");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_er.path()),
            Err(DataError::Validation(msg)) if msg.contains("recommended_er_pct")
        ));
    }

    #[test]
    fn toa_floor_deserializes_legacy_and_partial_stage_buffs_with_zero_defaults() {
        let legacy_json = r#"{
            "id": "toa_legacy",
            "cycle_id": "2026-11-toa",
            "tower": "Hazard Tower",
            "floor": 1,
            "boss_name": "Boss",
            "enemy_level": 100,
            "total_hp": 1000000.0,
            "three_star_time_limit_secs": 120,
            "resistances": { "Spectro": 0.1 }
        }"#;
        let legacy: ToaFloorDefinition =
            serde_json::from_str(legacy_json).expect("legacy floor json");
        assert_eq!(legacy.stage_buffs, ActiveBuffs::default());

        let partial_json = r#"{
            "id": "toa_partial",
            "cycle_id": "2026-11-toa",
            "tower": "Hazard Tower",
            "floor": 2,
            "boss_name": "Boss",
            "enemy_level": 100,
            "total_hp": 1000000.0,
            "three_star_time_limit_secs": 120,
            "resistances": { "Glacio": 0.4 },
            "stage_buffs": { "elemental_dmg_bonus": 0.3, "def_ignore": 0.1 }
        }"#;
        let partial: ToaFloorDefinition =
            serde_json::from_str(partial_json).expect("partial floor json");
        assert!((partial.stage_buffs.elemental_dmg_bonus - 0.3).abs() < 1e-9);
        assert!((partial.stage_buffs.def_ignore - 0.1).abs() < 1e-9);
        assert_eq!(partial.stage_buffs.atk_pct, 0.0);
        assert_eq!(partial.stage_buffs.res_shred, 0.0);
    }

    #[test]
    fn validates_hp_weapons_7_staples_and_cumulative_sequence_bonuses() {
        let dataset =
            StaticDataset::load_from_dir(&real_v1_dir()).expect("real data/v1 should load cleanly");

        // HP% weapons: Defier's Thorn & Stellar Symphony
        let defiers = dataset
            .require_weapon("defiers_thorn")
            .expect("defiers_thorn");
        assert!((defiers.stats_for_rank(1).expect("r1").hp_pct - 0.89).abs() < 1e-9);
        assert!((defiers.stats_for_rank(5).expect("r5").hp_pct - 1.01).abs() < 1e-9);

        let stellar = dataset
            .require_weapon("stellar_symphony")
            .expect("stellar_symphony");
        assert!((stellar.stats_for_rank(1).expect("r1").hp_pct - 0.12).abs() < 1e-9);
        assert!((stellar.stats_for_rank(5).expect("r5").hp_pct - 0.24).abs() < 1e-9);

        // 7 F2P / Standard / 4-star ER staple weapons
        for id in [
            "guardian_sword",
            "lustrous_razor",
            "cosmic_ripples",
            "abyss_surges",
            "discord",
            "marcato",
            "cadenza",
        ] {
            let weapon = dataset.require_weapon(id).expect("staple weapon exists");
            assert_eq!(weapon.ranks.len(), 5);
        }
        let guardian = dataset
            .require_weapon("guardian_sword")
            .expect("guardian_sword");
        assert_eq!(guardian.rarity, 3);
        assert!((guardian.stats_for_rank(1).expect("r1").hp_pct - 0.304).abs() < 1e-9);

        // Cumulative sequence buffs on Jinhsi & Cartethyia
        let jinhsi = dataset.require_resonator("jinhsi").expect("jinhsi");
        assert!(jinhsi.cumulative_sequence_buffs(0).is_zero());
        let jinhsi_s1 = jinhsi.cumulative_sequence_buffs(1);
        let jinhsi_s2 = jinhsi.cumulative_sequence_buffs(2);
        let jinhsi_s6 = jinhsi.cumulative_sequence_buffs(6);
        assert!(jinhsi_s1.skill_dmg_bonus > 0.0);
        assert!(jinhsi_s2.atk_pct > jinhsi_s1.atk_pct);
        assert!(jinhsi_s6.skill_dmg_bonus > jinhsi_s2.skill_dmg_bonus);
        assert_eq!(jinhsi.cumulative_sequence_buffs(99), jinhsi_s6);

        let cartethyia = dataset.require_resonator("cartethyia").expect("cartethyia");
        let cart_s2 = cartethyia.cumulative_sequence_buffs(2);
        assert!(cart_s2.crit_dmg > 0.0);
        assert!(cart_s2.hp_pct > 0.0);

        // Validation rejects invalid sequence_bonuses key (0 or 7) and negative def_ignore
        let temp_bad_seq_key = copy_v1_to_temp("bad_seq_key");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_seq_key.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0]
            .sequence_bonuses
            .insert(7, ActiveBuffs::default());
        fs::write(
            temp_bad_seq_key.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad seq key");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_seq_key.path()),
            Err(DataError::Validation(msg)) if msg.contains("sequence_bonuses key must be in 1..=6")
        ));

        let temp_bad_seq_buff = copy_v1_to_temp("bad_seq_buff");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_bad_seq_buff.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].sequence_bonuses.insert(
            1,
            ActiveBuffs {
                def_ignore: -0.1,
                ..ActiveBuffs::default()
            },
        );
        fs::write(
            temp_bad_seq_buff.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad seq buff");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_seq_buff.path()),
            Err(DataError::Domain(DomainError::InvalidStat {
                field: "def_ignore",
                ..
            }))
        ));
    }

    #[test]
    fn validates_rotation_profiles_coverage_and_numeric_invariants() {
        // Missing resonator coverage rejected
        let temp_missing = copy_v1_to_temp("missing_rotation");
        let mut profiles: Vec<CanonicalRotationProfile> = serde_json::from_str(
            &fs::read_to_string(temp_missing.path().join(ROTATIONS_FILE)).expect("read rotations"),
        )
        .expect("parse rotations");
        profiles.pop();
        fs::write(
            temp_missing.path().join(ROTATIONS_FILE),
            serde_json::to_string_pretty(&profiles).expect("serialize rotations"),
        )
        .expect("write truncated rotations");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_missing.path()),
            Err(DataError::Validation(msg)) if msg.contains("missing canonical rotation_profile")
        ));

        // Negative mv_lvl10 rejected
        let temp_neg_mv = copy_v1_to_temp("neg_rotation_mv");
        let mut profiles: Vec<CanonicalRotationProfile> = serde_json::from_str(
            &fs::read_to_string(temp_neg_mv.path().join(ROTATIONS_FILE)).expect("read rotations"),
        )
        .expect("parse rotations");
        profiles[0].actions[0].mv_lvl10 = -1.5;
        fs::write(
            temp_neg_mv.path().join(ROTATIONS_FILE),
            serde_json::to_string_pretty(&profiles).expect("serialize rotations"),
        )
        .expect("write bad mv");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_neg_mv.path()),
            Err(DataError::Domain(DomainError::InvalidStat {
                field: "action.mv_lvl10",
                ..
            }))
        ));

        // Invalid forte_tree (> 4) rejected
        let temp_bad_tree = copy_v1_to_temp("bad_forte_tree");
        let mut profiles: Vec<CanonicalRotationProfile> = serde_json::from_str(
            &fs::read_to_string(temp_bad_tree.path().join(ROTATIONS_FILE)).expect("read rotations"),
        )
        .expect("parse rotations");
        profiles[0].actions[0].forte_tree = Some(5);
        fs::write(
            temp_bad_tree.path().join(ROTATIONS_FILE),
            serde_json::to_string_pretty(&profiles).expect("serialize rotations"),
        )
        .expect("write bad forte_tree");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_bad_tree.path()),
            Err(DataError::Domain(DomainError::InvalidStat {
                field: "action.forte_tree",
                ..
            }))
        ));
    }

    #[test]
    fn validates_tertiary_sonata_and_1p_piece_counts() {
        // Unknown recommended_tertiary_sonata_id rejected
        let temp_unknown = copy_v1_to_temp("bad_tertiary_unknown");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_unknown.path().join(RESONATORS_FILE))
                .expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].recommended_tertiary_sonata_id = Some("nonexistent_tertiary".to_string());
        fs::write(
            temp_unknown.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write bad tertiary");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_unknown.path()),
            Err(DataError::Validation(msg)) if msg.contains("recommended_tertiary_sonata_id")
        ));

        // Duplicate tertiary == secondary rejected
        let temp_dup = copy_v1_to_temp("bad_tertiary_dup");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_dup.path().join(RESONATORS_FILE)).expect("read resonators"),
        )
        .expect("parse resonators");
        let rebecca = resonators
            .iter_mut()
            .find(|r| r.id == "rebecca")
            .expect("rebecca");
        rebecca.recommended_tertiary_sonata_id = rebecca.recommended_secondary_sonata_id.clone();
        fs::write(
            temp_dup.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write dup tertiary");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_dup.path()),
            Err(DataError::Validation(msg)) if msg.contains("cannot equal recommended_secondary_sonata_id")
        ));

        // recommended_sonata_pieces == 0 rejected
        let temp_zero = copy_v1_to_temp("bad_pieces_zero");
        let mut resonators: Vec<ResonatorDefinition> = serde_json::from_str(
            &fs::read_to_string(temp_zero.path().join(RESONATORS_FILE)).expect("read resonators"),
        )
        .expect("parse resonators");
        resonators[0].recommended_sonata_pieces = Some(0);
        fs::write(
            temp_zero.path().join(RESONATORS_FILE),
            serde_json::to_string_pretty(&resonators).expect("serialize resonators"),
        )
        .expect("write zero pieces");
        assert!(matches!(
            StaticDataset::load_from_dir(temp_zero.path()),
            Err(DataError::Validation(msg)) if msg.contains("recommended_sonata_pieces must be in 1..=5")
        ));
    }
}
