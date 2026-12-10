import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { ResonatorAvatar } from "../../shared/LocalAssetsContext";
import { ElementIcon } from "../../shared/WuWaIcons";
import {
  type AccountTeamRecommendationRequest,
  type AccountTeamRecommendations,
  type AccountTeamSortMetric,
  type Echo,
  type Element,
  type GearSharingPolicy,
  type IpcError,
  type RecommendedMemberAssignment,
  type RecommendedTeamSummary,
  type RotationStyle,
  type SavedResonatorBuild,
  type StaticCatalogResponse,
  type TeamEquipAssignment,
  equipTeamEchoLoadouts,
  listEchoes,
  parseIpcError,
  recommendAccountTeams,
} from "../../shared/ipc";
import { ALL_ELEMENTS, formatNumber, getElementToneClass } from "../../shared/wuwaHelpers";

export interface AccountTeamRecommenderSectionProps {
  catalog: StaticCatalogResponse | null;
  builds: SavedResonatorBuild[];
  onRecommendAccountTeams?: (
    request: AccountTeamRecommendationRequest,
  ) => Promise<AccountTeamRecommendations>;
  onSaveRecommendedTeam?: (team: RecommendedTeamSummary) => Promise<void> | void;
  onOpenTeamRoadmap?: (memberIds: string[], teamName: string) => void;
  onEquipTeamEchoLoadouts?: (assignments: TeamEquipAssignment[]) => Promise<number>;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onRefreshEchoes?: () => Promise<void>;
  onNotify?: NotifyToastFn;
}

const MAX_DISJOINT_OPTIONS: ReadonlyArray<{ value: string; label: string }> = [
  { value: "", label: "Auto (Max)" },
  { value: "2", label: "2 équipes" },
  { value: "3", label: "3 équipes" },
  { value: "4", label: "4 équipes" },
  { value: "5", label: "5 équipes" },
];

const ENEMY_RESISTANCE_OPTIONS: ReadonlyArray<{ value: number; label: string }> = [
  { value: 0.1, label: "10% (Standard)" },
  { value: 0.2, label: "20% (Résistant)" },
  { value: 0.4, label: "40% (Forte RES)" },
];

function formatRotationBadge(team: RecommendedTeamSummary): string {
  const secs = `${team.rotation_secs.toFixed(1)}s`;
  if (team.effective_quickswap_active) {
    return `${secs} · Quickswap actif`;
  }
  if (team.rotation_style === "quickswap") {
    return `${secs} · Standard`;
  }
  return `${secs} · Standard`;
}

function formatUpsideBadge(upsidePct: number): string {
  const rounded = Number.isFinite(upsidePct) ? upsidePct : 0;
  return `${rounded >= 0 ? "+" : ""}${rounded.toFixed(1)}% marge`;
}

function isIncompleteBuildWarning(warning: string): boolean {
  const lower = warning.toLowerCase();
  return (
    lower.includes("forte") ||
    lower.includes("incomplet") ||
    lower.includes("incomplete") ||
    lower.includes("lv.1") ||
    lower.includes("lv 1") ||
    lower.includes("niv.1") ||
    lower.includes("niv. 1") ||
    lower.includes("non scann")
  );
}

interface MemberAssignmentRowProps {
  member: RecommendedMemberAssignment;
  rarity?: number;
  compact?: boolean;
}

function MemberAssignmentRow({ member, rarity = 5, compact = false }: MemberAssignmentRowProps) {
  const hasErDeficit = member.er_deficit_pct > 0.5;
  return (
    <div className={`recommender-member-item ${compact ? "recommender-member-item--compact" : ""}`}>
      <div className="recommender-member-top">
        <div className="recommender-member-identity">
          <ResonatorAvatar
            resonatorId={member.resonator_id}
            name={member.resonator_name}
            element={member.element}
            rarity={rarity}
            size={compact ? 30 : 36}
          />
          <strong className="recommender-member-name">{member.resonator_name}</strong>
          <span className={`elem-badge ${getElementToneClass(member.element)}`}>
            <ElementIcon element={member.element} size={13} />
            <span>{member.element}</span>
          </span>
          <span className="badge-cost">
            Lv.{member.level} · S{member.sequence_node}
          </span>
          {member.role && <span className="badge-sonata">{member.role}</span>}
        </div>
        <span className="recommender-member-share">
          {member.current_dps_share_pct.toFixed(1)}% DPS
        </span>
      </div>

      <div className="recommender-member-gear">
        <span className="recommender-gear-line">
          <span className="kv-label">Arme :</span>{" "}
          <strong>
            {member.assigned_weapon_name} · Lv.{member.assigned_weapon_level} R
            {member.assigned_weapon_rank}
          </strong>
        </span>
        <span className="recommender-gear-line">
          <span className="kv-label">Sonata / Échos :</span>{" "}
          <span>
            {member.assigned_sonata_summary} ({member.assigned_echo_ids.length} Écho
            {member.assigned_echo_ids.length > 1 ? "s" : ""})
          </span>
        </span>
      </div>

      <div className="recommender-member-footer">
        <span className="text-muted">
          Actuel {formatNumber(member.current_dps, 0)} DPS · Pot.{" "}
          {formatNumber(member.potential_dps, 0)} DPS
        </span>
        <span className={hasErDeficit ? "recommender-er-pill--warn" : "recommender-er-pill"}>
          ER {member.effective_er_pct.toFixed(0)}% / {member.required_er_pct.toFixed(0)}%
          {hasErDeficit ? ` (-${member.er_deficit_pct.toFixed(0)}%)` : ""}
        </span>
      </div>
    </div>
  );
}

