import { Suspense, lazy, useEffect, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import type {
  AccountRoadmapMode,
  AccountRoadmapReport,
  AccountRoadmapRequest,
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
  SavedResonatorBuild,
  SavedTeam,
  StaticCatalogResponse,
  TeamRotationInput,
  WaveplatePriorityReport,
  WaveplatePriorityRequest,
  WeaponComparisonResult,
} from "../../shared/ipc";
import { AccountRoadmapSection } from "./AccountRoadmapSection";
import { EchoOptimizerPage } from "./EchoOptimizerPage";
import { WaveplatePlannerSection } from "./WaveplatePlannerSection";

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

export type OptimizerSubTabId = "echoes" | "comparator" | "calculator" | "waveplates" | "roadmap";

export interface OptimizerHubPageProps {
  catalog?: StaticCatalogResponse | null;
  savedBuilds?: SavedResonatorBuild[];
  savedTeams?: SavedTeam[];
  echoes?: Echo[];
  initialSubTab?: OptimizerSubTabId;
  requestedSubTab?: OptimizerSubTabId;
  requestedSubTabKey?: number;
  requestedRoadmapMode?: AccountRoadmapMode;
  requestedRoadmapFocusMemberIds?: string[];
  requestedRoadmapFocusTeamName?: string;
  requestedRoadmapFocusKey?: number;
  onListEchoes?: () => Promise<Echo[]>;
  onListResonatorBuilds?: () => Promise<SavedResonatorBuild[]>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onOptimizeEchoLoadout?: (request: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>;
  onOptimizeEchoesDps?: (request: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>;
  onEstimateRefarmGains?: (request: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>;
  onEquipEchoLoadout?: (resonatorId: string, echoIds: string[]) => Promise<number>;
  onCompareWeaponsAb?: (request: CompareWeaponsRequest) => Promise<WeaponComparisonResult>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
  onComputeDirectDamage?: (input: DirectHitInput) => Promise<DamageResult>;
  onEvaluateWaveplatePriority?: (
    request: WaveplatePriorityRequest,
  ) => Promise<WaveplatePriorityReport>;
  onGenerateAccountRoadmap?: (request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onNotify?: NotifyToastFn;
}

export function OptimizerHubPage({
  catalog = null,
  savedBuilds,
  savedTeams,
  echoes,
  initialSubTab = "echoes",
  requestedSubTab,
  requestedSubTabKey = 0,
  requestedRoadmapMode,
  requestedRoadmapFocusMemberIds,
  requestedRoadmapFocusTeamName,
  requestedRoadmapFocusKey = 0,
  onListEchoes,
  onListResonatorBuilds,
  onListTeams,
  onOptimizeEchoLoadout,
  onOptimizeEchoesDps,
  onEstimateRefarmGains,
  onEquipEchoLoadout,
  onCompareWeaponsAb,
  onEvaluateTeamRotation,
  onComputeDirectDamage,
  onEvaluateWaveplatePriority,
  onGenerateAccountRoadmap,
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
        aria-label="Sections Plan et Farm"
        data-testid="optimizer-subtab-bar"
      >
        <button
          id="optimizer-subtab-roadmap"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "roadmap"}
          aria-controls="optimizer-subpanel-roadmap"
          className={`subtab-button ${activeSubTab === "roadmap" ? "subtab-button--active" : ""}`}
          data-testid="optimizer-subtab-roadmap"
          onClick={() => setActiveSubTab("roadmap")}
        >
          <span>Roadmap &amp; Farm</span>
        </button>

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
          <span>Optimiseur 1 Perso</span>
        </button>

        <button
          id="optimizer-subtab-waveplates"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "waveplates"}
          aria-controls="optimizer-subpanel-waveplates"
          className={`subtab-button ${activeSubTab === "waveplates" ? "subtab-button--active" : ""}`}
          data-testid="optimizer-subtab-waveplates"
          onClick={() => setActiveSubTab("waveplates")}
        >
          <span>Priorité Waveplates</span>
        </button>

        <span className="subtab-divider" aria-hidden="true" />

        <button
          id="optimizer-subtab-comparator"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "comparator"}
          aria-controls="optimizer-subpanel-comparator"
          className={`subtab-button subtab-button--secondary ${
            activeSubTab === "comparator" ? "subtab-button--active" : ""
          }`}
          data-testid="optimizer-subtab-comparator"
          onClick={() => setActiveSubTab("comparator")}
        >
          <span>Comparateur A/B</span>
        </button>

        <button
          id="optimizer-subtab-calculator"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "calculator"}
          aria-controls="optimizer-subpanel-calculator"
          className={`subtab-button subtab-button--secondary ${
            activeSubTab === "calculator" ? "subtab-button--active" : ""
          }`}
          data-testid="optimizer-subtab-calculator"
          onClick={() => setActiveSubTab("calculator")}
        >
          <span>Calculateur Brut</span>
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

      {activeSubTab === "waveplates" && (
        <div
          id="optimizer-subpanel-waveplates"
          role="tabpanel"
          aria-labelledby="optimizer-subtab-waveplates"
          className="page-stack"
        >
          <WaveplatePlannerSection
            catalog={catalog}
            savedBuilds={savedBuilds}
            echoes={echoes}
            onListResonatorBuilds={onListResonatorBuilds}
            onListEchoes={onListEchoes}
            onEvaluateWaveplatePriority={onEvaluateWaveplatePriority}
          />
        </div>
      )}

      {activeSubTab === "roadmap" && (
        <div
          id="optimizer-subpanel-roadmap"
          role="tabpanel"
          aria-labelledby="optimizer-subtab-roadmap"
          className="page-stack"
        >
          <AccountRoadmapSection
            catalog={catalog}
            savedBuilds={savedBuilds}
            savedTeams={savedTeams}
            requestedMode={requestedRoadmapMode}
            requestedFocusMemberIds={requestedRoadmapFocusMemberIds}
            requestedFocusTeamName={requestedRoadmapFocusTeamName}
            requestedFocusKey={requestedRoadmapFocusKey}
            onListResonatorBuilds={onListResonatorBuilds}
            onListTeams={onListTeams}
            onGenerateAccountRoadmap={onGenerateAccountRoadmap}
          />
        </div>
      )}
    </div>
  );
}
