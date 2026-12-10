#!/usr/bin/env node
/**
 * Validates static game dataset JSON files under data/v1/ (or a custom directory passed as argv[2]).
 * Zero external dependencies — pure Node ESM.
 */

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const VALID_ELEMENTS = new Set(["Glacio", "Fusion", "Electro", "Aero", "Spectro", "Havoc"]);
const VALID_SONATA_FARM_SOURCES = new Set([
  "nightmare_nest",
  "nightmare_boss",
  "tacet_field_or_gateways",
  "overworld_route",
]);
const VALID_WEAPON_TYPES = new Set(["Broadblade", "Sword", "Pistols", "Gauntlets", "Rectifier"]);
const VALID_ECHO_COSTS = new Set([1, 3, 4]);
const VALID_SCALING_STATS = new Set(["Atk", "Hp", "Def"]);
const VALID_DAMAGE_KINDS = new Set([
  "Basic",
  "Heavy",
  "Skill",
  "Liberation",
  "Intro",
  "Outro",
  "Echo",
  "Coordinated",
]);
const VALID_SUBSTAT_KINDS = new Set([
  "CritRate",
  "CritDmg",
  "AtkPct",
  "HpPct",
  "DefPct",
  "FlatAtk",
  "FlatHp",
  "FlatDef",
  "EnergyRegen",
  "BasicDmgPct",
  "HeavyDmgPct",
  "SkillDmgPct",
  "LiberationDmgPct",
]);
const VALID_ACTIVE_BUFF_FIELDS = new Set([
  "atk_pct",
  "flat_atk",
  "hp_pct",
  "flat_hp",
  "def_pct",
  "flat_def",
  "crit_rate",
  "crit_dmg",
  "energy_regen",
  "elemental_dmg_bonus",
  "basic_dmg_bonus",
  "heavy_dmg_bonus",
  "skill_dmg_bonus",
  "liberation_dmg_bonus",
  "echo_dmg_bonus",
  "coordinated_dmg_bonus",
  "amplification_bonus",
  "basic_amp",
  "heavy_amp",
  "skill_amp",
  "liberation_amp",
  "echo_amp",
  "coordinated_amp",
  "elemental_amp",
  "def_ignore",
  "res_shred",
]);

const scriptDir = dirname(fileURLToPath(import.meta.url));
const dataDir = process.argv[2] ? resolve(process.argv[2]) : resolve(scriptDir, "../data/v1");

const errors = [];

function addError(file, message) {
  errors.push(`[${file}] ${message}`);
}