export function AccountTeamRecommenderSection({
  catalog,
  builds,
  onRecommendAccountTeams = recommendAccountTeams,
  onSaveRecommendedTeam,
  onOpenTeamRoadmap,
  onEquipTeamEchoLoadouts = equipTeamEchoLoadouts,
  onEchoesChanged,
  onRefreshEchoes,
  onNotify,
}: AccountTeamRecommenderSectionProps) {
  const [rotationStyle, setRotationStyle] = useState<RotationStyle>("standard");
  const [gearSharingPolicy, setGearSharingPolicy] =
    useState<GearSharingPolicy>("toa_swap_between_teams");
  const [sortBy, setSortBy] = useState<AccountTeamSortMetric>("current_dps");
  const [maxDisjointTeams, setMaxDisjointTeams] = useState<number | null>(null);
  const [selectedToaFloorId, setSelectedToaFloorId] = useState<string>("");
  const [enemyResistance, setEnemyResistance] = useState<number>(0.1);
  const [requiredElements, setRequiredElements] = useState<Element[]>([]);
  const [excludedElements, setExcludedElements] = useState<Element[]>([]);

  const [recommendations, setRecommendations] = useState<AccountTeamRecommendations | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [savingTeamKey, setSavingTeamKey] = useState<string | null>(null);
  const [savedTeamKeys, setSavedTeamKeys] = useState<Record<string, boolean>>({});
  const [equippingTeamKey, setEquippingTeamKey] = useState<string | null>(null);
  const [equippedTeamKeys, setEquippedTeamKeys] = useState<Record<string, boolean>>({});
  const hasRequestedOnceRef = useRef<boolean>(false);

  const recommendFnRef = useRef(onRecommendAccountTeams);
  recommendFnRef.current = onRecommendAccountTeams;

  const requestSeqRef = useRef(0);

  const resonatorById = useMemo(
    () => new Map((catalog?.resonators ?? []).map((res) => [res.id, res])),
    [catalog?.resonators],
  );
  const toaFloors = catalog?.toa_floors ?? [];

  const activeRequest = useMemo<AccountTeamRecommendationRequest>(
    () => ({
      rotation_style: rotationStyle,
      gear_sharing_policy: gearSharingPolicy,
      sort_by: sortBy,
      top_n: 5,
      max_disjoint_teams: maxDisjointTeams,
      enemy_level: 100,
      enemy_resistance: enemyResistance,
      ...(selectedToaFloorId ? { toa_floor_id: selectedToaFloorId } : {}),
      required_elements: requiredElements,
      excluded_elements: excludedElements,
    }),
    [
      enemyResistance,
      excludedElements,
      gearSharingPolicy,
      maxDisjointTeams,
      requiredElements,
      rotationStyle,
      selectedToaFloorId,
      sortBy,
    ],
  );

  const runAnalysis = useCallback(async (request: AccountTeamRecommendationRequest) => {
    const seq = requestSeqRef.current + 1;
    requestSeqRef.current = seq;
    hasRequestedOnceRef.current = true;
    setIsLoading(true);
    setError(null);

    try {
      const response = await recommendFnRef.current(request);
      if (requestSeqRef.current === seq) {
        setRecommendations(response);
      }
    } catch (err) {
      if (requestSeqRef.current === seq) {
        setError(parseIpcError(err));
      }
    } finally {
      if (requestSeqRef.current === seq) {
        setIsLoading(false);
      }
    }
  }, []);

  const hasBuilds = builds.length > 0;

  useEffect(() => {
    if (!hasBuilds && !hasRequestedOnceRef.current) {
      return;
    }
    void runAnalysis(activeRequest);
  }, [activeRequest, hasBuilds, runAnalysis]);

  const toggleRequiredElement = (element: Element) => {
    setRequiredElements((prev) =>
      prev.includes(element) ? prev.filter((item) => item !== element) : [...prev, element],
    );
    setExcludedElements((prev) => prev.filter((item) => item !== element));
  };

  const toggleExcludedElement = (element: Element) => {
    setExcludedElements((prev) =>
      prev.includes(element) ? prev.filter((item) => item !== element) : [...prev, element],
    );
    setRequiredElements((prev) => prev.filter((item) => item !== element));
  };

  const handleResetAdvancedFilters = () => {
    setRequiredElements([]);
    setExcludedElements([]);
    setEnemyResistance(0.1);
  };

  const handleSaveTeam = async (team: RecommendedTeamSummary) => {
    if (!onSaveRecommendedTeam) {
      return;
    }
    setSavingTeamKey(team.team_key);
    try {
      await onSaveRecommendedTeam(team);
      setSavedTeamKeys((prev) => ({ ...prev, [team.team_key]: true }));
    } catch (err) {
      const parsed = parseIpcError(err);
      setError(parsed);
      onNotify?.({
        tone: "error",
        title: "Impossible de sauvegarder l'équipe",
        detail: parsed.message,
      });
    } finally {
      setSavingTeamKey(null);
    }
  };

  const handleEquipTeamEchoes = async (team: RecommendedTeamSummary) => {
    const assignments: TeamEquipAssignment[] = team.members
      .filter((member) => member.assigned_echo_ids.length > 0)
      .map((member) => ({
        resonator_id: member.resonator_id,
        echo_ids: member.assigned_echo_ids,
      }));
    if (assignments.length === 0) {
      return;
    }

    setEquippingTeamKey(team.team_key);
    setError(null);
    try {
      const equippedCount = await onEquipTeamEchoLoadouts(assignments);
      setEquippedTeamKeys((prev) => ({ ...prev, [team.team_key]: true }));
      if (onRefreshEchoes) {
        await onRefreshEchoes();
      } else if (onEchoesChanged) {
        try {
          const refreshed = await listEchoes();
          onEchoesChanged(refreshed);
        } catch {
          // Non-blocking outside desktop runtime.
        }
      }
      onNotify?.({
        tone: "success",
        title: "Échos de l'équipe équipés",
        detail: `${team.suggested_name} · ${equippedCount} écho(s) verrouillé(s) sur ${assignments.length} membre(s)`,
      });
    } catch (err) {
      const parsed = parseIpcError(err);
      setError(parsed);
      onNotify?.({
        tone: "error",
        title: "Impossible d'équiper les Échos",
        detail: parsed.message,
      });
    } finally {
      setEquippingTeamKey(null);
    }
  };

  const hasAssignedEchoes = (team: RecommendedTeamSummary): boolean =>
    team.members.some((member) => member.assigned_echo_ids.length > 0);

  const activeAdvancedFilterCount =
    requiredElements.length + excludedElements.length + (enemyResistance !== 0.1 ? 1 : 0);

  const hasIncompleteBuildBanner =
    Boolean(recommendations?.best_team) &&
    ((recommendations?.best_team?.potential_upside_pct ?? 0) >= 50 ||
      (recommendations?.warnings.some(isIncompleteBuildWarning) ?? false));

  return (
    <div className="page-stack" data-testid="account-team-recommender-section">
      {/* Barre de paramètres du solveur */}
      <section className="card card-wide" aria-labelledby="recommender-heading">
        <div className="section-header-row">
          <div>
            <h2 id="recommender-heading" className="card-title">
              Recommandations Teams &amp; Solveur Multi-Équipes
            </h2>
            <p className="card-description">
              Analyse automatiquement vos persos, armes et Échos pour trouver la meilleure équipe,
              le Top 5 et le meilleur combo sans concurrence pour ToA / WhiWa.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-primary"
            data-testid="recommender-analyze-btn"
            onClick={() => void runAnalysis(activeRequest)}
            disabled={isLoading}
          >
            {isLoading ? "Analyse en cours..." : "Analyser mon compte"}
          </button>
        </div>

        <div className="recommender-controls-grid" data-testid="recommender-controls">
          {/* Style de rotation */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Style de rotation</legend>
            <div className="recommender-toggle-row">
              <button
                type="button"
                className={`btn btn-sm ${rotationStyle === "standard" ? "btn-primary" : ""}`}
                aria-pressed={rotationStyle === "standard"}
                data-testid="recommender-rotation-standard"
                onClick={() => setRotationStyle("standard")}
              >
                Classique (Standard)
              </button>
              <button
                type="button"
                className={`btn btn-sm ${rotationStyle === "quickswap" ? "btn-primary" : ""}`}
                aria-pressed={rotationStyle === "quickswap"}
                data-testid="recommender-rotation-quickswap"
                onClick={() => setRotationStyle("quickswap")}
              >
                Quickswap
              </button>
            </div>
          </fieldset>

          {/* Partage d'équipement (multi-teams) */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Partage d'équipement (multi-teams)</legend>
            <div className="recommender-toggle-row">
              <button
                type="button"
                className={`btn btn-sm ${
                  gearSharingPolicy === "toa_swap_between_teams" ? "btn-primary" : ""
                }`}
                aria-pressed={gearSharingPolicy === "toa_swap_between_teams"}
                data-testid="recommender-policy-toa"
                onClick={() => setGearSharingPolicy("toa_swap_between_teams")}
              >
                ToA (Swap armes/Échos entre teams)
              </button>
              <button
                type="button"
                className={`btn btn-sm ${
                  gearSharingPolicy === "strict_no_share" ? "btn-primary" : ""
                }`}
                aria-pressed={gearSharingPolicy === "strict_no_share"}
                data-testid="recommender-policy-strict"
                onClick={() => setGearSharingPolicy("strict_no_share")}
              >
                Strict (Zéro partage / prêt WhiWa)
              </button>
            </div>
          </fieldset>

          {/* Classement */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Classement</legend>
            <div className="recommender-toggle-row">
              <button
                type="button"
                className={`btn btn-sm ${sortBy === "current_dps" ? "btn-primary" : ""}`}
                aria-pressed={sortBy === "current_dps"}
                data-testid="recommender-sort-current"
                onClick={() => setSortBy("current_dps")}
              >
                DPS Actuel
              </button>
              <button
                type="button"
                className={`btn btn-sm ${sortBy === "potential_dps" ? "btn-primary" : ""}`}
                aria-pressed={sortBy === "potential_dps"}
                data-testid="recommender-sort-potential"
                onClick={() => setSortBy("potential_dps")}
              >
                DPS Potentiel (Lv.90 / Forte 10)
              </button>
            </div>
          </fieldset>

          {/* Nombre de teams sans concurrence */}
          <div className="field recommender-select-field">
            <label htmlFor="recommender-max-disjoint-select">
              Nombre de teams sans concurrence
            </label>
            <select
              id="recommender-max-disjoint-select"
              data-testid="recommender-max-disjoint-select"
              value={maxDisjointTeams === null ? "" : String(maxDisjointTeams)}
              onChange={(e) => {
                const raw = e.target.value;
                setMaxDisjointTeams(raw === "" ? null : Number(raw));
              }}
            >
              {MAX_DISJOINT_OPTIONS.map((opt) => (
                <option key={opt.value || "auto"} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>

          {/* Simuler sur un étage ToA */}
          <div className="field recommender-select-field">
            <label htmlFor="recommender-toa-floor-select">Simuler sur un étage ToA</label>
            <select
              id="recommender-toa-floor-select"
              data-testid="recommender-toa-floor-select"
              value={selectedToaFloorId}
              onChange={(e) => setSelectedToaFloorId(e.target.value)}
            >
              <option value="">Boss standard (Lv.100 · 10% RES)</option>
              {toaFloors.map((floor) => (
                <option key={floor.id} value={floor.id}>
                  {floor.tower} F{floor.floor} — {floor.boss_name} (Lv.{floor.enemy_level})
                </option>
              ))}
            </select>
          </div>
        </div>

        {/* Filtres avancés repliables */}
        <details className="expert-drawer field-spaced" data-testid="recommender-advanced-filters">
          <summary className="expert-drawer-summary">
            <span className="expert-drawer-title">
              Filtres avancés (éléments &amp; résistance ennemie)
            </span>
            {activeAdvancedFilterCount > 0 && (
              <span className="badge-sonata">{activeAdvancedFilterCount} actif(s)</span>
            )}
          </summary>

          <div className="expert-drawer-body recommender-advanced-body">
            <div className="recommender-filter-row">
              <div className="recommender-filter-block">
                <span className="kv-label">Éléments à favoriser</span>
                <div className="recommender-element-pills">
                  {ALL_ELEMENTS.map((elem) => {
                    const active = requiredElements.includes(elem);
                    return (
                      <button
                        key={`req-${elem}`}
                        type="button"
                        className={`btn btn-sm ${active ? "btn-primary" : ""}`}
                        aria-pressed={active}
                        data-testid={`recommender-req-elem-${elem}`}
                        onClick={() => toggleRequiredElement(elem)}
                      >
                        {elem}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="recommender-filter-block">
                <span className="kv-label">Éléments à exclure</span>
                <div className="recommender-element-pills">
                  {ALL_ELEMENTS.map((elem) => {
                    const active = excludedElements.includes(elem);
                    return (
                      <button
                        key={`excl-${elem}`}
                        type="button"
                        className={`btn btn-sm ${active ? "btn-danger" : ""}`}
                        aria-pressed={active}
                        data-testid={`recommender-excl-elem-${elem}`}
                        onClick={() => toggleExcludedElement(elem)}
                      >
                        {elem}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="field recommender-res-field">
                <label htmlFor="recommender-enemy-resistance">Résistance ennemie</label>
                <select
                  id="recommender-enemy-resistance"
                  data-testid="recommender-enemy-resistance"
                  value={String(enemyResistance)}
                  onChange={(e) => setEnemyResistance(Number(e.target.value))}
                >
                  {ENEMY_RESISTANCE_OPTIONS.map((opt) => (
                    <option key={opt.value} value={String(opt.value)}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {activeAdvancedFilterCount > 0 && (
              <div className="recommender-filter-actions">
                <button type="button" className="btn btn-sm" onClick={handleResetAdvancedFilters}>
                  Réinitialiser les filtres
                </button>
              </div>
            )}
          </div>
        </details>

        {/* Compteurs & Avertissements */}
        {recommendations && (
          <div className="recommender-counters-bar" data-testid="recommender-counters">
            <span>
              <strong>{recommendations.owned_resonator_count}</strong> persos ·{" "}
              <strong>{recommendations.owned_weapon_count}</strong> armes ·{" "}
              <strong>{recommendations.owned_echo_count}</strong> Échos ·{" "}
              <strong>{recommendations.evaluated_candidates}</strong> combinaisons évaluées
            </span>
            {recommendations.active_toa_floor_name && (
              <span className="badge-zero-touch" data-testid="recommender-active-toa-floor-badge">
                Étage ToA simulé : {recommendations.active_toa_floor_name}
              </span>
            )}
          </div>
        )}

        {recommendations && recommendations.warnings.length > 0 && (
          <output className="recommender-warnings-box" data-testid="recommender-warnings">
            {recommendations.warnings.map((warning) => (
              <div key={warning} className="recommender-warning-line">
                ⚠ {warning}
              </div>
            ))}
          </output>
        )}

        {error && (
          <div className="error-banner field-spaced" role="alert" data-testid="recommender-error">
            <span className="error-code">{error.code}</span>
            <span>{error.message}</span>
          </div>
        )}
      </section>

      {/* Empty state if no builds yet and no recommendation loaded */}
      {!recommendations && !isLoading && !error && (
        <section className="card card-wide">
          <div className="empty-state-card" data-testid="recommender-empty-state">
            <h3 className="empty-state-title">Aucun résonateur enregistré sur votre compte</h3>
            <p className="empty-state-subtitle">
              Ajoutez au moins 3 personnages dans l'onglet « Mes Persos &amp; Scan » (ou lancez
              l'analyse manuellement) pour découvrir vos meilleures équipes et combos sans
              concurrence.
            </p>
          </div>
        </section>
      )}

      {/* Carte mise en avant — Meilleure Team du Compte */}
      {recommendations?.best_team && (
        <section
          className="card card-wide recommender-best-card"
          aria-labelledby="recommender-best-heading"
          data-testid="recommender-best-team"
        >
          <div className="section-header-row">
            <div>
              <div className="badge-row">
                <span className="badge-zero-touch">#1 Meilleure Team du Compte</span>
                <span className="badge-cost" data-testid="best-team-rotation-badge">
                  {formatRotationBadge(recommendations.best_team)}
                </span>
                {recommendations.best_team.elements.map((elem) => (
                  <span key={elem} className={`elem-badge ${getElementToneClass(elem)}`}>
                    <ElementIcon element={elem} size={13} />
                    <span>{elem}</span>
                  </span>
                ))}
              </div>
              <h3 id="recommender-best-heading" className="recommender-best-title">
                {recommendations.best_team.suggested_name}
              </h3>
            </div>

            <div className="recommender-card-btn-group">
              <button
                type="button"
                className="btn btn-sm"
                data-testid="equip-best-team-btn"
                disabled={
                  !hasAssignedEchoes(recommendations.best_team) ||
                  equippingTeamKey === recommendations.best_team.team_key
                }
                onClick={() =>
                  recommendations.best_team && void handleEquipTeamEchoes(recommendations.best_team)
                }
              >
                {equippingTeamKey === recommendations.best_team.team_key
                  ? "Équipement..."
                  : equippedTeamKeys[recommendations.best_team.team_key]
                    ? "Échos équipés ✓"
                    : "Équiper ces Échos"}
              </button>

              {onOpenTeamRoadmap && (
                <button
                  type="button"
                  className="btn btn-sm"
                  data-testid="roadmap-focus-best-team-btn"
                  onClick={() =>
                    recommendations.best_team &&
                    onOpenTeamRoadmap(
                      recommendations.best_team.members.map((m) => m.resonator_id),
                      recommendations.best_team.suggested_name,
                    )
                  }
                >
                  Roadmap Focus →
                </button>
              )}

              {onSaveRecommendedTeam && (
                <button
                  type="button"
                  className="btn btn-primary"
                  data-testid="save-best-team-btn"
                  disabled={savingTeamKey === recommendations.best_team.team_key}
                  onClick={() =>
                    recommendations.best_team && void handleSaveTeam(recommendations.best_team)
                  }
                >
                  {savingTeamKey === recommendations.best_team.team_key
                    ? "Sauvegarde..."
                    : savedTeamKeys[recommendations.best_team.team_key]
                      ? "Team sauvegardée ✓"
                      : "Sauvegarder cette team"}
                </button>
              )}
            </div>
          </div>

          <div className="recommender-dps-strip">
            <div className="recommender-dps-box" data-testid="best-team-current-dps">
              <span className="kv-label">DPS Actuel</span>
              <strong>{formatNumber(recommendations.best_team.current_dps, 0)} DPS</strong>
            </div>
            <div className="recommender-dps-box" data-testid="best-team-potential-dps">
              <span className="kv-label">DPS Potentiel (Lv.90 / Forte 10)</span>
              <div className="recommender-dps-value-row">
                <strong>{formatNumber(recommendations.best_team.potential_dps, 0)} DPS</strong>
                <span className="waveplate-metric-pill waveplate-metric-pill--gain">
                  {formatUpsideBadge(recommendations.best_team.potential_upside_pct)}
                </span>
              </div>
            </div>
            {recommendations.best_team.negative_status_damage > 0 && (
              <div className="recommender-dps-box">
                <span className="kv-label">Dégâts Statuts Négatifs</span>
                <strong>
                  {formatNumber(recommendations.best_team.negative_status_damage, 0)} DMG
                </strong>
              </div>
            )}
          </div>

          {hasIncompleteBuildBanner && (
            <div
              className="recommender-incomplete-callout"
              role="note"
              data-testid="best-team-incomplete-build-callout"
            >
              <div className="recommender-incomplete-callout-text">
                <strong>
                  ⚠ Écart élevé entre DPS Actuel et DPS Potentiel (+
                  {recommendations.best_team.potential_upside_pct.toFixed(1)}%)
                </strong>
                <span>
                  Le DPS Actuel reflète vos builds en l'état (aptitudes Forte Lv.1 non scannées,
                  niveaux ou Échos incomplets). Comparez le potentiel réel de vos équipes en triant
                  par DPS Potentiel (Lv.90 / Forte 10).
                </span>
              </div>
              {sortBy !== "potential_dps" ? (
                <button
                  type="button"
                  className="btn btn-sm recommender-incomplete-cta"
                  data-testid="switch-to-potential-dps-btn"
                  onClick={() => setSortBy("potential_dps")}
                >
                  Basculer sur DPS Potentiel
                </button>
              ) : (
                <span className="badge-zero-touch" data-testid="potential-dps-active-pill">
                  DPS Potentiel actif ✓
                </span>
              )}
            </div>
          )}

          {recommendations.best_team.synergy_reasons.length > 0 && (
            <div className="badge-row field-spaced" data-testid="best-team-synergies">
              {recommendations.best_team.synergy_reasons.map((reason) => (
                <span key={reason} className="recommender-synergy-badge">
                  ✦ {reason}
                </span>
              ))}
            </div>
          )}

          {recommendations.best_team.er_warnings.length > 0 && (
            <div className="recommender-er-warnings" data-testid="best-team-er-warnings">
              {recommendations.best_team.er_warnings.map((warning) => (
                <span key={warning} className="recommender-er-pill--warn">
                  ⚠ {warning}
                </span>
              ))}
            </div>
          )}

          <div className="recommender-members-grid field-spaced">
            {recommendations.best_team.members.map((member) => (
              <MemberAssignmentRow
                key={member.resonator_id}
                member={member}
                rarity={resonatorById.get(member.resonator_id)?.rarity}
              />
            ))}
          </div>
        </section>
      )}

      {/* Section — Top 5 Meilleures Teams */}
      {recommendations && recommendations.top_teams.length > 0 && (
        <section
          className="card card-wide"
          aria-labelledby="recommender-top5-heading"
          data-testid="recommender-top-teams"
        >
          <div className="section-header-row">
            <div>
              <h3 id="recommender-top5-heading" className="card-title">
                Top {recommendations.top_teams.length} Meilleures Teams
              </h3>
              <p className="card-description">
                Classées par{" "}
                {recommendations.sort_by === "potential_dps"
                  ? "DPS Potentiel (Lv.90 / Forte 10)"
                  : "DPS Actuel"}
                , avec réattribution optimale de vos armes et Échos sans conflit interne.
              </p>
            </div>
          </div>

          <div className="recommender-top-list">
            {recommendations.top_teams.map((team, index) => (
              <article
                key={team.team_key}
                className="recommender-team-card"
                data-testid={`recommender-top-team-${index + 1}`}
              >
                <div className="recommender-team-header">
                  <div className="recommender-team-title-group">
                    <span className="recommender-rank-badge">#{index + 1}</span>
                    <h4 className="echo-card-title">{team.suggested_name}</h4>
                    <span className="badge-cost">{formatRotationBadge(team)}</span>
                    {team.elements.map((elem) => (
                      <span key={elem} className={`elem-badge ${getElementToneClass(elem)}`}>
                        <ElementIcon element={elem} size={13} />
                        <span>{elem}</span>
                      </span>
                    ))}
                  </div>

                  <div className="recommender-team-actions">
                    <div className="recommender-inline-dps">
                      <span>
                        Actuel <strong>{formatNumber(team.current_dps, 0)} DPS</strong>
                      </span>
                      <span className="text-muted">·</span>
                      <span>
                        Pot. <strong>{formatNumber(team.potential_dps, 0)} DPS</strong>{" "}
                        <span className="recommender-upside-inline">
                          ({formatUpsideBadge(team.potential_upside_pct)})
                        </span>
                      </span>
                    </div>

                    <div className="recommender-card-btn-group">
                      <button
                        type="button"
                        className="btn btn-sm"
                        data-testid={`equip-top-team-${index + 1}`}
                        disabled={!hasAssignedEchoes(team) || equippingTeamKey === team.team_key}
                        onClick={() => void handleEquipTeamEchoes(team)}
                      >
                        {equippingTeamKey === team.team_key
                          ? "..."
                          : equippedTeamKeys[team.team_key]
                            ? "Échos équipés ✓"
                            : "Équiper ces Échos"}
                      </button>

                      {onOpenTeamRoadmap && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          data-testid={`roadmap-focus-top-team-${index + 1}`}
                          onClick={() =>
                            onOpenTeamRoadmap(
                              team.members.map((m) => m.resonator_id),
                              team.suggested_name,
                            )
                          }
                        >
                          Roadmap Focus →
                        </button>
                      )}

                      {onSaveRecommendedTeam && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          data-testid={`save-top-team-${index + 1}`}
                          disabled={savingTeamKey === team.team_key}
                          onClick={() => void handleSaveTeam(team)}
                        >
                          {savingTeamKey === team.team_key
                            ? "..."
                            : savedTeamKeys[team.team_key]
                              ? "Sauvegardée ✓"
                              : "Sauvegarder"}
                        </button>
                      )}
                    </div>
                  </div>
                </div>

                {team.synergy_reasons.length > 0 && (
                  <div className="badge-row">
                    {team.synergy_reasons.map((reason) => (
                      <span key={reason} className="recommender-synergy-badge">
                        ✦ {reason}
                      </span>
                    ))}
                  </div>
                )}

                {team.er_warnings.length > 0 && (
                  <div className="recommender-er-warnings">
                    {team.er_warnings.map((warning) => (
                      <span key={warning} className="recommender-er-pill--warn">
                        ⚠ {warning}
                      </span>
                    ))}
                  </div>
                )}

                <div className="recommender-members-grid recommender-members-grid--compact">
                  {team.members.map((member) => (
                    <MemberAssignmentRow
                      key={member.resonator_id}
                      member={member}
                      rarity={resonatorById.get(member.resonator_id)?.rarity}
                      compact
                    />
                  ))}
                </div>
              </article>
            ))}
          </div>
        </section>
      )}

      {/* Section — Meilleur Combo Sans Concurrence */}
      {recommendations && (
        <section
          className="card card-wide"
          aria-labelledby="recommender-disjoint-heading"
          data-testid="recommender-disjoint-section"
        >
          <div className="section-header-row">
            <div>
              <h3 id="recommender-disjoint-heading" className="card-title">
                Meilleur Combo Sans Concurrence ({recommendations.disjoint_teams.length} équipe
                {recommendations.disjoint_teams.length > 1 ? "s" : ""})
              </h3>
              <p className="card-description">
                Équipes simultanément jouables sans aucun chevauchement de personnages.
              </p>
            </div>

            <span className="badge-sonata" data-testid="recommender-sharing-policy-badge">
              {recommendations.gear_sharing_policy === "strict_no_share"
                ? "Zéro partage persos + armes + Échos"
                : "Persos disjoints · Armes/Échos swappables"}
            </span>
          </div>

          {recommendations.disjoint_teams.length === 0 ? (
            <p className="empty-state">
              Aucune combinaison sans concurrence disponible avec les filtres ou le roster actuels.
            </p>
          ) : (
            <>
              <div className="recommender-dps-strip" data-testid="recommender-disjoint-totals">
                <div className="recommender-dps-box">
                  <span className="kv-label">Total DPS combiné (Actuel)</span>
                  <strong>{formatNumber(recommendations.disjoint_total_current_dps, 0)} DPS</strong>
                </div>
                <div className="recommender-dps-box">
                  <span className="kv-label">Total DPS combiné (Potentiel)</span>
                  <strong>
                    {formatNumber(recommendations.disjoint_total_potential_dps, 0)} DPS
                  </strong>
                </div>
              </div>

              <div className="recommender-disjoint-grid field-spaced">
                {recommendations.disjoint_teams.map((team, idx) => (
                  <article
                    key={team.team_key}
                    className="recommender-team-card recommender-disjoint-card"
                    data-testid={`recommender-disjoint-team-${idx + 1}`}
                  >
                    <div className="recommender-team-header">
                      <div className="recommender-team-title-group">
                        <span className="recommender-rank-badge">Équipe {idx + 1}</span>
                        <h4 className="echo-card-title">{team.suggested_name}</h4>
                      </div>
                      <div className="recommender-card-btn-group">
                        <button
                          type="button"
                          className="btn btn-sm"
                          data-testid={`equip-disjoint-team-${idx + 1}`}
                          disabled={!hasAssignedEchoes(team) || equippingTeamKey === team.team_key}
                          onClick={() => void handleEquipTeamEchoes(team)}
                        >
                          {equippingTeamKey === team.team_key
                            ? "..."
                            : equippedTeamKeys[team.team_key]
                              ? "Échos équipés ✓"
                              : "Équiper ces Échos"}
                        </button>

                        {onOpenTeamRoadmap && (
                          <button
                            type="button"
                            className="btn btn-sm"
                            data-testid={`roadmap-focus-disjoint-team-${idx + 1}`}
                            onClick={() =>
                              onOpenTeamRoadmap(
                                team.members.map((m) => m.resonator_id),
                                team.suggested_name,
                              )
                            }
                          >
                            Roadmap Focus →
                          </button>
                        )}

                        {onSaveRecommendedTeam && (
                          <button
                            type="button"
                            className="btn btn-sm"
                            data-testid={`save-disjoint-team-${idx + 1}`}
                            disabled={savingTeamKey === team.team_key}
                            onClick={() => void handleSaveTeam(team)}
                          >
                            {savingTeamKey === team.team_key
                              ? "..."
                              : savedTeamKeys[team.team_key]
                                ? "Sauvegardée ✓"
                                : "Sauvegarder"}
                          </button>
                        )}
                      </div>
                    </div>

                    <div className="badge-row">
                      <span className="badge-cost">{formatRotationBadge(team)}</span>
                      {team.elements.map((elem) => (
                        <span key={elem} className={`elem-badge ${getElementToneClass(elem)}`}>
                          {elem}
                        </span>
                      ))}
                    </div>

                    <div className="recommender-inline-dps">
                      <span>
                        Actuel <strong>{formatNumber(team.current_dps, 0)} DPS</strong>
                      </span>
                      <span className="text-muted">·</span>
                      <span>
                        Pot. <strong>{formatNumber(team.potential_dps, 0)} DPS</strong>
                      </span>
                    </div>

                    {team.synergy_reasons.length > 0 && (
                      <div className="badge-row">
                        {team.synergy_reasons.map((reason) => (
                          <span key={reason} className="recommender-synergy-badge">
                            ✦ {reason}
                          </span>
                        ))}
                      </div>
                    )}

                    {team.er_warnings.length > 0 && (
                      <div className="recommender-er-warnings">
                        {team.er_warnings.map((warning) => (
                          <span key={warning} className="recommender-er-pill--warn">
                            ⚠ {warning}
                          </span>
                        ))}
                      </div>
                    )}

                    <div className="recommender-disjoint-members">
                      {team.members.map((member) => (
                        <MemberAssignmentRow
                          key={member.resonator_id}
                          member={member}
                          rarity={resonatorById.get(member.resonator_id)?.rarity}
                          compact
                        />
                      ))}
                    </div>
                  </article>
                ))}
              </div>
            </>
          )}

          {/* Persos possédés restants (étages 1–3 ToA) */}
          <div
            className="recommender-unused-box field-spaced"
            data-testid="recommender-unused-resonators"
          >
            <div className="recommender-unused-header">
              <strong>
                Résonateurs possédés disponibles (
                {recommendations.unused_owned_resonator_ids.length})
              </strong>
              <span className="text-muted">
                Utiles en duo/solo pour économiser la Vigor sur les étages 1–3 ToA.
              </span>
            </div>
            {recommendations.unused_owned_resonator_ids.length === 0 ? (
              <span className="text-muted">
                Tous vos résonateurs enregistrés sont utilisés dans ce combo.
              </span>
            ) : (
              <div className="badge-row">
                {recommendations.unused_owned_resonator_ids.map((id) => {
                  const res = resonatorById.get(id);
                  return (
                    <span
                      key={id}
                      className={`elem-badge ${getElementToneClass(res?.element ?? null)}`.trim()}
                    >
                      {res ? `${res.name} · ${res.element}` : id}
                    </span>
                  );
                })}
              </div>
            )}
          </div>
        </section>
      )}
    </div>
  );
}
