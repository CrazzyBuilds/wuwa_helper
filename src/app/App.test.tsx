import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { QUICKSTART_DISMISSED_STORAGE_KEY } from "../shared/QuickStartBanner";
import type {
  CaptureSettings,
  CombatRunRecord,
  Echo,
  OverlayStateResponse,
  PlatformCapabilities,
  RotationSummary,
  SavedResonatorBuild,
  SavedTeam,
  StaticCatalogResponse,
  TeamRotationInput,
} from "../shared/ipc";
import { App } from "./App";

const EMPTY_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [],
  weapons: [],
  toa_floors: [],
};

const RICH_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [
    {
      id: "phrolova",
      name: "Phrolova",
      element: "Havoc",
      rarity: 5,
      base_stats_lvl90: {
        id: "phrolova",
        name: "Phrolova",
        element: "Havoc",
        level: 90,
        base_atk: 438,
        base_hp: 10500,
        base_def: 1180,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: { resonance_liberation: 10.0 },
    },
    {
      id: "cantarella",
      name: "Cantarella",
      element: "Havoc",
      rarity: 5,
      base_stats_lvl90: {
        id: "cantarella",
        name: "Cantarella",
        element: "Havoc",
        level: 90,
        base_atk: 390,
        base_hp: 11200,
        base_def: 1200,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: { resonance_skill: 4.0 },
    },
    {
      id: "shorekeeper",
      name: "Shorekeeper",
      element: "Spectro",
      rarity: 5,
      base_stats_lvl90: {
        id: "shorekeeper",
        name: "Shorekeeper",
        element: "Spectro",
        level: 90,
        base_atk: 310,
        base_hp: 16712,
        base_def: 1150,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: { intro_skill: 2.0 },
    },
  ],
  weapons: [],
  toa_floors: [
    {
      id: "hazard-4",
      cycle_id: "2026-11",
      tower: "Hazard Tower",
      floor: 4,
      boss_name: "Fallacy of No Return",
      enemy_level: 100,
      total_hp: 3000000,
      three_star_time_limit_secs: 120,
      resistances: { Havoc: 0.1 },
    },
  ],
};

const DEMO_CAPABILITIES: PlatformCapabilities = {
  os: "linux",
  screen_capture_available: false,
  input_polling_available: false,
  native_ocr_available: false,
  notes: "Demo mode ready.",
};

describe("App tabbed dashboard shell", () => {
  beforeEach(() => {
    window.location.hash = "";
    try {
      window.localStorage.removeItem(QUICKSTART_DISMISSED_STORAGE_KEY);
    } catch {
      // Ignore restricted storage environments.
    }
  });

  it("renders all 4 dashboard tabs and switches views including Optimizer sub-tabs cleanly", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockListBuilds = vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([]);
    const mockListTeams = vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([]);
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(DEMO_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onListResonatorBuilds={mockListBuilds}
        onListTeams={mockListTeams}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    const tabInventory = screen.getByRole("tab", { name: "Ma Box" });
    const tabTeams = screen.getByRole("tab", { name: "Mes Équipes" });
    const tabOptimizer = screen.getByRole("tab", { name: "Plan & Farm" });
    const tabTelemetry = screen.getByRole("tab", { name: "Combat Live" });

    expect(tabInventory).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Inventaire d'Échos/)).toBeInTheDocument();

    await user.click(tabTeams);
    expect(tabTeams).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Mes Résonateurs \(Builds sauvegardés\)/)).toBeInTheDocument();

    await user.click(tabOptimizer);
    expect(tabOptimizer).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("optimizer-subtab-roadmap")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByTestId("account-roadmap-section")).toBeInTheDocument();

    await user.click(screen.getByTestId("optimizer-subtab-echoes"));
    expect(screen.getByTestId("optimizer-subtab-echoes")).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Optimiseur combinatoire d'Échos/)).toBeInTheDocument();

    await user.click(screen.getByTestId("optimizer-subtab-comparator"));
    expect(screen.getByTestId("optimizer-subtab-comparator")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByText(/Comparateur d'Armes A\/B Équitable/)).toBeInTheDocument();

    await user.click(screen.getByTestId("optimizer-subtab-calculator"));
    expect(screen.getByTestId("optimizer-subtab-calculator")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByText("Direct Hit Damage Calculator")).toBeInTheDocument();

    await user.click(tabTelemetry);
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Télémétrie 0-Touch/)).toBeInTheDocument();
  });

  it("maps legacy initialTab='comparator' and 'calculator' into Optimiseur with the matching sub-tab", async () => {
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockListBuilds = vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([]);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    const { unmount } = render(
      <App
        initialTab="comparator"
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onListResonatorBuilds={mockListBuilds}
        onListCombatRuns={mockRuns}
      />,
    );

    expect(screen.getByRole("tab", { name: "Plan & Farm" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByTestId("optimizer-subtab-comparator")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByText(/Comparateur d'Armes A\/B Équitable/)).toBeInTheDocument();

    unmount();

    render(
      <App
        initialTab="calculator"
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onListResonatorBuilds={mockListBuilds}
        onListCombatRuns={mockRuns}
      />,
    );

    expect(screen.getByRole("tab", { name: "Plan & Farm" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByTestId("optimizer-subtab-calculator")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByText("Direct Hit Damage Calculator")).toBeInTheDocument();
  });

  it("hands off simulated team preset from Persos & Équipes directly into Runs ToA / WhiWa in 1 click", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockListBuilds = vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([]);
    const mockListTeams = vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([]);
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(DEMO_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);
    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue({
        rotation_name: "Équipe Principale",
        duration_secs: 25,
        total_damage: 1200000,
        team_dps: 48000,
        member_contributions: [
          {
            resonator_id: "phrolova",
            total_damage: 900000,
            dps: 36000,
            share_pct: 75,
            energy_regen: 1.25,
            min_energy_regen: 1.2,
          },
        ],
        step_breakdown: [],
        er_alerts: [],
        clearability: {
          required_dps: 25000,
          theoretical_dps: 48000,
          margin_pct: 92,
          is_clearable: true,
        },
      });

    render(
      <App
        initialTab="teams"
        catalog={RICH_CATALOG}
        onListEchoes={mockListEchoes}
        onListResonatorBuilds={mockListBuilds}
        onListTeams={mockListTeams}
        onEvaluateTeamRotation={mockEvaluate}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    const teamsSubTab = await screen.findByTestId("roster-subtab-teams");
    await user.click(teamsSubTab);

    const simulateButton = await screen.findByRole("button", { name: "Simuler DPS de l'Équipe" });
    await user.click(simulateButton);
    const sendButton = await screen.findByRole("button", {
      name: "Envoyer vers Runs ToA / WhiWa →",
    });
    await user.click(sendButton);

    expect(screen.getByRole("tab", { name: "Combat Live" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByTestId("active-team-preset-badge")).toHaveTextContent(
      "Équipe active : Équipe Principale (48,000 DPS théorique)",
    );
    expect(screen.getByLabelText("DPS Théorique de l'équipe")).toHaveValue(48000);
    expect(screen.getByLabelText("Perso Slot 1 (Main DPS)")).toHaveValue("Phrolova");
  });

  it("toggles overlay lock/unlock from the top header bar and displays hotkey hints", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockSetLocked = vi
      .fn<(locked: boolean) => Promise<OverlayStateResponse>>()
      .mockResolvedValueOnce({ visible: true, locked: false, x: 100, y: 120 })
      .mockResolvedValueOnce({ visible: true, locked: true, x: 100, y: 120 });

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onSetOverlayLocked={mockSetLocked}
      />,
    );

    expect(screen.getByTestId("header-hotkey-hint")).toHaveTextContent(
      /F7.*Run.*F8.*Overlay.*F9.*Déplacer.*F10.*Scan/,
    );

    const unlockButton = screen.getByRole("button", { name: "Déverrouiller Overlay (F9)" });
    await user.click(unlockButton);

    await waitFor(() => {
      expect(mockSetLocked).toHaveBeenCalledWith(false);
    });
    const lockButton = await screen.findByRole("button", { name: "Verrouiller Overlay (F9)" });
    await user.click(lockButton);

    await waitFor(() => {
      expect(mockSetLocked).toHaveBeenCalledWith(true);
    });
    expect(
      await screen.findByRole("button", { name: "Déverrouiller Overlay (F9)" }),
    ).toBeInTheDocument();
  });

  it("hydrates custom global hotkeys in the header hint and overlay lock button", async () => {
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockCaptureSettings = vi.fn<() => Promise<CaptureSettings>>().mockResolvedValue({
      capture_target: "auto",
      hud_profile: "21:9",
      hotkeys: {
        toggle_run: "Ctrl+Shift+F7",
        toggle_overlay: "Alt+F8",
        toggle_overlay_lock: "Alt+F9",
        scan_echo: "Ctrl+F10",
      },
    });

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onGetCaptureSettings={mockCaptureSettings}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("header-hotkey-hint")).toHaveTextContent(
        /Ctrl\+Shift\+F7.*Run.*Alt\+F8.*Overlay.*Alt\+F9.*Déplacer.*Ctrl\+F10.*Scan/,
      );
    });
    expect(
      screen.getByRole("button", { name: "Déverrouiller Overlay (Alt+F9)" }),
    ).toBeInTheDocument();
  });

  it("shows a non-blocking hint when Tauri runtime is unavailable for static catalog", async () => {
    const mockCatalog = vi.fn<() => Promise<StaticCatalogResponse>>().mockRejectedValue({
      code: "TAURI_UNAVAILABLE",
      message: "Command 'get_static_catalog' requires the Tauri desktop runtime.",
    });
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);

    render(<App onGetStaticCatalog={mockCatalog} onListEchoes={mockListEchoes} />);

    expect(await screen.findByRole("status")).toHaveTextContent(/Mode aperçu navigateur détecté/);
  });

  it("displays and dismisses global Echo scan notification pill in Dashboard header on any tab", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);

    render(
      <App
        initialTab="optimizer"
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        initialScanToast={{
          source: "f10",
          status: "partial",
          title: "Reminiscence: Fenrico",
          detail: "4/5 substats (partiel) · ajouté à l'inventaire",
          echo_name: "Reminiscence: Fenrico",
          substat_count: 4,
          saved_count: 1,
          duplicate_count: 0,
        }}
      />,
    );

    const toast = screen.getByTestId("dashboard-scan-toast");
    expect(toast).toHaveClass("dashboard-scan-toast--partial");
    expect(toast).toHaveTextContent("Reminiscence: Fenrico");
    expect(toast).toHaveTextContent("4/5 substats");

    await user.click(screen.getByRole("button", { name: "Fermer la notification de scan" }));
    expect(screen.queryByTestId("dashboard-scan-toast")).not.toBeInTheDocument();
  });

  it("displays live counter badges on main dashboard tabs and keeps accessible tab names intact", async () => {
    const echoes: Echo[] = [
      {
        id: "e-complete",
        name: "Jue",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [
          { kind: "CritRate", value: 0.093 },
          { kind: "CritDmg", value: 0.186 },
          { kind: "AtkPct", value: 0.086 },
          { kind: "EnergyRegen", value: 0.1 },
          { kind: "SkillDmgPct", value: 0.094 },
        ],
        locked_by_resonator: "jinhsi",
      },
      {
        id: "e-incomplete",
        name: "Lightcrusher",
        cost: "Cost3",
        sonata_set: "Celestial Light",
        main_stat_kind: { ElementalDmg: "Spectro" },
        main_stat_value: 0.3,
        substats: [{ kind: "CritRate", value: 0.081 }],
        locked_by_resonator: null,
      },
    ];
    const savedBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 0,
        weapon_id: null,
        weapon_rank: 1,
        updated_at: "2026-12-01T10:00:00Z",
      },
      {
        id: "build-cantarella",
        resonator_id: "cantarella",
        level: 90,
        sequence_node: 1,
        weapon_id: null,
        weapon_rank: 1,
        updated_at: "2026-12-01T10:00:00Z",
      },
    ];
    const savedRuns: CombatRunRecord[] = [
      {
        id: "run-1",
        mode: "ToA",
        floor_id: "hazard-4",
        team_id: "team-1",
        duration_secs: 68.5,
        boss_hp_remaining_pct: 0,
        observed_dps: 43000,
        theoretical_dps: 48000,
        required_dps: 25000,
        events: [],
        created_at: "2026-12-01T09:00:00Z",
      },
      {
        id: "run-2",
        mode: "ToA",
        floor_id: "hazard-4",
        team_id: "team-1",
        duration_secs: 64.2,
        boss_hp_remaining_pct: 0,
        observed_dps: 45000,
        theoretical_dps: 48000,
        required_dps: 25000,
        events: [],
        created_at: "2026-12-01T09:10:00Z",
      },
      {
        id: "run-3",
        mode: "ToA",
        floor_id: "hazard-4",
        team_id: "team-1",
        duration_secs: 61.0,
        boss_hp_remaining_pct: 0,
        observed_dps: 47000,
        theoretical_dps: 48000,
        required_dps: 25000,
        events: [],
        created_at: "2026-12-01T09:20:00Z",
      },
    ];

    render(
      <App
        catalog={RICH_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue(echoes)}
        onListResonatorBuilds={vi
          .fn<() => Promise<SavedResonatorBuild[]>>()
          .mockResolvedValue(savedBuilds)}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue(savedRuns)}
      />,
    );

    expect(await screen.findByTestId("tab-badge-inventory")).toHaveTextContent("2");
    expect(screen.getByTestId("tab-badge-inventory-incomplete")).toHaveTextContent("1");
    expect(await screen.findByTestId("tab-badge-teams")).toHaveTextContent("2");
    expect(await screen.findByTestId("tab-badge-telemetry")).toHaveTextContent("3");

    // Accessible names remain seamlessly matchable by both exact and regex queries
    expect(screen.getByRole("tab", { name: /^Ma Box$/i })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /^Mes Équipes$/i })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /^Plan & Farm$/i })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /^Combat Live$/i })).toBeInTheDocument();
  });

  it("shows unified bottom-right toast notifications on actions and dismisses them manually", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockExport = vi
      .fn<() => Promise<string>>()
      .mockResolvedValue('{"schema_version":"wuwa_helper_v1","echoes":[]}');

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onListResonatorBuilds={vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([])}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue([])}
        onExportInventoryJson={mockExport}
      />,
    );

    await screen.findByTestId("inventory-subtab-scan");
    await user.click(screen.getByTestId("inventory-subtab-scan"));
    await user.click(screen.getByRole("button", { name: "Exporter JSON" }));

    const stack = screen.getByTestId("dashboard-toast-stack");
    await waitFor(() => {
      expect(stack).toHaveTextContent("Inventaire exporté");
    });
    expect(stack).toHaveTextContent("wuwa-helper-inventory.json");

    await user.click(screen.getByRole("button", { name: "Fermer la notification" }));
    expect(stack).not.toHaveTextContent("Inventaire exporté");
  });

  it("renders QuickStartBanner when milestones are incomplete, navigates on step clicks, collapses and dismisses cleanly", async () => {
    const user = userEvent.setup();
    const echoes: Echo[] = [
      {
        id: "e-1",
        name: "Jue",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [],
        locked_by_resonator: null,
      },
      {
        id: "e-2",
        name: "Lightcrusher",
        cost: "Cost3",
        sonata_set: "Celestial Light",
        main_stat_kind: { ElementalDmg: "Spectro" },
        main_stat_value: 0.3,
        substats: [],
        locked_by_resonator: null,
      },
    ];

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue(echoes)}
        onListResonatorBuilds={vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([])}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onGetCaptureCapabilities={vi
          .fn<() => Promise<PlatformCapabilities>>()
          .mockResolvedValue(DEMO_CAPABILITIES)}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue([])}
      />,
    );

    const banner = await screen.findByTestId("quickstart-banner");
    expect(banner).toHaveAttribute("aria-label", "Démarrage rapide");
    expect(screen.getByTestId("quickstart-progress-pill")).toHaveTextContent("0/3");
    expect(screen.getByTestId("quickstart-step-echoes")).toHaveTextContent("1. Box & Échos");
    expect(screen.getByTestId("quickstart-step-echoes")).toHaveTextContent("2/5");
    expect(screen.getByTestId("quickstart-next-cta")).toHaveTextContent("Scanner Échos (F10) →");

    // Step 2 switches to Mes Équipes
    await user.click(screen.getByTestId("quickstart-step-builds"));
    expect(screen.getByRole("tab", { name: "Mes Équipes" })).toHaveAttribute(
      "aria-selected",
      "true",
    );

    // Step 3 switches to Combat Live
    await user.click(screen.getByTestId("quickstart-step-runs"));
    expect(screen.getByRole("tab", { name: "Combat Live" })).toHaveAttribute(
      "aria-selected",
      "true",
    );

    // Step 1 navigates back to Ma Box and opens the scan sub-tab
    await user.click(screen.getByTestId("quickstart-step-echoes"));
    expect(screen.getByRole("tab", { name: "Ma Box" })).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("inventory-subtab-scan")).toHaveAttribute(
      "aria-selected",
      "true",
    );

    // Collapse & expand toggle
    await user.click(screen.getByTestId("toggle-quickstart-btn"));
    expect(screen.queryByTestId("quickstart-steps")).not.toBeInTheDocument();
    await user.click(screen.getByTestId("toggle-quickstart-btn"));
    expect(screen.getByTestId("quickstart-steps")).toBeInTheDocument();

    // Permanent dismissal persists to localStorage
    await user.click(screen.getByTestId("dismiss-quickstart-btn"));
    expect(screen.queryByTestId("quickstart-banner")).not.toBeInTheDocument();
    expect(window.localStorage.getItem(QUICKSTART_DISMISSED_STORAGE_KEY)).toBe("1");
  });

  it("auto-hides QuickStartBanner when all 3 onboarding milestones are already met", async () => {
    const fiveEchoes: Echo[] = Array.from({ length: 5 }, (_, idx) => ({
      id: `echo-${idx + 1}`,
      name: `Echo ${idx + 1}`,
      cost: "Cost3",
      sonata_set: "Celestial Light",
      main_stat_kind: "AtkPct",
      main_stat_value: 0.3,
      substats: [],
      locked_by_resonator: null,
    }));
    const oneBuild: SavedResonatorBuild[] = [
      {
        id: "build-1",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 0,
        weapon_id: null,
        weapon_rank: 1,
        updated_at: "2026-12-01T10:00:00Z",
      },
    ];
    const oneRun: CombatRunRecord[] = [
      {
        id: "run-1",
        mode: "ToA",
        floor_id: "hazard-4",
        team_id: "team-1",
        duration_secs: 60,
        boss_hp_remaining_pct: 0,
        observed_dps: 45000,
        theoretical_dps: 48000,
        required_dps: 25000,
        events: [],
        created_at: "2026-12-01T10:00:00Z",
      },
    ];

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue(fiveEchoes)}
        onListResonatorBuilds={vi
          .fn<() => Promise<SavedResonatorBuild[]>>()
          .mockResolvedValue(oneBuild)}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue(oneRun)}
      />,
    );

    expect(await screen.findByTestId("tab-badge-inventory")).toHaveTextContent("5");
    expect(await screen.findByTestId("tab-badge-teams")).toHaveTextContent("1");
    expect(await screen.findByTestId("tab-badge-telemetry")).toHaveTextContent("1");
    expect(screen.queryByTestId("quickstart-banner")).not.toBeInTheDocument();
  });

  it("switches Dashboard tabs via Alt+1..4 shortcuts and ignores shortcuts while typing in an input", async () => {
    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue([])}
        onListResonatorBuilds={vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([])}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onGetCaptureCapabilities={vi
          .fn<() => Promise<PlatformCapabilities>>()
          .mockResolvedValue(DEMO_CAPABILITIES)}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue([])}
      />,
    );

    const tabInventory = screen.getByRole("tab", { name: "Ma Box" });
    const tabTeams = screen.getByRole("tab", { name: "Mes Équipes" });
    const tabOptimizer = screen.getByRole("tab", { name: "Plan & Farm" });
    const tabTelemetry = screen.getByRole("tab", { name: "Combat Live" });

    expect(tabInventory).toHaveAttribute("title", "Alt+1");
    expect(tabTeams).toHaveAttribute("title", "Alt+2");
    expect(tabOptimizer).toHaveAttribute("title", "Alt+3");
    expect(tabTelemetry).toHaveAttribute("title", "Alt+4");

    // Alt+2 switches to Persos & Équipes
    fireEvent.keyDown(window, { key: "2", code: "Digit2", altKey: true });
    expect(tabTeams).toHaveAttribute("aria-selected", "true");

    // Alt+3 switches to Optimiseur
    fireEvent.keyDown(window, { key: "3", code: "Digit3", altKey: true });
    expect(tabOptimizer).toHaveAttribute("aria-selected", "true");

    // Alt+4 switches to Runs ToA / WhiWa
    fireEvent.keyDown(window, { key: "4", code: "Digit4", altKey: true });
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");

    // Alt+5 is ignored (only 4 primary tabs)
    fireEvent.keyDown(window, { key: "5", code: "Digit5", altKey: true });
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");

    // Typing Alt+2 inside an <input> must NOT steal focus or switch tabs
    const dpsInput = await screen.findByLabelText("DPS Théorique de l'équipe");
    dpsInput.focus();
    fireEvent.keyDown(dpsInput, { key: "2", code: "Digit2", altKey: true });
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");
    expect(tabTeams).toHaveAttribute("aria-selected", "false");

    // Alt+1 returns to Échos
    fireEvent.keyDown(window, { key: "1", code: "Digit1", altKey: true });
    expect(tabInventory).toHaveAttribute("aria-selected", "true");

    // Ctrl+Alt+2 must NOT switch tabs
    fireEvent.keyDown(window, { key: "2", code: "Digit2", altKey: true, ctrlKey: true });
    expect(tabInventory).toHaveAttribute("aria-selected", "true");
  });

  it("jumps from Échos Scan Hub 'Scanner Persos & Armes →' straight to Persos & Équipes with RosterScannerSection expanded", async () => {
    const user = userEvent.setup();
    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue([])}
        onListResonatorBuilds={vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([])}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue([])}
      />,
    );

    const scanSubTab = await screen.findByTestId("inventory-subtab-scan");
    await user.click(scanSubTab);

    const openRosterBtn = await screen.findByTestId("scan-hub-open-roster-btn");
    expect(openRosterBtn).toHaveTextContent("Scanner Persos & Armes →");
    await user.click(openRosterBtn);

    expect(screen.getByRole("tab", { name: "Mes Équipes" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const scannerDetails = await screen.findByTestId("roster-scanner-details");
    expect(scannerDetails).toHaveAttribute("open");
  });

  it("provides compact ? Raccourcis header popover and guided 4-step icons", () => {
    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue([])}
        onListResonatorBuilds={vi.fn<() => Promise<SavedResonatorBuild[]>>().mockResolvedValue([])}
        onListTeams={vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([])}
        onListCombatRuns={vi
          .fn<(limit: number) => Promise<CombatRunRecord[]>>()
          .mockResolvedValue([])}
      />,
    );

    const popover = screen.getByTestId("header-hotkey-popover");
    expect(popover).not.toHaveAttribute("open");
    expect(popover).toHaveTextContent("? Raccourcis");
    expect(
      screen.getByRole("tab", { name: "Ma Box" }).querySelector('[data-icon="nav-box"]'),
    ).toBeTruthy();
    expect(
      screen.getByRole("tab", { name: "Mes Équipes" }).querySelector('[data-icon="nav-teams"]'),
    ).toBeTruthy();
    expect(
      screen.getByRole("tab", { name: "Plan & Farm" }).querySelector('[data-icon="nav-plan"]'),
    ).toBeTruthy();
    expect(
      screen.getByRole("tab", { name: "Combat Live" }).querySelector('[data-icon="nav-combat"]'),
    ).toBeTruthy();
  });
});
