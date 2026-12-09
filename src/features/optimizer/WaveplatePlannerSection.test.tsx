import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  Echo,
  SavedResonatorBuild,
  StaticCatalogResponse,
  WaveplatePriorityReport,
  WaveplatePriorityRequest,
} from "../../shared/ipc";
import { OptimizerHubPage } from "./OptimizerHubPage";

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
      skill_multipliers: { resonance_skill: 12.0 },
    },
    {
      id: "suisui",
      name: "Suisui",
      element: "Glacio",
      rarity: 5,
      weapon_type: "Rectifier",
      base_stats_lvl90: {
        id: "suisui",
        name: "Suisui",
        element: "Glacio",
        level: 90,
        base_atk: 430,
        base_hp: 10200,
        base_def: 1120,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: { resonance_liberation: 10.5 },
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
      id: "lustrous_razor",
      name: "Lustrous Razor",
      weapon_type: "Broadblade",
      rarity: 5,
      ranks: [
        {
          rank: 1,
          stats: {
            id: "lustrous_razor",
            name: "Lustrous Razor",
            base_atk: 587.5,
            atk_pct: 0.364,
            crit_rate: 0,
            crit_dmg: 0,
            energy_regen: 0.128,
            dmg_bonus: 0.07,
          },
        },
      ],
    },
    {
      id: "firstlights_herald",
      name: "Firstlight's Herald",
      weapon_type: "Rectifier",
      rarity: 5,
      ranks: [
        {
          rank: 1,
          stats: {
            id: "firstlights_herald",
            name: "Firstlight's Herald",
            base_atk: 500,
            atk_pct: 0.12,
            crit_rate: 0.36,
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

const SAMPLE_SAVED_BUILDS: SavedResonatorBuild[] = [
  {
    id: "build-jinhsi",
    resonator_id: "jinhsi",
    level: 80,
    sequence_node: 0,
    weapon_id: "ages_of_harvest",
    weapon_rank: 2,
    weapon_level: 80,
    forte_levels: [6, 8, 8, 6, 1],
    forte_bonus_nodes_unlocked: 6,
    updated_at: "2026-12-09T12:00:00Z",
  },
];

const SAMPLE_ECHOES: Echo[] = [
  {
    id: "e1",
    name: "Jue",
    cost: "Cost4",
    sonata_set: "Celestial Light",
    main_stat_kind: "CritRate",
    main_stat_value: 0.22,
    substats: [{ kind: "CritDmg", value: 0.186 }],
    locked_by_resonator: "jinhsi",
  },
  {
    id: "e2",
    name: "Lightcrusher",
    cost: "Cost3",
    sonata_set: "Celestial Light",
    main_stat_kind: { ElementalDmg: "Spectro" },
    main_stat_value: 0.3,
    substats: [{ kind: "CritRate", value: 0.087 }],
    locked_by_resonator: "jinhsi",
  },
];

const SAMPLE_REPORT: WaveplatePriorityReport = {
  resonator_name: "Jinhsi",
  baseline_dps: 32_450,
  top_pick_summary:
    "Monter l'Arme Lv.80 → Lv.90 (+6.80% DPS pour 240 WP · +2.83% / 100 WP) en priorité absolue.",
  recommendations: [
    {
      id: "weapon_80_90",
      category: "WeaponLevel",
      title: "Monter l'Arme Lv.80 → Lv.90",
      from_label: "Lv.80",
      to_label: "Lv.90",
      baseline_dps: 32_450,
      upgraded_dps: 34_657,
      dps_gain_pct: 6.8,
      estimated_waveplates: 240,
      estimated_days: 1.0,
      dps_gain_per_100_wp: 2.83,
      priority_tier: "S",
      rationale: "Gain garanti en ATK de base et substat d'arme sans RNG.",
    },
    {
      id: "forte_circuit_8_10",
      category: "ForteSkill",
      title: "Forte Circuit Lv.8 → Lv.10",
      from_label: "Lv.8",
      to_label: "Lv.10",
      baseline_dps: 32_450,
      upgraded_dps: 35_046,
      dps_gain_pct: 8.0,
      estimated_waveplates: 480,
      estimated_days: 2.0,
      dps_gain_per_100_wp: 1.67,
      priority_tier: "A",
      rationale: "Multiplicateur direct sur Illuminous Epiphany.",
    },
    {
      id: "echo_refarm_slot2",
      category: "EchoRefarm",
      title: "Re-farm Écho Slot #2 (Lightcrusher)",
      from_label: "RV 1.20",
      to_label: "RV 2.40",
      baseline_dps: 32_450,
      upgraded_dps: 33_910,
      dps_gain_pct: 4.5,
      estimated_waveplates: 720,
      estimated_days: 3.0,
      dps_gain_per_100_wp: 0.63,
      priority_tier: "B",
      rationale: "Meilleur potentiel après avoir verrouillé les upgrades garantis.",
    },
  ],
};

describe("WaveplatePlannerSection inside OptimizerHubPage", () => {
  it("switches to Priorité Waveplates, displays saved build summary, runs planner, and renders ranked S/A/B cards", async () => {
    const user = userEvent.setup();
    const mockEvaluate = vi
      .fn<(request: WaveplatePriorityRequest) => Promise<WaveplatePriorityReport>>()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <OptimizerHubPage
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        echoes={SAMPLE_ECHOES}
        onEvaluateWaveplatePriority={mockEvaluate}
      />,
    );

    const wpSubTab = screen.getByTestId("optimizer-subtab-waveplates");
    expect(wpSubTab).toHaveTextContent("Priorité Waveplates");
    await user.click(wpSubTab);
    expect(wpSubTab).toHaveAttribute("aria-selected", "true");

    // Saved build summary pill strip matches Jinhsi's saved build & locked echoes
    const summary = screen.getByTestId("waveplate-build-summary");
    expect(summary).toHaveTextContent("Lv.80");
    expect(summary).toHaveTextContent("Arme Lv.80 (Ages of Harvest)");
    expect(summary).toHaveTextContent("Forte 6/8/8/6/1");
    expect(summary).toHaveTextContent("6/10 nœuds");
    expect(summary).toHaveTextContent("2 Échos équipés");

    // Weapon & rank default to saved build's weapon and rank
    expect(screen.getByLabelText(/^Arme/i)).toHaveValue("ages_of_harvest");
    expect(screen.getByLabelText(/^Rang Arme/i)).toHaveValue("2");

    await user.click(screen.getByTestId("run-waveplate-plan-btn"));

    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledWith({
        resonator_id: "jinhsi",
        weapon_id: "ages_of_harvest",
        weapon_rank: 2,
      });
    });

    const topPick = await screen.findByTestId("waveplate-top-pick");
    expect(topPick).toHaveTextContent(SAMPLE_REPORT.top_pick_summary);
    expect(screen.getByTestId("waveplate-baseline-dps")).toHaveTextContent(/32[\s\u202f,]?450 DPS/);

    expect(screen.getByTestId("waveplate-tier-weapon_80_90")).toHaveTextContent("Tier S");
    expect(screen.getByTestId("waveplate-tier-forte_circuit_8_10")).toHaveTextContent("Tier A");
    expect(screen.getByTestId("waveplate-tier-echo_refarm_slot2")).toHaveTextContent("Tier B");

    const recList = screen.getByTestId("waveplate-recommendations-list");
    expect(recList).toHaveTextContent("Lv.80 → Lv.90");
    expect(recList).toHaveTextContent("+6.80% DPS");
    expect(recList).toHaveTextContent("240 WP · ~1.0 j");
    expect(recList).toHaveTextContent("+2.83% / 100 WP");
    expect(recList).toHaveTextContent("Gain garanti en ATK de base et substat d'arme sans RNG.");
  });

  it("shows a helpful note when no saved build exists for a 3.x resonator and filters weapons by weapon_type", async () => {
    const user = userEvent.setup();
    const mockEvaluate = vi
      .fn<(request: WaveplatePriorityRequest) => Promise<WaveplatePriorityReport>>()
      .mockResolvedValue({
        resonator_name: "Suisui",
        baseline_dps: 29_800,
        top_pick_summary: "Monter Suisui Lv.80 → Lv.90 en priorité.",
        recommendations: [],
      });

    render(
      <OptimizerHubPage
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        echoes={SAMPLE_ECHOES}
        initialSubTab="waveplates"
        onEvaluateWaveplatePriority={mockEvaluate}
      />,
    );

    await user.selectOptions(screen.getByLabelText("Résonateur"), "suisui");

    expect(screen.getByTestId("waveplate-no-build-note")).toHaveTextContent(
      /Aucun build sauvegardé pour Suisui/,
    );
    // Rectifier resonator filters weapons to Rectifier only (Firstlight's Herald)
    const weaponSelect = screen.getByLabelText(/^Arme/i);
    expect(weaponSelect).toHaveValue("firstlights_herald");
    expect(weaponSelect).not.toHaveTextContent("Ages of Harvest");

    await user.selectOptions(screen.getByLabelText(/^Rang Arme/i), "3");
    await user.click(screen.getByTestId("run-waveplate-plan-btn"));

    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledWith({
        resonator_id: "suisui",
        weapon_id: "firstlights_herald",
        weapon_rank: 3,
      });
    });
  });
});
