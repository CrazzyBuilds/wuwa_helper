import type {
  ActiveBuffs,
  DamageKind,
  Echo,
  EchoCost,
  Element,
  MainStatKind,
  ResonatorDefinition,
  RotationStep,
  ScalingStat,
  SonataSetDefinition,
  StaticCatalogResponse,
  SubstatKind,
  SubstatRoll,
  WeaponDefinition,
  WeaponStats,
} from "./ipc";

export const ALL_ELEMENTS: ReadonlyArray<Element> = [
  "Spectro",
  "Havoc",
  "Glacio",
  "Fusion",
  "Electro",
  "Aero",
];

export const ALL_SUBSTATS: ReadonlyArray<SubstatKind> = [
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
];

export const DEFAULT_DESIRED_SUBSTATS: ReadonlyArray<SubstatKind> = [
  "CritRate",
  "CritDmg",
  "AtkPct",
  "EnergyRegen",
];

export interface MainStatOption {
  value: string;
  label: string;
  kind: MainStatKind;
  defaultPct: number;
}

export const MAIN_STAT_OPTIONS: ReadonlyArray<MainStatOption> = [
  { value: "CritRate", label: "Crit Rate %", kind: "CritRate", defaultPct: 22.0 },
  { value: "CritDmg", label: "Crit DMG %", kind: "CritDmg", defaultPct: 44.0 },
  { value: "AtkPct", label: "ATK %", kind: "AtkPct", defaultPct: 18.0 },
  { value: "HpPct", label: "HP %", kind: "HpPct", defaultPct: 22.8 },
  { value: "DefPct", label: "DEF %", kind: "DefPct", defaultPct: 18.0 },
  { value: "HealingBonus", label: "Healing Bonus %", kind: "HealingBonus", defaultPct: 26.4 },
  { value: "EnergyRegen", label: "Energy Regen %", kind: "EnergyRegen", defaultPct: 32.0 },
  {
    value: "ElementalDmg:Spectro",
    label: "Spectro DMG %",
    kind: { ElementalDmg: "Spectro" },
    defaultPct: 30.0,
  },
  {
    value: "ElementalDmg:Havoc",
    label: "Havoc DMG %",
    kind: { ElementalDmg: "Havoc" },
    defaultPct: 30.0,
  },
  {
    value: "ElementalDmg:Glacio",
    label: "Glacio DMG %",
    kind: { ElementalDmg: "Glacio" },
    defaultPct: 30.0,
  },
  {
    value: "ElementalDmg:Fusion",
    label: "Fusion DMG %",
    kind: { ElementalDmg: "Fusion" },
    defaultPct: 30.0,
  },
  {
    value: "ElementalDmg:Electro",
    label: "Electro DMG %",
    kind: { ElementalDmg: "Electro" },
    defaultPct: 30.0,
  },
  {
    value: "ElementalDmg:Aero",
    label: "Aero DMG %",
    kind: { ElementalDmg: "Aero" },
    defaultPct: 30.0,
  },
];

export const LEGAL_MAIN_STAT_KEYS_BY_COST: Record<EchoCost, readonly string[]> = {
  Cost1: ["AtkPct", "HpPct", "DefPct"],
  Cost3: [
    "AtkPct",
    "HpPct",
    "DefPct",
    "EnergyRegen",
    "ElementalDmg:Spectro",
    "ElementalDmg:Havoc",
    "ElementalDmg:Glacio",
    "ElementalDmg:Fusion",
    "ElementalDmg:Electro",
    "ElementalDmg:Aero",
  ],
  Cost4: ["CritRate", "CritDmg", "HealingBonus", "AtkPct", "HpPct", "DefPct"],
};

