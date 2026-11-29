import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CombatRunRecord,
  Echo,
  OverlayStateResponse,
  PlatformCapabilities,
  StaticCatalogResponse,
} from "../shared/ipc";
import { App } from "./App";

const EMPTY_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [],
  weapons: [],
  toa_floors: [],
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

  it("renders all 5 dashboard tabs and switches views cleanly", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockCaps = vi
      .fn<() => Promise<PlatformCapabilities>>()
      .mockResolvedValue(DEMO_CAPABILITIES);
    const mockRuns = vi.fn<(limit: number) => Promise<CombatRunRecord[]>>().mockResolvedValue([]);

    render(
      <App
        catalog={EMPTY_CATALOG}
        onListEchoes={mockListEchoes}
        onGetCaptureCapabilities={mockCaps}
        onListCombatRuns={mockRuns}
      />,
    );

    const tabInventory = screen.getByRole("tab", { name: "Inventaire & Import" });
    const tabOptimizer = screen.getByRole("tab", { name: "Optimiseur d'Échos" });
    const tabComparator = screen.getByRole("tab", { name: "Comparateur A/B & ToA" });
    const tabCalculator = screen.getByRole("tab", { name: "Calculateur Direct" });
    const tabTelemetry = screen.getByRole("tab", { name: "Télémétrie & Runs" });

    expect(tabInventory).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Inventaire d'Échos/)).toBeInTheDocument();

    await user.click(tabOptimizer);
    expect(tabOptimizer).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText(/Optimiseur combinatoire d'Échos/)).toBeInTheDocument();

    await user.click(tabComparator);
    expect(tabComparator).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText(/Comparateur d'Armes A\/B Équitable/)).toBeInTheDocument();

    await user.click(tabCalculator);
    expect(tabCalculator).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Direct Hit Damage Calculator")).toBeInTheDocument();

    await user.click(tabTelemetry);
    expect(tabTelemetry).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByText(/Télémétrie 0-Touch/)).toBeInTheDocument();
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

  it("shows a non-blocking hint when Tauri runtime is unavailable for static catalog", async () => {
    const mockCatalog = vi.fn<() => Promise<StaticCatalogResponse>>().mockRejectedValue({
      code: "TAURI_UNAVAILABLE",
      message: "Command 'get_static_catalog' requires the Tauri desktop runtime.",
    });
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);

    render(<App onGetStaticCatalog={mockCatalog} onListEchoes={mockListEchoes} />);

    expect(await screen.findByRole("status")).toHaveTextContent(/Mode aperçu navigateur détecté/);
  });
});
