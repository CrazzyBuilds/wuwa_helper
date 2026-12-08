import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DEFAULT_OVERLAY_SETTINGS,
  type EchoScanToastPayload,
  type LiveOverlaySnapshot,
  type OverlaySettings,
} from "../../shared/ipc";
import { OverlayHud } from "./OverlayHud";

const mockStartDragging = vi.fn<() => Promise<void>>().mockResolvedValue();
const mockOuterPosition = vi
  .fn<() => Promise<{ x: number; y: number }>>()
  .mockResolvedValue({ x: 100, y: 120 });
const mockOnMoved = vi.fn().mockResolvedValue(() => {});

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    startDragging: mockStartDragging,
    outerPosition: mockOuterPosition,
    onMoved: mockOnMoved,
  }),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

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

afterEach(() => {
  mockStartDragging.mockClear();
  Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
});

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

  it("displays color-coded Echo scan toast banners and auto-dismisses after 4000ms", () => {
    vi.useFakeTimers();
    try {
      const savedToast: EchoScanToastPayload = {
        source: "f10",
        status: "saved",
        title: "Havoc Dreadmane",
        detail: "5/5 substats · ajouté à l'inventaire",
        echo_name: "Havoc Dreadmane",
        substat_count: 5,
        saved_count: 1,
        duplicate_count: 0,
      };
      const dupToast: EchoScanToastPayload = {
        source: "watch_scan",
        status: "duplicate",
        title: "Havoc Dreadmane",
        detail: "↺ Déjà en inventaire (doublon ignoré)",
        echo_name: "Havoc Dreadmane",
        substat_count: 5,
        saved_count: 0,
        duplicate_count: 1,
      };

      const { rerender } = render(
        <OverlayHud initialSnapshot={ACTIVE_SNAPSHOT} initialScanToast={savedToast} />,
      );

      const toast = screen.getByTestId("overlay-scan-toast");
      expect(toast).toHaveClass("overlay-scan-toast--saved");
      expect(toast).toHaveTextContent("Havoc Dreadmane");
      expect(toast).toHaveTextContent("5/5 substats · ajouté à l'inventaire");

      // Updating toast resets the 4000ms timer and applies the duplicate class
      act(() => {
        vi.advanceTimersByTime(2500);
      });
      rerender(<OverlayHud initialSnapshot={ACTIVE_SNAPSHOT} initialScanToast={dupToast} />);
      const dupEl = screen.getByTestId("overlay-scan-toast");
      expect(dupEl).toHaveClass("overlay-scan-toast--duplicate");
      expect(dupEl).toHaveTextContent("doublon ignoré");

      act(() => {
        vi.advanceTimersByTime(4000);
      });
      expect(screen.queryByTestId("overlay-scan-toast")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("displays live run strip metrics (stage timer, elapsed, WhiWa score, and inputs + last action) even without Boss HP", () => {
    const { rerender } = render(<OverlayHud />);

    expect(screen.getByTestId("overlay-timer")).toHaveTextContent("--:--");
    expect(screen.getByTestId("overlay-elapsed")).toHaveTextContent("00:00");
    expect(screen.queryByTestId("overlay-whiwa-score")).not.toBeInTheDocument();
    expect(screen.getByTestId("overlay-inputs")).toHaveTextContent("0 inputs");

    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          boss_hp_pct: null,
          timer_remaining_secs: 272.0,
          elapsed_secs: 28.4,
          whiwa_score: 1840,
          input_count: 24,
          last_action: "Echo",
        }}
      />,
    );

    expect(screen.getByTestId("overlay-timer")).toHaveTextContent("04:32");
    expect(screen.getByTestId("overlay-elapsed")).toHaveTextContent("00:28");
    expect(screen.getByTestId("overlay-whiwa-score")).toHaveTextContent("1,840 pts");
    expect(screen.getByTestId("overlay-inputs")).toHaveTextContent("24 · Echo");
  });

  it("starts native window dragging from anywhere on panel or main when unlocked in Tauri runtime", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};

    const { rerender } = render(
      <OverlayHud initialSnapshot={ACTIVE_SNAPSHOT} initialLocked={true} />,
    );

    const panel = screen.getByTestId("overlay-panel");
    const main = screen.getByLabelText("WuWa Helper Overlay HUD");

    // Locked mode must not start dragging
    fireEvent.mouseDown(panel, { button: 0 });
    expect(mockStartDragging).not.toHaveBeenCalled();

    // Unlocked mode: left-click on panel triggers startDragging once (stopPropagation prevents double call)
    rerender(<OverlayHud initialSnapshot={ACTIVE_SNAPSHOT} initialLocked={false} />);
    fireEvent.mouseDown(panel, { button: 0 });
    expect(mockStartDragging).toHaveBeenCalledTimes(1);

    // Right-click does not trigger dragging
    fireEvent.mouseDown(panel, { button: 2 });
    expect(mockStartDragging).toHaveBeenCalledTimes(1);

    // Left-click on outer main container also triggers startDragging
    fireEvent.mouseDown(main, { button: 0 });
    expect(mockStartDragging).toHaveBeenCalledTimes(2);
  });

  it("renders Concerto pill in the Live Run Strip when concerto_pct is present and highlights ready state at >= 90%", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          concerto_pct: null,
        }}
      />,
    );

    expect(screen.queryByTestId("overlay-concerto-chip")).not.toBeInTheDocument();

    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          concerto_pct: 68.4,
        }}
      />,
    );

    const normalChip = screen.getByTestId("overlay-concerto-chip");
    expect(normalChip).not.toHaveClass("overlay-run-chip--concerto-ready");
    expect(screen.getByTestId("overlay-concerto")).toHaveTextContent("68%");

    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          concerto_pct: 94.2,
        }}
      />,
    );

    const readyChip = screen.getByTestId("overlay-concerto-chip");
    expect(readyChip).toHaveClass("overlay-run-chip--concerto-ready");
    expect(screen.getByTestId("overlay-concerto")).toHaveTextContent("94% · Outro prêt !");
  });

  it("auto-switches to WhiWa layout when snapshot.mode is WhiWa, showing grade & cadence while hiding Boss HP, Rolling DPS, and 3★ Pace", () => {
    render(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          elapsed_secs: 60,
          timer_remaining_secs: 60,
          whiwa_score: 2900,
          input_count: 42,
          last_action: "Skill",
        }}
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("WhiWa");
    expect(screen.getByTestId("overlay-whiwa-grid")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-whiwa-score")).toHaveTextContent("2,900 pts");
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("SS");
    expect(screen.getByTestId("overlay-whiwa-cadence")).toHaveTextContent("2,900 pts/min");
    expect(screen.getByTestId("overlay-rotation")).toHaveTextContent("18.4s");
    expect(screen.getByTestId("overlay-outro")).toHaveTextContent("11.2s");
    expect(screen.getByTestId("overlay-timer")).toHaveTextContent("01:00");
    expect(screen.getByTestId("overlay-inputs")).toHaveTextContent("42 · Skill");

    expect(screen.queryByTestId("overlay-boss-hp")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-pace")).not.toBeInTheDocument();
  });

  it("auto-switches to Scan layout when a scanToast arrives while idle/waiting and hides combat metrics", () => {
    const savedToast: EchoScanToastPayload = {
      source: "f10",
      status: "saved",
      title: "Dreamless",
      detail: "5/5 substats · ajouté à l'inventaire",
      echo_name: "Dreamless",
      substat_count: 5,
      saved_count: 1,
      duplicate_count: 0,
    };

    render(
      <OverlayHud
        initialSnapshot={{ ...ACTIVE_SNAPSHOT, status: "WAITING" }}
        initialScanToast={savedToast}
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
    const scanPanel = screen.getByTestId("overlay-scan-panel");
    expect(scanPanel).toHaveTextContent("Mode Scan 0-Touch");
    expect(scanPanel).toHaveTextContent("F10 : Scan universel (Écho / Perso / Arme / S0–S6)");
    expect(screen.getByTestId("overlay-scan-counter")).toHaveTextContent("1 scanné(s)");
    expect(screen.getByTestId("overlay-scan-toast")).toHaveTextContent("Dreamless");

    expect(screen.queryByTestId("overlay-run-strip")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-timer")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-boss-hp")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-pace")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-rotation")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-outro")).not.toBeInTheDocument();
  });

  it("respects explicit hud_mode overrides for scan, whiwa, and toa", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "scan" }}
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
    expect(screen.getByTestId("overlay-scan-panel")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-scan-waiting")).toHaveTextContent(
      "Prêt — ouvrez un Écho, Perso, Arme ou Chaîne de résonance en jeu, puis appuyez sur F10.",
    );
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();

    rerender(
      <OverlayHud
        initialSnapshot={{ ...ACTIVE_SNAPSHOT, whiwa_score: 3400, elapsed_secs: 60 }}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "whiwa" }}
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("WhiWa");
    expect(screen.getByTestId("overlay-whiwa-grid")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("SSS");
    expect(screen.queryByTestId("overlay-boss-hp")).not.toBeInTheDocument();

    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          whiwa_score: 2400,
          boss_hp_pct: null,
        }}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "toa" }}
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("ToA");
    expect(screen.getByTestId("overlay-dps")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-boss-hp")).toBeInTheDocument();
    expect(screen.queryByTestId("overlay-whiwa-grid")).not.toBeInTheDocument();
  });

  it("renders inline mode switcher when unlocked and calls onUpdateOverlaySettings on click without starting drag", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const mockUpdateOverlaySettings = vi
      .fn<(settings: OverlaySettings) => Promise<OverlaySettings>>()
      .mockImplementation(async (settings) => settings);

    render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialLocked={false}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "auto" }}
        onUpdateOverlaySettings={mockUpdateOverlaySettings}
      />,
    );

    const switcher = screen.getByTestId("overlay-mode-switcher");
    const whiwaBtn = within(switcher).getByRole("button", { name: "WhiWa" });

    fireEvent.mouseDown(whiwaBtn, { button: 0 });
    expect(mockStartDragging).not.toHaveBeenCalled();

    fireEvent.click(whiwaBtn);

    await waitFor(() => {
      expect(mockUpdateOverlaySettings).toHaveBeenCalledWith(
        expect.objectContaining({ hud_mode: "whiwa" }),
      );
    });
    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("WhiWa");
    expect(screen.getByTestId("overlay-whiwa-grid")).toBeInTheDocument();
  });

  it("keeps auto mode in scan layout when initialWatchScanActive is true even without a scanToast", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={null}
        initialScanToast={null}
        initialWatchScanActive={true}
        initialWatchScanKind="echoes"
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
    const scanPanel = screen.getByTestId("overlay-scan-panel");
    expect(scanPanel).toHaveTextContent("Watch & Scan actif (Échos) · F10 disponible");
    expect(screen.getByTestId("overlay-scan-waiting")).toHaveTextContent(
      "Prêt — ouvrez un Écho, Perso, Arme ou Chaîne de résonance en jeu, puis appuyez sur F10.",
    );
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();

    rerender(
      <OverlayHud
        initialSnapshot={{ ...ACTIVE_SNAPSHOT, status: "WAITING" }}
        initialScanToast={null}
        initialWatchScanActive={true}
        initialWatchScanKind="roster"
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
    expect(screen.getByTestId("overlay-scan-panel")).toHaveTextContent(
      "Watch & Scan actif (Persos & Armes) · F10 disponible",
    );
  });

  it("overrides watchScanActive in auto mode and switches cleanly to ToA when active combat starts", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={{ ...ACTIVE_SNAPSHOT, status: "WAITING", mode: "Toa" }}
        initialWatchScanActive={true}
        initialWatchScanKind="echoes"
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
    expect(screen.getByTestId("overlay-scan-panel")).toBeInTheDocument();

    rerender(
      <OverlayHud
        initialSnapshot={{ ...ACTIVE_SNAPSHOT, status: "ACTIVE", mode: "Toa" }}
        initialWatchScanActive={true}
        initialWatchScanKind="echoes"
      />,
    );

    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("ToA");
    expect(screen.queryByTestId("overlay-scan-panel")).not.toBeInTheDocument();
    expect(screen.getByTestId("overlay-dps")).toHaveTextContent("48,250 DPS");
    expect(screen.getByTestId("overlay-boss-hp")).toHaveTextContent("61.4%");
  });

  it("holds scan mode for 15s with persisted last scan summary after the 4s toast auto-dismisses", () => {
    vi.useFakeTimers();
    try {
      const savedToast: EchoScanToastPayload = {
        source: "f10",
        status: "saved",
        title: "Jinhsi",
        detail: "Lv.90 · S2 sauvegardé",
        echo_name: null,
        substat_count: 0,
        saved_count: 1,
        duplicate_count: 0,
      };

      render(<OverlayHud initialSnapshot={null} initialScanToast={savedToast} />);

      expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
      expect(screen.getByTestId("overlay-scan-toast")).toHaveTextContent("Jinhsi");

      // After 4s: toast disappears, but scan hold keeps Scan mode active with persisted summary
      act(() => {
        vi.advanceTimersByTime(4000);
      });
      expect(screen.queryByTestId("overlay-scan-toast")).not.toBeInTheDocument();
      expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
      expect(screen.getByTestId("overlay-scan-last-summary")).toHaveTextContent(
        "Dernier scan : Jinhsi — Lv.90 · S2 sauvegardé",
      );

      // After total 15s: scan hold expires and auto mode falls back to ToA
      act(() => {
        vi.advanceTimersByTime(11000);
      });
      expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("ToA");
      expect(screen.queryByTestId("overlay-scan-panel")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("applies clamped scale transform with top-left origin to overlay-panel when scale differs from 1", () => {
    const { rerender } = render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, scale: 1.2 }}
      />,
    );

    const panel = screen.getByTestId("overlay-panel");
    expect(panel).toHaveStyle({
      transform: "scale(1.2)",
      transformOrigin: "top left",
    });

    rerender(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, scale: 0.4 }}
      />,
    );
    expect(screen.getByTestId("overlay-panel")).toHaveStyle({
      transform: "scale(0.75)",
      transformOrigin: "top left",
    });

    rerender(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, scale: 2.0 }}
      />,
    );
    expect(screen.getByTestId("overlay-panel")).toHaveStyle({
      transform: "scale(1.35)",
      transformOrigin: "top left",
    });
  });

  it("renders single-line overlay-minimal-bar for toa, whiwa, and scan when minimal is true without full metric grid", () => {
    const savedToast: EchoScanToastPayload = {
      source: "f10",
      status: "saved",
      title: "Dreamless",
      detail: "5/5 substats · ajouté à l'inventaire",
      echo_name: "Dreamless",
      substat_count: 5,
      saved_count: 1,
      duplicate_count: 0,
    };

    const { rerender } = render(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          timer_remaining_secs: 272,
          concerto_pct: 94.2,
        }}
        initialLocked={false}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "toa", minimal: true }}
      />,
    );

    const toaBar = screen.getByTestId("overlay-minimal-bar");
    expect(toaBar).toHaveTextContent("[P2]");
    expect(toaBar).toHaveTextContent("04:32");
    expect(toaBar).toHaveTextContent("Boss 61%");
    expect(toaBar).toHaveTextContent("Concerto 94% Outro!");
    expect(toaBar).toHaveTextContent("Rot 18.4s");
    // Drag banner + mode switcher remain accessible when unlocked
    expect(screen.getByTestId("overlay-drag-banner")).toBeInTheDocument();
    expect(screen.getByTestId("overlay-mode-switcher")).toBeInTheDocument();
    // Full metric grid & run strip are hidden
    expect(screen.queryByTestId("overlay-run-strip")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-boss-hp")).not.toBeInTheDocument();

    // WhiWa minimal
    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          timer_remaining_secs: 60,
          whiwa_score: 2900,
          concerto_pct: 72,
        }}
        initialLocked={true}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "whiwa", minimal: true }}
      />,
    );

    const whiwaBar = screen.getByTestId("overlay-minimal-bar");
    expect(whiwaBar).toHaveTextContent("[P2]");
    expect(whiwaBar).toHaveTextContent("01:00");
    expect(whiwaBar).toHaveTextContent("2,900 pts");
    expect(whiwaBar).toHaveTextContent("Concerto 72%");
    expect(screen.queryByTestId("overlay-whiwa-grid")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();

    // Scan minimal with active toast
    rerender(
      <OverlayHud
        initialSnapshot={null}
        initialScanToast={savedToast}
        initialLocked={true}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "scan", minimal: true }}
      />,
    );

    const scanBarWithToast = screen.getByTestId("overlay-minimal-bar");
    expect(scanBarWithToast).toHaveTextContent("Scan");
    expect(scanBarWithToast).toHaveTextContent("Dreamless");
    expect(screen.queryByTestId("overlay-scan-panel")).not.toBeInTheDocument();
    expect(screen.queryByTestId("overlay-dps")).not.toBeInTheDocument();

    // Scan minimal idle fallback ("F10 prêt") on fresh mount
    const { unmount } = render(
      <OverlayHud
        initialSnapshot={null}
        initialLocked={true}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "scan", minimal: true }}
      />,
    );
    const bars = screen.getAllByTestId("overlay-minimal-bar");
    expect(bars[bars.length - 1]).toHaveTextContent("Scan");
    expect(bars[bars.length - 1]).toHaveTextContent("F10 prêt");
    unmount();
  });

  it("hydrates latest_overlay_snapshot on mount via onGetRuntimeStatus and computes dynamic WhiWa grades from whiwa_target_s_score", async () => {
    const mockRuntimeStatus = vi.fn().mockResolvedValue({
      telemetry_running: true,
      active_watch_scanner: null,
      latest_overlay_snapshot: {
        ...ACTIVE_SNAPSHOT,
        mode: "WhiWa" as const,
        boss_hp_pct: null,
        whiwa_score: 5000,
        whiwa_target_s_score: 4500,
        elapsed_secs: 60,
      },
    });

    const { rerender } = render(<OverlayHud onGetRuntimeStatus={mockRuntimeStatus} />);

    await waitFor(() => {
      expect(mockRuntimeStatus).toHaveBeenCalledTimes(1);
    });

    expect(await screen.findByTestId("overlay-whiwa-score")).toHaveTextContent("5,000 pts");
    // With target S = 4500: S = 4500, SS = 5000, SSS = 5500, A = 3015
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("SS");

    // 4500 -> S (not SSS!)
    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          whiwa_score: 4500,
          whiwa_target_s_score: 4500,
        }}
      />,
    );
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("S");

    // 5500 -> SSS
    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          whiwa_score: 5500,
          whiwa_target_s_score: 4500,
        }}
      />,
    );
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("SSS");

    // 3100 (>= 4500 * 0.67 = 3015) -> A
    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          whiwa_score: 3100,
          whiwa_target_s_score: 4500,
        }}
      />,
    );
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("A");

    // 2900 (< 3015) -> En cours
    rerender(
      <OverlayHud
        initialSnapshot={{
          ...ACTIVE_SNAPSHOT,
          mode: "WhiWa",
          boss_hp_pct: null,
          whiwa_score: 2900,
          whiwa_target_s_score: 4500,
        }}
      />,
    );
    expect(screen.getByTestId("overlay-whiwa-grade")).toHaveTextContent("En cours");
  });

  it("displays custom configured hotkeys from capture settings and rolls back hud_mode with error when update fails", async () => {
    const mockGetCaptureSettings = vi.fn().mockResolvedValue({
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "Ctrl+F7",
        toggle_overlay: "Ctrl+F8",
        toggle_overlay_lock: "Alt+L",
        scan_echo: "Alt+S",
      },
    });
    const mockFailingUpdate = vi
      .fn<(settings: OverlaySettings) => Promise<OverlaySettings>>()
      .mockRejectedValue({ code: "IPC_ERROR", message: "persistence error" });

    render(
      <OverlayHud
        initialSnapshot={ACTIVE_SNAPSHOT}
        initialLocked={false}
        initialOverlaySettings={{ ...DEFAULT_OVERLAY_SETTINGS, hud_mode: "scan" }}
        onGetCaptureSettings={mockGetCaptureSettings}
        onUpdateOverlaySettings={mockFailingUpdate}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("overlay-drag-banner")).toHaveTextContent(
        "Déplaçable — glisser puis Alt+L pour verrouiller",
      );
    });
    expect(screen.getByTestId("overlay-scan-hint")).toHaveTextContent("Alt+S");
    expect(screen.getByTestId("overlay-scan-waiting")).toHaveTextContent("Alt+S");

    // Clicking WhiWa fails -> rolls back to Scan and shows error banner
    const switcher = screen.getByTestId("overlay-mode-switcher");
    fireEvent.click(within(switcher).getByRole("button", { name: "WhiWa" }));

    expect(await screen.findByTestId("overlay-mode-error")).toHaveTextContent("persistence error");
    expect(screen.getByTestId("overlay-hud-mode-badge")).toHaveTextContent("Scan");
  });
});
