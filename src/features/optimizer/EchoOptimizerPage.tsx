import { type FormEvent, useEffect, useMemo, useState } from "react";
import {
  type Echo,
  type EstimateRefarmRequest,
  type IpcError,
  type OptimizeEchoesRequest,
  type OptimizeEchoesResponse,
  type RefarmSlotEstimate,
  type ResonatorDefinition,
  type StaticCatalogResponse,
  type SubstatKind,
  equipEchoLoadout,
  estimateRefarmGains,
  listEchoes,
  optimizeEchoLoadout,
  parseIpcError,
} from "../../shared/ipc";
import {
  ALL_SUBSTATS,
  DEFAULT_DESIRED_SUBSTATS,
  SUBSTAT_LABELS,
  buildRotationStepsForResonator,
  formatEchoCost,
  formatMainStat,
  formatNumber,
  formatPercentFromDecimal,
  formatSignedPercent,
  getWeaponStatsForRank,
  indexEchoesById,
} from "../../shared/wuwaHelpers";

export interface EchoOptimizerPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
  onListEchoes?: () => Promise<Echo[]>;
  onOptimizeEchoLoadout?: (request: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>;
  onEstimateRefarmGains?: (request: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>;
  onEquipEchoLoadout?: (resonatorId: string, echoIds: string[]) => Promise<number>;
  onEchoesChanged?: (echoes: Echo[]) => void;
}

const RANKS = [1, 2, 3, 4, 5] as const;

interface OptimizationSnapshot {
  resonator: ResonatorDefinition | null;
  desiredSubstats: SubstatKind[];
}

export function EchoOptimizerPage({
  catalog = null,
  echoes: externalEchoes,
  onListEchoes = listEchoes,
  onOptimizeEchoLoadout = optimizeEchoLoadout,
  onEstimateRefarmGains = estimateRefarmGains,
  onEquipEchoLoadout = equipEchoLoadout,
  onEchoesChanged,
}: EchoOptimizerPageProps) {
  const resonators = catalog?.resonators ?? [];
  const sonataSets = catalog?.sonata_sets ?? [];
  const weapons = catalog?.weapons ?? [];

  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [selectedResonatorId, setSelectedResonatorId] = useState<string>(
    () => resonators[0]?.id ?? "",
  );
  const [selectedSonata, setSelectedSonata] = useState<string>("");
  const [sonataPieces, setSonataPieces] = useState<"2" | "3" | "5">("5");
  const [secondarySonata, setSecondarySonata] = useState<string>("");
  const [minErBonusPct, setMinErBonusPct] = useState<string>("0");
  const [topN, setTopN] = useState<string>("3");
  const [desiredSubstats, setDesiredSubstats] = useState<SubstatKind[]>([
    ...DEFAULT_DESIRED_SUBSTATS,
  ]);

  const [isOptimizing, setIsOptimizing] = useState(false);
  const [result, setResult] = useState<OptimizeEchoesResponse | null>(null);
  const [lastOptSnapshot, setLastOptSnapshot] = useState<OptimizationSnapshot | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [equippingIdx, setEquippingIdx] = useState<number | null>(null);
  const [equipStatus, setEquipStatus] = useState<string | null>(null);
  const [equipError, setEquipError] = useState<IpcError | null>(null);

  const [selectedWeaponId, setSelectedWeaponId] = useState<string>(() => weapons[0]?.id ?? "");
  const [selectedWeaponRank, setSelectedWeaponRank] = useState<number>(1);
  const [isEstimatingRefarm, setIsEstimatingRefarm] = useState(false);
  const [refarmEstimates, setRefarmEstimates] = useState<RefarmSlotEstimate[] | null>(null);
  const [refarmError, setRefarmError] = useState<IpcError | null>(null);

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

  useEffect(() => {
    if (!selectedWeaponId && weapons.length > 0) {
      setSelectedWeaponId(weapons[0].id);
    }
  }, [selectedWeaponId, weapons]);

  const selectedResonator = useMemo(
    () => resonators.find((res) => res.id === selectedResonatorId) ?? null,
    [resonators, selectedResonatorId],
  );

  const selectedWeapon = useMemo(
    () => weapons.find((weapon) => weapon.id === selectedWeaponId) ?? null,
    [selectedWeaponId, weapons],
  );

  const echoById = useMemo(() => indexEchoesById(loadedEchoes), [loadedEchoes]);

  const sonataById = useMemo(() => new Map(sonataSets.map((set) => [set.id, set])), [sonataSets]);

  const showSecondarySonata =
    Boolean(selectedSonata) && (sonataPieces === "2" || sonataPieces === "3");

  const secondarySonataOptions = useMemo(
    () =>
      sonataSets.filter(
        (set) => set.name.trim().toLowerCase() !== selectedSonata.trim().toLowerCase(),
      ),
    [selectedSonata, sonataSets],
  );

  const recommendedPrimarySonata = selectedResonator?.recommended_sonata_id
    ? (sonataById.get(selectedResonator.recommended_sonata_id) ?? null)
    : null;
  const recommendedSecondarySonata = selectedResonator?.recommended_secondary_sonata_id
    ? (sonataById.get(selectedResonator.recommended_secondary_sonata_id) ?? null)
    : null;

  const handleApplyMetaPreset = () => {
    if (!selectedResonator) {
      return;
    }
    if (recommendedPrimarySonata) {
      setSelectedSonata(recommendedPrimarySonata.name);
      const pieces = selectedResonator.recommended_sonata_pieces;
      const nextPieces: "2" | "3" | "5" = pieces === 3 ? "3" : pieces === 2 ? "2" : "5";
      setSonataPieces(nextPieces);
      if (recommendedSecondarySonata && (nextPieces === "2" || nextPieces === "3")) {
        setSecondarySonata(recommendedSecondarySonata.name);
      } else {
        setSecondarySonata("");
      }
    } else {
      setSelectedSonata("");
      setSecondarySonata("");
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

    if (desiredSubstats.length === 0) {
      setError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins une substat désirée pour scorer les Échos.",
      });
      return;
    }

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
    const snapshotSubstats = [...desiredSubstats];
    const effectiveSecondary = showSecondarySonata && secondarySonata ? secondarySonata : null;

    const request: OptimizeEchoesRequest = {
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: selectedSonata ? [selectedSonata, Number(sonataPieces)] : null,
        ...(effectiveSecondary
          ? {
              secondary_sonata_set: effectiveSecondary,
              secondary_sonata_pieces: 2,
            }
          : {}),
        min_energy_regen_bonus: erBonusPct / 100,
        resonator_id: snapshotResonator ? snapshotResonator.id : null,
        top_n: parsedTopN,
      },
      desired_substats: snapshotSubstats,
    };

    setIsOptimizing(true);
    try {
      const response = await onOptimizeEchoLoadout(request);
      setResult(response);
      setLastOptSnapshot({
        resonator: snapshotResonator,
        desiredSubstats: snapshotSubstats,
      });
    } catch (err) {
      setResult(null);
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

  const handleEstimateRefarm = async () => {
    setRefarmError(null);
    const topLoadout = result?.loadouts[0];
    const snapshotResonator = lastOptSnapshot?.resonator ?? null;
    const snapshotSubstats = lastOptSnapshot?.desiredSubstats ?? [];
    if (!topLoadout || !snapshotResonator || !selectedWeapon) {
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
      echo_ids: topLoadout.echo_ids,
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

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="echo-optimizer-heading">
        <h2 id="echo-optimizer-heading" className="card-title">
          Optimiseur combinatoire d'Échos (12-Cost &amp; Roll Value)
        </h2>
        <p className="card-description">
          Explore votre inventaire SQLite sous contraintes (budget 12-Cost, set Sonata, plancher ER)
          et identifie le maillon faible à re-farm en priorité.
        </p>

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

            <div className="field">
              <label htmlFor="opt-sonata">Set Sonata requis (optionnel)</label>
              <select
                id="opt-sonata"
                value={selectedSonata}
                onChange={(e) => {
                  const next = e.target.value;
                  setSelectedSonata(next);
                  if (!next || next.toLowerCase() === secondarySonata.toLowerCase()) {
                    setSecondarySonata("");
                  }
                }}
              >
                <option value="">Aucune contrainte</option>
                {sonataSets.map((set) => (
                  <option key={set.id} value={set.name}>
                    {set.name}
                    {set.element_bonus ? ` (${set.element_bonus})` : ""}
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
                  const nextPieces = e.target.value as "2" | "3" | "5";
                  setSonataPieces(nextPieces);
                  if (nextPieces === "5") {
                    setSecondarySonata("");
                  }
                }}
                disabled={!selectedSonata}
              >
                <option value="5">5 pièces</option>
                <option value="3">3 pièces</option>
                <option value="2">2 pièces</option>
              </select>
            </div>

            {showSecondarySonata && (
              <div className="field">
                <label htmlFor="opt-secondary-sonata">2e Set Sonata (2p, optionnel)</label>
                <select
                  id="opt-secondary-sonata"
                  value={secondarySonata}
                  onChange={(e) => setSecondarySonata(e.target.value)}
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

          {selectedResonator && (
            <div className="meta-guide-card" data-testid="meta-build-guide">
              <div className="meta-guide-header">
                <div>
                  <span className="kv-label">Guide Build Méta — {selectedResonator.name}</span>
                  <div className="badge-row">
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
                  Set Sonata :{" "}
                  <strong>
                    {recommendedPrimarySonata
                      ? recommendedSecondarySonata
                        ? `${selectedResonator.recommended_sonata_pieces ?? 3}p ${recommendedPrimarySonata.name} + 2p ${recommendedSecondarySonata.name}`
                        : `${selectedResonator.recommended_sonata_pieces ?? 5}p ${recommendedPrimarySonata.name}`
                      : "Libre"}
                  </strong>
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

          {error && (
            <div className="error-banner" role="alert">
              <span className="error-code">{error.code}</span>
              <span>{error.message}</span>
            </div>
          )}

          <div className="form-footer">
            <button type="submit" className="btn btn-primary" disabled={isOptimizing}>
              {isOptimizing ? "Optimisation..." : "Optimiser les Échos"}
            </button>
          </div>
        </form>
      </section>

      {result && (
        <div className="two-col-grid">
          <section className="card" aria-labelledby="top-loadouts-heading">
            <h3 id="top-loadouts-heading" className="card-title">
              Meilleurs Loadouts ({result.loadouts.length})
            </h3>
            <p className="card-description">
              Classés par Roll Value (RV) total décroissant dans le budget 12-Cost.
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

            <div className="loadout-list" data-testid="optimizer-loadouts">
              {result.loadouts.map((loadout, idx) => (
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
                                {formatMainStat(found.main_stat_kind, found.main_stat_value)} · {id}
                                )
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
                      disabled={
                        equippingIdx !== null || !(lastOptSnapshot?.resonator ?? selectedResonator)
                      }
                    >
                      {equippingIdx === idx ? "Équipement..." : "Équiper ce loadout"}
                    </button>
                  </div>
                </article>
              ))}
            </div>
          </section>

          <section className="card" aria-labelledby="weak-links-heading">
            <h3 id="weak-links-heading" className="card-title">
              Maillon faible / Priorité de farm
            </h3>
            <p className="card-description">
              Analyse du potentiel d'amélioration (Upgrade Headroom) sur le loadout #1. La pièce en
              tête offre le meilleur retour sur vos Waveplates.
            </p>

            {result.weak_links.length === 0 ? (
              <p className="empty-state">Aucun diagnostic disponible pour ce loadout.</p>
            ) : (
              <div className="weak-link-list" data-testid="optimizer-weak-links">
                {result.weak_links.map((item, idx) => {
                  const found = echoById.get(item.echo_id);
                  const fillPct =
                    item.max_possible_rv > 0
                      ? Math.min(100, Math.max(0, (item.current_rv / item.max_possible_rv) * 100))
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
                          Marge : <strong>+{formatNumber(item.upgrade_headroom, 2)} RV</strong>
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
              <div className="form-grid">
                <div className="field">
                  <label htmlFor="refarm-weapon">Arme pour simulation DPS</label>
                  <select
                    id="refarm-weapon"
                    value={selectedWeaponId}
                    onChange={(e) => setSelectedWeaponId(e.target.value)}
                  >
                    {weapons.length === 0 ? (
                      <option value="">Aucune arme chargée</option>
                    ) : (
                      weapons.map((weapon) => (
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

              <div className="form-footer">
                <button
                  type="button"
                  className="btn"
                  onClick={() => void handleEstimateRefarm()}
                  disabled={
                    isEstimatingRefarm ||
                    result.loadouts.length === 0 ||
                    !lastOptSnapshot?.resonator ||
                    !selectedWeapon
                  }
                >
                  {isEstimatingRefarm ? "Simulation en cours..." : "Estimer le gain DPS au re-farm"}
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
                    <div key={`${estimate.echo_id}-${estimate.slot_index}`} className="refarm-row">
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
          </section>
        </div>
      )}
    </div>
  );
}
