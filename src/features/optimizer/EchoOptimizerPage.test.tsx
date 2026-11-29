import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  Echo,
  EstimateRefarmRequest,
  IpcError,
  OptimizeEchoesRequest,
  OptimizeEchoesResponse,
  RefarmSlotEstimate,
  StaticCatalogResponse,
} from "../../shared/ipc";
import { EchoOptimizerPage } from "./EchoOptimizerPage";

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
    substats: [],
    locked_by_resonator: null,
  },
  {
    id: "e3",
    name: "Rocksteady Guardian",
    cost: "Cost3",
    sonata_set: "Celestial Light",
    main_stat_kind: { ElementalDmg: "Spectro" },
    main_stat_value: 0.3,
    substats: [],
    locked_by_resonator: null,
  },
];

describe("EchoOptimizerPage", () => {
  it("runs optimizer with constraints and displays top loadouts, weak-link ranking, and refarm gains", async () => {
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
    const mockOptimize = vi
      .fn<(req: OptimizeEchoesRequest) => Promise<OptimizeEchoesResponse>>()
      .mockRejectedValue(ipcError);

    render(
      <EchoOptimizerPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onOptimizeEchoLoadout={mockOptimize}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Optimiser les Échos" }));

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
});
