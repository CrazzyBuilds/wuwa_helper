//! Inventory snapshot export/import, flexible community JSON echo importers, and Discord build-card OCR text parser.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use wuwa_domain::echo::{
    legal_main_stat_range_for_cost, normalize_species_key, Echo, EchoCost, MainStatKind,
    SubstatKind, SubstatRoll,
};
use wuwa_domain::model::Element;

use crate::error::DataError;
use crate::static_data::{EchoSpeciesDefinition, StaticDataset, WeaponType};
use crate::storage::SavedResonatorBuild;

/// Current native snapshot JSON schema version.
pub const INVENTORY_SCHEMA_VERSION: u32 = 1;

const SNAPSHOT_JSON_PATH: &str = "<inventory_snapshot>";
const IMPORT_JSON_PATH: &str = "<import_echoes_json>";

/// Portable native snapshot of a player's Echo inventory and saved Resonator builds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InventorySnapshot {
    /// Snapshot schema version (`1` for the current format).
    pub schema_version: u32,
    /// Echo inventory entries.
    pub echoes: Vec<Echo>,
    /// Saved Resonator build configurations.
    pub builds: Vec<SavedResonatorBuild>,
}

/// Non-fatal issue recorded when an individual Echo fails parsing or validation during batch import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportItemIssue {
    /// Zero-based index of the item in the input array.
    pub index: usize,
    /// Extracted Echo identifier, when available.
    pub echo_id: Option<String>,
    /// Human-readable reason explaining why the item was skipped.
    pub reason: String,
}

/// Outcome of importing Echoes from a native or community JSON payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportEchoesResult {
    /// Auto-detected input format identifier (e.g., `"wuwa_helper_v1"`, `"wuwa_helper_echo_array"`, `"community_json"`).
    pub source_format: String,
    /// Successfully parsed and validated Echoes.
    pub imported: Vec<Echo>,
    /// Items that could not be parsed or failed [`Echo::validate`].
    pub skipped: Vec<ImportItemIssue>,
}

/// Result of parsing OCR text extracted from an official WuWa Discord Bot (`/create`) build card
/// or an in-game Wuthering Waves Echo details panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedDiscordCard {
    /// Extracted Resonator display name, if present.
    pub resonator_name: Option<String>,
    /// Extracted Resonator level (`1..=120`), if present.
    pub resonator_level: Option<u8>,
    /// Extracted Weapon display name, if present.
    pub weapon_name: Option<String>,
    /// Extracted Weapon Syntonization rank (`1..=5`), if present.
    pub weapon_rank: Option<u8>,
    /// Successfully parsed and validated Echoes from the build card or Echo panel.
    pub echoes: Vec<Echo>,
    /// Non-fatal parsing or validation warnings encountered on individual lines or Echo blocks.
    pub warnings: Vec<String>,
    /// Original raw OCR text passed to the parser, useful for diagnostics and UI inspection.
    #[serde(default)]
    pub raw_ocr_text: Option<String>,
}

/// Total Character Menu Overview stats extracted from OCR (HP, ATK, DEF, Energy Regen, Crit. Rate, Crit. DMG).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScannedResonatorStats {
    /// Total displayed HP (e.g., `15360.0`).
    #[serde(default)]
    pub hp: Option<f64>,
    /// Total displayed ATK (e.g., `2415.0`).
    #[serde(default)]
    pub atk: Option<f64>,
    /// Total displayed DEF (e.g., `1180.0`).
    #[serde(default)]
    pub def: Option<f64>,
    /// Displayed Energy Regen percentage (e.g., `124.8` for `124.8%`).
    #[serde(default)]
    pub energy_regen_pct: Option<f64>,
    /// Displayed Crit. Rate percentage (e.g., `74.2` for `74.2%`).
    #[serde(default)]
    pub crit_rate_pct: Option<f64>,
    /// Displayed Crit. DMG percentage (e.g., `232.4` for `232.4%`).
    #[serde(default)]
    pub crit_dmg_pct: Option<f64>,
}

impl ScannedResonatorStats {
    /// Returns `true` when at least one overview stat field was extracted.
    #[must_use]
    pub const fn has_any(&self) -> bool {
        self.hp.is_some()
            || self.atk.is_some()
            || self.def.is_some()
            || self.energy_regen_pct.is_some()
            || self.crit_rate_pct.is_some()
            || self.crit_dmg_pct.is_some()
    }

    /// Returns the number of extracted overview stat fields (`0..=6`).
    #[must_use]
    pub const fn count(&self) -> usize {
        (self.hp.is_some() as usize)
            + (self.atk.is_some() as usize)
            + (self.def.is_some() as usize)
            + (self.energy_regen_pct.is_some() as usize)
            + (self.crit_rate_pct.is_some() as usize)
            + (self.crit_dmg_pct.is_some() as usize)
    }
}

/// Structured result parsed from OCR text of an in-game Character Menu (Overview or Weapon tab)
/// or Backpack → Weapons detail panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedRosterItem {
    /// Detected UI screen context: `"resonator_overview"`, `"resonator_weapon"`, `"backpack_weapon"`, or `"unknown"`.
    pub source_screen: String,
    /// Matched canonical Resonator ID from the static dataset, if detected.
    pub resonator_id: Option<String>,
    /// Matched canonical Resonator display name, if detected.
    pub resonator_name: Option<String>,
    /// Extracted Resonator level (`1..=90`), if present.
    pub resonator_level: Option<u8>,
    /// Extracted Resonance Chain sequence node (`0..=6`), if present.
    pub sequence: Option<u8>,
    /// Matched canonical Weapon ID from the static dataset, if detected.
    pub weapon_id: Option<String>,
    /// Matched canonical Weapon display name, if detected.
    pub weapon_name: Option<String>,
    /// Extracted Weapon level (`1..=90`), if present.
    pub weapon_level: Option<u8>,
    /// Extracted Weapon Syntonization rank (`1..=5`), if present.
    pub weapon_rank: Option<u8>,
    /// Extracted Forte 5 skill levels (`1..=10`), when scanning the Character Forte screen.
    #[serde(default)]
    pub forte_levels: Option<[u8; 5]>,
    /// Extracted count of unlocked Forte bonus nodes (`0..=10`), when scanning the Character Forte screen.
    #[serde(default)]
    pub forte_bonus_nodes_unlocked: Option<u8>,
    /// Optional Character Menu Overview stats (HP, ATK, DEF, Energy Regen, Crit. Rate, Crit. DMG).
    #[serde(default)]
    pub overview_stats: Option<ScannedResonatorStats>,
    /// Non-fatal parsing warnings.
    pub warnings: Vec<String>,
    /// Original raw OCR text passed to the parser, useful for diagnostics and UI inspection.
    #[serde(default)]
    pub raw_ocr_text: Option<String>,
}

/// Outcome of importing a full community roster JSON payload (`WuWa_Inventory_Kamera`, etc.)
/// containing characters, weapons, and/or echoes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportCommunityRosterResult {
    /// Auto-detected source schema label (e.g., `"community_roster_json"`, `"wuwa_helper_v1"`).
    pub source_format: String,
    /// Successfully parsed and validated Echoes.
    pub echoes: Vec<Echo>,
    /// Successfully matched and normalized Resonator builds.
    pub builds: Vec<SavedResonatorBuild>,
    /// Individual Echoes skipped due to parsing or validation failures.
    pub skipped_echoes: Vec<ImportItemIssue>,
    /// Individual character entries skipped (e.g., unknown Resonator name or malformed object).
    pub skipped_characters: Vec<ImportItemIssue>,
}

/// Serializes Echoes and saved Resonator builds into a pretty-printed native [`InventorySnapshot`] JSON string.
pub fn export_inventory_snapshot(
    echoes: Vec<Echo>,
    builds: Vec<SavedResonatorBuild>,
) -> Result<String, DataError> {
    let snapshot = InventorySnapshot {
        schema_version: INVENTORY_SCHEMA_VERSION,
        echoes,
        builds,
    };
    serde_json::to_string_pretty(&snapshot).map_err(|source| DataError::Json {
        path: PathBuf::from(SNAPSHOT_JSON_PATH),
        source,
    })
}

/// Parses and validates a native [`InventorySnapshot`] JSON string.
///
/// Rejects unsupported schema versions and validates every Echo via [`Echo::validate`].
pub fn import_inventory_snapshot(raw: &str) -> Result<InventorySnapshot, DataError> {
    let snapshot: InventorySnapshot =
        serde_json::from_str(raw).map_err(|source| DataError::Json {
            path: PathBuf::from(SNAPSHOT_JSON_PATH),
            source,
        })?;

    if snapshot.schema_version != INVENTORY_SCHEMA_VERSION {
        return Err(DataError::Validation(format!(
            "unsupported inventory snapshot schema_version {} (expected {})",
            snapshot.schema_version, INVENTORY_SCHEMA_VERSION
        )));
    }

    for echo in &snapshot.echoes {
        echo.validate()?;
    }

    Ok(snapshot)
}

/// Imports Echoes from native WuWa Helper JSON or flexible community scanner JSON formats.
///
/// Auto-detects:
/// 1. Native [`InventorySnapshot`] (`{ "schema_version": 1, "echoes": [...] }`) -> `"wuwa_helper_v1"`
/// 2. Native `Vec<Echo>` array -> `"wuwa_helper_echo_array"`
/// 3. Community scanner JSON (bare array `[...]` or wrapped `{ "echoes": [...] }`) -> `"community_json"`
///
/// Invalid individual items are collected in [`ImportEchoesResult::skipped`] rather than aborting the batch.
pub fn import_echoes_from_json(raw: &str) -> Result<ImportEchoesResult, DataError> {
    let root: Value = serde_json::from_str(raw).map_err(|source| DataError::Json {
        path: PathBuf::from(IMPORT_JSON_PATH),
        source,
    })?;

    match root {
        Value::Object(map) => {
            if let Some(version_val) = map.get("schema_version") {
                let version = version_val.as_u64().ok_or_else(|| {
                    DataError::Validation(
                        "inventory snapshot 'schema_version' must be a positive integer"
                            .to_string(),
                    )
                })?;
                if version != u64::from(INVENTORY_SCHEMA_VERSION) {
                    return Err(DataError::Validation(format!(
                        "unsupported inventory snapshot schema_version {version} (expected {INVENTORY_SCHEMA_VERSION})"
                    )));
                }
                let items = map.get("echoes").and_then(Value::as_array).ok_or_else(|| {
                    DataError::Validation(
                        "inventory snapshot must contain an 'echoes' array".to_string(),
                    )
                })?;

                return Ok(import_native_echo_values("wuwa_helper_v1", items));
            }

            if let Some(items) = map
                .get("echoes")
                .or_else(|| map.get("Echoes"))
                .and_then(Value::as_array)
            {
                return Ok(import_community_echo_values(items));
            }

            Err(DataError::Validation(
                "unrecognized JSON object: expected 'schema_version' snapshot or 'echoes' array"
                    .to_string(),
            ))
        }
        Value::Array(items) => {
            if let Ok(native_echoes) =
                serde_json::from_value::<Vec<Echo>>(Value::Array(items.clone()))
            {
                if native_echoes.iter().all(echo_uses_decimal_percentages) {
                    let mut imported = Vec::with_capacity(native_echoes.len());
                    let mut skipped = Vec::new();
                    for (index, echo) in native_echoes.into_iter().enumerate() {
                        match validate_imported_echo(&echo) {
                            Ok(()) => imported.push(echo),
                            Err(reason) => skipped.push(ImportItemIssue {
                                index,
                                echo_id: non_empty_option(&echo.id),
                                reason,
                            }),
                        }
                    }
                    return Ok(ImportEchoesResult {
                        source_format: "wuwa_helper_echo_array".to_string(),
                        imported,
                        skipped,
                    });
                }
            }

            Ok(import_community_echo_values(&items))
        }
        _ => Err(DataError::Validation(
            "unrecognized JSON root: expected an Echo array or object containing 'echoes'"
                .to_string(),
        )),
    }
}

/// Parses OCR text extracted from an official WuWa Discord Bot (`/create`) build card
/// or a real in-game Wuthering Waves Echo details panel (Backpack or Character Echo screen).
///
/// Tolerates English and French stat labels, European comma decimals (`10,5%`), optional spacing before `%`,
/// multi-line wrapped stat labels, fixed secondary main stats, UI hotkey noise, and malformed Echo blocks
/// (recorded in [`ParsedDiscordCard::warnings`]).
/// Returns [`DataError::Validation`] only when `raw_text` is empty or whitespace-only.
pub fn parse_discord_card_ocr(raw_text: &str) -> Result<ParsedDiscordCard, DataError> {
    if raw_text.trim().is_empty() {
        return Err(DataError::Validation(
            "discord card OCR text must not be empty".to_string(),
        ));
    }

    let mut card = ParsedDiscordCard {
        resonator_name: None,
        resonator_level: None,
        weapon_name: None,
        weapon_rank: None,
        echoes: Vec::new(),
        warnings: Vec::new(),
        raw_ocr_text: Some(raw_text.to_string()),
    };

    let lines = pre_join_ocr_lines(raw_text);
    let reject_implicit_weapon_screen = looks_like_weapon_screen_without_echoes(&lines);
    let mut current_block: Option<DiscordEchoDraft> = None;
    let mut block_counter: usize = 0;
    let mut pending_name_candidates: Vec<(String, bool)> = Vec::new();
    let mut pending_quantity: Option<u32> = None;

    for raw_line in &lines {
        let line = raw_line.trim();
        if line.is_empty() || is_decorative_separator(line) {
            continue;
        }

        if let Some(mut header) = parse_discord_echo_header(line) {
            if let Some(draft) = current_block.take() {
                finalize_discord_echo_draft(draft, &mut card);
            }
            if header.name.is_empty() {
                header.name = take_recovered_echo_name(&mut pending_name_candidates, &mut card);
            } else {
                pending_name_candidates.clear();
            }

            block_counter += 1;
            let has_explicit_cost = header.cost.is_some();
            current_block = Some(DiscordEchoDraft {
                block_index: block_counter,
                cost: header.cost,
                has_explicit_cost,
                name: header.name,
                sonata_set: header.sonata_set,
                main_stat: None,
                substats: Vec::new(),
                locked_by_resonator: None,
                quantity: pending_quantity.take().unwrap_or(1),
                skipped_secondary_main: false,
                in_echo_skill_section: false,
                expecting_sonata_name: false,
                invalid_reason: header.invalid_reason,
            });
            continue;
        }

        if current_block.is_none() && is_truncated_cost_header(line) {
            let recovered_name = take_recovered_echo_name(&mut pending_name_candidates, &mut card);
            block_counter += 1;
            current_block = Some(DiscordEchoDraft {
                block_index: block_counter,
                cost: None,
                has_explicit_cost: false,
                name: recovered_name,
                sonata_set: None,
                main_stat: None,
                substats: Vec::new(),
                locked_by_resonator: None,
                quantity: pending_quantity.take().unwrap_or(1),
                skipped_secondary_main: false,
                in_echo_skill_section: false,
                expecting_sonata_name: false,
                invalid_reason: None,
            });
            continue;
        }

        if current_block.is_none()
            && !reject_implicit_weapon_screen
            && looks_like_main_stat_line(line)
        {
            let recovered_name = take_recovered_echo_name(&mut pending_name_candidates, &mut card);
            block_counter += 1;
            current_block = Some(DiscordEchoDraft {
                block_index: block_counter,
                cost: None,
                has_explicit_cost: false,
                name: recovered_name,
                sonata_set: None,
                main_stat: None,
                substats: Vec::new(),
                locked_by_resonator: None,
                quantity: pending_quantity.take().unwrap_or(1),
                skipped_secondary_main: false,
                in_echo_skill_section: false,
                expecting_sonata_name: false,
                invalid_reason: None,
            });
        }

        if let Some(draft) = current_block.as_mut() {
            process_discord_echo_line(line, draft, &mut card.warnings);
        } else {
            if let Some(qty) = parse_owned_quantity_line(line) {
                pending_quantity = Some(qty);
                continue;
            }
            if is_echo_metadata_line(line) || is_ui_noise_line(line) {
                continue;
            }
            match process_discord_header_line(line, &mut card) {
                HeaderLineOutcome::Metadata => {
                    // Metadata like weapon rank / level / resonator prefix clears stale fallback
                    // candidates unless it's just a noise line.
                    pending_name_candidates.clear();
                }
                HeaderLineOutcome::StandaloneCandidate {
                    name,
                    populated_resonator_fallback,
                } => {
                    if !is_echo_title_noise(&name) {
                        pending_name_candidates.push((name, populated_resonator_fallback));
                    }
                }
            }
        }
    }

    if let Some(draft) = current_block.take() {
        finalize_discord_echo_draft(draft, &mut card);
    }

    Ok(card)
}

fn import_native_echo_values(source_format: &str, items: &[Value]) -> ImportEchoesResult {
    let mut imported = Vec::with_capacity(items.len());
    let mut skipped = Vec::new();

    for (index, item) in items.iter().enumerate() {
        let echo_id = item
            .as_object()
            .and_then(|obj| extract_optional_string(obj, &["id", "uid", "echo_id", "echoId"]));
        match serde_json::from_value::<Echo>(item.clone()) {
            Ok(echo) => match validate_imported_echo(&echo) {
                Ok(()) => imported.push(echo),
                Err(reason) => skipped.push(ImportItemIssue {
                    index,
                    echo_id: non_empty_option(&echo.id).or(echo_id),
                    reason,
                }),
            },
            Err(err) => skipped.push(ImportItemIssue {
                index,
                echo_id,
                reason: format!("invalid native echo payload: {err}"),
            }),
        }
    }

    ImportEchoesResult {
        source_format: source_format.to_string(),
        imported,
        skipped,
    }
}

fn import_community_echo_values(items: &[Value]) -> ImportEchoesResult {
    let mut imported = Vec::with_capacity(items.len());
    let mut skipped = Vec::new();

    for (index, item) in items.iter().enumerate() {
        let echo_id = item
            .as_object()
            .and_then(|obj| extract_optional_string(obj, &["id", "uid", "echo_id", "echoId"]));
        match parse_community_echo(index, item) {
            Ok(echo) => match validate_imported_echo(&echo) {
                Ok(()) => imported.push(echo),
                Err(reason) => skipped.push(ImportItemIssue {
                    index,
                    echo_id: non_empty_option(&echo.id).or(echo_id),
                    reason,
                }),
            },
            Err(reason) => skipped.push(ImportItemIssue {
                index,
                echo_id,
                reason,
            }),
        }
    }

    ImportEchoesResult {
        source_format: "community_json".to_string(),
        imported,
        skipped,
    }
}

fn validate_imported_echo(echo: &Echo) -> Result<(), String> {
    echo.validate().map_err(|err| err.to_string())?;
    if echo.id.trim().is_empty() {
        return Err("echo.id must not be empty".to_string());
    }
    if echo.name.trim().is_empty() {
        return Err("echo.name must not be empty".to_string());
    }
    if echo.sonata_set.trim().is_empty() {
        return Err("echo.sonata_set must not be empty".to_string());
    }
    if let Some(ref locked_by) = echo.locked_by_resonator {
        if locked_by.trim().is_empty() {
            return Err("echo.locked_by_resonator must not be empty".to_string());
        }
    }
    Ok(())
}

fn echo_uses_decimal_percentages(echo: &Echo) -> bool {
    if echo.main_stat_value > 1.0 {
        return false;
    }
    for roll in &echo.substats {
        if !is_flat_substat(roll.kind) && roll.value > 1.0 {
            return false;
        }
    }
    true
}

fn is_flat_substat(kind: SubstatKind) -> bool {
    matches!(
        kind,
        SubstatKind::FlatAtk | SubstatKind::FlatHp | SubstatKind::FlatDef
    )
}

fn non_empty_option(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn parse_community_echo(index: usize, item: &Value) -> Result<Echo, String> {
    let obj = item
        .as_object()
        .ok_or_else(|| "echo entry must be a JSON object".to_string())?;

    let id = extract_optional_string(obj, &["id", "uid", "echo_id", "echoId"])
        .unwrap_or_else(|| format!("imported-echo-{index}"));

    let name = extract_optional_string(obj, &["name", "echo_name", "echoName"])
        .ok_or_else(|| "missing or empty echo name".to_string())?;

    let cost_value = obj
        .get("cost")
        .or_else(|| obj.get("echo_cost"))
        .or_else(|| obj.get("echoCost"))
        .ok_or_else(|| "missing echo cost".to_string())?;
    let cost = parse_echo_cost_value(cost_value)?;

    let sonata_set = extract_optional_string(
        obj,
        &[
            "sonata_set",
            "sonata",
            "set",
            "sonataSet",
            "sonata_effect",
            "sonataEffect",
        ],
    )
    .ok_or_else(|| "missing or empty sonata_set".to_string())?;

    let (main_stat_kind, main_stat_value) = parse_community_main_stat(obj)?;
    let substats = parse_community_substats(obj)?;

    let locked_by_resonator = extract_optional_string(
        obj,
        &[
            "locked_by_resonator",
            "equippedBy",
            "equipped_by",
            "resonator",
            "resonator_id",
            "resonatorId",
            "owner",
        ],
    );

    let quantity = obj
        .get("quantity")
        .or_else(|| obj.get("count"))
        .or_else(|| obj.get("owned"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .map_or(1, |v| v.clamp(1, 999));

    Ok(Echo {
        id,
        name,
        cost,
        sonata_set,
        main_stat_kind,
        main_stat_value,
        substats,
        locked_by_resonator,
        quantity,
    })
}

fn extract_optional_string(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(text) = val.as_str() {
                if let Some(cleaned) = non_empty_option(text) {
                    return Some(cleaned);
                }
            }
        }
    }
    None
}

fn parse_echo_cost_value(val: &Value) -> Result<EchoCost, String> {
    if let Some(num) = val.as_u64() {
        return echo_cost_from_u64(num);
    }
    if let Some(num) = val.as_i64() {
        let positive = u64::try_from(num).map_err(|_| format!("invalid echo cost: {num}"))?;
        return echo_cost_from_u64(positive);
    }
    if let Some(raw) = val.as_str() {
        let key = normalize_stat_key(raw);
        return match key.as_str() {
            "4" | "cost4" | "4cost" | "cout4" => Ok(EchoCost::Cost4),
            "3" | "cost3" | "3cost" | "cout3" => Ok(EchoCost::Cost3),
            "1" | "cost1" | "1cost" | "cout1" => Ok(EchoCost::Cost1),
            _ => Err(format!("invalid echo cost: '{raw}'")),
        };
    }
    Err("echo cost must be an integer (4, 3, 1) or string ('Cost4', 'Cost3', 'Cost1')".to_string())
}

fn echo_cost_from_u64(cost: u64) -> Result<EchoCost, String> {
    match cost {
        4 => Ok(EchoCost::Cost4),
        3 => Ok(EchoCost::Cost3),
        1 => Ok(EchoCost::Cost1),
        other => Err(format!("invalid echo cost: {other} (expected 4, 3, or 1)")),
    }
}

fn parse_community_main_stat(obj: &Map<String, Value>) -> Result<(MainStatKind, f64), String> {
    if let Some(main_val) = obj.get("main_stat").or_else(|| obj.get("mainStat")) {
        if let Some(main_obj) = main_val.as_object() {
            let kind_val = main_obj
                .get("stat")
                .or_else(|| main_obj.get("kind"))
                .or_else(|| main_obj.get("name"))
                .or_else(|| main_obj.get("type"))
                .or_else(|| main_obj.get("key"))
                .or_else(|| main_obj.get("label"))
                .ok_or_else(|| "main_stat object missing stat/kind/name field".to_string())?;
            let raw_val = main_obj
                .get("value")
                .or_else(|| main_obj.get("val"))
                .or_else(|| main_obj.get("amount"))
                .ok_or_else(|| "main_stat object missing value field".to_string())?;

            let kind = parse_main_stat_kind_value(kind_val)?;
            let (number, had_percent) = parse_numeric_json_value(raw_val)?;
            return Ok((kind, normalize_percentage(number, had_percent)));
        }

        if let Some(text) = main_val.as_str() {
            let (label, number, had_percent) = split_stat_label_and_value(text)
                .ok_or_else(|| format!("cannot parse main_stat string '{text}'"))?;
            let kind = parse_main_stat_label(&label)?;
            return Ok((kind, normalize_percentage(number, had_percent)));
        }

        return Err("main_stat must be an object or string".to_string());
    }

    let kind_val = obj
        .get("main_stat_kind")
        .or_else(|| obj.get("mainStatKind"))
        .ok_or_else(|| "missing main_stat or main_stat_kind".to_string())?;
    let raw_val = obj
        .get("main_stat_value")
        .or_else(|| obj.get("mainStatValue"))
        .ok_or_else(|| "missing main_stat_value".to_string())?;

    let kind = parse_main_stat_kind_value(kind_val)?;
    let (number, had_percent) = parse_numeric_json_value(raw_val)?;
    Ok((kind, normalize_percentage(number, had_percent)))
}

fn parse_community_substats(obj: &Map<String, Value>) -> Result<Vec<SubstatRoll>, String> {
    let Some(sub_val) = obj
        .get("substats")
        .or_else(|| obj.get("subStats"))
        .or_else(|| obj.get("sub_stats"))
    else {
        return Ok(Vec::new());
    };

    if sub_val.is_null() {
        return Ok(Vec::new());
    }

    let items = sub_val
        .as_array()
        .ok_or_else(|| "substats must be an array".to_string())?;

    let mut substats = Vec::with_capacity(items.len());
    for (idx, entry) in items.iter().enumerate() {
        let sub_obj = entry
            .as_object()
            .ok_or_else(|| format!("substat at index {idx} must be a JSON object"))?;
        let kind_val = sub_obj
            .get("stat")
            .or_else(|| sub_obj.get("kind"))
            .or_else(|| sub_obj.get("name"))
            .or_else(|| sub_obj.get("type"))
            .or_else(|| sub_obj.get("key"))
            .or_else(|| sub_obj.get("label"))
            .ok_or_else(|| format!("substat at index {idx} missing stat/kind/name field"))?;
        let raw_val = sub_obj
            .get("value")
            .or_else(|| sub_obj.get("val"))
            .or_else(|| sub_obj.get("amount"))
            .ok_or_else(|| format!("substat at index {idx} missing value field"))?;

        let (number, had_percent) = parse_numeric_json_value(raw_val)
            .map_err(|err| format!("substat at index {idx}: {err}"))?;
        let roll = parse_substat_value(kind_val, number, had_percent)
            .map_err(|err| format!("substat at index {idx}: {err}"))?;
        substats.push(roll);
    }

    Ok(substats)
}

fn parse_numeric_json_value(val: &Value) -> Result<(f64, bool), String> {
    if let Some(num) = val.as_f64() {
        if !num.is_finite() {
            return Err("stat value must be finite".to_string());
        }
        return Ok((num, false));
    }
    if let Some(text) = val.as_str() {
        return parse_numeric_str(text);
    }
    Err("stat value must be a number or numeric string".to_string())
}

/// Inspects the trailing ASCII numeric token of `text`, returning `(total_digits, digits_after_decimal)`.
fn trailing_number_decimal_info(text: &str) -> (usize, Option<usize>) {
    let bytes = text.as_bytes();
    let mut idx = bytes.len();
    let mut digits_before_sep = 0usize;
    let mut digits_after_sep: Option<usize> = None;

    while idx > 0 {
        let b = bytes[idx - 1];
        if b.is_ascii_digit() {
            digits_before_sep += 1;
            idx -= 1;
        } else if (b == b'.' || b == b',') && digits_after_sep.is_none() {
            digits_after_sep = Some(digits_before_sep);
            digits_before_sep = 0;
            idx -= 1;
        } else {
            break;
        }
    }

    let total_digits = digits_before_sep + digits_after_sep.unwrap_or(0);
    (total_digits, digits_after_sep)
}

/// Strips a trailing `%` or Windows OCR `%` misread (`0/0`, `o/o`, `O/O`, or bare `/0`, `/o`, `/O`,
/// with optional spaces such as `0 / 0` or `7.9 /0`) when preceded by an ASCII digit.
///
/// Preserves the tenths zero in values like `10.0/0`, `15.0/0`, `9.0/0` (1 digit after `.`),
/// while still stripping `0/0` in `10.50/0`, `7.90/0`, `4400/0`, or `10.0 0/0`.
fn strip_percent_suffix(text: &str) -> (&str, bool) {
    let trimmed = text.trim_end();
    if let Some(rest) = trimmed.strip_suffix('%') {
        return (rest.trim_end(), true);
    }

    let bytes = trimmed.as_bytes();
    if let Some(&last) = bytes.last() {
        if matches!(last, b'0' | b'o' | b'O') {
            let before_second = trimmed[..trimmed.len() - 1].trim_end();
            if let Some(before_slash_raw) = before_second.strip_suffix('/') {
                let before_slash = before_slash_raw.trim_end();
                if let Some(&first) = before_slash.as_bytes().last() {
                    if matches!(first, b'0' | b'o' | b'O') {
                        let before_first_raw = &before_slash[..before_slash.len() - 1];
                        let had_ws_before_first = before_first_raw
                            .as_bytes()
                            .last()
                            .is_some_and(u8::is_ascii_whitespace);
                        let prefix = before_first_raw.trim_end();
                        if prefix.as_bytes().last().is_some_and(u8::is_ascii_digit) {
                            let (total_digits, digits_after_dec) =
                                trailing_number_decimal_info(before_slash);
                            let is_two_char_pct_misread = matches!(first, b'o' | b'O')
                                || had_ws_before_first
                                || digits_after_dec.is_some_and(|d| d >= 2)
                                || (digits_after_dec.is_none() && total_digits >= 3);
                            if is_two_char_pct_misread {
                                return (prefix, true);
                            }
                        }
                    }

                    // Bare `/0`, `/o`, `/O` directly following a numeric stat value (e.g. `10.1/0`, `7.9 /0`, `10.0/0`).
                    if first.is_ascii_digit() {
                        let (total_digits, _) = trailing_number_decimal_info(before_slash);
                        if total_digits >= 2 || first != b'0' {
                            return (before_slash, true);
                        }
                    }
                }
            }
        }
    }

    (trimmed, false)
}

#[inline]
const fn is_ocr_digit_char(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, 'I' | 'l' | '|' | 'O' | 'o')
}

#[inline]
const fn normalize_ocr_digit_char(ch: char) -> char {
    match ch {
        'I' | 'l' | '|' => '1',
        'O' | 'o' => '0',
        other => other,
    }
}

/// Collapses horizontal whitespace directly adjacent to decimal separators `.` or `,`
/// when surrounded by digits or OCR digit lookalikes (e.g., `"IO. 10/0"` -> `"IO.10/0"`,
/// `"10 .1%"` -> `"10.1%"`).
fn collapse_decimal_whitespace(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            let prev = out.chars().next_back();
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let next = chars.get(j).copied();
            let adjacent_to_decimal = matches!(prev, Some('.' | ','))
                && next.is_some_and(is_ocr_digit_char)
                || matches!(next, Some('.' | ',')) && prev.is_some_and(is_ocr_digit_char);
            if adjacent_to_decimal {
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Strips an explicit trailing letter-based percent misread (`o/o`, `O/O`, with optional spaces
/// around `/`) before `o`/`O` are normalized to `0`, so single-digit values like `8o/o` do not
/// become `80/0`.
fn strip_explicit_letter_percent_misread(text: &str) -> Option<&str> {
    let trimmed = text.trim_end();
    let bytes = trimmed.as_bytes();
    let &last = bytes.last()?;
    if !matches!(last, b'o' | b'O') {
        return None;
    }
    let before_second = trimmed[..trimmed.len() - 1].trim_end();
    let before_slash = before_second.strip_suffix('/')?.trim_end();
    let &first = before_slash.as_bytes().last()?;
    if !matches!(first, b'o' | b'O') {
        return None;
    }
    let prefix = before_slash[..before_slash.len() - 1].trim_end();
    if prefix.chars().next_back().is_some_and(is_ocr_digit_char) {
        Some(prefix)
    } else {
        None
    }
}

fn parse_numeric_str(raw: &str) -> Result<(f64, bool), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("stat value string is empty".to_string());
    }

    let collapsed = collapse_decimal_whitespace(trimmed);
    let (body_raw, pre_stripped_pct) =
        if let Some(prefix) = strip_explicit_letter_percent_misread(&collapsed) {
            (prefix, true)
        } else {
            (collapsed.as_str(), false)
        };

    // Normalize common OCR digit confusions (`I`/`l`/`|` -> `1`, `O`/`o` -> `0`) inside numeric tokens.
    let digit_normalized: String = body_raw.chars().map(normalize_ocr_digit_char).collect();
    let (without_pct, had_percent_suffix) = if pre_stripped_pct {
        (digit_normalized.trim_end(), true)
    } else {
        strip_percent_suffix(&digit_normalized)
    };
    let had_percent = pre_stripped_pct || had_percent_suffix;

    // Require at least one genuine ASCII digit unless an explicit `%` / `0/0` / `/0` suffix was present,
    // preventing pure alphabetic words like `"Ill"`, `"oil"`, or `"O"` from parsing as numbers.
    if !had_percent && !trimmed.bytes().any(|b| b.is_ascii_digit()) {
        return Err(format!("invalid numeric stat value '{raw}'"));
    }

    let without_plus = without_pct
        .strip_prefix('+')
        .map(str::trim)
        .unwrap_or(without_pct);
    let normalized = without_plus.replace(',', ".");
    let parsed: f64 = normalized
        .parse()
        .map_err(|_| format!("invalid numeric stat value '{raw}'"))?;
    if !parsed.is_finite() {
        return Err(format!("non-finite numeric stat value '{raw}'"));
    }
    Ok((parsed, had_percent))
}

fn normalize_percentage(raw: f64, had_percent: bool) -> f64 {
    if had_percent || raw > 1.0 {
        // Recover dropped decimal points in OCR percentage stats (e.g. `44.0%` -> `440%`,
        // `30.0%` -> `300%`, `19.8%` -> `198%`); valid WuWa percentage Echo stats are always <= 100%.
        let adjusted = if raw > 100.0 && raw <= 1000.0 {
            raw / 10.0
        } else {
            raw
        };
        adjusted / 100.0
    } else {
        raw
    }
}

fn parse_main_stat_kind_value(val: &Value) -> Result<MainStatKind, String> {
    if let Some(label) = val.as_str() {
        return parse_main_stat_label(label);
    }
    serde_json::from_value::<MainStatKind>(val.clone())
        .map_err(|_| format!("unrecognized main stat kind: {val}"))
}

fn parse_substat_value(
    kind_val: &Value,
    raw_number: f64,
    had_percent: bool,
) -> Result<SubstatRoll, String> {
    if let Some(label) = kind_val.as_str() {
        return parse_substat_from_label(label, raw_number, had_percent);
    }
    let kind = serde_json::from_value::<SubstatKind>(kind_val.clone())
        .map_err(|_| format!("unrecognized substat kind: {kind_val}"))?;
    let value = if is_flat_substat(kind) {
        raw_number
    } else {
        normalize_percentage(raw_number, had_percent)
    };
    Ok(SubstatRoll { kind, value })
}

/// Folds French/Latin diacritics, lowercases ASCII, and strips whitespace & punctuation.
fn normalize_stat_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            'a'..='z' | '0'..='9' => out.push(ch),
            'A'..='Z' => out.push(ch.to_ascii_lowercase()),
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => out.push('e'),
            'à' | 'â' | 'ä' | 'À' | 'Â' | 'Ä' => out.push('a'),
            'î' | 'ï' | 'Î' | 'Ï' => out.push('i'),
            'ô' | 'ö' | 'Ô' | 'Ö' => out.push('o'),
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => out.push('u'),
            'ç' | 'Ç' => out.push('c'),
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            _ => {}
        }
    }
    out
}

fn parse_main_stat_label_direct(label: &str) -> Result<MainStatKind, String> {
    let key = normalize_stat_key(label);
    match key.as_str() {
        "critrate" | "cr" | "critratepct" | "tauxcrit" | "tauxcritique" | "tauxdecrit"
        | "tauxdecoupcritique" | "chancecrit" => Ok(MainStatKind::CritRate),
        "critdmg"
        | "critdamage"
        | "critdmgpct"
        | "cd"
        | "cdmg"
        | "degatscrit"
        | "dgtcrit"
        | "degatscritiques"
        | "degatsdecoupcritique" => Ok(MainStatKind::CritDmg),
        "atk" | "atkpct" | "atkpercent" | "atkpercentage" | "attack" | "atq" | "atqpct"
        | "attaque" => Ok(MainStatKind::AtkPct),
        "hp" | "hppct" | "hppercent" | "hppercentage" | "health" | "pv" | "pvpct" | "vie"
        | "iip" => Ok(MainStatKind::HpPct),
        "def" | "defpct" | "defpercent" | "defpercentage" | "defense" => Ok(MainStatKind::DefPct),
        "healingbonus" | "healbonus" | "healing" | "bonusdesoins" | "bonusdesoin"
        | "bonussoins" | "bonussoin" => Ok(MainStatKind::HealingBonus),
        "energyregen"
        | "energyregeneration"
        | "energyrecharge"
        | "er"
        | "regenerationdenergie"
        | "regenerationenergie"
        | "regendenergie"
        | "regenenergie"
        | "rechargedenergie"
        | "rechargeenergie" => Ok(MainStatKind::EnergyRegen),
        _ => parse_element_dmg_key(&key)
            .map(MainStatKind::ElementalDmg)
            .ok_or_else(|| format!("unknown main stat label '{label}'")),
    }
}

fn parse_main_stat_label(label: &str) -> Result<MainStatKind, String> {
    if let Ok(kind) = parse_main_stat_label_direct(label) {
        return Ok(kind);
    }
    if let Some(suffix) = strip_noise_prefix_to_stat_label(label, true) {
        return parse_main_stat_label_direct(suffix);
    }
    Err(format!("unknown main stat label '{label}'"))
}

/// Returns `true` if a leading token looks like short OCR icon noise (`<= 3` chars)
/// or contains non-alphabetic OCR/UI punctuation noise (e.g. `(.`, `W`, `N`, `3%`, `W%`,
/// `;quer`, `définitb.tement`). Pure alphabetic prose words of 4+ chars return `false`.
fn is_ocr_icon_noise_token(token: &str) -> bool {
    let char_count = token.chars().count();
    if char_count == 0 {
        return false;
    }
    char_count <= 3 || !token.chars().all(char::is_alphabetic)
}

/// Strips a single leading icon-noise character attached directly to `HP`, `ATK`, or `DEF`
/// (e.g. `oHP`, `OHP`, `BHP`, `QHP`, `WATK`, `oDEF`, `oHP%`).
fn strip_attached_single_char_icon_prefix(token: &str) -> Option<&str> {
    let trimmed = token.trim();
    let mut chars = trimmed.chars();
    let _first = chars.next()?;
    let rest = chars.as_str();
    let core = rest.trim_end_matches('%').trim_end();
    if core.eq_ignore_ascii_case("hp")
        || core.eq_ignore_ascii_case("atk")
        || core.eq_ignore_ascii_case("def")
    {
        Some(rest)
    } else {
        None
    }
}

