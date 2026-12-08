import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type MouseEvent, useEffect, useRef, useState } from "react";
import {
  type CaptureSettings,
  DEFAULT_HOTKEY_CONFIG,
  DEFAULT_OVERLAY_SETTINGS,
  type EchoScanToastPayload,
  type HotkeyConfig,
  type LiveOverlaySnapshot,
  OVERLAY_LOCK_CHANGED_EVENT,
  type OverlayHudMode,
  type OverlayLockChangedPayload,
  type OverlaySettings,
  type OverlayStateResponse,
  type RuntimeStatus,
  SCANNER_ECHO_TOAST_EVENT,
  SCANNER_STATUS_CHANGED_EVENT,
  SETTINGS_HOTKEYS_CHANGED_EVENT,
  SETTINGS_OVERLAY_CHANGED_EVENT,
  type ScannerStatusChangedPayload,
  TELEMETRY_OVERLAY_TICK_EVENT,
  getCaptureSettings,
  getOverlaySettings,
  getOverlayState,
  getRuntimeStatus,
  isTauriRuntime,
  parseIpcError,
  saveOverlayPosition,
  updateOverlaySettings,
} from "../../shared/ipc";
import { formatNumber } from "../../shared/wuwaHelpers";

const OVERLAY_TOAST_AUTO_DISMISS_MS = 4000;
const SCAN_AUTO_HOLD_MS = 15000;

interface LastScanSummary {
  title: string;
  detail: string;
  status: string;
}

type EffectiveOverlayHudMode = "toa" | "whiwa" | "scan";

const OVERLAY_HUD_MODE_BUTTONS: ReadonlyArray<{ id: OverlayHudMode; label: string }> = [
  { id: "auto", label: "Auto" },
  { id: "toa", label: "ToA" },
  { id: "whiwa", label: "WhiWa" },
  { id: "scan", label: "Scan" },
];

export interface OverlayHudProps {
  initialSnapshot?: LiveOverlaySnapshot | null;
  initialLocked?: boolean;
  initialOverlaySettings?: OverlaySettings;
  initialHotkeys?: HotkeyConfig;
  initialScanToast?: EchoScanToastPayload | null;
  initialWatchScanActive?: boolean;
  initialWatchScanKind?: string;
  onGetOverlayState?: () => Promise<OverlayStateResponse>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onUpdateOverlaySettings?: (settings: OverlaySettings) => Promise<OverlaySettings>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onSavePosition?: (x: number, y: number) => Promise<void>;
  getWindowPosition?: () => Promise<{ x: number; y: number }>;
}

function getEffectiveModeLabel(mode: EffectiveOverlayHudMode): string {
  switch (mode) {
    case "whiwa":
      return "WhiWa";
    case "scan":
      return "Scan";
    default:
      return "ToA";
  }
}

function getWhiwaLiveGrade(
  score: number,
  targetSScore?: number | null,
): { label: string; className: string } {
  const targetS =
    typeof targetSScore === "number" && Number.isFinite(targetSScore) && targetSScore > 0
      ? targetSScore
      : 2250;
  const targetSS = targetS + 500;
  const targetSSS = targetS + 1000;
  const targetA = targetS * 0.67;

  if (score >= targetSSS) {
    return { label: "SSS", className: "whiwa-grade--sss" };
  }
  if (score >= targetSS) {
    return { label: "SS", className: "whiwa-grade--ss" };
  }
  if (score >= targetS) {
    return { label: "S", className: "whiwa-grade--s" };
  }
  if (score >= targetA) {
    return { label: "A", className: "whiwa-grade--a" };
  }
  return { label: "En cours", className: "whiwa-grade--b" };
}

