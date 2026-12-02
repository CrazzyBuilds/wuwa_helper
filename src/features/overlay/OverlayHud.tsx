import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type MouseEvent, useEffect, useState } from "react";
import {
  DEFAULT_OVERLAY_SETTINGS,
  type EchoScanToastPayload,
  type LiveOverlaySnapshot,
  OVERLAY_LOCK_CHANGED_EVENT,
  type OverlayLockChangedPayload,
  type OverlaySettings,
  type OverlayStateResponse,
  SCANNER_ECHO_TOAST_EVENT,
  SETTINGS_OVERLAY_CHANGED_EVENT,
  TELEMETRY_OVERLAY_TICK_EVENT,
  getOverlaySettings,
  getOverlayState,
  isTauriRuntime,
  saveOverlayPosition,
} from "../../shared/ipc";
import { formatNumber } from "../../shared/wuwaHelpers";

const OVERLAY_TOAST_AUTO_DISMISS_MS = 4000;

export interface OverlayHudProps {
  initialSnapshot?: LiveOverlaySnapshot | null;
  initialLocked?: boolean;
  initialOverlaySettings?: OverlaySettings;
  initialScanToast?: EchoScanToastPayload | null;
  onGetOverlayState?: () => Promise<OverlayStateResponse>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onSavePosition?: (x: number, y: number) => Promise<void>;
  getWindowPosition?: () => Promise<{ x: number; y: number }>;
}

function normalizeScanToastStatus(status: string): "saved" | "partial" | "duplicate" | "error" {
  switch (status) {
    case "saved":
    case "partial":
    case "duplicate":
    case "error":
      return status;
    default:
      return "duplicate";
  }
}

function formatPaceDelta(paceDeltaSecs: number | null | undefined): {
  label: string;
  tone: "ahead" | "behind" | "neutral";
} {
  if (paceDeltaSecs === null || paceDeltaSecs === undefined || !Number.isFinite(paceDeltaSecs)) {
    return { label: "--", tone: "neutral" };
  }
  const sign = paceDeltaSecs >= 0 ? "+" : "";
  return {
    label: `${sign}${paceDeltaSecs.toFixed(1)}s`,
    tone: paceDeltaSecs >= 0 ? "ahead" : "behind",
  };
}

function formatRotationSeconds(secs: number | undefined): string {
  if (secs === undefined || !Number.isFinite(secs) || secs < 0) {
    return "00:00.0";
  }
  return `${secs.toFixed(1)}s`;
}

function formatMmSs(secs: number | null | undefined, fallback: string): string {
  if (secs === null || secs === undefined || !Number.isFinite(secs) || secs < 0) {
    return fallback;
  }
  const totalSecs = Math.max(0, Math.floor(secs + 1e-6));
  const minutes = Math.floor(totalSecs / 60);
  const seconds = totalSecs % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

function clampPct(value: number | null | undefined): number {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return 0;
  }
  return Math.max(0, Math.min(100, value));
}

function getOverlayStatusMeta(status: string | null | undefined): {
  label: string;
  className: string;
} {
  const normalized = status?.trim().toUpperCase() ?? "";
  if (normalized.includes("DEGRADED")) {
    return {
      label: "DEGRADED",
      className: "badge-warn overlay-badge--degraded",
    };
  }
  if (normalized.includes("PAUSED")) {
    return {
      label: "PAUSE",
      className: "overlay-badge--paused",
    };
  }
  if (normalized.includes("WAITING")) {
    return {
      label: "EN ATTENTE",
      className: "overlay-badge--waiting",
    };
  }
  return {
    label: "0-Touch",
    className: "badge-zero-touch overlay-badge--ok",
  };
}

