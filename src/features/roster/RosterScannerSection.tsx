import { listen } from "@tauri-apps/api/event";
import { type ChangeEvent, type FormEvent, useCallback, useEffect, useState } from "react";
import {
  type CaptureSettings,
  DEFAULT_CAPTURE_SETTINGS,
  DEFAULT_HUD_ROIS,
  type HudProfileId,
  type ImportCommunityRosterSummary,
  type IpcError,
  type NormalizedRect,
  type RosterCaptureDiagnosticsResult,
  type RosterScanResult,
  type RuntimeStatus,
  SCANNER_STATUS_CHANGED_EVENT,
  type SavedResonatorBuild,
  type ScannedResonatorStats,
  type ScannedRosterItem,
  type ScannerStatusChangedPayload,
  getCaptureSettings,
  getRuntimeStatus,
  importCommunityRosterJson,
  isTauriRuntime,
  parseIpcError,
  scanScreenRosterOnce,
  startWatchAndScanRoster,
  stopWatchAndScanRoster,
  testRosterCaptureDiagnostics,
  updateCaptureSettings,
} from "../../shared/ipc";

interface RoiDraft {
  x: string;
  y: string;
  w: string;
  h: string;
}

function rectToRoiDraft(rect: NormalizedRect): RoiDraft {
  return {
    x: String(Number((rect.x * 100).toFixed(1))),
    y: String(Number((rect.y * 100).toFixed(1))),
    w: String(Number((rect.w * 100).toFixed(1))),
    h: String(Number((rect.h * 100).toFixed(1))),
  };
}

function parseRoiDraftToRect(draft: RoiDraft): NormalizedRect | IpcError {
  const xPct = Number(draft.x);
  const yPct = Number(draft.y);
  const wPct = Number(draft.w);
  const hPct = Number(draft.h);
  if (
    !Number.isFinite(xPct) ||
    !Number.isFinite(yPct) ||
    !Number.isFinite(wPct) ||
    !Number.isFinite(hPct)
  ) {
    return {
      code: "INVALID_INPUT",
      message: "Les coordonnées ROI (X, Y, L, H) doivent être des nombres valides.",
    };
  }
  const x = xPct / 100;
  const y = yPct / 100;
  const w = wPct / 100;
  const h = hPct / 100;
  if (x < 0 || x >= 1 || y < 0 || y >= 1 || w < 0.01 || h < 0.01 || x + w > 1 || y + h > 1) {
    return {
      code: "INVALID_INPUT",
      message:
        "Zone ROI hors limites : X et Y dans [0, 99]%, largeur/hauteur >= 1%, et X+L / Y+H <= 100%.",
    };
  }
  return { x, y, w, h };
}

function formatSourceScreenBadge(sourceScreen: string): string {
  switch (sourceScreen) {
    case "resonator_overview":
      return "Aperçu Résonateur";
    case "resonator_weapon":
      return "Onglet Arme";
    case "resonator_chain":
      return "Chaîne de résonance (S0–S6)";
    case "resonator_forte":
      return "Forte (Compétences & Nœuds)";
    case "backpack_weapon":
      return "Sac → Armes";
    default:
      return "Écran inconnu";
  }
}

function formatScannedSummary(item: ScannedRosterItem): string {
  const parts: string[] = [];
  if (item.resonator_name) {
    parts.push(item.resonator_name);
  }
  if (item.resonator_level !== null) {
    parts.push(`Lv.${item.resonator_level}`);
  }
  if (item.sequence !== null) {
    parts.push(`S${item.sequence}`);
  }
  if (item.weapon_name) {
    parts.push(item.weapon_name);
  }
  if (item.weapon_level !== null) {
    parts.push(`Arme Lv.${item.weapon_level}`);
  }
  if (item.weapon_rank !== null) {
    parts.push(`R${item.weapon_rank}`);
  }
  if (item.forte_levels) {
    parts.push(`Forte ${item.forte_levels.join("/")}`);
  }
  if (item.forte_bonus_nodes_unlocked != null) {
    parts.push(`${item.forte_bonus_nodes_unlocked}/10 nœuds`);
  }
  return parts.length > 0 ? parts.join(" · ") : "Aucun Perso / Arme reconnu";
}