function isSavedScanToast(toast: EchoScanToastPayload | null): boolean {
  return toast !== null && (toast.saved_count > 0 || toast.status === "saved");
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
  initialHotkeys,
  initialScanToast = null,
  initialWatchScanActive = false,
  initialWatchScanKind = "idle",
  onGetOverlayState = getOverlayState,
  onGetOverlaySettings = getOverlaySettings,
  onUpdateOverlaySettings = updateOverlaySettings,
  onGetCaptureSettings = getCaptureSettings,
  onGetRuntimeStatus = getRuntimeStatus,
  onSavePosition = saveOverlayPosition,
  getWindowPosition,
}: OverlayHudProps) {
  const [snapshot, setSnapshot] = useState<LiveOverlaySnapshot | null>(initialSnapshot);
  const [locked, setLocked] = useState<boolean>(initialLocked ?? true);
  const [overlaySettings, setOverlaySettings] = useState<OverlaySettings>(
    initialOverlaySettings ?? DEFAULT_OVERLAY_SETTINGS,
  );
  const [hotkeys, setHotkeys] = useState<HotkeyConfig>(initialHotkeys ?? DEFAULT_HOTKEY_CONFIG);
  const [hudModeError, setHudModeError] = useState<string | null>(null);
  const [scanToast, setScanToast] = useState<EchoScanToastPayload | null>(initialScanToast);
  const [watchScanActive, setWatchScanActive] = useState<boolean>(initialWatchScanActive);
  const [watchScanKind, setWatchScanKind] = useState<string>(initialWatchScanKind);
  const [scanHoldActive, setScanHoldActive] = useState<boolean>(initialScanToast !== null);
  const [lastScanSummary, setLastScanSummary] = useState<LastScanSummary | null>(() =>
    initialScanToast
      ? {
          title: initialScanToast.title,
          detail: initialScanToast.detail,
          status: initialScanToast.status,
        }
      : null,
  );
  const [scanSessionCount, setScanSessionCount] = useState<number>(() =>
    isSavedScanToast(initialScanToast) ? Math.max(1, initialScanToast?.saved_count ?? 1) : 0,
  );
  const lastCountedToastRef = useRef<EchoScanToastPayload | null>(initialScanToast);
  const scanHoldTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    setSnapshot(initialSnapshot);
  }, [initialSnapshot]);

  useEffect(() => {
    setWatchScanActive(initialWatchScanActive);
  }, [initialWatchScanActive]);

  useEffect(() => {
    setWatchScanKind(initialWatchScanKind);
  }, [initialWatchScanKind]);

  useEffect(() => {
    if (initialScanToast !== null) {
      setScanToast(initialScanToast);
    }
  }, [initialScanToast]);

  useEffect(() => {
    if (scanToast && scanToast !== lastCountedToastRef.current) {
      lastCountedToastRef.current = scanToast;
      if (isSavedScanToast(scanToast)) {
        setScanSessionCount((prev) => prev + Math.max(1, scanToast.saved_count));
      }
    }
  }, [scanToast]);

  useEffect(() => {
    if (!scanToast) {
      return;
    }
    setScanHoldActive(true);
    setLastScanSummary({
      title: scanToast.title,
      detail: scanToast.detail,
      status: scanToast.status,
    });
    if (scanHoldTimerRef.current !== null) {
      clearTimeout(scanHoldTimerRef.current);
    }
    scanHoldTimerRef.current = setTimeout(() => {
      scanHoldTimerRef.current = null;
      setScanHoldActive(false);
    }, SCAN_AUTO_HOLD_MS);

    const timer = setTimeout(() => {
      setScanToast(null);
    }, OVERLAY_TOAST_AUTO_DISMISS_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [scanToast]);

  useEffect(() => {
    return () => {
      if (scanHoldTimerRef.current !== null) {
        clearTimeout(scanHoldTimerRef.current);
        scanHoldTimerRef.current = null;
      }
    };
  }, []);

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
    if (initialHotkeys !== undefined) {
      setHotkeys(initialHotkeys);
    }
  }, [initialHotkeys]);

  useEffect(() => {
    if (initialHotkeys !== undefined) {
      return;
    }
    if (!isTauriRuntime() && onGetCaptureSettings === getCaptureSettings) {
      return;
    }

    let cancelled = false;
    onGetCaptureSettings()
      .then((loaded) => {
        if (!cancelled && loaded?.hotkeys) {
          setHotkeys(loaded.hotkeys);
        }
      })
      .catch(() => {
        // Keep default hotkeys if query fails.
      });

    return () => {
      cancelled = true;
    };
  }, [initialHotkeys, onGetCaptureSettings]);

  useEffect(() => {
    if (!isTauriRuntime() && onGetRuntimeStatus === getRuntimeStatus) {
      return;
    }

    let cancelled = false;
    onGetRuntimeStatus()
      .then((status) => {
        if (cancelled) {
          return;
        }
        if (initialSnapshot === null && status.latest_overlay_snapshot) {
          setSnapshot(status.latest_overlay_snapshot);
        }
        if (!initialWatchScanActive && status.active_watch_scanner) {
          setWatchScanActive(true);
          setWatchScanKind(status.active_watch_scanner);
        }
      })
      .catch(() => {
        // Ignore runtime status hydration failures cleanly.
      });

    return () => {
      cancelled = true;
    };
  }, [initialSnapshot, initialWatchScanActive, onGetRuntimeStatus]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenTick: (() => void) | null = null;
    let unlistenLock: (() => void) | null = null;
    let unlistenSettings: (() => void) | null = null;
    let unlistenHotkeys: (() => void) | null = null;
    let unlistenScanToast: (() => void) | null = null;
    let unlistenScannerStatus: (() => void) | null = null;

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

    void listen<ScannerStatusChangedPayload>(SCANNER_STATUS_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setWatchScanActive(Boolean(event.payload.active));
        setWatchScanKind(event.payload.kind ?? "idle");
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenScannerStatus = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    void listen<HotkeyConfig>(SETTINGS_HOTKEYS_CHANGED_EVENT, (event) => {
      if (!cancelled && event.payload) {
        setHotkeys(event.payload);
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenHotkeys = unlisten;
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
      unlistenHotkeys?.();
      unlistenScanToast?.();
      unlistenScannerStatus?.();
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

  const handleSelectHudMode = (nextMode: OverlayHudMode) => {
    const previousSettings = overlaySettings;
    const nextSettings: OverlaySettings = {
      ...overlaySettings,
      hud_mode: nextMode,
    };
    setHudModeError(null);
    setOverlaySettings(nextSettings);
    void onUpdateOverlaySettings(nextSettings)
      .then((saved) => {
        if (saved) {
          setOverlaySettings(saved);
        }
      })
      .catch((err) => {
        setOverlaySettings(previousSettings);
        const parsed = parseIpcError(err);
        setHudModeError(`Impossible de changer le mode HUD : ${parsed.message}`);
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

  const configuredHudMode: OverlayHudMode = overlaySettings.hud_mode ?? "auto";
  const isCombatActive =
    snapshot !== null && snapshot.status !== "WAITING" && snapshot.status !== "IDLE";
  const effectiveHudMode: EffectiveOverlayHudMode = (() => {
    if (configuredHudMode !== "auto") {
      return configuredHudMode;
    }
    if (!isCombatActive && (watchScanActive || scanToast !== null || scanHoldActive)) {
      return "scan";
    }
    if (snapshot?.mode === "WhiWa" || (whiwaScore !== null && bossHpPct === null)) {
      return "whiwa";
    }
    return "toa";
  })();

  const whiwaScoreValue = whiwaScore ?? 0;
  const whiwaGrade = getWhiwaLiveGrade(whiwaScoreValue, snapshot?.whiwa_target_s_score);
  const whiwaPtsPerMin =
    snapshot && Number.isFinite(snapshot.elapsed_secs) && snapshot.elapsed_secs >= 5
      ? Math.round((whiwaScoreValue / snapshot.elapsed_secs) * 60)
      : null;

  const hasVisibleGridMetrics =
    overlaySettings.show_pace ||
    overlaySettings.show_dps ||
    overlaySettings.show_boss_hp ||
    overlaySettings.show_rotation ||
    overlaySettings.show_outro;

  const overlayScale = Math.max(
    0.75,
    Math.min(
      1.35,
      typeof overlaySettings.scale === "number" && Number.isFinite(overlaySettings.scale)
        ? overlaySettings.scale
        : 1,
    ),
  );
  const lockHotkeyLabel = hotkeys.toggle_overlay_lock?.trim() || "F9";
  const scanHotkeyLabel = hotkeys.scan_echo?.trim() || "F10";
  const isMinimal = overlaySettings.minimal === true;
  const hasBossHp = bossHpPct !== null && Number.isFinite(bossHpPct);
  const minimalBossHpPct = hasBossHp ? Math.round(clampPct(bossHpPct)) : null;
  const minimalScanLabel = scanToast?.title ?? lastScanSummary?.title ?? `${scanHotkeyLabel} prêt`;

  const renderScanToast = () =>
    scanToast ? (
      <output
        className={`overlay-scan-toast overlay-scan-toast--${normalizeScanToastStatus(scanToast.status)}`}
        aria-live="polite"
        data-testid="overlay-scan-toast"
      >
        <span className="overlay-scan-toast-title">{scanToast.title}</span>
        <span className="overlay-scan-toast-detail">{scanToast.detail}</span>
      </output>
    ) : null;

  const renderMinimalBar = () => {
    if (effectiveHudMode === "scan") {
      return (
        <div className="overlay-minimal-bar" data-testid="overlay-minimal-bar">
          <span className="overlay-minimal-item overlay-minimal-item--scan">Scan</span>
          <span className="overlay-minimal-sep" aria-hidden="true">
            ·
          </span>
          <span className="overlay-minimal-item">{minimalScanLabel}</span>
        </div>
      );
    }

    if (effectiveHudMode === "whiwa") {
      return (
        <div className="overlay-minimal-bar" data-testid="overlay-minimal-bar">
          <span className="overlay-minimal-slot">[{activeSlotLabel}]</span>
          <span className="overlay-minimal-sep" aria-hidden="true">
            ·
          </span>
          <span className="overlay-minimal-item">{stageTimerLabel}</span>
          <span className="overlay-minimal-sep" aria-hidden="true">
            ·
          </span>
          <span className="overlay-minimal-item overlay-minimal-item--whiwa">
            {formatNumber(whiwaScore ?? 0, 0)} pts
          </span>
          {concertoPct !== null && (
            <>
              <span className="overlay-minimal-sep" aria-hidden="true">
                ·
              </span>
              <span
                className={`overlay-minimal-item ${concertoReady ? "overlay-minimal-item--concerto-ready" : ""}`.trim()}
              >
                Concerto {concertoPct}%
              </span>
            </>
          )}
        </div>
      );
    }

    return (
      <div className="overlay-minimal-bar" data-testid="overlay-minimal-bar">
        <span className="overlay-minimal-slot">[{activeSlotLabel}]</span>
        <span className="overlay-minimal-sep" aria-hidden="true">
          ·
        </span>
        <span className="overlay-minimal-item">{stageTimerLabel}</span>
        {minimalBossHpPct !== null && (
          <>
            <span className="overlay-minimal-sep" aria-hidden="true">
              ·
            </span>
            <span className="overlay-minimal-item">Boss {minimalBossHpPct}%</span>
          </>
        )}
        {concertoPct !== null && (
          <>
            <span className="overlay-minimal-sep" aria-hidden="true">
              ·
            </span>
            <span
              className={`overlay-minimal-item ${concertoReady ? "overlay-minimal-item--concerto-ready" : ""}`.trim()}
            >
              Concerto {concertoPct}%{concertoReady ? " Outro!" : ""}
            </span>
          </>
        )}
        <span className="overlay-minimal-sep" aria-hidden="true">
          ·
        </span>
        <span className="overlay-minimal-item">Rot {rotationLabel}</span>
      </div>
    );
  };

  return (
    <main
      className={`overlay-hud ${locked ? "" : "overlay-hud--unlocked"}`}
      aria-label="WuWa Helper Overlay HUD"
      onMouseDown={handleMouseDown}
    >
      <section
        className={`overlay-panel ${overlaySettings.compact ? "overlay-card--compact" : ""} ${isMinimal ? "overlay-panel--minimal" : ""}`.trim()}
        style={{
          opacity: overlaySettings.opacity,
          transform: overlayScale !== 1 ? `scale(${overlayScale})` : undefined,
          transformOrigin: "top left",
        }}
        data-testid="overlay-panel"
        data-tauri-drag-region={locked ? undefined : ""}
        onMouseDown={handlePanelMouseDown}
        onMouseUp={handleMouseUp}
      >
        {!locked && (
          <>
            <div className="overlay-drag-banner" data-testid="overlay-drag-banner">
              Déplaçable — glisser puis {lockHotkeyLabel} pour verrouiller
            </div>
            <div
              className="overlay-mode-switcher"
              role="toolbar"
              aria-label="Mode du HUD Overlay"
              data-testid="overlay-mode-switcher"
              onMouseDown={(e) => e.stopPropagation()}
              onMouseUp={(e) => e.stopPropagation()}
            >
              {OVERLAY_HUD_MODE_BUTTONS.map((btn) => {
                const isActive = configuredHudMode === btn.id;
                return (
                  <button
                    key={btn.id}
                    type="button"
                    className={`overlay-mode-switcher-btn ${isActive ? "overlay-mode-switcher-btn--active" : ""}`.trim()}
                    aria-pressed={isActive}
                    onMouseDown={(e) => e.stopPropagation()}
                    onMouseUp={(e) => e.stopPropagation()}
                    onClick={() => handleSelectHudMode(btn.id)}
                  >
                    {btn.label}
                  </button>
                );
              })}
            </div>
            {hudModeError && (
              <div className="error-banner" role="alert" data-testid="overlay-mode-error">
                <span>{hudModeError}</span>
              </div>
            )}
          </>
        )}

        {isMinimal ? (
          renderMinimalBar()
        ) : (
          <>
            <header className="overlay-header">
              <div className="overlay-title-group">
                <span className="overlay-title">WuWa Helper HUD</span>
                <span
                  className={`overlay-mode-badge overlay-mode-badge--${effectiveHudMode}`}
                  data-testid="overlay-hud-mode-badge"
                >
                  {getEffectiveModeLabel(effectiveHudMode)}
                </span>
              </div>
              <div className="overlay-status-group">
                {effectiveHudMode !== "scan" && overlaySettings.show_active_slot && (
                  <span className="overlay-slot-badge" data-testid="overlay-active-slot">
                    {activeSlotLabel}
                  </span>
                )}
                <span className={statusMeta.className} data-testid="overlay-status-pill">
                  {statusMeta.label}
                </span>
              </div>
            </header>

            {effectiveHudMode === "toa" && (
              <>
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

                {renderScanToast()}
              </>
            )}

            {effectiveHudMode === "whiwa" && (
              <>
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

                <div className="overlay-whiwa-grid" data-testid="overlay-whiwa-grid">
                  <div className="overlay-whiwa-score-card">
                    <div className="overlay-whiwa-score-header">
                      <span className="overlay-metric-label">Score WhiWa</span>
                      <span
                        className={`overlay-whiwa-grade ${whiwaGrade.className}`}
                        data-testid="overlay-whiwa-grade"
                      >
                        {whiwaGrade.label}
                      </span>
                    </div>
                    <div className="overlay-whiwa-score-meta">
                      <strong
                        className="overlay-whiwa-score-value"
                        data-testid="overlay-whiwa-score"
                      >
                        {formatNumber(whiwaScoreValue, 0)} pts
                      </strong>
                      {whiwaPtsPerMin !== null && (
                        <span className="overlay-whiwa-cadence" data-testid="overlay-whiwa-cadence">
                          {formatNumber(whiwaPtsPerMin, 0)} pts/min
                        </span>
                      )}
                    </div>
                  </div>

                  {(overlaySettings.show_rotation || overlaySettings.show_outro) && (
                    <div className="overlay-whiwa-side-metrics">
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
                </div>

                {renderScanToast()}
              </>
            )}

            {effectiveHudMode === "scan" && (
              <div className="overlay-scan-panel" data-testid="overlay-scan-panel">
                <div className="overlay-scan-panel-header">
                  <span className="badge-zero-touch">Mode Scan 0-Touch</span>
                  <span className="overlay-scan-counter" data-testid="overlay-scan-counter">
                    {scanSessionCount} scanné(s)
                  </span>
                </div>
                <div className="overlay-scan-hint" data-testid="overlay-scan-hint">
                  {watchScanActive
                    ? `Watch & Scan actif (${watchScanKind === "roster" ? "Persos & Armes" : "Échos"}) · ${scanHotkeyLabel} disponible`
                    : `${scanHotkeyLabel} : Scan universel (Écho / Perso / Arme / S0–S6)`}
                </div>
                {scanToast ? (
                  renderScanToast()
                ) : lastScanSummary ? (
                  <div className="overlay-scan-waiting" data-testid="overlay-scan-last-summary">
                    Dernier scan : {lastScanSummary.title} — {lastScanSummary.detail}
                  </div>
                ) : (
                  <div className="overlay-scan-waiting" data-testid="overlay-scan-waiting">
                    Prêt — ouvrez un Écho, Perso, Arme ou Chaîne de résonance en jeu, puis appuyez
                    sur {scanHotkeyLabel}.
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </section>
    </main>
  );
}
