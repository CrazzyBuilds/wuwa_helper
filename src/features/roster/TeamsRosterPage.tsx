import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  type ActiveBuffs,
  type Echo,
  type EchoLoadoutPassiveBreakdown,
  type Element,
  type EnemyProfile,
  type IpcError,
  type OptimizeTeamEchoesRequest,
  type OptimizerConstraints,
  type ResonatorDefinition,
  type RotationSummary,
  type SavedResonatorBuild,
  type SavedStageBuffPreset,
  type SavedTeam,
  type StageBuffPresetMode,
  type StaticCatalogResponse,
  type TeamEchoAllocateMemberRequest,
  type TeamEchoAllocationResult,
  type TeamEquipAssignment,
  type TeamMemberBuild,
  type TeamRotationInput,
  type ToaFloorAssignment,
  type ToaFloorDefinition,
  type ToaResistanceConflict,
  type ToaVigorEvaluation,
  type ToaVigorFloorSlot,
  type ToaVigorPlan,
  type ToaVigorPlanResponse,
  type ToaWing,
  type WeaponStats,
  deleteCustomStageBuff,
  deleteResonatorBuild,
  deleteTeam,
  equipTeamEchoLoadouts,
  evaluateTeamRotation,
  getToaVigorPlan,
  listCustomStageBuffs,
  listEchoes,
  listResonatorBuilds,
  listTeams,
  optimizeTeamEchoes,
  parseIpcError,
  saveToaVigorPlan,
  upsertCustomStageBuff,
  upsertResonatorBuild,
  upsertTeam,
} from "../../shared/ipc";
import {
  type TelemetryTeamPreset,
  buildRotationStepsForResonator,
  decimalToPct,
  formatEchoCost,
  formatMainStatKind,
  formatNumber,
  formatPercentFromDecimal,
  formatSequenceSummary,
  formatSignedPercent,
  getLockedEchoesForResonator,
  getWeaponStatsForRank,
  indexEchoesById,
  mergeActiveBuffs,
} from "../../shared/wuwaHelpers";

export interface TeamsRosterPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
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
  onListEchoes?: () => Promise<Echo[]>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
  onOptimizeTeamEchoes?: (request: OptimizeTeamEchoesRequest) => Promise<TeamEchoAllocationResult>;
  onEquipTeamEchoLoadouts?: (assignments: TeamEquipAssignment[]) => Promise<number>;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onSendTeamToTelemetry?: (preset: TelemetryTeamPreset) => void;
}

const SEQUENCE_NODES = [0, 1, 2, 3, 4, 5, 6] as const;
const WEAPON_RANKS = [1, 2, 3, 4, 5] as const;
const MAX_RESONATOR_VIGOR = 10;

const TEAM_PRIORITY_ORDERS: ReadonlyArray<{
  key: string;
  indices: readonly [number, number, number];
  shortLabel: string;
}> = [
  { key: "0,1,2", indices: [0, 1, 2], shortLabel: "Slot 1 → Slot 2 → Slot 3" },
  { key: "1,0,2", indices: [1, 0, 2], shortLabel: "Slot 2 → Slot 1 → Slot 3" },
  { key: "0,2,1", indices: [0, 2, 1], shortLabel: "Slot 1 → Slot 3 → Slot 2" },
  { key: "2,0,1", indices: [2, 0, 1], shortLabel: "Slot 3 → Slot 1 → Slot 2" },
  { key: "1,2,0", indices: [1, 2, 0], shortLabel: "Slot 2 → Slot 3 → Slot 1" },
  { key: "2,1,0", indices: [2, 1, 0], shortLabel: "Slot 3 → Slot 2 → Slot 1" },
];

interface MetaTeamTemplate {
  id: string;
  name: string;
  tag: string;
  memberIds: [string, string, string];
  targetRotationSecs: number;
}

