import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  CaptureDiagnosticsResult,
  CaptureSettings,
  CaptureTargetInfo,
  CombatRunRecord,
  EchoCaptureDiagnosticsResult,
  KeyboardLayout,
  LiveOverlaySnapshot,
  OfflineImageDiagnosticResult,
  OverlaySettings,
  PlatformCapabilities,
  RosterCaptureDiagnosticsResult,
  RunDiagnosticReport,
  SavedTeam,
  StartLiveTelemetryRequest,
  StaticCatalogResponse,
} from "../../shared/ipc";
import type { TelemetryTeamPreset } from "../../shared/wuwaHelpers";
import { TelemetryPage, buildAllInOneDiagnosticsMarkdown } from "./TelemetryPage";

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
      stage_buff_note:
        "Enemy Havoc RES +10% (40% total). All-Attribute DMG Bonus +20% for 12s after Intro.",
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
      stage_buff_note: null,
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

    await waitFor(() => {
      expect(screen.getByTestId("platform-capabilities-badge")).toHaveTextContent(
        /linux — Mode Démo \/ Replay/,
      );
    });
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

    await user.click(screen.getByTestId("telemetry-subtab-history"));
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

    await waitFor(() => {
      expect(screen.getByTestId("platform-capabilities-badge")).toHaveTextContent(
        /windows DXGI\/OCR\/Inputs Ready/,
      );
    });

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

  it("wires AZERTY/QWERTY keyboard layout selector and sends auto_mode + keyboard_layout in startLiveTelemetry", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(WINDOWS_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockGetLayout = vi.fn<() => Promise<KeyboardLayout>>().mockResolvedValue("Azerty");
    const mockSetLayout = vi
      .fn<(layout: KeyboardLayout) => Promise<KeyboardLayout>>()
      .mockImplementation(async (layout) => layout);
    const mockStart = vi
      .fn<(request: StartLiveTelemetryRequest) => Promise<boolean>>()
      .mockResolvedValue(true);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onGetKeyboardLayout={mockGetLayout}
        onSetKeyboardLayout={mockSetLayout}
        onListCombatRuns={mockRuns}
        onStartLiveTelemetry={mockStart}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("platform-capabilities-badge")).toHaveTextContent(
        /windows DXGI\/OCR\/Inputs Ready/,
      );
    });
    expect(mockGetLayout).toHaveBeenCalledTimes(1);

    await user.click(screen.getByTestId("telemetry-subtab-settings"));
    const layoutSelect = screen.getByLabelText("Clavier");
    expect(layoutSelect).toHaveValue("Azerty");

    const autoModeCheckbox = screen.getByLabelText(
      "Mode Automatique (Auto-Start / Auto-Pause / Auto-Reset / Auto-Stop)",
    );
    expect(autoModeCheckbox).toBeChecked();

    await user.selectOptions(layoutSelect, "Qwerty");
    await waitFor(() => {
      expect(mockSetLayout).toHaveBeenCalledWith("Qwerty");
    });
    expect(layoutSelect).toHaveValue("Qwerty");

    await user.click(autoModeCheckbox);
    expect(autoModeCheckbox).not.toBeChecked();

    await user.click(screen.getByRole("button", { name: "Démarrer Capture Live" }));

    await waitFor(() => {
      expect(mockStart).toHaveBeenCalledWith(
        expect.objectContaining({
          auto_mode: false,
          keyboard_layout: "Qwerty",
        }),
      );
    });
  });

  it("displays stage_buff_note for the selected ToA floor and shows F7 in the hotkey bar", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(LINUX_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    const hotkeyBar = await screen.findByTestId("telemetry-hotkey-bar");
    expect(hotkeyBar).toHaveTextContent(/F7.*Run/);
    expect(hotkeyBar).toHaveTextContent(/F8.*HUD/);
    expect(hotkeyBar).toHaveTextContent(/F9.*Déplacer/);
    expect(hotkeyBar).toHaveTextContent(/F10.*Scan/);

    const buffNote = screen.getByTestId("stage-buff-note");
    expect(buffNote).toHaveTextContent(
      /Enemy Havoc RES \+10% \(40% total\)\. All-Attribute DMG Bonus \+20% for 12s after Intro\./,
    );

    await user.selectOptions(screen.getByLabelText("Étage ToA (Benchmark)"), "echoing-4");
    expect(screen.queryByTestId("stage-buff-note")).not.toBeInTheDocument();
  });

  it("renders the live capture status strip with phase badge, formatted stage timer, input count, slot, and boss HP", async () => {
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(WINDOWS_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    const activeSnapshot: LiveOverlaySnapshot = {
      status: "ACTIVE",
      elapsed_secs: 18.4,
      boss_hp_pct: null,
      active_slot: 2,
      rolling_dps: 0,
      cumulative_dps: 0,
      pace_delta_secs: null,
      current_rotation_secs: 18.4,
      outro_buff_remaining_secs: 0,
      confidence: 0.78,
      input_count: 27,
      timer_remaining_secs: 292.03,
      raw_timer_ocr: "04:52:03",
    };

    const { rerender } = render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialLiveSnapshot={activeSnapshot}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    const strip = await screen.findByTestId("telemetry-live-status-strip");
    expect(within(strip).getByText("Statut Capture Live")).toBeInTheDocument();
    expect(within(strip).getByTestId("live-phase-badge")).toHaveTextContent("ENREGISTREMENT ACTIF");
    expect(within(strip).getByTestId("live-timer-read")).toHaveTextContent("04:52.0");
    expect(within(strip).getByTestId("live-raw-timer-ocr")).toHaveTextContent(
      'OCR Timer: "04:52:03"',
    );
    expect(within(strip).getByTestId("live-elapsed-secs")).toHaveTextContent("18.4s");
    expect(within(strip).getByTestId("live-input-count")).toHaveTextContent("27");
    expect(within(strip).getByTestId("live-active-slot")).toHaveTextContent("P2");
    expect(within(strip).getByTestId("live-boss-hp")).toHaveTextContent("--");

    rerender(
      <TelemetryPage
        key="waiting-phase"
        catalog={SAMPLE_CATALOG}
        initialLiveSnapshot={{
          ...activeSnapshot,
          status: "WAITING",
          elapsed_secs: 0,
          boss_hp_pct: 100,
          active_slot: 1,
          input_count: 0,
          timer_remaining_secs: 300.0,
          raw_timer_ocr: null,
        }}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    expect(await screen.findByTestId("live-phase-badge")).toHaveTextContent("EN ATTENTE DU TIMER");
    expect(screen.getByTestId("live-timer-read")).toHaveTextContent("05:00.0");
    expect(screen.getByTestId("live-raw-timer-ocr")).toHaveTextContent("OCR Timer: vide");
    expect(screen.getByTestId("live-input-count")).toHaveTextContent("0");
    expect(screen.getByTestId("live-boss-hp")).toHaveTextContent("100.0%");
  });

  it("renders Windows UIPI warning banner when is_elevated_admin is false and Mode Admin OK pill when true", async () => {
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockTeams = vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([]);
    const mockNonAdminCaps = vi.fn<() => Promise<PlatformCapabilities>>().mockResolvedValue({
      ...WINDOWS_CAPABILITIES,
      is_elevated_admin: false,
    });

    const { unmount } = render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockNonAdminCaps}
        onListCombatRuns={mockRuns}
        onListTeams={mockTeams}
      />,
    );

    const warning = await screen.findByTestId("windows-uipi-warning");
    expect(warning).toHaveAttribute("role", "alert");
    expect(warning).toHaveTextContent(
      /Windows UIPI : WuWa Helper n'est pas lancé en Administrateur/,
    );
    expect(screen.queryByTestId("windows-admin-ok-pill")).not.toBeInTheDocument();

    unmount();

    const mockAdminCaps = vi.fn<() => Promise<PlatformCapabilities>>().mockResolvedValue({
      ...WINDOWS_CAPABILITIES,
      is_elevated_admin: true,
    });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockAdminCaps}
        onListCombatRuns={mockRuns}
        onListTeams={mockTeams}
      />,
    );

    expect(await screen.findByTestId("windows-admin-ok-pill")).toHaveTextContent("Mode Admin OK");
    expect(screen.queryByTestId("windows-uipi-warning")).not.toBeInTheDocument();
  });

  it("auto-fills floor, DPS, rotation, and members from activeTeamPreset and supports saved team dropdown", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(LINUX_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockTeams = vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([
      {
        id: "team-carlotta",
        name: "Carlotta Frost",
        member_ids: ["Carlotta", "Zhezhi", "Verina"],
        target_rotation_secs: 28,
        updated_at: "2026-11-29T10:00:00Z",
      },
    ]);

    const preset: TelemetryTeamPreset = {
      teamId: "team-phrolova",
      teamName: "Phrolova Hypercarry",
      floorId: "echoing-4",
      theoreticalTeamDps: 51234.7,
      targetRotationSecs: 24,
      memberNames: ["Phrolova", "Cantarella", "Shorekeeper"],
    };

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        activeTeamPreset={preset}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
        onListTeams={mockTeams}
      />,
    );

    expect(await screen.findByTestId("active-team-preset-badge")).toHaveTextContent(
      "Équipe active : Phrolova Hypercarry (51,235 DPS théorique)",
    );
    expect(screen.getByLabelText("Étage ToA (Benchmark)")).toHaveValue("echoing-4");
    expect(screen.getByLabelText("PV Totaux du Boss")).toHaveValue(2600000);
    expect(screen.getByLabelText("DPS Théorique de l'équipe")).toHaveValue(51235);
    expect(screen.getByLabelText("Durée de rotation cible (s)")).toHaveValue(24);
    expect(screen.getByLabelText("Perso Slot 1 (Main DPS)")).toHaveValue("Phrolova");
    expect(screen.getByLabelText("Perso Slot 2 (Sub-DPS)")).toHaveValue("Cantarella");
    expect(screen.getByLabelText("Perso Slot 3 (Support)")).toHaveValue("Shorekeeper");

    // Select another saved team from dropdown
    const teamSelect = await screen.findByLabelText("Équipe sauvegardée");
    await user.selectOptions(teamSelect, "team-carlotta");
    expect(screen.getByLabelText("Durée de rotation cible (s)")).toHaveValue(28);
    expect(screen.getByLabelText("Perso Slot 1 (Main DPS)")).toHaveValue("Carlotta");
    expect(screen.getByLabelText("Perso Slot 3 (Support)")).toHaveValue("Verina");
  });

  it("opens a saved run full report from history, deletes a run, and compares Run A vs Run B side-by-side", async () => {
    const user = userEvent.setup();

    const runA: CombatRunRecord = {
      id: "run-a",
      mode: "tower_of_adversity",
      floor_id: "hazard-4",
      team_id: "team-jinhsi",
      duration_secs: 92,
      boss_hp_remaining_pct: 12.5,
      observed_dps: 32500,
      theoretical_dps: 45000,
      required_dps: 38000,
      events: [],
      created_at: "2026-11-29T01:00:00Z",
    };
    const runB: CombatRunRecord = {
      id: "run-b",
      mode: "tower_of_adversity",
      floor_id: "hazard-4",
      team_id: "team-jinhsi",
      duration_secs: 84,
      boss_hp_remaining_pct: 0.0,
      observed_dps: 39000,
      theoretical_dps: 45000,
      required_dps: 38000,
      events: [],
      created_at: "2026-11-29T02:00:00Z",
    };

    const reportA: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      floor_name: "Hazard Tower F4 — Essai A",
      observed_dps: 32500,
      measured_avg_rotation_secs: 29.8,
      downtime_secs: 6.2,
      dodge_count: 9,
      boss_hp_remaining_pct: 12.5,
      verdict: "SkillIssueClearable",
    };
    const reportB: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      floor_name: "Hazard Tower F4 — Essai B",
      observed_dps: 39000,
      measured_avg_rotation_secs: 26.6,
      downtime_secs: 4.7,
      dodge_count: 5,
      boss_hp_remaining_pct: 0.0,
      verdict: "Cleared",
      summary_message: "Clear 3★ réussi avec une rotation fluide.",
    };

    let storedRuns: CombatRunRecord[] = [runB, runA];
    const mockListRuns = vi
      .fn<(limit: number) => Promise<CombatRunRecord[]>>()
      .mockImplementation(async () => [...storedRuns]);
    const mockGetReport = vi
      .fn<(id: string) => Promise<RunDiagnosticReport>>()
      .mockImplementation(async (id) => {
        if (id === "run-a") {
          return reportA;
        }
        if (id === "run-b") {
          return reportB;
        }
        throw { code: "NOT_FOUND", message: `run ${id} not found` };
      });
    const mockDeleteRun = vi
      .fn<(id: string) => Promise<boolean>>()
      .mockImplementation(async (id) => {
        storedRuns = storedRuns.filter((item) => item.id !== id);
        return true;
      });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
        onListCombatRuns={mockListRuns}
        onGetCombatRunReport={mockGetReport}
        onDeleteCombatRun={mockDeleteRun}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    await user.click(screen.getByTestId("telemetry-subtab-history"));

    const rowA = await screen.findByTestId("combat-run-row-run-a");
    expect(rowA).toHaveAttribute("data-active", "false");

    // 1. Click "Ouvrir" on Run A -> loads full report, auto-switches to Rapport & Inputs
    await user.click(within(rowA).getByRole("button", { name: "Ouvrir" }));

    await waitFor(() => {
      expect(mockGetReport).toHaveBeenCalledWith("run-a");
    });
    expect(screen.getByTestId("telemetry-subtab-report")).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("telemetry-diagnostic-report")).toHaveTextContent(
      "Hazard Tower F4 — Essai A",
    );
    expect(screen.getByTestId("telemetry-timeline-chart")).toBeInTheDocument();

    // Switch back to Historique & Comparateur -> row A is highlighted active
    await user.click(screen.getByTestId("telemetry-subtab-history"));
    expect(screen.getByTestId("combat-run-row-run-a")).toHaveAttribute("data-active", "true");

    // 2. Compare Run A (Reference) vs Run B (Compared) -> shows DPS & rotation duration deltas
    const comparator = screen.getByTestId("run-comparator-panel");
    const selectA = within(comparator).getByLabelText("Run A (Référence)");
    const selectB = within(comparator).getByLabelText("Run B (Comparé)");
    await user.selectOptions(selectA, "run-a");
    await user.selectOptions(selectB, "run-b");

    await user.click(within(comparator).getByRole("button", { name: "Comparer A vs B" }));

    const compareResults = await screen.findByTestId("run-comparison-results");
    expect(within(compareResults).getByTestId("compare-delta-dps")).toHaveTextContent(
      "+6,500 DPS (+20.0%)",
    );
    expect(within(compareResults).getByTestId("compare-delta-dps")).toHaveClass(
      "compare-delta--positive",
    );
    expect(within(compareResults).getByTestId("compare-delta-rotation")).toHaveTextContent("-3.2s");
    expect(within(compareResults).getByTestId("compare-delta-rotation")).toHaveClass(
      "compare-delta--positive",
    );
    expect(within(compareResults).getByTestId("compare-delta-downtime")).toHaveTextContent("-1.5s");
    expect(within(compareResults).getByTestId("compare-delta-downtime")).toHaveClass(
      "compare-delta--positive",
    );
    expect(within(compareResults).getByTestId("compare-delta-dodges")).toHaveTextContent("-4");
    expect(within(compareResults).getByTestId("compare-delta-boss-hp")).toHaveTextContent("-12.5%");
    expect(within(compareResults).getByTestId("compare-kpi-verdict")).toHaveTextContent(
      /Clearable sans changer de build 🎯.*→.*Clear 3★ validé ✅/,
    );

    // 3. Delete Run A uses inline 2-step confirmation (cancel then confirm)
    await user.click(screen.getByRole("button", { name: "Supprimer le run run-a" }));
    expect(mockDeleteRun).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Annuler la suppression du run run-a" }));
    expect(mockDeleteRun).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Supprimer le run run-a" }));
    await user.click(screen.getByRole("button", { name: "Confirmer la suppression du run run-a" }));

    await waitFor(() => {
      expect(mockDeleteRun).toHaveBeenCalledWith("run-a");
    });
    await waitFor(() => {
      expect(screen.queryByTestId("combat-run-row-run-a")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("combat-run-row-run-b")).toBeInTheDocument();
    // Comparator hides when fewer than 2 runs remain
    expect(screen.queryByTestId("run-comparator-panel")).not.toBeInTheDocument();
  });

  it("loads capture targets/settings, saves 21:9 + custom hotkeys, updates cheat sheet, and surfaces INVALID_SHORTCUT errors", async () => {
    const user = userEvent.setup();

    const initialTargets: CaptureTargetInfo[] = [
      {
        id: "window:7001",
        kind: "window",
        title: "Wuthering Waves",
        width: 3440,
        height: 1440,
        is_primary: false,
      },
      {
        id: "monitor:1",
        kind: "monitor",
        title: "DELL AW3423DWF",
        width: 3440,
        height: 1440,
        is_primary: true,
      },
    ];

    const initialSettings: CaptureSettings = {
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "F7",
        toggle_overlay: "F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
    };

    const mockListTargets = vi
      .fn<() => Promise<CaptureTargetInfo[]>>()
      .mockResolvedValue(initialTargets);
    const mockGetSettings = vi
      .fn<() => Promise<CaptureSettings>>()
      .mockResolvedValue(initialSettings);
    const mockUpdateSettings = vi
      .fn<(settings: CaptureSettings) => Promise<CaptureSettings>>()
      .mockImplementationOnce(async (settings) => settings)
      .mockRejectedValueOnce({
        code: "INVALID_SHORTCUT",
        message: "invalid global shortcut 'Ctrl+BadKey' for 'toggle_run'",
      });
    const mockHotkeysChanged = vi.fn();

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCaptureTargets={mockListTargets}
        onGetCaptureSettings={mockGetSettings}
        onUpdateCaptureSettings={mockUpdateSettings}
        onHotkeysChanged={mockHotkeysChanged}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const panel = await screen.findByTestId("capture-settings-panel");

    await waitFor(() => {
      expect(mockListTargets).toHaveBeenCalledTimes(1);
      expect(mockGetSettings).toHaveBeenCalledTimes(1);
    });

    const sourceSelect = within(panel).getByLabelText("Source de capture");
    expect(sourceSelect).toHaveValue("auto");
    expect(within(sourceSelect).getByText(/Wuthering Waves \(3440×1440\)/)).toBeInTheDocument();
    expect(
      within(sourceSelect).getByText(/DELL AW3423DWF \(3440×1440 · Principal\)/),
    ).toBeInTheDocument();

    // Refresh capture targets button triggers another list call
    await user.click(within(panel).getByRole("button", { name: "Actualiser" }));
    await waitFor(() => {
      expect(mockListTargets).toHaveBeenCalledTimes(2);
    });

    // Select WuWa window + 21:9 ultrawide + custom hotkeys
    await user.selectOptions(sourceSelect, "window:7001");
    await user.selectOptions(within(panel).getByLabelText("Profil HUD"), "21:9");

    const runInput = within(panel).getByLabelText("Run");
    const overlayInput = within(panel).getByLabelText("Overlay");
    const lockInput = within(panel).getByLabelText("Déplacer Overlay");
    const scanInput = within(panel).getByLabelText("Scan Écho");

    await user.clear(runInput);
    await user.type(runInput, "Ctrl+Shift+F7");
    await user.clear(overlayInput);
    await user.type(overlayInput, "Alt+F8");
    await user.clear(lockInput);
    await user.type(lockInput, "Alt+F9");
    await user.clear(scanInput);
    await user.type(scanInput, "Ctrl+F10");

    await user.click(within(panel).getByRole("button", { name: "Enregistrer les paramètres" }));

    const expectedSaved: CaptureSettings = {
      capture_target: "window:7001",
      hud_profile: "21:9",
      hotkeys: {
        toggle_run: "Ctrl+Shift+F7",
        toggle_overlay: "Alt+F8",
        toggle_overlay_lock: "Alt+F9",
        scan_echo: "Ctrl+F10",
      },
      roi_overrides: {
        stage_timer: null,
        echo_details_panel: null,
      },
    };

    await waitFor(() => {
      expect(mockUpdateSettings).toHaveBeenCalledWith(expectedSaved);
    });
    expect(mockHotkeysChanged).toHaveBeenCalledWith(expectedSaved.hotkeys);
    expect(await screen.findByTestId("capture-settings-success")).toHaveTextContent(/21:9/);

    // Dynamic Hotkeys Cheat Sheet reflects updated shortcuts immediately
    const hotkeyBar = screen.getByTestId("telemetry-hotkey-bar");
    expect(hotkeyBar).toHaveTextContent(/Ctrl\+Shift\+F7.*Run/);
    expect(hotkeyBar).toHaveTextContent(/Alt\+F8.*HUD/);
    expect(hotkeyBar).toHaveTextContent(/Alt\+F9.*Déplacer/);
    expect(hotkeyBar).toHaveTextContent(/Ctrl\+F10.*Scan/);

    // Invalid shortcut surfaces typed INVALID_SHORTCUT alert
    await user.clear(runInput);
    await user.type(runInput, "Ctrl+BadKey");
    await user.click(within(panel).getByRole("button", { name: "Enregistrer les paramètres" }));

    const errorBanner = await screen.findByTestId("capture-settings-error");
    expect(errorBanner).toHaveAttribute("role", "alert");
    expect(errorBanner).toHaveTextContent("INVALID_SHORTCUT");
  });

  it("hydrates and saves Overlay HUD appearance settings with opacity slider, compact toggle, and metric visibility checkboxes", async () => {
    const user = userEvent.setup();
    const initialOverlaySettings: OverlaySettings = {
      opacity: 0.9,
      compact: false,
      show_pace: true,
      show_dps: true,
      show_boss_hp: true,
      show_rotation: true,
      show_outro: true,
      show_active_slot: true,
    };

    const mockGetOverlaySettings = vi
      .fn<() => Promise<OverlaySettings>>()
      .mockResolvedValue(initialOverlaySettings);
    const mockUpdateOverlaySettings = vi
      .fn<(settings: OverlaySettings) => Promise<OverlaySettings>>()
      .mockImplementationOnce(async (settings) => settings)
      .mockRejectedValueOnce({
        code: "INVALID_INPUT",
        message: "overlay opacity must be finite and in 0.45..=1.0",
      });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onGetOverlaySettings={mockGetOverlaySettings}
        onUpdateOverlaySettings={mockUpdateOverlaySettings}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const panel = await screen.findByTestId("overlay-settings-panel");

    await waitFor(() => {
      expect(mockGetOverlaySettings).toHaveBeenCalledTimes(1);
    });

    expect(within(panel).getByTestId("overlay-opacity-readout")).toHaveTextContent("90%");

    const slider = within(panel).getByLabelText(/Opacité de l'Overlay/);
    fireEvent.change(slider, { target: { value: "68" } });
    expect(within(panel).getByTestId("overlay-opacity-readout")).toHaveTextContent("68%");

    await user.click(within(panel).getByLabelText("Mode compact"));
    await user.click(within(panel).getByLabelText("HP Boss"));
    await user.click(within(panel).getByLabelText("Buff Outro"));

    await user.click(within(panel).getByRole("button", { name: "Appliquer à l'Overlay" }));

    const expectedSaved: OverlaySettings = {
      opacity: 0.68,
      compact: true,
      show_pace: true,
      show_dps: true,
      show_boss_hp: false,
      show_rotation: true,
      show_outro: false,
      show_active_slot: true,
    };

    await waitFor(() => {
      expect(mockUpdateOverlaySettings).toHaveBeenCalledWith(expectedSaved);
    });
    expect(await screen.findByTestId("overlay-settings-success")).toHaveTextContent(
      /opacité 68%.*mode compact/,
    );

    // Second apply triggers mocked IPC error
    await user.click(within(panel).getByRole("button", { name: "Appliquer à l'Overlay" }));
    const errBanner = await screen.findByTestId("overlay-settings-error");
    expect(errBanner).toHaveAttribute("role", "alert");
    expect(errBanner).toHaveTextContent("INVALID_INPUT");
  });

  it("supports WhiWa mode target S score input with quick presets and renders WhiWa Grade & Score card", async () => {
    const user = userEvent.setup();
    const mockStart = vi
      .fn<(request: StartLiveTelemetryRequest) => Promise<boolean>>()
      .mockResolvedValue(true);

    const whiwaReport: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      mode: "WhiWa",
      floor_name: "Whimpering Wastes — Infinite Torrents",
      verdict: "Cleared",
      summary_message:
        "Whimpering Wastes: WhiWa Grade SS — Score 5600 / 4500 cible S (23.3 pts/s, projection 5600).",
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

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialReport={whiwaReport}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onStartLiveTelemetry={mockStart}
      />,
    );

    // Post-run WhiWa Grade & Score card is rendered prominently
    const whiwaCard = await screen.findByTestId("whiwa-score-summary-card");
    expect(within(whiwaCard).getByTestId("whiwa-grade-badge")).toHaveTextContent("SS");
    expect(within(whiwaCard).getByTestId("whiwa-final-score")).toHaveTextContent(
      /5[\s\u202f,]?600/,
    );
    expect(within(whiwaCard).getByTestId("whiwa-targets")).toHaveTextContent(/4[\s\u202f,]?500/);
    expect(within(whiwaCard).getByTestId("whiwa-points-per-sec")).toHaveTextContent("23.3 pts/s");
    expect(within(whiwaCard).getByTestId("whiwa-projected-score")).toHaveTextContent(
      /5[\s\u202f,]?600/,
    );

    // Switch mode to WhiWa -> target S score input appears with default 2250 and quick buttons
    expect(screen.queryByTestId("whiwa-target-score-control")).not.toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText("Mode Endgame"), "WhiWa");

    const targetControl = await screen.findByTestId("whiwa-target-score-control");
    expect(within(targetControl).getByLabelText("Objectif Score S (WhiWa)")).toHaveValue(2250);

    await user.click(within(targetControl).getByRole("button", { name: "4500 (2 moitiés)" }));
    expect(within(targetControl).getByLabelText("Objectif Score S (WhiWa)")).toHaveValue(4500);

    await user.click(screen.getByRole("button", { name: "Démarrer Capture Live" }));
    await waitFor(() => {
      expect(mockStart).toHaveBeenCalledWith(
        expect.objectContaining({
          mode: "WhiWa",
          whiwa_target_s_score: 4500,
        }),
      );
    });
  });

  it("runs 1-click capture diagnostics with timer previews and surfaces black-frame warning", async () => {
    const user = userEvent.setup();
    const normalDiag: CaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 84.6,
      is_likely_black_frame: false,
      raw_timer_ocr: "04:52:03",
      parsed_timer_secs: 292.03,
      pause_modal_visible: false,
      timer_crop_png_base64: "data:image/png;base64,AAAA",
      timer_bw_png_base64: "data:image/png;base64,BBBB",
    };
    const blackDiag: CaptureDiagnosticsResult = {
      ...normalDiag,
      mean_brightness: 0.2,
      is_likely_black_frame: true,
      raw_timer_ocr: null,
      parsed_timer_secs: null,
    };

    const mockTestDiag = vi
      .fn<() => Promise<CaptureDiagnosticsResult>>()
      .mockResolvedValueOnce(normalDiag)
      .mockResolvedValueOnce(blackDiag);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onTestCaptureDiagnostics={mockTestDiag}
      />,
    );

    const panel = await screen.findByTestId("capture-settings-panel");

    const diagBtn = within(panel).getByRole("button", {
      name: "Tester la capture (Aperçu Timer)",
    });
    await user.click(diagBtn);

    const preview = await screen.findByTestId("capture-diagnostics-preview");
    expect(within(preview).getByTestId("diag-resolution")).toHaveTextContent("1920×1080");
    expect(within(preview).getByTestId("diag-brightness")).toHaveTextContent("84.6 / 255");
    expect(within(preview).getByTestId("diag-raw-timer-ocr")).toHaveTextContent('"04:52:03"');
    expect(within(preview).getByTestId("diag-parsed-timer")).toHaveTextContent("04:52.0");
    expect(within(preview).getByTestId("diag-timer-crop-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,AAAA",
    );
    expect(within(preview).getByTestId("diag-timer-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,BBBB",
    );
    expect(screen.queryByTestId("capture-black-frame-warning")).not.toBeInTheDocument();

    // Second click returns a black frame -> renders prominent black frame alert
    await user.click(diagBtn);
    const blackWarning = await screen.findByTestId("capture-black-frame-warning");
    expect(blackWarning).toHaveTextContent("⚠️ Écran noir détecté !");
    expect(within(preview).getByTestId("diag-raw-timer-ocr")).toHaveTextContent("vide");
    expect(within(preview).getByTestId("diag-parsed-timer")).toHaveTextContent("--");
  });

  it("calibrates Timer and Echo ROI overrides, persists them via updateCaptureSettings, and resets back to defaults", async () => {
    const user = userEvent.setup();
    const initialSettings: CaptureSettings = {
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "F7",
        toggle_overlay: "F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
      roi_overrides: {
        stage_timer: null,
        echo_details_panel: null,
      },
    };

    const mockUpdateSettings = vi
      .fn<(settings: CaptureSettings) => Promise<CaptureSettings>>()
      .mockImplementation(async (settings) => settings);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onGetCaptureSettings={vi.fn().mockResolvedValue(initialSettings)}
        onUpdateCaptureSettings={mockUpdateSettings}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const panel = await screen.findByTestId("capture-settings-panel");

    const roiSection = within(panel).getByTestId("capture-roi-calibration");
    const timerX = within(roiSection).getByLabelText("Timer X (%)");
    const timerY = within(roiSection).getByLabelText("Timer Y (%)");
    const timerW = within(roiSection).getByLabelText("Timer Largeur (%)");
    const timerH = within(roiSection).getByLabelText("Timer Hauteur (%)");
    const echoX = within(roiSection).getByLabelText("Écho X (%)");
    const echoY = within(roiSection).getByLabelText("Écho Y (%)");
    const echoW = within(roiSection).getByLabelText("Écho Largeur (%)");
    const echoH = within(roiSection).getByLabelText("Écho Hauteur (%)");

    // Defaults prefilled from 16:9 HUD profile
    expect(timerX).toHaveValue(44.8);
    expect(timerY).toHaveValue(9.2);
    expect(timerW).toHaveValue(10.4);
    expect(timerH).toHaveValue(7.6);
    expect(echoX).toHaveValue(68);
    expect(echoY).toHaveValue(10);
    expect(echoW).toHaveValue(31);
    expect(echoH).toHaveValue(80);

    // Switching HUD profile to 21:9 updates uncustomized defaults
    await user.selectOptions(within(panel).getByLabelText("Profil HUD"), "21:9");
    expect(timerX).toHaveValue(46.1);
    expect(echoX).toHaveValue(73.5);

    // Switch back to 16:9 and customize Timer X and Echo X
    await user.selectOptions(within(panel).getByLabelText("Profil HUD"), "16:9");
    await user.clear(timerX);
    await user.type(timerX, "45.5");
    await user.clear(echoX);
    await user.type(echoX, "65");

    await user.click(within(panel).getByRole("button", { name: "Enregistrer les paramètres" }));

    await waitFor(() => {
      expect(mockUpdateSettings).toHaveBeenCalledWith({
        capture_target: "auto",
        hud_profile: "16:9",
        hotkeys: initialSettings.hotkeys,
        roi_overrides: {
          stage_timer: { x: 0.455, y: 0.092, w: 0.104, h: 0.076 },
          echo_details_panel: { x: 0.65, y: 0.1, w: 0.31, h: 0.8 },
        },
      });
    });

    // Reset button restores defaults and saves null overrides
    await user.click(within(roiSection).getByTestId("reset-roi-defaults-btn"));
    expect(timerX).toHaveValue(44.8);
    expect(echoX).toHaveValue(68);

    await user.click(within(panel).getByRole("button", { name: "Enregistrer les paramètres" }));
    await waitFor(() => {
      expect(mockUpdateSettings).toHaveBeenLastCalledWith({
        capture_target: "auto",
        hud_profile: "16:9",
        hotkeys: initialSettings.hotkeys,
        roi_overrides: {
          stage_timer: null,
          echo_details_panel: null,
        },
      });
    });
  });

  it("exports active post-run report as Markdown (.md) and Timeline CSV (.csv) with download and confirmation", async () => {
    const user = userEvent.setup();
    const originalCreateObjectUrl = URL.createObjectURL;
    const originalRevokeObjectUrl = URL.revokeObjectURL;
    const createdBlobs: Blob[] = [];
    const mockCreateObjectUrl = vi.fn((blob: Blob) => {
      createdBlobs.push(blob);
      return `blob:mock-${createdBlobs.length}`;
    });
    const mockRevokeObjectUrl = vi.fn();
    URL.createObjectURL = mockCreateObjectUrl;
    URL.revokeObjectURL = mockRevokeObjectUrl;

    const anchorClickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => {});

    try {
      render(
        <TelemetryPage
          catalog={SAMPLE_CATALOG}
          initialReport={SAMPLE_REPORT}
          onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
          onListCombatRuns={vi.fn().mockResolvedValue([])}
          onListTeams={vi.fn().mockResolvedValue([])}
        />,
      );

      const exportActions = await screen.findByTestId("report-export-actions");
      await user.click(
        within(exportActions).getByRole("button", { name: "Exporter Markdown (.md)" }),
      );

      expect(mockCreateObjectUrl).toHaveBeenCalledTimes(1);
      expect(anchorClickSpy).toHaveBeenCalledTimes(1);
      expect(screen.getByTestId("report-export-status")).toHaveTextContent(
        /Rapport Markdown exporté \(wuwa-run-hazard-tower-f4-fallacy-of-no-return\.md\)/,
      );
      expect(createdBlobs[0]?.type).toContain("text/markdown");

      await user.click(
        within(exportActions).getByRole("button", { name: "Exporter Timeline (.csv)" }),
      );

      expect(mockCreateObjectUrl).toHaveBeenCalledTimes(2);
      expect(anchorClickSpy).toHaveBeenCalledTimes(2);
      expect(screen.getByTestId("report-export-status")).toHaveTextContent(
        /Timeline CSV exportée \(wuwa-run-hazard-tower-f4-fallacy-of-no-return\.csv\)/,
      );
      expect(createdBlobs[1]?.type).toContain("text/csv");
      expect(mockRevokeObjectUrl).toHaveBeenCalledTimes(2);
    } finally {
      anchorClickSpy.mockRestore();
      URL.createObjectURL = originalCreateObjectUrl;
      URL.revokeObjectURL = originalRevokeObjectUrl;
    }
  });

  it("renders Progression Trends SVG panel with mode filters, metric selector, and chronological delta summary", async () => {
    const user = userEvent.setup();
    const trendRuns: CombatRunRecord[] = [
      // Returned newest-first from SQLite
      {
        id: "whiwa-2",
        mode: "whimpering_wastes",
        floor_id: "infinite-torrents",
        team_id: null,
        duration_secs: 120,
        boss_hp_remaining_pct: 0,
        observed_dps: 38000,
        theoretical_dps: 45000,
        required_dps: null,
        events: [
          {
            kind: "diagnostic_report_v1",
            report: {
              ...SAMPLE_REPORT,
              mode: "WhiWa",
              floor_name: "WhiWa — Run 2",
              observed_dps: 38000,
              measured_avg_rotation_secs: 25.5,
              whiwa_summary: {
                final_score: 5600,
                target_s_score: 4500,
                target_ss_score: 5490,
                target_sss_score: 6480,
                points_per_sec: 23.3,
                projected_score: 5600,
                grade: "SS",
              },
            },
          },
        ],
        created_at: "2026-11-30T15:00:00Z",
      },
      {
        id: "toa-2",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 85,
        boss_hp_remaining_pct: 0,
        observed_dps: 40000,
        theoretical_dps: 45000,
        required_dps: 38000,
        events: [
          {
            ...SAMPLE_REPORT,
            floor_name: "Hazard Tower F4 — Run 2",
            observed_dps: 40000,
            measured_avg_rotation_secs: 26.0,
            verdict: "Cleared",
          },
        ],
        created_at: "2026-11-30T12:00:00Z",
      },
      {
        id: "whiwa-1",
        mode: "whimpering_wastes",
        floor_id: "infinite-torrents",
        team_id: null,
        duration_secs: 120,
        boss_hp_remaining_pct: 0,
        observed_dps: 32000,
        theoretical_dps: 45000,
        required_dps: null,
        events: [
          {
            kind: "summary",
            floor_name: "WhiWa — Run 1",
            measured_avg_rotation_secs: 29.0,
            whiwa_score: 4000,
          },
        ],
        created_at: "2026-11-29T18:00:00Z",
      },
      {
        id: "toa-1",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 96,
        boss_hp_remaining_pct: 15,
        observed_dps: 32000,
        theoretical_dps: 45000,
        required_dps: 38000,
        events: [
          {
            kind: "summary",
            floor_name: "Hazard Tower F4 — Run 1",
            measured_avg_rotation_secs: 30.0,
            verdict: "SkillIssueClearable",
          },
        ],
        created_at: "2026-11-29T10:00:00Z",
      },
    ];

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="history"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue(trendRuns)}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const trends = await screen.findByTestId("progression-trends-panel");
    expect(within(trends).getByText("Tendances de progression")).toBeInTheDocument();
    expect(within(trends).getByTestId("progression-trends-svg")).toBeInTheDocument();
    expect(within(trends).getByTestId("progression-trends-line")).toBeInTheDocument();

    // Filter ToA only: 32,000 -> 40,000 DPS (+25.0%)
    await user.click(within(trends).getByTestId("trend-filter-toa"));
    expect(within(trends).getByTestId("trend-stat-min")).toHaveTextContent("32,000 DPS");
    expect(within(trends).getByTestId("trend-stat-max")).toHaveTextContent("40,000 DPS");
    expect(within(trends).getByTestId("trend-stat-delta")).toHaveTextContent(
      "Dernier vs 1er : +25.0%",
    );
    expect(within(trends).getByTestId("trend-stat-delta")).toHaveClass("compare-delta--positive");

    // Switch metric to avgRotationSecs on ToA: 30.0s -> 26.0s (-4.0s, positive improvement)
    await user.selectOptions(within(trends).getByLabelText("Métrique"), "avgRotationSecs");
    expect(within(trends).getByTestId("trend-stat-delta")).toHaveTextContent(
      "Dernier vs 1er : -4.0s",
    );
    expect(within(trends).getByTestId("trend-stat-delta")).toHaveClass("compare-delta--positive");

    // Switch filter to WhiWa & metric to whiwaScore: 4,000 -> 5,600 (+40.0%)
    await user.click(within(trends).getByTestId("trend-filter-whiwa"));
    await user.selectOptions(within(trends).getByLabelText("Métrique"), "whiwaScore");
    expect(within(trends).getByTestId("trend-stat-min")).toHaveTextContent("4,000 pts");
    expect(within(trends).getByTestId("trend-stat-max")).toHaveTextContent("5,600 pts");
    expect(within(trends).getByTestId("trend-stat-delta")).toHaveTextContent(
      "Dernier vs 1er : +40.0%",
    );
  });

  it("scrolls to report on Ouvrir, displays Ouvert badge, renders Captured Inputs panel & empty hint, and exports .md/.csv directly from History row", async () => {
    const user = userEvent.setup();
    const scrollIntoViewMock = vi.fn();
    const originalScrollIntoView = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = scrollIntoViewMock;

    const originalCreateObjectUrl = URL.createObjectURL;
    const originalRevokeObjectUrl = URL.revokeObjectURL;
    const createdBlobs: Blob[] = [];
    URL.createObjectURL = vi.fn((blob: Blob) => {
      createdBlobs.push(blob);
      return `blob:row-export-${createdBlobs.length}`;
    });
    URL.revokeObjectURL = vi.fn();
    const anchorClickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, "click")
      .mockImplementation(() => {});

    const reportWithInputs: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      floor_name: "Hazard Tower F4 — With Inputs",
      input_summary: {
        total_inputs: 14,
        swap_count: 3,
        basic_attack_count: 4,
        heavy_attack_count: 1,
        skill_count: 2,
        liberation_count: 1,
        echo_count: 1,
        dodge_count: 1,
        jump_count: 1,
        action_log: [
          { timestamp_secs: 1.2, action: "Swap P2" },
          { timestamp_secs: 1.8, action: "Skill" },
          { timestamp_secs: 2.4, action: "Echo" },
        ],
      },
    };
    const reportZeroInputs: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      floor_name: "Hazard Tower F4 — Zero Inputs",
      total_inputs: 0,
      dodge_count: 0,
      input_summary: {
        total_inputs: 0,
        swap_count: 0,
        basic_attack_count: 0,
        heavy_attack_count: 0,
        skill_count: 0,
        liberation_count: 0,
        echo_count: 0,
        dodge_count: 0,
        jump_count: 0,
        action_log: [],
      },
    };

    const runs: CombatRunRecord[] = [
      { ...SAMPLE_RUNS[0], id: "run-with-inputs" },
      { ...SAMPLE_RUNS[0], id: "run-zero-inputs" },
    ];
    const mockGetReport = vi
      .fn<(id: string) => Promise<RunDiagnosticReport>>()
      .mockImplementation(async (id) =>
        id === "run-with-inputs" ? reportWithInputs : reportZeroInputs,
      );

    try {
      render(
        <TelemetryPage
          catalog={SAMPLE_CATALOG}
          initialSubTab="history"
          onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
          onListCombatRuns={vi.fn().mockResolvedValue(runs)}
          onGetCombatRunReport={mockGetReport}
          onListTeams={vi.fn().mockResolvedValue([])}
        />,
      );

      const rowInputs = await screen.findByTestId("combat-run-row-run-with-inputs");
      await user.click(within(rowInputs).getByRole("button", { name: "Ouvrir" }));

      // Clicking Ouvrir auto-switches to Rapport & Inputs and scrolls to report
      expect(await screen.findByTestId("telemetry-captured-inputs")).toBeInTheDocument();
      expect(screen.getByTestId("telemetry-subtab-report")).toHaveAttribute(
        "aria-selected",
        "true",
      );
      await waitFor(() => {
        expect(scrollIntoViewMock).toHaveBeenCalledWith({
          behavior: "smooth",
          block: "start",
        });
      });

      const capturedSection = screen.getByTestId("telemetry-captured-inputs");
      expect(within(capturedSection).getByText("Inputs capturés (14)")).toBeInTheDocument();
      expect(within(capturedSection).getByTestId("captured-input-swaps")).toHaveTextContent("3");
      expect(within(capturedSection).getByTestId("captured-input-skill")).toHaveTextContent("2");
      expect(within(capturedSection).getByTestId("captured-input-echo")).toHaveTextContent("1");
      const timeline = within(capturedSection).getByTestId("captured-inputs-timeline");
      expect(timeline).toHaveTextContent("00:01.2");
      expect(timeline).toHaveTextContent("Swap P2");
      expect(timeline).toHaveTextContent("00:02.4");
      expect(timeline).toHaveTextContent("Echo");

      // Switch back to Historique & Comparateur -> Ouvert badge + inline .md/.csv row export
      await user.click(screen.getByTestId("telemetry-subtab-history"));
      const refreshedRowInputs = await screen.findByTestId("combat-run-row-run-with-inputs");
      expect(screen.getByTestId("combat-run-opened-run-with-inputs")).toHaveTextContent("Ouvert ✓");

      // Export .md and .csv directly from History row
      await user.click(
        within(refreshedRowInputs).getByRole("button", {
          name: "Exporter Markdown pour run-with-inputs",
        }),
      );
      expect(await screen.findByTestId("history-export-status")).toHaveTextContent(
        /Rapport Markdown exporté/,
      );

      await user.click(
        within(refreshedRowInputs).getByRole("button", {
          name: "Exporter CSV pour run-with-inputs",
        }),
      );
      expect(await screen.findByTestId("history-export-status")).toHaveTextContent(
        /Timeline CSV exporté/,
      );
      expect(anchorClickSpy).toHaveBeenCalledTimes(2);

      // Opening the zero-input run auto-switches to Report and displays the Admin / keyboard / XInput hint
      const rowZero = screen.getByTestId("combat-run-row-run-zero-inputs");
      await user.click(within(rowZero).getByRole("button", { name: "Ouvrir" }));
      expect(await screen.findByTestId("captured-inputs-empty-hint")).toHaveTextContent(
        /Administrateur.*AZERTY\/QWERTY.*XInput/,
      );
    } finally {
      anchorClickSpy.mockRestore();
      HTMLElement.prototype.scrollIntoView = originalScrollIntoView;
      URL.createObjectURL = originalCreateObjectUrl;
      URL.revokeObjectURL = originalRevokeObjectUrl;
    }
  });

  it("displays WhiWa Score ROI calibration & diagnostics preview, renders APM, filters History by mode/text, and edits/saves a run note", async () => {
    const user = userEvent.setup();
    const diagWithWhiwa: CaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 78.4,
      is_likely_black_frame: false,
      raw_timer_ocr: "01:55:10",
      parsed_timer_secs: 115.1,
      pause_modal_visible: false,
      timer_crop_png_base64: "data:image/png;base64,TIMER_RAW",
      timer_bw_png_base64: "data:image/png;base64,TIMER_BW",
      whiwa_score_roi: { x: 0.01, y: 0.24, w: 0.16, h: 0.12 },
      whiwa_score_crop_png_base64: "data:image/png;base64,WHIWA_RAW",
      whiwa_score_bw_png_base64: "data:image/png;base64,WHIWA_BW",
      raw_whiwa_score_ocr: "Score: 2,45O",
      parsed_whiwa_score: 2450,
    };

    const historyRuns: CombatRunRecord[] = [
      {
        id: "run-toa-1",
        mode: "tower_of_adversity",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 60,
        boss_hp_remaining_pct: 0,
        observed_dps: 41000,
        theoretical_dps: 45000,
        required_dps: 38000,
        events: [{ ...SAMPLE_REPORT, floor_name: "Hazard Tower F4" }],
        note: "Test sans food",
        created_at: "2026-12-01T09:00:00Z",
      },
      {
        id: "run-whiwa-1",
        mode: "whimpering_wastes",
        floor_id: "infinite-torrents",
        team_id: null,
        duration_secs: 120,
        boss_hp_remaining_pct: 0,
        observed_dps: 36000,
        theoretical_dps: 45000,
        required_dps: null,
        events: [{ ...SAMPLE_REPORT, mode: "WhiWa", floor_name: "Infinite Torrents" }],
        note: "Plunderer token SS",
        created_at: "2026-12-01T10:00:00Z",
      },
    ];

    const reportWithApm: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      duration_secs: 60,
      note: "Test sans food",
      input_summary: {
        total_inputs: 84,
        swap_count: 12,
        basic_attack_count: 40,
        heavy_attack_count: 6,
        skill_count: 10,
        liberation_count: 4,
        echo_count: 4,
        dodge_count: 6,
        jump_count: 2,
        actions_per_minute: 84.0,
        action_log: [{ timestamp_secs: 1.0, action: "Swap P2" }],
      },
    };

    const mockUpdateSettings = vi
      .fn<(settings: CaptureSettings) => Promise<CaptureSettings>>()
      .mockImplementation(async (settings) => settings);
    const mockUpdateNote = vi
      .fn<(runId: string, note: string) => Promise<boolean>>()
      .mockResolvedValue(true);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onUpdateCaptureSettings={mockUpdateSettings}
        onTestCaptureDiagnostics={vi.fn().mockResolvedValue(diagWithWhiwa)}
        onListCombatRuns={vi.fn().mockResolvedValue(historyRuns)}
        onGetCombatRunReport={vi.fn().mockResolvedValue(reportWithApm)}
        onUpdateCombatRunNote={mockUpdateNote}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    // 1. Capture Diagnostics WhiWa Score preview + WhiWa ROI calibration
    const panel = await screen.findByTestId("capture-settings-panel");

    const whiwaX = within(panel).getByLabelText("WhiWa X (%)");
    expect(whiwaX).toHaveValue(1.5);
    await user.clear(whiwaX);
    await user.type(whiwaX, "2.5");
    await user.click(within(panel).getByRole("button", { name: "Enregistrer les paramètres" }));
    await waitFor(() => {
      expect(mockUpdateSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          roi_overrides: expect.objectContaining({
            whiwa_score: { x: 0.025, y: 0.278, w: 0.145, h: 0.036 },
          }),
        }),
      );
    });

    await user.click(
      within(panel).getByRole("button", { name: "Tester la capture (Aperçu Timer)" }),
    );
    const preview = await screen.findByTestId("capture-diagnostics-preview");
    expect(within(preview).getByTestId("diag-raw-whiwa-ocr")).toHaveTextContent('"Score: 2,45O"');
    expect(within(preview).getByTestId("diag-parsed-whiwa-score")).toHaveTextContent("2,450 pts");
    expect(within(preview).getByTestId("diag-whiwa-crop-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,WHIWA_RAW",
    );
    expect(within(preview).getByTestId("diag-whiwa-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,WHIWA_BW",
    );

    // 2. Switch to Historique & Comparateur -> mode filter pills & text search (by floor or note)
    await user.click(screen.getByTestId("telemetry-subtab-history"));
    expect(await screen.findByTestId("combat-run-row-run-toa-1")).toBeInTheDocument();
    expect(screen.getByTestId("combat-run-row-run-whiwa-1")).toBeInTheDocument();
    expect(screen.getByTestId("combat-run-note-run-toa-1")).toHaveTextContent("Test sans food");

    await user.click(screen.getByTestId("history-filter-whiwa"));
    expect(screen.queryByTestId("combat-run-row-run-toa-1")).not.toBeInTheDocument();
    expect(screen.getByTestId("combat-run-row-run-whiwa-1")).toBeInTheDocument();

    await user.click(screen.getByTestId("history-filter-all"));
    const searchInput = screen.getByTestId("history-search-input");
    await user.type(searchInput, "plunderer");
    expect(screen.queryByTestId("combat-run-row-run-toa-1")).not.toBeInTheDocument();
    expect(screen.getByTestId("combat-run-row-run-whiwa-1")).toBeInTheDocument();

    await user.clear(searchInput);
    expect(screen.getByTestId("combat-run-row-run-toa-1")).toBeInTheDocument();

    // 3. Open ToA run -> auto-switches to Report -> verify APM badge & inline Note edit/save persistence
    await user.click(
      within(screen.getByTestId("combat-run-row-run-toa-1")).getByRole("button", {
        name: "Ouvrir",
      }),
    );

    expect(await screen.findByTestId("captured-inputs-apm")).toHaveTextContent("84.0 APM");

    const noteInput = await screen.findByTestId("report-run-note-input");
    expect(noteInput).toHaveValue("Test sans food");
    await user.clear(noteInput);
    await user.type(noteInput, "Clear 3★ rotation 24s");
    await user.click(screen.getByTestId("save-run-note-btn"));

    await waitFor(() => {
      expect(mockUpdateNote).toHaveBeenCalledWith("run-toa-1", "Clear 3★ rotation 24s");
    });
    expect(await screen.findByTestId("report-note-status")).toHaveTextContent("Note enregistrée.");

    await user.click(screen.getByTestId("telemetry-subtab-history"));
    expect(screen.getByTestId("combat-run-note-run-toa-1")).toHaveTextContent(
      "Clear 3★ rotation 24s",
    );
  });

  it("shows empty-state card with 1-click Demo & History CTAs and auto-switches to Rapport & Inputs on Ouvrir and Demo", async () => {
    const user = userEvent.setup();
    const mockGetReport = vi
      .fn<(id: string) => Promise<RunDiagnosticReport>>()
      .mockResolvedValue(SAMPLE_REPORT);
    const mockDemo = vi
      .fn<
        (floorId?: string | null, theoreticalDps?: number | null) => Promise<RunDiagnosticReport>
      >()
      .mockResolvedValue({ ...SAMPLE_REPORT, floor_name: "Demo Auto-Switched Floor" });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue(SAMPLE_RUNS)}
        onGetCombatRunReport={mockGetReport}
        onRunDemoTelemetrySimulation={mockDemo}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const tablist = screen.getByRole("tablist", { name: "Sections Télémétrie" });
    const reportTab = within(tablist).getByTestId("telemetry-subtab-report");
    const historyTab = within(tablist).getByTestId("telemetry-subtab-history");
    const settingsTab = within(tablist).getByTestId("telemetry-subtab-settings");

    expect(reportTab).toHaveAttribute("aria-selected", "true");
    const emptyState = await screen.findByTestId("telemetry-report-empty-state");
    expect(within(emptyState).getByTestId("empty-state-go-history-btn")).toHaveTextContent(
      "Voir l'historique (1 run)",
    );

    // Click "Voir l'historique" -> switches to Historique & Comparateur
    await user.click(within(emptyState).getByTestId("empty-state-go-history-btn"));
    expect(historyTab).toHaveAttribute("aria-selected", "true");
    const row = await screen.findByTestId("combat-run-row-run-1");

    // Click "Ouvrir" -> auto-switches to Rapport & Inputs
    await user.click(within(row).getByRole("button", { name: "Ouvrir" }));
    expect(await screen.findByTestId("telemetry-diagnostic-report")).toBeInTheDocument();
    expect(reportTab).toHaveAttribute("aria-selected", "true");

    // Switch to Settings, then click quickbar Demo button -> auto-switches back to Rapport & Inputs
    await user.click(settingsTab);
    expect(settingsTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("capture-settings-panel")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Lancer Simulation Démo ToA" }));
    expect(await screen.findByTestId("telemetry-diagnostic-report")).toHaveTextContent(
      "Demo Auto-Switched Floor",
    );
    expect(reportTab).toHaveAttribute("aria-selected", "true");
  });

  it("renders Activité Combat (Actions/s) chart, Wave mode badge, '— (< 1 rota)', and Lourde/Saut pills on wave/no-boss runs", async () => {
    const waveReport: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      mode: "WhiWa",
      floor_name: "Whimpering Wastes — Vagues Sans Barre Boss",
      duration_secs: 20,
      boss_hp_remaining_pct: 100,
      observed_dps: 0,
      theoretical_team_dps: null,
      required_dps: null,
      execution_efficiency_pct: null,
      pace_delta_secs: null,
      measured_avg_rotation_secs: null,
      target_rotation_secs: 25,
      downtime_secs: 1.5,
      dodge_count: 2,
      total_inputs: 16,
      timeline: [],
      findings: [],
      verdict: "SkillIssueClearable",
      summary_message:
        "Whimpering Wastes: WhiWa Grade A — Score 1420 / 2250 cible S (71.0 pts/s, projection 8520).",
      whiwa_summary: {
        final_score: 1420,
        target_s_score: 2250,
        target_ss_score: 2750,
        target_sss_score: 3250,
        points_per_sec: 71.0,
        projected_score: 8520,
        grade: "A",
      },
      input_summary: {
        total_inputs: 16,
        swap_count: 2,
        basic_attack_count: 5,
        heavy_attack_count: 3,
        skill_count: 2,
        liberation_count: 1,
        echo_count: 1,
        dodge_count: 2,
        jump_count: 2,
        actions_per_minute: 48.0,
        action_log: [
          { timestamp_secs: 0.4, action: "Basic" },
          { timestamp_secs: 0.8, action: "Heavy" },
          { timestamp_secs: 1.5, action: "Skill" },
          { timestamp_secs: 3.0, action: "Jump" },
          { timestamp_secs: 4.2, action: "Swap P2" },
          { timestamp_secs: 5.0, action: "Heavy" },
          { timestamp_secs: 8.5, action: "Lib" },
          { timestamp_secs: 11.2, action: "Echo" },
          { timestamp_secs: 14.0, action: "Jump" },
          { timestamp_secs: 18.4, action: "Heavy" },
        ],
      },
    };

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialReport={waveReport}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    expect(await screen.findByText("Activité Combat & Cadence (Actions/s)")).toBeInTheDocument();
    expect(screen.getByTestId("combat-cadence-chart")).toBeInTheDocument();
    expect(screen.getByTestId("chart-cadence-line")).toBeInTheDocument();
    expect(screen.getByTestId("cadence-whiwa-pace-legend")).toHaveTextContent(
      /1,420 pts.*71\.0 pts\/s/,
    );
    expect(screen.queryByTestId("telemetry-timeline-chart")).not.toBeInTheDocument();

    expect(screen.getByTestId("kpi-wave-mode-label")).toHaveTextContent(
      "Mode Vagues / Sans barre Boss",
    );
    expect(screen.getByTestId("kpi-avg-rotation")).toHaveTextContent("— (< 1 rota)");

    const captured = screen.getByTestId("telemetry-captured-inputs");
    expect(within(captured).getByTestId("captured-input-heavy")).toHaveTextContent(/Lourde.*3/);
    expect(within(captured).getByTestId("captured-input-jump")).toHaveTextContent(/Saut.*2/);
  });

  it("runs 1-click All-in-One Capture Health Check across all 4 zones, displays health strip + auto-expanded B&W previews, and collapses manual ROI inputs in expert drawer", async () => {
    const user = userEvent.setup();
    const captureOk: CaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 92.4,
      is_likely_black_frame: false,
      raw_timer_ocr: "04:58",
      parsed_timer_secs: 298,
      pause_modal_visible: false,
      timer_crop_png_base64: "data:image/png;base64,TIMER_RAW",
      timer_bw_png_base64: "data:image/png;base64,TIMER_BW",
      raw_whiwa_score_ocr: "1420",
      parsed_whiwa_score: 1420,
      whiwa_score_crop_png_base64: "data:image/png;base64,WHIWA_RAW",
      whiwa_score_bw_png_base64: "data:image/png;base64,WHIWA_BW",
    };
    const captureBlack: CaptureDiagnosticsResult = {
      ...captureOk,
      mean_brightness: 0.4,
      is_likely_black_frame: true,
      raw_timer_ocr: null,
      parsed_timer_secs: null,
      raw_whiwa_score_ocr: null,
      parsed_whiwa_score: null,
    };
    const echoOk: EchoCaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 90.0,
      is_likely_black_frame: false,
      echo_roi: { x: 0.68, y: 0.1, w: 0.31, h: 0.8 },
      echo_crop_png_base64: "data:image/png;base64,ECHO_RAW",
      echo_preprocessed_png_base64: "data:image/png;base64,ECHO_BW",
      raw_ocr_text: "Jue",
      parsed_card: {
        resonator_name: null,
        resonator_level: null,
        weapon_name: null,
        weapon_rank: null,
        echoes: [
          {
            id: "diag-echo-1",
            name: "Jue",
            cost: "Cost4",
            sonata_set: "Celestial Light",
            main_stat_kind: "CritRate",
            main_stat_value: 0.22,
            substats: [],
            locked_by_resonator: null,
          },
        ],
        warnings: [],
      },
    };
    const rosterOk: RosterCaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_luma: 88.2,
      looks_black: false,
      resonator_roi: { x: 0.095, y: 0.115, w: 0.215, h: 0.49 },
      raw_crop_png_base64: "data:image/png;base64,ROSTER_RAW",
      preprocessed_png_base64: "data:image/png;base64,ROSTER_BW",
      raw_ocr_text: "Jinhsi Lv.90",
      parsed: {
        source_screen: "resonator_overview",
        resonator_id: "jinhsi",
        resonator_name: "Jinhsi",
        resonator_level: 90,
        sequence: 0,
        weapon_id: null,
        weapon_name: null,
        weapon_level: null,
        weapon_rank: null,
        warnings: [],
      },
    };

    const mockTestCapture = vi
      .fn<() => Promise<CaptureDiagnosticsResult>>()
      .mockResolvedValueOnce(captureOk)
      .mockResolvedValueOnce(captureBlack);
    const mockTestEcho = vi
      .fn<() => Promise<EchoCaptureDiagnosticsResult>>()
      .mockResolvedValueOnce(echoOk)
      .mockRejectedValueOnce({ code: "TAURI_UNAVAILABLE", message: "unavailable" });
    const mockTestRoster = vi
      .fn<() => Promise<RosterCaptureDiagnosticsResult>>()
      .mockResolvedValueOnce(rosterOk)
      .mockRejectedValueOnce({ code: "TAURI_UNAVAILABLE", message: "unavailable" });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onTestCaptureDiagnostics={mockTestCapture}
        onTestEchoCaptureDiagnostics={mockTestEcho}
        onTestRosterCaptureDiagnostics={mockTestRoster}
      />,
    );

    const panel = await screen.findByTestId("capture-settings-panel");

    // Manual ROI calibration drawer is collapsed by default while 1-click presets stay visible
    const manualRoiDrawer = within(panel).getByTestId("manual-roi-calibration-drawer");
    expect(manualRoiDrawer).not.toHaveAttribute("open");
    expect(within(panel).getByTestId("roi-preset-16-9-btn")).toBeInTheDocument();
    expect(within(panel).getByTestId("roi-preset-21-9-btn")).toBeInTheDocument();

    // First click: all 4 zones healthy
    const runAllBtn = within(panel).getByTestId("run-all-capture-diagnostics-btn");
    await user.click(runAllBtn);

    const strip = await within(panel).findByTestId("capture-health-strip");
    expect(within(strip).getByTestId("health-pill-screen")).toHaveTextContent("✓ OK (1920×1080)");
    expect(within(strip).getByTestId("health-pill-timer")).toHaveTextContent("✓ Lu (04:58)");
    expect(within(strip).getByTestId("health-pill-whiwa")).toHaveTextContent("✓ Lu (1420 pts)");
    expect(within(strip).getByTestId("health-pill-ocr")).toHaveTextContent(
      "✓ Écho & Perso détectés",
    );

    // 4-zone B&W previews drawer auto-expands with all 4 thumbnails
    const previewsDrawer = within(panel).getByTestId("all-capture-previews-drawer");
    expect(previewsDrawer).toHaveAttribute("open");
    expect(within(previewsDrawer).getByTestId("all-diag-timer-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,TIMER_BW",
    );
    expect(within(previewsDrawer).getByTestId("all-diag-whiwa-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,WHIWA_BW",
    );
    expect(within(previewsDrawer).getByTestId("all-diag-echo-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,ECHO_BW",
    );
    expect(within(previewsDrawer).getByTestId("all-diag-roster-bw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,ROSTER_BW",
    );

    // Second click: black frame + missing echo/roster mocks degrade gracefully
    await user.click(runAllBtn);

    await waitFor(() => {
      expect(within(strip).getByTestId("health-pill-screen")).toHaveTextContent("⚠ Écran noir");
    });
    expect(within(strip).getByTestId("health-pill-timer")).toHaveTextContent(
      "— Aucun timer à l'écran",
    );
    expect(within(strip).getByTestId("health-pill-whiwa")).toHaveTextContent("— Hors WhiWa");
    expect(within(strip).getByTestId("health-pill-ocr")).toHaveTextContent(
      "— Ouvrir un écran en jeu",
    );
  });

  it("displays live CV status pills (PV Boss, Concerto, Slot actif, Chaîne S0–S6) in the All-in-One diagnostic strip", async () => {
    const user = userEvent.setup();
    const diagWithCv: CaptureDiagnosticsResult = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 86.2,
      is_likely_black_frame: false,
      raw_timer_ocr: "03:45",
      parsed_timer_secs: 225,
      pause_modal_visible: false,
      timer_crop_png_base64: "data:image/png;base64,TIMER_RAW",
      timer_bw_png_base64: "data:image/png;base64,TIMER_BW",
      boss_hp_pct: 64.25,
      active_slot: 2,
      concerto_pct: 94.6,
      resonance_chain_sequence: 3,
    };
    const diagMidConcerto: CaptureDiagnosticsResult = {
      ...diagWithCv,
      boss_hp_pct: null,
      active_slot: null,
      concerto_pct: 52.3,
      resonance_chain_sequence: null,
    };
    const diagEmptyCv: CaptureDiagnosticsResult = {
      ...diagWithCv,
      boss_hp_pct: null,
      active_slot: null,
      concerto_pct: null,
      resonance_chain_sequence: null,
    };

    const mockTestCapture = vi
      .fn<() => Promise<CaptureDiagnosticsResult>>()
      .mockResolvedValueOnce(diagWithCv)
      .mockResolvedValueOnce(diagMidConcerto)
      .mockResolvedValueOnce(diagEmptyCv);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onTestCaptureDiagnostics={mockTestCapture}
        onTestEchoCaptureDiagnostics={vi.fn().mockRejectedValue({ code: "NA", message: "na" })}
        onTestRosterCaptureDiagnostics={vi.fn().mockRejectedValue({ code: "NA", message: "na" })}
      />,
    );

    const panel = await screen.findByTestId("capture-settings-panel");
    const runAllBtn = within(panel).getByTestId("run-all-capture-diagnostics-btn");
    expect(runAllBtn).toHaveTextContent("Diagnostic Tout-en-Un");

    // 1. All 4 CV metrics detected (with Concerto >= 90 -> Outro prêt)
    await user.click(runAllBtn);
    const strip = await within(panel).findByTestId("capture-health-strip");

    const bossPill = within(strip).getByTestId("diag-boss-hp");
    expect(bossPill).toHaveTextContent("PV Boss");
    expect(bossPill).toHaveTextContent("64.3%");
    expect(bossPill).toHaveClass("capture-health-pill--ok");

    const concertoPill = within(strip).getByTestId("diag-concerto");
    expect(concertoPill).toHaveTextContent("Concerto");
    expect(concertoPill).toHaveTextContent("95% · Outro prêt");
    expect(concertoPill).toHaveClass("capture-health-pill--ok");

    const slotPill = within(strip).getByTestId("diag-active-slot");
    expect(slotPill).toHaveTextContent("Slot actif");
    expect(slotPill).toHaveTextContent("P2");
    expect(slotPill).toHaveClass("capture-health-pill--ok");

    const chainPill = within(strip).getByTestId("diag-resonance-chain");
    expect(chainPill).toHaveTextContent("Chaîne S0–S6");
    expect(chainPill).toHaveTextContent("S3");
    expect(chainPill).toHaveClass("capture-health-pill--ok");

    // 2. Concerto < 90 omits "· Outro prêt" while missing fields show neutral fallbacks
    await user.click(runAllBtn);
    await waitFor(() => {
      expect(within(strip).getByTestId("diag-concerto")).toHaveTextContent("52%");
    });
    expect(within(strip).getByTestId("diag-concerto")).not.toHaveTextContent("Outro prêt");
    expect(within(strip).getByTestId("diag-boss-hp")).toHaveTextContent("Aucun boss");
    expect(within(strip).getByTestId("diag-boss-hp")).toHaveClass("capture-health-pill--neutral");
    expect(within(strip).getByTestId("diag-active-slot")).toHaveTextContent("--");
    expect(within(strip).getByTestId("diag-active-slot")).toHaveClass(
      "capture-health-pill--neutral",
    );
    expect(within(strip).getByTestId("diag-resonance-chain")).toHaveTextContent("Hors écran");
    expect(within(strip).getByTestId("diag-resonance-chain")).toHaveClass(
      "capture-health-pill--neutral",
    );

    // 3. All CV fields null -> neutral fallback for Concerto ("Hors combat")
    await user.click(runAllBtn);
    await waitFor(() => {
      expect(within(strip).getByTestId("diag-concerto")).toHaveTextContent("Hors combat");
    });
    expect(within(strip).getByTestId("diag-concerto")).toHaveClass("capture-health-pill--neutral");
  });

  it("shows 1-click Copy Markdown diagnostic button after All-in-One check and copies structured Markdown summary", async () => {
    const user = userEvent.setup();
    const writeTextMock = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    const originalClipboard = navigator.clipboard;
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: writeTextMock },
      configurable: true,
    });

    try {
      const captureOk: CaptureDiagnosticsResult = {
        capture_target: "window:7001",
        hud_profile: "21:9",
        frame_width: 3440,
        frame_height: 1440,
        mean_brightness: 88.5,
        is_likely_black_frame: false,
        raw_timer_ocr: "04:12",
        parsed_timer_secs: 252,
        pause_modal_visible: false,
        timer_crop_png_base64: "data:image/png;base64,TIMER_RAW",
        timer_bw_png_base64: "data:image/png;base64,TIMER_BW",
        raw_whiwa_score_ocr: "2450",
        parsed_whiwa_score: 2450,
        boss_hp_pct: 61.5,
        active_slot: 2,
        concerto_pct: 94.0,
        resonance_chain_sequence: 3,
      };
      const echoOk: EchoCaptureDiagnosticsResult = {
        capture_target: "window:7001",
        hud_profile: "21:9",
        frame_width: 3440,
        frame_height: 1440,
        mean_brightness: 88.5,
        is_likely_black_frame: false,
        echo_roi: { x: 0.735, y: 0.1, w: 0.255, h: 0.8 },
        echo_crop_png_base64: "data:image/png;base64,ECHO_RAW",
        echo_preprocessed_png_base64: "data:image/png;base64,ECHO_BW",
        raw_ocr_text: "Dreamless Cost 4 Crit. Rate 22.0%",
        parsed_card: {
          resonator_name: null,
          resonator_level: null,
          weapon_name: null,
          weapon_rank: null,
          echoes: [
            {
              id: "diag-echo-dreamless",
              name: "Dreamless",
              cost: "Cost4",
              sonata_set: "Havoc Eclipse",
              main_stat_kind: "CritRate",
              main_stat_value: 0.22,
              substats: [],
              locked_by_resonator: null,
            },
          ],
          warnings: ["Substat 5 missing"],
        },
      };
      const rosterOk: RosterCaptureDiagnosticsResult = {
        capture_target: "window:7001",
        hud_profile: "21:9",
        frame_width: 3440,
        frame_height: 1440,
        mean_luma: 87.1,
        looks_black: false,
        resonator_roi: { x: 0.14, y: 0.115, w: 0.17, h: 0.49 },
        raw_crop_png_base64: "data:image/png;base64,ROSTER_RAW",
        preprocessed_png_base64: "data:image/png;base64,ROSTER_BW",
        raw_ocr_text: "Jinhsi Lv.90 Ages of Harvest R1",
        parsed: {
          source_screen: "resonator_weapon",
          resonator_id: "jinhsi",
          resonator_name: "Jinhsi",
          resonator_level: 90,
          sequence: 2,
          weapon_id: "ages_of_harvest",
          weapon_name: "Ages of Harvest",
          weapon_level: 90,
          weapon_rank: 1,
          warnings: [],
        },
      };

      const caps = { ...WINDOWS_CAPABILITIES, is_elevated_admin: true };

      render(
        <TelemetryPage
          catalog={SAMPLE_CATALOG}
          initialSubTab="settings"
          onGetCaptureCapabilities={vi.fn().mockResolvedValue(caps)}
          onListCombatRuns={vi.fn().mockResolvedValue([])}
          onListTeams={vi.fn().mockResolvedValue([])}
          onTestCaptureDiagnostics={vi.fn().mockResolvedValue(captureOk)}
          onTestEchoCaptureDiagnostics={vi.fn().mockResolvedValue(echoOk)}
          onTestRosterCaptureDiagnostics={vi.fn().mockResolvedValue(rosterOk)}
        />,
      );

      const panel = await screen.findByTestId("capture-settings-panel");
      expect(within(panel).queryByTestId("copy-all-in-one-diag-btn")).not.toBeInTheDocument();

      await user.click(within(panel).getByTestId("run-all-capture-diagnostics-btn"));

      const copyBtn = await within(panel).findByTestId("copy-all-in-one-diag-btn");
      expect(copyBtn).toHaveTextContent("Copier le diagnostic (Markdown)");

      await user.click(copyBtn);

      await waitFor(() => {
        expect(writeTextMock).toHaveBeenCalledTimes(1);
      });
      const copiedMarkdown = writeTextMock.mock.calls[0][0];
      expect(copiedMarkdown).toBe(
        buildAllInOneDiagnosticsMarkdown(caps, captureOk, echoOk, rosterOk),
      );
      expect(copiedMarkdown).toContain("3440×1440");
      expect(copiedMarkdown).toContain("04:12");
      expect(copiedMarkdown).toContain("61.5%");
      expect(copiedMarkdown).toContain("94% (Outro prêt)");
      expect(copiedMarkdown).toContain("P2");
      expect(copiedMarkdown).toContain("S3");
      expect(copiedMarkdown).toContain("Dreamless");
      expect(copiedMarkdown).toContain("Substat 5 missing");
      expect(copiedMarkdown).toContain("Jinhsi · Lv.90 · S2");
      expect(copiedMarkdown).toContain("Ages of Harvest · Lv.90 · R1");

      expect(copyBtn).toHaveTextContent("Diagnostic copié !");
    } finally {
      Object.defineProperty(navigator, "clipboard", {
        value: originalClipboard,
        configurable: true,
      });
    }
  });

  it("updates overlay scale slider (75%-135%) and minimal 1-line mode checkbox via onUpdateOverlaySettings", async () => {
    const user = userEvent.setup();
    const initialOverlaySettings: OverlaySettings = {
      hud_mode: "auto",
      opacity: 0.9,
      compact: false,
      scale: 1,
      minimal: false,
      show_pace: true,
      show_dps: true,
      show_boss_hp: true,
      show_rotation: true,
      show_outro: true,
      show_active_slot: true,
    };

    const mockGetOverlaySettings = vi
      .fn<() => Promise<OverlaySettings>>()
      .mockResolvedValue(initialOverlaySettings);
    const mockUpdateOverlaySettings = vi
      .fn<(settings: OverlaySettings) => Promise<OverlaySettings>>()
      .mockImplementation(async (settings) => settings);

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="settings"
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onGetOverlaySettings={mockGetOverlaySettings}
        onUpdateOverlaySettings={mockUpdateOverlaySettings}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const panel = await screen.findByTestId("overlay-settings-panel");
    await waitFor(() => {
      expect(mockGetOverlaySettings).toHaveBeenCalledTimes(1);
    });

    const scaleSlider = within(panel).getByTestId("overlay-scale-slider");
    const minimalCheckbox = within(panel).getByTestId("overlay-minimal-checkbox");

    expect(scaleSlider).toHaveAttribute("min", "75");
    expect(scaleSlider).toHaveAttribute("max", "135");
    expect(scaleSlider).toHaveAttribute("step", "5");
    expect(within(panel).getByTestId("overlay-scale-readout")).toHaveTextContent("100%");
    expect(minimalCheckbox).not.toBeChecked();

    fireEvent.change(scaleSlider, { target: { value: "120" } });
    expect(within(panel).getByTestId("overlay-scale-readout")).toHaveTextContent("120%");

    await user.click(minimalCheckbox);
    expect(minimalCheckbox).toBeChecked();

    await user.click(within(panel).getByRole("button", { name: "Appliquer à l'Overlay" }));

    await waitFor(() => {
      expect(mockUpdateOverlaySettings).toHaveBeenCalledWith(
        expect.objectContaining({
          scale: 1.2,
          minimal: true,
        }),
      );
    });

    expect(await screen.findByTestId("overlay-settings-success")).toHaveTextContent(
      /taille 120%.*mode minimal/,
    );
  });

  it("renders mode-aware WhiWa post-run report: hides ToA Boss DPS tiles and shows WhiWa score timeline chart, duration, pts/min, and outro efficiency", async () => {
    const whiwaDetailedReport: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      mode: "WhiWa",
      floor_name: "Whimpering Wastes — Chasm Torrents",
      duration_secs: 120,
      observed_dps: 0,
      theoretical_team_dps: null,
      required_dps: null,
      execution_efficiency_pct: null,
      timeline: [],
      verdict: "Cleared",
      summary_message: "WhiWa Grade S — Score 2640 / 2250 cible S.",
      whiwa_summary: {
        final_score: 2640,
        target_s_score: 2250,
        target_ss_score: 2750,
        target_sss_score: 3250,
        points_per_sec: 22.0,
        projected_score: 2640,
        grade: "S",
      },
      whiwa_timeline: [
        { elapsed_secs: 0, score: 0, rolling_points_per_sec: 0 },
        { elapsed_secs: 40, score: 920, rolling_points_per_sec: 23.0 },
        { elapsed_secs: 80, score: 1880, rolling_points_per_sec: 28.4 },
        { elapsed_secs: 120, score: 2640, rolling_points_per_sec: 19.0 },
      ],
      concerto_summary: {
        total_swaps: 12,
        outro_ready_swaps: 9,
        outro_efficiency_pct: 75.0,
        avg_concerto_at_swap_pct: 88.2,
        peak_concerto_pct: 100.0,
      },
      input_summary: {
        total_inputs: 96,
        swap_count: 12,
        basic_attack_count: 42,
        heavy_attack_count: 8,
        skill_count: 14,
        liberation_count: 6,
        echo_count: 6,
        dodge_count: 6,
        jump_count: 2,
        actions_per_minute: 48.0,
        action_log: [
          { timestamp_secs: 2.0, action: "Basic" },
          { timestamp_secs: 6.5, action: "Swap P2" },
          { timestamp_secs: 12.0, action: "Lib" },
        ],
      },
    };

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialReport={whiwaDetailedReport}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const kpiGrid = await screen.findByTestId("telemetry-kpi-grid");
    expect(within(kpiGrid).queryByTestId("kpi-observed-dps")).not.toBeInTheDocument();
    expect(within(kpiGrid).queryByText("DPS Observé")).not.toBeInTheDocument();
    expect(within(kpiGrid).queryByText("DPS Théorique")).not.toBeInTheDocument();
    expect(within(kpiGrid).queryByText("DPS Requis 3★")).not.toBeInTheDocument();
    expect(within(kpiGrid).queryByText("Efficacité %")).not.toBeInTheDocument();

    expect(within(kpiGrid).getByTestId("kpi-duration")).toHaveTextContent("02:00");
    expect(within(kpiGrid).getByTestId("kpi-whiwa-pts-per-min")).toHaveTextContent("1,320 pts/min");
    expect(within(kpiGrid).getByTestId("kpi-outro-efficiency")).toHaveTextContent("9/12 (75%)");

    expect(screen.getByText("Évolution du Score WhiWa")).toBeInTheDocument();
    expect(screen.getByTestId("whiwa-score-timeline-chart")).toBeInTheDocument();
    expect(screen.getByTestId("chart-whiwa-score-line")).toBeInTheDocument();
    expect(screen.getByTestId("whiwa-peak-pace-legend")).toHaveTextContent(
      "Pic cadence : 28.4 pts/s",
    );
    expect(screen.getByTestId("combat-cadence-chart")).toBeInTheDocument();

    const concertoStrip = screen.getByTestId("telemetry-concerto-summary");
    expect(concertoStrip).toHaveTextContent("Outros réussis (Concerto ≥ 90 %) : 9/12 swaps (75 %)");
    expect(concertoStrip).toHaveTextContent("Concerto moy. au swap : 88 %");
    expect(concertoStrip).toHaveTextContent("Pic : 100 %");
  });

  it("renders ToA post-run duration, boss HP remaining, rotation cycles breakdown table, and concerto summary strip", async () => {
    const toaEnrichedReport: RunDiagnosticReport = {
      ...SAMPLE_REPORT,
      duration_secs: 54.2,
      boss_hp_remaining_pct: 12.4,
      target_rotation_secs: 25.0,
      concerto_summary: {
        total_swaps: 8,
        outro_ready_swaps: 7,
        outro_efficiency_pct: 87.5,
        avg_concerto_at_swap_pct: 94.0,
        peak_concerto_pct: 100.0,
      },
      rotation_cycles: [
        {
          cycle_index: 1,
          start_secs: 0.0,
          end_secs: 24.5,
          duration_secs: 24.5,
          slots_visited: [1, 2, 3],
          input_count: 32,
          liberation_count: 3,
        },
        {
          cycle_index: 2,
          start_secs: 24.5,
          end_secs: 54.2,
          duration_secs: 29.7,
          slots_visited: [1, 3, 2],
          input_count: 35,
          liberation_count: 2,
        },
      ],
    };

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        initialReport={toaEnrichedReport}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(LINUX_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const kpiGrid = await screen.findByTestId("telemetry-kpi-grid");
    expect(within(kpiGrid).getByTestId("kpi-duration")).toHaveTextContent("54.2s");
    expect(within(kpiGrid).getByTestId("kpi-observed-dps")).toHaveTextContent("32,500");
    expect(within(kpiGrid).getByTestId("kpi-boss-hp-remaining")).toHaveTextContent("12.4%");
    expect(within(kpiGrid).getByTestId("kpi-outro-efficiency")).toHaveTextContent("7/8 (88%)");

    const concertoStrip = screen.getByTestId("telemetry-concerto-summary");
    expect(concertoStrip).toHaveTextContent("Outros réussis (Concerto ≥ 90 %) : 7/8 swaps (88 %)");
    expect(concertoStrip).toHaveTextContent("Concerto moy. au swap : 94 %");
    expect(concertoStrip).toHaveTextContent("Pic : 100 %");

    const cyclesSection = screen.getByTestId("telemetry-rotation-cycles");
    expect(within(cyclesSection).getByText("Détail par Rotation (2)")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("#1")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("0.0s → 24.5s")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("24.5s")).toHaveClass("rotation-duration-ok");
    expect(within(cyclesSection).getByText("P1 → P2 → P3")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("#2")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("24.5s → 54.2s")).toBeInTheDocument();
    expect(within(cyclesSection).getByText("29.7s")).toHaveClass("rotation-duration-slow");
    expect(within(cyclesSection).getByText("P1 → P3 → P2")).toBeInTheDocument();
  });

  it("tests an offline screenshot via diagnose-image-file-input, shows offline badge + Forte pill, and includes Forte in copied Markdown", async () => {
    const user = userEvent.setup();
    const writeTextMock = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    const originalClipboard = navigator.clipboard;
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: writeTextMock },
      configurable: true,
    });

    try {
      const offlineResult: OfflineImageDiagnosticResult = {
        ocr_available: true,
        capture: {
          capture_target: "offline-image",
          hud_profile: "16:9",
          frame_width: 1920,
          frame_height: 1080,
          mean_brightness: 74.5,
          is_likely_black_frame: false,
          raw_timer_ocr: null,
          parsed_timer_secs: null,
          pause_modal_visible: false,
          timer_crop_png_base64: "data:image/png;base64,OFFLINE_TIMER_RAW",
          timer_bw_png_base64: "data:image/png;base64,OFFLINE_TIMER_BW",
          whiwa_score_bw_png_base64: "data:image/png;base64,OFFLINE_WHIWA_BW",
          boss_hp_pct: null,
          active_slot: null,
          concerto_pct: null,
          resonance_chain_sequence: null,
          forte_detection: {
            skill_levels: [10, 10, 10, 10, 10],
            bonus_nodes_unlocked: 10,
            bonus_node_flags: [true, true, true, true, true, true, true, true, true, true],
          },
        },
        echo: {
          capture_target: "offline-image",
          hud_profile: "16:9",
          frame_width: 1920,
          frame_height: 1080,
          mean_brightness: 74.5,
          is_likely_black_frame: false,
          echo_roi: { x: 0.68, y: 0.1, w: 0.31, h: 0.8 },
          echo_crop_png_base64: "data:image/png;base64,OFFLINE_ECHO_RAW",
          echo_preprocessed_png_base64: "data:image/png;base64,OFFLINE_ECHO_BW",
          raw_ocr_text: null,
          parsed_card: null,
        },
        roster: {
          capture_target: "offline-image",
          hud_profile: "16:9",
          frame_width: 1920,
          frame_height: 1080,
          mean_luma: 74.5,
          looks_black: false,
          resonator_roi: { x: 0.095, y: 0.115, w: 0.215, h: 0.49 },
          raw_crop_png_base64: "data:image/png;base64,OFFLINE_ROSTER_RAW",
          preprocessed_png_base64: "data:image/png;base64,OFFLINE_ROSTER_BW",
          raw_ocr_text: "Phrolova Forte",
          parsed: {
            source_screen: "resonator_forte",
            resonator_id: "phrolova",
            resonator_name: "Phrolova",
            resonator_level: 90,
            sequence: null,
            weapon_id: null,
            weapon_name: null,
            weapon_level: null,
            weapon_rank: null,
            forte_levels: [10, 10, 10, 10, 10],
            forte_bonus_nodes_unlocked: 10,
            warnings: [],
          },
        },
      };

      const liveCaptureNoForte: CaptureDiagnosticsResult = {
        ...offlineResult.capture,
        capture_target: "auto",
        forte_detection: null,
      };

      const mockDiagnoseImage = vi
        .fn<(imageBase64: string) => Promise<OfflineImageDiagnosticResult>>()
        .mockResolvedValue(offlineResult);
      const mockLiveCapture = vi
        .fn<() => Promise<CaptureDiagnosticsResult>>()
        .mockResolvedValue(liveCaptureNoForte);

      render(
        <TelemetryPage
          catalog={SAMPLE_CATALOG}
          initialSubTab="settings"
          onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
          onListCombatRuns={vi.fn().mockResolvedValue([])}
          onListTeams={vi.fn().mockResolvedValue([])}
          onDiagnoseImageBase64={mockDiagnoseImage}
          onTestCaptureDiagnostics={mockLiveCapture}
          onTestEchoCaptureDiagnostics={vi.fn().mockRejectedValue({ code: "NA", message: "na" })}
          onTestRosterCaptureDiagnostics={vi.fn().mockRejectedValue({ code: "NA", message: "na" })}
        />,
      );

      const panel = await screen.findByTestId("capture-settings-panel");
      expect(within(panel).getByTestId("diagnose-image-btn")).toHaveTextContent(
        "Tester sur une image",
      );

      const fileInput = within(panel).getByTestId("diagnose-image-file-input") as HTMLInputElement;
      const sampleJpg = new File([new Uint8Array([0xff, 0xd8, 0xff, 0xe0])], "phrolova_forte.jpg", {
        type: "image/jpeg",
      });
      await user.upload(fileInput, sampleJpg);

      await waitFor(() => {
        expect(mockDiagnoseImage).toHaveBeenCalledTimes(1);
      });
      expect(mockDiagnoseImage.mock.calls[0][0]).toMatch(/^data:image\/jpeg;base64,/);

      const offlineBadge = await within(panel).findByTestId("diag-offline-image-badge");
      expect(offlineBadge).toHaveTextContent("Test hors-jeu sur image : phrolova_forte.jpg");

      const strip = within(panel).getByTestId("capture-health-strip");
      const fortePill = within(strip).getByTestId("diag-forte");
      expect(fortePill).toHaveTextContent("Forte");
      expect(fortePill).toHaveTextContent("10/10/10/10/10 · 10/10 nœuds");
      expect(fortePill).toHaveClass("capture-health-pill--ok");

      const copyBtn = within(panel).getByTestId("copy-all-in-one-diag-btn");
      await user.click(copyBtn);

      await waitFor(() => {
        expect(writeTextMock).toHaveBeenCalledTimes(1);
      });
      const copiedMarkdown = writeTextMock.mock.calls[0][0];
      expect(copiedMarkdown).toContain("- **Forte :** 10/10/10/10/10 · 10/10 nœuds");

      // Running live All-in-One clears the offline image badge and falls back to neutral Forte pill
      await user.click(within(panel).getByTestId("run-all-capture-diagnostics-btn"));
      await waitFor(() => {
        expect(within(panel).queryByTestId("diag-offline-image-badge")).not.toBeInTheDocument();
      });
      expect(within(strip).getByTestId("diag-forte")).toHaveTextContent("Hors écran");
      expect(within(strip).getByTestId("diag-forte")).toHaveClass("capture-health-pill--neutral");
    } finally {
      Object.defineProperty(navigator, "clipboard", {
        value: originalClipboard,
        configurable: true,
      });
    }
  });

  it("hydrates isLiveRunning from getRuntimeStatus, opens post-run note editor immediately when report.run_id is present, validates live numeric inputs, rolls back overlay HUD mode on error, and paginates Run History (20 -> 50 -> 100)", async () => {
    const user = userEvent.setup();
    const makeRuns = (count: number): CombatRunRecord[] =>
      Array.from({ length: count }, (_, idx) => ({
        id: `run-${idx + 1}`,
        mode: "Toa",
        floor_id: "hazard-4",
        team_id: null,
        duration_secs: 60,
        boss_hp_remaining_pct: 0,
        observed_dps: 40000 + idx,
        theoretical_dps: 45000,
        required_dps: 25000,
        events: [],
        created_at: "2026-12-08T10:00:00Z",
      }));

    const mockListRuns = vi
      .fn<(limit: number) => Promise<CombatRunRecord[]>>()
      .mockImplementation(async (limit) => makeRuns(limit));
    const mockRuntimeStatus = vi.fn().mockResolvedValue({
      telemetry_running: true,
      active_watch_scanner: null,
      latest_overlay_snapshot: null,
    });
    const mockDemo = vi.fn().mockResolvedValue({
      ...SAMPLE_REPORT,
      run_id: "demo-run-77",
      note: null,
    });
    const mockUpdateNote = vi.fn().mockResolvedValue(true);
    const mockStartLive = vi.fn().mockResolvedValue(true);
    const mockStopLive = vi.fn().mockResolvedValue(null);
    const mockFailingOverlayUpdate = vi
      .fn()
      .mockRejectedValue({ code: "IPC_ERROR", message: "save failed" });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue({
          os: "windows",
          screen_capture_available: true,
          input_polling_available: true,
          native_ocr_available: true,
          notes: "ready",
        })}
        onGetRuntimeStatus={mockRuntimeStatus}
        onListCombatRuns={mockListRuns}
        onRunDemoTelemetrySimulation={mockDemo}
        onUpdateCombatRunNote={mockUpdateNote}
        onStartLiveTelemetry={mockStartLive}
        onStopLiveTelemetry={mockStopLive}
        onUpdateOverlaySettings={mockFailingOverlayUpdate}
      />,
    );

    // 1. Hydrates isLiveRunning=true -> "Arrêter & Analyser" button visible immediately
    expect(await screen.findByRole("button", { name: "Arrêter & Analyser" })).toBeInTheDocument();

    // Stop live so we can test validation in handleStartLive
    await user.click(screen.getByRole("button", { name: "Arrêter & Analyser" }));
    expect(
      await screen.findByRole("button", { name: "Démarrer Capture Live" }),
    ).toBeInTheDocument();

    // 2. Demo run with run_id immediately enables Post-Run Note editor without visiting History
    await user.click(screen.getByRole("button", { name: "Lancer Simulation Démo ToA" }));
    const noteEditor = await screen.findByTestId("report-note-editor");
    await user.type(within(noteEditor).getByTestId("report-run-note-input"), "Clean rotation!");
    await user.click(within(noteEditor).getByTestId("save-run-note-btn"));
    await waitFor(() => {
      expect(mockUpdateNote).toHaveBeenCalledWith("demo-run-77", "Clean rotation!");
    });

    // 3. Validate negative bossHp in handleStartLive instead of silently converting to null
    const advParams = screen.getByTestId("telemetry-advanced-params");
    await user.click(within(advParams).getByText(/Paramètres avancés/));
    const bossHpInput = screen.getByLabelText("PV Totaux du Boss");
    await user.clear(bossHpInput);
    await user.type(bossHpInput, "-500");
    await user.click(screen.getByRole("button", { name: "Démarrer Capture Live" }));
    expect(mockStartLive).not.toHaveBeenCalled();
    expect(
      await screen.findByText(/PV totaux du boss doivent être un nombre strictement positif/),
    ).toBeInTheDocument();

    // 4. History pagination: 20 -> 50 -> 100
    await user.click(screen.getByTestId("telemetry-subtab-history"));
    const loadMoreBtn = await screen.findByTestId("load-more-runs-btn");
    expect(loadMoreBtn).toHaveTextContent("Charger plus (jusqu'à 50)");
    await user.click(loadMoreBtn);
    await waitFor(() => {
      expect(mockListRuns).toHaveBeenCalledWith(50);
    });
    expect(await screen.findByTestId("load-more-runs-btn")).toHaveTextContent(
      "Charger plus (jusqu'à 100)",
    );
    await user.click(screen.getByTestId("load-more-runs-btn"));
    await waitFor(() => {
      expect(mockListRuns).toHaveBeenCalledWith(100);
    });
    expect(screen.queryByTestId("load-more-runs-btn")).not.toBeInTheDocument();

    // 5. Overlay HUD mode rollback on failure
    await user.click(screen.getByTestId("telemetry-subtab-settings"));
    const modeSelector = await screen.findByTestId("telemetry-overlay-mode-selector");
    const whiwaModeBtn = within(modeSelector).getByRole("button", { name: "WhiWa" });
    await user.click(whiwaModeBtn);
    await waitFor(() => {
      expect(mockFailingOverlayUpdate).toHaveBeenCalledTimes(1);
    });
    expect(within(modeSelector).getByRole("button", { name: "Auto (recommandé)" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(whiwaModeBtn).toHaveAttribute("aria-pressed", "false");
  });

  it("toggles record_debug_bundle in live telemetry start request and renders recording_dir badge with copy button", async () => {
    const user = userEvent.setup();
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(WINDOWS_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockStart = vi
      .fn<(request: StartLiveTelemetryRequest) => Promise<boolean>>()
      .mockResolvedValue(true);
    const savedDir =
      "C:\\Users\\Nathan\\AppData\\Local\\wuwa_helper\\recordings\\run_20261209_1400";
    const mockStop = vi.fn<() => Promise<RunDiagnosticReport | null>>().mockResolvedValue({
      ...SAMPLE_REPORT,
      verdict: "Cleared",
      recording_dir: savedDir,
    });

    const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
        onStartLiveTelemetry={mockStart}
        onStopLiveTelemetry={mockStop}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("platform-capabilities-badge")).toHaveTextContent(
        /windows DXGI\/OCR\/Inputs Ready/,
      );
    });

    const bundleCheckbox = screen.getByTestId("record-debug-bundle-checkbox");
    expect(bundleCheckbox).not.toBeChecked();
    await user.click(bundleCheckbox);
    expect(bundleCheckbox).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Démarrer Capture Live" }));

    await waitFor(() => {
      expect(mockStart).toHaveBeenCalledWith(
        expect.objectContaining({
          record_debug_bundle: true,
        }),
      );
    });

    const stopBtn = await screen.findByRole("button", { name: "Arrêter & Analyser" });
    await user.click(stopBtn);

    const recordingBadge = await screen.findByTestId("recording-dir-badge");
    expect(recordingBadge).toHaveTextContent(savedDir);

    const copyBtn = within(recordingBadge).getByRole("button", { name: "Copier le chemin" });
    await user.click(copyBtn);

    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith(savedDir);
    });
    expect(copyBtn).toHaveTextContent("Copié !");
  });

  it("collapses secondary debug/demo, capture/overlay, and ROI calibration drawers by default", async () => {
    const user = userEvent.setup();
    render(
      <TelemetryPage
        catalog={SAMPLE_CATALOG}
        onGetCaptureCapabilities={vi.fn().mockResolvedValue(WINDOWS_CAPABILITIES)}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    expect(screen.getByTestId("telemetry-debug-demo-drawer")).not.toHaveAttribute("open");
    expect(screen.getByTestId("telemetry-advanced-params")).not.toHaveAttribute("open");

    await user.click(screen.getByTestId("telemetry-subtab-settings"));
    expect(await screen.findByTestId("telemetry-capture-overlay-drawer")).not.toHaveAttribute(
      "open",
    );
    expect(screen.getByTestId("telemetry-calibration-diag-drawer")).not.toHaveAttribute("open");
  });
});
