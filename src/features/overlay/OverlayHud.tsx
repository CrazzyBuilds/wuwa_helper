export function OverlayHud() {
  return (
    <main className="overlay-hud" aria-label="WuWa Helper Overlay HUD">
      <section className="overlay-panel">
        <header className="overlay-header">
          <span className="overlay-title">WuWa Helper HUD</span>
          <span className="badge-zero-touch">0-Touch</span>
        </header>

        <div className="overlay-metrics">
          <div>
            <div className="overlay-metric-label">3★ Pace</div>
            <div className="overlay-metric-value" data-testid="overlay-pace">
              --
            </div>
          </div>
          <div>
            <div className="overlay-metric-label">Rolling DPS</div>
            <div className="overlay-metric-value" data-testid="overlay-dps">
              0 DPS
            </div>
          </div>
          <div>
            <div className="overlay-metric-label">Rotation</div>
            <div className="overlay-metric-value" data-testid="overlay-rotation">
              00:00.0
            </div>
          </div>
        </div>
      </section>
    </main>
  );
}
