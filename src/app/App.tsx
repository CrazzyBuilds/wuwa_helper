import { useEffect, useState } from "react";
import { DamagePreview } from "../features/optimizer/DamagePreview";
import { OverlayHud } from "../features/overlay/OverlayHud";
import {
  type DamageResult,
  type DirectHitInput,
  type IpcError,
  computeDirectDamage,
  parseIpcError,
  toggleOverlayWindow,
} from "../shared/ipc";

export interface AppProps {
  onComputeDirectDamage?: (input: DirectHitInput) => Promise<DamageResult>;
  onToggleOverlay?: () => Promise<boolean>;
}

export function App({
  onComputeDirectDamage = computeDirectDamage,
  onToggleOverlay = toggleOverlayWindow,
}: AppProps) {
  const [hash, setHash] = useState<string>(() => window.location.hash);
  const [overlayVisible, setOverlayVisible] = useState(false);
  const [overlayError, setOverlayError] = useState<IpcError | null>(null);
  const [isTogglingOverlay, setIsTogglingOverlay] = useState(false);

  useEffect(() => {
    const handleHashChange = () => {
      setHash(window.location.hash);
    };
    window.addEventListener("hashchange", handleHashChange);
    return () => {
      window.removeEventListener("hashchange", handleHashChange);
    };
  }, []);

  if (hash === "#/overlay") {
    return <OverlayHud />;
  }

  const handleToggleOverlay = async () => {
    setIsTogglingOverlay(true);
    setOverlayError(null);
    try {
      const nextVisible = await onToggleOverlay();
      setOverlayVisible(nextVisible);
    } catch (err) {
      setOverlayError(parseIpcError(err));
    } finally {
      setIsTogglingOverlay(false);
    }
  };

  return (
    <div className="dashboard-shell">
      <header className="dashboard-header">
        <div>
          <div className="dashboard-title-group">
            <h1 className="dashboard-title">WuWa Helper</h1>
            <span className="badge-zero-touch">0-Touch Compliant</span>
          </div>
          <p className="dashboard-subtitle">
            Local-first Wuthering Waves damage engine, Echo optimizer &amp; passive HUD shell.
          </p>
        </div>

        <div className="dashboard-actions">
          <button
            type="button"
            className="btn"
            onClick={handleToggleOverlay}
            disabled={isTogglingOverlay}
          >
            {overlayVisible ? "Hide Overlay" : "Show Overlay"}
          </button>
        </div>
      </header>

      {overlayError && (
        <div className="error-banner" role="alert">
          <span className="error-code">{overlayError.code}</span>
          <span>{overlayError.message}</span>
        </div>
      )}

      <main>
        <DamagePreview onCompute={onComputeDirectDamage} />
      </main>
    </div>
  );
}
