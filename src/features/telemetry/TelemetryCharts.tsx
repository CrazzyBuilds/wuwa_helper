import { useId, useMemo, useState } from "react";
import type {
  CombatRunRecord,
  DpsTimelinePoint,
  RecordedInputPoint,
  RunDiagnosticReport,
  SlotFieldShare,
  WhiwaScoreSummary,
  WhiwaTimelinePoint,
} from "../../shared/ipc";
import { formatNumber, formatSignedPercent } from "../../shared/wuwaHelpers";
import {
  type RunTrendPoint,
  type TrendMetricKey,
  type TrendModeFilter,
  extractRunTrendPoints,
} from "./reportExport";

export function formatRunTimestamp(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) {
    return iso;
  }
  return parsed.toLocaleString("fr-FR", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatSignedNumber(value: number, decimals: number): string {
  const rounded = Number(value.toFixed(decimals));
  const prefix = rounded > 0 ? "+" : "";
  return `${prefix}${formatNumber(rounded, decimals)}`;
}

export function getDeltaToneClass(delta: number, higherIsBetter: boolean): string {
  if (Math.abs(delta) < 1e-6) {
    return "compare-delta--neutral";
  }
  const isImproved = higherIsBetter ? delta > 0 : delta < 0;
  return isImproved ? "compare-delta--positive" : "compare-delta--negative";
}

export interface TimelineChartProps {
  timeline: ReadonlyArray<DpsTimelinePoint>;
  requiredDps: number | null;
  theoreticalDps: number | null;
}

export function TelemetryTimelineChart({
  timeline,
  requiredDps,
  theoreticalDps,
}: TimelineChartProps) {
  const chartTitleId = useId();
  if (timeline.length === 0) {
    return (
      <p className="empty-state">
        Aucun point temporel enregistré pour tracer la courbe DPS / Boss HP.
      </p>
    );
  }

  const width = 680;
  const height = 240;
  const padLeft = 58;
  const padRight = 50;
  const padTop = 20;
  const padBottom = 34;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  const maxTime = Math.max(
    1,
    ...timeline.map((point) => (Number.isFinite(point.elapsed_secs) ? point.elapsed_secs : 0)),
  );
  const rawMaxDps = Math.max(
    1000,
    requiredDps ?? 0,
    theoreticalDps ?? 0,
    ...timeline.map((point) =>
      Math.max(
        Number.isFinite(point.rolling_dps) ? point.rolling_dps : 0,
        Number.isFinite(point.cumulative_dps) ? point.cumulative_dps : 0,
      ),
    ),
  );
  const maxDps = Math.ceil((rawMaxDps * 1.12) / 1000) * 1000;

  const xForTime = (t: number) => padLeft + (Math.max(0, t) / maxTime) * plotW;
  const yForDps = (dps: number) =>
    padTop + plotH - (Math.max(0, Math.min(maxDps, dps)) / maxDps) * plotH;
  const yForHp = (hpPct: number) =>
    padTop + plotH - (Math.max(0, Math.min(100, hpPct)) / 100) * plotH;

  const dpsPoints = timeline
    .map(
      (point) =>
        `${xForTime(point.elapsed_secs).toFixed(1)},${yForDps(point.rolling_dps).toFixed(1)}`,
    )
    .join(" ");
  const hpPoints = timeline
    .map(
      (point) =>
        `${xForTime(point.elapsed_secs).toFixed(1)},${yForHp(point.boss_hp_pct).toFixed(1)}`,
    )
    .join(" ");

  const gridLines = [0, 0.25, 0.5, 0.75, 1];
  const requiredY = requiredDps !== null && requiredDps > 0 ? yForDps(requiredDps) : null;
  const theoreticalY =
    theoreticalDps !== null && theoreticalDps > 0 ? yForDps(theoreticalDps) : null;

  return (
    <div className="telemetry-chart-wrapper">
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="telemetry-chart-svg"
        role="img"
        aria-labelledby={chartTitleId}
        data-testid="telemetry-timeline-chart"
      >
        <title id={chartTitleId}>Courbe temporelle DPS observé et pourcentage PV du boss</title>

        {gridLines.map((ratio) => {
          const y = padTop + plotH * (1 - ratio);
          const dpsLabel = `${Math.round((maxDps * ratio) / 1000)}k`;
          const hpLabel = `${Math.round(ratio * 100)}%`;
          return (
            <g key={`grid-${ratio}`}>
              <line
                x1={padLeft}
                y1={y}
                x2={width - padRight}
                y2={y}
                stroke="rgba(148, 163, 184, 0.16)"
                strokeWidth="1"
              />
              <text
                x={padLeft - 8}
                y={y + 4}
                textAnchor="end"
                className="telemetry-chart-axis-text"
              >
                {dpsLabel}
              </text>
              <text
                x={width - padRight + 8}
                y={y + 4}
                textAnchor="start"
                className="telemetry-chart-axis-text"
              >
                {hpLabel}
              </text>
            </g>
          );
        })}

        {theoreticalY !== null && (
          <g>
            <line
              x1={padLeft}
              y1={theoreticalY}
              x2={width - padRight}
              y2={theoreticalY}
              stroke="#34d399"
              strokeWidth="1.5"
              strokeDasharray="6 4"
            />
            <text
              x={padLeft + 6}
              y={Math.max(padTop + 11, theoreticalY - 4)}
              className="telemetry-chart-ref-text telemetry-chart-ref-text--theoretical"
            >
              DPS Théorique ({formatNumber(theoreticalDps ?? 0, 0)})
            </text>
          </g>
        )}

        {requiredY !== null && (
          <g>
            <line
              x1={padLeft}
              y1={requiredY}
              x2={width - padRight}
              y2={requiredY}
              stroke="#fbbf24"
              strokeWidth="1.5"
              strokeDasharray="4 4"
            />
            <text
              x={width - padRight - 6}
              y={Math.max(padTop + 11, requiredY - 4)}
              textAnchor="end"
              className="telemetry-chart-ref-text telemetry-chart-ref-text--required"
            >
              DPS Requis 3★ ({formatNumber(requiredDps ?? 0, 0)})
            </text>
          </g>
        )}

        <polyline
          fill="none"
          stroke="#f87171"
          strokeWidth="2.2"
          strokeLinejoin="round"
          strokeLinecap="round"
          points={hpPoints}
          data-testid="chart-boss-hp-line"
        />

        <polyline
          fill="none"
          stroke="#38bdf8"
          strokeWidth="2.4"
          strokeLinejoin="round"
          strokeLinecap="round"
          points={dpsPoints}
          data-testid="chart-observed-dps-line"
        />

        <text x={padLeft} y={height - 10} textAnchor="start" className="telemetry-chart-axis-text">
          0s
        </text>
        <text
          x={padLeft + plotW / 2}
          y={height - 10}
          textAnchor="middle"
          className="telemetry-chart-axis-text"
        >
          {(maxTime / 2).toFixed(0)}s
        </text>
        <text
          x={width - padRight}
          y={height - 10}
          textAnchor="end"
          className="telemetry-chart-axis-text"
        >
          {maxTime.toFixed(0)}s
        </text>
      </svg>

      <div className="telemetry-chart-legend">
        <span className="telemetry-legend-item">
          <span className="telemetry-legend-swatch telemetry-swatch-dps" />
          DPS Observé (Rolling)
        </span>
        <span className="telemetry-legend-item">
          <span className="telemetry-legend-swatch telemetry-swatch-hp" />
          PV Boss (%)
        </span>
        {requiredDps !== null && (
          <span className="telemetry-legend-item">
            <span className="telemetry-legend-swatch telemetry-swatch-required" />
            DPS Requis 3★
          </span>
        )}
        {theoreticalDps !== null && (
          <span className="telemetry-legend-item">
            <span className="telemetry-legend-swatch telemetry-swatch-theoretical" />
            DPS Théorique
          </span>
        )}
      </div>
    </div>
  );
}

export interface WhiwaScoreTimelineChartProps {
  timeline: ReadonlyArray<WhiwaTimelinePoint>;
  targetSScore?: number | null;
  targetSsScore?: number | null;
  targetSssScore?: number | null;
}

export function WhiwaScoreTimelineChart({
  timeline,
  targetSScore = null,
  targetSsScore = null,
  targetSssScore = null,
}: WhiwaScoreTimelineChartProps) {
  const chartTitleId = useId();
  const gradientId = useId();

  if (timeline.length === 0) {
    return (
      <p className="empty-state" data-testid="whiwa-score-timeline-empty">
        Aucun point de score WhiWa enregistré pour tracer la courbe d'évolution.
      </p>
    );
  }

  const width = 680;
  const height = 220;
  const padLeft = 58;
  const padRight = 24;
  const padTop = 20;
  const padBottom = 34;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  const safePoints = timeline.map((pt) => ({
    elapsed_secs: Number.isFinite(pt.elapsed_secs) ? Math.max(0, pt.elapsed_secs) : 0,
    score: Number.isFinite(pt.score) ? Math.max(0, pt.score) : 0,
    rolling_points_per_sec: Number.isFinite(pt.rolling_points_per_sec)
      ? Math.max(0, pt.rolling_points_per_sec)
      : 0,
  }));

  const maxTime = Math.max(1, ...safePoints.map((pt) => pt.elapsed_secs));
  const maxObservedScore = Math.max(0, ...safePoints.map((pt) => pt.score));
  const peakRollingPace = Math.max(0, ...safePoints.map((pt) => pt.rolling_points_per_sec));

  const validTargetS =
    targetSScore !== null && Number.isFinite(targetSScore) && targetSScore > 0
      ? targetSScore
      : null;
  const validTargetSs =
    targetSsScore !== null && Number.isFinite(targetSsScore) && targetSsScore > 0
      ? targetSsScore
      : null;
  const validTargetSss =
    targetSssScore !== null && Number.isFinite(targetSssScore) && targetSssScore > 0
      ? targetSssScore
      : null;

  const rawMaxScore = Math.max(100, maxObservedScore, validTargetS ?? 0);
  const step = rawMaxScore >= 2000 ? 500 : rawMaxScore >= 500 ? 100 : 50;
  const maxScore = Math.ceil((rawMaxScore * 1.12) / step) * step;

  const xForTime = (t: number) => padLeft + (Math.max(0, Math.min(maxTime, t)) / maxTime) * plotW;
  const yForScore = (score: number) =>
    padTop + plotH - (Math.max(0, Math.min(maxScore, score)) / maxScore) * plotH;

  const coords = safePoints.map((pt) => ({
    pt,
    x: xForTime(pt.elapsed_secs),
    y: yForScore(pt.score),
  }));

  const linePoints = coords.map((c) => `${c.x.toFixed(1)},${c.y.toFixed(1)}`).join(" ");
  const baselineY = (padTop + plotH).toFixed(1);
  const areaPoints =
    coords.length === 1
      ? `${padLeft.toFixed(1)},${baselineY} ${coords[0].x.toFixed(1)},${coords[0].y.toFixed(1)} ${coords[0].x.toFixed(1)},${baselineY}`
      : `${coords[0].x.toFixed(1)},${baselineY} ${linePoints} ${coords[coords.length - 1].x.toFixed(1)},${baselineY}`;

  const gridRatios = [0, 0.25, 0.5, 0.75, 1];
  const targetSY = validTargetS !== null ? yForScore(validTargetS) : null;
  const targetSsY =
    validTargetSs !== null && validTargetSs <= maxScore ? yForScore(validTargetSs) : null;
  const targetSssY =
    validTargetSss !== null && validTargetSss <= maxScore ? yForScore(validTargetSss) : null;

  return (
    <div className="telemetry-chart-wrapper">
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="telemetry-chart-svg"
        role="img"
        aria-labelledby={chartTitleId}
        data-testid="whiwa-score-timeline-chart"
      >
        <title id={chartTitleId}>
          Évolution temporelle du score WhiWa cumulé et objectifs de grade
        </title>
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#fbbf24" stopOpacity="0.28" />
            <stop offset="100%" stopColor="#fbbf24" stopOpacity="0.02" />
          </linearGradient>
        </defs>

        {gridRatios.map((ratio) => {
          const y = padTop + plotH * (1 - ratio);
          const value = Math.round(maxScore * ratio);
          const label = value >= 1000 ? `${(value / 1000).toFixed(1)}k` : String(value);
          return (
            <g key={`whiwa-grid-${ratio}`}>
              <line
                x1={padLeft}
                y1={y}
                x2={width - padRight}
                y2={y}
                stroke="rgba(148, 163, 184, 0.16)"
                strokeWidth="1"
              />
              <text
                x={padLeft - 8}
                y={y + 4}
                textAnchor="end"
                className="telemetry-chart-axis-text"
              >
                {label}
              </text>
            </g>
          );
        })}

        {targetSY !== null && validTargetS !== null && (
          <g data-testid="whiwa-target-s-line">
            <line
              x1={padLeft}
              y1={targetSY}
              x2={width - padRight}
              y2={targetSY}
              stroke="#34d399"
              strokeWidth="1.5"
              strokeDasharray="6 4"
            />
            <text
              x={width - padRight - 6}
              y={Math.max(padTop + 11, targetSY - 4)}
              textAnchor="end"
              className="telemetry-chart-ref-text telemetry-chart-ref-text--theoretical"
            >
              Grade S ({formatNumber(validTargetS, 0)})
            </text>
          </g>
        )}

        {targetSsY !== null && validTargetSs !== null && (
          <g>
            <line
              x1={padLeft}
              y1={targetSsY}
              x2={width - padRight}
              y2={targetSsY}
              stroke="#a78bfa"
              strokeWidth="1.2"
              strokeDasharray="4 4"
            />
            <text
              x={padLeft + 6}
              y={Math.max(padTop + 11, targetSsY - 4)}
              className="telemetry-chart-ref-text telemetry-chart-ref-text--cadence"
            >
              Grade SS ({formatNumber(validTargetSs, 0)})
            </text>
          </g>
        )}

        {targetSssY !== null && validTargetSss !== null && (
          <g>
            <line
              x1={padLeft}
              y1={targetSssY}
              x2={width - padRight}
              y2={targetSssY}
              stroke="#fde047"
              strokeWidth="1.2"
              strokeDasharray="3 4"
            />
            <text
              x={padLeft + 6}
              y={Math.max(padTop + 11, targetSssY - 4)}
              className="telemetry-chart-ref-text telemetry-chart-ref-text--required"
            >
              Grade SSS ({formatNumber(validTargetSss, 0)})
            </text>
          </g>
        )}

        <polygon points={areaPoints} fill={`url(#${gradientId})`} />

        <polyline
          fill="none"
          stroke="#fbbf24"
          strokeWidth="2.4"
          strokeLinejoin="round"
          strokeLinecap="round"
          points={linePoints}
          data-testid="chart-whiwa-score-line"
        />

        <text x={padLeft} y={height - 10} textAnchor="start" className="telemetry-chart-axis-text">
          0s
        </text>
        <text
          x={padLeft + plotW / 2}
          y={height - 10}
          textAnchor="middle"
          className="telemetry-chart-axis-text"
        >
          {(maxTime / 2).toFixed(0)}s
        </text>
        <text
          x={width - padRight}
          y={height - 10}
          textAnchor="end"
          className="telemetry-chart-axis-text"
        >
          {maxTime.toFixed(0)}s
        </text>
      </svg>

      <div className="telemetry-chart-legend">
        <span className="telemetry-legend-item">
          <span className="telemetry-legend-swatch telemetry-swatch-required" />
          Score WhiWa cumulé
        </span>
        {validTargetS !== null && (
          <span className="telemetry-legend-item">
            <span className="telemetry-legend-swatch telemetry-swatch-theoretical" />
            Cible Grade S ({formatNumber(validTargetS, 0)} pts)
          </span>
        )}
        <span className="telemetry-legend-item" data-testid="whiwa-peak-pace-legend">
          <span className="telemetry-legend-swatch telemetry-swatch-cadence" />
          Pic cadence : {peakRollingPace.toFixed(1)} pts/s
        </span>
      </div>
    </div>
  );
}

export function hasBossHpTelemetry(report: RunDiagnosticReport): boolean {
  const hasObservedDps = Number.isFinite(report.observed_dps) && report.observed_dps > 0;
  const hasPositiveBossHp = report.timeline.some(
    (point) => Number.isFinite(point.boss_hp_pct) && point.boss_hp_pct > 0,
  );
  return hasObservedDps || hasPositiveBossHp;
}

export interface CadenceBucket {
  startSecs: number;
  endSecs: number;
  midSecs: number;
  count: number;
  actionsPerSec: number;
}

export function buildCombatCadenceBuckets(
  actionLog: ReadonlyArray<RecordedInputPoint>,
  durationSecs: number,
): { bucketSecs: number; totalSecs: number; buckets: CadenceBucket[] } {
  const validTimestamps = actionLog
    .map((point) => point.timestamp_secs)
    .filter((ts) => Number.isFinite(ts) && ts >= 0);

  const maxActionTs = validTimestamps.length > 0 ? Math.max(...validTimestamps) : 0;
  const safeDuration = Number.isFinite(durationSecs) && durationSecs > 0 ? durationSecs : 0;
  const totalSecs = Math.max(1, safeDuration, maxActionTs);

  const bucketSecs = totalSecs <= 24 ? 2 : totalSecs <= 45 ? 3 : totalSecs <= 70 ? 4 : 5;
  const bucketCount = Math.max(1, Math.ceil(totalSecs / bucketSecs));
  const counts = new Array<number>(bucketCount).fill(0);

  for (const ts of validTimestamps) {
    const idx = Math.min(bucketCount - 1, Math.max(0, Math.floor(ts / bucketSecs)));
    counts[idx] += 1;
  }

  const buckets: CadenceBucket[] = counts.map((count, idx) => {
    const startSecs = idx * bucketSecs;
    const endSecs = Math.min(totalSecs, (idx + 1) * bucketSecs);
    const midSecs = (startSecs + endSecs) / 2;
    const effectiveWidth = Math.max(1, Math.min(bucketSecs, totalSecs));
    return {
      startSecs,
      endSecs,
      midSecs,
      count,
      actionsPerSec: count / effectiveWidth,
    };
  });

  return { bucketSecs, totalSecs, buckets };
}

export interface CombatCadenceChartProps {
  actionLog: ReadonlyArray<RecordedInputPoint>;
  durationSecs: number;
  whiwaSummary?: WhiwaScoreSummary | null;
}

export function CombatCadenceChart({
  actionLog,
  durationSecs,
  whiwaSummary = null,
}: CombatCadenceChartProps) {
  const chartTitleId = useId();
  const gradientId = useId();

  const validActionCount = useMemo(
    () =>
      actionLog.filter((pt) => Number.isFinite(pt.timestamp_secs) && pt.timestamp_secs >= 0).length,
    [actionLog],
  );

  const { bucketSecs, totalSecs, buckets } = useMemo(
    () => buildCombatCadenceBuckets(actionLog, durationSecs),
    [actionLog, durationSecs],
  );

  if (validActionCount === 0) {
    return (
      <p className="empty-state" data-testid="combat-cadence-empty">
        Aucune action de combat horodatée sur ce run (Mode Vagues / Sans barre Boss).
      </p>
    );
  }

  const width = 680;
  const height = 220;
  const padLeft = 52;
  const padRight = 24;
  const padTop = 20;
  const padBottom = 34;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  const avgActionsPerSec = validActionCount / totalSecs;
  const peakAps = Math.max(0.5, avgActionsPerSec, ...buckets.map((b) => b.actionsPerSec));
  const maxAps = Math.ceil(peakAps * 1.18 * 2) / 2;

  const xForTime = (t: number) =>
    padLeft + (Math.max(0, Math.min(totalSecs, t)) / totalSecs) * plotW;
  const yForAps = (aps: number) =>
    padTop + plotH - (Math.max(0, Math.min(maxAps, aps)) / maxAps) * plotH;

  const lineCoords = buckets.map((bucket) => ({
    bucket,
    x: xForTime(bucket.midSecs),
    y: yForAps(bucket.actionsPerSec),
  }));
  const linePoints = lineCoords.map((pt) => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`).join(" ");
  const areaPoints = `${lineCoords[0].x.toFixed(1)},${(padTop + plotH).toFixed(1)} ${linePoints} ${lineCoords[lineCoords.length - 1].x.toFixed(1)},${(padTop + plotH).toFixed(1)}`;
  const avgY = yForAps(avgActionsPerSec);
  const gridRatios = [0, 0.5, 1];

  return (
    <div className="telemetry-chart-wrapper">
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="telemetry-chart-svg"
        role="img"
        aria-labelledby={chartTitleId}
        data-testid="combat-cadence-chart"
      >
        <title id={chartTitleId}>
          Activité combat et cadence en actions par seconde sur la durée du run
        </title>
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#38bdf8" stopOpacity="0.28" />
            <stop offset="100%" stopColor="#38bdf8" stopOpacity="0.02" />
          </linearGradient>
        </defs>

        {gridRatios.map((ratio) => {
          const y = padTop + plotH * (1 - ratio);
          const label = `${(maxAps * ratio).toFixed(1)}/s`;
          return (
            <g key={`cadence-grid-${ratio}`}>
              <line
                x1={padLeft}
                y1={y}
                x2={width - padRight}
                y2={y}
                stroke="rgba(148, 163, 184, 0.16)"
                strokeWidth="1"
              />
              <text
                x={padLeft - 8}
                y={y + 4}
                textAnchor="end"
                className="telemetry-chart-axis-text"
              >
                {label}
              </text>
            </g>
          );
        })}

        {buckets.map((bucket) => {
          const x0 = xForTime(bucket.startSecs);
          const x1 = xForTime(bucket.endSecs);
          const barW = Math.max(4, x1 - x0 - 3);
          const y = yForAps(bucket.actionsPerSec);
          const barH = Math.max(0, padTop + plotH - y);
          return (
            <rect
              key={`cadence-bar-${bucket.startSecs}`}
              x={x0 + 1.5}
              y={y}
              width={barW}
              height={barH}
              rx={3}
              fill="rgba(56, 189, 248, 0.24)"
              stroke="rgba(56, 189, 248, 0.45)"
              strokeWidth="1"
            >
              <title>
                {`${bucket.startSecs.toFixed(0)}s–${bucket.endSecs.toFixed(0)}s : ${bucket.actionsPerSec.toFixed(2)} act/s (${bucket.count} actions)`}
              </title>
            </rect>
          );
        })}

        <polygon points={areaPoints} fill={`url(#${gradientId})`} />

        <line
          x1={padLeft}
          y1={avgY}
          x2={width - padRight}
          y2={avgY}
          stroke="#a78bfa"
          strokeWidth="1.5"
          strokeDasharray="5 4"
        />
        <text
          x={width - padRight - 6}
          y={Math.max(padTop + 11, avgY - 4)}
          textAnchor="end"
          className="telemetry-chart-ref-text telemetry-chart-ref-text--cadence"
        >
          Moy. {avgActionsPerSec.toFixed(2)} act/s
        </text>

        <polyline
          fill="none"
          stroke="#38bdf8"
          strokeWidth="2.4"
          strokeLinejoin="round"
          strokeLinecap="round"
          points={linePoints}
          data-testid="chart-cadence-line"
        />

        <text x={padLeft} y={height - 10} textAnchor="start" className="telemetry-chart-axis-text">
          0s
        </text>
        <text
          x={padLeft + plotW / 2}
          y={height - 10}
          textAnchor="middle"
          className="telemetry-chart-axis-text"
        >
          {(totalSecs / 2).toFixed(0)}s
        </text>
        <text
          x={width - padRight}
          y={height - 10}
          textAnchor="end"
          className="telemetry-chart-axis-text"
        >
          {totalSecs.toFixed(0)}s
        </text>
      </svg>

      <div className="telemetry-chart-legend">
        <span className="telemetry-legend-item">
          <span className="telemetry-legend-swatch telemetry-swatch-dps" />
          Cadence (Actions/s · tranches de {bucketSecs}s)
        </span>
        <span className="telemetry-legend-item">
          <span className="telemetry-legend-swatch telemetry-swatch-cadence" />
          Moyenne ({avgActionsPerSec.toFixed(2)} act/s)
        </span>
        {whiwaSummary && (
          <span className="telemetry-legend-item" data-testid="cadence-whiwa-pace-legend">
            <span className="telemetry-legend-swatch telemetry-swatch-theoretical" />
            WhiWa : {formatNumber(whiwaSummary.final_score, 0)} pts (
            {whiwaSummary.points_per_sec.toFixed(1)} pts/s · Grade {whiwaSummary.grade})
          </span>
        )}
      </div>
    </div>
  );
}

export interface FieldTimeRibbonProps {
  fieldShares: ReadonlyArray<SlotFieldShare>;
}

export function FieldTimeRibbon({ fieldShares }: FieldTimeRibbonProps) {
  if (fieldShares.length === 0) {
    return <p className="empty-state">Aucune donnée de répartition terrain disponible.</p>;
  }

  return (
    <div data-testid="field-time-ribbon">
      <div className="field-ribbon-track">
        {fieldShares.map((share) => (
          <div
            key={`slot-bar-${share.slot}`}
            className={`field-ribbon-segment field-ribbon-slot-${share.slot}`}
            style={{ width: `${Math.max(0, Math.min(100, share.share_pct))}%` }}
            title={`Slot ${share.slot} (${share.member_name}) : ${share.share_pct.toFixed(1)}%`}
          >
            {share.share_pct >= 12 ? `${share.share_pct.toFixed(0)}%` : ""}
          </div>
        ))}
      </div>
      <div className="field-ribbon-legend">
        {fieldShares.map((share) => (
          <div key={`slot-legend-${share.slot}`} className="field-ribbon-legend-item">
            <span
              className={`field-ribbon-dot field-ribbon-slot-${share.slot}`}
              aria-hidden="true"
            />
            <strong>
              Slot {share.slot} · {share.member_name}
            </strong>
            <span className="text-muted">
              {share.share_pct.toFixed(1)}% ({share.total_secs.toFixed(1)}s)
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

const TREND_METRIC_META: Record<
  TrendMetricKey,
  {
    label: string;
    higherIsBetter: boolean;
    stroke: string;
    formatValue: (value: number) => string;
    formatAxis: (value: number) => string;
  }
> = {
  avgDps: {
    label: "DPS moyen",
    higherIsBetter: true,
    stroke: "#38bdf8",
    formatValue: (v) => `${formatNumber(v, 0)} DPS`,
    formatAxis: (v) => (v >= 1000 ? `${(v / 1000).toFixed(1)}k` : `${Math.round(v)}`),
  },
  avgRotationSecs: {
    label: "Durée de rotation (s)",
    higherIsBetter: false,
    stroke: "#a78bfa",
    formatValue: (v) => `${v.toFixed(1)}s`,
    formatAxis: (v) => `${v.toFixed(1)}s`,
  },
  whiwaScore: {
    label: "Score WhiWa",
    higherIsBetter: true,
    stroke: "#34d399",
    formatValue: (v) => `${formatNumber(v, 0)} pts`,
    formatAxis: (v) => formatNumber(v, 0),
  },
};

function formatTrendShortDate(iso: string, fallbackIndex: number): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) {
    return `#${fallbackIndex + 1}`;
  }
  return parsed.toLocaleDateString("fr-FR", { day: "2-digit", month: "2-digit" });
}

export interface ProgressionTrendsPanelProps {
  runs: ReadonlyArray<CombatRunRecord>;
}

export function ProgressionTrendsPanel({ runs }: ProgressionTrendsPanelProps) {
  const chartTitleId = useId();
  const gradientId = useId();
  const [modeFilter, setModeFilter] = useState<TrendModeFilter>("all");
  const [metric, setMetric] = useState<TrendMetricKey>("avgDps");

  const points = useMemo(() => extractRunTrendPoints(runs, modeFilter), [runs, modeFilter]);
  const series = useMemo(
    () =>
      points
        .map((point) => ({ point, value: point[metric] }))
        .filter((item): item is { point: RunTrendPoint; value: number } => item.value !== null),
    [points, metric],
  );

  const meta = TREND_METRIC_META[metric];

  const stats = useMemo(() => {
    if (series.length < 2) {
      return null;
    }
    const values = series.map((item) => item.value);
    const minVal = Math.min(...values);
    const maxVal = Math.max(...values);
    const firstVal = values[0];
    const latestVal = values[values.length - 1];
    const rawDelta = latestVal - firstVal;

    let deltaLabel: string;
    if (metric === "avgRotationSecs") {
      deltaLabel = `${formatSignedNumber(rawDelta, 1)}s`;
    } else if (firstVal > 0) {
      const pct = (rawDelta / firstVal) * 100;
      deltaLabel = formatSignedPercent(pct, 1);
    } else {
      deltaLabel = formatSignedNumber(rawDelta, 0);
    }

    return {
      minVal,
      maxVal,
      firstVal,
      latestVal,
      rawDelta,
      deltaLabel,
      toneClass: getDeltaToneClass(rawDelta, meta.higherIsBetter),
    };
  }, [series, metric, meta.higherIsBetter]);

  const width = 680;
  const height = 180;
  const padLeft = 56;
  const padRight = 22;
  const padTop = 18;
  const padBottom = 30;
  const plotW = width - padLeft - padRight;
  const plotH = height - padTop - padBottom;

  return (
    <div className="progression-trends-panel" data-testid="progression-trends-panel">
      <div className="progression-trends-header">
        <div>
          <h3 className="subsection-title progression-trends-title">Tendances de progression</h3>
          <p className="card-description">
            Évolution chronologique de vos runs sauvegardés (du plus ancien au plus récent).
          </p>
        </div>

        <div className="progression-trends-controls">
          <fieldset className="trend-filter-pills" aria-label="Filtrer par mode">
            {(
              [
                { key: "all", label: "Tous" },
                { key: "toa", label: "ToA" },
                { key: "whiwa", label: "WhiWa" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.key}
                type="button"
                className={`trend-filter-pill ${modeFilter === opt.key ? "trend-filter-pill--active" : ""}`}
                aria-pressed={modeFilter === opt.key}
                data-testid={`trend-filter-${opt.key}`}
                onClick={() => setModeFilter(opt.key)}
              >
                {opt.label}
              </button>
            ))}
          </fieldset>

          <div className="field trend-metric-field">
            <label htmlFor="trend-metric-select">Métrique</label>
            <select
              id="trend-metric-select"
              value={metric}
              onChange={(e) => setMetric(e.target.value as TrendMetricKey)}
            >
              <option value="avgDps">DPS moyen</option>
              <option value="avgRotationSecs">Durée de rotation (s)</option>
              <option value="whiwaScore">Score WhiWa</option>
            </select>
          </div>
        </div>
      </div>

      {!stats ? (
        <p className="empty-state" data-testid="progression-trends-empty">
          Au moins 2 runs contenant la métrique « {meta.label} » sont nécessaires pour afficher la
          courbe de tendance.
        </p>
      ) : (
        (() => {
          const span = stats.maxVal - stats.minVal;
          const domainMin =
            span > 1e-6 ? Math.max(0, stats.minVal - span * 0.12) : stats.minVal * 0.9;
          const domainMax =
            span > 1e-6 ? stats.maxVal + span * 0.12 : stats.maxVal > 0 ? stats.maxVal * 1.1 : 1;
          const domainSpan = Math.max(1e-6, domainMax - domainMin);

          const coords = series.map((item, idx) => {
            const x =
              series.length === 1
                ? padLeft + plotW / 2
                : padLeft + (idx / (series.length - 1)) * plotW;
            const y = padTop + plotH - ((item.value - domainMin) / domainSpan) * plotH;
            return { ...item, x, y, idx };
          });

          const linePoints = coords.map((pt) => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`).join(" ");
          const areaPoints = `${coords[0].x.toFixed(1)},${(padTop + plotH).toFixed(1)} ${linePoints} ${coords[coords.length - 1].x.toFixed(1)},${(padTop + plotH).toFixed(1)}`;
          const midVal = (domainMin + domainMax) / 2;

          return (
            <>
              <div className="trend-summary-strip" data-testid="trend-summary-stats">
                <div className="trend-stat-chip">
                  <span className="trend-stat-label">Min</span>
                  <strong data-testid="trend-stat-min">{meta.formatValue(stats.minVal)}</strong>
                </div>
                <div className="trend-stat-chip">
                  <span className="trend-stat-label">Max</span>
                  <strong data-testid="trend-stat-max">{meta.formatValue(stats.maxVal)}</strong>
                </div>
                <div className="trend-stat-chip">
                  <span className="trend-stat-label">Dernier ({series.length} runs)</span>
                  <strong data-testid="trend-stat-latest">
                    {meta.formatValue(stats.latestVal)}
                  </strong>
                </div>
                <div className="trend-stat-chip">
                  <span className="trend-stat-label">Progression</span>
                  <span
                    className={`compare-delta-badge ${stats.toneClass}`}
                    data-testid="trend-stat-delta"
                  >
                    Dernier vs 1er : {stats.deltaLabel}
                  </span>
                </div>
              </div>

              <div className="telemetry-chart-wrapper">
                <svg
                  viewBox={`0 0 ${width} ${height}`}
                  className="telemetry-chart-svg progression-trends-svg"
                  role="img"
                  aria-labelledby={chartTitleId}
                  data-testid="progression-trends-svg"
                >
                  <title id={chartTitleId}>
                    Tendances de progression — {meta.label} ({series.length} runs)
                  </title>
                  <defs>
                    <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
                      <stop offset="0%" stopColor={meta.stroke} stopOpacity="0.28" />
                      <stop offset="100%" stopColor={meta.stroke} stopOpacity="0.02" />
                    </linearGradient>
                  </defs>

                  {[
                    { ratio: 0, val: domainMin },
                    { ratio: 0.5, val: midVal },
                    { ratio: 1, val: domainMax },
                  ].map((grid) => {
                    const y = padTop + plotH * (1 - grid.ratio);
                    return (
                      <g key={`trend-grid-${grid.ratio}`}>
                        <line
                          x1={padLeft}
                          y1={y}
                          x2={width - padRight}
                          y2={y}
                          stroke="rgba(148, 163, 184, 0.16)"
                          strokeWidth="1"
                        />
                        <text
                          x={padLeft - 8}
                          y={y + 4}
                          textAnchor="end"
                          className="telemetry-chart-axis-text"
                        >
                          {meta.formatAxis(grid.val)}
                        </text>
                      </g>
                    );
                  })}

                  <polygon points={areaPoints} fill={`url(#${gradientId})`} />

                  <polyline
                    fill="none"
                    stroke={meta.stroke}
                    strokeWidth="2.4"
                    strokeLinejoin="round"
                    strokeLinecap="round"
                    points={linePoints}
                    data-testid="progression-trends-line"
                  />

                  {coords.map((pt) => (
                    <circle
                      key={`trend-pt-${pt.point.id}`}
                      cx={pt.x}
                      cy={pt.y}
                      r={4}
                      fill={meta.stroke}
                      stroke="#0f172a"
                      strokeWidth="1.5"
                      data-testid={`trend-point-${pt.point.id}`}
                    >
                      <title>
                        {`${formatRunTimestamp(pt.point.createdAt)} · ${pt.point.label} : ${meta.formatValue(pt.value)}`}
                      </title>
                    </circle>
                  ))}

                  <text
                    x={padLeft}
                    y={height - 8}
                    textAnchor="start"
                    className="telemetry-chart-axis-text"
                  >
                    {formatTrendShortDate(coords[0].point.createdAt, 0)}
                  </text>
                  <text
                    x={width - padRight}
                    y={height - 8}
                    textAnchor="end"
                    className="telemetry-chart-axis-text"
                  >
                    {formatTrendShortDate(
                      coords[coords.length - 1].point.createdAt,
                      coords.length - 1,
                    )}
                  </text>
                </svg>
              </div>
            </>
          );
        })()
      )}
    </div>
  );
}
