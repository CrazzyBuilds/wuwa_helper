#!/usr/bin/env node
/**
 * WuWa Helper — Offline/Online Catalog Audit & Community JSON Sync Tool.
 * Zero external dependencies — pure Node ESM.
 *
 * Modes:
 *   node scripts/sync_catalog.mjs --audit [--data-dir data/v1]
 *   node scripts/sync_catalog.mjs --import-json <dump.json> [--write] [--data-dir data/v1]
 */

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const VALID_ELEMENTS = new Set(["Glacio", "Fusion", "Electro", "Aero", "Spectro", "Havoc"]);
const VALID_WEAPON_TYPES = new Set(["Broadblade", "Sword", "Pistols", "Gauntlets", "Rectifier"]);
const VALID_ECHO_COSTS = new Set([1, 3, 4]);

const ELEMENT_ALIASES = new Map([
  ["glacio", "Glacio"],
  ["ice", "Glacio"],
  ["fusion", "Fusion"],
  ["fire", "Fusion"],
  ["electro", "Electro"],
  ["thunder", "Electro"],
  ["aero", "Aero"],
  ["wind", "Aero"],
  ["spectro", "Spectro"],
  ["light", "Spectro"],
  ["havoc", "Havoc"],
  ["dark", "Havoc"],
]);

const WEAPON_TYPE_ALIASES = new Map([
  ["broadblade", "Broadblade"],
  ["sword", "Sword"],
  ["pistols", "Pistols"],
  ["pistol", "Pistols"],
  ["gauntlets", "Gauntlets"],
  ["gauntlet", "Gauntlets"],
  ["rectifier", "Rectifier"],
]);

const scriptDir = dirname(fileURLToPath(import.meta.url));
const defaultDataDir = resolve(scriptDir, "../data/v1");

function printUsage() {
  console.log(`Usage:
  node scripts/sync_catalog.mjs --audit [--data-dir <dir>]
  node scripts/sync_catalog.mjs --import-json <path> [--write] [--data-dir <dir>]

Options:
  --audit               Run offline catalog integrity & completeness report (exits 0 when healthy).
  --import-json <path>  Ingest a community catalog JSON dump (Encore.moe / Hakush.in / normalized).
                        Dry-run diff by default; pass --write to merge non-destructively.
  --write               Persist merged changes when used with --import-json.
  --data-dir <dir>      Target dataset directory (default: data/v1).
  --help, -h            Show this help message.`);
}

function parseArgs(argv) {
  const opts = {
    audit: false,
    importJsonPath: null,
    write: false,
    dataDir: defaultDataDir,
    help: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--audit") {
      opts.audit = true;
    } else if (arg === "--write") {
      opts.write = true;
    } else if (arg === "--help" || arg === "-h") {
      opts.help = true;
    } else if (arg === "--import-json") {
      opts.importJsonPath = argv[++i] ?? null;
    } else if (arg === "--data-dir") {
      const next = argv[++i];
      if (next) opts.dataDir = resolve(next);
    } else {
      console.error(`Unknown argument: ${arg}`);
      process.exit(1);
    }
  }
  return opts;
}

