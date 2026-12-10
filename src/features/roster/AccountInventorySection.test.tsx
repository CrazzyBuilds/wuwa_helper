import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { LocalAssetsProvider } from "../../shared/LocalAssetsContext";
import type {
  AccountResources,
  CommandInvoker,
  LocalAssetsStatus,
  OfflineBoxImportReport,
  OfflineBoxImportRequest,
  OwnedWeapon,
  StaticCatalogResponse,
  WeaponScanResult,
} from "../../shared/ipc";
import { AccountInventorySection } from "./AccountInventorySection";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [
    {
      id: "phrolova",
      name: "Phrolova",
      element: "Havoc",
      rarity: 5,
      weapon_type: "Rectifier",
      base_stats_lvl90: {
        id: "phrolova",
        name: "Phrolova",
        element: "Havoc",
        level: 90,
        base_atk: 438,
        base_hp: 10500,
        base_def: 1180,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
    {
      id: "jinhsi",
      name: "Jinhsi",
      element: "Spectro",
      rarity: 5,
      weapon_type: "Broadblade",
      base_stats_lvl90: {
        id: "jinhsi",
        name: "Jinhsi",
        element: "Spectro",
        level: 90,
        base_atk: 412.5,
        base_hp: 10825,
        base_def: 1258,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
    {
      id: "camellya",
      name: "Camellya",
      element: "Havoc",
      rarity: 5,
      weapon_type: "Sword",
      base_stats_lvl90: {
        id: "camellya",
        name: "Camellya",
        element: "Havoc",
        level: 90,
        base_atk: 450,
        base_hp: 10325,
        base_def: 1161,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
  ],
  weapons: [
    {
      id: "lethean_elegy",
      name: "Lethean Elegy",
      weapon_type: "Rectifier",
      rarity: 5,
      ranks: [],
    },
    {
      id: "ages_of_harvest",
      name: "Ages of Harvest",
      weapon_type: "Broadblade",
      rarity: 5,
      ranks: [],
    },
    {
      id: "emerald_of_genesis",
      name: "Emerald of Genesis",
      weapon_type: "Sword",
      rarity: 5,
      ranks: [],
    },
  ],
  toa_floors: [],
};

const EMPTY_RESOURCES: AccountResources = {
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

describe("AccountInventorySection", () => {
  it("renders account completeness counters accurately", async () => {
    const initialWeapons: OwnedWeapon[] = [
      {
        id: "ow-1",
        weapon_id: "lethean_elegy",
        level: 90,
        rank: 1,
        equipped_by_resonator: "phrolova",
        locked: false,
        updated_at: "2026-12-09T10:00:00Z",
      },
      {
        id: "ow-2",
        weapon_id: "ages_of_harvest",
        level: 80,
        rank: 2,
        equipped_by_resonator: "jinhsi",
        locked: false,
        updated_at: "2026-12-09T10:00:00Z",
      },
    ];

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={42}
        resonatorBuildCount={7}
        onListOwnedWeapons={vi.fn().mockResolvedValue(initialWeapons)}
        onGetAccountResources={vi.fn().mockResolvedValue({ ...EMPTY_RESOURCES, mode: "detailed" })}
      />,
    );

    expect(screen.getByTestId("account-summary-echoes")).toHaveTextContent("42");
    expect(screen.getByTestId("account-summary-resonators")).toHaveTextContent("7");
    await waitFor(() => {
      expect(screen.getByTestId("account-summary-weapons")).toHaveTextContent("2");
      expect(screen.getByTestId("account-summary-resource-mode")).toHaveTextContent("Détaillé");
    });
  });

  it("supports adding, editing, filtering by weapon class, and deleting owned weapons manually", async () => {
    const user = userEvent.setup();
    let store: OwnedWeapon[] = [
      {
        id: "ow-existing",
        weapon_id: "ages_of_harvest",
        level: 80,
        rank: 1,
        equipped_by_resonator: "jinhsi",
        locked: false,
        updated_at: "2026-12-09T10:00:00Z",
      },
    ];

    const mockList = vi.fn(async () => [...store]);
    const mockUpsert = vi.fn(async (weapon: OwnedWeapon) => {
      store = [...store.filter((w) => w.id !== weapon.id), weapon];
      return weapon;
    });
    const mockDelete = vi.fn(async (id: string) => {
      store = store.filter((w) => w.id !== id);
      return true;
    });

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={10}
        resonatorBuildCount={2}
        onListOwnedWeapons={mockList}
        onUpsertOwnedWeapon={mockUpsert}
        onDeleteOwnedWeapon={mockDelete}
        onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
      />,
    );

    await screen.findByTestId("owned-weapon-card-ow-existing");

    // Add a Rectifier weapon manually
    await user.selectOptions(screen.getByLabelText("Arme"), "lethean_elegy");
    const levelInput = screen.getByLabelText("Niveau arme (1–90)");
    await user.clear(levelInput);
    await user.type(levelInput, "90");
    await user.selectOptions(screen.getByLabelText("Rang (R1–R5)"), "3");
    await user.selectOptions(screen.getByLabelText("Porteur (optionnel)"), "phrolova");

    await user.click(screen.getByRole("button", { name: "Enregistrer l'arme" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledWith(
        expect.objectContaining({
          weapon_id: "lethean_elegy",
          level: 90,
          rank: 3,
          equipped_by_resonator: "phrolova",
        }),
      );
    });

    expect(screen.getByTestId("account-summary-weapons")).toHaveTextContent("2");

    // Filter by weapon class: Broadblade -> shows only Ages of Harvest
    const filters = screen.getByTestId("weapon-class-filters");
    await user.click(within(filters).getByRole("button", { name: /Broadblade/ }));
    expect(screen.getByTestId("owned-weapon-card-ow-existing")).toBeInTheDocument();
    expect(screen.queryByText("Lethean Elegy", { selector: "h3" })).not.toBeInTheDocument();

    // Filter by Rectifier -> shows only Lethean Elegy
    await user.click(within(filters).getByRole("button", { name: /Rectifier/ }));
    expect(screen.queryByTestId("owned-weapon-card-ow-existing")).not.toBeInTheDocument();
    expect(screen.getByText("Lethean Elegy", { selector: "h3" })).toBeInTheDocument();

    // Back to Toutes
    await user.click(within(filters).getByRole("button", { name: /Toutes/ }));

    // Edit existing weapon
    const existingCard = screen.getByTestId("owned-weapon-card-ow-existing");
    await user.click(within(existingCard).getByRole("button", { name: "Modifier" }));
    expect(screen.getByTestId("weapon-edit-mode-banner")).toBeInTheDocument();

    const editLevelInput = screen.getByLabelText("Niveau arme (1–90)");
    await user.clear(editLevelInput);
    await user.type(editLevelInput, "90");
    await user.selectOptions(screen.getByLabelText("Rang (R1–R5)"), "2");
    await user.click(screen.getByRole("button", { name: "Mettre à jour l'arme" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenLastCalledWith(
        expect.objectContaining({
          id: "ow-existing",
          weapon_id: "ages_of_harvest",
          level: 90,
          rank: 2,
        }),
      );
    });
    expect(screen.getByTestId("owned-weapon-card-ow-existing")).toHaveTextContent("Lv.90");
    expect(screen.getByTestId("owned-weapon-card-ow-existing")).toHaveTextContent("R2");

    // Delete existing weapon
    await user.click(
      within(screen.getByTestId("owned-weapon-card-ow-existing")).getByRole("button", {
        name: "Supprimer Ages of Harvest",
      }),
    );

    await waitFor(() => {
      expect(mockDelete).toHaveBeenCalledWith("ow-existing");
    });
    expect(screen.queryByTestId("owned-weapon-card-ow-existing")).not.toBeInTheDocument();
    expect(screen.getByTestId("account-summary-weapons")).toHaveTextContent("1");
  });

  it("triggers syncOwnedWeaponsFromBuilds and scanScreenWeaponOnce(true) and displays scan warnings", async () => {
    const user = userEvent.setup();
    let store: OwnedWeapon[] = [];

    const mockList = vi.fn(async () => [...store]);
    const mockSync = vi.fn(async () => {
      store = [
        {
          id: "ow-sync-1",
          weapon_id: "lethean_elegy",
          level: 90,
          rank: 1,
          equipped_by_resonator: "phrolova",
          locked: false,
          updated_at: "2026-12-09T11:00:00Z",
        },
      ];
      return [...store];
    });
    const scanResult: WeaponScanResult = {
      weapon_id: "emerald_of_genesis",
      weapon_name: "Emerald of Genesis",
      level: 80,
      rank: 2,
      equipped_by_resonator: "camellya",
      saved_weapon: {
        id: "ow-scan-1",
        weapon_id: "emerald_of_genesis",
        level: 80,
        rank: 2,
        equipped_by_resonator: "camellya",
        locked: false,
        updated_at: "2026-12-09T11:05:00Z",
      },
      raw_ocr_text: "Emerald of Genesis Lv.80/90 Rank 2 Equipped: Camellya",
      warnings: ["Rang confirmé via heuristique OCR"],
    };
    const mockScan = vi.fn(async (saveToInventory?: boolean) => {
      if (saveToInventory && scanResult.saved_weapon) {
        store = [...store, scanResult.saved_weapon];
      }
      return scanResult;
    });

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={5}
        resonatorBuildCount={1}
        onListOwnedWeapons={mockList}
        onSyncOwnedWeaponsFromBuilds={mockSync}
        onScanScreenWeaponOnce={mockScan}
        onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
      />,
    );

    // Sync from builds
    await user.click(screen.getByRole("button", { name: "Importer depuis mes builds persos" }));
    await waitFor(() => {
      expect(mockSync).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByTestId("owned-weapon-card-ow-sync-1")).toHaveTextContent(
      "Lethean Elegy",
    );

    // Scan weapon on screen
    await user.click(screen.getByRole("button", { name: "Scanner arme à l'écran" }));
    await waitFor(() => {
      expect(mockScan).toHaveBeenCalledWith(true);
    });

    const scanBanner = await screen.findByTestId("weapon-scan-result");
    expect(scanBanner).toHaveTextContent("Emerald of Genesis");
    expect(scanBanner).toHaveTextContent("Lv.80");
    expect(scanBanner).toHaveTextContent("R2");
    expect(screen.getByTestId("weapon-scan-warnings")).toHaveTextContent(
      "Rang confirmé via heuristique OCR",
    );
    expect(await screen.findByTestId("owned-weapon-card-ow-scan-1")).toHaveTextContent(
      "Emerald of Genesis",
    );
  });

  it("switches between Mode Rapide and Mode Détaillé without losing entered values and saves AccountResources", async () => {
    const user = userEvent.setup();
    const mockSaveResources = vi.fn(async (resources: AccountResources) => resources);
    const mockNotify = vi.fn();

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={12}
        resonatorBuildCount={3}
        onListOwnedWeapons={vi.fn().mockResolvedValue([])}
        onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
        onSaveAccountResources={mockSaveResources}
        onNotify={mockNotify}
      />,
    );

    // Quick mode default: increment Shell Credits +100k and Premium Tuners +100
    await user.click(screen.getByRole("button", { name: "Shell Credits +100k" }));
    await user.click(screen.getByRole("button", { name: "Premium Tuners +100" }));
    await user.click(screen.getByRole("button", { name: "Crystal Solvents +10" }));

    expect(screen.getByLabelText("Shell Credits")).toHaveValue(100_000);
    expect(screen.getByLabelText("Premium Tuners")).toHaveValue(100);
    expect(screen.getByLabelText("Crystal Solvents")).toHaveValue(10);
    expect(screen.queryByTestId("detailed-resources-panel")).not.toBeInTheDocument();

    // Switch to Mode Détaillé -> quick values preserved
    await user.click(screen.getByRole("button", { name: "Mode Détaillé" }));
    expect(screen.getByTestId("detailed-resources-panel")).toBeInTheDocument();
    expect(screen.getByLabelText("Shell Credits")).toHaveValue(100_000);
    expect(screen.getByLabelText("Premium Tuners")).toHaveValue(100);

    // Edit Forgery Rectifier and add custom Weekly Boss mat
    await user.click(screen.getByRole("button", { name: "Forgery Rectifier +10" }));
    expect(screen.getByLabelText("Forgery Rectifier")).toHaveValue(10);

    const weeklyGroup = screen.getByTestId("material-group-weekly-boss");
    await user.type(within(weeklyGroup).getByLabelText("Nom / clé"), "Dreamless Feather");
    const qtyInput = within(weeklyGroup).getByLabelText("Qté");
    await user.clear(qtyInput);
    await user.type(qtyInput, "6");
    await user.click(
      within(weeklyGroup).getByRole("button", { name: "Ajouter Matériaux Boss Hebdo" }),
    );

    expect(screen.getByTestId("material-row-weekly-boss-Dreamless Feather")).toBeInTheDocument();

    // Switch back to Mode Rapide and then back to Mode Détaillé -> zero data loss
    await user.click(screen.getByRole("button", { name: "Mode Rapide" }));
    expect(screen.queryByTestId("detailed-resources-panel")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Shell Credits")).toHaveValue(100_000);

    await user.click(screen.getByRole("button", { name: "Mode Détaillé" }));
    expect(screen.getByLabelText("Forgery Rectifier")).toHaveValue(10);
    expect(screen.getByTestId("material-row-weekly-boss-Dreamless Feather")).toBeInTheDocument();

    // Save stock
    await user.click(screen.getByRole("button", { name: "Enregistrer le stock" }));

    await waitFor(() => {
      expect(mockSaveResources).toHaveBeenCalledWith(
        expect.objectContaining({
          mode: "detailed",
          shell_credits: 100_000,
          premium_tuners: 100,
          crystal_solvents: 10,
          forgery_gold_by_weapon_type: expect.objectContaining({ Rectifier: 10 }),
          weekly_boss_mats_by_key: { "Dreamless Feather": 6 },
        }),
      );
    });

    expect(screen.getByTestId("account-resources-status")).toHaveTextContent(
      "Stock de ressources enregistré (Mode Détaillé).",
    );
    expect(mockNotify).toHaveBeenCalledWith(
      expect.objectContaining({
        tone: "success",
        title: "Stock de ressources enregistré",
      }),
    );
  });

  it("toggles Watch & Scan Armes (Auto) and renders Phase 1->2->3 checklist pills and CTAs", async () => {
    const user = userEvent.setup();
    const mockStartWatch = vi.fn().mockResolvedValue(true);
    const mockStopWatch = vi.fn().mockResolvedValue(true);
    const mockOpenRecommender = vi.fn();
    const mockOpenRoadmap = vi.fn();
    const mockNotify = vi.fn();

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={18}
        resonatorBuildCount={4}
        onListOwnedWeapons={vi.fn().mockResolvedValue([
          {
            id: "ow-1",
            weapon_id: "lethean_elegy",
            level: 90,
            rank: 1,
            equipped_by_resonator: "phrolova",
            locked: false,
            updated_at: "2026-12-09T12:00:00Z",
          },
        ])}
        onStartWatchAndScanWeapons={mockStartWatch}
        onStopWatchAndScanWeapons={mockStopWatch}
        onGetRuntimeStatus={vi.fn().mockResolvedValue({
          telemetry_running: false,
          active_watch_scanner: null,
          latest_overlay_snapshot: null,
        })}
        onGetAccountResources={vi.fn().mockResolvedValue({ ...EMPTY_RESOURCES, mode: "detailed" })}
        onOpenTeamRecommender={mockOpenRecommender}
        onOpenAccountRoadmap={mockOpenRoadmap}
        onNotify={mockNotify}
      />,
    );

    // Phase 1 -> 2 -> 3 checklist pills
    const checklist = screen.getByTestId("account-phase-checklist");
    expect(within(checklist).getByTestId("phase-check-echoes")).toHaveTextContent("✓ Échos (18)");
    expect(within(checklist).getByTestId("phase-check-resonators")).toHaveTextContent(
      "✓ Persos (4/3+)",
    );
    await waitFor(() => {
      expect(within(checklist).getByTestId("phase-check-weapons")).toHaveTextContent("✓ Armes (1)");
      expect(within(checklist).getByTestId("phase-check-resources")).toHaveTextContent(
        "✓ Ressources (Détaillé)",
      );
    });

    // Direct CTA buttons
    await user.click(screen.getByTestId("phase-cta-recommender"));
    expect(mockOpenRecommender).toHaveBeenCalledTimes(1);

    await user.click(screen.getByTestId("phase-cta-roadmap"));
    expect(mockOpenRoadmap).toHaveBeenCalledTimes(1);

    // Watch & Scan Armes (Auto) toggle start -> stop
    const watchBtn = screen.getByTestId("weapon-watch-toggle-btn");
    expect(watchBtn).toHaveTextContent("Watch & Scan Armes (Auto)");
    expect(watchBtn).toHaveAttribute("aria-pressed", "false");

    await user.click(watchBtn);
    await waitFor(() => {
      expect(mockStartWatch).toHaveBeenCalledTimes(1);
    });
    expect(watchBtn).toHaveTextContent("Arrêter Watch & Scan Armes");
    expect(watchBtn).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("weapon-watch-active-badge")).toBeInTheDocument();

    await user.click(watchBtn);
    await waitFor(() => {
      expect(mockStopWatch).toHaveBeenCalledTimes(1);
    });
    expect(watchBtn).toHaveTextContent("Watch & Scan Armes (Auto)");
    expect(watchBtn).toHaveAttribute("aria-pressed", "false");
    expect(screen.queryByTestId("weapon-watch-active-badge")).not.toBeInTheDocument();
  });

  it("submits offline video/folder batch import in dry-run and save modes, renders report, and refreshes account data on save", async () => {
    const user = userEvent.setup();
    const dryRunReport: OfflineBoxImportReport = {
      source_path: "C:\\Videos\\wuwa_box.mp4",
      source_kind: "video",
      total_frames_scanned: 120,
      stable_frames_analyzed: 28,
      echoes_saved: 14,
      echoes_duplicates: 3,
      resonators_updated: 4,
      forte_screens_parsed: 3,
      chains_parsed: 2,
      weapons_saved: 5,
      weapons_duplicates: 1,
      skipped_frames: 92,
      imported_resonator_names: ["Jinhsi", "Phrolova"],
      imported_weapon_names: ["Ages of Harvest", "Lethean Elegy"],
      warnings: ["1 frame floue ignorée"],
    };
    const saveReport: OfflineBoxImportReport = {
      ...dryRunReport,
      source_path: "C:\\Captures\\box_frames",
      source_kind: "frames_dir",
      echoes_saved: 18,
      weapons_saved: 6,
    };

    const mockListWeapons = vi.fn().mockResolvedValue([]);
    const mockOfflineImport = vi
      .fn<(request: OfflineBoxImportRequest) => Promise<OfflineBoxImportReport>>()
      .mockResolvedValueOnce(dryRunReport)
      .mockResolvedValueOnce(saveReport);
    const mockRefreshAccountData = vi.fn<() => Promise<void>>().mockResolvedValue();
    const mockNotify = vi.fn();

    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={10}
        resonatorBuildCount={2}
        onListOwnedWeapons={mockListWeapons}
        onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
        onImportAccountFromVideoOrFolder={mockOfflineImport}
        onRefreshAccountData={mockRefreshAccountData}
        onNotify={mockNotify}
      />,
    );

    const section = screen.getByTestId("offline-box-import-section");
    const pathInput = within(section).getByTestId("offline-import-path-input");
    const fpsSelect = within(section).getByTestId("offline-import-fps-select");
    const dryRunCheckbox = within(section).getByTestId("offline-import-dry-run");
    const submitBtn = within(section).getByTestId("offline-import-submit-btn");

    expect(fpsSelect).toHaveValue("2");
    expect(submitBtn).toBeDisabled();

    // 1. Dry-run mode (Aperçu seul -> save_to_db: false)
    await user.type(pathInput, "C:\\Videos\\wuwa_box.mp4");
    await user.selectOptions(fpsSelect, "3");
    await user.click(dryRunCheckbox);
    expect(submitBtn).toBeEnabled();

    await user.click(submitBtn);

    await waitFor(() => {
      expect(mockOfflineImport).toHaveBeenCalledWith({
        source_path: "C:\\Videos\\wuwa_box.mp4",
        fps: 3,
        save_to_db: false,
      });
    });

    const reportBox = await within(section).findByTestId("offline-import-report");
    expect(reportBox).toHaveTextContent("Vidéo");
    expect(within(reportBox).getByTestId("offline-import-mode-badge")).toHaveTextContent(
      "Aperçu seul",
    );
    expect(reportBox).toHaveTextContent("28 / 120 frames stables analysées");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent("+14 Échos");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent("+4 Persos");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent("Forte : 3");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent("S0–S6 : 2");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent("+5 Armes");
    expect(within(reportBox).getByTestId("offline-import-metrics")).toHaveTextContent(
      "Doublons ignorés : 4",
    );
    expect(within(reportBox).getByTestId("offline-import-resonators")).toHaveTextContent("Jinhsi");
    expect(within(reportBox).getByTestId("offline-import-weapons")).toHaveTextContent(
      "Ages of Harvest",
    );
    expect(within(reportBox).getByTestId("offline-import-warnings")).toHaveTextContent(
      "1 frame floue ignorée",
    );
    expect(mockRefreshAccountData).not.toHaveBeenCalled();
    expect(mockNotify).not.toHaveBeenCalled();

    // 2. Save mode (uncheck Aperçu seul -> save_to_db: true)
    const weaponCallsBeforeSave = mockListWeapons.mock.calls.length;
    await user.clear(pathInput);
    await user.type(pathInput, "C:\\Captures\\box_frames");
    await user.selectOptions(fpsSelect, "1");
    await user.click(dryRunCheckbox);
    await user.click(submitBtn);

    await waitFor(() => {
      expect(mockOfflineImport).toHaveBeenLastCalledWith({
        source_path: "C:\\Captures\\box_frames",
        fps: 1,
        save_to_db: true,
      });
    });

    await waitFor(() => {
      expect(mockRefreshAccountData).toHaveBeenCalledTimes(1);
    });
    expect(mockListWeapons.mock.calls.length).toBeGreaterThan(weaponCallsBeforeSave);
    expect(within(section).getByTestId("offline-import-mode-badge")).toHaveTextContent(
      "Enregistré en base",
    );
    expect(within(section).getByTestId("offline-import-report")).toHaveTextContent(
      "Dossier de captures",
    );
    expect(within(section).getByTestId("offline-import-metrics")).toHaveTextContent("+18 Échos");
    expect(within(section).getByTestId("offline-import-metrics")).toHaveTextContent("+6 Armes");
    expect(mockNotify).toHaveBeenCalledWith(
      expect.objectContaining({
        tone: "success",
        title: "Import offline terminé",
      }),
    );
  });

  it("displays the Hybrid CV v1.6 capabilities hint pill in the Watch & Scan section", async () => {
    render(
      <AccountInventorySection
        catalog={SAMPLE_CATALOG}
        echoCount={10}
        resonatorBuildCount={3}
        onListOwnedWeapons={vi.fn().mockResolvedValue([])}
        onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
      />,
    );

    const hint = await screen.findByTestId("hybrid-cv-scanner-hint");
    expect(hint).toHaveTextContent("CV Hybride (v1.6)");
    expect(hint).toHaveTextContent("Portraits appris auto");
    expect(hint).toHaveTextContent(
      "Couleur de rareté + icônes Sonata/Substats + consensus multi-frames",
    );
  });

  it("configures and clears the optional Local Assets Pack drawer with live discovered counts", async () => {
    const user = userEvent.setup();
    const initialStatus: LocalAssetsStatus = {
      dir: null,
      exists: false,
      counts: { resonators: 0, weapons: 0, echoes: 0, sonatas: 0 },
      available_keys: [],
    };
    const configuredStatus: LocalAssetsStatus = {
      dir: "C:\\Games\\wuwa-assets",
      exists: true,
      counts: { resonators: 18, weapons: 12, echoes: 30, sonatas: 9 },
      available_keys: ["resonators/phrolova", "weapons/lethean_elegy"],
    };

    const mockInvokerSpy = vi.fn(
      async (cmd: string, args?: Record<string, unknown>): Promise<LocalAssetsStatus> => {
        if (cmd === "set_local_assets_dir") {
          const dir = (args as { dir: string | null } | undefined)?.dir ?? null;
          return dir ? configuredStatus : initialStatus;
        }
        return initialStatus;
      },
    );
    const invoker: CommandInvoker = async <T,>(cmd: string, args?: Record<string, unknown>) =>
      (await mockInvokerSpy(cmd, args)) as T;

    render(
      <LocalAssetsProvider initialStatus={initialStatus} invoker={invoker}>
        <AccountInventorySection
          catalog={SAMPLE_CATALOG}
          echoCount={10}
          resonatorBuildCount={3}
          onListOwnedWeapons={vi.fn().mockResolvedValue([])}
          onGetAccountResources={vi.fn().mockResolvedValue(EMPTY_RESOURCES)}
        />
      </LocalAssetsProvider>,
    );

    const drawer = screen.getByTestId("local-assets-drawer");
    expect(drawer).not.toHaveAttribute("open");
    expect(within(drawer).getByTestId("local-assets-summary-badge")).toHaveTextContent("Optionnel");

    await user.type(within(drawer).getByTestId("local-assets-dir-input"), "C:\\Games\\wuwa-assets");
    await user.click(within(drawer).getByTestId("local-assets-apply-btn"));

    await waitFor(() => {
      expect(mockInvokerSpy).toHaveBeenCalledWith("set_local_assets_dir", {
        dir: "C:\\Games\\wuwa-assets",
      });
    });

    expect(within(drawer).getByTestId("local-assets-status-pill")).toHaveTextContent(
      "18 persos · 12 armes · 30 Échos · 9 Sonatas",
    );
    expect(within(drawer).getByTestId("local-assets-summary-badge")).toHaveTextContent(
      "69 asset(s)",
    );

    // Clear configured directory
    await user.click(within(drawer).getByTestId("local-assets-clear-btn"));
    await waitFor(() => {
      expect(mockInvokerSpy).toHaveBeenLastCalledWith("set_local_assets_dir", { dir: null });
    });
    expect(within(drawer).getByTestId("local-assets-status-pill")).toHaveTextContent(
      "0 persos · 0 armes · 0 Échos · 0 Sonatas",
    );
  });
});
