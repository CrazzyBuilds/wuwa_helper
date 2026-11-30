import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import {
  type CaptureDiagnosticsResult,
  type CaptureSettings,
  type CaptureTargetInfo,
  type CombatRunRecord,
  DEFAULT_HOTKEY_CONFIG,
  DEFAULT_HUD_ROIS,
  DEFAULT_OVERLAY_SETTINGS,
  type DiagnosticVerdict,
  type DpsTimelinePoint,
  type EndgameMode,
  type ExecutionFinding,
  type ExecutionFindingKind,
  type HotkeyConfig,
  type HudProfileId,
  type IpcError,
  type KeyboardLayout,
  type LiveOverlaySnapshot,
  type NormalizedRect,
  type OverlaySettings,
  type PlatformCapabilities,
  type RoiOverrides,
  type RunDiagnosticReport,
  SETTINGS_HOTKEYS_CHANGED_EVENT,
  SETTINGS_OVERLAY_CHANGED_EVENT,
  type SavedTeam,
  type StartLiveTelemetryRequest,
  type StaticCatalogResponse,
  TELEMETRY_OVERLAY_TICK_EVENT,
  TELEMETRY_RUN_COMPLETED_EVENT,
  TELEMETRY_STATUS_CHANGED_EVENT,
  type TelemetryStatusChangedPayload,
  type ToaFloorDefinition,
  deleteCombatRun,
  getCaptureCapabilities,
  getCaptureSettings,
  getCombatRunReport,
  getKeyboardLayout,
  getOverlaySettings,
  isTauriRuntime,
  listCaptureTargets,
  listCombatRuns,
  listTeams,
  parseIpcError,
  runDemoTelemetrySimulation,
  setKeyboardLayout,
  startLiveTelemetry,
  stopLiveTelemetry,
  testCaptureDiagnostics,
  updateCaptureSettings,
  updateOverlaySettings,
} from "../../shared/ipc";
import {
  type TelemetryTeamPreset,
  formatNumber,
  formatSignedPercent,
} from "../../shared/wuwaHelpers";
import {
  type RunTrendPoint,
  type TrendMetricKey,
  type TrendModeFilter,
  buildReportExportFilename,
  extractRunTrendPoints,
  formatRunReportCsv,
  formatRunReportMarkdown,
} from "./reportExport";

export interface TelemetryPageProps {
  catalog?: StaticCatalogResponse | null;
  activeTeamPreset?: TelemetryTeamPreset | null;
  initialReport?: RunDiagnosticReport | null;
  initialLiveSnapshot?: LiveOverlaySnapshot | null;
  onGetCaptureCapabilities?: () => Promise<PlatformCapabilities>;
  onListCaptureTargets?: () => Promise<CaptureTargetInfo[]>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onUpdateCaptureSettings?: (settings: CaptureSettings) => Promise<CaptureSettings>;
  onTestCaptureDiagnostics?: () => Promise<CaptureDiagnosticsResult>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onUpdateOverlaySettings?: (settings: OverlaySettings) => Promise<OverlaySettings>;
  onHotkeysChanged?: (hotkeys: HotkeyConfig) => void;
  onGetKeyboardLayout?: () => Promise<KeyboardLayout>;
  onSetKeyboardLayout?: (layout: KeyboardLayout) => Promise<KeyboardLayout>;
  onListCombatRuns?: (limit: number) => Promise<CombatRunRecord[]>;
  onGetCombatRunReport?: (id: string) => Promise<RunDiagnosticReport>;
  onDeleteCombatRun?: (id: string) => Promise<boolean>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onRunDemoTelemetrySimulation?: (
    floorId?: string | null,
    theoreticalTeamDps?: number | null,
  ) => Promise<RunDiagnosticReport>;
  onStartLiveTelemetry?: (request: StartLiveTelemetryRequest) => Promise<boolean>;
  onStopLiveTelemetry?: () => Promise<RunDiagnosticReport | null>;
}

interface RunComparisonState {
  runAId: string;
  runBId: string;
  reportA: RunDiagnosticReport;
  reportB: RunDiagnosticReport;
}

interface RoiDraft {
  x: string;
  y: string;
  w: string;
  h: string;
}

function formatRoiPercent(fraction: number): string {
  return String(Number((fraction * 100).toFixed(1)));
}

function rectToRoiDraft(rect: NormalizedRect): RoiDraft {
  return {
    x: formatRoiPercent(rect.x),
    y: formatRoiPercent(rect.y),
    w: formatRoiPercent(rect.w),
    h: formatRoiPercent(rect.h),
  };
}

function parseRoiDraftToRect(draft: RoiDraft, label: string): NormalizedRect | IpcError {
  const xPct = Number(draft.x);
  const yPct = Number(draft.y);
  const wPct = Number(draft.w);
  const hPct = Number(draft.h);
  if (
    draft.x.trim() === "" ||
    draft.y.trim() === "" ||
    draft.w.trim() === "" ||
    draft.h.trim() === "" ||
    !Number.isFinite(xPct) ||
    !Number.isFinite(yPct) ||
    !Number.isFinite(wPct) ||
    !Number.isFinite(hPct)
  ) {
    return {
      code: "INVALID_INPUT",
      message: `Coordonnées ROI ${label} invalides : saisissez des pourcentages numériques valides.`,
    };
  }
  return {
    x: Math.round(xPct * 100) / 10_000,
    y: Math.round(yPct * 100) / 10_000,
    w: Math.round(wPct * 100) / 10_000,
    h: Math.round(hPct * 100) / 10_000,
  };
}

const VERDICT_META: Record<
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

const FINDING_META: Record<ExecutionFindingKind, { title: string; unit: "s" | "%" }> = {
  RotationTooLong: { title: "Rotation trop longue", unit: "s" },
  ExcessiveDowntime: { title: "Downtime excessif", unit: "s" },
  ExcessiveDodging: { title: "Esquives excessives", unit: "%" },
  SupportFieldTimeHigh: { title: "Temps terrain Support élevé", unit: "%" },
  PotentialErDeficit: { title: "Déficit potentiel d'Energy Regen", unit: "s" },
};

function formatFindingMetric(value: number, unit: "s" | "%"): string {
  return `${value.toFixed(1)}${unit}`;
}

