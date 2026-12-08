import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  CompareWeaponsRequest,
  Echo,
  IpcError,
  RotationSummary,
  SavedStageBuffPreset,
  StaticCatalogResponse,
  TeamRotationInput,
  WeaponComparisonResult,
} from "../../shared/ipc";
import { WeaponComparatorPage } from "./WeaponComparatorPage";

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
        incarnation_epiphany_base: 3.4809,
        resonance_liberation_purge_of_light: 11.5056,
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
    {
      id: "verdant_summit",
      name: "Verdant Summit",
      weapon_type: "Broadblade",
      rarity: 5,
      ranks: [
        {
          rank: 1,
          stats: {
            id: "verdant_summit",
            name: "Verdant Summit",
            base_atk: 587.5,
            atk_pct: 0,
            crit_rate: 0,
            crit_dmg: 0.486,
            energy_regen: 0,
            dmg_bonus: 0.12,
          },
        },
      ],
    },
  ],
  toa_floors: [
    {
      id: "toa_v1_hazard_f1",
      cycle_id: "2026-11-toa",
      tower: "Hazard Tower",
      floor: 1,
      boss_name: "Fallacy of No Return",
      enemy_level: 100,
      total_hp: 2150000,
      three_star_time_limit_secs: 150,
      resistances: {
        Spectro: 0.4,
        Havoc: 0.1,
      },
    },
  ],
};

const SAMPLE_ECHOES: Echo[] = [
  {
    id: "echo-cr-4",
    name: "Jue (Crit Rate)",
    cost: "Cost4",
    sonata_set: "Celestial Light",
    main_stat_kind: "CritRate",
    main_stat_value: 0.22,
    substats: [],
    locked_by_resonator: null,
  },
  {
    id: "echo-cd-4",
    name: "Jue (Crit DMG)",
    cost: "Cost4",
    sonata_set: "Celestial Light",
    main_stat_kind: "CritDmg",
    main_stat_value: 0.44,
    substats: [],
    locked_by_resonator: null,
  },
];

