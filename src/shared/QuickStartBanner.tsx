import { useState } from "react";
import { DEFAULT_HOTKEY_CONFIG, type HotkeyConfig } from "./ipc";

export const QUICKSTART_DISMISSED_STORAGE_KEY = "wuwa_helper_quickstart_dismissed";

export function readQuickStartDismissed(): boolean {
  try {
    return window.localStorage.getItem(QUICKSTART_DISMISSED_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

export function writeQuickStartDismissed(): void {
  try {
    window.localStorage.setItem(QUICKSTART_DISMISSED_STORAGE_KEY, "1");
  } catch {
    // Ignore restricted storage environments (e.g., private browsing / jsdom).
  }
}

export interface QuickStartBannerProps {
  echoCount: number;
  buildsCount: number;
  runsCount: number;
  hotkeys?: HotkeyConfig;
  onOpenEchoScan: () => void;
  onOpenTeams: () => void;
  onOpenTelemetry: () => void;
}

export function QuickStartBanner({
  echoCount,
  buildsCount,
  runsCount,
  hotkeys = DEFAULT_HOTKEY_CONFIG,
  onOpenEchoScan,
  onOpenTeams,
  onOpenTelemetry,
}: QuickStartBannerProps) {
  const [dismissed, setDismissed] = useState<boolean>(() => readQuickStartDismissed());
  const [collapsed, setCollapsed] = useState(false);

  const step1Done = echoCount >= 5;
  const step2Done = buildsCount >= 1;
  const step3Done = runsCount >= 1;
  const allComplete = step1Done && step2Done && step3Done;

  if (dismissed || allComplete) {
    return null;
  }

  const completedCount = Number(step1Done) + Number(step2Done) + Number(step3Done);

  const nextAction = !step1Done
    ? { label: `Scanner Échos (${hotkeys.scan_echo}) →`, onClick: onOpenEchoScan }
    : !step2Done
      ? { label: "Configurer mes Persos →", onClick: onOpenTeams }
      : { label: "Lancer un Run →", onClick: onOpenTelemetry };

  const handleDismiss = () => {
    writeQuickStartDismissed();
    setDismissed(true);
  };

  return (
    <section
      className="quickstart-banner quickstart-banner--compact"
      aria-label="Démarrage rapide"
      data-testid="quickstart-banner"
    >
      <div className="quickstart-bar">
        <div className="quickstart-bar-left">
          <span className="quickstart-progress-pill" data-testid="quickstart-progress-pill">
            {completedCount}/3
          </span>

          {!collapsed && (
            <div className="quickstart-steps-row" data-testid="quickstart-steps">
              <button
                type="button"
                className={`quickstart-pill ${step1Done ? "quickstart-pill--done" : ""}`}
                data-testid="quickstart-step-echoes"
                title={
                  step1Done
                    ? `${echoCount} échos enregistrés`
                    : `${echoCount}/5 échos — ${hotkeys.scan_echo} ou Watch & Scan`
                }
                onClick={onOpenEchoScan}
              >
                <span
                  className={`quickstart-pill-badge ${step1Done ? "quickstart-pill-badge--done" : ""}`}
                >
                  {step1Done ? "✓" : "1"}
                </span>
                <span>1. Box &amp; Échos</span>
                <span className="quickstart-pill-meta">
                  {step1Done ? `${echoCount}` : `${echoCount}/5`}
                </span>
              </button>

              <span className="quickstart-sep" aria-hidden="true">
                →
              </span>

              <button
                type="button"
                className={`quickstart-pill ${step2Done ? "quickstart-pill--done" : ""}`}
                data-testid="quickstart-step-builds"
                title={
                  step2Done
                    ? `${buildsCount} build(s) enregistré(s)`
                    : "Watch & Scan passif ou import vidéo"
                }
                onClick={onOpenTeams}
              >
                <span
                  className={`quickstart-pill-badge ${step2Done ? "quickstart-pill-badge--done" : ""}`}
                >
                  {step2Done ? "✓" : "2"}
                </span>
                <span>2. Persos &amp; Équipes</span>
                {step2Done && <span className="quickstart-pill-meta">{buildsCount}</span>}
              </button>

              <span className="quickstart-sep" aria-hidden="true">
                →
              </span>

              <button
                type="button"
                className={`quickstart-pill ${step3Done ? "quickstart-pill--done" : ""}`}
                data-testid="quickstart-step-runs"
                title={
                  step3Done
                    ? `${runsCount} run(s) analysé(s)`
                    : `Auto-Run 0-Touch + Overlay ${hotkeys.toggle_overlay}/${hotkeys.toggle_overlay_lock}`
                }
                onClick={onOpenTelemetry}
              >
                <span
                  className={`quickstart-pill-badge ${step3Done ? "quickstart-pill-badge--done" : ""}`}
                >
                  {step3Done ? "✓" : "3"}
                </span>
                <span>3. Runs Combat</span>
                {step3Done && <span className="quickstart-pill-meta">{runsCount}</span>}
              </button>
            </div>
          )}

          {collapsed && <span className="quickstart-collapsed-label">Guide de démarrage</span>}
        </div>

        <div className="quickstart-controls">
          {!collapsed && (
            <button
              type="button"
              className="btn btn-sm btn-gold"
              data-testid="quickstart-next-cta"
              onClick={nextAction.onClick}
            >
              {nextAction.label}
            </button>
          )}
          <button
            type="button"
            className="btn btn-sm btn-ghost"
            aria-expanded={!collapsed}
            data-testid="toggle-quickstart-btn"
            onClick={() => setCollapsed((prev) => !prev)}
          >
            {collapsed ? "Afficher" : "Réduire"}
          </button>
          <button
            type="button"
            className="btn btn-sm btn-ghost"
            data-testid="dismiss-quickstart-btn"
            onClick={handleDismiss}
          >
            Masquer
          </button>
        </div>
      </div>
    </section>
  );
}
