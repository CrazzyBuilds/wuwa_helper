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
import {
  type Echo,
  type EchoCaptureDiagnosticsResult,
  type EchoCost,
  type FullProfileImportSummary,
  type ImportEchoesSummary,
  type IpcError,
  type ParsedDiscordCard,
  SCANNER_ECHO_DETECTED_EVENT,
  type StaticCatalogResponse,
  type SubstatKind,
  type SubstatRoll,
  deleteEcho,
  exportFullProfileJson,
  exportInventoryJson,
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
  upsertEcho,
} from "../../shared/ipc";
import {
  ALL_SUBSTATS,
  MAIN_STAT_OPTIONS,
  SUBSTAT_LABELS,
  formatEchoCost,
  formatMainStat,
  formatSubstatRoll,
  isFlatSubstat,
  mainStatKeyFromKind,
  mainStatKindFromKey,
} from "../../shared/wuwaHelpers";

export interface EchoInventoryPageProps {
  catalog?: StaticCatalogResponse | null;
  onListEchoes?: () => Promise<Echo[]>;
  onUpsertEcho?: (echo: Echo) => Promise<void>;
  onDeleteEcho?: (id: string) => Promise<boolean>;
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
  onTestEchoCaptureDiagnostics?: () => Promise<EchoCaptureDiagnosticsResult>;
  onEchoesChanged?: (echoes: Echo[]) => void;
}

interface SubstatSlotInput {
  kind: "" | SubstatKind;
  value: string;
}

type FiveSubstatSlots = [
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
];

interface ManualEchoFormState {
  id: string;
  name: string;
  cost: EchoCost;
  sonataSet: string;
  mainStatKey: string;
  mainStatPct: string;
  substatSlots: FiveSubstatSlots;
  lockedByResonator: string;
}

const DEFAULT_SUBSTAT_SLOTS: FiveSubstatSlots = [
  { kind: "CritRate", value: "8.4" },
  { kind: "CritDmg", value: "16.8" },
  { kind: "AtkPct", value: "" },
  { kind: "EnergyRegen", value: "" },
  { kind: "", value: "" },
];

function createDefaultManualForm(): ManualEchoFormState {
  return {
    id: "",
    name: "",
    cost: "Cost4",
    sonataSet: "Celestial Light",
    mainStatKey: "CritRate",
    mainStatPct: "22.0",
    substatSlots: [
      { ...DEFAULT_SUBSTAT_SLOTS[0] },
      { ...DEFAULT_SUBSTAT_SLOTS[1] },
      { ...DEFAULT_SUBSTAT_SLOTS[2] },
      { ...DEFAULT_SUBSTAT_SLOTS[3] },
      { ...DEFAULT_SUBSTAT_SLOTS[4] },
    ],
    lockedByResonator: "",
  };
}

function buildSubstatSlotsFromEcho(substats: ReadonlyArray<SubstatRoll>): FiveSubstatSlots {
  const slots: SubstatSlotInput[] = [];
  for (let i = 0; i < 5; i += 1) {
    const roll = substats[i];
    if (roll) {
      slots.push({
        kind: roll.kind,
        value: isFlatSubstat(roll.kind)
          ? String(Math.round(roll.value))
          : (roll.value * 100).toFixed(1),
      });
    } else {
      slots.push({ kind: "", value: "" });
    }
  }
  return slots as FiveSubstatSlots;
}

