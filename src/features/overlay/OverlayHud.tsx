import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import {
  DEFAULT_OVERLAY_SETTINGS,
  type LiveOverlaySnapshot,
  OVERLAY_LOCK_CHANGED_EVENT,
  type OverlayLockChangedPayload,
  type OverlaySettings,
  type OverlayStateResponse,
  SETTINGS_OVERLAY_CHANGED_EVENT,
  TELEMETRY_OVERLAY_TICK_EVENT,
  getOverlaySettings,
  getOverlayState,
  isTauriRuntime,
  saveOverlayPosition,
} from "../../shared/ipc";
import { formatNumber } from "../../shared/wuwaHelpers";

export interface OverlayHudProps {
  initialSnapshot?: LiveOverlaySnapshot | null;
  initialLocked?: boolean;
  initialOverlaySettings?: OverlaySettings;
  onGetOverlayState?: () => Promise<OverlayStateResponse>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onSavePosition?: (x: number, y: number) => Promise<void>;
  getWindowPosition?: () => Promise<{ x: number; y: number }>;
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

  useEffect(() => {
    setSnapshot(initialSnapshot);
  }, [initialSnapshot]);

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

    return () => {
      cancelled = true;
      unlistenTick?.();
      unlistenLock?.();
      unlistenSettings?.();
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
    >
      <section
        className={`overlay-panel ${overlaySettings.compact ? "overlay-card--compact" : ""}`}
        style={{ opacity: overlaySettings.opacity }}
        data-testid="overlay-panel"
        data-tauri-drag-region={locked ? undefined : ""}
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
      </section>
    </main>
  );
}
