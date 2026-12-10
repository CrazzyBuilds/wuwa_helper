import { listen } from "@tauri-apps/api/event";
import { type ChangeEvent, type FormEvent, useCallback, useEffect, useMemo, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { ItemAssetIcon, useLocalAssets } from "../../shared/LocalAssetsContext";
import { NavIcon, RarityBadge, WeaponTypeIcon } from "../../shared/WuWaIcons";
import {
  type AccountResources,
  type FullProfileImportSummary,
  type IpcError,
  type OfflineBoxImportReport,
  type OfflineBoxImportRequest,
  type OwnedWeapon,
  type ResourceInventoryMode,
  type RuntimeStatus,
  SCANNER_STATUS_CHANGED_EVENT,
  SCANNER_WEAPON_DETECTED_EVENT,
  type ScannerStatusChangedPayload,
  type StaticCatalogResponse,
  type WeaponScanResult,
  type WeaponType,
  deleteOwnedWeapon,
  exportFullProfileJson,
  getAccountResources,
  getRuntimeStatus,
  importAccountFromVideoOrFolder,
  importFullProfileJson,
  isTauriRuntime,
  listOwnedWeapons,
  parseIpcError,
  saveAccountResources,
  scanScreenWeaponOnce,
  startWatchAndScanWeapons,
  stopWatchAndScanWeapons,
  syncOwnedWeaponsFromBuilds,
  upsertOwnedWeapon,
} from "../../shared/ipc";

export interface AccountInventorySectionProps {
  catalog: StaticCatalogResponse | null;
  echoCount: number;
  resonatorBuildCount: number;
  onListOwnedWeapons?: () => Promise<OwnedWeapon[]>;
  onUpsertOwnedWeapon?: (weapon: OwnedWeapon) => Promise<OwnedWeapon>;
  onDeleteOwnedWeapon?: (id: string) => Promise<boolean>;
  onSyncOwnedWeaponsFromBuilds?: () => Promise<OwnedWeapon[]>;
  onScanScreenWeaponOnce?: (saveToInventory?: boolean) => Promise<WeaponScanResult>;
  onStartWatchAndScanWeapons?: () => Promise<boolean>;
  onStopWatchAndScanWeapons?: () => Promise<boolean>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onGetAccountResources?: () => Promise<AccountResources>;
  onSaveAccountResources?: (resources: AccountResources) => Promise<AccountResources>;
  onExportFullProfileJson?: () => Promise<string>;
  onImportFullProfileJson?: (jsonPayload: string) => Promise<FullProfileImportSummary>;
  onImportAccountFromVideoOrFolder?: (
    request: OfflineBoxImportRequest,
  ) => Promise<OfflineBoxImportReport>;
  onRefreshAccountData?: () => Promise<void>;
  onOpenTeamRecommender?: () => void;
  onOpenAccountRoadmap?: () => void;
  onProfileRestored?: () => void;
  onOwnedWeaponsChanged?: (weapons: OwnedWeapon[]) => void;
  onNotify?: NotifyToastFn;
}

const WEAPON_CLASSES: readonly WeaponType[] = [
  "Broadblade",
  "Sword",
  "Pistols",
  "Gauntlets",
  "Rectifier",
] as const;

const WEAPON_RANKS = [1, 2, 3, 4, 5] as const;

type WeaponClassFilter = "all" | WeaponType;

type QuickResourceNumericKey =
  | "shell_credits"
  | "resonator_exp"
  | "weapon_exp"
  | "echo_exp"
  | "premium_tuners"
  | "crystal_solvents"
  | "generic_forgery_gold"
  | "generic_weekly_boss_mats";

interface QuickResourceFieldSpec {
  key: QuickResourceNumericKey;
  label: string;
  hint: string;
  increments: ReadonlyArray<{ label: string; amount: number }>;
}

const QUICK_RESOURCE_FIELDS: ReadonlyArray<QuickResourceFieldSpec> = [
  {
    key: "shell_credits",
    label: "Shell Credits",
    hint: "Monnaie principale d'amélioration",
    increments: [
      { label: "+100k", amount: 100_000 },
      { label: "+1M", amount: 1_000_000 },
    ],
  },
  {
    key: "resonator_exp",
    label: "Potions EXP Perso",
    hint: "Équivalent Premium Resonance Potion",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "weapon_exp",
    label: "Noyaux EXP Arme",
    hint: "Équivalent Premium Energy Core",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "echo_exp",
    label: "Tubes EXP Écho",
    hint: "Équivalent Premium Sealed Tube",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "premium_tuners",
    label: "Premium Tuners",
    hint: "Accordage des substats Échos 5★",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "crystal_solvents",
    label: "Crystal Solvents",
    hint: "1 Solvent = 60 Waveplates",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "generic_forgery_gold",
    label: "Boîtes Forgery (Or)",
    hint: "Matériaux d'armes & Forte Tier Or génériques",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
  {
    key: "generic_weekly_boss_mats",
    label: "Matériaux Boss Hebdo (générique)",
    hint: "Stock générique pour Forte 7→10",
    increments: [
      { label: "+10", amount: 10 },
      { label: "+100", amount: 100 },
    ],
  },
];

type CustomMaterialMapKey =
  | "weekly_boss_mats_by_key"
  | "overworld_boss_mats_by_key"
  | "ascension_flowers_by_key";

const DEFAULT_ACCOUNT_RESOURCES: AccountResources = {
  mode: "quick",
  shell_credits: 0,
  resonator_exp: 0,
  weapon_exp: 0,
  echo_exp: 0,
  premium_tuners: 0,
  crystal_solvents: 0,
  generic_forgery_gold: 0,
  generic_weekly_boss_mats: 0,
  forgery_gold_by_weapon_type: {},
  weekly_boss_mats_by_key: {},
  overworld_boss_mats_by_key: {},
  ascension_flowers_by_key: {},
  updated_at: "",
};

function normalizeResources(raw: Partial<AccountResources> | null | undefined): AccountResources {
  return {
    mode: raw?.mode === "detailed" ? "detailed" : "quick",
    shell_credits: toNonNegativeInt(raw?.shell_credits),
    resonator_exp: toNonNegativeInt(raw?.resonator_exp),
    weapon_exp: toNonNegativeInt(raw?.weapon_exp),
    echo_exp: toNonNegativeInt(raw?.echo_exp),
    premium_tuners: toNonNegativeInt(raw?.premium_tuners),
    crystal_solvents: toNonNegativeInt(raw?.crystal_solvents),
    generic_forgery_gold: toNonNegativeInt(raw?.generic_forgery_gold),
    generic_weekly_boss_mats: toNonNegativeInt(raw?.generic_weekly_boss_mats),
    forgery_gold_by_weapon_type: { ...(raw?.forgery_gold_by_weapon_type ?? {}) },
    weekly_boss_mats_by_key: { ...(raw?.weekly_boss_mats_by_key ?? {}) },
    overworld_boss_mats_by_key: { ...(raw?.overworld_boss_mats_by_key ?? {}) },
    ascension_flowers_by_key: { ...(raw?.ascension_flowers_by_key ?? {}) },
    updated_at: raw?.updated_at ?? "",
  };
}

function toNonNegativeInt(value: unknown): number {
  const num = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(num) || num <= 0) {
    return 0;
  }
  return Math.floor(num);
}

function generateWeaponInstanceId(weaponId: string): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `weapon-${weaponId}-${crypto.randomUUID().slice(0, 8)}`;
  }
  return `weapon-${weaponId}-${Date.now()}-${Math.floor(Math.random() * 10_000)}`;
}

function triggerJsonDownload(filename: string, content: string): void {
  if (typeof document === "undefined" || typeof URL === "undefined") {
    return;
  }
  if (typeof URL.createObjectURL !== "function") {
    return;
  }
  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  document.body.appendChild(anchor);
  anchor.click();
  document.body.removeChild(anchor);
  if (typeof URL.revokeObjectURL === "function") {
    URL.revokeObjectURL(url);
  }
}

