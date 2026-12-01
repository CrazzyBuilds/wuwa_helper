import { useCallback, useEffect, useRef, useState } from "react";
import type { EchoScanToastPayload } from "./ipc";

export type DashboardToastTone = "success" | "info" | "warning" | "error";

export interface DashboardToastInput {
  tone: DashboardToastTone;
  title: string;
  detail?: string;
  testId?: string;
  extraClassName?: string;
  dismissLabel?: string;
  durationMs?: number;
}

export interface DashboardToastItem extends DashboardToastInput {
  id: string;
}

export type NotifyToastFn = (toast: {
  tone: DashboardToastTone;
  title: string;
  detail?: string;
}) => void;

const DEFAULT_TOAST_DURATION_MS = 4000;
const MAX_VISIBLE_TOASTS = 5;

export function buildScanToastInput(payload: EchoScanToastPayload): DashboardToastInput {
  const status =
    payload.status === "saved" ||
    payload.status === "partial" ||
    payload.status === "duplicate" ||
    payload.status === "error"
      ? payload.status
      : "duplicate";

  const tone: DashboardToastTone =
    status === "saved"
      ? "success"
      : status === "partial"
        ? "warning"
        : status === "error"
          ? "error"
          : "info";

  return {
    tone,
    title: payload.title,
    detail: payload.detail,
    testId: "dashboard-scan-toast",
    extraClassName: `dashboard-scan-toast--${status}`,
    dismissLabel: "Fermer la notification de scan",
    durationMs: DEFAULT_TOAST_DURATION_MS,
  };
}

export function useDashboardToasts(initialScanToast: EchoScanToastPayload | null = null) {
  const nextIdRef = useRef(1);
  const timersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  const [toasts, setToasts] = useState<DashboardToastItem[]>(() => {
    if (!initialScanToast) {
      return [];
    }
    const id = `toast-${nextIdRef.current}`;
    nextIdRef.current += 1;
    return [{ ...buildScanToastInput(initialScanToast), id }];
  });

  const clearTimer = useCallback((id: string) => {
    const existing = timersRef.current.get(id);
    if (existing !== undefined) {
      clearTimeout(existing);
      timersRef.current.delete(id);
    }
  }, []);

  const dismissToast = useCallback(
    (id: string) => {
      clearTimer(id);
      setToasts((prev) => prev.filter((item) => item.id !== id));
    },
    [clearTimer],
  );

  const scheduleDismiss = useCallback(
    (id: string, durationMs: number) => {
      clearTimer(id);
      if (durationMs <= 0) {
        return;
      }
      const timer = setTimeout(() => {
        timersRef.current.delete(id);
        setToasts((prev) => prev.filter((item) => item.id !== id));
      }, durationMs);
      timersRef.current.set(id, timer);
    },
    [clearTimer],
  );

  const pushToast = useCallback(
    (input: DashboardToastInput) => {
      const id = `toast-${nextIdRef.current}`;
      nextIdRef.current += 1;
      const durationMs = input.durationMs ?? DEFAULT_TOAST_DURATION_MS;
      const item: DashboardToastItem = { ...input, id, durationMs };

      setToasts((prev) => {
        // Keep at most one toast with the same explicit testId (e.g. dashboard-scan-toast).
        const filtered = input.testId
          ? prev.filter((existing) => {
              if (existing.testId === input.testId) {
                clearTimer(existing.id);
                return false;
              }
              return true;
            })
          : prev;
        const next = [...filtered, item];
        if (next.length > MAX_VISIBLE_TOASTS) {
          const evicted = next.slice(0, next.length - MAX_VISIBLE_TOASTS);
          for (const old of evicted) {
            clearTimer(old.id);
          }
          return next.slice(next.length - MAX_VISIBLE_TOASTS);
        }
        return next;
      });

      scheduleDismiss(id, durationMs);
    },
    [clearTimer, scheduleDismiss],
  );

  const pushScanToast = useCallback(
    (payload: EchoScanToastPayload) => {
      pushToast(buildScanToastInput(payload));
    },
    [pushToast],
  );

  // Schedule auto-dismiss for any initialScanToast seeded on first render.
  const initialTimerScheduledRef = useRef(false);
  useEffect(() => {
    if (initialTimerScheduledRef.current) {
      return;
    }
    initialTimerScheduledRef.current = true;
    for (const item of toasts) {
      scheduleDismiss(item.id, item.durationMs ?? DEFAULT_TOAST_DURATION_MS);
    }
  }, [scheduleDismiss, toasts]);

  // Clear all pending timers on unmount.
  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      for (const timer of timers.values()) {
        clearTimeout(timer);
      }
      timers.clear();
    };
  }, []);

  return {
    toasts,
    pushToast,
    pushScanToast,
    dismissToast,
  };
}

export interface DashboardToastStackProps {
  toasts: ReadonlyArray<DashboardToastItem>;
  onDismiss: (id: string) => void;
}

export function DashboardToastStack({ toasts, onDismiss }: DashboardToastStackProps) {
  return (
    <div
      className="dashboard-toast-stack"
      aria-live="polite"
      aria-atomic="false"
      data-testid="dashboard-toast-stack"
    >
      {toasts.map((toast) => (
        <output
          key={toast.id}
          className={`dashboard-toast dashboard-toast--${toast.tone}${toast.extraClassName ? ` ${toast.extraClassName}` : ""}`}
          data-testid={toast.testId ?? `dashboard-toast-${toast.id}`}
        >
          <span className="dashboard-toast-dot" aria-hidden="true" />
          <div className="dashboard-toast-body">
            <strong className="dashboard-toast-title">{toast.title}</strong>
            {toast.detail && <span className="dashboard-toast-detail">{toast.detail}</span>}
          </div>
          <button
            type="button"
            className="dashboard-toast-close"
            aria-label={toast.dismissLabel ?? "Fermer la notification"}
            onClick={() => onDismiss(toast.id)}
          >
            ×
          </button>
        </output>
      ))}
    </div>
  );
}
