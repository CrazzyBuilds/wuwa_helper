import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  Echo,
  EchoTriageSummary,
  FullProfileImportSummary,
  ImportEchoesSummary,
  ParsedDiscordCard,
  StaticCatalogResponse,
} from "../../shared/ipc";
import { EchoInventoryPage, mergeParsedCards } from "./EchoInventoryPage";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [
    {
      id: "celestial_light",
      name: "Celestial Light",
      two_piece_effect: "Spectro DMG +10%.",
      five_piece_effect: "Spectro DMG +30%.",
      element_bonus: "Spectro",
    },
    {
      id: "sun_sinking_eclipse",
      name: "Sun-sinking Eclipse",
      two_piece_effect: "Havoc DMG +10%.",
      five_piece_effect: "Havoc DMG +30%.",
      element_bonus: "Havoc",
    },
  ],
  resonators: [],
  weapons: [],
  toa_floors: [],
};

const SAMPLE_ECHOES: Echo[] = [
  {
    id: "echo-jue-1",
    name: "Jue",
    cost: "Cost4",
    sonata_set: "Celestial Light",
    main_stat_kind: "CritRate",
    main_stat_value: 0.22,
    substats: [
      { kind: "CritRate", value: 0.105 },
      { kind: "CritDmg", value: 0.21 },
    ],
    locked_by_resonator: "jinhsi",
  },
  {
    id: "echo-lightcrusher-2",
    name: "Lightcrusher",
    cost: "Cost3",
    sonata_set: "Celestial Light",
    main_stat_kind: { ElementalDmg: "Spectro" },
    main_stat_value: 0.3,
    substats: [{ kind: "EnergyRegen", value: 0.124 }],
    locked_by_resonator: null,
  },
];

