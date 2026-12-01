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

  const handleDismiss = () => {
    writeQuickStartDismissed();
    setDismissed(true);
  };

  return (
    <section
      className="quickstart-banner"
      aria-label="Démarrage rapide"
      data-testid="quickstart-banner"
    >
      <div className="quickstart-header">
        <div className="quickstart-title-group">
          <h2 className="quickstart-title">Démarrage rapide</h2>
          <span className="quickstart-progress-pill" data-testid="quickstart-progress-pill">
            {completedCount} / 3 étapes
          </span>
        </div>

        <div className="quickstart-controls">
          <button
            type="button"
            className="btn btn-sm"
            aria-expanded={!collapsed}
            data-testid="toggle-quickstart-btn"
            onClick={() => setCollapsed((prev) => !prev)}
          >
            {collapsed ? "Afficher" : "Réduire"}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            data-testid="dismiss-quickstart-btn"
            onClick={handleDismiss}
          >
            Masquer définitivement
          </button>
        </div>
      </div>

      {!collapsed && (
        <div className="quickstart-grid" data-testid="quickstart-steps">
          <button
            type="button"
            className={`quickstart-step ${step1Done ? "quickstart-step--done" : ""}`}
            data-testid="quickstart-step-echoes"
            onClick={onOpenEchoScan}
          >
            <div className="quickstart-step-top">
              <span
                className={`quickstart-step-badge ${step1Done ? "quickstart-step-badge--done" : ""}`}
              >
                {step1Done ? "✓ Terminé" : "1"}
              </span>
              <span className="quickstart-step-arrow" aria-hidden="true">
                →
              </span>
            </div>
            <span className="quickstart-step-title">1. Scanner mes Échos</span>
            <span className="quickstart-step-desc">
              {step1Done
                ? `✓ ${echoCount} échos enregistrés`
                : `${echoCount} / 5 échos — ${hotkeys.scan_echo} ou Watch & Scan`}
            </span>
          </button>

          <button
            type="button"
            className={`quickstart-step ${step2Done ? "quickstart-step--done" : ""}`}
            data-testid="quickstart-step-builds"
            onClick={onOpenTeams}
          >
            <div className="quickstart-step-top">
              <span
                className={`quickstart-step-badge ${step2Done ? "quickstart-step-badge--done" : ""}`}
              >
                {step2Done ? "✓ Terminé" : "2"}
              </span>
              <span className="quickstart-step-arrow" aria-hidden="true">
                →
              </span>
            </div>
            <span className="quickstart-step-title">2. Scanner mes Persos &amp; Armes</span>
            <span className="quickstart-step-desc">
              {step2Done
                ? `✓ ${buildsCount} ${buildsCount === 1 ? "build enregistré" : "builds enregistrés"}`
                : "Watch & Scan passif ou import JSON"}
            </span>
          </button>

          <button
            type="button"
            className={`quickstart-step ${step3Done ? "quickstart-step--done" : ""}`}
            data-testid="quickstart-step-runs"
            onClick={onOpenTelemetry}
          >
            <div className="quickstart-step-top">
              <span
                className={`quickstart-step-badge ${step3Done ? "quickstart-step-badge--done" : ""}`}
              >
                {step3Done ? "✓ Terminé" : "3"}
              </span>
              <span className="quickstart-step-arrow" aria-hidden="true">
                →
              </span>
            </div>
            <span className="quickstart-step-title">3. Lancer mon 1er Run ToA / WhiWa</span>
            <span className="quickstart-step-desc">
              {step3Done
                ? `✓ ${runsCount} ${runsCount === 1 ? "run analysé" : "runs analysés"}`
                : `Auto-Run 0-Touch + Overlay ${hotkeys.toggle_overlay}/${hotkeys.toggle_overlay_lock}`}
            </span>
          </button>
        </div>
      )}
    </section>
  );
}
