import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  AccountTeamRecommendationRequest,
  AccountTeamRecommendations,
  RecommendedTeamSummary,
  SavedResonatorBuild,
  StaticCatalogResponse,
  TeamEquipAssignment,
} from "../../shared/ipc";
import { AccountTeamRecommenderSection } from "./AccountTeamRecommenderSection";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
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
      id: "zhezhi",
      name: "Zhezhi",
      element: "Glacio",
      rarity: 5,
      base_stats_lvl90: {
        id: "zhezhi",
        name: "Zhezhi",
        element: "Glacio",
        level: 90,
        base_atk: 375,
        base_hp: 10200,
        base_def: 1100,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
    {
      id: "shorekeeper",
      name: "Shorekeeper",
      element: "Spectro",
      rarity: 5,
      base_stats_lvl90: {
        id: "shorekeeper",
        name: "Shorekeeper",
        element: "Spectro",
        level: 90,
        base_atk: 310,
        base_hp: 16712,
        base_def: 1150,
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
    {
      id: "sanhua",
      name: "Sanhua",
      element: "Glacio",
      rarity: 4,
      base_stats_lvl90: {
        id: "sanhua",
        name: "Sanhua",
        element: "Glacio",
        level: 90,
        base_atk: 275,
        base_hp: 9500,
        base_def: 980,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
    {
      id: "verina",
      name: "Verina",
      element: "Spectro",
      rarity: 5,
      base_stats_lvl90: {
        id: "verina",
        name: "Verina",
        element: "Spectro",
        level: 90,
        base_atk: 337.5,
        base_hp: 14237,
        base_def: 1100,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
    {
      id: "danjin",
      name: "Danjin",
      element: "Havoc",
      rarity: 4,
      base_stats_lvl90: {
        id: "danjin",
        name: "Danjin",
        element: "Havoc",
        level: 90,
        base_atk: 262.5,
        base_hp: 9400,
        base_def: 940,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {},
    },
  ],
  weapons: [],
  toa_floors: [],
};

const SAMPLE_BUILDS: SavedResonatorBuild[] = [
  {
    id: "build-jinhsi",
    resonator_id: "jinhsi",
    level: 90,
    sequence_node: 0,
    weapon_id: "ages_of_harvest",
    weapon_rank: 1,
    updated_at: "2026-12-09T12:00:00Z",
  },
  {
    id: "build-zhezhi",
    resonator_id: "zhezhi",
    level: 80,
    sequence_node: 0,
    weapon_id: "rime_draped_sprouts",
    weapon_rank: 1,
    updated_at: "2026-12-09T12:00:00Z",
  },
  {
    id: "build-shorekeeper",
    resonator_id: "shorekeeper",
    level: 90,
    sequence_node: 0,
    weapon_id: "stellar_symphony",
    weapon_rank: 1,
    updated_at: "2026-12-09T12:00:00Z",
  },
];

const TEAM_JINHSI: RecommendedTeamSummary = {
  team_key: "jinhsi|zhezhi|shorekeeper",
  suggested_name: "Jinhsi · Zhezhi · Shorekeeper",
  members: [
    {
      resonator_id: "jinhsi",
      resonator_name: "Jinhsi",
      element: "Spectro",
      role: "Main DPS",
      level: 90,
      sequence_node: 0,
      assigned_owned_weapon_id: "ow-1",
      assigned_weapon_id: "ages_of_harvest",
      assigned_weapon_name: "Ages of Harvest",
      assigned_weapon_level: 90,
      assigned_weapon_rank: 1,
      assigned_echo_ids: ["e1", "e2", "e3", "e4", "e5"],
      assigned_sonata_summary: "Celestial Light (5pc)",
      current_dps: 46_000,
      current_dps_share_pct: 74.2,
      potential_dps: 52_000,
      effective_er_pct: 124,
      required_er_pct: 120,
      er_deficit_pct: 0,
    },
    {
      resonator_id: "zhezhi",
      resonator_name: "Zhezhi",
      element: "Glacio",
      role: "Sub-DPS",
      level: 80,
      sequence_node: 0,
      assigned_owned_weapon_id: "ow-2",
      assigned_weapon_id: "rime_draped_sprouts",
      assigned_weapon_name: "Rime-Draped Sprouts",
      assigned_weapon_level: 80,
      assigned_weapon_rank: 1,
      assigned_echo_ids: ["e6", "e7", "e8", "e9", "e10"],
      assigned_sonata_summary: "Empyrean Anthem (5pc)",
      current_dps: 12_500,
      current_dps_share_pct: 20.2,
      potential_dps: 16_000,
      effective_er_pct: 128,
      required_er_pct: 135,
      er_deficit_pct: 7,
    },
    {
      resonator_id: "shorekeeper",
      resonator_name: "Shorekeeper",
      element: "Spectro",
      role: "Support",
      level: 90,
      sequence_node: 0,
      assigned_owned_weapon_id: "ow-3",
      assigned_weapon_id: "stellar_symphony",
      assigned_weapon_name: "Stellar Symphony",
      assigned_weapon_level: 90,
      assigned_weapon_rank: 1,
      assigned_echo_ids: ["e11", "e12", "e13", "e14", "e15"],
      assigned_sonata_summary: "Rejuvenating Glow (5pc)",
      current_dps: 3_500,
      current_dps_share_pct: 5.6,
      potential_dps: 4_000,
      effective_er_pct: 252,
      required_er_pct: 250,
      er_deficit_pct: 0,
    },
  ],
  rotation_style: "standard",
  effective_quickswap_active: false,
  rotation_secs: 24.5,
  current_dps: 62_000,
  potential_dps: 72_000,
  potential_upside_pct: 16.1,
  negative_status_damage: 0,
  synergy_reasons: [
    "Zhezhi Coordinated → 50 stacks Incandescence",
    "Zhezhi Outro +25% Skill Amp",
    "Shorekeeper +12.5% CR / +25% CD",
  ],
  er_warnings: ["Zhezhi manque 7% ER (128% / 135%)"],
  elements: ["Spectro", "Glacio"],
};

const TEAM_CAMELLYA: RecommendedTeamSummary = {
  team_key: "camellya|sanhua|verina",
  suggested_name: "Camellya · Sanhua · Verina",
  members: [
    {
      resonator_id: "camellya",
      resonator_name: "Camellya",
      element: "Havoc",
      role: "Main DPS",
      level: 90,
      sequence_node: 1,
      assigned_owned_weapon_id: "ow-4",
      assigned_weapon_id: "red_spring",
      assigned_weapon_name: "Red Spring",
      assigned_weapon_level: 90,
      assigned_weapon_rank: 1,
      assigned_echo_ids: ["e16", "e17", "e18", "e19", "e20"],
      assigned_sonata_summary: "Havoc Eclipse (5pc)",
      current_dps: 44_000,
      current_dps_share_pct: 78.6,
      potential_dps: 48_000,
      effective_er_pct: 122,
      required_er_pct: 120,
      er_deficit_pct: 0,
    },
    {
      resonator_id: "sanhua",
      resonator_name: "Sanhua",
      element: "Glacio",
      role: "Sub-DPS",
      level: 80,
      sequence_node: 6,
      assigned_owned_weapon_id: "ow-5",
      assigned_weapon_id: "emerald_of_genesis",
      assigned_weapon_name: "Emerald of Genesis",
      assigned_weapon_level: 90,
      assigned_weapon_rank: 1,
      assigned_echo_ids: ["e21", "e22", "e23", "e24", "e25"],
      assigned_sonata_summary: "Moonlit Clouds (5pc)",
      current_dps: 9_500,
      current_dps_share_pct: 17.0,
      potential_dps: 12_000,
      effective_er_pct: 138,
      required_er_pct: 130,
      er_deficit_pct: 0,
    },
    {
      resonator_id: "verina",
      resonator_name: "Verina",
      element: "Spectro",
      role: "Support",
      level: 80,
      sequence_node: 2,
      assigned_owned_weapon_id: "ow-6",
      assigned_weapon_id: "variation",
      assigned_weapon_name: "Variation",
      assigned_weapon_level: 90,
      assigned_weapon_rank: 5,
      assigned_echo_ids: ["e26", "e27", "e28", "e29", "e30"],
      assigned_sonata_summary: "Rejuvenating Glow (5pc)",
      current_dps: 2_500,
      current_dps_share_pct: 4.4,
      potential_dps: 3_000,
      effective_er_pct: 230,
      required_er_pct: 200,
      er_deficit_pct: 0,
    },
  ],
  rotation_style: "quickswap",
  effective_quickswap_active: true,
  rotation_secs: 21.8,
  current_dps: 56_000,
  potential_dps: 63_000,
  potential_upside_pct: 12.5,
  negative_status_damage: 0,
  synergy_reasons: ["Sanhua Outro +38% Basic Amp", "Verina +15% All-DMG Amp"],
  er_warnings: [],
  elements: ["Havoc", "Glacio", "Spectro"],
};

const SAMPLE_RECOMMENDATIONS: AccountTeamRecommendations = {
  rotation_style: "standard",
  gear_sharing_policy: "toa_swap_between_teams",
  sort_by: "current_dps",
  owned_resonator_count: 7,
  owned_weapon_count: 8,
  owned_echo_count: 42,
  evaluated_candidates: 35,
  best_team: TEAM_JINHSI,
  top_teams: [TEAM_JINHSI, TEAM_CAMELLYA],
  disjoint_teams: [TEAM_JINHSI, TEAM_CAMELLYA],
  disjoint_total_current_dps: 118_000,
  disjoint_total_potential_dps: 135_000,
  unused_owned_resonator_ids: ["danjin"],
  warnings: ["1 résonateur(s) sans arme possédée assignée (fallback appliqué)."],
};

describe("AccountTeamRecommenderSection", () => {
  it("renders Best Team, Top Teams, Disjoint Multi-Teams, counters, warnings, and unused resonators", async () => {
    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockResolvedValue(SAMPLE_RECOMMENDATIONS);

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
        onSaveRecommendedTeam={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(1);
    });

    // Counters & warnings
    const counters = await screen.findByTestId("recommender-counters");
    expect(counters).toHaveTextContent("7 persos · 8 armes · 42 Échos · 35 combinaisons évaluées");
    expect(screen.getByTestId("recommender-warnings")).toHaveTextContent(
      "1 résonateur(s) sans arme possédée assignée",
    );

    // Best team card
    const bestCard = screen.getByTestId("recommender-best-team");
    expect(bestCard).toHaveTextContent("Jinhsi · Zhezhi · Shorekeeper");
    expect(bestCard).toHaveTextContent("62,000 DPS");
    expect(bestCard).toHaveTextContent("72,000 DPS");
    expect(bestCard).toHaveTextContent("+16.1% marge");
    expect(bestCard).toHaveTextContent("24.5s · Standard");
    expect(bestCard).toHaveTextContent("Ages of Harvest · Lv.90 R1");
    expect(bestCard).toHaveTextContent("Celestial Light (5pc)");
    expect(bestCard).toHaveTextContent("74.2% DPS");
    expect(bestCard).toHaveTextContent("Zhezhi Coordinated → 50 stacks Incandescence");
    expect(bestCard).toHaveTextContent("Zhezhi manque 7% ER");

    // Top teams section
    const topSection = screen.getByTestId("recommender-top-teams");
    expect(within(topSection).getByTestId("recommender-top-team-1")).toHaveTextContent("#1");
    const top2 = within(topSection).getByTestId("recommender-top-team-2");
    expect(top2).toHaveTextContent("#2");
    expect(top2).toHaveTextContent("Camellya · Sanhua · Verina");
    expect(top2).toHaveTextContent("21.8s · Quickswap actif");
    expect(top2).toHaveTextContent("Red Spring · Lv.90 R1");

    // Disjoint multi-team section
    const disjointSection = screen.getByTestId("recommender-disjoint-section");
    expect(
      within(disjointSection).getByTestId("recommender-sharing-policy-badge"),
    ).toHaveTextContent("Persos disjoints · Armes/Échos swappables");
    expect(within(disjointSection).getByTestId("recommender-disjoint-totals")).toHaveTextContent(
      "118,000 DPS",
    );
    expect(within(disjointSection).getByTestId("recommender-disjoint-totals")).toHaveTextContent(
      "135,000 DPS",
    );
    expect(within(disjointSection).getByTestId("recommender-disjoint-team-1")).toHaveTextContent(
      "Équipe 1",
    );
    expect(within(disjointSection).getByTestId("recommender-disjoint-team-2")).toHaveTextContent(
      "Équipe 2",
    );

    // Unused owned resonators resolved from catalog
    const unusedBox = screen.getByTestId("recommender-unused-resonators");
    expect(unusedBox).toHaveTextContent("Résonateurs possédés disponibles (1)");
    expect(unusedBox).toHaveTextContent("Danjin · Havoc");
  });

  it("dispatches exact request payloads when toggling Quickswap, Strict policy, Potential DPS, max_disjoint_teams, and advanced filters", async () => {
    const user = userEvent.setup();
    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockImplementation(async (req) => ({
        ...SAMPLE_RECOMMENDATIONS,
        rotation_style: req.rotation_style ?? "standard",
        gear_sharing_policy: req.gear_sharing_policy ?? "toa_swap_between_teams",
        sort_by: req.sort_by ?? "current_dps",
      }));

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
      />,
    );

    // Initial auto-run with defaults
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(1);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith({
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      sort_by: "current_dps",
      top_n: 5,
      max_disjoint_teams: null,
      enemy_level: 100,
      enemy_resistance: 0.1,
      required_elements: [],
      excluded_elements: [],
    });

    // Toggle Quickswap
    await user.click(screen.getByTestId("recommender-rotation-quickswap"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(2);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith(
      expect.objectContaining({ rotation_style: "quickswap" }),
    );

    // Toggle Strict (Zéro partage / prêt WhiWa)
    await user.click(screen.getByTestId("recommender-policy-strict"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(3);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith(
      expect.objectContaining({
        rotation_style: "quickswap",
        gear_sharing_policy: "strict_no_share",
      }),
    );
    expect(screen.getByTestId("recommender-sharing-policy-badge")).toHaveTextContent(
      "Zéro partage persos + armes + Échos",
    );

    // Toggle DPS Potentiel (Lv.90 / Forte 10)
    await user.click(screen.getByTestId("recommender-sort-potential"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(4);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith(
      expect.objectContaining({
        rotation_style: "quickswap",
        gear_sharing_policy: "strict_no_share",
        sort_by: "potential_dps",
      }),
    );

    // Change max_disjoint_teams to 3
    await user.selectOptions(screen.getByTestId("recommender-max-disjoint-select"), "3");
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(5);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith(
      expect.objectContaining({
        max_disjoint_teams: 3,
      }),
    );

    // Open advanced filters, select Fusion required, Glacio excluded, and 40% enemy resistance
    await user.click(screen.getByText(/Filtres avancés/));
    await user.click(screen.getByTestId("recommender-req-elem-Fusion"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(6);
    });
    await user.click(screen.getByTestId("recommender-excl-elem-Glacio"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(7);
    });
    await user.selectOptions(screen.getByTestId("recommender-enemy-resistance"), "0.4");
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(8);
    });

    expect(mockRecommend).toHaveBeenLastCalledWith({
      rotation_style: "quickswap",
      gear_sharing_policy: "strict_no_share",
      sort_by: "potential_dps",
      top_n: 5,
      max_disjoint_teams: 3,
      enemy_level: 100,
      enemy_resistance: 0.4,
      required_elements: ["Fusion"],
      excluded_elements: ["Glacio"],
    });
  });

  it("invokes onSaveRecommendedTeam with the selected team members and rotation_secs", async () => {
    const user = userEvent.setup();
    const mockRecommend = vi.fn().mockResolvedValue(SAMPLE_RECOMMENDATIONS);
    const mockSaveTeam = vi
      .fn<(team: RecommendedTeamSummary) => Promise<void>>()
      .mockResolvedValue();

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
        onSaveRecommendedTeam={mockSaveTeam}
      />,
    );

    const saveBestBtn = await screen.findByTestId("save-best-team-btn");
    await user.click(saveBestBtn);

    await waitFor(() => {
      expect(mockSaveTeam).toHaveBeenCalledTimes(1);
    });
    const savedTeam = mockSaveTeam.mock.calls[0][0];
    expect(savedTeam.suggested_name).toBe("Jinhsi · Zhezhi · Shorekeeper");
    expect(savedTeam.members.map((m) => m.resonator_id)).toEqual([
      "jinhsi",
      "zhezhi",
      "shorekeeper",
    ]);
    expect(savedTeam.rotation_secs).toBe(24.5);

    // Also save a disjoint team (#2)
    await user.click(screen.getByTestId("save-disjoint-team-2"));
    await waitFor(() => {
      expect(mockSaveTeam).toHaveBeenCalledTimes(2);
    });
    const savedDisjoint = mockSaveTeam.mock.calls[1][0];
    expect(savedDisjoint.members.map((m) => m.resonator_id)).toEqual([
      "camellya",
      "sanhua",
      "verina",
    ]);
    expect(savedDisjoint.rotation_secs).toBe(21.8);
  });

  it("bridges 1-click Roadmap Focus and Equip Echoes on Best, Top 5, and Disjoint cards", async () => {
    const user = userEvent.setup();
    const teamWithEmptyMemberEchoes: RecommendedTeamSummary = {
      ...TEAM_CAMELLYA,
      members: TEAM_CAMELLYA.members.map((member, idx) =>
        idx === 1 ? { ...member, assigned_echo_ids: [] } : member,
      ),
    };
    const teamNoEchoes: RecommendedTeamSummary = {
      ...TEAM_JINHSI,
      team_key: "empty-echoes-team",
      suggested_name: "Équipe Sans Échos",
      members: TEAM_JINHSI.members.map((member) => ({ ...member, assigned_echo_ids: [] })),
    };

    const customRecommendations: AccountTeamRecommendations = {
      ...SAMPLE_RECOMMENDATIONS,
      best_team: TEAM_JINHSI,
      top_teams: [TEAM_JINHSI, teamNoEchoes],
      disjoint_teams: [TEAM_JINHSI, teamWithEmptyMemberEchoes],
    };

    const mockRecommend = vi.fn().mockResolvedValue(customRecommendations);
    const mockOpenRoadmap = vi.fn<(memberIds: string[], teamName: string) => void>();
    const mockEquipTeam = vi
      .fn<(assignments: TeamEquipAssignment[]) => Promise<number>>()
      .mockResolvedValue(15);
    const mockRefreshEchoes = vi.fn<() => Promise<void>>().mockResolvedValue();
    const mockNotify = vi.fn();

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
        onOpenTeamRoadmap={mockOpenRoadmap}
        onEquipTeamEchoLoadouts={mockEquipTeam}
        onRefreshEchoes={mockRefreshEchoes}
        onNotify={mockNotify}
      />,
    );

    // 1. Roadmap Focus on Best Team
    const roadmapBestBtn = await screen.findByTestId("roadmap-focus-best-team-btn");
    await user.click(roadmapBestBtn);
    expect(mockOpenRoadmap).toHaveBeenCalledWith(
      ["jinhsi", "zhezhi", "shorekeeper"],
      "Jinhsi · Zhezhi · Shorekeeper",
    );

    // 2. Roadmap Focus on Top #2 & Disjoint #2
    await user.click(screen.getByTestId("roadmap-focus-top-team-2"));
    expect(mockOpenRoadmap).toHaveBeenLastCalledWith(
      ["jinhsi", "zhezhi", "shorekeeper"],
      "Équipe Sans Échos",
    );

    await user.click(screen.getByTestId("roadmap-focus-disjoint-team-2"));
    expect(mockOpenRoadmap).toHaveBeenLastCalledWith(
      ["camellya", "sanhua", "verina"],
      "Camellya · Sanhua · Verina",
    );

    // 3. Equip button disabled when no member has assigned echoes
    expect(screen.getByTestId("equip-top-team-2")).toBeDisabled();

    // 4. Equip echoes on Best Team -> passes all 3 members with non-empty assigned_echo_ids
    await user.click(screen.getByTestId("equip-best-team-btn"));
    await waitFor(() => {
      expect(mockEquipTeam).toHaveBeenCalledWith([
        { resonator_id: "jinhsi", echo_ids: ["e1", "e2", "e3", "e4", "e5"] },
        { resonator_id: "zhezhi", echo_ids: ["e6", "e7", "e8", "e9", "e10"] },
        { resonator_id: "shorekeeper", echo_ids: ["e11", "e12", "e13", "e14", "e15"] },
      ]);
    });
    expect(mockRefreshEchoes).toHaveBeenCalledTimes(1);
    expect(mockNotify).toHaveBeenCalledWith(
      expect.objectContaining({
        tone: "success",
        title: "Échos de l'équipe équipés",
      }),
    );

    // 5. Equip echoes on Disjoint #2 -> omits member with empty assigned_echo_ids
    await user.click(screen.getByTestId("equip-disjoint-team-2"));
    await waitFor(() => {
      expect(mockEquipTeam).toHaveBeenLastCalledWith([
        { resonator_id: "camellya", echo_ids: ["e16", "e17", "e18", "e19", "e20"] },
        { resonator_id: "verina", echo_ids: ["e26", "e27", "e28", "e29", "e30"] },
      ]);
    });
  });

  it("shows incomplete-build amber callout on high potential upside (>= 50%) and switches sortBy to potential_dps in 1 click", async () => {
    const user = userEvent.setup();
    const highUpsideTeam: RecommendedTeamSummary = {
      ...TEAM_JINHSI,
      current_dps: 32_000,
      potential_dps: 72_000,
      potential_upside_pct: 125.0,
    };
    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockImplementation(async (req) => ({
        ...SAMPLE_RECOMMENDATIONS,
        sort_by: req.sort_by ?? "current_dps",
        best_team: highUpsideTeam,
        top_teams: [highUpsideTeam],
        warnings: [],
      }));

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
      />,
    );

    const bestCard = await screen.findByTestId("recommender-best-team");
    const callout = within(bestCard).getByTestId("best-team-incomplete-build-callout");
    expect(callout).toHaveTextContent("+125.0%");
    expect(callout).toHaveTextContent(/Forte Lv\.1/);

    const switchBtn = within(callout).getByTestId("switch-to-potential-dps-btn");
    expect(switchBtn).toHaveTextContent("Basculer sur DPS Potentiel");

    await user.click(switchBtn);

    await waitFor(() => {
      expect(mockRecommend).toHaveBeenLastCalledWith(
        expect.objectContaining({
          sort_by: "potential_dps",
        }),
      );
    });
    expect(screen.getByTestId("recommender-sort-potential")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(bestCard).getByTestId("potential-dps-active-pill")).toHaveTextContent(
      "DPS Potentiel actif ✓",
    );
  });

  it("shows incomplete-build amber callout when warnings mention Forte Lv.1 even if upside is below 50%", async () => {
    const user = userEvent.setup();
    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockImplementation(async (req) => ({
        ...SAMPLE_RECOMMENDATIONS,
        sort_by: req.sort_by ?? "current_dps",
        best_team: { ...TEAM_JINHSI, potential_upside_pct: 28.4 },
        warnings: [
          "2 résonateur(s) ont des aptitudes Forte Lv.1 — le DPS Actuel sous-estime votre équipe.",
        ],
      }));

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
      />,
    );

    const callout = await screen.findByTestId("best-team-incomplete-build-callout");
    expect(callout).toHaveTextContent("+28.4%");

    await user.click(within(callout).getByTestId("switch-to-potential-dps-btn"));
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenLastCalledWith(
        expect.objectContaining({
          sort_by: "potential_dps",
        }),
      );
    });
  });

  it("hides incomplete-build amber callout when upside < 50% and warnings have no Forte/incomplete-build alert", async () => {
    const mockRecommend = vi.fn().mockResolvedValue(SAMPLE_RECOMMENDATIONS);

    render(
      <AccountTeamRecommenderSection
        catalog={SAMPLE_CATALOG}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
      />,
    );

    await screen.findByTestId("recommender-best-team");
    expect(screen.queryByTestId("best-team-incomplete-build-callout")).not.toBeInTheDocument();
  });

  it("selects a ToA floor preset, dispatches toa_floor_id, and displays active_toa_floor_name badge", async () => {
    const user = userEvent.setup();
    const catalogWithToa: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      toa_floors: [
        {
          id: "toa_v1_hazard_f1",
          cycle_id: "cycle_v1",
          tower: "Hazard",
          floor: 1,
          boss_name: "Crownless",
          enemy_level: 100,
          total_hp: 2_150_000,
          three_star_time_limit_secs: 150,
          resistances: { Havoc: 0.4, Spectro: 0.1 },
        },
        {
          id: "toa_v1_hazard_f2",
          cycle_id: "cycle_v1",
          tower: "Hazard",
          floor: 2,
          boss_name: "Fallacy of No Return",
          enemy_level: 100,
          total_hp: 2_450_000,
          three_star_time_limit_secs: 150,
          resistances: { Spectro: 0.4, Havoc: 0.1 },
        },
      ],
    };

    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockImplementation(async (req) => ({
        ...SAMPLE_RECOMMENDATIONS,
        active_toa_floor_name: req.toa_floor_id === "toa_v1_hazard_f1" ? "Hazard F1" : null,
      }));

    render(
      <AccountTeamRecommenderSection
        catalog={catalogWithToa}
        builds={SAMPLE_BUILDS}
        onRecommendAccountTeams={mockRecommend}
      />,
    );

    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByTestId("recommender-active-toa-floor-badge")).not.toBeInTheDocument();

    const floorSelect = screen.getByTestId("recommender-toa-floor-select") as HTMLSelectElement;
    expect(floorSelect.options[0]?.textContent).toBe("Boss standard (Lv.100 · 10% RES)");
    expect(floorSelect.options[1]?.textContent).toContain("Hazard F1 — Crownless (Lv.100)");

    await user.selectOptions(floorSelect, "toa_v1_hazard_f1");

    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(2);
    });
    expect(mockRecommend).toHaveBeenLastCalledWith(
      expect.objectContaining({
        toa_floor_id: "toa_v1_hazard_f1",
      }),
    );

    expect(await screen.findByTestId("recommender-active-toa-floor-badge")).toHaveTextContent(
      "Étage ToA simulé : Hazard F1",
    );

    // Resetting back to standard boss omits toa_floor_id and removes the badge
    await user.selectOptions(floorSelect, "");
    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(3);
    });
    expect(mockRecommend.mock.calls[2][0].toa_floor_id).toBeUndefined();
    expect(screen.queryByTestId("recommender-active-toa-floor-badge")).not.toBeInTheDocument();
  });
});
