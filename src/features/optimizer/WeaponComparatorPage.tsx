import { type FormEvent, useCallback, useEffect, useMemo, useState } from "react";
import {
  type CompareWeaponsRequest,
  type Echo,
  type EchoLoadoutPassiveBreakdown,
  type EnemyProfile,
  type IpcError,
  type ResonatorDefinition,
  type RotationStep,
  type RotationSummary,
  type SavedStageBuffPreset,
  type StageBuffPresetMode,
  type StaticCatalogResponse,
  type TeamRotationInput,
  type ToaFloorDefinition,
  type WeaponComparisonResult,
  type WeaponEvaluation,
  type WeaponStats,
  compareWeaponsAb,
  deleteCustomStageBuff,
  evaluateTeamRotation,
  listCustomStageBuffs,
  listEchoes,
  parseIpcError,
  upsertCustomStageBuff,
} from "../../shared/ipc";
import {
  buildRotationStepsForResonator,
  decimalToPct,
  filterWeaponsForResonator,
  formatEchoCost,
  formatMainStat,
  formatNumber,
  formatPercentFromDecimal,
  formatSequenceSummary,
  formatSignedPercent,
  getActiveSequenceNotes,
  getElementToneClass,
  getWeaponStatsForRank,
  indexEchoesById,
  isOnePieceSonataSet,
  isThreePieceSonataSet,
  mergeActiveBuffs,
} from "../../shared/wuwaHelpers";

export interface WeaponComparatorPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
  onListEchoes?: () => Promise<Echo[]>;
  onListCustomStageBuffs?: () => Promise<SavedStageBuffPreset[]>;
  onUpsertCustomStageBuff?: (preset: SavedStageBuffPreset) => Promise<SavedStageBuffPreset>;
  onDeleteCustomStageBuff?: (presetId: string) => Promise<boolean>;
  onCompareWeaponsAb?: (request: CompareWeaponsRequest) => Promise<WeaponComparisonResult>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
}

const RANKS = [1, 2, 3, 4, 5] as const;
const SEQUENCE_NODES = [0, 1, 2, 3, 4, 5, 6] as const;

