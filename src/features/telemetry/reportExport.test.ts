import { describe, expect, it } from "vitest";
import type { CombatRunRecord, RunDiagnosticReport } from "../../shared/ipc";
import {
  buildReportExportFilename,
  escapeCsvCell,
  extractRunTrendPoints,
  formatRunReportCsv,
  formatRunReportMarkdown,
} from "./reportExport";

const SAMPLE_TOA_REPORT: RunDiagnosticReport = {
  mode: "Toa",
  floor_name: "Hazard Tower F4 — Fallacy of No Return",
  duration_secs: 84.5,
  boss_hp_remaining_pct: 12.3,
  observed_dps: 36420,
  theoretical_team_dps: 45000,
  required_dps: 38000,
  execution_efficiency_pct: 80.9,
  pace_delta_secs: -4.2,
  measured_avg_rotation_secs: 28.4,
  target_rotation_secs: 25.0,
  downtime_secs: 5.1,
  dodge_count: 7,
  total_inputs: 112,
  field_segments: [
    { slot: 1, member_name: "Jinhsi", start_secs: 0, end_secs: 15, duration_secs: 15 },
    { slot: 2, member_name: "Zhezhi", start_secs: 15, end_secs: 30, duration_secs: 15 },
  ],
  field_shares: [
    { slot: 1, member_name: "Jinhsi", total_secs: 44.2, share_pct: 52.3 },
    { slot: 2, member_name: "Zhezhi", total_secs: 23.8, share_pct: 28.2 },
    { slot: 3, member_name: "Shorekeeper", total_secs: 16.5, share_pct: 19.5 },
  ],
  timeline: [
    {
      elapsed_secs: 0,
      boss_hp_pct: 100,
      cumulative_dps: 0,
      rolling_dps: 0,
      required_dps: 38000,
      pace_delta_secs: 0,
    },
    {
      elapsed_secs: 10,
      boss_hp_pct: 86.5,
      cumulative_dps: 35000,
      rolling_dps: 36500.4,
      required_dps: 38000,
      pace_delta_secs: -1.5,
    },
    {
      elapsed_secs: 25,
      boss_hp_pct: 64.25,
      cumulative_dps: 36420,
      rolling_dps: 37120,
      required_dps: 38000,
      pace_delta_secs: null,
    },
  ],
  findings: [
    {
      kind: "RotationTooLong",
      severity: "high",
      message: "Average rotation took 28.4s vs 25.0s target.",
      metric_value: 28.4,
      target_value: 25.0,
    },
    {
      kind: "ExcessiveDodging",
      severity: "medium",
      message: "Dodge ratio exceeded 12.0%.",
      metric_value: 15.2,
      target_value: 12.0,
    },
  ],
  verdict: "SkillIssueClearable",
  summary_message: "Votre build dépasse le DPS requis 3★ : optimisez vos rotations pour clear.",
};

const SAMPLE_WHIWA_REPORT: RunDiagnosticReport = {
  ...SAMPLE_TOA_REPORT,
  mode: "WhiWa",
  floor_name: "Whimpering Wastes — Infinite Torrents",
  verdict: "Cleared",
  pace_delta_secs: 6.5,
  field_shares: [],
  findings: [],
  summary_message: "WhiWa Grade SS — Score 5600 / 4500 cible S.",
  whiwa_summary: {
    final_score: 5600,
    target_s_score: 4500,
    target_ss_score: 5490,
    target_sss_score: 6480,
    points_per_sec: 23.3,
    projected_score: 5600,
    grade: "SS",
  },
};