const DEFAULT_MAIN_STAT_PCT_BY_COST: Record<EchoCost, Readonly<Record<string, number>>> = {
  Cost1: {
    AtkPct: 18.0,
    HpPct: 22.8,
    DefPct: 18.0,
  },
  Cost3: {
    AtkPct: 30.0,
    HpPct: 30.0,
    DefPct: 38.0,
    EnergyRegen: 32.0,
    "ElementalDmg:Spectro": 30.0,
    "ElementalDmg:Havoc": 30.0,
    "ElementalDmg:Glacio": 30.0,
    "ElementalDmg:Fusion": 30.0,
    "ElementalDmg:Electro": 30.0,
    "ElementalDmg:Aero": 30.0,
  },
  Cost4: {
    CritRate: 22.0,
    CritDmg: 44.0,
    HealingBonus: 26.4,
    AtkPct: 33.0,
    HpPct: 33.0,
    DefPct: 41.8,
  },
};

export function getLegalMainStatOptionsForCost(cost: EchoCost): MainStatOption[] {
  const allowed = new Set(LEGAL_MAIN_STAT_KEYS_BY_COST[cost]);
  return MAIN_STAT_OPTIONS.filter((opt) => allowed.has(opt.value));
}

export function isMainStatLegalForCost(cost: EchoCost, mainStatKey: string): boolean {
  return LEGAL_MAIN_STAT_KEYS_BY_COST[cost].includes(mainStatKey);
}

export function getDefaultMainStatPct(cost: EchoCost, mainStatKey: string): number | undefined {
  const byCost = DEFAULT_MAIN_STAT_PCT_BY_COST[cost][mainStatKey];
  if (typeof byCost === "number") {
    return byCost;
  }
  return MAIN_STAT_OPTIONS.find((opt) => opt.value === mainStatKey)?.defaultPct;
}

export function normalizeEchoCost(cost: EchoCost | number): EchoCost {
  if (cost === 4 || cost === "Cost4") {
    return "Cost4";
  }
  if (cost === 3 || cost === "Cost3") {
    return "Cost3";
  }
  return "Cost1";
}

export const SUBSTAT_LABELS: Record<SubstatKind, string> = {
  CritRate: "Crit Rate",
  CritDmg: "Crit DMG",
  AtkPct: "ATK%",
  HpPct: "HP%",
  DefPct: "DEF%",
  FlatAtk: "Flat ATK",
  FlatHp: "Flat HP",
  FlatDef: "Flat DEF",
  EnergyRegen: "Energy Regen",
  BasicDmgPct: "Basic DMG%",
  HeavyDmgPct: "Heavy DMG%",
  SkillDmgPct: "Skill DMG%",
  LiberationDmgPct: "Liberation DMG%",
};

export const SUBSTAT_ROLL_OPTIONS: Record<SubstatKind, readonly string[]> = {
  CritRate: ["6.3", "6.9", "7.5", "8.1", "8.7", "9.3", "9.9", "10.5"],
  CritDmg: ["12.6", "13.8", "15.0", "16.2", "17.4", "18.6", "19.8", "21.0"],
  AtkPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
  HpPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
  DefPct: ["8.1", "9.0", "10.0", "10.9", "11.8", "12.8", "13.8", "14.7"],
  FlatAtk: ["30", "40", "50", "60"],
  FlatHp: ["320", "360", "390", "430", "470", "510", "540", "580"],
  FlatDef: ["40", "50", "60", "70"],
  EnergyRegen: ["6.8", "7.6", "8.4", "9.2", "10.0", "10.8", "11.6", "12.4"],
  BasicDmgPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
  HeavyDmgPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
  SkillDmgPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
  LiberationDmgPct: ["6.4", "7.1", "7.9", "8.6", "9.4", "10.1", "10.9", "11.6"],
};

export function isFlatSubstat(kind: SubstatKind): boolean {
  return kind === "FlatAtk" || kind === "FlatHp" || kind === "FlatDef";
}