/// Scans forward across at most 2 leading short/non-alphabetic OCR icon noise tokens (e.g.
/// `(. `, `W `, `N `, `3% `, `: + `, `;quer définitb.tement `) and returns the first remaining
/// suffix that matches a known main stat or substat label.
///
/// Never strips multi-word English/French prose sentences such as
/// `"Summon a Phantom that increases Crit. Rate 10%"`.
fn strip_noise_prefix_to_stat_label(label: &str, for_main_stat: bool) -> Option<&str> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }

    let matches_suffix = |suffix: &str| -> bool {
        if for_main_stat {
            parse_main_stat_label_direct(suffix).is_ok()
        } else {
            parse_substat_from_label_direct(suffix, 10.0, true).is_ok()
        }
    };

    // Collect whitespace-delimited token spans `(start_byte, end_byte)`.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut in_token = false;
    let mut tok_start = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_whitespace() {
            if in_token {
                spans.push((tok_start, idx));
                in_token = false;
            }
        } else if !in_token {
            tok_start = idx;
            in_token = true;
        }
    }
    if in_token {
        spans.push((tok_start, trimmed.len()));
    }

    // Handle single-char icon noise fused directly onto HP / ATK / DEF (e.g. `oHP`, `BHP`, `WATK`).
    if spans.len() == 1 {
        if let Some(rest) = strip_attached_single_char_icon_prefix(trimmed) {
            if matches_suffix(rest) {
                return Some(rest);
            }
        }
    }

    // Try dropping at most 2 leading short (`<= 3` chars) or non-alphabetic icon-noise tokens.
    let max_drop = spans.len().saturating_sub(1).min(2);
    for drop_count in 1..=max_drop {
        let all_noise = spans[..drop_count]
            .iter()
            .all(|&(s, e)| is_ocr_icon_noise_token(&trimmed[s..e]));
        if !all_noise {
            break;
        }
        let suffix_start = spans[drop_count].0;
        let suffix = trimmed[suffix_start..].trim_start();
        if !suffix.is_empty() {
            if matches_suffix(suffix) {
                return Some(suffix);
            }
            if let Some(rest) = strip_attached_single_char_icon_prefix(suffix) {
                if matches_suffix(rest) {
                    return Some(rest);
                }
            }
        }
    }

    // Also handle noise attached without whitespace right before an ASCII letter (e.g. `3%Crit. DMG`).
    if let Some(&(first_start, first_end)) = spans.first() {
        let first_tok = &trimmed[first_start..first_end];
        for (rel_idx, ch) in first_tok.char_indices().skip(1) {
            if ch.is_ascii_alphabetic() {
                let prefix = &first_tok[..rel_idx];
                if !prefix.chars().all(char::is_alphabetic) && is_ocr_icon_noise_token(prefix) {
                    let suffix = &trimmed[first_start + rel_idx..];
                    if matches_suffix(suffix) {
                        return Some(suffix);
                    }
                    if let Some(rest) = strip_attached_single_char_icon_prefix(suffix) {
                        if matches_suffix(rest) {
                            return Some(rest);
                        }
                    }
                }
            }
        }
    }

    None
}

fn parse_element_dmg_key(key: &str) -> Option<Element> {
    const ELEMENTS: &[(&str, Element)] = &[
        ("spectro", Element::Spectro),
        ("havoc", Element::Havoc),
        ("destruction", Element::Havoc),
        ("glacio", Element::Glacio),
        ("fusion", Element::Fusion),
        ("electro", Element::Electro),
        ("aero", Element::Aero),
    ];

    const SUFFIXES: &[&str] = &[
        "",
        "dmg",
        "dmgbonus",
        "dmgpct",
        "damage",
        "damagebonus",
        "bonus",
        "dgt",
        "degats",
    ];
    const PREFIXES: &[&str] = &[
        "bonusdedgt",
        "bonusdedgtde",
        "bonusdgt",
        "dgt",
        "dgtde",
        "degats",
        "degatsde",
        "bonusdedegats",
        "bonusdegats",
    ];

    for &(elem_name, element) in ELEMENTS {
        if let Some(suffix) = key.strip_prefix(elem_name) {
            if SUFFIXES.contains(&suffix) {
                return Some(element);
            }
        }
        if let Some(prefix) = key.strip_suffix(elem_name) {
            if PREFIXES.contains(&prefix) {
                return Some(element);
            }
        }
    }
    None
}

fn parse_substat_from_label_direct(
    label: &str,
    raw_number: f64,
    had_percent: bool,
) -> Result<SubstatRoll, String> {
    let label_has_percent = label.trim_end().ends_with('%');
    let is_pct_value = label_has_percent || had_percent || (raw_number > 0.0 && raw_number <= 1.0);
    let key = normalize_stat_key(label);

    let kind = match key.as_str() {
        "critrate" | "cr" | "critratepct" | "tauxcrit" | "tauxcritique" | "tauxdecrit"
        | "tauxdecoupcritique" | "chancecrit" => SubstatKind::CritRate,
        "critdmg"
        | "critdamage"
        | "critdmgpct"
        | "cd"
        | "cdmg"
        | "degatscrit"
        | "dgtcrit"
        | "degatscritiques"
        | "degatsdecoupcritique" => SubstatKind::CritDmg,
        "atkpct" | "atkpercent" | "atkpercentage" | "atqpct" | "attackpct" => SubstatKind::AtkPct,
        "flatatk" | "atkflat" | "flatatq" | "atqflat" | "atqfixe" | "atkfixe" => {
            SubstatKind::FlatAtk
        }
        "atk" | "atq" | "attack" | "attaque" => {
            let looks_dropped_pct = (6.0..=12.5).contains(&raw_number)
                || (raw_number > 1.0
                    && raw_number < 20.0
                    && (raw_number - raw_number.round()).abs() > 1e-6);
            if is_pct_value || looks_dropped_pct {
                SubstatKind::AtkPct
            } else {
                SubstatKind::FlatAtk
            }
        }
        "hppct" | "hppercent" | "hppercentage" | "pvpct" | "healthpct" => SubstatKind::HpPct,
        "flathp" | "hpflat" | "flatpv" | "pvflat" | "pvfixe" | "hpfixe" => SubstatKind::FlatHp,
        "hp" | "pv" | "health" | "vie" | "iip" => {
            let looks_dropped_pct = (6.0..=12.5).contains(&raw_number)
                || (raw_number > 1.0
                    && raw_number < 20.0
                    && (raw_number - raw_number.round()).abs() > 1e-6);
            if is_pct_value || looks_dropped_pct {
                SubstatKind::HpPct
            } else {
                SubstatKind::FlatHp
            }
        }
        "defpct" | "defpercent" | "defpercentage" | "defensepct" => SubstatKind::DefPct,
        "flatdef" | "defflat" | "deffixe" | "defensefixe" => SubstatKind::FlatDef,
        "def" | "defense" => {
            let looks_dropped_pct = (7.5..=15.5).contains(&raw_number)
                || (raw_number > 1.0
                    && raw_number < 20.0
                    && (raw_number - raw_number.round()).abs() > 1e-6);
            if is_pct_value || looks_dropped_pct {
                SubstatKind::DefPct
            } else {
                SubstatKind::FlatDef
            }
        }
        "energyregen"
        | "energyregeneration"
        | "energyrecharge"
        | "er"
        | "regenerationdenergie"
        | "regenerationenergie"
        | "regendenergie"
        | "regenenergie"
        | "rechargedenergie"
        | "rechargeenergie" => SubstatKind::EnergyRegen,
        "basicattackdmgbonus"
        | "basicattackdmg"
        | "basicdmgbonus"
        | "basicdmg"
        | "basicdmgpct"
        | "basicatkdmgbonus"
        | "basicatkdmg"
        | "bonusdedgtdattaquenormale"
        | "bonusdgtattaquenormale"
        | "dgtdattaquenormale"
        | "dgtattaquenormale"
        | "degatsdattaquenormale"
        | "bonusdedegatsdattaquenormale" => SubstatKind::BasicDmgPct,
        "basicattack" if is_pct_value => SubstatKind::BasicDmgPct,
        "heavyattackdmgbonus"
        | "heavyattackdmg"
        | "heavydmgbonus"
        | "heavydmg"
        | "heavydmgpct"
        | "heavyatkdmgbonus"
        | "heavyatkdmg"
        | "bonusdedgtdattaquelourde"
        | "bonusdgtattaquelourde"
        | "dgtdattaquelourde"
        | "dgtattaquelourde"
        | "degatsdattaquelourde"
        | "bonusdedegatsdattaquelourde" => SubstatKind::HeavyDmgPct,
        "heavyattack" if is_pct_value => SubstatKind::HeavyDmgPct,
        "resonanceskilldmgbonus"
        | "resonanceskilldmg"
        | "skilldmgbonus"
        | "skilldmg"
        | "skilldmgpct"
        | "bonusdedgtdecompetenceresonatrice"
        | "bonusdedgtdecompetencederesonance"
        | "bonusdgtcompetenceresonatrice"
        | "dgtdecompetenceresonatrice"
        | "dgtdecompetencederesonance"
        | "degatsdecompetenceresonatrice"
        | "degatsdecompetencederesonance" => SubstatKind::SkillDmgPct,
        "resonanceskill" if is_pct_value => SubstatKind::SkillDmgPct,
        "resonanceliberationdmgbonus"
        | "resonanceliberationdmg"
        | "liberationdmgbonus"
        | "liberationdmg"
        | "liberationdmgpct"
        | "bonusdedgtdeliberationresonatrice"
        | "bonusdedgtdeliberationderesonance"
        | "bonusdgtliberationresonatrice"
        | "dgtdeliberationresonatrice"
        | "dgtdeliberationderesonance"
        | "degatsdeliberationresonatrice"
        | "degatsdeliberationderesonance" => SubstatKind::LiberationDmgPct,
        "resonanceliberation" if is_pct_value => SubstatKind::LiberationDmgPct,
        _ => match fuzzy_match_substat_key(&key) {
            Some(matched) => matched,
            None => return Err(format!("unknown substat label '{label}'")),
        },
    };

    let value = if is_flat_substat(kind) {
        raw_number
    } else {
        normalize_percentage(raw_number, had_percent)
    };

    Ok(SubstatRoll { kind, value })
}

fn parse_substat_from_label(
    label: &str,
    raw_number: f64,
    had_percent: bool,
) -> Result<SubstatRoll, String> {
    if let Ok(roll) = parse_substat_from_label_direct(label, raw_number, had_percent) {
        return Ok(roll);
    }
    if let Some(suffix) = strip_noise_prefix_to_stat_label(label, false) {
        return parse_substat_from_label_direct(suffix, raw_number, had_percent);
    }
    Err(format!("unknown substat label '{label}'"))
}

/// Computes the exact Unicode Levenshtein edit distance between `a` and `b`.
#[must_use]
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let a_len = a_chars.len();
    let b_len = b_chars.len();

    if a_len == 0 {
        return b_len;
    }
    if b_len == 0 {
        return a_len;
    }

    let mut prev: Vec<usize> = (0..=b_len).collect();
    let mut curr = vec![0usize; b_len + 1];

    for (i, &a_ch) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &b_ch) in b_chars.iter().enumerate() {
            let cost = usize::from(a_ch != b_ch);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    prev[b_len]
}

/// Built-in canonical list of all 36 official Wuthering Waves (1.0–3.9+) Echo Sonata set names.
pub const KNOWN_SONATA_SET_NAMES: &[&str] = &[
    "Celestial Light",
    "Freezing Frost",
    "Molten Rift",
    "Void Thunder",
    "Sierra Gale",
    "Sun-sinking Eclipse",
    "Moonlit Clouds",
    "Rejuvenating Glow",
    "Lingering Tunes",
    "Eternal Radiance",
    "Frosty Resolve",
    "Empyrean Anthem",
    "Dream of the Lost",
    "Tidebreaking Courage",
    "Midnight Veil",
    "Gusts of Welkin",
    "Windward Pilgrimage",
    "Crown of Valor",
    "Flaming Clawprint",
    "Law of Harmony",
    "Flamewing's Shadow",
    "Thread of Severed Fate",
    "Pact of Neonlight Leap",
    "Halo of Starry Radiance",
    "Rite of Gilded Revelation",
    "Song of Feathered Trace",
    "Sound of True Name",
    "Trailblazing Star",
    "Wishes of Quiet Snowfall",
    "Reel of Spliced Memories",
    "Shadow of Shattered Dreams",
    "Heart of Evil's Purge",
    "Lamp of Nether Road",
    "Flower of Tinged Yearning",
    "Heart of Sworn Vigil",
    "Flash of Electric Reflection",
];

/// Canonical display names of known 4-cost / 3-cost Main-Slot and commonly scanned WuWa Echoes.
pub const KNOWN_MAIN_SLOT_ECHO_NAMES: &[&str] = &[
    "Sentry Construct",
    "Lorelei",
    "Dragon of Dirge",
    "Reminiscence: Fenrico",
    "Reminiscence: Fleurdelys",
    "Reminiscence: Threnodian - Leviathan",
    "Reminiscence: Denia",
    "Thousand-Puppet Pavilion",
    "Fog Lionarch",
    "Fog Lionarch: Body",
    "Smolder",
    "Phantom: Smolder",
    "Fallacy of No Return",
    "Nightmare: Crownless",
    "Nightmare: Inferno Rider",
    "Nightmare: Thundering Mephis",
    "Nightmare: Tempest Mephis",
    "Nightmare: Mourning Aix",
    "Nightmare: Feilian Beringal",
    "Nightmare: Impermanence Heron",
    "Nightmare: Lampylumen Myriad",
    "Nightmare: Hecate",
    "Nightmare: Kelpie",
    "Nightmare: Tambourinist",
    "Nightmare: Havoc Warrior",
    "Capitaneus",
    "Lioness of Glory",
    "The False Sovereign",
    "Lady of the Sea",
    "Corrosaurus",
    "Dreamless",
    "Crownless",
    "Mourning Aix",
    "Inferno Rider",
    "Thundering Mephis",
    "Tempest Mephis",
    "Feilian Beringal",
    "Impermanence Heron",
    "Lampylumen Myriad",
    "Bell-Borne Geochelone",
    "Mech Abomination",
    "Hecate",
    "Lightcrusher",
    "Havoc Dreadmane",
    "Tambourinist",
    "Cyan-Feathered Heron",
    "Violet-Feathered Heron",
    "Twin Nova: Collapsar Blade",
    "Twin Nova: Nebulous Cannon",
];

fn canonicalize_fuzzy_name(raw: &str, known_names: &[&str]) -> Option<String> {
    let raw_key = normalize_stat_key(raw);
    if raw_key.is_empty() {
        return None;
    }

    // Pass 1: exact normalized match (case-insensitive, stripping punctuation/spacing noise).
    for &candidate in known_names {
        if normalize_stat_key(candidate) == raw_key {
            return Some(candidate.to_string());
        }
    }

    // Pass 2: tight Levenshtein fuzzy match with strict unique-best margin.
    let raw_len = raw_key.chars().count();
    if raw_len < 4 {
        return None;
    }

    let mut best: Option<(&str, String, usize, usize)> = None;
    let mut second_best_dist: Option<usize> = None;

    for &candidate in known_names {
        let cand_key = normalize_stat_key(candidate);
        let cand_len = cand_key.chars().count();
        if cand_len < 4 {
            continue;
        }
        let raw_cand_len = candidate.trim().chars().count();
        let max_dist = if cand_len >= 20 {
            4
        } else if cand_len >= 16 || raw_cand_len >= 16 {
            3
        } else if cand_len >= 6 {
            2
        } else {
            1
        };

        if raw_len.abs_diff(cand_len) > max_dist + 2 {
            continue;
        }
        let dist = levenshtein_distance(&raw_key, &cand_key);

        match best {
            None => {
                best = Some((candidate, cand_key, dist, max_dist));
            }
            Some((_, ref best_key, best_dist, _)) => {
                if cand_key == *best_key {
                    continue;
                }
                if dist < best_dist {
                    second_best_dist = Some(best_dist);
                    best = Some((candidate, cand_key, dist, max_dist));
                } else if second_best_dist.is_none_or(|prev| dist < prev) {
                    second_best_dist = Some(dist);
                }
            }
        }
    }

    let (best_name, best_key, best_dist, max_dist) = best?;
    if best_dist > max_dist {
        return None;
    }

    // Guard short candidates so fuzzy edits never exceed 1/3 of normalized length.
    let best_cand_len = best_key.chars().count();
    if best_dist.saturating_mul(3) > best_cand_len {
        return None;
    }

    // Require a strict unique-best margin so ambiguous junk strings never falsely match.
    let required_margin = if best_dist >= 2 { 2 } else { 1 };
    if let Some(runner_up_dist) = second_best_dist {
        if runner_up_dist < best_dist.saturating_add(required_margin) {
            return None;
        }
    }

    Some(best_name.to_string())
}

/// Canonicalizes a raw OCR Sonata set string against `known_sonata_names` using exact
/// normalized matching followed by tight Levenshtein fuzzy matching (`<= 2` edits, or
/// `<= 3` for names `>= 16` chars) with a strict unique-best margin.
#[must_use]
pub fn canonicalize_sonata_set_name(raw: &str, known_sonata_names: &[&str]) -> Option<String> {
    canonicalize_fuzzy_name(raw, known_sonata_names)
}

/// Canonicalizes a raw OCR Echo name against [`KNOWN_MAIN_SLOT_ECHO_NAMES`] using exact
/// normalized matching followed by tight Levenshtein fuzzy matching with a strict unique-best margin.
#[must_use]
pub fn canonicalize_known_echo_name(raw: &str) -> Option<String> {
    canonicalize_fuzzy_name(raw, KNOWN_MAIN_SLOT_ECHO_NAMES)
}

/// Official in-game Sonata set display aliases mapped to their canonical `sonata_sets.json` name.
const SONATA_SET_ALIASES: &[(&str, &str)] = &[("Havoc Eclipse", "Sun-sinking Eclipse")];

fn resolve_sonata_alias(cleaned: &str, known_sonatas: &[&str]) -> Option<String> {
    let alias_names: Vec<&str> = SONATA_SET_ALIASES.iter().map(|&(alias, _)| alias).collect();
    let matched_alias = canonicalize_fuzzy_name(cleaned, &alias_names).or_else(|| {
        if cleaned.len() <= 55 {
            let key = normalize_stat_key(cleaned);
            if key.len() >= 8 {
                for &(alias, _) in SONATA_SET_ALIASES {
                    let alias_key = normalize_stat_key(alias);
                    if alias_key.len() >= 10 && key.contains(&alias_key) {
                        return Some(alias.to_string());
                    }
                }
            }
        }
        None
    })?;

    let target = SONATA_SET_ALIASES
        .iter()
        .find(|&&(alias, _)| alias.eq_ignore_ascii_case(&matched_alias))
        .map(|&(_, canonical)| canonical)?;

    if let Some(&existing) = known_sonatas
        .iter()
        .find(|&&name| name.eq_ignore_ascii_case(target))
    {
        Some(existing.to_string())
    } else {
        Some(target.to_string())
    }
}

fn match_known_sonata_in_line(line: &str, known_sonatas: &[&str]) -> Option<String> {
    let cleaned = strip_sonata_count_suffix(line);
    if cleaned.is_empty() {
        return None;
    }
    if let Some(matched) = canonicalize_sonata_set_name(&cleaned, known_sonatas) {
        return Some(matched);
    }
    if let Some(aliased) = resolve_sonata_alias(&cleaned, known_sonatas) {
        return Some(aliased);
    }

    // Space-stripped containment fallback for short Sonata lines with surrounding icon/piece noise
    // (e.g., `"@ Dreamofthelost (3/3)"`, `"2-Pc Dreamofthelost"`, `"dream_of_the_lost"`).
    if cleaned.len() <= 55 {
        let key = normalize_stat_key(&cleaned);
        if key.len() >= 8 {
            let mut best: Option<(&str, usize)> = None;
            for &candidate in known_sonatas {
                let cand_key = normalize_stat_key(candidate);
                if cand_key.len() >= 10
                    && key.contains(&cand_key)
                    && best.is_none_or(|(_, prev_len)| cand_key.len() > prev_len)
                {
                    best = Some((candidate, cand_key.len()));
                }
            }
            if let Some((name, _)) = best {
                return Some(name.to_string());
            }
        }
    }

    None
}

/// Strips trailing 1–3 character OCR punctuation/artifact tails (e.g. `"Glommoth ‘f'"` ->
/// `"Glommoth"`, `"Ironhoof &"` -> `"Ironhoof"`, `"Mining Reindeer *"` -> `"Mining Reindeer"`,
/// `"Glommoth A"` -> `"Glommoth"`) as a fallback candidate for Echo species matching.
fn strip_echo_species_ocr_tail(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_end_matches(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '&' | '*'
                        | '\''
                        | '"'
                        | '‘'
                        | '’'
                        | '`'
                        | '~'
                        | '|'
                        | '•'
                        | '·'
                        | '—'
                        | '–'
                        | '-'
                        | ','
                        | '.'
                        | ':'
                        | ';'
                        | '/'
                        | '\\'
                        | '✓'
                        | '¥'
                        | '√'
                        | '☑'
                )
        })
        .trim();

    if trimmed.is_empty() {
        return None;
    }

    // Check if the final whitespace-separated token is a 1–3 char OCR artifact tail
    // (e.g., `‘f'`, `f'`, `A`, `&`, `*`) preceded by a substantive Echo name head (`>= 4` chars).
    let mut candidate = trimmed.to_string();
    if let Some((head, tail)) = trimmed.rsplit_once(char::is_whitespace) {
        let tail_chars = tail.chars().count();
        let head_trimmed = head.trim_end();
        let tail_has_punct = tail.chars().any(|c| !c.is_alphanumeric());
        let tail_is_single_letter = tail_chars == 1 && tail.chars().all(char::is_alphabetic);
        if head_trimmed.chars().count() >= 4
            && (1..=3).contains(&tail_chars)
            && (tail_has_punct || tail_is_single_letter)
        {
            candidate = head_trimmed.to_string();
        }
    }

    if candidate != raw.trim() {
        Some(candidate)
    } else {
        None
    }
}

fn match_echo_species_in_dataset<'a>(
    raw: &str,
    dataset: &'a StaticDataset,
) -> Option<&'a EchoSpeciesDefinition> {
    if dataset.echoes.is_empty() {
        return None;
    }
    let raw_key = normalize_stat_key(raw);
    if raw_key.is_empty() {
        return None;
    }

    // Pass 1: exact normalized match on species name or ID.
    for species in &dataset.echoes {
        if normalize_stat_key(&species.name) == raw_key
            || normalize_stat_key(&species.id) == raw_key
        {
            return Some(species);
        }
    }

    // Pass 1b: exact normalized match after stripping trailing 1–3 char OCR artifact tails
    // (e.g. `"Glommoth ‘f'"`, `"Ironhoof &"`, `"Mining Reindeer *"`, `"Glommoth A"`).
    let stripped_tail = strip_echo_species_ocr_tail(raw);
    if let Some(ref cleaned_head) = stripped_tail {
        let head_key = normalize_stat_key(cleaned_head);
        if !head_key.is_empty() {
            for species in &dataset.echoes {
                if normalize_stat_key(&species.name) == head_key
                    || normalize_stat_key(&species.id) == head_key
                {
                    return Some(species);
                }
            }
        }
    }

    // Pass 2: bounded Levenshtein fuzzy match across all species names in the dataset.
    let species_names: Vec<&str> = dataset.echoes.iter().map(|s| s.name.as_str()).collect();
    if let Some(canonical_name) = canonicalize_fuzzy_name(raw, &species_names).or_else(|| {
        stripped_tail
            .as_deref()
            .and_then(|head| canonicalize_fuzzy_name(head, &species_names))
    }) {
        if let Some(species) = dataset
            .echoes
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&canonical_name))
        {
            return Some(species);
        }
    }

    // Pass 3: substring match for longer Echo species names (>= 6 normalized chars),
    // selecting the unique longest match (handles OCR prefixes/suffixes glued to Echo titles).
    let mut best: Option<(&EchoSpeciesDefinition, usize)> = None;
    let mut tied = false;
    for species in &dataset.echoes {
        let cand_key = normalize_stat_key(&species.name);
        if cand_key.len() >= 6 && raw_key.contains(&cand_key) {
            match best {
                None => {
                    best = Some((species, cand_key.len()));
                    tied = false;
                }
                Some((_, best_len)) => {
                    if cand_key.len() > best_len {
                        best = Some((species, cand_key.len()));
                        tied = false;
                    } else if cand_key.len() == best_len {
                        tied = true;
                    }
                }
            }
        }
    }
    if tied {
        None
    } else {
        best.map(|(species, _)| species)
    }
}

/// Refines parsed Echoes on a [`ParsedDiscordCard`] against a live [`StaticDataset`],
/// dynamically canonicalizing Sonata set names against `dataset.sonata_sets` (plus built-in
/// fallbacks), matching Echo species against `dataset.echoes` (canonicalizing names,
/// cross-checking costs, and recovering single-Sonata species), and canonicalizing
/// `locked_by_resonator` to lowercase Resonator IDs.
pub fn refine_parsed_echoes_with_dataset(card: &mut ParsedDiscordCard, dataset: &StaticDataset) {
    let mut known_sonatas: Vec<&str> = dataset
        .sonata_sets
        .iter()
        .map(|set| set.name.as_str())
        .collect();
    for &fallback in KNOWN_SONATA_SET_NAMES {
        if !known_sonatas
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(fallback))
        {
            known_sonatas.push(fallback);
        }
    }

    let res_candidates = build_resonator_candidates(dataset);
    let single_echo_panel = card.echoes.len() == 1;
    let raw_ocr_lines: Vec<&str> = card
        .raw_ocr_text
        .as_deref()
        .map(|raw| {
            raw.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default();

    for echo in &mut card.echoes {
        // 1. Canonicalize Echo species against `dataset.echoes` (fallback to built-in list).
        let matched_species = match_echo_species_in_dataset(&echo.name, dataset);
        if let Some(species) = matched_species {
            echo.name = species.name.clone();
            if let Some(canonical_cost) = species.echo_cost() {
                if echo.cost != canonical_cost
                    && legal_main_stat_range_for_cost(canonical_cost, echo.main_stat_kind)
                        .is_some_and(|(min, max)| {
                            echo.main_stat_value >= min - 1e-9 && echo.main_stat_value <= max + 1e-9
                        })
                {
                    echo.cost = canonical_cost;
                }
            }
        } else if let Some(canonical_name) =
            canonicalize_known_echo_name(&echo.name).or_else(|| {
                strip_echo_species_ocr_tail(&echo.name)
                    .as_deref()
                    .and_then(canonicalize_known_echo_name)
            })
        {
            echo.name = canonical_name;
        }

        // 2. Canonicalize / recover Sonata set against `dataset.sonata_sets` (and IDs).
        if !echo.sonata_set.eq_ignore_ascii_case("unknown") {
            let sonata_key = normalize_stat_key(&echo.sonata_set);
            if let Some(by_id) = dataset
                .sonata_sets
                .iter()
                .find(|s| normalize_stat_key(&s.id) == sonata_key)
            {
                echo.sonata_set = by_id.name.clone();
            } else if let Some(canonical_sonata) =
                match_known_sonata_in_line(&echo.sonata_set, &known_sonatas)
            {
                echo.sonata_set = canonical_sonata;
            }
        }

        // Whole-panel Sonata fallback when single-Echo OCR missed the `Sonata Effect` header.
        if echo.sonata_set.eq_ignore_ascii_case("unknown") && single_echo_panel {
            for line in &raw_ocr_lines {
                if line.len() <= 55 {
                    if let Some(found) = match_known_sonata_in_line(line, &known_sonatas) {
                        echo.sonata_set = found;
                        break;
                    }
                }
            }
        }

        // Single-Sonata species recovery when Sonata is still Unknown.
        if echo.sonata_set.eq_ignore_ascii_case("unknown") {
            if let Some(species) = matched_species {
                if species.sonata_set_ids.len() == 1 {
                    if let Some(set) = dataset.sonata_set(&species.sonata_set_ids[0]) {
                        echo.sonata_set = set.name.clone();
                    }
                }
            }
        }

        // 3. Canonicalize `locked_by_resonator` to canonical lowercase Resonator ID.
        if let Some(ref raw_owner) = echo.locked_by_resonator {
            if let Some(canonical_id) =
                match_resonator_in_dataset(raw_owner, &res_candidates, dataset)
            {
                echo.locked_by_resonator = Some(canonical_id.to_string());
            }
        }
    }
}

/// Bounded fuzzy fallback (`levenshtein <= 1` for keys of length `>= 6`) recovering
/// single-character Windows OCR typos such as `"Resonance Skitl DMG Bonus"`.
fn fuzzy_match_substat_key(key: &str) -> Option<SubstatKind> {
    if key.len() < 6 {
        return None;
    }

    const CANONICAL_KEYS: &[(&str, SubstatKind)] = &[
        ("resonanceskilldmgbonus", SubstatKind::SkillDmgPct),
        ("resonanceskilldmg", SubstatKind::SkillDmgPct),
        ("resonanceliberationdmgbonus", SubstatKind::LiberationDmgPct),
        ("resonanceliberationdmg", SubstatKind::LiberationDmgPct),
        ("basicattackdmgbonus", SubstatKind::BasicDmgPct),
        ("basicattackdmg", SubstatKind::BasicDmgPct),
        ("heavyattackdmgbonus", SubstatKind::HeavyDmgPct),
        ("heavyattackdmg", SubstatKind::HeavyDmgPct),
        ("energyregen", SubstatKind::EnergyRegen),
        ("energyregeneration", SubstatKind::EnergyRegen),
        ("energyrecharge", SubstatKind::EnergyRegen),
        ("critrate", SubstatKind::CritRate),
        ("critdmg", SubstatKind::CritDmg),
        ("critdamage", SubstatKind::CritDmg),
        ("tauxcrit", SubstatKind::CritRate),
        ("tauxcritique", SubstatKind::CritRate),
        ("degatscrit", SubstatKind::CritDmg),
        ("degatscritiques", SubstatKind::CritDmg),
        ("regenerationdenergie", SubstatKind::EnergyRegen),
        ("bonusdedgtdattaquenormale", SubstatKind::BasicDmgPct),
        ("bonusdedgtdattaquelourde", SubstatKind::HeavyDmgPct),
        (
            "bonusdedgtdecompetenceresonatrice",
            SubstatKind::SkillDmgPct,
        ),
        (
            "bonusdedgtdeliberationresonatrice",
            SubstatKind::LiberationDmgPct,
        ),
    ];

    for &(canonical, kind) in CANONICAL_KEYS {
        if key.len().abs_diff(canonical.len()) <= 1 && levenshtein_distance(key, canonical) <= 1 {
            return Some(kind);
        }
    }

    None
}

// ============================================================================
// Official Discord Bot Build-Card & In-Game Echo Panel OCR Text Parser Helpers
// ============================================================================

struct DiscordEchoHeader {
    cost: Option<EchoCost>,
    name: String,
    sonata_set: Option<String>,
    invalid_reason: Option<String>,
}

struct DiscordEchoDraft {
    block_index: usize,
    cost: Option<EchoCost>,
    has_explicit_cost: bool,
    name: String,
    sonata_set: Option<String>,
    main_stat: Option<(MainStatKind, f64)>,
    substats: Vec<SubstatRoll>,
    locked_by_resonator: Option<String>,
    quantity: u32,
    skipped_secondary_main: bool,
    in_echo_skill_section: bool,
    expecting_sonata_name: bool,
    invalid_reason: Option<String>,
}

enum HeaderLineOutcome {
    Metadata,
    StandaloneCandidate {
        name: String,
        populated_resonator_fallback: bool,
    },
}

fn is_decorative_separator(line: &str) -> bool {
    line.chars()
        .all(|c| matches!(c, '-' | '=' | '_' | '*' | '─' | '━' | '•' | ' '))
}

/// Pre-joins multi-line wrapped stat labels (e.g. `"Resonance Liberation"` + `"DMG Bonus 8.6%"`),
/// column-split stat blocks (`N >= 2` bare stat labels followed by `N` bare numeric/percentage values),
/// and single split label/value pairs (e.g. `"Havoc DMG Bonus"` + `"30.0%"`) before line-by-line parsing.
fn pre_join_ocr_lines(raw_text: &str) -> Vec<String> {
    let raw_lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_decorative_separator(line))
        .collect();

    // Pass 1: Join wrapped partial stat prefixes (e.g. `"Resonance Liberation"` + `"DMG Bonus 8.6%"`).
    let mut unwrapped = Vec::with_capacity(raw_lines.len());
    let mut i = 0;
    while i < raw_lines.len() {
        let mut current = raw_lines[i].to_string();
        if i + 1 < raw_lines.len() {
            let current_stripped = strip_bullet_prefix(&current);
            let next_trimmed = raw_lines[i + 1];
            let can_join = split_stat_label_and_value(current_stripped).is_none()
                && ((is_partial_stat_prefix(current_stripped)
                    && starts_with_ci(next_trimmed, "dmg"))
                    || (is_partial_dmg_prefix(current_stripped)
                        && starts_with_ci(next_trimmed, "bonus")));
            if can_join {
                current.push(' ');
                current.push_str(next_trimmed);
                i += 1;
            }
        }
        unwrapped.push(current);
        i += 1;
    }

    // Pass 2: Zip column-split blocks (`N >= 2` bare labels followed by `N` bare values)
    // and single split label/value pairs (`1` bare label followed by `1` bare value).
    let mut joined = Vec::with_capacity(unwrapped.len());
    let mut idx = 0;
    while idx < unwrapped.len() {
        if is_bare_stat_label_line(&unwrapped[idx]) {
            let mut label_count = 1;
            while idx + label_count < unwrapped.len()
                && is_bare_stat_label_line(&unwrapped[idx + label_count])
            {
                label_count += 1;
            }

            let val_start = idx + label_count;
            let mut value_count = 0;
            while val_start + value_count < unwrapped.len()
                && is_bare_stat_value(&unwrapped[val_start + value_count])
            {
                value_count += 1;
            }

            if label_count >= 2 && value_count >= 2 {
                let pairs = label_count.min(value_count);
                for offset in 0..pairs {
                    joined.push(format!(
                        "{} {}",
                        unwrapped[idx + offset],
                        unwrapped[val_start + offset]
                    ));
                }
                for offset in pairs..label_count {
                    joined.push(unwrapped[idx + offset].clone());
                }
                for offset in pairs..value_count {
                    joined.push(unwrapped[val_start + offset].clone());
                }
                idx += label_count + value_count;
                continue;
            }

            if label_count == 1 && value_count >= 1 {
                joined.push(format!("{} {}", unwrapped[idx], unwrapped[idx + 1]));
                idx += 2;
                continue;
            }
        }

        joined.push(unwrapped[idx].clone());
        idx += 1;
    }

    joined
}

fn is_bare_stat_label_line(line: &str) -> bool {
    let stripped = strip_bullet_prefix(line);
    if split_stat_label_and_value(stripped).is_some() {
        return false;
    }
    is_known_stat_label(stripped)
        || strip_noise_prefix_to_stat_label(stripped, true).is_some()
        || strip_noise_prefix_to_stat_label(stripped, false).is_some()
}

fn has_weapon_class_token(line: &str) -> bool {
    let words = tokenize_roster_words(line);
    words.iter().any(|w| {
        matches!(
            w.as_str(),
            "rectifier"
                | "broadblade"
                | "sword"
                | "pistols"
                | "gauntlets"
                | "rectificateur"
                | "epee"
                | "pistolets"
                | "gantelets"
        )
    })
}

