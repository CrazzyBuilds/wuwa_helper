import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  CombatRunRecord,
  PlatformCapabilities,
  RunDiagnosticReport,
  StartLiveTelemetryRequest,
  StaticCatalogResponse,
} from "../../shared/ipc";
import { TelemetryPage } from "./TelemetryPage";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [],
  weapons: [],
  toa_floors: [
    {
      id: "hazard-4",
      cycle_id: "2026-11",
      tower: "Hazard Tower",
      floor: 4,
      boss_name: "Fallacy of No Return",
      enemy_level: 100,
      total_hp: 3200000,
      three_star_time_limit_secs: 120,
      resistances: {},
    },
    {
      id: "echoing-4",
      cycle_id: "2026-11",
      tower: "Echoing Tower",
      floor: 4,
      boss_name: "Mourning Aix",
      enemy_level: 100,
      total_hp: 2600000,
      three_star_time_limit_secs: 120,
      resistances: {},
    },
  ],
};

const LINUX_CAPABILITIES: PlatformCapabilities = {
  os: "linux",
  screen_capture_available: false,
  input_polling_available: false,
  native_ocr_available: false,
  notes: "Linux desktop detected: use Demo Simulation or Replay.",
};

const WINDOWS_CAPABILITIES: PlatformCapabilities = {
  os: "windows",
  screen_capture_available: true,
  input_polling_available: true,
  native_ocr_available: true,
  notes: "Windows DXGI + WinRT OCR + read-only input polling ready.",
};

const SAMPLE_REPORT: RunDiagnosticReport = {
  mode: "Toa",
  floor_name: "Hazard Tower F4 — Fallacy of No Return",
  duration_secs: 30,
  boss_hp_remaining_pct: 64.5,
  observed_dps: 32500,
  theoretical_team_dps: 45000,
  required_dps: 38000,
  execution_efficiency_pct: 72.2,
  pace_delta_secs: -8.4,
  measured_avg_rotation_secs: 29.8,
  target_rotation_secs: 25,
  downtime_secs: 6.2,
  dodge_count: 9,
  total_inputs: 58,
  field_segments: [],
  field_shares: [
    { slot: 1, member_name: "Jinhsi", total_secs: 15.6, share_pct: 52.0 },
    { slot: 2, member_name: "Zhezhi", total_secs: 8.4, share_pct: 28.0 },
    { slot: 3, member_name: "Shorekeeper", total_secs: 6.0, share_pct: 20.0 },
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
      elapsed_secs: 15,
      boss_hp_pct: 82,
      cumulative_dps: 34000,
      rolling_dps: 36000,
      required_dps: 38000,
      pace_delta_secs: -3.2,
    },
    {
      elapsed_secs: 30,
      boss_hp_pct: 64.5,
      cumulative_dps: 32500,
      rolling_dps: 31000,
      required_dps: 38000,
      pace_delta_secs: -8.4,
    },
  ],
  findings: [
    {
      kind: "RotationTooLong",
      severity: "high",
      message: "Average rotation took 29.8s vs 25.0s target.",
      metric_value: 29.8,
      target_value: 25.0,
    },
    {
      kind: "ExcessiveDowntime",
      severity: "medium",
      message: "Detected 6.2s of combat downtime.",
      metric_value: 6.2,
      target_value: 4.5,
    },
  ],
  verdict: "SkillIssueClearable",
  summary_message: "Votre build dépasse le DPS requis 3★ : optimisez vos rotations pour clear.",
};

const SAMPLE_RUNS: CombatRunRecord[] = [
  {
    id: "run-1",
    mode: "demo",
    floor_id: "hazard-4",
    team_id: null,
    duration_secs: 30,
    boss_hp_remaining_pct: 64.5,
    observed_dps: 32500,
    theoretical_dps: 45000,
    required_dps: 38000,
    events: [],
    created_at: "2026-11-29T01:00:00Z",
  },
];