export function formatNumber(value: number, decimals = 1): string {
  return value.toLocaleString("en-US", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
}

export function formatPercentFromDecimal(value: number, decimals = 1): string {
  return `${(value * 100).toFixed(decimals)}%`;
}

export function formatSignedPercent(valuePct: number, decimals = 1): string {
  const sign = valuePct >= 0 ? "+" : "";
  return `${sign}${valuePct.toFixed(decimals)}%`;
}

export function formatEchoCost(cost: EchoCost): string {
  switch (cost) {
    case "Cost4":
      return "Cost 4";
    case "Cost3":
      return "Cost 3";
    case "Cost1":
      return "Cost 1";
  }
}

export function echoCostValue(cost: EchoCost): number {
  switch (cost) {
    case "Cost4":
      return 4;
    case "Cost3":
      return 3;
    case "Cost1":
      return 1;
  }
}

export function formatMainStatKind(kind: MainStatKind): string {
  if (typeof kind === "object" && "ElementalDmg" in kind) {
    return `${kind.ElementalDmg} DMG`;
  }
  switch (kind) {
    case "CritRate":
      return "CritRate";
    case "CritDmg":
      return "CritDMG";
    case "AtkPct":
      return "ATK%";
    case "HpPct":
      return "HP%";
    case "DefPct":
      return "DEF%";
    case "HealingBonus":
      return "Healing Bonus";
    case "EnergyRegen":
      return "Energy Regen";
  }
}

export function formatMainStat(kind: MainStatKind, value: number): string {
  return `${formatMainStatKind(kind)} ${formatPercentFromDecimal(value, 1)}`;
}

export function formatSubstatRoll(roll: SubstatRoll): string {
  const label = SUBSTAT_LABELS[roll.kind];
  if (isFlatSubstat(roll.kind)) {
    return `${label} +${Math.round(roll.value)}`;
  }
  return `${label} ${formatPercentFromDecimal(roll.value, 1)}`;
}

export function mainStatKindFromKey(key: string): MainStatKind {
  const match = MAIN_STAT_OPTIONS.find((option) => option.value === key);
  return match ? match.kind : "CritRate";
}

export function mainStatKeyFromKind(kind: MainStatKind): string {
  if (typeof kind === "object" && "ElementalDmg" in kind) {
    return `ElementalDmg:${kind.ElementalDmg}`;
  }
  return kind;
}

export function createEmptyBuffs(overrides?: Partial<ActiveBuffs>): ActiveBuffs {
  return {
    atk_pct: 0,
    flat_atk: 0,
    hp_pct: 0,
    flat_hp: 0,
    def_pct: 0,
    flat_def: 0,
    crit_rate: 0,
    crit_dmg: 0,
    energy_regen: 0,
    elemental_dmg_bonus: 0,
    basic_dmg_bonus: 0,
    heavy_dmg_bonus: 0,
    skill_dmg_bonus: 0,
    liberation_dmg_bonus: 0,
    amplification_bonus: 0,
    def_ignore: 0,
    res_shred: 0,
    ...overrides,
  };
}

const ACTIVE_BUFF_KEYS: ReadonlyArray<
  | "atk_pct"
  | "flat_atk"
  | "hp_pct"
  | "flat_hp"
  | "def_pct"
  | "flat_def"
  | "crit_rate"
  | "crit_dmg"
  | "energy_regen"
  | "elemental_dmg_bonus"
  | "basic_dmg_bonus"
  | "heavy_dmg_bonus"
  | "skill_dmg_bonus"
  | "liberation_dmg_bonus"
  | "amplification_bonus"
  | "def_ignore"
  | "res_shred"
> = [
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
  "amplification_bonus",
  "def_ignore",
  "res_shred",
];

const OPTIONAL_ACTIVE_BUFF_KEYS: ReadonlyArray<
  | "echo_dmg_bonus"
  | "coordinated_dmg_bonus"
  | "basic_amp"
  | "heavy_amp"
  | "skill_amp"
  | "liberation_amp"
  | "echo_amp"
  | "coordinated_amp"
  | "elemental_amp"
> = [
  "echo_dmg_bonus",
  "coordinated_dmg_bonus",
  "basic_amp",
  "heavy_amp",
  "skill_amp",
  "liberation_amp",
  "echo_amp",
  "coordinated_amp",
  "elemental_amp",
];

export function mergeActiveBuffs(
  base: Partial<ActiveBuffs>,
  ...additions: ReadonlyArray<Partial<ActiveBuffs> | null | undefined>
): ActiveBuffs {
  const merged = createEmptyBuffs(base);
  for (const addition of additions) {
    if (!addition) {
      continue;
    }
    for (const key of ACTIVE_BUFF_KEYS) {
      const value = addition[key];
      if (typeof value === "number" && Number.isFinite(value)) {
        merged[key] += value;
      }
    }
    for (const key of OPTIONAL_ACTIVE_BUFF_KEYS) {
      const value = addition[key];
      if (typeof value === "number" && Number.isFinite(value) && value !== 0) {
        merged[key] = (merged[key] ?? 0) + value;
      }
    }
  }
  merged.def_ignore = Math.max(0, merged.def_ignore);
  return merged;
}

function inferDamageKind(skillKey: string, fallbackKind: DamageKind): DamageKind {
  const lower = skillKey.toLowerCase();
  if (lower.includes("liberation") || lower.includes("burst")) {
    return "Liberation";
  }
  if (lower.includes("intro")) {
    return "Intro";
  }
  if (lower.includes("outro")) {
    return "Outro";
  }
  if (lower.includes("heavy")) {
    return "Heavy";
  }
  if (lower.includes("basic")) {
    return "Basic";
  }
  if (lower.includes("coordinated")) {
    return "Coordinated";
  }
  if (lower.includes("echo")) {
    return "Echo";
  }
  if (
    lower.includes("skill") ||
    lower.includes("epiphany") ||
    lower.includes("incarnation") ||
    lower.includes("ephemeral")
  ) {
    return "Skill";
  }
  return fallbackKind;
}

function inferScalingStat(skillKey: string, defaultScaling: ScalingStat): ScalingStat {
  const lower = skillKey.toLowerCase();
  if (lower.includes("_hp") || lower.includes("hp_scaling")) {
    return "Hp";
  }
  if (lower.includes("_def") || lower.includes("def_scaling")) {
    return "Def";
  }
  return defaultScaling;
}

function formatSkillLabel(skillKey: string): string {
  return skillKey
    .split("_")
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

export function buildRotationStepsForResonator(
  resonator: ResonatorDefinition,
  teamBuffOverrides?: Partial<ActiveBuffs>,
): RotationStep[] {
  const buffs = createEmptyBuffs(teamBuffOverrides);
  const defaultScaling: ScalingStat = resonator.scaling_stat ?? "Atk";
  const defaultDamageKind: DamageKind = resonator.primary_damage_kind ?? "Skill";
  const entries = Object.entries(resonator.skill_multipliers).filter(
    ([, multiplier]) => Number.isFinite(multiplier) && multiplier > 0,
  );

  if (entries.length === 0) {
    return [
      {
        resonator_id: resonator.id,
        label: `${resonator.name} Standard Rotation`,
        damage_kind: defaultDamageKind,
        scaling_stat: defaultScaling,
        skill_multiplier: 10.0,
        hits: 1,
        flat_damage_bonus: 0,
        step_buffs: buffs,
        negative_status: null,
      },
    ];
  }

  return entries.map(([skillKey, multiplier]) => {
    const isPerStack = skillKey.toLowerCase().includes("per_");
    return {
      resonator_id: resonator.id,
      label: formatSkillLabel(skillKey),
      damage_kind: inferDamageKind(skillKey, resonator.primary_damage_kind ?? "Basic"),
      scaling_stat: inferScalingStat(skillKey, defaultScaling),
      skill_multiplier: multiplier,
      hits: isPerStack ? 20 : 1,
      flat_damage_bonus: 0,
      step_buffs: buffs,
      negative_status: null,
    };
  });
}

export interface TelemetryTeamPreset {
  teamId: string;
  teamName: string;
  floorId: string | null;
  theoreticalTeamDps: number;
  targetRotationSecs: number;
  memberNames: [string, string, string];
}

export function decimalToPct(value: number | undefined | null): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return 0;
  }
  return Math.round(value * 10000) / 100;
}

