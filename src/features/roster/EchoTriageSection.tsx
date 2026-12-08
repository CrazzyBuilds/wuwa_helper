import { useEffect, useMemo, useRef, useState } from "react";
import {
  type Echo,
  type EchoTriageItem,
  type EchoTriageSummary,
  type EchoTriageVerdict,
  type IpcError,
  parseIpcError,
} from "../../shared/ipc";
import { formatEchoCost, formatMainStat, indexEchoesById } from "../../shared/wuwaHelpers";

type TriageFilter = "ALL" | EchoTriageVerdict;

const VERDICT_META: Record<
  EchoTriageVerdict,
  { label: string; shortLabel: string; badgeClass: string }
> = {
  Keep: {
    label: "À garder (Keep)",
    shortLabel: "Keep",
    badgeClass: "triage-badge triage-badge--keep",
  },
  UpgradeCandidate: {
    label: "À tester (+25)",
    shortLabel: "À tester (+25)",
    badgeClass: "triage-badge triage-badge--upgrade",
  },
  Situational: {
    label: "Situationnel",
    shortLabel: "Situationnel",
    badgeClass: "triage-badge triage-badge--situational",
  },
  Discard: {
    label: "Recyclable / Data Merge",
    shortLabel: "Data Merge",
    badgeClass: "triage-badge triage-badge--discard",
  },
};

export interface EchoTriageSectionProps {
  echoes: ReadonlyArray<Echo>;
  resonatorCount?: number;
  defaultExpanded?: boolean;
  onTriageEchoInventory: () => Promise<EchoTriageSummary>;
  onDeleteEcho: (id: string) => Promise<boolean>;
  onRefreshEchoes: () => Promise<void>;
  onStatusMessage?: (message: string) => void;
}

