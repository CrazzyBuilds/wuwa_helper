import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  ActiveBuffs,
  DpsOptimizeEchoesRequest,
  DpsOptimizeEchoesResult,
  Echo,
  EchoTuningAdvice,
  EchoTuningAdviceInput,
  EstimateRefarmRequest,
  IpcError,
  OptimizeEchoesRequest,
  OptimizeEchoesResponse,
  RefarmSlotEstimate,
  StaticCatalogResponse,
} from "../../shared/ipc";
import { EchoOptimizerPage, SUBSTAT_ROLL_BOUNDS } from "./EchoOptimizerPage";

const EMPTY_BUFFS: ActiveBuffs = {
  atk_pct: 0,
  flat_atk: 0,
  hp_pct: 0,
  flat_hp: 0,
  def_pct: 0,
  flat_def: 0,
  crit_rate: 0,
  crit_dmg: 0,
  energy_regen: 0,
  elemental_dmg_bonus: 0,
  basic_dmg_bonus: 0,
  heavy_dmg_bonus: 0,
  skill_dmg_bonus: 0,
  liberation_dmg_bonus: 0,
  amplification_bonus: 0,
  def_ignore: 0,
  res_shred: 0,
};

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
      id: "windward_pilgrimage",
      name: "Windward Pilgrimage",
      two_piece_effect: "Aero DMG +10%.",
      five_piece_effect: "Aero DMG +30%, Crit Rate +10%.",
      element_bonus: "Aero",
    },
  ],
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
      skill_multipliers: {
        incarnation_epiphany_base: 3.48,
        resonance_liberation_purge_of_light: 11.5,
      },
      scaling_stat: "Atk",
      primary_damage_kind: "Skill",
    },
    {
      id: "cartethyia",
      name: "Cartethyia",
      element: "Aero",
      rarity: 5,
      base_stats_lvl90: {
        id: "cartethyia",
        name: "Cartethyia",
        element: "Aero",
        level: 90,
        base_atk: 312.5,
        base_hp: 14800,
        base_def: 1120,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {
        basic_attack_chain: 4.5,
      },
      scaling_stat: "Hp",
      primary_damage_kind: "Basic",
      recommended_sonata_id: "windward_pilgrimage",
      recommended_substats: ["CritRate", "CritDmg", "HpPct", "BasicDmgPct"],
    },
  ],
  weapons: [
    {
      id: "ages_of_harvest",
      name: "Ages of Harvest",
      weapon_type: "Broadblade",
      rarity: 5,
      ranks: [
        {
          rank: 1,
          stats: {
            id: "ages_of_harvest",
            name: "Ages of Harvest",
            base_atk: 587.5,
            atk_pct: 0,
            crit_rate: 0.243,
            crit_dmg: 0,
            energy_regen: 0,
            dmg_bonus: 0.12,
          },
        },
        {
          rank: 2,
          stats: {
            id: "ages_of_harvest",
            name: "Ages of Harvest",
            base_atk: 587.5,
            atk_pct: 0,
            crit_rate: 0.243,
            crit_dmg: 0,
            energy_regen: 0,
            dmg_bonus: 0.15,
          },
        },
      ],
    },
  ],
  toa_floors: [],
};

const SAMPLE_ECHOES: Echo[] = [
  {
    id: "e1",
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
  },
  {
    id: "e3",
    name: "Rocksteady Guardian",
    cost: "Cost3",
    sonata_set: "Celestial Light",
    main_stat_kind: { ElementalDmg: "Spectro" },
    main_stat_value: 0.3,
    substats: [{ kind: "AtkPct", value: 0.075 }],
    locked_by_resonator: null,
  },
];

