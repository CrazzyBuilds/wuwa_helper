import type {
  CombatRunRecord,
  DiagnosticVerdict,
  EndgameMode,
  ExecutionFindingKind,
  FieldTimeSegment,
  RunDiagnosticReport,
} from "../../shared/ipc";

export type TrendModeFilter = "all" | "toa" | "whiwa";
export type TrendMetricKey = "avgDps" | "avgRotationSecs" | "whiwaScore";

export interface RunTrendPoint {
  id: string;
  createdAt: string;
  label: string;
  mode: "toa" | "whiwa";
  avgDps: number | null;
  avgRotationSecs: number | null;
  whiwaScore: number | null;
  verdict: DiagnosticVerdict | null;
}

const VERDICT_LABELS: Record<DiagnosticVerdict, string> = {
  Cleared: "Clear 3★ validé",
  SkillIssueClearable: "Clearable sans changer de build",
  BuildGap: "Build / Team Gap",
  InsufficientData: "Données insuffisantes",
};

const FINDING_TITLES: Record<ExecutionFindingKind, string> = {
  RotationTooLong: "Rotation trop longue",
  ExcessiveDowntime: "Downtime excessif",
  ExcessiveDodging: "Esquives excessives",
  SupportFieldTimeHigh: "Temps terrain Support élevé",
  PotentialErDeficit: "Déficit potentiel d'Energy Regen",
};