describe("TelemetryPage", () => {
  it("displays Linux demo capabilities, runs ToA demo simulation, renders verdict, SVG chart, field ribbon, findings, and saved runs", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(LINUX_CAPABILITIES);
    const mockRuns = vi
      .fn<(limit: number) => Promise<CombatRunRecord[]>>()
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(SAMPLE_RUNS);
    const mockDemo = vi
      .fn<
        (floorId?: string | null, theoreticalDps?: number | null) => Promise<RunDiagnosticReport>
      >()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
        onRunDemoTelemetrySimulation={mockDemo}
      />,
    );

    expect(await screen.findByTestId("platform-capabilities-badge")).toHaveTextContent(
      /linux — Mode Démo \/ Replay/,
    );
    expect(screen.getByRole("button", { name: "Démarrer Capture Live" })).toBeDisabled();
    expect(screen.getByTestId("capture-unavailable-badge")).toHaveTextContent(
      /CAPTURE_UNAVAILABLE/,
    );

    // Switch floor and verify boss HP auto-fills
    await user.selectOptions(screen.getByLabelText("Étage ToA (Benchmark)"), "echoing-4");
    expect(screen.getByLabelText("PV Totaux du Boss")).toHaveValue(2600000);

    await user.click(screen.getByRole("button", { name: "Lancer Simulation Démo ToA" }));

    await waitFor(() => {
      expect(mockDemo).toHaveBeenCalledWith("echoing-4", 45000);
    });

    expect(await screen.findByTestId("telemetry-verdict-badge")).toHaveTextContent(
      "Clearable sans changer de build 🎯",
    );
    expect(screen.getByTestId("telemetry-timeline-chart")).toBeInTheDocument();
    expect(screen.getByTestId("chart-boss-hp-line")).toBeInTheDocument();
    expect(screen.getByTestId("chart-observed-dps-line")).toBeInTheDocument();

    const ribbon = screen.getByTestId("field-time-ribbon");
    expect(within(ribbon).getByText(/Slot 1 · Jinhsi/)).toBeInTheDocument();
    expect(within(ribbon).getByText(/Slot 2 · Zhezhi/)).toBeInTheDocument();
    expect(within(ribbon).getByText(/Slot 3 · Shorekeeper/)).toBeInTheDocument();

    const findings = screen.getByTestId("telemetry-findings");
    expect(within(findings).getByText("Rotation trop longue")).toBeInTheDocument();
    expect(within(findings).getByText("Downtime excessif")).toBeInTheDocument();

    const history = await screen.findByTestId("combat-runs-history");
    expect(within(history).getByText("hazard-4")).toBeInTheDocument();
    expect(within(history).getByText("32,500")).toBeInTheDocument();
  });

  it("allows starting and stopping live telemetry on Windows-capable platforms", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(WINDOWS_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockStart = vi
      .fn<(request: StartLiveTelemetryRequest) => Promise<boolean>>()
      .mockResolvedValue(true);
    const mockStop = vi
      .fn<() => Promise<RunDiagnosticReport | null>>()
      .mockResolvedValue({ ...SAMPLE_REPORT, verdict: "Cleared" });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
        onStartLiveTelemetry={mockStart}
        onStopLiveTelemetry={mockStop}
      />,
    );

    expect(await screen.findByTestId("platform-capabilities-badge")).toHaveTextContent(
      /windows DXGI\/OCR\/Inputs Ready/,
    );

    const startBtn = screen.getByRole("button", { name: "Démarrer Capture Live" });
    expect(startBtn).toBeEnabled();
    await user.click(startBtn);

    await waitFor(() => {
      expect(mockStart).toHaveBeenCalledTimes(1);
    });

    const stopBtn = await screen.findByRole("button", { name: "Arrêter & Analyser" });
    await user.click(stopBtn);

    expect(await screen.findByTestId("telemetry-verdict-badge")).toHaveTextContent(
      "Clear 3★ validé ✅",
    );
  });

  it("disables live telemetry capture when input polling is unavailable even if screen capture is available", async () => {
    const mockCaps = vi.fn<() => Promise<PlatformCapabilities>>().mockResolvedValue({
      os: "windows",
      screen_capture_available: true,
      input_polling_available: false,
      native_ocr_available: true,
      notes: "Input polling restricted.",
    });
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    expect(await screen.findByTestId("capture-unavailable-badge")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Démarrer Capture Live" })).toBeDisabled();
  });
});
