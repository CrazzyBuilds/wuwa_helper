import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  AccountRoadmapReport,
  AccountRoadmapRequest,
  EchoFarmingPlanReport,
  SavedResonatorBuild,
  SavedTeam,
  StaticCatalogResponse,
} from "../../shared/ipc";
import { AccountRoadmapSection, formatAccountRoadmapMarkdown } from "./AccountRoadmapSection";
import { OptimizerHubPage } from "./OptimizerHubPage";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
  resonators: [],
  weapons: [],
  toa_floors: [],
};

const SAMPLE_SAVED_BUILDS: SavedResonatorBuild[] = [
  {
    id: "build-jinhsi",
    resonator_id: "jinhsi",
    level: 90,
    sequence_node: 0,
    weapon_id: "ages_of_harvest",
    weapon_rank: 1,
    weapon_level: 90,
    forte_levels: [6, 10, 10, 8, 1],
    forte_bonus_nodes_unlocked: 10,
    updated_at: "2026-12-09T12:00:00Z",
  },
  {
    id: "build-camellya",
    resonator_id: "camellya",
    level: 80,
    sequence_node: 0,
    weapon_id: "red_spring",
    weapon_rank: 1,
    weapon_level: 80,
    forte_levels: [8, 8, 8, 6, 1],
    forte_bonus_nodes_unlocked: 6,
    updated_at: "2026-12-09T12:00:00Z",
  },
];

const SAMPLE_SAVED_TEAMS: SavedTeam[] = [
  {
    id: "team-jinhsi",
    name: "Jinhsi · Zhezhi · Shorekeeper",
    member_ids: ["jinhsi", "zhezhi", "shorekeeper"],
    target_rotation_secs: 25,
    updated_at: "2026-12-09T12:00:00Z",
  },
  {
    id: "team-camellya",
    name: "Camellya · Sanhua · Verina",
    member_ids: ["camellya", "sanhua", "verina"],
    target_rotation_secs: 24,
    updated_at: "2026-12-09T12:00:00Z",
  },
];