function buildOverviewStatChips(
  stats: ScannedResonatorStats | null | undefined,
): Array<{ key: string; label: string; highlight?: boolean }> {
  if (!stats) {
    return [];
  }
  const chips: Array<{ key: string; label: string; highlight?: boolean }> = [];
  if (typeof stats.hp === "number" && Number.isFinite(stats.hp)) {
    chips.push({ key: "hp", label: `HP ${Math.round(stats.hp).toLocaleString("en-US")}` });
  }
  if (typeof stats.atk === "number" && Number.isFinite(stats.atk)) {
    chips.push({ key: "atk", label: `ATK ${Math.round(stats.atk).toLocaleString("en-US")}` });
  }
  if (typeof stats.def === "number" && Number.isFinite(stats.def)) {
    chips.push({ key: "def", label: `DEF ${Math.round(stats.def).toLocaleString("en-US")}` });
  }
  if (typeof stats.energy_regen_pct === "number" && Number.isFinite(stats.energy_regen_pct)) {
    chips.push({ key: "er", label: `ER ${stats.energy_regen_pct.toFixed(1)}%` });
  }
  if (typeof stats.crit_rate_pct === "number" && Number.isFinite(stats.crit_rate_pct)) {
    chips.push({
      key: "cr",
      label: `Crit. Rate ${stats.crit_rate_pct.toFixed(1)}%`,
      highlight: true,
    });
  }
  if (typeof stats.crit_dmg_pct === "number" && Number.isFinite(stats.crit_dmg_pct)) {
    chips.push({
      key: "cd",
      label: `Crit. DMG ${stats.crit_dmg_pct.toFixed(1)}%`,
      highlight: true,
    });
  }
  return chips;
}

export interface RosterScannerSectionProps {
  activeResonatorId: string;
  resonatorNamesById?: Record<string, string>;
  liveDetectedCount?: number;
  defaultExpanded?: boolean;
  expandRequestKey?: number;
  onScanScreenRosterOnce?: (activeResonatorId?: string | null) => Promise<RosterScanResult>;
  onTestRosterCaptureDiagnostics?: () => Promise<RosterCaptureDiagnosticsResult>;
  onStartWatchAndScanRoster?: () => Promise<boolean>;
  onStopWatchAndScanRoster?: () => Promise<boolean>;
  onGetRuntimeStatus?: () => Promise<RuntimeStatus>;
  onImportCommunityRosterJson?: (rawJson: string) => Promise<ImportCommunityRosterSummary>;
  onGetCaptureSettings?: () => Promise<CaptureSettings>;
  onUpdateCaptureSettings?: (settings: CaptureSettings) => Promise<CaptureSettings>;
  onBuildSaved?: (build: SavedResonatorBuild) => void;
  onBuildsUpdated: () => Promise<void>;
  onEchoesUpdated?: () => Promise<void>;
}