export function getLockedEchoesForResonator(
  echoes: ReadonlyArray<Echo>,
  resonator: Pick<ResonatorDefinition, "id" | "name">,
): Echo[] {
  const idLower = resonator.id.trim().toLowerCase();
  const nameLower = resonator.name.trim().toLowerCase();
  return echoes.filter((echo) => {
    const locked = echo.locked_by_resonator?.trim().toLowerCase();
    if (!locked) {
      return false;
    }
    return locked === idLower || locked === nameLower;
  });
}

export function getWeaponStatsForRank(
  weapon: WeaponDefinition,
  rank: number,
): WeaponStats | undefined {
  const exact = weapon.ranks.find((entry) => entry.rank === rank);
  return exact?.stats ?? weapon.ranks[0]?.stats;
}

export function filterWeaponsForResonator(
  weapons: ReadonlyArray<WeaponDefinition>,
  resonator: Pick<ResonatorDefinition, "weapon_type"> | null | undefined,
): WeaponDefinition[] {
  const requiredType = resonator?.weapon_type?.trim().toLowerCase();
  if (!requiredType) {
    return [...weapons];
  }
  const compatible = weapons.filter(
    (weapon) => weapon.weapon_type.trim().toLowerCase() === requiredType,
  );
  return compatible.length > 0 ? compatible : [...weapons];
}

