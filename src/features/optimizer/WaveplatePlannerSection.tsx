import { useEffect, useMemo, useState } from "react";
import {
  type Echo,
  type IpcError,
  type SavedResonatorBuild,
  type StaticCatalogResponse,
  type WaveplatePriorityReport,
  type WaveplatePriorityRequest,
  type WaveplateUpgradeCategory,
  evaluateWaveplatePriority,
  listEchoes,
  listResonatorBuilds,
  parseIpcError,
} from "../../shared/ipc";
import {
  filterWeaponsForResonator,
  formatNumber,
  getElementToneClass,
  getLockedEchoesForResonator,
} from "../../shared/wuwaHelpers";

export interface WaveplatePlannerSectionProps {
  catalog?: StaticCatalogResponse | null;
  savedBuilds?: SavedResonatorBuild[];
  echoes?: Echo[];
  onListResonatorBuilds?: () => Promise<SavedResonatorBuild[]>;
  onListEchoes?: () => Promise<Echo[]>;
  onEvaluateWaveplatePriority?: (
    request: WaveplatePriorityRequest,
  ) => Promise<WaveplatePriorityReport>;
}

const RANKS = [1, 2, 3, 4, 5] as const;

const CATEGORY_LABELS: Record<WaveplateUpgradeCategory, string> = {
  ResonatorLevel: "Niveau Perso",
  WeaponLevel: "Niveau Arme",
  ForteSkill: "Forte",
  ForteBonusNodes: "Nœuds Forte",
  EchoRefarm: "Re-farm Écho",
};

function getTierBadgeClass(tier: string): string {
  const normalized = tier.trim().toUpperCase();
  if (normalized === "S") {
    return "waveplate-tier-badge--s";
  }
  if (normalized === "A") {
    return "waveplate-tier-badge--a";
  }
  if (normalized === "B") {
    return "waveplate-tier-badge--b";
  }
  return "waveplate-tier-badge--c";
}

function formatSignedGainPct(value: number): string {
  const sign = value >= 0 ? "+" : "";
  return `${sign}${value.toFixed(2)}%`;
}

