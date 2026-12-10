import { listen } from "@tauri-apps/api/event";
import { type ChangeEvent, useCallback, useEffect, useRef, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { NavIcon } from "../../shared/WuWaIcons";
import {
  type CaptureDiagnosticsResult,
  type CaptureSettings,
  type CaptureTargetInfo,
  type CombatRunRecord,
  DEFAULT_HOTKEY_CONFIG,
  DEFAULT_HUD_ROIS,
  DEFAULT_OVERLAY_SETTINGS,
  type EchoCaptureDiagnosticsResult,
  type EndgameMode,
  type ExecutionFinding,
  type ExecutionFindingKind,
  type HotkeyConfig,
  type HudProfileId,
  type IpcError,
  type KeyboardLayout,
  type LiveOverlaySnapshot,
  type NormalizedRect,
  type OfflineImageDiagnosticResult,
  type OverlayHudMode,
  type OverlaySettings,
  type PlatformCapabilities,
  type RoiOverrides,
  type RosterCaptureDiagnosticsResult,
  type RunDiagnosticReport,
  type RuntimeStatus,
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
  diagnoseImageBase64,
  getCaptureCapabilities,
  getCaptureSettings,
  getCombatRunReport,
  getKeyboardLayout,
  getOverlaySettings,
  getRuntimeStatus,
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
  testEchoCaptureDiagnostics,
  testRosterCaptureDiagnostics,
  updateCaptureSettings,
  updateCombatRunNote,
  updateOverlaySettings,
} from "../../shared/ipc";
import { type TelemetryTeamPreset, formatNumber } from "../../shared/wuwaHelpers";
import { RunComparatorSection, VERDICT_META } from "./RunComparatorSection";
import {
  CombatCadenceChart,
  FieldTimeRibbon,
  ProgressionTrendsPanel,
  TelemetryTimelineChart,
  WhiwaScoreTimelineChart,
  formatRunTimestamp,
  hasBossHpTelemetry,
} from "./TelemetryCharts";
import {
  buildReportExportFilename,
  formatRunReportCsv,
  formatRunReportMarkdown,
} from "./reportExport";

export type TelemetrySubTabId = "report" | "history" | "settings";

export interface TelemetryPageProps {
  catalog?: StaticCatalogResponse | null;
  activeTeamPreset?: TelemetryTeamPreset | null;
  initialSubTab?: TelemetrySubTabId;
  initialReport?: RunDiagnosticReport | null;
  initialLiveSnapshot?: LiveOverlaySnapshot | null;
  onGetCaptureCapabilities?: () => Promise<PlatformCapabilities>;
  onListCaptureTargets?: () => Promise<CaptureTargetInfo[]>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onUpdateCaptureSettings?: (settings: CaptureSettings) => Promise<CaptureSettings>;
  onTestCaptureDiagnostics?: () => Promise<CaptureDiagnosticsResult>;
  onTestEchoCaptureDiagnostics?: () => Promise<EchoCaptureDiagnosticsResult>;
  onTestRosterCaptureDiagnostics?: () => Promise<RosterCaptureDiagnosticsResult>;
  onDiagnoseImageBase64?: (imageBase64: string) => Promise<OfflineImageDiagnosticResult>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onUpdateOverlaySettings?: (settings: OverlaySettings) => Promise<OverlaySettings>;
  onHotkeysChanged?: (hotkeys: HotkeyConfig) => void;
  onGetKeyboardLayout?: () => Promise<KeyboardLayout>;
  onSetKeyboardLayout?: (layout: KeyboardLayout) => Promise<KeyboardLayout>;
  onListCombatRuns?: (limit: number) => Promise<CombatRunRecord[]>;
  onGetCombatRunReport?: (id: string) => Promise<RunDiagnosticReport>;
  onDeleteCombatRun?: (id: string) => Promise<boolean>;
  onUpdateCombatRunNote?: (runId: string, note: string) => Promise<boolean>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onRunDemoTelemetrySimulation?: (
    floorId?: string | null,
    theoreticalTeamDps?: number | null,
  ) => Promise<RunDiagnosticReport>;
  onStartLiveTelemetry?: (request: StartLiveTelemetryRequest) => Promise<boolean>;
  onStopLiveTelemetry?: () => Promise<RunDiagnosticReport | null>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onRunsChanged?: (runs: CombatRunRecord[]) => void;
  onNotify?: NotifyToastFn;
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

const OVERLAY_HUD_MODE_OPTIONS: ReadonlyArray<{ id: OverlayHudMode; label: string }> = [
  { id: "auto", label: "Auto (recommandé)" },
  { id: "toa", label: "ToA" },
  { id: "whiwa", label: "WhiWa" },
  { id: "scan", label: "Scan" },
];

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

function formatHealthTimerMmSs(secs: number): string {
  const totalSecs = Math.max(0, Math.floor(secs + 1e-6));
  const minutes = Math.floor(totalSecs / 60);
  const seconds = totalSecs % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

function formatRunDuration(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) {
    return "--";
  }
  if (secs >= 60) {
    const totalSecs = Math.round(secs);
    const minutes = Math.floor(totalSecs / 60);
    const seconds = totalSecs % 60;
    return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
  }
  return `${secs.toFixed(1)}s`;
}

const DIAG_RAW_OCR_MAX_CHARS = 600;
const COPY_DIAG_FEEDBACK_MS = 3000;

function truncateDiagOcrText(raw: string | null | undefined): string | null {
  if (!raw) {
    return null;
  }
  const normalized = raw.replace(/\r\n/g, "\n").trim();
  if (!normalized) {
    return null;
  }
  if (normalized.length <= DIAG_RAW_OCR_MAX_CHARS) {
    return normalized;
  }
  return `${normalized.slice(0, DIAG_RAW_OCR_MAX_CHARS).trimEnd()}\n… (tronqué)`;
}

export function buildAllInOneDiagnosticsMarkdown(
  capabilities: PlatformCapabilities | null,
  captureDiag: CaptureDiagnosticsResult | null,
  echoDiag: EchoCaptureDiagnosticsResult | null,
  rosterDiag: RosterCaptureDiagnosticsResult | null,
): string {
  const captureTarget =
    captureDiag?.capture_target ?? echoDiag?.capture_target ?? rosterDiag?.capture_target ?? "--";
  const hudProfile =
    captureDiag?.hud_profile ?? echoDiag?.hud_profile ?? rosterDiag?.hud_profile ?? "--";
  const frameWidth =
    captureDiag?.frame_width ?? echoDiag?.frame_width ?? rosterDiag?.frame_width ?? 0;
  const frameHeight =
    captureDiag?.frame_height ?? echoDiag?.frame_height ?? rosterDiag?.frame_height ?? 0;
  const resolutionLabel = frameWidth > 0 && frameHeight > 0 ? `${frameWidth}×${frameHeight}` : "--";
  const meanBrightness =
    captureDiag?.mean_brightness ?? echoDiag?.mean_brightness ?? rosterDiag?.mean_luma ?? null;
  const brightnessLabel =
    meanBrightness !== null && Number.isFinite(meanBrightness)
      ? `${meanBrightness.toFixed(1)} / 255`
      : "--";
  const isBlackFrame =
    captureDiag?.is_likely_black_frame ??
    echoDiag?.is_likely_black_frame ??
    rosterDiag?.looks_black ??
    null;
  const blackFrameLabel = isBlackFrame === null ? "--" : isBlackFrame ? "Oui ⚠️" : "Non";
  const adminLabel =
    capabilities?.is_elevated_admin === true
      ? "Oui"
      : capabilities?.is_elevated_admin === false
        ? "Non (standard)"
        : "N/A";

  const lines: string[] = [
    "# Diagnostic Capture & OCR — WuWa Helper",
    "",
    "## Environnement",
    `- **OS :** ${capabilities?.os ?? "inconnu"}`,
    `- **Mode Admin :** ${adminLabel}`,
    `- **Cible de capture :** \`${captureTarget}\``,
    `- **Profil HUD :** \`${hudProfile}\``,
    `- **Résolution :** ${resolutionLabel}`,
    `- **Luminosité moyenne :** ${brightnessLabel}`,
    `- **Écran noir détecté :** ${blackFrameLabel}`,
    "",
    "## HUD Combat & CV",
  ];

  if (captureDiag) {
    const rawTimer = captureDiag.raw_timer_ocr?.trim()
      ? `"${captureDiag.raw_timer_ocr.trim()}"`
      : "vide";
    const parsedTimer =
      captureDiag.parsed_timer_secs !== null &&
      captureDiag.parsed_timer_secs !== undefined &&
      Number.isFinite(captureDiag.parsed_timer_secs)
        ? `${formatHealthTimerMmSs(captureDiag.parsed_timer_secs)} (${captureDiag.parsed_timer_secs.toFixed(1)}s)`
        : "--";
    const rawWhiwa = captureDiag.raw_whiwa_score_ocr?.trim()
      ? `"${captureDiag.raw_whiwa_score_ocr.trim()}"`
      : "vide";
    const parsedWhiwa =
      captureDiag.parsed_whiwa_score !== null &&
      captureDiag.parsed_whiwa_score !== undefined &&
      Number.isFinite(captureDiag.parsed_whiwa_score)
        ? `${Math.round(captureDiag.parsed_whiwa_score)} pts`
        : "--";
    const bossHp =
      captureDiag.boss_hp_pct !== null &&
      captureDiag.boss_hp_pct !== undefined &&
      Number.isFinite(captureDiag.boss_hp_pct)
        ? `${captureDiag.boss_hp_pct.toFixed(1)}%`
        : "--";
    const concerto =
      captureDiag.concerto_pct !== null &&
      captureDiag.concerto_pct !== undefined &&
      Number.isFinite(captureDiag.concerto_pct)
        ? `${Math.round(captureDiag.concerto_pct)}%${captureDiag.concerto_pct >= 90 ? " (Outro prêt)" : ""}`
        : "--";
    const activeSlot =
      captureDiag.active_slot !== null &&
      captureDiag.active_slot !== undefined &&
      Number.isFinite(captureDiag.active_slot)
        ? `P${captureDiag.active_slot}`
        : "--";
    const resonanceChain =
      captureDiag.resonance_chain_sequence !== null &&
      captureDiag.resonance_chain_sequence !== undefined &&
      Number.isFinite(captureDiag.resonance_chain_sequence)
        ? `S${captureDiag.resonance_chain_sequence}`
        : "--";

    lines.push(
      `- **Timer :** brut ${rawTimer} → parsé ${parsedTimer}`,
      `- **Score WhiWa :** brut ${rawWhiwa} → parsé ${parsedWhiwa}`,
      `- **PV Boss :** ${bossHp}`,
      `- **Concerto :** ${concerto}`,
      `- **Slot actif :** ${activeSlot}`,
      `- **Chaîne de résonance (S0–S6) :** ${resonanceChain}`,
    );
    if (captureDiag.forte_detection) {
      lines.push(
        `- **Forte :** ${captureDiag.forte_detection.skill_levels.join("/")} · ${captureDiag.forte_detection.bonus_nodes_unlocked}/10 nœuds`,
      );
    }
    lines.push(`- **Menu Pause visible :** ${captureDiag.pause_modal_visible ? "Oui" : "Non"}`);
  } else {
    lines.push("_Diagnostic Combat HUD non disponible._");
  }

  lines.push("", "## OCR Écho");
  if (echoDiag) {
    const echoes = echoDiag.parsed_card?.echoes ?? [];
    const echoNames = echoes.map((echo) => echo.name).filter((name) => name.trim().length > 0);
    const echoSummary =
      echoNames.length > 0 ? `${echoes.length} (${echoNames.join(", ")})` : String(echoes.length);
    const warnings = echoDiag.parsed_card?.warnings ?? [];
    const truncatedOcr = truncateDiagOcrText(
      echoDiag.raw_ocr_text ?? echoDiag.parsed_card?.raw_ocr_text,
    );

    lines.push(
      `- **Échos détectés :** ${echoSummary}`,
      `- **Avertissements :** ${warnings.length > 0 ? warnings.join(" ; ") : "Aucun"}`,
    );
    if (truncatedOcr) {
      lines.push("```text", truncatedOcr, "```");
    } else {
      lines.push("- **OCR brut :** vide");
    }
  } else {
    lines.push("_Diagnostic OCR Écho non disponible._");
  }

  lines.push("", "## OCR Perso / Arme");
  if (rosterDiag) {
    const parsed = rosterDiag.parsed;
    const resonatorParts: string[] = [];
    if (parsed?.resonator_name) {
      resonatorParts.push(parsed.resonator_name);
    }
    if (parsed?.resonator_level !== null && parsed?.resonator_level !== undefined) {
      resonatorParts.push(`Lv.${parsed.resonator_level}`);
    }
    if (parsed?.sequence !== null && parsed?.sequence !== undefined) {
      resonatorParts.push(`S${parsed.sequence}`);
    }
    const weaponParts: string[] = [];
    if (parsed?.weapon_name) {
      weaponParts.push(parsed.weapon_name);
    }
    if (parsed?.weapon_level !== null && parsed?.weapon_level !== undefined) {
      weaponParts.push(`Lv.${parsed.weapon_level}`);
    }
    if (parsed?.weapon_rank !== null && parsed?.weapon_rank !== undefined) {
      weaponParts.push(`R${parsed.weapon_rank}`);
    }
    const warnings = parsed?.warnings ?? [];
    const truncatedOcr = truncateDiagOcrText(rosterDiag.raw_ocr_text ?? parsed?.raw_ocr_text);

    lines.push(
      `- **Écran source :** \`${parsed?.source_screen ?? "unknown"}\``,
      `- **Résonateur :** ${resonatorParts.length > 0 ? resonatorParts.join(" · ") : "--"}`,
      `- **Arme :** ${weaponParts.length > 0 ? weaponParts.join(" · ") : "--"}`,
      `- **Avertissements :** ${warnings.length > 0 ? warnings.join(" ; ") : "Aucun"}`,
    );
    if (truncatedOcr) {
      lines.push("```text", truncatedOcr, "```");
    } else {
      lines.push("- **OCR brut :** vide");
    }
  } else {
    lines.push("_Diagnostic OCR Perso / Arme non disponible._");
  }

  return `${lines.join("\n")}\n`;
}

function formatInputTimestamp(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) {
    return "00:00.0";
  }
  const totalTenths = Math.round(secs * 10);
  const minutes = Math.floor(totalTenths / 600);
  const remainingTenths = totalTenths % 600;
  const wholeSecs = Math.floor(remainingTenths / 10);
  const tenths = remainingTenths % 10;
  return `${String(minutes).padStart(2, "0")}:${String(wholeSecs).padStart(2, "0")}.${tenths}`;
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

type HistoryModeFilter = "all" | "toa" | "whiwa";

function unwrapRunFirstPayload(run: CombatRunRecord): Record<string, unknown> | null {
  const first = Array.isArray(run.events) ? run.events[0] : null;
  if (typeof first !== "object" || first === null || Array.isArray(first)) {
    return null;
  }
  const obj = first as Record<string, unknown>;
  if (
    obj.kind === "diagnostic_report_v1" &&
    typeof obj.report === "object" &&
    obj.report !== null &&
    !Array.isArray(obj.report)
  ) {
    return obj.report as Record<string, unknown>;
  }
  return obj;
}

function getRunModeCategory(run: CombatRunRecord): "toa" | "whiwa" {
  const payload = unwrapRunFirstPayload(run);
  const payloadMode = typeof payload?.mode === "string" ? payload.mode.toLowerCase() : "";
  if (payloadMode.includes("whiwa") || payloadMode.includes("whimpering")) {
    return "whiwa";
  }
  const recordMode = (run.mode ?? "").trim().toLowerCase();
  if (recordMode.includes("whiwa") || recordMode.includes("whimpering")) {
    return "whiwa";
  }
  return "toa";
}

function extractRunNote(run: CombatRunRecord): string | null {
  if (typeof run.note === "string" && run.note.trim().length > 0) {
    return run.note.trim();
  }
  const payload = unwrapRunFirstPayload(run);
  if (typeof payload?.note === "string" && payload.note.trim().length > 0) {
    return payload.note.trim();
  }
  if (Array.isArray(run.events)) {
    for (const entry of run.events) {
      if (typeof entry === "object" && entry !== null && !Array.isArray(entry)) {
        const obj = entry as Record<string, unknown>;
        if (obj.kind === "run_note" && typeof obj.note === "string" && obj.note.trim().length > 0) {
          return obj.note.trim();
        }
      }
    }
  }
  return null;
}

function extractRunFloorName(run: CombatRunRecord): string {
  const payload = unwrapRunFirstPayload(run);
  if (typeof payload?.floor_name === "string" && payload.floor_name.trim().length > 0) {
    return payload.floor_name.trim();
  }
  return run.floor_id ?? "";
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

function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string" && reader.result.length > 0) {
        resolve(reader.result);
      } else {
        reject(new Error("Impossible de lire le fichier image sélectionné."));
      }
    };
    reader.onerror = () => {
      reject(new Error("Impossible de lire le fichier image sélectionné."));
    };
    reader.readAsDataURL(file);
  });
}