const SAMPLE_REPORT: AccountRoadmapReport = {
  mode: "toa_multi_team",
  rotation_style: "standard",
  gear_sharing_policy: "toa_swap_between_teams",
  stopping_profile: "balanced",
  stopping_threshold_pct_per_1000_wp: 0.5,
  resource_inventory_mode: "detailed",
  target_ready_dps: 50_000,
  teams: [
    {
      team_key: "jinhsi-team",
      team_name: "Jinhsi · Zhezhi · Shorekeeper",
      member_ids: ["jinhsi", "zhezhi", "shorekeeper"],
      current_dps: 54_200,
      potential_dps: 61_000,
      target_ready_dps: 50_000,
      readiness_pct: 108.4,
      is_ready: true,
      sufficient_echo_slots: 13,
      total_echo_slots: 15,
      recommended_next_focus: "Équipe prête ✓ — basculer sur Équipe 2",
    },
    {
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      member_ids: ["camellya", "sanhua", "verina"],
      current_dps: 39_500,
      potential_dps: 56_000,
      target_ready_dps: 50_000,
      readiness_pct: 79.0,
      is_ready: false,
      sufficient_echo_slots: 7,
      total_echo_slots: 15,
      recommended_next_focus: "Priorité absolue : monter Red Spring 80→90 et tuner vos +0 Havoc",
    },
  ],
  actions: [
    {
      rank: 1,
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      resonator_id: "camellya",
      resonator_name: "Camellya",
      kind: "weapon_level",
      title: "Monter Red Spring 80→90",
      detail: "Gain garanti sur la base ATK et le Crit Rate sans RNG.",
      current_state: "Lv.80",
      target_state: "Lv.90",
      team_dps_gain: 3_120,
      team_dps_gain_pct: 7.9,
      gross_waveplates: 360,
      net_waveplates: 240,
      roi_pct_per_100_wp: 3.29,
      materials_missing: {
        shell_credits: 180_000,
        resonator_exp: 0,
        weapon_exp: 42,
        echo_exp: 0,
        premium_tuners: 0,
        forgery_gold: 6,
        forgery_weapon_type: "Sword",
        weekly_boss_mats: 0,
        tacet_field_runs: 0,
      },
      estimated_days: 1.0,
    },
    {
      rank: 2,
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      resonator_id: "camellya",
      resonator_name: "Camellya",
      kind: "echo_tune_stock",
      title: "Tuner Cost 3 Havoc +0 en stock (×4)",
      detail: "68% de chances combinées de battre le slot #2 actuel avant tout Tacet Field.",
      current_state: "RV 46.0%",
      target_state: "RV 68.0%",
      team_dps_gain: 2_150,
      team_dps_gain_pct: 5.44,
      gross_waveplates: 180,
      net_waveplates: 120,
      roi_pct_per_100_wp: 4.53,
      materials_missing: {
        shell_credits: 0,
        resonator_exp: 0,
        weapon_exp: 0,
        echo_exp: 35,
        premium_tuners: 120,
        forgery_gold: 0,
        forgery_weapon_type: null,
        weekly_boss_mats: 0,
        tacet_field_runs: 0,
      },
      estimated_days: 0.5,
    },
    {
      rank: 3,
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      resonator_id: "sanhua",
      resonator_name: "Sanhua",
      kind: "echo_refarm",
      title: "Re-farmer Cost 1 ATK% de Sanhua",
      detail: "Maillon faible 0 crit sur Moonlit Clouds.",
      current_state: "RV 32.0%",
      target_state: "RV 60.0%",
      team_dps_gain: 1_050,
      team_dps_gain_pct: 2.66,
      gross_waveplates: 480,
      net_waveplates: 480,
      roi_pct_per_100_wp: 0.55,
      materials_missing: {
        shell_credits: 0,
        resonator_exp: 0,
        weapon_exp: 0,
        echo_exp: 60,
        premium_tuners: 150,
        forgery_gold: 0,
        forgery_weapon_type: null,
        weekly_boss_mats: 0,
        tacet_field_runs: 8,
      },
      estimated_days: 2.0,
    },
  ],
  echo_diagnostics: [
    {
      team_key: "jinhsi-team",
      team_name: "Jinhsi · Zhezhi · Shorekeeper",
      resonator_id: "jinhsi",
      resonator_name: "Jinhsi",
      role: "Main DPS",
      slot_index: 0,
      echo_id: "echo-jue",
      echo_name: "Jue",
      cost: 4,
      sonata_set: "Celestial Light",
      roll_value_pct: 84.5,
      verdict: "sufficient_stop",
      reason: "Double Crit élevé — gain marginal < 0,50 % / 1000 WP, inutile de re-farmer.",
      marginal_team_dps_gain_pct_per_1000_wp: 0.22,
      matching_plus0_stock_count: 0,
      stock_upgrade_probability_pct: null,
    },
    {
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      resonator_id: "camellya",
      resonator_name: "Camellya",
      role: "Main DPS",
      slot_index: 1,
      echo_id: "echo-havoc-c3",
      echo_name: "Tambourinist",
      cost: 3,
      sonata_set: "Havoc Eclipse",
      roll_value_pct: 46.0,
      verdict: "tune_owned_stock",
      reason: "4 exemplaires +0 compatibles en inventaire (68% de probabilité combinée d'upgrade).",
      marginal_team_dps_gain_pct_per_1000_wp: 1.85,
      matching_plus0_stock_count: 4,
      stock_upgrade_probability_pct: 68.0,
    },
    {
      team_key: "camellya-team",
      team_name: "Camellya · Sanhua · Verina",
      resonator_id: "sanhua",
      resonator_name: "Sanhua",
      role: "Sub-DPS",
      slot_index: 3,
      echo_id: "echo-moonlit-c1",
      echo_name: "Whiff Whaff",
      cost: 1,
      sonata_set: "Moonlit Clouds",
      roll_value_pct: 32.0,
      verdict: "refarm_priority",
      reason: "Aucun crit et RV faible — ROI de re-farm élevé pour la team.",
      marginal_team_dps_gain_pct_per_1000_wp: 1.12,
      matching_plus0_stock_count: 0,
      stock_upgrade_probability_pct: null,
    },
  ],
  stopped_echo_count: 1,
  tune_stock_echo_count: 1,
  refarm_echo_count: 1,
  total_gross_waveplates: 1_020,
  total_net_waveplates: 840,
  total_estimated_days: 3.5,
  shopping_list: {
    shell_credits: 180_000,
    resonator_exp: 12,
    weapon_exp: 42,
    echo_exp: 95,
    premium_tuners: 270,
    forgery_gold: 6,
    forgery_weapon_type: "Sword",
    weekly_boss_mats: 3,
    tacet_field_runs: 8,
  },
  warnings: ["Stock de Crystal Solvents non consommé automatiquement."],
};