export function WaveplatePlannerSection({
  catalog = null,
  savedBuilds: externalSavedBuilds,
  echoes: externalEchoes,
  onListResonatorBuilds = listResonatorBuilds,
  onListEchoes = listEchoes,
  onEvaluateWaveplatePriority = evaluateWaveplatePriority,
}: WaveplatePlannerSectionProps) {
  const resonators = catalog?.resonators ?? [];
  const weapons = catalog?.weapons ?? [];

  const [loadedBuilds, setLoadedBuilds] = useState<SavedResonatorBuild[]>(
    externalSavedBuilds ?? [],
  );
  const [loadedEchoes, setLoadedEchoes] = useState<Echo[]>(externalEchoes ?? []);
  const [selectedResonatorId, setSelectedResonatorId] = useState<string>(
    () => resonators[0]?.id ?? "",
  );
  const [weaponOverrideId, setWeaponOverrideId] = useState<string | null>(null);
  const [weaponRankOverride, setWeaponRankOverride] = useState<number | null>(null);
  const [isEvaluating, setIsEvaluating] = useState<boolean>(false);
  const [report, setReport] = useState<WaveplatePriorityReport | null>(null);
  const [error, setError] = useState<IpcError | null>(null);

  useEffect(() => {
    if (externalSavedBuilds !== undefined) {
      setLoadedBuilds(externalSavedBuilds);
      return;
    }
    let active = true;
    onListResonatorBuilds()
      .then((items) => {
        if (active) {
          setLoadedBuilds(items);
        }
      })
      .catch(() => {
        // Non-blocking outside desktop runtime.
      });
    return () => {
      active = false;
    };
  }, [externalSavedBuilds, onListResonatorBuilds]);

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
    if (!selectedResonatorId && resonators.length > 0) {
      setSelectedResonatorId(resonators[0].id);
    }
  }, [resonators, selectedResonatorId]);

  const selectedResonator = useMemo(
    () => resonators.find((res) => res.id === selectedResonatorId) ?? null,
    [resonators, selectedResonatorId],
  );

  const matchedBuild = useMemo(
    () =>
      selectedResonator
        ? (loadedBuilds.find((build) => build.resonator_id === selectedResonator.id) ?? null)
        : null,
    [loadedBuilds, selectedResonator],
  );

  const compatibleWeapons = useMemo(
    () => filterWeaponsForResonator(weapons, selectedResonator),
    [selectedResonator, weapons],
  );

  const defaultWeaponId = useMemo(() => {
    if (matchedBuild?.weapon_id) {
      return matchedBuild.weapon_id;
    }
    return compatibleWeapons[0]?.id ?? "";
  }, [compatibleWeapons, matchedBuild?.weapon_id]);

  const effectiveWeaponId = weaponOverrideId !== null ? weaponOverrideId : defaultWeaponId;
  const effectiveWeaponRank =
    weaponRankOverride !== null ? weaponRankOverride : (matchedBuild?.weapon_rank ?? 1);

  const savedWeaponName = useMemo(() => {
    if (!matchedBuild?.weapon_id) {
      return null;
    }
    return weapons.find((weapon) => weapon.id === matchedBuild.weapon_id)?.name ?? null;
  }, [matchedBuild?.weapon_id, weapons]);

  const equippedEchoesCount = useMemo(() => {
    if (!selectedResonator) {
      return 0;
    }
    return getLockedEchoesForResonator(loadedEchoes, selectedResonator).length;
  }, [loadedEchoes, selectedResonator]);

  const handleResonatorChange = (nextResonatorId: string) => {
    setSelectedResonatorId(nextResonatorId);
    setWeaponOverrideId(null);
    setWeaponRankOverride(null);
    setReport(null);
    setError(null);
  };

  const handleRunPlan = async () => {
    if (!selectedResonator) {
      setError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un Résonateur avant de calculer le plan Waveplates.",
      });
      return;
    }

    setError(null);
    setIsEvaluating(true);
    try {
      const request: WaveplatePriorityRequest = {
        resonator_id: selectedResonator.id,
        weapon_id: effectiveWeaponId || null,
        weapon_rank: effectiveWeaponRank,
      };
      const result = await onEvaluateWaveplatePriority(request);
      setReport(result);
    } catch (err) {
      setReport(null);
      setError(parseIpcError(err));
    } finally {
      setIsEvaluating(false);
    }
  };

  const forteLevels = matchedBuild?.forte_levels ?? [1, 1, 1, 1, 1];
  const bonusNodes = matchedBuild?.forte_bonus_nodes_unlocked ?? 0;

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="waveplate-planner-heading">
        <div className="section-header-row">
          <div>
            <h2 id="waveplate-planner-heading" className="card-title">
              Planificateur de Priorité Waveplates (ROI DPS / 100 WP)
            </h2>
            <p className="card-description">
              Classe vos prochains upgrades (Niveau Perso, Arme, Forte, Nœuds bonus et Re-farm
              Échos) par gain DPS par 100 Waveplates investis.
            </p>
          </div>
          {selectedResonator && (
            <span
              className={`elem-badge ${getElementToneClass(selectedResonator.element)}`}
              data-testid="waveplate-resonator-badge"
            >
              {selectedResonator.name} · {selectedResonator.element}
            </span>
          )}
        </div>

        <div className="form-grid">
          <div className="field">
            <label htmlFor="waveplate-resonator">Résonateur</label>
            <select
              id="waveplate-resonator"
              value={selectedResonatorId}
              onChange={(e) => handleResonatorChange(e.target.value)}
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
            <label htmlFor="waveplate-weapon">Arme (optionnel — défaut build sauvegardé)</label>
            <select
              id="waveplate-weapon"
              value={effectiveWeaponId}
              onChange={(e) => setWeaponOverrideId(e.target.value)}
            >
              <option value="">Automatique (build sauvegardé)</option>
              {compatibleWeapons.map((weapon) => (
                <option key={weapon.id} value={weapon.id}>
                  {weapon.name} ({weapon.weapon_type})
                </option>
              ))}
            </select>
          </div>

          <div className="field">
            <label htmlFor="waveplate-weapon-rank">Rang Arme (R1–R5)</label>
            <select
              id="waveplate-weapon-rank"
              value={effectiveWeaponRank}
              onChange={(e) => setWeaponRankOverride(Number(e.target.value))}
            >
              {RANKS.map((rank) => (
                <option key={rank} value={rank}>
                  R{rank}
                </option>
              ))}
            </select>
          </div>
        </div>

        {selectedResonator && matchedBuild ? (
          <div className="waveplate-build-summary" data-testid="waveplate-build-summary">
            <span className="badge-cost">Lv.{matchedBuild.level}</span>
            <span className="waveplate-summary-sep" aria-hidden="true">
              ·
            </span>
            <span className="badge-cost">
              Arme Lv.{matchedBuild.weapon_level ?? 90}
              {savedWeaponName ? ` (${savedWeaponName})` : ""}
            </span>
            <span className="waveplate-summary-sep" aria-hidden="true">
              ·
            </span>
            <span className="badge-sonata">Forte {forteLevels.join("/")}</span>
            <span className="waveplate-summary-sep" aria-hidden="true">
              ·
            </span>
            <span className="badge-cost">{bonusNodes}/10 nœuds</span>
            <span className="waveplate-summary-sep" aria-hidden="true">
              ·
            </span>
            <span className="badge-cost">
              {equippedEchoesCount} Écho{equippedEchoesCount > 1 ? "s" : ""} équipé
              {equippedEchoesCount > 1 ? "s" : ""}
            </span>
          </div>
        ) : (
          selectedResonator && (
            <div className="waveplate-no-build-note" data-testid="waveplate-no-build-note">
              Aucun build sauvegardé pour <strong>{selectedResonator.name}</strong> — enregistrez
              votre niveau, arme et Forte dans <em>Persos &amp; Équipes</em> pour un plan
              personnalisé (ou lancez le calcul avec les valeurs par défaut).
            </div>
          )
        )}

        {error && (
          <div className="error-banner" role="alert">
            <span className="error-code">{error.code}</span>
            <span>{error.message}</span>
          </div>
        )}

        <div className="form-footer">
          <button
            type="button"
            className="btn btn-primary"
            data-testid="run-waveplate-plan-btn"
            onClick={() => void handleRunPlan()}
            disabled={isEvaluating || !selectedResonator}
          >
            {isEvaluating ? "Calcul en cours..." : "Calculer le plan Waveplates"}
          </button>
        </div>
      </section>

      {report && (
        <section className="card card-wide" aria-labelledby="waveplate-results-heading">
          <div className="waveplate-top-pick" data-testid="waveplate-top-pick">
            <div className="waveplate-top-pick-header">
              <div>
                <span className="kv-label">Recommandation #1 — {report.resonator_name}</span>
                <h3 id="waveplate-results-heading" className="waveplate-top-pick-title">
                  {report.top_pick_summary}
                </h3>
              </div>
              <div className="waveplate-baseline-chip" data-testid="waveplate-baseline-dps">
                <span className="stat-sheet-label">DPS de base</span>
                <strong>{formatNumber(report.baseline_dps, 0)} DPS</strong>
              </div>
            </div>
          </div>

          {report.recommendations.length === 0 ? (
            <p className="empty-state">
              Aucune amélioration Waveplates prioritaire restante : ce build est déjà proche du
              plafond !
            </p>
          ) : (
            <div className="waveplate-rec-list" data-testid="waveplate-recommendations-list">
              {report.recommendations.map((rec, idx) => (
                <article
                  key={rec.id}
                  className={`waveplate-rec-card ${idx === 0 ? "waveplate-rec-card--top" : ""}`}
                  data-testid={`waveplate-rec-${rec.id}`}
                >
                  <div className="waveplate-rec-header">
                    <div className="waveplate-rec-title-group">
                      <span
                        className={`waveplate-tier-badge ${getTierBadgeClass(rec.priority_tier)}`}
                        data-testid={`waveplate-tier-${rec.id}`}
                      >
                        Tier {rec.priority_tier}
                      </span>
                      <span className="badge-sonata">
                        {CATEGORY_LABELS[rec.category] ?? rec.category}
                      </span>
                      <strong className="waveplate-rec-title">{rec.title}</strong>
                      <span className="waveplate-rec-transition">
                        {rec.from_label} → {rec.to_label}
                      </span>
                    </div>

                    <div className="waveplate-rec-metrics">
                      <span className="waveplate-metric-pill waveplate-metric-pill--gain">
                        <strong>{formatSignedGainPct(rec.dps_gain_pct)}</strong> DPS
                      </span>
                      <span className="waveplate-metric-pill">
                        Coût :{" "}
                        <strong>
                          {formatNumber(rec.estimated_waveplates, 0)} WP · ~
                          {rec.estimated_days.toFixed(1)} j
                        </strong>
                      </span>
                      <span className="waveplate-metric-pill waveplate-metric-pill--roi">
                        ROI :{" "}
                        <strong>{formatSignedGainPct(rec.dps_gain_per_100_wp)} / 100 WP</strong>
                      </span>
                    </div>
                  </div>

                  <p className="waveplate-rec-rationale">{rec.rationale}</p>
                </article>
              ))}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