function defaultMainStatForCost(cost: EchoCost): { key: string; pct: string } {
  switch (cost) {
    case "Cost4":
      return { key: "CritRate", pct: "22.0" };
    case "Cost3":
      return { key: "ElementalDmg:Spectro", pct: "30.0" };
    case "Cost1":
      return { key: "AtkPct", pct: "18.0" };
  }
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
  const seenSignatures = new Set(mergedEchoes.map(buildEchoSignature));
  const usedIds = new Set(mergedEchoes.map((echo) => echo.id));

  for (const echo of incoming.echoes) {
    const signature = buildEchoSignature(echo);
    if (seenSignatures.has(signature)) {
      continue;
    }
    seenSignatures.add(signature);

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
  onListEchoes = listEchoes,
  onUpsertEcho = upsertEcho,
  onDeleteEcho = deleteEcho,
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
  onTestEchoCaptureDiagnostics = testEchoCaptureDiagnostics,
  onEchoesChanged,
}: EchoInventoryPageProps) {
  const [echoes, setEchoes] = useState<Echo[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [inventoryError, setInventoryError] = useState<IpcError | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);

  const [manualForm, setManualForm] = useState<ManualEchoFormState>(createDefaultManualForm);
  const [editingEchoId, setEditingEchoId] = useState<string | null>(null);
  const [editingEchoOriginalName, setEditingEchoOriginalName] = useState<string | null>(null);
  const [isSavingManual, setIsSavingManual] = useState(false);
  const [manualError, setManualError] = useState<IpcError | null>(null);

  const [searchQuery, setSearchQuery] = useState("");
  const [filterCost, setFilterCost] = useState<"" | EchoCost>("");
  const [filterSonata, setFilterSonata] = useState("");
  const [filterResonator, setFilterResonator] = useState("");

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

  const [profileJson, setProfileJson] = useState("");
  const [isExportingProfile, setIsExportingProfile] = useState(false);
  const [isImportingProfile, setIsImportingProfile] = useState(false);
  const [profileImportSummary, setProfileImportSummary] = useState<FullProfileImportSummary | null>(
    null,
  );
  const [profileError, setProfileError] = useState<IpcError | null>(null);

  const refreshEchoes = useCallback(async () => {
    setIsLoading(true);
    setInventoryError(null);
    try {
      const items = await onListEchoes();
      setEchoes(items);
      onEchoesChanged?.(items);
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setIsLoading(false);
    }
  }, [onEchoesChanged, onListEchoes]);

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
          setStatusMessage(
            importedCount === 1
              ? "1 écho scanné et ajouté à l'inventaire !"
              : `${importedCount} échos scannés et ajoutés à l'inventaire !`,
          );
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
    [onUpsertEcho, refreshEchoes, updateParsedCard],
  );

  useEffect(() => {
    void refreshEchoes();
  }, [refreshEchoes]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }

    let cancelled = false;
    let unlistenDetected: (() => void) | null = null;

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

    return () => {
      cancelled = true;
      unlistenDetected?.();
    };
  }, [ingestScannedCard]);

  const handleManualCostChange = (cost: EchoCost) => {
    const defaults = defaultMainStatForCost(cost);
    setManualForm((prev) => ({
      ...prev,
      cost,
      mainStatKey: defaults.key,
      mainStatPct: defaults.pct,
    }));
  };

  const handleManualMainStatChange = (key: string) => {
    const matched = MAIN_STAT_OPTIONS.find((opt) => opt.value === key);
    setManualForm((prev) => ({
      ...prev,
      mainStatKey: key,
      mainStatPct: matched ? matched.defaultPct.toFixed(1) : prev.mainStatPct,
    }));
  };

  const handleManualSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setManualError(null);
    setStatusMessage(null);

    const name = manualForm.name.trim();
    const sonataSet = manualForm.sonataSet.trim();
    const mainStatPct = Number(manualForm.mainStatPct);

    if (!name) {
      setManualError({
        code: "INVALID_INPUT",
        message: "Veuillez saisir le nom de l'Écho.",
      });
      return;
    }
    if (!sonataSet) {
      setManualError({
        code: "INVALID_INPUT",
        message: "Veuillez sélectionner ou saisir un Set Sonata.",
      });
      return;
    }
    if (!Number.isFinite(mainStatPct) || mainStatPct <= 0) {
      setManualError({
        code: "INVALID_INPUT",
        message: "La valeur de stat principale (%) doit être un nombre positif.",
      });
      return;
    }

    const substats: SubstatRoll[] = [];
    const seenKinds = new Set<SubstatKind>();

    for (let idx = 0; idx < manualForm.substatSlots.length; idx += 1) {
      const slot = manualForm.substatSlots[idx];
      const trimmedVal = slot.value.trim();
      if (!slot.kind && !trimmedVal) {
        continue;
      }
      if (!slot.kind && trimmedVal) {
        setManualError({
          code: "INVALID_INPUT",
          message: `Sélectionnez un type de substat pour le slot ${idx + 1}.`,
        });
        return;
      }
      if (!trimmedVal) {
        continue;
      }
      const kind = slot.kind as SubstatKind;
      const parsed = Number(trimmedVal);
      if (!Number.isFinite(parsed) || parsed < 0) {
        setManualError({
          code: "INVALID_INPUT",
          message: `Valeur invalide pour ${SUBSTAT_LABELS[kind]} (slot ${idx + 1}).`,
        });
        return;
      }
      if (parsed === 0) {
        continue;
      }
      if (seenKinds.has(kind)) {
        setManualError({
          code: "DUPLICATE_SUBSTAT",
          message: `Substat en double : ${SUBSTAT_LABELS[kind]} ne peut apparaître qu'une seule fois.`,
        });
        return;
      }
      seenKinds.add(kind);
      substats.push({
        kind,
        value: isFlatSubstat(kind) ? Math.round(parsed) : Math.round(parsed * 10000) / 1_000_000,
      });
    }

    const echoId =
      editingEchoId ??
      (manualForm.id.trim() ||
        `echo-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${Date.now()}`);
    const wasEditing = editingEchoId !== null;

    const payload: Echo = {
      id: echoId,
      name,
      cost: manualForm.cost,
      sonata_set: sonataSet,
      main_stat_kind: mainStatKindFromKey(manualForm.mainStatKey),
      main_stat_value: Math.round(mainStatPct * 10000) / 1_000_000,
      substats,
      locked_by_resonator: manualForm.lockedByResonator.trim() || null,
    };

    setIsSavingManual(true);
    try {
      await onUpsertEcho(payload);
      if (wasEditing) {
        setEditingEchoId(null);
        setEditingEchoOriginalName(null);
        setManualForm(createDefaultManualForm());
        setStatusMessage(`Écho « ${payload.name} » (${payload.id}) mis à jour dans l'inventaire.`);
      } else {
        setManualForm((prev) => ({ ...prev, id: "", name: "" }));
        setStatusMessage(`Écho « ${payload.name} » (${payload.id}) enregistré dans l'inventaire.`);
      }
      await refreshEchoes();
    } catch (err) {
      setManualError(parseIpcError(err));
    } finally {
      setIsSavingManual(false);
    }
  };

  const handleUpdateSubstatSlot = (index: number, patch: Partial<SubstatSlotInput>) => {
    setManualForm((prev) => {
      const nextSlots = prev.substatSlots.map((slot, slotIdx) =>
        slotIdx === index ? { ...slot, ...patch } : slot,
      ) as FiveSubstatSlots;
      return { ...prev, substatSlots: nextSlots };
    });
  };

  const handleStartEdit = (echo: Echo) => {
    setEditingEchoId(echo.id);
    setEditingEchoOriginalName(echo.name);
    setManualError(null);
    setStatusMessage(null);
    setManualForm({
      id: echo.id,
      name: echo.name,
      cost: echo.cost,
      sonataSet: echo.sonata_set,
      mainStatKey: mainStatKeyFromKind(echo.main_stat_kind),
      mainStatPct: (echo.main_stat_value * 100).toFixed(1),
      substatSlots: buildSubstatSlotsFromEcho(echo.substats),
      lockedByResonator: echo.locked_by_resonator ?? "",
    });
  };

  const handleCancelEdit = () => {
    setEditingEchoId(null);
    setEditingEchoOriginalName(null);
    setManualError(null);
    setManualForm(createDefaultManualForm());
  };

  const handleDelete = async (echo: Echo) => {
    setDeletingId(echo.id);
    setInventoryError(null);
    setStatusMessage(null);
    try {
      const deleted = await onDeleteEcho(echo.id);
      if (deleted) {
        if (editingEchoId === echo.id) {
          handleCancelEdit();
        }
        setStatusMessage(`Écho « ${echo.name} » supprimé.`);
      }
      await refreshEchoes();
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setDeletingId(null);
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
        setIsWatchScanning(true);
        if (started) {
          setStatusMessage(
            "Watch & Scan Passif activé : parcourez vos Échos en jeu, les nouveaux seront ajoutés à l'aperçu automatiquement.",
          );
        } else {
          setStatusMessage(
            "Watch & Scan passif déjà actif en arrière-plan — cliquez sur « Arrêter Watch & Scan Passif » pour l'interrompre.",
          );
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
    setIsExporting(true);
    try {
      const snapshot = await onExportInventoryJson();
      setExportedJson(snapshot);
      triggerJsonDownload("wuwa-helper-inventory.json", snapshot);
      setStatusMessage("Export JSON généré (wuwa-helper-inventory.json).");
    } catch (err) {
      setInventoryError(parseIpcError(err));
    } finally {
      setIsExporting(false);
    }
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
      setStatusMessage(
        `Profil complet restauré : ${summary.imported_echoes} écho(s), ${summary.imported_builds} build(s), ${summary.imported_teams} équipe(s).`,
      );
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
    searchQuery.trim() !== "" || filterCost !== "" || filterSonata !== "" || filterResonator !== "";

  const filteredEchoes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return echoes.filter((echo) => {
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
  }, [catalog?.resonators, echoes, filterCost, filterResonator, filterSonata, searchQuery]);

  const resetFilters = () => {
    setSearchQuery("");
    setFilterCost("");
    setFilterSonata("");
    setFilterResonator("");
  };

  return (
    <div className="page-stack">
      <section className="card card-wide" aria-labelledby="inventory-list-heading">
        <div className="section-header-row">
          <div>
            <h2 id="inventory-list-heading" className="card-title">
              Inventaire d'Échos ({echoes.length})
            </h2>
            <p className="card-description">
              Échos stockés localement en SQLite. Gérez vos pièces, importez depuis JSON ou cartes
              Discord /create, puis lancez l'optimiseur.
            </p>
          </div>

          <div className="action-group">
            <button
              type="button"
              className="btn"
              onClick={() => void refreshEchoes()}
              disabled={isLoading}
            >
              {isLoading ? "Actualisation..." : "Actualiser"}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => void handleExportJson()}
              disabled={isExporting}
            >
              {isExporting ? "Export..." : "Exporter JSON"}
            </button>
          </div>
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

        {exportedJson && (
          <div className="export-preview">
            <div className="export-preview-header">
              <span>Aperçu de l'export JSON</span>
              <button type="button" className="btn btn-sm" onClick={() => setExportedJson(null)}>
                Fermer
              </button>
            </div>
            <pre className="code-preview" data-testid="exported-json-preview">
              {exportedJson}
            </pre>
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
              <span className="text-muted" data-testid="echo-filter-count">
                Affichage : <strong>{filteredEchoes.length}</strong> / {echoes.length} écho(s)
              </span>
              {hasActiveFilters && (
                <button type="button" className="btn btn-sm" onClick={resetFilters}>
                  Réinitialiser les filtres
                </button>
              )}
            </div>
          </div>
        )}

        {echoes.length === 0 ? (
          <p className="empty-state">
            Aucun Écho enregistré pour le moment. Ajoutez-en un manuellement ou importez votre
            inventaire ci-dessous.
          </p>
        ) : filteredEchoes.length === 0 ? (
          <p className="empty-state" data-testid="echo-filter-empty">
            Aucun Écho ne correspond aux filtres actifs.
          </p>
        ) : (
          <div className="echo-grid" data-testid="echo-inventory-list">
            {filteredEchoes.map((echo) => (
              <article key={echo.id} className="echo-card">
                <div className="echo-card-header">
                  <div>
                    <h3 className="echo-card-title">{echo.name}</h3>
                    <span className="echo-card-id">{echo.id}</span>
                  </div>
                  <div className="badge-row">
                    <span className={`badge-cost badge-${echo.cost.toLowerCase()}`}>
                      {formatEchoCost(echo.cost)}
                    </span>
                    <span className="badge-sonata">{echo.sonata_set}</span>
                    {echo.locked_by_resonator && (
                      <span className="badge-locked">Verrouillé : {echo.locked_by_resonator}</span>
                    )}
                  </div>
                </div>

                <div className="echo-main-stat">
                  <span className="echo-main-stat-label">Stat principale</span>
                  <strong>{formatMainStat(echo.main_stat_kind, echo.main_stat_value)}</strong>
                </div>

                <div className="substat-chips">
                  {echo.substats.length === 0 ? (
                    <span className="text-muted">Aucune substat</span>
                  ) : (
                    echo.substats.map((roll) => (
                      <span key={`${echo.id}-${roll.kind}`} className="substat-chip">
                        {formatSubstatRoll(roll)}
                      </span>
                    ))
                  )}
                </div>

                <div className="echo-card-footer">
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
                    onClick={() => void handleDelete(echo)}
                    disabled={deletingId === echo.id}
                  >
                    {deletingId === echo.id ? "Suppression..." : "Supprimer"}
                  </button>
                </div>
              </article>
            ))}
          </div>
        )}
      </section>

      <div className="two-col-grid">
        <section className="card" aria-labelledby="manual-echo-heading">
          <h2 id="manual-echo-heading" className="card-title">
            {editingEchoId ? "Modification d'un Écho" : "Ajout rapide d'un Écho"}
          </h2>
          <p className="card-description">
            Ajoutez ou mettez à jour une pièce manuellement dans votre base SQLite locale.
          </p>

          {editingEchoId && (
            <div className="edit-mode-banner" data-testid="manual-echo-edit-banner">
              <span>
                Modification de l'écho <strong>{editingEchoOriginalName ?? editingEchoId}</strong> (
                <code>{editingEchoId}</code>)
              </span>
              <button type="button" className="btn btn-sm" onClick={handleCancelEdit}>
                Annuler
              </button>
            </div>
          )}

          <form onSubmit={handleManualSubmit}>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="manual-echo-name">Nom de l'Écho</label>
                <input
                  id="manual-echo-name"
                  type="text"
                  placeholder="ex. Jue, Mourning Aix..."
                  value={manualForm.name}
                  onChange={(e) => setManualForm((prev) => ({ ...prev, name: e.target.value }))}
                />
              </div>

              <div className="field">
                <label htmlFor="manual-echo-id">ID (optionnel)</label>
                <input
                  id="manual-echo-id"
                  type="text"
                  placeholder="Auto-généré si vide"
                  value={manualForm.id}
                  disabled={editingEchoId !== null}
                  onChange={(e) => setManualForm((prev) => ({ ...prev, id: e.target.value }))}
                />
              </div>

              <div className="field">
                <label htmlFor="manual-echo-cost">Coût</label>
                <select
                  id="manual-echo-cost"
                  value={manualForm.cost}
                  onChange={(e) => handleManualCostChange(e.target.value as EchoCost)}
                >
                  <option value="Cost4">Cost 4</option>
                  <option value="Cost3">Cost 3</option>
                  <option value="Cost1">Cost 1</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="manual-echo-sonata">Set Sonata</label>
                {sonataOptions.length > 0 ? (
                  <select
                    id="manual-echo-sonata"
                    value={manualForm.sonataSet}
                    onChange={(e) =>
                      setManualForm((prev) => ({ ...prev, sonataSet: e.target.value }))
                    }
                  >
                    {sonataOptions.map((set) => (
                      <option key={set.id} value={set.name}>
                        {set.name}
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    id="manual-echo-sonata"
                    type="text"
                    value={manualForm.sonataSet}
                    onChange={(e) =>
                      setManualForm((prev) => ({ ...prev, sonataSet: e.target.value }))
                    }
                  />
                )}
              </div>

              <div className="field">
                <label htmlFor="manual-echo-main-kind">Stat principale</label>
                <select
                  id="manual-echo-main-kind"
                  value={manualForm.mainStatKey}
                  onChange={(e) => handleManualMainStatChange(e.target.value)}
                >
                  {MAIN_STAT_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>

              <div className="field">
                <label htmlFor="manual-echo-main-val">Valeur stat principale (%)</label>
                <input
                  id="manual-echo-main-val"
                  type="number"
                  step="any"
                  value={manualForm.mainStatPct}
                  onChange={(e) =>
                    setManualForm((prev) => ({ ...prev, mainStatPct: e.target.value }))
                  }
                />
              </div>

              <div className="field field-span-2">
                <label htmlFor="manual-echo-lock">Verrouillé sur Résonateur (optionnel)</label>
                <input
                  id="manual-echo-lock"
                  type="text"
                  placeholder="ex. jinhsi"
                  value={manualForm.lockedByResonator}
                  onChange={(e) =>
                    setManualForm((prev) => ({ ...prev, lockedByResonator: e.target.value }))
                  }
                />
              </div>
            </div>

            <div className="manual-substat-slots" data-testid="manual-substat-slots">
              <div className="manual-substat-slots-header">
                <span className="capture-hotkeys-title">
                  Substats (5 slots — tous les 13 types)
                </span>
                <span className="text-muted">
                  Saisissez en <code>%</code> pour les stats en pourcentage, en entier pour Flat
                  ATK/HP/DEF
                </span>
              </div>
              {manualForm.substatSlots.map((slot, idx) => {
                const slotNum = idx + 1;
                const flat = slot.kind !== "" && isFlatSubstat(slot.kind);
                return (
                  <div
                    key={`substat-slot-${slotNum}`}
                    className="manual-substat-row"
                    data-testid={`manual-substat-slot-${slotNum}`}
                  >
                    <div className="field">
                      <label htmlFor={`manual-substat-kind-${slotNum}`}>
                        Substat {slotNum} — Type
                      </label>
                      <select
                        id={`manual-substat-kind-${slotNum}`}
                        value={slot.kind}
                        onChange={(e) =>
                          handleUpdateSubstatSlot(idx, {
                            kind: e.target.value as "" | SubstatKind,
                          })
                        }
                      >
                        <option value="">(Vide)</option>
                        {ALL_SUBSTATS.map((kind) => (
                          <option key={kind} value={kind}>
                            {SUBSTAT_LABELS[kind]}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div className="field">
                      <label htmlFor={`manual-substat-val-${slotNum}`}>
                        Substat {slotNum} — Valeur ({flat ? "flat" : "%"})
                      </label>
                      <input
                        id={`manual-substat-val-${slotNum}`}
                        type="number"
                        step={flat ? "1" : "any"}
                        placeholder={flat ? "ex. 320" : "ex. 8.4"}
                        value={slot.value}
                        onChange={(e) => handleUpdateSubstatSlot(idx, { value: e.target.value })}
                      />
                    </div>
                  </div>
                );
              })}
            </div>

            {manualError && (
              <div className="error-banner" role="alert">
                <span className="error-code">{manualError.code}</span>
                <span>{manualError.message}</span>
              </div>
            )}

            <div className="form-footer">
              <button type="submit" className="btn btn-primary" disabled={isSavingManual}>
                {isSavingManual
                  ? "Enregistrement..."
                  : editingEchoId
                    ? "Mettre à jour l'écho"
                    : "Ajouter l'Écho"}
              </button>
              {editingEchoId && (
                <button
                  type="button"
                  className="btn"
                  onClick={handleCancelEdit}
                  disabled={isSavingManual}
                >
                  Annuler
                </button>
              )}
            </div>
          </form>
        </section>

        <div className="page-stack">
          <section className="card" aria-labelledby="json-import-heading">
            <h2 id="json-import-heading" className="card-title">
              Import JSON (Natif / Communauté)
            </h2>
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
                <label htmlFor="json-import-textarea">Payload JSON d'Échos</label>
                <textarea
                  id="json-import-textarea"
                  rows={5}
                  placeholder='{"schema_version":"wuwa_helper_v1","echoes":[...]}'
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
          </section>

          <section
            className="card"
            aria-labelledby="full-profile-backup-heading"
            data-testid="full-profile-backup-section"
          >
            <div className="section-header-row">
              <div>
                <h2 id="full-profile-backup-heading" className="card-title">
                  Sauvegarde &amp; Restauration Profil Complet
                </h2>
                <p className="card-description">
                  Exportez ou restaurez en un fichier <code>wuwa_helper_profile_v1</code> : Échos,
                  Builds Résonateurs, Équipes, Clavier, Capture/Raccourcis et Overlay HUD.
                </p>
              </div>

              <button
                type="button"
                className="btn"
                onClick={() => void handleExportFullProfile()}
                disabled={isExportingProfile}
              >
                {isExportingProfile ? "Export profil..." : "Exporter profil complet"}
              </button>
            </div>

            <form onSubmit={handleImportFullProfile}>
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
          </section>

          <section className="card" aria-labelledby="discord-ocr-heading">
            <h2 id="discord-ocr-heading" className="card-title">
              Import Carte Discord Bot (/create OCR) &amp; Scanner Passif
            </h2>
            <p className="card-description">
              Déposez une image PNG/JPEG/WebP de carte Discord /create, collez le texte OCR, ou
              utilisez le scanner passif 0-Touch en jeu pour prévisualiser et importer en un clic.
            </p>

            <div className="passive-scanner-bar" data-testid="passive-scanner-bar">
              <div className="passive-scanner-header">
                <strong>Scanner Passif In-Game (0-Touch)</strong>
                {isWatchScanning && (
                  <span className="badge-zero-touch" data-testid="watch-scan-active-badge">
                    Écoute active
                  </span>
                )}
              </div>
              <div className="action-group">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => void handleScanScreenOnce()}
                  disabled={isScanningScreen}
                >
                  {isScanningScreen ? "Scan écran..." : "Scanner l'écran maintenant (F10)"}
                </button>
                <button
                  type="button"
                  className={`btn btn-sm ${isWatchScanning ? "btn-danger" : "btn-primary"}`}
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
                  onClick={() => void handleTestEchoCaptureDiagnostics()}
                  disabled={isTestingEchoDiag}
                >
                  {isTestingEchoDiag ? "Capture diagnostic..." : "Aperçu OCR Écho (Diagnostic)"}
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

              {echoDiagError && (
                <div className="error-banner" role="alert" data-testid="echo-capture-diag-error">
                  <span className="error-code">{echoDiagError.code}</span>
                  <span>{echoDiagError.message}</span>
                </div>
              )}

              {echoDiag && (
                <div className="capture-diagnostics-card" data-testid="echo-capture-diag-preview">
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
                      (Borderless) ou sélectionnez votre Écran dans « Paramètres Capture ».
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
                      {echoDiag.parsed_card.echoes.map((echo) => (
                        <li key={echo.id}>
                          <strong>{echo.name}</strong> ({formatEchoCost(echo.cost)} ·{" "}
                          {echo.sonata_set} ·{" "}
                          {formatMainStat(echo.main_stat_kind, echo.main_stat_value)}
                          {echo.substats.length > 0
                            ? ` · ${echo.substats.map(formatPreviewSubstat).join(", ")}`
                            : ""}
                          )
                        </li>
                      ))}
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

            <div
              className={`field field-spaced ocr-dropzone ${isDropzoneActive ? "ocr-dropzone--active" : ""}`}
              data-testid="discord-ocr-dropzone"
              onDragOver={handleDiscordImageDragOver}
              onDragLeave={handleDiscordImageDragLeave}
              onDrop={handleDiscordImageDrop}
            >
              <label htmlFor="discord-ocr-image-file">
                Importer une image de carte Discord (PNG / JPEG / WebP)
              </label>
              <p className="ocr-dropzone-hint">
                Glissez-déposez 1 ou plusieurs captures d'Échos / cartes Discord ici ou sélectionnez
                un lot de fichiers — déduplication automatique.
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
                <label htmlFor="discord-ocr-textarea">Texte OCR de la carte Discord</label>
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

              {ocrError && (
                <div className="error-banner" role="alert">
                  <span className="error-code">{ocrError.code}</span>
                  <span>{ocrError.message}</span>
                </div>
              )}

              <div className="form-footer">
                <button type="submit" className="btn" disabled={isParsingOcr}>
                  {isParsingOcr ? "Analyse..." : "Analyser la carte Discord"}
                </button>
              </div>
            </form>

            {parsedCard && (
              <div className="info-box" data-testid="discord-ocr-preview">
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
                    {parsedCard.echoes.map((echo) => (
                      <li key={echo.id}>
                        <strong>{echo.name}</strong> ({formatEchoCost(echo.cost)} ·{" "}
                        {echo.sonata_set} ·{" "}
                        {formatMainStat(echo.main_stat_kind, echo.main_stat_value)}
                        {echo.substats.length > 0
                          ? ` · ${echo.substats.map(formatPreviewSubstat).join(", ")}`
                          : ""}
                        )
                      </li>
                    ))}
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
        </div>
      </div>
    </div>
  );
}
