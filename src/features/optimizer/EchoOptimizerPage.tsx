import { type FormEvent, useEffect, useMemo, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import {
  type AggregatedStats,
  type DamageKind,
  type DpsOptimizeEchoesRequest,
  type DpsOptimizeEchoesResult,
  type Echo,
  type EchoLoadoutPassiveBreakdown,
  type EchoTuningAdvice,
  type EchoTuningAdviceInput,
  type EstimateRefarmRequest,
  type IpcError,
  type OptimizeEchoesRequest,
  type OptimizeEchoesResponse,
  type OptimizerConstraints,
  type RefarmSlotEstimate,
  type ResonatorDefinition,
  type ScalingStat,
  type StaticCatalogResponse,
  type SubstatKind,
  type SubstatRoll,
  type TuningAdviceVerdict,
  type TuningStrategyProfile,
  type WeakLinkReport,
  adviseEchoTuning,
  equipEchoLoadout,
  estimateRefarmGains,
  listEchoes,
  optimizeEchoLoadout,
  optimizeEchoesDps,
  parseIpcError,
} from "../../shared/ipc";
import {
  ALL_SUBSTATS,
  DEFAULT_DESIRED_SUBSTATS,
  SUBSTAT_LABELS,
  buildRotationStepsForResonator,
  filterWeaponsForResonator,
  formatEchoCost,
  formatMainStat,
  formatNumber,
  formatPercentFromDecimal,
  formatSignedPercent,
  getEchoQuantity,
  getElementToneClass,
  getWeaponStatsForRank,
  indexEchoesById,
  isFlatSubstat,
  isOnePieceSonataSet,
  isThreePieceSonataSet,
} from "../../shared/wuwaHelpers";

export type OptimizerMode = "dps" | "rv";

export interface EchoOptimizerPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
  onListEchoes?: () => Promise<Echo[]>;
  onOptimizeEchoLoadout?: (request: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>;
  onOptimizeEchoesDps?: (request: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>;
  onEstimateRefarmGains?: (request: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>;
  onEquipEchoLoadout?: (resonatorId: string, echoIds: string[]) => Promise<number>;
  onAdviseEchoTuning?: (input: EchoTuningAdviceInput) => Promise<EchoTuningAdvice>;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onNotify?: NotifyToastFn;
}

const RANKS = [1, 2, 3, 4, 5] as const;

const TUNING_STRATEGIES: ReadonlyArray<{
  id: TuningStrategyProfile;
  label: string;
  tooltip: string;
}> = [
  {
    id: "Balanced",
    label: "Équilibré (+10 → +15)",
    tooltip:
      "Compromis recommandé : teste jusqu'à +10/+15 avant de couper si aucun Crit ou substat clé n'est sorti.",
  },
  {
    id: "SaveExp",
    label: "Économe en EXP",
    tooltip:
      "Préserve les Tubes d'EXP (75 % remboursés au recyclage) : coupe très tôt (+5/+10) sur les départs faibles.",
  },
  {
    id: "SaveTuners",
    label: "Économe en Tuners",
    tooltip:
      "Préserve les Tuners (seulement 30 % remboursés) : exige un fort potentiel avant de débloquer +15/+20.",
  },
  {
    id: "MinMaxDoubleCrit",
    label: "Min-Max Double Crit",
    tooltip:
      "Optimisation endgame exigeante : coupe rapidement tout Écho dont la probabilité de Double Crit chute trop bas.",
  },
  {
    id: "FastBuild",
    label: "Build Rapide",
    tooltip:
      "Accélère l'équipement d'un nouveau Résonateur : tolère plus de variance et valorise les substats utiles globales.",
  },
];

export const SUBSTAT_ROLL_BOUNDS: Record<
  SubstatKind,
  { min: number; median: number; max: number }
> = {
  CritRate: { min: 0.063, median: 0.084, max: 0.105 },
  CritDmg: { min: 0.126, median: 0.168, max: 0.21 },
  AtkPct: { min: 0.064, median: 0.09, max: 0.116 },
  HpPct: { min: 0.064, median: 0.09, max: 0.116 },
  DefPct: { min: 0.081, median: 0.114, max: 0.147 },
  FlatAtk: { min: 30, median: 45, max: 60 },
  FlatHp: { min: 320, median: 450, max: 580 },
  FlatDef: { min: 40, median: 55, max: 70 },
  EnergyRegen: { min: 0.068, median: 0.096, max: 0.124 },
  BasicDmgPct: { min: 0.064, median: 0.09, max: 0.116 },
  HeavyDmgPct: { min: 0.064, median: 0.09, max: 0.116 },
  SkillDmgPct: { min: 0.064, median: 0.09, max: 0.116 },
  LiberationDmgPct: { min: 0.064, median: 0.09, max: 0.116 },
};

const SUBSTAT_MAX_ROLL: Record<SubstatKind, number> = {
  CritRate: SUBSTAT_ROLL_BOUNDS.CritRate.max,
  CritDmg: SUBSTAT_ROLL_BOUNDS.CritDmg.max,
  AtkPct: SUBSTAT_ROLL_BOUNDS.AtkPct.max,
  HpPct: SUBSTAT_ROLL_BOUNDS.HpPct.max,
  DefPct: SUBSTAT_ROLL_BOUNDS.DefPct.max,
  FlatAtk: SUBSTAT_ROLL_BOUNDS.FlatAtk.max,
  FlatHp: SUBSTAT_ROLL_BOUNDS.FlatHp.max,
  FlatDef: SUBSTAT_ROLL_BOUNDS.FlatDef.max,
  EnergyRegen: SUBSTAT_ROLL_BOUNDS.EnergyRegen.max,
  BasicDmgPct: SUBSTAT_ROLL_BOUNDS.BasicDmgPct.max,
  HeavyDmgPct: SUBSTAT_ROLL_BOUNDS.HeavyDmgPct.max,
  SkillDmgPct: SUBSTAT_ROLL_BOUNDS.SkillDmgPct.max,
  LiberationDmgPct: SUBSTAT_ROLL_BOUNDS.LiberationDmgPct.max,
};

const SUBSTAT_MEDIAN_ROLL: Record<SubstatKind, number> = {
  CritRate: SUBSTAT_ROLL_BOUNDS.CritRate.median,
  CritDmg: SUBSTAT_ROLL_BOUNDS.CritDmg.median,
  AtkPct: SUBSTAT_ROLL_BOUNDS.AtkPct.median,
  HpPct: SUBSTAT_ROLL_BOUNDS.HpPct.median,
  DefPct: SUBSTAT_ROLL_BOUNDS.DefPct.median,
  FlatAtk: SUBSTAT_ROLL_BOUNDS.FlatAtk.median,
  FlatHp: SUBSTAT_ROLL_BOUNDS.FlatHp.median,
  FlatDef: SUBSTAT_ROLL_BOUNDS.FlatDef.median,
  EnergyRegen: SUBSTAT_ROLL_BOUNDS.EnergyRegen.median,
  BasicDmgPct: SUBSTAT_ROLL_BOUNDS.BasicDmgPct.median,
  HeavyDmgPct: SUBSTAT_ROLL_BOUNDS.HeavyDmgPct.median,
  SkillDmgPct: SUBSTAT_ROLL_BOUNDS.SkillDmgPct.median,
  LiberationDmgPct: SUBSTAT_ROLL_BOUNDS.LiberationDmgPct.median,
};

interface AdvisorSubstatEntry {
  kind: SubstatKind;
  rawValue: string;
}

function formatSubstatForInput(kind: SubstatKind, value: number): string {
  if (isFlatSubstat(kind)) {
    return String(Math.round(value));
  }
  return (value * 100).toFixed(1);
}

function parseSubstatFromInput(kind: SubstatKind, raw: string): number | null {
  const normalized = raw.trim().replace(",", ".");
  if (!normalized) {
    return null;
  }
  const parsed = Number(normalized);
  if (!Number.isFinite(parsed) || parsed < 0) {
    return null;
  }
  return isFlatSubstat(kind) ? parsed : parsed / 100;
}

function verdictMeta(verdict: TuningAdviceVerdict): { label: string; className: string } {
  switch (verdict) {
    case "Roll":
      return { label: "CONTINUER (Roll)", className: "advisor-verdict-badge--roll" };
    case "Risky":
      return { label: "RISQUÉ", className: "advisor-verdict-badge--risky" };
    case "Trash":
      return { label: "RECYCLER (Trash)", className: "advisor-verdict-badge--trash" };
    case "Complete":
      return { label: "COMPLET (+25)", className: "advisor-verdict-badge--complete" };
  }
}

interface OptimizationSnapshot {
  mode: OptimizerMode;
  resonator: ResonatorDefinition | null;
  desiredSubstats: SubstatKind[];
  scalingStat: ScalingStat;
  primaryDamageKind: DamageKind;
}

function defaultSubstatsForResonator(resonator: ResonatorDefinition | null): SubstatKind[] {
  if (resonator?.recommended_substats && resonator.recommended_substats.length > 0) {
    return [...resonator.recommended_substats];
  }
  const scaling: ScalingStat = resonator?.scaling_stat ?? "Atk";
  const scalingSubstat: SubstatKind =
    scaling === "Hp" ? "HpPct" : scaling === "Def" ? "DefPct" : "AtkPct";
  const base: SubstatKind[] = ["CritRate", "CritDmg", scalingSubstat, "EnergyRegen"];
  const kind = resonator?.primary_damage_kind;
  if (kind === "Basic") base.push("BasicDmgPct");
  else if (kind === "Heavy") base.push("HeavyDmgPct");
  else if (kind === "Skill") base.push("SkillDmgPct");
  else if (kind === "Liberation") base.push("LiberationDmgPct");
  return base;
}

function computeClientWeakLinks(
  echoIds: string[],
  echoById: Map<string, Echo>,
  desired: SubstatKind[],
): WeakLinkReport[] {
  const uniqueDesired = Array.from(new Set(desired));
  const maxPossibleRv = Math.min(uniqueDesired.length, 5);
  const desiredSet = new Set(uniqueDesired);

  const reports: WeakLinkReport[] = [];
  echoIds.forEach((id, slotIndex) => {
    const echo = echoById.get(id);
    if (!echo) {
      return;
    }
    let currentRv = 0;
    for (const roll of echo.substats) {
      if (desiredSet.has(roll.kind)) {
        const maxVal = SUBSTAT_MAX_ROLL[roll.kind];
        if (Number.isFinite(roll.value) && maxVal > 0) {
          currentRv += Math.max(0, roll.value / maxVal);
        }
      }
    }
    reports.push({
      echo_id: echo.id,
      slot_index: slotIndex,
      current_rv: currentRv,
      max_possible_rv: maxPossibleRv,
      upgrade_headroom: Math.max(0, maxPossibleRv - currentRv),
    });
  });

  return reports.sort(
    (a, b) => b.upgrade_headroom - a.upgrade_headroom || a.slot_index - b.slot_index,
  );
}

function getSkillTypeDmgInfo(
  stats: AggregatedStats,
  damageKind: DamageKind,
): { label: string; value: number } {
  switch (damageKind) {
    case "Basic":
      return { label: "Basic DMG", value: stats.basic_dmg_bonus };
    case "Heavy":
      return { label: "Heavy DMG", value: stats.heavy_dmg_bonus };
    case "Skill":
      return { label: "Skill DMG", value: stats.skill_dmg_bonus };
    case "Liberation":
      return { label: "Lib. DMG", value: stats.liberation_dmg_bonus };
    case "Echo":
      return { label: "Echo DMG", value: stats.echo_dmg_bonus ?? 0 };
    case "Coordinated":
      return { label: "Coord. DMG", value: stats.coordinated_dmg_bonus ?? 0 };
    default:
      return { label: `${damageKind} DMG`, value: 0 };
  }
}

function formatMedianRollValue(kind: SubstatKind, value: number): string {
  if (isFlatSubstat(kind)) {
    return `+${Math.round(value)}`;
  }
  return `+${(value * 100).toFixed(1)}%`;
}

function renderActivePassivesBadges(
  passives: EchoLoadoutPassiveBreakdown | null | undefined,
  testId: string,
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
    <div className="passive-badges-box" data-testid={testId}>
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

export function EchoOptimizerPage({
  catalog = null,
  echoes: externalEchoes,
  onListEchoes = listEchoes,
  onOptimizeEchoLoadout = optimizeEchoLoadout,
  onOptimizeEchoesDps = optimizeEchoesDps,
  onEstimateRefarmGains = estimateRefarmGains,
  onEquipEchoLoadout = equipEchoLoadout,
  onAdviseEchoTuning = adviseEchoTuning,
  onEchoesChanged,
  onNotify,
}: EchoOptimizerPageProps) {
  const resonators = catalog?.resonators ?? [];
  const sonataSets = catalog?.sonata_sets ?? [];
  const weapons = catalog?.weapons ?? [];

  const [mode, setMode] = useState<OptimizerMode>("dps");
  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [selectedResonatorId, setSelectedResonatorId] = useState<string>(
    () => resonators[0]?.id ?? "",
  );
  const [selectedWeaponId, setSelectedWeaponId] = useState<string>(
    () => filterWeaponsForResonator(weapons, resonators[0])[0]?.id ?? "",
  );
  const [selectedWeaponRank, setSelectedWeaponRank] = useState<number>(1);
  const [applyLoadoutPassives, setApplyLoadoutPassives] = useState<boolean>(true);
  const [projectUnmaxedTo25, setProjectUnmaxedTo25] = useState<boolean>(false);
  const [selectedSonata, setSelectedSonata] = useState<string>("");
  const [sonataPieces, setSonataPieces] = useState<"1" | "2" | "3" | "5">("5");
  const [secondarySonata, setSecondarySonata] = useState<string>("");
  const [tertiarySonata, setTertiarySonata] = useState<string>("");
  const [minErBonusPct, setMinErBonusPct] = useState<string>("0");
  const [topN, setTopN] = useState<string>("3");
  const [desiredSubstats, setDesiredSubstats] = useState<SubstatKind[]>([
    ...DEFAULT_DESIRED_SUBSTATS,
  ]);

  const [isOptimizing, setIsOptimizing] = useState(false);
  const [rvResult, setRvResult] = useState<OptimizeEchoesResponse | null>(null);
  const [dpsResult, setDpsResult] = useState<DpsOptimizeEchoesResult | null>(null);
  const [lastOptSnapshot, setLastOptSnapshot] = useState<OptimizationSnapshot | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [equippingIdx, setEquippingIdx] = useState<number | null>(null);
  const [equipStatus, setEquipStatus] = useState<string | null>(null);
  const [equipError, setEquipError] = useState<IpcError | null>(null);

  const [isEstimatingRefarm, setIsEstimatingRefarm] = useState(false);
  const [refarmEstimates, setRefarmEstimates] = useState<RefarmSlotEstimate[] | null>(null);
  const [refarmError, setRefarmError] = useState<IpcError | null>(null);

  const [advisorEchoId, setAdvisorEchoId] = useState<string>("");
  const [advisorStrategy, setAdvisorStrategy] = useState<TuningStrategyProfile>("Balanced");
  const [advisorSubstats, setAdvisorSubstats] = useState<AdvisorSubstatEntry[]>([]);
  const [advisorStockQuantity, setAdvisorStockQuantity] = useState<number>(1);
  const [advisorTargetRv, setAdvisorTargetRv] = useState<string>("");
  const [advisorTargetRvAutoFilled, setAdvisorTargetRvAutoFilled] = useState<boolean>(false);
  const [isAdvisingTuning, setIsAdvisingTuning] = useState<boolean>(false);
  const [tuningAdvice, setTuningAdvice] = useState<EchoTuningAdvice | null>(null);
  const [advisorError, setAdvisorError] = useState<IpcError | null>(null);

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
        // Non-blocking: echo IDs still render cleanly if inventory preview is unavailable.
      });
    return () => {
      active = false;
    };
  }, [externalEchoes, onListEchoes]);

  useEffect(() => {
    if (!selectedResonatorId && resonators.length > 0) {
      setSelectedResonatorId(resonators[0].id);
    }
  }, [resonators, selectedResonatorId]);

  const selectedResonator = useMemo(
    () => resonators.find((res) => res.id === selectedResonatorId) ?? null,
    [resonators, selectedResonatorId],
  );

  const compatibleWeapons = useMemo(
    () => filterWeaponsForResonator(weapons, selectedResonator),
    [selectedResonator, weapons],
  );

  useEffect(() => {
    if (compatibleWeapons.length === 0) {
      return;
    }
    if (
      !selectedWeaponId ||
      (selectedResonator?.weapon_type &&
        !compatibleWeapons.some((weapon) => weapon.id === selectedWeaponId))
    ) {
      setSelectedWeaponId(compatibleWeapons[0].id);
    }
  }, [compatibleWeapons, selectedResonator?.weapon_type, selectedWeaponId]);

  const selectedWeapon = useMemo(
    () =>
      compatibleWeapons.find((weapon) => weapon.id === selectedWeaponId) ??
      weapons.find((weapon) => weapon.id === selectedWeaponId) ??
      null,
    [compatibleWeapons, selectedWeaponId, weapons],
  );

  const echoById = useMemo(() => indexEchoesById(loadedEchoes), [loadedEchoes]);

  const unmaxedEchoes = useMemo(
    () => loadedEchoes.filter((echo) => echo.substats.length < 5),
    [loadedEchoes],
  );

  const activeStrategyMeta = useMemo(
    () => TUNING_STRATEGIES.find((item) => item.id === advisorStrategy) ?? TUNING_STRATEGIES[0],
    [advisorStrategy],
  );

  const sonataById = useMemo(() => new Map(sonataSets.map((set) => [set.id, set])), [sonataSets]);

  const showSecondarySonata =
    Boolean(selectedSonata) &&
    (sonataPieces === "1" || sonataPieces === "2" || sonataPieces === "3");

  const showTertiarySonata = Boolean(selectedSonata) && sonataPieces === "1";

  const secondarySonataOptions = useMemo(
    () =>
      sonataSets.filter(
        (set) => set.name.trim().toLowerCase() !== selectedSonata.trim().toLowerCase(),
      ),
    [selectedSonata, sonataSets],
  );

  const tertiarySonataOptions = useMemo(
    () =>
      sonataSets.filter((set) => {
        const normalized = set.name.trim().toLowerCase();
        return (
          normalized !== selectedSonata.trim().toLowerCase() &&
          normalized !== secondarySonata.trim().toLowerCase()
        );
      }),
    [secondarySonata, selectedSonata, sonataSets],
  );

  const recommendedPrimarySonata = selectedResonator?.recommended_sonata_id
    ? (sonataById.get(selectedResonator.recommended_sonata_id) ?? null)
    : null;
  const recommendedSecondarySonata = selectedResonator?.recommended_secondary_sonata_id
    ? (sonataById.get(selectedResonator.recommended_secondary_sonata_id) ?? null)
    : null;
  const recommendedTertiarySonata = selectedResonator?.recommended_tertiary_sonata_id
    ? (sonataById.get(selectedResonator.recommended_tertiary_sonata_id) ?? null)
    : null;

  const recommendedSonataSummary = useMemo(() => {
    if (!recommendedPrimarySonata || !selectedResonator) {
      return "Libre";
    }
    const primaryPieces =
      selectedResonator.recommended_sonata_pieces ??
      (isOnePieceSonataSet(recommendedPrimarySonata) ? 1 : recommendedSecondarySonata ? 3 : 5);
    const parts = [`${primaryPieces}p ${recommendedPrimarySonata.name}`];
    if (recommendedSecondarySonata) {
      parts.push(`2p ${recommendedSecondarySonata.name}`);
    }
    if (primaryPieces === 1 && recommendedTertiarySonata) {
      parts.push(`2p ${recommendedTertiarySonata.name}`);
    }
    return parts.join(" + ");
  }, [
    recommendedPrimarySonata,
    recommendedSecondarySonata,
    recommendedTertiarySonata,
    selectedResonator,
  ]);

  const handleApplyMetaPreset = () => {
    if (!selectedResonator) {
      return;
    }
    if (recommendedPrimarySonata) {
      setSelectedSonata(recommendedPrimarySonata.name);
      const pieces = selectedResonator.recommended_sonata_pieces;
      const nextPieces: "1" | "2" | "3" | "5" =
        pieces === 1 || isOnePieceSonataSet(recommendedPrimarySonata)
          ? "1"
          : pieces === 3
            ? "3"
            : pieces === 2
              ? "2"
              : "5";
      setSonataPieces(nextPieces);
      if (
        recommendedSecondarySonata &&
        (nextPieces === "1" || nextPieces === "2" || nextPieces === "3")
      ) {
        setSecondarySonata(recommendedSecondarySonata.name);
      } else {
        setSecondarySonata("");
      }
      if (recommendedTertiarySonata && nextPieces === "1") {
        setTertiarySonata(recommendedTertiarySonata.name);
      } else {
        setTertiarySonata("");
      }
    } else {
      setSelectedSonata("");
      setSecondarySonata("");
      setTertiarySonata("");
    }

    const erBonus = Math.max(0, Math.round((selectedResonator.recommended_er_pct ?? 120) - 100));
    setMinErBonusPct(String(erBonus));

    if (
      selectedResonator.recommended_substats &&
      selectedResonator.recommended_substats.length > 0
    ) {
      setDesiredSubstats([...selectedResonator.recommended_substats]);
    }
  };

  const toggleSubstat = (kind: SubstatKind) => {
    setDesiredSubstats((prev) =>
      prev.includes(kind) ? prev.filter((item) => item !== kind) : [...prev, kind],
    );
  };

  const handleOptimize = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(null);
    setEquipStatus(null);
    setEquipError(null);
    setRefarmEstimates(null);
    setRefarmError(null);

    const erBonusPct = Number(minErBonusPct);
    const parsedTopN = Number(topN);
    if (!Number.isFinite(erBonusPct) || erBonusPct < 0) {
      setError({
        code: "INVALID_INPUT",
        message: "Le bonus ER minimum (%) doit être un nombre supérieur ou égal à 0.",
      });
      return;
    }
    if (!Number.isInteger(parsedTopN) || parsedTopN < 1 || parsedTopN > 20) {
      setError({
        code: "INVALID_INPUT",
        message: "Top N doit être un entier compris entre 1 et 20.",
      });
      return;
    }

    const snapshotResonator = selectedResonator;
    const effectiveSecondary = showSecondarySonata && secondarySonata ? secondarySonata : null;
    const effectiveTertiary =
      showTertiarySonata &&
      tertiarySonata &&
      tertiarySonata.toLowerCase() !== effectiveSecondary?.toLowerCase()
        ? tertiarySonata
        : null;
    const constraints: OptimizerConstraints = {
      max_cost: 12,
      max_slots: 5,
      required_sonata: selectedSonata
        ? ([selectedSonata, Number(sonataPieces)] as [string, number])
        : null,
      ...(effectiveSecondary
        ? {
            secondary_sonata_set: effectiveSecondary,
            secondary_sonata_pieces: 2,
          }
        : {}),
      ...(effectiveTertiary
        ? {
            tertiary_sonata_set: effectiveTertiary,
            tertiary_sonata_pieces: 2,
          }
        : {}),
      min_energy_regen_bonus: erBonusPct / 100,
      resonator_id: snapshotResonator ? snapshotResonator.id : null,
      top_n: parsedTopN,
      ...(projectUnmaxedTo25 ? { project_unmaxed_to_25: true } : {}),
    };

    if (mode === "dps") {
      if (!snapshotResonator || !selectedWeapon) {
        setError({
          code: "INVALID_INPUT",
          message: "Sélectionnez un Résonateur et une Arme pour lancer l'optimisation DPS Réel.",
        });
        return;
      }

      const snapshotSubstats = defaultSubstatsForResonator(snapshotResonator);
      const dpsRequest: DpsOptimizeEchoesRequest = {
        resonator_id: snapshotResonator.id,
        weapon_id: selectedWeapon.id,
        weapon_rank: selectedWeaponRank,
        constraints,
        apply_loadout_passives: applyLoadoutPassives,
        top_n: parsedTopN,
      };

      setIsOptimizing(true);
      try {
        const response = await onOptimizeEchoesDps(dpsRequest);
        setDpsResult(response);
        setRvResult(null);
        setLastOptSnapshot({
          mode: "dps",
          resonator: snapshotResonator,
          desiredSubstats: snapshotSubstats,
          scalingStat: snapshotResonator.scaling_stat ?? "Atk",
          primaryDamageKind: snapshotResonator.primary_damage_kind ?? "Skill",
        });
      } catch (err) {
        setDpsResult(null);
        setRvResult(null);
        setLastOptSnapshot(null);
        setError(parseIpcError(err));
      } finally {
        setIsOptimizing(false);
      }
      return;
    }

    if (desiredSubstats.length === 0) {
      setError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins une substat désirée pour scorer les Échos.",
      });
      return;
    }

    const snapshotSubstats = [...desiredSubstats];
    const request: OptimizeEchoesRequest = {
      constraints,
      desired_substats: snapshotSubstats,
    };

    setIsOptimizing(true);
    try {
      const response = await onOptimizeEchoLoadout(request);
      setRvResult(response);
      setDpsResult(null);
      setLastOptSnapshot({
        mode: "rv",
        resonator: snapshotResonator,
        desiredSubstats: snapshotSubstats,
        scalingStat: snapshotResonator?.scaling_stat ?? "Atk",
        primaryDamageKind: snapshotResonator?.primary_damage_kind ?? "Skill",
      });
    } catch (err) {
      setRvResult(null);
      setDpsResult(null);
      setLastOptSnapshot(null);
      setError(parseIpcError(err));
    } finally {
      setIsOptimizing(false);
    }
  };

  const handleEquipLoadout = async (loadoutIdx: number, echoIds: string[]) => {
    const targetResonator = lastOptSnapshot?.resonator ?? selectedResonator;
    if (!targetResonator) {
      setEquipError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un Résonateur cible avant d'équiper un loadout.",
      });
      return;
    }
    setEquippingIdx(loadoutIdx);
    setEquipStatus(null);
    setEquipError(null);
    try {
      const count = await onEquipEchoLoadout(targetResonator.id, echoIds);
      setEquipStatus(
        `Loadout #${loadoutIdx + 1} équipé sur ${targetResonator.name} (${count} écho(s) verrouillé(s)).`,
      );
      onNotify?.({
        tone: "success",
        title: "Loadout équipé",
        detail: `#${loadoutIdx + 1} sur ${targetResonator.name} (${count} écho(s))`,
      });
      try {
        const refreshed = await onListEchoes();
        setLoadedEchoes(refreshed);
        onEchoesChanged?.(refreshed);
      } catch {
        // Non-blocking refresh failure outside Tauri runtime.
      }
    } catch (err) {
      setEquipError(parseIpcError(err));
    } finally {
      setEquippingIdx(null);
    }
  };

  const topLoadoutEchoIds = useMemo(() => {
    if (dpsResult && dpsResult.loadouts.length > 0) {
      return dpsResult.loadouts[0].echo_ids;
    }
    if (rvResult && rvResult.loadouts.length > 0) {
      return rvResult.loadouts[0].echo_ids;
    }
    return null;
  }, [dpsResult, rvResult]);

  const activeWeakLinks = useMemo<WeakLinkReport[]>(() => {
    if (rvResult) {
      return rvResult.weak_links;
    }
    if (dpsResult && dpsResult.loadouts.length > 0) {
      const substats =
        lastOptSnapshot?.desiredSubstats ?? defaultSubstatsForResonator(selectedResonator);
      return computeClientWeakLinks(dpsResult.loadouts[0].echo_ids, echoById, substats);
    }
    return [];
  }, [dpsResult, echoById, lastOptSnapshot, rvResult, selectedResonator]);

  const weakestEchoRv = activeWeakLinks.length > 0 ? activeWeakLinks[0].current_rv : null;

  useEffect(() => {
    if (weakestEchoRv !== null && Number.isFinite(weakestEchoRv)) {
      setAdvisorTargetRv(weakestEchoRv.toFixed(2));
      setAdvisorTargetRvAutoFilled(true);
    }
  }, [weakestEchoRv]);

  const handleLoadAdvisorEcho = (echoId: string) => {
    setAdvisorEchoId(echoId);
    setAdvisorError(null);
    setTuningAdvice(null);
    if (!echoId) {
      setAdvisorStockQuantity(1);
      return;
    }
    const found = echoById.get(echoId);
    if (!found) {
      setAdvisorStockQuantity(1);
      return;
    }
    const entries: AdvisorSubstatEntry[] = found.substats.slice(0, 5).map((roll) => ({
      kind: roll.kind,
      rawValue: formatSubstatForInput(roll.kind, roll.value),
    }));
    setAdvisorSubstats(entries);
    setAdvisorStockQuantity(getEchoQuantity(found));
  };

  const handleToggleAdvisorSubstat = (kind: SubstatKind) => {
    setAdvisorEchoId("");
    setAdvisorError(null);
    setTuningAdvice(null);
    setAdvisorSubstats((prev) => {
      if (prev.some((entry) => entry.kind === kind)) {
        return prev.filter((entry) => entry.kind !== kind);
      }
      if (prev.length >= 5) {
        return prev;
      }
      return [
        ...prev,
        {
          kind,
          rawValue: formatSubstatForInput(kind, SUBSTAT_MEDIAN_ROLL[kind]),
        },
      ];
    });
  };

  const handleAdvisorSubstatValueChange = (kind: SubstatKind, rawValue: string) => {
    setAdvisorEchoId("");
    setAdvisorError(null);
    setAdvisorSubstats((prev) =>
      prev.map((entry) => (entry.kind === kind ? { ...entry, rawValue } : entry)),
    );
  };

  const handleRemoveAdvisorSubstat = (kind: SubstatKind) => {
    setAdvisorEchoId("");
    setAdvisorError(null);
    setTuningAdvice(null);
    setAdvisorSubstats((prev) => prev.filter((entry) => entry.kind !== kind));
  };

  const handleClearAdvisorSubstats = () => {
    setAdvisorEchoId("");
    setAdvisorSubstats([]);
    setAdvisorStockQuantity(1);
    setTuningAdvice(null);
    setAdvisorError(null);
  };

  const handleAnalyzeTuning = async () => {
    setAdvisorError(null);
    const parsedRolls: SubstatRoll[] = [];
    for (const entry of advisorSubstats) {
      const parsedVal = parseSubstatFromInput(entry.kind, entry.rawValue);
      if (parsedVal === null) {
        setAdvisorError({
          code: "INVALID_INPUT",
          message: `Valeur invalide pour ${SUBSTAT_LABELS[entry.kind]} (nombre positif attendu).`,
        });
        return;
      }
      parsedRolls.push({ kind: entry.kind, value: parsedVal });
    }

    let parsedTargetRv: number | null = null;
    if (advisorTargetRv.trim() !== "") {
      const val = Number(advisorTargetRv.trim().replace(",", "."));
      if (!Number.isFinite(val) || val < 0) {
        setAdvisorError({
          code: "INVALID_INPUT",
          message: "Le Roll Value cible doit être un nombre supérieur ou égal à 0.",
        });
        return;
      }
      parsedTargetRv = val;
    }

    const input: EchoTuningAdviceInput = {
      current_substats: parsedRolls,
      desired_substats:
        desiredSubstats.length > 0 ? [...desiredSubstats] : [...DEFAULT_DESIRED_SUBSTATS],
      target_min_roll_value: parsedTargetRv,
      strategy: advisorStrategy,
      ...(advisorStockQuantity > 1 ? { stock_quantity: advisorStockQuantity } : {}),
    };

    setIsAdvisingTuning(true);
    try {
      const advice = await onAdviseEchoTuning(input);
      setTuningAdvice(advice);
    } catch (err) {
      setTuningAdvice(null);
      setAdvisorError(parseIpcError(err));
    } finally {
      setIsAdvisingTuning(false);
    }
  };

  const handleEstimateRefarm = async () => {
    setRefarmError(null);
    const snapshotResonator = lastOptSnapshot?.resonator ?? null;
    const snapshotSubstats = lastOptSnapshot?.desiredSubstats ?? [];
    if (!topLoadoutEchoIds || !snapshotResonator || !selectedWeapon) {
      setRefarmError({
        code: "INVALID_INPUT",
        message: "Optimisez d'abord un loadout avec un Résonateur et une Arme sélectionnés.",
      });
      return;
    }

    const weaponStats = getWeaponStatsForRank(selectedWeapon, selectedWeaponRank);
    if (!weaponStats) {
      setRefarmError({
        code: "INVALID_INPUT",
        message: "Impossible de charger les statistiques de l'arme sélectionnée.",
      });
      return;
    }

    const request: EstimateRefarmRequest = {
      resonator: snapshotResonator.base_stats_lvl90,
      weapon: weaponStats,
      echo_ids: topLoadoutEchoIds,
      desired_substats: snapshotSubstats,
      steps: buildRotationStepsForResonator(snapshotResonator),
      duration_secs: 25,
      enemy: {
        level: 100,
        base_resistance: 0.1,
        resistance_shred: 0,
        def_ignore: 0,
        def_reduction: 0,
      },
    };

    setIsEstimatingRefarm(true);
    try {
      const estimates = await onEstimateRefarmGains(request);
      setRefarmEstimates(estimates);
    } catch (err) {
      setRefarmEstimates(null);
      setRefarmError(parseIpcError(err));
    } finally {
      setIsEstimatingRefarm(false);
    }
  };

  const hasResults = Boolean(dpsResult || rvResult);
  const equipTargetName = (lastOptSnapshot?.resonator ?? selectedResonator)?.name ?? null;
  const activeScalingStat: ScalingStat =
    lastOptSnapshot?.scalingStat ?? selectedResonator?.scaling_stat ?? "Atk";
  const activePrimaryKind: DamageKind =
    lastOptSnapshot?.primaryDamageKind ?? selectedResonator?.primary_damage_kind ?? "Skill";

  const maxSensitivityPct = useMemo(() => {
    if (!dpsResult || dpsResult.top_substat_sensitivity.length === 0) {
      return 1;
    }
    return Math.max(
      0.01,
      ...dpsResult.top_substat_sensitivity.map((item) => Math.max(0, item.dps_gain_pct)),
    );
  }, [dpsResult]);

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="echo-optimizer-heading">
        <div className="section-header-row">
          <div>
            <h2 id="echo-optimizer-heading" className="card-title">
              Optimiseur combinatoire d'Échos (DPS Réel &amp; 12-Cost)
            </h2>
            <p className="card-description">
              Meilleure combinaison 12-Cost de votre inventaire en DPS Réel ou Roll Value.
            </p>
          </div>
          {selectedResonator && (
            <span
              className={`elem-badge ${getElementToneClass(selectedResonator.element)}`}
              data-testid="optimizer-resonator-element-badge"
            >
              {selectedResonator.name} · {selectedResonator.element}
            </span>
          )}
        </div>

        <fieldset
          className="optimizer-mode-bar"
          aria-label="Mode d'optimisation des Échos"
          data-testid="optimizer-mode-selector"
        >
          <button
            type="button"
            className={`optimizer-mode-btn ${mode === "dps" ? "optimizer-mode-btn--active" : ""}`}
            aria-pressed={mode === "dps"}
            onClick={() => {
              setMode("dps");
              setError(null);
            }}
          >
            DPS Réel (Recommandé)
          </button>
          <button
            type="button"
            className={`optimizer-mode-btn ${mode === "rv" ? "optimizer-mode-btn--active" : ""}`}
            aria-pressed={mode === "rv"}
            onClick={() => {
              setMode("rv");
              setError(null);
            }}
          >
            Roll Value (RV)
          </button>
        </fieldset>

        <form onSubmit={handleOptimize}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="opt-resonator">Résonateur cible</label>
              <select
                id="opt-resonator"
                value={selectedResonatorId}
                onChange={(e) => setSelectedResonatorId(e.target.value)}
              >
                {resonators.length === 0 ? (
                  <option value="">Catalogue non chargé (libre)</option>
                ) : (
                  resonators.map((res) => (
                    <option key={res.id} value={res.id}>
                      {res.name} ({res.element})
                    </option>
                  ))
                )}
              </select>
            </div>

            {mode === "dps" && (
              <>
                <div className="field">
                  <label htmlFor="opt-dps-weapon">Arme</label>
                  <select
                    id="opt-dps-weapon"
                    value={selectedWeaponId}
                    onChange={(e) => setSelectedWeaponId(e.target.value)}
                  >
                    {compatibleWeapons.length === 0 ? (
                      <option value="">Aucune arme chargée</option>
                    ) : (
                      compatibleWeapons.map((weapon) => (
                        <option key={weapon.id} value={weapon.id}>
                          {weapon.name} ({weapon.weapon_type})
                        </option>
                      ))
                    )}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="opt-dps-weapon-rank">Rang Arme (R1–R5)</label>
                  <select
                    id="opt-dps-weapon-rank"
                    value={selectedWeaponRank}
                    onChange={(e) => setSelectedWeaponRank(Number(e.target.value))}
                  >
                    {RANKS.map((rank) => (
                      <option key={rank} value={rank}>
                        R{rank}
                      </option>
                    ))}
                  </select>
                </div>
              </>
            )}

            <div className="field">
              <label htmlFor="opt-sonata">Set Sonata requis (optionnel)</label>
              <select
                id="opt-sonata"
                value={selectedSonata}
                onChange={(e) => {
                  const next = e.target.value;
                  setSelectedSonata(next);
                  const matchedSet = sonataSets.find((s) => s.name === next);
                  if (isOnePieceSonataSet(matchedSet)) {
                    setSonataPieces("1");
                  } else if (isThreePieceSonataSet(matchedSet) && sonataPieces === "1") {
                    setSonataPieces("3");
                  } else if (next && sonataPieces === "1") {
                    setSonataPieces("5");
                  }
                  if (!next || next.toLowerCase() === secondarySonata.toLowerCase()) {
                    setSecondarySonata("");
                  }
                  if (!next || next.toLowerCase() === tertiarySonata.toLowerCase()) {
                    setTertiarySonata("");
                  }
                }}
              >
                <option value="">Aucune contrainte</option>
                {sonataSets.map((set) => (
                  <option key={set.id} value={set.name}>
                    {set.name}
                    {set.element_bonus ? ` (${set.element_bonus})` : ""}
                    {isOnePieceSonataSet(set) ? " [1p]" : ""}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="opt-sonata-pieces">Nombre de pièces Sonata</label>
              <select
                id="opt-sonata-pieces"
                value={sonataPieces}
                onChange={(e) => {
                  const nextPieces = e.target.value as "1" | "2" | "3" | "5";
                  setSonataPieces(nextPieces);
                  if (nextPieces === "5") {
                    setSecondarySonata("");
                    setTertiarySonata("");
                  } else if (nextPieces !== "1") {
                    setTertiarySonata("");
                  }
                }}
                disabled={!selectedSonata}
              >
                <option value="5">5 pièces</option>
                <option value="3">3 pièces</option>
                <option value="2">2 pièces</option>
                <option value="1">1 pièce (1+2+2)</option>
              </select>
            </div>

            {showSecondarySonata && (
              <div className="field">
                <label htmlFor="opt-secondary-sonata">2e Set Sonata (2p, optionnel)</label>
                <select
                  id="opt-secondary-sonata"
                  value={secondarySonata}
                  onChange={(e) => {
                    const nextSecondary = e.target.value;
                    setSecondarySonata(nextSecondary);
                    if (
                      nextSecondary &&
                      nextSecondary.toLowerCase() === tertiarySonata.toLowerCase()
                    ) {
                      setTertiarySonata("");
                    }
                  }}
                >
                  <option value="">Aucun (libre)</option>
                  {secondarySonataOptions.map((set) => (
                    <option key={set.id} value={set.name}>
                      {set.name}
                      {set.element_bonus ? ` (${set.element_bonus})` : ""}
                    </option>
                  ))}
                </select>
              </div>
            )}

            {showTertiarySonata && (
              <div className="field">
                <label htmlFor="opt-tertiary-sonata">3e Set Sonata (2p, optionnel)</label>
                <select
                  id="opt-tertiary-sonata"
                  value={tertiarySonata}
                  onChange={(e) => setTertiarySonata(e.target.value)}
                >
                  <option value="">Aucun (libre)</option>
                  {tertiarySonataOptions.map((set) => (
                    <option key={set.id} value={set.name}>
                      {set.name}
                      {set.element_bonus ? ` (${set.element_bonus})` : ""}
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div className="field">
              <label htmlFor="opt-min-er">Min ER Bonus (%)</label>
              <input
                id="opt-min-er"
                type="number"
                step="any"
                min="0"
                value={minErBonusPct}
                onChange={(e) => setMinErBonusPct(e.target.value)}
              />
            </div>

            <div className="field">
              <label htmlFor="opt-top-n">Top N Loadouts</label>
              <input
                id="opt-top-n"
                type="number"
                step="1"
                min="1"
                max="20"
                value={topN}
                onChange={(e) => setTopN(e.target.value)}
              />
            </div>
          </div>

          <div className="loadout-passives-toggle">
            <div className="team-allocator-checkboxes">
              {mode === "dps" && (
                <label className="telemetry-checkbox-label" htmlFor="opt-dps-apply-passives">
                  <input
                    id="opt-dps-apply-passives"
                    type="checkbox"
                    checked={applyLoadoutPassives}
                    onChange={(e) => setApplyLoadoutPassives(e.target.checked)}
                  />
                  <span>Appliquer auto. bonus Sonata &amp; Écho principal</span>
                </label>
              )}
              <label className="telemetry-checkbox-label" htmlFor="opt-project-unmaxed-ev">
                <input
                  id="opt-project-unmaxed-ev"
                  type="checkbox"
                  data-testid="project-unmaxed-ev-checkbox"
                  checked={projectUnmaxedTo25}
                  onChange={(e) => setProjectUnmaxedTo25(e.target.checked)}
                />
                <span>Projeter les Échos non maxés (&lt; 5 substats) en valeur espérée +25</span>
              </label>
            </div>
          </div>

          {selectedResonator && (
            <div className="meta-guide-card" data-testid="meta-build-guide">
              <div className="meta-guide-header">
                <div>
                  <span className="kv-label">Guide Build Méta — {selectedResonator.name}</span>
                  <div className="badge-row">
                    <span
                      className={`elem-badge ${getElementToneClass(selectedResonator.element)}`}
                    >
                      {selectedResonator.element}
                    </span>
                    <span className="badge-sonata">{selectedResonator.role ?? "Main DPS"}</span>
                    <span className="badge-cost">
                      Scaling : {(selectedResonator.scaling_stat ?? "Atk").toUpperCase()}
                    </span>
                    <span className="badge-cost">
                      Layout : {selectedResonator.recommended_layout ?? "4-3-3-1-1"}
                    </span>
                    <span className="badge-cost">
                      ER cible : {Math.round(selectedResonator.recommended_er_pct ?? 120)}%
                    </span>
                  </div>
                </div>
                <button type="button" className="btn btn-sm" onClick={handleApplyMetaPreset}>
                  Appliquer preset méta
                </button>
              </div>

              <div className="meta-guide-details">
                <span>
                  Set Sonata : <strong>{recommendedSonataSummary}</strong>
                </span>
                {selectedResonator.recommended_substats &&
                  selectedResonator.recommended_substats.length > 0 && (
                    <span>
                      Substats :{" "}
                      <strong>
                        {selectedResonator.recommended_substats
                          .map((kind) => SUBSTAT_LABELS[kind])
                          .join(" > ")}
                      </strong>
                    </span>
                  )}
              </div>
            </div>
          )}

          {mode === "rv" && (
            <fieldset className="substat-fieldset">
              <legend>Substats désirées (Roll Value)</legend>
              <div className="pill-checkbox-grid">
                {ALL_SUBSTATS.map((kind) => {
                  const checked = desiredSubstats.includes(kind);
                  return (
                    <label
                      key={kind}
                      htmlFor={`substat-opt-${kind}`}
                      className={`pill-checkbox ${checked ? "pill-checkbox-active" : ""}`}
                    >
                      <input
                        id={`substat-opt-${kind}`}
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleSubstat(kind)}
                      />
                      <span>{SUBSTAT_LABELS[kind]}</span>
                    </label>
                  );
                })}
              </div>
            </fieldset>
          )}

          {error && (
            <div className="error-banner" role="alert">
              <span className="error-code">{error.code}</span>
              <span>{error.message}</span>
            </div>
          )}

          <div className="form-footer">
            <button type="submit" className="btn btn-primary" disabled={isOptimizing}>
              {isOptimizing
                ? "Optimisation..."
                : mode === "dps"
                  ? "Optimiser les Échos (DPS Réel)"
                  : "Optimiser les Échos"}
            </button>
          </div>
        </form>
      </section>

      {hasResults && (
        <div className="two-col-grid">
          <section className="card" aria-labelledby="top-loadouts-heading">
            <h3 id="top-loadouts-heading" className="card-title">
              Meilleurs Loadouts (
              {dpsResult ? dpsResult.loadouts.length : rvResult?.loadouts.length})
            </h3>
            <p className="card-description">
              {dpsResult
                ? "Classés par dégâts moyens attendus décroissants (cible Niv. 90 · 10% RES) avec fiche de stats finale."
                : "Classés par Roll Value (RV) total décroissant dans le budget 12-Cost."}
            </p>

            {equipStatus && (
              <div className="success-banner" aria-live="polite" data-testid="equip-loadout-status">
                {equipStatus}
              </div>
            )}

            {equipError && (
              <div className="error-banner" role="alert">
                <span className="error-code">{equipError.code}</span>
                <span>{equipError.message}</span>
              </div>
            )}

            {dpsResult && (
              <div className="loadout-list" data-testid="optimizer-dps-loadouts">
                {dpsResult.loadouts.map((loadout, idx) => {
                  const stats = loadout.aggregated_stats;
                  const skillTypeInfo = getSkillTypeDmgInfo(stats, activePrimaryKind);
                  const primaryStatLabel =
                    activeScalingStat === "Hp" ? "HP" : activeScalingStat === "Def" ? "DEF" : "ATK";
                  const primaryStatValue =
                    activeScalingStat === "Hp"
                      ? stats.hp
                      : activeScalingStat === "Def"
                        ? stats.def
                        : stats.atk;
                  return (
                    <article
                      key={`${loadout.echo_ids.join("-")}-${idx}`}
                      className={`loadout-card ${idx === 0 ? "loadout-card-top" : ""}`}
                    >
                      <div className="loadout-header">
                        <div className="dps-rank-group">
                          <span className="rank-pill">#{idx + 1}</span>
                          <span
                            className={`dps-relative-pill ${idx === 0 ? "dps-relative-pill--best" : ""}`}
                          >
                            {loadout.relative_to_best_pct.toFixed(1)}% du #1
                          </span>
                        </div>
                        <div className="loadout-metrics">
                          <span>
                            Indice Dégâts Attendus :{" "}
                            <strong>{formatNumber(loadout.expected_damage, 1)}</strong>
                          </span>
                          <span>
                            Coût : <strong>{loadout.total_cost} / 12</strong>
                          </span>
                          <span>
                            Bonus ER :{" "}
                            <strong>+{formatPercentFromDecimal(loadout.total_er_bonus)}</strong>
                          </span>
                          <span>
                            RV : <strong>{formatNumber(loadout.total_roll_value, 2)}</strong>
                          </span>
                        </div>
                      </div>

                      <div
                        className="final-stat-sheet"
                        aria-label={`Fiche de stats finale du loadout #${idx + 1}`}
                        data-testid={`dps-stat-sheet-${idx}`}
                      >
                        <div className="stat-sheet-chip stat-sheet-chip--primary">
                          <span className="stat-sheet-label">{primaryStatLabel}</span>
                          <strong className="stat-sheet-value">
                            {formatNumber(primaryStatValue, 0)}
                          </strong>
                        </div>
                        <div className="stat-sheet-chip">
                          <span className="stat-sheet-label">CR / CD</span>
                          <strong className="stat-sheet-value">
                            {formatPercentFromDecimal(stats.crit_rate)} /{" "}
                            {formatPercentFromDecimal(stats.crit_dmg_multiplier)}
                          </strong>
                        </div>
                        <div className="stat-sheet-chip">
                          <span className="stat-sheet-label">ER</span>
                          <strong className="stat-sheet-value">
                            {formatPercentFromDecimal(stats.energy_regen)}
                          </strong>
                        </div>
                        <div className="stat-sheet-chip">
                          <span className="stat-sheet-label">Bonus Élém</span>
                          <strong className="stat-sheet-value">
                            +{formatPercentFromDecimal(stats.elemental_dmg_bonus)}
                          </strong>
                        </div>
                        <div className="stat-sheet-chip">
                          <span className="stat-sheet-label">{skillTypeInfo.label}</span>
                          <strong className="stat-sheet-value">
                            +{formatPercentFromDecimal(skillTypeInfo.value)}
                          </strong>
                        </div>
                      </div>

                      {loadout.crit_ratio_warning && (
                        <output
                          className="crit-warning-pill"
                          data-testid={`crit-ratio-warning-${idx}`}
                        >
                          ⚠ {loadout.crit_ratio_warning}
                        </output>
                      )}

                      {renderActivePassivesBadges(
                        loadout.active_passives,
                        `dps-active-passives-${idx}`,
                      )}

                      <ul className="compact-list">
                        {loadout.echo_ids.map((id) => {
                          const found = echoById.get(id);
                          return (
                            <li key={id}>
                              {found ? (
                                <>
                                  <strong>{found.name}</strong>{" "}
                                  <span className="text-muted">
                                    ({formatEchoCost(found.cost)} ·{" "}
                                    {formatMainStat(found.main_stat_kind, found.main_stat_value)} ·{" "}
                                    {id})
                                  </span>
                                </>
                              ) : (
                                <code>{id}</code>
                              )}
                            </li>
                          );
                        })}
                      </ul>

                      <div className="loadout-card-footer">
                        <button
                          type="button"
                          className="btn btn-sm btn-primary"
                          onClick={() => void handleEquipLoadout(idx, loadout.echo_ids)}
                          disabled={equippingIdx !== null || !equipTargetName}
                        >
                          {equippingIdx === idx
                            ? "Équipement..."
                            : equipTargetName
                              ? `Équiper ce loadout sur ${equipTargetName}`
                              : "Équiper ce loadout"}
                        </button>
                      </div>
                    </article>
                  );
                })}
              </div>
            )}

            {rvResult && (
              <div className="loadout-list" data-testid="optimizer-loadouts">
                {rvResult.loadouts.map((loadout, idx) => (
                  <article
                    key={`${loadout.echo_ids.join("-")}-${idx}`}
                    className={`loadout-card ${idx === 0 ? "loadout-card-top" : ""}`}
                  >
                    <div className="loadout-header">
                      <span className="rank-pill">#{idx + 1}</span>
                      <div className="loadout-metrics">
                        <span>
                          Score RV : <strong>{formatNumber(loadout.score, 2)}</strong>
                        </span>
                        <span>
                          Coût : <strong>{loadout.total_cost} / 12</strong>
                        </span>
                        <span>
                          Bonus ER :{" "}
                          <strong>
                            +{formatPercentFromDecimal(loadout.total_energy_regen_bonus)}
                          </strong>
                        </span>
                      </div>
                    </div>

                    <ul className="compact-list">
                      {loadout.echo_ids.map((id) => {
                        const found = echoById.get(id);
                        return (
                          <li key={id}>
                            {found ? (
                              <>
                                <strong>{found.name}</strong>{" "}
                                <span className="text-muted">
                                  ({formatEchoCost(found.cost)} ·{" "}
                                  {formatMainStat(found.main_stat_kind, found.main_stat_value)} ·{" "}
                                  {id})
                                </span>
                              </>
                            ) : (
                              <code>{id}</code>
                            )}
                          </li>
                        );
                      })}
                    </ul>

                    <div className="loadout-card-footer">
                      <button
                        type="button"
                        className="btn btn-sm btn-primary"
                        onClick={() => void handleEquipLoadout(idx, loadout.echo_ids)}
                        disabled={equippingIdx !== null || !equipTargetName}
                      >
                        {equippingIdx === idx
                          ? "Équipement..."
                          : equipTargetName
                            ? `Équiper ce loadout sur ${equipTargetName}`
                            : "Équiper ce loadout"}
                      </button>
                    </div>
                  </article>
                ))}
              </div>
            )}
          </section>

          <div className="page-stack">
            {dpsResult && dpsResult.top_substat_sensitivity.length > 0 && (
              <section
                className="card"
                aria-labelledby="substat-sensitivity-heading"
                data-testid="substat-sensitivity-panel"
              >
                <h3 id="substat-sensitivity-heading" className="card-title">
                  Sensibilité des Substats (+1 roll médian)
                </h3>
                <p className="card-description">
                  Gain DPS d'un roll médian supplémentaire sur le Loadout #1.
                </p>

                <div className="sensitivity-list">
                  {dpsResult.top_substat_sensitivity.map((item, idx) => {
                    const widthPct = Math.min(
                      100,
                      Math.max(0, (Math.max(0, item.dps_gain_pct) / maxSensitivityPct) * 100),
                    );
                    return (
                      <div key={item.substat} className="sensitivity-row">
                        <div className="sensitivity-row-header">
                          <span className="sensitivity-label">
                            <strong>{SUBSTAT_LABELS[item.substat]}</strong>{" "}
                            <span className="text-muted">
                              ({formatMedianRollValue(item.substat, item.median_roll_value)})
                            </span>
                          </span>
                          <span
                            className={`sensitivity-gain ${idx === 0 ? "sensitivity-gain--top" : ""}`}
                          >
                            +{item.dps_gain_pct.toFixed(2)}% DPS
                          </span>
                        </div>
                        <div className="sensitivity-bar-track" aria-hidden="true">
                          <div
                            className={`sensitivity-bar-fill ${idx === 0 ? "sensitivity-bar-fill--top" : ""}`}
                            style={{ width: `${widthPct.toFixed(1)}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              </section>
            )}

            <section className="card" aria-labelledby="weak-links-heading">
              <details className="expert-drawer" data-testid="weak-links-drawer">
                <summary className="expert-drawer-summary">
                  <div>
                    <h3 id="weak-links-heading" className="expert-drawer-title">
                      Analyse des Maillons Faibles &amp; Re-farm
                    </h3>
                    <span className="expert-drawer-subtitle">
                      Pièce prioritaire à re-farm et estimation du gain DPS.
                    </span>
                  </div>
                  {activeWeakLinks.length > 0 && (
                    <span className="badge-warn">
                      Priorité #{activeWeakLinks[0].slot_index + 1}
                    </span>
                  )}
                </summary>

                <div className="expert-drawer-body">
                  {activeWeakLinks.length === 0 ? (
                    <p className="empty-state">Aucun diagnostic disponible pour ce loadout.</p>
                  ) : (
                    <div className="weak-link-list" data-testid="optimizer-weak-links">
                      {activeWeakLinks.map((item, idx) => {
                        const found = echoById.get(item.echo_id);
                        const fillPct =
                          item.max_possible_rv > 0
                            ? Math.min(
                                100,
                                Math.max(0, (item.current_rv / item.max_possible_rv) * 100),
                              )
                            : 0;
                        return (
                          <article
                            key={`${item.echo_id}-${item.slot_index}`}
                            className={`weak-link-item ${idx === 0 ? "weak-link-priority" : ""}`}
                          >
                            <div className="weak-link-header">
                              <div>
                                <strong>
                                  Slot #{item.slot_index + 1} — {found ? found.name : item.echo_id}
                                </strong>
                                {found && <span className="echo-card-id"> ({item.echo_id})</span>}
                              </div>
                              <span className={idx === 0 ? "badge-warn" : "badge-sonata"}>
                                {idx === 0 ? "Priorité #1 à re-farm" : `Priorité #${idx + 1}`}
                              </span>
                            </div>

                            <div className="weak-link-stats">
                              <span>
                                RV actuel : <strong>{formatNumber(item.current_rv, 2)}</strong>
                              </span>
                              <span>
                                RV max : <strong>{formatNumber(item.max_possible_rv, 2)}</strong>
                              </span>
                              <span>
                                Marge :{" "}
                                <strong>+{formatNumber(item.upgrade_headroom, 2)} RV</strong>
                              </span>
                            </div>

                            <progress
                              className="progress-track"
                              aria-label={`Qualité RV de ${item.echo_id}`}
                              value={Math.round(fillPct)}
                              max={100}
                            />
                          </article>
                        );
                      })}
                    </div>
                  )}

                  <div className="refarm-box">
                    <h4 className="subsection-title">Estimation du gain DPS au re-farm</h4>
                    {mode === "rv" && (
                      <div className="form-grid">
                        <div className="field">
                          <label htmlFor="refarm-weapon">Arme pour simulation DPS</label>
                          <select
                            id="refarm-weapon"
                            value={selectedWeaponId}
                            onChange={(e) => setSelectedWeaponId(e.target.value)}
                          >
                            {compatibleWeapons.length === 0 ? (
                              <option value="">Aucune arme chargée</option>
                            ) : (
                              compatibleWeapons.map((weapon) => (
                                <option key={weapon.id} value={weapon.id}>
                                  {weapon.name} ({weapon.weapon_type})
                                </option>
                              ))
                            )}
                          </select>
                        </div>

                        <div className="field">
                          <label htmlFor="refarm-rank">Rang Syntonisation</label>
                          <select
                            id="refarm-rank"
                            value={selectedWeaponRank}
                            onChange={(e) => setSelectedWeaponRank(Number(e.target.value))}
                          >
                            {RANKS.map((rank) => (
                              <option key={rank} value={rank}>
                                R{rank}
                              </option>
                            ))}
                          </select>
                        </div>
                      </div>
                    )}

                    <div className="form-footer">
                      <button
                        type="button"
                        className="btn"
                        onClick={() => void handleEstimateRefarm()}
                        disabled={
                          isEstimatingRefarm ||
                          !topLoadoutEchoIds ||
                          !lastOptSnapshot?.resonator ||
                          !selectedWeapon
                        }
                      >
                        {isEstimatingRefarm
                          ? "Simulation en cours..."
                          : "Estimer le gain DPS au re-farm"}
                      </button>
                    </div>

                    {refarmError && (
                      <div className="error-banner" role="alert">
                        <span className="error-code">{refarmError.code}</span>
                        <span>{refarmError.message}</span>
                      </div>
                    )}

                    {refarmEstimates && (
                      <div className="refarm-results" data-testid="refarm-estimates">
                        {refarmEstimates.map((estimate) => (
                          <div
                            key={`${estimate.echo_id}-${estimate.slot_index}`}
                            className="refarm-row"
                          >
                            <div>
                              <strong>
                                Slot #{estimate.slot_index + 1} · {estimate.echo_name}
                              </strong>
                              <div className="echo-card-id">{estimate.echo_id}</div>
                            </div>
                            <div className="refarm-gains">
                              <span className="gain-pill">
                                Médian : {formatSignedPercent(estimate.expected_median_gain_pct)}
                              </span>
                              <span className="gain-pill gain-pill-strong">
                                75e pct : {formatSignedPercent(estimate.expected_strong_gain_pct)}
                              </span>
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </div>
              </details>
            </section>
          </div>
        </div>
      )}

      <section
        className="card card-wide"
        aria-labelledby="echo-roll-advisor-heading"
        data-testid="echo-roll-advisor-section"
      >
        <details className="expert-drawer" data-testid="echo-roll-advisor-drawer">
          <summary className="expert-drawer-summary">
            <div>
              <h3 id="echo-roll-advisor-heading" className="expert-drawer-title">
                Echo Roll Advisor (+0 → +25)
              </h3>
              <span className="expert-drawer-subtitle">
                Probabilités Double Crit et coût Tuners/Tubes avant de monter un Écho.
              </span>
            </div>
            <div className="toa-vigor-summary-pills">
              <span className="badge-cost" data-testid="advisor-level-badge">
                +{advisorSubstats.length * 5} ({advisorSubstats.length}/5 substats)
              </span>
              {tuningAdvice && (
                <span
                  className={`advisor-verdict-badge ${verdictMeta(tuningAdvice.verdict).className}`}
                >
                  {verdictMeta(tuningAdvice.verdict).label}
                </span>
              )}
            </div>
          </summary>

          <div className="expert-drawer-body">
            {unmaxedEchoes.length > 0 && (
              <div className="advisor-substat-builder" data-testid="advisor-unmaxed-quick-pick">
                <div className="advisor-builder-header">
                  <span className="kv-label">
                    Charger un Écho non maxé de mon inventaire ({unmaxedEchoes.length})
                  </span>
                </div>
                <div className="advisor-quick-pills">
                  {unmaxedEchoes.map((echo) => {
                    const active = advisorEchoId === echo.id;
                    const qty = getEchoQuantity(echo);
                    return (
                      <button
                        key={echo.id}
                        type="button"
                        className={`advisor-substat-pill ${active ? "advisor-substat-pill--active" : ""}`}
                        aria-pressed={active}
                        data-testid={`advisor-unmaxed-pick-${echo.id}`}
                        title={`${echo.name} — ${echo.sonata_set} · ${formatMainStat(echo.main_stat_kind, echo.main_stat_value)}${qty > 1 ? ` · Stock ×${qty}` : ""}`}
                        onClick={() => handleLoadAdvisorEcho(echo.id)}
                      >
                        {echo.name} (+{echo.substats.length * 5} · {echo.substats.length}/5
                        {qty > 1 ? ` · ×${qty}` : ""})
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            <div className="advisor-substat-builder">
              <div className="advisor-builder-header">
                <span className="kv-label">Profil de stratégie Tuning &amp; Farm</span>
                <span className="advisor-metric-sub">{activeStrategyMeta.tooltip}</span>
              </div>
              <fieldset
                className="advisor-quick-pills"
                aria-label="Profil de stratégie de tuning"
                data-testid="tuning-strategy-selector"
              >
                {TUNING_STRATEGIES.map((profile) => {
                  const active = advisorStrategy === profile.id;
                  return (
                    <button
                      key={profile.id}
                      type="button"
                      className={`advisor-substat-pill ${active ? "advisor-substat-pill--active" : ""}`}
                      aria-pressed={active}
                      title={profile.tooltip}
                      onClick={() => {
                        setAdvisorStrategy(profile.id);
                        setAdvisorError(null);
                        setTuningAdvice(null);
                      }}
                    >
                      {profile.label}
                    </button>
                  );
                })}
              </fieldset>
            </div>

            <div className="form-grid">
              <div className="field">
                <label htmlFor="advisor-echo-select">
                  Charger un Écho de mon inventaire (+0/+5/+10/+15/+20)
                </label>
                <select
                  id="advisor-echo-select"
                  value={advisorEchoId}
                  onChange={(e) => handleLoadAdvisorEcho(e.target.value)}
                >
                  <option value="">Saisie manuelle</option>
                  {loadedEchoes.map((echo) => {
                    const qty = getEchoQuantity(echo);
                    return (
                      <option key={echo.id} value={echo.id}>
                        {echo.name} (+{echo.substats.length * 5} · {echo.substats.length}/5 substats
                        {qty > 1 ? ` · ×${qty}` : ""} · {echo.sonata_set})
                      </option>
                    );
                  })}
                </select>
              </div>

              <div className="field">
                <label htmlFor="advisor-stock-quantity">Copies en stock (+0 / ×N)</label>
                <input
                  id="advisor-stock-quantity"
                  type="number"
                  step="1"
                  min="1"
                  max="999"
                  data-testid="advisor-stock-quantity-input"
                  value={advisorStockQuantity}
                  onChange={(e) => {
                    const parsed = Number(e.target.value);
                    const next = Number.isFinite(parsed)
                      ? Math.min(999, Math.max(1, Math.floor(parsed)))
                      : 1;
                    setAdvisorStockQuantity(next);
                  }}
                />
              </div>

              <div className="field">
                <label htmlFor="advisor-target-rv">
                  Roll Value cible à battre (optionnel)
                  {advisorTargetRvAutoFilled && (
                    <span className="text-muted"> — auto-rempli depuis le maillon faible</span>
                  )}
                </label>
                <input
                  id="advisor-target-rv"
                  type="number"
                  step="0.05"
                  min="0"
                  placeholder="ex. 2.20"
                  value={advisorTargetRv}
                  onChange={(e) => {
                    setAdvisorTargetRv(e.target.value);
                    setAdvisorTargetRvAutoFilled(false);
                  }}
                />
              </div>
            </div>

            <div className="advisor-substat-builder">
              <div className="advisor-builder-header">
                <span className="kv-label">
                  Substats déjà débloquées ({advisorSubstats.length}/5 ·{" "}
                  {5 - advisorSubstats.length} slot(s) restant(s))
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={handleClearAdvisorSubstats}
                  disabled={advisorSubstats.length === 0}
                >
                  Réinitialiser (+0)
                </button>
              </div>

              <fieldset
                className="advisor-quick-pills"
                aria-label="Sélection rapide des substats débloquées"
              >
                {ALL_SUBSTATS.map((kind) => {
                  const active = advisorSubstats.some((entry) => entry.kind === kind);
                  const disabled = !active && advisorSubstats.length >= 5;
                  return (
                    <button
                      key={kind}
                      type="button"
                      className={`advisor-substat-pill ${active ? "advisor-substat-pill--active" : ""}`}
                      aria-pressed={active}
                      disabled={disabled}
                      onClick={() => handleToggleAdvisorSubstat(kind)}
                    >
                      {SUBSTAT_LABELS[kind]}
                    </button>
                  );
                })}
              </fieldset>

              {advisorSubstats.length > 0 && (
                <div className="advisor-active-rolls" data-testid="advisor-active-rolls">
                  {advisorSubstats.map((entry, idx) => {
                    const flat = isFlatSubstat(entry.kind);
                    const inputId = `advisor-substat-val-${entry.kind}`;
                    return (
                      <div key={entry.kind} className="advisor-roll-row">
                        <span className="badge-cost">+{(idx + 1) * 5}</span>
                        <label htmlFor={inputId} className="advisor-roll-label">
                          {SUBSTAT_LABELS[entry.kind]} ({flat ? "flat" : "%"})
                        </label>
                        <input
                          id={inputId}
                          type="number"
                          step={flat ? "1" : "0.1"}
                          min="0"
                          value={entry.rawValue}
                          onChange={(e) =>
                            handleAdvisorSubstatValueChange(entry.kind, e.target.value)
                          }
                        />
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => handleRemoveAdvisorSubstat(entry.kind)}
                          aria-label={`Retirer ${SUBSTAT_LABELS[entry.kind]}`}
                        >
                          ✕
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}

              <div className="advisor-desired-meta">
                <span className="text-muted">Substats utiles actives : </span>
                <strong>
                  {(desiredSubstats.length > 0 ? desiredSubstats : DEFAULT_DESIRED_SUBSTATS)
                    .map((kind) => SUBSTAT_LABELS[kind])
                    .join(", ")}
                </strong>
              </div>
            </div>

            {advisorError && (
              <div className="error-banner" role="alert">
                <span className="error-code">{advisorError.code}</span>
                <span>{advisorError.message}</span>
              </div>
            )}

            <div className="form-footer">
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => void handleAnalyzeTuning()}
                disabled={isAdvisingTuning}
              >
                {isAdvisingTuning ? "Analyse en cours..." : "Analyser les probabilités (+25)"}
              </button>
            </div>

            {tuningAdvice && (
              <div className="advisor-result-panel" data-testid="echo-roll-advisor-result">
                <div className="advisor-verdict-row">
                  <span
                    className={`advisor-verdict-badge ${verdictMeta(tuningAdvice.verdict).className}`}
                    data-testid="advisor-verdict-badge"
                  >
                    {verdictMeta(tuningAdvice.verdict).label}
                  </span>
                  <p className="advisor-rationale">{tuningAdvice.rationale}</p>
                </div>

                {tuningAdvice.strategy_note && (
                  <p className="advisor-rationale" data-testid="advisor-strategy-note">
                    {tuningAdvice.strategy_note}
                  </p>
                )}

                {(Boolean(tuningAdvice.stock_verdict) ||
                  (tuningAdvice.stock_quantity ?? 1) > 1) && (
                  <div className="advisor-stock-banner" data-testid="tuning-stock-verdict">
                    <div className="advisor-stock-banner-header">
                      <span className="badge-cost">
                        Stock ×{tuningAdvice.stock_quantity ?? advisorStockQuantity}
                      </span>
                      {tuningAdvice.stock_beat_target_probability_pct !== null &&
                        tuningAdvice.stock_beat_target_probability_pct !== undefined && (
                          <span className="advisor-stock-stat">
                            Prob. combinée :{" "}
                            <strong>
                              {tuningAdvice.stock_beat_target_probability_pct.toFixed(1)}%
                            </strong>
                          </span>
                        )}
                      {tuningAdvice.expected_echoes_needed_to_beat_target !== null &&
                        tuningAdvice.expected_echoes_needed_to_beat_target !== undefined && (
                          <span className="advisor-stock-stat">
                            Copies attendues :{" "}
                            <strong>
                              ~{tuningAdvice.expected_echoes_needed_to_beat_target.toFixed(1)}{" "}
                              pièces
                            </strong>
                          </span>
                        )}
                    </div>
                    {tuningAdvice.stock_verdict && (
                      <p className="advisor-stock-verdict-text">{tuningAdvice.stock_verdict}</p>
                    )}
                  </div>
                )}

                <div className="advisor-metrics-grid">
                  {tuningAdvice.recommended_next_level !== undefined && (
                    <div
                      className="advisor-metric-card advisor-metric-card--accent"
                      data-testid="advisor-next-checkpoint-card"
                    >
                      <span className="stat-sheet-label">Prochain palier conseillé</span>
                      <strong className="advisor-metric-value">
                        {tuningAdvice.recommended_next_level === 0
                          ? "Recycler maintenant"
                          : `+${tuningAdvice.recommended_next_level}`}
                      </strong>
                    </div>
                  )}
                  {tuningAdvice.next_step_exp !== undefined &&
                    tuningAdvice.next_step_tuners !== undefined && (
                      <div
                        className="advisor-metric-card"
                        data-testid="advisor-next-step-cost-card"
                      >
                        <span className="stat-sheet-label">Coût prochain palier</span>
                        <strong className="advisor-metric-value">
                          {formatNumber(tuningAdvice.next_step_exp, 0)} EXP ·{" "}
                          {tuningAdvice.next_step_tuners} Tuners
                        </strong>
                      </div>
                    )}
                  {tuningAdvice.net_exp_loss_if_recycled_now !== undefined &&
                    tuningAdvice.net_tuners_loss_if_recycled_now !== undefined && (
                      <div className="advisor-metric-card" data-testid="advisor-recycle-loss-card">
                        <span className="stat-sheet-label">Si recyclé maintenant</span>
                        <strong className="advisor-metric-value">
                          Perte nette : {formatNumber(tuningAdvice.net_exp_loss_if_recycled_now, 0)}{" "}
                          EXP (75 % remb.) · {tuningAdvice.net_tuners_loss_if_recycled_now} Tuners
                          (30 % remb.)
                        </strong>
                        {tuningAdvice.invested_echo_exp !== undefined &&
                          tuningAdvice.invested_tuners !== undefined && (
                            <span className="advisor-metric-sub">
                              Investi : {formatNumber(tuningAdvice.invested_echo_exp, 0)} EXP ·{" "}
                              {tuningAdvice.invested_tuners} Tuners
                            </span>
                          )}
                      </div>
                    )}
                  <div className="advisor-metric-card">
                    <span className="stat-sheet-label">Prob. Double Crit</span>
                    <strong className="advisor-metric-value">
                      {tuningAdvice.double_crit_probability_pct.toFixed(1)}%
                    </strong>
                  </div>
                  <div className="advisor-metric-card">
                    <span className="stat-sheet-label">Prob. ≥1 Crit</span>
                    <strong className="advisor-metric-value">
                      {tuningAdvice.at_least_one_crit_probability_pct.toFixed(1)}%
                    </strong>
                  </div>
                  <div className="advisor-metric-card">
                    <span className="stat-sheet-label">Prob. ≥3 Substats utiles</span>
                    <strong className="advisor-metric-value">
                      {tuningAdvice.hit_3_plus_desired_probability_pct.toFixed(1)}%
                    </strong>
                  </div>
                  <div className="advisor-metric-card">
                    <span className="stat-sheet-label">RV Actuel → RV Attendu</span>
                    <strong className="advisor-metric-value">
                      {tuningAdvice.current_roll_value.toFixed(2)} →{" "}
                      {tuningAdvice.expected_final_roll_value.toFixed(2)}
                    </strong>
                  </div>
                  <div className="advisor-metric-card">
                    <span className="stat-sheet-label">Coût restant (+25)</span>
                    <strong className="advisor-metric-value">
                      {tuningAdvice.remaining_tuners} Tuners ·{" "}
                      {tuningAdvice.remaining_premium_tubes} Tubes Or
                    </strong>
                    <span className="advisor-metric-sub">
                      {formatNumber(tuningAdvice.remaining_echo_exp, 0)} EXP (75 % EXP / 30 % Tuners
                      remb.)
                    </span>
                  </div>
                  {tuningAdvice.beat_target_rv_probability_pct !== null && (
                    <div
                      className="advisor-metric-card advisor-metric-card--accent"
                      data-testid="advisor-beat-target-card"
                    >
                      <span className="stat-sheet-label">Prob. de battre la cible</span>
                      <strong className="advisor-metric-value">
                        {tuningAdvice.beat_target_rv_probability_pct.toFixed(1)}%
                      </strong>
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>
        </details>
      </section>
    </div>
  );
}