describe("EchoInventoryPage", () => {
  it("lists stored echoes with cost, sonata, formatted main stat, substats, and lock badge", async () => {
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);

    render(<EchoInventoryPage catalog={SAMPLE_CATALOG} onListEchoes={mockList} />);

    const list = await screen.findByTestId("echo-inventory-list");
    expect(within(list).getByText("Jue")).toBeInTheDocument();
    expect(within(list).getByText("C4")).toBeInTheDocument();
    expect(within(list).getByText("CritRate 22.0%")).toBeInTheDocument();
    expect(within(list).getByText("Crit Rate 10.5%")).toBeInTheDocument();
    expect(within(list).getByText("Crit DMG 21.0%")).toBeInTheDocument();
    expect(within(list).getByText("Verrouillé : jinhsi")).toBeInTheDocument();

    expect(within(list).getByText("Lightcrusher")).toBeInTheDocument();
    expect(within(list).getByText("C3")).toBeInTheDocument();
    expect(within(list).getByText("Spectro DMG 30.0%")).toBeInTheDocument();
    expect(within(list).getByText("Energy Regen 12.4%")).toBeInTheDocument();
  });

  it("adds a manual echo via the Add-Echo modal and refreshes inventory", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    await user.click(screen.getByTestId("open-add-echo-modal-btn"));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("aria-modal", "true");

    await user.type(within(dialog).getByLabelText("Nom de l'Écho"), "Dreamless");
    await user.type(within(dialog).getByLabelText("ID (optionnel)"), "manual-dreamless-1");
    await user.selectOptions(within(dialog).getByLabelText("Set Sonata"), "Sun-sinking Eclipse");
    await user.click(within(dialog).getByRole("button", { name: "Ajouter l'Écho" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(1);
    });
    expect(mockUpsert).toHaveBeenCalledWith({
      id: "manual-dreamless-1",
      name: "Dreamless",
      cost: "Cost4",
      sonata_set: "Sun-sinking Eclipse",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [
        { kind: "CritRate", value: 0.081 },
        { kind: "CritDmg", value: 0.162 },
      ],
      locked_by_resonator: null,
      quantity: 1,
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("imports echoes from JSON and renders imported count, source format, and skipped warnings", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockImport = vi
      .fn<(rawJson: string) => Promise<ImportEchoesSummary>>()
      .mockResolvedValue({
        source_format: "WuWa_Inventory_Kamera",
        imported_count: 2,
        imported_ids: ["cam-1", "cam-2"],
        skipped: [{ index: 3, echo_id: "bad-3", reason: "unknown main stat" }],
      });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onImportEchoesJson={mockImport}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByTestId("inventory-subtab-scan"));

    const textarea = screen.getByLabelText("Payload JSON d'Échos");
    await user.click(textarea);
    await user.paste('{"echoes":[{"id":"cam-1"}]}');
    await user.click(screen.getByRole("button", { name: "Importer JSON" }));

    const summary = await screen.findByTestId("json-import-summary");
    expect(summary).toHaveTextContent("2 écho(s) importé(s)");
    expect(summary).toHaveTextContent("WuWa_Inventory_Kamera");
    expect(summary).toHaveTextContent("#3 (bad-3) : unknown main stat");
    expect(mockImport).toHaveBeenCalledWith('{"echoes":[{"id":"cam-1"}]}');
    await waitFor(() => {
      expect(mockList).toHaveBeenCalledTimes(2);
    });
  });

  it("parses Discord Bot OCR card preview and imports parsed echoes on click", async () => {
    const user = userEvent.setup();
    const parsedEcho: Echo = {
      id: "ocr-echo-1",
      name: "Mourning Aix",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [{ kind: "CritRate", value: 0.084 }],
      locked_by_resonator: "jinhsi",
    };
    const parsedCard: ParsedDiscordCard = {
      resonator_name: "Jinhsi",
      resonator_level: 90,
      weapon_name: "Ages of Harvest",
      weapon_rank: 1,
      echoes: [parsedEcho],
      warnings: ["Substat 4 illisible sur Écho 2"],
    };

    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockParseOcr = vi
      .fn<(rawText: string) => Promise<ParsedDiscordCard>>()
      .mockResolvedValue(parsedCard);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onParseDiscordCardOcr={mockParseOcr}
        onUpsertEcho={mockUpsert}
      />,
    );

    const ocrArea = screen.getByLabelText("Texte OCR de la carte Discord");
    await user.click(ocrArea);
    await user.paste("Resonator: Jinhsi Lv. 90\nWeapon: Ages of Harvest R1");
    await user.click(screen.getByRole("button", { name: "Analyser la carte Discord" }));

    const preview = await screen.findByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Jinhsi Lv.90");
    expect(preview).toHaveTextContent("Ages of Harvest R1");
    expect(preview).toHaveTextContent("Mourning Aix");
    expect(preview).toHaveTextContent("Substat 4 illisible sur Écho 2");

    await user.click(screen.getByRole("button", { name: "Importer ces échos" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledWith(parsedEcho);
    });
    expect(mockList).toHaveBeenCalledTimes(2);
  });

  it("deletes an echo after inline confirmation and refreshes the inventory list", async () => {
    const user = userEvent.setup();
    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce(SAMPLE_ECHOES)
      .mockResolvedValueOnce([SAMPLE_ECHOES[1]]);
    const mockDelete = vi.fn<(id: string) => Promise<boolean>>().mockResolvedValue(true);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onDeleteEcho={mockDelete}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByRole("button", { name: "Supprimer Jue" }));
    expect(mockDelete).not.toHaveBeenCalled();

    const confirmGroup = screen.getByTestId("confirm-delete-inline-echo-jue-1");
    await user.click(within(confirmGroup).getByRole("button", { name: /Confirmer/i }));

    await waitFor(() => {
      expect(mockDelete).toHaveBeenCalledWith("echo-jue-1");
    });
    await waitFor(() => {
      expect(screen.queryByText("Jue")).not.toBeInTheDocument();
    });
    expect(screen.getByText("Lightcrusher")).toBeInTheDocument();
  });

  it("cancels soft inline delete confirmation without calling onDeleteEcho and isolates confirmation to the clicked row", async () => {
    const user = userEvent.setup();
    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce(SAMPLE_ECHOES)
      .mockResolvedValueOnce([SAMPLE_ECHOES[0]]);
    const mockDelete = vi.fn<(id: string) => Promise<boolean>>().mockResolvedValue(true);
    const mockNotify = vi.fn();

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onDeleteEcho={mockDelete}
        onNotify={mockNotify}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByRole("button", { name: "Supprimer Jue" }));

    // Only Jue switches to inline confirmation; Lightcrusher keeps its standard actions
    const jueConfirm = screen.getByTestId("confirm-delete-inline-echo-jue-1");
    expect(within(jueConfirm).getByRole("button", { name: /Confirmer/i })).toBeInTheDocument();
    expect(within(jueConfirm).getByRole("button", { name: /Annuler/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Supprimer Lightcrusher" })).toBeInTheDocument();

    // Cancel preserves Jue without calling onDeleteEcho
    await user.click(within(jueConfirm).getByRole("button", { name: /Annuler/i }));
    expect(screen.queryByTestId("confirm-delete-inline-echo-jue-1")).not.toBeInTheDocument();
    expect(mockDelete).not.toHaveBeenCalled();
    expect(screen.getByText("Jue")).toBeInTheDocument();

    // Confirm on Lightcrusher deletes it and emits a toast notification
    await user.click(screen.getByRole("button", { name: "Supprimer Lightcrusher" }));
    const lcConfirm = screen.getByTestId("confirm-delete-inline-echo-lightcrusher-2");
    await user.click(within(lcConfirm).getByRole("button", { name: /Confirmer/i }));

    await waitFor(() => {
      expect(mockDelete).toHaveBeenCalledWith("echo-lightcrusher-2");
    });
    expect(mockNotify).toHaveBeenCalledWith({
      tone: "info",
      title: "Écho supprimé",
      detail: "Lightcrusher",
    });
  });

  it("highlights Crit substats, shows Double Crit badge, substat count pills, element tints, and sorts columns interactively", async () => {
    const user = userEvent.setup();
    const sortableEchoes: Echo[] = [
      {
        id: "echo-zeta",
        name: "Zeta Warrior",
        cost: "Cost1",
        sonata_set: "Sun-sinking Eclipse",
        main_stat_kind: "AtkPct",
        main_stat_value: 0.18,
        substats: [
          { kind: "AtkPct", value: 0.086 },
          { kind: "FlatAtk", value: 40 },
          { kind: "EnergyRegen", value: 0.1 },
          { kind: "HpPct", value: 0.086 },
          { kind: "DefPct", value: 0.1 },
        ],
        locked_by_resonator: null,
      },
      {
        id: "echo-alpha",
        name: "Alpha Jue",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [
          { kind: "CritRate", value: 0.099 },
          { kind: "CritDmg", value: 0.198 },
        ],
        locked_by_resonator: "jinhsi",
      },
      {
        id: "echo-mid",
        name: "Mid Lightcrusher",
        cost: "Cost3",
        sonata_set: "Celestial Light",
        main_stat_kind: { ElementalDmg: "Spectro" },
        main_stat_value: 0.3,
        substats: [
          { kind: "CritRate", value: 0.075 },
          { kind: "AtkPct", value: 0.094 },
          { kind: "EnergyRegen", value: 0.092 },
        ],
        locked_by_resonator: null,
      },
    ];

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue(sortableEchoes)}
      />,
    );

    const table = await screen.findByTestId("echo-inventory-list");

    // Element tints on Sonata set & Elemental DMG Main Stat
    expect(within(table).getByTestId("echo-sonata-pill-echo-alpha")).toHaveClass(
      "sonata-elem-spectro",
    );
    expect(within(table).getByTestId("echo-sonata-pill-echo-zeta")).toHaveClass(
      "sonata-elem-havoc",
    );
    expect(within(table).getByTestId("echo-mainstat-pill-echo-mid")).toHaveClass(
      "sonata-elem-spectro",
    );

    // Double Crit badge only on Alpha Jue; Crit substat pills highlighted
    expect(within(table).getByTestId("double-crit-badge-echo-alpha")).toHaveTextContent(
      "Double Crit",
    );
    expect(within(table).queryByTestId("double-crit-badge-echo-mid")).not.toBeInTheDocument();
    expect(within(table).queryByTestId("double-crit-badge-echo-zeta")).not.toBeInTheDocument();
    expect(within(table).getByText("Crit Rate 9.9%")).toHaveClass("substat-pill--crit");
    expect(within(table).getByText("Crit DMG 19.8%")).toHaveClass("substat-pill--crit");
    expect(within(table).getByText("ATK% 8.6%")).not.toHaveClass("substat-pill--crit");

    // Substat count pills (5/5 green vs 2/5 & 3/5 amber)
    expect(within(table).getByTestId("substat-count-echo-zeta")).toHaveTextContent("5/5");
    expect(within(table).getByTestId("substat-count-echo-zeta")).toHaveClass(
      "substat-count-pill--complete",
    );
    expect(within(table).getByTestId("substat-count-echo-alpha")).toHaveTextContent("2/5");
    expect(within(table).getByTestId("substat-count-echo-alpha")).toHaveClass(
      "substat-count-pill--incomplete",
    );

    const getRowIds = () =>
      within(table)
        .getAllByTestId(/^echo-row-/)
        .map((row) => row.getAttribute("data-testid"));

    // Default preserves insertion order
    expect(getRowIds()).toEqual(["echo-row-echo-zeta", "echo-row-echo-alpha", "echo-row-echo-mid"]);

    // Sort by Name asc -> desc
    await user.click(within(table).getByTestId("echo-sort-name"));
    expect(getRowIds()).toEqual(["echo-row-echo-alpha", "echo-row-echo-mid", "echo-row-echo-zeta"]);
    await user.click(within(table).getByTestId("echo-sort-name"));
    expect(getRowIds()).toEqual(["echo-row-echo-zeta", "echo-row-echo-mid", "echo-row-echo-alpha"]);

    // Sort by Cost desc (Cost4 -> Cost3 -> Cost1) then asc
    await user.click(within(table).getByTestId("echo-sort-cost"));
    expect(getRowIds()).toEqual(["echo-row-echo-alpha", "echo-row-echo-mid", "echo-row-echo-zeta"]);
    await user.click(within(table).getByTestId("echo-sort-cost"));
    expect(getRowIds()).toEqual(["echo-row-echo-zeta", "echo-row-echo-mid", "echo-row-echo-alpha"]);

    // Sort by Substats desc (5 -> 3 -> 2)
    await user.click(within(table).getByTestId("echo-sort-substats"));
    expect(getRowIds()).toEqual(["echo-row-echo-zeta", "echo-row-echo-mid", "echo-row-echo-alpha"]);

    // Sort by Double Crit desc (Double Crit first, then 1 crit, then 0 crit)
    await user.click(within(table).getByTestId("echo-sort-double-crit"));
    expect(getRowIds()).toEqual(["echo-row-echo-alpha", "echo-row-echo-mid", "echo-row-echo-zeta"]);
  });

  it("refreshes inventory even when Discord OCR echo import fails mid-batch", async () => {
    const user = userEvent.setup();
    const parsedEchoA: Echo = {
      id: "ocr-echo-a",
      name: "Jue",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [],
      locked_by_resonator: null,
    };
    const parsedEchoB: Echo = {
      id: "ocr-echo-b",
      name: "Lightcrusher",
      cost: "Cost3",
      sonata_set: "Celestial Light",
      main_stat_kind: { ElementalDmg: "Spectro" },
      main_stat_value: 0.3,
      substats: [],
      locked_by_resonator: null,
    };
    const parsedCard: ParsedDiscordCard = {
      resonator_name: "Jinhsi",
      resonator_level: 90,
      weapon_name: "Ages of Harvest",
      weapon_rank: 1,
      echoes: [parsedEchoA, parsedEchoB],
      warnings: ["Duplicate warning", "Duplicate warning"],
    };

    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([parsedEchoA]);
    const mockParseOcr = vi
      .fn<(rawText: string) => Promise<ParsedDiscordCard>>()
      .mockResolvedValue(parsedCard);
    const mockUpsert = vi
      .fn<(echo: Echo) => Promise<void>>()
      .mockResolvedValueOnce(undefined)
      .mockRejectedValueOnce({ code: "DB_ERROR", message: "constraint failed" });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onParseDiscordCardOcr={mockParseOcr}
        onUpsertEcho={mockUpsert}
      />,
    );

    const ocrArea = screen.getByLabelText("Texte OCR de la carte Discord");
    await user.click(ocrArea);
    await user.paste("Resonator: Jinhsi Lv. 90");
    await user.click(screen.getByRole("button", { name: "Analyser la carte Discord" }));
    await screen.findByTestId("discord-ocr-preview");

    await user.click(screen.getByRole("button", { name: "Importer ces échos" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("DB_ERROR");
    expect(screen.getByText(/Import partiel : 1\/2 écho\(s\)/)).toBeInTheDocument();
    await waitFor(() => {
      expect(mockList).toHaveBeenCalledTimes(2);
    });
  });

  it("exports inventory JSON snapshot when Export button is clicked", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockExport = vi
      .fn<() => Promise<string>>()
      .mockResolvedValue('{"schema_version":"wuwa_helper_v1","echoes":[]}');

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onExportInventoryJson={mockExport}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByTestId("inventory-subtab-scan"));
    await user.click(screen.getByRole("button", { name: "Exporter JSON" }));

    const preview = await screen.findByTestId("exported-json-preview");
    expect(preview).toHaveTextContent('"schema_version":"wuwa_helper_v1"');
  });

  it("scans an uploaded PNG Discord card image via base64 OCR and populates preview for 1-click import", async () => {
    const user = userEvent.setup();
    const scannedEcho: Echo = {
      id: "png-echo-1",
      name: "Fallacy of No Return",
      cost: "Cost4",
      sonata_set: "Rejuvenating Glow",
      main_stat_kind: "HpPct",
      main_stat_value: 0.33,
      substats: [{ kind: "EnergyRegen", value: 0.116 }],
      locked_by_resonator: "shorekeeper",
    };
    const scannedCard: ParsedDiscordCard = {
      resonator_name: "Shorekeeper",
      resonator_level: 90,
      weapon_name: "Stellar Symphony",
      weapon_rank: 1,
      echoes: [scannedEcho],
      warnings: [],
    };

    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockScanImage = vi
      .fn<(imageBase64: string) => Promise<ParsedDiscordCard>>()
      .mockResolvedValue(scannedCard);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onScanImageBase64DiscordCard={mockScanImage}
        onUpsertEcho={mockUpsert}
      />,
    );

    const fileInput = screen.getByLabelText(
      "Importer une image de carte Discord (PNG / JPEG / WebP)",
    );
    const pngFile = new File(["fake-png-bytes"], "discord-card.png", { type: "image/png" });
    await user.upload(fileInput, pngFile);

    await waitFor(() => {
      expect(mockScanImage).toHaveBeenCalledTimes(1);
    });
    expect(mockScanImage.mock.calls[0]?.[0]).toBeTruthy();

    const preview = await screen.findByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Shorekeeper Lv.90");
    expect(preview).toHaveTextContent("Fallacy of No Return");

    await user.click(screen.getByRole("button", { name: "Importer ces échos" }));
    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledWith(scannedEcho);
    });
  });

  it("triggers one-shot F10 screen scan with auto-import enabled by default and toggles passive Watch & Scan mode", async () => {
    const user = userEvent.setup();
    const screenEcho: Echo = {
      id: "screen-echo-1",
      name: "Crownless",
      cost: "Cost4",
      sonata_set: "Sun-sinking Eclipse",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [{ kind: "CritDmg", value: 0.186 }],
      locked_by_resonator: null,
    };
    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([screenEcho]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);
    const mockScanScreen = vi.fn<() => Promise<ParsedDiscordCard>>().mockResolvedValue({
      resonator_name: null,
      resonator_level: null,
      weapon_name: null,
      weapon_rank: null,
      echoes: [screenEcho],
      warnings: [],
    });
    const mockStartWatch = vi.fn<() => Promise<boolean>>().mockResolvedValue(true);
    const mockStopWatch = vi.fn<() => Promise<boolean>>().mockResolvedValue(true);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
        onScanScreenEchoOnce={mockScanScreen}
        onStartWatchAndScanEchoes={mockStartWatch}
        onStopWatchAndScanEchoes={mockStopWatch}
      />,
    );

    const autoImportCheckbox = screen.getByLabelText(
      "Import auto vers l'inventaire (F10 / Watch & Scan)",
    );
    expect(autoImportCheckbox).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Scanner l'écran maintenant (F10)" }));
    const preview = await screen.findByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Crownless");
    expect(preview).toHaveTextContent("CD 18.6%");
    expect(mockScanScreen).toHaveBeenCalledTimes(1);
    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledWith(screenEcho);
    });
    expect(screen.getByText("1 écho scanné et ajouté à l'inventaire !")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Watch & Scan Passif" }));
    expect(mockStartWatch).toHaveBeenCalledTimes(1);
    expect(await screen.findByTestId("watch-scan-active-badge")).toHaveTextContent("Écoute active");
    expect(screen.getByTestId("watch-scan-counters")).toHaveTextContent(
      "0 ajoutés · 0 doublons ignorés",
    );

    await user.click(screen.getByRole("button", { name: "Arrêter Watch & Scan Passif" }));
    await waitFor(() => {
      expect(mockStopWatch).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByTestId("watch-scan-active-badge")).not.toBeInTheDocument();

    // Switch back to Mes Échos to confirm scanned Crownless is listed
    await user.click(screen.getByTestId("inventory-subtab-list"));
    const inventoryList = await screen.findByTestId("echo-inventory-list");
    expect(within(inventoryList).getByText("Crownless")).toBeInTheDocument();
  });

  it("accumulates distinct scanned echoes sharing discord-echo-1 with unique deterministic IDs and deduplicates identical echoes", async () => {
    const firstEcho: Echo = {
      id: "discord-echo-1",
      name: "Jue",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "CritDmg", value: 0.168 },
      ],
      locked_by_resonator: null,
    };
    const secondEcho: Echo = {
      id: "discord-echo-1",
      name: "Mourning Aix",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [{ kind: "EnergyRegen", value: 0.116 }],
      locked_by_resonator: null,
    };
    const duplicateFirstEcho: Echo = {
      ...firstEcho,
      substats: [
        { kind: "CritDmg", value: 0.168 },
        { kind: "CritRate", value: 0.084 },
      ],
    };

    const card1: ParsedDiscordCard = {
      resonator_name: "Jinhsi",
      resonator_level: 90,
      weapon_name: null,
      weapon_rank: null,
      echoes: [firstEcho],
      warnings: [],
    };
    const card2: ParsedDiscordCard = {
      resonator_name: null,
      resonator_level: null,
      weapon_name: null,
      weapon_rank: null,
      echoes: [secondEcho],
      warnings: [],
    };
    const card3: ParsedDiscordCard = {
      resonator_name: null,
      resonator_level: null,
      weapon_name: null,
      weapon_rank: null,
      echoes: [duplicateFirstEcho],
      warnings: [],
    };

    const afterFirst = mergeParsedCards(null, card1);
    const afterSecond = mergeParsedCards(afterFirst, card2);
    const afterDuplicate = mergeParsedCards(afterSecond, card3);

    expect(afterDuplicate.echoes).toHaveLength(2);
    expect(afterDuplicate.echoes[0]?.name).toBe("Jue");
    expect(afterDuplicate.echoes[1]?.name).toBe("Mourning Aix");
    expect(afterDuplicate.echoes[0]?.id).toMatch(/^scan-[0-9a-f]{8}$/);
    expect(afterDuplicate.echoes[1]?.id).toMatch(/^scan-[0-9a-f]{8}$/);
    expect(afterDuplicate.echoes[0]?.id).not.toBe(afterDuplicate.echoes[1]?.id);

    // Also verify end-to-end via repeated F10 clicks + 1-click import into SQLite when auto-import is unchecked
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockScanScreen = vi
      .fn<() => Promise<ParsedDiscordCard>>()
      .mockResolvedValueOnce(card1)
      .mockResolvedValueOnce(card2);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onScanScreenEchoOnce={mockScanScreen}
        onUpsertEcho={mockUpsert}
      />,
    );

    await user.click(screen.getByLabelText("Import auto vers l'inventaire (F10 / Watch & Scan)"));

    const scanBtn = screen.getByRole("button", { name: "Scanner l'écran maintenant (F10)" });
    await user.click(scanBtn);
    await user.click(scanBtn);
    expect(mockUpsert).not.toHaveBeenCalled();

    const preview = await screen.findByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Jue");
    expect(preview).toHaveTextContent("Mourning Aix");

    await user.click(screen.getByRole("button", { name: "Importer ces échos" }));
    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(2);
    });
    const firstImportedId = mockUpsert.mock.calls[0]?.[0]?.id;
    const secondImportedId = mockUpsert.mock.calls[1]?.[0]?.id;
    expect(firstImportedId).toMatch(/^scan-[0-9a-f]{8}$/);
    expect(secondImportedId).toMatch(/^scan-[0-9a-f]{8}$/);
    expect(firstImportedId).not.toBe(secondImportedId);
  });

  it("shows SCANNER_BUSY error instead of fake active state when startWatchAndScanEchoes returns false, and hydrates active state from getRuntimeStatus", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockStartWatch = vi.fn<() => Promise<boolean>>().mockResolvedValue(false);
    const mockStopWatch = vi.fn<() => Promise<boolean>>().mockResolvedValue(true);

    const { unmount } = render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onStartWatchAndScanEchoes={mockStartWatch}
        onStopWatchAndScanEchoes={mockStopWatch}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Watch & Scan Passif" }));
    expect(screen.queryByTestId("watch-scan-active-badge")).not.toBeInTheDocument();
    expect(await screen.findByText(/SCANNER_BUSY/)).toBeInTheDocument();
    expect(screen.getByText(/déjà actif/i)).toBeInTheDocument();
    unmount();

    // Hydrates active Watch & Scan state on mount from getRuntimeStatus
    const mockRuntimeStatus = vi.fn().mockResolvedValue({
      telemetry_running: false,
      active_watch_scanner: "echoes",
      latest_overlay_snapshot: null,
    });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onStartWatchAndScanEchoes={mockStartWatch}
        onStopWatchAndScanEchoes={mockStopWatch}
        onGetRuntimeStatus={mockRuntimeStatus}
      />,
    );

    expect(await screen.findByTestId("watch-scan-active-badge")).toHaveTextContent("Écoute active");
    await user.click(screen.getByRole("button", { name: "Arrêter Watch & Scan Passif" }));
    await waitFor(() => {
      expect(mockStopWatch).toHaveBeenCalledTimes(1);
    });
  });

  it("renders collapsible raw Windows OCR text in preview even when 0 echoes are detected", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockScanScreen = vi.fn<() => Promise<ParsedDiscordCard>>().mockResolvedValue({
      resonator_name: null,
      resonator_level: null,
      weapon_name: null,
      weapon_rank: null,
      echoes: [],
      warnings: ["No echo cost header found"],
      raw_ocr_text: "Havoc Dreadmane\n+25\nCOST 3\nHavoc DMG Bonus 30.0%",
    });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onScanScreenEchoOnce={mockScanScreen}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Scanner l'écran maintenant (F10)" }));
    const details = await screen.findByTestId("ocr-raw-text-details");
    expect(details).toHaveTextContent("Texte OCR brut lu par Windows");
    expect(details).toHaveTextContent("Havoc Dreadmane");
    expect(screen.getByTestId("discord-ocr-preview")).toHaveTextContent(
      "No echo cost header found",
    );
  });

  it("displays parsed substats in OCR preview and auto-imports scanned Fenrico echo into inventory", async () => {
    const user = userEvent.setup();
    const fenricoEcho: Echo = {
      id: "discord-echo-1",
      name: "Reminiscence: Fenrico",
      cost: "Cost4",
      sonata_set: "Dream of the Lost",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [
        { kind: "SkillDmgPct", value: 0.094 },
        { kind: "BasicDmgPct", value: 0.109 },
        { kind: "EnergyRegen", value: 0.092 },
        { kind: "FlatHp", value: 320 },
      ],
      locked_by_resonator: "Phrolova",
    };

    const persisted: Echo[] = [];
    const mockList = vi.fn<() => Promise<Echo[]>>().mockImplementation(async () => [...persisted]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockImplementation(async (echo) => {
      persisted.push(echo);
    });
    const mockScanScreen = vi.fn<() => Promise<ParsedDiscordCard>>().mockResolvedValue({
      resonator_name: null,
      resonator_level: null,
      weapon_name: null,
      weapon_rank: null,
      echoes: [fenricoEcho],
      warnings: [],
    });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
        onScanScreenEchoOnce={mockScanScreen}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Scanner l'écran maintenant (F10)" }));

    const preview = await screen.findByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("CritDMG 44.0% · Skill 9.4%, Basic 10.9%, ER 9.2%, HP 320");
    expect(screen.getByText("1 écho scanné et ajouté à l'inventaire !")).toBeInTheDocument();

    await user.click(screen.getByTestId("inventory-subtab-list"));
    const inventoryList = await screen.findByTestId("echo-inventory-list");
    expect(within(inventoryList).getByText("Reminiscence: Fenrico")).toBeInTheDocument();
    expect(mockUpsert).toHaveBeenCalledTimes(1);
    expect(mockUpsert.mock.calls[0]?.[0]?.id).toMatch(/^scan-[0-9a-f]{8}$/);
  });

  it("filters echoes by search query, cost, sonata set, and equipped resonator with count readout", async () => {
    const user = userEvent.setup();
    const echoes: Echo[] = [
      ...SAMPLE_ECHOES,
      {
        id: "echo-warrior-3",
        name: "Havoc Warrior",
        cost: "Cost1",
        sonata_set: "Sun-sinking Eclipse",
        main_stat_kind: "AtkPct",
        main_stat_value: 0.18,
        substats: [{ kind: "CritRate", value: 0.084 }],
        locked_by_resonator: "phrolova",
      },
    ];
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(echoes);

    render(<EchoInventoryPage catalog={SAMPLE_CATALOG} onListEchoes={mockList} />);

    await screen.findByTestId("echo-inventory-list");
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 3 / 3 écho(s)");

    // Filter by cost
    await user.selectOptions(
      screen.getByLabelText("Coût", { selector: "#echo-filter-cost" }),
      "Cost1",
    );
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 1 / 3 écho(s)");
    expect(
      within(screen.getByTestId("echo-inventory-list")).getByText("Havoc Warrior"),
    ).toBeInTheDocument();
    expect(screen.queryByText("Jue")).not.toBeInTheDocument();

    // Reset filters
    await user.click(screen.getByRole("button", { name: "Réinitialiser les filtres" }));
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 3 / 3 écho(s)");

    // Filter by Sonata + search
    await user.selectOptions(
      screen.getByLabelText("Set Sonata", { selector: "#echo-filter-sonata" }),
      "Celestial Light",
    );
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 2 / 3 écho(s)");

    await user.type(screen.getByLabelText("Rechercher (nom / Sonata)"), "light");
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 2 / 3 écho(s)");

    // Filter by unlocked only
    await user.selectOptions(screen.getByLabelText("Résonateur équipé"), "__unlocked__");
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 1 / 3 écho(s)");
    expect(
      within(screen.getByTestId("echo-inventory-list")).getByText("Lightcrusher"),
    ).toBeInTheDocument();
  });

  it("edits an existing echo in a centered modal across all 5 substat slots using exact WuWa 5-star roll dropdowns and preserves out-of-tier values", async () => {
    const user = userEvent.setup();
    const original: Echo = {
      id: "echo-edit-1",
      name: "Jue",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "SkillDmgPct", value: 0.094 },
      ],
      locked_by_resonator: "jinhsi",
    };

    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([original]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByRole("button", { name: "Éditer Jue" }));

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveAttribute("aria-modal", "true");
    const editBanner = within(dialog).getByTestId("manual-echo-edit-banner");
    expect(editBanner).toHaveTextContent("Modification de l'écho Jue (echo-edit-1)");
    expect(within(dialog).getByLabelText("Nom de l'Écho")).toHaveValue("Jue");
    expect(within(dialog).getByLabelText("ID (optionnel)")).toBeDisabled();

    // Existing substats are loaded into slots 1 and 2; out-of-tier 8.4% is preserved explicitly
    expect(within(dialog).getByLabelText("Substat 1 — Type")).toHaveValue("CritRate");
    const sub1Val = within(dialog).getByLabelText("Substat 1 — Valeur (%)");
    expect(sub1Val).toHaveValue("8.4");
    expect(within(sub1Val).getByText("8.4% (actuel — hors palier)")).toBeInTheDocument();
    expect(within(sub1Val).getByText("10.5%")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Substat 2 — Type")).toHaveValue("SkillDmgPct");
    expect(within(dialog).getByLabelText("Substat 2 — Valeur (%)")).toHaveValue("9.4");

    // Populate slots 3, 4, and 5 with exact WuWa roll options: CritDmg, LiberationDmgPct, and FlatHp
    await user.selectOptions(within(dialog).getByLabelText("Substat 3 — Type"), "CritDmg");
    await user.selectOptions(within(dialog).getByLabelText("Substat 3 — Valeur (%)"), "18.6");
    await user.selectOptions(within(dialog).getByLabelText("Substat 4 — Type"), "LiberationDmgPct");
    await user.selectOptions(within(dialog).getByLabelText("Substat 4 — Valeur (%)"), "8.6");
    await user.selectOptions(within(dialog).getByLabelText("Substat 5 — Type"), "FlatHp");
    await user.selectOptions(within(dialog).getByLabelText("Substat 5 — Valeur (flat)"), "320");

    await user.click(within(dialog).getByRole("button", { name: "Mettre à jour l'écho" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(1);
    });
    expect(mockUpsert).toHaveBeenCalledWith({
      id: "echo-edit-1",
      name: "Jue",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "SkillDmgPct", value: 0.094 },
        { kind: "CritDmg", value: 0.186 },
        { kind: "LiberationDmgPct", value: 0.086 },
        { kind: "FlatHp", value: 320 },
      ],
      locked_by_resonator: "jinhsi",
      quantity: 1,
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByTestId("manual-echo-edit-banner")).not.toBeInTheDocument();
  });

  it("closes the Echo editor modal on Escape key or backdrop click without saving", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    await screen.findByText("Jue");

    // Open and close via Escape key
    await user.click(screen.getByRole("button", { name: "Éditer Jue" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    // Open and close via backdrop scrim click
    await user.click(screen.getByRole("button", { name: "Éditer Lightcrusher" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await user.click(screen.getByTestId("echo-edit-modal-scrim"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(mockUpsert).not.toHaveBeenCalled();
  });

  it("exports full profile JSON and imports a full profile backup with restored counts, inventory refresh, and error handling", async () => {
    const user = userEvent.setup();
    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce(SAMPLE_ECHOES)
      .mockResolvedValueOnce(SAMPLE_ECHOES);
    const mockExportFullProfile = vi
      .fn<() => Promise<string>>()
      .mockResolvedValue('{"schema_version":"wuwa_helper_profile_v1","echoes":[]}');
    const importSummary: FullProfileImportSummary = {
      imported_echoes: 12,
      imported_builds: 4,
      imported_teams: 2,
      settings_restored: true,
      warnings: ["Global hotkey notice"],
    };
    const mockImportFullProfile = vi
      .fn<(jsonPayload: string) => Promise<FullProfileImportSummary>>()
      .mockResolvedValueOnce(importSummary)
      .mockRejectedValueOnce({
        code: "INVALID_INPUT",
        message: "unsupported profile schema_version 'bad'",
      });
    const mockProfileRestored = vi.fn();

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onExportFullProfileJson={mockExportFullProfile}
        onImportFullProfileJson={mockImportFullProfile}
        onProfileRestored={mockProfileRestored}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByTestId("inventory-subtab-scan"));

    // Export full profile
    await user.click(screen.getByRole("button", { name: "Exporter profil complet" }));
    await waitFor(() => {
      expect(mockExportFullProfile).toHaveBeenCalledTimes(1);
    });
    expect(await screen.findByTestId("exported-json-preview")).toHaveTextContent(
      '"schema_version":"wuwa_helper_profile_v1"',
    );

    // Import full profile via pasted JSON
    const profileArea = screen.getByLabelText("Payload JSON de profil complet");
    await user.click(profileArea);
    await user.paste('{"schema_version":"wuwa_helper_profile_v1","echoes":[]}');
    await user.click(screen.getByRole("button", { name: "Importer profil complet" }));

    const summaryBox = await screen.findByTestId("profile-import-summary");
    expect(summaryBox).toHaveTextContent("12 écho(s)");
    expect(summaryBox).toHaveTextContent("4 build(s)");
    expect(summaryBox).toHaveTextContent("2 équipe(s)");
    expect(summaryBox).toHaveTextContent("Paramètres restaurés");
    expect(summaryBox).toHaveTextContent("Global hotkey notice");
    expect(mockImportFullProfile).toHaveBeenCalledWith(
      '{"schema_version":"wuwa_helper_profile_v1","echoes":[]}',
    );
    expect(mockProfileRestored).toHaveBeenCalledWith(importSummary);
    await waitFor(() => {
      expect(mockList).toHaveBeenCalledTimes(2);
    });

    // Invalid schema import surfaces typed error banner
    await user.click(screen.getByRole("button", { name: "Importer profil complet" }));
    const errBox = await screen.findByTestId("profile-import-error");
    expect(errBox).toHaveAttribute("role", "alert");
    expect(errBox).toHaveTextContent("INVALID_INPUT");
    expect(errBox).toHaveTextContent("unsupported profile schema_version");
  });

  it("runs 1-click Echo OCR capture diagnostics with raw/preprocessed previews, substat count, and black-frame warning", async () => {
    const user = userEvent.setup();
    const okDiag = {
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_brightness: 62.4,
      is_likely_black_frame: false,
      echo_roi: { x: 0.67, y: 0.1, w: 0.33, h: 0.81 },
      echo_crop_png_base64: "data:image/png;base64,RAW_ECHO",
      echo_preprocessed_png_base64: "data:image/png;base64,INV_ECHO",
      raw_ocr_text: "Nightmare: Hecate\nCOST 4\nCrit. Rate 22.0%",
      parsed_card: {
        resonator_name: null,
        resonator_level: null,
        weapon_name: null,
        weapon_rank: null,
        echoes: [
          {
            id: "diag-echo-1",
            name: "Nightmare: Hecate",
            cost: "Cost4" as const,
            sonata_set: "Dream of the Lost",
            main_stat_kind: "CritRate" as const,
            main_stat_value: 0.22,
            substats: [
              { kind: "CritRate" as const, value: 0.087 },
              { kind: "CritDmg" as const, value: 0.186 },
              { kind: "AtkPct" as const, value: 0.094 },
            ],
            locked_by_resonator: null,
          },
        ],
        warnings: [],
        raw_ocr_text: "Nightmare: Hecate\nCOST 4\nCrit. Rate 22.0%",
      },
    };
    const blackDiag = {
      ...okDiag,
      mean_brightness: 0.1,
      is_likely_black_frame: true,
      raw_ocr_text: null,
      parsed_card: null,
    };

    const mockEchoDiag = vi
      .fn()
      .mockResolvedValueOnce(okDiag)
      .mockResolvedValueOnce(blackDiag)
      .mockRejectedValueOnce({
        code: "CAPTURE_UNAVAILABLE",
        message: "no capture source",
      });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={vi.fn().mockResolvedValue(SAMPLE_ECHOES)}
        onTestEchoCaptureDiagnostics={mockEchoDiag}
      />,
    );

    await screen.findByText("Jue");
    await user.click(screen.getByTestId("inventory-subtab-scan"));
    const diagDrawer = screen.getByTestId("echo-diag-drawer");
    expect(diagDrawer).not.toHaveAttribute("open");
    const diagBtn = within(diagDrawer).getByRole("button", {
      name: "Aperçu OCR Écho (Diagnostic)",
    });

    await user.click(diagBtn);

    const preview = await screen.findByTestId("echo-capture-diag-preview");
    expect(within(preview).getByTestId("echo-diag-resolution")).toHaveTextContent("1920×1080");
    expect(within(preview).getByTestId("echo-diag-brightness")).toHaveTextContent("62.4 / 255");
    expect(within(preview).getByTestId("echo-diag-echo-count")).toHaveTextContent("1");
    expect(within(preview).getByTestId("echo-diag-substat-count")).toHaveTextContent("3");
    expect(within(preview).getByTestId("echo-diag-crop-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,RAW_ECHO",
    );
    expect(within(preview).getByTestId("echo-diag-preprocessed-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,INV_ECHO",
    );
    expect(within(preview).getByTestId("echo-diag-raw-ocr")).toHaveTextContent("Nightmare: Hecate");
    expect(screen.queryByTestId("echo-diag-black-frame-warning")).not.toBeInTheDocument();

    // Second click returns black frame -> surfaces warning alert
    await user.click(diagBtn);
    const blackWarn = await screen.findByTestId("echo-diag-black-frame-warning");
    expect(blackWarn).toHaveTextContent("⚠️ Écran noir détecté !");
    expect(within(preview).getByTestId("echo-diag-echo-count")).toHaveTextContent("0");
    expect(within(preview).getByTestId("echo-diag-substat-count")).toHaveTextContent("0");

    // Third click rejects -> surfaces typed IPC error banner
    await user.click(diagBtn);
    const errBanner = await screen.findByTestId("echo-capture-diag-error");
    expect(errBanner).toHaveAttribute("role", "alert");
    expect(errBanner).toHaveTextContent("CAPTURE_UNAVAILABLE");
  });

  it("supports multi-file batch OCR selection with live progress, deduplication, and per-file error resilience", async () => {
    const user = userEvent.setup();
    const echoA: Echo = {
      id: "discord-echo-1",
      name: "Jue",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [{ kind: "CritDmg", value: 0.198 }],
      locked_by_resonator: null,
    };
    const echoB: Echo = {
      id: "discord-echo-1",
      name: "Mourning Aix",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [{ kind: "EnergyRegen", value: 0.116 }],
      locked_by_resonator: null,
    };

    let releaseFirst!: () => void;
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });

    const mockScanImage = vi
      .fn<(imageBase64: string) => Promise<ParsedDiscordCard>>()
      .mockImplementationOnce(async () => {
        await firstGate;
        return {
          resonator_name: "Jinhsi",
          resonator_level: 90,
          weapon_name: "Ages of Harvest",
          weapon_rank: 1,
          echoes: [echoA],
          warnings: ["Low contrast on substat 5"],
        };
      })
      .mockRejectedValueOnce({ code: "OCR_ERROR", message: "corrupted screenshot" })
      .mockResolvedValueOnce({
        resonator_name: null,
        resonator_level: null,
        weapon_name: null,
        weapon_rank: null,
        // Contains a duplicate of echoA plus a brand-new echoB
        echoes: [{ ...echoA }, echoB],
        warnings: [],
      });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={vi.fn().mockResolvedValue([])}
        onScanImageBase64DiscordCard={mockScanImage}
      />,
    );

    const fileInput = screen.getByLabelText(
      "Importer une image de carte Discord (PNG / JPEG / WebP)",
    );
    expect(fileInput).toHaveAttribute("multiple");

    const file1 = new File(["img-1"], "echo-1.png", { type: "image/png" });
    const file2 = new File(["img-2"], "echo-2.jpg", { type: "image/jpeg" });
    const file3 = new File(["img-3"], "echo-3.webp", { type: "image/webp" });

    const uploadPromise = user.upload(fileInput, [file1, file2, file3]);

    // Live batch progress indicator appears while first image is still pending
    expect(await screen.findByTestId("batch-ocr-progress")).toHaveTextContent(
      "OCR image 1 / 3 en cours...",
    );
    releaseFirst();
    await uploadPromise;

    await waitFor(() => {
      expect(mockScanImage).toHaveBeenCalledTimes(3);
    });

    // Summary reflects 2 succeeded images, 2 unique new echoes (duplicate skipped), and 1 failed image
    const summary = await screen.findByTestId("batch-ocr-summary");
    expect(summary).toHaveTextContent("2 image(s) analysée(s) — 2 nouvel(s) écho(s) détecté(s)");
    expect(summary).toHaveTextContent("1 erreur(s)");

    const preview = screen.getByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Jue");
    expect(preview).toHaveTextContent("Mourning Aix");
    expect(preview).toHaveTextContent("[echo-1.png] Low contrast on substat 5");
    expect(preview).toHaveTextContent("echo-2.jpg (OCR_ERROR) : corrupted screenshot");
  });

  it("supports drag-and-drop multi-screenshot batch OCR with active visual highlight and deduplication", async () => {
    const echo1: Echo = {
      id: "discord-echo-1",
      name: "Dreamless",
      cost: "Cost4",
      sonata_set: "Sun-sinking Eclipse",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [{ kind: "CritDmg", value: 0.21 }],
      locked_by_resonator: null,
    };
    const echo2: Echo = {
      id: "discord-echo-1",
      name: "Crownless",
      cost: "Cost4",
      sonata_set: "Sun-sinking Eclipse",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [{ kind: "AtkPct", value: 0.094 }],
      locked_by_resonator: null,
    };

    const mockScanImage = vi
      .fn<(imageBase64: string) => Promise<ParsedDiscordCard>>()
      .mockResolvedValueOnce({
        resonator_name: "Camellya",
        resonator_level: 90,
        weapon_name: null,
        weapon_rank: null,
        echoes: [echo1],
        warnings: [],
      })
      .mockResolvedValueOnce({
        resonator_name: null,
        resonator_level: null,
        weapon_name: null,
        weapon_rank: null,
        echoes: [echo2],
        warnings: [],
      });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={vi.fn().mockResolvedValue([])}
        onScanImageBase64DiscordCard={mockScanImage}
      />,
    );

    const dropzone = screen.getByTestId("discord-ocr-dropzone");
    fireEvent.dragOver(dropzone);
    expect(dropzone).toHaveClass("ocr-dropzone--active");

    fireEvent.dragLeave(dropzone);
    expect(dropzone).not.toHaveClass("ocr-dropzone--active");

    const fileA = new File(["png-a"], "shot-a.png", { type: "image/png" });
    const fileB = new File(["webp-b"], "shot-b.webp", { type: "image/webp" });

    fireEvent.drop(dropzone, {
      dataTransfer: {
        files: [fileA, fileB],
      },
    });

    await waitFor(() => {
      expect(mockScanImage).toHaveBeenCalledTimes(2);
    });

    const summary = await screen.findByTestId("batch-ocr-summary");
    expect(summary).toHaveTextContent("2 image(s) analysée(s) — 2 nouvel(s) écho(s) détecté(s)");

    const preview = screen.getByTestId("discord-ocr-preview");
    expect(preview).toHaveTextContent("Camellya Lv.90");
    expect(preview).toHaveTextContent("Dreamless");
    expect(preview).toHaveTextContent("Crownless");
  });

  it("runs Smart Echo Triage, filters by verdict pill, and deletes Discard items via quick Data Merge button", async () => {
    const user = userEvent.setup();
    const initialSummary: EchoTriageSummary = {
      total_evaluated: 3,
      keep_count: 1,
      upgrade_count: 1,
      situational_count: 0,
      discard_count: 1,
      items: [
        {
          echo_id: "echo-phrolova-1",
          echo_name: "Hecate",
          verdict: "Keep",
          quality_score: 92.4,
          main_stat_matches_sonata: true,
          has_double_crit: true,
          top_fits: [
            {
              resonator_id: "phrolova",
              resonator_name: "Phrolova",
              fit_score: 95.2,
              reason: "Set BiS + Main Stat idéale + Double Crit",
            },
          ],
          reason: "+25 Double Crit solide (92/100) — à garder / équiper.",
        },
        {
          echo_id: "echo-cart-1",
          echo_name: "Galespirit",
          verdict: "UpgradeCandidate",
          quality_score: 70.0,
          main_stat_matches_sonata: true,
          has_double_crit: false,
          top_fits: [
            {
              resonator_id: "cartethyia",
              resonator_name: "Cartethyia",
              fit_score: 88.0,
              reason: "Set BiS + Main Stat idéale",
            },
          ],
          reason: "+0 bon socle set + main stat (12.8% Double Crit) — à monter/tester.",
        },
        {
          echo_id: "echo-trash-1",
          echo_name: "Violet-Feathered Heron",
          verdict: "Discard",
          quality_score: 0.0,
          main_stat_matches_sonata: false,
          has_double_crit: false,
          top_fits: [],
          reason:
            "Main stat Aero DMG incompatible avec le set Fusion (Molten Rift) — recyclable au Data Merge.",
        },
      ],
    };

    const postDeleteSummary: EchoTriageSummary = {
      total_evaluated: 2,
      keep_count: 1,
      upgrade_count: 1,
      situational_count: 0,
      discard_count: 0,
      items: initialSummary.items.slice(0, 2),
    };

    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockTriage = vi
      .fn<() => Promise<EchoTriageSummary>>()
      .mockResolvedValueOnce(initialSummary)
      .mockResolvedValueOnce(postDeleteSummary);
    const mockDelete = vi.fn<(id: string) => Promise<boolean>>().mockResolvedValue(true);

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onDeleteEcho={mockDelete}
        onTriageEchoInventory={mockTriage}
      />,
    );

    await screen.findByTestId("echo-inventory-list");
    await user.click(screen.getByTestId("inventory-subtab-triage"));

    const triageSection = screen.getByTestId("echo-triage-section");
    expect(within(triageSection).getByTestId("triage-empty-prompt")).toBeInTheDocument();

    // Collapse & expand toggle
    await user.click(within(triageSection).getByTestId("triage-toggle-btn"));
    expect(within(triageSection).queryByTestId("triage-empty-prompt")).not.toBeInTheDocument();

    // Clicking "Analyser mon inventaire" expands and populates results
    await user.click(within(triageSection).getByTestId("triage-analyze-btn"));

    const list = await within(triageSection).findByTestId("triage-items-list");
    expect(mockTriage).toHaveBeenCalledTimes(1);
    expect(within(triageSection).getByTestId("triage-pill-ALL")).toHaveTextContent("3");
    expect(within(triageSection).getByTestId("triage-pill-Keep")).toHaveTextContent("1");
    expect(within(triageSection).getByTestId("triage-pill-UpgradeCandidate")).toHaveTextContent(
      "1",
    );
    expect(within(triageSection).getByTestId("triage-pill-Discard")).toHaveTextContent("1");

    expect(within(list).getByTestId("triage-card-echo-phrolova-1")).toHaveTextContent(
      "Phrolova 95%",
    );
    expect(within(list).getByTestId("triage-score-echo-phrolova-1")).toHaveTextContent("92/100");
    expect(within(list).getByTestId("triage-card-echo-cart-1")).toHaveTextContent("Cartethyia 88%");
    expect(within(list).queryByTestId("triage-delete-echo-phrolova-1")).not.toBeInTheDocument();

    // Filter to Discard only
    await user.click(within(triageSection).getByTestId("triage-pill-Discard"));
    expect(
      within(triageSection).queryByTestId("triage-card-echo-phrolova-1"),
    ).not.toBeInTheDocument();
    const discardCard = within(triageSection).getByTestId("triage-card-echo-trash-1");
    expect(discardCard).toHaveTextContent("Stat / Set incohérent");

    // Quick delete Discard item uses inline confirm/cancel before deleting & refreshing triage
    await user.click(within(discardCard).getByTestId("triage-delete-echo-trash-1"));
    expect(mockDelete).not.toHaveBeenCalled();
    await user.click(within(discardCard).getByTestId("triage-cancel-delete-btn-echo-trash-1"));
    expect(mockDelete).not.toHaveBeenCalled();

    await user.click(within(discardCard).getByTestId("triage-delete-echo-trash-1"));
    await user.click(within(discardCard).getByTestId("triage-confirm-delete-btn-echo-trash-1"));
    await waitFor(() => {
      expect(mockDelete).toHaveBeenCalledWith("echo-trash-1");
      expect(mockTriage).toHaveBeenCalledTimes(2);
    });
    expect(within(triageSection).getByTestId("triage-pill-Discard")).toHaveTextContent("0");
    expect(within(triageSection).getByTestId("triage-filter-empty")).toBeInTheDocument();
  });

  it("enforces Cost-aware main stat options/defaults, Resonator lock select, and catalog echo suggestions in EchoManualForm", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([
      {
        id: "echo-legacy-lock",
        name: "Legacy Echo",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [],
        locked_by_resonator: "legacy_custom_owner",
      },
    ]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    const catalogWithEchoes: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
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
      ],
      echoes: [
        {
          id: "mech_abomination",
          name: "Mech Abomination",
          cost: "Cost4",
          sonata_set_ids: ["lingering_tunes"],
        },
      ],
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "lingering_tunes",
          name: "Lingering Tunes",
          two_piece_effect: "ATK +10%",
          five_piece_effect: "ATK +5% per 1.5s",
          element_bonus: null,
        },
      ],
    };

    render(
      <EchoInventoryPage
        catalog={catalogWithEchoes}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    await screen.findByTestId("echo-row-echo-legacy-lock");
    await user.click(screen.getByTestId("open-add-echo-modal-btn"));
    const modal = await screen.findByTestId("echo-edit-modal");

    const costSelect = within(modal).getByLabelText("Coût") as HTMLSelectElement;
    const mainKindSelect = within(modal).getByLabelText("Stat principale") as HTMLSelectElement;
    const mainValInput = within(modal).getByLabelText("Valeur stat principale (%)");
    const lockSelect = within(modal).getByLabelText(
      "Verrouillé sur Résonateur (optionnel)",
    ) as HTMLSelectElement;

    // Cost 4: legal options only (no Elemental DMG), ATK% -> 33.0, DEF% -> 41.8
    const cost4Values = Array.from(mainKindSelect.options).map((opt) => opt.value);
    expect(cost4Values).toEqual([
      "CritRate",
      "CritDmg",
      "AtkPct",
      "HpPct",
      "DefPct",
      "HealingBonus",
    ]);
    await user.selectOptions(mainKindSelect, "AtkPct");
    expect(mainValInput).toHaveValue(33);
    await user.selectOptions(mainKindSelect, "DefPct");
    expect(mainValInput).toHaveValue(41.8);

    // Cost 3: legal options only (no CritRate/CritDmg/HealingBonus), ATK% -> 30.0, DEF% -> 38.0, ER -> 32.0
    await user.selectOptions(costSelect, "Cost3");
    const cost3Values = Array.from(mainKindSelect.options).map((opt) => opt.value);
    expect(cost3Values).not.toContain("CritRate");
    expect(cost3Values).not.toContain("CritDmg");
    expect(cost3Values).toContain("EnergyRegen");
    expect(cost3Values).toContain("ElementalDmg:Spectro");
    await user.selectOptions(mainKindSelect, "AtkPct");
    expect(mainValInput).toHaveValue(30);
    await user.selectOptions(mainKindSelect, "DefPct");
    expect(mainValInput).toHaveValue(38);
    await user.selectOptions(mainKindSelect, "EnergyRegen");
    expect(mainValInput).toHaveValue(32);

    // Cost 1: strictly ATK% (18.0), HP% (22.8), DEF% (18.0)
    await user.selectOptions(costSelect, "Cost1");
    const cost1Values = Array.from(mainKindSelect.options).map((opt) => opt.value);
    expect(cost1Values).toEqual(["AtkPct", "HpPct", "DefPct"]);
    expect(mainValInput).toHaveValue(18);
    await user.selectOptions(mainKindSelect, "HpPct");
    expect(mainValInput).toHaveValue(22.8);

    // Resonator select uses canonical resonator.id + "Non équipé"
    expect(Array.from(lockSelect.options).map((o) => o.value)).toEqual(["", "jinhsi"]);
    await user.selectOptions(lockSelect, "jinhsi");

    // Echo autocomplete uses catalog.echoes (Mech Abomination -> Lingering Tunes)
    const nameInput = within(modal).getByLabelText("Nom de l'Écho");
    await user.click(nameInput);
    const listbox = await within(modal).findByTestId("echo-name-combobox-list");
    expect(listbox).toHaveTextContent("Mech Abomination");
    expect(listbox).toHaveTextContent("Lingering Tunes");

    await user.type(nameInput, "Excarat");
    await user.click(within(modal).getByRole("button", { name: "Ajouter l'Écho" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledWith(
        expect.objectContaining({
          cost: "Cost1",
          main_stat_kind: "HpPct",
          main_stat_value: 0.228,
          locked_by_resonator: "jinhsi",
        }),
      );
    });

    // Editing legacy locked echo preserves unknown legacy string in select
    await user.click(screen.getByRole("button", { name: "Éditer Legacy Echo" }));
    const editModal = await screen.findByTestId("echo-edit-modal");
    const editLockSelect = within(editModal).getByLabelText(
      "Verrouillé sur Résonateur (optionnel)",
    ) as HTMLSelectElement;
    expect(editLockSelect.value).toBe("legacy_custom_owner");
  });

  it("displays actual catalog resonator count in EchoTriageSection and invalidates stale results when inventory count changes", async () => {
    const user = userEvent.setup();
    let currentEchoes: Echo[] = [
      {
        id: "echo-1",
        name: "Jue",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [],
        locked_by_resonator: null,
      },
    ];
    const mockList = vi
      .fn<() => Promise<Echo[]>>()
      .mockImplementation(async () => [...currentEchoes]);
    const mockTriage = vi.fn().mockResolvedValue({
      total_evaluated: 1,
      keep_count: 1,
      upgrade_count: 0,
      situational_count: 0,
      discard_count: 0,
      items: [
        {
          echo_id: "echo-1",
          echo_name: "Jue",
          verdict: "Keep" as const,
          quality_score: 88,
          main_stat_matches_sonata: true,
          has_double_crit: false,
          top_fits: [],
          reason: "Good piece",
        },
      ],
    });

    const catalogWith2Resonators: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
        {
          id: "jinhsi",
          name: "Jinhsi",
          element: "Spectro",
          rarity: 5,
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
          id: "phrolova",
          name: "Phrolova",
          element: "Havoc",
          rarity: 5,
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
      ],
    };

    render(
      <EchoInventoryPage
        catalog={catalogWith2Resonators}
        initialSubTab="triage"
        onListEchoes={mockList}
        onTriageEchoInventory={mockTriage}
      />,
    );

    const section = await screen.findByTestId("echo-triage-section");
    expect(section).toHaveTextContent("2 Résonateurs du catalogue");
    expect(section).not.toHaveTextContent("43 Résonateurs");

    await user.click(within(section).getByTestId("triage-analyze-btn"));
    expect(await within(section).findByTestId("triage-card-echo-1")).toBeInTheDocument();

    // Mutate inventory length externally via list tab refresh -> triage results invalidate
    currentEchoes = [
      ...currentEchoes,
      {
        id: "echo-2",
        name: "Dreamless",
        cost: "Cost4",
        sonata_set: "Sun-sinking Eclipse",
        main_stat_kind: "CritDmg",
        main_stat_value: 0.44,
        substats: [],
        locked_by_resonator: null,
      },
    ];
    await user.click(screen.getByTestId("inventory-subtab-list"));
    await user.click(screen.getByRole("button", { name: "Actualiser" }));
    await waitFor(() => {
      expect(screen.getByTestId("echo-row-echo-2")).toBeInTheDocument();
    });
    await user.click(screen.getByTestId("inventory-subtab-triage"));
    expect(screen.getByTestId("triage-empty-prompt")).toHaveTextContent("2 Écho(s)");
  });

  it("filters incomplete echoes (< 5 substats) and advances through the fast-fix queue with 'Enregistrer & Suivant →'", async () => {
    const user = userEvent.setup();
    const completeEcho: Echo = {
      id: "echo-complete-5",
      name: "Dreamless",
      cost: "Cost4",
      sonata_set: "Sun-sinking Eclipse",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [
        { kind: "CritRate", value: 0.087 },
        { kind: "CritDmg", value: 0.186 },
        { kind: "AtkPct", value: 0.094 },
        { kind: "EnergyRegen", value: 0.1 },
        { kind: "FlatAtk", value: 50 },
      ],
      locked_by_resonator: "camellya",
    };
    const incompleteFirst: Echo = {
      id: "echo-inc-1",
      name: "Reminiscence: Fenrico",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [
        { kind: "CritRate", value: 0.087 },
        { kind: "AtkPct", value: 0.094 },
        { kind: "EnergyRegen", value: 0.092 },
        { kind: "SkillDmgPct", value: 0.094 },
      ],
      locked_by_resonator: null,
    };
    const incompleteSecond: Echo = {
      id: "echo-inc-2",
      name: "Lightcrusher",
      cost: "Cost3",
      sonata_set: "Celestial Light",
      main_stat_kind: { ElementalDmg: "Spectro" },
      main_stat_value: 0.3,
      substats: [
        { kind: "CritRate", value: 0.081 },
        { kind: "CritDmg", value: 0.162 },
        { kind: "AtkPct", value: 0.086 },
        { kind: "EnergyRegen", value: 0.1 },
      ],
      locked_by_resonator: null,
    };

    const store: Echo[] = [completeEcho, incompleteFirst, incompleteSecond];
    const mockList = vi.fn<() => Promise<Echo[]>>().mockImplementation(async () => [...store]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockImplementation(async (echo) => {
      const idx = store.findIndex((item) => item.id === echo.id);
      if (idx >= 0) {
        store[idx] = echo;
      } else {
        store.push(echo);
      }
    });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    const list = await screen.findByTestId("echo-inventory-list");
    expect(within(list).getByText("Dreamless")).toBeInTheDocument();
    expect(within(list).getByText("Reminiscence: Fenrico")).toBeInTheDocument();
    expect(within(list).getByText("Lightcrusher")).toBeInTheDocument();

    // Toggle the incomplete (< 5 substats) filter pill
    const incompletePill = screen.getByTestId("filter-incomplete-echoes");
    expect(incompletePill).toHaveTextContent("Incomplets (< 5 substats) (2)");
    expect(incompletePill).toHaveAttribute("aria-pressed", "false");

    await user.click(incompletePill);
    expect(incompletePill).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 2 / 3 écho(s)");
    expect(within(list).queryByText("Dreamless")).not.toBeInTheDocument();
    expect(within(list).getByText("Reminiscence: Fenrico")).toBeInTheDocument();
    expect(within(list).getByText("Lightcrusher")).toBeInTheDocument();

    // Reset filters restores all 3 echoes
    await user.click(screen.getByRole("button", { name: "Réinitialiser les filtres" }));
    expect(incompletePill).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent("Affichage : 3 / 3 écho(s)");

    // Amber banner offers 1-click fast-fix queue
    const banner = screen.getByTestId("incomplete-echo-banner");
    expect(banner).toHaveTextContent("2 échos incomplets");
    const fixBtn = within(banner).getByRole("button", {
      name: "Corriger les 2 échos incomplets",
    });
    await user.click(fixBtn);

    // Filter is activated and modal opens immediately on the first incomplete echo
    expect(incompletePill).toHaveAttribute("aria-pressed", "true");
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByTestId("echo-modal-incomplete-badge")).toHaveTextContent(
      "Écho 1 / 2 incomplet",
    );
    expect(within(dialog).getByLabelText("Nom de l'Écho")).toHaveValue("Reminiscence: Fenrico");

    // Fill slot 5 and click "Enregistrer & Suivant →"
    await user.selectOptions(within(dialog).getByLabelText("Substat 5 — Type"), "FlatHp");
    await user.selectOptions(within(dialog).getByLabelText("Substat 5 — Valeur (flat)"), "320");
    await user.click(within(dialog).getByRole("button", { name: "Enregistrer & Suivant →" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(1);
    });
    expect(mockUpsert.mock.calls[0]?.[0]?.id).toBe("echo-inc-1");
    expect(mockUpsert.mock.calls[0]?.[0]?.substats).toHaveLength(5);

    // Modal stays open and advances directly to the second incomplete echo
    await waitFor(() => {
      expect(within(screen.getByRole("dialog")).getByLabelText("Nom de l'Écho")).toHaveValue(
        "Lightcrusher",
      );
    });
    expect(
      within(screen.getByRole("dialog")).getByTestId("echo-modal-incomplete-badge"),
    ).toHaveTextContent("Écho 2 / 2 incomplet");
    expect(
      within(screen.getByRole("dialog")).queryByRole("button", {
        name: "Enregistrer & Suivant →",
      }),
    ).not.toBeInTheDocument();

    // Fill slot 5 on the final incomplete echo and save -> modal closes and banner disappears
    await user.selectOptions(
      within(screen.getByRole("dialog")).getByLabelText("Substat 5 — Type"),
      "FlatAtk",
    );
    await user.selectOptions(
      within(screen.getByRole("dialog")).getByLabelText("Substat 5 — Valeur (flat)"),
      "50",
    );
    await user.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "Mettre à jour l'écho" }),
    );

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(2);
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByTestId("incomplete-echo-banner")).not.toBeInTheDocument();
    });
  });

  it("navigates segmented Inventory sub-tabs cleanly, shows amber incomplete badge, and switches via Scanner / Importer button", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);

    render(<EchoInventoryPage catalog={SAMPLE_CATALOG} onListEchoes={mockList} />);

    const tablist = screen.getByRole("tablist", { name: "Sections Inventaire" });
    const listTab = within(tablist).getByTestId("inventory-subtab-list");
    const scanTab = within(tablist).getByTestId("inventory-subtab-scan");
    const triageTab = within(tablist).getByTestId("inventory-subtab-triage");

    await screen.findByTestId("echo-inventory-list");
    expect(listTab).toHaveAttribute("aria-selected", "true");
    expect(listTab).toHaveTextContent("Mes Échos (2)");
    expect(screen.getByTestId("inventory-subtab-incomplete-badge")).toHaveTextContent("2");
    expect(screen.queryByTestId("passive-scanner-bar")).not.toBeInTheDocument();
    expect(screen.queryByTestId("echo-triage-section")).not.toBeInTheDocument();

    // Quick CTA button "Scanner / Importer" switches directly to Scan & Import
    await user.click(screen.getByTestId("switch-to-scan-tab-btn"));
    expect(scanTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("passive-scanner-bar")).toBeInTheDocument();
    expect(screen.getByTestId("full-profile-backup-section")).toBeInTheDocument();
    expect(screen.queryByTestId("echo-inventory-list")).not.toBeInTheDocument();

    // Switch to Tri & Data Merge -> EchoTriageSection is expanded by default
    await user.click(triageTab);
    expect(triageTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("echo-triage-section")).toBeInTheDocument();
    expect(screen.getByTestId("triage-empty-prompt")).toBeInTheDocument();

    // Return to Mes Échos
    await user.click(listTab);
    expect(listTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("echo-inventory-list")).toBeInTheDocument();
  });

  it("filters searchable Echo name combobox, auto-fills Cost 3 & Sonata for Nightmare: Tambourinist, and keeps modal open on Escape", async () => {
    const user = userEvent.setup();
    const catalogWithDream: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "dream_of_the_lost",
          name: "Dream of the Lost",
          two_piece_effect: "3-Piece Set.",
          five_piece_effect: "Crit. Rate +20%.",
          element_bonus: null,
        },
      ],
    };
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue([]);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={catalogWithDream}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    await user.click(screen.getByTestId("open-add-echo-modal-btn"));
    const dialog = screen.getByRole("dialog");

    const nameInput = within(dialog).getByRole("combobox", { name: "Nom de l'Écho" });
    await user.type(nameInput, "tamb");

    const listbox = within(dialog).getByRole("listbox", { name: "Suggestions d'Échos WuWa" });
    const nightmareOption = within(listbox).getByRole("option", {
      name: /Nightmare: Tambourinist/i,
    });
    expect(nightmareOption).toBeInTheDocument();

    // Pressing Escape closes the combobox dropdown without closing the modal dialog
    await user.keyboard("{Escape}");
    expect(within(dialog).queryByRole("listbox")).not.toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();

    // Reopen via ArrowDown and click Nightmare: Tambourinist -> auto-fills Cost 3 & Dream of the Lost
    await user.keyboard("{ArrowDown}");
    const reopenedList = within(dialog).getByRole("listbox");
    await user.click(
      within(reopenedList).getByRole("option", { name: /Nightmare: Tambourinist/i }),
    );

    expect(nameInput).toHaveValue("Nightmare: Tambourinist");
    expect(within(dialog).getByLabelText("Coût")).toHaveValue("Cost3");
    expect(within(dialog).getByLabelText("Set Sonata")).toHaveValue("Dream of the Lost");
    expect(within(dialog).getByLabelText("Valeur stat principale (%)")).toHaveValue(30);
  });

  it("loads sample JSON and sample Discord /create text, and copies exported JSON via Copier JSON button", async () => {
    const user = userEvent.setup();
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const exportedPayload = '{"schema_version":1,"echoes":[{"id":"echo-jue-1"}]}';
    const mockExport = vi.fn<() => Promise<string>>().mockResolvedValue(exportedPayload);
    const mockImport = vi
      .fn<(rawJson: string) => Promise<ImportEchoesSummary>>()
      .mockResolvedValue({
        source_format: "wuwa_helper_v1",
        imported_count: 2,
        imported_ids: ["sample-fenrico-1", "sample-tambourinist-2"],
        skipped: [],
      });

    const writeTextSpy = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: writeTextSpy },
    });

    render(
      <EchoInventoryPage
        catalog={SAMPLE_CATALOG}
        initialSubTab="scan"
        onListEchoes={mockList}
        onImportEchoesJson={mockImport}
        onExportInventoryJson={mockExport}
      />,
    );

    // 1. One-click sample JSON fills valid wuwa_helper_v1 payload ready to import
    await user.click(screen.getByTestId("load-sample-json-btn"));
    const jsonTextarea = screen.getByLabelText("Payload JSON d'Échos") as HTMLTextAreaElement;
    expect(jsonTextarea.value).toContain('"schema_version": 1');
    expect(jsonTextarea.value).toContain("Reminiscence: Fenrico");
    expect(jsonTextarea.value).toContain("Nightmare: Tambourinist");

    await user.click(screen.getByRole("button", { name: "Importer JSON" }));
    await waitFor(() => {
      expect(mockImport).toHaveBeenCalledTimes(1);
    });

    // 2. One-click sample Discord /create fills realistic OCR text
    await user.click(screen.getByTestId("load-sample-discord-btn"));
    const discordTextarea = screen.getByLabelText(
      "Texte OCR de la carte Discord",
    ) as HTMLTextAreaElement;
    expect(discordTextarea.value).toContain("Resonator: Phrolova Lv. 90");
    expect(discordTextarea.value).toContain("Nightmare: Tambourinist");

    // 3. Copier JSON exports, copies to clipboard, and shows selectable preview
    await user.click(screen.getByTestId("copy-exported-json-btn"));
    await waitFor(() => {
      expect(mockExport).toHaveBeenCalledTimes(1);
      expect(writeTextSpy).toHaveBeenCalledWith(exportedPayload);
    });
    const preview = await screen.findByTestId("exported-json-preview");
    expect(preview).toHaveValue(exportedPayload);
    expect(screen.getByText("Export JSON copié dans le presse-papiers.")).toBeInTheDocument();
  });

  it("renders unified Centre de Scan 0-Touch bar in Scan & Import and triggers roster scanner handoff", async () => {
    const user = userEvent.setup();
    const mockOpenRoster = vi.fn<() => void>();
    const mockStartWatch = vi.fn<() => Promise<boolean>>().mockResolvedValue(true);

    render(
      <EchoInventoryPage
        initialSubTab="scan"
        onListEchoes={vi.fn<() => Promise<Echo[]>>().mockResolvedValue([])}
        onStartWatchAndScanEchoes={mockStartWatch}
        onOpenRosterScanner={mockOpenRoster}
      />,
    );

    const hub = await screen.findByTestId("scan-hub-bar");
    expect(within(hub).getByText("Centre de Scan 0-Touch")).toBeInTheDocument();
    expect(within(hub).getByTestId("scan-hub-echo-stats")).toHaveTextContent(
      "0 ajoutés · 0 doublons",
    );
    expect(within(hub).getByTestId("scan-hub-echo-f10-btn")).toHaveTextContent(
      "Scanner l'écran maintenant (F10)",
    );

    await user.click(within(hub).getByTestId("scan-hub-echo-watch-btn"));
    await waitFor(() => {
      expect(mockStartWatch).toHaveBeenCalledTimes(1);
    });
    expect(within(hub).getByTestId("scan-hub-echo-watch-btn")).toHaveTextContent(
      "Arrêter Watch & Scan Passif",
    );

    // Secondary legacy scanners & backup panels are collapsed in progressive disclosure drawers
    expect(screen.getByTestId("echo-diag-drawer")).not.toHaveAttribute("open");
    expect(screen.getByTestId("discord-ocr-drawer")).not.toHaveAttribute("open");
    expect(screen.getByTestId("json-import-drawer")).not.toHaveAttribute("open");
    expect(screen.getByTestId("full-profile-backup-drawer")).not.toHaveAttribute("open");

    await user.click(within(hub).getByTestId("scan-hub-open-roster-btn"));
    expect(mockOpenRoster).toHaveBeenCalledTimes(1);
  });

  it("renders ×N stack badge and total stacked unit count, hydrates quantity on edit, and saves quantity=3 via EchoManualForm", async () => {
    const user = userEvent.setup();
    const stackedEchoes: Echo[] = [
      {
        id: "echo-pavilion-stack",
        name: "Thousand-Puppet Pavilion",
        cost: "Cost4",
        sonata_set: "Song of Feathered Trace",
        main_stat_kind: "CritRate",
        main_stat_value: 0.22,
        substats: [],
        locked_by_resonator: null,
        quantity: 4,
      },
      {
        id: "echo-jue-single",
        name: "Jue",
        cost: "Cost4",
        sonata_set: "Celestial Light",
        main_stat_kind: "CritDmg",
        main_stat_value: 0.44,
        substats: [{ kind: "CritRate", value: 0.087 }],
        locked_by_resonator: "jinhsi",
      },
    ];

    const catalogWithFeathered: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "song_of_feathered_trace",
          name: "Song of Feathered Trace",
          two_piece_effect: "Energy Regen +10%.",
          five_piece_effect: "Grants stacking buffs on negative status triggers.",
          element_bonus: null,
        },
      ],
    };

    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(stackedEchoes);
    const mockUpsert = vi.fn<(echo: Echo) => Promise<void>>().mockResolvedValue(undefined);

    render(
      <EchoInventoryPage
        catalog={catalogWithFeathered}
        onListEchoes={mockList}
        onUpsertEcho={mockUpsert}
      />,
    );

    const table = await screen.findByTestId("echo-inventory-list");
    const pavilionRow = within(table).getByTestId("echo-row-echo-pavilion-stack");
    const jueRow = within(table).getByTestId("echo-row-echo-jue-single");

    // Stacked echo displays ×4 badge; single echo does not render a quantity badge
    const badge = within(pavilionRow).getByTestId("echo-quantity-badge");
    expect(badge).toHaveTextContent("×4");
    expect(within(jueRow).queryByTestId("echo-quantity-badge")).not.toBeInTheDocument();

    // Inventory header & filter counter reflect 2 unique entries totaling 5 echoes
    expect(screen.getByTestId("echo-inventory-heading")).toHaveTextContent(
      "Inventaire d'Échos (2 entrées · 5 au total)",
    );
    expect(screen.getByTestId("echo-filter-count")).toHaveTextContent(
      "Affichage : 2 / 2 entrée(s) · 5 / 5 au total",
    );

    // Editing stacked +0 echo hydrates quantity=4 and displays the +0 stack hint
    await user.click(
      within(pavilionRow).getByRole("button", { name: "Éditer Thousand-Puppet Pavilion" }),
    );
    const editDialog = screen.getByRole("dialog");
    expect(within(editDialog).getByTestId("echo-quantity-input")).toHaveValue(4);
    expect(within(editDialog).getByTestId("echo-quantity-hint")).toHaveTextContent(
      "Stack +0 (ex: Owned: 4)",
    );
    await user.click(
      within(editDialog).getByRole("button", { name: "Fermer la fenêtre d'édition" }),
    );

    // Creating a new Echo with quantity=3 via EchoManualForm persists quantity: 3 in upsertEcho payload
    await user.click(screen.getByTestId("open-add-echo-modal-btn"));
    const addDialog = screen.getByRole("dialog");

    const nameInput = within(addDialog).getByRole("combobox", { name: "Nom de l'Écho" });
    await user.type(nameInput, "Fog Lionarch");
    const listbox = within(addDialog).getByRole("listbox", { name: "Suggestions d'Échos WuWa" });
    expect(within(listbox).getByText("Fog Lionarch: Body")).toBeInTheDocument();
    await user.click(within(listbox).getByRole("option", { name: /^Fog Lionarch(?!:)/i }));

    expect(within(addDialog).getByLabelText("Coût")).toHaveValue("Cost3");
    expect(within(addDialog).getByLabelText("Set Sonata")).toHaveValue("Song of Feathered Trace");

    await user.type(within(addDialog).getByLabelText("ID (optionnel)"), "manual-lionarch-stack");
    const qtyInput = within(addDialog).getByTestId("echo-quantity-input");
    expect(qtyInput).toHaveValue(1);
    await user.clear(qtyInput);
    await user.type(qtyInput, "3");

    await user.click(within(addDialog).getByRole("button", { name: "Ajouter l'Écho" }));

    await waitFor(() => {
      expect(mockUpsert).toHaveBeenCalledTimes(1);
    });
    expect(mockUpsert).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "manual-lionarch-stack",
        name: "Fog Lionarch",
        cost: "Cost3",
        sonata_set: "Song of Feathered Trace",
        quantity: 3,
      }),
    );
  });
});
