import { Suspense, lazy, useEffect, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import type {
  CompareWeaponsRequest,
  DamageResult,
  DirectHitInput,
  DpsOptimizeEchoesRequest,
  DpsOptimizeEchoesResult,
  Echo,
  EstimateRefarmRequest,
  OptimizeEchoesRequest,
  OptimizeEchoesResponse,
  RefarmSlotEstimate,
  RotationSummary,
  StaticCatalogResponse,
  TeamRotationInput,
  WeaponComparisonResult,
} from "../../shared/ipc";
import { EchoOptimizerPage } from "./EchoOptimizerPage";

const WeaponComparatorPage = lazy(() =>
  import("./WeaponComparatorPage").then((module) => ({
    default: module.WeaponComparatorPage,
  })),
);

const DamagePreview = lazy(() =>
  import("./DamagePreview").then((module) => ({
    default: module.DamagePreview,
  })),
);

export type OptimizerSubTabId = "echoes" | "comparator" | "calculator";

export interface OptimizerHubPageProps {
  catalog?: StaticCatalogResponse | null;
  echoes?: Echo[];
  initialSubTab?: OptimizerSubTabId;
  requestedSubTab?: OptimizerSubTabId;
  requestedSubTabKey?: number;
  onListEchoes?: () => Promise<Echo[]>;
  onOptimizeEchoLoadout?: (request: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>;
  onOptimizeEchoesDps?: (request: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>;
  onEstimateRefarmGains?: (request: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>;
  onEquipEchoLoadout?: (resonatorId: string, echoIds: string[]) => Promise<number>;
  onCompareWeaponsAb?: (request: CompareWeaponsRequest) => Promise<WeaponComparisonResult>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
  onComputeDirectDamage?: (input: DirectHitInput) => Promise<DamageResult>;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onNotify?: NotifyToastFn;
}

export function OptimizerHubPage({
  catalog = null,
  echoes,
  initialSubTab = "echoes",
  requestedSubTab,
  requestedSubTabKey = 0,
  onListEchoes,
  onOptimizeEchoLoadout,
  onOptimizeEchoesDps,
  onEstimateRefarmGains,
  onEquipEchoLoadout,
  onCompareWeaponsAb,
  onEvaluateTeamRotation,
  onComputeDirectDamage,
  onEchoesChanged,
  onNotify,
}: OptimizerHubPageProps) {
  const [activeSubTab, setActiveSubTab] = useState<OptimizerSubTabId>(
    requestedSubTab ?? initialSubTab,
  );

  useEffect(() => {
    if (requestedSubTab && requestedSubTabKey > 0) {
      setActiveSubTab(requestedSubTab);
    }
  }, [requestedSubTab, requestedSubTabKey]);

  return (
    <div className="page-stack">
      <div
        className="subtab-bar"
        role="tablist"
        aria-label="Sections Optimiseur"
        data-testid="optimizer-subtab-bar"
      >
        <button
          id="optimizer-subtab-echoes"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "echoes"}
          aria-controls="optimizer-subpanel-echoes"
          className={`subtab-button ${activeSubTab === "echoes" ? "subtab-button--active" : ""}`}
          data-testid="optimizer-subtab-echoes"
          onClick={() => setActiveSubTab("echoes")}
        >
          <span>Meilleurs Échos</span>
        </button>

        <button
          id="optimizer-subtab-comparator"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "comparator"}
          aria-controls="optimizer-subpanel-comparator"
          className={`subtab-button ${activeSubTab === "comparator" ? "subtab-button--active" : ""}`}
          data-testid="optimizer-subtab-comparator"
          onClick={() => setActiveSubTab("comparator")}
        >
          <span>Armes &amp; Séquences (A/B)</span>
        </button>

        <button
          id="optimizer-subtab-calculator"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "calculator"}
          aria-controls="optimizer-subpanel-calculator"
          className={`subtab-button ${activeSubTab === "calculator" ? "subtab-button--active" : ""}`}
          data-testid="optimizer-subtab-calculator"
          onClick={() => setActiveSubTab("calculator")}
        >
          <span>Calculateur Direct</span>
        </button>
      </div>

      {activeSubTab === "echoes" && (
        <div
          id="optimizer-subpanel-echoes"
          role="tabpanel"
          aria-labelledby="optimizer-subtab-echoes"
          className="page-stack"
        >
          <EchoOptimizerPage
            catalog={catalog}
            echoes={echoes}
            onListEchoes={onListEchoes}
            onOptimizeEchoLoadout={onOptimizeEchoLoadout}
            onOptimizeEchoesDps={onOptimizeEchoesDps}
            onEstimateRefarmGains={onEstimateRefarmGains}
            onEquipEchoLoadout={onEquipEchoLoadout}
            onEchoesChanged={onEchoesChanged}
            onNotify={onNotify}
          />
        </div>
      )}

      {activeSubTab === "comparator" && (
        <div
          id="optimizer-subpanel-comparator"
          role="tabpanel"
          aria-labelledby="optimizer-subtab-comparator"
          className="page-stack"
        >
          <Suspense
            fallback={<div className="card loading-state">Chargement du comparateur...</div>}
          >
            <WeaponComparatorPage
              catalog={catalog}
              echoes={echoes}
              onListEchoes={onListEchoes}
              onCompareWeaponsAb={onCompareWeaponsAb}
              onEvaluateTeamRotation={onEvaluateTeamRotation}
            />
          </Suspense>
        </div>
      )}

      {activeSubTab === "calculator" && (
        <div
          id="optimizer-subpanel-calculator"
          role="tabpanel"
          aria-labelledby="optimizer-subtab-calculator"
          className="page-stack"
        >
          <Suspense
            fallback={<div className="card loading-state">Chargement du calculateur...</div>}
          >
            <DamagePreview onCompute={onComputeDirectDamage} />
          </Suspense>
        </div>
      )}
    </div>
  );
}
