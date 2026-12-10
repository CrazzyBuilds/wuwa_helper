import { listen } from "@tauri-apps/api/event";
import {
  type ChangeEvent,
  type DragEvent,
  type FormEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { EchoCostBadge, ElementIcon, NavIcon, SubstatIcon } from "../../shared/WuWaIcons";
import {
  type Echo,
  type EchoCaptureDiagnosticsResult,
  type EchoCost,
  type EchoScanToastPayload,
  type EchoTriageSummary,
  type FullProfileImportSummary,
  type ImportEchoesSummary,
  type IpcError,
  type ParsedDiscordCard,
  type RuntimeStatus,
  SCANNER_ECHO_DETECTED_EVENT,
  SCANNER_ECHO_TOAST_EVENT,
  SCANNER_STATUS_CHANGED_EVENT,
  type ScannerStatusChangedPayload,
  type StaticCatalogResponse,
  type SubstatRoll,
  deleteEcho,
  exportFullProfileJson,
  exportInventoryJson,
  getRuntimeStatus,
  importEchoesJson,
  importFullProfileJson,
  isTauriRuntime,
  listEchoes,
  parseDiscordCardOcr,
  parseIpcError,
  scanImageBase64DiscordCard,
  scanScreenEchoOnce,
  startWatchAndScanEchoes,
  stopWatchAndScanEchoes,
  testEchoCaptureDiagnostics,
  triageEchoInventory,
  upsertEcho,
} from "../../shared/ipc";
import {
  echoCostValue,
  formatEchoCost,
  formatMainStat,
  formatSubstatRoll,
  getEchoQuantity,
  getMainStatElement,
  getSonataElementClass,
  hasDoubleCrit,
  inferSonataElement,
  isCritSubstat,
} from "../../shared/wuwaHelpers";
import { EchoManualForm } from "./EchoManualForm";
import { EchoTriageSection } from "./EchoTriageSection";

export type InventorySubTabId = "list" | "scan" | "triage";

type EchoSortKey = "none" | "name" | "cost" | "sonata" | "substats" | "double_crit";
type EchoSortDir = "asc" | "desc";

export interface EchoInventoryPageProps {
  catalog?: StaticCatalogResponse | null;
  initialSubTab?: InventorySubTabId;
  requestedSubTab?: InventorySubTabId;
  requestedSubTabKey?: number;
  onListEchoes?: () => Promise<Echo[]>;
  onUpsertEcho?: (echo: Echo) => Promise<void>;
  onDeleteEcho?: (id: string) => Promise<boolean>;
  onTriageEchoInventory?: () => Promise<EchoTriageSummary>;
  onImportEchoesJson?: (rawJson: string) => Promise<ImportEchoesSummary>;
  onExportInventoryJson?: () => Promise<string>;
  onExportFullProfileJson?: () => Promise<string>;
  onImportFullProfileJson?: (jsonPayload: string) => Promise<FullProfileImportSummary>;
  onProfileRestored?: (summary: FullProfileImportSummary) => void;
  onParseDiscordCardOcr?: (rawText: string) => Promise<ParsedDiscordCard>;
  onScanImageBase64DiscordCard?: (imageBase64: string) => Promise<ParsedDiscordCard>;
  onScanScreenEchoOnce?: () => Promise<ParsedDiscordCard>;
  onStartWatchAndScanEchoes?: () => Promise<boolean>;
  onStopWatchAndScanEchoes?: () => Promise<boolean>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onTestEchoCaptureDiagnostics?: () => Promise<EchoCaptureDiagnosticsResult>;
  onOpenRosterScanner?: () => void;
  onEchoesChanged?: (echoes: Echo[]) => void;
  onNotify?: NotifyToastFn;
}

function buildUniqueWarningItems(
  warnings: ReadonlyArray<string>,
): Array<{ key: string; text: string }> {
  const counts = new Map<string, number>();
  return warnings.map((text) => {
    const occurrence = (counts.get(text) ?? 0) + 1;
    counts.set(text, occurrence);
    return { key: `${text}#${occurrence}`, text };
  });
}

function triggerJsonDownload(filename: string, content: string): void {
  if (typeof window === "undefined" || typeof URL.createObjectURL !== "function") {
    return;
  }
  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  URL.revokeObjectURL(url);
}

const SAMPLE_IMPORT_ECHOES_JSON = JSON.stringify(
  {
    schema_version: 1,
    echoes: [
      {
        id: "sample-fenrico-1",
        name: "Reminiscence: Fenrico",
        cost: "Cost4",
        sonata_set: "Dream of the Lost",
        main_stat_kind: "CritDmg",
        main_stat_value: 0.44,
        substats: [
          { kind: "CritRate", value: 0.087 },
          { kind: "CritDmg", value: 0.186 },
          { kind: "AtkPct", value: 0.086 },
          { kind: "SkillDmgPct", value: 0.094 },
          { kind: "EnergyRegen", value: 0.092 },
        ],
        locked_by_resonator: "phrolova",
      },
      {
        id: "sample-tambourinist-2",
        name: "Nightmare: Tambourinist",
        cost: "Cost3",
        sonata_set: "Dream of the Lost",
        main_stat_kind: { ElementalDmg: "Havoc" },
        main_stat_value: 0.3,
        substats: [
          { kind: "CritRate", value: 0.081 },
          { kind: "CritDmg", value: 0.174 },
          { kind: "AtkPct", value: 0.079 },
          { kind: "LiberationDmgPct", value: 0.101 },
          { kind: "FlatHp", value: 430 },
        ],
        locked_by_resonator: "phrolova",
      },
    ],
  },
  null,
  2,
);

const SAMPLE_DISCORD_CREATE_OCR = [
  "Resonator: Phrolova Lv. 90",
  "Weapon: Lethean Elegy R1",
  "",
  "Echo 1: [Cost 4] Reminiscence: Fenrico (Dream of the Lost)",
  "Main: Crit. DMG 44.0%",
  "+ Crit. Rate 8.7%",
  "+ Crit. DMG 18.6%",
  "+ ATK 8.6%",
  "+ Resonance Skill DMG Bonus 9.4%",
  "+ Energy Regen 9.2%",
  "",
  "Echo 2: [Cost 3] Nightmare: Tambourinist (Dream of the Lost)",
  "Main: Havoc DMG Bonus 30.0%",
  "+ Crit. Rate 8.1%",
  "+ Crit. DMG 17.4%",
  "+ ATK 7.9%",
  "+ Resonance Liberation DMG Bonus 10.1%",
  "+ HP 430",
].join("\n");

function readFileAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const commaIdx = result.indexOf(",");
      resolve(commaIdx >= 0 ? result.slice(commaIdx + 1) : result);
    };
    reader.onerror = () => {
      reject(new Error("Impossible de lire le fichier image sélectionné."));
    };
    reader.readAsDataURL(file);
  });
}

const SUPPORTED_OCR_IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/webp"]);

function isSupportedOcrImageFile(file: File): boolean {
  const mime = file.type.trim().toLowerCase();
  if (mime) {
    return SUPPORTED_OCR_IMAGE_TYPES.has(mime);
  }
  return /\.(png|jpe?g|webp)$/i.test(file.name);
}

function fnv1aHex(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, "0");
}

export function buildEchoSignature(echo: Echo): string {
  const sortedSubstats = [...echo.substats]
    .sort((a, b) => a.kind.localeCompare(b.kind) || a.value - b.value)
    .map((roll) => `${roll.kind}:${roll.value.toFixed(4)}`)
    .join(",");

  return [
    echo.name.trim().toLowerCase(),
    echo.cost,
    echo.sonata_set.trim().toLowerCase(),
    JSON.stringify(echo.main_stat_kind),
    echo.main_stat_value.toFixed(4),
    sortedSubstats,
  ].join("|");
}

const PREVIEW_SUBSTAT_LABELS: Record<SubstatRoll["kind"], string> = {
  CritRate: "CR",
  CritDmg: "CD",
  AtkPct: "ATK%",
  HpPct: "HP%",
  DefPct: "DEF%",
  FlatAtk: "ATK",
  FlatHp: "HP",
  FlatDef: "DEF",
  EnergyRegen: "ER",
  BasicDmgPct: "Basic",
  HeavyDmgPct: "Heavy",
  SkillDmgPct: "Skill",
  LiberationDmgPct: "Lib",
};

function formatPreviewSubstat(roll: SubstatRoll): string {
  const label = PREVIEW_SUBSTAT_LABELS[roll.kind];
  if (roll.kind === "FlatAtk" || roll.kind === "FlatHp" || roll.kind === "FlatDef") {
    return `${label} ${Math.round(roll.value)}`;
  }
  return `${label} ${(roll.value * 100).toFixed(1)}%`;
}

function mergeParsedCardsWithDelta(
  existing: ParsedDiscordCard | null,
  incoming: ParsedDiscordCard,
  options?: { normalizeScannedIds?: boolean },
): { merged: ParsedDiscordCard; addedEchoes: Echo[] } {
  const normalizeScannedIds = options?.normalizeScannedIds ?? true;
  const mergedEchoes: Echo[] = [...(existing?.echoes ?? [])];
  const addedEchoes: Echo[] = [];
  const seenSignatureIndex = new Map<string, number>();
  mergedEchoes.forEach((item, index) => {
    seenSignatureIndex.set(buildEchoSignature(item), index);
  });
  const usedIds = new Set(mergedEchoes.map((echo) => echo.id));

  for (const echo of incoming.echoes) {
    const signature = buildEchoSignature(echo);
    const existingIdx = seenSignatureIndex.get(signature);
    if (existingIdx !== undefined) {
      const existingEcho = mergedEchoes[existingIdx];
      const existingQty = getEchoQuantity(existingEcho);
      const incomingQty = getEchoQuantity(echo);
      if (incomingQty > existingQty) {
        const updatedEcho: Echo = { ...existingEcho, quantity: incomingQty };
        mergedEchoes[existingIdx] = updatedEcho;
        addedEchoes.push(updatedEcho);
      }
      continue;
    }

    const needsDeterministicId =
      usedIds.has(echo.id) || (normalizeScannedIds && echo.id.startsWith("discord-echo-"));
    let finalId = echo.id;
    if (needsDeterministicId) {
      const baseId = `scan-${fnv1aHex(signature)}`;
      finalId = baseId;
      let suffix = 2;
      while (usedIds.has(finalId)) {
        finalId = `${baseId}-${suffix}`;
        suffix += 1;
      }
    }

    usedIds.add(finalId);
    const normalizedEcho = finalId === echo.id ? echo : { ...echo, id: finalId };
    seenSignatureIndex.set(signature, mergedEchoes.length);
    mergedEchoes.push(normalizedEcho);
    addedEchoes.push(normalizedEcho);
  }

  return {
    merged: {
      resonator_name: incoming.resonator_name ?? existing?.resonator_name ?? null,
      resonator_level: incoming.resonator_level ?? existing?.resonator_level ?? null,
      weapon_name: incoming.weapon_name ?? existing?.weapon_name ?? null,
      weapon_rank: incoming.weapon_rank ?? existing?.weapon_rank ?? null,
      echoes: mergedEchoes,
      warnings: [...(existing?.warnings ?? []), ...incoming.warnings],
      raw_ocr_text: incoming.raw_ocr_text ?? existing?.raw_ocr_text ?? null,
    },
    addedEchoes,
  };
}