fn has_ascension_level_cap_token(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let num_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num_str = &line[num_start..i];
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'/' {
                j += 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                let cap_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                let cap_str = &line[cap_start..j];
                let trailing_ok = j == bytes.len() || !bytes[j].is_ascii_alphanumeric();
                if trailing_ok && !cap_str.is_empty() {
                    if let (Ok(lvl), Ok(cap)) = (num_str.parse::<u8>(), cap_str.parse::<u8>()) {
                        if (1..=90).contains(&lvl)
                            && VALID_WUWA_LEVEL_CAPS.contains(&cap)
                            && lvl <= cap
                        {
                            return true;
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Returns `true` when the OCR text looks like a Weapon details screen (contains weapon markers
/// like `Syntonize`, `Rank 1..5`, a weapon class name, or `Lv. 90/90`) and contains ZERO explicit
/// Echo markers (`COST 1/3/4`, `COS`, `Sonata Effect`, `Echo Skill`).
fn looks_like_weapon_screen_without_echoes(lines: &[String]) -> bool {
    let mut has_weapon_marker = false;
    let mut has_explicit_echo_marker = false;

    for raw_line in lines {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let stripped = strip_bullet_prefix(line);
        let stripped_no_colon = stripped.trim_end_matches(':').trim();
        let section_key = normalize_stat_key(stripped_no_colon);

        if find_echo_cost_tag(line).is_some()
            || is_truncated_cost_header(line)
            || stripped_no_colon.eq_ignore_ascii_case("sonata effect")
            || stripped_no_colon.eq_ignore_ascii_case("sonata effects")
            || stripped_no_colon.eq_ignore_ascii_case("effet sonata")
            || stripped_no_colon.eq_ignore_ascii_case("effets sonata")
            || strip_prefix_ci(
                stripped,
                &[
                    "sonata set:",
                    "sonata:",
                    "set:",
                    "ensemble:",
                    "effet sonata:",
                ],
            )
            .is_some()
            || extract_inline_sonata_with_count(stripped).is_some()
            || section_key == "echoskill"
            || (section_key.len().abs_diff(9) <= 2
                && levenshtein_distance(&section_key, "echoskill") <= 2)
            || stripped_no_colon.eq_ignore_ascii_case("compétence d'écho")
            || stripped_no_colon.eq_ignore_ascii_case("competence d'echo")
        {
            has_explicit_echo_marker = true;
            break;
        }

        let lower = line.to_ascii_lowercase();
        if lower.contains("syntoniz")
            || lower.contains("syntonisation")
            || has_weapon_class_token(line)
            || extract_weapon_rank_from_line(line).is_some()
            || has_ascension_level_cap_token(line)
        {
            has_weapon_marker = true;
        }
    }

    has_weapon_marker && !has_explicit_echo_marker
}

/// Returns `true` when `text` looks like OCR button-icon noise (e.g. `"2 8"`, `"We @6"`,
/// `"me @6"`, `"v Ty"`, `"W C"`, `"@ 6"`) rather than a genuine Echo title.
fn is_echo_title_noise(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || is_ui_noise_line(trimmed) {
        return true;
    }

    let total_alpha = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    if total_alpha < 3 {
        return true;
    }

    // Every real WuWa Echo name has at least one token with >= 3 alphabetic characters
    // (e.g., `Jué`, `Zig Zag`, `Excarat`, `Reminiscence: Fenrico`).
    let max_word_alpha = trimmed
        .split_whitespace()
        .map(|tok| tok.chars().filter(|c| c.is_alphabetic()).count())
        .max()
        .unwrap_or(0);
    if max_word_alpha < 3 {
        return true;
    }

    // Reject fragments polluted with button/icon glyphs (`@`, `©`, `®`, `♥`, etc.) when short.
    let has_icon_glyph = trimmed
        .chars()
        .any(|c| is_sonata_icon_noise_char(c) || matches!(c, '♥' | '♡' | '🔒' | '#'));
    has_icon_glyph && total_alpha < 5
}

fn title_cleanliness_score(candidate: &str) -> (u8, usize) {
    let known = u8::from(canonicalize_known_echo_name(candidate).is_some());
    let has_junk = candidate.chars().any(|c| {
        c.is_ascii_digit()
            || is_sonata_icon_noise_char(c)
            || matches!(c, '@' | '#' | '$' | '%' | '[' | ']' | '{' | '}' | '♥' | '♡')
    });
    let clean_tier = if known == 1 {
        2
    } else if !has_junk {
        1
    } else {
        0
    };
    let alpha_count = candidate.chars().filter(|c| c.is_alphabetic()).count();
    (clean_tier, alpha_count)
}

fn take_recovered_echo_name(
    pending_name_candidates: &mut Vec<(String, bool)>,
    card: &mut ParsedDiscordCard,
) -> String {
    if pending_name_candidates.is_empty() {
        return String::new();
    }

    // Prefer a known Echo species match first, then cleanest alphabetical title, breaking ties
    // by recency (closest line above `COST N`).
    let mut best_idx = pending_name_candidates.len() - 1;
    let mut best_score = title_cleanliness_score(&pending_name_candidates[best_idx].0);

    for (idx, (cand, _)) in pending_name_candidates.iter().enumerate() {
        let score = title_cleanliness_score(cand);
        // Prefer strictly higher tier (known > clean > noisy), and on same tier prefer latest
        // (iterating forward with `>=` on tier picks the latest candidate in the highest tier).
        if score.0 > best_score.0 || (score.0 == best_score.0 && idx >= best_idx) {
            best_score = score;
            best_idx = idx;
        }
    }

    let (recovered_name, populated_resonator_fallback) = pending_name_candidates.remove(best_idx);
    pending_name_candidates.clear();

    if populated_resonator_fallback
        && card.resonator_name.as_deref() == Some(recovered_name.as_str())
    {
        card.resonator_name = None;
    }

    recovered_name
}

fn is_truncated_cost_header(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let Some(&first) = tokens.first() else {
        return false;
    };
    let first_clean = first.trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')' | ':' | '-'));
    let is_cost_word = first_clean.eq_ignore_ascii_case("cos")
        || first_clean.eq_ignore_ascii_case("cost")
        || first_clean.eq_ignore_ascii_case("cout")
        || first_clean.eq_ignore_ascii_case("coût");
    if !is_cost_word {
        return false;
    }
    tokens[1..].iter().all(|tok| {
        let mut chars = tok.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => !ch.is_ascii_digit(),
            _ => false,
        }
    })
}

fn looks_like_main_stat_line(line: &str) -> bool {
    let stripped = strip_bullet_prefix(line);
    let stat_text = strip_prefix_ci(
        stripped,
        &["main stat:", "main:", "stat principale:", "principale:"],
    )
    .unwrap_or(stripped);
    if let Some((label, _, _)) = split_stat_label_and_value(stat_text) {
        parse_main_stat_label(&label).is_ok()
    } else {
        false
    }
}

fn is_partial_stat_prefix(label: &str) -> bool {
    let matches_key = |candidate: &str| {
        let key = normalize_stat_key(candidate);
        matches!(
            key.as_str(),
            "resonanceliberation"
                | "resonanceskill"
                | "heavyattack"
                | "basicattack"
                | "havoc"
                | "spectro"
                | "aero"
                | "glacio"
                | "fusion"
                | "electro"
        )
    };
    if matches_key(label) {
        return true;
    }
    let mut parts = label.split_whitespace();
    if let Some(first) = parts.next() {
        if is_ocr_icon_noise_token(first) {
            let rest = label.trim_start()[first.len()..].trim_start();
            if !rest.is_empty() && matches_key(rest) {
                return true;
            }
        }
    }
    false
}

fn is_partial_dmg_prefix(label: &str) -> bool {
    let matches_key = |candidate: &str| {
        let key = normalize_stat_key(candidate);
        matches!(
            key.as_str(),
            "resonanceliberationdmg"
                | "resonanceskilldmg"
                | "heavyattackdmg"
                | "basicattackdmg"
                | "havocdmg"
                | "spectrodmg"
                | "aerodmg"
                | "glaciodmg"
                | "fusiondmg"
                | "electrodmg"
        )
    };
    if matches_key(label) {
        return true;
    }
    let mut parts = label.split_whitespace();
    if let Some(first) = parts.next() {
        if is_ocr_icon_noise_token(first) {
            let rest = label.trim_start()[first.len()..].trim_start();
            if !rest.is_empty() && matches_key(rest) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` for orphan wrapped stat continuation lines such as `"DMG Bonus"` or `"Bonus"`
/// left behind on the next line after `"9 Resonance Liberation 8.6%"`.
fn is_orphan_stat_continuation_line(line: &str) -> bool {
    let key = normalize_stat_key(line);
    matches!(
        key.as_str(),
        "dmgbonus" | "damagebonus" | "bonus" | "bonusdedgt" | "bonusdedegats"
    )
}

fn is_known_stat_label(label: &str) -> bool {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return false;
    }
    parse_main_stat_label(trimmed).is_ok() || parse_substat_from_label(trimmed, 10.0, true).is_ok()
}

fn is_bare_stat_value(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_echo_metadata_line(trimmed) {
        return false;
    }
    match parse_numeric_str(trimmed) {
        Ok((_, had_percent)) => !(trimmed.starts_with('+') && !had_percent),
        Err(_) => false,
    }
}

fn strip_trailing_echo_icons(text: &str) -> &str {
    text.trim()
        .trim_end_matches(|c: char| c.is_whitespace() || is_sonata_icon_noise_char(c))
        .trim_end()
}

fn strip_trailing_enhancement_badge(text: &str) -> &str {
    let mut current = strip_trailing_echo_icons(text);
    loop {
        let before = current;
        current = strip_trailing_echo_icons(current);

        // Strip trailing `(R)` / `(r)` trademark/OCR artifact.
        if let Some(head) = current
            .strip_suffix("(R)")
            .or_else(|| current.strip_suffix("(r)"))
        {
            current = head.trim_end();
        }

        // Strip trailing `+0..+25` enhancement badge.
        if let Some((head, tail)) = current.rsplit_once(char::is_whitespace) {
            if let Some(digits) = tail.strip_prefix('+') {
                if (1..=2).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
                    current = head.trim_end();
                }
            }
        }

        current = strip_trailing_echo_icons(current);
        if current.len() == before.len() {
            break;
        }
    }
    current
}

fn is_ui_noise_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }

    // Pure symbol / star rating lines (e.g., `★★★★★`, `5★`, `4★`, `✦`)
    if !trimmed.chars().any(|c| c.is_ascii_alphanumeric()) {
        return true;
    }
    if (trimmed.contains('★') || trimmed.contains('☆'))
        && trimmed
            .chars()
            .all(|c| c.is_whitespace() || c.is_ascii_digit() || matches!(c, '★' | '☆'))
    {
        return true;
    }

    // Single-character UI hotkey overlays (e.g., `W`, `C`, `W C`, `F C`)
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if (1..=3).contains(&tokens.len())
        && tokens.iter().all(|tok| {
            let mut chars = tok.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => !ch.is_ascii_digit(),
                _ => false,
            }
        })
    {
        return true;
    }

    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "outline"
            | "remove"
            | "upgrade"
            | "replace"
            | "equip"
            | "unequip"
            | "discard"
            | "lock"
            | "unlock"
            | "tune"
            | "enhance"
            | "details"
            | "info"
            | "stats"
            | "echo"
            | "echoes"
            | "switch"
            | "compare"
            | "lock echo"
            | "discard echo"
    )
}

fn process_discord_header_line(line: &str, card: &mut ParsedDiscordCard) -> HeaderLineOutcome {
    let lower = line.to_ascii_lowercase();

    // Explicit weapon prefix (`Weapon:` / `Arme:`)
    if let Some(rest) = strip_prefix_ci(line, &["weapon:", "arme:"]) {
        parse_weapon_text(rest, card);
        return HeaderLineOutcome::Metadata;
    }

    // Explicit resonator prefix (`Resonator:` / `Résonateur:` / `Character:` / `Personnage:`)
    if let Some(rest) = strip_prefix_ci(
        line,
        &[
            "resonator:",
            "résonateur:",
            "resonateur:",
            "character:",
            "personnage:",
        ],
    ) {
        parse_resonator_text(rest, card);
        return HeaderLineOutcome::Metadata;
    }

    // Any line containing a weapon rank token (`R1..R5`, `Rank 1..5`, `Rang 1..5`) is treated as a weapon line.
    if find_weapon_rank_token(line).is_some() {
        parse_weapon_text(line, card);
        return HeaderLineOutcome::Metadata;
    }

    // Any line containing a level token (`Lv. 90`, `Lvl 90`, `Niv. 90`) sets resonator level/name.
    if find_level_token(line).is_some() {
        parse_resonator_text(line, card);
        return HeaderLineOutcome::Metadata;
    }

    // Fallback: standalone name line before any echo block. Could be a Resonator name on Discord cards
    // or an Echo name positioned above `COST N` on real in-game Echo panels.
    let without_badge = strip_trailing_enhancement_badge(line);
    let cleaned = clean_header_fragment(without_badge);
    if cleaned.is_empty()
        || lower.starts_with("sonata")
        || lower.starts_with("uid")
        || lower.starts_with("echo skill")
    {
        return HeaderLineOutcome::Metadata;
    }

    let mut populated_resonator_fallback = false;
    if card.resonator_name.is_none() && !lower.starts_with("echo") {
        card.resonator_name = Some(cleaned.clone());
        populated_resonator_fallback = true;
    }

    HeaderLineOutcome::StandaloneCandidate {
        name: cleaned,
        populated_resonator_fallback,
    }
}

fn parse_resonator_text(text: &str, card: &mut ParsedDiscordCard) {
    let mut remaining = text.to_string();
    if let Some((start, end, level)) = find_level_token(&remaining) {
        if (1..=120).contains(&level) {
            card.resonator_level = Some(level as u8);
        } else {
            card.warnings.push(format!(
                "ignoring out-of-range resonator level {level} (expected 1..=120)"
            ));
        }
        remaining = remove_span(&remaining, start, end);
    }

    let cleaned = clean_header_fragment(&remaining);
    if !cleaned.is_empty() {
        card.resonator_name = Some(cleaned);
    }
}

fn parse_weapon_text(text: &str, card: &mut ParsedDiscordCard) {
    let mut remaining = text.to_string();
    if let Some((start, end, rank)) = find_weapon_rank_token(&remaining) {
        if (1..=5).contains(&rank) {
            card.weapon_rank = Some(rank as u8);
        } else {
            card.warnings.push(format!(
                "ignoring out-of-range weapon rank {rank} (expected 1..=5)"
            ));
        }
        remaining = remove_span(&remaining, start, end);
    }

    // Strip optional weapon level (e.g., `Ages of Harvest Lv. 90 R1`) without altering resonator_level.
    if let Some((start, end, _)) = find_level_token(&remaining) {
        remaining = remove_span(&remaining, start, end);
    }

    let cleaned = clean_header_fragment(&remaining);
    if !cleaned.is_empty() {
        card.weapon_name = Some(cleaned);
    }
}

fn find_level_token(text: &str) -> Option<(usize, usize, u32)> {
    const PREFIXES: &[&str] = &["niveau", "level", "lvl.", "lvl", "lv.", "lv", "niv.", "niv"];

    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();

    for (idx, _) in lower.char_indices() {
        if idx > 0 {
            let prev = bytes[idx - 1];
            if prev.is_ascii_alphanumeric() {
                continue;
            }
        }
        let slice = &lower[idx..];
        for prefix in PREFIXES {
            if let Some(after_prefix) = slice.strip_prefix(prefix) {
                let mut offset = prefix.len();
                let mut rest = after_prefix;
                // Consume optional colon/dot/spaces
                while let Some(ch) = rest.chars().next() {
                    if ch.is_ascii_whitespace() || ch == ':' || ch == '.' {
                        offset += ch.len_utf8();
                        rest = &rest[ch.len_utf8()..];
                    } else {
                        break;
                    }
                }
                let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                if digit_len > 0 {
                    let num_str = &rest[..digit_len];
                    if let Ok(num) = num_str.parse::<u32>() {
                        let mut end = idx + offset + digit_len;
                        // Consume optional `/90` cap suffix
                        let tail = &lower[end..];
                        if let Some(after_slash) = tail.strip_prefix('/') {
                            let cap_digits =
                                after_slash.bytes().take_while(u8::is_ascii_digit).count();
                            if cap_digits > 0 {
                                end += 1 + cap_digits;
                            }
                        }
                        return Some((idx, end, num));
                    }
                }
            }
        }
    }
    None
}

fn find_weapon_rank_token(text: &str) -> Option<(usize, usize, u32)> {
    let bytes = text.as_bytes();
    let lower = text.to_ascii_lowercase();

    for (idx, _) in lower.char_indices() {
        if idx > 0 && bytes[idx - 1].is_ascii_alphanumeric() {
            continue;
        }
        let slice = &lower[idx..];

        // Match `Rank <N>`, `Rang <N>`, `Syntonization <N>`
        for prefix in ["syntonization", "rank", "rang"] {
            if let Some(after_prefix) = slice.strip_prefix(prefix) {
                let mut offset = prefix.len();
                let mut rest = after_prefix;
                while let Some(ch) = rest.chars().next() {
                    if ch.is_ascii_whitespace() || ch == ':' || ch == '.' {
                        offset += ch.len_utf8();
                        rest = &rest[ch.len_utf8()..];
                    } else {
                        break;
                    }
                }
                let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                if digit_len > 0 {
                    let end = idx + offset + digit_len;
                    let next_is_alnum = bytes.get(end).is_some_and(u8::is_ascii_alphanumeric);
                    if !next_is_alnum {
                        if let Ok(rank) = rest[..digit_len].parse::<u32>() {
                            return Some((idx, end, rank));
                        }
                    }
                }
            }
        }

        // Match standalone `R1`..`R9` (single digit directly after `R`/`r` with word boundary)
        if let Some(after_r) = slice.strip_prefix('r') {
            let digit_len = after_r.bytes().take_while(u8::is_ascii_digit).count();
            if digit_len == 1 {
                let end = idx + 1 + digit_len;
                let next_is_alnum = bytes.get(end).is_some_and(u8::is_ascii_alphanumeric);
                if !next_is_alnum {
                    if let Ok(rank) = after_r[..digit_len].parse::<u32>() {
                        return Some((idx, end, rank));
                    }
                }
            }
        }
    }
    None
}

fn parse_discord_echo_header(line: &str) -> Option<DiscordEchoHeader> {
    let (cost_num, start, end) = find_echo_cost_tag(line)?;
    let (cost, invalid_reason) = match echo_cost_from_u64(u64::from(cost_num)) {
        Ok(valid_cost) => (Some(valid_cost), None),
        Err(reason) => (None, Some(reason)),
    };

    let mut remaining = remove_span(line, start, end);
    remaining = strip_echo_index_prefix(&remaining);
    let without_badge = strip_trailing_enhancement_badge(&remaining);
    let cleaned = clean_header_fragment(without_badge);
    let (name, sonata_set) = if cleaned.is_empty() || is_echo_title_noise(&cleaned) {
        (String::new(), None)
    } else {
        split_echo_name_and_sonata(&cleaned)
    };

    Some(DiscordEchoHeader {
        cost,
        name,
        sonata_set,
        invalid_reason,
    })
}

fn find_echo_cost_tag(line: &str) -> Option<(u32, usize, usize)> {
    // 1. Bracketed tag: `[4]`, `[3]`, `[1]`, `[Cost 4]`, `[Coût 3]` (also catches invalid `[2]`, `[5]`)
    let mut search_from = 0;
    while let Some(open_rel) = line[search_from..].find('[') {
        let open = search_from + open_rel;
        if let Some(close_rel) = line[open + 1..].find(']') {
            let close = open + 1 + close_rel;
            let inner = line[open + 1..close].trim();
            if let Some(num) = parse_bracket_cost_inner(inner) {
                return Some((num, open, close + 1));
            }
            search_from = close + 1;
        } else {
            break;
        }
    }

    // 2. Word-boundary `Cost <N>` / `Coût <N>` / `Cout <N>` / `Cost:<N>` / `Cost<N>` (optionally wrapped in `(...)`)
    let bytes = line.as_bytes();
    for (idx, ch) in line.char_indices() {
        if idx > 0 {
            let prev = bytes[idx - 1];
            if prev.is_ascii_alphanumeric() {
                continue;
            }
        }
        if !matches!(ch, 'c' | 'C') {
            continue;
        }
        let slice = &line[idx..];
        let matched_prefix_len = ["cost", "cout", "coût"].iter().find_map(|prefix| {
            if starts_with_ci(slice, prefix) {
                let prefix_chars = prefix.chars().count();
                Some(
                    slice
                        .char_indices()
                        .nth(prefix_chars)
                        .map_or(slice.len(), |(offset, _)| offset),
                )
            } else {
                None
            }
        });

        if let Some(prefix_len) = matched_prefix_len {
            let mut offset = prefix_len;
            let mut rest = &slice[prefix_len..];
            while let Some(c) = rest.chars().next() {
                if c.is_ascii_whitespace() || c == ':' || c == '-' {
                    offset += c.len_utf8();
                    rest = &rest[c.len_utf8()..];
                } else {
                    break;
                }
            }
            let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digit_len > 0 {
                let raw_end = idx + offset + digit_len;
                let next_is_alnum = bytes.get(raw_end).is_some_and(u8::is_ascii_alphanumeric);
                if !next_is_alnum {
                    if let Ok(num) = rest[..digit_len].parse::<u32>() {
                        let (span_start, span_end) = expand_enclosing_parens(line, idx, raw_end);
                        return Some((num, span_start, span_end));
                    }
                }
            }
        }
    }

    None
}

fn parse_bracket_cost_inner(inner: &str) -> Option<u32> {
    if inner.len() == 1 && inner.bytes().all(|b| b.is_ascii_digit()) {
        return inner.parse::<u32>().ok();
    }
    let key = normalize_stat_key(inner);
    if let Some(digits) = key
        .strip_prefix("cost")
        .or_else(|| key.strip_prefix("cout"))
    {
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return digits.parse::<u32>().ok();
        }
    }
    None
}

fn expand_enclosing_parens(line: &str, start: usize, end: usize) -> (usize, usize) {
    let before = &line[..start];
    let after = &line[end..];
    if before.ends_with('(') && after.starts_with(')') {
        (start - 1, end + 1)
    } else {
        (start, end)
    }
}

fn strip_echo_index_prefix(text: &str) -> String {
    let trimmed = text.trim();
    for prefix in ["echo", "écho"] {
        if let Some(after) = strip_prefix_ci(trimmed, &[prefix]) {
            let after_ws = after.trim_start();
            let after_hash = after_ws.strip_prefix('#').unwrap_or(after_ws);
            let digits = after_hash.bytes().take_while(u8::is_ascii_digit).count();
            if digits > 0 {
                let rest = &after_hash[digits..];
                if let Some(after_sep) = rest
                    .trim_start()
                    .strip_prefix(':')
                    .or_else(|| rest.trim_start().strip_prefix('-'))
                {
                    return after_sep.trim().to_string();
                }
            } else if let Some(after_colon) = after_ws.strip_prefix(':') {
                return after_colon.trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

fn split_echo_name_and_sonata(cleaned: &str) -> (String, Option<String>) {
    // Check trailing parenthesized sonata set: `Lightcrusher (Celestial Light)`
    if let Some(without_close) = cleaned.strip_suffix(')') {
        if let Some(open_idx) = without_close.rfind('(') {
            let name = clean_header_fragment(&without_close[..open_idx]);
            let sonata = clean_header_fragment(&without_close[open_idx + 1..]);
            if !name.is_empty() && !sonata.is_empty() {
                return (name, Some(sonata));
            }
        }
    }

    for sep in [" | ", " - ", " — ", " – ", " / ", "|"] {
        if let Some((left, right)) = cleaned.split_once(sep) {
            let name = clean_header_fragment(left);
            let sonata = clean_header_fragment(right);
            if !name.is_empty() && !sonata.is_empty() {
                return (name, Some(sonata));
            }
        }
    }

    (cleaned.to_string(), None)
}

fn is_fraction_count(token: &str) -> bool {
    let compact: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    let Some((left, right)) = compact.split_once('/') else {
        return false;
    };
    (1..=2).contains(&left.len())
        && (1..=2).contains(&right.len())
        && left.bytes().all(|b| b.is_ascii_digit())
        && right.bytes().all(|b| b.is_ascii_digit())
}

fn is_sonata_icon_noise_char(c: char) -> bool {
    matches!(
        c,
        '@' | '©'
            | '®'
            | '♦'
            | '★'
            | '☆'
            | '✦'
            | '✧'
            | '◇'
            | '◆'
            | '●'
            | '○'
            | '•'
            | '¤'
            | '°'
            | '™'
            | '✓'
            | '¥'
            | '√'
            | '☑'
    )
}

/// Returns `true` for parenthesized set-piece counts such as `(2/2)`, `(2/5)`, `(3/3)`, `(5/5)`,
/// as well as OCR slash-misreads like `(272)`, `(275)`, `(373)`, `(575)`, `(212)`, `(2l2)`.
fn is_sonata_count_parenthetical(token: &str) -> bool {
    if is_fraction_count(token) {
        return true;
    }
    let compact: Vec<char> = token.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() == 3
        && matches!(compact[0], '0'..='5')
        && matches!(compact[1], '7' | '1' | 'l' | 'I' | '|')
        && matches!(compact[2], '2' | '3' | '5')
}

fn is_sonata_piece_fraction(token: &str) -> bool {
    let compact: String = token.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some((left, right)) = compact.split_once('/') {
        if let (Ok(num), Ok(den)) = (left.parse::<u8>(), right.parse::<u8>()) {
            return (2..=5).contains(&den) && num <= den;
        }
        return false;
    }
    is_sonata_count_parenthetical(token)
}

fn extract_inline_sonata_with_count(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let without_close = trimmed.strip_suffix(')')?;
    let open_idx = without_close.rfind('(')?;
    if !is_sonata_piece_fraction(&without_close[open_idx + 1..]) {
        return None;
    }
    let cleaned = strip_sonata_count_suffix(trimmed);
    let alpha_count = cleaned.chars().filter(|c| c.is_alphabetic()).count();
    let word_count = cleaned.split_whitespace().count();
    if alpha_count >= 3
        && !cleaned.contains('.')
        && cleaned.len() <= 60
        && (1..=6).contains(&word_count)
    {
        Some(cleaned)
    } else {
        None
    }
}

fn strip_sonata_count_suffix(text: &str) -> String {
    let mut current = text.trim();

    // Strip trailing parenthesized count such as `(3/3)`, `(2/5)`, `(2/2)`, `(5/5)`, `(272)`.
    if let Some(without_close) = current.strip_suffix(')') {
        if let Some(open_idx) = without_close.rfind('(') {
            if is_sonata_count_parenthetical(&without_close[open_idx + 1..]) {
                current = without_close[..open_idx].trim_end();
            }
        }
    }

    // Strip bare trailing fraction count such as `Dream of the Lost 3/3`.
    if let Some((head, tail)) = current.rsplit_once(char::is_whitespace) {
        if is_fraction_count(tail) {
            current = head.trim_end();
        }
    }

    // Strip stray OCR icon/checkbox glyphs (e.g., `@`, `©`, `✓`, `¥`, `√`, `☑`, `•`) around the Sonata name.
    let without_icons: String = current
        .chars()
        .filter(|&c| !is_sonata_icon_noise_char(c))
        .collect();

    let mut fragment = clean_header_fragment(&without_icons);

    // Strip leading single-char OCR checkbox/bullet misreads (`v `, `o `, `x `) before Sonata name.
    loop {
        let mut chars = fragment.chars();
        let Some(first) = chars.next() else {
            break;
        };
        if matches!(first, 'v' | 'V' | 'o' | 'O' | 'x' | 'X') {
            let rest = chars.as_str();
            if let Some(after_ws) = rest.strip_prefix(char::is_whitespace) {
                let next = after_ws.trim_start();
                if !next.is_empty() {
                    fragment = next.to_string();
                    continue;
                }
            }
        }
        break;
    }

    fragment
}

fn infer_cost_from_main_stat(kind: MainStatKind) -> Option<EchoCost> {
    match kind {
        MainStatKind::CritRate | MainStatKind::CritDmg | MainStatKind::HealingBonus => {
            Some(EchoCost::Cost4)
        }
        MainStatKind::ElementalDmg(_) | MainStatKind::EnergyRegen => Some(EchoCost::Cost3),
        MainStatKind::AtkPct | MainStatKind::HpPct | MainStatKind::DefPct => None,
    }
}

/// Deterministically infers [`EchoCost`] from a parsed `(MainStatKind, main_stat_value)` pair
/// when OCR missed or truncated the `COST N` badge.
fn infer_cost_from_main_stat_and_value(kind: MainStatKind, value: f64) -> Option<EchoCost> {
    if let Some(cost) = infer_cost_from_main_stat(kind) {
        return Some(cost);
    }

    match kind {
        // Lv25 ATK%: Cost 1 = 18.0%, Cost 3 = 30.0%, Cost 4 = 33.0%
        MainStatKind::AtkPct => {
            if (0.14..=0.22).contains(&value) {
                Some(EchoCost::Cost1)
            } else if (0.27..=0.315).contains(&value) {
                Some(EchoCost::Cost3)
            } else if value > 0.315 && value <= 0.40 {
                Some(EchoCost::Cost4)
            } else {
                None
            }
        }
        // Lv25 HP%: Cost 1 = 22.8%, Cost 3 = 30.0%, Cost 4 = 33.0%
        MainStatKind::HpPct => {
            if (0.19..=0.26).contains(&value) {
                Some(EchoCost::Cost1)
            } else if (0.27..=0.315).contains(&value) {
                Some(EchoCost::Cost3)
            } else if value > 0.315 && value <= 0.40 {
                Some(EchoCost::Cost4)
            } else {
                None
            }
        }
        // Lv25 DEF%: Cost 1 = 18.0%, Cost 3 = 38.0%, Cost 4 = 41.8%
        MainStatKind::DefPct => {
            if (0.14..=0.22).contains(&value) {
                Some(EchoCost::Cost1)
            } else if (0.34..=0.40).contains(&value) {
                Some(EchoCost::Cost3)
            } else if value > 0.40 && value <= 0.50 {
                Some(EchoCost::Cost4)
            } else {
                None
            }
        }
        MainStatKind::CritRate
        | MainStatKind::CritDmg
        | MainStatKind::HealingBonus
        | MainStatKind::ElementalDmg(_)
        | MainStatKind::EnergyRegen => None,
    }
}

fn infer_cost_from_fixed_secondary_main_stat(
    kind: SubstatKind,
    value: f64,
    had_percent: bool,
) -> Option<EchoCost> {
    if had_percent {
        return None;
    }
    match kind {
        // Max Flat ATK substat roll in WuWa is 60; +25 fixed secondary is 150 (Cost 4) or 100 (Cost 3).
        SubstatKind::FlatAtk if (120.0..=200.0).contains(&value) => Some(EchoCost::Cost4),
        SubstatKind::FlatAtk if (75.0..120.0).contains(&value) => Some(EchoCost::Cost3),
        // Max Flat HP substat roll in WuWa is 580; +25 Cost 1 fixed secondary is 2280.
        SubstatKind::FlatHp if (800.0..=2500.0).contains(&value) => Some(EchoCost::Cost1),
        _ => None,
    }
}

fn extract_equipped_by(text: &str) -> Option<String> {
    const MARKERS: &[&str] = &["equipped by", "équipé par", "equipe par"];
    let lower = text.to_lowercase();
    for marker in MARKERS {
        if let Some(pos) = lower.find(marker) {
            let prev_is_alnum = lower[..pos]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
            if prev_is_alnum {
                continue;
            }
            let prefix_chars = lower[..pos + marker.len()].chars().count();
            let byte_offset = text
                .char_indices()
                .nth(prefix_chars)
                .map_or(text.len(), |(idx, _)| idx);
            let after = &text[byte_offset..];
            let rest = if let Some(after_colon) = after.trim_start().strip_prefix(':') {
                after_colon
            } else if after.chars().next().is_some_and(char::is_whitespace) {
                after
            } else {
                continue;
            };
            let name = clean_header_fragment(rest);
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

fn is_fixed_secondary_main_stat(
    cost: Option<EchoCost>,
    kind: SubstatKind,
    value: f64,
    had_percent: bool,
) -> bool {
    if had_percent {
        return false;
    }
    match (cost, kind) {
        (Some(EchoCost::Cost4), SubstatKind::FlatAtk) => (10.0..=200.0).contains(&value),
        (Some(EchoCost::Cost3), SubstatKind::FlatAtk) => (10.0..=150.0).contains(&value),
        (Some(EchoCost::Cost1), SubstatKind::FlatHp) => (200.0..=2500.0).contains(&value),
        _ => false,
    }
}

fn has_substat_bullet_marker(line: &str) -> bool {
    line.trim_start()
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '+' | '-' | '•' | '*' | '·' | '>' | '✦' | '✧' | '◇' | '◆'))
}

fn is_exact_legal_flat_hp(value: f64) -> bool {
    SubstatKind::FlatHp
        .legal_roll_values()
        .iter()
        .any(|&tier| (tier - value).abs() < 1e-9)
}

/// Returns `true` when `value` matches an exact legal 5-star Wuthering Waves substat roll tier
/// for `kind` (within `1e-4` for percentage substats or `0.5` for flat substats).
#[must_use]
pub fn is_exact_legal_substat_roll(kind: SubstatKind, value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    let tol = if is_flat_substat(kind) { 0.5 } else { 1e-4 };
    kind.legal_roll_values()
        .iter()
        .any(|&tier| (tier - value).abs() <= tol)
}

/// Validates and recovers a labeled WuWa substat roll against the exact discrete 5-star roll table.
///
/// - Snaps exact/single-digit-glitch readings to their canonical legal tier via
///   [`SubstatKind::snap_ocr_value`].
/// - For percentage substats, recovers dropped decimal points across all disjoint OCR scales
///   (e.g. `Crit. Rate 81%` -> `0.81 / 10 = 0.081`, `Crit. DMG 162%` -> `1.62 / 10 = 0.162`,
///   `Energy Regen 108%` -> `1.08 / 10 = 0.108`, or raw unnormalized `8.1` / `81.0` / `162.0`).
/// - Returns `value` unchanged if no unique canonical tier matches (never mangles custom inputs).
#[must_use]
pub fn snap_or_recover_substat_roll(kind: SubstatKind, value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    if let Some(snapped) = kind.snap_ocr_value(value) {
        return snapped;
    }
    if !is_flat_substat(kind) {
        for divisor in [10.0, 100.0, 1000.0] {
            if let Some(snapped) = kind.snap_ocr_value(value / divisor) {
                return snapped;
            }
        }
    }
    value
}

/// Estimates an Echo's upgrade level (`0..=25`) from its primary main stat value using the
/// linear Lv0..Lv25 5-star scaling table in [`legal_main_stat_range_for_cost`].
#[must_use]
pub fn estimate_echo_level(
    cost: EchoCost,
    main_stat_kind: MainStatKind,
    main_stat_value: f64,
) -> Option<u8> {
    if !main_stat_value.is_finite() {
        return None;
    }
    let (min_tol, max_tol) = legal_main_stat_range_for_cost(cost, main_stat_kind)?;
    const RANGE_TOL: f64 = 0.005;
    let lv0 = min_tol + RANGE_TOL;
    let lv25 = max_tol - RANGE_TOL;
    let span = lv25 - lv0;
    if span <= 1e-6 || main_stat_value < min_tol - 1e-6 || main_stat_value > max_tol + 1e-6 {
        return None;
    }
    let ratio = ((main_stat_value - lv0) / span).clamp(0.0, 1.0);
    Some((ratio * 25.0).round() as u8)
}

/// Returns the maximum number of unlocked substats (`0..=5`) allowed at an Echo's `level` (`0..=25`).
#[must_use]
pub const fn expected_substat_count(level: u8) -> usize {
    let clamped = if level > 25 { 25 } else { level };
    (clamped / 5) as usize
}

/// Recovers standalone unlabeled Flat HP substat rows (`320`, `360`, `390`, `430`, `470`, `510`,
/// `540`, `580` — a 100% exclusive WuWa substat range) from `raw_lines` when `"HP"` was obscured
/// by background motion, ONLY if `FlatHp` is not already present and `substats.len() < max_substats`.
///
/// Returns the number of recovered substats (`0` or `1`).
pub fn recover_unlabeled_unique_substats(
    raw_lines: &[&str],
    substats: &mut Vec<SubstatRoll>,
    max_substats: usize,
) -> usize {
    let cap = max_substats.min(5);
    if substats.len() >= cap || substats.iter().any(|roll| roll.kind == SubstatKind::FlatHp) {
        return 0;
    }

    for &line in raw_lines {
        let stripped = strip_bullet_prefix(line.trim());
        if stripped.is_empty() || stripped.starts_with('+') {
            continue;
        }
        if let Ok((value, false)) = parse_numeric_str(stripped) {
            if is_exact_legal_flat_hp(value) {
                substats.push(SubstatRoll {
                    kind: SubstatKind::FlatHp,
                    value: SubstatKind::FlatHp.snap_ocr_value(value).unwrap_or(value),
                });
                return 1;
            }
        }
    }

    0
}

fn is_unknown_echo_sonata(sonata: &str) -> bool {
    let trimmed = sonata.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown")
}

fn is_unknown_echo_species_name(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.eq_ignore_ascii_case("unknown echo")
        || trimmed.starts_with("Echo #")
}

fn substat_values_match(kind: SubstatKind, a: f64, b: f64) -> bool {
    let tol = if is_flat_substat(kind) { 1.0 } else { 2e-4 };
    (a - b).abs() <= tol
}

fn substat_within_bounds(roll: SubstatRoll) -> bool {
    if !roll.value.is_finite() || roll.value <= 0.0 {
        return false;
    }
    let b = roll.kind.roll_bounds();
    roll.value >= b.min - 1e-4 && roll.value <= b.max + 1e-4
}

/// Returns `true` when two Echo observations `a` and `b` refer to the same underlying Echo
/// across consecutive/multi-frame scans (same normalized species name, cost, main stat/level,
/// compatible Sonata, and non-conflicting substats whose union fits within the level cap).
#[must_use]
pub fn echoes_match_for_consensus(a: &Echo, b: &Echo) -> bool {
    if a.cost != b.cost || a.main_stat_kind != b.main_stat_kind {
        return false;
    }
    if (a.main_stat_value - b.main_stat_value).abs() > 1e-3 {
        return false;
    }
    let a_known_species = !is_unknown_echo_species_name(&a.name);
    let b_known_species = !is_unknown_echo_species_name(&b.name);
    if a_known_species
        && b_known_species
        && normalize_species_key(&a.name) != normalize_species_key(&b.name)
    {
        return false;
    }
    if !is_unknown_echo_sonata(&a.sonata_set)
        && !is_unknown_echo_sonata(&b.sonata_set)
        && !a
            .sonata_set
            .trim()
            .eq_ignore_ascii_case(b.sonata_set.trim())
    {
        return false;
    }

    let max_substats = estimate_echo_level(a.cost, a.main_stat_kind, a.main_stat_value)
        .map_or(5, expected_substat_count)
        .max(a.substats.len())
        .max(b.substats.len())
        .min(5);

    if a.substats.is_empty() && b.substats.is_empty() {
        return true;
    }

    let mut union_kinds: Vec<SubstatKind> = Vec::with_capacity(5);
    let mut shared_compatible = 0usize;

    for ra in &a.substats {
        if !union_kinds.contains(&ra.kind) {
            union_kinds.push(ra.kind);
        }
    }

    for rb in &b.substats {
        if let Some(ra) = a.substats.iter().find(|r| r.kind == rb.kind) {
            let va = snap_or_recover_substat_roll(ra.kind, ra.value);
            let vb = snap_or_recover_substat_roll(rb.kind, rb.value);
            if substat_values_match(ra.kind, va, vb) {
                shared_compatible += 1;
            } else if is_exact_legal_substat_roll(ra.kind, va)
                && is_exact_legal_substat_roll(rb.kind, vb)
            {
                // Two distinct exact legal roll tiers for the same substat kind -> different Echoes!
                return false;
            } else {
                // One side is an OCR glitch (off-table value) while the other is legal: compatible!
                shared_compatible += 1;
            }
        } else {
            union_kinds.push(rb.kind);
        }
    }

    if union_kinds.len() > max_substats {
        return false;
    }

    // Require concrete substat overlap when both observations have multiple substats so two
    // different low-level Echoes with disjoint substat lines never collapse into one.
    if a.substats.len() >= 2 && b.substats.len() >= 2 && shared_compatible == 0 {
        return false;
    }
    if a.substats.len() >= 3 && b.substats.len() >= 3 && shared_compatible < 2 {
        return false;
    }

    true
}

/// Deterministically merges two observations (`base` and `incoming`) of the same Echo across
/// multiple frames or OCR passes:
/// - Preserves known species name over `"Unknown Echo"` / empty.
/// - Preserves known Sonata set over `"Unknown"` / empty.
/// - Preserves known `locked_by_resonator` (`owner_resonator_id`) over `None`.
/// - Unions substats (snapping & preferring values matching the exact discrete WuWa roll table,
///   capped at `expected_substat_count(level)`).
/// - Preserves the higher `quantity` (`owned_count`) for stacked `+0` Echoes.
#[must_use]
pub fn merge_echo_frame_consensus(base: &Echo, incoming: &Echo) -> Echo {
    let mut merged = base.clone();

    if merged.id.trim().is_empty() && !incoming.id.trim().is_empty() {
        merged.id = incoming.id.clone();
    }
    if is_unknown_echo_species_name(&merged.name) && !is_unknown_echo_species_name(&incoming.name) {
        merged.name = incoming.name.clone();
    }
    if is_unknown_echo_sonata(&merged.sonata_set) && !is_unknown_echo_sonata(&incoming.sonata_set) {
        merged.sonata_set = incoming.sonata_set.clone();
    }
    if merged.locked_by_resonator.is_none() && incoming.locked_by_resonator.is_some() {
        merged.locked_by_resonator = incoming.locked_by_resonator.clone();
    }
    merged.quantity = merged.quantity.max(incoming.quantity).clamp(1, 999);

    let max_substats =
        estimate_echo_level(merged.cost, merged.main_stat_kind, merged.main_stat_value)
            .map_or(5, expected_substat_count)
            .min(5);

    let mut consensus_substats: Vec<SubstatRoll> = Vec::with_capacity(max_substats);
    for roll in &base.substats {
        if consensus_substats.len() >= max_substats {
            break;
        }
        let snapped = SubstatRoll {
            kind: roll.kind,
            value: snap_or_recover_substat_roll(roll.kind, roll.value),
        };
        if !consensus_substats.iter().any(|r| r.kind == snapped.kind) {
            consensus_substats.push(snapped);
        }
    }

    for roll in &incoming.substats {
        let snapped = SubstatRoll {
            kind: roll.kind,
            value: snap_or_recover_substat_roll(roll.kind, roll.value),
        };
        if let Some(existing) = consensus_substats
            .iter_mut()
            .find(|r| r.kind == snapped.kind)
        {
            let existing_exact = is_exact_legal_substat_roll(existing.kind, existing.value);
            let incoming_exact = is_exact_legal_substat_roll(snapped.kind, snapped.value);
            if (!existing_exact && incoming_exact)
                || (!existing_exact
                    && !incoming_exact
                    && !substat_within_bounds(*existing)
                    && substat_within_bounds(snapped))
            {
                *existing = snapped;
            }
        } else if consensus_substats.len() < max_substats && substat_within_bounds(snapped) {
            consensus_substats.push(snapped);
        }
    }

    merged.substats = consensus_substats;
    merged
}

fn can_recover_flat_hp_substat(draft: &DiscordEchoDraft) -> bool {
    let Some((main_kind, main_val)) = draft.main_stat else {
        return false;
    };
    let max_substats = draft
        .cost
        .and_then(|c| estimate_echo_level(c, main_kind, main_val))
        .map_or(5, expected_substat_count);
    draft.substats.len() < max_substats
        && !draft
            .substats
            .iter()
            .any(|roll| roll.kind == SubstatKind::FlatHp)
        && (draft.skipped_secondary_main
            || !draft.substats.is_empty()
            || draft.cost != Some(EchoCost::Cost1))
}

fn process_discord_echo_line(line: &str, draft: &mut DiscordEchoDraft, warnings: &mut Vec<String>) {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_echo_metadata_line(trimmed) || is_ui_noise_line(trimmed) {
        return;
    }

    let has_leading_substat_marker = has_substat_bullet_marker(trimmed);
    let stripped = strip_bullet_prefix(trimmed);
    if stripped.is_empty() || is_echo_metadata_line(stripped) || is_ui_noise_line(stripped) {
        return;
    }

    // `Owned: N` / `Owned N` / `Possédé : N` stacked +0 Echo quantity line
    if let Some(qty) = parse_owned_quantity_line(stripped) {
        draft.quantity = qty;
        return;
    }

    // `Equipped by <Resonator>` (recognized anywhere in the line, tolerating avatar icon noise like `G) Equipped by Phrolova`)
    if let Some(name) = extract_equipped_by(stripped) {
        draft.locked_by_resonator = Some(name);
        draft.expecting_sonata_name = false;
        return;
    }

    // Section header: `Sonata Effect` (the Sonata set name appears on the immediately following line)
    let stripped_no_colon = stripped.trim_end_matches(':').trim();
    if stripped_no_colon.eq_ignore_ascii_case("sonata effect")
        || stripped_no_colon.eq_ignore_ascii_case("sonata effects")
        || stripped_no_colon.eq_ignore_ascii_case("effet sonata")
        || stripped_no_colon.eq_ignore_ascii_case("effets sonata")
    {
        draft.in_echo_skill_section = true;
        draft.expecting_sonata_name = true;
        return;
    }

    // Explicit inline Sonata set line (e.g., `Sonata: Rejuvenating Glow`)
    if let Some(sonata) = strip_prefix_ci(
        stripped,
        &[
            "sonata set:",
            "sonata:",
            "set:",
            "ensemble:",
            "effet sonata:",
        ],
    ) {
        let cleaned = strip_sonata_count_suffix(sonata);
        if !cleaned.is_empty() {
            draft.sonata_set = Some(cleaned);
        }
        draft.expecting_sonata_name = false;
        return;
    }

    // Next non-empty line after a `Sonata Effect` header carries the Sonata set name (e.g., `Dream of the Lost (3/3)`).
    // Skip noise/piece-description lines instead of blindly consuming them as the Sonata name.
    if draft.expecting_sonata_name {
        if let Some(matched) = match_known_sonata_in_line(stripped, KNOWN_SONATA_SET_NAMES) {
            draft.sonata_set = Some(matched);
            draft.expecting_sonata_name = false;
            return;
        }
        let cleaned = strip_sonata_count_suffix(stripped);
        let lower_clean = cleaned.to_ascii_lowercase();
        let is_piece_desc = lower_clean.starts_with("2-pc")
            || lower_clean.starts_with("3-pc")
            || lower_clean.starts_with("5-pc")
            || lower_clean.starts_with("2pc")
            || lower_clean.starts_with("3pc")
            || lower_clean.starts_with("5pc")
            || lower_clean.starts_with("2-piece")
            || lower_clean.starts_with("3-piece")
            || lower_clean.starts_with("5-piece")
            || lower_clean.starts_with("2 piece")
            || lower_clean.starts_with("3 piece")
            || lower_clean.starts_with("5 piece");
        let alpha_count = cleaned.chars().filter(|c| c.is_alphabetic()).count();
        if !cleaned.is_empty()
            && !is_piece_desc
            && !is_echo_title_noise(&cleaned)
            && alpha_count >= 4
            && cleaned.len() <= 45
            && !cleaned.contains('.')
        {
            draft.sonata_set = Some(cleaned);
            draft.expecting_sonata_name = false;
        }
        return;
    }

    // Inline Sonata line with trailing piece count (e.g., `Dream of the Lost @ (3/3)`)
    // or standalone known Sonata name (including space-stripped `Dreamofthelost`) when the
    // `Sonata Effect` header line was dropped by OCR.
    if draft.sonata_set.is_none() {
        if let Some(matched) = match_known_sonata_in_line(stripped, KNOWN_SONATA_SET_NAMES) {
            if stripped.len() <= 55 && !stripped.contains('.') {
                draft.sonata_set = Some(matched);
                return;
            }
        }
        if let Some(sonata) = extract_inline_sonata_with_count(stripped) {
            draft.sonata_set = Some(sonata);
            return;
        }
    }

    // Section header: `Echo Skill` — stop parsing substats so flavor text never corrupts stats or emits warnings
    let section_key = normalize_stat_key(stripped_no_colon);
    if section_key == "echoskill"
        || (section_key.len().abs_diff(9) <= 2
            && levenshtein_distance(&section_key, "echoskill") <= 2)
        || stripped_no_colon.eq_ignore_ascii_case("compétence d'écho")
        || stripped_no_colon.eq_ignore_ascii_case("competence d'echo")
    {
        draft.in_echo_skill_section = true;
        return;
    }

    if draft.in_echo_skill_section {
        return;
    }

    if is_orphan_stat_continuation_line(stripped) {
        return;
    }

    let (explicit_main, explicit_sub, stat_text) = if let Some(rest) = strip_prefix_ci(
        stripped,
        &["main stat:", "main:", "stat principale:", "principale:"],
    ) {
        (true, false, rest)
    } else if let Some(rest) =
        strip_prefix_ci(stripped, &["substat:", "sub stat:", "sub:", "sous-stat:"])
    {
        (false, true, rest)
    } else {
        (false, false, stripped)
    };

    let Some((label, number, had_percent)) = split_stat_label_and_value(stat_text) else {
        // Recover Cost-1 bare percentage main stats when Windows OCR drops the main stat label
        // (supports both Lv25 e.g. `1800/0` -> `18.0%` ATK%, `22.8%` -> HP% and unmaxed +0..+20
        // values such as `3.0%`..`15.0%` / `9.7%`).
        if draft.main_stat.is_none() && !explicit_sub && draft.cost == Some(EchoCost::Cost1) {
            if let Ok((raw_val, true)) = parse_numeric_str(stat_text) {
                let val = if raw_val > 100.0 && raw_val <= 1000.0 {
                    raw_val / 10.0
                } else {
                    raw_val
                };
                if (2.5..=20.0).contains(&val) {
                    draft.main_stat = Some((MainStatKind::AtkPct, val / 100.0));
                    return;
                }
                if (20.5..=25.0).contains(&val) {
                    draft.main_stat = Some((MainStatKind::HpPct, val / 100.0));
                    return;
                }
            }
        }

        // Skip bare fixed secondary main stat values when Windows OCR drops the `ATK`/`HP` label
        // (including unmaxed +0..+20 values when `COST N` is already known, e.g. Cost 1 `1200`,
        // Cost 3 `50`, Cost 4 `75`, as well as Lv25 `100` / `150` / `2280`).
        if draft.main_stat.is_some()
            && !draft.skipped_secondary_main
            && draft.substats.is_empty()
            && !explicit_main
            && !explicit_sub
            && !stat_text.trim_start().starts_with('+')
        {
            if let Ok((val, false)) = parse_numeric_str(stat_text) {
                let matched_secondary = match draft.cost {
                    Some(EchoCost::Cost3) => (10.0..=150.0).contains(&val),
                    Some(EchoCost::Cost4) => (10.0..=200.0).contains(&val),
                    Some(EchoCost::Cost1) => (200.0..=2500.0).contains(&val),
                    None => {
                        if (75.0..=120.0).contains(&val) {
                            draft.cost = Some(EchoCost::Cost3);
                            true
                        } else if (120.0..=200.0).contains(&val) {
                            draft.cost = Some(EchoCost::Cost4);
                            true
                        } else if (800.0..=2500.0).contains(&val) {
                            draft.cost = Some(EchoCost::Cost1);
                            true
                        } else {
                            false
                        }
                    }
                };
                if matched_secondary {
                    draft.skipped_secondary_main = true;
                    return;
                }
            }
        }

        // Recover bare Flat HP integer substats (exact legal tier 320..=580, or 300..=600 after
        // secondary main stat) when Windows OCR misses the tiny "HP" icon/label next to the value.
        if !explicit_main
            && !stat_text.trim_start().starts_with('+')
            && can_recover_flat_hp_substat(draft)
        {
            if let Ok((value, false)) = parse_numeric_str(stat_text) {
                let is_recoverable_hp = is_exact_legal_flat_hp(value)
                    || (draft.skipped_secondary_main
                        && (300.0..=600.0).contains(&value)
                        && (value - value.round()).abs() < 1e-9);
                if is_recoverable_hp {
                    let final_value = SubstatKind::FlatHp.snap_ocr_value(value).unwrap_or(value);
                    draft.substats.push(SubstatRoll {
                        kind: SubstatKind::FlatHp,
                        value: final_value,
                    });
                    return;
                }
            }
        }
        warnings.push(format!(
            "echo block {}: unrecognized line '{}'",
            draft.block_index, line
        ));
        return;
    };

    if explicit_main || (draft.main_stat.is_none() && !explicit_sub) {
        match parse_main_stat_label(&label) {
            Ok(kind) => {
                if !explicit_main && !had_percent && !label.trim_end().ends_with('%') {
                    if kind == MainStatKind::HpPct && number >= 200.0 {
                        draft.skipped_secondary_main = true;
                        if draft.cost.is_none() && draft.invalid_reason.is_none() {
                            draft.cost = Some(EchoCost::Cost1);
                        }
                        return;
                    }
                    let is_known_cost_flat_atk_secondary =
                        matches!(draft.cost, Some(EchoCost::Cost3 | EchoCost::Cost4))
                            && (10.0..=200.0).contains(&number);
                    if kind == MainStatKind::AtkPct
                        && (number >= 75.0 || is_known_cost_flat_atk_secondary)
                    {
                        draft.skipped_secondary_main = true;
                        return;
                    }
                }
                draft.main_stat = Some((kind, normalize_percentage(number, had_percent)));
                if draft.cost.is_none() && draft.invalid_reason.is_none() {
                    draft.cost = infer_cost_from_main_stat(kind);
                }
            }
            Err(err) => {
                warnings.push(format!(
                    "echo block {}: invalid main stat '{}' ({err})",
                    draft.block_index, line
                ));
            }
        }
    } else {
        match parse_substat_from_label(&label, number, had_percent) {
            Ok(mut roll) => {
                let is_pct_label = had_percent || label.trim_end().ends_with('%');
                // Hard secondary main stat invariant: FlatAtk > 60, FlatDef > 70, and FlatHp > 580
                // can NEVER be tuned substats in WuWa, even if OCR placed a bullet/icon prefix in
                // front of the line (`+ HP 2280`, `• ATK 150`, `* ATK 100`).
                let exceeds_max_flat_substat = match roll.kind {
                    SubstatKind::FlatAtk => roll.value > 60.0 + 1e-6,
                    SubstatKind::FlatDef => roll.value > 70.0 + 1e-6,
                    SubstatKind::FlatHp => roll.value > 580.0 + 1e-6,
                    _ => false,
                };
                if exceeds_max_flat_substat {
                    if !draft.skipped_secondary_main
                        && matches!(roll.kind, SubstatKind::FlatAtk | SubstatKind::FlatHp)
                    {
                        if draft.cost.is_none() {
                            if let Some(inferred_cost) = infer_cost_from_fixed_secondary_main_stat(
                                roll.kind,
                                roll.value,
                                is_pct_label,
                            ) {
                                draft.cost = Some(inferred_cost);
                            }
                        }
                        draft.skipped_secondary_main = true;
                    }
                    return;
                }
                if !explicit_sub
                    && !has_leading_substat_marker
                    && draft.substats.is_empty()
                    && !draft.skipped_secondary_main
                {
                    if is_fixed_secondary_main_stat(draft.cost, roll.kind, roll.value, is_pct_label)
                    {
                        draft.skipped_secondary_main = true;
                        return;
                    }
                    if draft.cost.is_none() {
                        if let Some(inferred_cost) = infer_cost_from_fixed_secondary_main_stat(
                            roll.kind,
                            roll.value,
                            is_pct_label,
                        ) {
                            draft.cost = Some(inferred_cost);
                            draft.skipped_secondary_main = true;
                            return;
                        }
                    }
                }
                roll.value = snap_or_recover_substat_roll(roll.kind, roll.value);
                draft.substats.push(roll);
            }
            Err(err) => {
                // Recover Flat HP (320..=580) when a short mangled OCR prefix precedes the integer
                // (e.g. `‘ B P 320`, `I P 320`, `4P 470`, `BP 430`, `+ 320`).
                let compact_chars: Vec<char> =
                    label.chars().filter(|c| !c.is_whitespace()).collect();
                let is_short_mangled_prefix = !compact_chars.is_empty()
                    && compact_chars.len() <= 5
                    && compact_chars.iter().filter(|c| c.is_ascii_digit()).count() <= 1;
                let is_recoverable_hp = is_exact_legal_flat_hp(number)
                    || (draft.skipped_secondary_main
                        && (300.0..=600.0).contains(&number)
                        && (number - number.round()).abs() < 1e-9);
                if !explicit_main
                    && !had_percent
                    && is_short_mangled_prefix
                    && can_recover_flat_hp_substat(draft)
                    && is_recoverable_hp
                {
                    let final_value = SubstatKind::FlatHp.snap_ocr_value(number).unwrap_or(number);
                    draft.substats.push(SubstatRoll {
                        kind: SubstatKind::FlatHp,
                        value: final_value,
                    });
                    return;
                }
                warnings.push(format!(
                    "echo block {}: invalid substat '{}' ({err})",
                    draft.block_index, line
                ));
            }
        }
    }
}

fn finalize_discord_echo_draft(draft: DiscordEchoDraft, card: &mut ParsedDiscordCard) {
    if let Some(reason) = draft.invalid_reason {
        card.warnings
            .push(format!("echo block {}: {reason}", draft.block_index));
        return;
    }

    let resolved_cost = draft.cost.or_else(|| {
        draft
            .main_stat
            .and_then(|(kind, value)| infer_cost_from_main_stat_and_value(kind, value))
    });

    let Some(cost) = resolved_cost else {
        card.warnings.push(format!(
            "echo block {}: missing valid echo cost",
            draft.block_index
        ));
        return;
    };

    let Some((main_stat_kind, mut main_stat_value)) = draft.main_stat else {
        card.warnings.push(format!(
            "echo block {} ('{}'): missing main stat",
            draft.block_index, draft.name
        ));
        return;
    };

    // Recover dropped decimal points on unlevelled (+0..+5) Echo primary main stats
    // (e.g., `COST 4` `Crit. Rate 44%` -> `0.44 / 10.0 = 0.044`, `ATK 66%` -> `0.066`,
    // `Crit. DMG 88%` -> `0.088`). Requires an explicit `COST` tag (`1/3/4`) so weapon
    // screens (`Crit. Rate 36.0%` / `24.3%`) can never trigger this recovery.
    if draft.has_explicit_cost {
        if let Some((min_main, max_main)) = legal_main_stat_range_for_cost(cost, main_stat_kind) {
            const EPS: f64 = 1e-9;
            if main_stat_value > max_main + EPS {
                let divided = main_stat_value / 10.0;
                if divided >= min_main - EPS && divided <= max_main + EPS {
                    main_stat_value = divided;
                }
            }
        }
    }

    let cleaned_name = clean_echo_title(&draft.name);
    let name = if cleaned_name.is_empty() {
        card.warnings.push(format!(
            "echo block {}: missing echo name, defaulted to 'Unknown Echo'",
            draft.block_index
        ));
        "Unknown Echo".to_string()
    } else {
        canonicalize_known_echo_name(&cleaned_name).unwrap_or(cleaned_name)
    };

    let sonata_set = match draft.sonata_set {
        Some(raw) => canonicalize_sonata_set_name(&raw, KNOWN_SONATA_SET_NAMES).unwrap_or(raw),
        None => "Unknown".to_string(),
    };

    let echo = Echo {
        id: format!("discord-echo-{}", draft.block_index),
        name,
        cost,
        sonata_set,
        main_stat_kind,
        main_stat_value,
        substats: draft.substats,
        locked_by_resonator: draft.locked_by_resonator,
        quantity: draft.quantity.clamp(1, 999),
    };

    match echo.validate() {
        Ok(()) => card.echoes.push(echo),
        Err(err) => card.warnings.push(format!(
            "echo block {} ('{}'): failed validation ({err})",
            draft.block_index, echo.name
        )),
    }
}

fn is_echo_metadata_line(line: &str) -> bool {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('+') {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    if let Some((start, end, _)) = find_level_token(trimmed) {
        let rest = clean_header_fragment(&remove_span(trimmed, start, end));
        if rest.is_empty() {
            return true;
        }
    }
    false
}

fn is_pure_ocr_digits(token: &str) -> bool {
    let core = token
        .strip_prefix('+')
        .or_else(|| token.strip_prefix('-'))
        .unwrap_or(token);
    !core.is_empty() && core.chars().all(is_ocr_digit_char)
}

fn is_standalone_percent_tail(slice: &str) -> bool {
    let compact: String = slice.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(
        compact.as_str(),
        "%" | "0/0" | "o/o" | "O/O" | "0/o" | "o/0" | "0/O" | "O/0" | "/0" | "/o" | "/O" | "/"
    )
}

fn split_stat_label_and_value(line: &str) -> Option<(String, f64, bool)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Collect whitespace-delimited token byte spans for multi-token OCR numeric tails
    // such as `"IO. 10/0"`, `"10. 1%"`, `"10 .1%"`, `"7.9 /0"`, or `"10.0 0/0"`.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut in_token = false;
    let mut tok_start = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_whitespace() {
            if in_token {
                spans.push((tok_start, idx));
                in_token = false;
            }
        } else if !in_token {
            tok_start = idx;
            in_token = true;
        }
    }
    if in_token {
        spans.push((tok_start, trimmed.len()));
    }

    if spans.len() >= 2 {
        let mut start_idx = spans.len() - 1;
        while start_idx > 0 {
            let tail_slice = trimmed[spans[start_idx].0..].trim();
            if is_standalone_percent_tail(tail_slice) {
                start_idx -= 1;
                continue;
            }

            let curr_tok = &trimmed[spans[start_idx].0..spans[start_idx].1];
            let prev_tok = &trimmed[spans[start_idx - 1].0..spans[start_idx - 1].1];

            // Handle `"0"` / `"o"` / `"O"` directly following a trailing slash token (`"0 / 0"`).
            if matches!(curr_tok, "0" | "o" | "O") && prev_tok.ends_with('/') {
                start_idx -= 1;
                continue;
            }

            // Handle space right after decimal separator: `"IO."` + `"10/0"` or `"10."` + `"1%"`.
            if let Some(prev_before_dec) = prev_tok
                .strip_suffix('.')
                .or_else(|| prev_tok.strip_suffix(','))
            {
                if is_pure_ocr_digits(prev_before_dec)
                    && curr_tok.chars().next().is_some_and(is_ocr_digit_char)
                    && !curr_tok.contains('.')
                    && !curr_tok.contains(',')
                {
                    start_idx -= 1;
                    continue;
                }
            }

            // Handle space right before decimal separator: `"10"` + `".1%"` or `"IO"` + `".10/0"`.
            if (curr_tok.starts_with('.') || curr_tok.starts_with(','))
                && is_pure_ocr_digits(prev_tok)
            {
                start_idx -= 1;
                continue;
            }

            break;
        }

        let candidate = &trimmed[spans[start_idx].0..];
        if let Ok((parsed, had_percent)) = parse_numeric_str(candidate) {
            if start_idx == 0 {
                // Entire line is a bare numeric value with no label (e.g., `"IO. 10/0"`).
                return None;
            }
            let label = trimmed[..spans[start_idx].0]
                .trim()
                .trim_end_matches([':', '-', '=', '|'])
                .trim();
            if !label.is_empty() {
                return Some((label.to_string(), parsed, had_percent));
            }
        }
    }

    // Fallback for label + value glued without whitespace (e.g. `"ATK18%"`, `"Crit.Rate10.5%"`).
    let (without_pct, had_percent) = strip_percent_suffix(trimmed);

    if without_pct.is_empty() {
        return None;
    }

    let bytes = without_pct.as_bytes();
    let mut num_start = bytes.len();
    let mut has_digit = false;
    while num_start > 0 {
        let b = bytes[num_start - 1];
        if b.is_ascii_digit() {
            has_digit = true;
            num_start -= 1;
        } else if b == b'.' || b == b',' {
            num_start -= 1;
        } else {
            break;
        }
    }

    if !has_digit {
        return None;
    }

    // Include immediately attached sign (`+` or `-`) when preceded by whitespace, `:`, or start-of-line.
    if num_start > 0 && matches!(bytes[num_start - 1], b'+' | b'-') {
        let before_sign_is_delim = num_start == 1
            || bytes[num_start - 2].is_ascii_whitespace()
            || bytes[num_start - 2] == b':';
        if before_sign_is_delim {
            num_start -= 1;
        }
    }

    let raw_number_token = &without_pct[num_start..];
    let label = without_pct[..num_start]
        .trim()
        .trim_end_matches([':', '-', '=', '|'])
        .trim();

    if label.is_empty() {
        return None;
    }

    let normalized_num = raw_number_token
        .strip_prefix('+')
        .unwrap_or(raw_number_token)
        .replace(',', ".");
    let parsed: f64 = normalized_num.parse().ok()?;
    if !parsed.is_finite() {
        return None;
    }

    Some((label.to_string(), parsed, had_percent))
}

fn strip_leading_icon_token(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if !matches!(first, 'X' | 'x' | 'o' | 'O') {
        return None;
    }
    let rest = chars.as_str();
    let after_ws = rest.strip_prefix(char::is_whitespace)?;
    let trimmed = after_ws.trim_start();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn strip_bullet_prefix(line: &str) -> &str {
    let mut current = line.trim();
    loop {
        let after_symbols = current
            .trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '+' | '-' | '•' | '*' | '·' | '>' | '✦' | '✧' | '◇' | '◆' | '×'
                    )
            })
            .trim_start();

        let after_token = strip_leading_icon_token(after_symbols).unwrap_or(after_symbols);
        if after_token.len() == current.len() {
            return current;
        }
        current = after_token;
    }
}

fn parse_owned_quantity_line(line: &str) -> Option<u32> {
    let stripped = strip_bullet_prefix(line.trim());
    let rest = strip_prefix_ci(
        stripped,
        &[
            "owned:",
            "owned",
            "possédés:",
            "possedes:",
            "possédé:",
            "possede:",
            "possédés",
            "possedes",
            "possédé",
            "possede",
        ],
    )?;
    if !stripped.contains(':') && rest.chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let after = rest.trim_start_matches([':', '-', '—', '–', ' ']).trim();
    if after.is_empty() {
        return None;
    }
    let first_tok = after.split_whitespace().next()?;
    let norm: String = first_tok
        .chars()
        .take_while(|&c| is_ocr_digit_char(c))
        .map(normalize_ocr_digit_char)
        .collect();
    if norm.is_empty() {
        return None;
    }
    let parsed = norm.parse::<u32>().ok()?;
    Some(parsed.clamp(1, 999))
}

fn clean_echo_title(raw: &str) -> String {
    let mut current = raw.trim();
    loop {
        let next = current
            .trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '.' | ','
                            | ';'
                            | ':'
                            | '-'
                            | '—'
                            | '–'
                            | '|'
                            | '/'
                            | '\\'
                            | '•'
                            | '·'
                            | '*'
                            | '~'
                    )
            })
            .trim();
        if next.len() == current.len() {
            break;
        }
        current = next;
    }
    clean_header_fragment(current)
}

fn clean_header_fragment(text: &str) -> String {
    let mut current = text.trim();
    loop {
        let next = current
            .trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '|' | '-' | ':' | '—' | '–' | '/' | ',' | '.' | ';' | '•' | '·' | '*' | '~'
                    )
            })
            .trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '|' | '-' | ':' | '—' | '–' | '/' | ',')
            })
            .trim();
        if next.len() == current.len() {
            break;
        }
        current = next;
    }
    // Strip unbalanced empty parentheses left behind after removing `(Lv. 90)` or `(R1)`
    let cleaned = current.replace("()", "");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn remove_span(text: &str, start: usize, end: usize) -> String {
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push(' ');
    out.push_str(&text[end..]);
    out
}

fn starts_with_ci(text: &str, prefix: &str) -> bool {
    let mut text_chars = text.chars();
    for p_ch in prefix.chars() {
        let Some(t_ch) = text_chars.next() else {
            return false;
        };
        if t_ch.to_lowercase().ne(p_ch.to_lowercase()) {
            return false;
        }
    }
    true
}

fn strip_prefix_ci<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    for prefix in prefixes {
        if starts_with_ci(text, prefix) {
            let prefix_chars = prefix.chars().count();
            let byte_offset = text
                .char_indices()
                .nth(prefix_chars)
                .map_or(text.len(), |(idx, _)| idx);
            return Some(text[byte_offset..].trim());
        }
    }
    None
}

// ============================================================================
// Passive Resonator / Weapon OCR Parser & Community Roster JSON Importer
// ============================================================================

const ROSTER_FUZZY_STOPWORDS: &[&str] = &[
    "overview",
    "attributes",
    "attribute",
    "weapon",
    "weapons",
    "arme",
    "armes",
    "echo",
    "echoes",
    "echos",
    "forte",
    "resonance",
    "chain",
    "sequence",
    "syntonize",
    "syntonization",
    "syntonisation",
    "rank",
    "rang",
    "level",
    "niveau",
    "equipped",
    "equiped",
    "equipe",
    "equip",
    "broadblade",
    "sword",
    "pistols",
    "pistol",
    "gauntlets",
    "gauntlet",
    "rectifier",
    "epee",
    "lamelarge",
    "pistolets",
    "gantelets",
    "redresseur",
    "rectificateur",
    "spectro",
    "havoc",
    "fusion",
    "glacio",
    "electro",
    "aero",
    "base",
    "main",
    "stat",
    "stats",
    "crit",
    "rate",
    "damage",
    "bonus",
    "energy",
    "regen",
    "info",
    "icon",
    "auto",
    "lock",
    "load",
    "line",
    "hand",
    "type",
    "data",
    "heal",
    "buff",
    "cost",
    "part",
    "menu",
    "back",
    "more",
    "next",
    "prev",
    "slot",
    "team",
    "view",
    "mode",
    "swap",
    "switch",
    "upgrade",
    "ascend",
    "enhance",
    "details",
    "detail",
    "skill",
    "passive",
    "backpack",
    "inventory",
    "character",
    "resonator",
    "resonators",
    "lv",
    "lvl",
    "up",
    "plus",
    "pack",
    "bag",
    "item",
    "items",
    "sort",
    "filter",
    "close",
    "cancel",
    "confirm",
    "remove",
    "replace",
    "discard",
    "tune",
    "unlock",
    "outline",
    "grant",
    "grants",
    "brand",
    "print",
    "front",
    "grand",
    "plant",
    "giant",
];

fn is_roster_fuzzy_stopword(key: &str) -> bool {
    ROSTER_FUZZY_STOPWORDS.contains(&key)
}

fn tokenize_roster_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in raw.chars() {
        let folded = match ch {
            'a'..='z' | '0'..='9' => Some(ch),
            'A'..='Z' => Some(ch.to_ascii_lowercase()),
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => Some('e'),
            'à' | 'â' | 'ä' | 'À' | 'Â' | 'Ä' => Some('a'),
            'î' | 'ï' | 'Î' | 'Ï' => Some('i'),
            'ô' | 'ö' | 'Ô' | 'Ö' => Some('o'),
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => Some('u'),
            'ç' | 'Ç' => Some('c'),
            '\'' | '\u{2019}' => continue, // Keep contractions joined (e.g. Defier's -> defiers)
            _ => None,
        };
        if let Some(c) = folded {
            current.push(c);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Returns the canonical WuWa weapon type for a known Resonator ID, used as a fallback when
/// a [`StaticDataset`] entry has `weapon_type: None`.
#[must_use]
fn resonator_canonical_weapon_type(resonator_id: &str) -> Option<&'static str> {
    match resonator_id {
        "jinhsi" | "jiyan" | "calcharo" | "lupa" | "augusta" | "taoqi" | "mornye" | "chisa" => {
            Some("Broadblade")
        }
        "camellya" | "sanhua" | "changli" | "rover_havoc" | "rover_spectro" | "rover_aero"
        | "brant" | "cartethyia" | "qiuyuan" | "aemeath" | "danjin" | "yangyang" => Some("Sword"),
        "carlotta" | "mortefi" | "ciaccona" | "galbrena" | "chixia" | "lynae" => Some("Pistols"),
        "xiangli_yao" | "roccia" | "zani" | "iuno" | "jianxin" | "yuanwu" | "lingyang"
        | "luuk_herssen" => Some("Gauntlets"),
        "shorekeeper" | "yinlin" | "zhezhi" | "verina" | "phoebe" | "encore" | "phrolova"
        | "cantarella" | "baizhi" => Some("Rectifier"),
        _ => None,
    }
}

fn expected_weapon_type_for_resonator(
    resonator_id: &str,
    dataset: &StaticDataset,
) -> Option<&'static str> {
    dataset
        .resonator(resonator_id)
        .and_then(|res| res.weapon_type)
        .map(WeaponType::as_str)
        .or_else(|| resonator_canonical_weapon_type(resonator_id))
}

/// Picks a compatible default weapon ID from `dataset.weapons` matching the Resonator's canonical
/// weapon type (reading `resonator.weapon_type` from `dataset` first, then falling back to the
/// built-in table or the first weapon in the catalog).
#[must_use]
pub fn default_weapon_id_for_resonator(
    resonator_id: &str,
    dataset: &StaticDataset,
) -> Option<String> {
    if let Some(weapon_type) = expected_weapon_type_for_resonator(resonator_id, dataset) {
        if let Some(found) = dataset
            .weapons
            .iter()
            .find(|w| w.weapon_type.eq_ignore_ascii_case(weapon_type))
        {
            return Some(found.id.clone());
        }
    }
    dataset.weapons.first().map(|w| w.id.clone())
}

/// Returns `true` if `weapon_id` matches the Resonator's canonical weapon type in `dataset`
/// (reading `resonator.weapon_type` from `dataset` first, falling back to the built-in mapping
/// when `weapon_type` is `None`, and falling back permissively to `true` when unknown).
#[must_use]
pub fn resonator_weapon_type_compatible(
    resonator_id: &str,
    weapon_id: &str,
    dataset: &StaticDataset,
) -> bool {
    let Some(expected_type) = expected_weapon_type_for_resonator(resonator_id, dataset) else {
        return true;
    };
    let Some(weapon) = dataset.weapon(weapon_id) else {
        return true;
    };
    weapon.weapon_type.eq_ignore_ascii_case(expected_type)
}

#[derive(Debug, Clone)]
struct NameMatchCandidate<'a> {
    id: &'a str,
    name: &'a str,
    key: String,
    id_key: String,
    word_count: usize,
    allow_leading_il1: bool,
    is_weapon: bool,
    rarity: Option<u8>,
    requires_hash_or_digit: bool,
    required_digits: String,
}

fn is_bare_weapon_class_header(text: &str) -> bool {
    let key = normalize_stat_key(text);
    matches!(
        key.as_str(),
        "broadblade"
            | "sword"
            | "pistols"
            | "gauntlets"
            | "rectifier"
            | "epee"
            | "lamelarge"
            | "pistolets"
            | "gantelets"
            | "redresseur"
            | "rectificateur"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MatchScore {
    /// Lower is better: 0 = exact full line, 1 = exact word-window, 2 = long substring, 3 = fuzzy.
    tier: u8,
    /// Edit distance (`0` for exact/substring, `1..=2` for fuzzy).
    distance: usize,
    /// Candidate key length (longer is preferred on tie).
    cand_len: usize,
    /// Scaled Tier-3 fuzzy score (`(similarity + rarity_bonus) * 10_000`, higher is better).
    /// Unused (`0`) for exact/substring tiers (`0..=2`) so rarity hints NEVER override exact matches.
    fuzzy_score_scaled: i32,
}

impl MatchScore {
    fn is_strictly_better_than(self, other: Self) -> bool {
        if self.tier != other.tier {
            return self.tier < other.tier;
        }
        if self.tier == 3 {
            return (
                std::cmp::Reverse(self.fuzzy_score_scaled),
                self.distance,
                std::cmp::Reverse(self.cand_len),
            ) < (
                std::cmp::Reverse(other.fuzzy_score_scaled),
                other.distance,
                std::cmp::Reverse(other.cand_len),
            );
        }
        (self.distance, std::cmp::Reverse(self.cand_len))
            < (other.distance, std::cmp::Reverse(other.cand_len))
    }
}

fn build_resonator_candidates(dataset: &StaticDataset) -> Vec<NameMatchCandidate<'_>> {
    dataset
        .resonators
        .iter()
        .map(|r| {
            let words = tokenize_roster_words(&r.name);
            NameMatchCandidate {
                id: r.id.as_str(),
                name: r.name.as_str(),
                key: normalize_stat_key(&r.name),
                id_key: normalize_stat_key(&r.id),
                word_count: words.len().max(1),
                allow_leading_il1: true,
                is_weapon: false,
                rarity: Some(r.rarity),
                requires_hash_or_digit: false,
                required_digits: String::new(),
            }
        })
        .collect()
}

fn build_weapon_candidates(dataset: &StaticDataset) -> Vec<NameMatchCandidate<'_>> {
    dataset
        .weapons
        .iter()
        .map(|w| {
            let words = tokenize_roster_words(&w.name);
            let requires_hash_or_digit = w.name.contains('#');
            let required_digits: String = if requires_hash_or_digit {
                w.name.chars().filter(|c| c.is_ascii_digit()).collect()
            } else {
                String::new()
            };
            NameMatchCandidate {
                id: w.id.as_str(),
                name: w.name.as_str(),
                key: normalize_stat_key(&w.name),
                id_key: normalize_stat_key(&w.id),
                word_count: words.len().max(1),
                allow_leading_il1: false,
                is_weapon: true,
                rarity: Some(w.rarity),
                requires_hash_or_digit,
                required_digits,
            }
        })
        .collect()
}

/// Returns `true` when `observed` and `expected` are identical except for a leading OCR
/// `I`/`l`/`1` lookalike glyph confusion (e.g., `"luno"` or `"1uno"` -> `"iuno"`).
fn matches_leading_il1_lookalike(observed: &str, expected: &str) -> bool {
    if observed.len() != expected.len() || observed.len() < 4 {
        return false;
    }
    let ob = observed.as_bytes();
    let eb = expected.as_bytes();
    let is_il1 = |b: u8| matches!(b, b'i' | b'l' | b'1');
    is_il1(ob[0]) && is_il1(eb[0]) && ob[0] != eb[0] && ob[1..] == eb[1..]
}

fn score_line_against_candidate(
    line_key: &str,
    line_words: &[String],
    cand: &NameMatchCandidate<'_>,
    rarity_hint: Option<u8>,
) -> Option<MatchScore> {
    if line_key.is_empty() || cand.key.is_empty() {
        return None;
    }

    let cand_len = cand.key.chars().count();

    // Tier 0: Exact normalized full-line match on display name or ID (plus leading `I`/`l`/`1`
    // OCR-lookalike normalization for Resonator names such as `"luno"` / `"1uno"` -> `"Iuno"`).
    // For short 1-word names (`<= 4` chars, e.g. `Lupa`, `Zani`, `Iuno`), require a single word
    // so two-token OCR noise like `"Lu pa"` never collapses into `"lupa"`.
    let short_single_word_split = cand.word_count == 1 && cand_len <= 4 && line_words.len() > 1;
    if !short_single_word_split {
        if line_key == cand.key || line_key == cand.id_key {
            return Some(MatchScore {
                tier: 0,
                distance: 0,
                cand_len,
                fuzzy_score_scaled: 0,
            });
        }
        if cand.allow_leading_il1
            && (matches_leading_il1_lookalike(line_key, &cand.key)
                || matches_leading_il1_lookalike(line_key, &cand.id_key))
        {
            return Some(MatchScore {
                tier: 0,
                distance: 1,
                cand_len,
                fuzzy_score_scaled: 0,
            });
        }
    }

    // Tier 1: Contiguous word-window exact match (handles extra UI prefixes/suffixes on same line
    // and OCR space splits/merges like "Shore keeper" or "Agesof Harvest").
    // Never merge 2 separate tokens to form a short 4-char name (e.g. `"lu pa"` -> `"Lupa"`).
    let min_w = cand.word_count.saturating_sub(1).max(1);
    let max_w = if cand.word_count == 1 && cand_len <= 4 {
        1
    } else {
        (cand.word_count + 1).min(line_words.len())
    };
    for w_len in min_w..=max_w {
        if w_len == 0 || w_len > line_words.len() {
            continue;
        }
        for window in line_words.windows(w_len) {
            let joined = window.concat();
            if joined == cand.key || joined == cand.id_key {
                return Some(MatchScore {
                    tier: 1,
                    distance: 0,
                    cand_len,
                    fuzzy_score_scaled: 0,
                });
            }
            if cand.allow_leading_il1
                && (matches_leading_il1_lookalike(&joined, &cand.key)
                    || matches_leading_il1_lookalike(&joined, &cand.id_key))
            {
                return Some(MatchScore {
                    tier: 1,
                    distance: 1,
                    cand_len,
                    fuzzy_score_scaled: 0,
                });
            }
        }
    }

    // Tier 2: Substring match for longer names (>= 6 chars) to handle attached OCR icons
    // (e.g., "oJinhsi", "★Phrolova", "LetheanElegyLv90").
    if cand_len >= 6 && line_key.contains(&cand.key) {
        return Some(MatchScore {
            tier: 2,
            distance: 0,
            cand_len,
            fuzzy_score_scaled: 0,
        });
    }

    // Tier 3: Tight fuzzy Levenshtein match (<= 1 for 5..=7 chars, <= 2 for >= 8 chars).
    // Short 4-char names (`Lupa`, `Zani`, `Iuno`) require exact Tier 0/1 match so stray 4-letter
    // OCR fragments or UI words (`Upgrade` -> `Upga` / `Lupa`) never falsely trigger them.
    if cand_len < 5 || line_words.len() > 5 {
        return None;
    }
    let max_dist = if cand_len < 8 { 1 } else { 2 };

    let mut best_dist: Option<usize> = None;

    let line_len = line_key.chars().count();
    if !is_roster_fuzzy_stopword(line_key)
        && line_len >= 4
        && line_len.abs_diff(cand_len) <= max_dist
    {
        let d = levenshtein_distance(line_key, &cand.key);
        if d <= max_dist {
            best_dist = Some(d);
        }
    }

    for w_len in min_w..=max_w {
        if w_len == 0 || w_len > line_words.len() {
            continue;
        }
        for window in line_words.windows(w_len) {
            if window.len() == 1 && is_roster_fuzzy_stopword(&window[0]) {
                continue;
            }
            let joined = window.concat();
            let joined_len = joined.chars().count();
            if joined_len < 4
                || is_roster_fuzzy_stopword(&joined)
                || joined_len.abs_diff(cand_len) > max_dist
            {
                continue;
            }
            let d = levenshtein_distance(&joined, &cand.key);
            if d <= max_dist && best_dist.is_none_or(|prev| d < prev) {
                best_dist = Some(d);
            }
        }
    }

    best_dist.map(|distance| {
        let base_sim = 1.0 - (distance as f64 / cand_len.max(1) as f64);
        let rarity_bonus = if cand.is_weapon && rarity_hint.is_some() && cand.rarity == rarity_hint
        {
            0.08
        } else {
            0.0
        };
        MatchScore {
            tier: 3,
            distance,
            cand_len,
            fuzzy_score_scaled: ((base_sim + rarity_bonus) * 10_000.0).round() as i32,
        }
    })
}

fn match_best_candidate<'a>(
    text: &str,
    candidates: &[NameMatchCandidate<'a>],
) -> Option<(&'a str, &'a str, MatchScore)> {
    match_best_candidate_with_rarity(text, candidates, None)
}

fn match_best_candidate_with_rarity<'a>(
    text: &str,
    candidates: &[NameMatchCandidate<'a>],
    rarity_hint: Option<u8>,
) -> Option<(&'a str, &'a str, MatchScore)> {
    let line_key = normalize_stat_key(text);
    if line_key.is_empty() || is_roster_fuzzy_stopword(&line_key) {
        return None;
    }
    let bare_weapon_class = is_bare_weapon_class_header(text);
    let has_hash_or_digit = text.contains('#') || text.chars().any(|c| c.is_ascii_digit());
    let line_words = tokenize_roster_words(text);

    let mut best: Option<(&'a str, &'a str, MatchScore)> = None;
    let mut fuzzy_tie = false;

    for cand in candidates {
        if cand.is_weapon && bare_weapon_class {
            continue;
        }
        if cand.requires_hash_or_digit
            && (!has_hash_or_digit
                || (!cand.required_digits.is_empty() && !line_key.contains(&cand.required_digits)))
        {
            continue;
        }
        let Some(score) = score_line_against_candidate(&line_key, &line_words, cand, rarity_hint)
        else {
            continue;
        };
        match best {
            None => {
                best = Some((cand.id, cand.name, score));
                fuzzy_tie = false;
            }
            Some((_, _, best_score)) => {
                if score.is_strictly_better_than(best_score) {
                    best = Some((cand.id, cand.name, score));
                    fuzzy_tie = false;
                } else if score.tier == 3
                    && best_score.tier == 3
                    && score.fuzzy_score_scaled == best_score.fuzzy_score_scaled
                    && score.distance == best_score.distance
                    && score.cand_len == best_score.cand_len
                {
                    fuzzy_tie = true;
                }
            }
        }
    }

    if fuzzy_tie {
        return None;
    }
    best
}

fn match_rover_by_context<'a>(
    raw_text: &str,
    dataset: &'a StaticDataset,
) -> Option<(&'a str, &'a str, bool)> {
    let words = tokenize_roster_words(raw_text);
    let has_rover = words.iter().any(|w| {
        w == "rover"
            || (w.len() == 5
                && levenshtein_distance(w, "rover") <= 1
                && !is_roster_fuzzy_stopword(w))
    });
    if !has_rover {
        return None;
    }

    let has_havoc = words.iter().any(|w| w == "havoc" || w == "destruction");
    let has_spectro = words.iter().any(|w| w == "spectro");
    let has_aero = words.iter().any(|w| w == "aero");

    let (target_id, ambiguous) = if has_spectro && !has_havoc && !has_aero {
        ("rover_spectro", false)
    } else if has_aero && !has_havoc && !has_spectro {
        ("rover_aero", false)
    } else if has_havoc && !has_spectro && !has_aero {
        ("rover_havoc", false)
    } else {
        ("rover_havoc", true)
    };

    dataset
        .resonator(target_id)
        .map(|res| (res.id.as_str(), res.name.as_str(), ambiguous))
}

/// Extracts a Resonator name fragment from lines like `"Equipped by Jinhsi"` or `"Équipé par Phrolova"`.
fn extract_equipped_by_fragment(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if let Some(rest) = strip_prefix_ci(
        trimmed,
        &[
            "equipped by",
            "equiped by",
            "equipped:",
            "equipped",
            "équipé par",
            "équipée par",
            "equipe par",
            "equipee par",
            "équipé sur",
            "equipe sur",
            "porté par",
            "porte par",
        ],
    ) {
        let cleaned = rest.trim_start_matches([':', '-', '—', '–', ' ']).trim();
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }

    // Also handle mid-line occurrence such as "[Icon] Equipped by Camellya"
    let lower = trimmed.to_ascii_lowercase();
    for needle in ["equipped by ", "equiped by ", "equipe par "] {
        if let Some(pos) = lower.find(needle) {
            let after = trimmed.get(pos + needle.len()..)?.trim();
            let cleaned = after.trim_start_matches([':', '-', ' ']).trim();
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

fn parse_leading_u8(s: &str) -> Option<(u8, &str)> {
    let trimmed = s.trim_start();
    let digit_end = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digit_end == 0 || digit_end > 3 {
        return None;
    }
    let val = trimmed[..digit_end].parse::<u8>().ok()?;
    Some((val, &trimmed[digit_end..]))
}

const VALID_WUWA_LEVEL_CAPS: [u8; 7] = [20, 40, 50, 60, 70, 80, 90];

/// Extracts a valid WuWa level (`1..=90`) from a single OCR line, supporting:
/// `Lv. 90/90`, `Lv.90`, `LV 80 / 90`, `Level 80`, `Niv. 90`, `Niveau 70`, and standalone `90/90`.
fn extract_level_from_line(line: &str) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Scan for explicit level prefix tokens (`Lv`, `Lv.`, `Level`, `Niv`, `Niv.`, `Niveau`, `Iv.`, `1v.`).
    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    for (idx, &(byte_pos, ch)) in chars.iter().enumerate() {
        let is_word_start = idx == 0 || !chars[idx - 1].1.is_ascii_alphanumeric();
        if !is_word_start {
            continue;
        }
        let rest = &trimmed[byte_pos..];
        let after_prefix = if let Some(r) =
            strip_prefix_ci(rest, &["level", "niveau", "niv.", "niv", "lv.", "lv"])
        {
            Some(r)
        } else if (ch == 'I' || ch == 'l' || ch == '1' || ch == '|')
            && rest
                .get(1..2)
                .is_some_and(|next| next.eq_ignore_ascii_case("v"))
        {
            let tail = rest.get(2..).unwrap_or("");
            Some(tail.trim_start_matches('.').trim_start())
        } else {
            None
        };

        if let Some(after) = after_prefix {
            let after_sep = after.trim_start_matches(['.', ':', ' ']);
            if let Some((lvl, _)) = parse_leading_u8(after_sep) {
                if (1..=90).contains(&lvl) {
                    return Some(lvl);
                }
            }
        }
    }

    // Fallback: standalone `N/CAP` where CAP is a WuWa ascension cap (20, 40, 50, 60, 70, 80, 90).
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let num_start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num_str = &trimmed[num_start..i];
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'/' {
                j += 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                let cap_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                let cap_str = &trimmed[cap_start..j];
                let trailing_ok = j == bytes.len() || !bytes[j].is_ascii_alphanumeric();
                if trailing_ok && !cap_str.is_empty() {
                    if let (Ok(lvl), Ok(cap)) = (num_str.parse::<u8>(), cap_str.parse::<u8>()) {
                        if (1..=90).contains(&lvl)
                            && VALID_WUWA_LEVEL_CAPS.contains(&cap)
                            && lvl <= cap
                        {
                            return Some(lvl);
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }

    None
}

fn has_valid_rank_slash_denominator(after_slash: &str) -> bool {
    let trimmed = after_slash.trim_start();
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    digits.len() == 1 && matches!(digits.as_bytes()[0], b'1'..=b'5')
}

/// Extracts a Weapon Syntonization Rank (`1..=5`) from a single OCR line.
/// Supports `Syntonize Rank 1`, `Syntonisation 4`, `Rank. 5`, `Rank 3/5`, `Rank 3/4`, `Rang 2`,
/// and (when `allow_standalone_r == true`, i.e., short weapon header lines) standalone `R1`..`R5`.
fn extract_weapon_rank_from_line_with_shorthand(
    line: &str,
    allow_standalone_r: bool,
) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    for (idx, &(byte_pos, _)) in chars.iter().enumerate() {
        let is_word_start = idx == 0 || !chars[idx - 1].1.is_ascii_alphanumeric();
        if !is_word_start {
            continue;
        }
        let rest = &trimmed[byte_pos..];
        if let Some(after) = strip_prefix_ci(
            rest,
            &[
                "syntonization rank",
                "syntonize rank",
                "rang de syntonisation",
                "syntonisation",
                "syntonize",
                "rank.",
                "rank",
                "rang.",
                "rang",
            ],
        ) {
            let cleaned = after.trim_start_matches(['.', ':', '#', '-', ' ']);
            // Never extract the denominator from a missing-numerator fraction like `"Rank /5"`.
            if cleaned.starts_with('/') {
                continue;
            }
            if let Some((rank, tail)) = parse_leading_u8(cleaned) {
                if (1..=5).contains(&rank) {
                    let tail_trimmed = tail.trim_start();
                    if let Some(after_slash) = tail_trimmed.strip_prefix('/') {
                        if has_valid_rank_slash_denominator(after_slash) {
                            return Some(rank);
                        }
                    } else if tail.is_empty()
                        || (!tail.as_bytes()[0].is_ascii_alphabetic()
                            && !matches!(tail.as_bytes()[0], b'%' | b'.'))
                    {
                        return Some(rank);
                    }
                }
            }
        }
    }

    if !allow_standalone_r {
        return None;
    }

    // Standalone word-bounded `R1`..`R5` (e.g. `R1`, `(R5)`, `Lv.90 R2`, `R3/5`) strictly on
    // weapon header lines.
    let bytes = trimmed.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if !matches!(b, b'R' | b'r') {
            continue;
        }
        let left_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if !left_ok {
            continue;
        }
        let Some(&digit) = bytes.get(i + 1) else {
            continue;
        };
        if !(b'1'..=b'5').contains(&digit) {
            continue;
        }
        let next = bytes.get(i + 2).copied();
        if next == Some(b'/') {
            if has_valid_rank_slash_denominator(&trimmed[i + 3..]) {
                return Some(digit - b'0');
            }
        } else if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != b'%' && c != b'.') {
            return Some(digit - b'0');
        }
    }

    None
}

/// Extracts a Weapon Syntonization Rank (`1..=5`) from a single line or short JSON string field.
fn extract_weapon_rank_from_line(line: &str) -> Option<u8> {
    extract_weapon_rank_from_line_with_shorthand(line, true)
}

/// Extracts a Resonance Chain / Sequence node (`0..=6`) from a single OCR line.
/// Supports `Sequence 2`, `Séquence 3`, `Resonance Chain 3`, `Chaîne de Résonance 2`, `S0`..`S6`, `RC0`..`RC6`.
fn extract_sequence_from_line(line: &str) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    for (idx, &(byte_pos, _)) in chars.iter().enumerate() {
        let is_word_start = idx == 0 || !chars[idx - 1].1.is_ascii_alphanumeric();
        if !is_word_start {
            continue;
        }
        let rest = &trimmed[byte_pos..];
        if let Some(after) = strip_prefix_ci(
            rest,
            &[
                "resonance chain",
                "chaîne de résonance",
                "chaine de resonance",
                "sequence node",
                "séquence",
                "sequence",
                "seq.",
                "seq",
                "chaîne",
                "chaine",
                "chain",
            ],
        ) {
            let cleaned = after.trim_start_matches(['.', ':', '#', ' ']);
            if let Some((seq, tail)) = parse_leading_u8(cleaned) {
                let tail_ok = tail.is_empty() || !tail.as_bytes()[0].is_ascii_alphabetic();
                if tail_ok && seq <= 6 {
                    return Some(seq);
                }
            }
        }
    }

    // Standalone word-bounded `S0`..`S6` or `RC0`..`RC6`.
    for token in trimmed.split(|ch: char| !ch.is_ascii_alphanumeric()) {
        let bytes = token.as_bytes();
        if bytes.len() == 2 && matches!(bytes[0], b'S' | b's') && (b'0'..=b'6').contains(&bytes[1])
        {
            return Some(bytes[1] - b'0');
        }
        if bytes.len() == 3
            && matches!(bytes[0], b'R' | b'r')
            && matches!(bytes[1], b'C' | b'c')
            && (b'0'..=b'6').contains(&bytes[2])
        {
            return Some(bytes[2] - b'0');
        }
    }

    None
}

/// Returns `true` for lines that cannot carry a standalone Resonator name header in WuWa UI
/// (e.g., weapon passive prose, Echo lines, stat rows, or action buttons like `Upgrade`/`Equip`),
/// preventing stray words inside descriptions from falsely matching a Resonator name.
fn is_non_resonator_roster_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || is_ui_noise_line(trimmed) {
        return true;
    }
    let words = tokenize_roster_words(trimmed);
    if words.is_empty() {
        return true;
    }
    // Prose sentences (weapon passive / Echo skill text)
    if words.len() >= 6 || (trimmed.contains('%') && words.len() >= 3) {
        return true;
    }
    if trimmed.ends_with('.') && words.len() >= 4 {
        return true;
    }
    // Explicit non-resonator UI prefixes (Echoes, Weapon metadata, action buttons)
    let first = words[0].as_str();
    matches!(
        first,
        "cost"
            | "cout"
            | "sonata"
            | "echo"
            | "echoes"
            | "echos"
            | "syntonize"
            | "syntonization"
            | "syntonisation"
            | "rank"
            | "rang"
            | "level"
            | "niveau"
            | "lv"
            | "lvl"
            | "upgrade"
            | "equip"
            | "enhance"
            | "discard"
            | "remove"
            | "replace"
            | "switch"
            | "tune"
            | "broadblade"
            | "sword"
            | "pistols"
            | "gauntlets"
            | "rectifier"
    )
}

fn is_echo_section_header(line: &str) -> bool {
    let stripped = strip_bullet_prefix(line.trim())
        .trim_end_matches(':')
        .trim();
    if stripped.is_empty() {
        return false;
    }
    if stripped.eq_ignore_ascii_case("sonata effect")
        || stripped.eq_ignore_ascii_case("sonata effects")
        || stripped.eq_ignore_ascii_case("effet sonata")
        || stripped.eq_ignore_ascii_case("effets sonata")
        || stripped.eq_ignore_ascii_case("compétence d'écho")
        || stripped.eq_ignore_ascii_case("competence d'echo")
    {
        return true;
    }
    let key = normalize_stat_key(stripped);
    key == "echoskill"
        || key == "sonataeffect"
        || key == "sonataeffects"
        || (key.len().abs_diff(9) <= 2 && levenshtein_distance(&key, "echoskill") <= 2)
}

fn is_echo_panel_ocr_lines(lines: &[&str]) -> bool {
    lines.iter().any(|line| {
        is_echo_section_header(line)
            || find_echo_cost_tag(line).is_some_and(|(cost, _, _)| matches!(cost, 1 | 3 | 4))
    })
}

fn has_weapon_screen_marker(lines: &[&str], weapon_rank: Option<u8>) -> bool {
    if weapon_rank.is_some() {
        return true;
    }
    lines.iter().any(|line| {
        let key = normalize_stat_key(line);
        key.contains("syntoniz") || key.contains("syntonis")
    })
}

fn match_rover_by_overview_element_header<'a>(
    lines: &[&str],
    dataset: &'a StaticDataset,
) -> Option<(&'a str, &'a str, usize)> {
    let mut found_havoc: Option<usize> = None;
    let mut found_spectro: Option<usize> = None;
    let mut found_aero: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate() {
        let words = tokenize_roster_words(line);
        let key = normalize_stat_key(line);
        let short_header = key.len() <= 16;

        let is_havoc = words.iter().any(|w| w == "havoc" || w == "destruction")
            || (short_header && key.ends_with("havoc"));
        let is_spectro =
            words.iter().any(|w| w == "spectro") || (short_header && key.ends_with("spectro"));
        let is_aero = words.iter().any(|w| w == "aero") || (short_header && key.ends_with("aero"));

        if is_havoc && found_havoc.is_none() {
            found_havoc = Some(idx);
        }
        if is_spectro && found_spectro.is_none() {
            found_spectro = Some(idx);
        }
        if is_aero && found_aero.is_none() {
            found_aero = Some(idx);
        }
    }

    let (target_id, line_idx) = match (found_havoc, found_spectro, found_aero) {
        (Some(idx), None, None) => ("rover_havoc", idx),
        (None, Some(idx), None) => ("rover_spectro", idx),
        (None, None, Some(idx)) => ("rover_aero", idx),
        _ => return None,
    };

    dataset
        .resonator(target_id)
        .map(|res| (res.id.as_str(), res.name.as_str(), line_idx))
}

fn is_overview_element_or_title_only_line(line: &str) -> bool {
    let key = normalize_stat_key(line);
    matches!(
        key.as_str(),
        "" | "havoc"
            | "destruction"
            | "spectro"
            | "aero"
            | "glacio"
            | "fusion"
            | "electro"
            | "overview"
            | "apercu"
    )
}

fn overview_upper_header_lines<'a, 'b>(lines: &'b [&'a str]) -> &'b [&'a str] {
    let first_level_idx = lines
        .iter()
        .position(|line| extract_level_from_line(line).is_some());
    let limit = first_level_idx
        .map_or(6, |idx| idx.clamp(3, 6))
        .min(lines.len());
    &lines[..limit]
}

fn header_matches_rover_nickname(lines: &[&str], nickname: &str) -> bool {
    let nick_trimmed = nickname.trim();
    if nick_trimmed.is_empty() {
        return false;
    }
    let nick_lower = nick_trimmed.to_lowercase();
    let nick_key = normalize_stat_key(nick_trimmed);
    let nick_len = nick_key.chars().count().max(nick_lower.chars().count());
    let max_dist = if nick_len <= 3 { 1 } else { 2 };

    for &line in overview_upper_header_lines(lines) {
        if is_overview_element_or_title_only_line(line)
            || classify_overview_stat_label(line).is_some()
        {
            continue;
        }
        let cleaned = strip_bullet_prefix(line)
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
            .trim();
        if cleaned.is_empty() {
            continue;
        }

        let cleaned_lower = cleaned.to_lowercase();
        if cleaned_lower == nick_lower
            || (cleaned_lower
                .chars()
                .count()
                .abs_diff(nick_lower.chars().count())
                <= max_dist
                && levenshtein_distance(&cleaned_lower, &nick_lower) <= max_dist)
        {
            return true;
        }

        if !nick_key.is_empty() {
            let line_key = normalize_stat_key(cleaned);
            if line_key == nick_key
                || (nick_key.len() >= 5 && line_key.contains(&nick_key))
                || (line_key.len().abs_diff(nick_key.len()) <= max_dist
                    && levenshtein_distance(&line_key, &nick_key) <= max_dist)
            {
                return true;
            }

            let words = tokenize_roster_words(cleaned);
            for w in &words {
                if matches!(
                    w.as_str(),
                    "havoc"
                        | "destruction"
                        | "spectro"
                        | "aero"
                        | "glacio"
                        | "fusion"
                        | "electro"
                        | "overview"
                        | "apercu"
                ) || is_roster_fuzzy_stopword(w)
                {
                    continue;
                }
                if w == &nick_key
                    || (w.len().abs_diff(nick_key.len()) <= max_dist
                        && levenshtein_distance(w, &nick_key) <= max_dist)
                {
                    return true;
                }
            }
        }
    }

    false
}

/// Conservative custom-player-handle heuristic used ONLY when `rover_nickname` is unset (`None`).
///
/// Rejects short/medium single-word character names (e.g. `"Aalto"`, `"Lumi"`, `"Youhu"`,
/// `"Buling"`, `"Lucilla"`, `"Rebecca"`, `"UnknownHero"`) so unrecognized or future Resonators
/// are NEVER hijacked as Rover, while still recognizing unmistakable custom player handles
/// containing digits/underscores or long `>= 12`-char handles like `"CrazzyBuilds"`.
fn header_looks_like_custom_player_handle(lines: &[&str]) -> bool {
    for &line in overview_upper_header_lines(lines) {
        if is_non_resonator_roster_line(line)
            || is_overview_element_or_title_only_line(line)
            || classify_overview_stat_label(line).is_some()
            || extract_level_from_line(line).is_some()
        {
            continue;
        }
        let cleaned = strip_bullet_prefix(line)
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
            .trim();
        if cleaned.is_empty() {
            continue;
        }

        let alpha_count = cleaned.chars().filter(char::is_ascii_alphabetic).count();
        if alpha_count < 3 {
            continue;
        }
        let has_handle_marker = cleaned.chars().any(|c| c.is_ascii_digit() || c == '_');
        let alnum_len = cleaned.chars().filter(char::is_ascii_alphanumeric).count();
        if has_handle_marker || alnum_len >= 12 {
            return true;
        }
    }

    false
}

/// Parses OCR text captured from a Wuthering Waves Character Menu (Overview or Weapon tab)
/// or Backpack → Weapons detail panel against the loaded [`StaticDataset`].
///
/// Delegates to [`parse_roster_screen_ocr_with_rover_nickname`] with `rover_nickname = None`.
pub fn parse_roster_screen_ocr(
    raw_text: &str,
    dataset: &StaticDataset,
) -> Result<ScannedRosterItem, DataError> {
    parse_roster_screen_ocr_with_rover_nickname(raw_text, dataset, None)
}

/// Parses OCR text captured from a Wuthering Waves Character Menu (Overview or Weapon tab)
/// or Backpack → Weapons detail panel against the loaded [`StaticDataset`], optionally using a
/// user-configured `rover_nickname` to recognize Rover on Overview screens without hijacking
/// unknown Resonators.
///
/// Uses exact, leading `I`/`l`/`1` lookalike, word-boundary substring, and tight Levenshtein
/// fuzzy matching (`<= 1` for `< 8` chars, `<= 2` for `>= 8` chars) to identify Resonators and
/// Weapons while preventing false collisions on generic HUD labels.
///
/// Returns [`DataError::Validation`] if `raw_text` is empty or whitespace-only.
pub fn parse_roster_screen_ocr_with_rover_nickname(
    raw_text: &str,
    dataset: &StaticDataset,
    rover_nickname: Option<&str>,
) -> Result<ScannedRosterItem, DataError> {
    parse_roster_screen_ocr_with_options(raw_text, dataset, rover_nickname, None)
}

/// Parses OCR text captured from a Wuthering Waves Character Menu (Overview or Weapon tab)
/// or Backpack → Weapons detail panel against the loaded [`StaticDataset`], supporting an
/// optional custom `rover_nickname` and an optional visually classified `weapon_rarity_hint`
/// (`1..=5`, softly boosting fuzzy weapon matches without ever overriding exact matches).
pub fn parse_roster_screen_ocr_with_options(
    raw_text: &str,
    dataset: &StaticDataset,
    rover_nickname: Option<&str>,
    weapon_rarity_hint: Option<u8>,
) -> Result<ScannedRosterItem, DataError> {
    if raw_text.trim().is_empty() {
        return Err(DataError::Validation(
            "roster screen OCR text must not be empty".to_string(),
        ));
    }

    let resonator_candidates = build_resonator_candidates(dataset);
    let weapon_candidates = build_weapon_candidates(dataset);

    let lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    let is_echo_panel = is_echo_panel_ocr_lines(&lines);

    let mut warnings: Vec<String> = Vec::new();
    let mut equipped_by_found = false;
    let mut in_echo_prose_section = false;

    let mut best_resonator: Option<(String, String, MatchScore, usize)> = None;
    let mut best_weapon: Option<(String, String, MatchScore, usize)> = None;
    let mut detected_levels: Vec<(usize, u8)> = Vec::new();
    let mut explicit_weapon_rank: Option<u8> = None;
    let mut header_shorthand_rank: Option<u8> = None;
    let mut sequence: Option<u8> = None;

    for (line_idx, line) in lines.iter().enumerate() {
        if is_echo_section_header(line) {
            in_echo_prose_section = true;
            continue;
        }

        if let Some(equipped_fragment) = extract_equipped_by_fragment(line) {
            equipped_by_found = true;
            if let Some((id, name, score)) =
                match_best_candidate(equipped_fragment, &resonator_candidates)
            {
                let boosted = MatchScore {
                    tier: 0,
                    distance: score.distance,
                    cand_len: score.cand_len,
                    fuzzy_score_scaled: 0,
                };
                best_resonator = Some((id.to_string(), name.to_string(), boosted, line_idx));
            } else if let Some((id, name, ambiguous)) =
                match_rover_by_context(equipped_fragment, dataset)
            {
                let boosted = MatchScore {
                    tier: 0,
                    distance: 0,
                    cand_len: name.len(),
                    fuzzy_score_scaled: 0,
                };
                best_resonator = Some((id.to_string(), name.to_string(), boosted, line_idx));
                if ambiguous {
                    warnings.push(
                        "Rover element not explicit in OCR text; defaulted to Rover (Havoc)"
                            .to_string(),
                    );
                }
            }
        } else if !is_echo_panel && !in_echo_prose_section && !is_non_resonator_roster_line(line) {
            if let Some((id, name, score)) = match_best_candidate(line, &resonator_candidates) {
                let should_replace = best_resonator
                    .as_ref()
                    .is_none_or(|(_, _, prev_score, _)| score.is_strictly_better_than(*prev_score));
                if should_replace {
                    best_resonator = Some((id.to_string(), name.to_string(), score, line_idx));
                }
            }
        }

        if !is_echo_panel && !in_echo_prose_section {
            if let Some((id, name, score)) =
                match_best_candidate_with_rarity(line, &weapon_candidates, weapon_rarity_hint)
            {
                let should_replace = best_weapon
                    .as_ref()
                    .is_none_or(|(_, _, prev_score, _)| score.is_strictly_better_than(*prev_score));
                if should_replace {
                    best_weapon = Some((id.to_string(), name.to_string(), score, line_idx));
                }
            }
        }

        if let Some(lvl) = extract_level_from_line(line) {
            detected_levels.push((line_idx, lvl));
        }

        if explicit_weapon_rank.is_none() {
            if let Some(rank) = extract_weapon_rank_from_line_with_shorthand(line, false) {
                explicit_weapon_rank = Some(rank);
            }
        }
        if header_shorthand_rank.is_none() && line_idx < 8 && line.len() <= 45 {
            if let Some(rank) = extract_weapon_rank_from_line_with_shorthand(line, true) {
                header_shorthand_rank = Some(rank);
            }
        }

        if sequence.is_none() {
            if let Some(seq) = extract_sequence_from_line(line) {
                sequence = Some(seq);
            }
        }
    }

    let weapon_rank = explicit_weapon_rank.or(header_shorthand_rank);

    // Fallback for bare "Rover" with element context elsewhere in the screen text.
    if best_resonator.is_none() && !is_echo_panel {
        if let Some((id, name, ambiguous)) = match_rover_by_context(raw_text, dataset) {
            let rover_line = lines
                .iter()
                .position(|l| l.to_ascii_lowercase().contains("rover"))
                .unwrap_or(0);
            best_resonator = Some((
                id.to_string(),
                name.to_string(),
                MatchScore {
                    tier: 1,
                    distance: 0,
                    cand_len: name.len(),
                    fuzzy_score_scaled: 0,
                },
                rover_line,
            ));
            if ambiguous {
                warnings.push(
                    "Rover element not explicit in OCR text; defaulted to Rover (Havoc)"
                        .to_string(),
                );
            }
        }
    }

    let overview_stats_candidate = if best_weapon.is_none() {
        extract_overview_stats(raw_text)
    } else {
        None
    };

    // Fallback for Rover Overview screens where the player's custom nickname (e.g. "CrazzyBuilds")
    // replaces "Rover":
    // - When `rover_nickname` is configured (`Some(non_empty)`), requires an upper Overview header
    //   line to fuzzy-match that nickname (case-insensitive / Levenshtein <= 2).
    // - When `rover_nickname` is `None`, requires the top name line to look like a custom player
    //   handle (digits/underscores or >= 12 chars) so short/unknown Resonator names are NEVER
    //   hijacked as Rover.
    let normalized_rover_nick = rover_nickname
        .map(str::trim)
        .filter(|nick| !nick.is_empty());
    let rover_header_matches = match normalized_rover_nick {
        Some(nick) => header_matches_rover_nickname(&lines, nick),
        None => header_looks_like_custom_player_handle(&lines),
    };

    if rover_header_matches
        && best_resonator.is_none()
        && best_weapon.is_none()
        && !is_echo_panel
        && !has_weapon_screen_marker(&lines, weapon_rank)
        && !detected_levels.is_empty()
        && overview_stats_candidate
            .as_ref()
            .is_some_and(|stats| stats.count() >= 3)
    {
        if let Some((id, name, elem_line)) = match_rover_by_overview_element_header(&lines, dataset)
        {
            best_resonator = Some((
                id.to_string(),
                name.to_string(),
                MatchScore {
                    tier: 2,
                    distance: 0,
                    cand_len: name.len(),
                    fuzzy_score_scaled: 0,
                },
                elem_line,
            ));
        }
    }

    let (resonator_id, resonator_name, res_line) = match best_resonator {
        Some((id, name, _, idx)) => (Some(id), Some(name), Some(idx)),
        None => (None, None, None),
    };
    let (weapon_id, weapon_name, wep_line) = match best_weapon {
        Some((id, name, _, idx)) => (Some(id), Some(name), Some(idx)),
        None => (None, None, None),
    };

    // Disambiguate resonator_level vs weapon_level.
    let (mut resonator_level, mut weapon_level): (Option<u8>, Option<u8>) = (None, None);
    match (res_line, wep_line) {
        (Some(_), None) => {
            resonator_level = detected_levels.first().map(|&(_, lvl)| lvl);
        }
        (None, Some(_)) => {
            weapon_level = detected_levels.first().map(|&(_, lvl)| lvl);
        }
        (Some(r_idx), Some(w_idx)) => {
            if equipped_by_found {
                // On Backpack → Weapons, the shown level always belongs to the inspected weapon.
                weapon_level = detected_levels.first().map(|&(_, lvl)| lvl);
            } else {
                for &(l_idx, lvl) in &detected_levels {
                    let dist_r = l_idx.abs_diff(r_idx);
                    let dist_w = l_idx.abs_diff(w_idx);
                    if dist_r < dist_w && resonator_level.is_none() {
                        resonator_level = Some(lvl);
                    } else if dist_w < dist_r && weapon_level.is_none() {
                        weapon_level = Some(lvl);
                    } else if r_idx <= w_idx {
                        if resonator_level.is_none() {
                            resonator_level = Some(lvl);
                        } else if weapon_level.is_none() {
                            weapon_level = Some(lvl);
                        }
                    } else if weapon_level.is_none() {
                        weapon_level = Some(lvl);
                    } else if resonator_level.is_none() {
                        resonator_level = Some(lvl);
                    }
                }
            }
        }
        (None, None) => {
            if weapon_rank.is_some() {
                weapon_level = detected_levels.first().map(|&(_, lvl)| lvl);
            } else if sequence.is_some() {
                resonator_level = detected_levels.first().map(|&(_, lvl)| lvl);
            }
        }
    }

    let has_resonance_chain_header = {
        let normalized = normalize_stat_key(raw_text);
        normalized.contains("resonancechain") || normalized.contains("chainederesonance")
    };

    let source_screen = if equipped_by_found && weapon_id.is_some() {
        "backpack_weapon"
    } else if weapon_id.is_some() {
        "resonator_weapon"
    } else if has_resonance_chain_header && overview_stats_candidate.is_none() {
        "resonator_chain"
    } else if resonator_id.is_some() {
        "resonator_overview"
    } else {
        "unknown"
    };

    if source_screen == "unknown" {
        warnings.push("No known Resonator or Weapon recognized in OCR text".to_string());
    }

    let overview_stats = if source_screen == "resonator_overview" {
        overview_stats_candidate
    } else {
        None
    };

    Ok(ScannedRosterItem {
        source_screen: source_screen.to_string(),
        resonator_id,
        resonator_name,
        resonator_level,
        sequence,
        weapon_id,
        weapon_name,
        weapon_level,
        weapon_rank,
        forte_levels: None,
        forte_bonus_nodes_unlocked: None,
        overview_stats,
        warnings,
        raw_ocr_text: Some(raw_text.to_string()),
    })
}

/// Applies an optional visually detected weapon rarity hint (`1..=5`) to an already-parsed
/// [`ScannedRosterItem`] by re-evaluating its `raw_ocr_text` with the rarity boost when present.
///
/// Softly boosts fuzzy weapon candidates matching `rarity_hint` (`+0.08`) while never overriding
/// an exact weapon name match.
pub fn apply_weapon_rarity_hint(
    item: &mut ScannedRosterItem,
    dataset: &StaticDataset,
    rarity_hint: Option<u8>,
) {
    let Some(hint) = rarity_hint.filter(|r| (1..=5).contains(r)) else {
        return;
    };
    let Some(raw) = item.raw_ocr_text.as_deref() else {
        return;
    };
    if let Ok(reparsed) = parse_roster_screen_ocr_with_options(raw, dataset, None, Some(hint)) {
        if let Some(new_wid) = reparsed.weapon_id {
            item.weapon_id = Some(new_wid);
            item.weapon_name = reparsed.weapon_name;
            if item.source_screen == "unknown" {
                item.source_screen = reparsed.source_screen;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverviewStatField {
    Hp,
    Atk,
    Def,
    EnergyRegenPct,
    CritRatePct,
    CritDmgPct,
}

fn classify_overview_stat_label_direct(label: &str) -> Option<OverviewStatField> {
    let key = normalize_stat_key(label);
    match key.as_str() {
        "hp" | "pv" | "health" | "vie" | "maxhp" | "iip" => Some(OverviewStatField::Hp),
        "atk" | "atq" | "attack" | "attaque" => Some(OverviewStatField::Atk),
        "def" | "defense" => Some(OverviewStatField::Def),
        "energyregen"
        | "energyregeneration"
        | "energyrecharge"
        | "er"
        | "regenerationdenergie"
        | "regenerationenergie"
        | "regendenergie"
        | "regenenergie"
        | "rechargedenergie"
        | "rechargeenergie" => Some(OverviewStatField::EnergyRegenPct),
        "critrate" | "tauxcrit" | "tauxcritique" | "tauxdecrit" | "tauxdecoupcritique"
        | "chancecrit" => Some(OverviewStatField::CritRatePct),
        "critdmg"
        | "critdamage"
        | "degatscrit"
        | "dgtcrit"
        | "degatscritiques"
        | "degatsdecoupcritique" => Some(OverviewStatField::CritDmgPct),
        _ => None,
    }
}

fn classify_overview_stat_label(label: &str) -> Option<OverviewStatField> {
    let stripped = strip_bullet_prefix(label);
    if let Some(field) = classify_overview_stat_label_direct(stripped) {
        return Some(field);
    }
    if let Some(rest) = strip_attached_single_char_icon_prefix(stripped) {
        if let Some(field) = classify_overview_stat_label_direct(rest) {
            return Some(field);
        }
    }
    if let Some(suffix) = strip_noise_prefix_to_stat_label(stripped, true)
        .or_else(|| strip_noise_prefix_to_stat_label(stripped, false))
    {
        if let Some(field) = classify_overview_stat_label_direct(suffix) {
            return Some(field);
        }
    }
    None
}

/// Parses a Character Overview stat value string, supporting thousands-separated flat integers
/// (`"15,360"`, `"15 360"`, `"2,415"`) as well as OCR percentage tokens (`"232.4%"`, `"232,4%"`,
/// `"232.40/0"`, `"74.2/0"`).
fn parse_overview_stat_value(raw: &str) -> Option<(f64, bool)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Check for thousands-separated integer without percent (e.g., `"15,360"`, `"2 415"`, `"1,180"`).
    let collapsed_digits = trimmed.replace([',', ' ', '\u{00A0}', '\u{202F}'], "");
    let looks_thousands_int = !trimmed.contains('%')
        && !trimmed.contains('/')
        && !trimmed.contains('.')
        && trimmed.contains([',', ' ', '\u{00A0}', '\u{202F}'])
        && collapsed_digits.bytes().any(|b| b.is_ascii_digit())
        && collapsed_digits.chars().all(is_ocr_digit_char);
    if looks_thousands_int {
        let parts: Vec<&str> = trimmed
            .split([',', ' ', '\u{00A0}', '\u{202F}'])
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 2 && parts[1..].iter().all(|p| p.chars().count() == 3) {
            let norm: String = collapsed_digits
                .chars()
                .map(normalize_ocr_digit_char)
                .collect();
            if let Ok(val) = norm.parse::<f64>() {
                if val.is_finite() {
                    return Some((val, false));
                }
            }
        }
    }

    parse_numeric_str(trimmed).ok()
}

fn split_overview_stat_line(line: &str) -> Option<(OverviewStatField, f64, bool)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Handle space-separated thousands on flat overview lines (e.g., `"HP 15 360"`, `"ATK 2 415"`).
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() >= 3 {
        let last = tokens[tokens.len() - 1];
        let prev = tokens[tokens.len() - 2];
        if last.chars().count() == 3
            && last.chars().all(is_ocr_digit_char)
            && (1..=3).contains(&prev.chars().count())
            && prev.chars().all(is_ocr_digit_char)
        {
            let label = tokens[..tokens.len() - 2].join(" ");
            if let Some(field) = classify_overview_stat_label(&label) {
                let combined = format!("{prev} {last}");
                if let Some((val, had_pct)) = parse_overview_stat_value(&combined) {
                    return Some((field, val, had_pct));
                }
            }
        }
    }

    // Handle comma-thousands on flat overview lines (e.g., `"HP 15,360"`, `"ATK 2,415"`).
    if tokens.len() >= 2 {
        let last = tokens[tokens.len() - 1];
        if last.contains(',') && !last.contains('%') && !last.contains('/') {
            let label = tokens[..tokens.len() - 1].join(" ");
            if let Some(field) = classify_overview_stat_label(&label) {
                if let Some((val, had_pct)) = parse_overview_stat_value(last) {
                    return Some((field, val, had_pct));
                }
            }
        }
    }

    let (label, val, had_pct) = split_stat_label_and_value(trimmed)?;
    let field = classify_overview_stat_label(&label)?;
    Some((field, val, had_pct))
}

fn record_overview_stat(
    stats: &mut ScannedResonatorStats,
    field: OverviewStatField,
    raw_value: f64,
    had_percent: bool,
) {
    if !raw_value.is_finite() || raw_value <= 0.0 {
        return;
    }
    match field {
        OverviewStatField::Hp if !had_percent && (100.0..=200_000.0).contains(&raw_value) => {
            if stats.hp.is_none() {
                stats.hp = Some(raw_value.round());
            }
        }
        OverviewStatField::Atk if !had_percent && (50.0..=50_000.0).contains(&raw_value) => {
            if stats.atk.is_none() {
                stats.atk = Some(raw_value.round());
            }
        }
        OverviewStatField::Def if !had_percent && (50.0..=50_000.0).contains(&raw_value) => {
            if stats.def.is_none() {
                stats.def = Some(raw_value.round());
            }
        }
        OverviewStatField::EnergyRegenPct => {
            let val = if raw_value > 400.0 && raw_value <= 4000.0 {
                raw_value / 10.0
            } else {
                raw_value
            };
            if (50.0..=400.0).contains(&val) && stats.energy_regen_pct.is_none() {
                stats.energy_regen_pct = Some((val * 10.0).round() / 10.0);
            }
        }
        OverviewStatField::CritRatePct => {
            let val = if raw_value > 200.0 && raw_value <= 2000.0 {
                raw_value / 10.0
            } else {
                raw_value
            };
            if (1.0..=200.0).contains(&val) && stats.crit_rate_pct.is_none() {
                stats.crit_rate_pct = Some((val * 10.0).round() / 10.0);
            }
        }
        OverviewStatField::CritDmgPct => {
            let val = if raw_value > 600.0 && raw_value <= 6000.0 {
                raw_value / 10.0
            } else {
                raw_value
            };
            if (50.0..=600.0).contains(&val) && stats.crit_dmg_pct.is_none() {
                stats.crit_dmg_pct = Some((val * 10.0).round() / 10.0);
            }
        }
        _ => {}
    }
}

/// Extracts Character Menu Overview stats (`HP`, `ATK`, `DEF`, `Energy Regen`, `Crit. Rate`,
/// `Crit. DMG`) from raw OCR text, handling same-line, split-line, and column-split layouts.
fn extract_overview_stats(raw_text: &str) -> Option<ScannedResonatorStats> {
    let raw_lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_decorative_separator(line))
        .collect();

    let mut stats = ScannedResonatorStats::default();
    let mut idx = 0usize;

    while idx < raw_lines.len() {
        let line = raw_lines[idx];

        // 1. Direct same-line `"Crit. DMG 232.4%"` / `"HP 15,360"` match.
        if let Some((field, value, had_pct)) = split_overview_stat_line(line) {
            record_overview_stat(&mut stats, field, value, had_pct);
            idx += 1;
            continue;
        }

        // 2. Column-split block (`N >= 1` bare overview stat labels followed by `N` bare values).
        if let Some(first_field) = classify_overview_stat_label(line) {
            let mut fields = vec![first_field];
            while idx + fields.len() < raw_lines.len() {
                let candidate = raw_lines[idx + fields.len()];
                if split_overview_stat_line(candidate).is_some() {
                    break;
                }
                if let Some(f) = classify_overview_stat_label(candidate) {
                    fields.push(f);
                } else {
                    break;
                }
            }

            let val_start = idx + fields.len();
            let mut values: Vec<(f64, bool)> = Vec::new();
            while val_start + values.len() < raw_lines.len() {
                let candidate = raw_lines[val_start + values.len()];
                if is_echo_metadata_line(candidate) {
                    break;
                }
                if let Some(parsed) = parse_overview_stat_value(candidate) {
                    values.push(parsed);
                } else {
                    break;
                }
            }

            if !values.is_empty() {
                let pairs = fields.len().min(values.len());
                for offset in 0..pairs {
                    let (val, had_pct) = values[offset];
                    record_overview_stat(&mut stats, fields[offset], val, had_pct);
                }
                idx = val_start + pairs;
                continue;
            }
        }

        idx += 1;
    }

    if stats.has_any() {
        Some(stats)
    } else {
        None
    }
}

fn extract_optional_u8(obj: &Map<String, Value>, keys: &[&str]) -> Option<u8> {
    for key in keys {
        let Some(val) = obj.get(*key) else {
            continue;
        };
        if let Some(num) = val.as_u64() {
            return Some(u8::try_from(num).unwrap_or(u8::MAX));
        }
        if let Some(num) = val.as_i64() {
            if num >= 0 {
                return Some(u8::try_from(num).unwrap_or(u8::MAX));
            }
        }
        if let Some(num) = val.as_f64() {
            if num.is_finite() && num >= 0.0 {
                return Some(num.round().clamp(0.0, f64::from(u8::MAX)) as u8);
            }
        }
        if let Some(text) = val.as_str() {
            let trimmed = text.trim();
            if let Ok(parsed) = trimmed.parse::<u8>() {
                return Some(parsed);
            }
            if let Some(lvl) = extract_level_from_line(trimmed) {
                return Some(lvl);
            }
            if let Some(rank) = extract_weapon_rank_from_line(trimmed) {
                return Some(rank);
            }
            if let Some(seq) = extract_sequence_from_line(trimmed) {
                return Some(seq);
            }
        }
    }
    None
}

fn match_resonator_in_dataset<'a>(
    raw: &str,
    candidates: &[NameMatchCandidate<'a>],
    dataset: &'a StaticDataset,
) -> Option<&'a str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(direct) = dataset.resonator(trimmed) {
        return Some(direct.id.as_str());
    }
    if let Some((id, _, _)) = match_best_candidate(trimmed, candidates) {
        return Some(id);
    }
    match_rover_by_context(trimmed, dataset).map(|(id, _, _)| id)
}

fn match_weapon_in_dataset<'a>(
    raw: &str,
    candidates: &[NameMatchCandidate<'a>],
    dataset: &'a StaticDataset,
) -> Option<&'a str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(direct) = dataset.weapon(trimmed) {
        return Some(direct.id.as_str());
    }
    match_best_candidate(trimmed, candidates).map(|(id, _, _)| id)
}

fn collect_equipped_weapons_map(
    root_map: &Map<String, Value>,
    res_candidates: &[NameMatchCandidate<'_>],
    wep_candidates: &[NameMatchCandidate<'_>],
    dataset: &StaticDataset,
) -> HashMap<String, (String, u8, u8)> {
    let mut equipped: HashMap<String, (String, u8, u8)> = HashMap::new();
    let Some(weapons_val) = root_map.get("weapons").or_else(|| root_map.get("Weapons")) else {
        return equipped;
    };

    let entries: Vec<&Value> = match weapons_val {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(obj) => obj.values().collect(),
        _ => return equipped,
    };

    for entry in entries {
        let Some(wobj) = entry.as_object() else {
            continue;
        };
        let Some(owner_raw) = extract_optional_string(
            wobj,
            &[
                "equippedBy",
                "equipped_by",
                "location",
                "owner",
                "character",
                "resonator",
                "resonator_id",
                "resonatorId",
            ],
        ) else {
            continue;
        };
        let Some(resonator_id) = match_resonator_in_dataset(&owner_raw, res_candidates, dataset)
        else {
            continue;
        };
        let Some(wep_raw) =
            extract_optional_string(wobj, &["weapon_id", "weaponId", "id", "name", "key"])
        else {
            continue;
        };
        let Some(weapon_id) = match_weapon_in_dataset(&wep_raw, wep_candidates, dataset) else {
            continue;
        };
        let weapon_level =
            extract_optional_u8(wobj, &["level", "lvl", "lv", "weapon_level", "weaponLevel"])
                .unwrap_or(90)
                .clamp(1, 90);
        let rank = extract_optional_u8(
            wobj,
            &[
                "rank",
                "weapon_rank",
                "weaponRank",
                "syntonize",
                "syntonization",
                "refinement",
            ],
        )
        .unwrap_or(1)
        .clamp(1, 5);
        equipped.insert(
            resonator_id.to_string(),
            (weapon_id.to_string(), weapon_level, rank),
        );
    }

    equipped
}

fn parse_community_character_entry(
    index: usize,
    key_hint: Option<&str>,
    entry: &Value,
    res_candidates: &[NameMatchCandidate<'_>],
    wep_candidates: &[NameMatchCandidate<'_>],
    equipped_weapons: &HashMap<String, (String, u8, u8)>,
    dataset: &StaticDataset,
) -> Result<SavedResonatorBuild, ImportItemIssue> {
    let Some(obj) = entry.as_object() else {
        return Err(ImportItemIssue {
            index,
            echo_id: key_hint.map(str::to_string),
            reason: "character entry must be a JSON object".to_string(),
        });
    };

    let raw_name = extract_optional_string(
        obj,
        &[
            "resonator_id",
            "resonatorId",
            "name",
            "character",
            "resonator",
            "id",
            "key",
        ],
    )
    .or_else(|| key_hint.and_then(non_empty_option));

    let Some(raw_name) = raw_name else {
        return Err(ImportItemIssue {
            index,
            echo_id: None,
            reason: "character entry is missing a name or resonator_id".to_string(),
        });
    };

    let Some(resonator_id) = match_resonator_in_dataset(&raw_name, res_candidates, dataset) else {
        return Err(ImportItemIssue {
            index,
            echo_id: Some(raw_name.clone()),
            reason: format!("unrecognized resonator '{raw_name}'"),
        });
    };

    let level = extract_optional_u8(obj, &["level", "lvl", "lv", "resonator_level"])
        .unwrap_or(90)
        .clamp(1, 90);

    let sequence_node = extract_optional_u8(
        obj,
        &[
            "sequence_node",
            "sequenceNode",
            "sequence",
            "chain",
            "resonanceChain",
            "resonance_chain",
            "constellation",
            "waveband",
        ],
    )
    .unwrap_or(0)
    .clamp(0, 6);

    // Resolve inline weapon (nested object or flat fields), then top-level equipped weapons,
    // then a compatible default weapon from the static catalog.
    let mut resolved_weapon_id: Option<String> = None;
    let mut resolved_weapon_level: Option<u8> = None;
    let mut resolved_weapon_rank: Option<u8> = None;

    if let Some(weapon_val) = obj.get("weapon").or_else(|| obj.get("Weapon")) {
        if let Some(wobj) = weapon_val.as_object() {
            if let Some(w_raw) =
                extract_optional_string(wobj, &["weapon_id", "weaponId", "name", "id", "key"])
            {
                resolved_weapon_id =
                    match_weapon_in_dataset(&w_raw, wep_candidates, dataset).map(str::to_string);
            }
            resolved_weapon_level =
                extract_optional_u8(wobj, &["level", "lvl", "lv", "weapon_level", "weaponLevel"]);
            resolved_weapon_rank = extract_optional_u8(
                wobj,
                &[
                    "rank",
                    "weapon_rank",
                    "weaponRank",
                    "syntonize",
                    "syntonization",
                    "refinement",
                ],
            );
        } else if let Some(w_str) = weapon_val.as_str() {
            resolved_weapon_id =
                match_weapon_in_dataset(w_str, wep_candidates, dataset).map(str::to_string);
        }
    }

    if resolved_weapon_id.is_none() {
        if let Some(w_raw) =
            extract_optional_string(obj, &["weapon_id", "weaponId", "weapon_name", "weaponName"])
        {
            resolved_weapon_id =
                match_weapon_in_dataset(&w_raw, wep_candidates, dataset).map(str::to_string);
        }
    }

    if resolved_weapon_level.is_none() {
        resolved_weapon_level = extract_optional_u8(obj, &["weapon_level", "weaponLevel"]);
    }

    if resolved_weapon_rank.is_none() {
        resolved_weapon_rank = extract_optional_u8(
            obj,
            &[
                "weapon_rank",
                "weaponRank",
                "rank",
                "syntonize",
                "refinement",
            ],
        );
    }

    if resolved_weapon_id.is_none() {
        if let Some((w_id, w_level, w_rank)) = equipped_weapons.get(resonator_id) {
            resolved_weapon_id = Some(w_id.clone());
            if resolved_weapon_level.is_none() {
                resolved_weapon_level = Some(*w_level);
            }
            if resolved_weapon_rank.is_none() {
                resolved_weapon_rank = Some(*w_rank);
            }
        }
    }

    let weapon_id =
        resolved_weapon_id.or_else(|| default_weapon_id_for_resonator(resonator_id, dataset));
    let weapon_level = resolved_weapon_level.unwrap_or(90).clamp(1, 90);
    let weapon_rank = resolved_weapon_rank.unwrap_or(1).clamp(1, 5);

    Ok(SavedResonatorBuild {
        id: format!("build-{resonator_id}"),
        resonator_id: resonator_id.to_string(),
        level,
        sequence_node,
        weapon_id,
        weapon_level,
        weapon_rank,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: String::new(),
    })
}

/// Imports a full community roster JSON payload (such as `WuWa_Inventory_Kamera`, community
/// scanner exports, or native snapshots) containing `characters` (array or object map),
/// optional `weapons`, and optional `echoes`.
///
/// Unrecognized characters or invalid Echoes are collected in `skipped_characters` /
/// `skipped_echoes` without aborting the batch.
pub fn import_community_roster_json(
    raw: &str,
    dataset: &StaticDataset,
) -> Result<ImportCommunityRosterResult, DataError> {
    let root: Value = serde_json::from_str(raw).map_err(|source| DataError::Json {
        path: PathBuf::from(IMPORT_JSON_PATH),
        source,
    })?;

    let Value::Object(map) = root else {
        return Err(DataError::Validation(
            "community roster JSON must be a JSON object containing 'characters', 'weapons', or 'echoes'"
                .to_string(),
        ));
    };

    let has_characters = map.contains_key("characters")
        || map.contains_key("Characters")
        || map.contains_key("resonators")
        || map.contains_key("Resonators")
        || map.contains_key("builds");
    let has_echoes = map.contains_key("echoes") || map.contains_key("Echoes");
    let has_weapons = map.contains_key("weapons") || map.contains_key("Weapons");

    if !has_characters && !has_echoes && !has_weapons {
        return Err(DataError::Validation(
            "unrecognized community roster JSON: expected 'characters', 'resonators', 'weapons', or 'echoes'"
                .to_string(),
        ));
    }

    let res_candidates = build_resonator_candidates(dataset);
    let wep_candidates = build_weapon_candidates(dataset);
    let equipped_weapons =
        collect_equipped_weapons_map(&map, &res_candidates, &wep_candidates, dataset);

    let mut builds: Vec<SavedResonatorBuild> = Vec::new();
    let mut build_idx_by_res: HashMap<String, usize> = HashMap::new();
    let mut skipped_characters: Vec<ImportItemIssue> = Vec::new();

    let mut upsert_build_dedup = |build: SavedResonatorBuild| {
        if let Some(&existing_idx) = build_idx_by_res.get(&build.resonator_id) {
            builds[existing_idx] = build;
        } else {
            let idx = builds.len();
            build_idx_by_res.insert(build.resonator_id.clone(), idx);
            builds.push(build);
        }
    };

    if let Some(chars_val) = map
        .get("characters")
        .or_else(|| map.get("Characters"))
        .or_else(|| map.get("resonators"))
        .or_else(|| map.get("Resonators"))
        .or_else(|| map.get("builds"))
    {
        match chars_val {
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    match parse_community_character_entry(
                        index,
                        None,
                        item,
                        &res_candidates,
                        &wep_candidates,
                        &equipped_weapons,
                        dataset,
                    ) {
                        Ok(build) => upsert_build_dedup(build),
                        Err(issue) => skipped_characters.push(issue),
                    }
                }
            }
            Value::Object(char_map) => {
                for (index, (key, item)) in char_map.iter().enumerate() {
                    match parse_community_character_entry(
                        index,
                        Some(key.as_str()),
                        item,
                        &res_candidates,
                        &wep_candidates,
                        &equipped_weapons,
                        dataset,
                    ) {
                        Ok(build) => upsert_build_dedup(build),
                        Err(issue) => skipped_characters.push(issue),
                    }
                }
            }
            _ => {
                return Err(DataError::Validation(
                    "'characters' field must be a JSON array or object map".to_string(),
                ));
            }
        }
    } else if has_weapons {
        // Weapons-only export with equippedBy owners: synthesize builds for each owner.
        let mut sorted_owners: Vec<(&String, &(String, u8, u8))> =
            equipped_weapons.iter().collect();
        sorted_owners.sort_by(|a, b| a.0.cmp(b.0));
        for (resonator_id, (weapon_id, weapon_level, weapon_rank)) in sorted_owners {
            upsert_build_dedup(SavedResonatorBuild {
                id: format!("build-{resonator_id}"),
                resonator_id: resonator_id.clone(),
                level: 90,
                sequence_node: 0,
                weapon_id: Some(weapon_id.clone()),
                weapon_level: *weapon_level,
                weapon_rank: *weapon_rank,
                forte_levels: [1, 1, 1, 1, 1],
                forte_bonus_nodes_unlocked: 0,
                updated_at: String::new(),
            });
        }
    }

    let mut echoes: Vec<Echo> = Vec::new();
    let mut skipped_echoes: Vec<ImportItemIssue> = Vec::new();
    let mut source_format = "community_roster_json".to_string();

    if has_echoes {
        let echo_result = import_echoes_from_json(raw)?;
        if echo_result.source_format == "wuwa_helper_v1" {
            source_format = "wuwa_helper_v1".to_string();
        }
        echoes = echo_result.imported;
        for echo in &mut echoes {
            if let Some(ref raw_owner) = echo.locked_by_resonator {
                if let Some(canonical_id) =
                    match_resonator_in_dataset(raw_owner, &res_candidates, dataset)
                {
                    echo.locked_by_resonator = Some(canonical_id.to_string());
                }
            }
        }
        skipped_echoes = echo_result.skipped;
    }

    Ok(ImportCommunityRosterResult {
        source_format,
        echoes,
        builds,
        skipped_echoes,
        skipped_characters,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_echo(id: &str) -> Echo {
        Echo {
            id: id.to_string(),
            name: "Jue".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.084,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.168,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
            ],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        }
    }

    fn sample_build() -> SavedResonatorBuild {
        SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_level: 90,
            weapon_rank: 1,
            forte_levels: [1, 1, 1, 1, 1],
            forte_bonus_nodes_unlocked: 0,
            updated_at: "2026-11-28T12:00:00Z".to_string(),
        }
    }

    #[test]
    fn native_snapshot_export_import_roundtrip_and_version_validation() {
        let echoes = vec![sample_echo("echo-01")];
        let builds = vec![sample_build()];

        let exported =
            export_inventory_snapshot(echoes.clone(), builds.clone()).expect("export snapshot");
        let parsed = import_inventory_snapshot(&exported).expect("import snapshot");

        assert_eq!(parsed.schema_version, INVENTORY_SCHEMA_VERSION);
        assert_eq!(parsed.echoes, echoes);
        assert_eq!(parsed.builds, builds);

        // Also recognized by import_echoes_from_json as wuwa_helper_v1
        let auto = import_echoes_from_json(&exported).expect("auto import snapshot");
        assert_eq!(auto.source_format, "wuwa_helper_v1");
        assert_eq!(auto.imported, echoes);
        assert!(auto.skipped.is_empty());

        // Reject unsupported schema_version
        let bad_version = exported.replace("\"schema_version\": 1", "\"schema_version\": 99");
        assert!(matches!(
            import_inventory_snapshot(&bad_version),
            Err(DataError::Validation(msg)) if msg.contains("schema_version 99")
        ));
        assert!(matches!(
            import_echoes_from_json(&bad_version),
            Err(DataError::Validation(msg)) if msg.contains("schema_version 99")
        ));

        // Native Vec<Echo> array auto-detection
        let native_array = serde_json::to_string(&echoes).expect("serialize echo array");
        let array_res = import_echoes_from_json(&native_array).expect("import echo array");
        assert_eq!(array_res.source_format, "wuwa_helper_echo_array");
        assert_eq!(array_res.imported, echoes);
        assert!(array_res.skipped.is_empty());

        // Reject snapshot with invalid echo (duplicate substat)
        let mut invalid_echo = sample_echo("echo-bad");
        invalid_echo.substats.push(SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.09,
        });
        let bad_snapshot_json =
            export_inventory_snapshot(vec![sample_echo("echo-ok"), invalid_echo], builds)
                .expect("export snapshot with invalid echo");
        assert!(matches!(
            import_inventory_snapshot(&bad_snapshot_json),
            Err(DataError::Domain(_))
        ));

        // Partial resilience on wuwa_helper_v1 in import_echoes_from_json
        let partial_snapshot =
            import_echoes_from_json(&bad_snapshot_json).expect("partial native snapshot import");
        assert_eq!(partial_snapshot.source_format, "wuwa_helper_v1");
        assert_eq!(partial_snapshot.imported.len(), 1);
        assert_eq!(partial_snapshot.skipped.len(), 1);
        assert_eq!(partial_snapshot.skipped[0].index, 1);
        assert_eq!(
            partial_snapshot.skipped[0].echo_id.as_deref(),
            Some("echo-bad")
        );
    }

    #[test]
    fn community_json_wrapped_and_bare_array_with_en_fr_labels_and_partial_resilience() {
        let wrapped_json = r#"{
            "echoes": [
                {
                    "echoName": "Jue",
                    "cost": 4,
                    "sonata": "Celestial Light",
                    "mainStat": { "stat": "Crit. Rate", "value": "22%" },
                    "subStats": [
                        { "stat": "CRIT Rate", "value": "8.4%" },
                        { "stat": "Dégâts CRIT", "value": 16.8 },
                        { "stat": "ATK%", "value": 0.086 },
                        { "stat": "ATK", "value": 50 },
                        { "stat": "Régénération d'énergie", "value": "10,8%" }
                    ],
                    "equippedBy": "jinhsi"
                },
                {
                    "id": "fr-cost3-spectro",
                    "echo_name": "Lightcrusher",
                    "cost": "Cost3",
                    "set": "Celestial Light",
                    "main_stat_kind": "Bonus de DGT Spectro",
                    "main_stat_value": 30.0,
                    "substats": [
                        { "kind": "Taux CRIT", "value": "9,3%" },
                        { "name": "ATQ%", "value": "9.4%" },
                        { "stat": "PV%", "value": 8.6 },
                        { "stat": "DÉF%", "value": "10.9%" },
                        { "stat": "Resonance Skill DMG Bonus", "value": 0.094 }
                    ]
                },
                {
                    "id": "bad-echo-dup",
                    "name": "Broken Echo",
                    "cost": 1,
                    "sonataSet": "Celestial Light",
                    "main_stat": { "name": "ATK%", "value": "18%" },
                    "substats": [
                        { "stat": "CritRate", "value": "7.5%" },
                        { "stat": "Crit. Rate", "value": 8.1 }
                    ]
                }
            ]
        }"#;

        let res = import_echoes_from_json(wrapped_json).expect("import wrapped community json");
        assert_eq!(res.source_format, "community_json");
        assert_eq!(res.imported.len(), 2);
        assert_eq!(res.skipped.len(), 1);

        // First echo: deterministic ID, EN+FR substats, mixed value formats, flat ATK preserved
        let first = &res.imported[0];
        assert_eq!(first.id, "imported-echo-0");
        assert_eq!(first.name, "Jue");
        assert_eq!(first.cost, EchoCost::Cost4);
        assert_eq!(first.sonata_set, "Celestial Light");
        assert_eq!(first.main_stat_kind, MainStatKind::CritRate);
        assert!((first.main_stat_value - 0.22).abs() < 1e-9);
        assert_eq!(first.locked_by_resonator.as_deref(), Some("jinhsi"));
        assert_eq!(first.substats.len(), 5);
        assert_eq!(first.substats[0].kind, SubstatKind::CritRate);
        assert!((first.substats[0].value - 0.084).abs() < 1e-9);
        assert_eq!(first.substats[1].kind, SubstatKind::CritDmg);
        assert!((first.substats[1].value - 0.168).abs() < 1e-9);
        assert_eq!(first.substats[2].kind, SubstatKind::AtkPct);
        assert!((first.substats[2].value - 0.086).abs() < 1e-9);
        assert_eq!(first.substats[3].kind, SubstatKind::FlatAtk);
        assert!((first.substats[3].value - 50.0).abs() < 1e-9);
        assert_eq!(first.substats[4].kind, SubstatKind::EnergyRegen);
        assert!((first.substats[4].value - 0.108).abs() < 1e-9);

        // Second echo: FR Elemental DMG main stat + separate main_stat_kind/value
        let second = &res.imported[1];
        assert_eq!(second.id, "fr-cost3-spectro");
        assert_eq!(second.cost, EchoCost::Cost3);
        assert_eq!(
            second.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Spectro)
        );
        assert!((second.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(second.substats[0].kind, SubstatKind::CritRate);
        assert_eq!(second.substats[1].kind, SubstatKind::AtkPct);
        assert_eq!(second.substats[2].kind, SubstatKind::HpPct);
        assert_eq!(second.substats[3].kind, SubstatKind::DefPct);
        assert_eq!(second.substats[4].kind, SubstatKind::SkillDmgPct);
        assert!((second.substats[4].value - 0.094).abs() < 1e-9);

        // Third echo skipped cleanly due to duplicate substat
        let issue = &res.skipped[0];
        assert_eq!(issue.index, 2);
        assert_eq!(issue.echo_id.as_deref(), Some("bad-echo-dup"));
        assert!(issue.reason.contains("duplicate substat"));

        // Bare top-level array test with all remaining elemental & damage bonus labels
        let bare_array = r#"[
            {
                "name": "Dreamless",
                "cost": 4,
                "sonata_set": "Sun-sinking Eclipse",
                "main_stat": { "stat": "Crit. DMG", "value": 44.0 },
                "substats": [
                    { "stat": "Basic Attack DMG Bonus", "value": "9.4%" },
                    { "stat": "Heavy Attack DMG Bonus", "value": 8.6 },
                    { "stat": "Resonance Liberation DMG Bonus", "value": 0.101 }
                ]
            },
            {
                "name": "Tambourinist",
                "cost": 3,
                "sonata_set": "Sun-sinking Eclipse",
                "main_stat": { "stat": "Havoc DMG Bonus", "value": "30%" },
                "substats": []
            },
            {
                "name": "Bell-Borne Geochelone",
                "cost": 4,
                "sonata_set": "Rejuvenating Glow",
                "main_stat": { "stat": "Healing Bonus", "value": "26.4%" },
                "substats": []
            }
        ]"#;

        let bare_res = import_echoes_from_json(bare_array).expect("import bare community array");
        assert_eq!(bare_res.source_format, "community_json");
        assert_eq!(bare_res.imported.len(), 3);
        assert!(bare_res.skipped.is_empty());
        assert_eq!(
            bare_res.imported[0].substats[0].kind,
            SubstatKind::BasicDmgPct
        );
        assert_eq!(
            bare_res.imported[0].substats[1].kind,
            SubstatKind::HeavyDmgPct
        );
        assert_eq!(
            bare_res.imported[0].substats[2].kind,
            SubstatKind::LiberationDmgPct
        );
        assert_eq!(
            bare_res.imported[1].main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert_eq!(
            bare_res.imported[2].main_stat_kind,
            MainStatKind::HealingBonus
        );

        // Malformed root JSON returns Err(DataError::Json)
        assert!(matches!(
            import_echoes_from_json("{ invalid json"),
            Err(DataError::Json { .. })
        ));
    }

    #[test]
    fn parses_discord_bot_card_ocr_fixture_with_five_echoes_and_malformed_block_warning() {
        let ocr_fixture = r#"
Jinhsi Lv. 90
Ages of Harvest R1

[4] Jué - Celestial Light
Crit. Rate 22%
Crit. Rate 10,5%
Crit. DMG 21,0%
ATK% 9,4%
ATK 50
Energy Regen 10,8%

Cost 3: Lightcrusher (Celestial Light)
Bonus de DGT Spectro 30,0%
Taux CRIT 8,4 %
Dégâts CRIT 16,8 %
ATQ% 8,6%
Régénération d'énergie 9,2%

[3] Mourning Aix | Celestial Light
Spectro DMG Bonus +30%
Crit. Rate 7.5%
Crit. DMG 15.0%
Resonance Skill DMG Bonus 10,1%
ATK 40

Cost 1 - Zig Zag - Celestial Light
ATK% 18%
Crit. Rate 8,1%
Crit. DMG 17,4%
HP% 8,6%

[1] Cyan-Feathered Heron - Celestial Light
Main: ATK 18%
Crit. Rate 6,9%
Crit. DMG 13,8%
Energy Regen 11,6%

Cost 2: Corrupted OCR Block - Celestial Light
Unknown Stat 99%
"#;

        let parsed = parse_discord_card_ocr(ocr_fixture).expect("parse discord ocr card");
        assert_eq!(parsed.resonator_name.as_deref(), Some("Jinhsi"));
        assert_eq!(parsed.resonator_level, Some(90));
        assert_eq!(parsed.weapon_name.as_deref(), Some("Ages of Harvest"));
        assert_eq!(parsed.weapon_rank, Some(1));
        assert_eq!(parsed.echoes.len(), 5);
        assert!(
            !parsed.warnings.is_empty(),
            "malformed Cost 2 block should emit a warning"
        );
        assert!(parsed
            .warnings
            .iter()
            .any(|w| w.contains("invalid echo cost: 2")));

        // Verify comma decimal and mixed EN/FR stats on first two echoes
        let e0 = &parsed.echoes[0];
        assert_eq!(e0.name, "Jué");
        assert_eq!(e0.cost, EchoCost::Cost4);
        assert_eq!(e0.sonata_set, "Celestial Light");
        assert_eq!(e0.main_stat_kind, MainStatKind::CritRate);
        assert!((e0.main_stat_value - 0.22).abs() < 1e-9);
        assert_eq!(e0.substats.len(), 5);
        assert!((e0.substats[0].value - 0.105).abs() < 1e-9);
        assert!((e0.substats[1].value - 0.21).abs() < 1e-9);
        assert_eq!(e0.substats[3].kind, SubstatKind::FlatAtk);
        assert!((e0.substats[3].value - 50.0).abs() < 1e-9);

        let e1 = &parsed.echoes[1];
        assert_eq!(e1.name, "Lightcrusher");
        assert_eq!(e1.cost, EchoCost::Cost3);
        assert_eq!(e1.sonata_set, "Celestial Light");
        assert_eq!(
            e1.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Spectro)
        );
        assert!((e1.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(e1.substats[0].kind, SubstatKind::CritRate);
        assert!((e1.substats[0].value - 0.084).abs() < 1e-9);
        assert_eq!(e1.substats[3].kind, SubstatKind::EnergyRegen);
        assert!((e1.substats[3].value - 0.092).abs() < 1e-9);

        // Verify hyphenated Echo name preserved cleanly
        let e4 = &parsed.echoes[4];
        assert_eq!(e4.name, "Cyan-Feathered Heron");
        assert_eq!(e4.cost, EchoCost::Cost1);
        assert_eq!(e4.main_stat_kind, MainStatKind::AtkPct);
        assert!((e4.main_stat_value - 0.18).abs() < 1e-9);

        // Empty text must return Err(DataError::Validation)
        assert!(matches!(
            parse_discord_card_ocr("   \n\t  "),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn parses_french_discord_header_and_all_six_elemental_main_stats() {
        let fr_card = r#"
Résonateur: Camellya Niv. 90
Arme: Red Spring Rang 3

[3] Echo Spectro - Celestial Light
Bonus de DGT Spectro 30%

[3] Echo Havoc - Sun-sinking Eclipse
Bonus de DGT Havoc 30%

[3] Echo Glacio - Freezing Frost
Glacio DMG Bonus 30%

[3] Echo Fusion - Molten Rift
Fusion DMG Bonus 30%

[3] Echo Electro - Void Thunder
Bonus de DGT Électro 30%

[3] Echo Aero - Sierra Gale
Bonus de DGT Aéro 30%
"#;

        let parsed = parse_discord_card_ocr(fr_card).expect("parse FR discord card");
        assert_eq!(parsed.resonator_name.as_deref(), Some("Camellya"));
        assert_eq!(parsed.resonator_level, Some(90));
        assert_eq!(parsed.weapon_name.as_deref(), Some("Red Spring"));
        assert_eq!(parsed.weapon_rank, Some(3));
        assert_eq!(parsed.echoes.len(), 6);
        assert!(parsed.warnings.is_empty());

        let expected_elements = [
            Element::Spectro,
            Element::Havoc,
            Element::Glacio,
            Element::Fusion,
            Element::Electro,
            Element::Aero,
        ];
        for (echo, expected) in parsed.echoes.iter().zip(expected_elements) {
            assert_eq!(echo.main_stat_kind, MainStatKind::ElementalDmg(expected));
        }
    }

    #[test]
    fn discord_ocr_handles_missing_sonata_weapon_level_and_duplicate_substat_warning() {
        let ocr = r#"
Shorekeeper Lvl 80
Stellar Symphony Lv. 90 R2

Cost 4: Fallacy of No Return
Healing Bonus 26,4%
Energy Regen 10,8%
HP 450

[1] Whiff Whaff
Sonata: Rejuvenating Glow
HP% 22,8%
Energy Regen 9,2%
Energy Regen 10,0%
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse card");
        assert_eq!(parsed.resonator_name.as_deref(), Some("Shorekeeper"));
        assert_eq!(parsed.resonator_level, Some(80));
        assert_eq!(parsed.weapon_name.as_deref(), Some("Stellar Symphony"));
        assert_eq!(parsed.weapon_rank, Some(2));
        assert_eq!(parsed.echoes.len(), 1);
        assert_eq!(parsed.echoes[0].sonata_set, "Unknown");
        assert_eq!(parsed.echoes[0].main_stat_kind, MainStatKind::HealingBonus);
        assert_eq!(parsed.echoes[0].substats[1].kind, SubstatKind::FlatHp);
        assert!((parsed.echoes[0].substats[1].value - 450.0).abs() < 1e-9);
        assert!(parsed
            .warnings
            .iter()
            .any(|w| w.contains("duplicate substat")));
    }

    #[test]
    fn import_echoes_from_json_skips_blank_id_name_sonata_or_locked_by_fields() {
        let native_snapshot = r#"{
            "schema_version": 1,
            "echoes": [
                {
                    "id": "valid-1",
                    "name": "Jue",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": null
                },
                {
                    "id": "   ",
                    "name": "Blank Id",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": null
                },
                {
                    "id": "blank-name",
                    "name": "",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": null
                },
                {
                    "id": "blank-sonata",
                    "name": "Jue",
                    "cost": "Cost4",
                    "sonata_set": "  ",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": null
                },
                {
                    "id": "blank-lock",
                    "name": "Jue",
                    "cost": "Cost4",
                    "sonata_set": "Celestial Light",
                    "main_stat_kind": "CritRate",
                    "main_stat_value": 0.22,
                    "substats": [],
                    "locked_by_resonator": "   "
                }
            ],
            "builds": []
        }"#;

        let res = import_echoes_from_json(native_snapshot).expect("parse snapshot");
        assert_eq!(res.source_format, "wuwa_helper_v1");
        assert_eq!(res.imported.len(), 1);
        assert_eq!(res.imported[0].id, "valid-1");
        assert_eq!(res.skipped.len(), 4);
        assert!(res.skipped[0].reason.contains("echo.id"));
        assert!(res.skipped[1].reason.contains("echo.name"));
        assert!(res.skipped[2].reason.contains("echo.sonata_set"));
        assert!(res.skipped[3].reason.contains("echo.locked_by_resonator"));

        let native_array = r#"[
            {
                "id": "arr-valid",
                "name": "Jue",
                "cost": "Cost4",
                "sonata_set": "Celestial Light",
                "main_stat_kind": "CritRate",
                "main_stat_value": 0.22,
                "substats": [],
                "locked_by_resonator": null
            },
            {
                "id": "arr-blank-name",
                "name": "   ",
                "cost": "Cost4",
                "sonata_set": "Celestial Light",
                "main_stat_kind": "CritRate",
                "main_stat_value": 0.22,
                "substats": [],
                "locked_by_resonator": null
            }
        ]"#;

        let arr_res = import_echoes_from_json(native_array).expect("parse native array");
        assert_eq!(arr_res.source_format, "wuwa_helper_echo_array");
        assert_eq!(arr_res.imported.len(), 1);
        assert_eq!(arr_res.imported[0].id, "arr-valid");
        assert_eq!(arr_res.skipped.len(), 1);
        assert_eq!(
            arr_res.skipped[0].echo_id.as_deref(),
            Some("arr-blank-name")
        );
    }

    #[test]
    fn parses_real_ingame_backpack_echo_havoc_dreadmane() {
        let ocr = r#"
Havoc Dreadmane
+25
COST 3
W C
Havoc DMG Bonus 30.0%
ATK 100
ATK 8.6%
Crit. DMG 19.8%
Heavy Attack DMG Bonus 10.1%
ATK 50
Resonance Liberation
DMG Bonus 8.6%
Echo Skill
Equipped by Phrolova
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse backpack echo panel");
        assert_eq!(parsed.resonator_name, None);
        assert_eq!(parsed.raw_ocr_text.as_deref(), Some(ocr));
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Havoc Dreadmane");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.086),
            (SubstatKind::CritDmg, 0.198),
            (SubstatKind::HeavyDmgPct, 0.101),
            (SubstatKind::FlatAtk, 50.0),
            (SubstatKind::LiberationDmgPct, 0.086),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn parses_real_ingame_character_echo_reminiscence_fenrico() {
        let ocr = r#"
Reminiscence: Fenrico +25
COST 4
W C
Crit. DMG 44.0%
ATK 150
+ ATK 7.9%
+ Resonance Skill DMG Bonus 9.4%
+ Basic Attack DMG Bonus 10.9%
+ Energy Regen 9.2%
+ HP 320
Echo Skill
Summon the Talons of Decree to deal Aero DMG to nearby enemies.
The Resonator with this Echo equipped in the main slot gains Aero and Heavy Attack DMG Bonus.
Sonata Effect
Dream of the Lost (3/3)
Holding 0 Resonance Energy increases Crit. Rate and grants Echo Skill DMG Bonus.
Equipped by Phrolova
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse character echo panel");
        assert_eq!(parsed.resonator_name, None);
        assert_eq!(parsed.raw_ocr_text.as_deref(), Some(ocr));
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Reminiscence: Fenrico");
        assert_eq!(echo.cost, EchoCost::Cost4);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.main_stat_kind, MainStatKind::CritDmg);
        assert!((echo.main_stat_value - 0.44).abs() < 1e-9);
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.079),
            (SubstatKind::SkillDmgPct, 0.094),
            (SubstatKind::BasicDmgPct, 0.109),
            (SubstatKind::EnergyRegen, 0.092),
            (SubstatKind::FlatHp, 320.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn parses_split_label_value_lines_inline_cost_hotkeys_and_cost1_secondary_hp() {
        let ocr = r#"
Whisperin Core +25
COST 1 W C
ATK
18.0%
HP
2280
✦ Crit. Rate
8.4%
✦ HP 390
Outline
Upgrade
Sonata Effect
Dream of the Lost 3/3
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse split label/value echo panel");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.resonator_name, None);
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Whisperin Core");
        assert_eq!(echo.cost, EchoCost::Cost1);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.main_stat_kind, MainStatKind::AtkPct);
        assert!((echo.main_stat_value - 0.18).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 2);
        assert_eq!(echo.substats[0].kind, SubstatKind::CritRate);
        assert!((echo.substats[0].value - 0.084).abs() < 1e-9);
        assert_eq!(echo.substats[1].kind, SubstatKind::FlatHp);
        assert!((echo.substats[1].value - 390.0).abs() < 1e-9);
    }

    #[test]
    fn parses_noisy_windows_ocr_reminiscence_fenrico_column_split_and_percent_misreads() {
        let ocr = r#"
Reminiscence: Fenrico +25
COS
Crit DMG
X ATK
+ ATK
4400/0
150
7.90/0
Resonance Skill DMG Bonus 9.40/0
Basic Attack DMG Bonus 10.9%
Energy Regen 9.2%
o HP 320
Echo Skill
Summon the Talons of Decree to deal Aero DMG to nearby enemies.
Sonata Effect
Dream of the Lost @ (3/3)
Holding 0 Resonance Energy increases Crit. Rate and grants Echo Skill DMG Bonus.
G) Equipped by Phrolova
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse noisy Windows OCR echo panel");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.resonator_name, None);
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Reminiscence: Fenrico");
        assert_eq!(echo.cost, EchoCost::Cost4);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.main_stat_kind, MainStatKind::CritDmg);
        assert!((echo.main_stat_value - 0.44).abs() < 1e-9);
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.079),
            (SubstatKind::SkillDmgPct, 0.094),
            (SubstatKind::BasicDmgPct, 0.109),
            (SubstatKind::EnergyRegen, 0.092),
            (SubstatKind::FlatHp, 320.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn infers_echo_cost_from_secondary_main_stat_and_normalizes_percent_variants() {
        // Cost 3 inferred from secondary `ATK 100` with dropped decimal (`3000/0` -> 30.0%) and spaced `o / o`
        let cost3_ocr = r#"
Tambourinist +25
COS
ATK 3000/0
X ATK 100
+ Crit. DMG 198 o / o
× ATK 50
Sonata Effect
Sun-sinking Eclipse © (5/5)
"#;
        let parsed_c3 = parse_discord_card_ocr(cost3_ocr).expect("parse cost3 inferred echo");
        assert!(parsed_c3.warnings.is_empty(), "{:?}", parsed_c3.warnings);
        assert_eq!(parsed_c3.echoes.len(), 1);
        let c3 = &parsed_c3.echoes[0];
        assert_eq!(c3.name, "Tambourinist");
        assert_eq!(c3.cost, EchoCost::Cost3);
        assert_eq!(c3.sonata_set, "Sun-sinking Eclipse");
        assert_eq!(c3.main_stat_kind, MainStatKind::AtkPct);
        assert!((c3.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(c3.substats.len(), 2);
        assert_eq!(c3.substats[0].kind, SubstatKind::CritDmg);
        assert!((c3.substats[0].value - 0.198).abs() < 1e-9);
        assert_eq!(c3.substats[1].kind, SubstatKind::FlatAtk);
        assert!((c3.substats[1].value - 50.0).abs() < 1e-9);

        // Cost 1 inferred from secondary `HP 2280` when `COST 1` header is completely missing
        let cost1_ocr = r#"
Whisperin Core +25
ATK 18.0 O/O
HP 2280
O Crit. Rate 8.4 0 / 0
+ HP 360
"#;
        let parsed_c1 = parse_discord_card_ocr(cost1_ocr).expect("parse cost1 inferred echo");
        assert!(parsed_c1.warnings.is_empty(), "{:?}", parsed_c1.warnings);
        assert_eq!(parsed_c1.echoes.len(), 1);
        let c1 = &parsed_c1.echoes[0];
        assert_eq!(c1.name, "Whisperin Core");
        assert_eq!(c1.cost, EchoCost::Cost1);
        assert_eq!(c1.main_stat_kind, MainStatKind::AtkPct);
        assert!((c1.main_stat_value - 0.18).abs() < 1e-9);
        assert_eq!(c1.substats.len(), 2);
        assert_eq!(c1.substats[0].kind, SubstatKind::CritRate);
        assert!((c1.substats[0].value - 0.084).abs() < 1e-9);
        assert_eq!(c1.substats[1].kind, SubstatKind::FlatHp);
        assert!((c1.substats[1].value - 360.0).abs() < 1e-9);

        // Cost 4 inferred from secondary `ATK 150` when main stat is `ATK 33.0%`
        let cost4_atk_ocr = r#"
Mourning Aix +25
COS
ATK 3300/0
x ATK 150
+ Crit. Rate 220%
"#;
        let parsed_c4 = parse_discord_card_ocr(cost4_atk_ocr).expect("parse cost4 atk echo");
        assert!(parsed_c4.warnings.is_empty(), "{:?}", parsed_c4.warnings);
        assert_eq!(parsed_c4.echoes.len(), 1);
        let c4 = &parsed_c4.echoes[0];
        assert_eq!(c4.cost, EchoCost::Cost4);
        assert!((c4.main_stat_value - 0.33).abs() < 1e-9);
        assert_eq!(c4.substats.len(), 1);
        assert!((c4.substats[0].value - 0.22).abs() < 1e-9);
    }

    #[test]
    fn parses_real_windows_ocr_reminiscence_fenrico_with_skitl_typo_and_bare_hp() {
        let ocr = r#"
Reminiscence: Fenrico +25 @
COST 4
crit DMG 4400/0
X ATK 150
+ ATK
Resonance Skitl DMG Bonus 9.40/0
Basic Attack DMG Bonus 10.9%
Energy Regen 9.2%
320
Dream of the Lost @ (3/3)
(Ç) Equipped by Phrolova
"#;

        let parsed =
            parse_discord_card_ocr(ocr).expect("parse real Windows OCR Reminiscence: Fenrico");
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Reminiscence: Fenrico");
        assert_eq!(echo.cost, EchoCost::Cost4);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.main_stat_kind, MainStatKind::CritDmg);
        assert!((echo.main_stat_value - 0.44).abs() < 1e-9);

        let expected = [
            (SubstatKind::SkillDmgPct, 0.094),
            (SubstatKind::BasicDmgPct, 0.109),
            (SubstatKind::EnergyRegen, 0.092),
            (SubstatKind::FlatHp, 320.0),
        ];
        assert_eq!(echo.substats.len(), expected.len());
        for (exp_kind, exp_val) in expected {
            let found = echo
                .substats
                .iter()
                .find(|roll| roll.kind == exp_kind)
                .unwrap_or_else(|| panic!("expected substat {exp_kind:?} in {:?}", echo.substats));
            assert!(
                (found.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                found.value
            );
        }
    }

    #[test]
    fn parses_real_playtest_backpack_havoc_dreadmane_with_icon_prefixes_and_wrapped_dmg_bonus() {
        let ocr = r#"
Havoc Dreadmane +25
COST 3
(. Havoc DMG Bonus 30.0%
W ATK 100
W ATK 8.6%
% Crit. DMG 19.8%
W% Heavy Attack DMG Bonus 10.1%
W ATK 50
9 Resonance Liberation 8.6%
DMG Bonus
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse real backpack Havoc Dreadmane");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Havoc Dreadmane");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.086),
            (SubstatKind::CritDmg, 0.198),
            (SubstatKind::HeavyDmgPct, 0.101),
            (SubstatKind::FlatAtk, 50.0),
            (SubstatKind::LiberationDmgPct, 0.086),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn parses_real_playtest_character_screen_fenrico_with_all_five_substats() {
        let ocr = r#"
Reminiscence: Fenrico +25
COST 4
3% Crit. DMG 44.0%
X ATK 150
+ ATK 7.9%
+ Resonance Skill DMG Bonus 9.4%
+ Basic Attack DMG Bonus 10.9%
: + Energy Regen 9.2%
‘ B P 320
Dreamof the Lost @ (3/3)
"#;

        let parsed =
            parse_discord_card_ocr(ocr).expect("parse real character screen Reminiscence: Fenrico");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Reminiscence: Fenrico");
        assert_eq!(echo.cost, EchoCost::Cost4);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.main_stat_kind, MainStatKind::CritDmg);
        assert!((echo.main_stat_value - 0.44).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.079),
            (SubstatKind::SkillDmgPct, 0.094),
            (SubstatKind::BasicDmgPct, 0.109),
            (SubstatKind::EnergyRegen, 0.092),
            (SubstatKind::FlatHp, 320.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn pre_join_zips_column_split_blocks_even_when_one_value_is_dropped() {
        let ocr = r#"
Reminiscence: Fenrico +25
COST 4
3% Crit. DMG
W ATK
+ ATK
44.0%
150
+ Resonance Skill DMG Bonus 9.4%
+ Basic Attack DMG Bonus 10.9%
[ + Energy Regen 9.2%
I P 320
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse mismatched column split");
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.main_stat_kind, MainStatKind::CritDmg);
        assert!((echo.main_stat_value - 0.44).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 4);
        assert_eq!(echo.substats[0].kind, SubstatKind::SkillDmgPct);
        assert_eq!(echo.substats[1].kind, SubstatKind::BasicDmgPct);
        assert_eq!(echo.substats[2].kind, SubstatKind::EnergyRegen);
        assert_eq!(echo.substats[3].kind, SubstatKind::FlatHp);
        assert!((echo.substats[3].value - 320.0).abs() < 1e-9);
    }

    #[test]
    fn strip_percent_suffix_handles_bare_slash_zero_variants_without_truncating_tenths_zero() {
        assert_eq!(strip_percent_suffix("10.1/0"), ("10.1", true));
        assert_eq!(strip_percent_suffix("7.9 /0"), ("7.9", true));
        assert_eq!(strip_percent_suffix("10.0/0"), ("10.0", true));
        assert_eq!(strip_percent_suffix("15.0/0"), ("15.0", true));
        assert_eq!(strip_percent_suffix("9.0/0"), ("9.0", true));
        assert_eq!(strip_percent_suffix("10.50/0"), ("10.5", true));
        assert_eq!(strip_percent_suffix("6.4/o"), ("6.4", true));
        assert_eq!(strip_percent_suffix("16.2/O"), ("16.2", true));
        assert_eq!(strip_percent_suffix("4400/0"), ("440", true));
        assert_eq!(strip_percent_suffix("7.90/0"), ("7.9", true));
        assert_eq!(strip_percent_suffix("10.0 0/0"), ("10.0", true));
        assert_eq!(strip_percent_suffix("3/3"), ("3/3", false));
        assert_eq!(strip_percent_suffix("0/0"), ("0/0", false));
    }

    #[test]
    fn parses_inventory_echo_with_split_atk_label_and_slash_zero_percent_values() {
        let ocr = r#"
Havoc Dreadmane +25
COST 3
Havoc DMG Bonus 30.0/0
ATK 100
ATK
10.1/0
Crit. DMG 15.0/0
Energy Regen 10.0/0
Crit. Rate 10.50/0
HP
7.9 /0
"#;

        let parsed = parse_discord_card_ocr(ocr).expect("parse split /0 inventory echo");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);

        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Havoc Dreadmane");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.101),
            (SubstatKind::CritDmg, 0.150),
            (SubstatKind::EnergyRegen, 0.100),
            (SubstatKind::CritRate, 0.105),
            (SubstatKind::HpPct, 0.079),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn parses_mangled_hp_labels_orphan_flat_hp_tier_and_snaps_small_ocr_glitches() {
        // Case 1: oHP 430, H P 7.9%, icon-fused WATK/BDEF, and small OCR glitches 8.0/0 -> 7.9%, 10.4/o -> 10.5%
        let ocr_case_1 = r#"
Reminiscence: Fenrico +25
COST 4
Crit. DMG 44.0%
ATK 150
oHP 430
H P 7.9%
WATK 8.0/0
Crit. Rate 10.4/o
BDEF 10.0/0
"#;
        let parsed1 = parse_discord_card_ocr(ocr_case_1).expect("parse mangled HP/ATK/DEF echo");
        assert!(
            parsed1.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed1.warnings
        );
        assert_eq!(parsed1.echoes.len(), 1);
        let e1 = &parsed1.echoes[0];
        assert_eq!(e1.substats.len(), 5);
        assert_eq!(
            e1.substats[0],
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 430.0
            }
        );
        assert_eq!(
            e1.substats[1],
            SubstatRoll {
                kind: SubstatKind::HpPct,
                value: 0.079
            }
        );
        assert_eq!(
            e1.substats[2],
            SubstatRoll {
                kind: SubstatKind::AtkPct,
                value: 0.079
            }
        );
        assert_eq!(
            e1.substats[3],
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.105
            }
        );
        assert_eq!(
            e1.substats[4],
            SubstatRoll {
                kind: SubstatKind::DefPct,
                value: 0.100
            }
        );

        // Case 2: Missing label with orphan legal FlatHp tier `470` (even without secondary main stat line)
        // plus `I-IP` HP% and `4P` / `OHP` / `BHP` / `QHP` variants
        let ocr_orphan = r#"
Nightmare: Hecate +25
COST 4
Crit. Rate 22.0%
I-IP 6.4/o
Crit. DMG 16.2/O
Energy Regen 10.8%
ATK 9.4%
470
"#;
        let parsed2 = parse_discord_card_ocr(ocr_orphan).expect("parse orphan flat hp echo");
        assert!(
            parsed2.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed2.warnings
        );
        assert_eq!(parsed2.echoes.len(), 1);
        let e2 = &parsed2.echoes[0];
        assert_eq!(e2.substats.len(), 5);
        assert_eq!(
            e2.substats[0],
            SubstatRoll {
                kind: SubstatKind::HpPct,
                value: 0.064
            }
        );
        assert_eq!(
            e2.substats[1],
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.162
            }
        );
        assert_eq!(
            e2.substats[4],
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 470.0
            }
        );

        // Case 3: `4P 510`, `OHP`, `BHP`, `QHP`, `IIP`
        let ocr_variants = r#"
Crownless +25
COST 4
Crit. Rate 22.0%
ATK 150
4P 510
QHP 8.6%
"#;
        let parsed3 = parse_discord_card_ocr(ocr_variants).expect("parse 4P/QHP echo");
        assert!(parsed3.warnings.is_empty(), "{:?}", parsed3.warnings);
        assert_eq!(
            parsed3.echoes[0].substats[0],
            SubstatRoll {
                kind: SubstatKind::FlatHp,
                value: 510.0
            }
        );
        assert_eq!(
            parsed3.echoes[0].substats[1],
            SubstatRoll {
                kind: SubstatKind::HpPct,
                value: 0.086
            }
        );
    }

    fn real_v1_dataset() -> StaticDataset {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/v1");
        StaticDataset::load_from_dir(&dir).expect("load real data/v1 dataset")
    }

    #[test]
    fn levenshtein_distance_computes_exact_edit_counts() {
        assert_eq!(levenshtein_distance("", ""), 0);
        assert_eq!(levenshtein_distance("jinhsi", ""), 6);
        assert_eq!(levenshtein_distance("", "jinhsi"), 6);
        assert_eq!(levenshtein_distance("jinhsi", "jinhsi"), 0);
        assert_eq!(levenshtein_distance("jinhsi", "jinhsl"), 1);
        assert_eq!(levenshtein_distance("agesofharvest", "agesofharvst"), 1);
        assert_eq!(levenshtein_distance("shorekeeper", "shorekeper"), 1);
        assert_eq!(levenshtein_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn parse_roster_screen_ocr_handles_overview_weapon_backpack_and_fuzzy_matching() {
        let dataset = real_v1_dataset();

        // Rejects empty/whitespace text
        assert!(parse_roster_screen_ocr("   \n\t ", &dataset).is_err());

        // 1. Character Menu Overview (fuzzy 1-char OCR typo on Jinhsi + Lv. 90/90 + Sequence 2)
        let overview_ocr =
            "Overview\nJinhsl\nLv. 90/90\nResonance Chain 2\nATK 2450\nCrit. Rate 72.4%";
        let overview =
            parse_roster_screen_ocr(overview_ocr, &dataset).expect("parse overview screen");
        assert_eq!(overview.source_screen, "resonator_overview");
        assert_eq!(overview.resonator_id.as_deref(), Some("jinhsi"));
        assert_eq!(overview.resonator_name.as_deref(), Some("Jinhsi"));
        assert_eq!(overview.resonator_level, Some(90));
        assert_eq!(overview.sequence, Some(2));
        assert_eq!(overview.weapon_id, None);

        // 2. Character Menu Weapon Tab (fuzzy 2-char typo on >=8 char weapon name + Syntonize Rank)
        let weapon_tab_ocr = "Weapon\nAges of Harvst\nLv. 90/90\nATK 587\nSyntonize Rank 3";
        let weapon_tab =
            parse_roster_screen_ocr(weapon_tab_ocr, &dataset).expect("parse weapon tab screen");
        assert_eq!(weapon_tab.source_screen, "resonator_weapon");
        assert_eq!(weapon_tab.resonator_id, None);
        assert_eq!(weapon_tab.weapon_id.as_deref(), Some("ages_of_harvest"));
        assert_eq!(weapon_tab.weapon_name.as_deref(), Some("Ages of Harvest"));
        assert_eq!(weapon_tab.weapon_level, Some(90));
        assert_eq!(weapon_tab.weapon_rank, Some(3));

        // 3. Backpack -> Weapons (English `Equipped by` + `Rank. 5`)
        let backpack_en =
            "Lethean Elegy\nLv. 80/90\nRank. 5\nEquipped by Phrolova\nCrit. Rate 24.3%";
        let bp_en = parse_roster_screen_ocr(backpack_en, &dataset).expect("parse backpack weapon");
        assert_eq!(bp_en.source_screen, "backpack_weapon");
        assert_eq!(bp_en.weapon_id.as_deref(), Some("lethean_elegy"));
        assert_eq!(bp_en.weapon_level, Some(80));
        assert_eq!(bp_en.weapon_rank, Some(5));
        assert_eq!(bp_en.resonator_id.as_deref(), Some("phrolova"));
        assert_eq!(bp_en.resonator_level, None);

        // 4. Backpack -> Weapons (French `Équipé par` + `Rang 2` + `Niv. 90`)
        let backpack_fr = "Red Spring\nNiv. 90/90\nRang 2\nÉquipé par Camellya";
        let bp_fr = parse_roster_screen_ocr(backpack_fr, &dataset).expect("parse FR backpack");
        assert_eq!(bp_fr.source_screen, "backpack_weapon");
        assert_eq!(bp_fr.weapon_id.as_deref(), Some("red_spring"));
        assert_eq!(bp_fr.weapon_level, Some(90));
        assert_eq!(bp_fr.weapon_rank, Some(2));
        assert_eq!(bp_fr.resonator_id.as_deref(), Some("camellya"));

        // 5. Combined screen disambiguating Resonator level vs Weapon level + S/R tokens
        let combined = "Carlotta S1\nLevel 90\nThe Last Dance\nLv. 80 R4";
        let comb = parse_roster_screen_ocr(combined, &dataset).expect("parse combined");
        assert_eq!(comb.resonator_id.as_deref(), Some("carlotta"));
        assert_eq!(comb.resonator_level, Some(90));
        assert_eq!(comb.sequence, Some(1));
        assert_eq!(comb.weapon_id.as_deref(), Some("the_last_dance"));
        assert_eq!(comb.weapon_level, Some(80));
        assert_eq!(comb.weapon_rank, Some(4));

        // 6. Rover context resolution
        let rover_ocr = "Rover\nSpectro\n90/90\nS6";
        let rover = parse_roster_screen_ocr(rover_ocr, &dataset).expect("parse rover");
        assert_eq!(rover.resonator_id.as_deref(), Some("rover_spectro"));
        assert_eq!(rover.resonator_level, Some(90));
        assert_eq!(rover.sequence, Some(6));

        // 7. Generic HUD stopwords must NOT false-match short names (Lupa, Iuno, Zani, Brant)
        let noise_ocr = "Overview\nAttributes\nRank\nBase Info\nAuto Lock\nMenu\nATK 1200";
        let noise = parse_roster_screen_ocr(noise_ocr, &dataset).expect("parse noise");
        assert_eq!(noise.source_screen, "unknown");
        assert_eq!(noise.resonator_id, None);
        assert_eq!(noise.weapon_id, None);
        assert!(!noise.warnings.is_empty());
    }

    #[test]
    fn import_community_roster_json_supports_array_and_object_map_schemas() {
        let dataset = real_v1_dataset();

        // Schema A: WuWa_Inventory_Kamera array characters + separate weapons + echoes + unknown char
        let kamera_array = r#"{
            "characters": [
                {
                    "name": "Jinhsi",
                    "level": 90,
                    "sequence": 2,
                    "weapon": { "name": "Ages of Harvest", "level": 90, "rank": 3 }
                },
                {
                    "name": "Phrolova",
                    "level": 120,
                    "chain": 9
                },
                {
                    "name": "TotallyUnknownBossChar",
                    "level": 90
                }
            ],
            "weapons": [
                {
                    "name": "Lethean Elegy",
                    "rank": 2,
                    "equippedBy": "Phrolova"
                }
            ],
            "echoes": [
                {
                    "id": "cam-echo-1",
                    "name": "Jue",
                    "cost": 4,
                    "sonata": "Celestial Light",
                    "main_stat": { "stat": "Crit Rate", "value": "22%" },
                    "substats": [
                        { "stat": "Crit DMG", "value": "18.6%" }
                    ],
                    "equippedBy": "Jinhsi"
                }
            ]
        }"#;

        let res_a =
            import_community_roster_json(kamera_array, &dataset).expect("import array roster");
        assert_eq!(res_a.builds.len(), 2);
        assert_eq!(res_a.skipped_characters.len(), 1);
        assert_eq!(
            res_a.skipped_characters[0].echo_id.as_deref(),
            Some("TotallyUnknownBossChar")
        );
        assert_eq!(res_a.echoes.len(), 1);
        assert_eq!(res_a.echoes[0].id, "cam-echo-1");

        let jinhsi = res_a
            .builds
            .iter()
            .find(|b| b.resonator_id == "jinhsi")
            .expect("jinhsi build");
        assert_eq!(jinhsi.level, 90);
        assert_eq!(jinhsi.sequence_node, 2);
        assert_eq!(jinhsi.weapon_id.as_deref(), Some("ages_of_harvest"));
        assert_eq!(jinhsi.weapon_rank, 3);

        let phrolova = res_a
            .builds
            .iter()
            .find(|b| b.resonator_id == "phrolova")
            .expect("phrolova build");
        assert_eq!(phrolova.level, 90); // clamped from 120 to 90
        assert_eq!(phrolova.sequence_node, 6); // clamped from 9 to 6
        assert_eq!(phrolova.weapon_id.as_deref(), Some("lethean_elegy")); // resolved from top-level weapons!
        assert_eq!(phrolova.weapon_rank, 2);

        // Schema B: Object-map characters with missing weapon -> compatible default weapon filled
        let kamera_map = r#"{
            "characters": {
                "Shorekeeper": { "level": 80, "resonanceChain": 1 },
                "Camellya": { "level": 90, "sequence": 0, "weapon": { "name": "Red Spring", "rank": 5 } }
            }
        }"#;
        let res_b = import_community_roster_json(kamera_map, &dataset).expect("import map roster");
        assert_eq!(res_b.builds.len(), 2);
        assert!(res_b.skipped_characters.is_empty());

        let sk = res_b
            .builds
            .iter()
            .find(|b| b.resonator_id == "shorekeeper")
            .expect("shorekeeper build");
        assert_eq!(sk.level, 80);
        assert_eq!(sk.sequence_node, 1);
        let sk_wep_id = sk.weapon_id.as_deref().expect("default weapon filled");
        let sk_wep = dataset.weapon(sk_wep_id).expect("default weapon exists");
        assert_eq!(sk_wep.weapon_type, "Rectifier");
        assert_eq!(sk.weapon_rank, 1);
    }

    #[test]
    fn canonicalize_sonata_set_name_corrects_ocr_typos_and_rejects_junk_or_ties() {
        let dataset = real_v1_dataset();
        assert_eq!(dataset.sonata_sets.len(), KNOWN_SONATA_SET_NAMES.len());
        for set in &dataset.sonata_sets {
            assert_eq!(
                canonicalize_sonata_set_name(&set.name, KNOWN_SONATA_SET_NAMES).as_deref(),
                Some(set.name.as_str()),
                "every static dataset Sonata set must be present in KNOWN_SONATA_SET_NAMES"
            );
        }

        // Exact normalized & OCR typo fixes
        assert_eq!(
            canonicalize_sonata_set_name("Dreamof the Lost", KNOWN_SONATA_SET_NAMES).as_deref(),
            Some("Dream of the Lost")
        );
        assert_eq!(
            canonicalize_sonata_set_name("Drearn of the Lost", KNOWN_SONATA_SET_NAMES).as_deref(),
            Some("Dream of the Lost")
        );
        assert_eq!(
            canonicalize_sonata_set_name("Sun-sinking Ecllpse", KNOWN_SONATA_SET_NAMES).as_deref(),
            Some("Sun-sinking Eclipse")
        );
        assert_eq!(
            canonicalize_sonata_set_name("Freezmg Frost", KNOWN_SONATA_SET_NAMES).as_deref(),
            Some("Freezing Frost")
        );
        assert_eq!(
            canonicalize_sonata_set_name("Halo of Stary Radiance", KNOWN_SONATA_SET_NAMES)
                .as_deref(),
            Some("Halo of Starry Radiance")
        );

        // Non-matching junk strings and Unknown must remain untouched (None)
        assert_eq!(
            canonicalize_sonata_set_name("Unknown", KNOWN_SONATA_SET_NAMES),
            None
        );
        assert_eq!(
            canonicalize_sonata_set_name("Totally Random Junk 999", KNOWN_SONATA_SET_NAMES),
            None
        );
        assert_eq!(
            canonicalize_sonata_set_name("ab", KNOWN_SONATA_SET_NAMES),
            None
        );

        // Strict unique-best margin rejects ambiguous ties
        assert_eq!(
            canonicalize_sonata_set_name("Solar Flaxe", &["Solar Flare", "Solar Flame"]),
            None
        );
    }

    #[test]
    fn infers_missing_echo_cost_from_main_stat_and_rejects_explicit_invalid_cost() {
        // Missing COST badge: CritRate 22% -> Cost4
        let cr_ocr = "Reminiscence: Fenrco +25\nCrit. Rate 22.0%\nCrit. DMG 18.6%\nSonata Effect\nDrearn of the Lost (3/3)\n";
        let cr_card = parse_discord_card_ocr(cr_ocr).expect("parse missing cost CritRate");
        assert!(cr_card.warnings.is_empty(), "{:?}", cr_card.warnings);
        assert_eq!(cr_card.echoes.len(), 1);
        assert_eq!(cr_card.echoes[0].cost, EchoCost::Cost4);
        assert_eq!(cr_card.echoes[0].name, "Reminiscence: Fenrico");
        assert_eq!(cr_card.echoes[0].sonata_set, "Dream of the Lost");

        // Missing COST badge: Havoc DMG 30% -> Cost3
        let havoc_ocr = "Havoc Dreadmane +25\nHavoc DMG Bonus 30.0%\nCrit. Rate 8.4%\nSonata: Sun-sinking Ecllpse\n";
        let havoc_card = parse_discord_card_ocr(havoc_ocr).expect("parse missing cost Havoc DMG");
        assert!(havoc_card.warnings.is_empty(), "{:?}", havoc_card.warnings);
        assert_eq!(havoc_card.echoes.len(), 1);
        assert_eq!(havoc_card.echoes[0].cost, EchoCost::Cost3);
        assert_eq!(havoc_card.echoes[0].sonata_set, "Sun-sinking Eclipse");

        // Missing COST badge: Energy Regen 32% -> Cost3
        let er_ocr = "Tambourinist +25\nEnergy Regen 32.0%\nCrit. DMG 16.2%\nSonata: Halo of Stary Radiance\n";
        let er_card = parse_discord_card_ocr(er_ocr).expect("parse missing cost Energy Regen");
        assert!(er_card.warnings.is_empty(), "{:?}", er_card.warnings);
        assert_eq!(er_card.echoes.len(), 1);
        assert_eq!(er_card.echoes[0].cost, EchoCost::Cost3);
        assert_eq!(er_card.echoes[0].sonata_set, "Halo of Starry Radiance");

        // Missing COST badge (no fixed secondary line): ATK 18% -> Cost1
        let atk1_ocr = "Whisperin Core +25\nATK 18.0%\nCrit. Rate 8.1%\n";
        let atk1_card = parse_discord_card_ocr(atk1_ocr).expect("parse missing cost ATK 18%");
        assert!(atk1_card.warnings.is_empty(), "{:?}", atk1_card.warnings);
        assert_eq!(atk1_card.echoes.len(), 1);
        assert_eq!(atk1_card.echoes[0].cost, EchoCost::Cost1);

        // Missing COST badge (no fixed secondary line): HP 22.8% -> Cost1
        let hp1_ocr = "Whiff Whaff +25\nHP 22.8%\nEnergy Regen 10.0%\n";
        let hp1_card = parse_discord_card_ocr(hp1_ocr).expect("parse missing cost HP 22.8%");
        assert!(hp1_card.warnings.is_empty(), "{:?}", hp1_card.warnings);
        assert_eq!(hp1_card.echoes.len(), 1);
        assert_eq!(hp1_card.echoes[0].cost, EchoCost::Cost1);

        // Missing COST badge: ATK 30% -> Cost3, ATK 33% -> Cost4, DEF 38% -> Cost3, DEF 41.8% -> Cost4
        let atk3_card = parse_discord_card_ocr("Tambourinist\nATK 30.0%\nCrit. Rate 7.5%\n")
            .expect("parse ATK 30%");
        assert_eq!(atk3_card.echoes[0].cost, EchoCost::Cost3);
        let atk4_card = parse_discord_card_ocr("Crownless\nATK 33.0%\nCrit. Rate 7.5%\n")
            .expect("parse ATK 33%");
        assert_eq!(atk4_card.echoes[0].cost, EchoCost::Cost4);
        let def3_card = parse_discord_card_ocr("Lightcrusher\nDEF 38.0%\nCrit. Rate 7.5%\n")
            .expect("parse DEF 38%");
        assert_eq!(def3_card.echoes[0].cost, EchoCost::Cost3);
        let def4_card =
            parse_discord_card_ocr("Bell-Borne Geochelone\nDEF 41.8%\nCrit. Rate 7.5%\n")
                .expect("parse DEF 41.8%");
        assert_eq!(def4_card.echoes[0].cost, EchoCost::Cost4);

        // Explicit invalid `Cost 5` must STILL be rejected even with CritRate 22%!
        let invalid_cost_ocr =
            "Cost 5: Broken Echo - Celestial Light\nCrit. Rate 22.0%\nCrit. DMG 18.6%\n";
        let invalid_card =
            parse_discord_card_ocr(invalid_cost_ocr).expect("parse explicit invalid Cost 5");
        assert!(invalid_card.echoes.is_empty());
        assert!(invalid_card
            .warnings
            .iter()
            .any(|w| w.contains("invalid echo cost: 5")));
    }

    #[test]
    fn refine_parsed_echoes_with_dataset_corrects_echo_names_and_dynamic_patch_sonatas() {
        let mut dataset = real_v1_dataset();
        dataset
            .sonata_sets
            .push(crate::static_data::SonataSetDefinition {
                id: "echoes_of_astral_tide".to_string(),
                name: "Echoes of Astral Tide".to_string(),
                two_piece_effect: "Glacio DMG +10%.".to_string(),
                five_piece_effect: "Glacio DMG +30%.".to_string(),
                element_bonus: Some(Element::Glacio),
                farm_source: None,
            });

        let ocr = r#"
Nightrnare: Mourning Aix +25
COST 4
Crit. Rate 22.0%
Crit. DMG 19.8%
Sonata Effect
Echoes of Astrl Tide (5/5)
"#;
        let mut card = parse_discord_card_ocr(ocr).expect("parse future-patch echo");
        assert_eq!(card.echoes.len(), 1);
        assert_eq!(card.echoes[0].name, "Nightmare: Mourning Aix");
        // Before dataset refinement, future-patch sonata is untouched
        assert_eq!(card.echoes[0].sonata_set, "Echoes of Astrl Tide");

        refine_parsed_echoes_with_dataset(&mut card, &dataset);
        assert_eq!(card.echoes[0].name, "Nightmare: Mourning Aix");
        assert_eq!(card.echoes[0].sonata_set, "Echoes of Astral Tide");

        // Unmatched junk Sonata stays untouched
        card.echoes[0].sonata_set = "Unrelated Custom Junk".to_string();
        refine_parsed_echoes_with_dataset(&mut card, &dataset);
        assert_eq!(card.echoes[0].sonata_set, "Unrelated Custom Junk");
    }

    #[test]
    fn golden_lot17_real_excarat_raw_ocr_recovers_all_five_substats_1800_and_io_10() {
        let ocr = r#"
Excarat +25
COST 1
X ATK 1800/0
HP 2280
+ ATK 7.1%
+ Basic Attack DMG Bonus 9.4%
+ Crit. Rate 6.9%
+ Resonance Skill DMG Bonus 11.6%
+ Resonance Liberation DMG Bonus IO. 10/0
Sonata Effect
Havoc Eclipse (2/5)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse real Excarat dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Excarat");
        assert_eq!(echo.cost, EchoCost::Cost1);
        assert_eq!(echo.sonata_set, "Sun-sinking Eclipse");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.main_stat_kind, MainStatKind::AtkPct);
        assert!((echo.main_stat_value - 0.18).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.071),
            (SubstatKind::BasicDmgPct, 0.094),
            (SubstatKind::CritRate, 0.069),
            (SubstatKind::SkillDmgPct, 0.116),
            (SubstatKind::LiberationDmgPct, 0.101),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }

        // Also verify standalone/column-split `IO. 10/0` parsing directly
        let split_val = parse_numeric_str("IO. 10/0").expect("parse IO. 10/0");
        assert!((split_val.0 - 10.1).abs() < 1e-9);
        assert!(split_val.1);
    }

    #[test]
    fn golden_lot17_real_nightmare_tambourinist_raw_ocr_strips_leaked_ui_prefix_and_reads_stats() {
        let ocr = r#"
Nightmare: Tambourinist +25
COST 3
;quer définitb.tement Havoc DMG Bonus 30.00/0
ATK 100
+ Crit. Rate 8.7%
+ DEF 60
+ Crit. DMG 18.6%
430
Sonata Effect
Dream of the Lost (3/3)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse real Nightmare: Tambourinist dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Nightmare: Tambourinist");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 4);

        let expected = [
            (SubstatKind::CritRate, 0.087),
            (SubstatKind::FlatDef, 60.0),
            (SubstatKind::CritDmg, 0.186),
            (SubstatKind::FlatHp, 430.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn golden_lot17_real_havoc_dreadmane_raw_ocr_handles_missing_space_attackdmg_and_3000() {
        let ocr = r#"
Havoc Dreadmane +25
COST 3
Havoc DMG Bonus 30.00/0
ATK 100
+ ATK 8.6%
+ Crit. DMG 19.8%
+ Heavy AttackDMG Bonus 10.1%
+ Resonance Liberation DMG Bonus 8.6%
Sonata Effect
Havoc Eclipse (2/5)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse real Havoc Dreadmane dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Havoc Dreadmane");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(echo.sonata_set, "Sun-sinking Eclipse");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 4);

        let expected = [
            (SubstatKind::AtkPct, 0.086),
            (SubstatKind::CritDmg, 0.198),
            (SubstatKind::HeavyDmgPct, 0.101),
            (SubstatKind::LiberationDmgPct, 0.086),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn parse_roster_screen_ocr_extracts_all_six_overview_stats_including_crit_dmg_232_4() {
        let dataset = real_v1_dataset();

        // Layout A: Same-line overview rows (with comma thousands and % / 0/0)
        let same_line = r#"
Phrolova
Lv. 90/90
HP 15,360
ATK 2,415
DEF 1,180
Energy Regen 124.8%
Crit. Rate 74.2%
Crit. DMG 232.4%
"#;
        let parsed_a =
            parse_roster_screen_ocr(same_line, &dataset).expect("parse same-line overview");
        assert_eq!(parsed_a.source_screen, "resonator_overview");
        assert_eq!(parsed_a.resonator_id.as_deref(), Some("phrolova"));
        assert_eq!(parsed_a.resonator_level, Some(90));
        let stats_a = parsed_a
            .overview_stats
            .as_ref()
            .expect("overview_stats present");
        assert_eq!(stats_a.hp, Some(15_360.0));
        assert_eq!(stats_a.atk, Some(2_415.0));
        assert_eq!(stats_a.def, Some(1_180.0));
        assert_eq!(stats_a.energy_regen_pct, Some(124.8));
        assert_eq!(stats_a.crit_rate_pct, Some(74.2));
        assert_eq!(stats_a.crit_dmg_pct, Some(232.4));

        // Layout B: Column-split overview table (labels block followed by values block + OCR 0/0)
        let column_split = r#"
Phrolova
Lv. 90/90
HP
ATK
DEF
Energy Regen
Crit. Rate
Crit. DMG
15 360
2415
1180
124.80/0
74.2%
232.40/0
"#;
        let parsed_b =
            parse_roster_screen_ocr(column_split, &dataset).expect("parse column-split overview");
        let stats_b = parsed_b
            .overview_stats
            .as_ref()
            .expect("column-split overview_stats present");
        assert_eq!(stats_b.hp, Some(15_360.0));
        assert_eq!(stats_b.atk, Some(2_415.0));
        assert_eq!(stats_b.def, Some(1_180.0));
        assert_eq!(stats_b.energy_regen_pct, Some(124.8));
        assert_eq!(stats_b.crit_rate_pct, Some(74.2));
        assert_eq!(stats_b.crit_dmg_pct, Some(232.4));
    }

    #[test]
    fn golden_lot19_live_nightmare_tambourinist_skips_bare_100_and_echo_skilt_flavor() {
        let ocr = r#"
Nightmare: Tambourinist +25
COST 3
Cx Havoc DMG Bonus 30.00/0
100
Crit. Rate 8.7%
DEF 60
Crit. DMG 18.6%
Energy Regen 10.0%
430
Echo Skilt
Summon a Nightmare: Tambourinist to deal 245.76% Havoc DMG to nearby enemies.
CD: 20s
Sonata Effect
Dream of the Lost (3/3)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse Nightmare: Tambourinist live dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Nightmare: Tambourinist");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::CritRate, 0.087),
            (SubstatKind::FlatDef, 60.0),
            (SubstatKind::CritDmg, 0.186),
            (SubstatKind::EnergyRegen, 0.10),
            (SubstatKind::FlatHp, 430.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn golden_lot19_live_havoc_dreadmane_skips_bare_100_and_echo_skiil_with_five_substats() {
        let ocr = r#"
Havoc Dreadmane +25 @
COST 3
C) Havoc DMG Bonus 30.00/0
100
ATK 8.6%
Crit. DMG 19.8%
Heavy Attack DMG Bonus 10.1%
Resonance Liberation DMG Bonus 8.6%
Crit. Rate 7.5%
Echo Skiil
Transform into Havoc Dreadmane and strike enemies for 210.00% Havoc DMG.
Sonata Effect
Havoc Eclipse (2/5)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse Havoc Dreadmane live dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Havoc Dreadmane");
        assert_eq!(echo.cost, EchoCost::Cost3);
        assert_eq!(echo.sonata_set, "Sun-sinking Eclipse");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(
            echo.main_stat_kind,
            MainStatKind::ElementalDmg(Element::Havoc)
        );
        assert!((echo.main_stat_value - 0.30).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.086),
            (SubstatKind::CritDmg, 0.198),
            (SubstatKind::HeavyDmgPct, 0.101),
            (SubstatKind::LiberationDmgPct, 0.086),
            (SubstatKind::CritRate, 0.075),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn golden_lot19_live_excarat_cost1_bare_1800_and_hp_2280_parses_atk_pct_18_not_hp_2280() {
        let ocr = r#"
Excarat +25 @
COST 1
1800/0
HP 2280
ATK 7.1%
Basic Attack DMG Bonus 9.4%
Crit. Rate 6.9%
Resonance Skill DMG Bonus 11.6%
Resonance Liberation DMG Bonus IO. 10/0
Sonata Effect
Havoc Eclipse (2/5)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse Excarat live dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Excarat");
        assert_eq!(echo.cost, EchoCost::Cost1);
        assert_eq!(echo.sonata_set, "Sun-sinking Eclipse");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.main_stat_kind, MainStatKind::AtkPct);
        assert!((echo.main_stat_value - 0.18).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::AtkPct, 0.071),
            (SubstatKind::BasicDmgPct, 0.094),
            (SubstatKind::CritRate, 0.069),
            (SubstatKind::SkillDmgPct, 0.116),
            (SubstatKind::LiberationDmgPct, 0.101),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn golden_lot19_live_nightmare_havoc_warrior_cost1_bare_1800_and_flat_hp_390() {
        let ocr = r#"
Nightmare: Havoc Warrior +25 @
COST 1
1800/0
HP 2280
Crit. Rate 7.5%
Crit. DMG 15.0%
ATK 8.6%
Resonance Skill DMG Bonus 9.4%
390
Sonata Effect
Dream of the Lost (3/3)
Equipped by Phrolova
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse Nightmare: Havoc Warrior live dump");
        assert!(
            parsed.warnings.is_empty(),
            "expected zero warnings, got {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Nightmare: Havoc Warrior");
        assert_eq!(echo.cost, EchoCost::Cost1);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("Phrolova"));
        assert_eq!(echo.main_stat_kind, MainStatKind::AtkPct);
        assert!((echo.main_stat_value - 0.18).abs() < 1e-9);
        assert_eq!(echo.substats.len(), 5);

        let expected = [
            (SubstatKind::CritRate, 0.075),
            (SubstatKind::CritDmg, 0.15),
            (SubstatKind::AtkPct, 0.086),
            (SubstatKind::SkillDmgPct, 0.094),
            (SubstatKind::FlatHp, 390.0),
        ];
        for (actual, (exp_kind, exp_val)) in echo.substats.iter().zip(expected) {
            assert_eq!(actual.kind, exp_kind);
            assert!(
                (actual.value - exp_val).abs() < 1e-9,
                "expected {exp_kind:?} = {exp_val}, got {}",
                actual.value
            );
        }
    }

    #[test]
    fn cost1_hp_2280_never_becomes_hp_pct_main_stat_and_bare_22_8_parses_hp_pct() {
        // Bare 22.8% on Cost 1 recovers MainStatKind::HpPct
        let hp_pct_ocr = r#"
Excarat +25 @
COST 1
22.8%
HP 2280
Crit. Rate 6.9%
Sonata Effect
Havoc Eclipse (2/5)
"#;
        let parsed_hp = parse_discord_card_ocr(hp_pct_ocr).expect("parse Cost 1 bare 22.8%");
        assert!(parsed_hp.warnings.is_empty(), "{:?}", parsed_hp.warnings);
        assert_eq!(parsed_hp.echoes.len(), 1);
        assert_eq!(parsed_hp.echoes[0].main_stat_kind, MainStatKind::HpPct);
        assert!((parsed_hp.echoes[0].main_stat_value - 0.228).abs() < 1e-9);

        // If the Cost-1 main stat line is completely dropped, HP 2280 must NEVER become HpPct 22.80
        let dropped_main_ocr = r#"
Excarat +25 @
COST 1
HP 2280
ATK 18.0%
Crit. Rate 6.9%
Sonata Effect
Havoc Eclipse (2/5)
"#;
        let parsed_dropped =
            parse_discord_card_ocr(dropped_main_ocr).expect("parse Cost 1 with HP 2280 first");
        assert!(
            parsed_dropped.warnings.is_empty(),
            "{:?}",
            parsed_dropped.warnings
        );
        assert_eq!(parsed_dropped.echoes.len(), 1);
        assert_eq!(
            parsed_dropped.echoes[0].main_stat_kind,
            MainStatKind::AtkPct
        );
        assert!((parsed_dropped.echoes[0].main_stat_value - 0.18).abs() < 1e-9);
    }

    #[test]
    fn resonator_weapon_type_compatible_enforces_canonical_types_with_permissive_fallback() {
        let dataset = real_v1_dataset();
        assert!(resonator_weapon_type_compatible(
            "phrolova",
            "lethean_elegy",
            &dataset
        ));
        assert!(!resonator_weapon_type_compatible(
            "jinhsi",
            "lethean_elegy",
            &dataset
        ));
        assert!(resonator_weapon_type_compatible(
            "future_unknown_resonator",
            "lethean_elegy",
            &dataset
        ));
        assert!(resonator_weapon_type_compatible(
            "jinhsi",
            "future_unknown_weapon",
            &dataset
        ));
    }

    #[test]
    fn parse_roster_screen_ocr_detects_resonance_chain_screen_en_and_fr() {
        let dataset = real_v1_dataset();

        let en_chain = r#"
Resonance Chain
Phrolova
Sequence Node 2
S2
"#;
        let parsed_en = parse_roster_screen_ocr(en_chain, &dataset).expect("parse EN chain");
        assert_eq!(parsed_en.source_screen, "resonator_chain");
        assert_eq!(parsed_en.resonator_id.as_deref(), Some("phrolova"));
        assert_eq!(parsed_en.sequence, Some(2));
        assert!(parsed_en.overview_stats.is_none());

        let fr_chain = r#"
Chaîne de résonance
S3
"#;
        let parsed_fr = parse_roster_screen_ocr(fr_chain, &dataset).expect("parse FR chain");
        assert_eq!(parsed_fr.source_screen, "resonator_chain");
        assert_eq!(parsed_fr.sequence, Some(3));
        assert!(parsed_fr.warnings.is_empty(), "{:?}", parsed_fr.warnings);

        // Overview screen with stats + sidebar "Resonance Chain" must remain "resonator_overview"
        let overview_with_sidebar = r#"
Phrolova
Lv. 90/90
Resonance Chain
HP 15,360
ATK 2,415
DEF 1,180
Crit. Rate 74.2%
Crit. DMG 232.4%
"#;
        let parsed_overview = parse_roster_screen_ocr(overview_with_sidebar, &dataset)
            .expect("parse overview with sidebar");
        assert_eq!(parsed_overview.source_screen, "resonator_overview");
        assert!(parsed_overview.overview_stats.is_some());
    }

    #[test]
    fn import_community_roster_extracts_weapon_level_or_defaults_to_90() {
        let dataset = real_v1_dataset();
        let raw = r#"{
            "characters": [
                {
                    "name": "Jinhsi",
                    "level": 90,
                    "sequence": 1,
                    "weapon": { "name": "Ages of Harvest", "level": 80, "rank": 2 }
                },
                {
                    "name": "Phrolova",
                    "level": 80,
                    "sequence": 0
                },
                {
                    "name": "Verina",
                    "level": 70,
                    "weapon": "Variation"
                }
            ],
            "weapons": [
                {
                    "name": "Lethean Elegy",
                    "level": 70,
                    "rank": 1,
                    "equippedBy": "Phrolova"
                }
            ]
        }"#;
        let res = import_community_roster_json(raw, &dataset).expect("import community roster");
        assert_eq!(res.builds.len(), 3);

        let by_id = |id: &str| {
            res.builds
                .iter()
                .find(|b| b.resonator_id == id)
                .expect("expected build")
        };
        assert_eq!(by_id("jinhsi").weapon_level, 80);
        assert_eq!(by_id("phrolova").weapon_level, 70);
        assert_eq!(by_id("verina").weapon_level, 90);
    }

    #[test]
    fn parses_unmaxed_echoes_cleanly_without_misreading_lower_main_or_secondary_stats() {
        // +10 Cost-1 with lower ATK 9.7% main stat and HP 1200 secondary
        let cost1_plus10 = r#"
Whisperin Core +10
COST 1
ATK 9.7%
HP 1200
Crit. Rate 8.1%
Crit. DMG 16.2%
Sonata Effect
Celestial Light
"#;
        let parsed_c1 = parse_discord_card_ocr(cost1_plus10).expect("parse +10 Cost-1");
        assert!(parsed_c1.warnings.is_empty(), "{:?}", parsed_c1.warnings);
        assert_eq!(parsed_c1.echoes.len(), 1);
        let c1 = &parsed_c1.echoes[0];
        assert_eq!(c1.cost, EchoCost::Cost1);
        assert_eq!(c1.main_stat_kind, MainStatKind::AtkPct);
        assert!((c1.main_stat_value - 0.097).abs() < 1e-9);
        assert_eq!(c1.substats.len(), 2);

        // +10 Cost-1 with dropped main-stat label (bare 9.7% + bare 1200)
        let cost1_bare = r#"
Excarat +10
COST 1
9.7%
1200
Crit. Rate 7.5%
Crit. DMG 15.0%
Sonata Effect
Havoc Eclipse
"#;
        let parsed_bare = parse_discord_card_ocr(cost1_bare).expect("parse +10 Cost-1 bare");
        assert!(
            parsed_bare.warnings.is_empty(),
            "{:?}",
            parsed_bare.warnings
        );
        assert_eq!(parsed_bare.echoes.len(), 1);
        assert_eq!(parsed_bare.echoes[0].main_stat_kind, MainStatKind::AtkPct);
        assert!((parsed_bare.echoes[0].main_stat_value - 0.097).abs() < 1e-9);
        assert_eq!(parsed_bare.echoes[0].substats.len(), 2);

        // +10 Cost-4 with Crit. Rate 11.8% main stat and ATK 75 secondary
        let cost4_plus10 = r#"
Jue +10
COST 4
Crit. Rate 11.8%
ATK 75
Crit. Rate 8.7%
Crit. DMG 17.4%
Sonata Effect
Celestial Light
"#;
        let parsed_c4 = parse_discord_card_ocr(cost4_plus10).expect("parse +10 Cost-4");
        assert!(parsed_c4.warnings.is_empty(), "{:?}", parsed_c4.warnings);
        assert_eq!(parsed_c4.echoes.len(), 1);
        let c4 = &parsed_c4.echoes[0];
        assert_eq!(c4.cost, EchoCost::Cost4);
        assert_eq!(c4.main_stat_kind, MainStatKind::CritRate);
        assert!((c4.main_stat_value - 0.118).abs() < 1e-9);
        assert_eq!(c4.substats.len(), 2);

        // +0 Cost-4 with ATK 25 secondary appearing before main stat must NOT become AtkPct 0.25
        let cost4_plus0 = r#"
Jue +0
COST 4
ATK 25
Crit. Rate 4.4%
Sonata Effect
Celestial Light
"#;
        let parsed_c4_0 = parse_discord_card_ocr(cost4_plus0).expect("parse +0 Cost-4");
        assert!(
            parsed_c4_0.warnings.is_empty(),
            "{:?}",
            parsed_c4_0.warnings
        );
        assert_eq!(parsed_c4_0.echoes.len(), 1);
        assert_eq!(parsed_c4_0.echoes[0].main_stat_kind, MainStatKind::CritRate);
        assert!((parsed_c4_0.echoes[0].main_stat_value - 0.044).abs() < 1e-9);
        assert!(parsed_c4_0.echoes[0].substats.is_empty());
    }

    #[test]
    fn lot23a_fenrico_cost_button_noise_dropped_decimal_79_dreamofthelost_and_canonical_lock() {
        let dataset = real_v1_dataset();
        let ocr = r#"
Reminiscence: Fenrico +25
We @6
COST 4 2 8
Crit. Rate 22.0%
• ATK 150
+ ATK 79%
+ Crit. Rate 87%
+ Crit. DMG 18.6%
+ Energy Regen 10.0%
+ DEF 50
Sonata Effect
3/3
Dreamofthelost (3/3)
Equipped by Phrolova
"#;
        let mut parsed = parse_discord_card_ocr(ocr).expect("parse noisy Fenrico");
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        assert_eq!(parsed.echoes.len(), 1);

        refine_parsed_echoes_with_dataset(&mut parsed, &dataset);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Reminiscence: Fenrico");
        assert_eq!(echo.cost, EchoCost::Cost4);
        assert_eq!(echo.main_stat_kind, MainStatKind::CritRate);
        assert!((echo.main_stat_value - 0.22).abs() < 1e-9);
        assert_eq!(echo.sonata_set, "Dream of the Lost");
        assert_eq!(echo.locked_by_resonator.as_deref(), Some("phrolova"));
        assert_eq!(echo.substats.len(), 5);
        assert_eq!(echo.substats[0].kind, SubstatKind::AtkPct);
        assert!((echo.substats[0].value - 0.079).abs() < 1e-9);
        assert_eq!(echo.substats[1].kind, SubstatKind::CritRate);
        assert!((echo.substats[1].value - 0.087).abs() < 1e-9);
        assert_eq!(echo.substats[2].kind, SubstatKind::CritDmg);
        assert!((echo.substats[2].value - 0.186).abs() < 1e-9);
        assert_eq!(echo.substats[3].kind, SubstatKind::EnergyRegen);
        assert!((echo.substats[3].value - 0.100).abs() < 1e-9);
        assert_eq!(echo.substats[4].kind, SubstatKind::FlatDef);
        assert!((echo.substats[4].value - 50.0).abs() < 1e-9);

        // Also check COST 3 We @6 and COST 1 me @6 + single-Sonata recovery
        let tambourinist_ocr = r#"
Nightmare: Tambourinist +25 (R)
COST 3 We @6
Havoc DMG Bonus 30.0%
* ATK 100
+ Crit. Rate 8.1%
"#;
        let mut tamb = parse_discord_card_ocr(tambourinist_ocr).expect("parse Tambourinist");
        assert_eq!(tamb.echoes.len(), 1);
        assert_eq!(tamb.echoes[0].name, "Nightmare: Tambourinist");
        assert_eq!(tamb.echoes[0].sonata_set, "Unknown");
        refine_parsed_echoes_with_dataset(&mut tamb, &dataset);
        assert_eq!(tamb.echoes[0].sonata_set, "Dream of the Lost");
        assert_eq!(tamb.echoes[0].substats.len(), 1);
    }

    #[test]
    fn lot23a_weapon_screen_rejected_by_echo_parser_and_never_matches_lupa() {
        let dataset = real_v1_dataset();
        let weapon_ocr = r#"
Lethean Elegy
Rectifier
Lv. 90/90
Syntonize Rank 1
ATK 588
Crit. Rate 24.3%
Underworld's Requiem
Increases ATK by 12%. Within 12s after dealing Echo Skill DMG, gain 32% Resonance Skill DMG Bonus and ignore 8% of the target's DEF.
Upgrade
Upa
Lu pa
Equip
"#;
        let echo_parsed =
            parse_discord_card_ocr(weapon_ocr).expect("weapon screen should not error");
        assert!(
            echo_parsed.echoes.is_empty(),
            "weapon screen must produce 0 echoes, got {:?}",
            echo_parsed.echoes
        );

        let roster_parsed = parse_roster_screen_ocr(weapon_ocr, &dataset)
            .expect("weapon screen should parse cleanly as roster weapon");
        assert_eq!(roster_parsed.weapon_id.as_deref(), Some("lethean_elegy"));
        assert_eq!(roster_parsed.weapon_level, Some(90));
        assert_eq!(roster_parsed.weapon_rank, Some(1));
        assert_eq!(
            roster_parsed.resonator_id, None,
            "unequipped weapon screen must NOT falsely match Lupa (got {:?})",
            roster_parsed.resonator_id
        );
    }

    #[test]
    fn lot23a_dropped_percent_disambiguation_bulleted_flat_hp_2280_and_prose_guard() {
        let ocr = r#"
Excarat +25
COST 1 me @6
ATK 18.0%
+ HP 2280
+ ATK 8.6
+ HP 9.4
+ DEF 11.8
+ Flat ATK 40
Summon a Phantom that increases Crit. Rate 10%
Sonata Effect
Sun-sinking Eclipse (2/5)
"#;
        let parsed = parse_discord_card_ocr(ocr).expect("parse Excarat");
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.name, "Excarat");
        assert_eq!(echo.cost, EchoCost::Cost1);
        assert_eq!(echo.main_stat_kind, MainStatKind::AtkPct);
        assert!((echo.main_stat_value - 0.18).abs() < 1e-9);
        // Must have exactly 4 substats: AtkPct(0.086), HpPct(0.094), DefPct(0.118), FlatAtk(40).
        // `+ HP 2280` must be dropped as fixed secondary main stat, and prose sentence must NOT
        // parse as CritRate(10%).
        assert_eq!(echo.substats.len(), 4, "substats: {:?}", echo.substats);
        assert_eq!(echo.substats[0].kind, SubstatKind::AtkPct);
        assert!((echo.substats[0].value - 0.086).abs() < 1e-9);
        assert_eq!(echo.substats[1].kind, SubstatKind::HpPct);
        assert!((echo.substats[1].value - 0.094).abs() < 1e-9);
        assert_eq!(echo.substats[2].kind, SubstatKind::DefPct);
        assert!((echo.substats[2].value - 0.118).abs() < 1e-9);
        assert_eq!(echo.substats[3].kind, SubstatKind::FlatAtk);
        assert!((echo.substats[3].value - 40.0).abs() < 1e-9);

        // Verify strip_noise_prefix_to_stat_label refuses English/French prose directly
        assert!(strip_noise_prefix_to_stat_label(
            "Summon a Phantom that increases Crit. Rate",
            false
        )
        .is_none());
        assert!(
            strip_noise_prefix_to_stat_label("Invoque un écho qui augmente Taux Crit", false)
                .is_none()
        );

        // Verify dataset-backed weapon_type compatibility (including Aemeath -> Sword)
        let dataset = real_v1_dataset();
        assert!(resonator_weapon_type_compatible(
            "aemeath",
            "everbright_polestar",
            &dataset
        ));
        assert!(!resonator_weapon_type_compatible(
            "aemeath",
            "lethean_elegy",
            &dataset
        ));
    }

    #[test]
    fn lot26a_stacked_quantity_dropped_decimal_3x_echoes_false_brant_and_rover_nickname() {
        let dataset = real_v1_dataset();

        // 1. Stacked +0 Echo with `Owned: 3` and mangled OCR title `Thousand-Puppetfﬂl lion`
        let stacked_ocr = "\
Thousand-Puppetfﬂl lion
+0
COST 4
Owned: 3
HP 6.6%
ATK 30
Echo Skill
Use Echo Skill to attack nearby enemies.
";
        let mut card = parse_discord_card_ocr(stacked_ocr).expect("parse stacked echo");
        refine_parsed_echoes_with_dataset(&mut card, &dataset);
        assert_eq!(card.echoes.len(), 1);
        assert_eq!(card.echoes[0].name, "Thousand-Puppet Pavilion");
        assert_eq!(card.echoes[0].quantity, 3);
        assert_eq!(card.echoes[0].sonata_set, "Song of Feathered Trace");
        assert!(card.warnings.is_empty(), "warnings: {:?}", card.warnings);

        // French `Possédé : 4` before/after COST tag
        let fr_stacked = "\
. Fog Lionarch
COST 3
Possédé : 4
HP 6.0%
ATK 20
";
        let mut fr_card = parse_discord_card_ocr(fr_stacked).expect("parse fr stacked");
        refine_parsed_echoes_with_dataset(&mut fr_card, &dataset);
        assert_eq!(fr_card.echoes.len(), 1);
        assert_eq!(fr_card.echoes[0].name, "Fog Lionarch");
        assert_eq!(fr_card.echoes[0].quantity, 4);
        assert!(fr_card.warnings.is_empty());

        // `Fog Lionarch:Body` (missing space after colon)
        let body_ocr = "\
Fog Lionarch:Body
COST 3
ATK 6.0%
ATK 20
";
        let mut body_card = parse_discord_card_ocr(body_ocr).expect("parse body echo");
        refine_parsed_echoes_with_dataset(&mut body_card, &dataset);
        assert_eq!(body_card.echoes.len(), 1);
        assert_eq!(body_card.echoes[0].name, "Fog Lionarch: Body");

        // 2. Dropped-decimal +0 Echo main stat recovery (`44%` -> `4.4%`, `66%` -> `6.6%`, `88%` -> `8.8%`)
        let dropped_cr = "\
Thousand-Puppet Pavilion +0
COST 4
Crit. Rate 44%
ATK 30
Sonata Effect
Song of Feathered Trace (2/2)
";
        let mut cr_card = parse_discord_card_ocr(dropped_cr).expect("parse dropped cr");
        refine_parsed_echoes_with_dataset(&mut cr_card, &dataset);
        assert_eq!(cr_card.echoes.len(), 1);
        assert_eq!(cr_card.echoes[0].main_stat_kind, MainStatKind::CritRate);
        assert!((cr_card.echoes[0].main_stat_value - 0.044).abs() < 1e-9);

        let dropped_cd = "Thousand-Puppet Pavilion +0\nCOST 4\nCrit. DMG 88%\nATK 30\n";
        let cd_card = parse_discord_card_ocr(dropped_cd).expect("parse dropped cd");
        assert_eq!(cd_card.echoes.len(), 1);
        assert!((cd_card.echoes[0].main_stat_value - 0.088).abs() < 1e-9);

        // Weapon screens (36.0% or 24.3% Crit Rate, NO explicit COST) MUST STILL FAIL!
        let weapon_36 = "Stringmaster\nATK 500\nCrit. Rate 36.0%\nRank 1\n";
        let wpn_card_36 = parse_discord_card_ocr(weapon_36).expect("parse weapon 36");
        assert!(wpn_card_36.echoes.is_empty());

        let weapon_243 = "Ages of Harvest\nATK 588\nCrit. Rate 24.3%\n";
        let wpn_card_243 = parse_discord_card_ocr(weapon_243).expect("parse weapon 24.3");
        assert!(wpn_card_243.echoes.is_empty());

        // 3. False `RES=Brant` on Echo panel (`grant ATK increase for`) must NOT match Brant!
        let fog_echo_panel = "\
. Fog Lionarch +10
COST 3
HP 15.6%
ATK 52
Resonance Liberation DMG Bonus 7.9%
Heavy Attack DMG Bonus 10.9%
Echo Skill
Summon Fog Lionarch to attack enemies, dealing Fusion DMG.
Sonata Effect
Song of Feathered Trace (2/2)
Energy Regen+
Song of Feathered Trace (5/5)
Upon inflicting Havoc Bane, gain Crit. Rate and Heavy Attack DMG Bonus increase.
Upon inflicting Glacio Chafe,
grant ATK increase for
Resonators in the team.
Equipped by Suisui
";
        let roster_echo =
            parse_roster_screen_ocr(fog_echo_panel, &dataset).expect("parse echo as roster");
        assert_eq!(roster_echo.resonator_id.as_deref(), Some("suisui"));
        assert_eq!(roster_echo.resonator_name.as_deref(), Some("Suisui"));

        // Unequipped Echo panel with `grant ATK increase for` must STILL return None (never Brant!).
        let unequipped_echo_panel = fog_echo_panel.replace("Equipped by Suisui\n", "");
        let roster_unequipped = parse_roster_screen_ocr(&unequipped_echo_panel, &dataset)
            .expect("parse unequipped echo as roster");
        assert_eq!(roster_unequipped.resonator_id, None);
        assert_eq!(roster_unequipped.resonator_name, None);

        // Explicit `Equipped by Phrolova` on an Echo panel STILL resolves cleanly.
        let equipped_echo_panel =
            fog_echo_panel.replace("Equipped by Suisui", "Equipped by Phrolova");
        let roster_equipped =
            parse_roster_screen_ocr(&equipped_echo_panel, &dataset).expect("parse equipped echo");
        assert_eq!(roster_equipped.resonator_id.as_deref(), Some("phrolova"));

        // 4. Rover custom-nickname Overview (`CrazzyBuilds` + `Havoc` + `Lv. 90/90` + stats)
        let rover_havoc_ocr = "\
Havoc
CrazzyBuilds
Lv. 90/90
HP 18123
ATK 2063
DEF 1409
Energy Regen 170.7%
Crit. Rate 43.2%
Crit. DMG 150.0%
";
        let rover_havoc =
            parse_roster_screen_ocr(rover_havoc_ocr, &dataset).expect("parse rover havoc overview");
        assert_eq!(rover_havoc.source_screen, "resonator_overview");
        assert_eq!(rover_havoc.resonator_id.as_deref(), Some("rover_havoc"));
        assert_eq!(rover_havoc.resonator_level, Some(90));
        assert!(rover_havoc.overview_stats.is_some());

        let rover_spectro_ocr = rover_havoc_ocr.replace("Havoc", "Spectro");
        let rover_spectro = parse_roster_screen_ocr(&rover_spectro_ocr, &dataset)
            .expect("parse rover spectro overview");
        assert_eq!(rover_spectro.resonator_id.as_deref(), Some("rover_spectro"));

        let rover_aero_ocr = rover_havoc_ocr.replace("Havoc", "Aero");
        let rover_aero =
            parse_roster_screen_ocr(&rover_aero_ocr, &dataset).expect("parse rover aero overview");
        assert_eq!(rover_aero.resonator_id.as_deref(), Some("rover_aero"));

        // Weapon screen mentioning Havoc must NOT trigger Rover custom-nickname fallback!
        let weapon_havoc_ocr = "\
Unknown Sword
Lv. 90/90
ATK 500
Rank 1
Increases Havoc DMG by 12%.
";
        let weapon_havoc =
            parse_roster_screen_ocr(weapon_havoc_ocr, &dataset).expect("parse weapon havoc");
        assert_eq!(weapon_havoc.resonator_id, None);
    }

    #[test]
    fn lot31b_il1_iuno_matching_rover_nickname_guard_and_weapon_rank_hardening() {
        let dataset = real_v1_dataset();

        // 1. Leading I/l/1 OCR lookalike normalization: "luno" and "1uno" match "iuno" (Iuno).
        let luno = parse_roster_screen_ocr(
            "Aero\nluno\nLv. 90/90\nHP 16500\nATK 2100\nDEF 1100\nCrit. Rate 70.0%",
            &dataset,
        )
        .expect("parse luno");
        assert_eq!(luno.resonator_id.as_deref(), Some("iuno"));
        assert_eq!(luno.resonator_name.as_deref(), Some("Iuno"));

        let one_uno = parse_roster_screen_ocr("1uno\nLv. 80/80", &dataset).expect("parse 1uno");
        assert_eq!(one_uno.resonator_id.as_deref(), Some("iuno"));

        // 2. Unknown Resonator names on Aero/Havoc/Spectro Overview screens are NEVER hijacked as Rover!
        for unknown_name in [
            "UnknownHero",
            "Zephyr",
            "Kaelen",
            "Vespera",
            "Lyra",
            "Orion",
        ] {
            let ocr = format!(
                "{unknown_name}\nAero\nLv. 90/90\nHP 16500\nATK 2100\nDEF 1100\nCrit. Rate 70.0%"
            );
            let parsed_no_nick =
                parse_roster_screen_ocr(&ocr, &dataset).expect("parse unknown without nick");
            assert_eq!(
                parsed_no_nick.resonator_id, None,
                "{unknown_name} must NOT be hijacked as rover_aero when rover_nickname is None"
            );
            let parsed_with_nick =
                parse_roster_screen_ocr_with_rover_nickname(&ocr, &dataset, Some("CrazzyBuilds"))
                    .expect("parse unknown with mismatched nick");
            assert_eq!(
                parsed_with_nick.resonator_id, None,
                "{unknown_name} must NOT match Rover when rover_nickname is CrazzyBuilds"
            );
        }

        // 3. Configured rover_nickname matches exact & fuzzy (Levenshtein <= 2), even for short names.
        let short_rover_ocr =
            "Aero\nNatha\nLv. 90/90\nHP 16500\nATK 2100\nDEF 1100\nCrit. Rate 70.0%";
        let without_nick = parse_roster_screen_ocr(short_rover_ocr, &dataset).expect("no nick");
        assert_eq!(without_nick.resonator_id, None);
        let with_nick =
            parse_roster_screen_ocr_with_rover_nickname(short_rover_ocr, &dataset, Some("Nathan"))
                .expect("fuzzy nick");
        assert_eq!(with_nick.resonator_id.as_deref(), Some("rover_aero"));

        // 4. "CrazzyBuilds\nHavoc\nLv.90..." still resolves to rover_havoc (both None and Some).
        let crazzy_ocr =
            "CrazzyBuilds\nHavoc\nLv. 90/90\nHP 18123\nATK 2063\nDEF 1409\nCrit. Rate 43.2%";
        let crazzy_default = parse_roster_screen_ocr(crazzy_ocr, &dataset).expect("crazzy none");
        assert_eq!(crazzy_default.resonator_id.as_deref(), Some("rover_havoc"));
        let crazzy_explicit =
            parse_roster_screen_ocr_with_rover_nickname(crazzy_ocr, &dataset, Some("CrazzyBuilds"))
                .expect("crazzy explicit");
        assert_eq!(crazzy_explicit.resonator_id.as_deref(), Some("rover_havoc"));

        // 5. Hardened weapon rank extraction: "Rank 3/5" & "Rank 3/4" -> numerator 3,
        //    bare "Rank /5" -> None, and standalone R1..R5 ignored in long passive prose / after line 8.
        let rank_frac_5 = parse_roster_screen_ocr("Ages of Harvest\nLv. 90/90\nRank 3/5", &dataset)
            .expect("parse Rank 3/5");
        assert_eq!(rank_frac_5.weapon_rank, Some(3));

        let rank_frac_4 =
            parse_roster_screen_ocr("Ages of Harvest\nLv. 90/90\nSyntonize Rank 3/4", &dataset)
                .expect("parse Rank 3/4");
        assert_eq!(rank_frac_4.weapon_rank, Some(3));

        let rank_missing_num =
            parse_roster_screen_ocr("Ages of Harvest\nLv. 90/90\nRank /5", &dataset)
                .expect("parse Rank /5");
        assert_eq!(rank_missing_num.weapon_rank, None);

        let prose_r5 = parse_roster_screen_ocr(
            "Lethean Elegy\nLv. 90/90\nATK 587\nCrit. Rate 24.3%\nUpon casting Resonance Liberation, triggers R5 resonance waves across the arena.",
            &dataset,
        )
        .expect("parse passive prose with R5");
        assert_eq!(prose_r5.weapon_rank, None);

        let late_line_r4 = parse_roster_screen_ocr(
            "Lethean Elegy\nLine2\nLine3\nLine4\nLine5\nLine6\nLine7\nLine8\nR4",
            &dataset,
        )
        .expect("parse late line R4");
        assert_eq!(late_line_r4.weapon_rank, None);
    }

    #[test]
    fn lot33b_bare_weapon_class_never_matches_hash_weapons_in_roster_parser() {
        let dataset = real_v1_dataset();

        for raw in [
            "Rectifier\nLevel 90/90\nATK 337\nRank 1",
            "Rectifier / #\nLevel 90/90",
            "Sword\nLevel 90/90",
            "Broadblade\nLevel 90/90",
            "Pistols\nLevel 90/90",
            "Gauntlets\nLevel 90/90",
            "Épée\nNiveau 90/90",
            "Lame large\nNiveau 90/90",
            "Pistolets\nNiveau 90/90",
            "Gantelets\nNiveau 90/90",
            "Redresseur\nNiveau 90/90",
            "Rectifier 90/90",
        ] {
            let parsed = parse_roster_screen_ocr(raw, &dataset).expect("parse bare weapon class");
            assert_eq!(
                parsed.weapon_id, None,
                "bare weapon class `{raw}` must NEVER match a #XX weapon (got {:?})",
                parsed.weapon_name
            );
        }

        let variation = parse_roster_screen_ocr(
            "Variation\nRectifier\nLevel 90/90\nRank 1\nEquipped by Shorekeeper",
            &dataset,
        )
        .expect("parse Variation");
        assert_eq!(variation.weapon_name.as_deref(), Some("Variation"));
        assert_eq!(variation.resonator_id.as_deref(), Some("shorekeeper"));

        let rect25 = parse_roster_screen_ocr("Rectifier#25\nRectifier\nLevel 90/90", &dataset)
            .expect("parse Rectifier#25");
        assert_eq!(rect25.weapon_name.as_deref(), Some("Rectifier#25"));
    }

    #[test]
    fn lot33b_sonata_havoc_eclipse_alias_checkbox_noise_and_echo_species_tail_stripping() {
        let dataset = real_v1_dataset();
        let known: Vec<&str> = dataset
            .sonata_sets
            .iter()
            .map(|s| s.name.as_str())
            .collect();

        for noisy_sonata in [
            "Havoc Eclipse",
            "✓ Havoc Eclipse (2/2)",
            "¥ Havoc Eélipse (272)",
            "√ Havoc Eclipse (2/5)",
            "☑ Havoceclipse (5/5)",
            "v Havoc Eclipse (3/3)",
            "o Havoc Eclipse (2/2)",
            "• Havoc Eclipse (2/5)",
        ] {
            assert_eq!(
                match_known_sonata_in_line(noisy_sonata, &known).as_deref(),
                Some("Sun-sinking Eclipse"),
                "failed to canonicalize `{noisy_sonata}` -> Sun-sinking Eclipse"
            );
        }

        // Echo species OCR artifact tails ("Glommoth ‘f'", "Ironhoof &", "Mining Reindeer *")
        // + Havoc Eclipse Sonata alias in `refine_parsed_echoes_with_dataset`.
        for (raw_name, expected_name) in [
            ("Glommoth ‘f'", "Glommoth"),
            ("Ironhoof &", "Ironhoof"),
            ("Mining Reindeer *", "Mining Reindeer"),
            ("Glommoth A", "Glommoth"),
        ] {
            let mut card = ParsedDiscordCard {
                resonator_name: None,
                resonator_level: None,
                weapon_name: None,
                weapon_rank: None,
                echoes: vec![Echo {
                    id: "e1".to_string(),
                    name: raw_name.to_string(),
                    cost: EchoCost::Cost1,
                    sonata_set: "¥ Havoc Eélipse (272)".to_string(),
                    main_stat_kind: MainStatKind::AtkPct,
                    main_stat_value: 0.18,
                    substats: vec![SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.075,
                    }],
                    locked_by_resonator: None,
                    quantity: 1,
                }],
                warnings: Vec::new(),
                raw_ocr_text: None,
            };
            refine_parsed_echoes_with_dataset(&mut card, &dataset);
            assert_eq!(card.echoes[0].name, expected_name);
            assert_eq!(card.echoes[0].sonata_set, "Sun-sinking Eclipse");
        }
    }

    #[test]
    fn track34b_substat_roll_table_recovery_unlabeled_flat_hp_and_echo_consensus() {
        // 1. Dropped decimal recovery on labeled percentage substats.
        assert!((snap_or_recover_substat_roll(SubstatKind::CritRate, 0.81) - 0.081).abs() < 1e-6);
        assert!((snap_or_recover_substat_roll(SubstatKind::CritDmg, 1.62) - 0.162).abs() < 1e-6);
        assert!(
            (snap_or_recover_substat_roll(SubstatKind::EnergyRegen, 1.08) - 0.108).abs() < 1e-6
        );
        assert!((snap_or_recover_substat_roll(SubstatKind::AtkPct, 79.0) - 0.079).abs() < 1e-6);
        assert!((snap_or_recover_substat_roll(SubstatKind::DefPct, 128.0) - 0.128).abs() < 1e-6);

        // End-to-end OCR text with dropped decimals + unlabeled Flat HP row.
        let ocr_text = "\
Reminiscence: Fenrico +25
COST 4
Crit. Rate 22.0%
ATK 150
Crit. Rate 81%
Crit. DMG 162%
Energy Regen 108%
ATK 9.4%
430
Sonata Effect
Dream of the Lost (3/3)";
        let parsed = parse_discord_card_ocr(ocr_text).expect("parse dropped-decimal echo");
        assert_eq!(parsed.echoes.len(), 1);
        let echo = &parsed.echoes[0];
        assert_eq!(echo.substats.len(), 5);
        assert!((echo.substats[0].value - 0.081).abs() < 1e-6);
        assert!((echo.substats[1].value - 0.162).abs() < 1e-6);
        assert!((echo.substats[2].value - 0.108).abs() < 1e-6);
        assert!((echo.substats[3].value - 0.094).abs() < 1e-6);
        assert_eq!(echo.substats[4].kind, SubstatKind::FlatHp);
        assert!((echo.substats[4].value - 430.0).abs() < 1e-6);

        // 2. Unlabeled Flat HP recovery respects uniqueness & max_substats level cap.
        assert_eq!(
            estimate_echo_level(EchoCost::Cost4, MainStatKind::CritRate, 0.22),
            Some(25)
        );
        assert_eq!(
            estimate_echo_level(EchoCost::Cost4, MainStatKind::CritRate, 0.114),
            Some(10)
        );
        assert_eq!(
            estimate_echo_level(EchoCost::Cost4, MainStatKind::CritDmg, 0.088),
            Some(0)
        );
        assert_eq!(expected_substat_count(25), 5);
        assert_eq!(expected_substat_count(10), 2);
        assert_eq!(expected_substat_count(0), 0);

        let mut subs_lv0 = Vec::new();
        assert_eq!(
            recover_unlabeled_unique_substats(&["430"], &mut subs_lv0, expected_substat_count(0)),
            0,
            "+0 echo must never recover an unlabeled Flat HP substat"
        );
        let mut subs_lv10 = vec![SubstatRoll {
            kind: SubstatKind::CritRate,
            value: 0.081,
        }];
        assert_eq!(
            recover_unlabeled_unique_substats(&["510"], &mut subs_lv10, expected_substat_count(10)),
            1
        );
        assert_eq!(subs_lv10.len(), 2);
        assert_eq!(subs_lv10[1].kind, SubstatKind::FlatHp);
        assert!((subs_lv10[1].value - 510.0).abs() < 1e-6);
        // Must not duplicate FlatHp even if another legal number appears.
        assert_eq!(
            recover_unlabeled_unique_substats(&["390"], &mut subs_lv10, 5),
            0
        );

        // 3. Multi-frame Echo consensus merge repairs off-table OCR glitch, Sonata, owner & quantity.
        let frame_a = Echo {
            id: "echo-a".to_string(),
            name: "Reminiscence: Fenrico".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Unknown".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::LiberationDmgPct,
                    value: 0.06, // off-table OCR glitch
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.068,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.087,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.109,
                },
            ],
            locked_by_resonator: None,
            quantity: 1,
        };
        let frame_b = Echo {
            id: "echo-b".to_string(),
            name: "Reminiscence: Fenrico".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Dream of the Lost".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::LiberationDmgPct,
                    value: 0.086, // exact legal roll
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.068,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.087,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.109,
                },
                SubstatRoll {
                    kind: SubstatKind::DefPct,
                    value: 0.128,
                },
            ],
            locked_by_resonator: Some("phrolova".to_string()),
            quantity: 1,
        };
        assert!(echoes_match_for_consensus(&frame_a, &frame_b));
        let merged = merge_echo_frame_consensus(&frame_a, &frame_b);
        assert_eq!(merged.sonata_set, "Dream of the Lost");
        assert_eq!(merged.locked_by_resonator.as_deref(), Some("phrolova"));
        assert_eq!(merged.substats.len(), 5);
        assert!(
            (merged
                .substats
                .iter()
                .find(|s| s.kind == SubstatKind::LiberationDmgPct)
                .expect("liberation dmg")
                .value
                - 0.086)
                .abs()
                < 1e-6,
            "consensus must prefer exact legal roll 0.086 over off-table 0.06"
        );

        // Two genuinely different Echoes with different exact legal CritRate rolls MUST NOT match.
        let mut distinct_echo = frame_b.clone();
        distinct_echo.substats[2].value = 0.099;
        assert!(
            !echoes_match_for_consensus(&frame_b, &distinct_echo),
            "different exact legal roll values on the same substat kind belong to distinct Echoes"
        );

        // Stacked +0 Echoes preserve higher quantity.
        let stack_a = Echo {
            id: "s-a".to_string(),
            name: "Inferno Rider".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Unknown".to_string(),
            main_stat_kind: MainStatKind::CritDmg,
            main_stat_value: 0.088,
            substats: Vec::new(),
            locked_by_resonator: None,
            quantity: 1,
        };
        let stack_b = Echo {
            sonata_set: "Molten Rift".to_string(),
            quantity: 7,
            ..stack_a.clone()
        };
        assert!(echoes_match_for_consensus(&stack_a, &stack_b));
        let merged_stack = merge_echo_frame_consensus(&stack_a, &stack_b);
        assert_eq!(merged_stack.sonata_set, "Molten Rift");
        assert_eq!(merged_stack.quantity, 7);
    }

    #[test]
    fn track34b_roster_weapon_rarity_hint_boosts_fuzzy_without_overriding_exact() {
        let dataset = real_v1_dataset();
        // Exact match (`Lethean Elegy`, 5★) MUST NOT be overridden even when hinted as 4★.
        let exact = parse_roster_screen_ocr_with_options(
            "Lethean Elegy\nLv. 90/90\nRank 1",
            &dataset,
            None,
            Some(4),
        )
        .expect("exact weapon parse");
        assert_eq!(exact.weapon_id.as_deref(), Some("lethean_elegy"));

        // `apply_weapon_rarity_hint` preserves exact matches and refines fuzzy weapon OCR.
        let mut item = parse_roster_screen_ocr("Variation\nLv. 90/90\nRank 1", &dataset)
            .expect("parse variation");
        apply_weapon_rarity_hint(&mut item, &dataset, Some(5));
        assert_eq!(item.weapon_id.as_deref(), Some("variation"));
    }
}
