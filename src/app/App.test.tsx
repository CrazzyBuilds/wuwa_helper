import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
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
  });

  it("renders all 6 dashboard tabs and switches views cleanly", async () => {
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

    const tabInventory = screen.getByRole("tab", { name: "Inventaire & Import" });
    const tabTeams = screen.getByRole("tab", { name: "Roster & Équipes" });
    const tabOptimizer = screen.getByRole("tab", { name: "Optimiseur d'Échos" });
    const tabComparator = screen.getByRole("tab", { name: "Comparateur A/B & ToA" });
    const tabTelemetry = screen.getByRole("tab", { name: "Télémétrie & Runs" });
    const tabCalculator = screen.getByRole("tab", { name: "Calculateur Direct" });

    expect(tabInventory).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Inventaire d'Échos/)).toBeInTheDocument();

    await user.click(tabTeams);
    expect(tabTeams).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Mes Résonateurs \(Builds sauvegardés\)/)).toBeInTheDocument();

    await user.click(tabOptimizer);
    expect(tabOptimizer).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Optimiseur combinatoire d'Échos/)).toBeInTheDocument();

    await user.click(tabComparator);
    expect(tabComparator).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Comparateur d'Armes A\/B Équitable/)).toBeInTheDocument();

    await user.click(tabTelemetry);
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Télémétrie 0-Touch/)).toBeInTheDocument();

    await user.click(tabCalculator);
    expect(tabCalculator).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText("Direct Hit Damage Calculator")).toBeInTheDocument();
  });

  it("hands off simulated team preset from Roster & Équipes directly into Télémétrie & Runs in 1 click", async () => {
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

    const simulateButton = await screen.findByRole("button", { name: "Simuler DPS de l'Équipe" });
    await user.click(simulateButton);
    const sendButton = await screen.findByRole("button", {
      name: "Utiliser cette équipe en Télémétrie →",
    });
    await user.click(sendButton);

    expect(screen.getByRole("tab", { name: "Télémétrie & Runs" })).toHaveAttribute(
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
});
