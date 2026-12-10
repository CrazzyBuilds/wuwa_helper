import {
  type CSSProperties,
  type ReactNode,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { ELEMENT_COLORS, ElementIcon } from "./WuWaIcons";
import {
  type CommandInvoker,
  type Element,
  type LocalAssetsCategory,
  type LocalAssetsStatus,
  getLocalAssetsStatus,
  isTauriRuntime,
  parseIpcError,
  readLocalAssetDataUrl,
  setLocalAssetsDir,
} from "./ipc";

export const EMPTY_LOCAL_ASSETS_STATUS: LocalAssetsStatus = {
  dir: null,
  exists: false,
  counts: {
    resonators: 0,
    weapons: 0,
    echoes: 0,
    sonatas: 0,
  },
  available_keys: [],
};

export interface LocalAssetsContextValue {
  status: LocalAssetsStatus;
  loading: boolean;
  error: string | null;
  setDirectory: (dir: string | null) => Promise<LocalAssetsStatus>;
  refresh: () => Promise<LocalAssetsStatus>;
  getAssetUrl: (category: LocalAssetsCategory, assetId: string) => string | null;
}

export interface LocalAssetsProviderProps {
  children: ReactNode;
  initialStatus?: LocalAssetsStatus;
  initialUrls?: Record<string, string | null>;
  invoker?: CommandInvoker;
}

export interface ResonatorAvatarProps {
  resonatorId: string;
  name: string;
  element: Element;
  rarity?: number;
  size?: number;
  className?: string;
}

export interface ItemAssetIconProps {
  category: Exclude<LocalAssetsCategory, "resonators">;
  itemId: string;
  fallback: ReactNode;
  alt: string;
  size?: number;
  className?: string;
}

const KNOWN_RESONATOR_MONOGRAMS: Readonly<Record<string, string>> = {
  phrolova: "PH",
  shorekeeper: "SK",
  qiuyuan: "QY",
  jinhsi: "JH",
  changli: "CL",
  camellya: "CM",
  cartethyia: "CT",
  cantarella: "CN",
  yinlin: "YL",
  xiangli_yao: "XY",
  jiyan: "JY",
  zhezhi: "ZZ",
  sanhua: "SH",
  baizhi: "BZ",
  yangyang: "YY",
  chixia: "CX",
  jianxin: "JX",
  lingyang: "LY",
  danjin: "DJ",
  taoqi: "TQ",
  yuanwu: "YW",
  youhu: "YH",
  lumi: "LM",
  roccia: "RC",
  carlotta: "CR",
  brant: "BR",
  phoebe: "PB",
  zani: "ZN",
  ciaccona: "CC",
  lupa: "LP",
  augusta: "AG",
  iuno: "IU",
  galbrena: "GB",
  chisa: "CS",
  verina: "VR",
  encore: "EN",
  calcharo: "CC",
  mortefi: "MT",
  aalto: "AA",
  rover_spectro: "RS",
  rover_havoc: "RH",
  rover_aero: "RA",
};

export function getResonatorMonogram(name: string, resonatorId?: string): string {
  if (resonatorId) {
    const idKey = resonatorId.trim().toLowerCase();
    const mappedById = KNOWN_RESONATOR_MONOGRAMS[idKey];
    if (mappedById) {
      return mappedById;
    }
  }

  const trimmed = name.trim();
  const nameKey = trimmed.toLowerCase().replace(/[^a-z0-9]+/g, "_");
  const mappedByName = KNOWN_RESONATOR_MONOGRAMS[nameKey];
  if (mappedByName) {
    return mappedByName;
  }

  const cleaned = trimmed.replace(/\([^)]*\)/g, " ").trim();
  const words = cleaned
    .split(/[\s_-]+/)
    .map((word) => word.replace(/[^a-zA-Z0-9]/g, ""))
    .filter((word) => word.length > 0 && word.toLowerCase() !== "the");

  if (words.length >= 2) {
    return `${words[0][0]}${words[1][0]}`.toUpperCase();
  }
  if (words.length === 1) {
    return words[0].slice(0, 2).toUpperCase();
  }
  return "??";
}