describe("WeaponComparatorPage", () => {
  it("compares weapons A/B, displays winner, DPS delta %, auto-picked loadouts, and ToA Clearability badges", async () => {
    const user = userEvent.setup();
    const comparisonResult: WeaponComparisonResult = {
      option_a: {
        label: "Ages of Harvest R1",
        weapon_id: "ages_of_harvest",
        best_loadout: {
          echo_ids: ["echo-cd-4"],
          total_cost: 12,
          total_energy_regen_bonus: 0.25,
          score: 18500,
        },
        team_dps: 18500,
        total_damage: 462500,
        er_deficit: 0,
      },
      option_b: {
        label: "Verdant Summit R1",
        weapon_id: "verdant_summit",
        best_loadout: {
          echo_ids: ["echo-cr-4"],
          total_cost: 12,
          total_energy_regen_bonus: 0.1,
          score: 13200,
        },
        team_dps: 13200,
        total_damage: 330000,
        er_deficit: 0.1,
      },
      dps_delta: -5300,
      dps_delta_pct: -28.6486,
      winner: "OptionA",
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue(comparisonResult);

    render(
      <WeaponComparatorPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
      />,
    );

    const floorSummary = screen.getByTestId("toa-floor-summary");
    expect(floorSummary).toHaveTextContent("Fallacy of No Return");
    expect(floorSummary).toHaveTextContent("150s");
    expect(floorSummary).toHaveTextContent("14,333 DPS");

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));

    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });

    const summary = await screen.findByTestId("comparison-summary");
    expect(summary).toHaveTextContent("Option A gagnante : Ages of Harvest R1");
    expect(screen.getByTestId("comparison-dps-delta")).toHaveTextContent("-28.6%");

    const cardA = screen.getByTestId("weapon-card-a");
    expect(cardA).toHaveTextContent("Gagnant");
    expect(cardA).toHaveTextContent("Jue (Crit DMG)");
    expect(screen.getByTestId("toa-clearability-a")).toHaveTextContent("Clearable ✅ +29.1%");

    const cardB = screen.getByTestId("weapon-card-b");
    expect(cardB).toHaveTextContent("Jue (Crit Rate)");
    expect(cardB).toHaveTextContent("ER_DEFICIT");
    expect(screen.getByTestId("toa-clearability-b")).toHaveTextContent("Build gap ❌ -7.9%");
  });

  it("evaluates full rotation breakdown for the winning weapon and surfaces typed IPC errors", async () => {
    const user = userEvent.setup();
    const comparisonResult: WeaponComparisonResult = {
      option_a: {
        label: "Ages of Harvest R1",
        weapon_id: "ages_of_harvest",
        best_loadout: {
          echo_ids: ["echo-cd-4"],
          total_cost: 4,
          total_energy_regen_bonus: 0.2,
          score: 18500,
        },
        team_dps: 18500,
        total_damage: 462500,
        er_deficit: 0,
      },
      option_b: {
        label: "Verdant Summit R1",
        weapon_id: "verdant_summit",
        best_loadout: {
          echo_ids: ["echo-cr-4"],
          total_cost: 4,
          total_energy_regen_bonus: 0.2,
          score: 17000,
        },
        team_dps: 17000,
        total_damage: 425000,
        er_deficit: 0,
      },
      dps_delta: -1500,
      dps_delta_pct: -8.1,
      winner: "OptionA",
    };
    const rotationSummary: RotationSummary = {
      rotation_name: "Jinhsi — Ages of Harvest R1",
      duration_secs: 25,
      total_damage: 462500,
      team_dps: 18500,
      member_contributions: [],
      step_breakdown: [
        {
          label: "Resonance Liberation Purge Of Light",
          resonator_id: "jinhsi",
          average_damage: 310000,
          crit_damage: 350000,
          non_crit_damage: 140000,
        },
      ],
      er_alerts: [],
      clearability: {
        required_dps: 14333.33,
        theoretical_dps: 18500,
        margin_pct: 29.07,
        is_clearable: true,
      },
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValueOnce(comparisonResult)
      .mockRejectedValueOnce({
        code: "NO_VALID_LOADOUT",
        message: "no echoes available",
      } satisfies IpcError);
    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(rotationSummary);

    render(
      <WeaponComparatorPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    await screen.findByTestId("comparison-summary");

    await user.click(
      screen.getByRole("button", { name: "Détail complet de la rotation (Gagnant)" }),
    );
    const breakdown = await screen.findByTestId("rotation-breakdown");
    expect(breakdown).toHaveTextContent("Resonance Liberation Purge Of Light");
    expect(breakdown).toHaveTextContent("Clearable ✅ +29.1%");
    expect(mockEvaluate).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("NO_VALID_LOADOUT");
  });

  it("blocks evaluateTeamRotation with MISSING_ECHO_CACHE when a winning echo ID is missing from cache", async () => {
    const user = userEvent.setup();
    const comparisonResult: WeaponComparisonResult = {
      option_a: {
        label: "Ages of Harvest R1",
        weapon_id: "ages_of_harvest",
        best_loadout: {
          echo_ids: ["echo-cd-4", "echo-missing-99"],
          total_cost: 7,
          total_energy_regen_bonus: 0.2,
          score: 18500,
        },
        team_dps: 18500,
        total_damage: 462500,
        er_deficit: 0,
      },
      option_b: {
        label: "Verdant Summit R1",
        weapon_id: "verdant_summit",
        best_loadout: {
          echo_ids: ["echo-cr-4"],
          total_cost: 4,
          total_energy_regen_bonus: 0.2,
          score: 17000,
        },
        team_dps: 17000,
        total_damage: 425000,
        er_deficit: 0,
      },
      dps_delta: -1500,
      dps_delta_pct: -8.1,
      winner: "OptionA",
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue(comparisonResult);
    const mockEvaluate = vi.fn<(input: TeamRotationInput) => Promise<RotationSummary>>();

    render(
      <WeaponComparatorPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    await screen.findByTestId("comparison-summary");

    await user.click(
      screen.getByRole("button", { name: "Détail complet de la rotation (Gagnant)" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("MISSING_ECHO_CACHE");
    expect(alert).toHaveTextContent("echo-missing-99");
    expect(mockEvaluate).not.toHaveBeenCalled();
  });

  it("pre-fills editable stage buff inputs from selectedFloor.stage_buffs on mount and floor switch", async () => {
    const user = userEvent.setup();
    const catalogWithBuffs: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      toa_floors: [
        {
          ...SAMPLE_CATALOG.toa_floors[0],
          id: "floor-a",
          stage_buff_note: "Spectro DMG +20%, ATK +15%",
          stage_buffs: {
            atk_pct: 0.15,
            flat_atk: 0,
            hp_pct: 0,
            flat_hp: 0,
            def_pct: 0,
            flat_def: 0,
            crit_rate: 0,
            crit_dmg: 0,
            energy_regen: 0,
            elemental_dmg_bonus: 0.2,
            basic_dmg_bonus: 0,
            heavy_dmg_bonus: 0,
            skill_dmg_bonus: 0,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0.1,
            def_ignore: 0,
            res_shred: 0.05,
          },
        },
        {
          ...SAMPLE_CATALOG.toa_floors[0],
          id: "floor-b",
          floor: 2,
          boss_name: "Crownless",
          stage_buff_note: "Elemental DMG +30%, RES Shred -10%",
          stage_buffs: {
            atk_pct: 0.25,
            flat_atk: 0,
            hp_pct: 0,
            flat_hp: 0,
            def_pct: 0,
            flat_def: 0,
            crit_rate: 0,
            crit_dmg: 0,
            energy_regen: 0,
            elemental_dmg_bonus: 0.3,
            basic_dmg_bonus: 0,
            heavy_dmg_bonus: 0,
            skill_dmg_bonus: 0,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0,
            def_ignore: 0,
            res_shred: 0.1,
          },
        },
      ],
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue({
        option_a: {
          label: "Ages of Harvest R1",
          weapon_id: "ages_of_harvest",
          best_loadout: {
            echo_ids: ["echo-cd-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 18500,
          },
          team_dps: 18500,
          total_damage: 462500,
          er_deficit: 0,
        },
        option_b: {
          label: "Verdant Summit R1",
          weapon_id: "verdant_summit",
          best_loadout: {
            echo_ids: ["echo-cr-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 17000,
          },
          team_dps: 17000,
          total_damage: 425000,
          er_deficit: 0,
        },
        dps_delta: -1500,
        dps_delta_pct: -8.1,
        winner: "OptionA",
      });

    render(
      <WeaponComparatorPage
        catalog={catalogWithBuffs}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
      />,
    );

    expect(screen.getByLabelText(/Buff Outro Amplification : \+10%/)).toHaveValue("10");
    expect(screen.getByLabelText(/Buff Équipe ATK% : \+15%/)).toHaveValue("15");
    expect(screen.getByLabelText(/Buff Étage DMG% \(Élémental\) : \+20%/)).toHaveValue("20");
    expect(screen.getByLabelText(/Réduction RES Ennemi : -5%/)).toHaveValue("5");

    await user.selectOptions(screen.getByLabelText("Étage Tower of Adversity (3★)"), "floor-b");

    expect(screen.getByLabelText(/Buff Outro Amplification : \+0%/)).toHaveValue("0");
    expect(screen.getByLabelText(/Buff Équipe ATK% : \+25%/)).toHaveValue("25");
    expect(screen.getByLabelText(/Buff Étage DMG% \(Élémental\) : \+30%/)).toHaveValue("30");
    expect(screen.getByLabelText(/Réduction RES Ennemi : -10%/)).toHaveValue("10");

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));

    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });
    const req = mockCompare.mock.calls[0][0];
    expect(req.steps[0].step_buffs.atk_pct).toBeCloseTo(0.25);
    expect(req.steps[0].step_buffs.elemental_dmg_bonus).toBeCloseTo(0.3);
    expect(req.enemy.resistance_shred).toBeCloseTo(0.1);
  });

  it("uses Resonator scaling_stat (Hp) and primary_damage_kind when building weapon comparison steps", async () => {
    const user = userEvent.setup();
    const hpCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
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
            base_def: 611,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: {
            fleurdelys_sword_combo: 7.645,
          },
          scaling_stat: "Hp",
          primary_damage_kind: "Basic",
        },
      ],
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue({
        option_a: {
          label: "Ages of Harvest R1",
          weapon_id: "ages_of_harvest",
          best_loadout: {
            echo_ids: ["echo-cd-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 21000,
          },
          team_dps: 21000,
          total_damage: 525000,
          er_deficit: 0,
        },
        option_b: {
          label: "Verdant Summit R1",
          weapon_id: "verdant_summit",
          best_loadout: {
            echo_ids: ["echo-cr-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 19500,
          },
          team_dps: 19500,
          total_damage: 487500,
          er_deficit: 0,
        },
        dps_delta: -1500,
        dps_delta_pct: -7.1,
        winner: "OptionA",
      });

    render(
      <WeaponComparatorPage
        catalog={hpCatalog}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
      />,
    );

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });

    const req = mockCompare.mock.calls[0][0];
    expect(req.steps[0].scaling_stat).toBe("Hp");
    expect(req.steps[0].damage_kind).toBe("Basic");
  });

  it("loads, applies, saves, and deletes custom Patch Stage / WhiWa Token buff presets onto sliders", async () => {
    const user = userEvent.setup();
    let presetStore: SavedStageBuffPreset[] = [
      {
        id: "preset-toa-2-8",
        name: "Patch 2.8 — Spectro +30%",
        mode: "ToA",
        patch_label: "2.8",
        note: null,
        buffs: {
          atk_pct: 0.22,
          flat_atk: 0,
          hp_pct: 0,
          flat_hp: 0,
          def_pct: 0,
          flat_def: 0,
          crit_rate: 0,
          crit_dmg: 0,
          energy_regen: 0,
          elemental_dmg_bonus: 0.3,
          basic_dmg_bonus: 0,
          heavy_dmg_bonus: 0,
          skill_dmg_bonus: 0,
          liberation_dmg_bonus: 0,
          amplification_bonus: 0.38,
          def_ignore: 0,
          res_shred: 0.15,
        },
      },
    ];

    const mockListPresets = vi
      .fn<() => Promise<SavedStageBuffPreset[]>>()
      .mockImplementation(async () => [...presetStore]);
    const mockUpsertPreset = vi
      .fn<(preset: SavedStageBuffPreset) => Promise<SavedStageBuffPreset>>()
      .mockImplementation(async (preset) => {
        presetStore = [...presetStore.filter((p) => p.id !== preset.id), preset];
        return preset;
      });
    const mockDeletePreset = vi
      .fn<(presetId: string) => Promise<boolean>>()
      .mockImplementation(async (presetId) => {
        presetStore = presetStore.filter((p) => p.id !== presetId);
        return true;
      });

    render(
      <WeaponComparatorPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListCustomStageBuffs={mockListPresets}
        onUpsertCustomStageBuff={mockUpsertPreset}
        onDeleteCustomStageBuff={mockDeletePreset}
      />,
    );

    const presetBar = await screen.findByTestId("comparator-stage-buff-presets");
    await waitFor(() => {
      expect(mockListPresets).toHaveBeenCalledTimes(1);
    });

    await user.selectOptions(
      within(presetBar).getByLabelText("Charger un preset"),
      "preset-toa-2-8",
    );

    expect(screen.getByLabelText(/Buff Outro Amplification/)).toHaveValue("38");
    expect(screen.getByLabelText(/Buff Équipe ATK%/)).toHaveValue("22");
    expect(screen.getByLabelText(/Buff Étage DMG%/)).toHaveValue("30");
    expect(screen.getByLabelText(/Réduction RES Ennemi/)).toHaveValue("15");

    const nameInput = within(presetBar).getByLabelText("Nom du preset");
    await user.clear(nameInput);
    await user.type(nameInput, "WhiWa — Plunderer Seal");
    await user.selectOptions(within(presetBar).getByLabelText("Mode"), "WhiWa");

    await user.click(within(presetBar).getByRole("button", { name: "Enregistrer preset" }));
    await waitFor(() => {
      expect(mockUpsertPreset).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "WhiWa — Plunderer Seal",
          mode: "WhiWa",
          buffs: expect.objectContaining({
            amplification_bonus: 0.38,
            atk_pct: 0.22,
            elemental_dmg_bonus: 0.3,
            res_shred: 0.15,
          }),
        }),
      );
    });

    await user.click(within(presetBar).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => {
      expect(mockDeletePreset).toHaveBeenCalledTimes(1);
    });
  });

  it("passes apply_loadout_passives toggle and renders active Sonata & Main-Slot Echo passive badges on weapon cards", async () => {
    const user = userEvent.setup();
    const zeroBuffs = {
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

    const comparisonWithPassives: WeaponComparisonResult = {
      option_a: {
        label: "Ages of Harvest R1",
        weapon_id: "ages_of_harvest",
        best_loadout: {
          echo_ids: ["echo-cd-4"],
          total_cost: 12,
          total_energy_regen_bonus: 0.63,
          score: 21500,
        },
        team_dps: 21500,
        total_damage: 537500,
        er_deficit: 0,
        active_passives: {
          sonata_bonuses: [
            {
              set_name: "Tidebreaking Courage",
              pieces_equipped: 5,
              tier_activated: 5,
              description: "5p: +10% ER, +15% ATK, +30% Elemental DMG (≥250% ER actif)",
              buffs: { ...zeroBuffs, energy_regen: 0.1, atk_pct: 0.15, elemental_dmg_bonus: 0.3 },
            },
          ],
          main_slot_passive: {
            echo_name: "Jué",
            description: "+16% Skill DMG",
            buffs: { ...zeroBuffs, skill_dmg_bonus: 0.16 },
          },
          combined_buffs: {
            ...zeroBuffs,
            energy_regen: 0.1,
            atk_pct: 0.15,
            elemental_dmg_bonus: 0.3,
            skill_dmg_bonus: 0.16,
          },
        },
      },
      option_b: {
        label: "Verdant Summit R1",
        weapon_id: "verdant_summit",
        best_loadout: {
          echo_ids: ["echo-cr-4"],
          total_cost: 12,
          total_energy_regen_bonus: 0.3,
          score: 17200,
        },
        team_dps: 17200,
        total_damage: 430000,
        er_deficit: 0.4,
        active_passives: {
          sonata_bonuses: [
            {
              set_name: "Tidebreaking Courage",
              pieces_equipped: 5,
              tier_activated: 5,
              description:
                "5p: +10% ER, +15% ATK (seuil ≥250% ER non atteint : 140.0% — +30% DMG inactif)",
              buffs: { ...zeroBuffs, energy_regen: 0.1, atk_pct: 0.15 },
            },
          ],
          main_slot_passive: null,
          combined_buffs: { ...zeroBuffs, energy_regen: 0.1, atk_pct: 0.15 },
        },
      },
      dps_delta: -4300,
      dps_delta_pct: -20.0,
      winner: "OptionA",
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue(comparisonWithPassives);

    render(
      <WeaponComparatorPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
      />,
    );

    const toggle = screen.getByLabelText("Appliquer auto. bonus Sonata & Écho principal (Slot 1)");
    expect(toggle).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });
    expect(mockCompare.mock.calls[0][0].apply_loadout_passives).toBe(true);

    const passivesA = await screen.findByTestId("active-passives-a");
    expect(passivesA).toHaveTextContent("Bonus Sonata & Écho Principal actifs");
    expect(passivesA).toHaveTextContent("5p Tidebreaking Courage");
    expect(passivesA).toHaveTextContent("≥250% ER actif");
    expect(passivesA).toHaveTextContent("Slot 1 : Jué");
    expect(passivesA).toHaveTextContent("+16% Skill DMG");

    const passivesB = screen.getByTestId("active-passives-b");
    expect(passivesB).toHaveTextContent("5p Tidebreaking Courage");
    expect(passivesB).toHaveTextContent("non atteint");

    // Uncheck toggle and re-run -> passes apply_loadout_passives: false
    await user.click(toggle);
    expect(toggle).not.toBeChecked();

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));
    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(2);
    });
    expect(mockCompare.mock.calls[1][0].apply_loadout_passives).toBe(false);
  });

  it("compares Weapon R1 + S0 vs Weapon B R1 + S2, renders sequence summary pills, and forwards member_sequences to winner breakdown", async () => {
    const user = userEvent.setup();
    const seqCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
        {
          ...SAMPLE_CATALOG.resonators[0],
          sequence_notes: {
            "1": "+40% Skill DMG (Illuminous Epiphany)",
            "2": "+12% ATK & Incandescence pleine",
          },
        },
      ],
    };

    const comparisonResult: WeaponComparisonResult = {
      option_a: {
        label: "Ages of Harvest R1",
        weapon_id: "ages_of_harvest",
        best_loadout: {
          echo_ids: ["echo-cd-4"],
          total_cost: 4,
          total_energy_regen_bonus: 0.1,
          score: 18500,
        },
        team_dps: 18500,
        total_damage: 462500,
        er_deficit: 0,
      },
      option_b: {
        label: "Verdant Summit R1 + S2",
        weapon_id: "verdant_summit",
        best_loadout: {
          echo_ids: ["echo-cr-4"],
          total_cost: 4,
          total_energy_regen_bonus: 0.1,
          score: 23100,
        },
        team_dps: 23100,
        total_damage: 577500,
        er_deficit: 0,
      },
      dps_delta: 4600,
      dps_delta_pct: 24.86,
      winner: "OptionB",
    };

    const rotationSummary: RotationSummary = {
      rotation_name: "Jinhsi — Verdant Summit R1 + S2",
      duration_secs: 25,
      total_damage: 577500,
      team_dps: 23100,
      member_contributions: [],
      step_breakdown: [
        {
          label: "Incarnation Epiphany Base",
          resonator_id: "jinhsi",
          average_damage: 577500,
          crit_damage: 640000,
          non_crit_damage: 250000,
        },
      ],
      er_alerts: [],
      clearability: null,
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue(comparisonResult);
    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(rotationSummary);

    render(
      <WeaponComparatorPage
        catalog={seqCatalog}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    // Select S0 on Option A (default) and S2 on Option B
    expect(screen.getByLabelText("Séquence Option A")).toHaveValue("0");
    await user.selectOptions(screen.getByLabelText("Séquence Option B"), "2");

    // Sequence summary pill displays S1 & S2 notes live
    const seqSummaryB = await screen.findByTestId("sequence-summary-b");
    expect(seqSummaryB).toHaveTextContent("Option B · S2");
    expect(seqSummaryB).toHaveTextContent("S1: +40% Skill DMG");
    expect(seqSummaryB).toHaveTextContent("S2: +12% ATK");
    expect(screen.queryByTestId("sequence-summary-a")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));

    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });
    const req = mockCompare.mock.calls[0][0];
    expect(req.option_a_sequence).toBe(0);
    expect(req.option_b_sequence).toBe(2);
    expect(req.option_a.label).toBe("Ages of Harvest R1");
    expect(req.option_b.label).toBe("Verdant Summit R1 + S2");

    // Active sequence pill appears on Option B card
    const activeSeqB = await screen.findByTestId("active-sequence-b");
    expect(activeSeqB).toHaveTextContent("S2");
    expect(activeSeqB).toHaveTextContent("S1: +40% Skill DMG");
    expect(screen.queryByTestId("active-sequence-a")).not.toBeInTheDocument();

    // Evaluate winner breakdown -> forwards member_sequences: [2]
    await user.click(
      screen.getByRole("button", { name: "Détail complet de la rotation (Gagnant)" }),
    );
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });
    expect(mockEvaluate.mock.calls[0][0].member_sequences).toEqual([2]);
  });

  it("exposes secondary_sonata (3p+2p) and project_unmaxed_to_25 checkbox in CompareWeaponsRequest and filters weapons by resonator.weapon_type", async () => {
    const user = userEvent.setup();
    const extendedCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        ...SAMPLE_CATALOG.sonata_sets,
        {
          id: "midnight_veil",
          name: "Midnight Veil",
          two_piece_effect: "Havoc DMG +10%.",
          five_piece_effect: "Havoc Outro DMG.",
          element_bonus: "Havoc",
        },
        {
          id: "dream_of_the_lost",
          name: "Dream of the Lost",
          two_piece_effect: "Echo DMG +10%.",
          five_piece_effect: "3p Crit Rate +20%.",
          element_bonus: null,
        },
      ],
      resonators: [
        {
          ...SAMPLE_CATALOG.resonators[0],
          weapon_type: "Broadblade",
        },
      ],
      weapons: [
        ...SAMPLE_CATALOG.weapons,
        {
          id: "lethean_elegy",
          name: "Lethean Elegy",
          weapon_type: "Rectifier",
          rarity: 5,
          ranks: [
            {
              rank: 1,
              stats: {
                id: "lethean_elegy",
                name: "Lethean Elegy",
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
    };

    const mockCompare = vi
      .fn<(req: CompareWeaponsRequest) => Promise<WeaponComparisonResult>>()
      .mockResolvedValue({
        option_a: {
          label: "Ages of Harvest R1",
          weapon_id: "ages_of_harvest",
          best_loadout: {
            echo_ids: ["echo-cd-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 18500,
          },
          team_dps: 18500,
          total_damage: 462500,
          er_deficit: 0,
        },
        option_b: {
          label: "Verdant Summit R1",
          weapon_id: "verdant_summit",
          best_loadout: {
            echo_ids: ["echo-cr-4"],
            total_cost: 4,
            total_energy_regen_bonus: 0.2,
            score: 17000,
          },
          team_dps: 17000,
          total_damage: 425000,
          er_deficit: 0,
        },
        dps_delta: -1500,
        dps_delta_pct: -8.1,
        winner: "OptionA",
      });

    render(
      <WeaponComparatorPage
        catalog={extendedCatalog}
        echoes={SAMPLE_ECHOES}
        onCompareWeaponsAb={mockCompare}
      />,
    );

    // Weapon dropdowns filter strictly to Broadblades for Jinhsi (Rectifier excluded!)
    const weaponASelect = screen.getByLabelText("Arme A") as HTMLSelectElement;
    expect(Array.from(weaponASelect.options).map((o) => o.value)).toEqual([
      "ages_of_harvest",
      "verdant_summit",
    ]);

    // Select 3p Dream of the Lost + 2p Midnight Veil + project_unmaxed_to_25
    await user.selectOptions(
      screen.getByLabelText("Contrainte Sonata (optionnel)"),
      "Dream of the Lost",
    );
    await user.selectOptions(screen.getByLabelText("Pièces Sonata"), "3");
    const secondarySelect = await screen.findByLabelText("Set Sonata secondaire (2p)");
    await user.selectOptions(secondarySelect, "Midnight Veil");

    const projectCheckbox = screen.getByLabelText(/Projeter les Échos non maxés/i);
    expect(projectCheckbox).not.toBeChecked();
    await user.click(projectCheckbox);
    expect(projectCheckbox).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Comparer A/B & Vérifier ToA" }));

    await waitFor(() => {
      expect(mockCompare).toHaveBeenCalledTimes(1);
    });
    expect(mockCompare.mock.calls[0][0].constraints).toEqual(
      expect.objectContaining({
        required_sonata: ["Dream of the Lost", 3],
        secondary_sonata_set: "Midnight Veil",
        secondary_sonata_pieces: 2,
        project_unmaxed_to_25: true,
      }),
    );
  });
});