const META_TEAM_TEMPLATES: readonly MetaTeamTemplate[] = [
  {
    id: "jinhsi-hypercarry",
    name: "Jinhsi Hypercarry",
    tag: "Spectro · Skill",
    memberIds: ["jinhsi", "zhezhi", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "camellya-hypercarry",
    name: "Camellya Hypercarry",
    tag: "Havoc · Basic",
    memberIds: ["camellya", "sanhua", "verina"],
    targetRotationSecs: 25,
  },
  {
    id: "carlotta-skill-burst",
    name: "Carlotta Skill Burst",
    tag: "Glacio · Skill",
    memberIds: ["carlotta", "zhezhi", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "phrolova-echo-havoc",
    name: "Phrolova Echo-Havoc",
    tag: "Havoc · Echo/Skill",
    memberIds: ["phrolova", "cantarella", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "cartethyia-aero-erosion",
    name: "Cartethyia Aero Erosion",
    tag: "Aero · HP/Erosion",
    memberIds: ["cartethyia", "ciaccona", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "zani-spectro-frazzle",
    name: "Zani Spectro Frazzle",
    tag: "Spectro · Heavy/Frazzle",
    memberIds: ["zani", "phoebe", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "changli-brant-fusion",
    name: "Changli × Brant Fusion",
    tag: "Fusion · Quickswap",
    memberIds: ["changli", "brant", "shorekeeper"],
    targetRotationSecs: 25,
  },
  {
    id: "jiyan-heavy-aero",
    name: "Jiyan Heavy Aero",
    tag: "Aero · Heavy",
    memberIds: ["jiyan", "mortefi", "verina"],
    targetRotationSecs: 25,
  },
];

const TOA_WINGS_META: ReadonlyArray<{ wing: ToaWing; title: string; subtitle: string }> = [
  { wing: "Resonant", title: "Resonant Tower", subtitle: "F1–F4 · 1V à 4V (12★)" },
  { wing: "Echoing", title: "Echoing Tower", subtitle: "F1–F4 · 1V à 4V (12★)" },
  { wing: "Hazard", title: "Hazard Tower", subtitle: "5V par étage (6★ / 12★)" },
];

const EMPTY_TOA_PLAN: ToaVigorPlan = {
  include_extended_hazard: false,
  assignments: [],
};

function buildFallbackToaSlots(
  includeExtendedHazard: boolean,
  toaFloors: ToaFloorDefinition[],
): ToaVigorFloorSlot[] {
  const resistanceBySlot = new Map<string, Element[]>();
  for (const floorDef of toaFloors) {
    const lower = floorDef.tower.toLowerCase();
    const prefix = lower.includes("resonant")
      ? "resonant"
      : lower.includes("echoing")
        ? "echoing"
        : lower.includes("hazard")
          ? "hazard"
          : null;
    if (!prefix || floorDef.floor < 1 || floorDef.floor > 4) {
      continue;
    }
    const highElements = (Object.entries(floorDef.resistances) as Array<[Element, number]>)
      .filter(([, value]) => typeof value === "number" && Number.isFinite(value) && value >= 0.35)
      .map(([el]) => el);
    if (highElements.length > 0) {
      resistanceBySlot.set(`${prefix}_f${floorDef.floor}`, highElements);
    }
  }

  const slots: ToaVigorFloorSlot[] = [];
  for (let floor = 1; floor <= 4; floor += 1) {
    const slotId = `resonant_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Resonant",
      floor,
      label: `Resonant Tower — Floor ${floor}`,
      vigor_cost: floor,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  for (let floor = 1; floor <= 4; floor += 1) {
    const slotId = `echoing_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Echoing",
      floor,
      label: `Echoing Tower — Floor ${floor}`,
      vigor_cost: floor,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  const hazardMax = includeExtendedHazard ? 4 : 2;
  for (let floor = 1; floor <= hazardMax; floor += 1) {
    const slotId = `hazard_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Hazard",
      floor,
      label: `Hazard Tower — Floor ${floor}`,
      vigor_cost: 5,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  return slots;
}

function evaluateToaPlanLocally(
  plan: ToaVigorPlan,
  resonatorById: Map<string, ResonatorDefinition>,
  toaFloors: ToaFloorDefinition[],
): ToaVigorEvaluation {
  const slots = buildFallbackToaSlots(plan.include_extended_hazard, toaFloors);
  const assignmentMap = new Map<string, ToaFloorAssignment>();
  for (const assignment of plan.assignments) {
    if (assignment.slot_id.trim()) {
      assignmentMap.set(assignment.slot_id.trim(), assignment);
    }
  }

  const usageMap = new Map<string, { vigorUsed: number; assignedSlots: string[] }>();
  const resistanceConflicts: ToaResistanceConflict[] = [];
  let totalExpectedCrests = 0;

  for (const slot of slots) {
    const assigned = assignmentMap.get(slot.slot_id);
    if (!assigned) {
      continue;
    }
    const distinctIds = Array.from(
      new Set(assigned.resonator_ids.map((id) => id.trim()).filter(Boolean)),
    ).slice(0, 3);
    if (distinctIds.length === 0) {
      continue;
    }
    totalExpectedCrests += Math.min(assigned.expected_crests, slot.max_crests);
    distinctIds.forEach((resId, idx) => {
      const prev = usageMap.get(resId) ?? { vigorUsed: 0, assignedSlots: [] };
      prev.vigorUsed += slot.vigor_cost;
      prev.assignedSlots.push(slot.slot_id);
      usageMap.set(resId, prev);

      const element = resonatorById.get(resId)?.element;
      if (element && slot.resistant_elements.includes(element)) {
        resistanceConflicts.push({
          slot_id: slot.slot_id,
          resonator_id: resId,
          element,
          message:
            idx === 0
              ? `${resId} (${element}, Main DPS) faces high ${element} resistance on ${slot.label}`
              : `${resId} (${element}) faces high ${element} resistance on ${slot.label}`,
        });
      }
    });
  }

  const resonatorUsage = Array.from(usageMap.entries())
    .map(([resonator_id, entry]) => ({
      resonator_id,
      vigor_used: entry.vigorUsed,
      vigor_remaining: MAX_RESONATOR_VIGOR - entry.vigorUsed,
      over_budget: entry.vigorUsed > MAX_RESONATOR_VIGOR,
      assigned_slots: entry.assignedSlots,
    }))
    .sort((a, b) => b.vigor_used - a.vigor_used || a.resonator_id.localeCompare(b.resonator_id));

  const overBudgetResonators = resonatorUsage
    .filter((u) => u.over_budget)
    .map((u) => u.resonator_id);

  return {
    slots,
    resonator_usage: resonatorUsage,
    over_budget_resonators: overBudgetResonators,
    resistance_conflicts: resistanceConflicts,
    total_expected_crests: totalExpectedCrests,
    max_possible_crests: slots.reduce((acc, s) => acc + s.max_crests, 0),
    is_valid: overBudgetResonators.length === 0,
  };
}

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

function renderMemberActivePassives(
  passives: EchoLoadoutPassiveBreakdown | null | undefined,
  resonatorId: string,
) {
  if (!passives) {
    return null;
  }
  const hasSonata = passives.sonata_bonuses.length > 0;
  const hasMainSlot = passives.main_slot_passive !== null;
  if (!hasSonata && !hasMainSlot) {
    return null;
  }

  return (
    <div className="passive-badges-box" data-testid={`member-active-passives-${resonatorId}`}>
      <div className="passive-badges-title">Bonus Sonata &amp; Écho Principal actifs</div>
      <div className="passive-badges-list">
        {passives.sonata_bonuses.map((bonus) => {
          const isUnmetThreshold = bonus.description.toLowerCase().includes("non atteint");
          return (
            <span
              key={`${bonus.set_name}-${bonus.tier_activated}`}
              className={`passive-pill ${isUnmetThreshold ? "passive-pill--warn" : "passive-pill--sonata"}`}
              title={bonus.description}
            >
              <strong>
                {bonus.tier_activated}p {bonus.set_name}
              </strong>
              <span>{bonus.description}</span>
            </span>
          );
        })}
        {passives.main_slot_passive && (
          <span
            className="passive-pill passive-pill--main-slot"
            title={passives.main_slot_passive.description}
          >
            <strong>Slot 1 : {passives.main_slot_passive.echo_name}</strong>
            <span>{passives.main_slot_passive.description}</span>
          </span>
        )}
      </div>
    </div>
  );
}

function extractFloorBuffDefaults(floor: ToaFloorDefinition | null | undefined) {
  const buffs = floor?.stage_buffs;
  const skillOrLib = Math.max(buffs?.skill_dmg_bonus ?? 0, buffs?.liberation_dmg_bonus ?? 0);
  return {
    atkPct: decimalToPct(buffs?.atk_pct),
    elemPct: decimalToPct(buffs?.elemental_dmg_bonus),
    skillLibPct: decimalToPct(skillOrLib),
    ampPct: decimalToPct(buffs?.amplification_bonus),
    defIgnorePct: decimalToPct(buffs?.def_ignore),
    resShredPct: decimalToPct(buffs?.res_shred),
  };
}

export function TeamsRosterPage({
  catalog = null,
  echoes: externalEchoes,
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
  onListEchoes = listEchoes,
  onEvaluateTeamRotation = evaluateTeamRotation,
  onOptimizeTeamEchoes = optimizeTeamEchoes,
  onEquipTeamEchoLoadouts = equipTeamEchoLoadouts,
  onEchoesChanged,
  onSendTeamToTelemetry,
}: TeamsRosterPageProps) {
  const resonators = catalog?.resonators ?? [];
  const weapons = catalog?.weapons ?? [];
  const sonataSets = catalog?.sonata_sets ?? [];
  const toaFloors = catalog?.toa_floors ?? [];

  // Data from SQLite
  const [builds, setBuilds] = useState<SavedResonatorBuild[]>([]);
  const [teams, setTeams] = useState<SavedTeam[]>([]);
  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [loadError, setLoadError] = useState<IpcError | null>(null);

  // Section A — Resonator Build form
  const [buildResonatorId, setBuildResonatorId] = useState<string>(() => resonators[0]?.id ?? "");
  const [buildLevel, setBuildLevel] = useState<string>("90");
  const [buildSequence, setBuildSequence] = useState<number>(0);
  const [buildWeaponId, setBuildWeaponId] = useState<string>(() => weapons[0]?.id ?? "");
  const [buildWeaponRank, setBuildWeaponRank] = useState<number>(1);
  const [isSavingBuild, setIsSavingBuild] = useState(false);
  const [buildStatus, setBuildStatus] = useState<string | null>(null);
  const [buildError, setBuildError] = useState<IpcError | null>(null);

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
  const [teamStatus, setTeamStatus] = useState<string | null>(null);
  const [teamError, setTeamError] = useState<IpcError | null>(null);

  // ToA Floor & Editable Stage Buffs
  const [selectedFloorId, setSelectedFloorId] = useState<string>(() => toaFloors[0]?.id ?? "");
  const initialBuffs = extractFloorBuffDefaults(toaFloors[0]);
  const [buffAtkPct, setBuffAtkPct] = useState<string>(String(initialBuffs.atkPct));
  const [buffElemPct, setBuffElemPct] = useState<string>(String(initialBuffs.elemPct));
  const [buffSkillLibPct, setBuffSkillLibPct] = useState<string>(String(initialBuffs.skillLibPct));
  const [buffAmpPct, setBuffAmpPct] = useState<string>(String(initialBuffs.ampPct));
  const [buffDefIgnorePct, setBuffDefIgnorePct] = useState<string>(
    String(initialBuffs.defIgnorePct),
  );
  const [buffResShredPct, setBuffResShredPct] = useState<string>(String(initialBuffs.resShredPct));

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

  // Conflict-free Team Echo Allocator (Lot 10.3)
  const [enforceMetaSonatas, setEnforceMetaSonatas] = useState<boolean>(false);
  const [ignoreTeamLocks, setIgnoreTeamLocks] = useState<boolean>(true);
  const [priorityOrderKey, setPriorityOrderKey] = useState<string>("0,1,2");
  const [isAllocatingTeam, setIsAllocatingTeam] = useState<boolean>(false);
  const [teamAllocationResult, setTeamAllocationResult] = useState<TeamEchoAllocationResult | null>(
    null,
  );
  const [teamAllocationWeapons, setTeamAllocationWeapons] = useState<Record<string, string>>({});
  const [teamAllocationError, setTeamAllocationError] = useState<IpcError | null>(null);
  const [isEquippingTeam, setIsEquippingTeam] = useState<boolean>(false);
  const [teamEquipStatus, setTeamEquipStatus] = useState<string | null>(null);
  const [teamEquipError, setTeamEquipError] = useState<IpcError | null>(null);

  // Section C — Tower of Adversity (ToA) Vigor Planner (30★ / 36★)
  const [toaPlan, setToaPlan] = useState<ToaVigorPlan>(EMPTY_TOA_PLAN);
  const [toaEvaluation, setToaEvaluation] = useState<ToaVigorEvaluation | null>(null);
  const [isSavingToaPlan, setIsSavingToaPlan] = useState<boolean>(false);
  const [toaPlanStatus, setToaPlanStatus] = useState<string | null>(null);
  const [toaPlanError, setToaPlanError] = useState<IpcError | null>(null);

  // Track whether user manually changed team slots so hydration doesn't clobber edits
  const userTouchedSlotsRef = useRef(false);

  const resonatorById = useMemo(
    () => new Map(resonators.map((res) => [res.id, res])),
    [resonators],
  );
  const weaponById = useMemo(() => new Map(weapons.map((w) => [w.id, w])), [weapons]);
  const sonataById = useMemo(() => new Map(sonataSets.map((set) => [set.id, set])), [sonataSets]);
  const echoById = useMemo(() => indexEchoesById(loadedEchoes), [loadedEchoes]);
  const buildByResonatorId = useMemo(
    () => new Map(builds.map((b) => [b.resonator_id, b])),
    [builds],
  );
  const selectedFloor = useMemo(
    () => toaFloors.find((floor) => floor.id === selectedFloorId) ?? null,
    [selectedFloorId, toaFloors],
  );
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
    setBuffSkillLibPct(String(defaults.skillLibPct));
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
    const skillOrLib = Math.max(
      matched.buffs.skill_dmg_bonus ?? 0,
      matched.buffs.liberation_dmg_bonus ?? 0,
    );
    setBuffAtkPct(String(decimalToPct(matched.buffs.atk_pct)));
    setBuffElemPct(String(decimalToPct(matched.buffs.elemental_dmg_bonus)));
    setBuffSkillLibPct(String(decimalToPct(skillOrLib)));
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
    const skillLib = parseBuff(buffSkillLibPct);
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
        skill_dmg_bonus: skillLib,
        liberation_dmg_bonus: skillLib,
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
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setLoadError(parsed);
      }
    }
  }, [onListResonatorBuilds]);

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

  const refreshToaVigorPlan = useCallback(async () => {
    try {
      const response = await onGetToaVigorPlan();
      setToaPlan(response.plan);
      setToaEvaluation(response.evaluation);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setToaPlanError(parsed);
      }
    }
  }, [onGetToaVigorPlan]);

  const activeToaEvaluation = useMemo(
    () => toaEvaluation ?? evaluateToaPlanLocally(toaPlan, resonatorById, toaFloors),
    [resonatorById, toaEvaluation, toaFloors, toaPlan],
  );

  const toaAssignmentBySlotId = useMemo(
    () => new Map(toaPlan.assignments.map((item) => [item.slot_id, item])),
    [toaPlan.assignments],
  );

  const persistToaPlan = useCallback(
    async (nextPlan: ToaVigorPlan, statusMessage?: string) => {
      setToaPlan(nextPlan);
      setToaPlanError(null);
      setIsSavingToaPlan(true);
      try {
        const response = await onSaveToaVigorPlan(nextPlan);
        setToaPlan(response.plan);
        setToaEvaluation(response.evaluation);
        setToaPlanStatus(
          statusMessage ??
            `Plan ToA enregistré (${response.evaluation.total_expected_crests} / ${response.evaluation.max_possible_crests}★).`,
        );
      } catch (err) {
        const parsed = parseIpcError(err);
        if (parsed.code === "TAURI_UNAVAILABLE") {
          setToaEvaluation(evaluateToaPlanLocally(nextPlan, resonatorById, toaFloors));
          setToaPlanStatus(statusMessage ?? "Plan ToA évalué localement (hors runtime Tauri).");
        } else {
          setToaPlanError(parsed);
        }
      } finally {
        setIsSavingToaPlan(false);
      }
    },
    [onSaveToaVigorPlan, resonatorById, toaFloors],
  );

  const handleToggleToaMode = (includeExtendedHazard: boolean) => {
    if (toaPlan.include_extended_hazard === includeExtendedHazard) {
      return;
    }
    const nextPlan: ToaVigorPlan = {
      ...toaPlan,
      include_extended_hazard: includeExtendedHazard,
    };
    void persistToaPlan(
      nextPlan,
      includeExtendedHazard ? "Mode 36★ (Hazard F3–F4) activé." : "Mode 30★ (Classique) activé.",
    );
  };

  const handleAssignTeamToToaFloor = (slotId: string, selectedTeamId: string) => {
    const filtered = toaPlan.assignments.filter((item) => item.slot_id !== slotId);
    if (!selectedTeamId) {
      const nextPlan: ToaVigorPlan = {
        ...toaPlan,
        assignments: filtered,
      };
      void persistToaPlan(nextPlan);
      return;
    }
    const matchedTeam = teams.find((team) => team.id === selectedTeamId);
    if (!matchedTeam) {
      return;
    }
    const nextAssignment: ToaFloorAssignment = {
      slot_id: slotId,
      team_id: matchedTeam.id,
      resonator_ids: matchedTeam.member_ids.slice(0, 3),
      expected_crests: 3,
    };
    const nextPlan: ToaVigorPlan = {
      ...toaPlan,
      assignments: [...filtered, nextAssignment],
    };
    void persistToaPlan(nextPlan);
  };

  const handleResetToaPlan = () => {
    const nextPlan: ToaVigorPlan = {
      include_extended_hazard: toaPlan.include_extended_hazard,
      assignments: [],
    };
    void persistToaPlan(nextPlan, "Plan ToA réinitialisé.");
  };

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
    void refreshToaVigorPlan();
  }, [refreshBuilds, refreshStagePresets, refreshTeams, refreshToaVigorPlan]);

  // Hydrate catalog defaults when catalog arrives asynchronously
  useEffect(() => {
    if (!buildResonatorId && resonators.length > 0) {
      setBuildResonatorId(resonators[0].id);
    }
  }, [buildResonatorId, resonators]);

  useEffect(() => {
    if (!buildWeaponId && weapons.length > 0) {
      setBuildWeaponId(weapons[0].id);
    }
  }, [buildWeaponId, weapons]);

  useEffect(() => {
    if (!selectedFloorId && toaFloors.length > 0) {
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

    const build: SavedResonatorBuild = {
      id: `build-${buildResonatorId}`,
      resonator_id: buildResonatorId,
      level: parsedLevel,
      sequence_node: buildSequence,
      weapon_id: buildWeaponId || null,
      weapon_rank: buildWeaponRank,
      updated_at: new Date().toISOString(),
    };

    setIsSavingBuild(true);
    try {
      await onUpsertResonatorBuild(build);
      await refreshBuilds();
      const resName = resonatorById.get(buildResonatorId)?.name ?? buildResonatorId;
      setBuildStatus(`Build enregistré pour ${resName} (Lv.${parsedLevel} · S${buildSequence}).`);
    } catch (err) {
      setBuildError(parseIpcError(err));
    } finally {
      setIsSavingBuild(false);
    }
  };

  const handleEditBuild = (build: SavedResonatorBuild) => {
    setBuildResonatorId(build.resonator_id);
    setBuildLevel(String(build.level));
    setBuildSequence(build.sequence_node);
    setBuildWeaponId(build.weapon_id ?? "");
    setBuildWeaponRank(build.weapon_rank);
    setBuildStatus(null);
    setBuildError(null);
  };

  const handleDeleteBuild = async (build: SavedResonatorBuild) => {
    setBuildError(null);
    setBuildStatus(null);
    try {
      await onDeleteResonatorBuild(build.id);
      await refreshBuilds();
      const resName = resonatorById.get(build.resonator_id)?.name ?? build.resonator_id;
      setBuildStatus(`Build supprimé pour ${resName}.`);
    } catch (err) {
      setBuildError(parseIpcError(err));
    }
  };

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

  const handleDeleteTeam = async (team: SavedTeam) => {
    setTeamError(null);
    setTeamStatus(null);
    try {
      await onDeleteTeam(team.id);
      if (editingTeamId === team.id) {
        setEditingTeamId(null);
      }
      await refreshTeams();
      setTeamStatus(`Équipe « ${team.name} » supprimée.`);
    } catch (err) {
      setTeamError(parseIpcError(err));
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
    const fallbackDef = weapons[0];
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

    const skillLibBonus = parseBuff(buffSkillLibPct);
    const editableStepBuffs: Partial<ActiveBuffs> = {
      atk_pct: parseBuff(buffAtkPct),
      elemental_dmg_bonus: parseBuff(buffElemPct),
      skill_dmg_bonus: skillLibBonus,
      liberation_dmg_bonus: skillLibBonus,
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

    const teammateOutroBuffs = applyTeammateOutros
      ? chosenMembers.slice(1).map(({ res }) => res.outro_buffs)
      : [];
    const slot1StepBuffs = mergeActiveBuffs(editableStepBuffs, ...teammateOutroBuffs);

    const steps = chosenMembers.flatMap(({ res }, index) =>
      buildRotationStepsForResonator(res, index === 0 ? slot1StepBuffs : editableStepBuffs),
    );

    const leadElement = chosenMembers[0].res.element;
    const baseResistance = selectedFloor ? (selectedFloor.resistances[leadElement] ?? 0.1) : 0.1;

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

  const resolveWeaponIdAndRank = (
    resonatorId: string,
  ): { weaponId: string; weaponRank: number; label: string } | null => {
    const savedBuild = buildByResonatorId.get(resonatorId);
    if (savedBuild?.weapon_id) {
      const matchedWeapon = weaponById.get(savedBuild.weapon_id);
      if (matchedWeapon) {
        const rank = Math.min(5, Math.max(1, savedBuild.weapon_rank || 1));
        return {
          weaponId: matchedWeapon.id,
          weaponRank: rank,
          label: `${matchedWeapon.name} R${rank}`,
        };
      }
    }
    const fallbackWeapon = weapons[0];
    if (fallbackWeapon) {
      return {
        weaponId: fallbackWeapon.id,
        weaponRank: 1,
        label: `${fallbackWeapon.name} R1`,
      };
    }
    return null;
  };

  const buildMetaConstraintsForMember = (
    res: ResonatorDefinition,
    applyMetaSets: boolean,
  ): OptimizerConstraints => {
    const base: OptimizerConstraints = {
      max_cost: 12,
      max_slots: 5,
      required_sonata: null,
      min_energy_regen_bonus: 0,
      resonator_id: res.id,
      top_n: 1,
    };

    if (!applyMetaSets) {
      return base;
    }

    const primarySonata = res.recommended_sonata_id
      ? sonataById.get(res.recommended_sonata_id)
      : undefined;
    const pieces =
      res.recommended_sonata_pieces === 3 ? 3 : res.recommended_sonata_pieces === 2 ? 2 : 5;
    const secondarySonata =
      primarySonata && (pieces === 2 || pieces === 3) && res.recommended_secondary_sonata_id
        ? sonataById.get(res.recommended_secondary_sonata_id)
        : undefined;

    const erBonus = Math.max(0, Math.round((res.recommended_er_pct ?? 100) - 100)) / 100;

    return {
      ...base,
      required_sonata: primarySonata ? [primarySonata.name, pieces] : null,
      ...(secondarySonata &&
      primarySonata &&
      secondarySonata.name.trim().toLowerCase() !== primarySonata.name.trim().toLowerCase()
        ? {
            secondary_sonata_set: secondarySonata.name,
            secondary_sonata_pieces: 2,
          }
        : {}),
      min_energy_regen_bonus: erBonus,
    };
  };

  const handleOptimizeTeamEchoes = async () => {
    setTeamAllocationError(null);
    setTeamEquipError(null);
    setTeamEquipStatus(null);

    const slotIds = [slot1Id, slot2Id, slot3Id] as const;
    const orderEntry =
      TEAM_PRIORITY_ORDERS.find((item) => item.key === priorityOrderKey) ?? TEAM_PRIORITY_ORDERS[0];

    const orderedMembers: ResonatorDefinition[] = [];
    const seenIds = new Set<string>();
    for (const slotIndex of orderEntry.indices) {
      const id = slotIds[slotIndex];
      if (!id) {
        continue;
      }
      if (seenIds.has(id)) {
        setTeamAllocationError({
          code: "INVALID_INPUT",
          message:
            "Impossible d'optimiser : un même Résonateur est présent dans plusieurs slots d'équipe.",
        });
        return;
      }
      const resDef = resonatorById.get(id);
      if (resDef) {
        seenIds.add(id);
        orderedMembers.push(resDef);
      }
    }

    if (orderedMembers.length === 0) {
      setTeamAllocationError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins un Résonateur dans l'équipe avant d'optimiser les Échos.",
      });
      return;
    }

    const memberRequests: TeamEchoAllocateMemberRequest[] = [];
    const weaponLabels: Record<string, string> = {};

    for (const res of orderedMembers) {
      const resolvedWeapon = resolveWeaponIdAndRank(res.id);
      if (!resolvedWeapon) {
        setTeamAllocationError({
          code: "INVALID_INPUT",
          message: "Aucune arme disponible dans le catalogue pour optimiser les Échos de l'équipe.",
        });
        return;
      }
      weaponLabels[res.id] = resolvedWeapon.label;
      memberRequests.push({
        resonator_id: res.id,
        weapon_id: resolvedWeapon.weaponId,
        weapon_rank: resolvedWeapon.weaponRank,
        constraints: buildMetaConstraintsForMember(res, enforceMetaSonatas),
      });
    }

    setIsAllocatingTeam(true);
    try {
      const result = await onOptimizeTeamEchoes({
        members: memberRequests,
        apply_loadout_passives: applyLoadoutPassives,
        ignore_existing_team_locks: ignoreTeamLocks,
      });
      setTeamAllocationResult(result);
      setTeamAllocationWeapons(weaponLabels);
    } catch (err) {
      setTeamAllocationResult(null);
      setTeamAllocationError(parseIpcError(err));
    } finally {
      setIsAllocatingTeam(false);
    }
  };

  const handleEquipTeamEchoLoadouts = async () => {
    if (!teamAllocationResult) {
      return;
    }
    setTeamEquipError(null);
    setTeamEquipStatus(null);

    const assignments: TeamEquipAssignment[] = teamAllocationResult.allocations
      .filter((alloc) => alloc.loadout !== null && alloc.loadout.echo_ids.length > 0)
      .map((alloc) => ({
        resonator_id: alloc.resonator_id,
        echo_ids: alloc.loadout?.echo_ids ?? [],
      }));

    if (assignments.length === 0) {
      setTeamEquipError({
        code: "INVALID_INPUT",
        message: "Aucun loadout valide à équiper dans ce résultat d'allocation.",
      });
      return;
    }

    setIsEquippingTeam(true);
    try {
      const equippedCount = await onEquipTeamEchoLoadouts(assignments);
      setTeamEquipStatus(
        `Équipe équipée : ${equippedCount} Écho(s) verrouillé(s) sur ${assignments.length} membre(s) sans conflit !`,
      );
      try {
        const refreshed = await onListEchoes();
        setLoadedEchoes(refreshed);
        onEchoesChanged?.(refreshed);
      } catch {
        // Non-blocking refresh outside desktop runtime.
      }
    } catch (err) {
      setTeamEquipError(parseIpcError(err));
    } finally {
      setIsEquippingTeam(false);
    }
  };

  return (
    <div className="page-stack">
      {loadError && (
        <div className="error-banner" role="alert">
          <span className="error-code">{loadError.code}</span>
          <span>{loadError.message}</span>
        </div>
      )}

      {/* Section A — Mes Résonateurs (Builds sauvegardés) */}
      <section className="card card-wide" aria-labelledby="roster-builds-heading">
        <div className="section-header-row">
          <div>
            <h2 id="roster-builds-heading" className="card-title">
              Mes Résonateurs (Builds sauvegardés)
            </h2>
            <p className="card-description">
              Configurez le niveau, la Séquence (S0–S6) et l'arme (R1–R5) de vos Résonateurs. Les
              Échos verrouillés sur un Résonateur sont automatiquement liés à son build.
            </p>
          </div>
          <span className="badge-sonata">{builds.length} build(s) enregistré(s)</span>
        </div>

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
                onChange={(e) => setBuildWeaponId(e.target.value)}
              >
                <option value="">Aucune arme assignée</option>
                {weapons.map((weapon) => (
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

        {builds.length === 0 ? (
          <p className="empty-state">
            Aucun build Résonateur sauvegardé pour le moment. Sélectionnez un personnage ci-dessus
            pour enregistrer son équipement.
          </p>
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
                    <div>
                      <h3 className="echo-card-title">{resonatorName}</h3>
                      <div className="badge-row">
                        {resDef && <span className="badge-sonata">{resDef.element}</span>}
                        <span className="badge-cost">
                          Lv.{build.level} · S{build.sequence_node}
                        </span>
                      </div>
                    </div>
                  </div>

                  <div className="roster-card-meta">
                    <div>
                      <span className="kv-label">Arme</span>
                      <strong>
                        {weaponDef
                          ? `${weaponDef.name} R${build.weapon_rank}`
                          : build.weapon_id
                            ? `${build.weapon_id} R${build.weapon_rank}`
                            : "Aucune arme"}
                      </strong>
                    </div>
                    <div>
                      <span className="kv-label">Échos verrouillés</span>
                      <span
                        className={lockedEchoes.length >= 5 ? "badge-zero-touch" : "badge-locked"}
                        data-testid={`build-echo-count-${build.resonator_id}`}
                      >
                        {lockedEchoes.length} / 5 Écho(s)
                      </span>
                    </div>
                  </div>

                  <div className="roster-card-actions">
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
                      onClick={() => void handleDeleteBuild(build)}
                    >
                      Supprimer
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </section>

      {/* Section B — Mes Équipes (3 persos) & Simulateur de Rotation */}
      <section className="card card-wide" aria-labelledby="roster-teams-heading">
        <div className="section-header-row">
          <div>
            <h2 id="roster-teams-heading" className="card-title">
              Mes Équipes (3 persos) &amp; Simulateur de Rotation ToA
            </h2>
            <p className="card-description">
              Composez vos équipes de 3 Résonateurs, ajustez les buffs d'étage ToA du cycle, simulez
              le DPS théorique d'équipe et envoyez le preset en 1 clic vers Télémétrie.
            </p>
          </div>
          <span className="badge-sonata">{teams.length} équipe(s) enregistrée(s)</span>
        </div>

        <form onSubmit={(e) => void handleSaveTeam(e)}>
          <div className="meta-template-bar" data-testid="meta-team-templates-bar">
            <div className="stage-preset-bar-title">Templates d'Équipes Méta 2.x</div>
            <div className="stage-preset-row">
              <div className="field stage-preset-select-field">
                <label htmlFor="meta-team-template-select">Template d'équipe (1 clic)</label>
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
          </div>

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
                      <div>
                        <h4 className="echo-card-title">{team.name}</h4>
                        <span className="text-muted">
                          {resolvedMembers.join(" · ")} — Rotation {team.target_rotation_secs}s
                        </span>
                      </div>
                    </div>
                    <div className="roster-card-actions">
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
                        onClick={() => void handleDeleteTeam(team)}
                      >
                        Supprimer
                      </button>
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
              <h3 className="subsection-title">Étage ToA &amp; Buffs d'Étage / Équipe Éditables</h3>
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
                  onChange={(e) => setPresetModeInput(e.target.value === "WhiWa" ? "WhiWa" : "ToA")}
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
              <div className="success-banner" aria-live="polite" data-testid="roster-preset-status">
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
              <label htmlFor="roster-buff-skill-lib">Skill/Lib DMG %</label>
              <input
                id="roster-buff-skill-lib"
                type="number"
                step="1"
                min="0"
                value={buffSkillLibPct}
                onChange={(e) => setBuffSkillLibPct(e.target.value)}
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
                Boss : <strong>{selectedFloor.boss_name}</strong> (Lv.{selectedFloor.enemy_level})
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
        <div className="team-allocator-panel" data-testid="team-echo-allocator-panel">
          <div className="section-header-row">
            <div>
              <h3 className="subsection-title">Optimiseur d'Échos d'Équipe (Sans conflit)</h3>
              <p className="text-muted">
                Alloue automatiquement les meilleurs Échos de l'inventaire à chaque membre de
                l'équipe active sans jamais assigner deux fois la même pièce.
              </p>
            </div>
            {teamAllocationResult && (
              <span
                className={
                  teamAllocationResult.all_members_satisfied ? "badge-zero-touch" : "badge-warn"
                }
                data-testid="team-alloc-summary-badge"
              >
                {teamAllocationResult.total_echoes_assigned} Écho(s) assigné(s) · 0 conflit
              </span>
            )}
          </div>

          <div className="team-allocator-controls">
            <div className="field team-allocator-priority-field">
              <label htmlFor="team-alloc-priority">Ordre de priorité d'allocation</label>
              <select
                id="team-alloc-priority"
                value={priorityOrderKey}
                onChange={(e) => setPriorityOrderKey(e.target.value)}
              >
                {TEAM_PRIORITY_ORDERS.map((order) => {
                  const slotNames = [slot1Id, slot2Id, slot3Id].map((id, idx) =>
                    id ? (resonatorById.get(id)?.name ?? id) : `Slot ${idx + 1}`,
                  );
                  const preview = order.indices.map((idx) => slotNames[idx]).join(" → ");
                  return (
                    <option key={order.key} value={order.key}>
                      {order.shortLabel} ({preview})
                    </option>
                  );
                })}
              </select>
            </div>

            <div className="team-allocator-checkboxes">
              <label className="telemetry-checkbox-label" htmlFor="team-alloc-enforce-meta">
                <input
                  id="team-alloc-enforce-meta"
                  type="checkbox"
                  checked={enforceMetaSonatas}
                  onChange={(e) => setEnforceMetaSonatas(e.target.checked)}
                />
                <span>Respecter les sets Sonata méta de chaque perso</span>
              </label>

              <label className="telemetry-checkbox-label" htmlFor="team-alloc-ignore-locks">
                <input
                  id="team-alloc-ignore-locks"
                  type="checkbox"
                  checked={ignoreTeamLocks}
                  onChange={(e) => setIgnoreTeamLocks(e.target.checked)}
                />
                <span>Ré-allouer librement les échos de l'équipe</span>
              </label>
            </div>
          </div>

          {teamAllocationError && (
            <div className="error-banner" role="alert" data-testid="team-alloc-error">
              <span className="error-code">{teamAllocationError.code}</span>
              <span>{teamAllocationError.message}</span>
            </div>
          )}

          {teamEquipStatus && (
            <div className="success-banner" aria-live="polite" data-testid="team-equip-status">
              {teamEquipStatus}
            </div>
          )}

          {teamEquipError && (
            <div className="error-banner" role="alert" data-testid="team-equip-error">
              <span className="error-code">{teamEquipError.code}</span>
              <span>{teamEquipError.message}</span>
            </div>
          )}

          <div className="team-allocator-actions">
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => void handleOptimizeTeamEchoes()}
              disabled={isAllocatingTeam}
            >
              {isAllocatingTeam ? "Optimisation d'équipe..." : "Optimiser les Échos de l'équipe"}
            </button>

            {teamAllocationResult && teamAllocationResult.total_echoes_assigned > 0 && (
              <button
                type="button"
                className="btn btn-equip-team"
                onClick={() => void handleEquipTeamEchoLoadouts()}
                disabled={isEquippingTeam}
              >
                {isEquippingTeam
                  ? "Verrouillage en cours..."
                  : "Équiper toute l'équipe (Verrouiller les Échos)"}
              </button>
            )}
          </div>

          {teamAllocationResult && (
            <div className="team-alloc-grid" data-testid="team-alloc-results-grid">
              {teamAllocationResult.allocations.map((alloc) => {
                const resDef = resonatorById.get(alloc.resonator_id);
                const scalingStat = resDef?.scaling_stat ?? "Atk";
                const weaponLabel = teamAllocationWeapons[alloc.resonator_id] ?? null;
                const loadout = alloc.loadout;

                return (
                  <article
                    key={alloc.resonator_id}
                    className={`team-alloc-card ${loadout ? "" : "team-alloc-card--warn"}`}
                    data-testid={`team-alloc-card-${alloc.resonator_id}`}
                  >
                    <div className="team-alloc-card-header">
                      <div>
                        <div className="badge-row">
                          <span className="badge-cost">Priorité #{alloc.priority_rank}</span>
                          {resDef && <span className="badge-sonata">{resDef.element}</span>}
                        </div>
                        <h4 className="echo-card-title">{alloc.resonator_name}</h4>
                        {weaponLabel && <span className="text-muted">{weaponLabel}</span>}
                      </div>
                      {loadout && (
                        <span className="badge-zero-touch">
                          {loadout.echo_ids.length} Écho(s) · {loadout.total_cost}/12
                        </span>
                      )}
                    </div>

                    {loadout ? (
                      <>
                        <div
                          className="team-alloc-stat-sheet"
                          data-testid={`team-alloc-stats-${alloc.resonator_id}`}
                        >
                          <div
                            className={`stat-sheet-chip ${
                              scalingStat === "Atk" ? "stat-sheet-chip--primary" : ""
                            }`}
                          >
                            <span className="stat-sheet-label">
                              {scalingStat === "Hp" ? "HP" : scalingStat === "Def" ? "DEF" : "ATK"}
                            </span>
                            <span className="stat-sheet-value">
                              {formatNumber(
                                scalingStat === "Hp"
                                  ? loadout.aggregated_stats.hp
                                  : scalingStat === "Def"
                                    ? loadout.aggregated_stats.def
                                    : loadout.aggregated_stats.atk,
                                0,
                              )}
                            </span>
                          </div>
                          <div className="stat-sheet-chip">
                            <span className="stat-sheet-label">CR / CD</span>
                            <span className="stat-sheet-value">
                              {formatPercentFromDecimal(loadout.aggregated_stats.crit_rate, 1)} /{" "}
                              {formatPercentFromDecimal(
                                loadout.aggregated_stats.crit_dmg_multiplier,
                                1,
                              )}
                            </span>
                          </div>
                          <div className="stat-sheet-chip">
                            <span className="stat-sheet-label">ER</span>
                            <span className="stat-sheet-value">
                              {formatPercentFromDecimal(loadout.aggregated_stats.energy_regen, 1)}
                            </span>
                          </div>
                        </div>

                        <ul
                          className="team-alloc-echo-list"
                          data-testid={`team-alloc-echoes-${alloc.resonator_id}`}
                        >
                          {loadout.echo_ids.map((echoId, echoIdx) => {
                            const echo = echoById.get(echoId);
                            return (
                              <li key={echoId} className="team-alloc-echo-item">
                                <div className="team-alloc-echo-main">
                                  {echoIdx === 0 && (
                                    <span className="team-alloc-slot1-tag">Slot 1</span>
                                  )}
                                  <strong>{echo ? echo.name : echoId}</strong>
                                </div>
                                {echo && (
                                  <div className="team-alloc-echo-meta">
                                    <span>{formatEchoCost(echo.cost)}</span>
                                    <span>· {echo.sonata_set}</span>
                                    <span>· {formatMainStatKind(echo.main_stat_kind)}</span>
                                  </div>
                                )}
                              </li>
                            );
                          })}
                        </ul>

                        {renderMemberActivePassives(
                          loadout.active_passives,
                          `alloc-${alloc.resonator_id}`,
                        )}

                        {loadout.crit_ratio_warning && (
                          <div className="crit-warning-pill">{loadout.crit_ratio_warning}</div>
                        )}
                      </>
                    ) : (
                      <div
                        className="warning-banner"
                        role="alert"
                        data-testid={`team-alloc-warning-${alloc.resonator_id}`}
                      >
                        {alloc.warning ??
                          "Aucun loadout compatible trouvé avec les Échos disponibles restants."}
                      </div>
                    )}
                  </article>
                );
              })}
            </div>
          )}
        </div>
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
                {" · "}Requis : {formatNumber(simulationSummary.clearability.required_dps, 0)} DPS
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
                  memberSeq > 0 ? formatSequenceSummary(resDef, memberSeq) : "Séquence S0 (base)";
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
                          ER : <strong>{formatPercentFromDecimal(contrib.energy_regen, 1)}</strong>{" "}
                          / Min {formatPercentFromDecimal(contrib.min_energy_regen, 1)}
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

          {onSendTeamToTelemetry && (
            <div className="form-footer">
              <button
                type="button"
                className="btn btn-primary"
                onClick={handleSendPresetToTelemetry}
              >
                Utiliser cette équipe en Télémétrie →
              </button>
            </div>
          )}
        </section>
      )}

      {/* Section C — Collapsible ToA Vigor Planner (30★ / 36★) */}
      <section
        className="card card-wide"
        aria-labelledby="toa-vigor-planner-heading"
        data-testid="toa-vigor-planner-section"
      >
        <details className="toa-vigor-details" open>
          <summary className="toa-vigor-summary">
            <div className="toa-vigor-summary-title">
              <h2 id="toa-vigor-planner-heading" className="card-title">
                Planificateur de Vigor ToA (30★ / 36★)
              </h2>
              <p className="card-description">
                Planifiez vos équipes sur Resonant, Echoing et Hazard Tower (plafond de 10 Vigor par
                Résonateur) avec alertes de dépassement et de résistances élémentaires.
              </p>
            </div>
            <div className="toa-vigor-summary-pills">
              <span className="badge-sonata" data-testid="toa-vigor-crests-pill">
                {activeToaEvaluation.total_expected_crests} /{" "}
                {activeToaEvaluation.max_possible_crests}★
              </span>
              <span
                className={activeToaEvaluation.is_valid ? "badge-zero-touch" : "badge-danger"}
                data-testid="toa-vigor-validity-pill"
              >
                {activeToaEvaluation.is_valid
                  ? "Vigor OK"
                  : `⚠️ ${activeToaEvaluation.over_budget_resonators.length} dépassement(s)`}
              </span>
            </div>
          </summary>

          <div className="toa-vigor-body">
            <div className="toa-vigor-toolbar">
              <fieldset className="optimizer-mode-bar toa-mode-toggle" aria-label="Mode ToA">
                <button
                  type="button"
                  className={`optimizer-mode-btn ${
                    !toaPlan.include_extended_hazard ? "optimizer-mode-btn--active" : ""
                  }`}
                  aria-pressed={!toaPlan.include_extended_hazard}
                  onClick={() => handleToggleToaMode(false)}
                  disabled={isSavingToaPlan}
                >
                  Mode 30★ (Classique)
                </button>
                <button
                  type="button"
                  className={`optimizer-mode-btn ${
                    toaPlan.include_extended_hazard ? "optimizer-mode-btn--active" : ""
                  }`}
                  aria-pressed={toaPlan.include_extended_hazard}
                  onClick={() => handleToggleToaMode(true)}
                  disabled={isSavingToaPlan}
                >
                  Mode 36★ (Hazard F3–F4)
                </button>
              </fieldset>

              <div className="toa-vigor-toolbar-actions">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={handleResetToaPlan}
                  disabled={isSavingToaPlan}
                >
                  Réinitialiser
                </button>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={() => void persistToaPlan(toaPlan)}
                  disabled={isSavingToaPlan}
                >
                  {isSavingToaPlan ? "Enregistrement..." : "Enregistrer le plan ToA"}
                </button>
              </div>
            </div>

            {toaPlanStatus && (
              <div className="success-banner" aria-live="polite" data-testid="toa-vigor-status">
                {toaPlanStatus}
              </div>
            )}

            {toaPlanError && (
              <div className="error-banner" role="alert" data-testid="toa-vigor-error">
                <span className="error-code">{toaPlanError.code}</span>
                <span>{toaPlanError.message}</span>
              </div>
            )}

            <div className="toa-wings-grid" data-testid="toa-wings-grid">
              {TOA_WINGS_META.map(({ wing, title, subtitle }) => {
                const wingSlots = activeToaEvaluation.slots.filter((slot) => slot.wing === wing);
                return (
                  <div
                    key={wing}
                    className="toa-wing-column"
                    data-testid={`toa-wing-${wing.toLowerCase()}`}
                  >
                    <div className="toa-wing-header">
                      <h3 className="subsection-title">{title}</h3>
                      <span className="text-muted">{subtitle}</span>
                    </div>

                    <div className="toa-wing-slots">
                      {wingSlots.map((slot) => {
                        const assigned = toaAssignmentBySlotId.get(slot.slot_id);
                        const matchingSavedTeam = assigned?.team_id
                          ? teams.find((team) => team.id === assigned.team_id)
                          : undefined;
                        const hasCustomAssignment =
                          Boolean(assigned) &&
                          assigned !== undefined &&
                          assigned.resonator_ids.length > 0 &&
                          !matchingSavedTeam;
                        const selectValue = matchingSavedTeam
                          ? matchingSavedTeam.id
                          : hasCustomAssignment
                            ? "__custom__"
                            : "";
                        const customLabel = hasCustomAssignment
                          ? assigned.resonator_ids
                              .map((id) => resonatorById.get(id)?.name ?? id)
                              .join(" · ")
                          : "";
                        const slotHasConflict = activeToaEvaluation.resistance_conflicts.some(
                          (conflict) => conflict.slot_id === slot.slot_id,
                        );

                        return (
                          <div
                            key={slot.slot_id}
                            className={`toa-slot-card ${
                              slotHasConflict ? "toa-slot-card--warn" : ""
                            }`}
                            data-testid={`toa-slot-${slot.slot_id}`}
                          >
                            <div className="toa-slot-top">
                              <span className="toa-slot-label">Floor {slot.floor}</span>
                              <div className="toa-slot-badges">
                                <span className="badge-cost">{slot.vigor_cost}V</span>
                                <span className="badge-sonata">{slot.max_crests}★</span>
                                {slot.resistant_elements.map((element) => (
                                  <span
                                    key={`${slot.slot_id}-res-${element}`}
                                    className="toa-res-pill"
                                    title={`Haute résistance ${element} sur cet étage`}
                                  >
                                    RES {element}
                                  </span>
                                ))}
                              </div>
                            </div>

                            <select
                              aria-label={`Équipe pour ${slot.label}`}
                              data-testid={`toa-slot-select-${slot.slot_id}`}
                              value={selectValue}
                              onChange={(e) =>
                                handleAssignTeamToToaFloor(slot.slot_id, e.target.value)
                              }
                            >
                              <option value="">Aucune</option>
                              {hasCustomAssignment && (
                                <option value="__custom__" disabled>
                                  Perso : {customLabel}
                                </option>
                              )}
                              {teams.map((team) => {
                                const memberNames = team.member_ids
                                  .map((id) => resonatorById.get(id)?.name ?? id)
                                  .join(" · ");
                                return (
                                  <option key={team.id} value={team.id}>
                                    {team.name} ({memberNames})
                                  </option>
                                );
                              })}
                            </select>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                );
              })}
            </div>

            {activeToaEvaluation.resistance_conflicts.length > 0 && (
              <div className="warning-banner" role="alert" data-testid="toa-resistance-warnings">
                <strong>⚠️ Alertes de Résistance Élémentaire ToA :</strong>
                <ul className="toa-resistance-list">
                  {activeToaEvaluation.resistance_conflicts.map((conflict) => {
                    const resName =
                      resonatorById.get(conflict.resonator_id)?.name ?? conflict.resonator_id;
                    return (
                      <li key={`${conflict.slot_id}-${conflict.resonator_id}-${conflict.element}`}>
                        <strong>{resName}</strong> ({conflict.element}) — {conflict.message}
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}

            <div className="toa-vigor-usage-section" data-testid="toa-vigor-usage-section">
              <h3 className="subsection-title">
                Compteur de Vigor par Résonateur (Plafond : {MAX_RESONATOR_VIGOR} Vigor)
              </h3>
              {activeToaEvaluation.resonator_usage.length === 0 ? (
                <p className="empty-state">
                  Assignez une équipe sauvegardée à un étage ToA pour suivre la consommation de
                  Vigor par Résonateur.
                </p>
              ) : (
                <div className="toa-vigor-usage-grid" data-testid="toa-vigor-usage-list">
                  {activeToaEvaluation.resonator_usage.map((usage) => {
                    const resDef = resonatorById.get(usage.resonator_id);
                    const resName = resDef?.name ?? usage.resonator_id;
                    const fillPct = Math.min(100, (usage.vigor_used / MAX_RESONATOR_VIGOR) * 100);
                    return (
                      <div
                        key={usage.resonator_id}
                        className={`toa-vigor-usage-card ${
                          usage.over_budget ? "toa-vigor-usage-card--over" : ""
                        }`}
                        data-testid={`toa-vigor-usage-${usage.resonator_id}`}
                      >
                        <div className="toa-vigor-usage-top">
                          <div>
                            <strong>{resName}</strong>
                            {resDef && <span className="text-muted"> ({resDef.element})</span>}
                          </div>
                          <div className="toa-vigor-usage-right">
                            <span
                              className={`toa-vigor-count ${
                                usage.over_budget ? "toa-vigor-count--over" : ""
                              }`}
                            >
                              {usage.vigor_used} / {MAX_RESONATOR_VIGOR} Vigor
                            </span>
                            {usage.over_budget && (
                              <span
                                className="badge-danger"
                                role="alert"
                                data-testid={`toa-over-budget-${usage.resonator_id}`}
                              >
                                ⚠️ Dépassement Vigor !
                              </span>
                            )}
                          </div>
                        </div>

                        <div className="toa-vigor-bar-track" aria-hidden="true">
                          <div
                            className={`toa-vigor-bar-fill ${
                              usage.over_budget ? "toa-vigor-bar-fill--over" : ""
                            }`}
                            style={{ width: `${fillPct}%` }}
                          />
                        </div>

                        <div className="toa-vigor-slots-meta">
                          Étages : {usage.assigned_slots.join(", ")}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </details>
      </section>
    </div>
  );
}