const SAMPLE_ECHO_FARMING_PLAN: EchoFarmingPlanReport = {
  selected_policy: "auto",
  strategy_overview: [
    {
      policy: "ultra_eco_plus5",
      label_fr: "Gros farm (+5)",
      cutoff_label: "+5",
      rule_fr: "+5 : garder uniquement si Crit (sinon recycler). +15 : garder si ≥1 Crit.",
      success_probability_pct: 5.1,
      expected_echoes_needed: 46.2,
      expected_net_echo_exp: 680_000,
      expected_net_premium_tubes: 136,
      expected_net_tuners: 510,
      expected_waveplates: 480,
      expected_farm_minutes: 95.0,
      is_recommended: false,
    },
    {
      policy: "eco_plus10",
      label_fr: "Économe (+10)",
      cutoff_label: "+10",
      rule_fr:
        "+10 : garder uniquement si ≥1 Crit (sinon recycler). +15 : continuer si Double Crit atteignable.",
      success_probability_pct: 9.4,
      expected_echoes_needed: 31.5,
      expected_net_echo_exp: 820_000,
      expected_net_premium_tubes: 164,
      expected_net_tuners: 620,
      expected_waveplates: 360,
      expected_farm_minutes: 62.0,
      is_recommended: true,
    },
    {
      policy: "balanced_plus15",
      label_fr: "Équilibré (+10/+15)",
      cutoff_label: "+15",
      rule_fr: "+10 : garder si Crit ou substat utile. +15 : couper si 0 Crit.",
      success_probability_pct: 12.6,
      expected_echoes_needed: 24.0,
      expected_net_echo_exp: 990_000,
      expected_net_premium_tubes: 198,
      expected_net_tuners: 790,
      expected_waveplates: 300,
      expected_farm_minutes: 48.0,
      is_recommended: false,
    },
    {
      policy: "fast_plus20",
      label_fr: "Rapide (+20)",
      cutoff_label: "+20",
      rule_fr: "Pousser jusqu'à +20/+25 : recycler uniquement à +20 si 0 Crit.",
      success_probability_pct: 15.1,
      expected_echoes_needed: 19.8,
      expected_net_echo_exp: 1_250_000,
      expected_net_premium_tubes: 250,
      expected_net_tuners: 1_040,
      expected_waveplates: 240,
      expected_farm_minutes: 39.0,
      is_recommended: false,
    },
    {
      policy: "rush_plus25",
      label_fr: "Rush (+25 direct)",
      cutoff_label: "+25",
      rule_fr: "Monter chaque pièce +0 directement jusqu'à +25 sans jamais couper avant la fin.",
      success_probability_pct: 15.8,
      expected_echoes_needed: 18.5,
      expected_net_echo_exp: 1_540_000,
      expected_net_premium_tubes: 308,
      expected_net_tuners: 1_310,
      expected_waveplates: 240,
      expected_farm_minutes: 36.0,
      is_recommended: false,
    },
  ],
  routine_groups: [
    {
      group_key: "tune_owned_stock",
      title_fr: "Stock +0 à tuner",
      subtitle_fr:
        "Échos +0 déjà dans votre sac : tunez-les en priorité avant toute dépense de WP.",
      waveplates_label: "0 WP",
      total_expected_plus0_echoes: 8.5,
      total_expected_waveplates: 0,
      total_expected_farm_minutes: 0,
      slots: [
        {
          resonator_id: "camellya",
          resonator_name: "Camellya",
          team_index: 2,
          slot_index: 2,
          cost: "Cost3",
          sonata_set: "Havoc Eclipse",
          target_main_stat: { ElementalDmg: "Havoc" },
          current_rv_pct: 46.0,
          verdict: "tune_owned_stock",
          farm_source: "tacet_field_or_gateways",
          farm_difficulty: "hard",
          upgrade_goal: "double_crit",
          recommended_policy: "balanced_plus15",
          tuning_rule_fr: "+10 : garder si Crit ou substat utile. +15 : couper si 0 Crit.",
          owned_plus0_count: 4,
          expected_echoes_needed: 8.5,
          expected_net_echo_exp: 310_000,
          expected_net_tuners: 260,
          expected_waveplates: 0,
          expected_farm_minutes: 0,
          marginal_team_dps_pct_per_1000_wp: 1.85,
        },
      ],
    },
    {
      group_key: "nightmare_nest",
      title_fr: "Nids Cauchemar (0 WP)",
      subtitle_fr: "Farm quotidien gratuit (36 drops / jour, 0 WP) : idéal pour cutoff +5 ou +10.",
      waveplates_label: "0 WP",
      total_expected_plus0_echoes: 12.0,
      total_expected_waveplates: 0,
      total_expected_farm_minutes: 18.0,
      slots: [
        {
          resonator_id: "phrolova",
          resonator_name: "Phrolova",
          team_index: 1,
          slot_index: 4,
          cost: "Cost1",
          sonata_set: "Dream of the Lost",
          target_main_stat: "AtkPct",
          current_rv_pct: 38.0,
          verdict: "refarm_priority",
          farm_source: "nightmare_nest",
          farm_difficulty: "very_easy",
          upgrade_goal: "double_crit",
          recommended_policy: "ultra_eco_plus5",
          tuning_rule_fr:
            "+5 : garder uniquement si Crit (sinon recycler). +15 : garder si ≥1 Crit.",
          owned_plus0_count: 0,
          expected_echoes_needed: 12.0,
          expected_net_echo_exp: 220_000,
          expected_net_tuners: 180,
          expected_waveplates: 0,
          expected_farm_minutes: 18.0,
          marginal_team_dps_pct_per_1000_wp: 1.42,
        },
      ],
    },
    {
      group_key: "tacet_field_gateways",
      title_fr: "Champs Tacets / Mille Portes (60 WP)",
      subtitle_fr:
        "Source payante en Waveplates : visez des cutoffs +10/+15 pour économiser les +0.",
      waveplates_label: "60 WP / run",
      total_expected_plus0_echoes: 11.0,
      total_expected_waveplates: 360,
      total_expected_farm_minutes: 24.0,
      slots: [
        {
          resonator_id: "sanhua",
          resonator_name: "Sanhua",
          team_index: 2,
          slot_index: 4,
          cost: "Cost1",
          sonata_set: "Moonlit Clouds",
          target_main_stat: "AtkPct",
          current_rv_pct: 32.0,
          verdict: "refarm_priority",
          farm_source: "tacet_field_or_gateways",
          farm_difficulty: "moderate",
          upgrade_goal: "double_crit",
          recommended_policy: "eco_plus10",
          tuning_rule_fr: "+10 : garder uniquement si ≥1 Crit (sinon recycler).",
          owned_plus0_count: 0,
          expected_echoes_needed: 11.0,
          expected_net_echo_exp: 290_000,
          expected_net_tuners: 180,
          expected_waveplates: 360,
          expected_farm_minutes: 24.0,
          marginal_team_dps_pct_per_1000_wp: 1.12,
        },
      ],
    },
  ],
  total_slots_to_farm: 3,
  total_expected_plus0_echoes: 31.5,
  total_expected_net_echo_exp: 820_000,
  total_expected_net_tuners: 620,
  total_expected_waveplates: 360,
  total_expected_farm_minutes: 42.0,
  stock_echo_exp_available: 615_000,
  stock_tuners_available: 496,
  stock_echo_exp_coverage_pct: 75.0,
  stock_tuners_coverage_pct: 80.0,
};