interface CustomMaterialMapEditorProps {
  idPrefix: string;
  title: string;
  placeholder: string;
  entries: Record<string, number>;
  onUpsertEntry: (key: string, quantity: number) => void;
  onRemoveEntry: (key: string) => void;
}

function CustomMaterialMapEditor({
  idPrefix,
  title,
  placeholder,
  entries,
  onUpsertEntry,
  onRemoveEntry,
}: CustomMaterialMapEditorProps) {
  const [newKey, setNewKey] = useState("");
  const [newQty, setNewQty] = useState("1");

  const sortedEntries = useMemo(
    () => Object.entries(entries).sort(([a], [b]) => a.localeCompare(b)),
    [entries],
  );

  const handleAdd = () => {
    const trimmedKey = newKey.trim();
    if (!trimmedKey) {
      return;
    }
    const qty = toNonNegativeInt(newQty);
    onUpsertEntry(trimmedKey, qty);
    setNewKey("");
    setNewQty("1");
  };

  return (
    <div className="account-material-group" data-testid={`material-group-${idPrefix}`}>
      <h4 className="account-material-group-title">{title}</h4>

      <div className="account-material-add-row">
        <div className="field account-material-key-field">
          <label htmlFor={`${idPrefix}-new-key`}>Nom / clé</label>
          <input
            id={`${idPrefix}-new-key`}
            type="text"
            value={newKey}
            placeholder={placeholder}
            onChange={(e) => setNewKey(e.target.value)}
          />
        </div>
        <div className="field account-material-qty-field">
          <label htmlFor={`${idPrefix}-new-qty`}>Qté</label>
          <input
            id={`${idPrefix}-new-qty`}
            type="number"
            min={0}
            step={1}
            value={newQty}
            onChange={(e) => setNewQty(e.target.value)}
          />
        </div>
        <button
          type="button"
          className="btn btn-sm"
          onClick={handleAdd}
          disabled={!newKey.trim()}
          aria-label={`Ajouter ${title}`}
        >
          Ajouter
        </button>
      </div>

      {sortedEntries.length === 0 ? (
        <p className="text-muted field-hint">Aucun matériau renseigné.</p>
      ) : (
        <div className="account-material-list">
          {sortedEntries.map(([key, qty]) => (
            <div
              key={key}
              className="account-material-row"
              data-testid={`material-row-${idPrefix}-${key}`}
            >
              <span className="account-material-row-key">{key}</span>
              <div className="account-material-row-controls">
                <input
                  type="number"
                  min={0}
                  step={1}
                  aria-label={`Quantité ${key}`}
                  value={qty}
                  onChange={(e) => onUpsertEntry(key, toNonNegativeInt(e.target.value))}
                  className="account-material-inline-input"
                />
                <button
                  type="button"
                  className="btn btn-sm btn-danger"
                  aria-label={`Supprimer ${key}`}
                  onClick={() => onRemoveEntry(key)}
                >
                  Supprimer
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export function AccountInventorySection({
  catalog,
  echoCount,
  resonatorBuildCount,
  onListOwnedWeapons = listOwnedWeapons,
  onUpsertOwnedWeapon = upsertOwnedWeapon,
  onDeleteOwnedWeapon = deleteOwnedWeapon,
  onSyncOwnedWeaponsFromBuilds = syncOwnedWeaponsFromBuilds,
  onScanScreenWeaponOnce = scanScreenWeaponOnce,
  onStartWatchAndScanWeapons = startWatchAndScanWeapons,
  onStopWatchAndScanWeapons = stopWatchAndScanWeapons,
  onGetRuntimeStatus = getRuntimeStatus,
  onGetAccountResources = getAccountResources,
  onSaveAccountResources = saveAccountResources,
  onExportFullProfileJson = exportFullProfileJson,
  onImportFullProfileJson = importFullProfileJson,
  onImportAccountFromVideoOrFolder = importAccountFromVideoOrFolder,
  onRefreshAccountData,
  onOpenTeamRecommender,
  onOpenAccountRoadmap,
  onProfileRestored,
  onOwnedWeaponsChanged,
  onNotify,
}: AccountInventorySectionProps) {
  const catalogWeapons = catalog?.weapons ?? [];
  const catalogResonators = catalog?.resonators ?? [];
  const {
    status: localAssetsStatus,
    loading: localAssetsLoading,
    error: localAssetsError,
    setDirectory: setLocalAssetsDirectory,
  } = useLocalAssets();

  const [localAssetsDirInput, setLocalAssetsDirInput] = useState<string>(
    () => localAssetsStatus.dir ?? "",
  );
  const [localAssetsActionError, setLocalAssetsActionError] = useState<string | null>(null);

  useEffect(() => {
    setLocalAssetsDirInput(localAssetsStatus.dir ?? "");
  }, [localAssetsStatus.dir]);

  const weaponById = useMemo(
    () => new Map(catalogWeapons.map((weapon) => [weapon.id, weapon])),
    [catalogWeapons],
  );
  const resonatorById = useMemo(
    () => new Map(catalogResonators.map((res) => [res.id, res])),
    [catalogResonators],
  );

  // Owned weapons state
  const [ownedWeapons, setOwnedWeapons] = useState<OwnedWeapon[]>([]);
  const [weaponClassFilter, setWeaponClassFilter] = useState<WeaponClassFilter>("all");
  const [editingWeaponId, setEditingWeaponId] = useState<string | null>(null);
  const [editingWeaponLocked, setEditingWeaponLocked] = useState<boolean>(false);
  const [formWeaponId, setFormWeaponId] = useState<string>(() => catalogWeapons[0]?.id ?? "");
  const [formWeaponLevel, setFormWeaponLevel] = useState<string>("90");
  const [formWeaponRank, setFormWeaponRank] = useState<number>(1);
  const [formEquippedBy, setFormEquippedBy] = useState<string>("");
  const [isSavingWeapon, setIsSavingWeapon] = useState(false);
  const [deletingWeaponId, setDeletingWeaponId] = useState<string | null>(null);
  const [isSyncingWeapons, setIsSyncingWeapons] = useState(false);
  const [isScanningWeapon, setIsScanningWeapon] = useState(false);
  const [isWatchScanningWeapons, setIsWatchScanningWeapons] = useState(false);
  const [isTogglingWeaponWatch, setIsTogglingWeaponWatch] = useState(false);
  const [liveWeaponsDetectedCount, setLiveWeaponsDetectedCount] = useState(0);
  const [lastWeaponScan, setLastWeaponScan] = useState<WeaponScanResult | null>(null);
  const [weaponStatus, setWeaponStatus] = useState<string | null>(null);
  const [weaponError, setWeaponError] = useState<IpcError | null>(null);

  // Account resources state
  const [resources, setResources] = useState<AccountResources>(() => ({
    ...DEFAULT_ACCOUNT_RESOURCES,
  }));
  const [isSavingResources, setIsSavingResources] = useState(false);
  const [resourcesStatus, setResourcesStatus] = useState<string | null>(null);
  const [resourcesError, setResourcesError] = useState<IpcError | null>(null);

  // Optional Full Profile Export/Import JSON state
  const [isExportingProfile, setIsExportingProfile] = useState(false);
  const [isImportingProfile, setIsImportingProfile] = useState(false);
  const [profileImportText, setProfileImportText] = useState("");
  const [profileStatus, setProfileStatus] = useState<string | null>(null);
  const [profileError, setProfileError] = useState<IpcError | null>(null);

  // Offline Video / Frames Folder Batch Importer state
  const [offlineSourcePath, setOfflineSourcePath] = useState("");
  const [offlineFps, setOfflineFps] = useState<number>(2);
  const [offlineDryRun, setOfflineDryRun] = useState<boolean>(false);
  const [isRunningOfflineImport, setIsRunningOfflineImport] = useState(false);
  const [offlineImportReport, setOfflineImportReport] = useState<OfflineBoxImportReport | null>(
    null,
  );
  const [offlineImportSavedMode, setOfflineImportSavedMode] = useState<boolean>(false);
  const [offlineImportStatus, setOfflineImportStatus] = useState<string | null>(null);
  const [offlineImportError, setOfflineImportError] = useState<IpcError | null>(null);

  useEffect(() => {
    if (!formWeaponId && catalogWeapons.length > 0) {
      setFormWeaponId(catalogWeapons[0].id);
    }
  }, [catalogWeapons, formWeaponId]);

  const refreshOwnedWeapons = useCallback(async () => {
    try {
      const items = await onListOwnedWeapons();
      setOwnedWeapons(items);
      onOwnedWeaponsChanged?.(items);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setWeaponError(parsed);
      }
    }
  }, [onListOwnedWeapons, onOwnedWeaponsChanged]);

  const refreshAccountResources = useCallback(async () => {
    try {
      const loaded = await onGetAccountResources();
      setResources(normalizeResources(loaded));
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code !== "TAURI_UNAVAILABLE") {
        setResourcesError(parsed);
      }
    }
  }, [onGetAccountResources]);

  useEffect(() => {
    void refreshOwnedWeapons();
    void refreshAccountResources();
  }, [refreshAccountResources, refreshOwnedWeapons]);

  useEffect(() => {
    let cancelled = false;
    onGetRuntimeStatus()
      .then((status) => {
        if (!cancelled) {
          setIsWatchScanningWeapons(status.active_watch_scanner === "weapons");
        }
      })
      .catch(() => {
        // Keep idle default outside desktop runtime.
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
    let unlistenWeaponDetected: (() => void) | null = null;
    let unlistenScannerStatus: (() => void) | null = null;

    void listen<WeaponScanResult>(SCANNER_WEAPON_DETECTED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      const detected = event.payload;
      setLastWeaponScan(detected);
      setLiveWeaponsDetectedCount((prev) => prev + 1);
      const displayName = detected.weapon_name ?? detected.weapon_id ?? "Arme";
      const lvLabel = detected.level != null ? ` Lv.${detected.level}` : "";
      const rankLabel = detected.rank != null ? ` R${detected.rank}` : "";
      setWeaponStatus(
        detected.saved_weapon
          ? `Watch & Scan : arme détectée et enregistrée (${displayName}${lvLabel}${rankLabel}).`
          : `Watch & Scan : arme détectée (${displayName}${lvLabel}${rankLabel}).`,
      );
      void refreshOwnedWeapons();
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenWeaponDetected = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside desktop runtime.
      });

    void listen<ScannerStatusChangedPayload>(SCANNER_STATUS_CHANGED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      setIsWatchScanningWeapons(Boolean(event.payload.active) && event.payload.kind === "weapons");
    })
      .then((unlisten) => {
        if (cancelled) {
          unlisten();
        } else {
          unlistenScannerStatus = unlisten;
        }
      })
      .catch(() => {
        // Ignore event subscription errors outside desktop runtime.
      });

    return () => {
      cancelled = true;
      unlistenWeaponDetected?.();
      unlistenScannerStatus?.();
    };
  }, [refreshOwnedWeapons]);

  const filteredWeapons = useMemo(() => {
    if (weaponClassFilter === "all") {
      return ownedWeapons;
    }
    return ownedWeapons.filter((item) => {
      const def = weaponById.get(item.weapon_id);
      return def?.weapon_type === weaponClassFilter;
    });
  }, [ownedWeapons, weaponById, weaponClassFilter]);

  const resetWeaponForm = useCallback(() => {
    setEditingWeaponId(null);
    setEditingWeaponLocked(false);
    setFormWeaponId(catalogWeapons[0]?.id ?? "");
    setFormWeaponLevel("90");
    setFormWeaponRank(1);
    setFormEquippedBy("");
  }, [catalogWeapons]);

  const handleEditOwnedWeapon = (weapon: OwnedWeapon) => {
    setEditingWeaponId(weapon.id);
    setEditingWeaponLocked(weapon.locked);
    setFormWeaponId(weapon.weapon_id);
    setFormWeaponLevel(String(weapon.level));
    setFormWeaponRank(weapon.rank);
    setFormEquippedBy(weapon.equipped_by_resonator ?? "");
    setWeaponError(null);
    setWeaponStatus(null);
  };

  const handleSaveOwnedWeapon = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setWeaponError(null);
    setWeaponStatus(null);

    if (!formWeaponId) {
      setWeaponError({
        code: "INVALID_INPUT",
        message: "Sélectionnez une arme avant d'enregistrer.",
      });
      return;
    }

    const parsedLevel = Number(formWeaponLevel);
    const clampedLevel = Number.isFinite(parsedLevel)
      ? Math.max(1, Math.min(90, Math.round(parsedLevel)))
      : 90;
    const clampedRank = Math.max(1, Math.min(5, Math.round(formWeaponRank)));

    const payload: OwnedWeapon = {
      id: editingWeaponId ?? generateWeaponInstanceId(formWeaponId),
      weapon_id: formWeaponId,
      level: clampedLevel,
      rank: clampedRank,
      equipped_by_resonator: formEquippedBy.trim() ? formEquippedBy.trim() : null,
      locked: editingWeaponId ? editingWeaponLocked : false,
      updated_at: new Date().toISOString(),
    };

    setIsSavingWeapon(true);
    try {
      const saved = await onUpsertOwnedWeapon(payload);
      await refreshOwnedWeapons();
      const weaponName = weaponById.get(saved.weapon_id)?.name ?? saved.weapon_id;
      const actionLabel = editingWeaponId ? "mise à jour" : "ajoutée";
      setWeaponStatus(`Arme « ${weaponName} » (Lv.${saved.level} R${saved.rank}) ${actionLabel}.`);
      onNotify?.({
        tone: "success",
        title: editingWeaponId ? "Arme mise à jour" : "Arme ajoutée",
        detail: `${weaponName} · Lv.${saved.level} R${saved.rank}`,
      });
      resetWeaponForm();
    } catch (err) {
      setWeaponError(parseIpcError(err));
    } finally {
      setIsSavingWeapon(false);
    }
  };

  const handleDeleteOwnedWeapon = async (weapon: OwnedWeapon) => {
    setWeaponError(null);
    setWeaponStatus(null);
    setDeletingWeaponId(weapon.id);
    try {
      await onDeleteOwnedWeapon(weapon.id);
      if (editingWeaponId === weapon.id) {
        resetWeaponForm();
      }
      await refreshOwnedWeapons();
      const weaponName = weaponById.get(weapon.weapon_id)?.name ?? weapon.weapon_id;
      setWeaponStatus(`Arme « ${weaponName} » supprimée de l'inventaire.`);
      onNotify?.({
        tone: "info",
        title: "Arme supprimée",
        detail: weaponName,
      });
    } catch (err) {
      setWeaponError(parseIpcError(err));
    } finally {
      setDeletingWeaponId(null);
    }
  };

  const handleSyncFromBuilds = async () => {
    setWeaponError(null);
    setWeaponStatus(null);
    setIsSyncingWeapons(true);
    try {
      const synced = await onSyncOwnedWeaponsFromBuilds();
      setOwnedWeapons(synced);
      onOwnedWeaponsChanged?.(synced);
      setWeaponStatus(`${synced.length} arme(s) synchronisée(s) depuis vos builds persos.`);
      onNotify?.({
        tone: "success",
        title: "Armes importées depuis les builds",
        detail: `${synced.length} arme(s) en inventaire`,
      });
    } catch (err) {
      setWeaponError(parseIpcError(err));
    } finally {
      setIsSyncingWeapons(false);
    }
  };

  const handleScanScreenWeapon = async () => {
    setWeaponError(null);
    setWeaponStatus(null);
    setIsScanningWeapon(true);
    try {
      const result = await onScanScreenWeaponOnce(true);
      setLastWeaponScan(result);
      await refreshOwnedWeapons();
      if (result.weapon_name || result.weapon_id) {
        const displayName = result.weapon_name ?? result.weapon_id ?? "Arme";
        const lvLabel = result.level != null ? ` Lv.${result.level}` : "";
        const rankLabel = result.rank != null ? ` R${result.rank}` : "";
        setWeaponStatus(
          result.saved_weapon
            ? `Arme détectée et enregistrée : ${displayName}${lvLabel}${rankLabel}.`
            : `Arme détectée : ${displayName}${lvLabel}${rankLabel}.`,
        );
        onNotify?.({
          tone: "success",
          title: "Scan arme terminé",
          detail: `${displayName}${lvLabel}${rankLabel}`,
        });
      } else {
        setWeaponStatus("Scan terminé : aucune arme reconnue à l'écran.");
      }
    } catch (err) {
      setWeaponError(parseIpcError(err));
    } finally {
      setIsScanningWeapon(false);
    }
  };

  const handleToggleWatchAndScanWeapons = async () => {
    setWeaponError(null);
    setWeaponStatus(null);
    setIsTogglingWeaponWatch(true);
    try {
      if (isWatchScanningWeapons) {
        await onStopWatchAndScanWeapons();
        setIsWatchScanningWeapons(false);
        setWeaponStatus("Watch & Scan Armes arrêté.");
        onNotify?.({
          tone: "info",
          title: "Watch & Scan Armes arrêté",
        });
      } else {
        const started = await onStartWatchAndScanWeapons();
        if (started) {
          setIsWatchScanningWeapons(true);
          setWeaponStatus(
            "Watch & Scan Armes actif : parcourez vos armes dans le sac en jeu (scan automatique).",
          );
          onNotify?.({
            tone: "info",
            title: "Watch & Scan Armes actif",
            detail: "Parcourez vos armes dans le sac en jeu",
          });
        } else {
          setWeaponError({
            code: "SCANNER_BUSY",
            message:
              "Un autre Watch & Scan passif (Échos, Roster ou Armes) est déjà actif. Arrêtez-le d'abord.",
          });
        }
      }
    } catch (err) {
      setWeaponError(parseIpcError(err));
    } finally {
      setIsTogglingWeaponWatch(false);
    }
  };

  const handleSwitchMode = (nextMode: ResourceInventoryMode) => {
    setResources((prev) => ({
      ...prev,
      mode: nextMode,
    }));
    setResourcesStatus(null);
  };

  const handleQuickResourceChange = (key: QuickResourceNumericKey, rawValue: string) => {
    setResources((prev) => ({
      ...prev,
      [key]: toNonNegativeInt(rawValue),
    }));
  };

  const handleQuickResourceIncrement = (key: QuickResourceNumericKey, delta: number) => {
    setResources((prev) => ({
      ...prev,
      [key]: Math.max(0, prev[key] + delta),
    }));
  };

  const handleForgeryWeaponTypeChange = (weaponClass: WeaponType, rawValue: string) => {
    const qty = toNonNegativeInt(rawValue);
    setResources((prev) => ({
      ...prev,
      forgery_gold_by_weapon_type: {
        ...prev.forgery_gold_by_weapon_type,
        [weaponClass]: qty,
      },
    }));
  };

  const handleForgeryWeaponTypeIncrement = (weaponClass: WeaponType, delta: number) => {
    setResources((prev) => ({
      ...prev,
      forgery_gold_by_weapon_type: {
        ...prev.forgery_gold_by_weapon_type,
        [weaponClass]: Math.max(0, (prev.forgery_gold_by_weapon_type[weaponClass] ?? 0) + delta),
      },
    }));
  };

  const handleUpsertCustomMaterial = (
    mapKey: CustomMaterialMapKey,
    materialKey: string,
    quantity: number,
  ) => {
    setResources((prev) => ({
      ...prev,
      [mapKey]: {
        ...prev[mapKey],
        [materialKey]: Math.max(0, quantity),
      },
    }));
  };

  const handleRemoveCustomMaterial = (mapKey: CustomMaterialMapKey, materialKey: string) => {
    setResources((prev) => {
      const nextMap = { ...prev[mapKey] };
      delete nextMap[materialKey];
      return {
        ...prev,
        [mapKey]: nextMap,
      };
    });
  };

  const handleSaveResources = async () => {
    setResourcesError(null);
    setResourcesStatus(null);
    setIsSavingResources(true);
    try {
      const payload: AccountResources = {
        ...resources,
        updated_at: new Date().toISOString(),
      };
      const saved = await onSaveAccountResources(payload);
      setResources(normalizeResources(saved));
      const modeLabel = saved.mode === "detailed" ? "Mode Détaillé" : "Mode Rapide";
      setResourcesStatus(`Stock de ressources enregistré (${modeLabel}).`);
      onNotify?.({
        tone: "success",
        title: "Stock de ressources enregistré",
        detail: modeLabel,
      });
    } catch (err) {
      setResourcesError(parseIpcError(err));
    } finally {
      setIsSavingResources(false);
    }
  };

  const handleExportProfile = async () => {
    setProfileError(null);
    setProfileStatus(null);
    setIsExportingProfile(true);
    try {
      const snapshot = await onExportFullProfileJson();
      triggerJsonDownload("wuwa-helper-profile.json", snapshot);
      setProfileStatus("Sauvegarde complète du compte exportée (wuwa-helper-profile.json).");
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

  const handleProfileFileSelect = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const file = input.files?.[0];
    if (!file) {
      return;
    }
    try {
      const text = await file.text();
      setProfileImportText(text);
      setProfileError(null);
    } catch (err) {
      setProfileError(parseIpcError(err));
    } finally {
      input.value = "";
    }
  };

  const handleImportProfile = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setProfileError(null);
    setProfileStatus(null);
    if (!profileImportText.trim()) {
      setProfileError({
        code: "INVALID_INPUT",
        message: "Sélectionnez un fichier .json ou collez un profil avant d'importer.",
      });
      return;
    }
    setIsImportingProfile(true);
    try {
      const summary = await onImportFullProfileJson(profileImportText);
      const weaponsPart =
        summary.owned_weapons_imported !== undefined
          ? `, ${summary.owned_weapons_imported} arme(s)`
          : "";
      const detail = `${summary.imported_echoes} écho(s), ${summary.imported_builds} perso(s), ${summary.imported_teams} équipe(s)${weaponsPart}`;
      setProfileStatus(`Profil complet restauré : ${detail}.`);
      setProfileImportText("");
      onNotify?.({
        tone: "success",
        title: "Profil complet restauré",
        detail,
      });
      await Promise.all([refreshOwnedWeapons(), refreshAccountResources()]);
      onProfileRestored?.();
    } catch (err) {
      setProfileError(parseIpcError(err));
    } finally {
      setIsImportingProfile(false);
    }
  };

  const handleRunOfflineImport = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setOfflineImportError(null);
    setOfflineImportStatus(null);

    const trimmedPath = offlineSourcePath.trim();
    if (!trimmedPath) {
      setOfflineImportError({
        code: "INVALID_INPUT",
        message: "Indiquez le chemin d'une vidéo ou d'un dossier de captures avant de lancer.",
      });
      return;
    }

    const saveToDb = !offlineDryRun;
    setIsRunningOfflineImport(true);
    try {
      const report = await onImportAccountFromVideoOrFolder({
        source_path: trimmedPath,
        fps: offlineFps,
        save_to_db: saveToDb,
      });
      setOfflineImportReport(report);
      setOfflineImportSavedMode(saveToDb);

      const summaryDetail = `+${report.echoes_saved} Écho(s), +${report.resonators_updated} Perso(s), +${report.weapons_saved} Arme(s)`;
      if (saveToDb) {
        await refreshOwnedWeapons();
        await onRefreshAccountData?.();
        setOfflineImportStatus(`Import offline enregistré : ${summaryDetail}.`);
        onNotify?.({
          tone: "success",
          title: "Import offline terminé",
          detail: summaryDetail,
        });
      } else {
        setOfflineImportStatus(
          `Aperçu seul terminé (rien enregistré en base) : ${report.stable_frames_analyzed} frame(s) stable(s) analysée(s).`,
        );
      }
    } catch (err) {
      setOfflineImportError(parseIpcError(err));
    } finally {
      setIsRunningOfflineImport(false);
    }
  };

  const handleApplyLocalAssetsDir = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setLocalAssetsActionError(null);
    const trimmed = localAssetsDirInput.trim();
    try {
      const next = await setLocalAssetsDirectory(trimmed || null);
      const totalFound =
        next.counts.resonators + next.counts.weapons + next.counts.echoes + next.counts.sonatas;
      onNotify?.({
        tone: trimmed && !next.exists ? "info" : "success",
        title: trimmed ? "Pack d'assets local mis à jour" : "Pack d'assets local effacé",
        detail: trimmed
          ? next.exists
            ? `${totalFound} asset(s) détecté(s)`
            : "Dossier introuvable — vérifiez le chemin"
          : "Retour aux monogrammes & icônes SVG intégrés",
      });
    } catch (err) {
      setLocalAssetsActionError(parseIpcError(err).message);
    }
  };

  const handleClearLocalAssetsDir = async () => {
    setLocalAssetsActionError(null);
    try {
      await setLocalAssetsDirectory(null);
      setLocalAssetsDirInput("");
      onNotify?.({
        tone: "info",
        title: "Pack d'assets local effacé",
      });
    } catch (err) {
      setLocalAssetsActionError(parseIpcError(err).message);
    }
  };

  const totalLocalAssetsCount =
    localAssetsStatus.counts.resonators +
    localAssetsStatus.counts.weapons +
    localAssetsStatus.counts.echoes +
    localAssetsStatus.counts.sonatas;

  const resourceModeLabel = resources.mode === "detailed" ? "Détaillé" : "Rapide";

  return (
    <div className="page-stack" data-testid="account-inventory-section">
      {/* Bandeau de complétude du compte */}
      <section className="card card-wide" aria-labelledby="account-completeness-heading">
        <div className="section-header-row">
          <div>
            <h2 id="account-completeness-heading" className="card-title">
              Mon Compte — Armes &amp; Ressources
            </h2>
            <p className="card-description">
              Vue consolidée de votre inventaire pour alimenter le Recommandeur de Teams et la
              Roadmap Waveplates.
            </p>
          </div>
          <div className="action-group">
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void handleExportProfile()}
              disabled={isExportingProfile}
            >
              {isExportingProfile ? "Export..." : "Exporter profil JSON"}
            </button>
          </div>
        </div>

        <div className="account-summary-strip" data-testid="account-summary-strip">
          <div className="account-summary-metric" data-testid="account-summary-echoes">
            <span className="kv-label">Échos</span>
            <strong>{echoCount}</strong>
          </div>
          <div className="account-summary-metric" data-testid="account-summary-resonators">
            <span className="kv-label">Résonateurs</span>
            <strong>{resonatorBuildCount}</strong>
          </div>
          <div className="account-summary-metric" data-testid="account-summary-weapons">
            <span className="kv-label">Armes possédées</span>
            <strong>{ownedWeapons.length}</strong>
          </div>
          <div className="account-summary-metric" data-testid="account-summary-resource-mode">
            <span className="kv-label">Mode Ressources</span>
            <strong>{resourceModeLabel}</strong>
          </div>
        </div>

        {/* Parcours Compte (Phase 1 → 2 → 3) */}
        <div className="account-phase-checklist field-spaced" data-testid="account-phase-checklist">
          <div className="account-phase-header">
            <span className="account-phase-title">Parcours Compte (Phase 1 → 2 → 3)</span>
            <span className="text-muted account-phase-subtitle">
              1. Inventaire → 2. Recommandations Teams → 3. Roadmap Waveplates
            </span>
          </div>
          <div className="account-phase-body">
            <div className="account-phase-pills">
              <span
                className={`account-check-pill ${
                  echoCount > 0 ? "account-check-pill--ready" : "account-check-pill--pending"
                }`}
                data-testid="phase-check-echoes"
              >
                {echoCount > 0 ? "✓" : "○"} Échos ({echoCount})
              </span>
              <span
                className={`account-check-pill ${
                  resonatorBuildCount >= 3
                    ? "account-check-pill--ready"
                    : "account-check-pill--pending"
                }`}
                data-testid="phase-check-resonators"
              >
                {resonatorBuildCount >= 3 ? "✓" : "○"} Persos ({resonatorBuildCount}/3+)
              </span>
              <span
                className={`account-check-pill ${
                  ownedWeapons.length > 0
                    ? "account-check-pill--ready"
                    : "account-check-pill--pending"
                }`}
                data-testid="phase-check-weapons"
              >
                {ownedWeapons.length > 0 ? "✓" : "○"} Armes ({ownedWeapons.length})
              </span>
              <span
                className="account-check-pill account-check-pill--ready"
                data-testid="phase-check-resources"
              >
                ✓ Ressources ({resourceModeLabel})
              </span>
            </div>

            {(onOpenTeamRecommender || onOpenAccountRoadmap) && (
              <div className="account-phase-ctas">
                {onOpenTeamRecommender && (
                  <button
                    type="button"
                    className="btn btn-sm btn-primary"
                    data-testid="phase-cta-recommender"
                    onClick={onOpenTeamRecommender}
                  >
                    Analyser mes Teams →
                  </button>
                )}
                {onOpenAccountRoadmap && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    data-testid="phase-cta-roadmap"
                    onClick={onOpenAccountRoadmap}
                  >
                    Voir ma Roadmap →
                  </button>
                )}
              </div>
            )}
          </div>
        </div>

        {profileStatus && (
          <output className="hint-banner field-spaced" data-testid="account-profile-status">
            {profileStatus}
          </output>
        )}
        {profileError && (
          <div className="error-banner field-spaced" role="alert">
            <span className="error-code">{profileError.code}</span>
            <span>{profileError.message}</span>
          </div>
        )}

        <details className="ux-drawer field-spaced" data-testid="local-assets-drawer">
          <summary className="ux-drawer-summary">
            <span className="ux-drawer-title">
              <NavIcon kind="folder" size={15} />
              <span>Pack d'assets local (optionnel — portraits &amp; icônes)</span>
            </span>
            <span className="ux-drawer-badge" data-testid="local-assets-summary-badge">
              {localAssetsStatus.dir
                ? localAssetsStatus.exists
                  ? `${totalLocalAssetsCount} asset(s)`
                  : "Dossier introuvable"
                : "Optionnel"}
            </span>
          </summary>

          <div className="ux-drawer-body local-assets-drawer-body">
            <form className="local-assets-form" onSubmit={(e) => void handleApplyLocalAssetsDir(e)}>
              <div className="field local-assets-path-field">
                <label htmlFor="local-assets-dir-input">Dossier du pack d'assets local</label>
                <input
                  id="local-assets-dir-input"
                  data-testid="local-assets-dir-input"
                  type="text"
                  placeholder="C:\Users\...\wuwa-assets"
                  value={localAssetsDirInput}
                  onChange={(e) => setLocalAssetsDirInput(e.target.value)}
                />
              </div>
              <div className="action-group">
                <button
                  type="submit"
                  className="btn btn-sm btn-primary"
                  data-testid="local-assets-apply-btn"
                  disabled={localAssetsLoading}
                >
                  {localAssetsLoading ? "Analyse..." : "Appliquer"}
                </button>
                {localAssetsStatus.dir && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    data-testid="local-assets-clear-btn"
                    onClick={() => void handleClearLocalAssetsDir()}
                    disabled={localAssetsLoading}
                  >
                    Effacer
                  </button>
                )}
              </div>
            </form>

            <div className="local-assets-status-row">
              <span
                className={`local-assets-status-pill ${
                  localAssetsStatus.dir && localAssetsStatus.exists
                    ? "local-assets-status-pill--ok"
                    : localAssetsStatus.dir && !localAssetsStatus.exists
                      ? "local-assets-status-pill--warn"
                      : ""
                }`.trim()}
                data-testid="local-assets-status-pill"
              >
                {localAssetsStatus.counts.resonators} persos · {localAssetsStatus.counts.weapons}{" "}
                armes · {localAssetsStatus.counts.echoes} Échos · {localAssetsStatus.counts.sonatas}{" "}
                Sonatas
                {localAssetsStatus.dir && !localAssetsStatus.exists ? " (dossier introuvable)" : ""}
              </span>
            </div>

            {(localAssetsActionError || localAssetsError) && (
              <div className="error-banner" role="alert" data-testid="local-assets-error">
                <span>{localAssetsActionError ?? localAssetsError}</span>
              </div>
            )}

            <p className="text-muted local-assets-hint">
              Structure attendue : <code>resonators/&lt;id&gt;.png</code> ·{" "}
              <code>weapons/&lt;id&gt;.png</code> · <code>echoes/&lt;id&gt;.png</code> ·{" "}
              <code>sonatas/&lt;id&gt;.png</code>
            </p>
          </div>
        </details>

        <details className="ux-drawer field-spaced">
          <summary className="ux-drawer-summary">
            <span className="ux-drawer-title">⚙ Restaurer une sauvegarde complète (.json)</span>
            <span className="ux-drawer-badge">Backup</span>
          </summary>
          <div className="ux-drawer-body">
            <form className="page-stack" onSubmit={(e) => void handleImportProfile(e)}>
              <div className="field">
                <label htmlFor="account-profile-file">Fichier JSON de sauvegarde</label>
                <input
                  id="account-profile-file"
                  type="file"
                  accept=".json,application/json"
                  onChange={(e) => void handleProfileFileSelect(e)}
                />
              </div>
              <div className="field">
                <label htmlFor="account-profile-json">Contenu JSON du profil</label>
                <textarea
                  id="account-profile-json"
                  rows={3}
                  value={profileImportText}
                  placeholder='{"schema_version":"wuwa_helper_profile_v1", ...}'
                  onChange={(e) => setProfileImportText(e.target.value)}
                />
              </div>
              <div className="action-group">
                <button
                  type="submit"
                  className="btn btn-sm btn-primary"
                  disabled={isImportingProfile}
                >
                  {isImportingProfile ? "Importation..." : "Importer profil JSON"}
                </button>
              </div>
            </form>
          </div>
        </details>
      </section>

      {/* Section 0 — Import Batch Vidéo / Dossier (Offline 100 % 0-Touch) */}
      <section
        className="card card-wide"
        aria-labelledby="offline-box-import-heading"
        data-testid="offline-box-import-section"
      >
        <div className="section-header-row">
          <div>
            <h2 id="offline-box-import-heading" className="card-title">
              Import Batch Vidéo / Dossier (Offline 100 % 0-Touch)
            </h2>
            <p className="card-description">
              Filmez votre box (Échos, Persos, Armes, Forte, S0–S6) avec OBS/ShadowPlay, fermez le
              jeu, puis indiquez le chemin de la vidéo ou d'un dossier de captures.
            </p>
          </div>
          <span className="badge-zero-touch">100 % Offline · 0-Touch</span>
        </div>

        <form
          className="offline-import-form field-spaced"
          onSubmit={(e) => void handleRunOfflineImport(e)}
          data-testid="offline-import-form"
        >
          <div className="offline-import-grid">
            <div className="field offline-import-path-field">
              <label htmlFor="offline-import-source-path">
                Chemin de la vidéo ou du dossier de captures
              </label>
              <input
                id="offline-import-source-path"
                data-testid="offline-import-path-input"
                type="text"
                placeholder="C:\Videos\ma_box_wuwa.mp4 ou dossier de screenshots"
                value={offlineSourcePath}
                onChange={(e) => setOfflineSourcePath(e.target.value)}
              />
            </div>

            <div className="field offline-import-fps-field">
              <label htmlFor="offline-import-fps">Cadence (FPS)</label>
              <select
                id="offline-import-fps"
                data-testid="offline-import-fps-select"
                value={offlineFps}
                onChange={(e) => setOfflineFps(Number(e.target.value))}
              >
                <option value={1}>1 fps</option>
                <option value={2}>2 fps (Recommandé)</option>
                <option value={3}>3 fps</option>
              </select>
            </div>
          </div>

          <div className="offline-import-actions">
            <label className="telemetry-checkbox-label" htmlFor="offline-import-dry-run">
              <input
                id="offline-import-dry-run"
                data-testid="offline-import-dry-run"
                type="checkbox"
                checked={offlineDryRun}
                onChange={(e) => setOfflineDryRun(e.target.checked)}
              />
              <span>Aperçu seul (ne rien enregistrer)</span>
            </label>

            <button
              type="submit"
              className="btn btn-primary btn-sm"
              data-testid="offline-import-submit-btn"
              disabled={isRunningOfflineImport || !offlineSourcePath.trim()}
            >
              {isRunningOfflineImport ? "Analyse offline en cours..." : "Lancer l'import offline"}
            </button>
          </div>
        </form>

        {offlineImportStatus && (
          <output className="hint-banner field-spaced" data-testid="offline-import-status">
            {offlineImportStatus}
          </output>
        )}

        {offlineImportError && (
          <div
            className="error-banner field-spaced"
            role="alert"
            data-testid="offline-import-error"
          >
            <span className="error-code">{offlineImportError.code}</span>
            <span>{offlineImportError.message}</span>
          </div>
        )}

        {offlineImportReport && (
          <div className="offline-import-report field-spaced" data-testid="offline-import-report">
            <div className="section-header-row">
              <div className="badge-row">
                <span className="badge-cost">
                  {offlineImportReport.source_kind === "video" ? "Vidéo" : "Dossier de captures"}
                </span>
                <span
                  className={offlineImportSavedMode ? "badge-zero-touch" : "badge-sonata"}
                  data-testid="offline-import-mode-badge"
                >
                  {offlineImportSavedMode ? "Enregistré en base" : "Aperçu seul"}
                </span>
                <span className="text-muted">
                  <strong>{offlineImportReport.stable_frames_analyzed}</strong> /{" "}
                  {offlineImportReport.total_frames_scanned} frames stables analysées (
                  {offlineImportReport.skipped_frames} ignorée
                  {offlineImportReport.skipped_frames > 1 ? "s" : ""})
                </span>
              </div>
            </div>

            <div className="offline-import-metrics" data-testid="offline-import-metrics">
              <span className="badge-zero-touch">+{offlineImportReport.echoes_saved} Échos</span>
              <span className="badge-zero-touch">
                +{offlineImportReport.resonators_updated} Persos
              </span>
              <span className="badge-sonata">
                Forte : {offlineImportReport.forte_screens_parsed}
              </span>
              <span className="badge-sonata">S0–S6 : {offlineImportReport.chains_parsed}</span>
              <span className="badge-zero-touch">+{offlineImportReport.weapons_saved} Armes</span>
              <span className="badge-cost">
                Doublons ignorés :{" "}
                {offlineImportReport.echoes_duplicates + offlineImportReport.weapons_duplicates}
              </span>
            </div>

            {offlineImportReport.imported_resonator_names.length > 0 && (
              <div className="offline-import-lists" data-testid="offline-import-resonators">
                <span className="kv-label">Persos détectés :</span>
                <div className="badge-row">
                  {offlineImportReport.imported_resonator_names.map((name) => (
                    <span key={name} className="badge-sonata">
                      {name}
                    </span>
                  ))}
                </div>
              </div>
            )}

            {offlineImportReport.imported_weapon_names.length > 0 && (
              <div className="offline-import-lists" data-testid="offline-import-weapons">
                <span className="kv-label">Armes détectées :</span>
                <div className="badge-row">
                  {offlineImportReport.imported_weapon_names.map((name) => (
                    <span key={name} className="badge-cost">
                      {name}
                    </span>
                  ))}
                </div>
              </div>
            )}

            {offlineImportReport.warnings.length > 0 && (
              <ul className="compact-list" data-testid="offline-import-warnings">
                {offlineImportReport.warnings.map((warning, idx) => (
                  <li key={`${idx}-${warning}`} className="text-warn">
                    ⚠ {warning}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </section>

      {/* Section 1 — Inventaire d'Armes Possédées */}
      <section className="card card-wide" aria-labelledby="owned-weapons-heading">
        <div className="section-header-row">
          <div>
            <h2 id="owned-weapons-heading" className="card-title">
              Inventaire d'Armes Possédées
            </h2>
            <p className="card-description">
              Scannez vos armes depuis le sac en jeu (0-Touch), importez celles déjà équipées sur
              vos builds, ou saisissez-les manuellement.
            </p>
          </div>
          <div className="action-group">
            <button
              type="button"
              className="btn btn-primary btn-sm"
              onClick={() => void handleScanScreenWeapon()}
              disabled={isScanningWeapon}
            >
              {isScanningWeapon ? "Scan en cours..." : "Scanner arme à l'écran"}
            </button>
            <button
              type="button"
              className={`btn btn-sm ${isWatchScanningWeapons ? "btn-danger" : ""}`}
              data-testid="weapon-watch-toggle-btn"
              aria-pressed={isWatchScanningWeapons}
              onClick={() => void handleToggleWatchAndScanWeapons()}
              disabled={isTogglingWeaponWatch}
            >
              {isTogglingWeaponWatch
                ? "..."
                : isWatchScanningWeapons
                  ? "Arrêter Watch & Scan Armes"
                  : "Watch & Scan Armes (Auto)"}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void handleSyncFromBuilds()}
              disabled={isSyncingWeapons}
            >
              {isSyncingWeapons ? "Import..." : "Importer depuis mes builds persos"}
            </button>
          </div>
        </div>

        <div className="stage-buff-note hybrid-cv-hint" data-testid="hybrid-cv-scanner-hint">
          <span className="badge-zero-touch">CV Hybride (v1.6)</span>
          <span>
            <strong>Portraits appris auto</strong> : une fois un perso vu sur Overview, changer de
            perso depuis Arme / Échos / Forte / Chaîne est reconnu automatiquement ·{" "}
            <strong>Couleur de rareté + icônes Sonata/Substats + consensus multi-frames</strong>{" "}
            actifs automatiquement.
          </span>
        </div>

        {isWatchScanningWeapons && (
          <div
            className="passive-scanner-badges field-spaced"
            data-testid="weapon-watch-active-badge"
          >
            <span className="badge-zero-touch">Watch &amp; Scan Armes actif</span>
            {liveWeaponsDetectedCount > 0 && (
              <span className="watch-scan-counters">
                {liveWeaponsDetectedCount} arme(s) scannée(s)
              </span>
            )}
          </div>
        )}

        {weaponStatus && (
          <output className="hint-banner field-spaced" data-testid="owned-weapons-status">
            {weaponStatus}
          </output>
        )}

        {weaponError && (
          <div className="error-banner field-spaced" role="alert">
            <span className="error-code">{weaponError.code}</span>
            <span>{weaponError.message}</span>
          </div>
        )}

        {lastWeaponScan && (
          <div className="account-scan-result field-spaced" data-testid="weapon-scan-result">
            <div className="section-header-row">
              <strong>
                Dernier scan arme :{" "}
                {lastWeaponScan.weapon_name ?? lastWeaponScan.weapon_id ?? "Non identifiée"}
              </strong>
              <div className="badge-row">
                {lastWeaponScan.level !== null && (
                  <span className="badge-cost">Lv.{lastWeaponScan.level}</span>
                )}
                {lastWeaponScan.rank !== null && (
                  <span className="badge-sonata">R{lastWeaponScan.rank}</span>
                )}
                {lastWeaponScan.equipped_by_resonator && (
                  <span className="badge-locked">
                    Porteur :{" "}
                    {resonatorById.get(lastWeaponScan.equipped_by_resonator)?.name ??
                      lastWeaponScan.equipped_by_resonator}
                  </span>
                )}
              </div>
            </div>
            {lastWeaponScan.warnings.length > 0 && (
              <ul className="compact-list" data-testid="weapon-scan-warnings">
                {lastWeaponScan.warnings.map((warning, index) => (
                  <li key={`${index}-${warning}`} className="text-warn">
                    {warning}
                  </li>
                ))}
              </ul>
            )}
            {lastWeaponScan.raw_ocr_text.trim().length > 0 && (
              <details className="field-spaced">
                <summary>Texte OCR brut</summary>
                <pre className="code-preview">{lastWeaponScan.raw_ocr_text}</pre>
              </details>
            )}
          </div>
        )}

        {/* Formulaire manuel Ajouter / Modifier une arme */}
        <form
          className="account-weapon-form field-spaced"
          onSubmit={(e) => void handleSaveOwnedWeapon(e)}
          data-testid="owned-weapon-form"
        >
          {editingWeaponId && (
            <div className="edit-mode-banner" data-testid="weapon-edit-mode-banner">
              <span>Mode édition actif pour cette arme possédée.</span>
              <button type="button" className="btn btn-sm" onClick={resetWeaponForm}>
                Annuler édition
              </button>
            </div>
          )}

          <div className="form-grid">
            <div className="field field-span-2">
              <label htmlFor="owned-weapon-select">Arme</label>
              <select
                id="owned-weapon-select"
                value={formWeaponId}
                onChange={(e) => setFormWeaponId(e.target.value)}
              >
                {catalogWeapons.length === 0 ? (
                  <option value="">Catalogue d'armes indisponible</option>
                ) : (
                  catalogWeapons.map((weapon) => (
                    <option key={weapon.id} value={weapon.id}>
                      {weapon.name} ({weapon.weapon_type} · {weapon.rarity}★)
                    </option>
                  ))
                )}
              </select>
            </div>

            <div className="field">
              <label htmlFor="owned-weapon-level">Niveau arme (1–90)</label>
              <input
                id="owned-weapon-level"
                type="number"
                min={1}
                max={90}
                value={formWeaponLevel}
                onChange={(e) => setFormWeaponLevel(e.target.value)}
              />
            </div>

            <div className="field">
              <label htmlFor="owned-weapon-rank">Rang (R1–R5)</label>
              <select
                id="owned-weapon-rank"
                value={formWeaponRank}
                onChange={(e) => setFormWeaponRank(Number(e.target.value))}
              >
                {WEAPON_RANKS.map((rank) => (
                  <option key={rank} value={rank}>
                    R{rank}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="owned-weapon-carrier">Porteur (optionnel)</label>
              <select
                id="owned-weapon-carrier"
                value={formEquippedBy}
                onChange={(e) => setFormEquippedBy(e.target.value)}
              >
                <option value="">Aucun porteur</option>
                {catalogResonators.map((res) => (
                  <option key={res.id} value={res.id}>
                    {res.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="action-group field-spaced">
            <button
              type="submit"
              className="btn btn-primary btn-sm"
              disabled={isSavingWeapon || !formWeaponId}
            >
              {isSavingWeapon
                ? "Enregistrement..."
                : editingWeaponId
                  ? "Mettre à jour l'arme"
                  : "Enregistrer l'arme"}
            </button>
            {editingWeaponId && (
              <button type="button" className="btn btn-sm" onClick={resetWeaponForm}>
                Annuler édition
              </button>
            )}
          </div>
        </form>

        {/* Filtre par classe d'arme */}
        <fieldset
          className="account-weapon-filters field-spaced"
          aria-label="Filtrer par classe d'arme"
          data-testid="weapon-class-filters"
        >
          <button
            type="button"
            className={`btn btn-sm ${weaponClassFilter === "all" ? "btn-primary" : ""}`}
            aria-pressed={weaponClassFilter === "all"}
            onClick={() => setWeaponClassFilter("all")}
          >
            Toutes ({ownedWeapons.length})
          </button>
          {WEAPON_CLASSES.map((weaponClass) => {
            const count = ownedWeapons.filter(
              (item) => weaponById.get(item.weapon_id)?.weapon_type === weaponClass,
            ).length;
            return (
              <button
                key={weaponClass}
                type="button"
                className={`btn btn-sm ${weaponClassFilter === weaponClass ? "btn-primary" : ""}`}
                aria-pressed={weaponClassFilter === weaponClass}
                onClick={() => setWeaponClassFilter(weaponClass)}
              >
                {weaponClass} ({count})
              </button>
            );
          })}
        </fieldset>

        {/* Liste / grille des armes possédées */}
        {filteredWeapons.length === 0 ? (
          <p className="empty-state field-spaced" data-testid="owned-weapons-empty">
            {ownedWeapons.length === 0
              ? "Aucune arme enregistrée — scannez votre sac, importez depuis vos builds ou ajoutez une arme manuellement."
              : `Aucune arme de classe ${weaponClassFilter} dans votre inventaire.`}
          </p>
        ) : (
          <div className="roster-cards-grid field-spaced" data-testid="owned-weapons-list">
            {filteredWeapons.map((weapon) => {
              const def = weaponById.get(weapon.weapon_id);
              const weaponName = def?.name ?? weapon.weapon_id;
              const carrierName = weapon.equipped_by_resonator
                ? (resonatorById.get(weapon.equipped_by_resonator)?.name ??
                  weapon.equipped_by_resonator)
                : null;

              return (
                <article
                  key={weapon.id}
                  className="roster-build-card"
                  data-testid={`owned-weapon-card-${weapon.id}`}
                >
                  <div className="roster-card-header">
                    <div className="weapon-card-head">
                      <ItemAssetIcon
                        category="weapons"
                        itemId={weapon.weapon_id}
                        alt={weaponName}
                        size={28}
                        fallback={<WeaponTypeIcon weaponType={def?.weapon_type ?? ""} size={20} />}
                      />
                      <div>
                        <div className="weapon-row-main">
                          <h3 className="echo-card-title">{weaponName}</h3>
                          {def?.rarity && <RarityBadge rarity={def.rarity} compact />}
                        </div>
                        <div className="badge-row">
                          <span className="badge-cost">Lv.{weapon.level}</span>
                          <span className="badge-sonata">R{weapon.rank}</span>
                          {def?.weapon_type && (
                            <span className="badge-cost badge-icon-inline">
                              <WeaponTypeIcon weaponType={def.weapon_type} size={12} />
                              <span>{def.weapon_type}</span>
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  </div>

                  <div className="roster-card-meta">
                    <div>
                      <span className="kv-label">Porteur</span>
                      {carrierName ? (
                        <span className="badge-locked">{carrierName}</span>
                      ) : (
                        <span className="text-muted">Libre</span>
                      )}
                    </div>
                  </div>

                  <div className="roster-card-actions">
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => handleEditOwnedWeapon(weapon)}
                    >
                      Modifier
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-danger"
                      aria-label={`Supprimer ${weaponName}`}
                      onClick={() => void handleDeleteOwnedWeapon(weapon)}
                      disabled={deletingWeaponId === weapon.id}
                    >
                      {deletingWeaponId === weapon.id ? "Suppression..." : "Supprimer"}
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </section>

      {/* Section 2 — Stock de Ressources & Matériaux (2 Modes) */}
      <section className="card card-wide" aria-labelledby="account-resources-heading">
        <div className="section-header-row">
          <div>
            <h2 id="account-resources-heading" className="card-title">
              Stock de Ressources &amp; Matériaux
            </h2>
            <p className="card-description">
              Déduit automatiquement de la Roadmap pour calculer vos Waveplates nettes. Basculez
              entre Mode Rapide et Mode Détaillé sans perte de données.
            </p>
          </div>
          <fieldset
            className="account-mode-toggle"
            aria-label="Mode d'inventaire de ressources"
            data-testid="resource-mode-toggle"
          >
            <button
              type="button"
              className={`btn btn-sm ${resources.mode === "quick" ? "btn-primary" : ""}`}
              aria-pressed={resources.mode === "quick"}
              onClick={() => handleSwitchMode("quick")}
            >
              Mode Rapide
            </button>
            <button
              type="button"
              className={`btn btn-sm ${resources.mode === "detailed" ? "btn-primary" : ""}`}
              aria-pressed={resources.mode === "detailed"}
              onClick={() => handleSwitchMode("detailed")}
            >
              Mode Détaillé
            </button>
          </fieldset>
        </div>

        {/* Champs Mode Rapide (toujours visibles) */}
        <div className="account-resources-grid field-spaced" data-testid="quick-resources-grid">
          {QUICK_RESOURCE_FIELDS.map((spec) => (
            <div key={spec.key} className="account-resource-card">
              <div className="field">
                <label htmlFor={`res-${spec.key}`}>{spec.label}</label>
                <input
                  id={`res-${spec.key}`}
                  type="number"
                  min={0}
                  step={1}
                  value={resources[spec.key]}
                  onChange={(e) => handleQuickResourceChange(spec.key, e.target.value)}
                />
                <span className="text-muted field-hint">{spec.hint}</span>
              </div>
              <div className="account-resource-quick-btns">
                {spec.increments.map((inc) => (
                  <button
                    key={inc.label}
                    type="button"
                    className="btn btn-sm"
                    aria-label={`${spec.label} ${inc.label}`}
                    onClick={() => handleQuickResourceIncrement(spec.key, inc.amount)}
                  >
                    {inc.label}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>

        {/* Champs supplémentaires du Mode Détaillé */}
        {resources.mode === "detailed" && (
          <div
            className="account-detailed-block field-spaced"
            data-testid="detailed-resources-panel"
          >
            <div>
              <h3 className="subsection-title">Forgery (Or) par classe d'arme</h3>
              <div className="account-forgery-grid" data-testid="forgery-by-weapon-class-grid">
                {WEAPON_CLASSES.map((weaponClass) => {
                  const qty = resources.forgery_gold_by_weapon_type[weaponClass] ?? 0;
                  return (
                    <div key={weaponClass} className="account-resource-card">
                      <div className="field">
                        <label htmlFor={`forgery-${weaponClass}`}>Forgery {weaponClass}</label>
                        <input
                          id={`forgery-${weaponClass}`}
                          type="number"
                          min={0}
                          step={1}
                          value={qty}
                          onChange={(e) =>
                            handleForgeryWeaponTypeChange(weaponClass, e.target.value)
                          }
                        />
                      </div>
                      <div className="account-resource-quick-btns">
                        <button
                          type="button"
                          className="btn btn-sm"
                          aria-label={`Forgery ${weaponClass} +10`}
                          onClick={() => handleForgeryWeaponTypeIncrement(weaponClass, 10)}
                        >
                          +10
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          aria-label={`Forgery ${weaponClass} +100`}
                          onClick={() => handleForgeryWeaponTypeIncrement(weaponClass, 100)}
                        >
                          +100
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>

            <div className="account-custom-materials-grid">
              <CustomMaterialMapEditor
                idPrefix="weekly-boss"
                title="Matériaux Boss Hebdo"
                placeholder="ex. Dreamless Feather"
                entries={resources.weekly_boss_mats_by_key}
                onUpsertEntry={(key, qty) =>
                  handleUpsertCustomMaterial("weekly_boss_mats_by_key", key, qty)
                }
                onRemoveEntry={(key) => handleRemoveCustomMaterial("weekly_boss_mats_by_key", key)}
              />
              <CustomMaterialMapEditor
                idPrefix="overworld-boss"
                title="Matériaux Boss Overworld"
                placeholder="ex. Rage Tacet Core"
                entries={resources.overworld_boss_mats_by_key}
                onUpsertEntry={(key, qty) =>
                  handleUpsertCustomMaterial("overworld_boss_mats_by_key", key, qty)
                }
                onRemoveEntry={(key) =>
                  handleRemoveCustomMaterial("overworld_boss_mats_by_key", key)
                }
              />
              <CustomMaterialMapEditor
                idPrefix="ascension-flowers"
                title="Fleurs d'ascension"
                placeholder="ex. Pecok Flower"
                entries={resources.ascension_flowers_by_key}
                onUpsertEntry={(key, qty) =>
                  handleUpsertCustomMaterial("ascension_flowers_by_key", key, qty)
                }
                onRemoveEntry={(key) => handleRemoveCustomMaterial("ascension_flowers_by_key", key)}
              />
            </div>
          </div>
        )}

        {resourcesStatus && (
          <output className="hint-banner field-spaced" data-testid="account-resources-status">
            {resourcesStatus}
          </output>
        )}

        {resourcesError && (
          <div className="error-banner field-spaced" role="alert">
            <span className="error-code">{resourcesError.code}</span>
            <span>{resourcesError.message}</span>
          </div>
        )}

        <div className="form-footer field-spaced">
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleSaveResources()}
            disabled={isSavingResources}
          >
            {isSavingResources ? "Enregistrement..." : "Enregistrer le stock"}
          </button>
        </div>
      </section>
    </div>
  );
}
