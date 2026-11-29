import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { LiveOverlaySnapshot, OverlaySettings } from "../../shared/ipc";
import { OverlayHud } from "./OverlayHud";

const ACTIVE_SNAPSHOT: LiveOverlaySnapshot = {
  status: "ACTIVE",
  elapsed_secs: 42.5,
  boss_hp_pct: 61.4,
  active_slot: 2,
  rolling_dps: 48250,
  cumulative_dps: 44100,
  pace_delta_secs: 4.2,
  current_rotation_secs: 18.4,
  outro_buff_remaining_secs: 11.2,
  confidence: 0.94,
};

describe("OverlayHud", () => {
  it("renders default idle metrics cleanly in locked mode", () => {
    render(<OverlayHud />);

    const main = screen.getByLabelText("WuWa Helper Overlay HUD");
    expect(main).toHaveClass("overlay-hud");
    expect(main).not.toHaveClass("overlay-hud--unlocked");

    const panel = screen.getByTestId("overlay-panel");
    expect(panel).not.toHaveAttribute("data-tauri-drag-region");
    expect(screen.queryByTestId("overlay-drag-banner")).not.toBeInTheDocument();

    expect(screen.getByTestId("overlay-pace")).toHaveTextContent("--");
    expect(screen.getByTestId("overlay-dps")).toHaveTextContent("0 DPS");
    expect(screen.getByTestId("overlay-boss-hp")).toHaveTextContent("--");
    expect(screen.getByTestId("overlay-rotation")).toHaveTextContent("00:00.0");
    expect(screen.getByTestId("overlay-outro")).toHaveTextContent("--");
    expect(screen.getByTestId("overlay-active-slot")).toHaveTextContent("P1");
    expect(screen.getByTestId("overlay-status-pill")).toHaveTextContent("0-Touch");
  });

  it("displays live active telemetry snapshot with green pace, boss HP, rotation, outro highlight, and slot", () => {
    render(<OverlayHud initialSnapshot={ACTIVE_SNAPSHOT} initialLocked={true} />);

    const pace = screen.getByTestId("overlay-pace");
    expect(pace).toHaveTextContent("+4.2s");
    expect(pace).toHaveClass("overlay-pace-ahead");

    expect(screen.getByTestId("overlay-dps")).toHaveTextContent("48,250 DPS");
    expect(screen.getByTestId("overlay-boss-hp")).toHaveTextContent("61.4%");
    expect(screen.getByTestId("overlay-rotation")).toHaveTextContent("18.4s");

    const outro = screen.getByTestId("overlay-outro");
    expect(outro).toHaveTextContent("11.2s");
    expect(outro).toHaveClass("overlay-outro-active");

    expect(screen.getByTestId("overlay-active-slot")).toHaveTextContent("P2");
    const activePill = screen.getByTestId("overlay-status-pill");
    expect(activePill).toHaveTextContent("0-Touch");
    expect(activePill).toHaveClass("overlay-badge--ok");
  });

  it("renders behind pace in red and DEGRADED status pill when confidence drops", () => {
    render(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          status: "DEGRADED",
          active_slot: 3,
          pace_delta_secs: -3.1,
          outro_buff_remaining_secs: 0,
          confidence: 0.25,
        }}
      />,
    );

    const pace = screen.getByTestId("overlay-pace");
    expect(pace).toHaveTextContent("-3.1s");
    expect(pace).toHaveClass("overlay-pace-behind");

    const outro = screen.getByTestId("overlay-outro");
    expect(outro).toHaveTextContent("--");
    expect(outro).not.toHaveClass("overlay-outro-active");

    expect(screen.getByTestId("overlay-active-slot")).toHaveTextContent("P3");
    const statusPill = screen.getByTestId("overlay-status-pill");
    expect(statusPill).toHaveTextContent("DEGRADED");
    expect(statusPill).toHaveClass("overlay-badge--degraded");
  });

  it("renders WAITING and PAUSED status pills with distinct badges", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          status: "WAITING",
          pace_delta_secs: null,
          rolling_dps: 0,
        }}
      />,
    );

    const waitingPill = screen.getByTestId("overlay-status-pill");
    expect(waitingPill).toHaveTextContent("EN ATTENTE");
    expect(waitingPill).toHaveClass("overlay-badge--waiting");

    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          status: "PAUSED",
        }}
      />,
    );

    const pausedPill = screen.getByTestId("overlay-status-pill");
    expect(pausedPill).toHaveTextContent("PAUSE");
    expect(pausedPill).toHaveClass("overlay-badge--paused");
  });

  it("enables drag region, shows banner, and saves overlay position on mouse up when unlocked", async () => {
    const mockSavePosition = vi.fn<(x: number, y: number) => Promise<void>>().mockResolvedValue();
    const mockGetPosition = vi
      .fn<() => Promise<{ x: number; y: number }>>()
      .mockResolvedValue({ x: 320, y: 140 });

    render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialLocked={false}
        onSavePosition={mockSavePosition}
        getWindowPosition={mockGetPosition}
      />,
    );

    const main = screen.getByLabelText("WuWa Helper Overlay HUD");
    expect(main).toHaveClass("overlay-hud--unlocked");

    const panel = screen.getByTestId("overlay-panel");
    expect(panel).toHaveAttribute("data-tauri-drag-region");
    expect(screen.getByTestId("overlay-drag-banner")).toHaveTextContent(
      "Déplaçable — glisser puis F9 pour verrouiller",
    );

    fireEvent.mouseUp(panel);

    await waitFor(() => {
      expect(mockSavePosition).toHaveBeenCalledWith(320, 140);
    });
  });

  it("applies custom opacity, compact class, and metric visibility toggles while keeping header, status badge, and drag indicator visible", () => {
    const customSettings: OverlaySettings = {
      opacity: 0.65,
      compact: true,
      show_pace: true,
      show_dps: false,
      show_boss_hp: false,
      show_rotation: true,
      show_outro: false,
      show_active_slot: false,
    };

    render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialLocked={false}
        initialOverlaySettings={customSettings}
      />,
    );

    const panel = screen.getByTestId("overlay-panel");
    expect(panel).toHaveClass("overlay-card--compact");
    expect(panel).toHaveStyle({ opacity: "0.65" });

    // Header, status pill, and unlocked drag banner remain visible
    expect(screen.getByText("WuWa Helper HUD")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-status-pill")).toHaveTextContent("0-Touch");
    expect(screen.getByTestId("overlay-drag-banner")).toBeInTheDocument();

    // Enabled metrics remain rendered
    expect(screen.getByTestId("overlay-pace")).toHaveTextContent("+4.2s");
    expect(screen.getByTestId("overlay-rotation")).toHaveTextContent("18.4s");

    // Disabled metrics and slot badge are hidden
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-boss-hp")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-outro")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-active-slot")).not.toBeInTheDocument();
  });

  it("hydrates overlay appearance settings from onGetOverlaySettings on mount", async () => {
    const loadedSettings: OverlaySettings = {
      opacity: 0.72,
      compact: true,
      show_pace: false,
      show_dps: true,
      show_boss_hp: true,
      show_rotation: false,
      show_outro: true,
      show_active_slot: true,
    };
    const mockGetOverlaySettings = vi
      .fn<() => Promise<OverlaySettings>>()
      .mockResolvedValue(loadedSettings);

    render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        onGetOverlaySettings={mockGetOverlaySettings}
      />,
    );

    await waitFor(() => {
      expect(mockGetOverlaySettings).toHaveBeenCalledTimes(1);
    });

    const panel = screen.getByTestId("overlay-panel");
    expect(panel).toHaveClass("overlay-card--compact");
    expect(panel).toHaveStyle({ opacity: "0.72" });
    expect(screen.queryByTestId("overlay-pace")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-rotation")).not.toBeInTheDocument();
    expect(screen.getByTestId("overlay-dps")).toHaveTextContent("48,250 DPS");
    expect(screen.getByTestId("overlay-active-slot")).toHaveTextContent("P2");
  });
});