export function OverlayHud({
  initialSnapshot = null,
  initialLocked,
  initialOverlaySettings,
  initialScanToast = null,
  onGetOverlayState = getOverlayState,
  onGetOverlaySettings = getOverlaySettings,
  onSavePosition = saveOverlayPosition,
  getWindowPosition,
}: OverlayHudProps) {
  const [snapshot, setSnapshot] = useState<LiveOverlaySnapshot | null>(initialSnapshot);
  const [locked, setLocked] = useState<boolean>(initialLocked ?? true);
  const [overlaySettings, setOverlaySettings] = useState<OverlaySettings>(
    initialOverlaySettings ?? DEFAULT_OVERLAY_SETTINGS,
  );
  const [scanToast, setScanToast] = useState<EchoScanToastPayload | null>(initialScanToast);

  useEffect(() => {
    setSnapshot(initialSnapshot);
  }, [initialSnapshot]);

  useEffect(() => {
    if (initialScanToast !== null) {
      setScanToast(initialScanToast);
    }
  }, [initialScanToast]);

  useEffect(() => {
    if (!scanToast) {
      return;
    }
    const timer = setTimeout(() => {
      setScanToast(null);
    }, OVERLAY_TOAST_AUTO_DISMISS_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [scanToast]);

  useEffect(() => {
    if (initialLocked !== undefined) {
      setLocked(initialLocked);
    }
  }, [initialLocked]);

  useEffect(() => {
    if (initialOverlaySettings !== undefined) {
      setOverlaySettings(initialOverlaySettings);
    }
  }, [initialOverlaySettings]);

  useEffect(() => {
    if (initialOverlaySettings !== undefined) {
      return;
    }
    if (!isTauriRuntime() && onGetOverlaySettings === getOverlaySettings) {
      return;
    }

    let cancelled = false;
    onGetOverlaySettings()
      .then((loaded) => {
        if (!cancelled) {
          setOverlaySettings(loaded);
        }
      })
      .catch(() => {
        // Keep default overlay settings if query fails.
      });

    return () => {
      cancelled = true;
    };
  }, [initialOverlaySettings, onGetOverlaySettings]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenTick: (() => void) | null = null;
    let unlistenLock: (() => void) | null = null;
    let unlistenSettings: (() => void) | null = null;
    let unlistenScanToast: (() => void) | null = null;

    if (initialLocked === undefined) {
      onGetOverlayState()
        .then((state) => {
          if (!cancelled) {
            setLocked(state.locked);
          }
        })
        .catch(() => {
          // Keep default locked state if overlay state cannot be queried.
        });
    }

    void listen<LiveOverlaySnapshot>(TELEMETRY_OVERLAY_TICK_EVENT, (event) => {
      if (!cancelled) {
        setSnapshot(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenTick = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<OverlayLockChangedPayload>(OVERLAY_LOCK_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setLocked(event.payload.locked);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenLock = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<OverlaySettings>(SETTINGS_OVERLAY_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setOverlaySettings(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenSettings = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<EchoScanToastPayload>(SCANNER_ECHO_TOAST_EVENT, (event) => {
      if (!cancelled) {
        setScanToast(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenScanToast = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    return () => {
      cancelled = true;
      unlistenTick?.();
      unlistenLock?.();
      unlistenSettings?.();
      unlistenScanToast?.();
    };
  }, [initialLocked, onGetOverlayState]);

  useEffect(() => {
    if (locked || !isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenMoved: (() => void) | null = null;
    let saveTimer: ReturnType<typeof setTimeout> | null = null;

    void getCurrentWindow()
      .onMoved(({ payload }) => {
        if (cancelled) {
          return;
        }
        if (saveTimer !== null) {
          clearTimeout(saveTimer);
        }
        saveTimer = setTimeout(() => {
          saveTimer = null;
          void onSavePosition(Math.round(payload.x), Math.round(payload.y)).catch(() => {
            // Swallow persistence errors cleanly.
          });
        }, 150);
      })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenMoved = unlisten;
        }
      })
      .catch(() => {
        // Ignore window move listener errors outside desktop runtime.
      });

    return () => {
      cancelled = true;
      if (saveTimer !== null) {
        clearTimeout(saveTimer);
      }
      unlistenMoved?.();
    };
  }, [locked, onSavePosition]);

  const handleMouseDown = (event: MouseEvent<HTMLElement>) => {
    if (!locked && event.button === 0 && isTauriRuntime()) {
      void getCurrentWindow()
        .startDragging()
        .catch(() => {
          // Swallow native drag errors outside desktop runtime.
        });
    }
  };

  const handlePanelMouseDown = (event: MouseEvent<HTMLElement>) => {
    event.stopPropagation();
    handleMouseDown(event);
  };

  const handleMouseUp = () => {
    if (locked) {
      return;
    }

    const resolvePosition = async (): Promise<{ x: number; y: number } | null> => {
      if (getWindowPosition) {
        return getWindowPosition();
      }
      if (isTauriRuntime()) {
        const pos = await getCurrentWindow().outerPosition();
        return { x: pos.x, y: pos.y };
      }
      if (onSavePosition !== saveOverlayPosition) {
        return { x: Math.round(window.screenX), y: Math.round(window.screenY) };
      }
      return null;
    };

    void resolvePosition()
      .then((pos) => {
        if (!pos) {
          return;
        }
        return onSavePosition(Math.round(pos.x), Math.round(pos.y));
      })
      .catch(() => {
        // Swallow drag-save errors cleanly outside Tauri or when window handle is unavailable.
      });
  };

  const pace = formatPaceDelta(snapshot?.pace_delta_secs);
  const statusMeta = getOverlayStatusMeta(snapshot?.status);
  const activeSlotLabel = snapshot ? `P${snapshot.active_slot}` : "P1";
  const rollingDps = snapshot ? `${formatNumber(snapshot.rolling_dps, 0)} DPS` : "0 DPS";
  const bossHpPct = snapshot?.boss_hp_pct ?? null;
  const bossHpLabel =
    bossHpPct !== null && Number.isFinite(bossHpPct) ? `${clampPct(bossHpPct).toFixed(1)}%` : "--";
  const rotationLabel = formatRotationSeconds(snapshot?.current_rotation_secs);
  const outroRemaining = snapshot?.outro_buff_remaining_secs ?? 0;
  const outroActive = Number.isFinite(outroRemaining) && outroRemaining > 0;
  const outroLabel = outroActive ? `${outroRemaining.toFixed(1)}s` : "--";
  const stageTimerLabel = formatMmSs(snapshot?.timer_remaining_secs, "--:--");
  const elapsedLabel = formatMmSs(snapshot?.elapsed_secs, "00:00");
  const whiwaScore =
    snapshot?.whiwa_score !== null &&
    snapshot?.whiwa_score !== undefined &&
    Number.isFinite(snapshot.whiwa_score)
      ? snapshot.whiwa_score
      : null;
  const concertoPct =
    snapshot?.concerto_pct !== null &&
    snapshot?.concerto_pct !== undefined &&
    Number.isFinite(snapshot.concerto_pct)
      ? Math.round(clampPct(snapshot.concerto_pct))
      : null;
  const concertoReady = concertoPct !== null && concertoPct >= 90;
  const inputCount = snapshot?.input_count ?? 0;
  const lastAction = snapshot?.last_action?.trim() ? snapshot.last_action.trim() : null;

  const hasVisibleGridMetrics =
    overlaySettings.show_pace ||
    overlaySettings.show_dps ||
    overlaySettings.show_boss_hp ||
    overlaySettings.show_rotation ||
    overlaySettings.show_outro;

  return (
    <main
      className={`overlay-hud ${locked ? "" : "overlay-hud--unlocked"}`}
      aria-label="WuWa Helper Overlay HUD"
      onMouseDown={handleMouseDown}
    >
      <section
        className={`overlay-panel ${overlaySettings.compact ? "overlay-card--compact" : ""}`}
        style={{ opacity: overlaySettings.opacity }}
        data-testid="overlay-panel"
        data-tauri-drag-region={locked ? undefined : ""}
        onMouseDown={handlePanelMouseDown}
        onMouseUp={handleMouseUp}
      >
        {!locked && (
          <div className="overlay-drag-banner" data-testid="overlay-drag-banner">
            Déplaçable — glisser puis F9 pour verrouiller
          </div>
        )}

        <header className="overlay-header">
          <span className="overlay-title">WuWa Helper HUD</span>
          <div className="overlay-status-group">
            {overlaySettings.show_active_slot && (
              <span className="overlay-slot-badge" data-testid="overlay-active-slot">
                {activeSlotLabel}
              </span>
            )}
            <span className={statusMeta.className} data-testid="overlay-status-pill">
              {statusMeta.label}
            </span>
          </div>
        </header>

        <div className="overlay-run-strip" data-testid="overlay-run-strip">
          <div className="overlay-run-chip">
            <span className="overlay-run-chip-label">Chrono</span>
            <strong className="overlay-run-chip-value" data-testid="overlay-timer">
              {stageTimerLabel}
            </strong>
          </div>
          <div className="overlay-run-chip">
            <span className="overlay-run-chip-label">Écoulé</span>
            <strong className="overlay-run-chip-value" data-testid="overlay-elapsed">
              {elapsedLabel}
            </strong>
          </div>
          {whiwaScore !== null && (
            <div className="overlay-run-chip overlay-run-chip--whiwa">
              <span className="overlay-run-chip-label">WhiWa</span>
              <strong className="overlay-run-chip-value" data-testid="overlay-whiwa-score">
                {formatNumber(whiwaScore, 0)} pts
              </strong>
            </div>
          )}
          {concertoPct !== null && (
            <div
              className={`overlay-run-chip overlay-run-chip--concerto ${concertoReady ? "overlay-run-chip--concerto-ready" : ""}`.trim()}
              title={concertoReady ? "Outro prêt !" : "Énergie Concerto"}
              data-testid="overlay-concerto-chip"
            >
              <span className="overlay-run-chip-label">Concerto</span>
              <strong className="overlay-run-chip-value" data-testid="overlay-concerto">
                {concertoPct}%{concertoReady ? " · Outro prêt !" : ""}
              </strong>
            </div>
          )}
          <div className="overlay-run-chip overlay-run-chip--inputs">
            <span className="overlay-run-chip-label">Inputs</span>
            <strong className="overlay-run-chip-value" data-testid="overlay-inputs">
              {lastAction ? (
                <>
                  {inputCount} · <span className="overlay-last-action">{lastAction}</span>
                </>
              ) : (
                `${inputCount} inputs`
              )}
            </strong>
          </div>
        </div>

        {hasVisibleGridMetrics && (
          <div className="overlay-metrics">
            {overlaySettings.show_pace && (
              <div className="overlay-metric-cell">
                <div className="overlay-metric-label">3★ Pace</div>
                <div
                  className={`overlay-metric-value overlay-pace-${pace.tone}`}
                  data-testid="overlay-pace"
                >
                  {pace.label}
                </div>
              </div>
            )}

            {overlaySettings.show_dps && (
              <div className="overlay-metric-cell">
                <div className="overlay-metric-label">Rolling DPS</div>
                <div className="overlay-metric-value" data-testid="overlay-dps">
                  {rollingDps}
                </div>
              </div>
            )}

            {overlaySettings.show_boss_hp && (
              <div className="overlay-metric-cell">
                <div className="overlay-metric-label">Boss HP</div>
                <div className="overlay-metric-value" data-testid="overlay-boss-hp">
                  {bossHpLabel}
                </div>
                <div className="overlay-hp-track" aria-hidden="true">
                  <div
                    className="overlay-hp-fill"
                    style={{ width: `${bossHpPct !== null ? clampPct(bossHpPct) : 0}%` }}
                  />
                </div>
              </div>
            )}

            {overlaySettings.show_rotation && (
              <div className="overlay-metric-cell">
                <div className="overlay-metric-label">Rotation</div>
                <div className="overlay-metric-value" data-testid="overlay-rotation">
                  {rotationLabel}
                </div>
              </div>
            )}

            {overlaySettings.show_outro && (
              <div className="overlay-metric-cell">
                <div className="overlay-metric-label">Outro Buff</div>
                <div
                  className={`overlay-metric-value ${outroActive ? "overlay-outro-active" : ""}`}
                  data-testid="overlay-outro"
                >
                  {outroLabel}
                </div>
              </div>
            )}
          </div>
        )}

        {scanToast && (
          <output
            className={`overlay-scan-toast overlay-scan-toast--${normalizeScanToastStatus(scanToast.status)}`}
            aria-live="polite"
            data-testid="overlay-scan-toast"
          >
            <span className="overlay-scan-toast-title">{scanToast.title}</span>
            <span className="overlay-scan-toast-detail">{scanToast.detail}</span>
          </output>
        )}
      </section>
    </main>
  );
}
