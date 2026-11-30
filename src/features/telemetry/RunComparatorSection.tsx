import { useEffect, useState } from "react";
import {
  type CombatRunRecord,
  type DiagnosticVerdict,
  type IpcError,
  type RunDiagnosticReport,
  parseIpcError,
} from "../../shared/ipc";
import { formatNumber, formatSignedPercent } from "../../shared/wuwaHelpers";
import { formatRunTimestamp, formatSignedNumber, getDeltaToneClass } from "./TelemetryCharts";

export const VERDICT_META: Record<
  DiagnosticVerdict,
  { badge: string; bannerClass: string; pillClass: string }
> = {
  Cleared: {
    badge: "Clear 3★ validé ✅",
    bannerClass: "telemetry-verdict--cleared",
    pillClass: "telemetry-verdict-pill--cleared",
  },
  SkillIssueClearable: {
    badge: "Clearable sans changer de build 🎯",
    bannerClass: "telemetry-verdict--skill",
    pillClass: "telemetry-verdict-pill--skill",
  },
  BuildGap: {
    badge: "Build / Team Gap ⚠️",
    bannerClass: "telemetry-verdict--build",
    pillClass: "telemetry-verdict-pill--build",
  },
  InsufficientData: {
    badge: "Données insuffisantes",
    bannerClass: "telemetry-verdict--insufficient",
    pillClass: "telemetry-verdict-pill--insufficient",
  },
};

interface RunComparisonState {
  runAId: string;
  runBId: string;
  reportA: RunDiagnosticReport;
  reportB: RunDiagnosticReport;
}

function formatRunOptionLabel(run: CombatRunRecord): string {
  const floorLabel = run.floor_id ?? run.mode;
  return `${formatRunTimestamp(run.created_at)} · ${floorLabel} · ${formatNumber(run.observed_dps, 0)} DPS`;
}

export interface RunComparatorSectionProps {
  combatRuns: ReadonlyArray<CombatRunRecord>;
  loadRunReport: (id: string) => Promise<RunDiagnosticReport>;
}