describe("EchoOptimizerPage", () => {
  it("runs DPS Réel optimization by default and renders stat sheet, active passives, crit warning, and substat sensitivity", async () => {
    const user = userEvent.setup();
    const mockDpsOptimize = vi
      .fn<(req: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1", "e3"],
            total_cost: 12,
            total_er_bonus: 0.24,
            total_roll_value: 11.4,
            expected_damage: 4820.5,
            relative_to_best_pct: 100.0,
            aggregated_stats: {
              atk: 2315,
              hp: 15200,
              def: 1320,
              crit_rate: 0.784,
              crit_dmg_multiplier: 2.68,
              energy_regen: 1.24,
              elemental_dmg_bonus: 0.82,
              basic_dmg_bonus: 0.08,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0.34,
              liberation_dmg_bonus: 0,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: {
              sonata_bonuses: [
                {
                  set_name: "Celestial Light",
                  pieces_equipped: 5,
                  tier_activated: 5,
                  description: "5p: +40% Spectro DMG (+10% 2p + 30% Intro)",
                  buffs: { ...EMPTY_BUFFS, elemental_dmg_bonus: 0.4 },
                },
              ],
              main_slot_passive: {
                echo_name: "Jue",
                description: "+16% Skill DMG",
                buffs: { ...EMPTY_BUFFS, skill_dmg_bonus: 0.16 },
              },
              combined_buffs: {
                ...EMPTY_BUFFS,
                elemental_dmg_bonus: 0.4,
                skill_dmg_bonus: 0.16,
              },
            },
            crit_ratio_warning: null,
          },
          {
            echo_ids: ["e3"],
            total_cost: 12,
            total_er_bonus: 0.12,
            total_roll_value: 10.2,
            expected_damage: 4647.0,
            relative_to_best_pct: 96.4,
            aggregated_stats: {
              atk: 2210,
              hp: 15000,
              def: 1300,
              crit_rate: 1.042,
              crit_dmg_multiplier: 2.32,
              energy_regen: 1.12,
              elemental_dmg_bonus: 0.7,
              basic_dmg_bonus: 0,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0.16,
              liberation_dmg_bonus: 0,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: null,
            crit_ratio_warning:
              "Sur-cap Crit Rate (104.2% > 100%) — un Cost-4 Crit DMG éviterait de gaspiller du Crit Rate",
          },
        ],
        top_substat_sensitivity: [
          { substat: "CritRate", median_roll_value: 0.084, dps_gain_pct: 4.65 },
          { substat: "CritDmg", median_roll_value: 0.168, dps_gain_pct: 3.12 },
          { substat: "AtkPct", median_roll_value: 0.09, dps_gain_pct: 2.1 },
          { substat: "SkillDmgPct", median_roll_value: 0.09, dps_gain_pct: 1.85 },
          { substat: "FlatAtk", median_roll_value: 55, dps_gain_pct: 1.04 },
        ],
      });

    const mockEquip = vi
      .fn<(resonatorId: string, echoIds: string[]) => Promise<number>>()
      .mockResolvedValue(2);
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockRefarm = vi
      .fn<(req: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>>()
      .mockResolvedValue([
        {
          slot_index: 1,
          echo_id: "e3",
          echo_name: "Rocksteady Guardian",
          current_dps: 52000,
          median_replacement_dps: 54600,
          strong_replacement_dps: 57200,
          expected_median_gain_pct: 5.0,
          expected_strong_gain_pct: 10.0,
        },
      ]);

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListEchoes={mockList}
        onOptimizeEchoesDps={mockDpsOptimize}
        onEquipEchoLoadout={mockEquip}
        onEstimateRefarmGains={mockRefarm}
      />,
    );

    // Default mode is DPS Réel (Recommandé) with weapon, rank, and passives checkbox visible
    expect(screen.getByRole("button", { name: "DPS Réel (Recommandé)" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByLabelText("Arme")).toHaveValue("ages_of_harvest");
    expect(screen.getByLabelText("Appliquer auto. bonus Sonata & Écho principal")).toBeChecked();

    await user.selectOptions(screen.getByLabelText("Rang Arme (R1–R5)"), "2");
    await user.selectOptions(
      screen.getByLabelText("Set Sonata requis (optionnel)"),
      "Celestial Light",
    );
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos (DPS Réel)" }));

    await waitFor(() => {
      expect(mockDpsOptimize).toHaveBeenCalledTimes(1);
    });

    expect(mockDpsOptimize).toHaveBeenCalledWith({
      resonator_id: "jinhsi",
      weapon_id: "ages_of_harvest",
      weapon_rank: 2,
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: ["Celestial Light", 5],
        min_energy_regen_bonus: 0,
        resonator_id: "jinhsi",
        top_n: 3,
      },
      apply_loadout_passives: true,
      top_n: 3,
    });

    const dpsLoadouts = await screen.findByTestId("optimizer-dps-loadouts");
    expect(dpsLoadouts).toHaveTextContent("100.0% du #1");
    expect(dpsLoadouts).toHaveTextContent("96.4% du #1");
    expect(dpsLoadouts).toHaveTextContent("4,820.5");

    const statSheet0 = screen.getByTestId("dps-stat-sheet-0");
    expect(statSheet0).toHaveTextContent("ATK");
    expect(statSheet0).toHaveTextContent("2,315");
    expect(statSheet0).toHaveTextContent("78.4% / 268.0%");
    expect(statSheet0).toHaveTextContent("124.0%");
    expect(statSheet0).toHaveTextContent("+82.0%");
    expect(statSheet0).toHaveTextContent("Skill DMG");
    expect(statSheet0).toHaveTextContent("+34.0%");

    const passives0 = screen.getByTestId("dps-active-passives-0");
    expect(passives0).toHaveTextContent("5p Celestial Light");
    expect(passives0).toHaveTextContent("Slot 1 : Jue");

    const critWarn1 = screen.getByTestId("crit-ratio-warning-1");
    expect(critWarn1).toHaveTextContent("Sur-cap Crit Rate (104.2% > 100%)");

    const sensitivityPanel = screen.getByTestId("substat-sensitivity-panel");
    expect(sensitivityPanel).toHaveTextContent("Crit Rate (+8.4%)");
    expect(sensitivityPanel).toHaveTextContent("+4.65% DPS");
    expect(sensitivityPanel).toHaveTextContent("Crit DMG (+16.8%)");
    expect(sensitivityPanel).toHaveTextContent("+3.12% DPS");
    expect(sensitivityPanel).toHaveTextContent("ATK% (+9.0%)");
    expect(sensitivityPanel).toHaveTextContent("+2.10% DPS");
    expect(sensitivityPanel).toHaveTextContent("Flat ATK (+55)");

    // Weak-links drawer starts collapsed and opens cleanly on click
    const weakLinksDrawer = screen.getByTestId("weak-links-drawer");
    expect(weakLinksDrawer).not.toHaveAttribute("open");
    await user.click(screen.getByText("Analyse des Maillons Faibles & Re-farm"));
    expect(weakLinksDrawer).toHaveAttribute("open");

    // Weak-links and equip + refarm actions still work seamlessly on the #1 DPS loadout
    expect(screen.getByTestId("optimizer-weak-links")).toHaveTextContent(
      "Slot #2 — Rocksteady Guardian",
    );

    const equipButtons = screen.getAllByRole("button", {
      name: "Équiper ce loadout sur Jinhsi",
    });
    await user.click(equipButtons[0]);
    await waitFor(() => {
      expect(mockEquip).toHaveBeenCalledWith("jinhsi", ["e1", "e3"]);
    });

    await user.click(screen.getByRole("button", { name: "Estimer le gain DPS au re-farm" }));
    expect(await screen.findByTestId("refarm-estimates")).toHaveTextContent("Médian : +5.0%");
  });

  it("highlights HP scaling and Basic DMG in the DPS stat sheet for Cartethyia", async () => {
    const user = userEvent.setup();
    const mockDpsOptimize = vi
      .fn<(req: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1"],
            total_cost: 12,
            total_er_bonus: 0.15,
            total_roll_value: 9.8,
            expected_damage: 3910.2,
            relative_to_best_pct: 100.0,
            aggregated_stats: {
              atk: 1120,
              hp: 46850,
              def: 1200,
              crit_rate: 0.72,
              crit_dmg_multiplier: 2.55,
              energy_regen: 1.15,
              elemental_dmg_bonus: 0.7,
              basic_dmg_bonus: 0.24,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0,
              liberation_dmg_bonus: 0,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: null,
            crit_ratio_warning: null,
          },
        ],
        top_substat_sensitivity: [
          { substat: "CritRate", median_roll_value: 0.084, dps_gain_pct: 4.1 },
          { substat: "HpPct", median_roll_value: 0.09, dps_gain_pct: 2.65 },
        ],
      });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoesDps={mockDpsOptimize}
      />,
    );

    await user.selectOptions(screen.getByLabelText("Résonateur cible"), "cartethyia");
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos (DPS Réel)" }));

    const statSheet = await screen.findByTestId("dps-stat-sheet-0");
    expect(statSheet).toHaveTextContent("HP");
    expect(statSheet).toHaveTextContent("46,850");
    expect(statSheet).toHaveTextContent("Basic DMG");
    expect(statSheet).toHaveTextContent("+24.0%");
    expect(screen.getByTestId("substat-sensitivity-panel")).toHaveTextContent("HP% (+9.0%)");
  });

  it("runs Roll Value optimizer with constraints and displays top loadouts, weak-link ranking, and refarm gains", async () => {
    const user = userEvent.setup();
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1", "e3"],
            total_cost: 12,
            total_energy_regen_bonus: 0.224,
            score: 14.8,
          },
        ],
        weak_links: [
          {
            echo_id: "e3",
            slot_index: 1,
            current_rv: 1.2,
            max_possible_rv: 4.0,
            upgrade_headroom: 2.8,
          },
          {
            echo_id: "e1",
            slot_index: 0,
            current_rv: 3.6,
            max_possible_rv: 4.0,
            upgrade_headroom: 0.4,
          },
        ],
      });

    const mockRefarm = vi
      .fn<(req: EstimateRefarmRequest) => Promise<RefarmSlotEstimate[]>>()
      .mockResolvedValue([
        {
          slot_index: 1,
          echo_id: "e3",
          echo_name: "Rocksteady Guardian",
          current_dps: 48000,
          median_replacement_dps: 50400,
          strong_replacement_dps: 52800,
          expected_median_gain_pct: 5.0,
          expected_strong_gain_pct: 10.0,
        },
      ]);

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoLoadout={mockOptimize}
        onEstimateRefarmGains={mockRefarm}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));

    await user.selectOptions(
      screen.getByLabelText("Set Sonata requis (optionnel)"),
      "Celestial Light",
    );
    const minErInput = screen.getByLabelText("Min ER Bonus (%)");
    await user.clear(minErInput);
    await user.type(minErInput, "20");

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));

    await waitFor(() => {
      expect(mockOptimize).toHaveBeenCalledTimes(1);
    });

    expect(mockOptimize).toHaveBeenCalledWith({
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: ["Celestial Light", 5],
        min_energy_regen_bonus: 0.2,
        resonator_id: "jinhsi",
        top_n: 3,
      },
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
    });

    const loadoutsPanel = await screen.findByTestId("optimizer-loadouts");
    expect(loadoutsPanel).toHaveTextContent("#1");
    expect(loadoutsPanel).toHaveTextContent("14.80");
    expect(loadoutsPanel).toHaveTextContent("12 / 12");
    expect(loadoutsPanel).toHaveTextContent("+22.4%");
    expect(loadoutsPanel).toHaveTextContent("Jue");

    const weakLinksPanel = screen.getByTestId("optimizer-weak-links");
    expect(weakLinksPanel).toHaveTextContent("Slot #2 — Rocksteady Guardian");
    expect(weakLinksPanel).toHaveTextContent("Priorité #1 à re-farm");
    expect(weakLinksPanel).toHaveTextContent("+2.80 RV");

    // Mutating desired substats after optimization must NOT alter the snapshot sent to refarm.
    await user.click(screen.getByLabelText("Energy Regen"));

    await user.click(screen.getByRole("button", { name: "Estimer le gain DPS au re-farm" }));

    const refarmResults = await screen.findByTestId("refarm-estimates");
    expect(refarmResults).toHaveTextContent("Rocksteady Guardian");
    expect(refarmResults).toHaveTextContent("Médian : +5.0%");
    expect(refarmResults).toHaveTextContent("75e pct : +10.0%");
    expect(mockRefarm).toHaveBeenCalledTimes(1);
    expect(mockRefarm.mock.calls[0][0].desired_substats).toEqual([
      "CritRate",
      "CritDmg",
      "AtkPct",
      "EnergyRegen",
    ]);
  });

  it("displays typed NO_VALID_LOADOUT error alert when optimizer rejects", async () => {
    const user = userEvent.setup();
    const ipcError: IpcError = {
      code: "NO_VALID_LOADOUT",
      message: "no valid echo loadout satisfies the requested constraints",
    };
    const mockDpsOptimize = vi
      .fn<(req: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>>()
      .mockRejectedValue(ipcError);

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoesDps={mockDpsOptimize}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos (DPS Réel)" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("NO_VALID_LOADOUT");
    expect(alert).toHaveTextContent("no valid echo loadout satisfies the requested constraints");
  });

  it("supports selecting 3-piece Sonata constraint for 2.x sets like Dream of the Lost", async () => {
    const user = userEvent.setup();
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({ loadouts: [], weak_links: [] });

    const catalogWith3p: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "dream_of_the_lost",
          name: "Dream of the Lost",
          two_piece_effect: "3-Piece Set (no 2-piece bonus).",
          five_piece_effect:
            "3-Piece Set: Holding 0 Resonance Energy increases Crit. Rate by 20% and grants 35% Echo Skill DMG Bonus.",
          element_bonus: null,
        },
      ],
    };

    render(
      <EchoOptimizerPage
        catalog={catalogWith3p}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoLoadout={mockOptimize}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));

    await user.selectOptions(
      screen.getByLabelText("Set Sonata requis (optionnel)"),
      "Dream of the Lost",
    );
    await user.selectOptions(screen.getByLabelText("Nombre de pièces Sonata"), "3");
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));

    await waitFor(() => {
      expect(mockOptimize).toHaveBeenCalledTimes(1);
    });
    expect(mockOptimize.mock.calls[0]?.[0]?.constraints.required_sonata).toEqual([
      "Dream of the Lost",
      3,
    ]);
  });

  it("applies Meta Build Preset for Phrolova (3p+2p mixed Sonata) and equips optimized loadout", async () => {
    const user = userEvent.setup();
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1", "e3"],
            total_cost: 12,
            total_energy_regen_bonus: 0,
            score: 16.5,
          },
        ],
        weak_links: [],
      });
    const mockEquip = vi
      .fn<(resonatorId: string, echoIds: string[]) => Promise<number>>()
      .mockResolvedValue(2);
    const mockList = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);

    const catalogWithPhrolova: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "dream_of_the_lost",
          name: "Dream of the Lost",
          two_piece_effect: "3-Piece Set (no 2-piece bonus).",
          five_piece_effect: "3-Piece Set: +20% CR & +35% Echo Skill DMG.",
          element_bonus: null,
        },
        {
          id: "sun_sinking_eclipse",
          name: "Sun-sinking Eclipse",
          two_piece_effect: "Havoc DMG +10%.",
          five_piece_effect: "Havoc DMG +30%.",
          element_bonus: "Havoc",
        },
      ],
      resonators: [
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
            base_atk: 437.5,
            base_hp: 10775,
            base_def: 1136,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { movement_of_fate_skill: 3.82 },
          scaling_stat: "Atk",
          primary_damage_kind: "Skill",
          role: "Main DPS",
          recommended_er_pct: 100,
          recommended_layout: "4-3-3-1-1",
          recommended_sonata_id: "dream_of_the_lost",
          recommended_secondary_sonata_id: "sun_sinking_eclipse",
          recommended_sonata_pieces: 3,
          recommended_substats: ["CritRate", "CritDmg", "AtkPct", "SkillDmgPct"],
        },
      ],
    };

    render(
      <EchoOptimizerPage
        catalog={catalogWithPhrolova}
        echoes={SAMPLE_ECHOES}
        onListEchoes={mockList}
        onOptimizeEchoLoadout={mockOptimize}
        onEquipEchoLoadout={mockEquip}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));

    const guide = screen.getByTestId("meta-build-guide");
    expect(guide).toHaveTextContent("Guide Build Méta — Phrolova");
    expect(guide).toHaveTextContent("3p Dream of the Lost + 2p Sun-sinking Eclipse");
    expect(guide).toHaveTextContent("ER cible : 100%");

    await user.click(screen.getByRole("button", { name: "Appliquer preset méta" }));

    expect(screen.getByLabelText("Set Sonata requis (optionnel)")).toHaveValue("Dream of the Lost");
    expect(screen.getByLabelText("Nombre de pièces Sonata")).toHaveValue("3");
    expect(screen.getByLabelText("2e Set Sonata (2p, optionnel)")).toHaveValue(
      "Sun-sinking Eclipse",
    );
    expect(screen.getByLabelText("Min ER Bonus (%)")).toHaveValue(0);

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));
    await waitFor(() => {
      expect(mockOptimize).toHaveBeenCalledTimes(1);
    });
    expect(mockOptimize).toHaveBeenCalledWith({
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: ["Dream of the Lost", 3],
        secondary_sonata_set: "Sun-sinking Eclipse",
        secondary_sonata_pieces: 2,
        min_energy_regen_bonus: 0,
        resonator_id: "phrolova",
        top_n: 3,
      },
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "SkillDmgPct"],
    });

    await user.click(
      await screen.findByRole("button", { name: "Équiper ce loadout sur Phrolova" }),
    );
    await waitFor(() => {
      expect(mockEquip).toHaveBeenCalledWith("phrolova", ["e1", "e3"]);
    });
    expect(await screen.findByTestId("equip-loadout-status")).toHaveTextContent(
      "Loadout #1 équipé sur Phrolova (2 écho(s) verrouillé(s)).",
    );
  });

  it("evaluates Echo Roll Advisor probabilities from manual quick-toggles and inventory echo loading", async () => {
    const user = userEvent.setup();
    const mockAdvise = vi
      .fn<(input: EchoTuningAdviceInput) => Promise<EchoTuningAdvice>>()
      .mockResolvedValueOnce({
        unlocked_slots: 2,
        remaining_slots: 3,
        current_roll_value: 0.8,
        expected_final_roll_value: 1.21,
        double_crit_probability_pct: 27.27,
        at_least_one_crit_probability_pct: 100.0,
        hit_3_plus_desired_probability_pct: 15.15,
        beat_target_rv_probability_pct: 15.15,
        remaining_tuners: 30,
        remaining_echo_exp: 126_100,
        remaining_premium_tubes: 26,
        verdict: "Roll",
        rationale:
          "+10 avec 1 Crit (3 slots restants) : 27.3% de Double Crit → Continuer à monter (30 Tuners · 26 Tubes Or).",
      })
      .mockResolvedValueOnce({
        unlocked_slots: 1,
        remaining_slots: 4,
        current_roll_value: 0.65,
        expected_final_roll_value: 1.15,
        double_crit_probability_pct: 9.09,
        at_least_one_crit_probability_pct: 57.58,
        hit_3_plus_desired_probability_pct: 28.48,
        beat_target_rv_probability_pct: null,
        remaining_tuners: 40,
        remaining_echo_exp: 138_200,
        remaining_premium_tubes: 28,
        verdict: "Risky",
        rationale: "+5 sans aucun Crit (4 slots restants) : 9.1% de Double Crit → Risqué.",
      });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onAdviseEchoTuning={mockAdvise}
      />,
    );

    // Echo Roll Advisor drawer starts collapsed and opens cleanly on click
    const advisorDrawer = screen.getByTestId("echo-roll-advisor-drawer");
    expect(advisorDrawer).not.toHaveAttribute("open");
    await user.click(screen.getByText("Echo Roll Advisor (+0 → +25)"));
    expect(advisorDrawer).toHaveAttribute("open");

    // Quick-toggle Crit Rate and Flat HP (+10 simulated)
    await user.click(screen.getByRole("button", { name: "Crit Rate" }));
    await user.click(screen.getByRole("button", { name: "Flat HP" }));
    expect(screen.getByTestId("advisor-level-badge")).toHaveTextContent("+10 (2/5 substats)");

    const targetRvInput = screen.getByLabelText(/Roll Value cible à battre/i);
    await user.type(targetRvInput, "1.8");

    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));

    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(1);
    });
    expect(mockAdvise).toHaveBeenNthCalledWith(1, {
      current_substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "FlatHp", value: 450 },
      ],
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
      target_min_roll_value: 1.8,
      strategy: "Balanced",
    });

    const resultPanel = await screen.findByTestId("echo-roll-advisor-result");
    expect(screen.getByTestId("advisor-verdict-badge")).toHaveTextContent("CONTINUER (Roll)");
    expect(resultPanel).toHaveTextContent("27.3%");
    expect(resultPanel).toHaveTextContent("100.0%");
    expect(resultPanel).toHaveTextContent("15.2%");
    expect(resultPanel).toHaveTextContent("0.80 → 1.21");
    expect(resultPanel).toHaveTextContent("30 Tuners · 26 Tubes Or");
    expect(screen.getByTestId("advisor-beat-target-card")).toHaveTextContent("15.2%");

    // Load inventory echo e3 (+5 with AtkPct 7.5%), clear target RV, and re-analyze
    await user.selectOptions(
      screen.getByLabelText("Charger un Écho de mon inventaire (+0/+5/+10/+15/+20)"),
      "e3",
    );
    expect(screen.getByTestId("advisor-level-badge")).toHaveTextContent("+5 (1/5 substats)");
    await user.clear(targetRvInput);
    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));

    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(2);
    });
    expect(mockAdvise).toHaveBeenNthCalledWith(2, {
      current_substats: [{ kind: "AtkPct", value: 0.075 }],
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
      target_min_roll_value: null,
      strategy: "Balanced",
    });
    expect(await screen.findByTestId("advisor-verdict-badge")).toHaveTextContent("RISQUÉ");
    expect(screen.queryByTestId("advisor-beat-target-card")).not.toBeInTheDocument();
  });

  it("auto-fills Echo Roll Advisor target RV from weakest echo after optimization and displays Trash verdict", async () => {
    const user = userEvent.setup();
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1", "e3"],
            total_cost: 12,
            total_energy_regen_bonus: 0,
            score: 5.0,
          },
        ],
        weak_links: [
          {
            echo_id: "e3",
            slot_index: 1,
            current_rv: 1.35,
            max_possible_rv: 4.0,
            upgrade_headroom: 2.65,
          },
        ],
      });
    const mockAdvise = vi
      .fn<(input: EchoTuningAdviceInput) => Promise<EchoTuningAdvice>>()
      .mockResolvedValue({
        unlocked_slots: 3,
        remaining_slots: 2,
        current_roll_value: 0,
        expected_final_roll_value: 0.4,
        double_crit_probability_pct: 2.22,
        at_least_one_crit_probability_pct: 37.78,
        hit_3_plus_desired_probability_pct: 0,
        beat_target_rv_probability_pct: 0,
        remaining_tuners: 20,
        remaining_echo_exp: 103_000,
        remaining_premium_tubes: 21,
        verdict: "Trash",
        rationale:
          "+15 sans aucun Crit (2 slots restants) : seulement 2.2% de Double Crit → Recycler !",
      });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoLoadout={mockOptimize}
        onAdviseEchoTuning={mockAdvise}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));

    const targetRvInput = screen.getByLabelText(/Roll Value cible à battre/i);
    await waitFor(() => {
      expect(targetRvInput).toHaveValue(1.35);
    });

    await user.click(screen.getByRole("button", { name: "Flat ATK" }));
    await user.click(screen.getByRole("button", { name: "Flat HP" }));
    await user.click(screen.getByRole("button", { name: "DEF%" }));
    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));

    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(1);
    });
    expect(mockAdvise.mock.calls[0]?.[0]?.target_min_roll_value).toBe(1.35);
    expect(await screen.findByTestId("advisor-verdict-badge")).toHaveTextContent(
      "RECYCLER (Trash)",
    );
    expect(screen.getByTestId("echo-roll-advisor-result")).toHaveTextContent("2.2%");
  });

  it("passes project_unmaxed_to_25 in constraints for both DPS and RV optimizers when EV checkbox is toggled", async () => {
    const user = userEvent.setup();
    const mockDpsOptimize = vi
      .fn<(req: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>>()
      .mockResolvedValue({ loadouts: [], top_substat_sensitivity: [] });
    const mockRvOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({ loadouts: [], weak_links: [] });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoesDps={mockDpsOptimize}
        onOptimizeEchoLoadout={mockRvOptimize}
      />,
    );

    const evCheckbox = screen.getByTestId("project-unmaxed-ev-checkbox");
    expect(evCheckbox).not.toBeChecked();
    await user.click(evCheckbox);
    expect(evCheckbox).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos (DPS Réel)" }));
    await waitFor(() => {
      expect(mockDpsOptimize).toHaveBeenCalledTimes(1);
    });
    expect(mockDpsOptimize.mock.calls[0]?.[0]?.constraints.project_unmaxed_to_25).toBe(true);

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));
    await waitFor(() => {
      expect(mockRvOptimize).toHaveBeenCalledTimes(1);
    });
    expect(mockRvOptimize.mock.calls[0]?.[0]?.constraints.project_unmaxed_to_25).toBe(true);
  });

  it("passes selected TuningStrategyProfile and renders next-checkpoint, recycle-loss, and strategy note metrics", async () => {
    const user = userEvent.setup();
    const mockAdvise = vi
      .fn<(input: EchoTuningAdviceInput) => Promise<EchoTuningAdvice>>()
      .mockResolvedValueOnce({
        unlocked_slots: 2,
        remaining_slots: 3,
        current_roll_value: 1.6,
        expected_final_roll_value: 2.35,
        double_crit_probability_pct: 100.0,
        at_least_one_crit_probability_pct: 100.0,
        hit_3_plus_desired_probability_pct: 68.5,
        beat_target_rv_probability_pct: null,
        remaining_tuners: 30,
        remaining_echo_exp: 126_100,
        remaining_premium_tubes: 26,
        verdict: "Roll",
        rationale: "+10 Double Crit sécurisé : monter jusqu'à +15 pour le prochain palier.",
        strategy: "SaveExp",
        recommended_next_level: 15,
        next_step_exp: 23_100,
        next_step_tuners: 10,
        invested_echo_exp: 16_500,
        invested_tuners: 20,
        net_exp_loss_if_recycled_now: 4_125,
        net_tuners_loss_if_recycled_now: 14,
        strategy_note: "Profil Économe en EXP : palier +15 validé grâce au Double Crit acquis.",
      })
      .mockResolvedValueOnce({
        unlocked_slots: 1,
        remaining_slots: 4,
        current_roll_value: 0,
        expected_final_roll_value: 0.72,
        double_crit_probability_pct: 9.09,
        at_least_one_crit_probability_pct: 57.58,
        hit_3_plus_desired_probability_pct: 12.1,
        beat_target_rv_probability_pct: null,
        remaining_tuners: 40,
        remaining_echo_exp: 138_200,
        remaining_premium_tubes: 28,
        verdict: "Trash",
        rationale: "+5 Flat DEF : couper immédiatement sous profil Économe en EXP.",
        strategy: "SaveExp",
        recommended_next_level: 0,
        next_step_exp: 0,
        next_step_tuners: 0,
        invested_echo_exp: 4_400,
        invested_tuners: 10,
        net_exp_loss_if_recycled_now: 1_100,
        net_tuners_loss_if_recycled_now: 7,
        strategy_note: "Recyclage immédiat conseillé pour préserver les Tubes d'EXP.",
      });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onAdviseEchoTuning={mockAdvise}
      />,
    );

    await user.click(screen.getByText("Echo Roll Advisor (+0 → +25)"));

    const strategySelector = screen.getByTestId("tuning-strategy-selector");
    expect(strategySelector).toHaveTextContent("Équilibré (+10 → +15)");
    expect(strategySelector).toHaveTextContent("Économe en EXP");
    expect(strategySelector).toHaveTextContent("Économe en Tuners");
    expect(strategySelector).toHaveTextContent("Min-Max Double Crit");
    expect(strategySelector).toHaveTextContent("Build Rapide");

    const saveExpBtn = screen.getByRole("button", { name: "Économe en EXP" });
    await user.click(saveExpBtn);
    expect(saveExpBtn).toHaveAttribute("aria-pressed", "true");

    await user.click(screen.getByTestId("advisor-unmaxed-pick-e1"));
    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));

    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(1);
    });
    expect(mockAdvise.mock.calls[0]?.[0]?.strategy).toBe("SaveExp");

    expect(await screen.findByTestId("advisor-next-checkpoint-card")).toHaveTextContent("+15");
    expect(screen.getByTestId("advisor-next-step-cost-card")).toHaveTextContent(
      "23,100 EXP · 10 Tuners",
    );
    expect(screen.getByTestId("advisor-recycle-loss-card")).toHaveTextContent(
      "Perte nette : 4,125 EXP (75 % remb.) · 14 Tuners (30 % remb.)",
    );
    expect(screen.getByTestId("advisor-strategy-note")).toHaveTextContent(
      "Profil Économe en EXP : palier +15 validé grâce au Double Crit acquis.",
    );

    // Second evaluation returning recommended_next_level === 0 displays "Recycler maintenant"
    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));
    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(2);
    });
    expect(await screen.findByTestId("advisor-next-checkpoint-card")).toHaveTextContent(
      "Recycler maintenant",
    );
  });

  it("populates Roll Advisor substats in 1 click from unmaxed inventory quick-pick bar", async () => {
    const user = userEvent.setup();
    const maxedEcho: Echo = {
      id: "e-max",
      name: "Mourning Aix",
      cost: "Cost4",
      sonata_set: "Celestial Light",
      main_stat_kind: "CritDmg",
      main_stat_value: 0.44,
      substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "CritDmg", value: 0.168 },
        { kind: "AtkPct", value: 0.09 },
        { kind: "EnergyRegen", value: 0.096 },
        { kind: "SkillDmgPct", value: 0.09 },
      ],
      locked_by_resonator: null,
    };

    render(<EchoOptimizerPage catalog={SAMPLE_CATALOG} echoes={[...SAMPLE_ECHOES, maxedEcho]} />);

    await user.click(screen.getByText("Echo Roll Advisor (+0 → +25)"));

    const quickPick = screen.getByTestId("advisor-unmaxed-quick-pick");
    expect(quickPick).toHaveTextContent("Charger un Écho non maxé de mon inventaire (2)");
    expect(quickPick).toHaveTextContent("Jue (+10 · 2/5)");
    expect(quickPick).toHaveTextContent("Rocksteady Guardian (+5 · 1/5)");
    expect(quickPick).not.toHaveTextContent("Mourning Aix");

    await user.click(screen.getByTestId("advisor-unmaxed-pick-e1"));

    expect(screen.getByTestId("advisor-level-badge")).toHaveTextContent("+10 (2/5 substats)");
    const activeRolls = screen.getByTestId("advisor-active-rolls");
    expect(activeRolls).toHaveTextContent("Crit Rate (%)");
    expect(activeRolls).toHaveTextContent("Crit DMG (%)");
    expect(screen.getByLabelText("Crit Rate (%)")).toHaveValue(8.4);
    expect(screen.getByLabelText("Crit DMG (%)")).toHaveValue(16.8);
  });

  it("preserves stock_quantity for a stacked +0 Echo and renders the tuning-stock-verdict callout banner", async () => {
    const user = userEvent.setup();
    const stackedPlusZeroEcho: Echo = {
      id: "e-stack-0",
      name: "Reminiscence: Denia",
      cost: "Cost4",
      sonata_set: "Song of Feathered Trace",
      main_stat_kind: "CritRate",
      main_stat_value: 0.22,
      substats: [],
      locked_by_resonator: null,
      quantity: 12,
    };
    const mockAdvise = vi
      .fn<(input: EchoTuningAdviceInput) => Promise<EchoTuningAdvice>>()
      .mockResolvedValue({
        unlocked_slots: 0,
        remaining_slots: 5,
        current_roll_value: 0,
        expected_final_roll_value: 1.54,
        double_crit_probability_pct: 12.82,
        at_least_one_crit_probability_pct: 64.1,
        hit_3_plus_desired_probability_pct: 31.2,
        beat_target_rv_probability_pct: 18.5,
        remaining_tuners: 50,
        remaining_echo_exp: 142_600,
        remaining_premium_tubes: 29,
        verdict: "Roll",
        rationale: "Départ +0 sain : tester le palier +10.",
        stock_quantity: 12,
        stock_beat_target_probability_pct: 91.4,
        expected_echoes_needed_to_beat_target: 5.4,
        stock_verdict:
          "Avec 12 copies +0 en stock, vous avez 91.4% de chances de battre la cible — pas besoin de re-farm avant de roll !",
      });

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={[...SAMPLE_ECHOES, stackedPlusZeroEcho]}
        onAdviseEchoTuning={mockAdvise}
      />,
    );

    await user.click(screen.getByText("Echo Roll Advisor (+0 → +25)"));

    const stackPill = screen.getByTestId("advisor-unmaxed-pick-e-stack-0");
    expect(stackPill).toHaveTextContent("Reminiscence: Denia (+0 · 0/5 · ×12)");
    await user.click(stackPill);

    expect(screen.getByTestId("advisor-stock-quantity-input")).toHaveValue(12);

    const targetRvInput = screen.getByLabelText(/Roll Value cible à battre/i);
    await user.type(targetRvInput, "2.1");
    await user.click(screen.getByRole("button", { name: "Analyser les probabilités (+25)" }));

    await waitFor(() => {
      expect(mockAdvise).toHaveBeenCalledTimes(1);
    });
    expect(mockAdvise).toHaveBeenCalledWith({
      current_substats: [],
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
      target_min_roll_value: 2.1,
      strategy: "Balanced",
      stock_quantity: 12,
    });

    const stockBanner = await screen.findByTestId("tuning-stock-verdict");
    expect(stockBanner).toHaveTextContent("Stock ×12");
    expect(stockBanner).toHaveTextContent("91.4%");
    expect(stockBanner).toHaveTextContent("~5.4 pièces");
    expect(stockBanner).toHaveTextContent(
      "Avec 12 copies +0 en stock, vous avez 91.4% de chances de battre la cible — pas besoin de re-farm avant de roll !",
    );
  });

  it("matches canonical WuWa legal_roll_values in SUBSTAT_ROLL_BOUNDS", () => {
    expect(SUBSTAT_ROLL_BOUNDS.EnergyRegen).toEqual({ min: 0.068, median: 0.096, max: 0.124 });
    expect(SUBSTAT_ROLL_BOUNDS.BasicDmgPct).toEqual({ min: 0.064, median: 0.09, max: 0.116 });
    expect(SUBSTAT_ROLL_BOUNDS.FlatAtk).toEqual({ min: 30, median: 45, max: 60 });
    expect(SUBSTAT_ROLL_BOUNDS.FlatDef).toEqual({ min: 40, median: 55, max: 70 });
  });

  it("auto-selects 1p and reveals secondary + tertiary (1+2+2) Sonata dropdowns when selecting a 1-piece set", async () => {
    const user = userEvent.setup();
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockResolvedValue({ loadouts: [], weak_links: [] });

    const catalogWith1p: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "shadow_of_shattered_dreams",
          name: "Shadow of Shattered Dreams",
          one_piece_effect: "1-Piece Set: +12% ATK and Fusion Burst bonus.",
          two_piece_effect: "1-Piece Set (no 2-piece bonus).",
          five_piece_effect: "1-Piece Set: +12% ATK and Fusion Burst bonus.",
          element_bonus: null,
        },
        {
          id: "molten_rift",
          name: "Molten Rift",
          two_piece_effect: "Fusion DMG +10%.",
          five_piece_effect: "Fusion DMG +30%.",
          element_bonus: "Fusion",
        },
        {
          id: "flaming_clawprint",
          name: "Flaming Clawprint",
          two_piece_effect: "Fusion DMG +10%.",
          five_piece_effect: "Liberation DMG +15% & Fusion DMG +20%.",
          element_bonus: "Fusion",
        },
      ],
    };

    render(
      <EchoOptimizerPage
        catalog={catalogWith1p}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoLoadout={mockOptimize}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Roll Value (RV)" }));

    await user.selectOptions(
      screen.getByLabelText("Set Sonata requis (optionnel)"),
      "Shadow of Shattered Dreams",
    );

    expect(screen.getByLabelText("Nombre de pièces Sonata")).toHaveValue("1");
    const secondarySelect = screen.getByLabelText("2e Set Sonata (2p, optionnel)");
    const tertiarySelect = screen.getByLabelText("3e Set Sonata (2p, optionnel)");

    await user.selectOptions(secondarySelect, "Molten Rift");
    await user.selectOptions(tertiarySelect, "Flaming Clawprint");
    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));

    await waitFor(() => {
      expect(mockOptimize).toHaveBeenCalledTimes(1);
    });
    expect(mockOptimize.mock.calls[0]?.[0]?.constraints).toMatchObject({
      required_sonata: ["Shadow of Shattered Dreams", 1],
      secondary_sonata_set: "Molten Rift",
      secondary_sonata_pieces: 2,
      tertiary_sonata_set: "Flaming Clawprint",
      tertiary_sonata_pieces: 2,
    });
  });

  it("applies 1p+2p+2p Meta Build Preset (Lucy) and renders 1p/2p/2p active passive badges", async () => {
    const user = userEvent.setup();
    const mockOptimizeDps = vi
      .fn<(req: DpsOptimizeEchoesRequest) => Promise<DpsOptimizeEchoesResult>>()
      .mockResolvedValue({
        loadouts: [
          {
            echo_ids: ["e1", "e2"],
            total_cost: 12,
            total_er_bonus: 0.2,
            total_roll_value: 2.9,
            expected_damage: 98500,
            relative_to_best_pct: 100,
            aggregated_stats: {
              atk: 2350,
              hp: 16200,
              def: 1180,
              crit_rate: 0.74,
              crit_dmg_multiplier: 2.68,
              energy_regen: 1.2,
              elemental_dmg_bonus: 0.8,
              basic_dmg_bonus: 0.12,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0.25,
              liberation_dmg_bonus: 0.1,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: {
              sonata_bonuses: [
                {
                  set_name: "Shadow of Shattered Dreams",
                  pieces_equipped: 1,
                  tier_activated: 1,
                  description: "1p: +12% ATK",
                  buffs: EMPTY_BUFFS,
                },
                {
                  set_name: "Molten Rift",
                  pieces_equipped: 2,
                  tier_activated: 2,
                  description: "2p: +10% Fusion DMG",
                  buffs: EMPTY_BUFFS,
                },
                {
                  set_name: "Flaming Clawprint",
                  pieces_equipped: 2,
                  tier_activated: 2,
                  description: "2p: +10% Fusion DMG",
                  buffs: EMPTY_BUFFS,
                },
              ],
              main_slot_passive: null,
              combined_buffs: EMPTY_BUFFS,
            },
          },
        ],
        top_substat_sensitivity: [],
      });

    const catalogWithLucy: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "shadow_of_shattered_dreams",
          name: "Shadow of Shattered Dreams",
          one_piece_effect: "1-Piece Set: +12% ATK.",
          two_piece_effect: "1-Piece Set (no 2-piece bonus).",
          five_piece_effect: "1-Piece Set: +12% ATK.",
          element_bonus: null,
        },
        {
          id: "molten_rift",
          name: "Molten Rift",
          two_piece_effect: "Fusion DMG +10%.",
          five_piece_effect: "Fusion DMG +30%.",
          element_bonus: "Fusion",
        },
        {
          id: "flaming_clawprint",
          name: "Flaming Clawprint",
          two_piece_effect: "Fusion DMG +10%.",
          five_piece_effect: "Fusion DMG +20%.",
          element_bonus: "Fusion",
        },
      ],
      resonators: [
        {
          id: "lucy",
          name: "Lucy",
          element: "Fusion",
          rarity: 5,
          base_stats_lvl90: {
            id: "lucy",
            name: "Lucy",
            element: "Fusion",
            level: 90,
            base_atk: 450,
            base_hp: 10500,
            base_def: 1120,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { resonance_skill: 4.2 },
          scaling_stat: "Atk",
          primary_damage_kind: "Skill",
          role: "Main DPS",
          recommended_er_pct: 120,
          recommended_layout: "4-3-3-1-1",
          recommended_sonata_id: "shadow_of_shattered_dreams",
          recommended_secondary_sonata_id: "molten_rift",
          recommended_tertiary_sonata_id: "flaming_clawprint",
          recommended_sonata_pieces: 1,
          recommended_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
        },
      ],
    };

    render(
      <EchoOptimizerPage
        catalog={catalogWithLucy}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoesDps={mockOptimizeDps}
      />,
    );

    const guide = screen.getByTestId("meta-build-guide");
    expect(guide).toHaveTextContent("Guide Build Méta — Lucy");
    expect(guide).toHaveTextContent(
      "1p Shadow of Shattered Dreams + 2p Molten Rift + 2p Flaming Clawprint",
    );

    await user.click(screen.getByRole("button", { name: "Appliquer preset méta" }));

    expect(screen.getByLabelText("Set Sonata requis (optionnel)")).toHaveValue(
      "Shadow of Shattered Dreams",
    );
    expect(screen.getByLabelText("Nombre de pièces Sonata")).toHaveValue("1");
    expect(screen.getByLabelText("2e Set Sonata (2p, optionnel)")).toHaveValue("Molten Rift");
    expect(screen.getByLabelText("3e Set Sonata (2p, optionnel)")).toHaveValue("Flaming Clawprint");
    expect(screen.getByLabelText("Min ER Bonus (%)")).toHaveValue(20);

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos (DPS Réel)" }));
    await waitFor(() => {
      expect(mockOptimizeDps).toHaveBeenCalledTimes(1);
    });
    expect(mockOptimizeDps.mock.calls[0]?.[0]?.constraints).toEqual({
      max_cost: 12,
      max_slots: 5,
      required_sonata: ["Shadow of Shattered Dreams", 1],
      secondary_sonata_set: "Molten Rift",
      secondary_sonata_pieces: 2,
      tertiary_sonata_set: "Flaming Clawprint",
      tertiary_sonata_pieces: 2,
      min_energy_regen_bonus: 0.2,
      resonator_id: "lucy",
      top_n: 3,
    });

    const passives = await screen.findByTestId("dps-active-passives-0");
    expect(passives).toHaveTextContent("1p Shadow of Shattered Dreams");
    expect(passives).toHaveTextContent("2p Molten Rift");
    expect(passives).toHaveTextContent("2p Flaming Clawprint");
  });
});
