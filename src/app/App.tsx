import { listen } from "@tauri-apps/api/event";
import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import type { OptimizerSubTabId } from "../features/optimizer/OptimizerHubPage";
import { OverlayHud } from "../features/overlay/OverlayHud";
import type { InventorySubTabId } from "../features/roster/EchoInventoryPage";
import type { RosterSubTabId } from "../features/roster/TeamsRosterPage";
import {
  DashboardToastStack,
  type NotifyToastFn,
  useDashboardToasts,
} from "../shared/DashboardToastStack";
import { LocalAssetsProvider } from "../shared/LocalAssetsContext";
import { QuickStartBanner } from "../shared/QuickStartBanner";
import { NavIcon, type NavIconKind } from "../shared/WuWaIcons";

const OptimizerHubPage = lazy(() =>
  import("../features/optimizer/OptimizerHubPage").then((module) => ({
    default: module.OptimizerHubPage,
  })),
);
const EchoInventoryPage = lazy(() =>
  import("../features/roster/EchoInventoryPage").then((module) => ({
    default: module.EchoInventoryPage,
  })),
);
const TeamsRosterPage = lazy(() =>
  import("../features/roster/TeamsRosterPage").then((module) => ({
    default: module.TeamsRosterPage,
  })),
);
const TelemetryPage = lazy(() =>
  import("../features/telemetry/TelemetryPage").then((module) => ({
    default: module.TelemetryPage,
  })),
);
import {
  type AccountRoadmapReport,
  type AccountRoadmapRequest,
  type CaptureSettings,
  type CaptureTargetInfo,
  type CombatRunRecord,
  type CompareWeaponsRequest,
  DEFAULT_HOTKEY_CONFIG,
  type DamageResult,
  type DirectHitInput,
  type DpsOptimizeEchoesRequest,
  type DpsOptimizeEchoesResult,
  type Echo,
  type EchoScanToastPayload,
  type EstimateRefarmRequest,
  type FullProfileImportSummary,
  type HotkeyConfig,
  type ImportEchoesSummary,
  type IpcError,
  type KeyboardLayout,
  OVERLAY_LOCK_CHANGED_EVENT,
  type OptimizeEchoesRequest,
  type OptimizeEchoesResponse,
  type OptimizeTeamEchoesRequest,
  type OverlayLockChangedPayload,
  type OverlaySettings,
  type OverlayStateResponse,
  type ParsedDiscordCard,
  type PlatformCapabilities,
  type RefarmSlotEstimate,
  type RotationSummary,
  type RunDiagnosticReport,
  SCANNER_ECHO_TOAST_EVENT,
  SETTINGS_HOTKEYS_CHANGED_EVENT,
  type SavedResonatorBuild,
  type SavedTeam,
  type StartLiveTelemetryRequest,
  type StaticCatalogResponse,
  TELEMETRY_RUN_COMPLETED_EVENT,
  type TeamEchoAllocationResult,
  type TeamEquipAssignment,
  type TeamRotationInput,
  type ToaFloorDefinition,
  type WaveplatePriorityReport,
  type WaveplatePriorityRequest,
  type WeaponComparisonResult,
  compareWeaponsAb,
  computeDirectDamage,
  deleteEcho,
  deleteResonatorBuild,
  deleteTeam,
  equipEchoLoadout,
  equipTeamEchoLoadouts,
  estimateRefarmGains,
  evaluateTeamRotation,
  evaluateWaveplatePriority,
  exportFullProfileJson,
  exportInventoryJson,
  generateAccountRoadmap,
  getCaptureCapabilities,
  getCaptureSettings,
  getKeyboardLayout,
  getOverlaySettings,
  getOverlayState,
  getStaticCatalog,
  importEchoesJson,
  importFullProfileJson,
  importToaCycleJson,
  isTauriRuntime,
  listCaptureTargets,
  listCombatRuns,
  listEchoes,
  listResonatorBuilds,
  listTeams,
  optimizeEchoLoadout,
  optimizeEchoesDps,
  optimizeTeamEchoes,
  parseDiscordCardOcr,
  parseIpcError,
  resetToaCycle,
  runDemoTelemetrySimulation,
  scanImageBase64DiscordCard,
  scanScreenEchoOnce,
  setKeyboardLayout,
  setOverlayLocked,
  startLiveTelemetry,
  startWatchAndScanEchoes,
  stopLiveTelemetry,
  stopWatchAndScanEchoes,
  toggleOverlayWindow,
  updateCaptureSettings,
  updateOverlaySettings,
  upsertEcho,
  upsertResonatorBuild,
  upsertTeam,
} from "../shared/ipc";
import type { TelemetryTeamPreset } from "../shared/wuwaHelpers";

export type DashboardTabId = "inventory" | "teams" | "optimizer" | "telemetry";

export type InitialDashboardTabId = DashboardTabId | "comparator" | "calculator";

interface TabDefinition {
  id: DashboardTabId;
  step: number;
  icon: NavIconKind;
  label: string;
}