export function getEchoQuantity(echo: Pick<Echo, "quantity">): number {
  const raw = echo.quantity;
  if (typeof raw !== "number" || !Number.isFinite(raw) || raw < 1) {
    return 1;
  }
  return Math.min(999, Math.floor(raw));
}

export function indexEchoesById(echoes: ReadonlyArray<Echo>): Map<string, Echo> {
  return new Map(echoes.map((echo) => [echo.id, echo]));
}

export interface SequenceNoteEntry {
  node: number;
  note: string;
}

export function getActiveSequenceNotes(
  resonator: Pick<ResonatorDefinition, "sequence_notes"> | null | undefined,
  sequenceNode: number,
): SequenceNoteEntry[] {
  const capped = Math.min(6, Math.max(0, Math.floor(sequenceNode)));
  if (capped <= 0 || !resonator?.sequence_notes) {
    return [];
  }
  const entries: SequenceNoteEntry[] = [];
  for (let node = 1; node <= capped; node += 1) {
    const note = resonator.sequence_notes[String(node)];
    if (typeof note === "string" && note.trim().length > 0) {
      entries.push({ node, note: note.trim() });
    }
  }
  return entries;
}

export function formatSequenceSummary(
  resonator: Pick<ResonatorDefinition, "sequence_notes"> | null | undefined,
  sequenceNode: number,
): string {
  const entries = getActiveSequenceNotes(resonator, sequenceNode);
  if (entries.length === 0) {
    return `S${Math.min(6, Math.max(0, Math.floor(sequenceNode)))}`;
  }
  return entries.map((entry) => `S${entry.node}: ${entry.note}`).join(" · ");
}

const KNOWN_ELEMENTAL_SONATA_SETS: Readonly<Record<string, Element>> = {
  "celestial light": "Spectro",
  celestial_light: "Spectro",
  "eternal radiance": "Spectro",
  eternal_radiance: "Spectro",
  "pact of neonlight leap": "Spectro",
  pact_of_neonlight_leap: "Spectro",
  "rite of gilded revelation": "Spectro",
  rite_of_gilded_revelation: "Spectro",
  "sun-sinking eclipse": "Havoc",
  "sun sinking eclipse": "Havoc",
  sun_sinking_eclipse: "Havoc",
  "havoc eclipse": "Havoc",
  havoc_eclipse: "Havoc",
  "midnight veil": "Havoc",
  midnight_veil: "Havoc",
  "thread of severed fate": "Havoc",
  thread_of_severed_fate: "Havoc",
  "molten rift": "Fusion",
  molten_rift: "Fusion",
  "flaming clawprint": "Fusion",
  flaming_clawprint: "Fusion",
  "flamewing's shadow": "Fusion",
  "flamewings shadow": "Fusion",
  flamewings_shadow: "Fusion",
  "freezing frost": "Glacio",
  freezing_frost: "Glacio",
  "frosty resolve": "Glacio",
  frosty_resolve: "Glacio",
  "void thunder": "Electro",
  void_thunder: "Electro",
  "sierra gale": "Aero",
  sierra_gale: "Aero",
  "gusts of welkin": "Aero",
  gusts_of_welkin: "Aero",
  "windward pilgrimage": "Aero",
  windward_pilgrimage: "Aero",
};