export function RunComparatorSection({ combatRuns, loadRunReport }: RunComparatorSectionProps) {
  const [compareRunAId, setCompareRunAId] = useState<string>(() => combatRuns[1]?.id ?? "");
  const [compareRunBId, setCompareRunBId] = useState<string>(() => combatRuns[0]?.id ?? "");
  const [isComparingRuns, setIsComparingRuns] = useState(false);
  const [compareError, setCompareError] = useState<IpcError | null>(null);
  const [comparison, setComparison] = useState<RunComparisonState | null>(null);

  useEffect(() => {
    if (combatRuns.length < 2) {
      setCompareRunAId("");
      setCompareRunBId("");
      setComparison(null);
      return;
    }
    const availableIds = new Set(combatRuns.map((run) => run.id));
    setCompareRunAId((prev) => (prev && availableIds.has(prev) ? prev : combatRuns[1].id));
    setCompareRunBId((prev) => (prev && availableIds.has(prev) ? prev : combatRuns[0].id));
    setComparison((prev) =>
      prev && (!availableIds.has(prev.runAId) || !availableIds.has(prev.runBId)) ? null : prev,
    );
  }, [combatRuns]);

  if (combatRuns.length < 2) {
    return null;
  }

  const handleCompareRuns = async () => {
    setCompareError(null);
    if (!compareRunAId || !compareRunBId) {
      setCompareError({
        code: "INVALID_INPUT",
        message: "Sélectionnez deux runs à comparer.",
      });
      return;
    }
    if (compareRunAId === compareRunBId) {
      setCompareError({
        code: "INVALID_INPUT",
        message: "Sélectionnez deux runs distincts pour comparer Essai A et Essai B.",
      });
      return;
    }

    setIsComparingRuns(true);
    try {
      const [reportA, reportB] = await Promise.all([
        loadRunReport(compareRunAId),
        loadRunReport(compareRunBId),
      ]);
      setComparison({
        runAId: compareRunAId,
        runBId: compareRunBId,
        reportA,
        reportB,
      });
    } catch (err) {
      setCompareError(parseIpcError(err));
    } finally {
      setIsComparingRuns(false);
    }
  };

  return (
    <section
      className="card card-wide"
      aria-labelledby="run-comparator-heading"
      data-testid="run-comparator-panel"
    >
      <div className="section-header-row">
        <div>
          <h2 id="run-comparator-heading" className="card-title">
            Comparer 2 Runs (Essai A vs Essai B)
          </h2>
          <p className="card-description">
            Mesurez instantanément vos gains de DPS, de vitesse de rotation, de downtime et de
            verdict entre deux essais sauvegardés.
          </p>
        </div>
      </div>

      <div className="compare-controls-grid field-spaced">
        <div className="field">
          <label htmlFor="compare-run-a">Run A (Référence)</label>
          <select
            id="compare-run-a"
            value={compareRunAId}
            onChange={(e) => setCompareRunAId(e.target.value)}
          >
            {combatRuns.map((run) => (
              <option key={`a-${run.id}`} value={run.id}>
                {formatRunOptionLabel(run)}
              </option>
            ))}
          </select>
        </div>

        <div className="field">
          <label htmlFor="compare-run-b">Run B (Comparé)</label>
          <select
            id="compare-run-b"
            value={compareRunBId}
            onChange={(e) => setCompareRunBId(e.target.value)}
          >
            {combatRuns.map((run) => (
              <option key={`b-${run.id}`} value={run.id}>
                {formatRunOptionLabel(run)}
              </option>
            ))}
          </select>
        </div>

        <div className="compare-submit-wrap">
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleCompareRuns()}
            disabled={
              isComparingRuns || !compareRunAId || !compareRunBId || compareRunAId === compareRunBId
            }
          >
            {isComparingRuns ? "Comparaison..." : "Comparer A vs B"}
          </button>
        </div>
      </div>

      {compareError && (
        <div className="error-banner" role="alert">
          <span className="error-code">{compareError.code}</span>
          <span>{compareError.message}</span>
        </div>
      )}

      {comparison &&
        (() => {
          const { reportA, reportB } = comparison;
          const dpsDelta = reportB.observed_dps - reportA.observed_dps;
          const dpsDeltaPct =
            reportA.observed_dps > 0 ? (dpsDelta / reportA.observed_dps) * 100 : null;
          const rotA = reportA.measured_avg_rotation_secs;
          const rotB = reportB.measured_avg_rotation_secs;
          const rotDelta = rotA !== null && rotB !== null ? rotB - rotA : null;
          const downtimeDelta = reportB.downtime_secs - reportA.downtime_secs;
          const dodgeDelta = reportB.dodge_count - reportA.dodge_count;
          const bossHpDelta = reportB.boss_hp_remaining_pct - reportA.boss_hp_remaining_pct;
          const verdictA = VERDICT_META[reportA.verdict];
          const verdictB = VERDICT_META[reportB.verdict];

          return (
            <div className="compare-kpi-grid" data-testid="run-comparison-results">
              <div className="compare-kpi-card" data-testid="compare-kpi-dps">
                <span className="result-label">DPS observé</span>
                <div className="compare-kpi-pair">
                  <span>{formatNumber(reportA.observed_dps, 0)}</span>
                  <span className="text-muted">→</span>
                  <strong>{formatNumber(reportB.observed_dps, 0)}</strong>
                </div>
                <span
                  className={`compare-delta-badge ${getDeltaToneClass(dpsDelta, true)}`}
                  data-testid="compare-delta-dps"
                >
                  {formatSignedNumber(dpsDelta, 0)} DPS
                  {dpsDeltaPct !== null ? ` (${formatSignedPercent(dpsDeltaPct, 1)})` : ""}
                </span>
              </div>

              <div className="compare-kpi-card" data-testid="compare-kpi-rotation">
                <span className="result-label">Durée moyenne de rotation</span>
                <div className="compare-kpi-pair">
                  <span>{rotA !== null ? `${rotA.toFixed(1)}s` : "--"}</span>
                  <span className="text-muted">→</span>
                  <strong>{rotB !== null ? `${rotB.toFixed(1)}s` : "--"}</strong>
                </div>
                {rotDelta !== null ? (
                  <span
                    className={`compare-delta-badge ${getDeltaToneClass(rotDelta, false)}`}
                    data-testid="compare-delta-rotation"
                  >
                    {formatSignedNumber(rotDelta, 1)}s
                  </span>
                ) : (
                  <span className="compare-delta-badge compare-delta--neutral">--</span>
                )}
              </div>

              <div className="compare-kpi-card" data-testid="compare-kpi-downtime">
                <span className="result-label">Downtime</span>
                <div className="compare-kpi-pair">
                  <span>{reportA.downtime_secs.toFixed(1)}s</span>
                  <span className="text-muted">→</span>
                  <strong>{reportB.downtime_secs.toFixed(1)}s</strong>
                </div>
                <span
                  className={`compare-delta-badge ${getDeltaToneClass(downtimeDelta, false)}`}
                  data-testid="compare-delta-downtime"
                >
                  {formatSignedNumber(downtimeDelta, 1)}s
                </span>
              </div>

              <div className="compare-kpi-card" data-testid="compare-kpi-dodges">
                <span className="result-label">Esquives</span>
                <div className="compare-kpi-pair">
                  <span>{reportA.dodge_count}</span>
                  <span className="text-muted">→</span>
                  <strong>{reportB.dodge_count}</strong>
                </div>
                <span
                  className={`compare-delta-badge ${getDeltaToneClass(dodgeDelta, false)}`}
                  data-testid="compare-delta-dodges"
                >
                  {formatSignedNumber(dodgeDelta, 0)}
                </span>
              </div>

              <div className="compare-kpi-card" data-testid="compare-kpi-boss-hp">
                <span className="result-label">HP Boss restant</span>
                <div className="compare-kpi-pair">
                  <span>{reportA.boss_hp_remaining_pct.toFixed(1)}%</span>
                  <span className="text-muted">→</span>
                  <strong>{reportB.boss_hp_remaining_pct.toFixed(1)}%</strong>
                </div>
                <span
                  className={`compare-delta-badge ${getDeltaToneClass(bossHpDelta, false)}`}
                  data-testid="compare-delta-boss-hp"
                >
                  {formatSignedNumber(bossHpDelta, 1)}%
                </span>
              </div>

              <div
                className="compare-kpi-card compare-kpi-card--verdict"
                data-testid="compare-kpi-verdict"
              >
                <span className="result-label">Verdict A → Verdict B</span>
                <div className="compare-verdict-flow">
                  <span className={`telemetry-verdict-pill ${verdictA.pillClass}`}>
                    {verdictA.badge}
                  </span>
                  <span className="text-muted">→</span>
                  <span className={`telemetry-verdict-pill ${verdictB.pillClass}`}>
                    {verdictB.badge}
                  </span>
                </div>
              </div>
            </div>
          );
        })()}
    </section>
  );
}