function isPlainObject(value) {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonEmptyString(value) {
  return typeof value === "string" && value.trim().length > 0;
}

function isFiniteNumber(value) {
  return typeof value === "number" && Number.isFinite(value);
}

function isIntInRange(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max;
}

function readJsonArray(filename) {
  const fullPath = resolve(dataDir, filename);
  let raw;
  try {
    raw = readFileSync(fullPath, "utf8");
  } catch (err) {
    addError(filename, `unable to read file '${fullPath}': ${err.message}`);
    return null;
  }

  let parsed;
  try {
    parsed = JSON.parse(raw);
  } catch (err) {
    addError(filename, `invalid JSON: ${err.message}`);
    return null;
  }

  if (!Array.isArray(parsed)) {
    addError(filename, "root JSON value must be an array");
    return null;
  }
  return parsed;
}

function validateOptionalActiveBuffs(file, id, fieldName, buffs) {
  if (buffs === undefined) {
    return;
  }
  if (!isPlainObject(buffs)) {
    addError(file, `${id}: '${fieldName}' must be an object when present`);
    return;
  }
  for (const [field, value] of Object.entries(buffs)) {
    if (!VALID_ACTIVE_BUFF_FIELDS.has(field)) {
      addError(file, `${id}: unknown ${fieldName} field '${field}'`);
      continue;
    }
    if (!isFiniteNumber(value)) {
      addError(file, `${id}: ${fieldName}.${field} must be a finite number (got ${value})`);
      continue;
    }
    if (field === "def_ignore" && value < 0) {
      addError(file, `${id}: ${fieldName}.def_ignore must be >= 0 (got ${value})`);
    }
  }
}

function validateUniqueId(file, seenIds, index, id) {
  if (!isNonEmptyString(id)) {
    addError(file, `entry #${index}: 'id' must be a non-empty string`);
    return null;
  }
  if (seenIds.has(id)) {
    addError(file, `entry #${index}: duplicate id '${id}'`);
  } else {
    seenIds.add(id);
  }
  return id;
}

function validateSonataSets(sets) {
  const file = "sonata_sets.json";
  const seenIds = new Set();

  for (const [index, set] of sets.entries()) {
    if (!isPlainObject(set)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }
    const id = validateUniqueId(file, seenIds, index, set.id) ?? `#${index}`;
    if (!isNonEmptyString(set.name)) {
      addError(file, `${id}: 'name' must be a non-empty string`);
    }
    if (
      set.one_piece_effect !== undefined &&
      set.one_piece_effect !== null &&
      !isNonEmptyString(set.one_piece_effect)
    ) {
      addError(file, `${id}: 'one_piece_effect' must be a non-empty string when present`);
    }
    if (!isNonEmptyString(set.two_piece_effect)) {
      addError(file, `${id}: 'two_piece_effect' must be a non-empty string`);
    }
    if (!isNonEmptyString(set.five_piece_effect)) {
      addError(file, `${id}: 'five_piece_effect' must be a non-empty string`);
    }
    if (set.element_bonus !== null && !VALID_ELEMENTS.has(set.element_bonus)) {
      addError(
        file,
        `${id}: 'element_bonus' must be null or a valid Element (got ${JSON.stringify(set.element_bonus)})`,
      );
    }
    if (
      set.farm_source !== undefined &&
      set.farm_source !== null &&
      !VALID_SONATA_FARM_SOURCES.has(set.farm_source)
    ) {
      addError(
        file,
        `${id}: 'farm_source' must be one of nightmare_nest/nightmare_boss/tacet_field_or_gateways/overworld_route when present (got ${JSON.stringify(set.farm_source)})`,
      );
    }
  }
  return seenIds;
}

function validateResonators(resonators, sonataSetIds) {
  const file = "resonators.json";
  const seenIds = new Set();

  for (const [index, resonator] of resonators.entries()) {
    if (!isPlainObject(resonator)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }
    const id = validateUniqueId(file, seenIds, index, resonator.id) ?? `#${index}`;
    if (!isNonEmptyString(resonator.name)) {
      addError(file, `${id}: 'name' must be a non-empty string`);
    }
    if (!VALID_ELEMENTS.has(resonator.element)) {
      addError(file, `${id}: invalid element ${JSON.stringify(resonator.element)}`);
    }
    if (!isIntInRange(resonator.rarity, 1, 5)) {
      addError(file, `${id}: 'rarity' must be an integer in 1..=5 (got ${resonator.rarity})`);
    }
    if (!VALID_WEAPON_TYPES.has(resonator.weapon_type)) {
      addError(
        file,
        `${id}: 'weapon_type' must be one of Broadblade/Sword/Pistols/Gauntlets/Rectifier (got ${JSON.stringify(resonator.weapon_type)})`,
      );
    }

    const stats = resonator.base_stats_lvl90;
    if (!isPlainObject(stats)) {
      addError(file, `${id}: 'base_stats_lvl90' must be an object`);
    } else {
      if (stats.id !== resonator.id) {
        addError(file, `${id}: base_stats_lvl90.id '${stats.id}' does not match id`);
      }
      if (stats.name !== resonator.name) {
        addError(file, `${id}: base_stats_lvl90.name '${stats.name}' does not match name`);
      }
      if (stats.element !== resonator.element) {
        addError(file, `${id}: base_stats_lvl90.element '${stats.element}' does not match element`);
      }
      if (!isIntInRange(stats.level, 1, 120)) {
        addError(file, `${id}: base_stats_lvl90.level must be in 1..=120 (got ${stats.level})`);
      }
      for (const field of ["base_atk", "base_hp", "base_def", "base_energy_regen"]) {
        if (!isFiniteNumber(stats[field]) || stats[field] <= 0) {
          addError(
            file,
            `${id}: base_stats_lvl90.${field} must be finite and > 0 (got ${stats[field]})`,
          );
        }
      }
      if (!isFiniteNumber(stats.base_crit_rate) || stats.base_crit_rate < 0) {
        addError(file, `${id}: base_stats_lvl90.base_crit_rate must be finite and >= 0`);
      }
      if (!isFiniteNumber(stats.base_crit_dmg) || stats.base_crit_dmg < 1.0) {
        addError(file, `${id}: base_stats_lvl90.base_crit_dmg must be finite and >= 1.0`);
      }
    }

    const mults = resonator.skill_multipliers;
    if (!isPlainObject(mults)) {
      addError(file, `${id}: 'skill_multipliers' must be an object`);
    } else {
      for (const [skillName, value] of Object.entries(mults)) {
        if (!isNonEmptyString(skillName)) {
          addError(file, `${id}: skill_multipliers contains empty key`);
        }
        if (!isFiniteNumber(value) || value < 0) {
          addError(
            file,
            `${id}: skill_multipliers.${skillName} must be finite and >= 0 (got ${value})`,
          );
        }
      }
    }

    if (
      resonator.outro_buff_note !== undefined &&
      resonator.outro_buff_note !== null &&
      !isNonEmptyString(resonator.outro_buff_note)
    ) {
      addError(file, `${id}: 'outro_buff_note' must be a non-empty string when present`);
    }
    validateOptionalActiveBuffs(file, id, "outro_buffs", resonator.outro_buffs);

    if (resonator.scaling_stat !== undefined && !VALID_SCALING_STATS.has(resonator.scaling_stat)) {
      addError(
        file,
        `${id}: 'scaling_stat' must be one of Atk/Hp/Def (got ${JSON.stringify(resonator.scaling_stat)})`,
      );
    }
    if (
      resonator.primary_damage_kind !== undefined &&
      !VALID_DAMAGE_KINDS.has(resonator.primary_damage_kind)
    ) {
      addError(
        file,
        `${id}: invalid 'primary_damage_kind' ${JSON.stringify(resonator.primary_damage_kind)}`,
      );
    }
    if (resonator.role !== undefined && !isNonEmptyString(resonator.role)) {
      addError(file, `${id}: 'role' must be a non-empty string when present`);
    }
    if (
      resonator.recommended_er_pct !== undefined &&
      (!isFiniteNumber(resonator.recommended_er_pct) || resonator.recommended_er_pct < 100.0)
    ) {
      addError(
        file,
        `${id}: 'recommended_er_pct' must be finite and >= 100.0 (got ${resonator.recommended_er_pct})`,
      );
    }
    if (
      resonator.recommended_layout !== undefined &&
      !isNonEmptyString(resonator.recommended_layout)
    ) {
      addError(file, `${id}: 'recommended_layout' must be a non-empty string when present`);
    }
    if (resonator.recommended_sonata_id !== undefined && resonator.recommended_sonata_id !== null) {
      if (
        !isNonEmptyString(resonator.recommended_sonata_id) ||
        !sonataSetIds.has(resonator.recommended_sonata_id)
      ) {
        addError(
          file,
          `${id}: unknown 'recommended_sonata_id' ${JSON.stringify(resonator.recommended_sonata_id)}`,
        );
      }
    }
    if (
      resonator.recommended_secondary_sonata_id !== undefined &&
      resonator.recommended_secondary_sonata_id !== null
    ) {
      if (
        !isNonEmptyString(resonator.recommended_secondary_sonata_id) ||
        !sonataSetIds.has(resonator.recommended_secondary_sonata_id)
      ) {
        addError(
          file,
          `${id}: unknown 'recommended_secondary_sonata_id' ${JSON.stringify(resonator.recommended_secondary_sonata_id)}`,
        );
      } else if (resonator.recommended_secondary_sonata_id === resonator.recommended_sonata_id) {
        addError(
          file,
          `${id}: 'recommended_secondary_sonata_id' cannot equal 'recommended_sonata_id'`,
        );
      }
    }
    if (
      resonator.recommended_tertiary_sonata_id !== undefined &&
      resonator.recommended_tertiary_sonata_id !== null
    ) {
      if (
        !isNonEmptyString(resonator.recommended_tertiary_sonata_id) ||
        !sonataSetIds.has(resonator.recommended_tertiary_sonata_id)
      ) {
        addError(
          file,
          `${id}: unknown 'recommended_tertiary_sonata_id' ${JSON.stringify(resonator.recommended_tertiary_sonata_id)}`,
        );
      } else if (resonator.recommended_tertiary_sonata_id === resonator.recommended_sonata_id) {
        addError(
          file,
          `${id}: 'recommended_tertiary_sonata_id' cannot equal 'recommended_sonata_id'`,
        );
      } else if (
        resonator.recommended_tertiary_sonata_id === resonator.recommended_secondary_sonata_id
      ) {
        addError(
          file,
          `${id}: 'recommended_tertiary_sonata_id' cannot equal 'recommended_secondary_sonata_id'`,
        );
      }
    }
    if (
      resonator.recommended_sonata_pieces !== undefined &&
      resonator.recommended_sonata_pieces !== null &&
      !isIntInRange(resonator.recommended_sonata_pieces, 1, 5)
    ) {
      addError(
        file,
        `${id}: 'recommended_sonata_pieces' must be an integer in 1..=5 (got ${resonator.recommended_sonata_pieces})`,
      );
    }
    if (resonator.recommended_substats !== undefined) {
      if (!Array.isArray(resonator.recommended_substats)) {
        addError(file, `${id}: 'recommended_substats' must be an array when present`);
      } else {
        for (const sub of resonator.recommended_substats) {
          if (!VALID_SUBSTAT_KINDS.has(sub)) {
            addError(file, `${id}: invalid substat ${JSON.stringify(sub)} in recommended_substats`);
          }
        }
      }
    }
    if (
      resonator.outro_is_teamwide !== undefined &&
      typeof resonator.outro_is_teamwide !== "boolean"
    ) {
      addError(file, `${id}: 'outro_is_teamwide' must be a boolean when present`);
    }
    if (resonator.sequence_bonuses !== undefined) {
      if (!isPlainObject(resonator.sequence_bonuses)) {
        addError(file, `${id}: 'sequence_bonuses' must be an object when present`);
      } else {
        for (const [nodeKey, buffs] of Object.entries(resonator.sequence_bonuses)) {
          if (!/^[1-6]$/.test(nodeKey)) {
            addError(file, `${id}: sequence_bonuses key '${nodeKey}' must be an integer in 1..=6`);
            continue;
          }
          validateOptionalActiveBuffs(file, id, `sequence_bonuses.${nodeKey}`, buffs);
        }
      }
    }
    if (resonator.sequence_notes !== undefined) {
      if (!isPlainObject(resonator.sequence_notes)) {
        addError(file, `${id}: 'sequence_notes' must be an object when present`);
      } else {
        for (const [nodeKey, note] of Object.entries(resonator.sequence_notes)) {
          if (!/^[1-6]$/.test(nodeKey)) {
            addError(file, `${id}: sequence_notes key '${nodeKey}' must be an integer in 1..=6`);
          }
          if (!isNonEmptyString(note)) {
            addError(file, `${id}: sequence_notes.${nodeKey} must be a non-empty string`);
          }
        }
      }
    }
  }
  return seenIds;
}

function validateWeapons(weapons) {
  const file = "weapons.json";
  const seenIds = new Set();

  for (const [index, weapon] of weapons.entries()) {
    if (!isPlainObject(weapon)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }
    const id = validateUniqueId(file, seenIds, index, weapon.id) ?? `#${index}`;
    if (!isNonEmptyString(weapon.name)) {
      addError(file, `${id}: 'name' must be a non-empty string`);
    }
    if (!isNonEmptyString(weapon.weapon_type)) {
      addError(file, `${id}: 'weapon_type' must be a non-empty string`);
    }
    if (!isIntInRange(weapon.rarity, 1, 5)) {
      addError(file, `${id}: 'rarity' must be an integer in 1..=5 (got ${weapon.rarity})`);
    }

    if (!Array.isArray(weapon.ranks) || weapon.ranks.length !== 5) {
      addError(
        file,
        `${id}: 'ranks' must contain exactly 5 contiguous entries 1..=5 (got ${Array.isArray(weapon.ranks) ? weapon.ranks.length : typeof weapon.ranks})`,
      );
      continue;
    }

    for (let rankIdx = 0; rankIdx < 5; rankIdx += 1) {
      const expectedRank = rankIdx + 1;
      const entry = weapon.ranks[rankIdx];
      if (!isPlainObject(entry)) {
        addError(file, `${id}: ranks[${rankIdx}] must be an object`);
        continue;
      }
      if (entry.rank !== expectedRank) {
        addError(
          file,
          `${id}: ranks must be contiguous 1..=5 (expected rank ${expectedRank}, got ${entry.rank})`,
        );
      }
      const stats = entry.stats;
      if (!isPlainObject(stats)) {
        addError(file, `${id}: rank ${expectedRank} missing 'stats' object`);
        continue;
      }
      if (stats.id !== weapon.id) {
        addError(
          file,
          `${id}: rank ${expectedRank} stats.id '${stats.id}' does not match weapon id`,
        );
      }
      if (stats.name !== weapon.name) {
        addError(
          file,
          `${id}: rank ${expectedRank} stats.name '${stats.name}' does not match weapon name`,
        );
      }
      if (!isFiniteNumber(stats.base_atk) || stats.base_atk <= 0) {
        addError(file, `${id}: rank ${expectedRank} stats.base_atk must be finite and > 0`);
      }
      for (const field of ["atk_pct", "crit_rate", "crit_dmg", "energy_regen", "dmg_bonus"]) {
        if (!isFiniteNumber(stats[field]) || stats[field] < 0) {
          addError(file, `${id}: rank ${expectedRank} stats.${field} must be finite and >= 0`);
        }
      }
      for (const field of ["hp_pct", "def_pct"]) {
        if (stats[field] !== undefined && (!isFiniteNumber(stats[field]) || stats[field] < 0)) {
          addError(file, `${id}: rank ${expectedRank} stats.${field} must be finite and >= 0`);
        }
      }
    }
  }
}

function validateToaFloors(floors) {
  const file = "toa_floors.json";
  const seenIds = new Set();

  for (const [index, floor] of floors.entries()) {
    if (!isPlainObject(floor)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }
    const id = validateUniqueId(file, seenIds, index, floor.id) ?? `#${index}`;
    if (!isNonEmptyString(floor.cycle_id)) {
      addError(file, `${id}: 'cycle_id' must be a non-empty string`);
    }
    if (!isNonEmptyString(floor.tower)) {
      addError(file, `${id}: 'tower' must be a non-empty string`);
    }
    if (!isNonEmptyString(floor.boss_name)) {
      addError(file, `${id}: 'boss_name' must be a non-empty string`);
    }
    if (!Number.isInteger(floor.floor) || floor.floor < 1) {
      addError(file, `${id}: 'floor' must be an integer >= 1 (got ${floor.floor})`);
    }
    if (!isIntInRange(floor.enemy_level, 1, 120)) {
      addError(file, `${id}: 'enemy_level' must be in 1..=120 (got ${floor.enemy_level})`);
    }
    if (!isFiniteNumber(floor.total_hp) || floor.total_hp <= 0) {
      addError(file, `${id}: 'total_hp' must be finite and > 0 (got ${floor.total_hp})`);
    }
    if (
      !Number.isInteger(floor.three_star_time_limit_secs) ||
      floor.three_star_time_limit_secs <= 0
    ) {
      addError(
        file,
        `${id}: 'three_star_time_limit_secs' must be an integer > 0 (got ${floor.three_star_time_limit_secs})`,
      );
    }

    if (!isPlainObject(floor.resistances)) {
      addError(file, `${id}: 'resistances' must be an object`);
    } else {
      for (const [element, resistance] of Object.entries(floor.resistances)) {
        if (!VALID_ELEMENTS.has(element)) {
          addError(file, `${id}: invalid element '${element}' in resistances`);
        }
        if (!isFiniteNumber(resistance) || resistance < -1.0 || resistance > 1.0) {
          addError(
            file,
            `${id}: resistance for '${element}' must be finite and in -1.0..=1.0 (got ${resistance})`,
          );
        }
      }
    }

    if (
      floor.stage_buff_note !== undefined &&
      floor.stage_buff_note !== null &&
      !isNonEmptyString(floor.stage_buff_note)
    ) {
      addError(file, `${id}: 'stage_buff_note' must be a non-empty string when present`);
    }

    validateOptionalActiveBuffs(file, id, "stage_buffs", floor.stage_buffs);
  }
}

function validateEchoes(echoes, sonataSetIds) {
  const file = "echoes.json";
  const seenIds = new Set();

  for (const [index, echo] of echoes.entries()) {
    if (!isPlainObject(echo)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }
    const id = validateUniqueId(file, seenIds, index, echo.id) ?? `#${index}`;
    if (!isNonEmptyString(echo.name)) {
      addError(file, `${id}: 'name' must be a non-empty string`);
    }
    if (!VALID_ECHO_COSTS.has(echo.cost)) {
      addError(file, `${id}: 'cost' must be 1, 3, or 4 (got ${JSON.stringify(echo.cost)})`);
    }
    if (!Array.isArray(echo.sonata_set_ids) || echo.sonata_set_ids.length === 0) {
      addError(file, `${id}: 'sonata_set_ids' must be a non-empty array`);
    } else {
      const seenSonatas = new Set();
      for (const sonataId of echo.sonata_set_ids) {
        if (!isNonEmptyString(sonataId) || !sonataSetIds.has(sonataId)) {
          addError(file, `${id}: unknown sonata_set_id ${JSON.stringify(sonataId)}`);
        } else if (seenSonatas.has(sonataId)) {
          addError(file, `${id}: duplicate sonata_set_id '${sonataId}'`);
        } else {
          seenSonatas.add(sonataId);
        }
      }
    }
  }
}

function validateRotations(rotations, resonatorIds) {
  const file = "rotations.json";
  const seenIds = new Set();

  for (const [index, profile] of rotations.entries()) {
    if (!isPlainObject(profile)) {
      addError(file, `entry #${index} must be an object`);
      continue;
    }

    const rawId = profile.resonator_id;
    let id = `#${index}`;
    if (!isNonEmptyString(rawId)) {
      addError(file, `entry #${index}: 'resonator_id' must be a non-empty string`);
    } else {
      id = rawId;
      if (seenIds.has(rawId)) {
        addError(file, `entry #${index}: duplicate resonator_id '${rawId}'`);
      } else {
        seenIds.add(rawId);
      }
      if (!resonatorIds.has(rawId)) {
        addError(file, `${id}: unknown resonator_id not present in resonators.json`);
      }
    }

    if (!isFiniteNumber(profile.base_field_time_secs) || profile.base_field_time_secs <= 0) {
      addError(
        file,
        `${id}: 'base_field_time_secs' must be finite and > 0 (got ${profile.base_field_time_secs})`,
      );
    }
    if (
      !isFiniteNumber(profile.quickswap_field_time_secs) ||
      profile.quickswap_field_time_secs <= 0
    ) {
      addError(
        file,
        `${id}: 'quickswap_field_time_secs' must be finite and > 0 (got ${profile.quickswap_field_time_secs})`,
      );
    }
    if (
      profile.quickswap_mv_multiplier !== undefined &&
      (!isFiniteNumber(profile.quickswap_mv_multiplier) || profile.quickswap_mv_multiplier <= 0)
    ) {
      addError(
        file,
        `${id}: 'quickswap_mv_multiplier' must be finite and > 0 (got ${profile.quickswap_mv_multiplier})`,
      );
    }
    if (
      profile.er_requirement_base_pct !== undefined &&
      (!isFiniteNumber(profile.er_requirement_base_pct) || profile.er_requirement_base_pct < 100.0)
    ) {
      addError(
        file,
        `${id}: 'er_requirement_base_pct' must be finite and >= 100.0 (got ${profile.er_requirement_base_pct})`,
      );
    }
    validateOptionalActiveBuffs(file, id, "self_passives", profile.self_passives);

    if (!Array.isArray(profile.actions) || profile.actions.length === 0) {
      addError(file, `${id}: 'actions' must be a non-empty array`);
    } else {
      for (const [actionIdx, action] of profile.actions.entries()) {
        const prefix = `${id}.actions[${actionIdx}]`;
        if (!isPlainObject(action)) {
          addError(file, `${prefix} must be an object`);
          continue;
        }
        if (!isNonEmptyString(action.label)) {
          addError(file, `${prefix}: 'label' must be a non-empty string`);
        }
        if (!VALID_DAMAGE_KINDS.has(action.damage_kind)) {
          addError(file, `${prefix}: invalid 'damage_kind' ${JSON.stringify(action.damage_kind)}`);
        }
        if (!VALID_SCALING_STATS.has(action.scaling_stat)) {
          addError(
            file,
            `${prefix}: invalid 'scaling_stat' ${JSON.stringify(action.scaling_stat)}`,
          );
        }
        if (!isFiniteNumber(action.mv_lvl10) || action.mv_lvl10 < 0) {
          addError(file, `${prefix}: 'mv_lvl10' must be finite and >= 0 (got ${action.mv_lvl10})`);
        }
        if (action.forte_tree !== null && !isIntInRange(action.forte_tree, 0, 4)) {
          addError(
            file,
            `${prefix}: 'forte_tree' must be null or an integer in 0..=4 (got ${JSON.stringify(action.forte_tree)})`,
          );
        }
        if (action.hits !== undefined && (!Number.isInteger(action.hits) || action.hits < 1)) {
          addError(file, `${prefix}: 'hits' must be an integer >= 1 (got ${action.hits})`);
        }
        validateOptionalActiveBuffs(file, prefix, "self_buffs", action.self_buffs);
      }
    }
  }

  for (const resonatorId of resonatorIds) {
    if (!seenIds.has(resonatorId)) {
      addError(file, `missing canonical rotation profile for resonator '${resonatorId}'`);
    }
  }
}

const sonataSets = readJsonArray("sonata_sets.json");
const resonators = readJsonArray("resonators.json");
const weapons = readJsonArray("weapons.json");
const toaFloors = readJsonArray("toa_floors.json");
const echoes = readJsonArray("echoes.json");
const rotations = readJsonArray("rotations.json");

const sonataSetIds = sonataSets ? validateSonataSets(sonataSets) : new Set();
const resonatorIds = resonators ? validateResonators(resonators, sonataSetIds) : new Set();
if (weapons) validateWeapons(weapons);
if (toaFloors) validateToaFloors(toaFloors);
if (echoes) validateEchoes(echoes, sonataSetIds);
if (rotations) validateRotations(rotations, resonatorIds);

if (errors.length > 0) {
  console.error(`Static data validation FAILED (${errors.length} error(s)) in ${dataDir}:`);
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log(
  `Static data OK (${dataDir}): ${sonataSets.length} sonata sets, ${resonators.length} resonators, ${weapons.length} weapons, ${toaFloors.length} ToA floors, ${echoes.length} echoes, ${rotations.length} rotation profiles.`,
);
