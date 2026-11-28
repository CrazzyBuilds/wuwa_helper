import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Echo, StaticCatalogResponse } from "../shared/ipc";
import { App } from "./App";

const EMPTY_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [],
  weapons: [],
  toa_floors: [],
};

describe("App tabbed dashboard shell", () => {
  beforeEach(() => {
    window.location.hash = "";
  });

  it("renders all 4 dashboard tabs and switches views cleanly", async () => {
    const user = userEvent.setup();
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);

    render(<App catalog={EMPTY_CATALOG} onListEchoes={mockListEchoes} />);

    const tabInventory = screen.getByRole("tab", { name: "Inventaire & Import" });
    const tabOptimizer = screen.getByRole("tab", { name: "Optimiseur d'Échos" });
    const tabComparator = screen.getByRole("tab", { name: "Comparateur A/B & ToA" });
    const tabCalculator = screen.getByRole("tab", { name: "Calculateur Direct" });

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