export function EchoTriageSection({
  echoes,
  resonatorCount,
  defaultExpanded = true,
  onTriageEchoInventory,
  onDeleteEcho,
  onRefreshEchoes,
  onStatusMessage,
}: EchoTriageSectionProps) {
  const [isExpanded, setIsExpanded] = useState(defaultExpanded);
  const [isAnalyzing, setIsAnalyzing] = useState(false);
  const [summary, setSummary] = useState<EchoTriageSummary | null>(null);
  const [triageError, setTriageError] = useState<IpcError | null>(null);
  const [activeFilter, setActiveFilter] = useState<TriageFilter>("ALL");
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const prevEchoesLengthRef = useRef<number>(echoes.length);
  const isInternalDeleteRefreshRef = useRef<boolean>(false);

  useEffect(() => {
    if (prevEchoesLengthRef.current !== echoes.length) {
      prevEchoesLengthRef.current = echoes.length;
      if (!isInternalDeleteRefreshRef.current) {
        setSummary(null);
        setConfirmDeleteId(null);
      }
    }
  }, [echoes.length]);

  const echoById = useMemo(() => indexEchoesById(echoes), [echoes]);

  const runTriage = async () => {
    setIsExpanded(true);
    setTriageError(null);
    setIsAnalyzing(true);
    try {
      const result = await onTriageEchoInventory();
      setSummary(result);
    } catch (err) {
      setTriageError(parseIpcError(err));
    } finally {
      setIsAnalyzing(false);
    }
  };

  const handleQuickDelete = async (item: EchoTriageItem) => {
    setDeletingId(item.echo_id);
    setTriageError(null);
    isInternalDeleteRefreshRef.current = true;
    try {
      const deleted = await onDeleteEcho(item.echo_id);
      if (deleted) {
        onStatusMessage?.(`Écho « ${item.echo_name} » supprimé (Data Merge).`);
      }
      await onRefreshEchoes();
      const updatedSummary = await onTriageEchoInventory();
      setSummary(updatedSummary);
    } catch (err) {
      setTriageError(parseIpcError(err));
    } finally {
      isInternalDeleteRefreshRef.current = false;
      setDeletingId(null);
      setConfirmDeleteId(null);
    }
  };

  const filteredItems = useMemo(() => {
    if (!summary) {
      return [];
    }
    if (activeFilter === "ALL") {
      return summary.items;
    }
    return summary.items.filter((item) => item.verdict === activeFilter);
  }, [activeFilter, summary]);

  const filterPills: ReadonlyArray<{
    key: TriageFilter;
    label: string;
    count: number;
    toneClass: string;
  }> = summary
    ? [
        {
          key: "ALL",
          label: "Tous",
          count: summary.total_evaluated,
          toneClass: "triage-pill--all",
        },
        {
          key: "Keep",
          label: "À garder (Keep)",
          count: summary.keep_count,
          toneClass: "triage-pill--keep",
        },
        {
          key: "UpgradeCandidate",
          label: "À tester (+25)",
          count: summary.upgrade_count,
          toneClass: "triage-pill--upgrade",
        },
        {
          key: "Situational",
          label: "Situationnel",
          count: summary.situational_count,
          toneClass: "triage-pill--situational",
        },
        {
          key: "Discard",
          label: "Recyclable / Data Merge",
          count: summary.discard_count,
          toneClass: "triage-pill--discard",
        },
      ]
    : [];

  return (
    <section
      className="card card-wide"
      aria-labelledby="echo-triage-heading"
      data-testid="echo-triage-section"
    >
      <div className="section-header-row">
        <div>
          <h2 id="echo-triage-heading" className="card-title">
            Triage Intelligent &amp; Compatibilité Résonateurs (Data Merge)
          </h2>
          <p className="card-description">
            Évalue la cohérence Stat principale / Set Sonata et la qualité de chaque Écho face aux{" "}
            {resonatorCount && resonatorCount > 0 ? `${resonatorCount} Résonateurs` : "Résonateurs"}{" "}
            du catalogue pour identifier les pièces à garder, tester ou recycler au Data Merge.
          </p>
        </div>

        <div className="action-group">
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void runTriage()}
            disabled={isAnalyzing}
            data-testid="triage-analyze-btn"
          >
            {isAnalyzing ? "Analyse en cours..." : "Analyser mon inventaire"}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            aria-expanded={isExpanded}
            aria-controls="echo-triage-panel-body"
            onClick={() => setIsExpanded((prev) => !prev)}
            data-testid="triage-toggle-btn"
          >
            {isExpanded ? "Masquer" : "Déplier"}
          </button>
        </div>
      </div>

      {isExpanded && (
        <div id="echo-triage-panel-body" className="triage-panel-body">
          {triageError && (
            <div className="error-banner" role="alert" data-testid="triage-error">
              <span className="error-code">{triageError.code}</span>
              <span>{triageError.message}</span>
            </div>
          )}

          {!summary ? (
            <p className="empty-state" data-testid="triage-empty-prompt">
              Cliquez sur « Analyser mon inventaire » pour évaluer vos {echoes.length} Écho(s) et
              afficher les meilleurs Résonateurs compatibles.
            </p>
          ) : summary.total_evaluated === 0 ? (
            <p className="empty-state" data-testid="triage-no-echoes">
              Aucun Écho dans l'inventaire à analyser pour le moment.
            </p>
          ) : (
            <>
              <fieldset
                className="triage-filter-pills"
                aria-label="Filtrer par verdict de triage"
                data-testid="triage-filter-pills"
              >
                {filterPills.map((pill) => {
                  const isActive = activeFilter === pill.key;
                  return (
                    <button
                      key={pill.key}
                      type="button"
                      className={`triage-filter-pill ${pill.toneClass} ${isActive ? "triage-filter-pill--active" : ""}`}
                      aria-pressed={isActive}
                      onClick={() => setActiveFilter(pill.key)}
                      data-testid={`triage-pill-${pill.key}`}
                    >
                      <span>{pill.label}</span>
                      <strong className="triage-pill-count">{pill.count}</strong>
                    </button>
                  );
                })}
              </fieldset>

              {filteredItems.length === 0 ? (
                <p className="empty-state" data-testid="triage-filter-empty">
                  Aucun Écho dans cette catégorie de triage.
                </p>
              ) : (
                <div className="triage-grid" data-testid="triage-items-list">
                  {filteredItems.map((item) => {
                    const meta = VERDICT_META[item.verdict];
                    const fullEcho = echoById.get(item.echo_id);
                    const scoreRounded = Math.round(item.quality_score);

                    return (
                      <article
                        key={item.echo_id}
                        className={`triage-card triage-card--${item.verdict.toLowerCase()}`}
                        data-testid={`triage-card-${item.echo_id}`}
                      >
                        <div className="triage-card-header">
                          <div className="triage-card-title-block">
                            <h3 className="echo-card-title">{item.echo_name}</h3>
                            {fullEcho && (
                              <span className="triage-echo-meta">
                                {formatEchoCost(fullEcho.cost)} · {fullEcho.sonata_set} ·{" "}
                                {formatMainStat(fullEcho.main_stat_kind, fullEcho.main_stat_value)}
                              </span>
                            )}
                          </div>

                          <div className="triage-card-badges">
                            <span className={meta.badgeClass}>{meta.label}</span>
                            <span
                              className="triage-score-pill"
                              data-testid={`triage-score-${item.echo_id}`}
                            >
                              {scoreRounded}/100
                            </span>
                          </div>
                        </div>

                        <div className="badge-row">
                          {item.has_double_crit && (
                            <span className="badge-zero-touch">Double Crit</span>
                          )}
                          {!item.main_stat_matches_sonata && (
                            <span className="triage-mismatch-tag">Stat / Set incohérent</span>
                          )}
                        </div>

                        <p className="triage-reason">{item.reason}</p>

                        <div className="triage-fits-row">
                          <span className="triage-fits-label">Top Résonateurs compatibles :</span>
                          {item.top_fits.length === 0 ? (
                            <span className="text-muted">Aucun Résonateur compatible</span>
                          ) : (
                            <div className="triage-fit-pills">
                              {item.top_fits.map((fit) => (
                                <span
                                  key={`${item.echo_id}-${fit.resonator_id}`}
                                  className="triage-fit-pill"
                                  title={fit.reason}
                                >
                                  {fit.resonator_name} {Math.round(fit.fit_score)}%
                                </span>
                              ))}
                            </div>
                          )}
                        </div>

                        {item.verdict === "Discard" && (
                          <div className="triage-card-footer">
                            {confirmDeleteId === item.echo_id ? (
                              <div
                                className="echo-delete-confirm"
                                data-testid={`triage-confirm-delete-${item.echo_id}`}
                              >
                                <button
                                  type="button"
                                  className="btn btn-danger btn-sm"
                                  aria-label={`Confirmer la suppression de ${item.echo_name} (Data Merge)`}
                                  onClick={() => void handleQuickDelete(item)}
                                  disabled={deletingId === item.echo_id}
                                  data-testid={`triage-confirm-delete-btn-${item.echo_id}`}
                                >
                                  {deletingId === item.echo_id ? "Suppression..." : "Confirmer"}
                                </button>
                                <button
                                  type="button"
                                  className="btn btn-sm"
                                  aria-label={`Annuler la suppression de ${item.echo_name}`}
                                  onClick={() => setConfirmDeleteId(null)}
                                  disabled={deletingId === item.echo_id}
                                  data-testid={`triage-cancel-delete-btn-${item.echo_id}`}
                                >
                                  Annuler
                                </button>
                              </div>
                            ) : (
                              <button
                                type="button"
                                className="btn btn-danger btn-sm"
                                aria-label={`Supprimer ${item.echo_name} (Data Merge)`}
                                onClick={() => setConfirmDeleteId(item.echo_id)}
                                disabled={deletingId === item.echo_id}
                                data-testid={`triage-delete-${item.echo_id}`}
                              >
                                Supprimer
                              </button>
                            )}
                          </div>
                        )}
                      </article>
                    );
                  })}
                </div>
              )}
            </>
          )}
        </div>
      )}
    </section>
  );
}
