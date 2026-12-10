import { listen } from "@tauri-apps/api/event";
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { ResonatorAvatar } from "../../shared/LocalAssetsContext";
import { ElementIcon, RarityBadge, WeaponTypeIcon } from "../../shared/WuWaIcons";
import {
  type AccountResources,
  type AccountTeamRecommendationRequest,
  type AccountTeamRecommendations,
  type ActiveBuffs,
  type CaptureSettings,
  type Echo,
  type Element,
  type EnemyProfile,
  type FullProfileImportSummary,
  type ImportCommunityRosterSummary,
  type IpcError,
  type NegativeStatusKind,
  type NegativeStatusProcSpec,
  type OfflineBoxImportReport,
  type OfflineBoxImportRequest,
  type OptimizeTeamEchoesRequest,
  type OwnedWeapon,
  type RecommendedTeamSummary,
  type ResonatorDefinition,
  type RosterCaptureDiagnosticsResult,
  type RosterScanResult,
  type RotationSummary,
  type RuntimeStatus,
  SCANNER_ROSTER_DETECTED_EVENT,
  type SavedResonatorBuild,
  type SavedStageBuffPreset,
  type SavedTeam,
  type StageBuffPresetMode,
  type StaticCatalogResponse,
  type TeamEchoAllocationResult,
  type TeamEquipAssignment,
  type TeamMemberBuild,
  type TeamRotationInput,
  type ToaFloorDefinition,
  type ToaVigorPlan,
  type ToaVigorPlanResponse,
  type WeaponScanResult,
  type WeaponStats,
  deleteCustomStageBuff,
  deleteOwnedWeapon,
  deleteResonatorBuild,
  deleteTeam,
  equipTeamEchoLoadouts,
  evaluateTeamRotation,
  exportFullProfileJson,
  getAccountResources,
  getCaptureSettings,
  getRuntimeStatus,
  getToaVigorPlan,
  importAccountFromVideoOrFolder,
  importCommunityRosterJson,
  importFullProfileJson,
  importToaCycleJson,
  isTauriRuntime,
  listCustomStageBuffs,
  listEchoes,
  listOwnedWeapons,
  listResonatorBuilds,
  listTeams,
  optimizeTeamEchoes,
  parseIpcError,
  recommendAccountTeams,
  resetToaCycle,
  saveAccountResources,
  saveToaVigorPlan,
  scanScreenRosterOnce,
  scanScreenWeaponOnce,
  startWatchAndScanRoster,
  startWatchAndScanWeapons,
  stopWatchAndScanRoster,
  stopWatchAndScanWeapons,
  syncOwnedWeaponsFromBuilds,
  testRosterCaptureDiagnostics,
  updateCaptureSettings,
  upsertCustomStageBuff,
  upsertOwnedWeapon,
  upsertResonatorBuild,
  upsertTeam,
} from "../../shared/ipc";
import {
  type TelemetryTeamPreset,
  buildRotationStepsForResonator,
  decimalToPct,
  filterWeaponsForResonator,
  formatNumber,
  formatPercentFromDecimal,
  formatSequenceSummary,
  formatSignedPercent,
  getElementToneClass,
  getLockedEchoesForResonator,
  getWeaponStatsForRank,
  mergeActiveBuffs,
} from "../../shared/wuwaHelpers";
import { AccountInventorySection } from "./AccountInventorySection";
import { AccountTeamRecommenderSection } from "./AccountTeamRecommenderSection";
import { RosterQuickEditTable } from "./RosterQuickEditTable";
import { RosterScannerSection } from "./RosterScannerSection";
import { TeamEchoAllocatorSection, renderMemberActivePassives } from "./TeamEchoAllocatorSection";
import { ToaVigorPlannerSection } from "./ToaVigorPlannerSection";

export type RosterSubTabId = "roster" | "account" | "recommender" | "teams" | "toa";

export interface TeamsRosterPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
  initialSubTab?: RosterSubTabId;
  requestedSubTab?: RosterSubTabId;
  requestedSubTabKey?: number;
  expandRosterScanner?: boolean;
  expandRosterScannerKey?: number;
  onListResonatorBuilds?: () => Promise<SavedResonatorBuild[]>;
  onUpsertResonatorBuild?: (build: SavedResonatorBuild) => Promise<void>;
  onDeleteResonatorBuild?: (id: string) => Promise<boolean>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onUpsertTeam?: (team: SavedTeam) => Promise<void>;
  onDeleteTeam?: (id: string) => Promise<boolean>;
  onListCustomStageBuffs?: () => Promise<SavedStageBuffPreset[]>;
  onUpsertCustomStageBuff?: (preset: SavedStageBuffPreset) => Promise<SavedStageBuffPreset>;
  onDeleteCustomStageBuff?: (presetId: string) => Promise<boolean>;
  onGetToaVigorPlan?: () => Promise<ToaVigorPlanResponse>;
  onSaveToaVigorPlan?: (plan: ToaVigorPlan) => Promise<ToaVigorPlanResponse>;
  onImportToaCycleJson?: (jsonPayload: string) => Promise<ToaFloorDefinition[]>;
  onResetToaCycle?: () => Promise<ToaFloorDefinition[]>;
  onListEchoes?: () => Promise<Echo[]>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
  onOptimizeTeamEchoes?: (request: OptimizeTeamEchoesRequest) => Promise<TeamEchoAllocationResult>;
  onEquipTeamEchoLoadouts?: (assignments: TeamEquipAssignment[]) => Promise<number>;
  onScanScreenRosterOnce?: (activeResonatorId?: string | null) => Promise<RosterScanResult>;
  onTestRosterCaptureDiagnostics?: () => Promise<RosterCaptureDiagnosticsResult>;
  onStartWatchAndScanRoster?: () => Promise<boolean>;
  onStopWatchAndScanRoster?: () => Promise<boolean>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onImportCommunityRosterJson?: (rawJson: string) => Promise<ImportCommunityRosterSummary>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onUpdateCaptureSettings?: (settings: CaptureSettings) => Promise<CaptureSettings>;
  onListOwnedWeapons?: () => Promise<OwnedWeapon[]>;
  onUpsertOwnedWeapon?: (weapon: OwnedWeapon) => Promise<OwnedWeapon>;
  onDeleteOwnedWeapon?: (id: string) => Promise<boolean>;
  onSyncOwnedWeaponsFromBuilds?: () => Promise<OwnedWeapon[]>;
  onScanScreenWeaponOnce?: (saveToInventory?: boolean) => Promise<WeaponScanResult>;
  onStartWatchAndScanWeapons?: () => Promise<boolean>;
  onStopWatchAndScanWeapons?: () => Promise<boolean>;
  onGetAccountResources?: () => Promise<AccountResources>;
  onSaveAccountResources?: (resources: AccountResources) => Promise<AccountResources>;
  onExportFullProfileJson?: () => Promise<string>;
  onImportFullProfileJson?: (jsonPayload: string) => Promise<FullProfileImportSummary>;
  onImportAccountFromVideoOrFolder?: (
    request: OfflineBoxImportRequest,
  ) => Promise<OfflineBoxImportReport>;
  onRecommendAccountTeams?: (
    request: AccountTeamRecommendationRequest,
  ) => Promise<AccountTeamRecommendations>;
  onOpenAccountRoadmap?: (focusMemberIds?: string[], focusTeamName?: string) => void;
  onProfileRestored?: () => void;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onBuildsChanged?: (builds: SavedResonatorBuild[]) => void;
  onSendTeamToTelemetry?: (preset: TelemetryTeamPreset) => void;
  onNotify?: NotifyToastFn;
}

const SEQUENCE_NODES = [0, 1, 2, 3, 4, 5, 6] as const;
const WEAPON_RANKS = [1, 2, 3, 4, 5] as const;
const FORTE_SKILL_LABELS = ["Normal", "Compétence", "Forte", "Libération", "Intro"] as const;
const FORTE_SKILL_LEVELS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as const;
const FORTE_BONUS_NODE_COUNTS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as const;
const DEFAULT_FORTE_LEVELS: [number, number, number, number, number] = [1, 1, 1, 1, 1];

interface NegativeStatusOptionMeta {
  kind: NegativeStatusKind;
  label: string;
  element: Element;
  defaultStacks: number;
  maxStacks: number;
  defaultTicks: number;
  hint: string;
}

const NEGATIVE_STATUS_OPTIONS: ReadonlyArray<NegativeStatusOptionMeta> = [
  {
    kind: "SpectroFrazzle",
    label: "Spectro Frazzle",
    element: "Spectro",
    defaultStacks: 10,
    maxStacks: 10,
    defaultTicks: 6,
    hint: "DoT Spectro (Phoebe / Zani / Rover Spectro)",
  },
  {
    kind: "AeroErosion",
    label: "Aero Erosion",
    element: "Aero",
    defaultStacks: 6,
    maxStacks: 6,
    defaultTicks: 6,
    hint: "DoT Aero (Cartethyia / Ciaccona / Rover Aero)",
  },
  {
    kind: "HavocBane",
    label: "Havoc Bane",
    element: "Havoc",
    defaultStacks: 6,
    maxStacks: 6,
    defaultTicks: 2,
    hint: "DoT Havoc + -2% DEF/stack (max -12% DEF équipe)",
  },
  {
    kind: "GlacioChafe",
    label: "Glacio Chafe",
    element: "Glacio",
    defaultStacks: 6,
    maxStacks: 10,
    defaultTicks: 4,
    hint: "DoT Glacio (SuiSui)",
  },
  {
    kind: "ElectroFlare",
    label: "Electro Flare",
    element: "Electro",
    defaultStacks: 6,
    maxStacks: 10,
    defaultTicks: 4,
    hint: "DoT Electro périodique",
  },
  {
    kind: "FusionBurst",
    label: "Fusion Burst",
    element: "Fusion",
    defaultStacks: 6,
    maxStacks: 10,
    defaultTicks: 3,
    hint: "Explosion Fusion périodique",
  },
];

const NEGATIVE_STATUS_META_BY_KIND = new Map<NegativeStatusKind, NegativeStatusOptionMeta>(
  NEGATIVE_STATUS_OPTIONS.map((item) => [item.kind, item]),
);

interface RecommendedNegativeStatus {
  kind: NegativeStatusKind;
  stacks: number;
  ticks: number;
  label: string;
}

function detectRecommendedNegativeStatus(
  memberIds: ReadonlyArray<string>,
): RecommendedNegativeStatus | null {
  const normalized = new Set(memberIds.map((id) => id.trim().toLowerCase()).filter(Boolean));
  if (normalized.has("phoebe") || normalized.has("zani") || normalized.has("rover_spectro")) {
    return {
      kind: "SpectroFrazzle",
      stacks: 10,
      ticks: 6,
      label: "Synergie Spectro Frazzle (10 stacks · 6 ticks)",
    };
  }
  if (normalized.has("cartethyia") || normalized.has("ciaccona") || normalized.has("rover_aero")) {
    return {
      kind: "AeroErosion",
      stacks: 6,
      ticks: 6,
      label: "Synergie Aero Erosion (6 stacks · 6 ticks)",
    };
  }
  if (normalized.has("yangyang_xuanling") || normalized.has("chisa")) {
    return {
      kind: "HavocBane",
      stacks: 6,
      ticks: 2,
      label: "Synergie Havoc Bane (6 stacks · 2 ticks · -12% DEF)",
    };
  }
  if (normalized.has("suisui")) {
    return {
      kind: "GlacioChafe",
      stacks: 6,
      ticks: 4,
      label: "Synergie Glacio Chafe (6 stacks · 4 ticks)",
    };
  }
  return null;
}

function formatDefReductionPct(rawValue: number): string {
  const pctValue = rawValue > 0 && rawValue <= 1 ? rawValue * 100 : rawValue;
  return Number.isInteger(pctValue) ? String(pctValue) : pctValue.toFixed(1);
}

interface MetaTeamTemplate {
  id: string;
  name: string;
  element: Element;
  tag: string;
  memberIds: [string, string, string];
  targetRotationSecs: number;
}