interface ComparisonSnapshot {
  resonator: ResonatorDefinition;
  weaponA: WeaponStats;
  weaponB: WeaponStats;
  optionASequence: number;
  optionBSequence: number;
  durationSecs: number;
  minEnergyRegen: number;
  steps: RotationStep[];
  enemy: EnemyProfile;
  selectedFloor: ToaFloorDefinition | null;
  applyLoadoutPassives: boolean;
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

function computeClearability(dps: number, floor: ToaFloorDefinition) {
  const requiredDps = floor.total_hp / floor.three_star_time_limit_secs;
  const marginPct = requiredDps > 0 ? ((dps - requiredDps) / requiredDps) * 100 : 0;
  const isClearable = dps + 1e-6 >= requiredDps;
  return { requiredDps, marginPct, isClearable };
}

function slugifyPresetName(name: string): string {
  const normalized = name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return normalized || "custom";
}

export function WeaponComparatorPage({
  catalog = null,
  echoes: externalEchoes,
  onListEchoes = listEchoes,
  onListCustomStageBuffs = listCustomStageBuffs,
  onUpsertCustomStageBuff = upsertCustomStageBuff,
  onDeleteCustomStageBuff = deleteCustomStageBuff,
  onCompareWeaponsAb = compareWeaponsAb,
  onEvaluateTeamRotation = evaluateTeamRotation,
}: WeaponComparatorPageProps) {
  const resonators = catalog?.resonators ?? [];
  const weapons = catalog?.weapons ?? [];
  const sonataSets = catalog?.sonata_sets ?? [];
  const toaFloors = catalog?.toa_floors ?? [];

  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [selectedResonatorId, setSelectedResonatorId] = useState<string>(
    () => resonators[0]?.id ?? "",
  );
  const [weaponAId, setWeaponAId] = useState<string>(
    () => filterWeaponsForResonator(weapons, resonators[0])[0]?.id ?? "",
  );
  const [weaponARank, setWeaponARank] = useState<number>(1);
  const [optionASequence, setOptionASequence] = useState<number>(0);
  const [weaponBId, setWeaponBId] = useState<string>(() => {
    const compat = filterWeaponsForResonator(weapons, resonators[0]);
    return compat[1]?.id ?? compat[0]?.id ?? "";
  });
  const [weaponBRank, setWeaponBRank] = useState<number>(1);
  const [optionBSequence, setOptionBSequence] = useState<number>(0);
  const [selectedSonata, setSelectedSonata] = useState<string>("");
  const [sonataPieces, setSonataPieces] = useState<"1" | "2" | "3" | "5">("5");
  const [secondarySonata, setSecondarySonata] = useState<string>("");
  const [tertiarySonata, setTertiarySonata] = useState<string>("");
  const [projectUnmaxedTo25, setProjectUnmaxedTo25] = useState<boolean>(false);
  const [minErTotalPct, setMinErTotalPct] = useState<string>("120");
  const [durationSecs, setDurationSecs] = useState<string>("25");
  const [selectedToaFloorId, setSelectedToaFloorId] = useState<string>(
    () => toaFloors[0]?.id ?? "",
  );

  const [outroAmpPct, setOutroAmpPct] = useState<number>(() =>
    decimalToPct(toaFloors[0]?.stage_buffs?.amplification_bonus),
  );
  const [teamAtkPct, setTeamAtkPct] = useState<number>(() =>
    decimalToPct(toaFloors[0]?.stage_buffs?.atk_pct),
  );
  const [resShredPct, setResShredPct] = useState<number>(() =>
    decimalToPct(toaFloors[0]?.stage_buffs?.res_shred),
  );
  const [stageDmgBonusPct, setStageDmgBonusPct] = useState<number>(() =>
    decimalToPct(toaFloors[0]?.stage_buffs?.elemental_dmg_bonus),
  );
  const [applyLoadoutPassives, setApplyLoadoutPassives] = useState<boolean>(true);

  // Custom Patch Stage / WhiWa Token Buff Presets
  const [stagePresets, setStagePresets] = useState<SavedStageBuffPreset[]>([]);
  const [selectedPresetId, setSelectedPresetId] = useState<string>("");
  const [presetNameInput, setPresetNameInput] = useState<string>("");
  const [presetModeInput, setPresetModeInput] = useState<StageBuffPresetMode>("ToA");
  const [presetPatchInput, setPresetPatchInput] = useState<string>("2.8");
  const [isSavingPreset, setIsSavingPreset] = useState<boolean>(false);
  const [presetStatus, setPresetStatus] = useState<string | null>(null);
  const [presetError, setPresetError] = useState<IpcError | null>(null);

  const [isComparing, setIsComparing] = useState(false);
  const [result, setResult] = useState<WeaponComparisonResult | null>(null);
  const [lastCompareSnapshot, setLastCompareSnapshot] = useState<ComparisonSnapshot | null>(null);
  const [error, setError] = useState<IpcError | null>(null);

  const [isEvaluatingBreakdown, setIsEvaluatingBreakdown] = useState(false);
  const [rotationSummary, setRotationSummary] = useState<RotationSummary | null>(null);
  const [breakdownError, setBreakdownError] = useState<IpcError | null>(null);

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
      !weaponAId ||
      (selectedResonator?.weapon_type &&
        !compatibleWeapons.some((weapon) => weapon.id === weaponAId))
    ) {
      setWeaponAId(compatibleWeapons[0].id);
    }
    if (
      !weaponBId ||
      (selectedResonator?.weapon_type &&
        !compatibleWeapons.some((weapon) => weapon.id === weaponBId))
    ) {
      setWeaponBId(compatibleWeapons[1]?.id ?? compatibleWeapons[0].id);
    }
  }, [compatibleWeapons, selectedResonator?.weapon_type, weaponAId, weaponBId]);

  useEffect(() => {
    if (!selectedToaFloorId && toaFloors.length > 0) {
      setSelectedToaFloorId(toaFloors[0].id);
    }
  }, [selectedToaFloorId, toaFloors]);

  const weaponA = useMemo(
    () =>
      compatibleWeapons.find((weapon) => weapon.id === weaponAId) ??
      weapons.find((weapon) => weapon.id === weaponAId) ??
      null,
    [compatibleWeapons, weaponAId, weapons],
  );
  const weaponB = useMemo(
    () =>
      compatibleWeapons.find((weapon) => weapon.id === weaponBId) ??
      weapons.find((weapon) => weapon.id === weaponBId) ??
      null,
    [compatibleWeapons, weaponBId, weapons],
  );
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
  const selectedFloor = useMemo(
    () => toaFloors.find((floor) => floor.id === selectedToaFloorId) ?? null,
    [selectedToaFloorId, toaFloors],
  );
  const echoById = useMemo(() => indexEchoesById(loadedEchoes), [loadedEchoes]);

  const refreshStagePresets = useCallback(async () => {
    try {
      const items = await onListCustomStageBuffs();
      setStagePresets(items);
    } catch {
      // Non-blocking outside desktop runtime.
    }
  }, [onListCustomStageBuffs]);

  useEffect(() => {
    void refreshStagePresets();
  }, [refreshStagePresets]);

  useEffect(() => {
    if (!selectedFloor) {
      return;
    }
    setOutroAmpPct(decimalToPct(selectedFloor.stage_buffs?.amplification_bonus));
    setTeamAtkPct(decimalToPct(selectedFloor.stage_buffs?.atk_pct));
    setResShredPct(decimalToPct(selectedFloor.stage_buffs?.res_shred));
    setStageDmgBonusPct(decimalToPct(selectedFloor.stage_buffs?.elemental_dmg_bonus));
  }, [selectedFloor]);

  const applyStagePreset = (presetId: string) => {
    setSelectedPresetId(presetId);
    setPresetError(null);
    setPresetStatus(null);
    const matched = stagePresets.find((preset) => preset.id === presetId);
    if (!matched) {
      return;
    }
    setOutroAmpPct(Math.min(100, Math.max(0, decimalToPct(matched.buffs.amplification_bonus))));
    setTeamAtkPct(Math.min(100, Math.max(0, decimalToPct(matched.buffs.atk_pct))));
    setStageDmgBonusPct(
      Math.min(100, Math.max(0, decimalToPct(matched.buffs.elemental_dmg_bonus))),
    );
    setResShredPct(Math.min(50, Math.max(0, decimalToPct(matched.buffs.res_shred))));
    setPresetNameInput(matched.name);
    setPresetModeInput(matched.mode);
    setPresetPatchInput(matched.patch_label);
    setPresetStatus(`Preset « ${matched.name} » appliqué aux sliders de buffs.`);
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
    const presetId = `preset-${presetModeInput.toLowerCase()}-${slugifyPresetName(trimmedName)}`;
    const preset: SavedStageBuffPreset = {
      id: presetId,
      name: trimmedName,
      mode: presetModeInput,
      patch_label: presetPatchInput.trim(),
      note: null,
      buffs: mergeActiveBuffs({
        amplification_bonus: outroAmpPct / 100,
        atk_pct: teamAtkPct / 100,
        elemental_dmg_bonus: stageDmgBonusPct / 100,
        res_shred: resShredPct / 100,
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

  const buildEnemyProfile = (): EnemyProfile => {
    const baseResistance =
      selectedFloor && selectedResonator
        ? (selectedFloor.resistances[selectedResonator.element] ?? 0.1)
        : 0.1;
    return {
      level: selectedFloor?.enemy_level ?? 100,
      base_resistance: baseResistance,
      resistance_shred: resShredPct / 100,
      def_ignore: 0,
      def_reduction: 0,
    };
  };

  const handleCompare = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(null);
    setRotationSummary(null);
    setBreakdownError(null);

    if (!selectedResonator || !weaponA || !weaponB) {
      setError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un Résonateur ainsi que les Armes A et B avant de comparer.",
      });
      return;
    }

    const statsA = getWeaponStatsForRank(weaponA, weaponARank);
    const statsB = getWeaponStatsForRank(weaponB, weaponBRank);
    if (!statsA || !statsB) {
      setError({
        code: "INVALID_INPUT",
        message: "Impossible de charger les statistiques des armes sélectionnées.",
      });
      return;
    }

    const parsedDuration = Number(durationSecs);
    const parsedMinEr = Number(minErTotalPct);
    if (!Number.isFinite(parsedDuration) || parsedDuration <= 0) {
      setError({
        code: "INVALID_INPUT",
        message: "La durée de rotation (s) doit être strictement positive.",
      });
      return;
    }
    if (!Number.isFinite(parsedMinEr) || parsedMinEr < 100) {
      setError({
        code: "INVALID_INPUT",
        message: "L'ER total minimum (%) doit être supérieur ou égal à 100%.",
      });
      return;
    }

    const steps = buildRotationStepsForResonator(selectedResonator, {
      amplification_bonus: outroAmpPct / 100,
      atk_pct: teamAtkPct / 100,
      elemental_dmg_bonus: stageDmgBonusPct / 100,
    });
    const enemy = buildEnemyProfile();
    const minEnergyRegen = parsedMinEr / 100;
    const snapshot: ComparisonSnapshot = {
      resonator: selectedResonator,
      weaponA: statsA,
      weaponB: statsB,
      optionASequence,
      optionBSequence,
      durationSecs: parsedDuration,
      minEnergyRegen,
      steps,
      enemy,
      selectedFloor,
      applyLoadoutPassives,
    };

    const optionALabel = `${weaponA.name} R${weaponARank}${optionASequence > 0 ? ` + S${optionASequence}` : ""}`;
    const optionBLabel = `${weaponB.name} R${weaponBRank}${optionBSequence > 0 ? ` + S${optionBSequence}` : ""}`;

    const effectiveSecondary = showSecondarySonata && secondarySonata ? secondarySonata : null;
    const effectiveTertiary =
      showTertiarySonata &&
      tertiarySonata &&
      tertiarySonata.toLowerCase() !== effectiveSecondary?.toLowerCase()
        ? tertiarySonata
        : null;
    const request: CompareWeaponsRequest = {
      resonator: selectedResonator.base_stats_lvl90,
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: selectedSonata ? [selectedSonata, Number(sonataPieces)] : null,
        ...(effectiveSecondary
          ? { secondary_sonata_set: effectiveSecondary, secondary_sonata_pieces: 2 }
          : {}),
        ...(effectiveTertiary
          ? { tertiary_sonata_set: effectiveTertiary, tertiary_sonata_pieces: 2 }
          : {}),
        min_energy_regen_bonus: 0,
        resonator_id: selectedResonator.id,
        top_n: 3,
        ...(projectUnmaxedTo25 ? { project_unmaxed_to_25: true } : {}),
      },
      option_a: {
        label: optionALabel,
        weapon: statsA,
      },
      option_b: {
        label: optionBLabel,
        weapon: statsB,
      },
      steps,
      duration_secs: parsedDuration,
      enemy,
      min_energy_regen: minEnergyRegen,
      apply_loadout_passives: applyLoadoutPassives,
      option_a_sequence: optionASequence,
      option_b_sequence: optionBSequence,
    };

    setIsComparing(true);
    try {
      const comparison = await onCompareWeaponsAb(request);
      setResult(comparison);
      setLastCompareSnapshot(snapshot);
    } catch (err) {
      setResult(null);
      setLastCompareSnapshot(null);
      setError(parseIpcError(err));
    } finally {
      setIsComparing(false);
    }
  };

  const handleEvaluateWinnerBreakdown = async () => {
    setBreakdownError(null);
    setRotationSummary(null);
    if (!result || !lastCompareSnapshot) {
      return;
    }

    const winningIsB = result.winner === "OptionB";
    const winningEval = winningIsB ? result.option_b : result.option_a;
    const winningWeapon = winningIsB ? lastCompareSnapshot.weaponB : lastCompareSnapshot.weaponA;

    const missingIds: string[] = [];
    const equippedEchoes: Echo[] = [];
    for (const id of winningEval.best_loadout.echo_ids) {
      const echo = echoById.get(id);
      if (!echo) {
        missingIds.push(id);
      } else {
        equippedEchoes.push(echo);
      }
    }

    if (missingIds.length > 0) {
      setRotationSummary(null);
      setBreakdownError({
        code: "MISSING_ECHO_CACHE",
        message: `Impossible de calculer le détail : écho(s) absent(s) du cache local (${missingIds.join(", ")}). Actualisez l'inventaire puis réessayez.`,
      });
      return;
    }

    const winningSequence = winningIsB
      ? lastCompareSnapshot.optionBSequence
      : lastCompareSnapshot.optionASequence;

    const input: TeamRotationInput = {
      name: `${lastCompareSnapshot.resonator.name} — ${winningEval.label}`,
      target_duration_secs: lastCompareSnapshot.durationSecs,
      members: [
        {
          resonator: lastCompareSnapshot.resonator.base_stats_lvl90,
          weapon: winningWeapon,
          echoes: equippedEchoes,
          min_energy_regen: lastCompareSnapshot.minEnergyRegen,
        },
      ],
      steps: lastCompareSnapshot.steps,
      enemy: lastCompareSnapshot.enemy,
      toa_target: lastCompareSnapshot.selectedFloor
        ? {
            total_hp: lastCompareSnapshot.selectedFloor.total_hp,
            time_limit_secs: lastCompareSnapshot.selectedFloor.three_star_time_limit_secs,
          }
        : null,
      apply_loadout_passives: lastCompareSnapshot.applyLoadoutPassives,
      member_sequences: [winningSequence],
    };

    setIsEvaluatingBreakdown(true);
    try {
      const summary = await onEvaluateTeamRotation(input);
      setRotationSummary(summary);
    } catch (err) {
      setRotationSummary(null);
      setBreakdownError(parseIpcError(err));
    } finally {
      setIsEvaluatingBreakdown(false);
    }
  };

  const renderOptionCard = (
    optionKey: "OptionA" | "OptionB",
    badgeLabel: string,
    evaluation: WeaponEvaluation,
    isWinner: boolean,
  ) => {
    const comparedFloor = lastCompareSnapshot ? lastCompareSnapshot.selectedFloor : selectedFloor;
    const clearability = comparedFloor
      ? computeClearability(evaluation.team_dps, comparedFloor)
      : null;
    const optionSeq = lastCompareSnapshot
      ? optionKey === "OptionA"
        ? lastCompareSnapshot.optionASequence
        : lastCompareSnapshot.optionBSequence
      : 0;
    const comparedResonator = lastCompareSnapshot?.resonator ?? selectedResonator;

    return (
      <article
        key={optionKey}
        className={`card comparison-card ${isWinner ? "comparison-card-winner" : ""}`}
        data-testid={`weapon-card-${optionKey === "OptionA" ? "a" : "b"}`}
      >
        <div className="comparison-card-header">
          <div>
            <span className="kv-label">{badgeLabel}</span>
            <h3 className="card-title">{evaluation.label}</h3>
          </div>
          {isWinner && <span className="badge-winner">Gagnant</span>}
        </div>

        {optionSeq > 0 && (
          <div
            className="sequence-pill sequence-pill--active"
            data-testid={`active-sequence-${optionKey === "OptionA" ? "a" : "b"}`}
          >
            <strong>S{optionSeq}</strong>
            <span>{formatSequenceSummary(comparedResonator, optionSeq)}</span>
          </div>
        )}

        <div className="result-grid result-grid-two">
          <div className="result-tile">
            <div className="result-label">DPS Rotation</div>
            <div className="result-value">{formatNumber(evaluation.team_dps, 1)}</div>
          </div>
          <div className="result-tile">
            <div className="result-label">Dégâts Totaux</div>
            <div className="result-value">{formatNumber(evaluation.total_damage, 0)}</div>
          </div>
        </div>

        {clearability && (
          <div
            className={`clearability-pill ${
              clearability.isClearable ? "clearability-pass" : "clearability-fail"
            }`}
            data-testid={`toa-clearability-${optionKey === "OptionA" ? "a" : "b"}`}
          >
            {clearability.isClearable
              ? `Clearable ✅ ${formatSignedPercent(clearability.marginPct)}`
              : `Build gap ❌ ${formatSignedPercent(clearability.marginPct)}`}
          </div>
        )}

        {evaluation.er_deficit > 1e-6 && (
          <div className="error-banner" role="alert">
            <span className="error-code">ER_DEFICIT</span>
            <span>
              Déficit d'Energy Regen : -{formatPercentFromDecimal(evaluation.er_deficit, 1)} par
              rapport au seuil cible.
            </span>
          </div>
        )}

        {renderActivePassivesBadges(
          evaluation.active_passives,
          `active-passives-${optionKey === "OptionA" ? "a" : "b"}`,
        )}

        <div className="loadout-box">
          <div className="loadout-box-header">
            <strong>Loadout d'Échos auto-optimisé</strong>
            <span className="text-muted">
              Coût {evaluation.best_loadout.total_cost} / 12 · Bonus ER +
              {formatPercentFromDecimal(evaluation.best_loadout.total_energy_regen_bonus, 1)}
            </span>
          </div>
          <ul className="compact-list">
            {evaluation.best_loadout.echo_ids.map((id) => {
              const found = echoById.get(id);
              return (
                <li key={id}>
                  {found ? (
                    <>
                      <strong>{found.name}</strong>{" "}
                      <span className="text-muted">
                        ({formatEchoCost(found.cost)} ·{" "}
                        {formatMainStat(found.main_stat_kind, found.main_stat_value)})
                      </span>
                    </>
                  ) : (
                    <code>{id}</code>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      </article>
    );
  };

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="weapon-comparator-heading">
        <div className="section-header-row">
          <div>
            <h2 id="weapon-comparator-heading" className="card-title">
              Comparateur d'Armes A/B Équitable · Séquences (Pull Value) &amp; Clearability ToA
            </h2>
            <p className="card-description">
              Comparez Arme A + S0–S6 vs Arme B + S0–S6 avec ré-optimisation d'Échos et objectif 3★
              ToA.
            </p>
          </div>
          {selectedResonator && (
            <span
              className={`elem-badge ${getElementToneClass(selectedResonator.element)}`}
              data-testid="comparator-resonator-element-badge"
            >
              {selectedResonator.name} · {selectedResonator.element}
            </span>
          )}
        </div>

        <form onSubmit={handleCompare}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="cmp-resonator">Résonateur</label>
              <select
                id="cmp-resonator"
                value={selectedResonatorId}
                onChange={(e) => setSelectedResonatorId(e.target.value)}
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
              <label htmlFor="cmp-weapon-a">Arme A</label>
              <select
                id="cmp-weapon-a"
                value={weaponAId}
                onChange={(e) => setWeaponAId(e.target.value)}
              >
                {compatibleWeapons.length === 0 ? (
                  <option value="">Aucune arme</option>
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
              <label htmlFor="cmp-rank-a">Rang Arme A</label>
              <select
                id="cmp-rank-a"
                value={weaponARank}
                onChange={(e) => setWeaponARank(Number(e.target.value))}
              >
                {RANKS.map((rank) => (
                  <option key={rank} value={rank}>
                    R{rank}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="cmp-seq-a">Séquence Option A</label>
              <select
                id="cmp-seq-a"
                value={optionASequence}
                onChange={(e) => setOptionASequence(Number(e.target.value))}
              >
                {SEQUENCE_NODES.map((node) => (
                  <option key={node} value={node}>
                    S{node}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="cmp-weapon-b">Arme B</label>
              <select
                id="cmp-weapon-b"
                value={weaponBId}
                onChange={(e) => setWeaponBId(e.target.value)}
              >
                {compatibleWeapons.length === 0 ? (
                  <option value="">Aucune arme</option>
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
              <label htmlFor="cmp-rank-b">Rang Arme B</label>
              <select
                id="cmp-rank-b"
                value={weaponBRank}
                onChange={(e) => setWeaponBRank(Number(e.target.value))}
              >
                {RANKS.map((rank) => (
                  <option key={rank} value={rank}>
                    R{rank}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="cmp-seq-b">Séquence Option B</label>
              <select
                id="cmp-seq-b"
                value={optionBSequence}
                onChange={(e) => setOptionBSequence(Number(e.target.value))}
              >
                {SEQUENCE_NODES.map((node) => (
                  <option key={node} value={node}>
                    S{node}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="cmp-sonata">Contrainte Sonata (optionnel)</label>
              <select
                id="cmp-sonata"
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
                    {isOnePieceSonataSet(set) ? " [1p]" : ""}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="cmp-sonata-pieces">Pièces Sonata</label>
              <select
                id="cmp-sonata-pieces"
                value={sonataPieces}
                onChange={(e) => {
                  const next = e.target.value as "1" | "2" | "3" | "5";
                  setSonataPieces(next);
                  if (next === "5") {
                    setSecondarySonata("");
                    setTertiarySonata("");
                  } else if (next !== "1") {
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
              <div className="field" data-testid="cmp-secondary-sonata-field">
                <label htmlFor="cmp-sonata-secondary">Set Sonata secondaire (2p)</label>
                <select
                  id="cmp-sonata-secondary"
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
                      {set.name} (2p)
                    </option>
                  ))}
                </select>
              </div>
            )}

            {showTertiarySonata && (
              <div className="field" data-testid="cmp-tertiary-sonata-field">
                <label htmlFor="cmp-sonata-tertiary">3e Set Sonata (2p)</label>
                <select
                  id="cmp-sonata-tertiary"
                  value={tertiarySonata}
                  onChange={(e) => setTertiarySonata(e.target.value)}
                >
                  <option value="">Aucun (libre)</option>
                  {tertiarySonataOptions.map((set) => (
                    <option key={set.id} value={set.name}>
                      {set.name} (2p)
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div className="field">
              <label htmlFor="cmp-min-er">ER Total Minimum (%)</label>
              <input
                id="cmp-min-er"
                type="number"
                step="any"
                min="100"
                value={minErTotalPct}
                onChange={(e) => setMinErTotalPct(e.target.value)}
              />
            </div>

            <div className="field">
              <label htmlFor="cmp-duration">Durée de rotation (s)</label>
              <input
                id="cmp-duration"
                type="number"
                step="any"
                min="1"
                value={durationSecs}
                onChange={(e) => setDurationSecs(e.target.value)}
              />
            </div>

            <div className="field field-span-2">
              <label htmlFor="cmp-toa-floor">Étage Tower of Adversity (3★)</label>
              <select
                id="cmp-toa-floor"
                value={selectedToaFloorId}
                onChange={(e) => setSelectedToaFloorId(e.target.value)}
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
          </div>

          {(optionASequence > 0 || optionBSequence > 0) && (
            <div className="sequence-summary-bar" data-testid="sequence-summary-bar">
              {optionASequence > 0 && (
                <div
                  className="sequence-pill sequence-pill--active"
                  data-testid="sequence-summary-a"
                >
                  <strong>Option A · S{optionASequence}</strong>
                  <span>
                    {getActiveSequenceNotes(selectedResonator, optionASequence).length > 0
                      ? formatSequenceSummary(selectedResonator, optionASequence)
                      : "Bonus de séquence cumulés actifs"}
                  </span>
                </div>
              )}
              {optionBSequence > 0 && (
                <div
                  className="sequence-pill sequence-pill--active"
                  data-testid="sequence-summary-b"
                >
                  <strong>Option B · S{optionBSequence}</strong>
                  <span>
                    {getActiveSequenceNotes(selectedResonator, optionBSequence).length > 0
                      ? formatSequenceSummary(selectedResonator, optionBSequence)
                      : "Bonus de séquence cumulés actifs"}
                  </span>
                </div>
              )}
            </div>
          )}

          {selectedFloor && (
            <div className="toa-summary-bar" data-testid="toa-floor-summary">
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
            <div className="stage-buff-note" data-testid="comparator-stage-buff-note">
              <strong>Buff d'étage :</strong> {selectedFloor.stage_buff_note}
            </div>
          )}

          <div className="stage-preset-bar" data-testid="comparator-stage-buff-presets">
            <div className="stage-preset-bar-title">Presets Buffs Patch / Tokens WhiWa</div>
            <div className="stage-preset-row">
              <div className="field stage-preset-select-field">
                <label htmlFor="cmp-stage-preset-select">Charger un preset</label>
                <select
                  id="cmp-stage-preset-select"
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
                <label htmlFor="cmp-preset-name">Nom du preset</label>
                <input
                  id="cmp-preset-name"
                  type="text"
                  placeholder="ex. WhiWa — Reveler Captain's Seal"
                  value={presetNameInput}
                  onChange={(e) => setPresetNameInput(e.target.value)}
                />
              </div>

              <div className="field">
                <label htmlFor="cmp-preset-mode">Mode</label>
                <select
                  id="cmp-preset-mode"
                  value={presetModeInput}
                  onChange={(e) => setPresetModeInput(e.target.value === "WhiWa" ? "WhiWa" : "ToA")}
                >
                  <option value="ToA">ToA</option>
                  <option value="WhiWa">WhiWa</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="cmp-preset-patch">Patch / Cycle</label>
                <input
                  id="cmp-preset-patch"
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
                data-testid="comparator-preset-status"
              >
                {presetStatus}
              </div>
            )}

            {presetError && (
              <div className="error-banner" role="alert" data-testid="comparator-preset-error">
                <span className="error-code">{presetError.code}</span>
                <span>{presetError.message}</span>
              </div>
            )}
          </div>

          <div className="buff-sliders-grid">
            <div className="field">
              <label htmlFor="cmp-outro-amp">Buff Outro Amplification : +{outroAmpPct}%</label>
              <input
                id="cmp-outro-amp"
                type="range"
                min={0}
                max={100}
                step={1}
                value={outroAmpPct}
                onChange={(e) => setOutroAmpPct(Number(e.target.value))}
              />
            </div>

            <div className="field">
              <label htmlFor="cmp-team-atk">Buff Équipe ATK% : +{teamAtkPct}%</label>
              <input
                id="cmp-team-atk"
                type="range"
                min={0}
                max={100}
                step={1}
                value={teamAtkPct}
                onChange={(e) => setTeamAtkPct(Number(e.target.value))}
              />
            </div>

            <div className="field">
              <label htmlFor="cmp-stage-dmg">
                Buff Étage DMG% (Élémental) : +{stageDmgBonusPct}%
              </label>
              <input
                id="cmp-stage-dmg"
                type="range"
                min={0}
                max={100}
                step={1}
                value={stageDmgBonusPct}
                onChange={(e) => setStageDmgBonusPct(Number(e.target.value))}
              />
            </div>

            <div className="field">
              <label htmlFor="cmp-res-shred">Réduction RES Ennemi : -{resShredPct}%</label>
              <input
                id="cmp-res-shred"
                type="range"
                min={0}
                max={50}
                step={1}
                value={resShredPct}
                onChange={(e) => setResShredPct(Number(e.target.value))}
              />
            </div>
          </div>

          <div className="loadout-passives-toggle">
            <label className="telemetry-checkbox-label" htmlFor="cmp-apply-loadout-passives">
              <input
                id="cmp-apply-loadout-passives"
                type="checkbox"
                checked={applyLoadoutPassives}
                onChange={(e) => setApplyLoadoutPassives(e.target.checked)}
              />
              <span>Appliquer auto. bonus Sonata &amp; Écho principal (Slot 1)</span>
            </label>

            <label className="telemetry-checkbox-label" htmlFor="cmp-project-unmaxed">
              <input
                id="cmp-project-unmaxed"
                type="checkbox"
                checked={projectUnmaxedTo25}
                onChange={(e) => setProjectUnmaxedTo25(e.target.checked)}
              />
              <span>
                Projeter les Échos non maxés (+0 à +20) au niveau +25 (estimation moyenne)
              </span>
            </label>
          </div>

          {error && (
            <div className="error-banner" role="alert">
              <span className="error-code">{error.code}</span>
              <span>{error.message}</span>
            </div>
          )}

          <div className="form-footer">
            <button type="submit" className="btn btn-primary" disabled={isComparing}>
              {isComparing ? "Comparaison en cours..." : "Comparer A/B & Vérifier ToA"}
            </button>
          </div>
        </form>
      </section>

      {result && (
        <>
          <section className="card card-wide verdict-banner" data-testid="comparison-summary">
            <div className="verdict-row">
              <div>
                <span className="kv-label">Verdict A/B</span>
                <h3 className="card-title">
                  {result.winner === "OptionA"
                    ? `Option A gagnante : ${result.option_a.label}`
                    : result.winner === "OptionB"
                      ? `Option B gagnante : ${result.option_b.label}`
                      : "Égalité parfaite entre Option A et Option B"}
                </h3>
              </div>
              <div className="delta-highlight">
                <span className="kv-label">Delta DPS (B vs A)</span>
                <strong data-testid="comparison-dps-delta">
                  {formatSignedPercent(result.dps_delta_pct)} ({result.dps_delta >= 0 ? "+" : ""}
                  {formatNumber(result.dps_delta, 1)} DPS)
                </strong>
              </div>
            </div>

            <div className="form-footer">
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => void handleEvaluateWinnerBreakdown()}
                disabled={isEvaluatingBreakdown}
              >
                {isEvaluatingBreakdown
                  ? "Calcul du détail..."
                  : "Détail complet de la rotation (Gagnant)"}
              </button>
            </div>

            {breakdownError && (
              <div className="error-banner" role="alert">
                <span className="error-code">{breakdownError.code}</span>
                <span>{breakdownError.message}</span>
              </div>
            )}
          </section>

          <div className="two-col-grid">
            {renderOptionCard("OptionA", "Option A", result.option_a, result.winner === "OptionA")}
            {renderOptionCard("OptionB", "Option B", result.option_b, result.winner === "OptionB")}
          </div>

          {rotationSummary && (
            <section
              className="card card-wide"
              aria-labelledby="rotation-breakdown-heading"
              data-testid="rotation-breakdown"
            >
              <h3 id="rotation-breakdown-heading" className="card-title">
                Détail de la rotation — {rotationSummary.rotation_name}
              </h3>
              <p className="card-description">
                Durée {rotationSummary.duration_secs}s · DPS Équipe :{" "}
                <strong>{formatNumber(rotationSummary.team_dps, 1)}</strong> · Dégâts Totaux :{" "}
                <strong>{formatNumber(rotationSummary.total_damage, 0)}</strong>
              </p>

              {rotationSummary.clearability && (
                <div
                  className={`clearability-pill ${
                    rotationSummary.clearability.is_clearable
                      ? "clearability-pass"
                      : "clearability-fail"
                  }`}
                >
                  ToA 3★ :{" "}
                  {rotationSummary.clearability.is_clearable
                    ? `Clearable ✅ ${formatSignedPercent(rotationSummary.clearability.margin_pct)}`
                    : `Build gap ❌ ${formatSignedPercent(rotationSummary.clearability.margin_pct)}`}{" "}
                  (Requis : {formatNumber(rotationSummary.clearability.required_dps, 0)} DPS)
                </div>
              )}

              <ul className="compact-list">
                {rotationSummary.step_breakdown.map((step, idx) => (
                  <li key={`${step.label}-${idx}`}>
                    <strong>{step.label}</strong> — Moyenne :{" "}
                    <strong>{formatNumber(step.average_damage, 0)}</strong> (Crit :{" "}
                    {formatNumber(step.crit_damage, 0)})
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </div>
  );
}