const DASHBOARD_TABS: ReadonlyArray<TabDefinition> = [
  { id: "inventory", step: 1, icon: "box", label: "Ma Box" },
  { id: "teams", step: 2, icon: "teams", label: "Mes Équipes" },
  { id: "optimizer", step: 3, icon: "plan", label: "Plan & Farm" },
  { id: "telemetry", step: 4, icon: "combat", label: "Combat Live" },
];

function resolveInitialTab(tab: InitialDashboardTabId): {
  tab: DashboardTabId;
  optimizerSubTab: OptimizerSubTabId;
} {
  if (tab === "comparator") {
    return { tab: "optimizer", optimizerSubTab: "comparator" };
  }
  if (tab === "calculator") {
    return { tab: "optimizer", optimizerSubTab: "calculator" };
  }
  return { tab, optimizerSubTab: "roadmap" };
}

function isEditableEventTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  const tagName = target.tagName;
  if (tagName === "INPUT" || tagName === "TEXTAREA" || tagName === "SELECT") {
    return true;
  }
  if (target.isContentEditable || target.getAttribute("contenteditable") === "true") {
    return true;
  }
  return target.closest('[contenteditable="true"]') !== null;
}

export interface AppProps {
  initialTab?: InitialDashboardTabId;
  catalog?: StaticCatalogResponse | null;
  initialScanToast?: EchoScanToastPayload | null;
  onGetStaticCatalog?: () => Promise<StaticCatalogResponse>;
  onComputeDirectDamage?: (input: DirectHitInput) => Promise<DamageResult>;
  onToggleOverlay?: () => Promise<boolean>;
  onGetOverlayState?: () => Promise<OverlayStateResponse>;
  onSetOverlayLocked?: (locked: boolean) => Promise<OverlayStateResponse>;
  onListEchoes?: () => Promise<Echo[]>;
  onUpsertEcho?: (echo: Echo) => Promise<void>;
  onDeleteEcho?: (id: string) => Promise<boolean>;
  onEquipEchoLoadout?: (resonatorId: string, echoIds: string[]) => Promise<number>;
  onEquipTeamEchoLoadouts?: (assignments: TeamEquipAssignment[]) => Promise<number>;
  onListResonatorBuilds?: () => Promise<SavedResonatorBuild[]>;
  onUpsertResonatorBuild?: (build: SavedResonatorBuild) => Promise<void>;
  onDeleteResonatorBuild?: (id: string) => Promise<boolean>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onUpsertTeam?: (team: SavedTeam) => Promise<void>;
  onDeleteTeam?: (id: string) => Promise<boolean>;
  onImportEchoesJson?: (rawJson: string) => Promise<ImportEchoesSummary>;
  onExportInventoryJson?: () => Promise<string>;
  onExportFullProfileJson?: () => Promise<string>;
  onImportFullProfileJson?: (jsonPayload: string) => Promise<FullProfileImportSummary>;
  onImportToaCycleJson?: (jsonPayload: string) => Promise<ToaFloorDefinition[]>;
  onResetToaCycle?: () => Promise<ToaFloorDefinition[]>;
  onParseDiscordCardOcr?: (rawText: string) => Promise<ParsedDiscordCard>;
  onScanImageBase64DiscordCard?: (imageBase64: string) => Promise<ParsedDiscordCard>;
  onScanScreenEchoOnce?: () => Promise<ParsedDiscordCard>;
  onStartWatchAndScanEchoes?: () => Promise<boolean>;
  onStopWatchAndScanEchoes?: () => Promise<boolean>;
  onOptimizeEchoLoadout?: (request: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>;
  onOptimizeEchoesDps?: (request: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>;
  onOptimizeTeamEchoes?: (request: OptimizeTeamEchoesRequest) => Promise<TeamEchoAllocationResult>;
  onEstimateRefarmGains?: (request: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>;
  onCompareWeaponsAb?: (request: CompareWeaponsRequest) => Promise<WeaponComparisonResult>;
  onEvaluateTeamRotation?: (input: TeamRotationInput) => Promise<RotationSummary>;
  onEvaluateWaveplatePriority?: (
    request: WaveplatePriorityRequest,
  ) => Promise<WaveplatePriorityReport>;
  onGenerateAccountRoadmap?: (request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>;
  onGetCaptureCapabilities?: () => Promise<PlatformCapabilities>;
  onListCaptureTargets?: () => Promise<CaptureTargetInfo[]>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onUpdateCaptureSettings?: (settings: CaptureSettings) => Promise<CaptureSettings>;
  onGetOverlaySettings?: () => Promise<OverlaySettings>;
  onUpdateOverlaySettings?: (settings: OverlaySettings) => Promise<OverlaySettings>;
  onGetKeyboardLayout?: () => Promise<KeyboardLayout>;
  onSetKeyboardLayout?: (layout: KeyboardLayout) => Promise<KeyboardLayout>;
  onListCombatRuns?: (limit: number) => Promise<CombatRunRecord[]>;
  onRunDemoTelemetrySimulation?: (
    floorId?: string | null,
    theoreticalTeamDps?: number | null,
  ) => Promise<RunDiagnosticReport>;
  onStartLiveTelemetry?: (request: StartLiveTelemetryRequest) => Promise<boolean>;
  onStopLiveTelemetry?: () => Promise<RunDiagnosticReport | null>;
}

export function App({
  initialTab = "inventory",
  catalog: initialCatalog,
  initialScanToast = null,
  onGetStaticCatalog = getStaticCatalog,
  onComputeDirectDamage = computeDirectDamage,
  onToggleOverlay = toggleOverlayWindow,
  onGetOverlayState = getOverlayState,
  onSetOverlayLocked = setOverlayLocked,
  onListEchoes = listEchoes,
  onUpsertEcho = upsertEcho,
  onDeleteEcho = deleteEcho,
  onEquipEchoLoadout = equipEchoLoadout,
  onEquipTeamEchoLoadouts = equipTeamEchoLoadouts,
  onListResonatorBuilds = listResonatorBuilds,
  onUpsertResonatorBuild = upsertResonatorBuild,
  onDeleteResonatorBuild = deleteResonatorBuild,
  onListTeams = listTeams,
  onUpsertTeam = upsertTeam,
  onDeleteTeam = deleteTeam,
  onImportEchoesJson = importEchoesJson,
  onExportInventoryJson = exportInventoryJson,
  onExportFullProfileJson = exportFullProfileJson,
  onImportFullProfileJson = importFullProfileJson,
  onImportToaCycleJson = importToaCycleJson,
  onResetToaCycle = resetToaCycle,
  onParseDiscordCardOcr = parseDiscordCardOcr,
  onScanImageBase64DiscordCard = scanImageBase64DiscordCard,
  onScanScreenEchoOnce = scanScreenEchoOnce,
  onStartWatchAndScanEchoes = startWatchAndScanEchoes,
  onStopWatchAndScanEchoes = stopWatchAndScanEchoes,
  onOptimizeEchoLoadout = optimizeEchoLoadout,
  onOptimizeEchoesDps = optimizeEchoesDps,
  onOptimizeTeamEchoes = optimizeTeamEchoes,
  onEstimateRefarmGains = estimateRefarmGains,
  onCompareWeaponsAb = compareWeaponsAb,
  onEvaluateTeamRotation = evaluateTeamRotation,
  onEvaluateWaveplatePriority = evaluateWaveplatePriority,
  onGenerateAccountRoadmap = generateAccountRoadmap,
  onGetCaptureCapabilities = getCaptureCapabilities,
  onListCaptureTargets = listCaptureTargets,
  onGetCaptureSettings = getCaptureSettings,
  onUpdateCaptureSettings = updateCaptureSettings,
  onGetOverlaySettings = getOverlaySettings,
  onUpdateOverlaySettings = updateOverlaySettings,
  onGetKeyboardLayout = getKeyboardLayout,
  onSetKeyboardLayout = setKeyboardLayout,
  onListCombatRuns = listCombatRuns,
  onRunDemoTelemetrySimulation = runDemoTelemetrySimulation,
  onStartLiveTelemetry = startLiveTelemetry,
  onStopLiveTelemetry = stopLiveTelemetry,
}: AppProps) {
  const resolvedInitial = resolveInitialTab(initialTab);
  const [hash, setHash] = useState<string>(() => window.location.hash);
  const [activeTab, setActiveTab] = useState<DashboardTabId>(resolvedInitial.tab);
  const [optimizerInitialSubTab] = useState<OptimizerSubTabId>(resolvedInitial.optimizerSubTab);
  const [overlayVisible, setOverlayVisible] = useState(false);
  const [overlayLocked, setOverlayLockedState] = useState(true);
  const [overlayError, setOverlayError] = useState<IpcError | null>(null);
  const [isTogglingOverlay, setIsTogglingOverlay] = useState(false);
  const [isTogglingLock, setIsTogglingLock] = useState(false);
  const [hotkeys, setHotkeys] = useState<HotkeyConfig>(DEFAULT_HOTKEY_CONFIG);
  const [capabilities, setCapabilities] = useState<PlatformCapabilities | null>(null);
  const [adminBannerDismissed, setAdminBannerDismissed] = useState(false);

  const [catalog, setCatalog] = useState<StaticCatalogResponse | null>(initialCatalog ?? null);
  const [catalogHint, setCatalogHint] = useState<string | null>(null);
  const [sharedEchoes, setSharedEchoes] = useState<Echo[] | undefined>(undefined);
  const [sharedBuilds, setSharedBuilds] = useState<SavedResonatorBuild[] | undefined>(undefined);
  const [savedRunsCount, setSavedRunsCount] = useState<number | null>(null);
  const [countsHydrated, setCountsHydrated] = useState(false);
  const [inventorySubTabRequest, setInventorySubTabRequest] = useState<{
    subTab?: InventorySubTabId;
    key: number;
  }>({ key: 0 });
  const [rosterSubTabRequest, setRosterSubTabRequest] = useState<{
    subTab?: RosterSubTabId;
    key: number;
    expandScanner?: boolean;
  }>({ key: 0 });
  const [optimizerSubTabRequest, setOptimizerSubTabRequest] = useState<{
    subTab?: OptimizerSubTabId;
    key: number;
  }>({ key: 0 });
  const [roadmapFocusRequest, setRoadmapFocusRequest] = useState<{
    memberIds?: string[];
    teamName?: string;
    key: number;
  }>({ key: 0 });
  const [telemetryTeamPreset, setTelemetryTeamPreset] = useState<TelemetryTeamPreset | null>(null);

  const selectTab = useCallback((tabId: DashboardTabId) => {
    setInventorySubTabRequest((prev) =>
      prev.subTab !== undefined ? { subTab: undefined, key: prev.key } : prev,
    );
    setRosterSubTabRequest((prev) =>
      prev.subTab !== undefined ? { subTab: undefined, key: prev.key } : prev,
    );
    setOptimizerSubTabRequest((prev) =>
      prev.subTab !== undefined ? { subTab: undefined, key: prev.key } : prev,
    );
    setActiveTab(tabId);
  }, []);

  const handleOpenAccountRoadmap = useCallback(
    (focusMemberIds?: string[], focusTeamName?: string) => {
      setOptimizerSubTabRequest((prev) => ({ subTab: "roadmap", key: prev.key + 1 }));
      if (focusMemberIds && focusMemberIds.length > 0) {
        setRoadmapFocusRequest((prev) => ({
          memberIds: focusMemberIds,
          teamName: focusTeamName,
          key: prev.key + 1,
        }));
      }
      setActiveTab("optimizer");
    },
    [],
  );

  const handleOpenEchoScan = useCallback(() => {
    setInventorySubTabRequest((prev) => ({ subTab: "scan", key: prev.key + 1 }));
    setActiveTab("inventory");
  }, []);

  const handleOpenRosterScanner = useCallback(() => {
    setRosterSubTabRequest((prev) => ({
      subTab: "roster",
      key: prev.key + 1,
      expandScanner: true,
    }));
    setActiveTab("teams");
  }, []);

  const handleOpenTeams = useCallback(() => {
    selectTab("teams");
  }, [selectTab]);

  const handleOpenTelemetry = useCallback(() => {
    selectTab("telemetry");
  }, [selectTab]);

  const handleBuildsChanged = useCallback((builds: SavedResonatorBuild[]) => {
    setSharedBuilds(builds);
  }, []);

  const handleRunsChanged = useCallback((runs: CombatRunRecord[]) => {
    setSavedRunsCount(runs.length);
  }, []);

  const handleImportToaCycleJson = useCallback(
    async (jsonPayload: string): Promise<ToaFloorDefinition[]> => {
      const updatedFloors = await onImportToaCycleJson(jsonPayload);
      setCatalog((prev) =>
        prev
          ? {
              ...prev,
              toa_floors: updatedFloors,
              custom_toa_cycle_active: true,
            }
          : prev,
      );
      return updatedFloors;
    },
    [onImportToaCycleJson],
  );

  const handleResetToaCycle = useCallback(async (): Promise<ToaFloorDefinition[]> => {
    const restoredFloors = await onResetToaCycle();
    setCatalog((prev) =>
      prev
        ? {
            ...prev,
            toa_floors: restoredFloors,
            custom_toa_cycle_active: false,
          }
        : prev,
    );
    return restoredFloors;
  }, [onResetToaCycle]);

  const { toasts, pushToast, pushScanToast, dismissToast } = useDashboardToasts(initialScanToast);
  const prevInitialScanToastRef = useRef<EchoScanToastPayload | null>(initialScanToast);

  useEffect(() => {
    if (initialScanToast !== null && initialScanToast !== prevInitialScanToastRef.current) {
      pushScanToast(initialScanToast);
    }
    prevInitialScanToastRef.current = initialScanToast;
  }, [initialScanToast, pushScanToast]);

  const handleNotify: NotifyToastFn = useCallback(
    (toast) => {
      pushToast(toast);
    },
    [pushToast],
  );

  // Hydrate lightweight live counter badges for the main dashboard tabs.
  useEffect(() => {
    if (hash === "#/overlay") {
      return;
    }

    let cancelled = false;

    const echoesPromise = onListEchoes()
      .then((items) => {
        if (!cancelled) {
          setSharedEchoes((prev) => prev ?? items);
        }
      })
      .catch(() => {
        // Ignore outside desktop runtime.
      });

    const buildsPromise = onListResonatorBuilds()
      .then((items) => {
        if (!cancelled) {
          setSharedBuilds((prev) => prev ?? items);
        }
      })
      .catch(() => {
        // Ignore outside desktop runtime.
      });

    const runsPromise = onListCombatRuns(50)
      .then((items) => {
        if (!cancelled) {
          setSavedRunsCount(items.length);
        }
      })
      .catch(() => {
        // Ignore outside desktop runtime.
      });

    void Promise.allSettled([echoesPromise, buildsPromise, runsPromise]).finally(() => {
      if (!cancelled) {
        setCountsHydrated(true);
      }
    });

    return () => {
      cancelled = true;
    };
  }, [hash, onListCombatRuns, onListEchoes, onListResonatorBuilds]);

  // Dashboard keyboard shortcuts: Alt+1 .. Alt+4 switch main tabs.
  useEffect(() => {
    if (hash === "#/overlay") {
      return;
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !event.altKey || event.ctrlKey || event.metaKey) {
        return;
      }
      if (isEditableEventTarget(event.target)) {
        return;
      }

      let tabIndex = -1;
      if (event.key >= "1" && event.key <= "4") {
        tabIndex = Number(event.key) - 1;
      } else if (/^Digit[1-4]$/.test(event.code)) {
        tabIndex = Number(event.code.slice(5)) - 1;
      }

      if (tabIndex < 0 || tabIndex >= DASHBOARD_TABS.length) {
        return;
      }

      event.preventDefault();
      selectTab(DASHBOARD_TABS[tabIndex].id);
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [hash, selectTab]);

  useEffect(() => {
    if (hash === "#/overlay" || !isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenScanToast: (() => void) | null = null;
    let unlistenRunCompleted: (() => void) | null = null;

    void listen<EchoScanToastPayload>(SCANNER_ECHO_TOAST_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      pushScanToast(event.payload);
      if (event.payload.saved_count > 0) {
        void onListEchoes()
          .then((items) => {
            if (!cancelled) {
              setSharedEchoes(items);
            }
          })
          .catch(() => {
            // Ignore background refresh failures.
          });
        void onListResonatorBuilds()
          .then((items) => {
            if (!cancelled) {
              setSharedBuilds(items);
            }
          })
          .catch(() => {
            // Ignore background refresh failures.
          });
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

    void listen<RunDiagnosticReport>(TELEMETRY_RUN_COMPLETED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      pushToast({
        tone: "success",
        title: "Run terminé",
        detail: `${event.payload.floor_name} · rapport post-run prêt`,
      });
      void onListCombatRuns(50)
        .then((items) => {
          if (!cancelled) {
            setSavedRunsCount(items.length);
          }
        })
        .catch(() => {
          // Ignore background refresh failures.
        });
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenRunCompleted = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside full Tauri runtime.
      });

    return () => {
      cancelled = true;
      unlistenScanToast?.();
      unlistenRunCompleted?.();
    };
  }, [hash, onListCombatRuns, onListEchoes, onListResonatorBuilds, pushScanToast, pushToast]);

  useEffect(() => {
    const handleHashChange = () => {
      setHash(window.location.hash);
    };
    window.addEventListener("hashchange", handleHashChange);
    return () => {
      window.removeEventListener("hashchange", handleHashChange);
    };
  }, []);

  useEffect(() => {
    if (hash === "#/overlay") {
      return;
    }

    let cancelled = false;
    onGetCaptureCapabilities()
      .then((loaded) => {
        if (!cancelled) {
          setCapabilities(loaded);
        }
      })
      .catch(() => {
        // Ignore platform capabilities query errors outside desktop runtime.
      });

    return () => {
      cancelled = true;
    };
  }, [hash, onGetCaptureCapabilities]);

  useEffect(() => {
    if (hash === "#/overlay") {
      return;
    }

    let cancelled = false;
    let unlistenHotkeys: (() => void) | null = null;

    onGetCaptureSettings()
      .then((settings) => {
        if (!cancelled) {
          setHotkeys(settings.hotkeys);
        }
      })
      .catch(() => {
        // Keep default F7-F10 hotkeys outside Tauri.
      });

    if (isTauriRuntime()) {
      void listen<HotkeyConfig>(SETTINGS_HOTKEYS_CHANGED_EVENT, (event) => {
        if (!cancelled) {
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
          // Ignore event subscription errors.
        });
    }

    return () => {
      cancelled = true;
      unlistenHotkeys?.();
    };
  }, [hash, onGetCaptureSettings]);

  useEffect(() => {
    if (hash === "#/overlay" || !isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenLock: (() => void) | null = null;

    onGetOverlayState()
      .then((state) => {
        if (!cancelled) {
          setOverlayVisible(state.visible);
          setOverlayLockedState(state.locked);
        }
      })
      .catch(() => {
        // Ignore overlay state hydration errors in non-desktop environments.
      });

    void listen<OverlayLockChangedPayload>(OVERLAY_LOCK_CHANGED_EVENT, (event) => {
      if (!cancelled) {
        setOverlayLockedState(event.payload.locked);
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
        // Ignore event subscription errors.
      });

    return () => {
      cancelled = true;
      unlistenLock?.();
    };
  }, [hash, onGetOverlayState]);

  useEffect(() => {
    if (hash === "#/overlay" || initialCatalog !== undefined) {
      return;
    }
    let active = true;
    onGetStaticCatalog()
      .then((loaded) => {
        if (active) {
          setCatalog(loaded);
          setCatalogHint(null);
        }
      })
      .catch((err) => {
        if (!active) {
          return;
        }
        const parsed = parseIpcError(err);
        if (parsed.code === "TAURI_UNAVAILABLE") {
          setCatalogHint(
            "Mode aperçu navigateur détecté (runtime Tauri inactif) : lancez l'application desktop pour charger le catalogue statique et SQLite.",
          );
        } else {
          setCatalogHint(`Catalogue indisponible (${parsed.code}) : ${parsed.message}`);
        }
      });
    return () => {
      active = false;
    };
  }, [hash, initialCatalog, onGetStaticCatalog]);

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

  const handleToggleOverlayLock = async () => {
    setIsTogglingLock(true);
    setOverlayError(null);
    try {
      const nextState = await onSetOverlayLocked(!overlayLocked);
      setOverlayVisible(nextState.visible);
      setOverlayLockedState(nextState.locked);
    } catch (err) {
      setOverlayError(parseIpcError(err));
    } finally {
      setIsTogglingLock(false);
    }
  };

  const handleSendTeamToTelemetry = (preset: TelemetryTeamPreset) => {
    setTelemetryTeamPreset(preset);
    selectTab("telemetry");
  };

  const handleProfileRestored = () => {
    onGetCaptureSettings()
      .then((settings) => {
        setHotkeys(settings.hotkeys);
      })
      .catch(() => {
        // Ignore refresh error outside desktop runtime.
      });
    onListResonatorBuilds()
      .then((items) => {
        setSharedBuilds(items);
      })
      .catch(() => {
        // Ignore refresh error outside desktop runtime.
      });
    onListCombatRuns(50)
      .then((items) => {
        setSavedRunsCount(items.length);
      })
      .catch(() => {
        // Ignore refresh error outside desktop runtime.
      });
  };

  const echoCount = sharedEchoes !== undefined ? sharedEchoes.length : null;
  const savedBuildsCount = sharedBuilds !== undefined ? sharedBuilds.length : null;
  const incompleteEchoCount =
    sharedEchoes !== undefined ? sharedEchoes.filter((echo) => echo.substats.length < 5).length : 0;

  return (
    <LocalAssetsProvider>
      <div className="dashboard-shell">
        <header className="dashboard-header">
          <div className="dashboard-brand">
            <div className="dashboard-title-group">
              <h1 className="dashboard-title">WuWa Helper</h1>
              <span className="badge-zero-touch">0-Touch</span>
            </div>
          </div>

          <div className="dashboard-actions">
            <details className="header-hotkey-popover" data-testid="header-hotkey-popover">
              <summary className="btn btn-sm header-hotkey-trigger">? Raccourcis</summary>
              <div
                className="header-hotkey-panel"
                data-testid="header-hotkey-hint"
                title={`${hotkeys.scan_echo} : Scan Écho / Perso / Arme / S0–S6`}
              >
                <div className="header-hotkey-row">
                  <kbd>{hotkeys.toggle_run}</kbd>
                  <span>Run</span>
                </div>
                <div className="header-hotkey-row">
                  <kbd>{hotkeys.toggle_overlay}</kbd>
                  <span>Overlay</span>
                </div>
                <div className="header-hotkey-row">
                  <kbd>{hotkeys.toggle_overlay_lock}</kbd>
                  <span>Déplacer</span>
                </div>
                <div className="header-hotkey-row">
                  <kbd>{hotkeys.scan_echo}</kbd>
                  <span>Scan Écho / Perso / Arme / S0–S6</span>
                </div>
                <div className="header-hotkey-row header-hotkey-row--muted">
                  <kbd>Alt+1..4</kbd>
                  <span>Changer d'étape</span>
                </div>
              </div>
            </details>

            <div className="header-overlay-pill">
              <button
                type="button"
                className="btn btn-sm header-overlay-btn"
                onClick={handleToggleOverlay}
                disabled={isTogglingOverlay}
              >
                <NavIcon kind="overlay" size={14} />
                <span>{overlayVisible ? "Hide Overlay" : "Show Overlay"}</span>
              </button>
              <button
                type="button"
                className={`btn btn-sm header-overlay-btn ${overlayLocked ? "" : "btn-primary"}`}
                aria-label={
                  overlayLocked
                    ? `Déverrouiller Overlay (${hotkeys.toggle_overlay_lock})`
                    : `Verrouiller Overlay (${hotkeys.toggle_overlay_lock})`
                }
                title={
                  overlayLocked
                    ? `Déverrouiller Overlay (${hotkeys.toggle_overlay_lock})`
                    : `Verrouiller Overlay (${hotkeys.toggle_overlay_lock})`
                }
                onClick={handleToggleOverlayLock}
                disabled={isTogglingLock}
              >
                <NavIcon kind={overlayLocked ? "lock" : "unlock"} size={14} />
                <span>
                  {overlayLocked
                    ? `Déverrouiller (${hotkeys.toggle_overlay_lock})`
                    : `Verrouiller (${hotkeys.toggle_overlay_lock})`}
                </span>
              </button>
            </div>
          </div>
        </header>

        {capabilities?.os === "windows" &&
          capabilities.is_elevated_admin === false &&
          !adminBannerDismissed && (
            <div
              className="admin-elevation-banner"
              role="alert"
              data-testid="admin-elevation-banner"
            >
              <div className="admin-elevation-banner-body">
                <strong className="admin-elevation-banner-title">
                  Lancé sans droits Administrateur — raccourcis F7–F10 et suivi clavier bloqués par
                  Windows
                </strong>
                <p className="admin-elevation-banner-detail">
                  Sur Windows, le lancement automatique en fin d'installation ouvre l'app en mode
                  standard. Fermez WuWa Helper puis faites Clic droit → Exécuter en tant
                  qu'administrateur pour activer F7–F10 et le suivi précis des rotations en jeu.
                </p>
              </div>
              <button
                type="button"
                className="btn btn-sm admin-elevation-dismiss"
                onClick={() => setAdminBannerDismissed(true)}
              >
                Masquer
              </button>
            </div>
          )}

        {catalogHint && <output className="hint-banner">{catalogHint}</output>}

        {overlayError && (
          <div className="error-banner" role="alert">
            <span className="error-code">{overlayError.code}</span>
            <span>{overlayError.message}</span>
          </div>
        )}

        <nav className="tab-bar" role="tablist" aria-label="Modules WuWa Helper">
          {DASHBOARD_TABS.map((tab, index) => {
            const isSelected = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                id={`tab-${tab.id}`}
                type="button"
                role="tab"
                aria-selected={isSelected}
                aria-controls={`panel-${tab.id}`}
                title={`Alt+${index + 1}`}
                className={`tab-button ${isSelected ? "tab-button-active" : ""}`}
                onClick={() => selectTab(tab.id)}
              >
                <span className="tab-step-num" aria-hidden="true">
                  {tab.step}
                </span>
                <NavIcon kind={tab.icon} size={15} />
                <span>{tab.label}</span>
                {tab.id === "inventory" && echoCount !== null && (
                  <span
                    className="tab-count-badge"
                    data-testid="tab-badge-inventory"
                    aria-hidden="true"
                  >
                    {echoCount}
                  </span>
                )}
                {tab.id === "inventory" && incompleteEchoCount > 0 && (
                  <span
                    className="tab-count-badge tab-count-badge--warn"
                    data-testid="tab-badge-inventory-incomplete"
                    aria-hidden="true"
                    title={`${incompleteEchoCount} écho(s) incomplet(s) (< 5 substats)`}
                  >
                    {incompleteEchoCount}
                  </span>
                )}
                {tab.id === "teams" && savedBuildsCount !== null && (
                  <span
                    className="tab-count-badge"
                    data-testid="tab-badge-teams"
                    aria-hidden="true"
                  >
                    {savedBuildsCount}
                  </span>
                )}
                {tab.id === "telemetry" && savedRunsCount !== null && (
                  <span
                    className="tab-count-badge"
                    data-testid="tab-badge-telemetry"
                    aria-hidden="true"
                  >
                    {savedRunsCount}
                  </span>
                )}
              </button>
            );
          })}
        </nav>

        {countsHydrated && (
          <QuickStartBanner
            echoCount={echoCount ?? 0}
            buildsCount={savedBuildsCount ?? 0}
            runsCount={savedRunsCount ?? 0}
            hotkeys={hotkeys}
            onOpenEchoScan={handleOpenEchoScan}
            onOpenTeams={handleOpenTeams}
            onOpenTelemetry={handleOpenTelemetry}
          />
        )}

        <main
          id={`panel-${activeTab}`}
          role="tabpanel"
          aria-labelledby={`tab-${activeTab}`}
          className="dashboard-main"
        >
          <Suspense fallback={<div className="card loading-state">Chargement du module...</div>}>
            {activeTab === "inventory" && (
              <EchoInventoryPage
                catalog={catalog}
                requestedSubTab={inventorySubTabRequest.subTab}
                requestedSubTabKey={inventorySubTabRequest.key}
                onListEchoes={onListEchoes}
                onUpsertEcho={onUpsertEcho}
                onDeleteEcho={onDeleteEcho}
                onImportEchoesJson={onImportEchoesJson}
                onExportInventoryJson={onExportInventoryJson}
                onExportFullProfileJson={onExportFullProfileJson}
                onImportFullProfileJson={onImportFullProfileJson}
                onProfileRestored={handleProfileRestored}
                onParseDiscordCardOcr={onParseDiscordCardOcr}
                onScanImageBase64DiscordCard={onScanImageBase64DiscordCard}
                onScanScreenEchoOnce={onScanScreenEchoOnce}
                onStartWatchAndScanEchoes={onStartWatchAndScanEchoes}
                onStopWatchAndScanEchoes={onStopWatchAndScanEchoes}
                onOpenRosterScanner={handleOpenRosterScanner}
                onEchoesChanged={setSharedEchoes}
                onNotify={handleNotify}
              />
            )}

            {activeTab === "teams" && (
              <TeamsRosterPage
                catalog={catalog}
                echoes={sharedEchoes}
                requestedSubTab={rosterSubTabRequest.subTab}
                requestedSubTabKey={rosterSubTabRequest.key}
                expandRosterScanner={rosterSubTabRequest.expandScanner}
                expandRosterScannerKey={rosterSubTabRequest.key}
                onListResonatorBuilds={onListResonatorBuilds}
                onUpsertResonatorBuild={onUpsertResonatorBuild}
                onDeleteResonatorBuild={onDeleteResonatorBuild}
                onListTeams={onListTeams}
                onUpsertTeam={onUpsertTeam}
                onDeleteTeam={onDeleteTeam}
                onListEchoes={onListEchoes}
                onEvaluateTeamRotation={onEvaluateTeamRotation}
                onOptimizeTeamEchoes={onOptimizeTeamEchoes}
                onEquipTeamEchoLoadouts={onEquipTeamEchoLoadouts}
                onImportToaCycleJson={handleImportToaCycleJson}
                onResetToaCycle={handleResetToaCycle}
                onExportFullProfileJson={onExportFullProfileJson}
                onImportFullProfileJson={onImportFullProfileJson}
                onOpenAccountRoadmap={handleOpenAccountRoadmap}
                onProfileRestored={handleProfileRestored}
                onEchoesChanged={setSharedEchoes}
                onBuildsChanged={handleBuildsChanged}
                onSendTeamToTelemetry={handleSendTeamToTelemetry}
                onNotify={handleNotify}
              />
            )}

            {activeTab === "optimizer" && (
              <OptimizerHubPage
                catalog={catalog}
                savedBuilds={sharedBuilds}
                echoes={sharedEchoes}
                initialSubTab={optimizerInitialSubTab}
                requestedSubTab={optimizerSubTabRequest.subTab}
                requestedSubTabKey={optimizerSubTabRequest.key}
                requestedRoadmapFocusMemberIds={roadmapFocusRequest.memberIds}
                requestedRoadmapFocusTeamName={roadmapFocusRequest.teamName}
                requestedRoadmapFocusKey={roadmapFocusRequest.key}
                onListEchoes={onListEchoes}
                onListResonatorBuilds={onListResonatorBuilds}
                onListTeams={onListTeams}
                onOptimizeEchoLoadout={onOptimizeEchoLoadout}
                onOptimizeEchoesDps={onOptimizeEchoesDps}
                onEstimateRefarmGains={onEstimateRefarmGains}
                onEquipEchoLoadout={onEquipEchoLoadout}
                onCompareWeaponsAb={onCompareWeaponsAb}
                onEvaluateTeamRotation={onEvaluateTeamRotation}
                onComputeDirectDamage={onComputeDirectDamage}
                onEvaluateWaveplatePriority={onEvaluateWaveplatePriority}
                onGenerateAccountRoadmap={onGenerateAccountRoadmap}
                onEchoesChanged={setSharedEchoes}
                onNotify={handleNotify}
              />
            )}

            {activeTab === "telemetry" && (
              <TelemetryPage
                catalog={catalog}
                activeTeamPreset={telemetryTeamPreset}
                onGetCaptureCapabilities={onGetCaptureCapabilities}
                onListCaptureTargets={onListCaptureTargets}
                onGetCaptureSettings={onGetCaptureSettings}
                onUpdateCaptureSettings={onUpdateCaptureSettings}
                onGetOverlaySettings={onGetOverlaySettings}
                onUpdateOverlaySettings={onUpdateOverlaySettings}
                onHotkeysChanged={setHotkeys}
                onGetKeyboardLayout={onGetKeyboardLayout}
                onSetKeyboardLayout={onSetKeyboardLayout}
                onListCombatRuns={onListCombatRuns}
                onListTeams={onListTeams}
                onRunDemoTelemetrySimulation={onRunDemoTelemetrySimulation}
                onStartLiveTelemetry={onStartLiveTelemetry}
                onStopLiveTelemetry={onStopLiveTelemetry}
                onRunsChanged={handleRunsChanged}
                onNotify={handleNotify}
              />
            )}
          </Suspense>
        </main>

        <DashboardToastStack toasts={toasts} onDismiss={dismissToast} />
      </div>
    </LocalAssetsProvider>
  );
}