function joinClasses(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

function normalizeAssetId(assetId: string): string {
  return assetId.trim().toLowerCase();
}

const DEFAULT_CONTEXT_VALUE: LocalAssetsContextValue = {
  status: EMPTY_LOCAL_ASSETS_STATUS,
  loading: false,
  error: null,
  setDirectory: async () => EMPTY_LOCAL_ASSETS_STATUS,
  refresh: async () => EMPTY_LOCAL_ASSETS_STATUS,
  getAssetUrl: () => null,
};

const LocalAssetsContext = createContext<LocalAssetsContextValue>(DEFAULT_CONTEXT_VALUE);

export function LocalAssetsProvider({
  children,
  initialStatus,
  initialUrls,
  invoker,
}: LocalAssetsProviderProps) {
  const [status, setStatus] = useState<LocalAssetsStatus>(
    initialStatus ?? EMPTY_LOCAL_ASSETS_STATUS,
  );
  const [loading, setLoading] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const [loadedUrls, setLoadedUrls] = useState<Record<string, string | null>>(() => {
    if (!initialUrls) {
      return {};
    }
    const normalized: Record<string, string | null> = {};
    for (const [k, v] of Object.entries(initialUrls)) {
      normalized[k.trim().toLowerCase()] = v;
    }
    return normalized;
  });

  const inFlightRef = useRef<Set<string>>(new Set());
  const generationRef = useRef<number>(0);
  const mountedRef = useRef<boolean>(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const canInvokeBackend = Boolean(invoker) || isTauriRuntime();

  const availableKeySet = useMemo(() => {
    const set = new Set<string>();
    for (const key of status.available_keys) {
      set.add(key.trim().toLowerCase());
    }
    return set;
  }, [status.available_keys]);

  const resetCache = useCallback(() => {
    generationRef.current += 1;
    inFlightRef.current.clear();
    setLoadedUrls({});
  }, []);

  const refresh = useCallback(async (): Promise<LocalAssetsStatus> => {
    if (!canInvokeBackend) {
      return EMPTY_LOCAL_ASSETS_STATUS;
    }
    setLoading(true);
    setError(null);
    try {
      const next = await getLocalAssetsStatus(invoker);
      if (mountedRef.current) {
        resetCache();
        setStatus(next);
      }
      return next;
    } catch (err) {
      const parsed = parseIpcError(err);
      if (mountedRef.current) {
        setError(parsed.message);
      }
      throw parsed;
    } finally {
      if (mountedRef.current) {
        setLoading(false);
      }
    }
  }, [canInvokeBackend, invoker, resetCache]);

  const setDirectory = useCallback(
    async (dir: string | null): Promise<LocalAssetsStatus> => {
      if (!canInvokeBackend) {
        return EMPTY_LOCAL_ASSETS_STATUS;
      }
      setLoading(true);
      setError(null);
      try {
        const next = await setLocalAssetsDir(dir, invoker);
        if (mountedRef.current) {
          resetCache();
          setStatus(next);
        }
        return next;
      } catch (err) {
        const parsed = parseIpcError(err);
        if (mountedRef.current) {
          setError(parsed.message);
        }
        throw parsed;
      } finally {
        if (mountedRef.current) {
          setLoading(false);
        }
      }
    },
    [canInvokeBackend, invoker, resetCache],
  );

  useEffect(() => {
    if (initialStatus !== undefined || !canInvokeBackend) {
      return;
    }
    let cancelled = false;
    setLoading(true);
    getLocalAssetsStatus(invoker)
      .then((loaded) => {
        if (!cancelled && mountedRef.current) {
          setStatus(loaded);
          setError(null);
        }
      })
      .catch((err) => {
        if (!cancelled && mountedRef.current) {
          setError(parseIpcError(err).message);
        }
      })
      .finally(() => {
        if (!cancelled && mountedRef.current) {
          setLoading(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [canInvokeBackend, initialStatus, invoker]);

  const getAssetUrl = useCallback(
    (category: LocalAssetsCategory, assetId: string): string | null => {
      const normalizedId = normalizeAssetId(assetId);
      if (!normalizedId) {
        return null;
      }
      const key = `${category}/${normalizedId}`;

      if (Object.prototype.hasOwnProperty.call(loadedUrls, key)) {
        return loadedUrls[key] ?? null;
      }

      if (!availableKeySet.has(key) || !canInvokeBackend) {
        return null;
      }

      if (!inFlightRef.current.has(key)) {
        inFlightRef.current.add(key);
        const capturedGeneration = generationRef.current;
        void readLocalAssetDataUrl(category, normalizedId, invoker)
          .then((dataUrl) => {
            if (!mountedRef.current || generationRef.current !== capturedGeneration) {
              return;
            }
            inFlightRef.current.delete(key);
            setLoadedUrls((prev) => ({ ...prev, [key]: dataUrl ?? null }));
          })
          .catch(() => {
            if (!mountedRef.current || generationRef.current !== capturedGeneration) {
              return;
            }
            inFlightRef.current.delete(key);
            setLoadedUrls((prev) => ({ ...prev, [key]: null }));
          });
      }

      return null;
    },
    [availableKeySet, canInvokeBackend, invoker, loadedUrls],
  );

  const value = useMemo<LocalAssetsContextValue>(
    () => ({
      status,
      loading,
      error,
      setDirectory,
      refresh,
      getAssetUrl,
    }),
    [status, loading, error, setDirectory, refresh, getAssetUrl],
  );

  return <LocalAssetsContext.Provider value={value}>{children}</LocalAssetsContext.Provider>;
}

export function useLocalAssets(): LocalAssetsContextValue {
  return useContext(LocalAssetsContext);
}

export function ResonatorAvatar({
  resonatorId,
  name,
  element,
  rarity = 5,
  size = 36,
  className,
}: ResonatorAvatarProps) {
  const { getAssetUrl } = useLocalAssets();
  const assetUrl = getAssetUrl("resonators", resonatorId);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);

  const tier = rarity >= 5 ? 5 : 4;
  const monogram = getResonatorMonogram(name, resonatorId);
  const elemColor = ELEMENT_COLORS[element];
  const pipSize = Math.max(10, Math.round(size * 0.34));
  const showImage = Boolean(assetUrl) && failedUrl !== assetUrl;

  const containerStyle: CSSProperties = {
    width: `${size}px`,
    height: `${size}px`,
    ["--avatar-elem-color" as string]: elemColor,
    fontSize: `${Math.max(10, Math.round(size * 0.34))}px`,
  };

  return (
    <span
      className={joinClasses(
        "wuwa-avatar",
        `wuwa-avatar--rarity-${tier}`,
        `wuwa-avatar--elem-${element.toLowerCase()}`,
        showImage ? "wuwa-avatar--image" : "wuwa-avatar--monogram",
        className,
      )}
      style={containerStyle}
      title={name}
      data-resonator-id={resonatorId}
    >
      {showImage && assetUrl ? (
        <img
          className="wuwa-avatar-img"
          src={assetUrl}
          alt={name}
          width={size}
          height={size}
          draggable={false}
          onError={() => setFailedUrl(assetUrl)}
        />
      ) : (
        <span className="wuwa-avatar-monogram" aria-label={name}>
          {monogram}
        </span>
      )}
      <span className="wuwa-avatar-pip" aria-hidden="true">
        <ElementIcon element={element} size={pipSize} />
      </span>
    </span>
  );
}

export function ItemAssetIcon({
  category,
  itemId,
  fallback,
  alt,
  size = 20,
  className,
}: ItemAssetIconProps) {
  const { getAssetUrl } = useLocalAssets();
  const assetUrl = getAssetUrl(category, itemId);
  const [failedUrl, setFailedUrl] = useState<string | null>(null);

  if (assetUrl && failedUrl !== assetUrl) {
    return (
      <img
        className={joinClasses("wuwa-item-asset-img", className)}
        src={assetUrl}
        alt={alt}
        width={size}
        height={size}
        draggable={false}
        style={{ width: `${size}px`, height: `${size}px` }}
        onError={() => setFailedUrl(assetUrl)}
      />
    );
  }

  return (
    <span
      className={joinClasses("wuwa-item-asset-fallback", className)}
      style={{ width: `${size}px`, height: `${size}px` }}
      title={alt}
    >
      {fallback}
    </span>
  );
}