const SAMPLE_REPORT_WITH_FARMING_PLAN: AccountRoadmapReport = {
  ...SAMPLE_REPORT,
  echo_farming_plan: SAMPLE_ECHO_FARMING_PLAN,
};

describe("AccountRoadmapSection", () => {
  it("renders Team Readiness cards, Net Shopping List, ranked Actions, and Echo Diagnostics", async () => {
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(1);
    });

    // Warnings
    expect(await screen.findByTestId("roadmap-warnings")).toHaveTextContent(
      "Stock de Crystal Solvents non consommé automatiquement.",
    );

    // Vue 1 — Team Readiness cards
    const jinhsiCard = screen.getByTestId("roadmap-team-card-jinhsi-team");
    expect(within(jinhsiCard).getByTestId("roadmap-team-status-jinhsi-team")).toHaveTextContent(
      "Prête ✓",
    );
    expect(within(jinhsiCard).getByTestId("roadmap-team-echo-count-jinhsi-team")).toHaveTextContent(
      "Échos suffisants : 13 / 15",
    );
    expect(within(jinhsiCard).getByTestId("roadmap-team-focus-jinhsi-team")).toHaveTextContent(
      "Équipe prête ✓ — basculer sur Équipe 2",
    );

    const camellyaCard = screen.getByTestId("roadmap-team-card-camellya-team");
    expect(within(camellyaCard).getByTestId("roadmap-team-status-camellya-team")).toHaveTextContent(
      "À monter",
    );
    expect(
      within(camellyaCard).getByTestId("roadmap-team-echo-count-camellya-team"),
    ).toHaveTextContent("Échos suffisants : 7 / 15");

    // Vue 2 — Net Shopping List & Actions
    expect(screen.getByTestId("roadmap-inventory-mode-badge")).toHaveTextContent("Mode Détaillé");
    const shoppingList = screen.getByTestId("roadmap-shopping-list");
    expect(within(shoppingList).getByTestId("roadmap-total-net-wp")).toHaveTextContent("840 WP");
    expect(within(shoppingList).getByTestId("roadmap-total-net-wp")).toHaveTextContent(
      /brut 1[\s\u202f,]?020 WP/,
    );
    expect(within(shoppingList).getByTestId("roadmap-total-days")).toHaveTextContent("~3.5 jours");
    expect(shoppingList).toHaveTextContent(/180[\s\u202f,]?000/);
    expect(shoppingList).toHaveTextContent("Forgery (Or) · Sword");
    expect(shoppingList).toHaveTextContent("270");
    expect(shoppingList).toHaveTextContent("8");

    const action1 = screen.getByTestId("roadmap-action-1");
    expect(action1).toHaveTextContent("#1");
    expect(action1).toHaveTextContent("Arme");
    expect(action1).toHaveTextContent("Monter Red Spring 80→90");
    expect(action1).toHaveTextContent("Lv.80 → Lv.90");
    expect(action1).toHaveTextContent("+7.90% DPS équipe");
    expect(action1).toHaveTextContent("240 WP net");
    expect(action1).toHaveTextContent("brut 360 WP");
    expect(action1).toHaveTextContent("+3.29% / 100 WP");

    const action2 = screen.getByTestId("roadmap-action-2");
    expect(action2).toHaveTextContent("Tuner +0");
    expect(action2).toHaveTextContent("Tuner Cost 3 Havoc +0 en stock (×4)");

    const action3 = screen.getByTestId("roadmap-action-3");
    expect(action3).toHaveTextContent("Re-farm Écho");

    // Vue 3 — Echo Diagnostics
    expect(screen.getByTestId("roadmap-echo-verdict-jinhsi-0")).toHaveTextContent(
      "Suffisant ✓ — Stop ici",
    );
    expect(screen.getByTestId("roadmap-echo-verdict-camellya-1")).toHaveTextContent(
      "Tuner +0 (×4)",
    );
    expect(screen.getByTestId("roadmap-echo-verdict-sanhua-3")).toHaveTextContent("Re-farmer");
    const camellyaRow = screen.getByTestId("roadmap-echo-row-camellya-1");
    expect(camellyaRow).toHaveTextContent("46.0%");
    expect(camellyaRow).toHaveTextContent("×4");
    expect(camellyaRow).toHaveTextContent("68% proba");
  });

  it("sends exact expected IPC payloads when switching modes, focus team, stopping profile, policy, and rotation style", async () => {
    const user = userEvent.setup();
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    // Default initial call
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(1);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "toa_multi_team",
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "balanced",
      echo_upgrade_policy: "auto",
    });

    // Switch to Focus 1 Team (defaults to Meilleure team auto -> no focus_member_ids)
    await user.click(screen.getByTestId("roadmap-mode-focus_team"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(2);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "focus_team",
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "balanced",
      echo_upgrade_policy: "auto",
    });

    // Select a saved team in Focus 1 Team selector
    await user.selectOptions(screen.getByTestId("roadmap-focus-team-select"), "team-camellya");
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(3);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "focus_team",
      focus_member_ids: ["camellya", "sanhua", "verina"],
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "balanced",
      echo_upgrade_policy: "auto",
    });

    // Switch to Compte Global (focus_member_ids no longer sent)
    await user.click(screen.getByTestId("roadmap-mode-global_account"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(4);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "global_account",
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "balanced",
      echo_upgrade_policy: "auto",
    });

    // Switch stopping profile to Économe (resource_saver)
    await user.click(screen.getByTestId("roadmap-stopping-resource_saver"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(5);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "global_account",
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "resource_saver",
      echo_upgrade_policy: "auto",
    });

    // Switch stopping profile to Min-Max (min_max) + Quickswap + Strict
    await user.click(screen.getByTestId("roadmap-stopping-min_max"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(6);
    });
    await user.click(screen.getByTestId("roadmap-rotation-quickswap"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(7);
    });
    await user.click(screen.getByTestId("roadmap-policy-strict"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(8);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "global_account",
      rotation_style: "quickswap",
      gear_sharing_policy: "strict_no_share",
      stopping_profile: "min_max",
      echo_upgrade_policy: "auto",
    });

    // Switch back to ToA Multi-Teams
    await user.click(screen.getByTestId("roadmap-mode-toa_multi_team"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(9);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith({
      mode: "toa_multi_team",
      rotation_style: "quickswap",
      gear_sharing_policy: "strict_no_share",
      stopping_profile: "min_max",
      echo_upgrade_policy: "auto",
    });
  });

  it("filters Echo diagnostics by verdict (Suffisant ✓ (Stop) vs À re-farmer vs Tuner +0)", async () => {
    const user = userEvent.setup();
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    await screen.findByTestId("roadmap-echo-diagnostics-table");

    // All 3 rows visible initially
    expect(screen.getByTestId("roadmap-echo-row-jinhsi-0")).toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-camellya-1")).toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-sanhua-3")).toBeInTheDocument();

    // Filter to Suffisant ✓ (Stop)
    await user.click(screen.getByTestId("roadmap-filter-sufficient_stop"));
    expect(screen.getByTestId("roadmap-echo-row-jinhsi-0")).toBeInTheDocument();
    expect(screen.queryByTestId("roadmap-echo-row-camellya-1")).not.toBeInTheDocument();
    expect(screen.queryByTestId("roadmap-echo-row-sanhua-3")).not.toBeInTheDocument();

    // Filter to À re-farmer
    await user.click(screen.getByTestId("roadmap-filter-refarm_priority"));
    expect(screen.queryByTestId("roadmap-echo-row-jinhsi-0")).not.toBeInTheDocument();
    expect(screen.queryByTestId("roadmap-echo-row-camellya-1")).not.toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-sanhua-3")).toBeInTheDocument();

    // Filter to Tuner +0 en stock
    await user.click(screen.getByTestId("roadmap-filter-tune_owned_stock"));
    expect(screen.queryByTestId("roadmap-echo-row-jinhsi-0")).not.toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-camellya-1")).toBeInTheDocument();
    expect(screen.queryByTestId("roadmap-echo-row-sanhua-3")).not.toBeInTheDocument();

    // Reset to Tous
    await user.click(screen.getByTestId("roadmap-filter-all"));
    expect(screen.getByTestId("roadmap-echo-row-jinhsi-0")).toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-camellya-1")).toBeInTheDocument();
    expect(screen.getByTestId("roadmap-echo-row-sanhua-3")).toBeInTheDocument();
  });

  it("integrates into OptimizerHubPage as the 'Roadmap Compte' sub-tab while keeping 'echoes' default", async () => {
    const user = userEvent.setup();
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(SAMPLE_REPORT);

    render(
      <OptimizerHubPage
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        echoes={[]}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    // Default sub-tab stays "echoes"
    expect(screen.getByTestId("optimizer-subtab-echoes")).toHaveAttribute("aria-selected", "true");
    const roadmapTab = screen.getByTestId("optimizer-subtab-roadmap");
    expect(roadmapTab).toHaveTextContent("Roadmap & Farm");
    expect(roadmapTab).toHaveAttribute("aria-selected", "false");

    // Click Roadmap Compte tab
    await user.click(roadmapTab);
    expect(roadmapTab).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("account-roadmap-section")).toBeInTheDocument();
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(1);
    });
  });

  it("auto-switches to focus_team and runs generateAccountRoadmap for incoming requestedFocusMemberIds (even unsaved)", async () => {
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue({ ...SAMPLE_REPORT, mode: "focus_team" });

    const { rerender } = render(
      <OptimizerHubPage
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        echoes={[]}
        requestedSubTab="roadmap"
        requestedSubTabKey={1}
        requestedRoadmapFocusMemberIds={["phrolova", "cantarella", "shorekeeper"]}
        requestedRoadmapFocusTeamName="Phrolova Havoc Unsaved"
        requestedRoadmapFocusKey={1}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    expect(screen.getByTestId("optimizer-subtab-roadmap")).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("roadmap-mode-focus_team")).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    const focusSelect = screen.getByTestId("roadmap-focus-team-select") as HTMLSelectElement;
    expect(focusSelect.selectedOptions[0]?.textContent).toContain("Phrolova Havoc Unsaved");

    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledWith({
        mode: "focus_team",
        focus_member_ids: ["phrolova", "cantarella", "shorekeeper"],
        rotation_style: "standard",
        gear_sharing_policy: "toa_swap_between_teams",
        stopping_profile: "balanced",
        echo_upgrade_policy: "auto",
      });
    });

    // Updating requestedRoadmapFocusKey with a different unsaved team immediately re-generates
    rerender(
      <OptimizerHubPage
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        echoes={[]}
        requestedSubTab="roadmap"
        requestedSubTabKey={2}
        requestedRoadmapFocusMemberIds={["cartethyia", "ciaccona", "rover_aero"]}
        requestedRoadmapFocusTeamName="Cartethyia Aero Erosion"
        requestedRoadmapFocusKey={2}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    await waitFor(() => {
      expect(mockGenerate).toHaveBeenLastCalledWith({
        mode: "focus_team",
        focus_member_ids: ["cartethyia", "ciaccona", "rover_aero"],
        rotation_style: "standard",
        gear_sharing_policy: "toa_swap_between_teams",
        stopping_profile: "balanced",
        echo_upgrade_policy: "auto",
      });
    });
    expect(focusSelect.selectedOptions[0]?.textContent).toContain("Cartethyia Aero Erosion");
  });

  it("formats AccountRoadmapReport as structured French Markdown and copies it to clipboard on button click", async () => {
    const user = userEvent.setup();
    const markdown = formatAccountRoadmapMarkdown(SAMPLE_REPORT);

    // Header & metadata
    expect(markdown).toContain("# Roadmap Compte — Wuthering Waves");
    expect(markdown).toContain("ToA Multi-Teams");
    expect(markdown).toContain("Classique (Standard)");
    expect(markdown).toContain("< 0.50% DPS / 1000 WP");

    // Team Readiness table
    expect(markdown).toContain("| Team | DPS Actuel | Seuil | Statut | Prochain Focus |");
    expect(markdown).toContain("Jinhsi · Zhezhi · Shorekeeper");
    expect(markdown).toContain("Prête ✓");
    expect(markdown).toContain("Camellya · Sanhua · Verina");
    expect(markdown).toContain("À monter (79%)");

    // Net Shopping List
    expect(markdown).toContain("840 WP nettes");
    expect(markdown).toContain("brut 1,020 WP");
    expect(markdown).toContain("~3.5 jours");
    expect(markdown).toContain("Shell Credits");
    expect(markdown).toContain("Forgery (Or · Sword)");

    // Top Ranked Actions
    expect(markdown).toContain("[#1 · Arme]");
    expect(markdown).toContain("Monter Red Spring 80→90");
    expect(markdown).toContain("+7.90% DPS");
    expect(markdown).toContain("240 WP nettes");
    expect(markdown).toContain("+3.29% / 100 WP");

    // Echo Stopping Diagnostics
    expect(markdown).toContain("Suffisant ✓");
    expect(markdown).toContain("Tuner +0 (×4)");
    expect(markdown).toContain("Re-farmer");
    expect(markdown).toContain("Jue");
    expect(markdown).toContain("Tambourinist");
    expect(markdown).toContain("Whiff Whaff");

    // Warnings
    expect(markdown).toContain("Stock de Crystal Solvents non consommé automatiquement.");

    // Button interaction -> writes exact Markdown to navigator.clipboard
    const writeTextMock = vi.fn<(text: string) => Promise<void>>().mockResolvedValue();
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: writeTextMock },
      configurable: true,
    });

    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(SAMPLE_REPORT);
    const mockNotify = vi.fn();

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
        onNotify={mockNotify}
      />,
    );

    const copyBtn = await screen.findByTestId("roadmap-copy-markdown-btn");
    await waitFor(() => {
      expect(copyBtn).toBeEnabled();
    });

    await user.click(copyBtn);

    await waitFor(() => {
      expect(writeTextMock).toHaveBeenCalledWith(markdown);
    });
    expect(await screen.findByTestId("roadmap-copy-status")).toHaveTextContent(
      "Roadmap copiée en Markdown ✓",
    );
    expect(mockNotify).toHaveBeenCalledWith(
      expect.objectContaining({
        tone: "success",
        title: "Roadmap copiée (Markdown)",
      }),
    );
  });

  it("renders Echo Farming Plan KPIs, 5-strategy comparison table, grouped routines, and updates echo_upgrade_policy via select and table action", async () => {
    const user = userEvent.setup();
    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockImplementation(async (request) => ({
        ...SAMPLE_REPORT_WITH_FARMING_PLAN,
        echo_farming_plan: {
          ...SAMPLE_ECHO_FARMING_PLAN,
          selected_policy: request.echo_upgrade_policy ?? "auto",
        },
      }));

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    // Initial request sends echo_upgrade_policy: "auto"
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(1);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith(
      expect.objectContaining({ echo_upgrade_policy: "auto" }),
    );

    const farmSection = await screen.findByTestId("echo-farming-plan-section");

    // KPI strip with stock coverage
    expect(within(farmSection).getByTestId("echo-farm-kpi-slots")).toHaveTextContent("3");
    expect(within(farmSection).getByTestId("echo-farm-kpi-slots")).toHaveTextContent("~31.5");
    expect(within(farmSection).getByTestId("echo-farm-kpi-exp")).toHaveTextContent(
      /820[\s\u202f,]?000 EXP/,
    );
    expect(within(farmSection).getByTestId("echo-farm-kpi-exp")).toHaveTextContent(
      "75% couvert par stock",
    );
    expect(within(farmSection).getByTestId("echo-farm-kpi-tuners")).toHaveTextContent("620 Tuners");
    expect(within(farmSection).getByTestId("echo-farm-kpi-tuners")).toHaveTextContent(
      "80% couvert par stock",
    );
    expect(within(farmSection).getByTestId("echo-farm-kpi-wp-time")).toHaveTextContent("360 WP");
    expect(within(farmSection).getByTestId("echo-farm-kpi-wp-time")).toHaveTextContent("~42 min");

    // 5 strategy comparison rows (+5..+25) + Recommandé badge
    const table = within(farmSection).getByTestId("echo-strategy-comparison-table");
    expect(within(table).getByTestId("echo-strategy-row-ultra_eco_plus5")).toHaveTextContent("+5");
    expect(within(table).getByTestId("echo-strategy-row-eco_plus10")).toHaveTextContent("+10");
    expect(within(table).getByTestId("echo-strategy-recommended-eco_plus10")).toHaveTextContent(
      "Recommandé",
    );
    expect(within(table).getByTestId("echo-strategy-row-balanced_plus15")).toHaveTextContent("+15");
    expect(within(table).getByTestId("echo-strategy-row-fast_plus20")).toHaveTextContent("+20");
    expect(within(table).getByTestId("echo-strategy-row-rush_plus25")).toHaveTextContent("+25");

    // Grouped farm routines (tune_owned_stock, nightmare_nest, tacet_field_gateways)
    const groupsContainer = within(farmSection).getByTestId("echo-farm-routine-groups");
    const stockGroup = within(groupsContainer).getByTestId("echo-farm-group-tune_owned_stock");
    expect(stockGroup).toHaveTextContent("Stock +0 à tuner");
    expect(stockGroup).toHaveTextContent("0 WP");
    expect(within(stockGroup).getByTestId("echo-farm-slot-camellya-2")).toHaveTextContent(
      "Havoc Eclipse",
    );
    expect(within(stockGroup).getByTestId("echo-farm-slot-camellya-2")).toHaveTextContent(
      "Havoc DMG",
    );
    expect(within(stockGroup).getByTestId("echo-farm-difficulty-camellya-2")).toHaveTextContent(
      "Difficile",
    );
    expect(within(stockGroup).getByTestId("echo-farm-slot-camellya-2")).toHaveTextContent(
      "Stock +0 ×4",
    );
    expect(within(stockGroup).getByTestId("echo-farm-slot-camellya-2")).toHaveTextContent(
      "+10 : garder si Crit ou substat utile. +15 : couper si 0 Crit.",
    );

    const nestGroup = within(groupsContainer).getByTestId("echo-farm-group-nightmare_nest");
    expect(nestGroup).toHaveTextContent("Nids Cauchemar (0 WP)");
    expect(within(nestGroup).getByTestId("echo-farm-difficulty-phrolova-4")).toHaveTextContent(
      "Très facile",
    );
    expect(within(nestGroup).getByTestId("echo-farm-cutoff-phrolova-4")).toHaveTextContent(
      "Cutoff +5",
    );

    const tacetGroup = within(groupsContainer).getByTestId("echo-farm-group-tacet_field_gateways");
    expect(tacetGroup).toHaveTextContent("Champs Tacets / Mille Portes (60 WP)");
    expect(tacetGroup).toHaveTextContent("60 WP / run");
    expect(within(tacetGroup).getByTestId("echo-farm-difficulty-sanhua-4")).toHaveTextContent(
      "Modéré",
    );
    expect(within(tacetGroup).getByTestId("echo-farm-slot-sanhua-4")).toHaveTextContent(
      "+10 : garder uniquement si ≥1 Crit (sinon recycler).",
    );

    // Switch strategy via the <select>
    const policySelect = screen.getByTestId("roadmap-echo-upgrade-policy-select");
    await user.selectOptions(policySelect, "ultra_eco_plus5");
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(2);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith(
      expect.objectContaining({ echo_upgrade_policy: "ultra_eco_plus5" }),
    );
    expect(await screen.findByTestId("echo-strategy-active-ultra_eco_plus5")).toHaveTextContent(
      "Actif",
    );

    // Switch strategy by clicking a row action button in the 5-strategy comparison table
    await user.click(screen.getByTestId("echo-strategy-select-fast_plus20"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(3);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith(
      expect.objectContaining({ echo_upgrade_policy: "fast_plus20" }),
    );
    expect((policySelect as HTMLSelectElement).value).toBe("fast_plus20");
    expect(await screen.findByTestId("echo-strategy-active-fast_plus20")).toHaveTextContent(
      "Actif",
    );

    // Reset back to Auto
    await user.click(screen.getByTestId("echo-strategy-reset-auto-btn"));
    await waitFor(() => {
      expect(mockGenerate).toHaveBeenCalledTimes(4);
    });
    expect(mockGenerate).toHaveBeenLastCalledWith(
      expect.objectContaining({ echo_upgrade_policy: "auto" }),
    );
  });

  it("renders positive empty state when total_slots_to_farm is 0 and formats Echo Farming Plan in Markdown export", async () => {
    const emptyPlanReport: AccountRoadmapReport = {
      ...SAMPLE_REPORT,
      echo_farming_plan: {
        ...SAMPLE_ECHO_FARMING_PLAN,
        routine_groups: [],
        total_slots_to_farm: 0,
        total_expected_plus0_echoes: 0,
        total_expected_net_echo_exp: 0,
        total_expected_net_tuners: 0,
        total_expected_waveplates: 0,
        total_expected_farm_minutes: 0,
        stock_echo_exp_coverage_pct: 100,
        stock_tuners_coverage_pct: 100,
      },
    };

    const mockGenerate = vi
      .fn<(request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>>()
      .mockResolvedValue(emptyPlanReport);

    render(
      <AccountRoadmapSection
        catalog={SAMPLE_CATALOG}
        savedBuilds={SAMPLE_SAVED_BUILDS}
        savedTeams={SAMPLE_SAVED_TEAMS}
        onGenerateAccountRoadmap={mockGenerate}
      />,
    );

    expect(await screen.findByTestId("echo-farm-plan-empty")).toHaveTextContent(
      "Tous vos slots d'Échos sont déjà « Suffisant ✓ » selon votre seuil d'arrêt !",
    );

    // Markdown export includes Echo Farming Plan section with policy, stock coverage %, and routine groups
    const markdown = formatAccountRoadmapMarkdown(SAMPLE_REPORT_WITH_FARMING_PLAN);
    expect(markdown).toContain("## Plan de Farm & d'Upgrade d'Échos");
    expect(markdown).toContain("Auto (Stock + Source)");
    expect(markdown).toContain("75% couvert");
    expect(markdown).toContain("80% couvert");
    expect(markdown).toContain("### Stock +0 à tuner");
    expect(markdown).toContain("### Nids Cauchemar (0 WP)");
    expect(markdown).toContain("### Champs Tacets / Mille Portes (60 WP)");
    expect(markdown).toContain("Camellya (T2 · #2)");
    expect(markdown).toContain("Havoc DMG");
    expect(markdown).toContain("Cutoff **+15**");
    expect(markdown).toContain("+10 : garder si Crit ou substat utile. +15 : couper si 0 Crit.");
  });
});