const VALID_VERDICTS = new Set<DiagnosticVerdict>([
  "Cleared",
  "SkillIssueClearable",
  "BuildGap",
  "InsufficientData",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function finiteNumberOrNull(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function formatModeLabel(mode: EndgameMode): string {
  return mode === "WhiWa" ? "Whimpering Wastes (WhiWa)" : "Tower of Adversity (ToA)";
}

function formatMdNumber(value: number | null | undefined, decimals = 0): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "--";
  }
  return value.toLocaleString("en-US", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
}

function formatSignedSeconds(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "--";
  }
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(1)}s`;
}

function formatCsvNumber(value: number | null | undefined, decimals: number): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "";
  }
  return value.toFixed(decimals);
}

function sanitizeMarkdownCell(text: string): string {
  return text.replace(/\|/g, "\\|").replace(/\r?\n/g, " ").trim();
}

export function escapeCsvCell(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

export function buildReportExportFilename(
  report: RunDiagnosticReport,
  extension: "md" | "csv",
): string {
  const slug = report.floor_name
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 64);
  const safeSlug = slug || "combat-run";
  return `wuwa-run-${safeSlug}.${extension}`;
}

export function formatRunReportMarkdown(report: RunDiagnosticReport): string {
  const verdictLabel = VERDICT_LABELS[report.verdict] ?? report.verdict;
  const lines: string[] = [
    `# Rapport de Run — ${report.floor_name}`,
    "",
    `- **Étage / Stage :** ${report.floor_name}`,
    `- **Mode :** ${formatModeLabel(report.mode)}`,
    `- **Verdict :** ${verdictLabel} (\`${report.verdict}\`)`,
    `- **Résumé :** ${report.summary_message}`,
  ];
  const trimmedNote = report.note?.trim();
  if (trimmedNote) {
    lines.push(`- **Note :** ${trimmedNote}`);
  }
  lines.push(
    "",
    "## Métriques clés",
    "",
    "| Métrique | Valeur |",
    "| --- | --- |",
    `| Durée | ${formatMdNumber(report.duration_secs, 1)}s |`,
  );

  const isWhiwa = report.mode === "WhiWa";
  if (isWhiwa && report.whiwa_summary) {
    const w = report.whiwa_summary;
    lines.push(
      `| Grade WhiWa | ${w.grade} |`,
      `| Score WhiWa | ${formatMdNumber(w.final_score, 0)} pts |`,
      `| Rythme WhiWa | ${formatMdNumber(w.points_per_sec, 1)} pts/s (${formatMdNumber(w.points_per_sec * 60, 0)} pts/min) |`,
      `| Score projeté WhiWa | ${formatMdNumber(w.projected_score, 0)} pts |`,
    );
  }

  const includeBossDpsRows = !isWhiwa || report.timeline.length > 0;
  if (includeBossDpsRows) {
    lines.push(
      `| PV Boss restants | ${formatMdNumber(report.boss_hp_remaining_pct, 1)}% |`,
      `| DPS moyen observé | ${formatMdNumber(report.observed_dps, 0)} |`,
      `| DPS théorique équipe | ${formatMdNumber(report.theoretical_team_dps, 0)} |`,
      `| DPS requis 3★ | ${formatMdNumber(report.required_dps, 0)} |`,
      `| Efficacité d'exécution | ${
        report.execution_efficiency_pct !== null && Number.isFinite(report.execution_efficiency_pct)
          ? `${report.execution_efficiency_pct.toFixed(1)}%`
          : "--"
      } |`,
      `| Pace Delta (avance / retard) | ${formatSignedSeconds(report.pace_delta_secs)} |`,
    );
  }

  lines.push(
    `| Rotation moyenne / cible | ${
      report.measured_avg_rotation_secs !== null &&
      Number.isFinite(report.measured_avg_rotation_secs)
        ? `${report.measured_avg_rotation_secs.toFixed(1)}s`
        : "--"
    } / ${formatMdNumber(report.target_rotation_secs, 1)}s |`,
    `| Downtime | ${formatMdNumber(report.downtime_secs, 1)}s |`,
    `| Esquives | ${report.dodge_count} |`,
    `| Inputs capturés | ${report.total_inputs} |`,
  );

  if (report.concerto_summary) {
    const c = report.concerto_summary;
    lines.push(
      `| Efficacité Outro (Concerto ≥ 90 %) | ${c.outro_ready_swaps}/${c.total_swaps} swaps (${formatMdNumber(c.outro_efficiency_pct, 0)}%) · moy. ${formatMdNumber(c.avg_concerto_at_swap_pct, 0)}% · pic ${formatMdNumber(c.peak_concerto_pct, 0)}% |`,
    );
  }

  if (report.whiwa_summary) {
    const w = report.whiwa_summary;
    lines.push(
      "",
      "## Whimpering Wastes (WhiWa)",
      "",
      `- **Grade :** ${w.grade}`,
      `- **Score final :** ${formatMdNumber(w.final_score, 0)} pts`,
      `- **Paliers S / SS / SSS :** ${formatMdNumber(w.target_s_score, 0)} / ${formatMdNumber(w.target_ss_score, 0)} / ${formatMdNumber(w.target_sss_score, 0)}`,
      `- **Rythme :** ${formatMdNumber(w.points_per_sec, 1)} pts/s (${formatMdNumber(w.points_per_sec * 60, 0)} pts/min)`,
      `- **Score projeté :** ${formatMdNumber(w.projected_score, 0)} pts`,
    );
  }

  if (report.input_summary) {
    const inp = report.input_summary;
    const apm =
      inp.actions_per_minute !== undefined && Number.isFinite(inp.actions_per_minute)
        ? inp.actions_per_minute
        : report.duration_secs > 0
          ? inp.total_inputs / (report.duration_secs / 60)
          : 0;
    lines.push(
      "",
      "## Inputs capturés",
      "",
      `- **Total :** ${inp.total_inputs} (${formatMdNumber(apm, 1)} APM)`,
      `- **Swaps :** ${inp.swap_count} | **Skill :** ${inp.skill_count} | **Libération :** ${inp.liberation_count} | **Écho :** ${inp.echo_count}`,
      `- **Esquive :** ${inp.dodge_count} | **Basique :** ${inp.basic_attack_count} | **Lourde :** ${inp.heavy_attack_count} | **Saut :** ${inp.jump_count}`,
    );
  }

  lines.push("", "## Répartition du Temps Terrain (Field-Time)", "");
  if (report.field_shares.length === 0) {
    lines.push("_Aucune donnée de temps terrain enregistrée._");
  } else {
    lines.push("| Slot | Résonateur | Temps (s) | Part (%) |", "| --- | --- | --- | --- |");
    for (const share of report.field_shares) {
      lines.push(
        `| Slot ${share.slot} | ${sanitizeMarkdownCell(share.member_name)} | ${formatMdNumber(share.total_secs, 1)}s | ${formatMdNumber(share.share_pct, 1)}% |`,
      );
    }
  }

  if (report.rotation_cycles && report.rotation_cycles.length > 0) {
    lines.push(
      "",
      "## Détail par rotation",
      "",
      "| Rotation | Fenêtre | Durée | Slots | Inputs | Libérations |",
      "| --- | --- | --- | --- | --- | --- |",
    );
    for (const cycle of report.rotation_cycles) {
      const slots =
        cycle.slots_visited.length > 0
          ? cycle.slots_visited.map((slot) => `P${slot}`).join(" → ")
          : "--";
      lines.push(
        `| #${cycle.cycle_index} | ${formatMdNumber(cycle.start_secs, 1)}s → ${formatMdNumber(cycle.end_secs, 1)}s | ${formatMdNumber(cycle.duration_secs, 1)}s | ${slots} | ${cycle.input_count} | ${cycle.liberation_count} |`,
      );
    }
  }

  lines.push("", `## Pistes d'amélioration (${report.findings.length})`, "");
  if (report.findings.length === 0) {
    lines.push("_Aucune anomalie d'exécution majeure détectée sur ce run._");
  } else {
    for (const finding of report.findings) {
      const title = FINDING_TITLES[finding.kind] ?? finding.kind;
      const unit =
        finding.kind === "ExcessiveDodging" || finding.kind === "SupportFieldTimeHigh" ? "%" : "s";
      lines.push(
        `- **[${finding.severity.toUpperCase()}] ${title}** (mesuré : ${formatMdNumber(finding.metric_value, 1)}${unit} vs cible : ${formatMdNumber(finding.target_value, 1)}${unit}) — ${finding.message}`,
      );
    }
  }

  return `${lines.join("\n")}\n`;
}