export function getElementToneClass(element?: Element | null): string {
  if (!element) {
    return "";
  }
  return `elem-${element.toLowerCase()}`;
}

export function getSonataElementClass(element?: Element | null): string {
  if (!element) {
    return "";
  }
  return `sonata-elem-${element.toLowerCase()}`;
}

export function getMainStatElement(kind: MainStatKind): Element | null {
  if (typeof kind === "object" && "ElementalDmg" in kind) {
    return kind.ElementalDmg;
  }
  return null;
}

export function isOnePieceSonataSet(
  set: Pick<SonataSetDefinition, "one_piece_effect" | "two_piece_effect"> | null | undefined,
): boolean {
  if (!set) {
    return false;
  }
  if (typeof set.one_piece_effect === "string" && set.one_piece_effect.trim().length > 0) {
    return true;
  }
  return set.two_piece_effect.trim().toLowerCase().startsWith("1-piece");
}

export function isThreePieceSonataSet(
  set: Pick<SonataSetDefinition, "two_piece_effect"> | null | undefined,
): boolean {
  if (!set) {
    return false;
  }
  return set.two_piece_effect.trim().toLowerCase().startsWith("3-piece");
}

export function inferSonataElement(
  sonataName: string,
  catalog?: StaticCatalogResponse | null,
): Element | null {
  const normalized = sonataName.trim().toLowerCase();
  if (!normalized) {
    return null;
  }
  if (catalog?.sonata_sets) {
    const matched = catalog.sonata_sets.find(
      (set) =>
        set.name.trim().toLowerCase() === normalized || set.id.trim().toLowerCase() === normalized,
    );
    if (matched) {
      return matched.element_bonus ?? null;
    }
  }
  return KNOWN_ELEMENTAL_SONATA_SETS[normalized] ?? null;
}

export function isCritSubstat(kind: SubstatKind): boolean {
  return kind === "CritRate" || kind === "CritDmg";
}

export function hasDoubleCrit(echo: Pick<Echo, "substats">): boolean {
  let hasCr = false;
  let hasCd = false;
  for (const roll of echo.substats) {
    if (roll.kind === "CritRate") {
      hasCr = true;
    } else if (roll.kind === "CritDmg") {
      hasCd = true;
    }
    if (hasCr && hasCd) {
      return true;
    }
  }
  return false;
}

export interface KnownEchoCatalogEntry {
  name: string;
  cost: EchoCost;
  defaultSonata?: string;
}