function formatRunTimestamp(iso: string): string {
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

function getSeverityMeta(severity: string): { label: string; className: string } {
  const normalized = severity.trim().toLowerCase();
  if (normalized === "high") {
    return { label: "Élevée", className: "finding-severity--high" };
  }
  if (normalized === "medium") {
    return { label: "Modérée", className: "finding-severity--medium" };
  }
  return { label: "Info", className: "finding-severity--low" };
}

function formatStageTimer(secs: number | null | undefined): string {
  if (secs === null || secs === undefined || !Number.isFinite(secs) || secs < 0) {
    return "--";
  }
  const totalTenths = Math.round(secs * 10);
  const minutes = Math.floor(totalTenths / 600);
  const remainingTenths = totalTenths % 600;
  const wholeSecs = Math.floor(remainingTenths / 10);
  const tenths = remainingTenths % 10;
  return `${String(minutes).padStart(2, "0")}:${String(wholeSecs).padStart(2, "0")}.${tenths}`;
}

function formatRunOptionLabel(run: CombatRunRecord): string {
  const floorLabel = run.floor_id ?? run.mode;
  return `${formatRunTimestamp(run.created_at)} · ${floorLabel} · ${formatNumber(run.observed_dps, 0)} DPS`;
}

function formatSignedNumber(value: number, decimals: number): string {
  const rounded = Number(value.toFixed(decimals));
  const prefix = rounded > 0 ? "+" : "";
  return `${prefix}${formatNumber(rounded, decimals)}`;
}

function getDeltaToneClass(delta: number, higherIsBetter: boolean): string {
  if (Math.abs(delta) < 1e-6) {
    return "compare-delta--neutral";
  }
  const isImproved = higherIsBetter ? delta > 0 : delta < 0;
  return isImproved ? "compare-delta--positive" : "compare-delta--negative";
}

function getWhiwaGradeClass(grade: string): string {
  switch (grade.trim().toUpperCase()) {
    case "SSS":
      return "whiwa-grade--sss";
    case "SS":
      return "whiwa-grade--ss";
    case "S":
      return "whiwa-grade--s";
    case "A":
      return "whiwa-grade--a";
    default:
      return "whiwa-grade--b";
  }
}

function getLivePhaseMeta(status: string | undefined): { label: string; className: string } {
  switch (status) {
    case "WAITING":
      return { label: "EN ATTENTE DU TIMER", className: "overlay-badge--waiting" };
    case "PAUSED":
      return { label: "PAUSE MENU", className: "overlay-badge--paused" };
    case "ACTIVE":
      return { label: "ENREGISTREMENT ACTIF", className: "overlay-badge--ok" };
    case "DEGRADED":
      return { label: "SIGNAL FAIBLE", className: "overlay-badge--degraded" };
    default:
      return { label: "EN ATTENTE DU TIMER", className: "overlay-badge--waiting" };
  }
}

interface TimelineChartProps {
  timeline: ReadonlyArray<DpsTimelinePoint>;
  requiredDps: number | null;
  theoreticalDps: number | null;
}

function TelemetryTimelineChart({ timeline, requiredDps, theoreticalDps }: TimelineChartProps) {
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

function triggerTextFileDownload(filename: string, content: string, mimeType: string): boolean {
  if (
    typeof window === "undefined" ||
    typeof document === "undefined" ||
    typeof URL === "undefined" ||
    typeof URL.createObjectURL !== "function"
  ) {
    return false;
  }
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  if (typeof URL.revokeObjectURL === "function") {
    URL.revokeObjectURL(url);
  }
  return true;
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

function ProgressionTrendsPanel({ runs }: { runs: ReadonlyArray<CombatRunRecord> }) {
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

export function TelemetryPage({
  catalog = null,
  activeTeamPreset = null,
  initialReport = null,
  initialLiveSnapshot = null,
  onGetCaptureCapabilities = getCaptureCapabilities,
  onListCaptureTargets = listCaptureTargets,
  onGetCaptureSettings = getCaptureSettings,
  onUpdateCaptureSettings = updateCaptureSettings,
  onTestCaptureDiagnostics = testCaptureDiagnostics,
  onGetOverlaySettings = getOverlaySettings,
  onUpdateOverlaySettings = updateOverlaySettings,
  onHotkeysChanged,
  onGetKeyboardLayout = getKeyboardLayout,
  onSetKeyboardLayout = setKeyboardLayout,
  onListCombatRuns = listCombatRuns,
  onGetCombatRunReport = getCombatRunReport,
  onDeleteCombatRun = deleteCombatRun,
  onListTeams = listTeams,
  onRunDemoTelemetrySimulation = runDemoTelemetrySimulation,
  onStartLiveTelemetry = startLiveTelemetry,
  onStopLiveTelemetry = stopLiveTelemetry,
}: TelemetryPageProps) {
  const toaFloors = catalog?.toa_floors ?? [];
  const resonators = catalog?.resonators ?? [];
  const defaultFloor: ToaFloorDefinition | undefined = toaFloors[0];

  const [capabilities, setCapabilities] = useState<PlatformCapabilities | null>(null);
  const [capabilitiesHint, setCapabilitiesHint] = useState<string | null>(null);
  const [savedTeams, setSavedTeams] = useState<SavedTeam[]>([]);
  const [selectedTeamId, setSelectedTeamId] = useState<string>(activeTeamPreset?.teamId ?? "");

  const [selectedFloorId, setSelectedFloorId] = useState<string>(defaultFloor?.id ?? "");
  const [mode, setMode] = useState<EndgameMode>("Toa");
  const [whiwaTargetSInput, setWhiwaTargetSInput] = useState<string>("2250");
  const [bossHpInput, setBossHpInput] = useState<string>(
    defaultFloor ? String(defaultFloor.total_hp) : "2850000",
  );
  const [timeLimitInput, setTimeLimitInput] = useState<string>(
    defaultFloor ? String(defaultFloor.three_star_time_limit_secs) : "120",
  );
  const [theoreticalDpsInput, setTheoreticalDpsInput] = useState<string>("45000");
  const [targetRotationInput, setTargetRotationInput] = useState<string>("25");
  const [member1, setMember1] = useState<string>("Jinhsi");
  const [member2, setMember2] = useState<string>("Zhezhi");
  const [member3, setMember3] = useState<string>("Shorekeeper");
  const [keyboardLayout, setKeyboardLayoutState] = useState<KeyboardLayout>("Azerty");
  const [autoMode, setAutoMode] = useState<boolean>(true);

  // Capture source, HUD aspect ratio profile, ROI overrides & global hotkey settings
  const [captureTargets, setCaptureTargets] = useState<CaptureTargetInfo[]>([]);
  const [isLoadingTargets, setIsLoadingTargets] = useState<boolean>(false);
  const [captureTarget, setCaptureTarget] = useState<string>("auto");
  const [hudProfile, setHudProfile] = useState<HudProfileId>("16:9");
  const [activeHotkeys, setActiveHotkeys] = useState<HotkeyConfig>(DEFAULT_HOTKEY_CONFIG);
  const [hotkeysForm, setHotkeysForm] = useState<HotkeyConfig>(DEFAULT_HOTKEY_CONFIG);
  const [timerRoiDraft, setTimerRoiDraft] = useState<RoiDraft>(() =>
    rectToRoiDraft(DEFAULT_HUD_ROIS["16:9"].stage_timer),
  );
  const [echoRoiDraft, setEchoRoiDraft] = useState<RoiDraft>(() =>
    rectToRoiDraft(DEFAULT_HUD_ROIS["16:9"].echo_details_panel),
  );
  const [timerRoiCustomized, setTimerRoiCustomized] = useState<boolean>(false);
  const [echoRoiCustomized, setEchoRoiCustomized] = useState<boolean>(false);
  const [isSavingSettings, setIsSavingSettings] = useState<boolean>(false);
  const [settingsSuccess, setSettingsSuccess] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<IpcError | null>(null);
  const [isTestingCapture, setIsTestingCapture] = useState<boolean>(false);
  const [captureDiag, setCaptureDiag] = useState<CaptureDiagnosticsResult | null>(null);
  const [captureDiagError, setCaptureDiagError] = useState<IpcError | null>(null);
  const captureSettingsDetailsRef = useRef<HTMLDetailsElement>(null);

  // Overlay HUD appearance settings
  const [overlaySettingsForm, setOverlaySettingsForm] =
    useState<OverlaySettings>(DEFAULT_OVERLAY_SETTINGS);
  const [isSavingOverlaySettings, setIsSavingOverlaySettings] = useState<boolean>(false);
  const [overlaySettingsSuccess, setOverlaySettingsSuccess] = useState<string | null>(null);
  const [overlaySettingsError, setOverlaySettingsError] = useState<IpcError | null>(null);

  const [isLiveRunning, setIsLiveRunning] = useState<boolean>(false);
  const [liveSnapshot, setLiveSnapshot] = useState<LiveOverlaySnapshot | null>(initialLiveSnapshot);
  const [isStartingLive, setIsStartingLive] = useState<boolean>(false);
  const [isRunningDemo, setIsRunningDemo] = useState<boolean>(false);
  const [actionError, setActionError] = useState<IpcError | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const [report, setReport] = useState<RunDiagnosticReport | null>(initialReport);
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [openingRunId, setOpeningRunId] = useState<string | null>(null);
  const [deletingRunId, setDeletingRunId] = useState<string | null>(null);
  const [combatRuns, setCombatRuns] = useState<CombatRunRecord[]>([]);
  const [isLoadingRuns, setIsLoadingRuns] = useState<boolean>(false);
  const [runsError, setRunsError] = useState<IpcError | null>(null);

  // Side-by-side 2-run comparator
  const [compareRunAId, setCompareRunAId] = useState<string>("");
  const [compareRunBId, setCompareRunBId] = useState<string>("");
  const [isComparingRuns, setIsComparingRuns] = useState<boolean>(false);
  const [compareError, setCompareError] = useState<IpcError | null>(null);
  const [comparison, setComparison] = useState<RunComparisonState | null>(null);
  const reportCacheRef = useRef<Map<string, RunDiagnosticReport>>(new Map());

  useEffect(() => {
    if (!selectedFloorId && toaFloors.length > 0) {
      const first = toaFloors[0];
      setSelectedFloorId(first.id);
      setBossHpInput(String(first.total_hp));
      setTimeLimitInput(String(first.three_star_time_limit_secs));
    }
  }, [selectedFloorId, toaFloors]);

  useEffect(() => {
    if (!activeTeamPreset) {
      return;
    }
    setSelectedTeamId(activeTeamPreset.teamId);
    if (activeTeamPreset.floorId) {
      setSelectedFloorId(activeTeamPreset.floorId);
      const matched = toaFloors.find((floor) => floor.id === activeTeamPreset.floorId);
      if (matched) {
        setBossHpInput(String(matched.total_hp));
        setTimeLimitInput(String(matched.three_star_time_limit_secs));
      }
    }
    setTheoreticalDpsInput(String(Math.round(activeTeamPreset.theoreticalTeamDps)));
    setTargetRotationInput(String(activeTeamPreset.targetRotationSecs));
    setMember1(activeTeamPreset.memberNames[0]);
    setMember2(activeTeamPreset.memberNames[1]);
    setMember3(activeTeamPreset.memberNames[2]);
  }, [activeTeamPreset, toaFloors]);

  const refreshRuns = useCallback(async () => {
    setIsLoadingRuns(true);
    setRunsError(null);
    try {
      const items = await onListCombatRuns(20);
      setCombatRuns(items);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setRunsError(parsed);
      }
    } finally {
      setIsLoadingRuns(false);
    }
  }, [onListCombatRuns]);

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
  }, [combatRuns]);

  const loadRunReportCached = useCallback(
    async (id: string): Promise<RunDiagnosticReport> => {
      const cached = reportCacheRef.current.get(id);
      if (cached) {
        return cached;
      }
      const fetched = await onGetCombatRunReport(id);
      reportCacheRef.current.set(id, fetched);
      return fetched;
    },
    [onGetCombatRunReport],
  );

  const handleExportMarkdown = () => {
    if (!report) {
      return;
    }
    const filename = buildReportExportFilename(report, "md");
    const markdown = formatRunReportMarkdown(report);
    const downloaded = triggerTextFileDownload(filename, markdown, "text/markdown;charset=utf-8");
    setExportStatus(
      downloaded
        ? `Rapport Markdown exporté (${filename}).`
        : `Rapport Markdown généré (${filename}) — téléchargement indisponible dans cet environnement.`,
    );
  };

  const handleExportCsv = () => {
    if (!report) {
      return;
    }
    const filename = buildReportExportFilename(report, "csv");
    const csv = formatRunReportCsv(report);
    const downloaded = triggerTextFileDownload(filename, csv, "text/csv;charset=utf-8");
    setExportStatus(
      downloaded
        ? `Timeline CSV exportée (${filename}).`
        : `Timeline CSV générée (${filename}) — téléchargement indisponible dans cet environnement.`,
    );
  };

  const handleOpenRun = async (run: CombatRunRecord) => {
    setRunsError(null);
    setExportStatus(null);
    setOpeningRunId(run.id);
    try {
      const loaded = await loadRunReportCached(run.id);
      setReport(loaded);
      setActiveRunId(run.id);
      setStatusMessage(`Run historique ouvert (${loaded.floor_name}).`);
    } catch (err) {
      setRunsError(parseIpcError(err));
    } finally {
      setOpeningRunId(null);
    }
  };

  const handleDeleteRun = async (run: CombatRunRecord) => {
    setRunsError(null);
    setDeletingRunId(run.id);
    try {
      await onDeleteCombatRun(run.id);
      reportCacheRef.current.delete(run.id);
      if (activeRunId === run.id) {
        setActiveRunId(null);
      }
      if (comparison && (comparison.runAId === run.id || comparison.runBId === run.id)) {
        setComparison(null);
      }
      await refreshRuns();
    } catch (err) {
      setRunsError(parseIpcError(err));
    } finally {
      setDeletingRunId(null);
    }
  };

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
        loadRunReportCached(compareRunAId),
        loadRunReportCached(compareRunBId),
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

  const refreshCaptureTargets = useCallback(async () => {
    setIsLoadingTargets(true);
    try {
      const targets = await onListCaptureTargets();
      setCaptureTargets(targets);
    } catch {
      // Non-blocking outside desktop runtime.
    } finally {
      setIsLoadingTargets(false);
    }
  }, [onListCaptureTargets]);

  useEffect(() => {
    let active = true;
    onGetCaptureCapabilities()
      .then((caps) => {
        if (active) {
          setCapabilities(caps);
          setCapabilitiesHint(null);
        }
      })
      .catch((err) => {
        if (!active) {
          return;
        }
        const parsed = parseIpcError(err);
        setCapabilitiesHint(
          parsed.code === "TAURI_UNAVAILABLE"
            ? "Mode aperçu navigateur : capacités capture/OCR indisponibles hors runtime desktop."
            : `Capacités indisponibles (${parsed.code}) : ${parsed.message}`,
        );
      });

    onGetKeyboardLayout()
      .then((savedLayout) => {
        if (active && (savedLayout === "Azerty" || savedLayout === "Qwerty")) {
          setKeyboardLayoutState(savedLayout);
        }
      })
      .catch(() => {
        // Keep default "Azerty" outside Tauri or if reading layout fails.
      });

    onGetCaptureSettings()
      .then((loaded) => {
        if (active) {
          const nextProfile: HudProfileId = loaded.hud_profile === "21:9" ? "21:9" : "16:9";
          setCaptureTarget(loaded.capture_target || "auto");
          setHudProfile(nextProfile);
          setActiveHotkeys(loaded.hotkeys);
          setHotkeysForm(loaded.hotkeys);
          const loadedTimer = loaded.roi_overrides?.stage_timer ?? null;
          const loadedEcho = loaded.roi_overrides?.echo_details_panel ?? null;
          setTimerRoiCustomized(loadedTimer !== null);
          setEchoRoiCustomized(loadedEcho !== null);
          setTimerRoiDraft(
            rectToRoiDraft(loadedTimer ?? DEFAULT_HUD_ROIS[nextProfile].stage_timer),
          );
          setEchoRoiDraft(
            rectToRoiDraft(loadedEcho ?? DEFAULT_HUD_ROIS[nextProfile].echo_details_panel),
          );
        }
      })
      .catch(() => {
        // Keep default capture settings outside Tauri.
      });

    onGetOverlaySettings()
      .then((loaded) => {
        if (active) {
          setOverlaySettingsForm(loaded);
        }
      })
      .catch(() => {
        // Keep default overlay settings outside Tauri.
      });

    onListTeams()
      .then((items) => {
        if (active) {
          setSavedTeams(items);
        }
      })
      .catch(() => {
        // Non-blocking outside desktop runtime.
      });

    void refreshCaptureTargets();
    void refreshRuns();

    return () => {
      active = false;
    };
  }, [
    onGetCaptureCapabilities,
    onGetCaptureSettings,
    onGetKeyboardLayout,
    onGetOverlaySettings,
    onListTeams,
    refreshCaptureTargets,
    refreshRuns,
  ]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenStatus: (() => void) | null = null;
    let unlistenCompleted: (() => void) | null = null;
    let unlistenTick: (() => void) | null = null;
    let unlistenHotkeys: (() => void) | null = null;
    let unlistenOverlaySettings: (() => void) | null = null;

    void listen<HotkeyConfig>(SETTINGS_HOTKEYS_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setActiveHotkeys(event.payload);
        setHotkeysForm(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenHotkeys = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<OverlaySettings>(SETTINGS_OVERLAY_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setOverlaySettingsForm(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenOverlaySettings = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<TelemetryStatusChangedPayload>(TELEMETRY_STATUS_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setIsLiveRunning(event.payload.running);
        if (!event.payload.running) {
          setLiveSnapshot(null);
        }
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenStatus = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<LiveOverlaySnapshot>(TELEMETRY_OVERLAY_TICK_EVENT, (event) => {
      if (!cancelled) {
        setLiveSnapshot(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenTick = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<RunDiagnosticReport>(TELEMETRY_RUN_COMPLETED_EVENT, (event) => {
      if (!cancelled) {
        setReport(event.payload);
        setActiveRunId(null);
        setStatusMessage(
          `Run terminé (${event.payload.floor_name}) : rapport post-run mis à jour.`,
        );
        void refreshRuns();
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenCompleted = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    return () => {
      cancelled = true;
      unlistenStatus?.();
      unlistenTick?.();
      unlistenCompleted?.();
      unlistenHotkeys?.();
      unlistenOverlaySettings?.();
    };
  }, [refreshRuns]);

  const handleFloorChange = (floorId: string) => {
    setSelectedFloorId(floorId);
    const matched = toaFloors.find((floor) => floor.id === floorId);
    if (matched) {
      setBossHpInput(String(matched.total_hp));
      setTimeLimitInput(String(matched.three_star_time_limit_secs));
    }
  };

  const handleSavedTeamChange = (teamId: string) => {
    setSelectedTeamId(teamId);
    const matched = savedTeams.find((team) => team.id === teamId);
    if (!matched) {
      return;
    }
    const resolveName = (memberId: string | undefined, fallback: string) => {
      if (!memberId) {
        return fallback;
      }
      return resonators.find((res) => res.id === memberId)?.name ?? memberId;
    };
    setTargetRotationInput(String(matched.target_rotation_secs));
    setMember1(resolveName(matched.member_ids[0], "Slot 1"));
    setMember2(resolveName(matched.member_ids[1], "Slot 2"));
    setMember3(resolveName(matched.member_ids[2], "Slot 3"));
  };

  const handleKeyboardLayoutChange = async (nextLayout: KeyboardLayout) => {
    setKeyboardLayoutState(nextLayout);
    setActionError(null);
    try {
      const saved = await onSetKeyboardLayout(nextLayout);
      if (saved === "Azerty" || saved === "Qwerty") {
        setKeyboardLayoutState(saved);
      }
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setActionError(parsed);
      }
    }
  };

  const handleHudProfileChange = (nextProfile: HudProfileId) => {
    setHudProfile(nextProfile);
    if (!timerRoiCustomized) {
      setTimerRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[nextProfile].stage_timer));
    }
    if (!echoRoiCustomized) {
      setEchoRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[nextProfile].echo_details_panel));
    }
  };

  const handleTimerRoiFieldChange = (field: keyof RoiDraft, value: string) => {
    setTimerRoiCustomized(true);
    setTimerRoiDraft((prev) => ({ ...prev, [field]: value }));
  };

  const handleEchoRoiFieldChange = (field: keyof RoiDraft, value: string) => {
    setEchoRoiCustomized(true);
    setEchoRoiDraft((prev) => ({ ...prev, [field]: value }));
  };

  const handleResetRoiDefaults = () => {
    setSettingsError(null);
    setSettingsSuccess(null);
    setTimerRoiCustomized(false);
    setEchoRoiCustomized(false);
    setTimerRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].stage_timer));
    setEchoRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].echo_details_panel));
  };

  const handleSaveCaptureSettings = async () => {
    setSettingsError(null);
    setSettingsSuccess(null);

    let stageTimerOverride: NormalizedRect | null = null;
    if (timerRoiCustomized) {
      const parsed = parseRoiDraftToRect(timerRoiDraft, "Timer");
      if ("code" in parsed) {
        setSettingsError(parsed);
        return;
      }
      stageTimerOverride = parsed;
    }

    let echoPanelOverride: NormalizedRect | null = null;
    if (echoRoiCustomized) {
      const parsed = parseRoiDraftToRect(echoRoiDraft, "Panneau Écho");
      if ("code" in parsed) {
        setSettingsError(parsed);
        return;
      }
      echoPanelOverride = parsed;
    }

    const roiOverrides: RoiOverrides = {
      stage_timer: stageTimerOverride,
      echo_details_panel: echoPanelOverride,
    };

    setIsSavingSettings(true);
    try {
      const saved = await onUpdateCaptureSettings({
        capture_target: captureTarget,
        hud_profile: hudProfile,
        hotkeys: {
          toggle_run: hotkeysForm.toggle_run.trim(),
          toggle_overlay: hotkeysForm.toggle_overlay.trim(),
          toggle_overlay_lock: hotkeysForm.toggle_overlay_lock.trim(),
          scan_echo: hotkeysForm.scan_echo.trim(),
        },
        roi_overrides: roiOverrides,
      });
      const savedProfile: HudProfileId = saved.hud_profile === "21:9" ? "21:9" : "16:9";
      setCaptureTarget(saved.capture_target);
      setHudProfile(savedProfile);
      setActiveHotkeys(saved.hotkeys);
      setHotkeysForm(saved.hotkeys);
      const savedTimer = saved.roi_overrides?.stage_timer ?? null;
      const savedEcho = saved.roi_overrides?.echo_details_panel ?? null;
      setTimerRoiCustomized(savedTimer !== null);
      setEchoRoiCustomized(savedEcho !== null);
      setTimerRoiDraft(rectToRoiDraft(savedTimer ?? DEFAULT_HUD_ROIS[savedProfile].stage_timer));
      setEchoRoiDraft(
        rectToRoiDraft(savedEcho ?? DEFAULT_HUD_ROIS[savedProfile].echo_details_panel),
      );
      onHotkeysChanged?.(saved.hotkeys);
      setSettingsSuccess(
        `Paramètres enregistrés : profil HUD ${saved.hud_profile}, raccourcis globaux appliqués.`,
      );
    } catch (err) {
      setSettingsError(parseIpcError(err));
    } finally {
      setIsSavingSettings(false);
    }
  };

  const handleTestCaptureDiagnostics = async () => {
    setCaptureDiagError(null);
    setIsTestingCapture(true);
    if (captureSettingsDetailsRef.current) {
      captureSettingsDetailsRef.current.open = true;
    }
    try {
      const diag = await onTestCaptureDiagnostics();
      setCaptureDiag(diag);
    } catch (err) {
      setCaptureDiagError(parseIpcError(err));
    } finally {
      setIsTestingCapture(false);
    }
  };

  const handleSaveOverlaySettings = async () => {
    setOverlaySettingsError(null);
    setOverlaySettingsSuccess(null);
    setIsSavingOverlaySettings(true);
    try {
      const saved = await onUpdateOverlaySettings(overlaySettingsForm);
      setOverlaySettingsForm(saved);
      setOverlaySettingsSuccess(
        `Apparence de l'Overlay appliquée (opacité ${Math.round(saved.opacity * 100)}%${saved.compact ? ", mode compact" : ""}).`,
      );
    } catch (err) {
      setOverlaySettingsError(parseIpcError(err));
    } finally {
      setIsSavingOverlaySettings(false);
    }
  };

  const handleRunDemoSimulation = async () => {
    setActionError(null);
    setStatusMessage(null);
    setIsRunningDemo(true);
    try {
      const parsedTheoretical = Number(theoreticalDpsInput);
      const effectiveTheoretical =
        Number.isFinite(parsedTheoretical) && parsedTheoretical > 0 ? parsedTheoretical : null;
      const result = await onRunDemoTelemetrySimulation(
        selectedFloorId || null,
        effectiveTheoretical,
      );
      setReport(result);
      setActiveRunId(null);
      setStatusMessage(
        `Simulation Démo ToA terminée (${result.floor_name}) : rapport Build vs Skill généré et enregistré dans SQLite.`,
      );
      await refreshRuns();
    } catch (err) {
      setActionError(parseIpcError(err));
    } finally {
      setIsRunningDemo(false);
    }
  };

  const handleStartLive = async () => {
    setActionError(null);
    setStatusMessage(null);

    const bossHp = Number(bossHpInput);
    const timeLimit = Number(timeLimitInput);
    const theoreticalDps = Number(theoreticalDpsInput);
    const targetRotation = Number(targetRotationInput);

    if (!Number.isFinite(targetRotation) || targetRotation <= 0) {
      setActionError({
        code: "INVALID_INPUT",
        message: "La durée de rotation cible doit être un nombre strictement positif.",
      });
      return;
    }

    const matchedFloor = toaFloors.find((floor) => floor.id === selectedFloorId);
    const parsedWhiwaTargetS = Math.round(Number(whiwaTargetSInput));
    const effectiveWhiwaTargetS =
      mode === "WhiWa"
        ? Number.isFinite(parsedWhiwaTargetS) && parsedWhiwaTargetS > 0
          ? parsedWhiwaTargetS
          : 2250
        : null;
    const request: StartLiveTelemetryRequest = {
      mode,
      floor_id: mode === "Toa" ? selectedFloorId || null : null,
      floor_name:
        mode === "WhiWa"
          ? "Whimpering Wastes"
          : matchedFloor
            ? `${matchedFloor.tower} F${matchedFloor.floor} (${matchedFloor.boss_name})`
            : null,
      team_id: selectedTeamId || null,
      total_boss_hp: mode === "Toa" && Number.isFinite(bossHp) && bossHp > 0 ? bossHp : null,
      three_star_time_limit_secs:
        Number.isFinite(timeLimit) && timeLimit > 0 ? timeLimit : mode === "WhiWa" ? 120 : null,
      theoretical_team_dps:
        Number.isFinite(theoreticalDps) && theoreticalDps > 0 ? theoreticalDps : null,
      target_rotation_secs: targetRotation,
      member_names: [
        member1.trim() || "Slot 1",
        member2.trim() || "Slot 2",
        member3.trim() || "Slot 3",
      ],
      auto_mode: autoMode,
      keyboard_layout: keyboardLayout,
      whiwa_target_s_score: effectiveWhiwaTargetS,
    };

    setIsStartingLive(true);
    try {
      const started = await onStartLiveTelemetry(request);
      setIsLiveRunning(true);
      if (started) {
        setLiveSnapshot(null);
        setStatusMessage("Capture live 0-Touch démarrée : l'overlay reçoit les ticks temps réel.");
      } else {
        setStatusMessage(
          "Une capture live est déjà en cours — cliquez sur « Arrêter & Analyser » pour générer le rapport.",
        );
      }
    } catch (err) {
      setActionError(parseIpcError(err));
      setIsLiveRunning(false);
    } finally {
      setIsStartingLive(false);
    }
  };

  const handleStopLive = async () => {
    setActionError(null);
    setStatusMessage(null);
    setIsStartingLive(true);
    try {
      const diagnostic = await onStopLiveTelemetry();
      setIsLiveRunning(false);
      setLiveSnapshot(null);
      if (diagnostic) {
        setReport(diagnostic);
        setActiveRunId(null);
        setStatusMessage("Capture arrêtée : rapport post-run Build vs Skill généré.");
      } else {
        setStatusMessage("Capture arrêtée (aucun échantillon de combat suffisant enregistré).");
      }
      await refreshRuns();
    } catch (err) {
      setActionError(parseIpcError(err));
    } finally {
      setIsStartingLive(false);
    }
  };

  const isLiveReady = Boolean(
    capabilities?.screen_capture_available && capabilities.input_polling_available,
  );
  const captureUnavailableOnPlatform = capabilities !== null && !isLiveReady;
  const selectedFloor = toaFloors.find((floor) => floor.id === selectedFloorId);

  const verdictMeta = report ? VERDICT_META[report.verdict] : null;
  const showLiveStrip = isLiveRunning || liveSnapshot !== null;
  const livePhaseMeta = getLivePhaseMeta(liveSnapshot?.status ?? (autoMode ? "WAITING" : "ACTIVE"));
  const liveElapsedSecs =
    liveSnapshot && Number.isFinite(liveSnapshot.elapsed_secs) ? liveSnapshot.elapsed_secs : 0;
  const liveActiveSlot =
    liveSnapshot && liveSnapshot.active_slot >= 1 && liveSnapshot.active_slot <= 3
      ? liveSnapshot.active_slot
      : 1;
  const liveBossHpLabel =
    liveSnapshot?.boss_hp_pct !== null &&
    liveSnapshot?.boss_hp_pct !== undefined &&
    Number.isFinite(liveSnapshot.boss_hp_pct)
      ? `${liveSnapshot.boss_hp_pct.toFixed(1)}%`
      : "--";
  const liveInputCount = liveSnapshot?.input_count ?? 0;
  const liveTimerLabel = formatStageTimer(liveSnapshot?.timer_remaining_secs);
  const rawTimerOcrTrimmed = liveSnapshot?.raw_timer_ocr?.trim() ?? "";
  const liveRawTimerOcrDisplay = rawTimerOcrTrimmed ? `"${rawTimerOcrTrimmed}"` : "vide";

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="telemetry-controls-heading">
        <div className="section-header-row">
          <div>
            <h2 id="telemetry-controls-heading" className="card-title">
              Télémétrie 0-Touch &amp; Diagnostic « Build vs Skill »
            </h2>
            <p className="card-description">
              Comparez votre DPS observé en combat au DPS théorique de votre build et au seuil 3★
              ToA pour isoler instantanément les écarts d'exécution.
            </p>
          </div>

          <div className="telemetry-platform-stack">
            {capabilities ? (
              <>
                <span
                  className={isLiveReady ? "badge-zero-touch" : "badge-sonata"}
                  data-testid="platform-capabilities-badge"
                >
                  {isLiveReady
                    ? `${capabilities.os} DXGI/OCR/Inputs Ready ✅`
                    : `${capabilities.os} — Mode Démo / Replay ℹ️`}
                </span>
                {capabilities.os === "windows" && capabilities.is_elevated_admin === true && (
                  <span className="badge-zero-touch" data-testid="windows-admin-ok-pill">
                    Mode Admin OK
                  </span>
                )}
              </>
            ) : (
              <span className="badge-cost" data-testid="platform-capabilities-badge">
                Détection plateforme...
              </span>
            )}
          </div>
        </div>

        {capabilities?.os === "windows" && capabilities.is_elevated_admin === false && (
          <div className="warning-banner" role="alert" data-testid="windows-uipi-warning">
            <strong>Windows UIPI :</strong> WuWa Helper n'est pas lancé en Administrateur. Si
            Wuthering Waves tourne en Admin, relancez WuWa Helper en Administrateur pour que F7–F10
            et vos touches de combat fonctionnent en jeu.
          </div>
        )}

        {activeTeamPreset && (
          <div className="active-team-badge-row" data-testid="active-team-preset-badge">
            <span className="badge-sonata">
              Équipe active : {activeTeamPreset.teamName} (
              {formatNumber(Math.round(activeTeamPreset.theoreticalTeamDps), 0)} DPS théorique)
            </span>
          </div>
        )}

        <div
          className="hotkey-cheat-sheet"
          aria-label="Raccourcis clavier globaux"
          data-testid="telemetry-hotkey-bar"
        >
          <span className="hotkey-chip">
            <kbd>{activeHotkeys.toggle_run}</kbd> Démarrer / Arrêter Run
          </span>
          <span className="hotkey-chip">
            <kbd>{activeHotkeys.toggle_overlay}</kbd> Overlay
          </span>
          <span className="hotkey-chip">
            <kbd>{activeHotkeys.toggle_overlay_lock}</kbd> Déplacer / Verrouiller
          </span>
          <span className="hotkey-chip">
            <kbd>{activeHotkeys.scan_echo}</kbd> Scanner Écho
          </span>
          {capabilities?.notes && <span className="text-muted">{capabilities.notes}</span>}
          {!capabilities && capabilitiesHint && (
            <span className="text-muted">{capabilitiesHint}</span>
          )}
        </div>

        <details
          ref={captureSettingsDetailsRef}
          className="capture-settings-panel"
          data-testid="capture-settings-panel"
        >
          <summary>Paramètres Capture, Écran &amp; Raccourcis</summary>
          <div className="capture-settings-body">
            <div className="capture-settings-row">
              <div className="field capture-target-field">
                <label htmlFor="capture-target-select">Source de capture</label>
                <div className="capture-target-input-row">
                  <select
                    id="capture-target-select"
                    value={captureTarget}
                    onChange={(e) => setCaptureTarget(e.target.value)}
                  >
                    <option value="auto">Auto (Wuthering Waves / Écran principal)</option>
                    {captureTargets.map((target) => (
                      <option key={target.id} value={target.id}>
                        {target.kind === "monitor"
                          ? `Écran : ${target.title} (${target.width}×${target.height}${target.is_primary ? " · Principal" : ""})`
                          : `Fenêtre : ${target.title} (${target.width}×${target.height})`}
                      </option>
                    ))}
                    {captureTarget !== "auto" &&
                      !captureTargets.some((target) => target.id === captureTarget) && (
                        <option value={captureTarget}>Cible enregistrée ({captureTarget})</option>
                      )}
                  </select>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void refreshCaptureTargets()}
                    disabled={isLoadingTargets}
                  >
                    {isLoadingTargets ? "..." : "Actualiser"}
                  </button>
                </div>
              </div>

              <div className="field">
                <label htmlFor="capture-hud-profile">Profil HUD</label>
                <select
                  id="capture-hud-profile"
                  value={hudProfile}
                  onChange={(e) =>
                    handleHudProfileChange(e.target.value === "21:9" ? "21:9" : "16:9")
                  }
                >
                  <option value="16:9">16:9 (1920×1080 / 2560×1440)</option>
                  <option value="21:9">21:9 Ultrawide</option>
                </select>
              </div>
            </div>

            <div className="capture-hotkeys-section">
              <div className="capture-hotkeys-header">
                <span className="capture-hotkeys-title">Raccourcis globaux</span>
                <span className="text-muted">
                  Exemples : <code>F7</code>, <code>Ctrl+Shift+F7</code>, <code>Alt+F8</code>
                </span>
              </div>
              <div className="capture-hotkeys-grid">
                <div className="field">
                  <label htmlFor="hotkey-toggle-run">Run</label>
                  <input
                    id="hotkey-toggle-run"
                    type="text"
                    value={hotkeysForm.toggle_run}
                    placeholder="F7"
                    onChange={(e) =>
                      setHotkeysForm((prev) => ({ ...prev, toggle_run: e.target.value }))
                    }
                  />
                </div>
                <div className="field">
                  <label htmlFor="hotkey-toggle-overlay">Overlay</label>
                  <input
                    id="hotkey-toggle-overlay"
                    type="text"
                    value={hotkeysForm.toggle_overlay}
                    placeholder="F8"
                    onChange={(e) =>
                      setHotkeysForm((prev) => ({ ...prev, toggle_overlay: e.target.value }))
                    }
                  />
                </div>
                <div className="field">
                  <label htmlFor="hotkey-toggle-overlay-lock">Déplacer Overlay</label>
                  <input
                    id="hotkey-toggle-overlay-lock"
                    type="text"
                    value={hotkeysForm.toggle_overlay_lock}
                    placeholder="F9"
                    onChange={(e) =>
                      setHotkeysForm((prev) => ({ ...prev, toggle_overlay_lock: e.target.value }))
                    }
                  />
                </div>
                <div className="field">
                  <label htmlFor="hotkey-scan-echo">Scan Écho</label>
                  <input
                    id="hotkey-scan-echo"
                    type="text"
                    value={hotkeysForm.scan_echo}
                    placeholder="F10"
                    onChange={(e) =>
                      setHotkeysForm((prev) => ({ ...prev, scan_echo: e.target.value }))
                    }
                  />
                </div>
              </div>
            </div>

            <div className="roi-calibration-section" data-testid="capture-roi-calibration">
              <div className="capture-hotkeys-header">
                <span className="capture-hotkeys-title">
                  Calibration fine des zones ROI (Timer &amp; Écho)
                </span>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={handleResetRoiDefaults}
                  data-testid="reset-roi-defaults-btn"
                >
                  Réinitialiser les ROI par défaut
                </button>
              </div>

              <div className="roi-calibration-group">
                <div className="roi-calibration-group-header">
                  <span className="roi-calibration-group-label">Timer ROI (%)</span>
                  <span className="text-muted">
                    {timerRoiCustomized ? "Surcharge personnalisée" : `Défaut ${hudProfile}`}
                  </span>
                </div>
                <div className="roi-calibration-grid">
                  <div className="field">
                    <label htmlFor="roi-timer-x">Timer X (%)</label>
                    <input
                      id="roi-timer-x"
                      type="number"
                      min={0}
                      max={99}
                      step="0.5"
                      value={timerRoiDraft.x}
                      onChange={(e) => handleTimerRoiFieldChange("x", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-timer-y">Timer Y (%)</label>
                    <input
                      id="roi-timer-y"
                      type="number"
                      min={0}
                      max={99}
                      step="0.5"
                      value={timerRoiDraft.y}
                      onChange={(e) => handleTimerRoiFieldChange("y", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-timer-w">Timer Largeur (%)</label>
                    <input
                      id="roi-timer-w"
                      type="number"
                      min={1}
                      max={100}
                      step="0.5"
                      value={timerRoiDraft.w}
                      onChange={(e) => handleTimerRoiFieldChange("w", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-timer-h">Timer Hauteur (%)</label>
                    <input
                      id="roi-timer-h"
                      type="number"
                      min={1}
                      max={100}
                      step="0.5"
                      value={timerRoiDraft.h}
                      onChange={(e) => handleTimerRoiFieldChange("h", e.target.value)}
                    />
                  </div>
                </div>
              </div>

              <div className="roi-calibration-group">
                <div className="roi-calibration-group-header">
                  <span className="roi-calibration-group-label">Panneau Écho ROI (%)</span>
                  <span className="text-muted">
                    {echoRoiCustomized ? "Surcharge personnalisée" : `Défaut ${hudProfile}`}
                  </span>
                </div>
                <div className="roi-calibration-grid">
                  <div className="field">
                    <label htmlFor="roi-echo-x">Écho X (%)</label>
                    <input
                      id="roi-echo-x"
                      type="number"
                      min={0}
                      max={99}
                      step="0.5"
                      value={echoRoiDraft.x}
                      onChange={(e) => handleEchoRoiFieldChange("x", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-echo-y">Écho Y (%)</label>
                    <input
                      id="roi-echo-y"
                      type="number"
                      min={0}
                      max={99}
                      step="0.5"
                      value={echoRoiDraft.y}
                      onChange={(e) => handleEchoRoiFieldChange("y", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-echo-w">Écho Largeur (%)</label>
                    <input
                      id="roi-echo-w"
                      type="number"
                      min={1}
                      max={100}
                      step="0.5"
                      value={echoRoiDraft.w}
                      onChange={(e) => handleEchoRoiFieldChange("w", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roi-echo-h">Écho Hauteur (%)</label>
                    <input
                      id="roi-echo-h"
                      type="number"
                      min={1}
                      max={100}
                      step="0.5"
                      value={echoRoiDraft.h}
                      onChange={(e) => handleEchoRoiFieldChange("h", e.target.value)}
                    />
                  </div>
                </div>
              </div>
            </div>

            <div className="capture-settings-actions">
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => void handleSaveCaptureSettings()}
                disabled={isSavingSettings}
              >
                {isSavingSettings ? "Enregistrement..." : "Enregistrer les paramètres"}
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => void handleTestCaptureDiagnostics()}
                disabled={isTestingCapture}
              >
                {isTestingCapture ? "Capture en cours..." : "Tester la capture (Aperçu Timer)"}
              </button>
            </div>

            {settingsSuccess && (
              <div
                className="success-banner"
                aria-live="polite"
                data-testid="capture-settings-success"
              >
                {settingsSuccess}
              </div>
            )}

            {settingsError && (
              <div className="error-banner" role="alert" data-testid="capture-settings-error">
                <span className="error-code">{settingsError.code}</span>
                <span>{settingsError.message}</span>
              </div>
            )}

            {captureDiagError && (
              <div className="error-banner" role="alert" data-testid="capture-diagnostics-error">
                <span className="error-code">{captureDiagError.code}</span>
                <span>{captureDiagError.message}</span>
              </div>
            )}

            {captureDiag && (
              <div className="capture-diagnostics-card" data-testid="capture-diagnostics-preview">
                <div className="capture-diagnostics-header">
                  <strong>Diagnostic visuel de capture</strong>
                  <span className="text-muted">
                    Cible : <code>{captureDiag.capture_target}</code> · HUD{" "}
                    <code>{captureDiag.hud_profile}</code>
                    {captureDiag.timer_roi && (
                      <>
                        {" "}
                        · ROI{" "}
                        <code>
                          X {formatRoiPercent(captureDiag.timer_roi.x)}% · Y{" "}
                          {formatRoiPercent(captureDiag.timer_roi.y)}% ·{" "}
                          {formatRoiPercent(captureDiag.timer_roi.w)}%×
                          {formatRoiPercent(captureDiag.timer_roi.h)}%
                        </code>
                      </>
                    )}
                  </span>
                </div>

                {captureDiag.is_likely_black_frame && (
                  <div
                    className="warning-banner"
                    role="alert"
                    data-testid="capture-black-frame-warning"
                  >
                    ⚠️ Écran noir détecté ! Vérifiez que le jeu tourne en mode Fenêtré sans bordure
                    (Borderless) ou sélectionnez directement votre Écran dans « Source de capture ».
                  </div>
                )}

                <div className="capture-diagnostics-metrics">
                  <div className="capture-diagnostics-metric">
                    <span className="telemetry-live-metric-label">Résolution</span>
                    <strong data-testid="diag-resolution">
                      {captureDiag.frame_width}×{captureDiag.frame_height}
                    </strong>
                  </div>
                  <div className="capture-diagnostics-metric">
                    <span className="telemetry-live-metric-label">Luminosité moyenne</span>
                    <strong data-testid="diag-brightness">
                      {captureDiag.mean_brightness.toFixed(1)} / 255
                    </strong>
                  </div>
                  <div className="capture-diagnostics-metric">
                    <span className="telemetry-live-metric-label">OCR Timer brut</span>
                    <strong data-testid="diag-raw-timer-ocr">
                      {captureDiag.raw_timer_ocr?.trim()
                        ? `"${captureDiag.raw_timer_ocr.trim()}"`
                        : "vide"}
                    </strong>
                  </div>
                  <div className="capture-diagnostics-metric">
                    <span className="telemetry-live-metric-label">Timer parsé</span>
                    <strong data-testid="diag-parsed-timer">
                      {formatStageTimer(captureDiag.parsed_timer_secs)}
                    </strong>
                  </div>
                </div>

                <div className="capture-diagnostics-previews">
                  <figure className="capture-diagnostics-figure">
                    <figcaption>Zone Timer brute (stage_timer)</figcaption>
                    <img
                      src={captureDiag.timer_crop_png_base64}
                      alt="Aperçu brut de la zone Timer capturée"
                      className="capture-diagnostics-img"
                      data-testid="diag-timer-crop-img"
                    />
                  </figure>
                  <figure className="capture-diagnostics-figure">
                    <figcaption>Filtre B&amp;W envoyé à l'OCR</figcaption>
                    <img
                      src={captureDiag.timer_bw_png_base64}
                      alt="Aperçu noir et blanc du Timer envoyé à l'OCR"
                      className="capture-diagnostics-img"
                      data-testid="diag-timer-bw-img"
                    />
                  </figure>
                </div>
              </div>
            )}
          </div>
        </details>

        <details className="overlay-settings-panel" data-testid="overlay-settings-panel">
          <summary>Apparence de l'Overlay HUD</summary>
          <div className="capture-settings-body">
            <div className="overlay-settings-top-row">
              <div className="field">
                <label htmlFor="overlay-opacity-slider">
                  Opacité de l'Overlay :{" "}
                  <strong data-testid="overlay-opacity-readout">
                    {Math.round(overlaySettingsForm.opacity * 100)}%
                  </strong>
                </label>
                <input
                  id="overlay-opacity-slider"
                  type="range"
                  min={45}
                  max={100}
                  step={1}
                  value={Math.round(overlaySettingsForm.opacity * 100)}
                  onChange={(e) => {
                    const pct = Number(e.target.value);
                    setOverlaySettingsForm((prev) => ({
                      ...prev,
                      opacity: Math.round(pct) / 100,
                    }));
                  }}
                />
              </div>

              <label className="telemetry-checkbox-label" htmlFor="overlay-compact-mode">
                <input
                  id="overlay-compact-mode"
                  type="checkbox"
                  checked={overlaySettingsForm.compact}
                  onChange={(e) =>
                    setOverlaySettingsForm((prev) => ({
                      ...prev,
                      compact: e.target.checked,
                    }))
                  }
                />
                <span>Mode compact</span>
              </label>
            </div>

            <div className="overlay-toggles-section">
              <span className="capture-hotkeys-title">Métriques affichées sur l'Overlay</span>
              <div className="overlay-toggles-grid">
                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-pace">
                  <input
                    id="overlay-toggle-pace"
                    type="checkbox"
                    checked={overlaySettingsForm.show_pace}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_pace: e.target.checked,
                      }))
                    }
                  />
                  <span>Pace 3★</span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-dps">
                  <input
                    id="overlay-toggle-dps"
                    type="checkbox"
                    checked={overlaySettingsForm.show_dps}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_dps: e.target.checked,
                      }))
                    }
                  />
                  <span>Rolling DPS</span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-boss-hp">
                  <input
                    id="overlay-toggle-boss-hp"
                    type="checkbox"
                    checked={overlaySettingsForm.show_boss_hp}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_boss_hp: e.target.checked,
                      }))
                    }
                  />
                  <span>HP Boss</span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-rotation">
                  <input
                    id="overlay-toggle-rotation"
                    type="checkbox"
                    checked={overlaySettingsForm.show_rotation}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_rotation: e.target.checked,
                      }))
                    }
                  />
                  <span>Timer Rotation</span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-outro">
                  <input
                    id="overlay-toggle-outro"
                    type="checkbox"
                    checked={overlaySettingsForm.show_outro}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_outro: e.target.checked,
                      }))
                    }
                  />
                  <span>Buff Outro</span>
                </label>

                <label className="telemetry-checkbox-label" htmlFor="overlay-toggle-active-slot">
                  <input
                    id="overlay-toggle-active-slot"
                    type="checkbox"
                    checked={overlaySettingsForm.show_active_slot}
                    onChange={(e) =>
                      setOverlaySettingsForm((prev) => ({
                        ...prev,
                        show_active_slot: e.target.checked,
                      }))
                    }
                  />
                  <span>Slot Actif</span>
                </label>
              </div>
            </div>

            <div className="capture-settings-actions">
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => void handleSaveOverlaySettings()}
                disabled={isSavingOverlaySettings}
              >
                {isSavingOverlaySettings ? "Application..." : "Appliquer à l'Overlay"}
              </button>
            </div>

            {overlaySettingsSuccess && (
              <div
                className="success-banner"
                aria-live="polite"
                data-testid="overlay-settings-success"
              >
                {overlaySettingsSuccess}
              </div>
            )}

            {overlaySettingsError && (
              <div className="error-banner" role="alert" data-testid="overlay-settings-error">
                <span className="error-code">{overlaySettingsError.code}</span>
                <span>{overlaySettingsError.message}</span>
              </div>
            )}
          </div>
        </details>

        <div className="form-grid field-spaced">
          <div className="field field-span-2">
            <label htmlFor="telemetry-endgame-mode">Mode Endgame</label>
            <select
              id="telemetry-endgame-mode"
              value={mode}
              onChange={(e) => setMode(e.target.value === "WhiWa" ? "WhiWa" : "Toa")}
            >
              <option value="Toa">Tower of Adversity (ToA)</option>
              <option value="WhiWa">Whimpering Wastes (WhiWa)</option>
            </select>
          </div>

          {mode === "WhiWa" && (
            <div className="field field-span-2" data-testid="whiwa-target-score-control">
              <label htmlFor="telemetry-whiwa-target-s">Objectif Score S (WhiWa)</label>
              <div className="whiwa-target-input-row">
                <input
                  id="telemetry-whiwa-target-s"
                  type="number"
                  step="50"
                  min="1"
                  value={whiwaTargetSInput}
                  onChange={(e) => setWhiwaTargetSInput(e.target.value)}
                />
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setWhiwaTargetSInput("2250")}
                >
                  2250 (1 moitié)
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setWhiwaTargetSInput("4500")}
                >
                  4500 (2 moitiés)
                </button>
              </div>
            </div>
          )}

          {savedTeams.length > 0 && (
            <div className="field field-span-2">
              <label htmlFor="telemetry-saved-team">Équipe sauvegardée</label>
              <select
                id="telemetry-saved-team"
                value={selectedTeamId}
                onChange={(e) => handleSavedTeamChange(e.target.value)}
              >
                <option value="">Configuration manuelle</option>
                {savedTeams.map((team) => (
                  <option key={team.id} value={team.id}>
                    {team.name} ({team.target_rotation_secs}s)
                  </option>
                ))}
              </select>
            </div>
          )}

          <div className="field field-span-2">
            <label htmlFor="telemetry-toa-floor">Étage ToA (Benchmark)</label>
            {toaFloors.length > 0 ? (
              <select
                id="telemetry-toa-floor"
                value={selectedFloorId}
                onChange={(e) => handleFloorChange(e.target.value)}
              >
                {toaFloors.map((floor) => (
                  <option key={floor.id} value={floor.id}>
                    {floor.tower} F{floor.floor} — {floor.boss_name} (
                    {formatNumber(floor.total_hp, 0)} HP / {floor.three_star_time_limit_secs}s)
                  </option>
                ))}
              </select>
            ) : (
              <input
                id="telemetry-toa-floor"
                type="text"
                placeholder="ex. hazard-4"
                value={selectedFloorId}
                onChange={(e) => setSelectedFloorId(e.target.value)}
              />
            )}
          </div>

          <div className="field">
            <label htmlFor="telemetry-boss-hp">PV Totaux du Boss</label>
            <input
              id="telemetry-boss-hp"
              type="number"
              step="10000"
              value={bossHpInput}
              onChange={(e) => setBossHpInput(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-time-limit">Limite 3★ (s)</label>
            <input
              id="telemetry-time-limit"
              type="number"
              step="1"
              value={timeLimitInput}
              onChange={(e) => setTimeLimitInput(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-theoretical-dps">DPS Théorique de l'équipe</label>
            <input
              id="telemetry-theoretical-dps"
              type="number"
              step="500"
              value={theoreticalDpsInput}
              onChange={(e) => setTheoreticalDpsInput(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-target-rotation">Durée de rotation cible (s)</label>
            <input
              id="telemetry-target-rotation"
              type="number"
              step="0.5"
              value={targetRotationInput}
              onChange={(e) => setTargetRotationInput(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-member-1">Perso Slot 1 (Main DPS)</label>
            <input
              id="telemetry-member-1"
              type="text"
              value={member1}
              onChange={(e) => setMember1(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-member-2">Perso Slot 2 (Sub-DPS)</label>
            <input
              id="telemetry-member-2"
              type="text"
              value={member2}
              onChange={(e) => setMember2(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="telemetry-member-3">Perso Slot 3 (Support)</label>
            <input
              id="telemetry-member-3"
              type="text"
              value={member3}
              onChange={(e) => setMember3(e.target.value)}
            />
          </div>

          <div className="field field-span-2">
            <label htmlFor="telemetry-keyboard-layout">Clavier</label>
            <select
              id="telemetry-keyboard-layout"
              value={keyboardLayout}
              onChange={(e) => void handleKeyboardLayoutChange(e.target.value as KeyboardLayout)}
            >
              <option value="Azerty">AZERTY (A = Écho, E = Skill, R = Ult)</option>
              <option value="Qwerty">QWERTY (Q = Écho, E = Skill, R = Ult)</option>
            </select>
          </div>
        </div>

        {selectedFloor?.stage_buff_note && (
          <div className="stage-buff-note" data-testid="stage-buff-note">
            <strong>Buff d'étage :</strong> {selectedFloor.stage_buff_note}
          </div>
        )}

        <div className="telemetry-auto-mode-row">
          <label className="telemetry-checkbox-label" htmlFor="telemetry-auto-mode">
            <input
              id="telemetry-auto-mode"
              type="checkbox"
              checked={autoMode}
              onChange={(e) => setAutoMode(e.target.checked)}
            />
            <span>Mode Automatique (Auto-Start / Auto-Pause / Auto-Reset / Auto-Stop)</span>
          </label>
        </div>

        <div className="form-footer">
          {!isLiveRunning ? (
            <button
              type="button"
              className="btn"
              onClick={() => void handleStartLive()}
              disabled={isStartingLive || captureUnavailableOnPlatform}
              title={
                captureUnavailableOnPlatform
                  ? "CAPTURE_UNAVAILABLE sur cet OS : utilisez la Simulation Démo ToA"
                  : undefined
              }
            >
              {isStartingLive ? "Démarrage..." : "Démarrer Capture Live"}
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-danger"
              onClick={() => void handleStopLive()}
              disabled={isStartingLive}
            >
              {isStartingLive ? "Analyse..." : "Arrêter & Analyser"}
            </button>
          )}

          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleRunDemoSimulation()}
            disabled={isRunningDemo}
          >
            {isRunningDemo ? "Simulation en cours..." : "Lancer Simulation Démo ToA"}
          </button>

          {captureUnavailableOnPlatform && (
            <span className="badge-warn" data-testid="capture-unavailable-badge">
              CAPTURE_UNAVAILABLE sur {capabilities.os} — Démo &amp; Replay actifs
            </span>
          )}
        </div>

        {showLiveStrip && (
          <div
            className="telemetry-live-strip"
            aria-live="polite"
            data-testid="telemetry-live-status-strip"
          >
            <div className="telemetry-live-strip-header">
              <span className="telemetry-live-strip-title">Statut Capture Live</span>
              <div className="action-group">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => void handleTestCaptureDiagnostics()}
                  disabled={isTestingCapture}
                >
                  {isTestingCapture ? "Capture..." : "Aperçu Timer"}
                </button>
                <span
                  className={`telemetry-live-phase-badge ${livePhaseMeta.className}`}
                  data-testid="live-phase-badge"
                >
                  {livePhaseMeta.label}
                </span>
              </div>
            </div>
            <div className="telemetry-live-strip-metrics">
              <div className="telemetry-live-metric">
                <span className="telemetry-live-metric-label">Timer Stage</span>
                <strong className="telemetry-live-metric-value" data-testid="live-timer-read">
                  {liveTimerLabel}
                </strong>
                <span className="telemetry-live-metric-sub" data-testid="live-raw-timer-ocr">
                  OCR Timer: {liveRawTimerOcrDisplay}
                </span>
              </div>
              <div className="telemetry-live-metric">
                <span className="telemetry-live-metric-label">Écoulé</span>
                <strong className="telemetry-live-metric-value" data-testid="live-elapsed-secs">
                  {liveElapsedSecs.toFixed(1)}s
                </strong>
              </div>
              <div className="telemetry-live-metric">
                <span className="telemetry-live-metric-label">Inputs capturés</span>
                <strong className="telemetry-live-metric-value" data-testid="live-input-count">
                  {liveInputCount}
                </strong>
              </div>
              <div className="telemetry-live-metric">
                <span className="telemetry-live-metric-label">Slot actif</span>
                <strong className="telemetry-live-metric-value" data-testid="live-active-slot">
                  P{liveActiveSlot}
                </strong>
              </div>
              <div className="telemetry-live-metric">
                <span className="telemetry-live-metric-label">PV Boss</span>
                <strong className="telemetry-live-metric-value" data-testid="live-boss-hp">
                  {liveBossHpLabel}
                </strong>
              </div>
            </div>
          </div>
        )}

        {statusMessage && (
          <div className="success-banner" aria-live="polite">
            {statusMessage}
          </div>
        )}

        {actionError && (
          <div className="error-banner" role="alert">
            <span className="error-code">{actionError.code}</span>
            <span>{actionError.message}</span>
          </div>
        )}
      </section>

      {report && verdictMeta && (
        <section
          className="card card-wide"
          aria-labelledby="diagnostic-report-heading"
          data-testid="telemetry-diagnostic-report"
        >
          <div className={`telemetry-verdict-banner ${verdictMeta.bannerClass}`}>
            <div className="telemetry-verdict-top">
              <div>
                <h2 id="diagnostic-report-heading" className="card-title">
                  Diagnostic Post-Run — {report.floor_name}
                </h2>
                <p className="telemetry-verdict-summary">{report.summary_message}</p>
              </div>
              <div className="telemetry-verdict-right">
                <span
                  className={`telemetry-verdict-pill ${verdictMeta.pillClass}`}
                  data-testid="telemetry-verdict-badge"
                >
                  {verdictMeta.badge}
                </span>
                <div className="telemetry-export-actions" data-testid="report-export-actions">
                  <button type="button" className="btn btn-sm" onClick={handleExportMarkdown}>
                    Exporter Markdown (.md)
                  </button>
                  <button type="button" className="btn btn-sm" onClick={handleExportCsv}>
                    Exporter Timeline (.csv)
                  </button>
                </div>
              </div>
            </div>
            {exportStatus && (
              <div
                className="report-export-status"
                aria-live="polite"
                data-testid="report-export-status"
              >
                {exportStatus}
              </div>
            )}
          </div>

          {report.whiwa_summary && (
            <div className="whiwa-score-card" data-testid="whiwa-score-summary-card">
              <div className="whiwa-score-card-header">
                <div>
                  <span className="kv-label">Whimpering Wastes — Score &amp; Grade</span>
                  <h3 className="whiwa-score-card-title">
                    Score Final :{" "}
                    <span data-testid="whiwa-final-score">
                      {formatNumber(report.whiwa_summary.final_score, 0)} pts
                    </span>
                  </h3>
                </div>
                <span
                  className={`whiwa-grade-badge ${getWhiwaGradeClass(report.whiwa_summary.grade)}`}
                  data-testid="whiwa-grade-badge"
                >
                  {report.whiwa_summary.grade}
                </span>
              </div>

              <div className="whiwa-score-metrics-grid">
                <div className="result-tile">
                  <div className="result-label">Paliers S / SS / SSS</div>
                  <div className="result-value telemetry-value-compact" data-testid="whiwa-targets">
                    {formatNumber(report.whiwa_summary.target_s_score, 0)} /{" "}
                    {formatNumber(report.whiwa_summary.target_ss_score, 0)} /{" "}
                    {formatNumber(report.whiwa_summary.target_sss_score, 0)}
                  </div>
                </div>
                <div className="result-tile">
                  <div className="result-label">Rythme (Points / sec)</div>
                  <div
                    className="result-value telemetry-value-compact"
                    data-testid="whiwa-points-per-sec"
                  >
                    {report.whiwa_summary.points_per_sec.toFixed(1)} pts/s
                  </div>
                </div>
                <div className="result-tile">
                  <div className="result-label">Score Projeté</div>
                  <div
                    className="result-value telemetry-value-compact"
                    data-testid="whiwa-projected-score"
                  >
                    {formatNumber(report.whiwa_summary.projected_score, 0)} pts
                  </div>
                </div>
              </div>
            </div>
          )}

          <div className="telemetry-kpi-grid" data-testid="telemetry-kpi-grid">
            <div className="result-tile">
              <div className="result-label">DPS Observé</div>
              <div className="result-value">{formatNumber(report.observed_dps, 0)}</div>
            </div>
            <div className="result-tile">
              <div className="result-label">DPS Théorique</div>
              <div className="result-value">
                {report.theoretical_team_dps !== null
                  ? formatNumber(report.theoretical_team_dps, 0)
                  : "--"}
              </div>
            </div>
            <div className="result-tile">
              <div className="result-label">DPS Requis 3★</div>
              <div className="result-value">
                {report.required_dps !== null ? formatNumber(report.required_dps, 0) : "--"}
              </div>
            </div>
            <div className="result-tile">
              <div className="result-label">Efficacité %</div>
              <div className="result-value">
                {report.execution_efficiency_pct !== null
                  ? `${report.execution_efficiency_pct.toFixed(1)}%`
                  : "--"}
              </div>
            </div>
            <div className="result-tile">
              <div className="result-label">Rotation Moy. vs Cible</div>
              <div className="result-value telemetry-value-compact">
                {report.measured_avg_rotation_secs !== null
                  ? `${report.measured_avg_rotation_secs.toFixed(1)}s`
                  : "--"}{" "}
                <span className="text-muted">/ {report.target_rotation_secs.toFixed(1)}s</span>
              </div>
            </div>
            <div className="result-tile">
              <div className="result-label">Downtime</div>
              <div className="result-value telemetry-value-compact">
                {report.downtime_secs.toFixed(1)}s
              </div>
            </div>
            <div className="result-tile">
              <div className="result-label">Esquives</div>
              <div className="result-value telemetry-value-compact">{report.dodge_count}</div>
            </div>
          </div>

          <div className="telemetry-section-block">
            <h3 className="subsection-title">Courbe Temps Réel — PV Boss % &amp; DPS Observé</h3>
            <TelemetryTimelineChart
              timeline={report.timeline}
              requiredDps={report.required_dps}
              theoreticalDps={report.theoretical_team_dps}
            />
          </div>

          <div className="telemetry-section-block">
            <h3 className="subsection-title">Répartition du Temps Terrain (Field-Time)</h3>
            {report.field_shares.length === 0 ? (
              <p className="empty-state">Aucune donnée de répartition terrain disponible.</p>
            ) : (
              <div data-testid="field-time-ribbon">
                <div className="field-ribbon-track">
                  {report.field_shares.map((share) => (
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
                  {report.field_shares.map((share) => (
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
            )}
          </div>

          <div className="telemetry-section-block">
            <h3 className="subsection-title">
              Pistes d'amélioration détectées ({report.findings.length})
            </h3>
            {report.findings.length === 0 ? (
              <p className="empty-state">
                Aucune anomalie d'exécution majeure détectée sur ce run.
              </p>
            ) : (
              <div className="findings-grid" data-testid="telemetry-findings">
                {report.findings.map((finding: ExecutionFinding) => {
                  const meta = FINDING_META[finding.kind];
                  const severity = getSeverityMeta(finding.severity);
                  return (
                    <article
                      key={`${finding.kind}-${finding.metric_value.toFixed(2)}-${finding.target_value.toFixed(2)}`}
                      className="finding-card"
                    >
                      <div className="finding-card-header">
                        <h4 className="finding-card-title">{meta.title}</h4>
                        <span className={`finding-severity-pill ${severity.className}`}>
                          {severity.label}
                        </span>
                      </div>
                      <div className="finding-metrics-row">
                        <span>
                          Mesuré :{" "}
                          <strong>{formatFindingMetric(finding.metric_value, meta.unit)}</strong>
                        </span>
                        <span>
                          Cible :{" "}
                          <strong>{formatFindingMetric(finding.target_value, meta.unit)}</strong>
                        </span>
                      </div>
                      <p className="finding-card-message">{finding.message}</p>
                    </article>
                  );
                })}
              </div>
            )}
          </div>
        </section>
      )}

      <section className="card card-wide" aria-labelledby="combat-runs-history-heading">
        <div className="section-header-row">
          <div>
            <h2 id="combat-runs-history-heading" className="card-title">
              Historique des Runs SQLite ({combatRuns.length})
            </h2>
            <p className="card-description">
              Sessions live et simulations démo persistées localement pour suivre votre progression.
            </p>
          </div>
          <button
            type="button"
            className="btn"
            onClick={() => void refreshRuns()}
            disabled={isLoadingRuns}
          >
            {isLoadingRuns ? "Actualisation..." : "Actualiser"}
          </button>
        </div>

        {runsError && (
          <div className="error-banner" role="alert">
            <span className="error-code">{runsError.code}</span>
            <span>{runsError.message}</span>
          </div>
        )}

        {combatRuns.length === 0 ? (
          <p className="empty-state">
            Aucun run enregistré pour le moment. Lancez une simulation démo ToA ou une capture live.
          </p>
        ) : (
          <div className="runs-table-wrap" data-testid="combat-runs-history">
            <table className="runs-table">
              <thead>
                <tr>
                  <th>Date</th>
                  <th>Mode</th>
                  <th>Étage</th>
                  <th>Durée</th>
                  <th>DPS Observé / Requis</th>
                  <th>PV Boss Restants</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {combatRuns.map((run) => {
                  const isActiveRow = activeRunId === run.id;
                  const isBusyRow = openingRunId === run.id || deletingRunId === run.id;
                  return (
                    <tr
                      key={run.id}
                      className={isActiveRow ? "runs-row--active" : undefined}
                      data-active={isActiveRow ? "true" : "false"}
                      data-testid={`combat-run-row-${run.id}`}
                    >
                      <td>{formatRunTimestamp(run.created_at)}</td>
                      <td>
                        <span className="badge-sonata">{run.mode}</span>
                      </td>
                      <td>{run.floor_id ?? "--"}</td>
                      <td>{run.duration_secs.toFixed(1)}s</td>
                      <td>
                        <strong>{formatNumber(run.observed_dps, 0)}</strong>
                        <span className="text-muted">
                          {" "}
                          / {run.required_dps !== null ? formatNumber(run.required_dps, 0) : "--"}
                        </span>
                      </td>
                      <td>{run.boss_hp_remaining_pct.toFixed(1)}%</td>
                      <td className="runs-actions-cell">
                        <button
                          type="button"
                          className={`btn btn-sm ${isActiveRow ? "btn-primary" : ""}`}
                          onClick={() => void handleOpenRun(run)}
                          disabled={isBusyRow}
                        >
                          {openingRunId === run.id ? "Chargement..." : "Ouvrir"}
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm btn-danger"
                          aria-label={`Supprimer le run ${run.id}`}
                          onClick={() => void handleDeleteRun(run)}
                          disabled={isBusyRow}
                        >
                          {deletingRunId === run.id ? "..." : "Supprimer"}
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}

        {combatRuns.length >= 2 && <ProgressionTrendsPanel runs={combatRuns} />}
      </section>

      {combatRuns.length >= 2 && (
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
                  isComparingRuns ||
                  !compareRunAId ||
                  !compareRunBId ||
                  compareRunAId === compareRunBId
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
      )}
    </div>
  );
}