function resolveActiveSlotAtTime(
  segments: ReadonlyArray<FieldTimeSegment>,
  elapsedSecs: number,
): string {
  if (!Number.isFinite(elapsedSecs) || segments.length === 0) {
    return "";
  }
  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    const isLast = i === segments.length - 1;
    const withinEnd = isLast ? elapsedSecs <= seg.end_secs + 1e-6 : elapsedSecs < seg.end_secs;
    if (elapsedSecs >= seg.start_secs - 1e-6 && withinEnd) {
      return String(seg.slot);
    }
  }
  return "";
}

export function formatRunReportCsv(report: RunDiagnosticReport): string {
  const header = [
    "time_secs",
    "boss_hp_pct",
    "rolling_dps",
    "cumulative_dps",
    "pace_delta_secs",
    "active_slot",
  ];
  const rows: string[] = [header.map(escapeCsvCell).join(",")];

  for (const point of report.timeline) {
    const cells = [
      formatCsvNumber(point.elapsed_secs, 2),
      formatCsvNumber(point.boss_hp_pct, 2),
      formatCsvNumber(point.rolling_dps, 1),
      formatCsvNumber(point.cumulative_dps, 1),
      formatCsvNumber(point.pace_delta_secs, 2),
      resolveActiveSlotAtTime(report.field_segments, point.elapsed_secs),
    ];
    rows.push(cells.map(escapeCsvCell).join(","));
  }

  return `${rows.join("\n")}\n`;
}

function unwrapStoredPayload(firstEvent: unknown): Record<string, unknown> | null {
  if (!isRecord(firstEvent)) {
    return null;
  }
  if (firstEvent.kind === "diagnostic_report_v1" && isRecord(firstEvent.report)) {
    return firstEvent.report;
  }
  return firstEvent;
}