export function TelemetryPage({
  catalog = null,
  activeTeamPreset = null,
  initialSubTab = "report",
  initialReport = null,
  initialLiveSnapshot = null,
  onGetCaptureCapabilities = getCaptureCapabilities,
  onListCaptureTargets = listCaptureTargets,
  onGetCaptureSettings = getCaptureSettings,
  onUpdateCaptureSettings = updateCaptureSettings,
  onTestCaptureDiagnostics = testCaptureDiagnostics,
  onTestEchoCaptureDiagnostics = testEchoCaptureDiagnostics,
  onTestRosterCaptureDiagnostics = testRosterCaptureDiagnostics,
  onDiagnoseImageBase64 = diagnoseImageBase64,
  onGetOverlaySettings = getOverlaySettings,
  onUpdateOverlaySettings = updateOverlaySettings,
  onHotkeysChanged,
  onGetKeyboardLayout = getKeyboardLayout,
  onSetKeyboardLayout = setKeyboardLayout,
  onListCombatRuns = listCombatRuns,
  onGetCombatRunReport = getCombatRunReport,
  onDeleteCombatRun = deleteCombatRun,
  onUpdateCombatRunNote = updateCombatRunNote,
  onListTeams = listTeams,
  onRunDemoTelemetrySimulation = runDemoTelemetrySimulation,
  onStartLiveTelemetry = startLiveTelemetry,
  onStopLiveTelemetry = stopLiveTelemetry,
  onGetRuntimeStatus = getRuntimeStatus,
  onRunsChanged,
  onNotify,
}: TelemetryPageProps) {
  const toaFloors = catalog?.toa_floors ?? [];
  const resonators = catalog?.resonators ?? [];
  const defaultFloor: ToaFloorDefinition | undefined = toaFloors[0];

  const [activeSubTab, setActiveSubTab] = useState<TelemetrySubTabId>(initialSubTab);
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
  const [recordDebugBundle, setRecordDebugBundle] = useState<boolean>(false);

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
  const [whiwaRoiDraft, setWhiwaRoiDraft] = useState<RoiDraft>(() =>
    rectToRoiDraft(DEFAULT_HUD_ROIS["16:9"].whiwa_score),
  );
  const [resonatorRoiDraft, setResonatorRoiDraft] = useState<RoiDraft>(() =>
    rectToRoiDraft(DEFAULT_HUD_ROIS["16:9"].resonator_panel),
  );
  const [timerRoiCustomized, setTimerRoiCustomized] = useState<boolean>(false);
  const [echoRoiCustomized, setEchoRoiCustomized] = useState<boolean>(false);
  const [whiwaRoiCustomized, setWhiwaRoiCustomized] = useState<boolean>(false);
  const [resonatorRoiCustomized, setResonatorRoiCustomized] = useState<boolean>(false);
  const [isSavingSettings, setIsSavingSettings] = useState<boolean>(false);
  const [settingsSuccess, setSettingsSuccess] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<IpcError | null>(null);
  const [isTestingCapture, setIsTestingCapture] = useState<boolean>(false);
  const [isRunningAllDiag, setIsRunningAllDiag] = useState<boolean>(false);
  const [isDiagnosingImage, setIsDiagnosingImage] = useState<boolean>(false);
  const [offlineImageLabel, setOfflineImageLabel] = useState<string | null>(null);
  const [captureDiag, setCaptureDiag] = useState<CaptureDiagnosticsResult | null>(null);
  const [echoCaptureDiag, setEchoCaptureDiag] = useState<EchoCaptureDiagnosticsResult | null>(null);
  const [rosterCaptureDiag, setRosterCaptureDiag] = useState<RosterCaptureDiagnosticsResult | null>(
    null,
  );
  const [hasRunAllDiag, setHasRunAllDiag] = useState<boolean>(false);
  const [allDiagDrawerOpen, setAllDiagDrawerOpen] = useState<boolean>(false);
  const [captureDiagError, setCaptureDiagError] = useState<IpcError | null>(null);
  const [copyDiagStatus, setCopyDiagStatus] = useState<"idle" | "copied">("idle");
  const [copyDiagError, setCopyDiagError] = useState<string | null>(null);
  const copyDiagTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [copiedRecordingDir, setCopiedRecordingDir] = useState<string | null>(null);
  const copyRecordingDirTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const diagnoseImageInputRef = useRef<HTMLInputElement | null>(null);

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
  const [historyExportStatus, setHistoryExportStatus] = useState<string | null>(null);
  const [activeRunId, setActiveRunId] = useState<string | null>(initialReport?.run_id ?? null);
  const [runNoteDraft, setRunNoteDraft] = useState<string>(initialReport?.note ?? "");
  const [isSavingNote, setIsSavingNote] = useState<boolean>(false);
  const [noteStatus, setNoteStatus] = useState<string | null>(null);
  const [noteError, setNoteError] = useState<IpcError | null>(null);
  const [historyModeFilter, setHistoryModeFilter] = useState<HistoryModeFilter>("all");
  const [historySearchQuery, setHistorySearchQuery] = useState<string>("");
  const [openingRunId, setOpeningRunId] = useState<string | null>(null);
  const [exportingRunId, setExportingRunId] = useState<string | null>(null);
  const [deletingRunId, setDeletingRunId] = useState<string | null>(null);
  const [confirmDeleteRunId, setConfirmDeleteRunId] = useState<string | null>(null);
  const [runsLimit, setRunsLimit] = useState<number>(20);
  const [scrollToReportNonce, setScrollToReportNonce] = useState<number>(0);
  const [combatRuns, setCombatRuns] = useState<CombatRunRecord[]>([]);
  const [isLoadingRuns, setIsLoadingRuns] = useState<boolean>(false);
  const [runsError, setRunsError] = useState<IpcError | null>(null);

  const reportCacheRef = useRef<Map<string, RunDiagnosticReport>>(new Map());
  const reportSectionRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    return () => {
      if (copyDiagTimerRef.current !== null) {
        clearTimeout(copyDiagTimerRef.current);
        copyDiagTimerRef.current = null;
      }
      if (copyRecordingDirTimerRef.current !== null) {
        clearTimeout(copyRecordingDirTimerRef.current);
        copyRecordingDirTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    if (scrollToReportNonce === 0 || !report) {
      return;
    }
    if (typeof reportSectionRef.current?.scrollIntoView === "function") {
      reportSectionRef.current.scrollIntoView({ behavior: "smooth", block: "start" });
    }
  }, [scrollToReportNonce, report]);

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

  const refreshRuns = useCallback(
    async (limitOverride?: number) => {
      const effectiveLimit = limitOverride ?? runsLimit;
      setIsLoadingRuns(true);
      setRunsError(null);
      try {
        const items = await onListCombatRuns(effectiveLimit);
        setCombatRuns(items);
        onRunsChanged?.(items);
      } catch (err) {
        const parsed = parseIpcError(err);
        if (parsed.code !== "TAURI_UNAVAILABLE") {
          setRunsError(parsed);
        }
      } finally {
        setIsLoadingRuns(false);
      }
    },
    [onListCombatRuns, onRunsChanged, runsLimit],
  );

  const nextRunsLimit = runsLimit < 50 ? 50 : runsLimit < 100 ? 100 : null;

  const handleLoadMoreRuns = async () => {
    if (nextRunsLimit === null) {
      return;
    }
    setRunsLimit(nextRunsLimit);
    await refreshRuns(nextRunsLimit);
  };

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
    onNotify?.({
      tone: "success",
      title: "Rapport Markdown exporté",
      detail: filename,
    });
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
    onNotify?.({
      tone: "success",
      title: "Timeline CSV exportée",
      detail: filename,
    });
  };

  const handleOpenRun = async (run: CombatRunRecord) => {
    setRunsError(null);
    setExportStatus(null);
    setHistoryExportStatus(null);
    setNoteStatus(null);
    setNoteError(null);
    setOpeningRunId(run.id);
    try {
      const loaded = await loadRunReportCached(run.id);
      const effectiveNote = loaded.note ?? extractRunNote(run);
      const hydrated = effectiveNote ? { ...loaded, note: effectiveNote } : loaded;
      setReport(hydrated);
      setActiveRunId(run.id);
      setRunNoteDraft(effectiveNote ?? "");
      setActiveSubTab("report");
      setStatusMessage(`Run historique ouvert (${loaded.floor_name}).`);
      setScrollToReportNonce((n) => n + 1);
    } catch (err) {
      setRunsError(parseIpcError(err));
    } finally {
      setOpeningRunId(null);
    }
  };

  const handleSaveRunNote = async () => {
    if (!activeRunId || !report) {
      return;
    }
    setNoteError(null);
    setNoteStatus(null);
    setIsSavingNote(true);
    try {
      const trimmed = runNoteDraft.trim();
      const updated = await onUpdateCombatRunNote(activeRunId, trimmed);
      if (!updated) {
        setNoteError({
          code: "NOT_FOUND",
          message: "Impossible de mettre à jour la note : run introuvable.",
        });
        return;
      }
      const nextNote = trimmed.length > 0 ? trimmed : null;
      const updatedReport: RunDiagnosticReport = { ...report, note: nextNote };
      setReport(updatedReport);
      setRunNoteDraft(nextNote ?? "");
      reportCacheRef.current.set(activeRunId, updatedReport);
      setCombatRuns((prev) =>
        prev.map((item) => (item.id === activeRunId ? { ...item, note: nextNote } : item)),
      );
      setNoteStatus(nextNote ? "Note enregistrée." : "Note effacée.");
      onNotify?.({
        tone: "success",
        title: nextNote ? "Note enregistrée" : "Note effacée",
      });
    } catch (err) {
      setNoteError(parseIpcError(err));
    } finally {
      setIsSavingNote(false);
    }
  };

  const handleExportRunRow = async (run: CombatRunRecord, format: "md" | "csv") => {
    setRunsError(null);
    setHistoryExportStatus(null);
    setExportingRunId(run.id);
    try {
      const loaded = await loadRunReportCached(run.id);
      const filename = buildReportExportFilename(loaded, format);
      const content =
        format === "md" ? formatRunReportMarkdown(loaded) : formatRunReportCsv(loaded);
      const mimeType = format === "md" ? "text/markdown;charset=utf-8" : "text/csv;charset=utf-8";
      const downloaded = triggerTextFileDownload(filename, content, mimeType);
      const label = format === "md" ? "Rapport Markdown" : "Timeline CSV";
      const message = downloaded
        ? `${label} exporté (${filename}).`
        : `${label} généré (${filename}) — téléchargement indisponible dans cet environnement.`;
      setHistoryExportStatus(message);
      if (activeRunId === run.id) {
        setExportStatus(message);
      }
      onNotify?.({
        tone: "success",
        title: `${label} exporté`,
        detail: filename,
      });
    } catch (err) {
      setRunsError(parseIpcError(err));
    } finally {
      setExportingRunId(null);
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
      await refreshRuns();
      onNotify?.({
        tone: "info",
        title: "Run supprimé",
      });
    } catch (err) {
      setRunsError(parseIpcError(err));
    } finally {
      setDeletingRunId(null);
      setConfirmDeleteRunId(null);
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
          const loadedWhiwa = loaded.roi_overrides?.whiwa_score ?? null;
          const loadedResonator = loaded.roi_overrides?.resonator_panel ?? null;
          setTimerRoiCustomized(loadedTimer !== null);
          setEchoRoiCustomized(loadedEcho !== null);
          setWhiwaRoiCustomized(loadedWhiwa !== null);
          setResonatorRoiCustomized(loadedResonator !== null);
          setTimerRoiDraft(
            rectToRoiDraft(loadedTimer ?? DEFAULT_HUD_ROIS[nextProfile].stage_timer),
          );
          setEchoRoiDraft(
            rectToRoiDraft(loadedEcho ?? DEFAULT_HUD_ROIS[nextProfile].echo_details_panel),
          );
          setWhiwaRoiDraft(
            rectToRoiDraft(loadedWhiwa ?? DEFAULT_HUD_ROIS[nextProfile].whiwa_score),
          );
          setResonatorRoiDraft(
            rectToRoiDraft(loadedResonator ?? DEFAULT_HUD_ROIS[nextProfile].resonator_panel),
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

    onGetRuntimeStatus()
      .then((status) => {
        if (!active) {
          return;
        }
        setIsLiveRunning(Boolean(status.telemetry_running));
        if (initialLiveSnapshot === null && status.latest_overlay_snapshot) {
          setLiveSnapshot(status.latest_overlay_snapshot);
        }
      })
      .catch(() => {
        // Keep idle default if runtime status cannot be queried.
      });

    void refreshCaptureTargets();
    void refreshRuns();

    return () => {
      active = false;
    };
  }, [
    initialLiveSnapshot,
    onGetCaptureCapabilities,
    onGetCaptureSettings,
    onGetKeyboardLayout,
    onGetOverlaySettings,
    onGetRuntimeStatus,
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
        setActiveRunId(event.payload.run_id ?? null);
        setRunNoteDraft(event.payload.note ?? "");
        setNoteStatus(null);
        setNoteError(null);
        setActiveSubTab("report");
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
    if (!whiwaRoiCustomized) {
      setWhiwaRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[nextProfile].whiwa_score));
    }
    if (!resonatorRoiCustomized) {
      setResonatorRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[nextProfile].resonator_panel));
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

  const handleWhiwaRoiFieldChange = (field: keyof RoiDraft, value: string) => {
    setWhiwaRoiCustomized(true);
    setWhiwaRoiDraft((prev) => ({ ...prev, [field]: value }));
  };

  const handleResonatorRoiFieldChange = (field: keyof RoiDraft, value: string) => {
    setResonatorRoiCustomized(true);
    setResonatorRoiDraft((prev) => ({ ...prev, [field]: value }));
  };

  const handleResetRoiDefaults = () => {
    setSettingsError(null);
    setSettingsSuccess(null);
    setTimerRoiCustomized(false);
    setEchoRoiCustomized(false);
    setWhiwaRoiCustomized(false);
    setResonatorRoiCustomized(false);
    setTimerRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].stage_timer));
    setEchoRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].echo_details_panel));
    setWhiwaRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].whiwa_score));
    setResonatorRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[hudProfile].resonator_panel));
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

    let whiwaScoreOverride: NormalizedRect | null = null;
    if (whiwaRoiCustomized) {
      const parsed = parseRoiDraftToRect(whiwaRoiDraft, "Score WhiWa");
      if ("code" in parsed) {
        setSettingsError(parsed);
        return;
      }
      whiwaScoreOverride = parsed;
    }

    let resonatorPanelOverride: NormalizedRect | null = null;
    if (resonatorRoiCustomized) {
      const parsed = parseRoiDraftToRect(resonatorRoiDraft, "Panneau Perso / Arme");
      if ("code" in parsed) {
        setSettingsError(parsed);
        return;
      }
      resonatorPanelOverride = parsed;
    }

    const roiOverrides: RoiOverrides = {
      stage_timer: stageTimerOverride,
      echo_details_panel: echoPanelOverride,
      ...(resonatorPanelOverride ? { resonator_panel: resonatorPanelOverride } : {}),
      ...(whiwaScoreOverride ? { whiwa_score: whiwaScoreOverride } : {}),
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
      const savedWhiwa = saved.roi_overrides?.whiwa_score ?? null;
      const savedResonator = saved.roi_overrides?.resonator_panel ?? null;
      setTimerRoiCustomized(savedTimer !== null);
      setEchoRoiCustomized(savedEcho !== null);
      setWhiwaRoiCustomized(savedWhiwa !== null);
      setResonatorRoiCustomized(savedResonator !== null);
      setTimerRoiDraft(rectToRoiDraft(savedTimer ?? DEFAULT_HUD_ROIS[savedProfile].stage_timer));
      setEchoRoiDraft(
        rectToRoiDraft(savedEcho ?? DEFAULT_HUD_ROIS[savedProfile].echo_details_panel),
      );
      setWhiwaRoiDraft(rectToRoiDraft(savedWhiwa ?? DEFAULT_HUD_ROIS[savedProfile].whiwa_score));
      setResonatorRoiDraft(
        rectToRoiDraft(savedResonator ?? DEFAULT_HUD_ROIS[savedProfile].resonator_panel),
      );
      onHotkeysChanged?.(saved.hotkeys);
      setSettingsSuccess(
        `Paramètres enregistrés : profil HUD ${saved.hud_profile}, raccourcis globaux appliqués.`,
      );
      onNotify?.({
        tone: "success",
        title: "Réglages Capture enregistrés",
        detail: `Profil HUD ${saved.hud_profile}`,
      });
    } catch (err) {
      setSettingsError(parseIpcError(err));
    } finally {
      setIsSavingSettings(false);
    }
  };

  const handleTestCaptureDiagnostics = async () => {
    setCaptureDiagError(null);
    setIsTestingCapture(true);
    setActiveSubTab("settings");
    try {
      const diag = await onTestCaptureDiagnostics();
      setCaptureDiag(diag);
      setOfflineImageLabel(null);
    } catch (err) {
      setCaptureDiagError(parseIpcError(err));
    } finally {
      setIsTestingCapture(false);
    }
  };

  const handleRunAllCaptureDiagnostics = async () => {
    setCaptureDiagError(null);
    setOfflineImageLabel(null);
    setIsRunningAllDiag(true);
    setActiveSubTab("settings");

    let firstError: IpcError | null = null;
    let anySuccess = false;
    let nextCaptureDiag: CaptureDiagnosticsResult | null = null;
    let nextEchoDiag: EchoCaptureDiagnosticsResult | null = null;
    let nextRosterDiag: RosterCaptureDiagnosticsResult | null = null;

    try {
      nextCaptureDiag = await onTestCaptureDiagnostics();
      anySuccess = true;
    } catch (err) {
      firstError = parseIpcError(err);
    }

    try {
      nextEchoDiag = await onTestEchoCaptureDiagnostics();
      anySuccess = true;
    } catch (err) {
      if (!firstError) {
        firstError = parseIpcError(err);
      }
    }

    try {
      nextRosterDiag = await onTestRosterCaptureDiagnostics();
      anySuccess = true;
    } catch (err) {
      if (!firstError) {
        firstError = parseIpcError(err);
      }
    }

    if (anySuccess) {
      setCaptureDiag(nextCaptureDiag);
      setEchoCaptureDiag(nextEchoDiag);
      setRosterCaptureDiag(nextRosterDiag);
      setOfflineImageLabel(null);
      setHasRunAllDiag(true);
      setAllDiagDrawerOpen(true);
    } else if (firstError) {
      setCaptureDiagError(firstError);
    }

    setIsRunningAllDiag(false);
  };

  const handleDiagnoseImageFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) {
      return;
    }

    setCaptureDiagError(null);
    setCopyDiagStatus("idle");
    setCopyDiagError(null);
    setIsDiagnosingImage(true);
    setActiveSubTab("settings");

    try {
      const dataUrl = await readFileAsDataUrl(file);
      const result = await onDiagnoseImageBase64(dataUrl);
      setCaptureDiag(result.capture);
      setEchoCaptureDiag(result.echo);
      setRosterCaptureDiag(result.roster);
      setOfflineImageLabel(file.name);
      setHasRunAllDiag(true);
      setAllDiagDrawerOpen(true);
    } catch (err) {
      setCaptureDiagError(parseIpcError(err));
    } finally {
      setIsDiagnosingImage(false);
    }
  };

  const handleCopyAllInOneDiagnostics = async () => {
    setCopyDiagError(null);
    const markdown = buildAllInOneDiagnosticsMarkdown(
      capabilities,
      captureDiag,
      echoCaptureDiag,
      rosterCaptureDiag,
    );

    try {
      if (
        typeof navigator === "undefined" ||
        !navigator.clipboard ||
        typeof navigator.clipboard.writeText !== "function"
      ) {
        throw new Error("Clipboard API unavailable");
      }
      await navigator.clipboard.writeText(markdown);
      setCopyDiagStatus("copied");
      if (copyDiagTimerRef.current !== null) {
        clearTimeout(copyDiagTimerRef.current);
      }
      copyDiagTimerRef.current = setTimeout(() => {
        copyDiagTimerRef.current = null;
        setCopyDiagStatus("idle");
      }, COPY_DIAG_FEEDBACK_MS);
    } catch {
      setCopyDiagStatus("idle");
      setCopyDiagError(
        "Impossible de copier le diagnostic dans le presse-papiers dans cet environnement.",
      );
    }
  };

  const handleSaveOverlaySettings = async () => {
    setOverlaySettingsError(null);
    setOverlaySettingsSuccess(null);
    setIsSavingOverlaySettings(true);
    try {
      const saved = await onUpdateOverlaySettings(overlaySettingsForm);
      setOverlaySettingsForm(saved);
      const savedScalePct = Math.round((saved.scale ?? 1) * 100);
      setOverlaySettingsSuccess(
        `Apparence de l'Overlay appliquée (opacité ${Math.round(saved.opacity * 100)}%, taille ${savedScalePct}%${saved.compact ? ", mode compact" : ""}${saved.minimal ? ", mode minimal" : ""}).`,
      );
      onNotify?.({
        tone: "success",
        title: "Apparence Overlay appliquée",
      });
    } catch (err) {
      setOverlaySettingsError(parseIpcError(err));
    } finally {
      setIsSavingOverlaySettings(false);
    }
  };

  const handleSelectOverlayHudMode = async (nextMode: OverlayHudMode) => {
    const previousSettings = overlaySettingsForm;
    const nextSettings: OverlaySettings = {
      ...overlaySettingsForm,
      hud_mode: nextMode,
    };
    setOverlaySettingsForm(nextSettings);
    setOverlaySettingsError(null);
    setOverlaySettingsSuccess(null);
    setIsSavingOverlaySettings(true);
    try {
      const saved = await onUpdateOverlaySettings(nextSettings);
      setOverlaySettingsForm(saved);
      const modeLabel =
        OVERLAY_HUD_MODE_OPTIONS.find((opt) => opt.id === (saved.hud_mode ?? nextMode))?.label ??
        nextMode;
      setOverlaySettingsSuccess(`Mode du HUD Overlay appliqué : ${modeLabel}.`);
      onNotify?.({
        tone: "success",
        title: "Mode Overlay appliqué",
        detail: modeLabel,
      });
    } catch (err) {
      setOverlaySettingsForm(previousSettings);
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
      setActiveRunId(result.run_id ?? null);
      setRunNoteDraft(result.note ?? "");
      setNoteStatus(null);
      setNoteError(null);
      setActiveSubTab("report");
      setStatusMessage(
        `Simulation Démo ToA terminée (${result.floor_name}) : rapport Build vs Skill généré et enregistré dans SQLite.`,
      );
      onNotify?.({
        tone: "success",
        title: "Simulation Démo terminée",
        detail: result.floor_name,
      });
      await refreshRuns();
    } catch (err) {
      setActionError(parseIpcError(err));
    } finally {
      setIsRunningDemo(false);
    }
  };

  const handleCopyRecordingDir = async (dirPath: string) => {
    if (!dirPath.trim()) {
      return;
    }
    try {
      if (
        typeof navigator === "undefined" ||
        !navigator.clipboard ||
        typeof navigator.clipboard.writeText !== "function"
      ) {
        return;
      }
      await navigator.clipboard.writeText(dirPath);
      setCopiedRecordingDir(dirPath);
      if (copyRecordingDirTimerRef.current !== null) {
        clearTimeout(copyRecordingDirTimerRef.current);
      }
      copyRecordingDirTimerRef.current = setTimeout(() => {
        copyRecordingDirTimerRef.current = null;
        setCopiedRecordingDir(null);
      }, COPY_DIAG_FEEDBACK_MS);
    } catch {
      setCopiedRecordingDir(null);
    }
  };

  const handleStartLive = async () => {
    setActionError(null);
    setStatusMessage(null);

    const bossHpTrimmed = bossHpInput.trim();
    const timeLimitTrimmed = timeLimitInput.trim();
    const theoreticalDpsTrimmed = theoreticalDpsInput.trim();

    const bossHp = bossHpTrimmed === "" ? null : Number(bossHpTrimmed);
    const timeLimit = timeLimitTrimmed === "" ? null : Number(timeLimitTrimmed);
    const theoreticalDps = theoreticalDpsTrimmed === "" ? null : Number(theoreticalDpsTrimmed);
    const targetRotation = Number(targetRotationInput);

    if (!Number.isFinite(targetRotation) || targetRotation <= 0) {
      setActionError({
        code: "INVALID_INPUT",
        message: "La durée de rotation cible doit être un nombre strictement positif.",
      });
      return;
    }

    if (mode === "Toa" && bossHp !== null && (!Number.isFinite(bossHp) || bossHp <= 0)) {
      setActionError({
        code: "INVALID_INPUT",
        message: "Les PV totaux du boss doivent être un nombre strictement positif.",
      });
      return;
    }

    if (timeLimit !== null && (!Number.isFinite(timeLimit) || timeLimit <= 0)) {
      setActionError({
        code: "INVALID_INPUT",
        message: "La limite de temps 3★ (s) doit être un nombre strictement positif.",
      });
      return;
    }

    if (theoreticalDps !== null && (!Number.isFinite(theoreticalDps) || theoreticalDps <= 0)) {
      setActionError({
        code: "INVALID_INPUT",
        message: "Le DPS théorique de l'équipe doit être un nombre strictement positif.",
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
      total_boss_hp: mode === "Toa" ? bossHp : null,
      three_star_time_limit_secs: timeLimit ?? (mode === "WhiWa" ? 120 : null),
      theoretical_team_dps: theoreticalDps,
      target_rotation_secs: targetRotation,
      member_names: [
        member1.trim() || "Slot 1",
        member2.trim() || "Slot 2",
        member3.trim() || "Slot 3",
      ],
      auto_mode: autoMode,
      keyboard_layout: keyboardLayout,
      whiwa_target_s_score: effectiveWhiwaTargetS,
      record_debug_bundle: recordDebugBundle,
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
        setActiveRunId(diagnostic.run_id ?? null);
        setRunNoteDraft(diagnostic.note ?? "");
        setNoteStatus(null);
        setNoteError(null);
        setActiveSubTab("report");
        setStatusMessage("Capture arrêtée : rapport post-run Build vs Skill généré.");
        onNotify?.({
          tone: "success",
          title: "Rapport post-run généré",
          detail: diagnostic.floor_name,
        });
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
  const isWhiwaReport = report?.mode === "WhiWa";
  const reportHasBossHp = report ? hasBossHpTelemetry(report) : false;
  const hasCompletedRotation =
    report !== null &&
    report.measured_avg_rotation_secs !== null &&
    Number.isFinite(report.measured_avg_rotation_secs) &&
    report.measured_avg_rotation_secs > 0;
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

  const normalizedSearchQuery = historySearchQuery.trim().toLowerCase();
  const filteredCombatRuns = combatRuns.filter((run) => {
    if (historyModeFilter !== "all" && getRunModeCategory(run) !== historyModeFilter) {
      return false;
    }
    if (!normalizedSearchQuery) {
      return true;
    }
    const floorId = (run.floor_id ?? "").toLowerCase();
    const floorName = extractRunFloorName(run).toLowerCase();
    const noteText = (extractRunNote(run) ?? "").toLowerCase();
    const modeText = (run.mode ?? "").toLowerCase();
    return (
      floorId.includes(normalizedSearchQuery) ||
      floorName.includes(normalizedSearchQuery) ||
      noteText.includes(normalizedSearchQuery) ||
      modeText.includes(normalizedSearchQuery)
    );
  });
  const isHistoryFiltered = historyModeFilter !== "all" || normalizedSearchQuery.length > 0;

  const hasAnyCaptureDiag = Boolean(captureDiag || echoCaptureDiag || rosterCaptureDiag);
  const anyRoiCustomized =
    timerRoiCustomized || echoRoiCustomized || whiwaRoiCustomized || resonatorRoiCustomized;

  const captureHealthPills = (() => {
    const isBlack =
      captureDiag?.is_likely_black_frame ??
      echoCaptureDiag?.is_likely_black_frame ??
      rosterCaptureDiag?.looks_black ??
      false;
    const frameW =
      captureDiag?.frame_width ??
      echoCaptureDiag?.frame_width ??
      rosterCaptureDiag?.frame_width ??
      0;
    const frameH =
      captureDiag?.frame_height ??
      echoCaptureDiag?.frame_height ??
      rosterCaptureDiag?.frame_height ??
      0;

    const screenPill: { tone: "ok" | "error" | "neutral"; text: string } = isBlack
      ? { tone: "error", text: "⚠ Écran noir" }
      : frameW > 0 && frameH > 0
        ? { tone: "ok", text: `✓ OK (${frameW}×${frameH})` }
        : { tone: "neutral", text: "— Non vérifié" };

    const parsedTimer = captureDiag?.parsed_timer_secs;
    const timerPill: { tone: "ok" | "neutral"; text: string } =
      parsedTimer !== null && parsedTimer !== undefined && Number.isFinite(parsedTimer)
        ? { tone: "ok", text: `✓ Lu (${formatHealthTimerMmSs(parsedTimer)})` }
        : { tone: "neutral", text: "— Aucun timer à l'écran" };

    const parsedWhiwa = captureDiag?.parsed_whiwa_score;
    const whiwaPill: { tone: "ok" | "neutral"; text: string } =
      parsedWhiwa !== null && parsedWhiwa !== undefined && Number.isFinite(parsedWhiwa)
        ? { tone: "ok", text: `✓ Lu (${Math.round(parsedWhiwa)} pts)` }
        : { tone: "neutral", text: "— Hors WhiWa" };

    const echoDetected = (echoCaptureDiag?.parsed_card?.echoes.length ?? 0) > 0;
    const rosterDetected = Boolean(
      rosterCaptureDiag?.parsed?.resonator_name || rosterCaptureDiag?.parsed?.weapon_name,
    );
    const ocrPill: { tone: "ok" | "neutral"; text: string } =
      echoDetected && rosterDetected
        ? { tone: "ok", text: "✓ Écho & Perso détectés" }
        : echoDetected
          ? { tone: "ok", text: "✓ Écho détecté" }
          : rosterDetected
            ? { tone: "ok", text: "✓ Perso détecté" }
            : { tone: "neutral", text: "— Ouvrir un écran en jeu" };

    const bossHpPct = captureDiag?.boss_hp_pct;
    const bossHpPill: { tone: "ok" | "neutral"; text: string } =
      bossHpPct != null && Number.isFinite(bossHpPct)
        ? { tone: "ok", text: `${bossHpPct.toFixed(1)}%` }
        : { tone: "neutral", text: "Aucun boss" };

    const concertoPct = captureDiag?.concerto_pct;
    const concertoPill: { tone: "ok" | "neutral"; text: string } =
      concertoPct != null && Number.isFinite(concertoPct)
        ? {
            tone: "ok",
            text: `${Math.round(concertoPct)}%${concertoPct >= 90 ? " · Outro prêt" : ""}`,
          }
        : { tone: "neutral", text: "Hors combat" };

    const activeSlot = captureDiag?.active_slot;
    const activeSlotPill: { tone: "ok" | "neutral"; text: string } =
      activeSlot != null && Number.isFinite(activeSlot)
        ? { tone: "ok", text: `P${activeSlot}` }
        : { tone: "neutral", text: "--" };

    const resonanceChainSequence = captureDiag?.resonance_chain_sequence;
    const resonanceChainPill: { tone: "ok" | "neutral"; text: string } =
      resonanceChainSequence != null && Number.isFinite(resonanceChainSequence)
        ? { tone: "ok", text: `S${resonanceChainSequence}` }
        : { tone: "neutral", text: "Hors écran" };

    const forteDetection = captureDiag?.forte_detection;
    const fortePill: { tone: "ok" | "neutral"; text: string } = forteDetection
      ? {
          tone: "ok",
          text: `${forteDetection.skill_levels.join("/")} · ${forteDetection.bonus_nodes_unlocked}/10 nœuds`,
        }
      : { tone: "neutral", text: "Hors écran" };

    return {
      screen: screenPill,
      timer: timerPill,
      whiwa: whiwaPill,
      ocr: ocrPill,
      bossHp: bossHpPill,
      concerto: concertoPill,
      activeSlot: activeSlotPill,
      resonanceChain: resonanceChainPill,
      forte: fortePill,
    };
  })();

  return (
    <div className="page-stack">
      {capabilities?.os === "windows" && capabilities.is_elevated_admin === false && (
        <div className="warning-banner" role="alert" data-testid="windows-uipi-warning">
          <strong>Windows UIPI :</strong> WuWa Helper n'est pas lancé en Administrateur. Si
          Wuthering Waves tourne en Admin, relancez WuWa Helper en Administrateur pour que F7–F10 et
          vos touches de combat fonctionnent en jeu.
        </div>
      )}

      <section
        className="card card-wide telemetry-quickbar"
        aria-labelledby="telemetry-controls-heading"
        data-testid="telemetry-quickbar"
      >
        <div className="telemetry-quickbar-header">
          <div className="telemetry-quickbar-title-group">
            <h2 id="telemetry-controls-heading" className="card-title">
              Télémétrie 0-Touch &amp; Diagnostic « Build vs Skill »
            </h2>
            {activeTeamPreset && (
              <span className="badge-sonata" data-testid="active-team-preset-badge">
                Équipe active : {activeTeamPreset.teamName} (
                {formatNumber(Math.round(activeTeamPreset.theoreticalTeamDps), 0)} DPS théorique)
              </span>
            )}
          </div>

          <div className="telemetry-platform-stack">
            <span
              className={`telemetry-live-phase-badge ${showLiveStrip ? livePhaseMeta.className : "overlay-badge--waiting"}`}
              data-testid="quickbar-live-status"
            >
              {showLiveStrip
                ? `${livePhaseMeta.label} · Timer ${liveTimerLabel} · ${liveInputCount} inputs`
                : "En attente"}
            </span>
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

        <div className="telemetry-quickbar-controls">
          <div className="field telemetry-quickbar-field-mode">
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

          {mode === "Toa" ? (
            <div className="field telemetry-quickbar-field-floor">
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
          ) : (
            <div
              className="field telemetry-quickbar-field-floor"
              data-testid="whiwa-target-score-control"
            >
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
            <div className="field telemetry-quickbar-field-team">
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

          <div className="telemetry-quickbar-actions">
            {!isLiveRunning ? (
              <button
                type="button"
                className="btn btn-primary"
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
          </div>
        </div>

        <div className="telemetry-quickbar-meta-row">
          <div className="telemetry-quickbar-toggles">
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

          <div
            className="hotkey-cheat-sheet hotkey-cheat-sheet--compact"
            aria-label="Raccourcis clavier globaux"
            data-testid="telemetry-hotkey-bar"
          >
            <span className="hotkey-chip">
              <kbd>{activeHotkeys.toggle_run}</kbd> Run
            </span>
            <span className="hotkey-chip">
              <kbd>{activeHotkeys.toggle_overlay}</kbd> HUD
            </span>
            <span className="hotkey-chip">
              <kbd>{activeHotkeys.toggle_overlay_lock}</kbd> Déplacer
            </span>
            <span className="hotkey-chip">
              <kbd>{activeHotkeys.scan_echo}</kbd> Scan
            </span>
            {captureUnavailableOnPlatform && (
              <span className="badge-warn" data-testid="capture-unavailable-badge">
                CAPTURE_UNAVAILABLE sur {capabilities.os} — Démo &amp; Replay actifs
              </span>
            )}
          </div>
        </div>

        {selectedFloor?.stage_buff_note && mode === "Toa" && (
          <div className="stage-buff-note" data-testid="stage-buff-note">
            <strong>Buff d'étage :</strong> {selectedFloor.stage_buff_note}
          </div>
        )}

        <details
          className="ux-drawer telemetry-advanced-params"
          data-testid="telemetry-debug-demo-drawer"
        >
          <summary className="ux-drawer-summary">
            <span className="ux-drawer-title">
              <NavIcon kind="settings" size={14} />
              <span>Enregistreur Debug &amp; Mode Démo</span>
            </span>
            <span className="ux-drawer-badge">Avancé</span>
          </summary>
          <div className="ux-drawer-body telemetry-debug-demo-body">
            <label className="telemetry-checkbox-label" htmlFor="telemetry-record-debug-bundle">
              <input
                id="telemetry-record-debug-bundle"
                type="checkbox"
                data-testid="record-debug-bundle-checkbox"
                checked={recordDebugBundle}
                onChange={(e) => setRecordDebugBundle(e.target.checked)}
              />
              <span>Enregistrer bundle calibration (2 fps + inputs 50 Hz)</span>
            </label>

            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void handleRunDemoSimulation()}
              disabled={isRunningDemo}
            >
              {isRunningDemo ? "Simulation..." : "Lancer Simulation Démo ToA"}
            </button>
          </div>
        </details>

        <details
          className="ux-drawer telemetry-advanced-params"
          data-testid="telemetry-advanced-params"
        >
          <summary className="ux-drawer-summary">
            <span className="ux-drawer-title">
              Paramètres avancés du run ({formatNumber(Number(theoreticalDpsInput) || 0, 0)} DPS ·{" "}
              {targetRotationInput}s · {member1} / {member2} / {member3})
            </span>
          </summary>
          <div className="form-grid telemetry-advanced-params-grid">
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
          </div>
        </details>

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

      <div
        className="subtab-bar"
        role="tablist"
        aria-label="Sections Télémétrie"
        data-testid="telemetry-subtab-bar"
      >
        <button
          id="telemetry-subtab-report"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "report"}
          aria-controls="telemetry-subpanel-report"
          className={`subtab-button ${activeSubTab === "report" ? "subtab-button--active" : ""}`}
          data-testid="telemetry-subtab-report"
          onClick={() => setActiveSubTab("report")}
        >
          <span>Rapport &amp; Inputs</span>
          {report && <span className="subtab-badge">Actif</span>}
        </button>

        <button
          id="telemetry-subtab-history"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "history"}
          aria-controls="telemetry-subpanel-history"
          className={`subtab-button ${activeSubTab === "history" ? "subtab-button--active" : ""}`}
          data-testid="telemetry-subtab-history"
          onClick={() => setActiveSubTab("history")}
        >
          <span>Historique &amp; Comparateur ({combatRuns.length})</span>
        </button>

        <button
          id="telemetry-subtab-settings"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "settings"}
          aria-controls="telemetry-subpanel-settings"
          className={`subtab-button ${activeSubTab === "settings" ? "subtab-button--active" : ""}`}
          data-testid="telemetry-subtab-settings"
          onClick={() => setActiveSubTab("settings")}
        >
          <span>Réglages &amp; Overlay</span>
        </button>
      </div>

      {activeSubTab === "report" && (
        <div
          id="telemetry-subpanel-report"
          role="tabpanel"
          aria-labelledby="telemetry-subtab-report"
          className="page-stack"
        >
          {report && verdictMeta ? (
            <section
              ref={reportSectionRef}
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
                {report.recording_dir && (
                  <div className="recording-dir-bar" data-testid="recording-dir-badge">
                    <div className="recording-dir-info">
                      <span className="recording-dir-label">Bundle calibration enregistré :</span>
                      <code className="recording-dir-path" title={report.recording_dir}>
                        {report.recording_dir}
                      </code>
                    </div>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void handleCopyRecordingDir(report.recording_dir ?? "")}
                      data-testid="copy-recording-dir-btn"
                    >
                      {copiedRecordingDir === report.recording_dir ? "Copié !" : "Copier le chemin"}
                    </button>
                  </div>
                )}
                {activeRunId && (
                  <div className="report-note-editor" data-testid="report-note-editor">
                    <label htmlFor="report-run-note-input" className="report-note-label">
                      Note du run
                    </label>
                    <div className="report-note-input-row">
                      <input
                        id="report-run-note-input"
                        type="text"
                        maxLength={280}
                        placeholder="Ajouter une note (ex. food buff, rotation 24s, test build)..."
                        value={runNoteDraft}
                        onChange={(e) => setRunNoteDraft(e.target.value)}
                        data-testid="report-run-note-input"
                      />
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => void handleSaveRunNote()}
                        disabled={isSavingNote}
                        data-testid="save-run-note-btn"
                      >
                        {isSavingNote ? "Enregistrement..." : "Enregistrer note"}
                      </button>
                    </div>
                    {noteStatus && (
                      <span
                        className="report-note-status"
                        aria-live="polite"
                        data-testid="report-note-status"
                      >
                        {noteStatus}
                      </span>
                    )}
                    {noteError && (
                      <div className="error-banner" role="alert" data-testid="report-note-error">
                        <span className="error-code">{noteError.code}</span>
                        <span>{noteError.message}</span>
                      </div>
                    )}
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
                      <div
                        className="result-value telemetry-value-compact"
                        data-testid="whiwa-targets"
                      >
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
                  <div className="result-label">Durée du run</div>
                  <div className="result-value telemetry-value-compact" data-testid="kpi-duration">
                    {formatRunDuration(report.duration_secs)}
                  </div>
                </div>
                {isWhiwaReport ? (
                  <>
                    <div className="result-tile">
                      <div className="result-label">Cadence (pts/min)</div>
                      <div
                        className="result-value telemetry-value-compact"
                        data-testid="kpi-whiwa-pts-per-min"
                      >
                        {report.whiwa_summary
                          ? `${formatNumber(report.whiwa_summary.points_per_sec * 60, 0)} pts/min`
                          : "--"}
                      </div>
                    </div>
                    <div className="result-tile">
                      <div className="result-label">Rotation Moy. vs Cible</div>
                      <div
                        className="result-value telemetry-value-compact"
                        data-testid="kpi-avg-rotation"
                      >
                        {hasCompletedRotation && report.measured_avg_rotation_secs !== null
                          ? `${report.measured_avg_rotation_secs.toFixed(1)}s`
                          : "— (< 1 rota)"}{" "}
                        <span className="text-muted">
                          / {report.target_rotation_secs.toFixed(1)}s
                        </span>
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
                      <div className="result-value telemetry-value-compact">
                        {report.dodge_count}
                      </div>
                    </div>
                    {report.concerto_summary && (
                      <div className="result-tile">
                        <div className="result-label">Efficacité Outro</div>
                        <div
                          className="result-value telemetry-value-compact"
                          data-testid="kpi-outro-efficiency"
                        >
                          {report.concerto_summary.outro_ready_swaps}/
                          {report.concerto_summary.total_swaps} (
                          {report.concerto_summary.outro_efficiency_pct.toFixed(0)}%)
                        </div>
                      </div>
                    )}
                  </>
                ) : (
                  <>
                    <div className="result-tile">
                      <div className="result-label">DPS Observé</div>
                      <div className="result-value" data-testid="kpi-observed-dps">
                        {reportHasBossHp ? (
                          formatNumber(report.observed_dps, 0)
                        ) : (
                          <span
                            className="telemetry-kpi-wave-badge"
                            data-testid="kpi-wave-mode-label"
                          >
                            Mode Vagues / Sans barre Boss
                          </span>
                        )}
                      </div>
                    </div>
                    {reportHasBossHp && (
                      <div className="result-tile">
                        <div className="result-label">PV Boss restants</div>
                        <div
                          className="result-value telemetry-value-compact"
                          data-testid="kpi-boss-hp-remaining"
                        >
                          {report.boss_hp_remaining_pct.toFixed(1)}%
                        </div>
                      </div>
                    )}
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
                      <div
                        className="result-value telemetry-value-compact"
                        data-testid="kpi-avg-rotation"
                      >
                        {hasCompletedRotation && report.measured_avg_rotation_secs !== null
                          ? `${report.measured_avg_rotation_secs.toFixed(1)}s`
                          : "— (< 1 rota)"}{" "}
                        <span className="text-muted">
                          / {report.target_rotation_secs.toFixed(1)}s
                        </span>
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
                      <div className="result-value telemetry-value-compact">
                        {report.dodge_count}
                      </div>
                    </div>
                    {report.concerto_summary && (
                      <div className="result-tile">
                        <div className="result-label">Efficacité Outro</div>
                        <div
                          className="result-value telemetry-value-compact"
                          data-testid="kpi-outro-efficiency"
                        >
                          {report.concerto_summary.outro_ready_swaps}/
                          {report.concerto_summary.total_swaps} (
                          {report.concerto_summary.outro_efficiency_pct.toFixed(0)}%)
                        </div>
                      </div>
                    )}
                  </>
                )}
              </div>

              {report.concerto_summary && (
                <div className="concerto-summary-strip" data-testid="telemetry-concerto-summary">
                  <span>
                    <strong>Outros réussis (Concerto ≥ 90 %) :</strong>{" "}
                    {report.concerto_summary.outro_ready_swaps}/
                    {report.concerto_summary.total_swaps} swaps (
                    {report.concerto_summary.outro_efficiency_pct.toFixed(0)} %)
                  </span>
                  <span className="concerto-summary-sep" aria-hidden="true">
                    ·
                  </span>
                  <span>
                    <strong>Concerto moy. au swap :</strong>{" "}
                    {report.concerto_summary.avg_concerto_at_swap_pct.toFixed(0)} %
                  </span>
                  <span className="concerto-summary-sep" aria-hidden="true">
                    ·
                  </span>
                  <span>
                    <strong>Pic :</strong> {report.concerto_summary.peak_concerto_pct.toFixed(0)} %
                  </span>
                </div>
              )}

              {isWhiwaReport ? (
                <>
                  {report.whiwa_timeline && report.whiwa_timeline.length > 0 && (
                    <div className="telemetry-section-block">
                      <h3 className="subsection-title">Évolution du Score WhiWa</h3>
                      <WhiwaScoreTimelineChart
                        timeline={report.whiwa_timeline}
                        targetSScore={report.whiwa_summary?.target_s_score ?? null}
                        targetSsScore={report.whiwa_summary?.target_ss_score ?? null}
                        targetSssScore={report.whiwa_summary?.target_sss_score ?? null}
                      />
                    </div>
                  )}
                  <div className="telemetry-section-block">
                    <div className="captured-inputs-header">
                      <h3 className="subsection-title">
                        Activité Combat &amp; Cadence (Actions/s)
                      </h3>
                      {!reportHasBossHp && (
                        <span
                          className="telemetry-kpi-wave-badge"
                          data-testid="kpi-wave-mode-label"
                        >
                          Mode Vagues / Sans barre Boss
                        </span>
                      )}
                    </div>
                    <CombatCadenceChart
                      actionLog={report.input_summary?.action_log ?? []}
                      durationSecs={report.duration_secs}
                      whiwaSummary={report.whiwa_summary ?? null}
                    />
                  </div>
                </>
              ) : (
                <div className="telemetry-section-block">
                  {reportHasBossHp ? (
                    <>
                      <h3 className="subsection-title">
                        Courbe Temps Réel — PV Boss % &amp; DPS Observé
                      </h3>
                      <TelemetryTimelineChart
                        timeline={report.timeline}
                        requiredDps={report.required_dps}
                        theoreticalDps={report.theoretical_team_dps}
                      />
                    </>
                  ) : (
                    <>
                      <h3 className="subsection-title">
                        Activité Combat &amp; Cadence (Actions/s)
                      </h3>
                      <CombatCadenceChart
                        actionLog={report.input_summary?.action_log ?? []}
                        durationSecs={report.duration_secs}
                        whiwaSummary={report.whiwa_summary ?? null}
                      />
                    </>
                  )}
                </div>
              )}

              <div className="telemetry-section-block">
                <h3 className="subsection-title">Répartition du Temps Terrain (Field-Time)</h3>
                <FieldTimeRibbon fieldShares={report.field_shares} />
              </div>

              {report.rotation_cycles && report.rotation_cycles.length > 0 && (
                <div className="telemetry-section-block" data-testid="telemetry-rotation-cycles">
                  <h3 className="subsection-title">
                    Détail par Rotation ({report.rotation_cycles.length})
                  </h3>
                  <div className="runs-table-wrap">
                    <table className="rotation-cycles-table">
                      <thead>
                        <tr>
                          <th>Rotation</th>
                          <th>Fenêtre</th>
                          <th>Durée</th>
                          <th>Slots visités</th>
                          <th>Inputs</th>
                          <th>Libérations</th>
                        </tr>
                      </thead>
                      <tbody>
                        {report.rotation_cycles.map((cycle) => {
                          const isOnTarget =
                            report.target_rotation_secs <= 0 ||
                            cycle.duration_secs <= report.target_rotation_secs * 1.12;
                          const slotsLabel =
                            cycle.slots_visited.length > 0
                              ? cycle.slots_visited.map((slot) => `P${slot}`).join(" → ")
                              : "--";
                          return (
                            <tr key={`rotation-cycle-${cycle.cycle_index}-${cycle.start_secs}`}>
                              <td>
                                <strong>#{cycle.cycle_index}</strong>
                              </td>
                              <td>
                                {cycle.start_secs.toFixed(1)}s → {cycle.end_secs.toFixed(1)}s
                              </td>
                              <td>
                                <span
                                  className={
                                    isOnTarget ? "rotation-duration-ok" : "rotation-duration-slow"
                                  }
                                >
                                  {cycle.duration_secs.toFixed(1)}s
                                </span>
                              </td>
                              <td>{slotsLabel}</td>
                              <td>{cycle.input_count}</td>
                              <td>{cycle.liberation_count}</td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}

              <div className="telemetry-section-block" data-testid="telemetry-captured-inputs">
                {(() => {
                  const summary = report.input_summary ?? {
                    total_inputs: report.total_inputs,
                    swap_count: 0,
                    basic_attack_count: 0,
                    heavy_attack_count: 0,
                    skill_count: 0,
                    liberation_count: 0,
                    echo_count: 0,
                    dodge_count: report.dodge_count,
                    jump_count: 0,
                    actions_per_minute:
                      report.duration_secs > 0
                        ? report.total_inputs / (report.duration_secs / 60)
                        : 0,
                    action_log: [],
                  };
                  const apm =
                    summary.actions_per_minute !== undefined &&
                    Number.isFinite(summary.actions_per_minute)
                      ? summary.actions_per_minute
                      : report.duration_secs > 0
                        ? summary.total_inputs / (report.duration_secs / 60)
                        : 0;
                  const pills = [
                    { key: "swaps", label: "Swaps", value: summary.swap_count },
                    { key: "skill", label: "Skill", value: summary.skill_count },
                    { key: "liberation", label: "Libération", value: summary.liberation_count },
                    { key: "echo", label: "Écho", value: summary.echo_count },
                    { key: "dodge", label: "Esquive", value: summary.dodge_count },
                    { key: "basic", label: "Basique", value: summary.basic_attack_count },
                    { key: "heavy", label: "Lourde", value: summary.heavy_attack_count },
                    { key: "jump", label: "Saut", value: summary.jump_count },
                  ];
                  return (
                    <>
                      <div className="captured-inputs-header">
                        <div className="captured-inputs-title-row">
                          <h3 className="subsection-title">
                            Inputs capturés ({summary.total_inputs})
                          </h3>
                          <span className="badge-sonata" data-testid="captured-inputs-apm">
                            {apm.toFixed(1)} APM
                          </span>
                        </div>
                        {summary.action_log.length > 0 && (
                          <span className="text-muted">
                            {summary.action_log.length} action
                            {summary.action_log.length > 1 ? "s" : ""} horodatée
                            {summary.action_log.length > 1 ? "s" : ""}
                          </span>
                        )}
                      </div>
                      <div className="captured-inputs-pills" data-testid="captured-inputs-pills">
                        {pills.map((pill) => (
                          <span
                            key={pill.key}
                            className={`captured-input-pill ${pill.value > 0 ? "captured-input-pill--active" : ""}`}
                            data-testid={`captured-input-${pill.key}`}
                          >
                            <span className="captured-input-pill-label">{pill.label}</span>
                            <strong className="captured-input-pill-count">{pill.value}</strong>
                          </span>
                        ))}
                      </div>
                      {summary.total_inputs === 0 ? (
                        <p
                          className="captured-inputs-hint"
                          data-testid="captured-inputs-empty-hint"
                        >
                          Aucun input capturé sur ce run : lancez WuWa Helper en Administrateur
                          au-dessus de Wuthering Waves et vérifiez votre disposition clavier
                          (AZERTY/QWERTY) ou votre manette XInput.
                        </p>
                      ) : summary.action_log.length > 0 ? (
                        <div
                          className="captured-inputs-timeline"
                          data-testid="captured-inputs-timeline"
                        >
                          {summary.action_log.map((point, index) => (
                            <span
                              key={`${point.timestamp_secs.toFixed(3)}-${point.action}-${index}`}
                              className="captured-input-event-chip"
                            >
                              <span className="captured-input-event-ts">
                                {formatInputTimestamp(point.timestamp_secs)}
                              </span>
                              <strong className="captured-input-event-action">
                                {point.action}
                              </strong>
                            </span>
                          ))}
                        </div>
                      ) : null}
                    </>
                  );
                })()}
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
                              <strong>
                                {formatFindingMetric(finding.metric_value, meta.unit)}
                              </strong>
                            </span>
                            <span>
                              Cible :{" "}
                              <strong>
                                {formatFindingMetric(finding.target_value, meta.unit)}
                              </strong>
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
          ) : (
            <section
              className="card card-wide empty-state-card"
              data-testid="telemetry-report-empty-state"
            >
              <h3 className="empty-state-title">Aucun rapport post-run ouvert</h3>
              <p className="empty-state-subtitle">
                Démarrez une capture live en jeu (<code>{activeHotkeys.toggle_run}</code>), lancez
                une simulation démo ToA, ou ouvrez un run précédent depuis votre historique SQLite.
              </p>
              <div className="action-group">
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => void handleRunDemoSimulation()}
                  disabled={isRunningDemo}
                  data-testid="empty-state-run-demo-btn"
                >
                  {isRunningDemo ? "Simulation..." : "Lancer une simulation démo"}
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => setActiveSubTab("history")}
                  data-testid="empty-state-go-history-btn"
                >
                  Voir l'historique ({combatRuns.length} {combatRuns.length > 1 ? "runs" : "run"})
                </button>
              </div>
            </section>
          )}
        </div>
      )}

      {activeSubTab === "history" && (
        <div
          id="telemetry-subpanel-history"
          role="tabpanel"
          aria-labelledby="telemetry-subtab-history"
          className="page-stack"
        >
          <section className="card card-wide" aria-labelledby="combat-runs-history-heading">
            <div className="section-header-row">
              <div>
                <h2 id="combat-runs-history-heading" className="card-title">
                  Historique des Runs SQLite (
                  {isHistoryFiltered
                    ? `${filteredCombatRuns.length} / ${combatRuns.length}`
                    : combatRuns.length}
                  )
                </h2>
                <p className="card-description">
                  Runs live et simulations démo locaux — cliquez sur « Ouvrir » pour le rapport.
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

            {historyExportStatus && (
              <div
                className="success-banner"
                aria-live="polite"
                data-testid="history-export-status"
              >
                {historyExportStatus}
              </div>
            )}

            {combatRuns.length > 0 && (
              <div className="history-filters-bar" data-testid="history-filters-bar">
                <fieldset
                  className="trend-filter-pills"
                  aria-label="Filtrer l'historique par mode"
                  data-testid="history-mode-filters"
                >
                  {(
                    [
                      { id: "all", label: "Tous" },
                      { id: "toa", label: "ToA" },
                      { id: "whiwa", label: "WhiWa" },
                    ] as const
                  ).map((pill) => (
                    <button
                      key={pill.id}
                      type="button"
                      className={`trend-filter-pill ${
                        historyModeFilter === pill.id ? "trend-filter-pill--active" : ""
                      }`}
                      aria-pressed={historyModeFilter === pill.id}
                      onClick={() => setHistoryModeFilter(pill.id)}
                      data-testid={`history-filter-${pill.id}`}
                    >
                      {pill.label}
                    </button>
                  ))}
                </fieldset>
                <input
                  type="search"
                  className="history-search-input"
                  aria-label="Filtrer par étage ou note"
                  placeholder="Filtrer par étage ou note..."
                  value={historySearchQuery}
                  onChange={(e) => setHistorySearchQuery(e.target.value)}
                  data-testid="history-search-input"
                />
              </div>
            )}

            {combatRuns.length === 0 ? (
              <p className="empty-state">
                Aucun run enregistré pour le moment. Lancez une simulation démo ToA ou une capture
                live.
              </p>
            ) : filteredCombatRuns.length === 0 ? (
              <p className="empty-state" data-testid="history-filter-empty">
                Aucun run ne correspond aux filtres actuels.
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
                    {filteredCombatRuns.map((run) => {
                      const isActiveRow = activeRunId === run.id;
                      const isBusyRow =
                        openingRunId === run.id ||
                        exportingRunId === run.id ||
                        deletingRunId === run.id;
                      const runNote = extractRunNote(run);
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
                          <td>
                            <div>{run.floor_id ?? "--"}</div>
                            {runNote && (
                              <div
                                className="run-history-note"
                                data-testid={`combat-run-note-${run.id}`}
                              >
                                {runNote}
                              </div>
                            )}
                          </td>
                          <td>{run.duration_secs.toFixed(1)}s</td>
                          <td>
                            <strong>{formatNumber(run.observed_dps, 0)}</strong>
                            <span className="text-muted">
                              {" "}
                              /{" "}
                              {run.required_dps !== null ? formatNumber(run.required_dps, 0) : "--"}
                            </span>
                          </td>
                          <td>{run.boss_hp_remaining_pct.toFixed(1)}%</td>
                          <td className="runs-actions-cell">
                            {isActiveRow && (
                              <span
                                className="badge-zero-touch runs-opened-badge"
                                data-testid={`combat-run-opened-${run.id}`}
                              >
                                Ouvert ✓
                              </span>
                            )}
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
                              className="btn btn-sm"
                              aria-label={`Exporter Markdown pour ${run.id}`}
                              title="Exporter le rapport en Markdown (.md)"
                              onClick={() => void handleExportRunRow(run, "md")}
                              disabled={isBusyRow}
                            >
                              .md
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm"
                              aria-label={`Exporter CSV pour ${run.id}`}
                              title="Exporter la timeline en CSV (.csv)"
                              onClick={() => void handleExportRunRow(run, "csv")}
                              disabled={isBusyRow}
                            >
                              .csv
                            </button>
                            {confirmDeleteRunId === run.id ? (
                              <span
                                className="echo-delete-confirm"
                                data-testid={`confirm-delete-run-${run.id}`}
                              >
                                <button
                                  type="button"
                                  className="btn btn-sm btn-danger"
                                  aria-label={`Confirmer la suppression du run ${run.id}`}
                                  onClick={() => void handleDeleteRun(run)}
                                  disabled={isBusyRow}
                                >
                                  {deletingRunId === run.id ? "..." : "Confirmer"}
                                </button>
                                <button
                                  type="button"
                                  className="btn btn-sm"
                                  aria-label={`Annuler la suppression du run ${run.id}`}
                                  onClick={() => setConfirmDeleteRunId(null)}
                                  disabled={isBusyRow}
                                >
                                  Annuler
                                </button>
                              </span>
                            ) : (
                              <button
                                type="button"
                                className="btn btn-sm btn-danger"
                                aria-label={`Supprimer le run ${run.id}`}
                                onClick={() => setConfirmDeleteRunId(run.id)}
                                disabled={isBusyRow}
                              >
                                {deletingRunId === run.id ? "..." : "Supprimer"}
                              </button>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
                {nextRunsLimit !== null && combatRuns.length >= runsLimit && (
                  <div className="form-footer" data-testid="runs-pagination-footer">
                    <button
                      type="button"
                      className="btn btn-sm"
                      data-testid="load-more-runs-btn"
                      onClick={() => void handleLoadMoreRuns()}
                      disabled={isLoadingRuns}
                    >
                      {isLoadingRuns ? "Chargement..." : `Charger plus (jusqu'à ${nextRunsLimit})`}
                    </button>
                  </div>
                )}
              </div>
            )}

            {combatRuns.length >= 2 && <ProgressionTrendsPanel runs={combatRuns} />}
          </section>

          {combatRuns.length >= 2 && (
            <RunComparatorSection combatRuns={combatRuns} loadRunReport={loadRunReportCached} />
          )}
        </div>
      )}

      {activeSubTab === "settings" && (
        <div
          id="telemetry-subpanel-settings"
          role="tabpanel"
          aria-labelledby="telemetry-subtab-settings"
          className="page-stack"
          data-testid="capture-settings-panel"
        >
          <details className="ux-drawer" data-testid="telemetry-capture-overlay-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">
                <NavIcon kind="settings" size={15} />
                <span>
                  Source de capture, Clavier AZERTY/QWERTY, Raccourcis F7–F10 &amp; Apparence
                  Overlay
                </span>
              </span>
              <span className="ux-drawer-badge">
                {hudProfile} · {keyboardLayout}
              </span>
            </summary>

            <div className="ux-drawer-body page-stack">
              <section className="card card-wide" aria-labelledby="capture-settings-heading">
                <div className="section-header-row">
                  <div>
                    <h2 id="capture-settings-heading" className="card-title">
                      Paramètres Capture, Écran, Clavier &amp; Raccourcis
                    </h2>
                    <p className="card-description">
                      Cible DXGI, ratio HUD, clavier et raccourcis globaux F7–F10.
                    </p>
                  </div>
                  {capabilities?.notes && <span className="text-muted">{capabilities.notes}</span>}
                  {!capabilities && capabilitiesHint && (
                    <span className="text-muted">{capabilitiesHint}</span>
                  )}
                </div>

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
                              <option value={captureTarget}>
                                Cible enregistrée ({captureTarget})
                              </option>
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

                    <div className="field">
                      <label htmlFor="telemetry-keyboard-layout">Clavier</label>
                      <select
                        id="telemetry-keyboard-layout"
                        value={keyboardLayout}
                        onChange={(e) =>
                          void handleKeyboardLayoutChange(e.target.value as KeyboardLayout)
                        }
                      >
                        <option value="Azerty">AZERTY (A = Écho, E = Skill, R = Ult)</option>
                        <option value="Qwerty">QWERTY (Q = Écho, E = Skill, R = Ult)</option>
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
                            setHotkeysForm((prev) => ({
                              ...prev,
                              toggle_overlay_lock: e.target.value,
                            }))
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

                  <div className="capture-settings-actions">
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      onClick={() => void handleSaveCaptureSettings()}
                      disabled={isSavingSettings}
                    >
                      {isSavingSettings ? "Enregistrement..." : "Enregistrer les paramètres"}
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
                </div>
              </section>

              <section
                className="card card-wide"
                aria-labelledby="overlay-settings-heading"
                data-testid="overlay-settings-panel"
              >
                <h2 id="overlay-settings-heading" className="card-title">
                  Personnalisation Overlay HUD
                </h2>
                <p className="card-description">
                  Ajustez l'opacité, la taille, le mode compact/minimal et les métriques visibles
                  sur votre overlay transparent en jeu.
                </p>

                <div className="capture-settings-body">
                  <div className="overlay-hud-mode-field">
                    <span className="capture-hotkeys-title">Mode du HUD Overlay</span>
                    <div
                      className="optimizer-mode-bar overlay-hud-mode-bar"
                      role="toolbar"
                      aria-label="Mode du HUD Overlay"
                      data-testid="telemetry-overlay-mode-selector"
                    >
                      {OVERLAY_HUD_MODE_OPTIONS.map((opt) => {
                        const active = (overlaySettingsForm.hud_mode ?? "auto") === opt.id;
                        return (
                          <button
                            key={opt.id}
                            type="button"
                            className={`optimizer-mode-btn ${active ? "optimizer-mode-btn--active" : ""}`.trim()}
                            aria-pressed={active}
                            disabled={isSavingOverlaySettings}
                            onClick={() => void handleSelectOverlayHudMode(opt.id)}
                          >
                            {opt.label}
                          </button>
                        );
                      })}
                    </div>
                  </div>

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

                  <div className="overlay-settings-top-row">
                    <div className="field">
                      <label htmlFor="overlay-scale-slider">
                        Taille de l'Overlay :{" "}
                        <strong data-testid="overlay-scale-readout">
                          {Math.round((overlaySettingsForm.scale ?? 1) * 100)}%
                        </strong>
                      </label>
                      <input
                        id="overlay-scale-slider"
                        type="range"
                        min={75}
                        max={135}
                        step={5}
                        data-testid="overlay-scale-slider"
                        value={Math.round((overlaySettingsForm.scale ?? 1) * 100)}
                        onChange={(e) => {
                          const pct = Number(e.target.value);
                          setOverlaySettingsForm((prev) => ({
                            ...prev,
                            scale: pct / 100,
                          }));
                        }}
                      />
                    </div>

                    <label className="telemetry-checkbox-label" htmlFor="overlay-minimal-mode">
                      <input
                        id="overlay-minimal-mode"
                        type="checkbox"
                        data-testid="overlay-minimal-checkbox"
                        checked={Boolean(overlaySettingsForm.minimal)}
                        onChange={(e) =>
                          setOverlaySettingsForm((prev) => ({
                            ...prev,
                            minimal: e.target.checked,
                          }))
                        }
                      />
                      <span>Mode Minimal (1 ligne)</span>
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

                      <label
                        className="telemetry-checkbox-label"
                        htmlFor="overlay-toggle-active-slot"
                      >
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
              </section>
            </div>
          </details>

          <details className="ux-drawer" data-testid="telemetry-calibration-diag-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">
                Calibration ROI, Diagnostic Capture &amp; OCR (4 zones)
              </span>
              <span className="ux-drawer-badge">
                {anyRoiCustomized ? "ROI personnalisé" : `Défaut ${hudProfile}`}
              </span>
            </summary>

            <div className="ux-drawer-body">
              <div className="capture-settings-body">
                <div className="capture-health-card" data-testid="capture-health-card">
                  <div className="capture-health-header">
                    <div>
                      <strong className="capture-health-title">
                        Diagnostic Capture &amp; OCR (4 zones)
                      </strong>
                      <span className="text-muted capture-health-subtitle">
                        Vérifie en 1 clic l'écran, le Timer ToA / WhiWa, le Score WhiWa et l'OCR
                        Écho / Perso.
                      </span>
                    </div>
                    <div className="action-group">
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        data-testid="run-all-capture-diagnostics-btn"
                        onClick={() => void handleRunAllCaptureDiagnostics()}
                        disabled={isRunningAllDiag || isTestingCapture || isDiagnosingImage}
                      >
                        {isRunningAllDiag ? "Diagnostic en cours..." : "Diagnostic Tout-en-Un"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        data-testid="diagnose-image-btn"
                        onClick={() => diagnoseImageInputRef.current?.click()}
                        disabled={isDiagnosingImage || isRunningAllDiag || isTestingCapture}
                      >
                        {isDiagnosingImage ? "Analyse de l'image..." : "Tester sur une image"}
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => void handleTestCaptureDiagnostics()}
                        disabled={isTestingCapture}
                      >
                        {isTestingCapture
                          ? "Capture en cours..."
                          : "Tester la capture (Aperçu Timer)"}
                      </button>
                      <input
                        ref={diagnoseImageInputRef}
                        type="file"
                        accept="image/png,image/jpeg,image/webp"
                        data-testid="diagnose-image-file-input"
                        style={{ display: "none" }}
                        onChange={(e) => void handleDiagnoseImageFileChange(e)}
                      />
                      {hasAnyCaptureDiag && (
                        <button
                          type="button"
                          className="btn btn-sm"
                          data-testid="copy-all-in-one-diag-btn"
                          onClick={() => void handleCopyAllInOneDiagnostics()}
                        >
                          {copyDiagStatus === "copied"
                            ? "Diagnostic copié !"
                            : "Copier le diagnostic (Markdown)"}
                        </button>
                      )}
                    </div>
                  </div>

                  {copyDiagError && (
                    <div
                      className="warning-banner"
                      role="alert"
                      data-testid="copy-all-in-one-diag-error"
                    >
                      {copyDiagError}
                    </div>
                  )}

                  {hasAnyCaptureDiag && (
                    <>
                      {offlineImageLabel && (
                        <div className="badge-row">
                          <span className="badge-sonata" data-testid="diag-offline-image-badge">
                            Test hors-jeu sur image : {offlineImageLabel}
                          </span>
                        </div>
                      )}
                      <div className="capture-health-strip" data-testid="capture-health-strip">
                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.screen.tone}`}
                          data-testid="health-pill-screen"
                        >
                          <span className="capture-health-pill-label">Capture Écran</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.screen.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.timer.tone}`}
                          data-testid="health-pill-timer"
                        >
                          <span className="capture-health-pill-label">Timer ToA / WhiWa</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.timer.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.whiwa.tone}`}
                          data-testid="health-pill-whiwa"
                        >
                          <span className="capture-health-pill-label">Score WhiWa</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.whiwa.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.ocr.tone}`}
                          data-testid="health-pill-ocr"
                        >
                          <span className="capture-health-pill-label">Écho / Perso OCR</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.ocr.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.bossHp.tone}`}
                          data-testid="diag-boss-hp"
                        >
                          <span className="capture-health-pill-label">PV Boss</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.bossHp.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.concerto.tone}`}
                          data-testid="diag-concerto"
                        >
                          <span className="capture-health-pill-label">Concerto</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.concerto.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.activeSlot.tone}`}
                          data-testid="diag-active-slot"
                        >
                          <span className="capture-health-pill-label">Slot actif</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.activeSlot.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.resonanceChain.tone}`}
                          data-testid="diag-resonance-chain"
                        >
                          <span className="capture-health-pill-label">Chaîne S0–S6</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.resonanceChain.text}
                          </strong>
                        </div>

                        <div
                          className={`capture-health-pill capture-health-pill--${captureHealthPills.forte.tone}`}
                          data-testid="diag-forte"
                        >
                          <span className="capture-health-pill-label">Forte</span>
                          <strong className="capture-health-pill-value">
                            {captureHealthPills.forte.text}
                          </strong>
                        </div>
                      </div>

                      {hasRunAllDiag && (
                        <details
                          className="expert-drawer"
                          open={allDiagDrawerOpen}
                          onToggle={(e) => setAllDiagDrawerOpen(e.currentTarget.open)}
                          data-testid="all-capture-previews-drawer"
                        >
                          <summary className="expert-drawer-summary">
                            <span className="expert-drawer-title">
                              Aperçus B&amp;W des 4 zones OCR (Timer · WhiWa · Écho · Perso)
                            </span>
                          </summary>
                          <div className="expert-drawer-body">
                            <div className="capture-health-thumbs">
                              <figure className="capture-diagnostics-figure">
                                <figcaption>Timer B&amp;W</figcaption>
                                {captureDiag?.timer_bw_png_base64 ? (
                                  <img
                                    src={captureDiag.timer_bw_png_base64}
                                    alt="Aperçu B&W zone Timer"
                                    className="capture-diagnostics-img capture-diagnostics-img--thumb"
                                    data-testid="all-diag-timer-bw-img"
                                  />
                                ) : (
                                  <span className="text-muted capture-thumb-empty">
                                    Non disponible
                                  </span>
                                )}
                              </figure>
                              <figure className="capture-diagnostics-figure">
                                <figcaption>Score WhiWa B&amp;W</figcaption>
                                {captureDiag?.whiwa_score_bw_png_base64 ? (
                                  <img
                                    src={captureDiag.whiwa_score_bw_png_base64}
                                    alt="Aperçu B&W zone Score WhiWa"
                                    className="capture-diagnostics-img capture-diagnostics-img--thumb"
                                    data-testid="all-diag-whiwa-bw-img"
                                  />
                                ) : (
                                  <span className="text-muted capture-thumb-empty">
                                    Non disponible
                                  </span>
                                )}
                              </figure>
                              <figure className="capture-diagnostics-figure">
                                <figcaption>Écho B&amp;W</figcaption>
                                {echoCaptureDiag?.echo_preprocessed_png_base64 ? (
                                  <img
                                    src={echoCaptureDiag.echo_preprocessed_png_base64}
                                    alt="Aperçu B&W panneau Écho"
                                    className="capture-diagnostics-img capture-diagnostics-img--thumb"
                                    data-testid="all-diag-echo-bw-img"
                                  />
                                ) : (
                                  <span className="text-muted capture-thumb-empty">
                                    Non disponible
                                  </span>
                                )}
                              </figure>
                              <figure className="capture-diagnostics-figure">
                                <figcaption>Perso / Arme B&amp;W</figcaption>
                                {rosterCaptureDiag?.preprocessed_png_base64 ? (
                                  <img
                                    src={rosterCaptureDiag.preprocessed_png_base64}
                                    alt="Aperçu B&W panneau Perso / Arme"
                                    className="capture-diagnostics-img capture-diagnostics-img--thumb"
                                    data-testid="all-diag-roster-bw-img"
                                  />
                                ) : (
                                  <span className="text-muted capture-thumb-empty">
                                    Non disponible
                                  </span>
                                )}
                              </figure>
                            </div>
                          </div>
                        </details>
                      )}
                    </>
                  )}
                </div>

                <div className="roi-calibration-section" data-testid="capture-roi-calibration">
                  <div className="capture-hotkeys-header">
                    <span className="capture-hotkeys-title">
                      Presets ROI (1 clic) &amp; Calibration
                    </span>
                    <div className="action-group">
                      <button
                        type="button"
                        className={`btn btn-sm ${hudProfile === "16:9" ? "btn-primary" : ""}`}
                        onClick={() => handleHudProfileChange("16:9")}
                        data-testid="roi-preset-16-9-btn"
                      >
                        16:9
                      </button>
                      <button
                        type="button"
                        className={`btn btn-sm ${hudProfile === "21:9" ? "btn-primary" : ""}`}
                        onClick={() => handleHudProfileChange("21:9")}
                        data-testid="roi-preset-21-9-btn"
                      >
                        21:9
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={handleResetRoiDefaults}
                        data-testid="reset-roi-defaults-btn"
                      >
                        Réinitialiser les ROI par défaut
                      </button>
                    </div>
                  </div>

                  <details className="expert-drawer" data-testid="manual-roi-calibration-drawer">
                    <summary className="expert-drawer-summary">
                      <span className="expert-drawer-title">
                        Calibration manuelle des zones ROI (Avancé)
                      </span>
                      <span className="badge-sonata">
                        {anyRoiCustomized ? "Personnalisé" : `Défaut ${hudProfile}`}
                      </span>
                    </summary>
                    <div className="expert-drawer-body roi-calibration-drawer-body">
                      <div className="roi-calibration-group">
                        <div className="roi-calibration-group-header">
                          <span className="roi-calibration-group-label">Timer ROI (%)</span>
                          <span className="text-muted">
                            {timerRoiCustomized
                              ? "Surcharge personnalisée"
                              : `Défaut ${hudProfile}`}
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

                      <div className="roi-calibration-group">
                        <div className="roi-calibration-group-header">
                          <span className="roi-calibration-group-label">Score WhiWa ROI (%)</span>
                          <span className="text-muted">
                            {whiwaRoiCustomized
                              ? "Surcharge personnalisée"
                              : `Défaut ${hudProfile}`}
                          </span>
                        </div>
                        <div className="roi-calibration-grid">
                          <div className="field">
                            <label htmlFor="roi-whiwa-x">WhiWa X (%)</label>
                            <input
                              id="roi-whiwa-x"
                              type="number"
                              min={0}
                              max={99}
                              step="0.5"
                              value={whiwaRoiDraft.x}
                              onChange={(e) => handleWhiwaRoiFieldChange("x", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-whiwa-y">WhiWa Y (%)</label>
                            <input
                              id="roi-whiwa-y"
                              type="number"
                              min={0}
                              max={99}
                              step="0.5"
                              value={whiwaRoiDraft.y}
                              onChange={(e) => handleWhiwaRoiFieldChange("y", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-whiwa-w">WhiWa Largeur (%)</label>
                            <input
                              id="roi-whiwa-w"
                              type="number"
                              min={1}
                              max={100}
                              step="0.5"
                              value={whiwaRoiDraft.w}
                              onChange={(e) => handleWhiwaRoiFieldChange("w", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-whiwa-h">WhiWa Hauteur (%)</label>
                            <input
                              id="roi-whiwa-h"
                              type="number"
                              min={1}
                              max={100}
                              step="0.5"
                              value={whiwaRoiDraft.h}
                              onChange={(e) => handleWhiwaRoiFieldChange("h", e.target.value)}
                            />
                          </div>
                        </div>
                      </div>

                      <div className="roi-calibration-group">
                        <div className="roi-calibration-group-header">
                          <span className="roi-calibration-group-label">
                            Panneau Perso / Arme ROI (%)
                          </span>
                          <span className="text-muted">
                            {resonatorRoiCustomized
                              ? "Surcharge personnalisée"
                              : `Défaut ${hudProfile}`}
                          </span>
                        </div>
                        <div className="roi-calibration-grid">
                          <div className="field">
                            <label htmlFor="roi-resonator-x">Perso X (%)</label>
                            <input
                              id="roi-resonator-x"
                              type="number"
                              min={0}
                              max={99}
                              step="0.5"
                              value={resonatorRoiDraft.x}
                              onChange={(e) => handleResonatorRoiFieldChange("x", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-resonator-y">Perso Y (%)</label>
                            <input
                              id="roi-resonator-y"
                              type="number"
                              min={0}
                              max={99}
                              step="0.5"
                              value={resonatorRoiDraft.y}
                              onChange={(e) => handleResonatorRoiFieldChange("y", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-resonator-w">Perso Largeur (%)</label>
                            <input
                              id="roi-resonator-w"
                              type="number"
                              min={1}
                              max={100}
                              step="0.5"
                              value={resonatorRoiDraft.w}
                              onChange={(e) => handleResonatorRoiFieldChange("w", e.target.value)}
                            />
                          </div>
                          <div className="field">
                            <label htmlFor="roi-resonator-h">Perso Hauteur (%)</label>
                            <input
                              id="roi-resonator-h"
                              type="number"
                              min={1}
                              max={100}
                              step="0.5"
                              value={resonatorRoiDraft.h}
                              onChange={(e) => handleResonatorRoiFieldChange("h", e.target.value)}
                            />
                          </div>
                        </div>
                      </div>
                    </div>
                  </details>
                </div>

                {captureDiagError && (
                  <div
                    className="error-banner"
                    role="alert"
                    data-testid="capture-diagnostics-error"
                  >
                    <span className="error-code">{captureDiagError.code}</span>
                    <span>{captureDiagError.message}</span>
                  </div>
                )}

                {captureDiag && (
                  <div
                    className="capture-diagnostics-card"
                    data-testid="capture-diagnostics-preview"
                  >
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
                        ⚠️ Écran noir détecté ! Vérifiez que le jeu tourne en mode Fenêtré sans
                        bordure (Borderless) ou sélectionnez directement votre Écran dans « Source
                        de capture ».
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
                      {(captureDiag.raw_whiwa_score_ocr !== undefined ||
                        captureDiag.parsed_whiwa_score !== undefined ||
                        captureDiag.whiwa_score_crop_png_base64) && (
                        <>
                          <div className="capture-diagnostics-metric">
                            <span className="telemetry-live-metric-label">OCR WhiWa brut</span>
                            <strong data-testid="diag-raw-whiwa-ocr">
                              {captureDiag.raw_whiwa_score_ocr?.trim()
                                ? `"${captureDiag.raw_whiwa_score_ocr.trim()}"`
                                : "vide"}
                            </strong>
                          </div>
                          <div className="capture-diagnostics-metric">
                            <span className="telemetry-live-metric-label">Score WhiWa parsé</span>
                            <strong data-testid="diag-parsed-whiwa-score">
                              {captureDiag.parsed_whiwa_score !== null &&
                              captureDiag.parsed_whiwa_score !== undefined
                                ? `${formatNumber(captureDiag.parsed_whiwa_score, 0)} pts`
                                : "--"}
                            </strong>
                          </div>
                        </>
                      )}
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
                      {captureDiag.whiwa_score_crop_png_base64 && (
                        <figure className="capture-diagnostics-figure">
                          <figcaption>Zone Score WhiWa brute (whiwa_score)</figcaption>
                          <img
                            src={captureDiag.whiwa_score_crop_png_base64}
                            alt="Aperçu brut de la zone Score WhiWa capturée"
                            className="capture-diagnostics-img"
                            data-testid="diag-whiwa-crop-img"
                          />
                        </figure>
                      )}
                      {captureDiag.whiwa_score_bw_png_base64 && (
                        <figure className="capture-diagnostics-figure">
                          <figcaption>Filtre B&amp;W Score WhiWa envoyé à l'OCR</figcaption>
                          <img
                            src={captureDiag.whiwa_score_bw_png_base64}
                            alt="Aperçu noir et blanc du Score WhiWa envoyé à l'OCR"
                            className="capture-diagnostics-img"
                            data-testid="diag-whiwa-bw-img"
                          />
                        </figure>
                      )}
                    </div>
                  </div>
                )}
              </div>
            </div>
          </details>
        </div>
      )}
    </div>
  );
}