export function RosterScannerSection({
  activeResonatorId,
  resonatorNamesById,
  liveDetectedCount = 0,
  defaultExpanded = true,
  expandRequestKey = 0,
  onScanScreenRosterOnce = scanScreenRosterOnce,
  onTestRosterCaptureDiagnostics = testRosterCaptureDiagnostics,
  onStartWatchAndScanRoster = startWatchAndScanRoster,
  onStopWatchAndScanRoster = stopWatchAndScanRoster,
  onGetRuntimeStatus = getRuntimeStatus,
  onImportCommunityRosterJson = importCommunityRosterJson,
  onGetCaptureSettings = getCaptureSettings,
  onUpdateCaptureSettings = updateCaptureSettings,
  onBuildSaved,
  onBuildsUpdated,
  onEchoesUpdated,
}: RosterScannerSectionProps) {
  const [isExpanded, setIsExpanded] = useState<boolean>(defaultExpanded);
  const [isScanningOnce, setIsScanningOnce] = useState(false);
  const [lastScanResult, setLastScanResult] = useState<RosterScanResult | null>(null);
  const [scanStatus, setScanStatus] = useState<string | null>(null);
  const [scanError, setScanError] = useState<IpcError | null>(null);

  const [isWatchScanning, setIsWatchScanning] = useState(false);
  const [isTogglingWatch, setIsTogglingWatch] = useState(false);
  const [localDetectedCount, setLocalDetectedCount] = useState(0);

  const [isTestingDiag, setIsTestingDiag] = useState(false);
  const [diagResult, setDiagResult] = useState<RosterCaptureDiagnosticsResult | null>(null);
  const [diagError, setDiagError] = useState<IpcError | null>(null);

  const [captureSettings, setCaptureSettings] = useState<CaptureSettings>(DEFAULT_CAPTURE_SETTINGS);
  const [roverNicknameDraft, setRoverNicknameDraft] = useState<string>("");
  const [isSavingRoverNickname, setIsSavingRoverNickname] = useState<boolean>(false);
  const [roverNicknameStatus, setRoverNicknameStatus] = useState<string | null>(null);
  const [roverNicknameError, setRoverNicknameError] = useState<IpcError | null>(null);
  const [roiDraft, setRoiDraft] = useState<RoiDraft>(() =>
    rectToRoiDraft(DEFAULT_HUD_ROIS["16:9"].resonator_panel),
  );
  const [isSavingRoi, setIsSavingRoi] = useState(false);
  const [roiStatus, setRoiStatus] = useState<string | null>(null);
  const [roiError, setRoiError] = useState<IpcError | null>(null);

  const [communityJson, setCommunityJson] = useState("");
  const [isImportingCommunity, setIsImportingCommunity] = useState(false);
  const [communitySummary, setCommunitySummary] = useState<ImportCommunityRosterSummary | null>(
    null,
  );
  const [communityError, setCommunityError] = useState<IpcError | null>(null);

  const totalDetectedCount = localDetectedCount + liveDetectedCount;

  const loadCaptureSettings = useCallback(async () => {
    try {
      const loaded = await onGetCaptureSettings();
      const profileKey: HudProfileId = loaded.hud_profile === "21:9" ? "21:9" : "16:9";
      setCaptureSettings(loaded);
      setRoverNicknameDraft(loaded.rover_nickname ?? "");
      const effectiveRect =
        loaded.roi_overrides?.resonator_panel ?? DEFAULT_HUD_ROIS[profileKey].resonator_panel;
      setRoiDraft(rectToRoiDraft(effectiveRect));
    } catch {
      // Keep default 16:9 resonator_panel coordinates outside Tauri runtime.
    }
  }, [onGetCaptureSettings]);

  useEffect(() => {
    if (defaultExpanded && expandRequestKey >= 0) {
      setIsExpanded(true);
    }
  }, [defaultExpanded, expandRequestKey]);

  useEffect(() => {
    void loadCaptureSettings();
  }, [loadCaptureSettings]);

  useEffect(() => {
    let cancelled = false;
    onGetRuntimeStatus()
      .then((status) => {
        if (!cancelled) {
          setIsWatchScanning(status.active_watch_scanner === "roster");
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
    let unlistenScannerStatus: (() => void) | null = null;

    void listen<ScannerStatusChangedPayload>(SCANNER_STATUS_CHANGED_EVENT, (event) => {
      if (cancelled) {
        return;
      }
      setIsWatchScanning(Boolean(event.payload.active) && event.payload.kind === "roster");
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
      unlistenScannerStatus?.();
    };
  }, []);

  const handleScanOnce = async () => {
    setScanError(null);
    setScanStatus(null);
    setIsScanningOnce(true);
    try {
      const result = await onScanScreenRosterOnce(activeResonatorId || null);
      setLastScanResult(result);
      if (result.saved_build) {
        onBuildSaved?.(result.saved_build);
      }
      if (result.updated && result.saved_build) {
        setLocalDetectedCount((prev) => prev + 1);
        const linkedName =
          resonatorNamesById?.[result.saved_build.resonator_id] ??
          result.scanned.resonator_name ??
          result.saved_build.resonator_id;
        setScanStatus(
          `Build mis à jour (Lié à : ${linkedName}) : ${formatScannedSummary(result.scanned)} (${formatSourceScreenBadge(result.scanned.source_screen)}).`,
        );
        await onBuildsUpdated();
      } else if (result.updated === false && result.scanned.weapon_name) {
        setScanStatus(
          `Arme détectée (${result.scanned.weapon_name}${result.scanned.weapon_level ? ` Lv.${result.scanned.weapon_level}` : ""}) — scannez d'abord l'Aperçu du Résonateur compatible (ou sélectionnez-le) pour l'associer.`,
        );
      } else if (result.scanned.resonator_name) {
        setScanStatus(
          `Détecté : ${formatScannedSummary(result.scanned)} — sélectionnez un Résonateur dans le formulaire pour associer ce build.`,
        );
      } else {
        setScanStatus(
          result.scanned.warnings[0] ??
            "Aucun Résonateur ou Arme reconnu dans la zone capturée. Vérifiez l'aperçu visuel ROI.",
        );
      }
    } catch (err) {
      setScanError(parseIpcError(err));
    } finally {
      setIsScanningOnce(false);
    }
  };

  const handleToggleWatchScan = async () => {
    setScanError(null);
    setScanStatus(null);
    setIsTogglingWatch(true);
    try {
      if (isWatchScanning) {
        await onStopWatchAndScanRoster();
        setIsWatchScanning(false);
        setScanStatus("Watch & Scan Passif Persos/Armes arrêté.");
      } else {
        const started = await onStartWatchAndScanRoster();
        if (started) {
          setIsWatchScanning(true);
          setScanStatus(
            "Watch & Scan Passif actif : parcourez vos Résonateurs (Aperçu → Arme) en jeu.",
          );
        } else {
          setScanError({
            code: "SCANNER_BUSY",
            message:
              "Un autre Watch & Scan passif (Échos ou Roster) est déjà actif. Arrêtez-le d'abord.",
          });
        }
      }
    } catch (err) {
      setScanError(parseIpcError(err));
    } finally {
      setIsTogglingWatch(false);
    }
  };

  const handleTestDiagnostics = async () => {
    setDiagError(null);
    setIsTestingDiag(true);
    try {
      const diag = await onTestRosterCaptureDiagnostics();
      setDiagResult(diag);
      setRoiDraft(rectToRoiDraft(diag.resonator_roi));
    } catch (err) {
      setDiagError(parseIpcError(err));
    } finally {
      setIsTestingDiag(false);
    }
  };

  const handleRoiFieldChange = (field: keyof RoiDraft, value: string) => {
    setRoiDraft((prev) => ({ ...prev, [field]: value }));
    setRoiError(null);
    setRoiStatus(null);
  };

  const handleSaveRoverNickname = async () => {
    setRoverNicknameError(null);
    setRoverNicknameStatus(null);
    const trimmed = roverNicknameDraft.trim();
    const nextNickname = trimmed.length > 0 ? trimmed : null;
    setIsSavingRoverNickname(true);
    try {
      const nextSettings: CaptureSettings = {
        ...captureSettings,
        rover_nickname: nextNickname,
      };
      const saved = await onUpdateCaptureSettings(nextSettings);
      setCaptureSettings(saved);
      setRoverNicknameDraft(saved.rover_nickname ?? "");
      setRoverNicknameStatus(
        saved.rover_nickname
          ? `Pseudo Rover enregistré : « ${saved.rover_nickname} ».`
          : "Pseudo Rover effacé.",
      );
    } catch (err) {
      setRoverNicknameError(parseIpcError(err));
    } finally {
      setIsSavingRoverNickname(false);
    }
  };

  const handleSaveRoiOverride = async () => {
    setRoiError(null);
    setRoiStatus(null);
    const parsed = parseRoiDraftToRect(roiDraft);
    if ("code" in parsed) {
      setRoiError(parsed);
      return;
    }

    setIsSavingRoi(true);
    try {
      const nextSettings: CaptureSettings = {
        ...captureSettings,
        roi_overrides: {
          stage_timer: captureSettings.roi_overrides?.stage_timer ?? null,
          echo_details_panel: captureSettings.roi_overrides?.echo_details_panel ?? null,
          resonator_panel: parsed,
          ...(captureSettings.roi_overrides?.whiwa_score
            ? { whiwa_score: captureSettings.roi_overrides.whiwa_score }
            : {}),
        },
      };
      const saved = await onUpdateCaptureSettings(nextSettings);
      setCaptureSettings(saved);
      const profileKey: HudProfileId = saved.hud_profile === "21:9" ? "21:9" : "16:9";
      setRoiDraft(
        rectToRoiDraft(
          saved.roi_overrides?.resonator_panel ?? DEFAULT_HUD_ROIS[profileKey].resonator_panel,
        ),
      );
      setRoiStatus("Zone ROI Perso/Arme enregistrée dans les paramètres de capture.");
    } catch (err) {
      setRoiError(parseIpcError(err));
    } finally {
      setIsSavingRoi(false);
    }
  };

  const handleResetRoiOverride = async () => {
    setRoiError(null);
    setRoiStatus(null);
    const profileKey: HudProfileId = captureSettings.hud_profile === "21:9" ? "21:9" : "16:9";
    setIsSavingRoi(true);
    try {
      const nextSettings: CaptureSettings = {
        ...captureSettings,
        roi_overrides: {
          stage_timer: captureSettings.roi_overrides?.stage_timer ?? null,
          echo_details_panel: captureSettings.roi_overrides?.echo_details_panel ?? null,
          resonator_panel: null,
          ...(captureSettings.roi_overrides?.whiwa_score
            ? { whiwa_score: captureSettings.roi_overrides.whiwa_score }
            : {}),
        },
      };
      const saved = await onUpdateCaptureSettings(nextSettings);
      setCaptureSettings(saved);
      setRoiDraft(rectToRoiDraft(DEFAULT_HUD_ROIS[profileKey].resonator_panel));
      setRoiStatus(`Zone ROI réinitialisée sur le preset ${profileKey}.`);
    } catch (err) {
      setRoiError(parseIpcError(err));
    } finally {
      setIsSavingRoi(false);
    }
  };

  const handleCommunityFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.target;
    const file = input.files?.[0];
    if (!file) {
      return;
    }
    try {
      const text = await file.text();
      setCommunityJson(text);
      setCommunityError(null);
    } catch (err) {
      setCommunityError(parseIpcError(err));
    } finally {
      input.value = "";
    }
  };

  const handleImportCommunityJson = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setCommunityError(null);
    setCommunitySummary(null);

    if (!communityJson.trim()) {
      setCommunityError({
        code: "INVALID_INPUT",
        message:
          "Collez un JSON WuWa_Inventory_Kamera ou chargez un fichier .json avant d'importer.",
      });
      return;
    }

    setIsImportingCommunity(true);
    try {
      const summary = await onImportCommunityRosterJson(communityJson);
      setCommunitySummary(summary);
      await onBuildsUpdated();
      if (summary.echoes_imported > 0 && onEchoesUpdated) {
        await onEchoesUpdated();
      }
    } catch (err) {
      setCommunityError(parseIpcError(err));
    } finally {
      setIsImportingCommunity(false);
    }
  };

  return (
    <section
      className="card card-wide"
      aria-labelledby="roster-scanner-heading"
      data-testid="roster-scanner-section"
    >
      <details
        className="toa-vigor-details"
        open={isExpanded}
        onToggle={(e) => setIsExpanded(e.currentTarget.open)}
        data-testid="roster-scanner-details"
      >
        <summary className="toa-vigor-summary">
          <div className="toa-vigor-summary-title">
            <h2 id="roster-scanner-heading" className="card-title">
              Scanner 0-Touch Persos &amp; Armes (façon Inventory Kamera passif)
            </h2>
            <p className="card-description">
              Capture passive 0-Touch (aucun clic ni injection) du menu Personnage (Aperçu &amp;
              Arme) ou Sac → Armes, plus import JSON complet communautaire.
            </p>
          </div>
          <div className="toa-vigor-summary-pills">
            <span className="badge-zero-touch">0-Touch Strict</span>
            {isWatchScanning && (
              <span className="badge-sonata" data-testid="roster-watch-active-badge">
                Watch &amp; Scan actif
              </span>
            )}
            {(isWatchScanning || totalDetectedCount > 0) && (
              <span className="badge-cost" data-testid="roster-watch-count-badge">
                {totalDetectedCount} build(s) synchronisé(s)
              </span>
            )}
          </div>
        </summary>

        <div className="toa-vigor-body">
          {/* Passive OCR Scanner Controls */}
          <div className="passive-scanner-bar" data-testid="roster-passive-scanner-bar">
            <div className="passive-scanner-header">
              <strong>Scanner OCR Passif (Menu Personnage &amp; Sac → Armes)</strong>
              <span className="text-muted">
                Parcourez vos Résonateurs (Aperçu → Arme) à la main : niveau, arme et rang sont
                enregistrés automatiquement.
              </span>
            </div>

            <div className="action-group">
              <button
                type="button"
                className="btn btn-sm btn-primary"
                onClick={() => void handleScanOnce()}
                disabled={isScanningOnce}
              >
                {isScanningOnce ? "Scan en cours..." : "Scanner écran Perso / Arme"}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${isWatchScanning ? "btn-danger" : ""}`}
                onClick={() => void handleToggleWatchScan()}
                disabled={isTogglingWatch}
                data-testid="roster-watch-toggle-btn"
              >
                {isTogglingWatch
                  ? "Basculement..."
                  : isWatchScanning
                    ? "Arrêter Watch & Scan Passif"
                    : "Watch & Scan Passif"}
              </button>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => void handleTestDiagnostics()}
                disabled={isTestingDiag}
              >
                {isTestingDiag ? "Capture ROI..." : "Aperçu Visuel ROI"}
              </button>
            </div>

            <form
              className="rover-nickname-bar"
              data-testid="roster-rover-nickname-form"
              onSubmit={(e) => {
                e.preventDefault();
                void handleSaveRoverNickname();
              }}
            >
              <div className="rover-nickname-row">
                <div className="field rover-nickname-field">
                  <label htmlFor="roster-rover-nickname">Pseudo Rover en jeu (optionnel)</label>
                  <input
                    id="roster-rover-nickname"
                    type="text"
                    placeholder="Ex: CrazzyBuilds"
                    value={roverNicknameDraft}
                    onChange={(e) => {
                      setRoverNicknameDraft(e.target.value);
                      setRoverNicknameStatus(null);
                      setRoverNicknameError(null);
                    }}
                    data-testid="roster-rover-nickname-input"
                  />
                </div>
                <button
                  type="submit"
                  className="btn btn-sm"
                  disabled={isSavingRoverNickname}
                  data-testid="roster-rover-nickname-save-btn"
                >
                  {isSavingRoverNickname ? "Enregistrement..." : "Enregistrer"}
                </button>
              </div>
              <p
                className="rover-nickname-hint text-muted"
                data-testid="roster-rover-nickname-hint"
              >
                Renseignez votre pseudo en jeu pour reconnaître Rover (Havoc/Spectro/Aero/Electro)
                sans jamais confondre un autre perso. Pour changer de perso pendant un scan, passez
                1s sur Aperçu (Overview).
              </p>
              {roverNicknameStatus && (
                <div
                  className="success-banner"
                  aria-live="polite"
                  data-testid="roster-rover-nickname-status"
                >
                  {roverNicknameStatus}
                </div>
              )}
              {roverNicknameError && (
                <div
                  className="error-banner"
                  role="alert"
                  data-testid="roster-rover-nickname-error"
                >
                  <span className="error-code">{roverNicknameError.code}</span>
                  <span>{roverNicknameError.message}</span>
                </div>
              )}
            </form>

            {scanStatus && (
              <div className="success-banner" aria-live="polite" data-testid="roster-scan-status">
                {scanStatus}
              </div>
            )}

            {scanError && (
              <div className="error-banner" role="alert" data-testid="roster-scan-error">
                <span className="error-code">{scanError.code}</span>
                <span>{scanError.message}</span>
              </div>
            )}

            {lastScanResult && (
              <div className="info-box" data-testid="roster-last-scan-summary">
                <div className="info-box-row">
                  <span className="badge-sonata">
                    {formatSourceScreenBadge(lastScanResult.scanned.source_screen)}
                  </span>
                  <strong>{formatScannedSummary(lastScanResult.scanned)}</strong>
                  {lastScanResult.updated && (
                    <span className="badge-zero-touch">Enregistré SQLite</span>
                  )}
                </div>
                {lastScanResult.saved_build && (
                  <div className="roster-scan-linked-row" data-testid="roster-last-scan-linked">
                    <span className="badge-sonata">
                      Lié à :{" "}
                      {resonatorNamesById?.[lastScanResult.saved_build.resonator_id] ??
                        lastScanResult.scanned.resonator_name ??
                        lastScanResult.saved_build.resonator_id}
                    </span>
                    <span className="badge-cost">
                      Lv.{lastScanResult.saved_build.level} · S
                      {lastScanResult.saved_build.sequence_node}
                    </span>
                    {(lastScanResult.saved_build.weapon_id ||
                      lastScanResult.scanned.weapon_name) && (
                      <span className="badge-cost" data-testid="roster-last-scan-weapon-badge">
                        Arme Lv.
                        {lastScanResult.saved_build.weapon_id
                          ? (lastScanResult.saved_build.weapon_level ?? 90)
                          : (lastScanResult.scanned.weapon_level ?? 90)}{" "}
                        R{lastScanResult.saved_build.weapon_rank}
                      </span>
                    )}
                    {lastScanResult.saved_build.forte_levels && (
                      <span className="badge-cost" data-testid="roster-last-scan-forte-badge">
                        Forte {lastScanResult.saved_build.forte_levels.join("/")} ·{" "}
                        {lastScanResult.saved_build.forte_bonus_nodes_unlocked ?? 0}/10 nœuds
                      </span>
                    )}
                  </div>
                )}
                {buildOverviewStatChips(lastScanResult.scanned.overview_stats).length > 0 && (
                  <div className="roster-overview-stats" data-testid="roster-last-scan-stats">
                    {buildOverviewStatChips(lastScanResult.scanned.overview_stats).map((chip) => (
                      <span
                        key={chip.key}
                        className={`substat-chip substat-pill ${chip.highlight ? "substat-pill--crit" : ""}`.trim()}
                      >
                        {chip.label}
                      </span>
                    ))}
                  </div>
                )}
              </div>
            )}

            {diagError && (
              <div className="error-banner" role="alert" data-testid="roster-diag-error">
                <span className="error-code">{diagError.code}</span>
                <span>{diagError.message}</span>
              </div>
            )}

            {diagResult && (
              <div className="capture-diagnostics-card" data-testid="roster-diag-preview">
                <div className="capture-diagnostics-header">
                  <strong>Aperçu visuel ROI — Panneau Perso / Arme (resonator_panel)</strong>
                  <div className="action-group">
                    <span className="text-muted">
                      Cible : <code>{diagResult.capture_target}</code> · HUD{" "}
                      <code>{diagResult.hud_profile}</code> · {diagResult.frame_width}×
                      {diagResult.frame_height} · Luma {diagResult.mean_luma.toFixed(1)}/255
                    </span>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => setDiagResult(null)}
                    >
                      Fermer
                    </button>
                  </div>
                </div>

                {diagResult.looks_black && (
                  <div
                    className="warning-banner"
                    role="alert"
                    data-testid="roster-diag-black-warning"
                  >
                    ⚠️ Écran noir détecté ! Passez le jeu en Fenêtré sans bordure (Borderless) ou
                    vérifiez la cible de capture dans l'onglet Télémétrie.
                  </div>
                )}

                {diagResult.parsed && (
                  <div className="info-box" data-testid="roster-diag-parsed-badge">
                    <div className="info-box-row">
                      <span className="badge-sonata">
                        {formatSourceScreenBadge(diagResult.parsed.source_screen)}
                      </span>
                      <strong>{formatScannedSummary(diagResult.parsed)}</strong>
                    </div>
                    {buildOverviewStatChips(diagResult.parsed.overview_stats).length > 0 && (
                      <div
                        className="roster-overview-stats"
                        data-testid="roster-diag-overview-stats"
                      >
                        {buildOverviewStatChips(diagResult.parsed.overview_stats).map((chip) => (
                          <span
                            key={chip.key}
                            className={`substat-chip substat-pill ${chip.highlight ? "substat-pill--crit" : ""}`.trim()}
                          >
                            {chip.label}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                <div className="capture-diagnostics-previews">
                  <figure className="capture-diagnostics-figure">
                    <figcaption>Crop brut (resonator_panel)</figcaption>
                    <img
                      src={diagResult.raw_crop_png_base64}
                      alt="Crop brut du panneau Résonateur / Arme"
                      className="capture-diagnostics-img capture-diagnostics-img--echo"
                      data-testid="roster-diag-raw-img"
                    />
                  </figure>
                  <figure className="capture-diagnostics-figure">
                    <figcaption>Prétraité N&amp;B OCR (dark-on-white)</figcaption>
                    <img
                      src={diagResult.preprocessed_png_base64}
                      alt="Crop prétraité noir sur blanc pour OCR"
                      className="capture-diagnostics-img capture-diagnostics-img--echo"
                      data-testid="roster-diag-bw-img"
                    />
                  </figure>
                </div>

                {diagResult.raw_ocr_text && (
                  <div className="echo-diag-raw-ocr-block">
                    <span className="kv-label">Texte OCR brut lu</span>
                    <pre className="code-preview" data-testid="roster-diag-raw-ocr">
                      {diagResult.raw_ocr_text}
                    </pre>
                  </div>
                )}
              </div>
            )}

            {/* ROI Fine-Tuning for resonator_panel */}
            <div className="roi-calibration-section" data-testid="roster-roi-calibration">
              <div className="roi-calibration-group">
                <div className="roi-calibration-group-header">
                  <span className="roi-calibration-group-label">
                    Calibrage fin ROI — Panneau Perso / Arme (<code>resonator_panel</code>, %)
                  </span>
                  <div className="action-group">
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void handleResetRoiOverride()}
                      disabled={isSavingRoi}
                    >
                      Réinitialiser ROI
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      onClick={() => void handleSaveRoiOverride()}
                      disabled={isSavingRoi}
                    >
                      {isSavingRoi ? "Enregistrement..." : "Sauvegarder ROI"}
                    </button>
                  </div>
                </div>
                <div className="roi-calibration-grid">
                  <div className="field">
                    <label htmlFor="roster-roi-x">X (%)</label>
                    <input
                      id="roster-roi-x"
                      type="number"
                      step="0.5"
                      min="0"
                      max="99"
                      value={roiDraft.x}
                      onChange={(e) => handleRoiFieldChange("x", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roster-roi-y">Y (%)</label>
                    <input
                      id="roster-roi-y"
                      type="number"
                      step="0.5"
                      min="0"
                      max="99"
                      value={roiDraft.y}
                      onChange={(e) => handleRoiFieldChange("y", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roster-roi-w">Largeur (%)</label>
                    <input
                      id="roster-roi-w"
                      type="number"
                      step="0.5"
                      min="1"
                      max="100"
                      value={roiDraft.w}
                      onChange={(e) => handleRoiFieldChange("w", e.target.value)}
                    />
                  </div>
                  <div className="field">
                    <label htmlFor="roster-roi-h">Hauteur (%)</label>
                    <input
                      id="roster-roi-h"
                      type="number"
                      step="0.5"
                      min="1"
                      max="100"
                      value={roiDraft.h}
                      onChange={(e) => handleRoiFieldChange("h", e.target.value)}
                    />
                  </div>
                </div>
                {roiStatus && (
                  <div
                    className="success-banner"
                    aria-live="polite"
                    data-testid="roster-roi-status"
                  >
                    {roiStatus}
                  </div>
                )}
                {roiError && (
                  <div className="error-banner" role="alert" data-testid="roster-roi-error">
                    <span className="error-code">{roiError.code}</span>
                    <span>{roiError.message}</span>
                  </div>
                )}
              </div>
            </div>
          </div>

          {/* Community JSON Roster Importer — collapsed by default for progressive disclosure */}
          <details className="ux-drawer" data-testid="roster-json-import-drawer">
            <summary className="ux-drawer-summary">
              <span className="ux-drawer-title">
                ⚙ Import JSON &amp; Backup complet (WuWa_Inventory_Kamera)
              </span>
              <span className="ux-drawer-badge">Optionnel</span>
            </summary>
            <div className="ux-drawer-body">
              <div className="roster-community-import" data-testid="community-roster-import-panel">
                <h3 className="subsection-title">Import JSON complet (WuWa_Inventory_Kamera)</h3>
                <p className="text-muted">
                  Importez en une fois vos Résonateurs, Armes et Échos depuis un export{" "}
                  <code>WuWa_Inventory_Kamera</code> ou JSON communautaire.
                </p>

                <form onSubmit={(e) => void handleImportCommunityJson(e)}>
                  <div className="field">
                    <label htmlFor="community-roster-file">Charger un fichier JSON (.json)</label>
                    <input
                      id="community-roster-file"
                      type="file"
                      accept=".json,application/json"
                      onChange={(e) => void handleCommunityFileChange(e)}
                    />
                  </div>

                  <div className="field field-spaced">
                    <label htmlFor="community-roster-textarea">
                      Payload JSON complet (characters / weapons / echoes)
                    </label>
                    <textarea
                      id="community-roster-textarea"
                      rows={4}
                      placeholder='{"characters":[{"name":"Jinhsi","level":90,"sequence":2,"weapon":{"name":"Ages of Harvest","rank":1}}],"echoes":[...]}'
                      value={communityJson}
                      onChange={(e) => setCommunityJson(e.target.value)}
                    />
                  </div>

                  {communityError && (
                    <div className="error-banner" role="alert" data-testid="community-import-error">
                      <span className="error-code">{communityError.code}</span>
                      <span>{communityError.message}</span>
                    </div>
                  )}

                  {communitySummary && (
                    <div className="info-box" data-testid="community-import-summary">
                      <div className="info-box-row">
                        <strong>Import communautaire réussi :</strong>
                        <span className="badge-zero-touch">
                          {communitySummary.builds_imported} build(s) importé(s)
                        </span>
                        <span className="badge-sonata">
                          {communitySummary.echoes_imported} écho(s) importé(s)
                        </span>
                        {communitySummary.skipped_characters.length > 0 && (
                          <span className="badge-warn">
                            {communitySummary.skipped_characters.length} perso(s) ignoré(s)
                          </span>
                        )}
                        {communitySummary.skipped_echoes.length > 0 && (
                          <span className="badge-warn">
                            {communitySummary.skipped_echoes.length} écho(s) ignoré(s)
                          </span>
                        )}
                      </div>
                    </div>
                  )}

                  <div className="form-footer">
                    <button
                      type="submit"
                      className="btn btn-primary"
                      disabled={isImportingCommunity}
                    >
                      {isImportingCommunity ? "Import en cours..." : "Importer Roster & Échos JSON"}
                    </button>
                  </div>
                </form>
              </div>
            </div>
          </details>
        </div>
      </details>
    </section>
  );
}