export function mergeParsedCards(
  existing: ParsedDiscordCard | null,
  incoming: ParsedDiscordCard,
  options?: { normalizeScannedIds?: boolean },
): ParsedDiscordCard {
  return mergeParsedCardsWithDelta(existing, incoming, options).merged;
}

export function EchoInventoryPage({
  catalog = null,
  initialSubTab = "list",
  requestedSubTab,
  requestedSubTabKey = 0,
  onListEchoes = listEchoes,
  onUpsertEcho = upsertEcho,
  onDeleteEcho = deleteEcho,
  onTriageEchoInventory = triageEchoInventory,
  onImportEchoesJson = importEchoesJson,
  onExportInventoryJson = exportInventoryJson,
  onExportFullProfileJson = exportFullProfileJson,
  onImportFullProfileJson = importFullProfileJson,
  onProfileRestored,
  onParseDiscordCardOcr = parseDiscordCardOcr,
  onScanImageBase64DiscordCard = scanImageBase64DiscordCard,
  onScanScreenEchoOnce = scanScreenEchoOnce,
  onStartWatchAndScanEchoes = startWatchAndScanEchoes,
  onStopWatchAndScanEchoes = stopWatchAndScanEchoes,
  onGetRuntimeStatus = getRuntimeStatus,
  onTestEchoCaptureDiagnostics = testEchoCaptureDiagnostics,
  onOpenRosterScanner,
  onEchoesChanged,
  onNotify,
}: EchoInventoryPageProps) {
  const [activeSubTab, setActiveSubTab] = useState<InventorySubTabId>(
    requestedSubTab ?? initialSubTab,
  );

  useEffect(() => {
    if (requestedSubTab && requestedSubTabKey > 0) {
      setActiveSubTab(requestedSubTab);
    }
  }, [requestedSubTab, requestedSubTabKey]);
  const [echoes, setEchoes] = useState<Echo[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [inventoryError, setInventoryError] = useState<IpcError | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [sortKey, setSortKey] = useState<EchoSortKey>("none");
  const [sortDir, setSortDir] = useState<EchoSortDir>("asc");

  const [isAddModalOpen, setIsAddModalOpen] = useState(false);
  const [editingEcho, setEditingEcho] = useState<Echo | null>(null);
  const [incompleteQueueIds, setIncompleteQueueIds] = useState<string[] | null>(null);
  const isEchoModalOpen = isAddModalOpen || editingEcho !== null;

  const [searchQuery, setSearchQuery] = useState("");
  const [filterCost, setFilterCost] = useState<"" | EchoCost>("");
  const [filterSonata, setFilterSonata] = useState("");
  const [filterResonator, setFilterResonator] = useState("");
  const [filterIncompleteOnly, setFilterIncompleteOnly] = useState(false);

  const [rawJson, setRawJson] = useState("");
  const [isImportingJson, setIsImportingJson] = useState(false);
  const [importSummary, setImportSummary] = useState<ImportEchoesSummary | null>(null);
  const [importError, setImportError] = useState<IpcError | null>(null);

  const [discordText, setDiscordText] = useState("");
  const [isParsingOcr, setIsParsingOcr] = useState(false);
  const [isScanningImage, setIsScanningImage] = useState(false);
  const [imageScanProgress, setImageScanProgress] = useState<{
    current: number;
    total: number;
  } | null>(null);
  const [isDropzoneActive, setIsDropzoneActive] = useState(false);
  const [batchImageSummary, setBatchImageSummary] = useState<string | null>(null);
  const [isScanningScreen, setIsScanningScreen] = useState(false);
  const [isWatchScanning, setIsWatchScanning] = useState(false);
  const [isTogglingWatchScan, setIsTogglingWatchScan] = useState(false);
  const [watchScanStats, setWatchScanStats] = useState<{ saved: number; duplicates: number }>({
    saved: 0,
    duplicates: 0,
  });
  const [isTestingEchoDiag, setIsTestingEchoDiag] = useState(false);
  const [echoDiag, setEchoDiag] = useState<EchoCaptureDiagnosticsResult | null>(null);
  const [echoDiagError, setEchoDiagError] = useState<IpcError | null>(null);
  const [autoImportScanned, setAutoImportScanned] = useState(true);
  const [isImportingOcr, setIsImportingOcr] = useState(false);
  const [parsedCard, setParsedCard] = useState<ParsedDiscordCard | null>(null);
  const [ocrError, setOcrError] = useState<IpcError | null>(null);

  const parsedCardRef = useRef<ParsedDiscordCard | null>(null);
  const autoImportRef = useRef(autoImportScanned);
  autoImportRef.current = autoImportScanned;

  const updateParsedCard = useCallback((next: ParsedDiscordCard | null) => {
    parsedCardRef.current = next;
    setParsedCard(next);
  }, []);

  const [exportedJson, setExportedJson] = useState<string | null>(null);
  const [isExporting, setIsExporting] = useState(false);
  const [isCopyingJson, setIsCopyingJson] = useState(false);
  const [exportCopyFeedback, setExportCopyFeedback] = useState<string | null>(null);

  const [profileJson, setProfileJson] = useState("");
  const [isExportingProfile, setIsExportingProfile] = useState(false);
  const [isImportingProfile, setIsImportingProfile] = useState(false);
  const [profileImportSummary, setProfileImportSummary] = useState<FullProfileImportSummary | null>(
    null,
  );
  const [profileError, setProfileError] = useState<IpcError | null>(null);

  const refreshEchoesList = useCallback(async (): Promise<Echo[] | null> => {
    setIsLoading(true);
    setInventoryError(null);
    try {
      const items = await onListEchoes();
      setEchoes(items);
      onEchoesChanged?.(items);
      return items;
    } catch (err) {
      setInventoryError(parseIpcError(err));
      return null;
    } finally {
      setIsLoading(false);
    }
  }, [onEchoesChanged, onListEchoes]);

  const refreshEchoes = useCallback(async (): Promise<void> => {
    await refreshEchoesList();
  }, [refreshEchoesList]);

  const ingestScannedCard = useCallback(
    async (incoming: ParsedDiscordCard, source: "manual_f10" | "passive_event") => {
      const { merged, addedEchoes } = mergeParsedCardsWithDelta(parsedCardRef.current, incoming);
      updateParsedCard(merged);

      if (incoming.echoes.length === 0) {
        setStatusMessage(
          "Scan F10 : aucun Écho détecté dans la zone capturée — vérifiez les avertissements ou le texte OCR brut ci-dessous.",
        );
        return;
      }

      // Passive events from backend global F10 and Watch & Scan are already deduplicated and
      // persisted directly to SQLite by Rust, so we only refresh the inventory list here.
      if (source === "passive_event") {
        await refreshEchoes();
        return;
      }

      if (autoImportRef.current) {
        if (addedEchoes.length === 0) {
          setStatusMessage("Écho déjà présent dans l'aperçu (doublon ignoré).");
          return;
        }

        let importedCount = 0;
        try {
          for (const echo of addedEchoes) {
            await onUpsertEcho(echo);
            importedCount += 1;
          }
          const scanSuccessMsg =
            importedCount === 1
              ? "1 écho scanné et ajouté à l'inventaire !"
              : `${importedCount} échos scannés et ajoutés à l'inventaire !`;
          setStatusMessage(scanSuccessMsg);
          onNotify?.({
            tone: "success",
            title: "Scan F10 enregistré",
            detail: scanSuccessMsg,
          });
        } catch (err) {
          setOcrError(parseIpcError(err));
          if (importedCount > 0) {
            setStatusMessage(
              `Import auto partiel : ${importedCount}/${addedEchoes.length} écho(s) ajouté(s) avant l'erreur.`,
            );
          }
        } finally {
          if (importedCount > 0) {
            await refreshEchoes();
          }
        }
        return;
      }

      if (source === "manual_f10") {
        setStatusMessage(
          `Scan écran F10 terminé (${incoming.echoes.length} écho(s) détecté(s)) — vérifiez l'aperçu ci-dessous.`,
        );
      } else {
        setStatusMessage(
          `Scanner passif : ${incoming.echoes.length} nouvel(s) écho(s) détecté(s) — cliquez sur « Importer ces échos ».`,
        );
      }
    },
    [onNotify, onUpsertEcho, refreshEchoes, updateParsedCard],
  );

  useEffect(() => {
    void refreshEchoes();
  }, [refreshEchoes]);

  useEffect(() => {
    let cancelled = false;
    onGetRuntimeStatus()
      .then((status) => {
        if (!cancelled) {
          setIsWatchScanning(status.active_watch_scanner === "echoes");
        }
      })
      .catch(() => {
        // Keep idle default if runtime status query fails.
      });
    return () => {
      cancelled = true;
    };
  }, [onGetRuntimeStatus]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenDetected: (() => void) | null = null;
    let unlistenToast: (() => void) | null = null;
    let unlistenScannerStatus: (() => void) | null = null;

    void listen<ParsedDiscordCard>(SCANNER_ECHO_DETECTED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      void ingestScannedCard(event.payload, "passive_event");
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenDetected = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside Tauri runtime.
      });

    void listen<EchoScanToastPayload>(SCANNER_ECHO_TOAST_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      const toast = event.payload;
      if (toast.source === "watch_scan") {
        setWatchScanStats((prev) => ({
          saved: prev.saved + toast.saved_count,
          duplicates: prev.duplicates + toast.duplicate_count,
        }));
      }
      setStatusMessage(`${toast.title} — ${toast.detail}`);
      if (toast.saved_count > 0) {
        void refreshEchoes();
      }
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenToast = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside Tauri runtime.
      });

    void listen<ScannerStatusChangedPayload>(SCANNER_STATUS_CHANGED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      setIsWatchScanning(Boolean(event.payload.active) && event.payload.kind === "echoes");
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenScannerStatus = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside Tauri runtime.
      });

    return () => {
      cancelled = true;
      unlistenDetected?.();
      unlistenToast?.();
      unlistenScannerStatus?.();
    };
  }, [ingestScannedCard, refreshEchoes]);

  useEffect(() => {
    if (!isEchoModalOpen) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) {
        return;
      }
      if (event.key === "Escape") {
        setIsAddModalOpen(false);
        setEditingEcho(null);
        setIncompleteQueueIds(null);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [isEchoModalOpen]);

  const incompleteEchoes = useMemo(
    () => echoes.filter((echo) => echo.substats.length < 5),
    [echoes],
  );
  const incompleteCount = incompleteEchoes.length;

  const handleOpenAddModal = () => {
    setStatusMessage(null);
    setEditingEcho(null);
    setIncompleteQueueIds(null);
    setIsAddModalOpen(true);
  };

  const handleStartEdit = (echo: Echo) => {
    setStatusMessage(null);
    setConfirmDeleteId(null);
    setIsAddModalOpen(false);
    setIncompleteQueueIds(
      echo.substats.length < 5 ? incompleteEchoes.map((item) => item.id) : null,
    );
    setEditingEcho({ ...echo, quantity: getEchoQuantity(echo) });
  };

  const handleStartIncompleteQueue = () => {
    if (incompleteEchoes.length === 0) {
      return;
    }
    setStatusMessage(null);
    setIsAddModalOpen(false);
    setFilterIncompleteOnly(true);
    setIncompleteQueueIds(incompleteEchoes.map((item) => item.id));
    setEditingEcho({ ...incompleteEchoes[0], quantity: getEchoQuantity(incompleteEchoes[0]) });
  };

  const handleCancelEdit = useCallback(() => {
    setIsAddModalOpen(false);
    setEditingEcho(null);
    setIncompleteQueueIds(null);
  }, []);

  const handleClearStatus = useCallback(() => {
    setStatusMessage(null);
  }, []);

  const handleManualEchoSaved = useCallback(
    async (payload: Echo, wasEditing: boolean) => {
      setStatusMessage(
        wasEditing
          ? `Écho « ${payload.name} » (${payload.id}) mis à jour dans l'inventaire.`
          : `Écho « ${payload.name} » (${payload.id}) enregistré dans l'inventaire.`,
      );
      onNotify?.({
        tone: "success",
        title: wasEditing ? "Écho mis à jour" : "Écho enregistré",
        detail: `${payload.name} · ${payload.sonata_set}`,
      });
      await refreshEchoes();
    },
    [onNotify, refreshEchoes],
  );

  const handleSaveAndNextIncomplete = useCallback(
    async (payload: Echo) => {
      const refreshed = await refreshEchoesList();
      const updatedPool =
        refreshed ?? echoes.map((item) => (item.id === payload.id ? payload : item));
      const remainingIncomplete = updatedPool.filter((item) => item.substats.length < 5);

      const queue = incompleteQueueIds ?? incompleteEchoes.map((item) => item.id);
      const currentIdx = queue.indexOf(payload.id);

      let nextEcho: Echo | undefined;
      if (currentIdx >= 0) {
        for (const candidateId of queue.slice(currentIdx + 1)) {
          const found = remainingIncomplete.find((item) => item.id === candidateId);
          if (found) {
            nextEcho = found;
            break;
          }
        }
      }
      if (!nextEcho) {
        nextEcho = remainingIncomplete.find((item) => item.id !== payload.id);
      }

      if (nextEcho) {
        setEditingEcho({ ...nextEcho, quantity: getEchoQuantity(nextEcho) });
        setStatusMessage(`Écho « ${payload.name} » enregistré — passage à « ${nextEcho.name} ».`);
        onNotify?.({
          tone: "success",
          title: "Écho complété",
          detail: `${payload.name} → suivant : ${nextEcho.name}`,
        });
      } else {
        setEditingEcho(null);
        setIncompleteQueueIds(null);
        setStatusMessage(
          `Écho « ${payload.name} » enregistré — tous les échos incomplets ont été corrigés !`,
        );
        onNotify?.({
          tone: "success",
          title: "Tous les échos complétés",
          detail: payload.name,
        });
      }
    },
    [echoes, incompleteEchoes, incompleteQueueIds, onNotify, refreshEchoesList],
  );

  const incompleteQueueMeta = useMemo(() => {
    if (!editingEcho) {
      return null;
    }
    const queueIds =
      incompleteQueueIds ??
      (editingEcho.substats.length < 5 ? incompleteEchoes.map((item) => item.id) : null);
    if (!queueIds || queueIds.length === 0) {
      return null;
    }
    const currentIndex = queueIds.indexOf(editingEcho.id);
    if (currentIndex === -1) {
      return null;
    }
    const hasNext = incompleteEchoes.some((item) => item.id !== editingEcho.id);
    return {
      position: currentIndex + 1,
      total: queueIds.length,
      hasNext,
    };
  }, [editingEcho, incompleteEchoes, incompleteQueueIds]);

  const handleDelete = async (echo: Echo) => {
    setDeletingId(echo.id);
    setInventoryError(null);
    setStatusMessage(null);
    try {
      const deleted = await onDeleteEcho(echo.id);
      if (deleted) {
        if (editingEcho?.id === echo.id) {
          handleCancelEdit();
        }
        setStatusMessage(`Écho « ${echo.name} » supprimé.`);
        onNotify?.({
          tone: "info",
          title: "Écho supprimé",
          detail: echo.name,
        });
      }
      await refreshEchoes();
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setDeletingId(null);
      setConfirmDeleteId(null);
    }
  };

  const handleJsonFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const file = input.files?.[0];
    if (!file) {
      return;
    }
    try {
      const text = await file.text();
      setRawJson(text);
      setImportError(null);
    } catch (err) {
      setImportError(parseIpcError(err));
    } finally {
      input.value = "";
    }
  };

  const handleImportJson = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setImportError(null);
    setImportSummary(null);
    setStatusMessage(null);

    if (!rawJson.trim()) {
      setImportError({
        code: "INVALID_INPUT",
        message: "Collez un payload JSON ou sélectionnez un fichier .json avant d'importer.",
      });
      return;
    }

    setIsImportingJson(true);
    try {
      const summary = await onImportEchoesJson(rawJson);
      setImportSummary(summary);
      onNotify?.({
        tone: "success",
        title: "Import JSON terminé",
        detail: `${summary.imported_count} écho(s) (${summary.source_format})`,
      });
      await refreshEchoes();
    } catch (err) {
      setImportError(parseIpcError(err));
    } finally {
      setIsImportingJson(false);
    }
  };

  const handleParseDiscordCard = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setOcrError(null);
    updateParsedCard(null);
    setStatusMessage(null);

    if (!discordText.trim()) {
      setOcrError({
        code: "INVALID_INPUT",
        message: "Collez le texte OCR d'une carte Discord /create avant d'analyser.",
      });
      return;
    }

    setIsParsingOcr(true);
    try {
      const parsed = await onParseDiscordCardOcr(discordText);
      updateParsedCard(parsed);
    } catch (err) {
      setOcrError(parseIpcError(err));
    } finally {
      setIsParsingOcr(false);
    }
  };

  const processDiscordImageFiles = async (rawFiles: File[]) => {
    if (rawFiles.length === 0) {
      return;
    }

    const validFiles: File[] = [];
    const skippedWarnings: string[] = [];
    for (const file of rawFiles) {
      if (isSupportedOcrImageFile(file)) {
        validFiles.push(file);
      } else {
        skippedWarnings.push(`Fichier ignoré (format non supporté) : ${file.name}`);
      }
    }

    if (validFiles.length === 0) {
      setOcrError({
        code: "INVALID_INPUT",
        message: "Aucun fichier image PNG, JPEG ou WebP valide sélectionné.",
      });
      return;
    }

    setOcrError(null);
    setStatusMessage(null);
    setBatchImageSummary(null);
    setIsScanningImage(true);

    let workingCard: ParsedDiscordCard | null = parsedCardRef.current;
    let analyzedCount = 0;
    let totalNewEchoes = 0;
    const perFileErrors: string[] = [];
    const isMultiFile = validFiles.length > 1;

    try {
      for (let idx = 0; idx < validFiles.length; idx += 1) {
        const file = validFiles[idx];
        setImageScanProgress({ current: idx + 1, total: validFiles.length });
        try {
          const base64 = await readFileAsBase64(file);
          const parsed = await onScanImageBase64DiscordCard(base64);
          const normalizedCard: ParsedDiscordCard = isMultiFile
            ? {
                ...parsed,
                warnings: parsed.warnings.map((warning) => `[${file.name}] ${warning}`),
              }
            : parsed;
          const { merged, addedEchoes } = mergeParsedCardsWithDelta(workingCard, normalizedCard);
          workingCard = merged;
          updateParsedCard(merged);
          analyzedCount += 1;
          totalNewEchoes += addedEchoes.length;
        } catch (err) {
          const parsedErr = parseIpcError(err);
          perFileErrors.push(`${file.name} (${parsedErr.code}) : ${parsedErr.message}`);
        }
      }

      const trailingWarnings = [...skippedWarnings, ...perFileErrors];
      if (trailingWarnings.length > 0 && workingCard) {
        workingCard = {
          ...workingCard,
          warnings: [...workingCard.warnings, ...trailingWarnings],
        };
        updateParsedCard(workingCard);
      }

      if (perFileErrors.length > 0) {
        setOcrError({
          code: analyzedCount === 0 ? "OCR_IMAGE_ERROR" : "OCR_PARTIAL_ERROR",
          message:
            analyzedCount === 0
              ? perFileErrors.join(" ; ")
              : `${perFileErrors.length} image(s) en erreur : ${perFileErrors.join(" ; ")}`,
        });
      }

      if (analyzedCount > 0) {
        const errorSuffix = perFileErrors.length > 0 ? ` · ${perFileErrors.length} erreur(s)` : "";
        const summaryText = `${analyzedCount} image(s) analysée(s) — ${totalNewEchoes} nouvel(s) écho(s) détecté(s)${errorSuffix}`;
        setBatchImageSummary(summaryText);
        setStatusMessage(summaryText);
      }
    } finally {
      setIsScanningImage(false);
      setImageScanProgress(null);
    }
  };

  const handleDiscordImageFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const files = input.files ? Array.from(input.files) : [];
    if (files.length === 0) {
      return;
    }
    try {
      await processDiscordImageFiles(files);
    } finally {
      input.value = "";
    }
  };

  const handleDiscordImageDragOver = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    if (!isScanningImage && !isDropzoneActive) {
      setIsDropzoneActive(true);
    }
  };

  const handleDiscordImageDragLeave = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    const related = event.relatedTarget as Node | null;
    if (!event.currentTarget.contains(related)) {
      setIsDropzoneActive(false);
    }
  };

  const handleDiscordImageDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    setIsDropzoneActive(false);
    if (isScanningImage) {
      return;
    }
    const droppedFiles = event.dataTransfer?.files ? Array.from(event.dataTransfer.files) : [];
    if (droppedFiles.length > 0) {
      void processDiscordImageFiles(droppedFiles);
    }
  };

  const handleScanScreenOnce = async () => {
    setOcrError(null);
    setStatusMessage(null);
    setIsScanningScreen(true);
    try {
      const parsed = await onScanScreenEchoOnce();
      await ingestScannedCard(parsed, "manual_f10");
    } catch (err) {
      setOcrError(parseIpcError(err));
    } finally {
      setIsScanningScreen(false);
    }
  };

  const handleToggleWatchAndScan = async () => {
    setOcrError(null);
    setStatusMessage(null);
    setIsTogglingWatchScan(true);
    try {
      if (!isWatchScanning) {
        const started = await onStartWatchAndScanEchoes();
        if (started) {
          setIsWatchScanning(true);
          setWatchScanStats({ saved: 0, duplicates: 0 });
          setStatusMessage(
            "Watch & Scan Passif activé : parcourez vos Échos en jeu, les nouveaux seront enregistrés et dédupliqués automatiquement.",
          );
        } else {
          setIsWatchScanning(false);
          setOcrError({
            code: "SCANNER_BUSY",
            message:
              "Un autre Watch & Scan passif ou une capture de télémétrie live est déjà actif. Arrêtez-le d'abord.",
          });
        }
      } else {
        await onStopWatchAndScanEchoes();
        setIsWatchScanning(false);
        setStatusMessage("Watch & Scan Passif arrêté.");
      }
    } catch (err) {
      setOcrError(parseIpcError(err));
      setIsWatchScanning(false);
    } finally {
      setIsTogglingWatchScan(false);
    }
  };

  const handleTestEchoCaptureDiagnostics = async () => {
    setEchoDiagError(null);
    setIsTestingEchoDiag(true);
    try {
      const diag = await onTestEchoCaptureDiagnostics();
      setEchoDiag(diag);
    } catch (err) {
      setEchoDiagError(parseIpcError(err));
    } finally {
      setIsTestingEchoDiag(false);
    }
  };

  const handleImportParsedCardEchoes = async () => {
    if (!parsedCard || parsedCard.echoes.length === 0) {
      return;
    }
    let importedCount = 0;
    setOcrError(null);
    setStatusMessage(null);
    setIsImportingOcr(true);
    try {
      for (const echo of parsedCard.echoes) {
        await onUpsertEcho(echo);
        importedCount += 1;
      }
      setStatusMessage(`${importedCount} écho(s) importé(s) depuis la carte Discord dans SQLite.`);
      onNotify?.({
        tone: "success",
        title: "Échos importés",
        detail: `${importedCount} écho(s) depuis la carte Discord`,
      });
    } catch (err) {
      setOcrError(parseIpcError(err));
      if (importedCount > 0) {
        setStatusMessage(
          `Import partiel : ${importedCount}/${parsedCard.echoes.length} écho(s) enregistré(s) avant l'erreur.`,
        );
      }
    } finally {
      if (importedCount > 0) {
        await refreshEchoes();
      }
      setIsImportingOcr(false);
    }
  };

  const handleExportJson = async () => {
    setInventoryError(null);
    setStatusMessage(null);
    setExportCopyFeedback(null);
    setIsExporting(true);
    try {
      const snapshot = await onExportInventoryJson();
      setExportedJson(snapshot);
      triggerJsonDownload("wuwa-helper-inventory.json", snapshot);
      setStatusMessage("Export JSON généré (wuwa-helper-inventory.json).");
      onNotify?.({
        tone: "success",
        title: "Inventaire exporté",
        detail: "wuwa-helper-inventory.json",
      });
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setIsExporting(false);
    }
  };

  const handleCopyExportedJson = async () => {
    setInventoryError(null);
    setStatusMessage(null);
    setExportCopyFeedback(null);
    setIsCopyingJson(true);
    try {
      const snapshot = exportedJson ?? (await onExportInventoryJson());
      setExportedJson(snapshot);

      let copied = false;
      if (
        typeof navigator !== "undefined" &&
        typeof navigator.clipboard?.writeText === "function"
      ) {
        try {
          await navigator.clipboard.writeText(snapshot);
          copied = true;
        } catch {
          copied = false;
        }
      }

      if (copied) {
        setExportCopyFeedback("JSON copié dans le presse-papiers !");
        setStatusMessage("Export JSON copié dans le presse-papiers.");
        onNotify?.({
          tone: "success",
          title: "JSON copié",
          detail: "L'export d'inventaire a été copié dans le presse-papiers.",
        });
      } else {
        setExportCopyFeedback(
          "Presse-papiers indisponible : utilisez la zone sélectionnable ci-dessous (Ctrl+A puis Ctrl+C).",
        );
        setStatusMessage("Aperçu JSON prêt ci-dessous pour copie manuelle.");
      }
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setIsCopyingJson(false);
    }
  };

  const handleLoadSampleJson = () => {
    setRawJson(SAMPLE_IMPORT_ECHOES_JSON);
    setImportError(null);
    setImportSummary(null);
    setStatusMessage(
      "Exemple JSON (2 Échos wuwa_helper_v1) chargé — cliquez sur « Importer JSON » pour tester.",
    );
  };

  const handleLoadSampleDiscord = () => {
    setDiscordText(SAMPLE_DISCORD_CREATE_OCR);
    setOcrError(null);
    setStatusMessage(
      "Exemple Discord /create chargé — cliquez sur « Analyser la carte Discord » pour prévisualiser.",
    );
  };

  const handleExportFullProfile = async () => {
    setProfileError(null);
    setStatusMessage(null);
    setIsExportingProfile(true);
    try {
      const snapshot = await onExportFullProfileJson();
      setExportedJson(snapshot);
      triggerJsonDownload("wuwa-helper-profile.json", snapshot);
      setStatusMessage("Sauvegarde complète exportée (wuwa-helper-profile.json).");
      onNotify?.({
        tone: "success",
        title: "Profil complet exporté",
        detail: "wuwa-helper-profile.json",
      });
    } catch (err) {
      setProfileError(parseIpcError(err));
    } finally {
      setIsExportingProfile(false);
    }
  };

  const handleProfileFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const file = input.files?.[0];
    if (!file) {
      return;
    }
    try {
      const text = await file.text();
      setProfileJson(text);
      setProfileError(null);
    } catch (err) {
      setProfileError(parseIpcError(err));
    } finally {
      input.value = "";
    }
  };

  const handleImportFullProfile = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setProfileError(null);
    setProfileImportSummary(null);
    setStatusMessage(null);

    if (!profileJson.trim()) {
      setProfileError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un fichier de profil .json ou collez le JSON avant d'importer.",
      });
      return;
    }

    setIsImportingProfile(true);
    try {
      const summary = await onImportFullProfileJson(profileJson);
      setProfileImportSummary(summary);
      const restoredDetail = `${summary.imported_echoes} écho(s), ${summary.imported_builds} build(s), ${summary.imported_teams} équipe(s)`;
      setStatusMessage(`Profil complet restauré : ${restoredDetail}.`);
      onNotify?.({
        tone: "success",
        title: "Profil complet restauré",
        detail: restoredDetail,
      });
      await refreshEchoes();
      onProfileRestored?.(summary);
    } catch (err) {
      setProfileError(parseIpcError(err));
    } finally {
      setIsImportingProfile(false);
    }
  };

  const sonataOptions = catalog?.sonata_sets ?? [];

  const availableFilterSonatas = useMemo(() => {
    const names = new Set<string>();
    for (const set of sonataOptions) {
      names.add(set.name);
    }
    for (const echo of echoes) {
      if (echo.sonata_set.trim()) {
        names.add(echo.sonata_set);
      }
    }
    return [...names].sort((a, b) => a.localeCompare(b));
  }, [echoes, sonataOptions]);

  const availableFilterResonators = useMemo(() => {
    const owners = new Map<string, string>();
    for (const res of catalog?.resonators ?? []) {
      owners.set(res.id.toLowerCase(), res.id);
    }
    for (const echo of echoes) {
      const locked = echo.locked_by_resonator?.trim();
      if (locked && !owners.has(locked.toLowerCase())) {
        owners.set(locked.toLowerCase(), locked);
      }
    }
    return [...owners.values()].sort((a, b) => a.localeCompare(b));
  }, [catalog?.resonators, echoes]);

  const hasActiveFilters =
    searchQuery.trim() !== "" ||
    filterCost !== "" ||
    filterSonata !== "" ||
    filterResonator !== "" ||
    filterIncompleteOnly;

  const filteredEchoes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return echoes.filter((echo) => {
      if (filterIncompleteOnly && echo.substats.length >= 5) {
        return false;
      }
      if (
        q &&
        !echo.name.toLowerCase().includes(q) &&
        !echo.sonata_set.toLowerCase().includes(q) &&
        !echo.id.toLowerCase().includes(q)
      ) {
        return false;
      }
      if (filterCost && echo.cost !== filterCost) {
        return false;
      }
      if (filterSonata && echo.sonata_set.toLowerCase() !== filterSonata.toLowerCase()) {
        return false;
      }
      if (filterResonator === "__unlocked__") {
        if (echo.locked_by_resonator !== null) {
          return false;
        }
      } else if (filterResonator) {
        const locked = echo.locked_by_resonator?.trim().toLowerCase() ?? "";
        const targetLower = filterResonator.trim().toLowerCase();
        const catalogRes = catalog?.resonators.find((r) => r.id.toLowerCase() === targetLower);
        const matchesId = locked === targetLower;
        const matchesName = catalogRes ? locked === catalogRes.name.toLowerCase() : false;
        if (!matchesId && !matchesName) {
          return false;
        }
      }
      return true;
    });
  }, [
    catalog?.resonators,
    echoes,
    filterCost,
    filterIncompleteOnly,
    filterResonator,
    filterSonata,
    searchQuery,
  ]);

  const totalEchoUnits = useMemo(
    () => echoes.reduce((sum, echo) => sum + getEchoQuantity(echo), 0),
    [echoes],
  );

  const filteredEchoUnits = useMemo(
    () => filteredEchoes.reduce((sum, echo) => sum + getEchoQuantity(echo), 0),
    [filteredEchoes],
  );

  const handleToggleSort = (key: Exclude<EchoSortKey, "none">) => {
    if (sortKey === key) {
      setSortDir((prev) => (prev === "asc" ? "desc" : "asc"));
      return;
    }
    setSortKey(key);
    setSortDir(key === "name" || key === "sonata" ? "asc" : "desc");
  };

  const sortedEchoes = useMemo(() => {
    if (sortKey === "none") {
      return filteredEchoes;
    }
    const dirFactor = sortDir === "asc" ? 1 : -1;
    const countCritSubstats = (echo: Echo): number =>
      echo.substats.reduce((acc, roll) => acc + (isCritSubstat(roll.kind) ? 1 : 0), 0);

    return [...filteredEchoes].sort((a, b) => {
      let cmp = 0;
      switch (sortKey) {
        case "name":
          cmp = a.name.localeCompare(b.name);
          break;
        case "cost":
          cmp = echoCostValue(a.cost) - echoCostValue(b.cost);
          break;
        case "sonata":
          cmp = a.sonata_set.localeCompare(b.sonata_set);
          break;
        case "substats":
          cmp = a.substats.length - b.substats.length;
          break;
        case "double_crit":
          cmp =
            (hasDoubleCrit(a) ? 1 : 0) - (hasDoubleCrit(b) ? 1 : 0) ||
            countCritSubstats(a) - countCritSubstats(b) ||
            a.substats.length - b.substats.length;
          break;
      }
      if (cmp !== 0) {
        return cmp * dirFactor;
      }
      return a.name.localeCompare(b.name) || a.id.localeCompare(b.id);
    });
  }, [filteredEchoes, sortDir, sortKey]);

  const getSortIndicator = (key: Exclude<EchoSortKey, "none">): string => {
    if (sortKey !== key) {
      return "↕";
    }
    return sortDir === "asc" ? "↑" : "↓";
  };

  const getAriaSort = (key: Exclude<EchoSortKey, "none">): "ascending" | "descending" | "none" => {
    if (sortKey !== key) {
      return "none";
    }
    return sortDir === "asc" ? "ascending" : "descending";
  };

  const resetFilters = () => {
    setSearchQuery("");
    setFilterCost("");
    setFilterSonata("");
    setFilterResonator("");
    setFilterIncompleteOnly(false);
  };

  return (
    <div className="page-stack">
      <div
        className="subtab-bar"
        role="tablist"
        aria-label="Sections Inventaire"
        data-testid="inventory-subtab-bar"
      >
        <button
          id="inventory-subtab-list"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "list"}
          aria-controls="inventory-subpanel-list"
          className={`subtab-button ${activeSubTab === "list" ? "subtab-button--active" : ""}`}
          data-testid="inventory-subtab-list"
          onClick={() => setActiveSubTab("list")}
        >
          <span>Mes Échos ({echoes.length})</span>
          {incompleteCount > 0 && (
            <span
              className="subtab-badge subtab-badge--warn"
              data-testid="inventory-subtab-incomplete-badge"
              title={`${incompleteCount} écho(s) incomplet(s) (< 5 substats)`}
            >
              {incompleteCount}
            </span>
          )}
        </button>

        <button
          id="inventory-subtab-scan"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "scan"}
          aria-controls="inventory-subpanel-scan"
          className={`subtab-button ${activeSubTab === "scan" ? "subtab-button--active" : ""}`}
          data-testid="inventory-subtab-scan"
          onClick={() => setActiveSubTab("scan")}
        >
          <span>Scan &amp; Import</span>
          {isWatchScanning && (
            <span className="subtab-badge" data-testid="inventory-subtab-watch-badge">
              Actif
            </span>
          )}
        </button>

        <button
          id="inventory-subtab-triage"
          type="button"
          role="tab"
          aria-selected={activeSubTab === "triage"}
          aria-controls="inventory-subpanel-triage"
          className={`subtab-button ${activeSubTab === "triage" ? "subtab-button--active" : ""}`}
          data-testid="inventory-subtab-triage"
          onClick={() => setActiveSubTab("triage")}
        >
          <span>Tri &amp; Data Merge</span>
        </button>
      </div>

      {statusMessage && (
        <div className="success-banner" aria-live="polite">
          {statusMessage}
        </div>
      )}

      {inventoryError && (
        <div className="error-banner" role="alert">
          <span className="error-code">{inventoryError.code}</span>
          <span>{inventoryError.message}</span>
        </div>
      )}

      {activeSubTab === "list" && (
        <div
          id="inventory-subpanel-list"
          role="tabpanel"
          aria-labelledby="inventory-subtab-list"
          className="page-stack"
        >
          <section className="card card-wide" aria-labelledby="inventory-list-heading">
            <div className="section-header-row">
              <div>
                <h2
                  id="inventory-list-heading"
                  className="card-title"
                  data-testid="echo-inventory-heading"
                >
                  Inventaire d'Échos (
                  {totalEchoUnits > echoes.length
                    ? `${echoes.length} entrées · ${totalEchoUnits} au total`
                    : echoes.length}
                  )
                </h2>
                <p className="card-description">
                  Échos locaux SQLite : filtrez, triez ou complétez vos pièces en un clic.
                </p>
              </div>

              <div className="action-group">
                <button
                  type="button"
                  className="btn btn-primary"
                  data-testid="open-add-echo-modal-btn"
                  onClick={handleOpenAddModal}
                >
                  + Ajouter un Écho
                </button>
                <button
                  type="button"
                  className="btn"
                  data-testid="switch-to-scan-tab-btn"
                  onClick={() => setActiveSubTab("scan")}
                >
                  Scanner / Importer
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => void refreshEchoes()}
                  disabled={isLoading}
                >
                  {isLoading ? "Actualisation..." : "Actualiser"}
                </button>
              </div>
            </div>

            {incompleteCount > 0 && (
              <div className="incomplete-echo-banner" data-testid="incomplete-echo-banner">
                <span>
                  <strong>
                    {incompleteCount === 1
                      ? "1 écho incomplet"
                      : `${incompleteCount} échos incomplets`}
                  </strong>{" "}
                  (&lt; 5 substats) dans votre inventaire — complétez leurs substats rapidement à la
                  chaîne.
                </span>
                <button
                  type="button"
                  className="btn btn-sm btn-amber"
                  data-testid="fix-incomplete-echoes-btn"
                  onClick={handleStartIncompleteQueue}
                >
                  {incompleteCount === 1
                    ? "Corriger 1 écho incomplet"
                    : `Corriger les ${incompleteCount} échos incomplets`}
                </button>
              </div>
            )}

            {echoes.length > 0 && (
              <div className="echo-filter-bar" data-testid="echo-filter-bar">
                <div className="form-grid">
                  <div className="field">
                    <label htmlFor="echo-filter-search">Rechercher (nom / Sonata)</label>
                    <input
                      id="echo-filter-search"
                      type="search"
                      placeholder="ex. Jue, Dream of the Lost..."
                      value={searchQuery}
                      onChange={(e) => setSearchQuery(e.target.value)}
                    />
                  </div>

                  <div className="field">
                    <label htmlFor="echo-filter-cost">Coût</label>
                    <select
                      id="echo-filter-cost"
                      value={filterCost}
                      onChange={(e) => setFilterCost(e.target.value as "" | EchoCost)}
                    >
                      <option value="">Tous</option>
                      <option value="Cost4">Cost 4</option>
                      <option value="Cost3">Cost 3</option>
                      <option value="Cost1">Cost 1</option>
                    </select>
                  </div>

                  <div className="field">
                    <label htmlFor="echo-filter-sonata">Set Sonata</label>
                    <select
                      id="echo-filter-sonata"
                      value={filterSonata}
                      onChange={(e) => setFilterSonata(e.target.value)}
                    >
                      <option value="">Tous les sets</option>
                      {availableFilterSonatas.map((name) => (
                        <option key={name} value={name}>
                          {name}
                        </option>
                      ))}
                    </select>
                  </div>

                  <div className="field">
                    <label htmlFor="echo-filter-resonator">Résonateur équipé</label>
                    <select
                      id="echo-filter-resonator"
                      value={filterResonator}
                      onChange={(e) => setFilterResonator(e.target.value)}
                    >
                      <option value="">Tous</option>
                      <option value="__unlocked__">Non équipé (libre)</option>
                      {availableFilterResonators.map((resKey) => {
                        const matched = catalog?.resonators.find(
                          (r) => r.id.toLowerCase() === resKey.toLowerCase(),
                        );
                        return (
                          <option key={resKey} value={resKey}>
                            {matched ? matched.name : resKey}
                          </option>
                        );
                      })}
                    </select>
                  </div>
                </div>

                <div className="echo-filter-meta">
                  <div className="echo-filter-pills">
                    <span className="text-muted" data-testid="echo-filter-count">
                      {totalEchoUnits > echoes.length ? (
                        <>
                          Affichage : <strong>{filteredEchoes.length}</strong> / {echoes.length}{" "}
                          entrée(s) · <strong>{filteredEchoUnits}</strong> / {totalEchoUnits} au
                          total
                        </>
                      ) : (
                        <>
                          Affichage : <strong>{filteredEchoes.length}</strong> / {echoes.length}{" "}
                          écho(s)
                        </>
                      )}
                    </span>
                    <button
                      type="button"
                      className={`btn btn-sm echo-filter-pill ${filterIncompleteOnly ? "echo-filter-pill--active" : ""}`}
                      data-testid="filter-incomplete-echoes"
                      aria-pressed={filterIncompleteOnly}
                      onClick={() => setFilterIncompleteOnly((prev) => !prev)}
                    >
                      Incomplets (&lt; 5 substats) ({incompleteCount})
                    </button>
                  </div>
                  {hasActiveFilters && (
                    <button type="button" className="btn btn-sm" onClick={resetFilters}>
                      Réinitialiser les filtres
                    </button>
                  )}
                </div>
              </div>
            )}

            {echoes.length === 0 ? (
              <div className="empty-state-card" data-testid="echo-inventory-empty-state">
                <p className="empty-state-title">Aucun Écho dans votre inventaire</p>
                <p className="empty-state-subtitle">
                  Ajoutez un Écho manuellement ou importez votre inventaire en jeu / depuis Discord
                  et JSON.
                </p>
                <div className="action-group">
                  <button type="button" className="btn btn-primary" onClick={handleOpenAddModal}>
                    + Ajouter un Écho
                  </button>
                  <button type="button" className="btn" onClick={() => setActiveSubTab("scan")}>
                    Scanner / Importer
                  </button>
                </div>
              </div>
            ) : filteredEchoes.length === 0 ? (
              <p className="empty-state" data-testid="echo-filter-empty">
                Aucun Écho ne correspond aux filtres actifs.
              </p>
            ) : (
              <div className="echo-table-wrap">
                <table className="echo-table" data-testid="echo-inventory-list">
                  <thead>
                    <tr>
                      <th scope="col" aria-sort={getAriaSort("name")}>
                        <button
                          type="button"
                          className={`echo-sort-btn ${sortKey === "name" ? "echo-sort-btn--active" : ""}`}
                          data-testid="echo-sort-name"
                          onClick={() => handleToggleSort("name")}
                        >
                          <span>Nom</span>
                          <span className="echo-sort-arrow" aria-hidden="true">
                            {getSortIndicator("name")}
                          </span>
                        </button>
                      </th>
                      <th scope="col" aria-sort={getAriaSort("cost")}>
                        <button
                          type="button"
                          className={`echo-sort-btn ${sortKey === "cost" ? "echo-sort-btn--active" : ""}`}
                          data-testid="echo-sort-cost"
                          onClick={() => handleToggleSort("cost")}
                        >
                          <span>Coût</span>
                          <span className="echo-sort-arrow" aria-hidden="true">
                            {getSortIndicator("cost")}
                          </span>
                        </button>
                      </th>
                      <th scope="col" aria-sort={getAriaSort("sonata")}>
                        <button
                          type="button"
                          className={`echo-sort-btn ${sortKey === "sonata" ? "echo-sort-btn--active" : ""}`}
                          data-testid="echo-sort-sonata"
                          onClick={() => handleToggleSort("sonata")}
                        >
                          <span>Set Sonata</span>
                          <span className="echo-sort-arrow" aria-hidden="true">
                            {getSortIndicator("sonata")}
                          </span>
                        </button>
                      </th>
                      <th scope="col">Stat principale</th>
                      <th
                        scope="col"
                        aria-sort={
                          sortKey === "substats"
                            ? getAriaSort("substats")
                            : sortKey === "double_crit"
                              ? getAriaSort("double_crit")
                              : "none"
                        }
                      >
                        <div className="echo-th-split">
                          <button
                            type="button"
                            className={`echo-sort-btn ${sortKey === "substats" ? "echo-sort-btn--active" : ""}`}
                            data-testid="echo-sort-substats"
                            onClick={() => handleToggleSort("substats")}
                          >
                            <span>Substats</span>
                            <span className="echo-sort-arrow" aria-hidden="true">
                              {getSortIndicator("substats")}
                            </span>
                          </button>
                          <button
                            type="button"
                            className={`echo-sort-btn echo-sort-btn--crit ${sortKey === "double_crit" ? "echo-sort-btn--active" : ""}`}
                            data-testid="echo-sort-double-crit"
                            onClick={() => handleToggleSort("double_crit")}
                          >
                            <span>Double Crit</span>
                            <span className="echo-sort-arrow" aria-hidden="true">
                              {getSortIndicator("double_crit")}
                            </span>
                          </button>
                        </div>
                      </th>
                      <th scope="col" className="echo-actions-col">
                        Actions
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {sortedEchoes.map((echo) => {
                      const sonataElem = inferSonataElement(echo.sonata_set, catalog);
                      const sonataElemClass = getSonataElementClass(sonataElem);
                      const mainStatElem = getMainStatElement(echo.main_stat_kind);
                      const mainStatElemClass = getSonataElementClass(mainStatElem);
                      const doubleCrit = hasDoubleCrit(echo);
                      const echoQuantity = getEchoQuantity(echo);
                      const isComplete = echo.substats.length >= 5;
                      const isConfirmingDelete = confirmDeleteId === echo.id;

                      return (
                        <tr key={echo.id} className="echo-row" data-testid={`echo-row-${echo.id}`}>
                          <td className="echo-name-cell">
                            <div className="echo-name-line">
                              <strong className="echo-row-name">{echo.name}</strong>
                              {echoQuantity > 1 && (
                                <span
                                  className="badge-echo-quantity"
                                  data-testid="echo-quantity-badge"
                                  title={`${echoQuantity} exemplaires empilés`}
                                >
                                  ×{echoQuantity}
                                </span>
                              )}
                              {doubleCrit && (
                                <span
                                  className="badge-double-crit"
                                  data-testid={`double-crit-badge-${echo.id}`}
                                >
                                  Double Crit
                                </span>
                              )}
                            </div>
                            <div className="echo-name-meta">
                              <span className="echo-card-id">{echo.id}</span>
                              {echo.locked_by_resonator && (
                                <span className="badge-locked">
                                  Verrouillé : {echo.locked_by_resonator}
                                </span>
                              )}
                            </div>
                          </td>

                          <td className="echo-cost-cell">
                            <EchoCostBadge cost={echo.cost} />
                          </td>

                          <td className="echo-sonata-cell">
                            <span
                              className={`badge-sonata badge-icon-inline ${sonataElemClass}`.trim()}
                              data-testid={`echo-sonata-pill-${echo.id}`}
                            >
                              {sonataElem && <ElementIcon element={sonataElem} size={13} />}
                              {echo.sonata_set}
                            </span>
                          </td>

                          <td className="echo-mainstat-cell">
                            <span
                              className={`echo-main-stat-pill badge-icon-inline ${mainStatElemClass}`.trim()}
                              data-testid={`echo-mainstat-pill-${echo.id}`}
                            >
                              {mainStatElem && <ElementIcon element={mainStatElem} size={13} />}
                              {formatMainStat(echo.main_stat_kind, echo.main_stat_value)}
                            </span>
                          </td>

                          <td className="echo-substats-cell">
                            <div className="echo-substats-wrap">
                              <span
                                className={`substat-count-pill ${
                                  isComplete
                                    ? "substat-count-pill--complete"
                                    : "substat-count-pill--incomplete"
                                }`}
                                data-testid={`substat-count-${echo.id}`}
                                title={`${echo.substats.length} substat(s) sur 5`}
                              >
                                {echo.substats.length}/5
                              </span>
                              <div className="substat-chips">
                                {echo.substats.length === 0 ? (
                                  <span className="text-muted">Aucune substat</span>
                                ) : (
                                  echo.substats.map((roll) => (
                                    <span
                                      key={`${echo.id}-${roll.kind}`}
                                      className={`substat-chip substat-pill ${
                                        isCritSubstat(roll.kind) ? "substat-pill--crit" : ""
                                      }`.trim()}
                                    >
                                      <SubstatIcon kind={roll.kind} size={12} />
                                      {formatSubstatRoll(roll)}
                                    </span>
                                  ))
                                )}
                              </div>
                            </div>
                          </td>

                          <td className="echo-actions-cell">
                            {isConfirmingDelete ? (
                              <div
                                className="echo-delete-confirm"
                                data-testid={`confirm-delete-inline-${echo.id}`}
                              >
                                <button
                                  type="button"
                                  className="btn btn-danger btn-sm"
                                  aria-label={`Confirmer la suppression de ${echo.name}`}
                                  onClick={() => void handleDelete(echo)}
                                  disabled={deletingId === echo.id}
                                >
                                  {deletingId === echo.id ? "Suppression..." : "Confirmer"}
                                </button>
                                <button
                                  type="button"
                                  className="btn btn-sm"
                                  aria-label={`Annuler la suppression de ${echo.name}`}
                                  onClick={() => setConfirmDeleteId(null)}
                                  disabled={deletingId === echo.id}
                                >
                                  Annuler
                                </button>
                              </div>
                            ) : (
                              <div className="echo-row-actions">
                                <button
                                  type="button"
                                  className="btn btn-sm"
                                  aria-label={`Éditer ${echo.name}`}
                                  onClick={() => handleStartEdit(echo)}
                                >
                                  Éditer
                                </button>
                                <button
                                  type="button"
                                  className="btn btn-danger btn-sm"
                                  aria-label={`Supprimer ${echo.name}`}
                                  onClick={() => setConfirmDeleteId(echo.id)}
                                  disabled={deletingId === echo.id}
                                >
                                  Supprimer
                                </button>
                              </div>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </div>
      )}

      {activeSubTab === "scan" && (
        <div
          id="inventory-subpanel-scan"
          role="tabpanel"
          aria-labelledby="inventory-subtab-scan"
          className="page-stack"
        >
          <section
            className="card card-wide scan-hub-bar"
            aria-labelledby="scan-hub-heading"
            data-testid="scan-hub-bar"
          >
            <div className="scan-hub-header">
              <div className="scan-hub-title-group">
                <NavIcon kind="scan" size={18} />
                <h2 id="scan-hub-heading" className="card-title">
                  Centre de Scan 0-Touch
                </h2>
                <span className="badge-zero-touch">0-Touch Strict</span>
              </div>
              <span className="text-muted scan-hub-counter" data-testid="scan-hub-echo-stats">
                {watchScanStats.saved} ajoutés · {watchScanStats.duplicates} doublons
              </span>
            </div>

            <div className="scan-hub-grid">
              <div className="scan-hub-lane" data-testid="passive-scanner-bar">
                <div className="scan-hub-lane-head">
                  <strong>Scanner Échos (Watch &amp; Scan / F10)</strong>
                  <div className="passive-scanner-badges">
                    {isWatchScanning && (
                      <span className="badge-zero-touch" data-testid="watch-scan-active-badge">
                        Écoute active
                      </span>
                    )}
                    {(isWatchScanning ||
                      watchScanStats.saved > 0 ||
                      watchScanStats.duplicates > 0) && (
                      <span className="watch-scan-counters" data-testid="watch-scan-counters">
                        {watchScanStats.saved} ajoutés · {watchScanStats.duplicates} doublons
                        ignorés
                      </span>
                    )}
                  </div>
                </div>
                <div className="action-group">
                  <button
                    type="button"
                    className={`btn btn-sm ${isWatchScanning ? "btn-danger" : "btn-primary"}`}
                    data-testid="scan-hub-echo-watch-btn"
                    onClick={() => void handleToggleWatchAndScan()}
                    disabled={isTogglingWatchScan}
                  >
                    {isTogglingWatchScan
                      ? "Basculement..."
                      : isWatchScanning
                        ? "Arrêter Watch & Scan Passif"
                        : "Watch & Scan Passif"}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    data-testid="scan-hub-echo-f10-btn"
                    onClick={() => void handleScanScreenOnce()}
                    disabled={isScanningScreen}
                  >
                    {isScanningScreen ? "Scan écran..." : "Scanner l'écran maintenant (F10)"}
                  </button>
                </div>
                <label className="telemetry-checkbox-label" htmlFor="passive-scanner-auto-import">
                  <input
                    id="passive-scanner-auto-import"
                    type="checkbox"
                    checked={autoImportScanned}
                    onChange={(e) => setAutoImportScanned(e.target.checked)}
                  />
                  <span>Import auto vers l'inventaire (F10 / Watch &amp; Scan)</span>
                </label>
              </div>

              <div className="scan-hub-lane scan-hub-lane--roster">
                <div className="scan-hub-lane-head">
                  <strong>Persos &amp; Armes</strong>
                  <span className="text-muted">Menu Perso (Aperçu / Arme) &amp; Sac</span>
                </div>
                <div className="action-group">
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    data-testid="scan-hub-open-roster-btn"
                    onClick={() => onOpenRosterScanner?.()}
                    disabled={!onOpenRosterScanner}
                  >
                    Scanner Persos &amp; Armes →
                  </button>
                </div>
              </div>
            </div>

            {ocrError && (
              <div className="error-banner field-spaced" role="alert">
                <span className="error-code">{ocrError.code}</span>
                <span>{ocrError.message}</span>
              </div>
            )}

            {parsedCard && (
              <div className="info-box field-spaced" data-testid="discord-ocr-preview">
                <div className="kv-grid">
                  <div>
                    <span className="kv-label">Résonateur</span>
                    <strong>
                      {parsedCard.resonator_name ?? "Inconnu"}
                      {parsedCard.resonator_level !== null
                        ? ` Lv.${parsedCard.resonator_level}`
                        : ""}
                    </strong>
                  </div>
                  <div>
                    <span className="kv-label">Arme</span>
                    <strong>
                      {parsedCard.weapon_name ?? "Inconnue"}
                      {parsedCard.weapon_rank !== null ? ` R${parsedCard.weapon_rank}` : ""}
                    </strong>
                  </div>
                  <div>
                    <span className="kv-label">Échos détectés</span>
                    <strong>{parsedCard.echoes.length}</strong>
                  </div>
                </div>

                {parsedCard.echoes.length > 0 && (
                  <ul className="compact-list">
                    {parsedCard.echoes.map((echo) => {
                      const qty = getEchoQuantity(echo);
                      return (
                        <li key={echo.id}>
                          <strong>{echo.name}</strong>
                          {qty > 1 ? ` ×${qty}` : ""} ({formatEchoCost(echo.cost)} ·{" "}
                          {echo.sonata_set} ·{" "}
                          {formatMainStat(echo.main_stat_kind, echo.main_stat_value)}
                          {echo.substats.length > 0
                            ? ` · ${echo.substats.map(formatPreviewSubstat).join(", ")}`
                            : ""}
                          )
                        </li>
                      );
                    })}
                  </ul>
                )}

                {parsedCard.warnings.length > 0 && (
                  <div className="warning-list">
                    <strong>Avertissements OCR :</strong>
                    <ul>
                      {buildUniqueWarningItems(parsedCard.warnings).map((item) => (
                        <li key={item.key}>{item.text}</li>
                      ))}
                    </ul>
                  </div>
                )}

                {parsedCard.raw_ocr_text && (
                  <details className="ocr-debug-details" data-testid="ocr-raw-text-details">
                    <summary>Texte OCR brut lu par Windows</summary>
                    <pre>{parsedCard.raw_ocr_text}</pre>
                  </details>
                )}

                <div className="form-footer">
                  <button
                    type="button"
                    className="btn btn-primary"
                    onClick={() => void handleImportParsedCardEchoes()}
                    disabled={isImportingOcr || parsedCard.echoes.length === 0}
                  >
                    {isImportingOcr ? "Import en cours..." : "Importer ces échos"}
                  </button>
                </div>
              </div>
            )}
          </section>

          <details className="ux-drawer" data-testid="echo-diag-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">Diagnostic capture OCR Écho</span>
              <span className="ux-drawer-badge">Avancé</span>
            </summary>
            <div className="ux-drawer-body">
              <p className="card-description">
                Vérifiez le découpage ROI et le texte OCR brut lu sur votre écran (ROI configurable
                dans <strong>Combat Live → Réglages &amp; Overlay</strong>).
              </p>
              <div className="action-group">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => void handleTestEchoCaptureDiagnostics()}
                  disabled={isTestingEchoDiag}
                >
                  {isTestingEchoDiag ? "Capture diagnostic..." : "Aperçu OCR Écho (Diagnostic)"}
                </button>
              </div>

              {echoDiagError && (
                <div
                  className="error-banner field-spaced"
                  role="alert"
                  data-testid="echo-capture-diag-error"
                >
                  <span className="error-code">{echoDiagError.code}</span>
                  <span>{echoDiagError.message}</span>
                </div>
              )}

              {echoDiag && (
                <div
                  className="capture-diagnostics-card field-spaced"
                  data-testid="echo-capture-diag-preview"
                >
                  <div className="capture-diagnostics-header">
                    <strong>Diagnostic visuel OCR Écho</strong>
                    <div className="action-group">
                      <span className="text-muted">
                        Cible : <code>{echoDiag.capture_target}</code> · HUD{" "}
                        <code>{echoDiag.hud_profile}</code> · ROI{" "}
                        <code>
                          X {Number((echoDiag.echo_roi.x * 100).toFixed(1))}% · Y{" "}
                          {Number((echoDiag.echo_roi.y * 100).toFixed(1))}% ·{" "}
                          {Number((echoDiag.echo_roi.w * 100).toFixed(1))}%×
                          {Number((echoDiag.echo_roi.h * 100).toFixed(1))}%
                        </code>
                      </span>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setEchoDiag(null)}
                      >
                        Fermer
                      </button>
                    </div>
                  </div>

                  {echoDiag.is_likely_black_frame && (
                    <div
                      className="warning-banner"
                      role="alert"
                      data-testid="echo-diag-black-frame-warning"
                    >
                      ⚠️ Écran noir détecté ! Vérifiez que le jeu tourne en mode Fenêtré sans bordure
                      (Borderless) ou sélectionnez votre Écran dans « Réglages Capture ».
                    </div>
                  )}

                  <div className="capture-diagnostics-metrics">
                    <div className="capture-diagnostics-metric">
                      <span className="telemetry-live-metric-label">Résolution</span>
                      <strong data-testid="echo-diag-resolution">
                        {echoDiag.frame_width}×{echoDiag.frame_height}
                      </strong>
                    </div>
                    <div className="capture-diagnostics-metric">
                      <span className="telemetry-live-metric-label">Luminosité moyenne</span>
                      <strong data-testid="echo-diag-brightness">
                        {echoDiag.mean_brightness.toFixed(1)} / 255
                      </strong>
                    </div>
                    <div className="capture-diagnostics-metric">
                      <span className="telemetry-live-metric-label">Échos détectés</span>
                      <strong data-testid="echo-diag-echo-count">
                        {echoDiag.parsed_card?.echoes.length ?? 0}
                      </strong>
                    </div>
                    <div className="capture-diagnostics-metric">
                      <span className="telemetry-live-metric-label">Substats détectées</span>
                      <strong data-testid="echo-diag-substat-count">
                        {echoDiag.parsed_card
                          ? echoDiag.parsed_card.echoes.reduce(
                              (sum, echo) => sum + echo.substats.length,
                              0,
                            )
                          : 0}
                      </strong>
                    </div>
                  </div>

                  <div className="capture-diagnostics-previews">
                    <figure className="capture-diagnostics-figure">
                      <figcaption>Zone Écho brute (echo_details_panel)</figcaption>
                      <img
                        src={echoDiag.echo_crop_png_base64}
                        alt="Aperçu brut du panneau Écho capturé"
                        className="capture-diagnostics-img capture-diagnostics-img--echo"
                        data-testid="echo-diag-crop-img"
                      />
                    </figure>
                    <figure className="capture-diagnostics-figure">
                      <figcaption>Prétraitement OCR (noir sur blanc inversé)</figcaption>
                      <img
                        src={echoDiag.echo_preprocessed_png_base64}
                        alt="Aperçu prétraité noir sur blanc du panneau Écho"
                        className="capture-diagnostics-img capture-diagnostics-img--echo"
                        data-testid="echo-diag-preprocessed-img"
                      />
                    </figure>
                  </div>

                  {echoDiag.parsed_card && echoDiag.parsed_card.echoes.length > 0 && (
                    <ul className="compact-list" data-testid="echo-diag-parsed-list">
                      {echoDiag.parsed_card.echoes.map((echo) => {
                        const qty = getEchoQuantity(echo);
                        return (
                          <li key={echo.id}>
                            <strong>{echo.name}</strong>
                            {qty > 1 ? ` ×${qty}` : ""} ({formatEchoCost(echo.cost)} ·{" "}
                            {echo.sonata_set} ·{" "}
                            {formatMainStat(echo.main_stat_kind, echo.main_stat_value)}
                            {echo.substats.length > 0
                              ? ` · ${echo.substats.map(formatPreviewSubstat).join(", ")}`
                              : ""}
                            )
                          </li>
                        );
                      })}
                    </ul>
                  )}

                  <div className="echo-diag-raw-ocr-block">
                    <span className="telemetry-live-metric-label">Texte OCR brut</span>
                    <pre className="code-preview" data-testid="echo-diag-raw-ocr">
                      {echoDiag.raw_ocr_text?.trim() || "(aucun texte OCR détecté)"}
                    </pre>
                  </div>
                </div>
              )}
            </div>
          </details>

          <details className="ux-drawer" data-testid="discord-ocr-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">
                Coller texte OCR Discord (/create) &amp; Lot PNG
              </span>
              <span className="ux-drawer-badge">Import manuel</span>
            </summary>
            <div className="ux-drawer-body">
              <p className="card-description">
                Captures PNG/JPEG/WebP ou texte d'une carte Discord <code>/create</code>.
              </p>

              <div
                className={`field ocr-dropzone ${isDropzoneActive ? "ocr-dropzone--active" : ""}`}
                data-testid="discord-ocr-dropzone"
                onDragOver={handleDiscordImageDragOver}
                onDragLeave={handleDiscordImageDragLeave}
                onDrop={handleDiscordImageDrop}
              >
                <label htmlFor="discord-ocr-image-file">
                  Importer une image de carte Discord (PNG / JPEG / WebP)
                </label>
                <p className="ocr-dropzone-hint">
                  Glissez-déposez 1 ou plusieurs captures d'Échos / cartes Discord ici ou
                  sélectionnez un lot de fichiers — déduplication automatique.
                </p>
                <input
                  id="discord-ocr-image-file"
                  type="file"
                  accept="image/png,image/jpeg,image/webp"
                  multiple
                  disabled={isScanningImage}
                  onChange={(e) => void handleDiscordImageFileChange(e)}
                />
                {isScanningImage && (
                  <span className="ocr-batch-progress" data-testid="batch-ocr-progress">
                    {imageScanProgress
                      ? `OCR image ${imageScanProgress.current} / ${imageScanProgress.total} en cours...`
                      : "OCR image en cours..."}
                  </span>
                )}
                {batchImageSummary && !isScanningImage && (
                  <span className="ocr-batch-summary" data-testid="batch-ocr-summary">
                    {batchImageSummary}
                  </span>
                )}
              </div>

              <form onSubmit={handleParseDiscordCard} className="field-spaced">
                <div className="field">
                  <div className="field-label-row">
                    <label htmlFor="discord-ocr-textarea">Texte OCR de la carte Discord</label>
                    <button
                      type="button"
                      className="btn btn-sm"
                      data-testid="load-sample-discord-btn"
                      onClick={handleLoadSampleDiscord}
                    >
                      Charger un exemple Discord /create
                    </button>
                  </div>
                  <textarea
                    id="discord-ocr-textarea"
                    rows={5}
                    placeholder={
                      "Resonator: Jinhsi Lv. 90\nWeapon: Ages of Harvest R1\nEcho 1: Jue ..."
                    }
                    value={discordText}
                    onChange={(e) => setDiscordText(e.target.value)}
                  />
                </div>

                <div className="form-footer">
                  <button type="submit" className="btn" disabled={isParsingOcr}>
                    {isParsingOcr ? "Analyse..." : "Analyser la carte Discord"}
                  </button>
                </div>
              </form>
            </div>
          </details>

          <details className="ux-drawer" data-testid="json-import-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">Import JSON d'Échos (Natif / Communauté)</span>
              <span className="ux-drawer-badge">JSON</span>
            </summary>
            <div className="ux-drawer-body">
              <p className="card-description">
                Compatible <code>wuwa_helper_v1</code>, <code>WuWa_Inventory_Kamera</code> et{" "}
                <code>FrequencyManager</code>.
              </p>

              <form onSubmit={handleImportJson}>
                <div className="field">
                  <label htmlFor="json-import-file">Charger un fichier .json</label>
                  <input
                    id="json-import-file"
                    type="file"
                    accept=".json,application/json"
                    onChange={(e) => void handleJsonFileChange(e)}
                  />
                </div>

                <div className="field field-spaced">
                  <div className="field-label-row">
                    <label htmlFor="json-import-textarea">Payload JSON d'Échos</label>
                    <button
                      type="button"
                      className="btn btn-sm"
                      data-testid="load-sample-json-btn"
                      onClick={handleLoadSampleJson}
                    >
                      Charger un exemple JSON
                    </button>
                  </div>
                  <textarea
                    id="json-import-textarea"
                    rows={5}
                    placeholder='{"schema_version":1,"echoes":[...]}'
                    value={rawJson}
                    onChange={(e) => setRawJson(e.target.value)}
                  />
                </div>

                {importError && (
                  <div className="error-banner" role="alert">
                    <span className="error-code">{importError.code}</span>
                    <span>{importError.message}</span>
                  </div>
                )}

                {importSummary && (
                  <div className="info-box" data-testid="json-import-summary">
                    <div className="info-box-row">
                      <strong>Import terminé :</strong>{" "}
                      <span>{importSummary.imported_count} écho(s) importé(s)</span>
                      <span className="badge-sonata">{importSummary.source_format}</span>
                    </div>
                    {importSummary.skipped.length > 0 && (
                      <div className="warning-list">
                        <strong>{importSummary.skipped.length} entrée(s) ignorée(s) :</strong>
                        <ul>
                          {importSummary.skipped.map((issue) => (
                            <li key={`${issue.index}-${issue.echo_id ?? "none"}`}>
                              #{issue.index}
                              {issue.echo_id ? ` (${issue.echo_id})` : ""} : {issue.reason}
                            </li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                )}

                <div className="form-footer">
                  <button type="submit" className="btn btn-primary" disabled={isImportingJson}>
                    {isImportingJson ? "Import en cours..." : "Importer JSON"}
                  </button>
                </div>
              </form>
            </div>
          </details>

          <details className="ux-drawer" data-testid="full-profile-backup-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">Backup / Restauration profil complet JSON</span>
              <span className="ux-drawer-badge">Export &amp; Backup</span>
            </summary>
            <div className="ux-drawer-body" data-testid="full-profile-backup-section">
              <div className="section-header-row">
                <div>
                  <p className="card-description">
                    Exportez vos Échos ou sauvegardez/restaurez votre profil{" "}
                    <code>wuwa_helper_profile_v1</code>.
                  </p>
                </div>

                <div className="action-group">
                  <button
                    type="button"
                    className="btn"
                    onClick={() => void handleExportJson()}
                    disabled={isExporting}
                  >
                    {isExporting ? "Export..." : "Exporter JSON"}
                  </button>
                  <button
                    type="button"
                    className="btn"
                    data-testid="copy-exported-json-btn"
                    onClick={() => void handleCopyExportedJson()}
                    disabled={isCopyingJson}
                  >
                    {isCopyingJson ? "Copie..." : "Copier JSON"}
                  </button>
                  <button
                    type="button"
                    className="btn"
                    onClick={() => void handleExportFullProfile()}
                    disabled={isExportingProfile}
                  >
                    {isExportingProfile ? "Export profil..." : "Exporter profil complet"}
                  </button>
                </div>
              </div>

              {exportedJson && (
                <div className="export-preview">
                  <div className="export-preview-header">
                    <span>
                      Aperçu de l'export JSON
                      {exportCopyFeedback ? ` — ${exportCopyFeedback}` : ""}
                    </span>
                    <div className="action-group">
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => void handleCopyExportedJson()}
                        disabled={isCopyingJson}
                      >
                        Copier
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => {
                          setExportedJson(null);
                          setExportCopyFeedback(null);
                        }}
                      >
                        Fermer
                      </button>
                    </div>
                  </div>
                  <textarea
                    readOnly
                    rows={8}
                    aria-label="Aperçu sélectionnable de l'export JSON"
                    className="code-preview export-json-textarea"
                    data-testid="exported-json-preview"
                    value={exportedJson}
                    onFocus={(e) => e.currentTarget.select()}
                  />
                </div>
              )}

              <form onSubmit={handleImportFullProfile} className="field-spaced">
                <div className="field">
                  <label htmlFor="profile-import-file">Charger un fichier de profil (.json)</label>
                  <input
                    id="profile-import-file"
                    type="file"
                    accept=".json,application/json"
                    onChange={(e) => void handleProfileFileChange(e)}
                  />
                </div>

                <div className="field field-spaced">
                  <label htmlFor="profile-import-textarea">Payload JSON de profil complet</label>
                  <textarea
                    id="profile-import-textarea"
                    rows={4}
                    placeholder='{"schema_version":"wuwa_helper_profile_v1","echoes":[...],...}'
                    value={profileJson}
                    onChange={(e) => setProfileJson(e.target.value)}
                  />
                </div>

                {profileError && (
                  <div className="error-banner" role="alert" data-testid="profile-import-error">
                    <span className="error-code">{profileError.code}</span>
                    <span>{profileError.message}</span>
                  </div>
                )}

                {profileImportSummary && (
                  <div className="info-box" data-testid="profile-import-summary">
                    <div className="info-box-row">
                      <strong>Profil restauré :</strong>
                      <span>{profileImportSummary.imported_echoes} écho(s)</span>
                      <span>· {profileImportSummary.imported_builds} build(s)</span>
                      <span>· {profileImportSummary.imported_teams} équipe(s)</span>
                      {(profileImportSummary.imported_stage_buffs ?? 0) > 0 && (
                        <span>· {profileImportSummary.imported_stage_buffs} preset(s) buff</span>
                      )}
                      {profileImportSummary.settings_restored && (
                        <span className="badge-zero-touch">Paramètres restaurés</span>
                      )}
                    </div>
                    {profileImportSummary.warnings.length > 0 && (
                      <div className="warning-list">
                        <strong>Avertissements :</strong>
                        <ul>
                          {buildUniqueWarningItems(profileImportSummary.warnings).map((item) => (
                            <li key={item.key}>{item.text}</li>
                          ))}
                        </ul>
                      </div>
                    )}
                  </div>
                )}

                <div className="form-footer">
                  <button type="submit" className="btn btn-primary" disabled={isImportingProfile}>
                    {isImportingProfile ? "Restauration..." : "Importer profil complet"}
                  </button>
                </div>
              </form>
            </div>
          </details>
        </div>
      )}

      {activeSubTab === "triage" && (
        <div
          id="inventory-subpanel-triage"
          role="tabpanel"
          aria-labelledby="inventory-subtab-triage"
          className="page-stack"
        >
          <EchoTriageSection
            echoes={echoes}
            resonatorCount={catalog?.resonators.length}
            defaultExpanded={true}
            onTriageEchoInventory={onTriageEchoInventory}
            onDeleteEcho={onDeleteEcho}
            onRefreshEchoes={refreshEchoes}
            onStatusMessage={setStatusMessage}
          />
        </div>
      )}

      {isEchoModalOpen && (
        <div className="echo-modal-backdrop" data-testid="echo-edit-modal-backdrop">
          <button
            type="button"
            className="echo-modal-scrim"
            aria-label="Fermer la fenêtre d'édition"
            tabIndex={-1}
            data-testid="echo-edit-modal-scrim"
            onClick={handleCancelEdit}
          />
          <dialog
            open
            className="echo-modal-dialog"
            aria-modal="true"
            aria-labelledby="manual-echo-heading"
            data-testid="echo-edit-modal"
          >
            <EchoManualForm
              sonataOptions={sonataOptions}
              catalog={catalog}
              editingEcho={editingEcho}
              isModal
              incompleteQueuePosition={incompleteQueueMeta?.position}
              incompleteQueueTotal={incompleteQueueMeta?.total}
              hasNextIncomplete={incompleteQueueMeta?.hasNext ?? false}
              onUpsertEcho={onUpsertEcho}
              onCancelEdit={handleCancelEdit}
              onClearStatus={handleClearStatus}
              onSaved={handleManualEchoSaved}
              onSaveAndNext={handleSaveAndNextIncomplete}
            />
          </dialog>
        </div>
      )}
    </div>
  );
}