const META_TEAM_TEMPLATES: readonly MetaTeamTemplate[] = [
  {
    id: "jinhsi-hypercarry",
    name: "Jinhsi Hypercarry",
    element: "Spectro",
    tag: "Spectro · Skill",
    memberIds: ["jinhsi", "zhezhi", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "camellya-hypercarry",
    name: "Camellya Hypercarry",
    element: "Havoc",
    tag: "Havoc · Basic",
    memberIds: ["camellya", "sanhua", "verina"],
    targetRotationSecs: 25,
  },
  {
    id: "carlotta-skill-burst",
    name: "Carlotta Skill Burst",
    element: "Glacio",
    tag: "Glacio · Skill",
    memberIds: ["carlotta", "zhezhi", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "phrolova-echo-havoc",
    name: "Phrolova Echo-Havoc",
    element: "Havoc",
    tag: "Havoc · Echo/Skill",
    memberIds: ["phrolova", "cantarella", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "cartethyia-aero-erosion",
    name: "Cartethyia Aero Erosion",
    element: "Aero",
    tag: "Aero · HP/Erosion",
    memberIds: ["cartethyia", "ciaccona", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "zani-spectro-frazzle",
    name: "Zani Spectro Frazzle",
    element: "Spectro",
    tag: "Spectro · Heavy/Frazzle",
    memberIds: ["zani", "phoebe", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "changli-brant-fusion",
    name: "Changli × Brant Fusion",
    element: "Fusion",
    tag: "Fusion · Quickswap",
    memberIds: ["changli", "brant", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "jiyan-heavy-aero",
    name: "Jiyan Heavy Aero",
    element: "Aero",
    tag: "Aero · Heavy",
    memberIds: ["jiyan", "mortefi", "verina"],
    targetRotationSecs: 25,
  },
  {
    id: "mono-fusion-lupa",
    name: "Mono-Fusion",
    element: "Fusion",
    tag: "Fusion · Lupa/Brant",
    memberIds: ["changli", "lupa", "brant"],
    targetRotationSecs: 25,
  },
  {
    id: "augusta-electro-shield",
    name: "Augusta Electro Shield",
    element: "Electro",
    tag: "Electro · Heavy/Shield",
    memberIds: ["augusta", "iuno", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "galbrena-echo-fusion",
    name: "Galbrena Echo-Fusion",
    element: "Fusion",
    tag: "Fusion · Heavy/Echo",
    memberIds: ["galbrena", "qiuyuan", "lupa"],
    targetRotationSecs: 25,
  },
  {
    id: "aemeath-fusion-burst",
    name: "Aemeath 3.1 Fusion Burst",
    element: "Fusion",
    tag: "Fusion · Liberation",
    memberIds: ["aemeath", "lupa", "mornye"],
    targetRotationSecs: 25,
  },
  {
    id: "luuk-herssen-spectro",
    name: "Luuk Herssen 3.1 Spectro",
    element: "Spectro",
    tag: "Spectro · Basic",
    memberIds: ["luuk_herssen", "lynae", "mornye"],
    targetRotationSecs: 25,
  },
  {
    id: "phrolova-chisa-havoc",
    name: "Phrolova × Chisa Havoc",
    element: "Havoc",
    tag: "Havoc · DEF Ignore",
    memberIds: ["phrolova", "chisa", "shorekeeper"],
    targetRotationSecs: 25,
  },
];

const FALLBACK_WEAPON_STATS: WeaponStats = {
  id: "fallback-weapon",
  name: "Arme par défaut (Lv.90)",
  base_atk: 462.5,
  atk_pct: 0.18,
  crit_rate: 0,
  crit_dmg: 0,
  energy_regen: 0,
  dmg_bonus: 0,
};

interface SimulationContext {
  teamId: string;
  teamName: string;
  floorId: string | null;
  memberNames: [string, string, string];
  memberSequences: Record<string, number>;
}

function slugifyTeamName(name: string): string {
  const normalized = name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return normalized || "custom";
}

function extractFloorBuffDefaults(floor: ToaFloorDefinition | null | undefined) {
  const buffs = floor?.stage_buffs;
  return {
    atkPct: decimalToPct(buffs?.atk_pct),
    elemPct: decimalToPct(buffs?.elemental_dmg_bonus),
    basicPct: decimalToPct(buffs?.basic_dmg_bonus),
    heavyPct: decimalToPct(buffs?.heavy_dmg_bonus),
    skillPct: decimalToPct(buffs?.skill_dmg_bonus),
    libPct: decimalToPct(buffs?.liberation_dmg_bonus),
    ampPct: decimalToPct(buffs?.amplification_bonus),
    defIgnorePct: decimalToPct(buffs?.def_ignore),
    resShredPct: decimalToPct(buffs?.res_shred),
  };
}

function filterOutroBuffsForTarget(
  source: ResonatorDefinition,
  target: ResonatorDefinition,
): Partial<ActiveBuffs> | null {
  if (!source.outro_buffs) {
    return null;
  }
  if (source.element === target.element) {
    return source.outro_buffs;
  }

  const filtered: Partial<ActiveBuffs> = { ...source.outro_buffs };
  // Elemental Amp (e.g. Zhezhi +20% Glacio Amp) only applies to matching-element targets.
  filtered.elemental_amp = 0;

  const noteLower = (source.outro_buff_note ?? "").toLowerCase();
  const sourceElemLower = source.element.toLowerCase();
  const mentionsSourceElement = noteLower.includes(sourceElemLower);
  const mentionsAllDmg = noteLower.includes("all-dmg") || noteLower.includes("all dmg");

  if (mentionsSourceElement && !mentionsAllDmg) {
    filtered.elemental_dmg_bonus = 0;
    if (noteLower.includes(`${sourceElemLower} res`)) {
      filtered.res_shred = 0;
    }
    if (
      noteLower.includes(`${sourceElemLower} amp`) ||
      noteLower.includes(`${sourceElemLower} erosion`) ||
      noteLower.includes("frazzle")
    ) {
      filtered.amplification_bonus = 0;
    }
  }

  return filtered;
}

export function TeamsRosterPage({
  catalog = null,
  echoes: externalEchoes,
  initialSubTab = "roster",
  requestedSubTab,
  requestedSubTabKey = 0,
  expandRosterScanner,
  expandRosterScannerKey = 0,
  onListResonatorBuilds = listResonatorBuilds,
  onUpsertResonatorBuild = upsertResonatorBuild,
  onDeleteResonatorBuild = deleteResonatorBuild,
  onListTeams = listTeams,
  onUpsertTeam = upsertTeam,
  onDeleteTeam = deleteTeam,
  onListCustomStageBuffs = listCustomStageBuffs,
  onUpsertCustomStageBuff = upsertCustomStageBuff,
  onDeleteCustomStageBuff = deleteCustomStageBuff,
  onGetToaVigorPlan = getToaVigorPlan,
  onSaveToaVigorPlan = saveToaVigorPlan,
  onImportToaCycleJson = importToaCycleJson,
  onResetToaCycle = resetToaCycle,
  onListEchoes = listEchoes,
  onEvaluateTeamRotation = evaluateTeamRotation,
  onOptimizeTeamEchoes = optimizeTeamEchoes,
  onEquipTeamEchoLoadouts = equipTeamEchoLoadouts,
  onScanScreenRosterOnce = scanScreenRosterOnce,
  onTestRosterCaptureDiagnostics = testRosterCaptureDiagnostics,
  onStartWatchAndScanRoster = startWatchAndScanRoster,
  onStopWatchAndScanRoster = stopWatchAndScanRoster,
  onGetRuntimeStatus = getRuntimeStatus,
  onImportCommunityRosterJson = importCommunityRosterJson,
  onGetCaptureSettings = getCaptureSettings,
  onUpdateCaptureSettings = updateCaptureSettings,
  onListOwnedWeapons = listOwnedWeapons,
  onUpsertOwnedWeapon = upsertOwnedWeapon,
  onDeleteOwnedWeapon = deleteOwnedWeapon,
  onSyncOwnedWeaponsFromBuilds = syncOwnedWeaponsFromBuilds,
  onScanScreenWeaponOnce = scanScreenWeaponOnce,
  onStartWatchAndScanWeapons = startWatchAndScanWeapons,
  onStopWatchAndScanWeapons = stopWatchAndScanWeapons,
  onGetAccountResources = getAccountResources,
  onSaveAccountResources = saveAccountResources,
  onExportFullProfileJson = exportFullProfileJson,
  onImportFullProfileJson = importFullProfileJson,
  onImportAccountFromVideoOrFolder = importAccountFromVideoOrFolder,
  onRecommendAccountTeams = recommendAccountTeams,
  onOpenAccountRoadmap,
  onProfileRestored,
  onEchoesChanged,
  onBuildsChanged,
  onSendTeamToTelemetry,
  onNotify,
}: TeamsRosterPageProps) {
  const resonators = catalog?.resonators ?? [];
  const weapons = catalog?.weapons ?? [];
  const sonataSets = catalog?.sonata_sets ?? [];
  const [localToaCycleOverride, setLocalToaCycleOverride] = useState<{
    sourceFloors: ToaFloorDefinition[] | undefined;
    sourceCustomActive: boolean | undefined;
    floors: ToaFloorDefinition[];
    customActive: boolean;
  } | null>(null);

  const isLocalToaOverrideFresh =
    localToaCycleOverride !== null &&
    localToaCycleOverride.sourceFloors === catalog?.toa_floors &&
    localToaCycleOverride.sourceCustomActive === catalog?.custom_toa_cycle_active;

  const toaFloors = isLocalToaOverrideFresh
    ? localToaCycleOverride.floors
    : (catalog?.toa_floors ?? []);
  const customToaCycleActive = isLocalToaOverrideFresh
    ? localToaCycleOverride.customActive
    : Boolean(catalog?.custom_toa_cycle_active);

  // Sub-tab navigation
  const [activeSubTab, setActiveSubTab] = useState<RosterSubTabId>(
    requestedSubTab ?? initialSubTab,
  );
  const [rosterViewMode, setRosterViewMode] = useState<"cards" | "table">("cards");
  const [isBuildFormOpen, setIsBuildFormOpen] = useState<boolean>(true);

  useEffect(() => {
    if (requestedSubTab && requestedSubTabKey > 0) {
      setActiveSubTab(requestedSubTab);
    }
  }, [requestedSubTab, requestedSubTabKey]);

  // Data from SQLite
  const [builds, setBuilds] = useState<SavedResonatorBuild[]>([]);
  const [teams, setTeams] = useState<SavedTeam[]>([]);
  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [loadError, setLoadError] = useState<IpcError | null>(null);

  // Section A — Resonator Build form
  const [buildResonatorId, setBuildResonatorId] = useState<string>(() => resonators[0]?.id ?? "");
  const [buildLevel, setBuildLevel] = useState<string>("90");
  const [buildSequence, setBuildSequence] = useState<number>(0);
  const [buildWeaponId, setBuildWeaponId] = useState<string>(
    () => filterWeaponsForResonator(weapons, resonators[0])[0]?.id ?? "",
  );
  const [buildWeaponRank, setBuildWeaponRank] = useState<number>(1);
  const [buildWeaponLevel, setBuildWeaponLevel] = useState<string>("90");
  const [buildForteLevels, setBuildForteLevels] = useState<
    [number, number, number, number, number]
  >(() => [...DEFAULT_FORTE_LEVELS]);
  const [buildForteBonusNodes, setBuildForteBonusNodes] = useState<number>(0);
  const [isSavingBuild, setIsSavingBuild] = useState(false);
  const [deletingBuildId, setDeletingBuildId] = useState<string | null>(null);
  const [confirmDeleteBuildId, setConfirmDeleteBuildId] = useState<string | null>(null);
  const [buildStatus, setBuildStatus] = useState<string | null>(null);
  const [buildError, setBuildError] = useState<IpcError | null>(null);
  const [liveRosterDetectedCount, setLiveRosterDetectedCount] = useState(0);

  // Section B — Team form & Simulator
  const [selectedTemplateId, setSelectedTemplateId] = useState<string>(META_TEAM_TEMPLATES[0].id);
  const [editingTeamId, setEditingTeamId] = useState<string | null>(null);
  const [teamName, setTeamName] = useState<string>("Équipe Principale");
  const [slot1Id, setSlot1Id] = useState<string>(() => resonators[0]?.id ?? "");
  const [slot2Id, setSlot2Id] = useState<string>(() => resonators[1]?.id ?? "");
  const [slot3Id, setSlot3Id] = useState<string>(() => resonators[2]?.id ?? "");
  const [targetRotationSecs, setTargetRotationSecs] = useState<string>("25");
  const [minErSlot1, setMinErSlot1] = useState<string>("120");
  const [minErSlot2, setMinErSlot2] = useState<string>("135");
  const [minErSlot3, setMinErSlot3] = useState<string>("150");
  const [applyTeammateOutros, setApplyTeammateOutros] = useState<boolean>(true);
  const [applyLoadoutPassives, setApplyLoadoutPassives] = useState<boolean>(true);
  const [isSavingTeam, setIsSavingTeam] = useState(false);
  const [deletingTeamId, setDeletingTeamId] = useState<string | null>(null);
  const [confirmDeleteTeamId, setConfirmDeleteTeamId] = useState<string | null>(null);
  const [teamStatus, setTeamStatus] = useState<string | null>(null);
  const [teamError, setTeamError] = useState<IpcError | null>(null);

  // ToA Floor & Editable Stage Buffs
  const [selectedFloorId, setSelectedFloorId] = useState<string>(() => toaFloors[0]?.id ?? "");
  const initialBuffs = extractFloorBuffDefaults(toaFloors[0]);
  const [buffAtkPct, setBuffAtkPct] = useState<string>(String(initialBuffs.atkPct));
  const [buffElemPct, setBuffElemPct] = useState<string>(String(initialBuffs.elemPct));
  const [buffBasicPct, setBuffBasicPct] = useState<string>(String(initialBuffs.basicPct));
  const [buffHeavyPct, setBuffHeavyPct] = useState<string>(String(initialBuffs.heavyPct));
  const [buffSkillPct, setBuffSkillPct] = useState<string>(String(initialBuffs.skillPct));
  const [buffLibPct, setBuffLibPct] = useState<string>(String(initialBuffs.libPct));
  const [buffAmpPct, setBuffAmpPct] = useState<string>(String(initialBuffs.ampPct));
  const [buffDefIgnorePct, setBuffDefIgnorePct] = useState<string>(
    String(initialBuffs.defIgnorePct),
  );
  const [buffResShredPct, setBuffResShredPct] = useState<string>(String(initialBuffs.resShredPct));

  // Lot 28B — Negative Status Simulator Controls (Frazzle / Erosion / Havoc Bane / Glacio Chafe)
  const initialRecommendedStatus = detectRecommendedNegativeStatus([slot1Id, slot2Id, slot3Id]);
  const [negativeStatusEnabled, setNegativeStatusEnabled] = useState<boolean>(
    Boolean(initialRecommendedStatus),
  );
  const [negativeStatusKind, setNegativeStatusKind] = useState<NegativeStatusKind>(
    initialRecommendedStatus?.kind ?? "SpectroFrazzle",
  );
  const [negativeStatusStacks, setNegativeStatusStacks] = useState<string>(
    String(initialRecommendedStatus?.stacks ?? 10),
  );
  const [negativeStatusTicks, setNegativeStatusTicks] = useState<string>(
    String(initialRecommendedStatus?.ticks ?? 6),
  );
  const [negativeStatusAmpPct, setNegativeStatusAmpPct] = useState<string>("0");
  const prevTeamSlotsKeyRef = useRef<string>([slot1Id, slot2Id, slot3Id].join("|"));

  // Custom Patch Stage / WhiWa Token Buff Presets
  const [stagePresets, setStagePresets] = useState<SavedStageBuffPreset[]>([]);
  const [selectedPresetId, setSelectedPresetId] = useState<string>("");
  const [presetNameInput, setPresetNameInput] = useState<string>("");
  const [presetModeInput, setPresetModeInput] = useState<StageBuffPresetMode>("ToA");
  const [presetPatchInput, setPresetPatchInput] = useState<string>("2.8");
  const [isSavingPreset, setIsSavingPreset] = useState<boolean>(false);
  const [presetStatus, setPresetStatus] = useState<string | null>(null);
  const [presetError, setPresetError] = useState<IpcError | null>(null);

  // Simulation result
  const [isSimulating, setIsSimulating] = useState(false);
  const [simulationSummary, setSimulationSummary] = useState<RotationSummary | null>(null);
  const [simulationContext, setSimulationContext] = useState<SimulationContext | null>(null);
  const [simulationError, setSimulationError] = useState<IpcError | null>(null);

  // Track whether user manually changed team slots so hydration doesn't clobber edits
  const userTouchedSlotsRef = useRef(false);
  // Track whether buildWeaponId has already been hydrated once so selecting "" ("Aucune / Non scannée") is preserved
  const hasHydratedInitialWeaponRef = useRef(Boolean(buildWeaponId));

  const resonatorById = useMemo(
    () => new Map(resonators.map((res) => [res.id, res])),
    [resonators],
  );
  const resonatorNamesById = useMemo(
    () => Object.fromEntries(resonators.map((res) => [res.id, res.name])),
    [resonators],
  );
  const weaponById = useMemo(() => new Map(weapons.map((w) => [w.id, w])), [weapons]);
  const selectedBuildResonator = useMemo(
    () => resonatorById.get(buildResonatorId) ?? null,
    [buildResonatorId, resonatorById],
  );
  const compatibleBuildWeapons = useMemo(
    () => filterWeaponsForResonator(weapons, selectedBuildResonator),
    [selectedBuildResonator, weapons],
  );
  const buildByResonatorId = useMemo(
    () => new Map(builds.map((b) => [b.resonator_id, b])),
    [builds],
  );
  const selectedFloor = useMemo(
    () => toaFloors.find((floor) => floor.id === selectedFloorId) ?? null,
    [selectedFloorId, toaFloors],
  );
  const recommendedNegativeStatus = useMemo(
    () => detectRecommendedNegativeStatus([slot1Id, slot2Id, slot3Id]),
    [slot1Id, slot2Id, slot3Id],
  );
  const selectedNegativeStatusMeta = useMemo(
    () => NEGATIVE_STATUS_META_BY_KIND.get(negativeStatusKind) ?? NEGATIVE_STATUS_OPTIONS[0],
    [negativeStatusKind],
  );

  useEffect(() => {
    const teamSlotsKey = [slot1Id, slot2Id, slot3Id].join("|");
    if (prevTeamSlotsKeyRef.current === teamSlotsKey) {
      return;
    }
    prevTeamSlotsKeyRef.current = teamSlotsKey;
    if (recommendedNegativeStatus) {
      setNegativeStatusEnabled(true);
      setNegativeStatusKind(recommendedNegativeStatus.kind);
      setNegativeStatusStacks(String(recommendedNegativeStatus.stacks));
      setNegativeStatusTicks(String(recommendedNegativeStatus.ticks));
    } else {
      setNegativeStatusEnabled(false);
    }
  }, [recommendedNegativeStatus, slot1Id, slot2Id, slot3Id]);

  const handleNegativeStatusKindChange = (nextKind: NegativeStatusKind) => {
    setNegativeStatusKind(nextKind);
    const meta = NEGATIVE_STATUS_META_BY_KIND.get(nextKind);
    if (meta) {
      setNegativeStatusStacks(String(meta.defaultStacks));
      setNegativeStatusTicks(String(meta.defaultTicks));
    }
  };
  const teammateOutros = useMemo(() => {
    const seen = new Set<string>();
    const detected: Array<{
      id: string;
      name: string;
      note: string;
      buffs: ActiveBuffs;
      isTeamwide: boolean;
    }> = [];
    for (const id of [slot2Id, slot3Id]) {
      if (!id || id === slot1Id || seen.has(id)) {
        continue;
      }
      seen.add(id);
      const res = resonatorById.get(id);
      if (res?.outro_buff_note && res.outro_buffs) {
        detected.push({
          id: res.id,
          name: res.name,
          note: res.outro_buff_note,
          buffs: res.outro_buffs,
          isTeamwide: Boolean(res.outro_is_teamwide),
        });
      }
    }
    return detected;
  }, [resonatorById, slot1Id, slot2Id, slot3Id]);

  const applyFloorBuffs = useCallback((floor: ToaFloorDefinition | null | undefined) => {
    const defaults = extractFloorBuffDefaults(floor);
    setBuffAtkPct(String(defaults.atkPct));
    setBuffElemPct(String(defaults.elemPct));
    setBuffBasicPct(String(defaults.basicPct));
    setBuffHeavyPct(String(defaults.heavyPct));
    setBuffSkillPct(String(defaults.skillPct));
    setBuffLibPct(String(defaults.libPct));
    setBuffAmpPct(String(defaults.ampPct));
    setBuffDefIgnorePct(String(defaults.defIgnorePct));
    setBuffResShredPct(String(defaults.resShredPct));
  }, []);

  const applyStagePreset = (presetId: string) => {
    setSelectedPresetId(presetId);
    setPresetError(null);
    setPresetStatus(null);
    const matched = stagePresets.find((preset) => preset.id === presetId);
    if (!matched) {
      return;
    }
    setBuffAtkPct(String(decimalToPct(matched.buffs.atk_pct)));
    setBuffElemPct(String(decimalToPct(matched.buffs.elemental_dmg_bonus)));
    setBuffBasicPct(String(decimalToPct(matched.buffs.basic_dmg_bonus)));
    setBuffHeavyPct(String(decimalToPct(matched.buffs.heavy_dmg_bonus)));
    setBuffSkillPct(String(decimalToPct(matched.buffs.skill_dmg_bonus)));
    setBuffLibPct(String(decimalToPct(matched.buffs.liberation_dmg_bonus)));
    setBuffAmpPct(String(decimalToPct(matched.buffs.amplification_bonus)));
    setBuffDefIgnorePct(String(decimalToPct(matched.buffs.def_ignore)));
    setBuffResShredPct(String(decimalToPct(matched.buffs.res_shred)));
    setPresetNameInput(matched.name);
    setPresetModeInput(matched.mode);
    setPresetPatchInput(matched.patch_label);
    setPresetStatus(`Preset « ${matched.name} » appliqué aux champs de buffs.`);
  };

  const handleSaveStagePreset = async () => {
    setPresetError(null);
    setPresetStatus(null);
    const trimmedName = presetNameInput.trim();
    if (!trimmedName) {
      setPresetError({
        code: "INVALID_INPUT",
        message: "Indiquez un nom de preset avant d'enregistrer.",
      });
      return;
    }

    const parseBuff = (raw: string): number => {
      const parsed = Number(raw);
      return Number.isFinite(parsed) && parsed >= 0 ? parsed / 100 : 0;
    };
    const presetId = `preset-${presetModeInput.toLowerCase()}-${slugifyTeamName(trimmedName)}`;
    const preset: SavedStageBuffPreset = {
      id: presetId,
      name: trimmedName,
      mode: presetModeInput,
      patch_label: presetPatchInput.trim(),
      note: null,
      buffs: mergeActiveBuffs({
        atk_pct: parseBuff(buffAtkPct),
        elemental_dmg_bonus: parseBuff(buffElemPct),
        basic_dmg_bonus: parseBuff(buffBasicPct),
        heavy_dmg_bonus: parseBuff(buffHeavyPct),
        skill_dmg_bonus: parseBuff(buffSkillPct),
        liberation_dmg_bonus: parseBuff(buffLibPct),
        amplification_bonus: parseBuff(buffAmpPct),
        def_ignore: parseBuff(buffDefIgnorePct),
        res_shred: parseBuff(buffResShredPct),
      }),
    };

    setIsSavingPreset(true);
    try {
      const saved = await onUpsertCustomStageBuff(preset);
      await refreshStagePresets();
      setSelectedPresetId(saved.id);
      setPresetStatus(`Preset « ${saved.name} » enregistré (${saved.mode}).`);
      onNotify?.({
        tone: "success",
        title: "Preset de buffs enregistré",
        detail: `${saved.name} (${saved.mode})`,
      });
    } catch (err) {
      setPresetError(parseIpcError(err));
    } finally {
      setIsSavingPreset(false);
    }
  };

  const handleDeleteStagePreset = async () => {
    if (!selectedPresetId) {
      return;
    }
    setPresetError(null);
    setPresetStatus(null);
    const targetName =
      stagePresets.find((preset) => preset.id === selectedPresetId)?.name ?? selectedPresetId;
    setIsSavingPreset(true);
    try {
      await onDeleteCustomStageBuff(selectedPresetId);
      setSelectedPresetId("");
      setPresetNameInput("");
      await refreshStagePresets();
      setPresetStatus(`Preset « ${targetName} » supprimé.`);
    } catch (err) {
      setPresetError(parseIpcError(err));
    } finally {
      setIsSavingPreset(false);
    }
  };

  const refreshBuilds = useCallback(async () => {
    try {
      const items = await onListResonatorBuilds();
      setBuilds(items);
      onBuildsChanged?.(items);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setLoadError(parsed);
      }
    }
  }, [onBuildsChanged, onListResonatorBuilds]);

  const refreshTeams = useCallback(async () => {
    try {
      const items = await onListTeams();
      setTeams(items);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setLoadError(parsed);
      }
    }
  }, [onListTeams]);

  const refreshStagePresets = useCallback(async () => {
    try {
      const items = await onListCustomStageBuffs();
      setStagePresets(items);
    } catch {
      // Non-blocking outside desktop runtime.
    }
  }, [onListCustomStageBuffs]);

  const handleApplyMetaTemplate = () => {
    const template = META_TEAM_TEMPLATES.find((tpl) => tpl.id === selectedTemplateId);
    if (!template) {
      return;
    }
    userTouchedSlotsRef.current = true;
    setEditingTeamId(null);
    setTeamName(template.name);
    setSlot1Id(template.memberIds[0]);
    setSlot2Id(template.memberIds[1]);
    setSlot3Id(template.memberIds[2]);
    setTargetRotationSecs(String(template.targetRotationSecs));

    const er1 = resonatorById.get(template.memberIds[0])?.recommended_er_pct;
    const er2 = resonatorById.get(template.memberIds[1])?.recommended_er_pct;
    const er3 = resonatorById.get(template.memberIds[2])?.recommended_er_pct;
    if (typeof er1 === "number" && Number.isFinite(er1)) {
      setMinErSlot1(String(Math.round(er1)));
    }
    if (typeof er2 === "number" && Number.isFinite(er2)) {
      setMinErSlot2(String(Math.round(er2)));
    }
    if (typeof er3 === "number" && Number.isFinite(er3)) {
      setMinErSlot3(String(Math.round(er3)));
    }

    setTeamError(null);
    setTeamStatus(
      `Template Méta « ${template.name} » appliqué (rotation ${template.targetRotationSecs}s).`,
    );
  };

  useEffect(() => {
    if (externalEchoes !== undefined) {
      setLoadedEchoes(externalEchoes);
      return;
    }
    let active = true;
    onListEchoes()
      .then((items) => {
        if (active) {
          setLoadedEchoes(items);
        }
      })
      .catch(() => {
        // Non-blocking outside desktop runtime.
      });
    return () => {
      active = false;
    };
  }, [externalEchoes, onListEchoes]);

  useEffect(() => {
    setLoadError(null);
    void refreshBuilds();
    void refreshTeams();
    void refreshStagePresets();
  }, [refreshBuilds, refreshStagePresets, refreshTeams]);

  // Listen to passive Watch & Scan Roster events to refresh saved builds live.
  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenRoster: (() => void) | null = null;

    void listen<RosterScanResult>(SCANNER_ROSTER_DETECTED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      if (event.payload.saved_build) {
        setBuildResonatorId(event.payload.saved_build.resonator_id);
      }
      if (event.payload.updated) {
        setLiveRosterDetectedCount((prev) => prev + 1);
      }
      void refreshBuilds();
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenRoster = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside desktop runtime.
      });

    return () => {
      cancelled = true;
      unlistenRoster?.();
    };
  }, [refreshBuilds]);

  // Hydrate catalog defaults when catalog arrives asynchronously
  useEffect(() => {
    if (!buildResonatorId && resonators.length > 0) {
      setBuildResonatorId(resonators[0].id);
    }
  }, [buildResonatorId, resonators]);

  useEffect(() => {
    if (compatibleBuildWeapons.length === 0) {
      return;
    }
    if (!hasHydratedInitialWeaponRef.current) {
      hasHydratedInitialWeaponRef.current = true;
      if (!buildWeaponId) {
        setBuildWeaponId(compatibleBuildWeapons[0].id);
      }
      return;
    }
    if (
      buildWeaponId &&
      selectedBuildResonator?.weapon_type &&
      !compatibleBuildWeapons.some((weapon) => weapon.id === buildWeaponId)
    ) {
      setBuildWeaponId(compatibleBuildWeapons[0].id);
    }
  }, [buildWeaponId, compatibleBuildWeapons, selectedBuildResonator?.weapon_type]);

  useEffect(() => {
    if (
      toaFloors.length > 0 &&
      (!selectedFloorId || !toaFloors.some((floor) => floor.id === selectedFloorId))
    ) {
      setSelectedFloorId(toaFloors[0].id);
    }
  }, [selectedFloorId, toaFloors]);

  useEffect(() => {
    applyFloorBuffs(selectedFloor);
  }, [applyFloorBuffs, selectedFloor]);

  // Default team slots to saved builds (falling back to distinct catalog resonators) before user edits
  useEffect(() => {
    if (userTouchedSlotsRef.current || resonators.length === 0) {
      return;
    }
    const preferredIds: string[] = [];
    for (const saved of builds) {
      if (resonatorById.has(saved.resonator_id) && !preferredIds.includes(saved.resonator_id)) {
        preferredIds.push(saved.resonator_id);
      }
    }
    for (const res of resonators) {
      if (!preferredIds.includes(res.id)) {
        preferredIds.push(res.id);
      }
      if (preferredIds.length >= 3) {
        break;
      }
    }
    setSlot1Id(preferredIds[0] ?? "");
    setSlot2Id(preferredIds[1] ?? "");
    setSlot3Id(preferredIds[2] ?? "");
  }, [builds, resonatorById, resonators]);

  const handleSaveBuild = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setBuildError(null);
    setBuildStatus(null);

    if (!buildResonatorId) {
      setBuildError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un Résonateur avant d'enregistrer le build.",
      });
      return;
    }

    const parsedLevel = Math.round(Number(buildLevel));
    if (!Number.isFinite(parsedLevel) || parsedLevel < 1 || parsedLevel > 90) {
      setBuildError({
        code: "INVALID_INPUT",
        message: "Le niveau du Résonateur doit être compris entre 1 et 90.",
      });
      return;
    }

    const parsedWeaponLevel =
      buildWeaponLevel.trim() === "" ? 90 : Math.round(Number(buildWeaponLevel));
    const clampedWeaponLevel = Number.isFinite(parsedWeaponLevel)
      ? Math.min(90, Math.max(1, parsedWeaponLevel))
      : 90;

    const build: SavedResonatorBuild = {
      id: `build-${buildResonatorId}`,
      resonator_id: buildResonatorId,
      level: parsedLevel,
      sequence_node: buildSequence,
      weapon_id: buildWeaponId || null,
      weapon_rank: buildWeaponRank,
      weapon_level: clampedWeaponLevel,
      forte_levels: [...buildForteLevels] as [number, number, number, number, number],
      forte_bonus_nodes_unlocked: Math.min(10, Math.max(0, Math.round(buildForteBonusNodes))),
      updated_at: new Date().toISOString(),
    };

    setIsSavingBuild(true);
    try {
      await onUpsertResonatorBuild(build);
      await refreshBuilds();
      const resName = resonatorById.get(buildResonatorId)?.name ?? buildResonatorId;
      setBuildStatus(`Build enregistré pour ${resName} (Lv.${parsedLevel} · S${buildSequence}).`);
      onNotify?.({
        tone: "success",
        title: "Build enregistré",
        detail: `${resName} (Lv.${parsedLevel} · S${buildSequence})`,
      });
    } catch (err) {
      setBuildError(parseIpcError(err));
    } finally {
      setIsSavingBuild(false);
    }
  };

  const handleBuildForteLevelChange = (index: number, rawValue: number) => {
    const clamped = Number.isFinite(rawValue) ? Math.min(10, Math.max(1, Math.round(rawValue))) : 1;
    setBuildForteLevels((prev) => {
      const next: [number, number, number, number, number] = [...prev];
      next[index] = clamped;
      return next;
    });
  };

  const handleEditBuild = (build: SavedResonatorBuild) => {
    hasHydratedInitialWeaponRef.current = true;
    setBuildResonatorId(build.resonator_id);
    setBuildLevel(String(build.level));
    setBuildSequence(build.sequence_node);
    setBuildWeaponId(build.weapon_id ?? "");
    setBuildWeaponRank(build.weapon_rank);
    setBuildWeaponLevel(String(build.weapon_level ?? 90));
    setBuildForteLevels(
      build.forte_levels && build.forte_levels.length === 5
        ? [
            build.forte_levels[0],
            build.forte_levels[1],
            build.forte_levels[2],
            build.forte_levels[3],
            build.forte_levels[4],
          ]
        : [...DEFAULT_FORTE_LEVELS],
    );
    setBuildForteBonusNodes(build.forte_bonus_nodes_unlocked ?? 0);
    setBuildStatus(null);
    setBuildError(null);
    setIsBuildFormOpen(true);
  };

  const handleDeleteBuild = async (build: SavedResonatorBuild) => {
    setDeletingBuildId(build.id);
    setBuildError(null);
    setBuildStatus(null);
    try {
      await onDeleteResonatorBuild(build.id);
      await refreshBuilds();
      const resName = resonatorById.get(build.resonator_id)?.name ?? build.resonator_id;
      setBuildStatus(`Build supprimé pour ${resName}.`);
      onNotify?.({
        tone: "info",
        title: "Build supprimé",
        detail: resName,
      });
    } catch (err) {
      setBuildError(parseIpcError(err));
    } finally {
      setDeletingBuildId(null);
      setConfirmDeleteBuildId(null);
    }
  };

  const handleQuickSaveBuild = useCallback(
    async (build: SavedResonatorBuild) => {
      await onUpsertResonatorBuild(build);
      await refreshBuilds();
      const resName = resonatorById.get(build.resonator_id)?.name ?? build.resonator_id;
      onNotify?.({
        tone: "success",
        title: "Build mis à jour",
        detail: `${resName} (Lv.${build.level} · S${build.sequence_node})`,
      });
    },
    [onNotify, onUpsertResonatorBuild, refreshBuilds, resonatorById],
  );

  const handleSaveTeam = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setTeamError(null);
    setTeamStatus(null);

    const trimmedName = teamName.trim();
    if (!trimmedName) {
      setTeamError({
        code: "INVALID_INPUT",
        message: "Indiquez un nom d'équipe avant d'enregistrer.",
      });
      return;
    }

    const rawSlots = [slot1Id, slot2Id, slot3Id].filter(Boolean);
    if (rawSlots.length === 0) {
      setTeamError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins un Résonateur dans l'équipe.",
      });
      return;
    }

    if (new Set(rawSlots).size !== rawSlots.length) {
      setTeamError({
        code: "INVALID_INPUT",
        message: "Chaque slot d'équipe doit contenir un Résonateur différent.",
      });
      return;
    }

    const parsedRotation = Number(targetRotationSecs);
    if (!Number.isFinite(parsedRotation) || parsedRotation <= 0) {
      setTeamError({
        code: "INVALID_INPUT",
        message: "La durée de rotation cible (s) doit être strictement positive.",
      });
      return;
    }

    const teamId = editingTeamId ?? `team-${slugifyTeamName(trimmedName)}`;
    const team: SavedTeam = {
      id: teamId,
      name: trimmedName,
      member_ids: rawSlots,
      target_rotation_secs: parsedRotation,
      updated_at: new Date().toISOString(),
    };

    setIsSavingTeam(true);
    try {
      await onUpsertTeam(team);
      setEditingTeamId(teamId);
      await refreshTeams();
      setTeamStatus(`Équipe « ${trimmedName} » enregistrée (${rawSlots.length} perso(s)).`);
      onNotify?.({
        tone: "success",
        title: "Équipe enregistrée",
        detail: `${trimmedName} (${rawSlots.length} perso(s))`,
      });
    } catch (err) {
      setTeamError(parseIpcError(err));
    } finally {
      setIsSavingTeam(false);
    }
  };

  const loadTeamIntoForm = (team: SavedTeam) => {
    userTouchedSlotsRef.current = true;
    setEditingTeamId(team.id);
    setTeamName(team.name);
    setSlot1Id(team.member_ids[0] ?? "");
    setSlot2Id(team.member_ids[1] ?? "");
    setSlot3Id(team.member_ids[2] ?? "");
    setTargetRotationSecs(String(team.target_rotation_secs));
    setTeamError(null);
    setTeamStatus(`Équipe « ${team.name} » chargée dans le simulateur.`);
  };

  const handleSaveRecommendedTeam = useCallback(
    async (recommended: RecommendedTeamSummary) => {
      const memberIds = recommended.members.map((member) => member.resonator_id);
      const trimmedName = recommended.suggested_name.trim() || "Équipe recommandée";
      const teamId = `team-${slugifyTeamName(trimmedName)}`;
      const rotationSecs = Number.isFinite(recommended.rotation_secs)
        ? Math.max(1, Number(recommended.rotation_secs.toFixed(1)))
        : 25;

      const team: SavedTeam = {
        id: teamId,
        name: trimmedName,
        member_ids: memberIds,
        target_rotation_secs: rotationSecs,
        updated_at: new Date().toISOString(),
      };

      await onUpsertTeam(team);
      await refreshTeams();
      onNotify?.({
        tone: "success",
        title: "Équipe recommandée sauvegardée",
        detail: `${trimmedName} (${memberIds.length} perso(s) · ${rotationSecs}s)`,
      });
    },
    [onNotify, onUpsertTeam, refreshTeams],
  );

  const handleDeleteTeam = async (team: SavedTeam) => {
    setDeletingTeamId(team.id);
    setTeamError(null);
    setTeamStatus(null);
    try {
      await onDeleteTeam(team.id);
      if (editingTeamId === team.id) {
        setEditingTeamId(null);
      }
      await refreshTeams();
      setTeamStatus(`Équipe « ${team.name} » supprimée.`);
      onNotify?.({
        tone: "info",
        title: "Équipe supprimée",
        detail: team.name,
      });
    } catch (err) {
      setTeamError(parseIpcError(err));
    } finally {
      setDeletingTeamId(null);
      setConfirmDeleteTeamId(null);
    }
  };

  const resolveWeaponForResonator = (resonatorId: string): WeaponStats => {
    const savedBuild = buildByResonatorId.get(resonatorId);
    if (savedBuild?.weapon_id) {
      const weaponDef = weaponById.get(savedBuild.weapon_id);
      if (weaponDef) {
        const stats = getWeaponStatsForRank(weaponDef, savedBuild.weapon_rank);
        if (stats) {
          return stats;
        }
      }
    }
    const compatible = filterWeaponsForResonator(weapons, resonatorById.get(resonatorId));
    const fallbackDef = compatible[0];
    if (fallbackDef) {
      return getWeaponStatsForRank(fallbackDef, 1) ?? FALLBACK_WEAPON_STATS;
    }
    return FALLBACK_WEAPON_STATS;
  };

  const runTeamSimulation = async (override?: {
    teamId: string;
    teamName: string;
    slotIds: [string, string, string];
    rotationSecs: number;
  }) => {
    setSimulationError(null);
    setSimulationSummary(null);

    const activeSlotIds = override ? override.slotIds : ([slot1Id, slot2Id, slot3Id] as const);
    const activeTeamName = (override ? override.teamName : teamName).trim() || "Équipe WuWa";
    const activeTeamId =
      override?.teamId ?? editingTeamId ?? `team-${slugifyTeamName(activeTeamName)}`;
    const parsedRotation = override ? override.rotationSecs : Number(targetRotationSecs);

    if (!Number.isFinite(parsedRotation) || parsedRotation <= 0) {
      setSimulationError({
        code: "INVALID_INPUT",
        message: "La durée de rotation cible (s) doit être strictement positive.",
      });
      return;
    }

    const slotErInputs = [Number(minErSlot1), Number(minErSlot2), Number(minErSlot3)];
    const chosenMembers: Array<{ res: ResonatorDefinition; minEr: number }> = [];
    const seenIds = new Set<string>();

    for (let i = 0; i < activeSlotIds.length; i += 1) {
      const id = activeSlotIds[i];
      if (!id) {
        continue;
      }
      if (seenIds.has(id)) {
        setSimulationError({
          code: "INVALID_INPUT",
          message: "Impossible de simuler : un même Résonateur est présent dans plusieurs slots.",
        });
        return;
      }
      const resDef = resonatorById.get(id);
      if (!resDef) {
        continue;
      }
      seenIds.add(id);
      const rawEr = slotErInputs[i];
      const effectiveEr = Number.isFinite(rawEr) && rawEr >= 100 ? rawEr / 100 : 1.0;
      chosenMembers.push({ res: resDef, minEr: effectiveEr });
    }

    if (chosenMembers.length === 0) {
      setSimulationError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins un Résonateur du catalogue pour simuler la rotation.",
      });
      return;
    }

    const parseBuff = (raw: string): number => {
      const parsed = Number(raw);
      return Number.isFinite(parsed) && parsed >= 0 ? parsed / 100 : 0;
    };

    const editableStepBuffs: Partial<ActiveBuffs> = {
      atk_pct: parseBuff(buffAtkPct),
      elemental_dmg_bonus: parseBuff(buffElemPct),
      basic_dmg_bonus: parseBuff(buffBasicPct),
      heavy_dmg_bonus: parseBuff(buffHeavyPct),
      skill_dmg_bonus: parseBuff(buffSkillPct),
      liberation_dmg_bonus: parseBuff(buffLibPct),
      amplification_bonus: parseBuff(buffAmpPct),
      def_ignore: parseBuff(buffDefIgnorePct),
      res_shred: parseBuff(buffResShredPct),
    };

    const members: TeamMemberBuild[] = chosenMembers.map(({ res, minEr }) => {
      const savedBuild = buildByResonatorId.get(res.id);
      const weaponStats = resolveWeaponForResonator(res.id);
      const lockedEchoes = getLockedEchoesForResonator(loadedEchoes, res).slice(0, 5);
      return {
        resonator: {
          ...res.base_stats_lvl90,
          level: savedBuild?.level ?? res.base_stats_lvl90.level,
        },
        weapon: weaponStats,
        echoes: lockedEchoes,
        min_energy_regen: minEr,
      };
    });

    const leadElement = chosenMembers[0].res.element;
    const baseResistance = selectedFloor ? (selectedFloor.resistances[leadElement] ?? 0.1) : 0.1;

    const steps = chosenMembers.flatMap(({ res: target }, targetIdx) => {
      const appliedOutros: Array<Partial<ActiveBuffs> | null> = [];
      if (applyTeammateOutros) {
        chosenMembers.forEach(({ res: source }, srcIdx) => {
          if (srcIdx === targetIdx) {
            return;
          }
          // Teamwide Outros (e.g. Shorekeeper, Verina) buff every teammate;
          // swap-cancel Outros apply along the standard Slot 3 -> Slot 2 -> Slot 1 chain.
          const appliesToTarget = Boolean(source.outro_is_teamwide) || srcIdx === targetIdx + 1;
          if (!appliesToTarget) {
            return;
          }
          appliedOutros.push(filterOutroBuffsForTarget(source, target));
        });
      }

      // Compute enemy elemental RES per member using their own element rather than Slot 1's element.
      // Because wuwa-domain calculates total_res = enemy.base_resistance - step_buffs.res_shred,
      // adjusting step res_shred by (baseResistance - memberResistance) yields exact per-member RES.
      const memberResistance = selectedFloor
        ? (selectedFloor.resistances[target.element] ?? 0.1)
        : 0.1;
      const memberResAdjustment: Partial<ActiveBuffs> | null =
        Math.abs(baseResistance - memberResistance) > 1e-9
          ? { res_shred: baseResistance - memberResistance }
          : null;

      const memberStepBuffs = mergeActiveBuffs(
        editableStepBuffs,
        ...appliedOutros,
        memberResAdjustment,
      );
      return buildRotationStepsForResonator(target, memberStepBuffs);
    });

    // DEF Ignore and RES Shred are passed via step_buffs (additive in wuwa-domain),
    // so keep enemy.def_ignore and enemy.resistance_shred at 0 to avoid double-counting.
    const enemy: EnemyProfile = {
      level: selectedFloor?.enemy_level ?? 100,
      base_resistance: baseResistance,
      resistance_shred: 0,
      def_ignore: 0,
      def_reduction: 0,
    };

    const memberSequencesList = chosenMembers.map(
      ({ res }) => buildByResonatorId.get(res.id)?.sequence_node ?? 0,
    );
    const memberSequencesMap: Record<string, number> = {};
    chosenMembers.forEach(({ res }, idx) => {
      memberSequencesMap[res.id] = memberSequencesList[idx];
    });

    const overrideRecommendedStatus = override
      ? detectRecommendedNegativeStatus(override.slotIds)
      : null;
    const effectiveStatusEnabled = override
      ? Boolean(overrideRecommendedStatus)
      : negativeStatusEnabled;
    const effectiveStatusKind: NegativeStatusKind =
      override && overrideRecommendedStatus ? overrideRecommendedStatus.kind : negativeStatusKind;
    const effectiveStatusStacksRaw =
      override && overrideRecommendedStatus
        ? overrideRecommendedStatus.stacks
        : Number(negativeStatusStacks);
    const effectiveStatusTicksRaw =
      override && overrideRecommendedStatus
        ? overrideRecommendedStatus.ticks
        : Number(negativeStatusTicks);

    let negativeStatusProcs: NegativeStatusProcSpec[] | undefined;
    if (effectiveStatusEnabled) {
      const clampedStacks = Number.isFinite(effectiveStatusStacksRaw)
        ? Math.max(1, Math.min(10, Math.round(effectiveStatusStacksRaw)))
        : 1;
      const clampedTicks = Number.isFinite(effectiveStatusTicksRaw)
        ? Math.max(1, Math.round(effectiveStatusTicksRaw))
        : 1;
      const statusMeta = NEGATIVE_STATUS_META_BY_KIND.get(effectiveStatusKind);
      const statusElement = statusMeta?.element ?? leadElement;
      const statusEnemyResistance = selectedFloor
        ? (selectedFloor.resistances[statusElement] ?? 0.1)
        : 0.1;
      const matchingMember = members.find((m) => m.resonator.element === statusElement);
      const applicatorLevel = matchingMember?.resonator.level ?? members[0]?.resonator.level ?? 90;

      negativeStatusProcs = [
        {
          kind: effectiveStatusKind,
          applicator_level: applicatorLevel,
          stacks: clampedStacks,
          ticks: clampedTicks,
          status_amplification: parseBuff(negativeStatusAmpPct),
          enemy_resistance: statusEnemyResistance,
        },
      ];
    }

    const input: TeamRotationInput = {
      name: activeTeamName,
      target_duration_secs: parsedRotation,
      members,
      steps,
      enemy,
      toa_target: selectedFloor
        ? {
            total_hp: selectedFloor.total_hp,
            time_limit_secs: selectedFloor.three_star_time_limit_secs,
          }
        : null,
      apply_loadout_passives: applyLoadoutPassives,
      member_sequences: memberSequencesList,
      ...(negativeStatusProcs ? { negative_status_procs: negativeStatusProcs } : {}),
    };

    const memberNames: [string, string, string] = [
      chosenMembers[0]?.res.name ?? "Slot 1",
      chosenMembers[1]?.res.name ?? "Slot 2",
      chosenMembers[2]?.res.name ?? "Slot 3",
    ];

    setIsSimulating(true);
    try {
      const summary = await onEvaluateTeamRotation(input);
      setSimulationSummary(summary);
      setSimulationContext({
        teamId: activeTeamId,
        teamName: activeTeamName,
        floorId: selectedFloorId || null,
        memberNames,
        memberSequences: memberSequencesMap,
      });
    } catch (err) {
      setSimulationError(parseIpcError(err));
    } finally {
      setIsSimulating(false);
    }
  };

  const handleSimulateSavedTeam = async (team: SavedTeam) => {
    loadTeamIntoForm(team);
    await runTeamSimulation({
      teamId: team.id,
      teamName: team.name,
      slotIds: [team.member_ids[0] ?? "", team.member_ids[1] ?? "", team.member_ids[2] ?? ""],
      rotationSecs: team.target_rotation_secs,
    });
  };

  const handleSendPresetToTelemetry = () => {
    if (!simulationSummary || !simulationContext || !onSendTeamToTelemetry) {
      return;
    }
    onSendTeamToTelemetry({
      teamId: simulationContext.teamId,
      teamName: simulationContext.teamName,
      floorId: simulationContext.floorId,
      theoreticalTeamDps: simulationSummary.team_dps,
      targetRotationSecs: simulationSummary.duration_secs,
      memberNames: simulationContext.memberNames,
    });
  };

  const handleRefreshEchoesAfterTeamEquip = useCallback(async () => {
    try {
      const refreshed = await onListEchoes();
      setLoadedEchoes(refreshed);
      onEchoesChanged?.(refreshed);
    } catch {
      // Non-blocking refresh outside desktop runtime.
    }
  }, [onEchoesChanged, onListEchoes]);

  const handleEquipTeamEchoLoadoutsWithNotify = useCallback(
    async (assignments: TeamEquipAssignment[]) => {
      const count = await onEquipTeamEchoLoadouts(assignments);
      onNotify?.({
        tone: "success",
        title: "Loadouts d'équipe équipés",
        detail: `${count} écho(s) verrouillé(s)`,
      });
      return count;
    },
    [onEquipTeamEchoLoadouts, onNotify],
  );

  const handleImportToaCycleJson = useCallback(
    async (jsonPayload: string): Promise<ToaFloorDefinition[]> => {
      const updatedFloors = await onImportToaCycleJson(jsonPayload);
      setLocalToaCycleOverride({
        sourceFloors: catalog?.toa_floors,
        sourceCustomActive: catalog?.custom_toa_cycle_active,
        floors: updatedFloors,
        customActive: true,
      });
      if (
        updatedFloors.length > 0 &&
        !updatedFloors.some((floor) => floor.id === selectedFloorId)
      ) {
        setSelectedFloorId(updatedFloors[0].id);
      }
      onNotify?.({
        tone: "success",
        title: "Cycle ToA importé",
        detail: `${updatedFloors.length} étage(s) chargé(s)`,
      });
      return updatedFloors;
    },
    [
      catalog?.custom_toa_cycle_active,
      catalog?.toa_floors,
      onImportToaCycleJson,
      onNotify,
      selectedFloorId,
    ],
  );

  const handleResetToaCycle = useCallback(async (): Promise<ToaFloorDefinition[]> => {
    const restoredFloors = await onResetToaCycle();
    setLocalToaCycleOverride({
      sourceFloors: catalog?.toa_floors,
      sourceCustomActive: catalog?.custom_toa_cycle_active,
      floors: restoredFloors,
      customActive: false,
    });
    if (
      restoredFloors.length > 0 &&
      !restoredFloors.some((floor) => floor.id === selectedFloorId)
    ) {
      setSelectedFloorId(restoredFloors[0].id);
    }
    onNotify?.({
      tone: "info",
      title: "Cycle ToA réinitialisé",
      detail: `${restoredFloors.length} étage(s) intégré(s)`,
    });
    return restoredFloors;
  }, [
    catalog?.custom_toa_cycle_active,
    catalog?.toa_floors,
    onNotify,
    onResetToaCycle,
    selectedFloorId,
  ]);

  const selectedMetaTemplate = useMemo(
    () =>
      META_TEAM_TEMPLATES.find((tpl) => tpl.id === selectedTemplateId) ?? META_TEAM_TEMPLATES[0],
    [selectedTemplateId],
  );

  return (
    <div className="page-stack">
      <div
        className="subtab-bar"
        role="tablist"
        aria-label="Sections Persos et Équipes"
        data-testid="roster-subtab-bar"
      >
        <button
          id="roster-subtab-recommender"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "recommender"}
          aria-controls="roster-subpanel-recommender"
          className={`subtab-button ${activeSubTab === "recommender" ? "subtab-button--active" : ""}`}
          data-testid="roster-subtab-recommender"
          onClick={() => setActiveSubTab("recommender")}
        >
          <span>Meilleures Teams</span>
        </button>

        <button
          id="roster-subtab-roster"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "roster"}
          aria-controls="roster-subpanel-roster"
          className={`subtab-button ${activeSubTab === "roster" ? "subtab-button--active" : ""}`}
          data-testid="roster-subtab-roster"
          onClick={() => setActiveSubTab("roster")}
        >
          <span>Mes Persos ({builds.length})</span>
        </button>

        <button
          id="roster-subtab-account"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "account"}
          aria-controls="roster-subpanel-account"
          className={`subtab-button ${activeSubTab === "account" ? "subtab-button--active" : ""}`}
          data-testid="roster-subtab-account"
          onClick={() => setActiveSubTab("account")}
        >
          <span>Armes &amp; Import Vidéo</span>
        </button>

        <span className="subtab-divider" aria-hidden="true" />

        <button
          id="roster-subtab-teams"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "teams"}
          aria-controls="roster-subpanel-teams"
          className={`subtab-button subtab-button--secondary ${
            activeSubTab === "teams" ? "subtab-button--active" : ""
          }`}
          data-testid="roster-subtab-teams"
          onClick={() => setActiveSubTab("teams")}
        >
          <span>Simulateur Manuel ({teams.length})</span>
        </button>

        <button
          id="roster-subtab-toa"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "toa"}
          aria-controls="roster-subpanel-toa"
          className={`subtab-button subtab-button--secondary ${
            activeSubTab === "toa" ? "subtab-button--active" : ""
          }`}
          data-testid="roster-subtab-toa"
          onClick={() => setActiveSubTab("toa")}
        >
          <span>Vigor ToA</span>
        </button>
      </div>

      {loadError && (
        <div className="error-banner" role="alert">
          <span className="error-code">{loadError.code}</span>
          <span>{loadError.message}</span>
        </div>
      )}

      {activeSubTab === "roster" && (
        <div
          id="roster-subpanel-roster"
          role="tabpanel"
          aria-labelledby="roster-subtab-roster"
          className="page-stack"
        >
          {/* Section A — Mes Persos (Builds sauvegardés) */}
          <section className="card card-wide" aria-labelledby="roster-builds-heading">
            <div className="section-header-row">
              <div>
                <h2 id="roster-builds-heading" className="card-title">
                  Mes Résonateurs (Builds sauvegardés)
                </h2>
                <p className="card-description">
                  Niveau, Séquence (S0–S6), arme (R1–R5) et Échos verrouillés par personnage.
                </p>
              </div>
              <div className="roster-header-controls">
                <fieldset
                  className="roster-view-toggle"
                  aria-label="Mode d'affichage des builds"
                  data-testid="roster-view-toggle"
                >
                  <button
                    type="button"
                    className={`btn btn-sm ${rosterViewMode === "cards" ? "btn-primary" : ""}`}
                    aria-pressed={rosterViewMode === "cards"}
                    data-testid="roster-view-cards"
                    onClick={() => setRosterViewMode("cards")}
                  >
                    Vue Cartes
                  </button>
                  <button
                    type="button"
                    className={`btn btn-sm ${rosterViewMode === "table" ? "btn-primary" : ""}`}
                    aria-pressed={rosterViewMode === "table"}
                    data-testid="roster-view-table"
                    onClick={() => setRosterViewMode("table")}
                  >
                    Tableau Édition Rapide
                  </button>
                </fieldset>
                <span className="badge-sonata">{builds.length} build(s)</span>
              </div>
            </div>

            {builds.length === 0 ? (
              <p className="empty-state">
                Aucun build sauvegardé — ajoutez un personnage ci-dessous ou lancez un Scan 0-Touch.
              </p>
            ) : rosterViewMode === "table" ? (
              <RosterQuickEditTable
                builds={builds}
                catalog={catalog}
                onSaveBuild={handleQuickSaveBuild}
              />
            ) : (
              <div className="roster-cards-grid" data-testid="saved-builds-list">
                {builds.map((build) => {
                  const resDef = resonatorById.get(build.resonator_id);
                  const weaponDef = build.weapon_id ? weaponById.get(build.weapon_id) : undefined;
                  const lockedEchoes = resDef
                    ? getLockedEchoesForResonator(loadedEchoes, resDef)
                    : loadedEchoes.filter(
                        (echo) =>
                          echo.locked_by_resonator?.trim().toLowerCase() ===
                          build.resonator_id.trim().toLowerCase(),
                      );
                  const resonatorName = resDef?.name ?? build.resonator_id;

                  return (
                    <article
                      key={build.id}
                      className="roster-build-card"
                      data-testid={`build-card-${build.resonator_id}`}
                    >
                      <div className="roster-card-header">
                        <div className="resonator-card-head">
                          <ResonatorAvatar
                            resonatorId={build.resonator_id}
                            name={resonatorName}
                            element={resDef?.element ?? "Spectro"}
                            rarity={resDef?.rarity ?? 5}
                            size={40}
                          />
                          <div className="resonator-card-head-text">
                            <div className="resonator-card-title-row">
                              <h3 className="echo-card-title">{resonatorName}</h3>
                              {resDef?.rarity && <RarityBadge rarity={resDef.rarity} compact />}
                            </div>
                            <div className="badge-row">
                              {resDef && (
                                <span
                                  className={`elem-badge ${getElementToneClass(resDef.element)}`}
                                  data-testid={`build-element-badge-${build.resonator_id}`}
                                >
                                  <ElementIcon element={resDef.element} size={13} />
                                  <span>{resDef.element}</span>
                                </span>
                              )}
                              {resDef?.weapon_type && (
                                <span className="badge-cost badge-icon-inline">
                                  <WeaponTypeIcon weaponType={resDef.weapon_type} size={12} />
                                  <span>{resDef.weapon_type}</span>
                                </span>
                              )}
                              <span className="badge-cost">
                                Lv.{build.level} · S{build.sequence_node}
                              </span>
                              {build.forte_levels && (
                                <span
                                  className="badge-sonata"
                                  data-testid={`build-forte-badge-${build.resonator_id}`}
                                >
                                  Forte {build.forte_levels.join("/")} ·{" "}
                                  {build.forte_bonus_nodes_unlocked ?? 0}/10 nœuds
                                </span>
                              )}
                            </div>
                          </div>
                        </div>
                      </div>

                      <div className="roster-card-meta">
                        <div>
                          <span className="kv-label">Arme</span>
                          {weaponDef ? (
                            <strong className="weapon-row-main">
                              <WeaponTypeIcon weaponType={weaponDef.weapon_type} size={14} />
                              <span>
                                {`${weaponDef.name} · Lv.${build.weapon_level ?? 90} R${build.weapon_rank}`}
                              </span>
                              <RarityBadge rarity={weaponDef.rarity} compact />
                            </strong>
                          ) : build.weapon_id ? (
                            <strong>
                              {`${build.weapon_id} · Lv.${build.weapon_level ?? 90} R${build.weapon_rank}`}
                            </strong>
                          ) : (
                            <span
                              className="badge-unscanned-weapon"
                              data-testid={`build-weapon-unscanned-${build.resonator_id}`}
                            >
                              Arme non scannée
                            </span>
                          )}
                        </div>
                        <div>
                          <span className="kv-label">Échos verrouillés</span>
                          <span
                            className={
                              lockedEchoes.length >= 5 ? "badge-zero-touch" : "badge-locked"
                            }
                            data-testid={`build-echo-count-${build.resonator_id}`}
                          >
                            {lockedEchoes.length} / 5 Écho(s)
                          </span>
                        </div>
                      </div>

                      <div className="roster-card-actions">
                        {confirmDeleteBuildId === build.id ? (
                          <div
                            className="echo-delete-confirm"
                            data-testid={`confirm-delete-build-${build.resonator_id}`}
                          >
                            <button
                              type="button"
                              className="btn btn-sm btn-danger"
                              aria-label={`Confirmer la suppression du build ${resonatorName}`}
                              onClick={() => void handleDeleteBuild(build)}
                              disabled={deletingBuildId === build.id}
                            >
                              {deletingBuildId === build.id ? "Suppression..." : "Confirmer"}
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm"
                              aria-label={`Annuler la suppression du build ${resonatorName}`}
                              onClick={() => setConfirmDeleteBuildId(null)}
                              disabled={deletingBuildId === build.id}
                            >
                              Annuler
                            </button>
                          </div>
                        ) : (
                          <>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => handleEditBuild(build)}
                            >
                              Modifier
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm btn-danger"
                              aria-label={`Supprimer le build ${resonatorName}`}
                              onClick={() => setConfirmDeleteBuildId(build.id)}
                              disabled={deletingBuildId === build.id}
                            >
                              Supprimer
                            </button>
                          </>
                        )}
                      </div>
                    </article>
                  );
                })}
              </div>
            )}

            <details
              className="expert-drawer field-spaced"
              open={isBuildFormOpen}
              onToggle={(e) => setIsBuildFormOpen(e.currentTarget.open)}
              data-testid="roster-build-form-drawer"
            >
              <summary className="expert-drawer-summary">
                <span className="expert-drawer-title">+ Ajouter / Modifier un Perso</span>
              </summary>
              <div className="expert-drawer-body">
                <form onSubmit={(e) => void handleSaveBuild(e)}>
                  <div className="form-grid">
                    <div className="field">
                      <label htmlFor="build-resonator">Résonateur</label>
                      <select
                        id="build-resonator"
                        value={buildResonatorId}
                        onChange={(e) => setBuildResonatorId(e.target.value)}
                      >
                        {resonators.length === 0 ? (
                          <option value="">Catalogue non chargé</option>
                        ) : (
                          resonators.map((res) => (
                            <option key={res.id} value={res.id}>
                              {res.name} ({res.element})
                            </option>
                          ))
                        )}
                      </select>
                    </div>

                    <div className="field">
                      <label htmlFor="build-level">Niveau (1–90)</label>
                      <input
                        id="build-level"
                        type="number"
                        min={1}
                        max={90}
                        value={buildLevel}
                        onChange={(e) => setBuildLevel(e.target.value)}
                      />
                    </div>

                    <div className="field">
                      <label htmlFor="build-sequence">Séquence (S0–S6)</label>
                      <select
                        id="build-sequence"
                        value={buildSequence}
                        onChange={(e) => setBuildSequence(Number(e.target.value))}
                      >
                        {SEQUENCE_NODES.map((node) => (
                          <option key={node} value={node}>
                            S{node}
                          </option>
                        ))}
                      </select>
                    </div>

                    <div className="field field-span-2">
                      <label htmlFor="build-weapon">Arme</label>
                      <select
                        id="build-weapon"
                        value={buildWeaponId}
                        onChange={(e) => {
                          hasHydratedInitialWeaponRef.current = true;
                          setBuildWeaponId(e.target.value);
                        }}
                      >
                        <option value="">Aucune / Non scannée</option>
                        {compatibleBuildWeapons.map((weapon) => (
                          <option key={weapon.id} value={weapon.id}>
                            {weapon.name} ({weapon.weapon_type})
                          </option>
                        ))}
                      </select>
                    </div>

                    <div className="field">
                      <label htmlFor="build-weapon-rank">Rang d'arme (R1–R5)</label>
                      <select
                        id="build-weapon-rank"
                        value={buildWeaponRank}
                        onChange={(e) => setBuildWeaponRank(Number(e.target.value))}
                      >
                        {WEAPON_RANKS.map((rank) => (
                          <option key={rank} value={rank}>
                            R{rank}
                          </option>
                        ))}
                      </select>
                    </div>

                    <div className="field">
                      <label htmlFor="build-weapon-level">Niv. arme</label>
                      <input
                        id="build-weapon-level"
                        type="number"
                        min={1}
                        max={90}
                        value={buildWeaponLevel}
                        onChange={(e) => setBuildWeaponLevel(e.target.value)}
                      />
                    </div>
                  </div>

                  <div className="manual-substat-slots" data-testid="build-forte-fields">
                    <div className="manual-substat-slots-header">
                      <strong>Forte — Compétences (1–10) &amp; Nœuds bonus (0–10)</strong>
                      <span className="text-muted">
                        Forte {buildForteLevels.join("/")} · {buildForteBonusNodes}/10 nœuds
                      </span>
                    </div>
                    <div
                      style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(105px, 1fr))",
                        gap: "8px",
                      }}
                    >
                      {FORTE_SKILL_LABELS.map((skillLabel, idx) => (
                        <div key={skillLabel} className="field">
                          <label htmlFor={`build-forte-skill-${idx}`}>{skillLabel}</label>
                          <select
                            id={`build-forte-skill-${idx}`}
                            value={buildForteLevels[idx]}
                            onChange={(e) =>
                              handleBuildForteLevelChange(idx, Number(e.target.value))
                            }
                          >
                            {FORTE_SKILL_LEVELS.map((lvl) => (
                              <option key={lvl} value={lvl}>
                                {lvl}
                              </option>
                            ))}
                          </select>
                        </div>
                      ))}
                      <div className="field">
                        <label htmlFor="build-forte-bonus-nodes">Nœuds bonus</label>
                        <select
                          id="build-forte-bonus-nodes"
                          value={buildForteBonusNodes}
                          onChange={(e) => setBuildForteBonusNodes(Number(e.target.value))}
                        >
                          {FORTE_BONUS_NODE_COUNTS.map((count) => (
                            <option key={count} value={count}>
                              {count}/10
                            </option>
                          ))}
                        </select>
                      </div>
                    </div>
                  </div>

                  {buildStatus && (
                    <div className="success-banner" aria-live="polite">
                      {buildStatus}
                    </div>
                  )}

                  {buildError && (
                    <div className="error-banner" role="alert">
                      <span className="error-code">{buildError.code}</span>
                      <span>{buildError.message}</span>
                    </div>
                  )}

                  <div className="form-footer">
                    <button type="submit" className="btn btn-primary" disabled={isSavingBuild}>
                      {isSavingBuild ? "Enregistrement..." : "Enregistrer le build"}
                    </button>
                  </div>
                </form>
              </div>
            </details>
          </section>

          {/* Section 0 — 0-Touch Passive Resonator & Weapon Scanner + Community JSON Importer */}
          <RosterScannerSection
            activeResonatorId={buildResonatorId}
            resonatorNamesById={resonatorNamesById}
            liveDetectedCount={liveRosterDetectedCount}
            defaultExpanded={expandRosterScanner ?? true}
            expandRequestKey={expandRosterScannerKey}
            onScanScreenRosterOnce={onScanScreenRosterOnce}
            onTestRosterCaptureDiagnostics={onTestRosterCaptureDiagnostics}
            onStartWatchAndScanRoster={onStartWatchAndScanRoster}
            onStopWatchAndScanRoster={onStopWatchAndScanRoster}
            onGetRuntimeStatus={onGetRuntimeStatus}
            onImportCommunityRosterJson={onImportCommunityRosterJson}
            onGetCaptureSettings={onGetCaptureSettings}
            onUpdateCaptureSettings={onUpdateCaptureSettings}
            onBuildSaved={(build) => setBuildResonatorId(build.resonator_id)}
            onBuildsUpdated={refreshBuilds}
            onEchoesUpdated={handleRefreshEchoesAfterTeamEquip}
          />
        </div>
      )}

      {activeSubTab === "teams" && (
        <div
          id="roster-subpanel-teams"
          role="tabpanel"
          aria-labelledby="roster-subtab-teams"
          className="page-stack"
        >
          {/* Section B — Mes Équipes (3 persos) & Simulateur de Rotation */}
          <section className="card card-wide" aria-labelledby="roster-teams-heading">
            <div className="section-header-row">
              <div>
                <h2 id="roster-teams-heading" className="card-title">
                  Mes Équipes &amp; Simulateur de Rotation ToA
                </h2>
                <p className="card-description">
                  Composez une équipe de 3 persos, simulez son DPS ToA et envoyez-la en 1 clic vers
                  Runs ToA / WhiWa.
                </p>
              </div>
              <span className="badge-sonata">{teams.length} équipe(s)</span>
            </div>

            <form onSubmit={(e) => void handleSaveTeam(e)}>
              <details className="expert-drawer" data-testid="meta-team-templates-drawer">
                <summary className="expert-drawer-summary">
                  <span className="expert-drawer-title">
                    Templates d'Équipes Méta 2.x–3.1 (1 clic)
                  </span>
                  <span className="badge-sonata">{META_TEAM_TEMPLATES.length} templates</span>
                </summary>
                <div className="expert-drawer-body">
                  <div className="meta-template-bar" data-testid="meta-team-templates-bar">
                    <div className="stage-preset-row">
                      <div className="field stage-preset-select-field">
                        <label htmlFor="meta-team-template-select">
                          Template d'équipe (1 clic)
                        </label>
                        <select
                          id="meta-team-template-select"
                          value={selectedTemplateId}
                          onChange={(e) => setSelectedTemplateId(e.target.value)}
                        >
                          {META_TEAM_TEMPLATES.map((template) => {
                            const memberLabels = template.memberIds
                              .map((id) => resonatorById.get(id)?.name ?? id)
                              .join(" + ");
                            return (
                              <option key={template.id} value={template.id}>
                                {template.name} ({memberLabels}) — {template.tag}
                              </option>
                            );
                          })}
                        </select>
                      </div>
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        onClick={handleApplyMetaTemplate}
                      >
                        Appliquer template
                      </button>
                    </div>
                    {selectedMetaTemplate && (
                      <div
                        className="meta-template-pills"
                        data-testid="meta-template-element-pills"
                      >
                        <span
                          className={`elem-badge ${getElementToneClass(selectedMetaTemplate.element)}`}
                        >
                          {selectedMetaTemplate.tag}
                        </span>
                        {selectedMetaTemplate.memberIds.map((memberId) => {
                          const res = resonatorById.get(memberId);
                          return (
                            <span
                              key={memberId}
                              className={`elem-badge ${getElementToneClass(res?.element ?? null)}`.trim()}
                            >
                              {res ? `${res.name} · ${res.element}` : memberId}
                            </span>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </div>
              </details>

              <div className="form-grid field-spaced">
                <div className="field field-span-2">
                  <label htmlFor="team-name">Nom de l'équipe</label>
                  <input
                    id="team-name"
                    type="text"
                    placeholder="ex. Phrolova Hypercarry"
                    value={teamName}
                    onChange={(e) => {
                      setTeamName(e.target.value);
                      setEditingTeamId(null);
                    }}
                  />
                </div>

                <div className="field">
                  <label htmlFor="team-rotation-secs">Durée de rotation cible (s)</label>
                  <input
                    id="team-rotation-secs"
                    type="number"
                    step="0.5"
                    min="1"
                    value={targetRotationSecs}
                    onChange={(e) => setTargetRotationSecs(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="team-slot-1">Slot 1 (Main DPS)</label>
                  <select
                    id="team-slot-1"
                    value={slot1Id}
                    onChange={(e) => {
                      userTouchedSlotsRef.current = true;
                      setSlot1Id(e.target.value);
                    }}
                  >
                    <option value="">-- Vide --</option>
                    {resonators.map((res) => (
                      <option key={res.id} value={res.id}>
                        {res.name} ({res.element})
                      </option>
                    ))}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="team-slot-2">Slot 2 (Sub-DPS)</label>
                  <select
                    id="team-slot-2"
                    value={slot2Id}
                    onChange={(e) => {
                      userTouchedSlotsRef.current = true;
                      setSlot2Id(e.target.value);
                    }}
                  >
                    <option value="">-- Vide --</option>
                    {resonators.map((res) => (
                      <option key={res.id} value={res.id}>
                        {res.name} ({res.element})
                      </option>
                    ))}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="team-slot-3">Slot 3 (Support)</label>
                  <select
                    id="team-slot-3"
                    value={slot3Id}
                    onChange={(e) => {
                      userTouchedSlotsRef.current = true;
                      setSlot3Id(e.target.value);
                    }}
                  >
                    <option value="">-- Vide --</option>
                    {resonators.map((res) => (
                      <option key={res.id} value={res.id}>
                        {res.name} ({res.element})
                      </option>
                    ))}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="team-er-slot-1">ER Min Slot 1 (%)</label>
                  <input
                    id="team-er-slot-1"
                    type="number"
                    step="5"
                    min="100"
                    value={minErSlot1}
                    onChange={(e) => setMinErSlot1(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="team-er-slot-2">ER Min Slot 2 (%)</label>
                  <input
                    id="team-er-slot-2"
                    type="number"
                    step="5"
                    min="100"
                    value={minErSlot2}
                    onChange={(e) => setMinErSlot2(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="team-er-slot-3">ER Min Slot 3 (%)</label>
                  <input
                    id="team-er-slot-3"
                    type="number"
                    step="5"
                    min="100"
                    value={minErSlot3}
                    onChange={(e) => setMinErSlot3(e.target.value)}
                  />
                </div>
              </div>

              <div className="roster-outro-panel" data-testid="teammate-outro-panel">
                <label className="telemetry-checkbox-label" htmlFor="roster-apply-teammate-outros">
                  <input
                    id="roster-apply-teammate-outros"
                    type="checkbox"
                    checked={applyTeammateOutros}
                    onChange={(e) => setApplyTeammateOutros(e.target.checked)}
                  />
                  <span>
                    Appliquer les Outros des supports (Slots 2 &amp; 3) sur le Main DPS (Slot 1)
                  </span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="roster-apply-loadout-passives">
                  <input
                    id="roster-apply-loadout-passives"
                    type="checkbox"
                    checked={applyLoadoutPassives}
                    onChange={(e) => setApplyLoadoutPassives(e.target.checked)}
                  />
                  <span>Appliquer auto. bonus Sonata &amp; Écho principal (Slot 1)</span>
                </label>

                {teammateOutros.length > 0 ? (
                  <div className="roster-outro-pills" data-testid="teammate-outro-pills">
                    {teammateOutros.map((item) => (
                      <span
                        key={item.id}
                        className={`outro-pill ${applyTeammateOutros ? "outro-pill--active" : "outro-pill--inactive"}`}
                        data-testid={`outro-pill-${item.id}`}
                      >
                        <strong>{item.name}:</strong> {item.note}
                        <span
                          className={`outro-scope-badge ${
                            item.isTeamwide ? "outro-scope-teamwide" : "outro-scope-swap"
                          }`}
                          data-testid={`outro-scope-${item.id}`}
                        >
                          {item.isTeamwide ? "Équipe entière" : "Swap-Cancel"}
                        </span>
                      </span>
                    ))}
                  </div>
                ) : (
                  <p className="text-muted roster-outro-empty">
                    Aucun preset Outro détecté sur les Slots 2 &amp; 3 sélectionnés.
                  </p>
                )}
              </div>

              {teamStatus && (
                <div className="success-banner" aria-live="polite">
                  {teamStatus}
                </div>
              )}

              {teamError && (
                <div className="error-banner" role="alert">
                  <span className="error-code">{teamError.code}</span>
                  <span>{teamError.message}</span>
                </div>
              )}

              <div className="form-footer">
                <button type="submit" className="btn" disabled={isSavingTeam}>
                  {isSavingTeam ? "Enregistrement..." : "Enregistrer l'équipe"}
                </button>
              </div>
            </form>

            {/* Saved Teams List */}
            {teams.length > 0 && (
              <div className="roster-teams-section">
                <h3 className="subsection-title">Équipes sauvegardées</h3>
                <div className="roster-cards-grid" data-testid="saved-teams-list">
                  {teams.map((team) => {
                    const resolvedMembers = team.member_ids.map(
                      (id) => resonatorById.get(id)?.name ?? id,
                    );
                    return (
                      <article
                        key={team.id}
                        className="roster-build-card"
                        data-testid={`team-card-${team.id}`}
                      >
                        <div className="roster-card-header">
                          <div className="saved-team-card-head">
                            <div className="saved-team-avatars" aria-hidden="true">
                              {team.member_ids.map((memberId) => {
                                const res = resonatorById.get(memberId);
                                return (
                                  <ResonatorAvatar
                                    key={`${team.id}-${memberId}`}
                                    resonatorId={memberId}
                                    name={res?.name ?? memberId}
                                    element={res?.element ?? "Spectro"}
                                    rarity={res?.rarity ?? 5}
                                    size={30}
                                  />
                                );
                              })}
                            </div>
                            <div>
                              <h4 className="echo-card-title">{team.name}</h4>
                              <span className="text-muted">
                                {resolvedMembers.join(" · ")} — Rotation {team.target_rotation_secs}
                                s
                              </span>
                            </div>
                          </div>
                        </div>
                        <div className="roster-card-actions">
                          {confirmDeleteTeamId === team.id ? (
                            <div
                              className="echo-delete-confirm"
                              data-testid={`confirm-delete-team-${team.id}`}
                            >
                              <button
                                type="button"
                                className="btn btn-sm btn-danger"
                                aria-label={`Confirmer la suppression de l'équipe ${team.name}`}
                                onClick={() => void handleDeleteTeam(team)}
                                disabled={deletingTeamId === team.id}
                              >
                                {deletingTeamId === team.id ? "Suppression..." : "Confirmer"}
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm"
                                aria-label={`Annuler la suppression de l'équipe ${team.name}`}
                                onClick={() => setConfirmDeleteTeamId(null)}
                                disabled={deletingTeamId === team.id}
                              >
                                Annuler
                              </button>
                            </div>
                          ) : (
                            <>
                              <button
                                type="button"
                                className="btn btn-sm"
                                onClick={() => loadTeamIntoForm(team)}
                              >
                                Charger
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm btn-primary"
                                onClick={() => void handleSimulateSavedTeam(team)}
                                disabled={isSimulating}
                              >
                                Simuler DPS d'équipe
                              </button>
                              <button
                                type="button"
                                className="btn btn-sm btn-danger"
                                aria-label={`Supprimer l'équipe ${team.name}`}
                                onClick={() => setConfirmDeleteTeamId(team.id)}
                                disabled={deletingTeamId === team.id}
                              >
                                Supprimer
                              </button>
                            </>
                          )}
                        </div>
                      </article>
                    );
                  })}
                </div>
              </div>
            )}

            {/* ToA Floor & Editable Stage Buffs Panel */}
            <div className="stage-buffs-panel" data-testid="roster-stage-buffs-panel">
              <div className="section-header-row">
                <div>
                  <h3 className="subsection-title">
                    Étage ToA &amp; Buffs d'Étage / Équipe Éditables
                  </h3>
                  <p className="text-muted">
                    Pré-remplis depuis le cycle ToA courant et ajustables librement à chaque patch.
                  </p>
                </div>
                {selectedFloor && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => applyFloorBuffs(selectedFloor)}
                  >
                    Réinitialiser depuis l'étage
                  </button>
                )}
              </div>

              <div className="stage-preset-bar" data-testid="roster-stage-buff-presets">
                <div className="stage-preset-bar-title">Presets Buffs Patch / Tokens WhiWa</div>
                <div className="stage-preset-row">
                  <div className="field stage-preset-select-field">
                    <label htmlFor="roster-stage-preset-select">Charger un preset</label>
                    <select
                      id="roster-stage-preset-select"
                      value={selectedPresetId}
                      onChange={(e) => applyStagePreset(e.target.value)}
                    >
                      <option value="">
                        -- Choisir un preset enregistré ({stagePresets.length}) --
                      </option>
                      {stagePresets.map((preset) => (
                        <option key={preset.id} value={preset.id}>
                          [{preset.mode}] {preset.name}
                          {preset.patch_label ? ` (${preset.patch_label})` : ""}
                        </option>
                      ))}
                    </select>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => void handleDeleteStagePreset()}
                    disabled={!selectedPresetId || isSavingPreset}
                  >
                    Supprimer
                  </button>
                </div>

                <div className="stage-preset-save-row">
                  <div className="field stage-preset-name-field">
                    <label htmlFor="roster-preset-name">Nom du preset</label>
                    <input
                      id="roster-preset-name"
                      type="text"
                      placeholder="ex. Patch 2.8 — Hazard F1 Havoc +30%"
                      value={presetNameInput}
                      onChange={(e) => setPresetNameInput(e.target.value)}
                    />
                  </div>

                  <div className="field">
                    <label htmlFor="roster-preset-mode">Mode</label>
                    <select
                      id="roster-preset-mode"
                      value={presetModeInput}
                      onChange={(e) =>
                        setPresetModeInput(e.target.value === "WhiWa" ? "WhiWa" : "ToA")
                      }
                    >
                      <option value="ToA">ToA</option>
                      <option value="WhiWa">WhiWa</option>
                    </select>
                  </div>

                  <div className="field">
                    <label htmlFor="roster-preset-patch">Patch / Cycle</label>
                    <input
                      id="roster-preset-patch"
                      type="text"
                      placeholder="ex. 2.8"
                      value={presetPatchInput}
                      onChange={(e) => setPresetPatchInput(e.target.value)}
                    />
                  </div>

                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void handleSaveStagePreset()}
                    disabled={isSavingPreset}
                  >
                    {isSavingPreset ? "..." : "Enregistrer preset"}
                  </button>
                </div>

                {presetStatus && (
                  <div
                    className="success-banner"
                    aria-live="polite"
                    data-testid="roster-preset-status"
                  >
                    {presetStatus}
                  </div>
                )}

                {presetError && (
                  <div className="error-banner" role="alert" data-testid="roster-preset-error">
                    <span className="error-code">{presetError.code}</span>
                    <span>{presetError.message}</span>
                  </div>
                )}
              </div>

              <div className="form-grid field-spaced">
                <div className="field field-span-2">
                  <label htmlFor="roster-toa-floor">Étage Tower of Adversity (3★)</label>
                  <select
                    id="roster-toa-floor"
                    value={selectedFloorId}
                    onChange={(e) => setSelectedFloorId(e.target.value)}
                  >
                    {toaFloors.length === 0 ? (
                      <option value="">Aucun étage ToA chargé</option>
                    ) : (
                      toaFloors.map((floor) => (
                        <option key={floor.id} value={floor.id}>
                          {floor.tower} F{floor.floor} — {floor.boss_name} (Lv.{floor.enemy_level})
                        </option>
                      ))
                    )}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-atk">ATK %</label>
                  <input
                    id="roster-buff-atk"
                    type="number"
                    step="1"
                    min="0"
                    value={buffAtkPct}
                    onChange={(e) => setBuffAtkPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-elem">Elemental DMG %</label>
                  <input
                    id="roster-buff-elem"
                    type="number"
                    step="1"
                    min="0"
                    value={buffElemPct}
                    onChange={(e) => setBuffElemPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-basic">Basic DMG %</label>
                  <input
                    id="roster-buff-basic"
                    type="number"
                    step="1"
                    min="0"
                    value={buffBasicPct}
                    onChange={(e) => setBuffBasicPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-heavy">Heavy DMG %</label>
                  <input
                    id="roster-buff-heavy"
                    type="number"
                    step="1"
                    min="0"
                    value={buffHeavyPct}
                    onChange={(e) => setBuffHeavyPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-skill">Skill DMG %</label>
                  <input
                    id="roster-buff-skill"
                    type="number"
                    step="1"
                    min="0"
                    value={buffSkillPct}
                    onChange={(e) => setBuffSkillPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-lib">Liberation DMG %</label>
                  <input
                    id="roster-buff-lib"
                    type="number"
                    step="1"
                    min="0"
                    value={buffLibPct}
                    onChange={(e) => setBuffLibPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-amp">Amplification %</label>
                  <input
                    id="roster-buff-amp"
                    type="number"
                    step="1"
                    min="0"
                    value={buffAmpPct}
                    onChange={(e) => setBuffAmpPct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-def-ignore">DEF Ignore %</label>
                  <input
                    id="roster-buff-def-ignore"
                    type="number"
                    step="1"
                    min="0"
                    max="100"
                    value={buffDefIgnorePct}
                    onChange={(e) => setBuffDefIgnorePct(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="roster-buff-res-shred">RES Shred %</label>
                  <input
                    id="roster-buff-res-shred"
                    type="number"
                    step="1"
                    min="0"
                    max="100"
                    value={buffResShredPct}
                    onChange={(e) => setBuffResShredPct(e.target.value)}
                  />
                </div>
              </div>

              {selectedFloor && (
                <div className="toa-summary-bar" data-testid="roster-toa-summary">
                  <span>
                    Boss : <strong>{selectedFloor.boss_name}</strong> (Lv.
                    {selectedFloor.enemy_level})
                  </span>
                  <span>
                    PV Totaux : <strong>{formatNumber(selectedFloor.total_hp, 0)}</strong>
                  </span>
                  <span>
                    Limite 3★ : <strong>{selectedFloor.three_star_time_limit_secs}s</strong>
                  </span>
                  <span>
                    DPS Requis :{" "}
                    <strong>
                      {formatNumber(
                        selectedFloor.total_hp / selectedFloor.three_star_time_limit_secs,
                        0,
                      )}{" "}
                      DPS
                    </strong>
                  </span>
                </div>
              )}

              {selectedFloor?.stage_buff_note && (
                <div className="stage-buff-note" data-testid="roster-stage-buff-note">
                  <strong>Buff d'étage :</strong> {selectedFloor.stage_buff_note}
                </div>
              )}

              {/* Lot 28B — Negative Status Simulator Controls */}
              <div className="negative-status-panel" data-testid="team-negative-status-panel">
                <div className="negative-status-header">
                  <label className="telemetry-checkbox-label" htmlFor="team-negative-status-toggle">
                    <input
                      id="team-negative-status-toggle"
                      data-testid="team-negative-status-toggle"
                      type="checkbox"
                      checked={negativeStatusEnabled}
                      onChange={(e) => setNegativeStatusEnabled(e.target.checked)}
                    />
                    <span>Statuts Négatifs (Frazzle / Erosion / Havoc Bane / Glacio Chafe)</span>
                  </label>
                  {recommendedNegativeStatus && (
                    <span className="badge-zero-touch" data-testid="team-negative-status-synergy">
                      {recommendedNegativeStatus.label}
                    </span>
                  )}
                </div>

                {negativeStatusEnabled && (
                  <>
                    <div className="form-grid negative-status-grid">
                      <div className="field">
                        <label htmlFor="team-negative-status-kind">Statut Négatif</label>
                        <select
                          id="team-negative-status-kind"
                          data-testid="team-negative-status-kind"
                          value={negativeStatusKind}
                          onChange={(e) =>
                            handleNegativeStatusKindChange(e.target.value as NegativeStatusKind)
                          }
                        >
                          {NEGATIVE_STATUS_OPTIONS.map((option) => (
                            <option key={option.kind} value={option.kind}>
                              {option.label} ({option.element})
                            </option>
                          ))}
                        </select>
                      </div>

                      <div className="field">
                        <label htmlFor="team-negative-status-stacks">Stacks</label>
                        <input
                          id="team-negative-status-stacks"
                          data-testid="team-negative-status-stacks"
                          type="number"
                          min="1"
                          max={selectedNegativeStatusMeta.maxStacks}
                          step="1"
                          value={negativeStatusStacks}
                          onChange={(e) => setNegativeStatusStacks(e.target.value)}
                        />
                      </div>

                      <div className="field">
                        <label htmlFor="team-negative-status-ticks">Ticks / rotation</label>
                        <input
                          id="team-negative-status-ticks"
                          data-testid="team-negative-status-ticks"
                          type="number"
                          min="1"
                          max="30"
                          step="1"
                          value={negativeStatusTicks}
                          onChange={(e) => setNegativeStatusTicks(e.target.value)}
                        />
                      </div>

                      <div className="field">
                        <label htmlFor="team-negative-status-amp">Amp Statut (%)</label>
                        <input
                          id="team-negative-status-amp"
                          data-testid="team-negative-status-amp"
                          type="number"
                          min="0"
                          step="5"
                          value={negativeStatusAmpPct}
                          onChange={(e) => setNegativeStatusAmpPct(e.target.value)}
                        />
                      </div>
                    </div>

                    <div className="negative-status-hint text-muted">
                      <span>{selectedNegativeStatusMeta.hint}</span>
                      <span>
                        {" · "}RES cible ({selectedNegativeStatusMeta.element}) :{" "}
                        <strong>
                          {formatPercentFromDecimal(
                            selectedFloor
                              ? (selectedFloor.resistances[selectedNegativeStatusMeta.element] ??
                                  0.1)
                              : 0.1,
                            0,
                          )}
                        </strong>
                      </span>
                    </div>
                  </>
                )}
              </div>

              {simulationError && (
                <div className="error-banner" role="alert">
                  <span className="error-code">{simulationError.code}</span>
                  <span>{simulationError.message}</span>
                </div>
              )}

              <div className="form-footer">
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => void runTeamSimulation()}
                  disabled={isSimulating}
                >
                  {isSimulating ? "Simulation en cours..." : "Simuler DPS de l'Équipe"}
                </button>
              </div>
            </div>

            {/* Conflict-free Multi-Character Team Echo Allocator (Lot 10.3) */}
            <TeamEchoAllocatorSection
              slotIds={[slot1Id, slot2Id, slot3Id]}
              applyLoadoutPassives={applyLoadoutPassives}
              weapons={weapons}
              sonataSets={sonataSets}
              echoes={loadedEchoes}
              resonatorById={resonatorById}
              weaponById={weaponById}
              buildByResonatorId={buildByResonatorId}
              onOptimizeTeamEchoes={onOptimizeTeamEchoes}
              onEquipTeamEchoLoadouts={handleEquipTeamEchoLoadoutsWithNotify}
              onRefreshEchoes={handleRefreshEchoesAfterTeamEquip}
            />
          </section>

          {/* Simulation Results */}
          {simulationSummary && (
            <section
              className="card card-wide verdict-banner"
              aria-labelledby="team-sim-results-heading"
              data-testid="team-simulation-results"
            >
              <div className="verdict-row">
                <div>
                  <span className="kv-label">
                    Simulation 3-Membres — {simulationSummary.rotation_name}
                  </span>
                  <h2 id="team-sim-results-heading" className="card-title">
                    DPS Théorique d'Équipe :{" "}
                    <span data-testid="team-sim-dps">
                      {formatNumber(simulationSummary.team_dps, 1)} DPS
                    </span>
                  </h2>
                  <p className="text-muted">
                    Dégâts Totaux : {formatNumber(simulationSummary.total_damage, 0)} sur{" "}
                    {simulationSummary.duration_secs}s
                  </p>
                </div>

                {simulationSummary.clearability && (
                  <div
                    className={`clearability-pill ${
                      simulationSummary.clearability.is_clearable
                        ? "clearability-pass"
                        : "clearability-fail"
                    }`}
                    data-testid="team-sim-clearability"
                  >
                    {simulationSummary.clearability.is_clearable
                      ? `Clearable ✅ ${formatSignedPercent(simulationSummary.clearability.margin_pct)}`
                      : `Build Gap ❌ ${formatSignedPercent(simulationSummary.clearability.margin_pct)}`}
                    {" · "}Requis : {formatNumber(simulationSummary.clearability.required_dps, 0)}{" "}
                    DPS
                  </div>
                )}
              </div>

              <div className="telemetry-section-block">
                <h3 className="subsection-title">Contribution par Membre &amp; Energy Regen</h3>
                <div className="member-contrib-list" data-testid="member-contributions-list">
                  {simulationSummary.member_contributions.map((contrib) => {
                    const resDef = resonatorById.get(contrib.resonator_id);
                    const resName = resDef?.name ?? contrib.resonator_id;
                    const memberSeq =
                      simulationContext?.memberSequences[contrib.resonator_id] ??
                      buildByResonatorId.get(contrib.resonator_id)?.sequence_node ??
                      0;
                    const seqTooltip =
                      memberSeq > 0
                        ? formatSequenceSummary(resDef, memberSeq)
                        : "Séquence S0 (base)";
                    const erAlert = simulationSummary.er_alerts.find(
                      (alert) => alert.resonator_id === contrib.resonator_id,
                    );
                    const hasErDeficit =
                      Boolean(erAlert) || contrib.energy_regen + 1e-6 < contrib.min_energy_regen;
                    const deficitPct = erAlert
                      ? erAlert.deficit
                      : Math.max(0, contrib.min_energy_regen - contrib.energy_regen);
                    const clampedShare = Math.max(0, Math.min(100, contrib.share_pct));

                    return (
                      <div
                        key={contrib.resonator_id}
                        className={`member-contrib-row ${hasErDeficit ? "member-contrib-row--alert" : ""}`}
                        data-testid={`member-contrib-${contrib.resonator_id}`}
                      >
                        <div className="member-contrib-top">
                          <div className="member-contrib-identity">
                            <strong>{resName}</strong>
                            <span
                              className={`badge-sequence ${memberSeq > 0 ? "badge-sequence--active" : ""}`}
                              title={seqTooltip}
                              data-testid={`member-seq-badge-${contrib.resonator_id}`}
                            >
                              S{memberSeq}
                            </span>
                            <span className="text-muted">
                              — {formatNumber(contrib.dps, 1)} DPS ({contrib.share_pct.toFixed(1)}%)
                            </span>
                          </div>
                          <div className="member-contrib-er">
                            <span className="text-muted">
                              ER :{" "}
                              <strong>{formatPercentFromDecimal(contrib.energy_regen, 1)}</strong> /
                              Min {formatPercentFromDecimal(contrib.min_energy_regen, 1)}
                            </span>
                            {hasErDeficit && (
                              <span
                                className="badge-warn"
                                role="alert"
                                data-testid={`er-deficit-alert-${contrib.resonator_id}`}
                              >
                                Déficit ER -{formatPercentFromDecimal(deficitPct, 1)}
                              </span>
                            )}
                          </div>
                        </div>
                        <progress
                          className="progress-track"
                          value={clampedShare}
                          max={100}
                          aria-label={`Part de dégâts ${resName}`}
                        />
                        {renderMemberActivePassives(contrib.active_passives, contrib.resonator_id)}
                      </div>
                    );
                  })}
                </div>
              </div>

              {((simulationSummary.negative_status_total_damage ?? 0) > 0 ||
                (simulationSummary.havoc_bane_def_reduction_pct ?? 0) > 0) && (
                <div
                  className="telemetry-section-block negative-status-summary-card"
                  data-testid="team-negative-status-summary"
                >
                  <div className="negative-status-summary-header">
                    <h3 className="subsection-title">Statuts Négatifs</h3>
                    {(simulationSummary.havoc_bane_def_reduction_pct ?? 0) > 0 && (
                      <span
                        className="badge-zero-touch"
                        data-testid="team-negative-status-def-shred"
                      >
                        -
                        {formatDefReductionPct(simulationSummary.havoc_bane_def_reduction_pct ?? 0)}
                        % DEF équipe
                      </span>
                    )}
                  </div>

                  <div className="negative-status-metrics">
                    <div className="negative-status-metric">
                      <span className="kv-label">Dégâts Statuts</span>
                      <strong>
                        {formatNumber(simulationSummary.negative_status_total_damage ?? 0, 0)}
                      </strong>
                    </div>
                    <div className="negative-status-metric">
                      <span className="kv-label">DPS Statuts</span>
                      <strong>
                        {formatNumber(simulationSummary.negative_status_dps ?? 0, 1)} DPS
                      </strong>
                    </div>
                    <div className="negative-status-metric">
                      <span className="kv-label">Part du DPS d'équipe</span>
                      <strong>
                        {simulationSummary.team_dps > 0
                          ? `${(((simulationSummary.negative_status_dps ?? 0) / simulationSummary.team_dps) * 100).toFixed(1)}%`
                          : "0.0%"}
                      </strong>
                    </div>
                  </div>

                  {(simulationSummary.negative_status_breakdown?.length ?? 0) > 0 && (
                    <div className="negative-status-breakdown-list">
                      {simulationSummary.negative_status_breakdown?.map((entry, idx) => {
                        const meta = NEGATIVE_STATUS_META_BY_KIND.get(entry.kind);
                        return (
                          <div
                            key={`${entry.kind}-${idx}`}
                            className="negative-status-breakdown-row"
                          >
                            <span className="negative-status-breakdown-name">
                              <strong>{meta?.label ?? entry.kind}</strong> · {entry.stacks} stacks ×{" "}
                              {entry.ticks} ticks
                            </span>
                            <span className="text-muted">
                              {formatNumber(entry.damage_per_tick, 0)} / tick ·{" "}
                              <strong>{formatNumber(entry.total_damage, 0)}</strong> (
                              {formatNumber(entry.dps, 1)} DPS)
                            </span>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}

              {onSendTeamToTelemetry && (
                <div className="form-footer">
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={handleSendPresetToTelemetry}
                  >
                    Envoyer vers Runs ToA / WhiWa →
                  </button>
                </div>
              )}
            </section>
          )}
        </div>
      )}

      {activeSubTab === "account" && (
        <div
          id="roster-subpanel-account"
          role="tabpanel"
          aria-labelledby="roster-subtab-account"
          className="page-stack"
        >
          <AccountInventorySection
            catalog={catalog}
            echoCount={loadedEchoes.length}
            resonatorBuildCount={builds.length}
            onListOwnedWeapons={onListOwnedWeapons}
            onUpsertOwnedWeapon={onUpsertOwnedWeapon}
            onDeleteOwnedWeapon={onDeleteOwnedWeapon}
            onSyncOwnedWeaponsFromBuilds={onSyncOwnedWeaponsFromBuilds}
            onScanScreenWeaponOnce={onScanScreenWeaponOnce}
            onStartWatchAndScanWeapons={onStartWatchAndScanWeapons}
            onStopWatchAndScanWeapons={onStopWatchAndScanWeapons}
            onGetRuntimeStatus={onGetRuntimeStatus}
            onGetAccountResources={onGetAccountResources}
            onSaveAccountResources={onSaveAccountResources}
            onExportFullProfileJson={onExportFullProfileJson}
            onImportFullProfileJson={onImportFullProfileJson}
            onImportAccountFromVideoOrFolder={onImportAccountFromVideoOrFolder}
            onRefreshAccountData={async () => {
              await Promise.all([
                refreshBuilds(),
                refreshTeams(),
                handleRefreshEchoesAfterTeamEquip(),
              ]);
              onProfileRestored?.();
            }}
            onOpenTeamRecommender={() => setActiveSubTab("recommender")}
            onOpenAccountRoadmap={onOpenAccountRoadmap ? () => onOpenAccountRoadmap() : undefined}
            onProfileRestored={() => {
              void refreshBuilds();
              void refreshTeams();
              void handleRefreshEchoesAfterTeamEquip();
              onProfileRestored?.();
            }}
            onNotify={onNotify}
          />
        </div>
      )}

      {activeSubTab === "recommender" && (
        <div
          id="roster-subpanel-recommender"
          role="tabpanel"
          aria-labelledby="roster-subtab-recommender"
          className="page-stack"
        >
          <AccountTeamRecommenderSection
            catalog={
              catalog && isLocalToaOverrideFresh
                ? {
                    ...catalog,
                    toa_floors: toaFloors,
                    custom_toa_cycle_active: customToaCycleActive,
                  }
                : catalog
            }
            builds={builds}
            onRecommendAccountTeams={onRecommendAccountTeams}
            onSaveRecommendedTeam={handleSaveRecommendedTeam}
            onOpenTeamRoadmap={
              onOpenAccountRoadmap
                ? (memberIds, name) => onOpenAccountRoadmap(memberIds, name)
                : undefined
            }
            onEquipTeamEchoLoadouts={onEquipTeamEchoLoadouts}
            onRefreshEchoes={handleRefreshEchoesAfterTeamEquip}
            onEchoesChanged={onEchoesChanged}
            onNotify={onNotify}
          />
        </div>
      )}

      {activeSubTab === "toa" && (
        <div
          id="roster-subpanel-toa"
          role="tabpanel"
          aria-labelledby="roster-subtab-toa"
          className="page-stack"
        >
          {/* Section C — ToA Vigor Planner (30★ / 36★) */}
          <ToaVigorPlannerSection
            teams={teams}
            toaFloors={toaFloors}
            customToaCycleActive={customToaCycleActive}
            resonatorById={resonatorById}
            onGetToaVigorPlan={onGetToaVigorPlan}
            onSaveToaVigorPlan={onSaveToaVigorPlan}
            onImportToaCycleJson={handleImportToaCycleJson}
            onResetToaCycle={handleResetToaCycle}
          />
        </div>
      )}
    </div>
  );
}