function normalizeRunMode(
  recordMode: string,
  payload: Record<string, unknown> | null,
): "toa" | "whiwa" {
  const payloadMode = typeof payload?.mode === "string" ? payload.mode.toLowerCase() : "";
  if (payloadMode.includes("whiwa") || payloadMode.includes("whimpering")) {
    return "whiwa";
  }
  const normalizedRecord = recordMode.trim().toLowerCase();
  if (normalizedRecord.includes("whiwa") || normalizedRecord.includes("whimpering")) {
    return "whiwa";
  }
  return "toa";
}

function parseVerdict(value: unknown): DiagnosticVerdict | null {
  if (typeof value === "string" && VALID_VERDICTS.has(value as DiagnosticVerdict)) {
    return value as DiagnosticVerdict;
  }
  return null;
}

export function extractRunTrendPoints(
  runs: ReadonlyArray<CombatRunRecord>,
  modeFilter: TrendModeFilter = "all",
): RunTrendPoint[] {
  const extracted: Array<{ point: RunTrendPoint; index: number; timestampMs: number }> = [];

  for (let idx = 0; idx < runs.length; idx += 1) {
    const run = runs[idx];
    if (!run || typeof run.id !== "string" || run.id.trim() === "") {
      continue;
    }

    const firstEvent = Array.isArray(run.events) ? run.events[0] : undefined;
    const payload = unwrapStoredPayload(firstEvent);
    const mode = normalizeRunMode(run.mode ?? "", payload);

    if (modeFilter !== "all" && mode !== modeFilter) {
      continue;
    }

    const runRecord = run as unknown as Record<string, unknown>;
    const rawDps =
      finiteNumberOrNull(run.observed_dps) ??
      finiteNumberOrNull(runRecord.average_dps) ??
      finiteNumberOrNull(payload?.observed_dps) ??
      finiteNumberOrNull(payload?.average_dps);
    const avgDps = rawDps !== null && rawDps >= 0 ? rawDps : null;

    const rawRotation =
      finiteNumberOrNull(payload?.measured_avg_rotation_secs) ??
      finiteNumberOrNull(payload?.avg_rotation_secs);
    const avgRotationSecs = rawRotation !== null && rawRotation > 0 ? rawRotation : null;

    const whiwaSummary = isRecord(payload?.whiwa_summary) ? payload.whiwa_summary : null;
    const rawWhiwaScore =
      finiteNumberOrNull(whiwaSummary?.final_score) ??
      finiteNumberOrNull(payload?.whiwa_score) ??
      finiteNumberOrNull(payload?.final_score);
    const whiwaScore = rawWhiwaScore !== null && rawWhiwaScore >= 0 ? rawWhiwaScore : null;

    if (avgDps === null && avgRotationSecs === null && whiwaScore === null) {
      continue;
    }

    const floorName =
      typeof payload?.floor_name === "string" && payload.floor_name.trim().length > 0
        ? payload.floor_name.trim()
        : null;
    const label = floorName ?? run.floor_id ?? run.mode;
    const verdict = parseVerdict(payload?.verdict);
    const createdAt = typeof run.created_at === "string" ? run.created_at : "";
    const parsedTime = Date.parse(createdAt);

    extracted.push({
      point: {
        id: run.id,
        createdAt,
        label,
        mode,
        avgDps,
        avgRotationSecs,
        whiwaScore,
        verdict,
      },
      index: idx,
      timestampMs: Number.isFinite(parsedTime) ? parsedTime : Number.NaN,
    });
  }

  extracted.sort((a, b) => {
    const aValid = Number.isFinite(a.timestampMs);
    const bValid = Number.isFinite(b.timestampMs);
    if (aValid && bValid && a.timestampMs !== b.timestampMs) {
      return a.timestampMs - b.timestampMs;
    }
    if (aValid !== bValid) {
      return aValid ? -1 : 1;
    }
    if (a.point.createdAt !== b.point.createdAt) {
      return a.point.createdAt.localeCompare(b.point.createdAt);
    }
    return a.index - b.index;
  });

  return extracted.map((item) => item.point);
}
