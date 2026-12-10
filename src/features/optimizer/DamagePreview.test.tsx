import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../app/App";
import type { DamageResult, DirectHitInput, IpcError } from "../../shared/ipc";
import { DamagePreview } from "./DamagePreview";

describe("DamagePreview and App multi-window routing", () => {
  beforeEach(() => {
    window.location.hash = "";
  });

  it("renders all damage calculator inputs and invokes computeDirectDamage with converted payload", async () => {
    const user = userEvent.setup();
    const mockCompute = vi
      .fn<(input: DirectHitInput) => Promise<DamageResult>>()
      .mockResolvedValue({
        non_crit: 12345.6,
        crit: 32098.56,
        average: 27160.32,
      });

    render(<DamagePreview onCompute={mockCompute} />);

    const attackerLevelInput = screen.getByLabelText("Attacker Level");
    const totalStatInput = screen.getByLabelText("Total Scaling Stat");
    const skillMultInput = screen.getByLabelText("Skill Multiplier %");
    const dmgBonusInput = screen.getByLabelText("DMG Bonus %");
    const ampInput = screen.getByLabelText("Amplification %");
    const critRateInput = screen.getByLabelText("Crit Rate %");
    const critDmgInput = screen.getByLabelText("Crit DMG %");
    const enemyLevelInput = screen.getByLabelText("Enemy Level");
    const baseResInput = screen.getByLabelText("Base RES %");
    const defIgnoreInput = screen.getByLabelText("DEF Ignore %");

    await user.clear(attackerLevelInput);
    await user.type(attackerLevelInput, "90");
    await user.clear(totalStatInput);
    await user.type(totalStatInput, "2000");
    await user.clear(skillMultInput);
    await user.type(skillMultInput, "300");
    await user.clear(dmgBonusInput);
    await user.type(dmgBonusInput, "50");
    await user.clear(ampInput);
    await user.type(ampInput, "25");
    await user.clear(critRateInput);
    await user.type(critRateInput, "80");
    await user.clear(critDmgInput);
    await user.type(critDmgInput, "250");
    await user.clear(enemyLevelInput);
    await user.type(enemyLevelInput, "100");
    await user.clear(baseResInput);
    await user.type(baseResInput, "10");
    await user.clear(defIgnoreInput);
    await user.type(defIgnoreInput, "18");

    await user.click(screen.getByRole("button", { name: "Calculate Damage" }));

    await waitFor(() => {
      expect(mockCompute).toHaveBeenCalledTimes(1);
    });

    expect(mockCompute).toHaveBeenCalledWith({
      attacker_level: 90,
      total_scaling_stat: 2000,
      skill_multiplier: 3,
      flat_damage_bonus: 0,
      elemental_dmg_bonus: 0.5,
      skill_type_dmg_bonus: 0,
      amplification_bonus: 0.25,
      crit_rate: 0.8,
      crit_dmg_multiplier: 2.5,
      enemy: {
        level: 100,
        base_resistance: 0.1,
        resistance_shred: 0,
        def_ignore: 0.18,
        def_reduction: 0,
      },
    });
  });

  it("displays formatted non_crit, crit, and average damage numbers", async () => {
    const user = userEvent.setup();
    const mockCompute = vi
      .fn<(input: DirectHitInput) => Promise<DamageResult>>()
      .mockResolvedValue({
        non_crit: 10500.25,
        crit: 27300.65,
        average: 23100.55,
      });

    render(<DamagePreview onCompute={mockCompute} />);

    await user.click(screen.getByRole("button", { name: "Calculate Damage" }));

    expect(await screen.findByTestId("result-non-crit")).toHaveTextContent("10,500.3");
    expect(screen.getByTestId("result-crit")).toHaveTextContent("27,300.7");
    expect(screen.getByTestId("result-average")).toHaveTextContent("23,100.6");
  });

  it("displays typed IpcError code and message when the IPC call rejects", async () => {
    const user = userEvent.setup();
    const ipcError: IpcError = {
      code: "INVALID_LEVEL",
      message: "invalid level: 0 (expected 1..=120)",
    };
    const mockCompute = vi
      .fn<(input: DirectHitInput) => Promise<DamageResult>>()
      .mockRejectedValue(ipcError);

    render(<DamagePreview onCompute={mockCompute} />);

    await user.click(screen.getByRole("button", { name: "Calculate Damage" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("INVALID_LEVEL");
    expect(alert).toHaveTextContent("invalid level: 0 (expected 1..=120)");
  });

  it("rejects blank numeric input client-side without invoking computeDirectDamage", async () => {
    const user = userEvent.setup();
    const mockCompute = vi.fn<(input: DirectHitInput) => Promise<DamageResult>>();

    render(<DamagePreview onCompute={mockCompute} />);

    const totalStatInput = screen.getByLabelText("Total Scaling Stat");
    await user.clear(totalStatInput);
    await user.click(screen.getByRole("button", { name: "Calculate Damage" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("INVALID_INPUT");
    expect(alert).toHaveTextContent("Please enter a valid number for Total Scaling Stat.");
    expect(mockCompute).not.toHaveBeenCalled();
  });

  it("renders OverlayHud when window.location.hash is #/overlay", () => {
    window.location.hash = "#/overlay";
    render(<App />);

    expect(screen.getByLabelText("WuWa Helper Overlay HUD")).toBeInTheDocument();
    expect(screen.getByText("0-Touch")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-pace")).toHaveTextContent("--");
    expect(screen.getByTestId("overlay-dps")).toHaveTextContent("0 DPS");
    expect(screen.getByTestId("overlay-rotation")).toHaveTextContent("00:00.0");
    expect(screen.queryByText("Direct Hit Damage Calculator")).not.toBeInTheDocument();
  });

  it("routes legacy App initialTab='calculator' to Optimiseur -> Calculateur Direct", async () => {
    render(
      <App
        initialTab="calculator"
        catalog={{
          schema_version: "v1",
          sonata_sets: [],
          resonators: [],
          weapons: [],
          toa_floors: [],
        }}
        onListEchoes={vi.fn().mockResolvedValue([])}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListCombatRuns={vi.fn().mockResolvedValue([])}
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
});