describe("reportExport", () => {
  it("formats a ToA RunDiagnosticReport into clean GitHub-flavored Markdown", () => {
    const md = formatRunReportMarkdown(SAMPLE_TOA_REPORT);

    expect(md).toContain("# Rapport de Run — Hazard Tower F4 — Fallacy of No Return");
    expect(md).toContain("Tower of Adversity (ToA)");
    expect(md).toContain("Clearable sans changer de build (`SkillIssueClearable`)");
    expect(md).toContain("| Durée | 84.5s |");
    expect(md).toContain("| DPS moyen observé | 36,420 |");
    expect(md).toContain("| DPS théorique équipe | 45,000 |");
    expect(md).toContain("| DPS requis 3★ | 38,000 |");
    expect(md).toContain("| Pace Delta (avance / retard) | -4.2s |");
    expect(md).toContain("| Rotation moyenne / cible | 28.4s / 25.0s |");
    expect(md).toContain("| Downtime | 5.1s |");
    expect(md).toContain("| Esquives | 7 |");
    expect(md).toContain("| Slot 1 | Jinhsi | 44.2s | 52.3% |");
    expect(md).toContain("| Slot 3 | Shorekeeper | 16.5s | 19.5% |");
    expect(md).toContain(
      "**[HIGH] Rotation trop longue** (mesuré : 28.4s vs cible : 25.0s) — Average rotation took 28.4s vs 25.0s target.",
    );
    expect(md).toContain(
      "**[MEDIUM] Esquives excessives** (mesuré : 15.2% vs cible : 12.0%) — Dodge ratio exceeded 12.0%.",
    );
    expect(md).not.toContain("## Whimpering Wastes (WhiWa)");
  });

  it("includes WhiWa grade/score block and empty-state fallbacks when formatting a WhiWa report", () => {
    const md = formatRunReportMarkdown(SAMPLE_WHIWA_REPORT);

    expect(md).toContain("Whimpering Wastes (WhiWa)");
    expect(md).toContain("## Whimpering Wastes (WhiWa)");
    expect(md).toContain("- **Grade :** SS");
    expect(md).toContain("- **Score final :** 5,600 pts");
    expect(md).toContain("- **Paliers S / SS / SSS :** 4,500 / 5,490 / 6,480");
    expect(md).toContain("- **Rythme :** 23.3 pts/s");
    expect(md).toContain("| Pace Delta (avance / retard) | +6.5s |");
    expect(md).toContain("_Aucune donnée de temps terrain enregistrée._");
    expect(md).toContain("_Aucune anomalie d'exécution majeure détectée sur ce run._");
  });

  it("includes captured input summary counts, APM, and user note in Markdown export when present", () => {
    const md = formatRunReportMarkdown({
      ...SAMPLE_TOA_REPORT,
      note: "Test food buff + 24s rotation",
      input_summary: {
        total_inputs: 42,
        swap_count: 6,
        basic_attack_count: 15,
        heavy_attack_count: 3,
        skill_count: 7,
        liberation_count: 3,
        echo_count: 4,
        dodge_count: 3,
        jump_count: 1,
        actions_per_minute: 72.5,
        action_log: [],
      },
    });

    expect(md).toContain("- **Note :** Test food buff + 24s rotation");
    expect(md).toContain("## Inputs capturés");
    expect(md).toContain("- **Total :** 42 (72.5 APM)");
    expect(md).toContain("- **Swaps :** 6 | **Skill :** 7 | **Libération :** 3 | **Écho :** 4");
    expect(md).toContain("- **Esquive :** 3 | **Basique :** 15 | **Lourde :** 3 | **Saut :** 1");
  });

  it("exports RFC-4180 CSV timeline rows with header and resolved active_slot", () => {
    const csv = formatRunReportCsv(SAMPLE_TOA_REPORT);
    const lines = csv.trim().split("\n");

    expect(lines).toHaveLength(4);
    expect(lines[0]).toBe(
      "time_secs,boss_hp_pct,rolling_dps,cumulative_dps,pace_delta_secs,active_slot",
    );
    expect(lines[1]).toBe("0.00,100.00,0.0,0.0,0.00,1");
    expect(lines[2]).toBe("10.00,86.50,36500.4,35000.0,-1.50,1");
    expect(lines[3]).toBe("25.00,64.25,37120.0,36420.0,,2");

    // Verify RFC-4180 escaping helper directly
    expect(escapeCsvCell("plain")).toBe("plain");
    expect(escapeCsvCell("a,b")).toBe('"a,b"');
    expect(escapeCsvCell('quote "here"')).toBe('"quote ""here"""');
    expect(escapeCsvCell("line1\nline2")).toBe('"line1\nline2"');
  });

  it("builds sanitized export filenames", () => {
    expect(buildReportExportFilename(SAMPLE_TOA_REPORT, "md")).toBe(
      "wuwa-run-hazard-tower-f4-fallacy-of-no-return.md",
    );
    expect(buildReportExportFilename(SAMPLE_WHIWA_REPORT, "csv")).toBe(
      "wuwa-run-whimpering-wastes-infinite-torrents.csv",
    );
  });

  it("extracts trend points sorted chronologically oldest -> newest across diagnostic_report_v1, direct report, and legacy summary payloads with mode filtering", () => {
    const runs: CombatRunRecord[] = [
      // Newest ToA run (direct RunDiagnosticReport stored in events[0])
      {
        id: "run-3",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 82,
        boss_hp_remaining_pct: 0,
        observed_dps: 41200,
        theoretical_dps: 45000,
        required_dps: 38000,
        events: [
          {
            ...SAMPLE_TOA_REPORT,
            observed_dps: 41200,
            measured_avg_rotation_secs: 25.4,
            verdict: "Cleared",
          },
        ],
        created_at: "2026-11-30T14:00:00Z",
      },
      // WhiWa run wrapped in diagnostic_report_v1
      {
        id: "run-2",
        mode: "whimpering_wastes",
        floor_id: "infinite-torrents",
        team_id: null,
        duration_secs: 120,
        boss_hp_remaining_pct: 0,
        observed_dps: 34000,
        theoretical_dps: 45000,
        required_dps: null,
        events: [
          {
            kind: "diagnostic_report_v1",
            report: SAMPLE_WHIWA_REPORT,
          },
        ],
        created_at: "2026-11-29T18:00:00Z",
      },
      // Oldest ToA run using legacy summary payload
      {
        id: "run-1",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 95,
        boss_hp_remaining_pct: 18,
        observed_dps: 31500,
        theoretical_dps: 45000,
        required_dps: 38000,
        events: [
          {
            kind: "summary",
            floor_name: "Hazard Tower F4 — Legacy",
            measured_avg_rotation_secs: 30.2,
            verdict: "SkillIssueClearable",
          },
        ],
        created_at: "2026-11-28T09:00:00Z",
      },
      // Invalid NaN run should be cleanly skipped
      {
        id: "run-invalid",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 10,
        boss_hp_remaining_pct: 90,
        observed_dps: Number.NaN,
        theoretical_dps: null,
        required_dps: null,
        events: [{ kind: "summary", measured_avg_rotation_secs: Number.NaN }],
        created_at: "2026-11-27T09:00:00Z",
      },
    ];

    const allPoints = extractRunTrendPoints(runs, "all");
    expect(allPoints.map((p) => p.id)).toEqual(["run-1", "run-2", "run-3"]);
    expect(allPoints[0]).toMatchObject({
      id: "run-1",
      label: "Hazard Tower F4 — Legacy",
      mode: "toa",
      avgDps: 31500,
      avgRotationSecs: 30.2,
      whiwaScore: null,
      verdict: "SkillIssueClearable",
    });
    expect(allPoints[1]).toMatchObject({
      id: "run-2",
      label: "Whimpering Wastes — Infinite Torrents",
      mode: "whiwa",
      avgDps: 34000,
      whiwaScore: 5600,
      verdict: "Cleared",
    });
    expect(allPoints[2]).toMatchObject({
      id: "run-3",
      mode: "toa",
      avgDps: 41200,
      avgRotationSecs: 25.4,
      verdict: "Cleared",
    });

    const toaOnly = extractRunTrendPoints(runs, "toa");
    expect(toaOnly.map((p) => p.id)).toEqual(["run-1", "run-3"]);

    const whiwaOnly = extractRunTrendPoints(runs, "whiwa");
    expect(whiwaOnly.map((p) => p.id)).toEqual(["run-2"]);
  });

  it("omits empty ToA Boss DPS rows on WhiWa runs with empty timeline and includes WhiWa KPIs, Concerto summary, and rotation cycles table in Markdown", () => {
    const whiwaPureReport: RunDiagnosticReport = {
      ...SAMPLE_WHIWA_REPORT,
      duration_secs: 120.0,
      observed_dps: 0,
      theoretical_team_dps: null,
      required_dps: null,
      execution_efficiency_pct: null,
      timeline: [],
      concerto_summary: {
        total_swaps: 10,
        outro_ready_swaps: 8,
        outro_efficiency_pct: 80.0,
        avg_concerto_at_swap_pct: 91.4,
        peak_concerto_pct: 100.0,
      },
      rotation_cycles: [
        {
          cycle_index: 1,
          start_secs: 0.0,
          end_secs: 24.5,
          duration_secs: 24.5,
          slots_visited: [1, 2, 3],
          input_count: 34,
          liberation_count: 3,
        },
        {
          cycle_index: 2,
          start_secs: 24.5,
          end_secs: 54.0,
          duration_secs: 29.5,
          slots_visited: [1, 3, 2],
          input_count: 38,
          liberation_count: 2,
        },
      ],
    };

    const md = formatRunReportMarkdown(whiwaPureReport);

    expect(md).toContain("| Durée | 120.0s |");
    expect(md).toContain("| Grade WhiWa | SS |");
    expect(md).toContain("| Score WhiWa | 5,600 pts |");
    expect(md).toContain("| Rythme WhiWa | 23.3 pts/s (1,398 pts/min) |");
    expect(md).toContain("| Score projeté WhiWa | 5,600 pts |");
    expect(md).not.toContain("| PV Boss restants |");
    expect(md).not.toContain("| DPS moyen observé |");
    expect(md).not.toContain("| DPS requis 3★ |");
    expect(md).toContain(
      "| Efficacité Outro (Concerto ≥ 90 %) | 8/10 swaps (80%) · moy. 91% · pic 100% |",
    );
    expect(md).toContain("## Détail par rotation");
    expect(md).toContain("| Rotation | Fenêtre | Durée | Slots | Inputs | Libérations |");
    expect(md).toContain("| #1 | 0.0s → 24.5s | 24.5s | P1 → P2 → P3 | 34 | 3 |");
    expect(md).toContain("| #2 | 24.5s → 54.0s | 29.5s | P1 → P3 → P2 | 38 | 2 |");
  });
});