function toSnakeId(raw) {
  if (typeof raw !== "string") return "";
  return raw
    .normalize("NFKD")
    .replace(/\p{Diacritic}/gu, "")
    .replace(/['’]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "");
}

function normalizeElement(raw) {
  if (raw === null || raw === undefined) return null;
  if (typeof raw === "number") {
    // Common Hakush.in / Encore numeric element IDs (1..6)
    const numericMap = {
      1: "Glacio",
      2: "Fusion",
      3: "Electro",
      4: "Aero",
      5: "Spectro",
      6: "Havoc",
    };
    return numericMap[raw] ?? null;
  }
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (VALID_ELEMENTS.has(trimmed)) return trimmed;
  return ELEMENT_ALIASES.get(trimmed.toLowerCase()) ?? null;
}

function normalizeWeaponType(raw) {
  if (raw === null || raw === undefined) return null;
  if (typeof raw === "number") {
    const numericMap = {
      1: "Broadblade",
      2: "Sword",
      3: "Pistols",
      4: "Gauntlets",
      5: "Rectifier",
    };
    return numericMap[raw] ?? null;
  }
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (VALID_WEAPON_TYPES.has(trimmed)) return trimmed;
  return WEAPON_TYPE_ALIASES.get(trimmed.toLowerCase()) ?? null;
}

function readJson(filePath) {
  return JSON.parse(readFileSync(filePath, "utf8"));
}

function loadDataset(dataDir) {
  return {
    sonataSets: readJson(resolve(dataDir, "sonata_sets.json")),
    resonators: readJson(resolve(dataDir, "resonators.json")),
    weapons: readJson(resolve(dataDir, "weapons.json")),
    echoes: readJson(resolve(dataDir, "echoes.json")),
    rotations: readJson(resolve(dataDir, "rotations.json")),
    toaFloors: readJson(resolve(dataDir, "toa_floors.json")),
  };
}

function isOnePieceSonata(set) {
  return (
    (typeof set.one_piece_effect === "string" && set.one_piece_effect.trim().length > 0) ||
    (typeof set.two_piece_effect === "string" && set.two_piece_effect.startsWith("1-Piece Set")) ||
    (typeof set.five_piece_effect === "string" && set.five_piece_effect.startsWith("1-Piece Set"))
  );
}

function isThreePieceSonata(set) {
  return (
    (typeof set.two_piece_effect === "string" && set.two_piece_effect.startsWith("3-Piece Set")) ||
    (typeof set.five_piece_effect === "string" && set.five_piece_effect.startsWith("3-Piece Set"))
  );
}

function runAudit(dataDir) {
  const ds = loadDataset(dataDir);
  const errors = [];
  const warnings = [];

  const sonataById = new Map();
  let onePieceCount = 0;
  let threePieceCount = 0;
  let fivePieceCount = 0;

  for (const s of ds.sonataSets) {
    if (sonataById.has(s.id)) {
      errors.push(`[sonata_sets.json] Duplicate Sonata ID '${s.id}'`);
    } else {
      sonataById.set(s.id, s);
    }
    if (isOnePieceSonata(s)) {
      onePieceCount += 1;
    } else if (isThreePieceSonata(s)) {
      threePieceCount += 1;
    } else {
      fivePieceCount += 1;
    }
  }

  // Echo coverage per Sonata set
  const echoesBySonata = new Map();
  for (const id of sonataById.keys()) {
    echoesBySonata.set(id, { total: 0, 4: 0, 3: 0, 1: 0 });
  }

  const seenEchoIds = new Set();
  for (const echo of ds.echoes) {
    if (seenEchoIds.has(echo.id)) {
      errors.push(`[echoes.json] Duplicate Echo ID '${echo.id}'`);
    }
    seenEchoIds.add(echo.id);

    if (!VALID_ECHO_COSTS.has(echo.cost)) {
      errors.push(`[echoes.json] Echo '${echo.id}' has invalid cost ${echo.cost}`);
    }
    if (!Array.isArray(echo.sonata_set_ids) || echo.sonata_set_ids.length === 0) {
      errors.push(`[echoes.json] Echo '${echo.id}' has empty sonata_set_ids`);
      continue;
    }
    for (const sid of echo.sonata_set_ids) {
      if (!sonataById.has(sid)) {
        errors.push(`[echoes.json] Echo '${echo.id}' references unknown Sonata '${sid}'`);
      } else {
        const stats = echoesBySonata.get(sid);
        stats.total += 1;
        if (stats[echo.cost] !== undefined) stats[echo.cost] += 1;
      }
    }
  }

  for (const [sid, stats] of echoesBySonata.entries()) {
    const set = sonataById.get(sid);
    if (stats.total === 0) {
      errors.push(`[sonata_sets.json] Sonata '${sid}' (${set.name}) has 0 Echoes in echoes.json`);
    } else if (!isOnePieceSonata(set)) {
      for (const cost of [4, 3, 1]) {
        if (stats[cost] === 0) {
          errors.push(
            `[echoes.json] Multi-piece Sonata '${sid}' (${set.name}) is missing Cost-${cost} Echoes`,
          );
        }
      }
    }
  }

  // Weapons by type
  const seenWeaponIds = new Set();
  const weaponTypesAvailable = new Set();
  for (const w of ds.weapons) {
    if (seenWeaponIds.has(w.id)) {
      errors.push(`[weapons.json] Duplicate Weapon ID '${w.id}'`);
    }
    seenWeaponIds.add(w.id);
    if (VALID_WEAPON_TYPES.has(w.weapon_type)) {
      weaponTypesAvailable.add(w.weapon_type);
    } else {
      errors.push(`[weapons.json] Weapon '${w.id}' has invalid weapon_type '${w.weapon_type}'`);
    }
    if (!Array.isArray(w.ranks) || w.ranks.length !== 5) {
      errors.push(`[weapons.json] Weapon '${w.id}' does not define 5 ranks`);
    }
  }

  // Rotations lookup
  const rotationByResonatorId = new Map();
  for (const rot of ds.rotations) {
    if (rotationByResonatorId.has(rot.resonator_id)) {
      errors.push(`[rotations.json] Duplicate rotation profile '${rot.resonator_id}'`);
    }
    rotationByResonatorId.set(rot.resonator_id, rot);
  }

  // Resonators cross-references & mixed-set completeness
  const resonatorIds = new Set();
  for (const res of ds.resonators) {
    if (resonatorIds.has(res.id)) {
      errors.push(`[resonators.json] Duplicate Resonator ID '${res.id}'`);
    }
    resonatorIds.add(res.id);

    if (!rotationByResonatorId.has(res.id)) {
      errors.push(`[rotations.json] Missing canonical rotation profile for resonator '${res.id}'`);
    }
    if (!weaponTypesAvailable.has(res.weapon_type)) {
      errors.push(
        `[resonators.json] Resonator '${res.id}' uses weapon_type '${res.weapon_type}' with no matching weapon`,
      );
    }

    const primaryId = res.recommended_sonata_id;
    const secondaryId = res.recommended_secondary_sonata_id ?? null;
    const tertiaryId = res.recommended_tertiary_sonata_id ?? null;
    const pieces = res.recommended_sonata_pieces ?? 5;

    if (!primaryId || !sonataById.has(primaryId)) {
      errors.push(
        `[resonators.json] Resonator '${res.id}' has missing/unknown recommended_sonata_id '${primaryId}'`,
      );
      continue;
    }

    const primarySet = sonataById.get(primaryId);
    if (isOnePieceSonata(primarySet)) {
      if (pieces !== 1) {
        errors.push(
          `[resonators.json] Resonator '${res.id}' uses 1-piece Sonata '${primaryId}' but recommended_sonata_pieces is ${pieces} (expected 1)`,
        );
      }
      if (!secondaryId || !sonataById.has(secondaryId)) {
        errors.push(
          `[resonators.json] Resonator '${res.id}' uses 1-piece Sonata '${primaryId}' without a valid recommended_secondary_sonata_id`,
        );
      }
      if (!tertiaryId || !sonataById.has(tertiaryId)) {
        errors.push(
          `[resonators.json] Resonator '${res.id}' uses 1-piece Sonata '${primaryId}' without a valid recommended_tertiary_sonata_id`,
        );
      }
    } else if (isThreePieceSonata(primarySet)) {
      if (pieces !== 3) {
        errors.push(
          `[resonators.json] Resonator '${res.id}' uses 3-piece Sonata '${primaryId}' but recommended_sonata_pieces is ${pieces} (expected 3)`,
        );
      }
      if (!secondaryId || !sonataById.has(secondaryId)) {
        errors.push(
          `[resonators.json] Resonator '${res.id}' uses 3-piece Sonata '${primaryId}' without a valid recommended_secondary_sonata_id`,
        );
      }
    }

    const setTriple = [primaryId, secondaryId, tertiaryId].filter(Boolean);
    if (new Set(setTriple).size !== setTriple.length) {
      errors.push(
        `[resonators.json] Resonator '${res.id}' has duplicate Sonata IDs across primary/secondary/tertiary`,
      );
    }
  }

  for (const rotId of rotationByResonatorId.keys()) {
    if (!resonatorIds.has(rotId)) {
      errors.push(`[rotations.json] Orphan rotation profile '${rotId}' not in resonators.json`);
    }
  }

  // ToA floors check
  const seenFloorIds = new Set();
  for (const floor of ds.toaFloors) {
    if (seenFloorIds.has(floor.id)) {
      errors.push(`[toa_floors.json] Duplicate ToA floor ID '${floor.id}'`);
    }
    seenFloorIds.add(floor.id);
    for (const el of Object.keys(floor.resistances ?? {})) {
      if (!VALID_ELEMENTS.has(el)) {
        errors.push(`[toa_floors.json] Floor '${floor.id}' has invalid resistance element '${el}'`);
      }
    }
  }

  console.log(`=== WuWa Helper Catalog Audit (${dataDir}) ===`);
  console.log(
    `  Sonata Sets : ${ds.sonataSets.length} (${fivePieceCount}× 5p, ${threePieceCount}× 3p, ${onePieceCount}× 1p)`,
  );
  console.log(`  Resonators  : ${ds.resonators.length}`);
  console.log(`  Weapons     : ${ds.weapons.length}`);
  console.log(`  Echoes      : ${ds.echoes.length}`);
  console.log(`  Rotations   : ${ds.rotations.length}`);
  console.log(`  ToA Floors  : ${ds.toaFloors.length}`);

  if (warnings.length > 0) {
    console.log(`\nWarnings (${warnings.length}):`);
    for (const w of warnings) console.log(`  ! ${w}`);
  }

  if (errors.length > 0) {
    console.error(`\nCatalog audit FAILED with ${errors.length} error(s):`);
    for (const e of errors) console.error(`  - ${e}`);
    process.exit(1);
  }

  console.log(
    "\nCatalog audit PASSED — all cross-references and Sonata/Echo invariants are healthy.",
  );
}

function asEntryList(raw) {
  if (!raw) return [];
  if (Array.isArray(raw)) return raw;
  if (typeof raw === "object") {
    return Object.entries(raw).map(([key, value]) =>
      typeof value === "object" && value !== null
        ? { _key: key, ...value }
        : { _key: key, name: String(value) },
    );
  }
  return [];
}

function pickList(dump, keys) {
  for (const key of keys) {
    if (dump[key] !== undefined && dump[key] !== null) {
      return asEntryList(dump[key]);
    }
  }
  return [];
}

function normalizeSonataInput(entry) {
  const name = (entry.name ?? entry.Name ?? entry.title ?? "").toString().trim();
  const id = toSnakeId(entry.id ?? entry.Id ?? name ?? entry._key ?? "");
  if (!id || !name) return null;

  const onePiece =
    entry.one_piece_effect ?? entry.onePieceEffect ?? entry.effect1 ?? entry.set1 ?? null;
  const twoPiece =
    entry.two_piece_effect ??
    entry.twoPieceEffect ??
    entry.effect2 ??
    entry.set2 ??
    (onePiece ? "1-Piece Set (no 2-piece bonus)." : null);
  const fivePiece =
    entry.five_piece_effect ??
    entry.fivePieceEffect ??
    entry.effect5 ??
    entry.effect3 ??
    entry.set5 ??
    entry.set3 ??
    onePiece ??
    null;
  const elementBonus = normalizeElement(
    entry.element_bonus ?? entry.elementBonus ?? entry.element ?? null,
  );

  if (!twoPiece || !fivePiece) return null;
  const result = {
    id,
    name,
    ...(onePiece ? { one_piece_effect: String(onePiece).trim() } : {}),
    two_piece_effect: String(twoPiece).trim(),
    five_piece_effect: String(fivePiece).trim(),
    element_bonus: elementBonus,
  };
  return result;
}

function normalizeEchoInput(entry, knownSonataIds, sonataIdByName) {
  const name = (entry.name ?? entry.Name ?? entry.title ?? "").toString().trim();
  const id = toSnakeId(entry.id ?? entry.Id ?? name ?? entry._key ?? "");
  const cost = Number(entry.cost ?? entry.Cost ?? entry.intensity ?? 0);
  if (!id || !name || !VALID_ECHO_COSTS.has(cost)) return null;

  const rawSets =
    entry.sonata_set_ids ??
    entry.sonata_sets ??
    entry.sonataSets ??
    entry.fetter_ids ??
    entry.fetters ??
    entry.groups ??
    [];
  const setList = Array.isArray(rawSets) ? rawSets : Object.values(rawSets);
  const resolved = [];
  for (const item of setList) {
    const rawLabel =
      typeof item === "string" ? item : (item?.id ?? item?.name ?? item?.Name ?? "").toString();
    const snake = toSnakeId(rawLabel);
    const matched = knownSonataIds.has(snake)
      ? snake
      : (sonataIdByName.get(rawLabel.trim().toLowerCase()) ?? null);
    if (matched && !resolved.includes(matched)) {
      resolved.push(matched);
    }
  }
  if (resolved.length === 0) return null;

  return {
    id,
    name,
    cost,
    sonata_set_ids: resolved,
  };
}

function normalizeWeaponInput(entry) {
  const name = (entry.name ?? entry.Name ?? "").toString().trim();
  const id = toSnakeId(entry.id ?? entry.Id ?? name ?? entry._key ?? "");
  const weaponType = normalizeWeaponType(
    entry.weapon_type ?? entry.weaponType ?? entry.type ?? entry.Type,
  );
  const rarity = Number(entry.rarity ?? entry.Rarity ?? entry.rank ?? 0);
  if (!id || !name || !weaponType || !Number.isInteger(rarity) || rarity < 1 || rarity > 5) {
    return null;
  }
  if (!Array.isArray(entry.ranks) || entry.ranks.length !== 5) {
    return null;
  }
  return {
    id,
    name,
    weapon_type: weaponType,
    rarity,
    ranks: entry.ranks.map((r, idx) => ({
      rank: idx + 1,
      stats: {
        id,
        name,
        base_atk: Number(r.stats?.base_atk ?? 400),
        atk_pct: Number(r.stats?.atk_pct ?? 0),
        hp_pct: Number(r.stats?.hp_pct ?? 0),
        def_pct: Number(r.stats?.def_pct ?? 0),
        crit_rate: Number(r.stats?.crit_rate ?? 0),
        crit_dmg: Number(r.stats?.crit_dmg ?? 0),
        energy_regen: Number(r.stats?.energy_regen ?? 0),
        dmg_bonus: Number(r.stats?.dmg_bonus ?? 0),
      },
    })),
  };
}

function normalizeResonatorInput(entry, knownSonataIds) {
  const name = (entry.name ?? entry.Name ?? "").toString().trim();
  const id = toSnakeId(entry.id ?? entry.Id ?? name ?? entry._key ?? "");
  const element = normalizeElement(entry.element ?? entry.Element);
  const weaponType = normalizeWeaponType(
    entry.weapon_type ?? entry.weaponType ?? entry.weapon ?? entry.Weapon,
  );
  const rarity = Number(entry.rarity ?? entry.Rarity ?? entry.rank ?? 5);
  if (
    !id ||
    !name ||
    !element ||
    !weaponType ||
    !Number.isInteger(rarity) ||
    rarity < 1 ||
    rarity > 5
  ) {
    return null;
  }

  const base = entry.base_stats_lvl90 ?? entry.stats ?? {};
  const defaultSonataByEl = {
    Spectro: "celestial_light",
    Glacio: "freezing_frost",
    Fusion: "molten_rift",
    Electro: "void_thunder",
    Aero: "sierra_gale",
    Havoc: "sun_sinking_eclipse",
  };
  const recSonata =
    entry.recommended_sonata_id && knownSonataIds.has(entry.recommended_sonata_id)
      ? entry.recommended_sonata_id
      : defaultSonataByEl[element];

  return {
    id,
    name,
    element,
    rarity,
    weapon_type: weaponType,
    base_stats_lvl90: {
      id,
      name,
      element,
      level: 90,
      base_atk: Number(base.base_atk ?? base.atk ?? 400),
      base_hp: Number(base.base_hp ?? base.hp ?? 10500),
      base_def: Number(base.base_def ?? base.def ?? 1150),
      base_crit_rate: Number(base.base_crit_rate ?? 0.05),
      base_crit_dmg: Number(base.base_crit_dmg ?? 1.5),
      base_energy_regen: Number(base.base_energy_regen ?? 1),
    },
    skill_multipliers:
      entry.skill_multipliers && typeof entry.skill_multipliers === "object"
        ? entry.skill_multipliers
        : { basic_attack: 1.0 },
    scaling_stat: entry.scaling_stat ?? "Atk",
    primary_damage_kind: entry.primary_damage_kind ?? "Skill",
    role: entry.role ?? "Main DPS",
    recommended_er_pct: Number(entry.recommended_er_pct ?? 120),
    recommended_layout: entry.recommended_layout ?? "4-3-3-1-1",
    recommended_sonata_id: recSonata,
    recommended_sonata_pieces: Number(entry.recommended_sonata_pieces ?? 5),
    recommended_substats: Array.isArray(entry.recommended_substats)
      ? entry.recommended_substats
      : ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
    outro_is_teamwide: Boolean(entry.outro_is_teamwide ?? false),
  };
}

function runImportJson(dataDir, importPath, write) {
  const dump = readJson(resolve(importPath));
  const ds = loadDataset(dataDir);

  const summary = {
    sonataAdded: [],
    echoAdded: [],
    echoUpdated: [],
    weaponAdded: [],
    resonatorAdded: [],
    skippedExisting: {
      sonata: 0,
      echo: 0,
      weapon: 0,
      resonator: 0,
    },
  };

  // 1. Merge Sonata sets (never overwrite existing curated Sonata entries)
  const existingSonataIds = new Set(ds.sonataSets.map((s) => s.id));
  const sonataIdByName = new Map(ds.sonataSets.map((s) => [s.name.toLowerCase(), s.id]));
  const rawSonatas = pickList(dump, [
    "sonata_sets",
    "sonataSets",
    "fetters",
    "echoSets",
    "echo_sets",
  ]);
  for (const raw of rawSonatas) {
    const normalized = normalizeSonataInput(raw);
    if (!normalized) continue;
    if (existingSonataIds.has(normalized.id)) {
      summary.skippedExisting.sonata += 1;
      continue;
    }
    ds.sonataSets.push(normalized);
    existingSonataIds.add(normalized.id);
    sonataIdByName.set(normalized.name.toLowerCase(), normalized.id);
    summary.sonataAdded.push(normalized.id);
  }

  // 2. Merge Echoes (add new echoes; for existing echoes, append newly discovered valid sonata_set_ids only)
  const echoById = new Map(ds.echoes.map((e) => [e.id, e]));
  const rawEchoes = pickList(dump, ["echoes", "phantoms", "monsters"]);
  for (const raw of rawEchoes) {
    const normalized = normalizeEchoInput(raw, existingSonataIds, sonataIdByName);
    if (!normalized) continue;
    const existing = echoById.get(normalized.id);
    if (!existing) {
      ds.echoes.push(normalized);
      echoById.set(normalized.id, normalized);
      summary.echoAdded.push(normalized.id);
    } else {
      const addedSets = normalized.sonata_set_ids.filter(
        (sid) => !existing.sonata_set_ids.includes(sid),
      );
      if (addedSets.length > 0) {
        existing.sonata_set_ids.push(...addedSets);
        summary.echoUpdated.push(`${existing.id} (+${addedSets.join(", ")})`);
      } else {
        summary.skippedExisting.echo += 1;
      }
    }
  }

  // 3. Merge Weapons (never overwrite existing curated weapon entries)
  const existingWeaponIds = new Set(ds.weapons.map((w) => w.id));
  const rawWeapons = pickList(dump, ["weapons", "weapon"]);
  for (const raw of rawWeapons) {
    const normalized = normalizeWeaponInput(raw);
    if (!normalized) continue;
    if (existingWeaponIds.has(normalized.id)) {
      summary.skippedExisting.weapon += 1;
      continue;
    }
    ds.weapons.push(normalized);
    existingWeaponIds.add(normalized.id);
    summary.weaponAdded.push(normalized.id);
  }

  // 4. Merge Resonators (never overwrite existing curated resonators or rotations.json)
  const existingResonatorIds = new Set(ds.resonators.map((r) => r.id));
  const rawResonators = pickList(dump, ["resonators", "characters", "avatars"]);
  for (const raw of rawResonators) {
    const normalized = normalizeResonatorInput(raw, existingSonataIds);
    if (!normalized) continue;
    if (existingResonatorIds.has(normalized.id)) {
      summary.skippedExisting.resonator += 1;
      continue;
    }
    ds.resonators.push(normalized);
    existingResonatorIds.add(normalized.id);
    summary.resonatorAdded.push(normalized.id);
  }

  const modeLabel = write ? "WRITE" : "DRY-RUN";
  console.log(`=== WuWa Helper Catalog Sync [${modeLabel}] (${resolve(importPath)}) ===`);
  console.log(
    `  Sonata sets : +${summary.sonataAdded.length} added (${summary.skippedExisting.sonata} existing preserved)`,
  );
  if (summary.sonataAdded.length > 0) console.log(`    added: ${summary.sonataAdded.join(", ")}`);
  console.log(
    `  Echoes      : +${summary.echoAdded.length} added, ~${summary.echoUpdated.length} updated (${summary.skippedExisting.echo} unchanged)`,
  );
  if (summary.echoAdded.length > 0) console.log(`    added: ${summary.echoAdded.join(", ")}`);
  if (summary.echoUpdated.length > 0) console.log(`    updated: ${summary.echoUpdated.join("; ")}`);
  console.log(
    `  Weapons     : +${summary.weaponAdded.length} added (${summary.skippedExisting.weapon} existing preserved)`,
  );
  if (summary.weaponAdded.length > 0) console.log(`    added: ${summary.weaponAdded.join(", ")}`);
  console.log(
    `  Resonators  : +${summary.resonatorAdded.length} added (${summary.skippedExisting.resonator} existing preserved)`,
  );
  if (summary.resonatorAdded.length > 0) {
    console.log(`    added: ${summary.resonatorAdded.join(", ")}`);
    console.log(
      "    NOTE: New resonators require canonical rotation profiles in rotations.json before validation passes.",
    );
  }

  if (write) {
    if (summary.sonataAdded.length > 0) {
      writeFileSync(
        resolve(dataDir, "sonata_sets.json"),
        `${JSON.stringify(ds.sonataSets, null, 2)}\n`,
        "utf8",
      );
    }
    if (summary.echoAdded.length > 0 || summary.echoUpdated.length > 0) {
      writeFileSync(
        resolve(dataDir, "echoes.json"),
        `${JSON.stringify(ds.echoes, null, 2)}\n`,
        "utf8",
      );
    }
    if (summary.weaponAdded.length > 0) {
      writeFileSync(
        resolve(dataDir, "weapons.json"),
        `${JSON.stringify(ds.weapons, null, 2)}\n`,
        "utf8",
      );
    }
    if (summary.resonatorAdded.length > 0) {
      writeFileSync(
        resolve(dataDir, "resonators.json"),
        `${JSON.stringify(ds.resonators, null, 2)}\n`,
        "utf8",
      );
    }
    console.log(
      `\nChanges written to ${dataDir} (curated rotations.json and existing builds untouched).`,
    );
  } else {
    console.log("\nDry-run complete — no files modified. Re-run with --write to apply.");
  }
}

const opts = parseArgs(process.argv.slice(2));
if (opts.help || (!opts.audit && !opts.importJsonPath)) {
  printUsage();
  process.exit(opts.help ? 0 : 1);
}

if (opts.audit) {
  runAudit(opts.dataDir);
}

if (opts.importJsonPath) {
  runImportJson(opts.dataDir, opts.importJsonPath, opts.write);
}