export const KNOWN_ECHO_CATALOG: ReadonlyArray<KnownEchoCatalogEntry> = [
  // Cost 4 — Bosses, Calamity, Overlord, Nightmare & Reminiscence
  { name: "Jue", cost: "Cost4", defaultSonata: "Celestial Light" },
  { name: "Fallacy of No Return", cost: "Cost4", defaultSonata: "Rejuvenating Glow" },
  { name: "Sentry Construct", cost: "Cost4", defaultSonata: "Frosty Resolve" },
  { name: "Lorelei", cost: "Cost4", defaultSonata: "Midnight Veil" },
  { name: "Dragon of Dirge", cost: "Cost4", defaultSonata: "Tidebreaking Courage" },
  { name: "Hecate", cost: "Cost4", defaultSonata: "Empyrean Anthem" },
  { name: "Reminiscence: Fenrico", cost: "Cost4", defaultSonata: "Dream of the Lost" },
  { name: "Reminiscence: Fleurdelys", cost: "Cost4", defaultSonata: "Windward Pilgrimage" },
  {
    name: "Reminiscence: Threnodian - Leviathan",
    cost: "Cost4",
    defaultSonata: "Flamewing's Shadow",
  },
  { name: "Reminiscence: Denia", cost: "Cost4", defaultSonata: "Song of Feathered Trace" },
  { name: "Thousand-Puppet Pavilion", cost: "Cost4", defaultSonata: "Song of Feathered Trace" },
  { name: "Lioness of Glory", cost: "Cost4", defaultSonata: "Flaming Clawprint" },
  { name: "The False Sovereign", cost: "Cost4", defaultSonata: "Crown of Valor" },
  { name: "Lady of the Sea", cost: "Cost4", defaultSonata: "Law of Harmony" },
  { name: "Nightmare: Crownless", cost: "Cost4", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Nightmare: Inferno Rider", cost: "Cost4", defaultSonata: "Molten Rift" },
  { name: "Nightmare: Thundering Mephis", cost: "Cost4", defaultSonata: "Void Thunder" },
  { name: "Nightmare: Tempest Mephis", cost: "Cost4", defaultSonata: "Void Thunder" },
  { name: "Nightmare: Mourning Aix", cost: "Cost4", defaultSonata: "Eternal Radiance" },
  { name: "Nightmare: Feilian Beringal", cost: "Cost4", defaultSonata: "Sierra Gale" },
  { name: "Nightmare: Impermanence Heron", cost: "Cost4", defaultSonata: "Midnight Veil" },
  { name: "Nightmare: Lampylumen Myriad", cost: "Cost4", defaultSonata: "Freezing Frost" },
  { name: "Nightmare: Hecate", cost: "Cost4", defaultSonata: "Dream of the Lost" },
  { name: "Nightmare: Kelpie", cost: "Cost4", defaultSonata: "Windward Pilgrimage" },
  { name: "Dreamless", cost: "Cost4", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Crownless", cost: "Cost4", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Inferno Rider", cost: "Cost4", defaultSonata: "Molten Rift" },
  { name: "Tempest Mephis", cost: "Cost4", defaultSonata: "Void Thunder" },
  { name: "Thundering Mephis", cost: "Cost4", defaultSonata: "Void Thunder" },
  { name: "Mourning Aix", cost: "Cost4", defaultSonata: "Celestial Light" },
  { name: "Impermanence Heron", cost: "Cost4", defaultSonata: "Moonlit Clouds" },
  { name: "Bell-Borne Geochelone", cost: "Cost4", defaultSonata: "Rejuvenating Glow" },
  { name: "Lampylumen Myriad", cost: "Cost4", defaultSonata: "Freezing Frost" },
  { name: "Feilian Beringal", cost: "Cost4", defaultSonata: "Sierra Gale" },
  { name: "Mech Abomination", cost: "Cost4", defaultSonata: "Lingering Tunes" },
  // Cost 3 — Elite & Nightmare / Main-Slot Elites
  { name: "Nightmare: Tambourinist", cost: "Cost3", defaultSonata: "Dream of the Lost" },
  { name: "Capitaneus", cost: "Cost3", defaultSonata: "Eternal Radiance" },
  { name: "Corrosaurus", cost: "Cost3", defaultSonata: "Flamewing's Shadow" },
  { name: "Havoc Dreadmane", cost: "Cost3", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Tambourinist", cost: "Cost3", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Roseshroom", cost: "Cost3", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Chasm Guardian", cost: "Cost3", defaultSonata: "Rejuvenating Glow" },
  { name: "Violet-Feathered Heron", cost: "Cost3", defaultSonata: "Void Thunder" },
  { name: "Cyan-Feathered Heron", cost: "Cost3", defaultSonata: "Sierra Gale" },
  { name: "Flautist", cost: "Cost3", defaultSonata: "Void Thunder" },
  { name: "Autopuppet Scout", cost: "Cost3", defaultSonata: "Freezing Frost" },
  { name: "Rocksteady Guardian", cost: "Cost3", defaultSonata: "Celestial Light" },
  { name: "Lightcrusher", cost: "Cost3", defaultSonata: "Celestial Light" },
  { name: "Twin Nova: Collapsar Blade", cost: "Cost3", defaultSonata: "Rite of Gilded Revelation" },
  { name: "Twin Nova: Nebulous Cannon", cost: "Cost3", defaultSonata: "Pact of Neonlight Leap" },
  { name: "Fog Lionarch", cost: "Cost3", defaultSonata: "Song of Feathered Trace" },
  { name: "Fog Lionarch: Body", cost: "Cost3", defaultSonata: "Song of Feathered Trace" },
  // Cost 1 — Common Echoes
  { name: "Phantom: Smolder", cost: "Cost1", defaultSonata: "Song of Feathered Trace" },
  { name: "Excarat", cost: "Cost1", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Nightmare: Havoc Warrior", cost: "Cost1", defaultSonata: "Dream of the Lost" },
  { name: "Clang Bang", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Gulpuff", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Whiff Whaff", cost: "Cost1", defaultSonata: "Moonlit Clouds" },
  { name: "Zig Zag", cost: "Cost1", defaultSonata: "Celestial Light" },
  { name: "Cruisewing", cost: "Cost1", defaultSonata: "Celestial Light" },
  { name: "Hoartoise", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Sabyr Boar", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Fusion Dreadmane", cost: "Cost1", defaultSonata: "Molten Rift" },
  { name: "Snip Snap", cost: "Cost1", defaultSonata: "Molten Rift" },
  { name: "Tick Tack", cost: "Cost1", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Traffic Illuminator", cost: "Cost1", defaultSonata: "Molten Rift" },
  { name: "Vanguard Junrock", cost: "Cost1", defaultSonata: "Void Thunder" },
  { name: "Fission Junrock", cost: "Cost1", defaultSonata: "Void Thunder" },
  { name: "Glacio Predator", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Aero Predator", cost: "Cost1", defaultSonata: "Sierra Gale" },
  { name: "Electro Predator", cost: "Cost1", defaultSonata: "Void Thunder" },
  { name: "Havoc Warrior", cost: "Cost1", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Fusion Warrior", cost: "Cost1", defaultSonata: "Molten Rift" },
  { name: "Spectro Prism", cost: "Cost1", defaultSonata: "Celestial Light" },
  { name: "Havoc Prism", cost: "Cost1", defaultSonata: "Sun-sinking Eclipse" },
  { name: "Glacio Prism", cost: "Cost1", defaultSonata: "Freezing Frost" },
  { name: "Fusion Prism", cost: "Cost1", defaultSonata: "Molten Rift" },
];

export const KNOWN_SONATA_SET_NAMES: ReadonlyArray<string> = [
  "Celestial Light",
  "Eternal Radiance",
  "Sun-sinking Eclipse",
  "Midnight Veil",
  "Molten Rift",
  "Flaming Clawprint",
  "Flamewing's Shadow",
  "Freezing Frost",
  "Frosty Resolve",
  "Void Thunder",
  "Sierra Gale",
  "Gusts of Welkin",
  "Windward Pilgrimage",
  "Moonlit Clouds",
  "Rejuvenating Glow",
  "Lingering Tunes",
  "Empyrean Anthem",
  "Tidebreaking Courage",
  "Dream of the Lost",
  "Crown of Valor",
  "Law of Harmony",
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

export function getEchoCatalogSuggestions(
  catalog?: StaticCatalogResponse | null,
): KnownEchoCatalogEntry[] {
  if (!catalog?.echoes || catalog.echoes.length === 0) {
    return [...KNOWN_ECHO_CATALOG];
  }
  const sonataNameById = new Map(
    (catalog.sonata_sets ?? []).map((set) => [set.id.trim().toLowerCase(), set.name]),
  );
  const seenNames = new Set<string>();
  const entries: KnownEchoCatalogEntry[] = [];
  for (const species of catalog.echoes) {
    const trimmedName = species.name.trim();
    if (!trimmedName) {
      continue;
    }
    const key = trimmedName.toLowerCase();
    if (seenNames.has(key)) {
      continue;
    }
    seenNames.add(key);
    const firstSonataId = species.sonata_set_ids[0]?.trim().toLowerCase();
    const resolvedSonata = firstSonataId
      ? (sonataNameById.get(firstSonataId) ?? species.sonata_set_ids[0])
      : undefined;
    entries.push({
      name: trimmedName,
      cost: normalizeEchoCost(species.cost),
      defaultSonata: resolvedSonata,
    });
  }
  return entries.length > 0 ? entries : [...KNOWN_ECHO_CATALOG];
}
