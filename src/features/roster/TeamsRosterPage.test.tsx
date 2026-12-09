import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  AccountTeamRecommendationRequest,
  AccountTeamRecommendations,
  Echo,
  OptimizeTeamEchoesRequest,
  RotationSummary,
  SavedResonatorBuild,
  SavedStageBuffPreset,
  SavedTeam,
  StaticCatalogResponse,
  TeamEchoAllocationResult,
  TeamEquipAssignment,
  TeamRotationInput,
  ToaFloorDefinition,
  ToaVigorPlan,
  ToaVigorPlanResponse,
} from "../../shared/ipc";
import type { TelemetryTeamPreset } from "../../shared/wuwaHelpers";
import { TeamsRosterPage } from "./TeamsRosterPage";

const SAMPLE_CATALOG: StaticCatalogResponse = {
  schema_version: "v1",
  sonata_sets: [],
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
        base_atk: 438,
        base_hp: 10500,
        base_def: 1180,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {
        resonance_skill_overture: 4.5,
        resonance_liberation_finale: 12.2,
      },
    },
    {
      id: "cantarella",
      name: "Cantarella",
      element: "Havoc",
      rarity: 5,
      base_stats_lvl90: {
        id: "cantarella",
        name: "Cantarella",
        element: "Havoc",
        level: 90,
        base_atk: 390,
        base_hp: 11200,
        base_def: 1200,
        base_crit_rate: 0.05,
        base_crit_dmg: 1.5,
        base_energy_regen: 1.0,
      },
      skill_multipliers: {
        resonance_skill_mirage: 3.1,
      },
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
      skill_multipliers: {
        intro_discernment: 2.0,
      },
    },
  ],
  weapons: [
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
            atk_pct: 0.12,
            crit_rate: 0.243,
            crit_dmg: 0,
            energy_regen: 0,
            dmg_bonus: 0.2,
          },
        },
        {
          rank: 3,
          stats: {
            id: "lethean_elegy",
            name: "Lethean Elegy",
            base_atk: 587.5,
            atk_pct: 0.18,
            crit_rate: 0.243,
            crit_dmg: 0,
            energy_regen: 0,
            dmg_bonus: 0.3,
          },
        },
      ],
    },
    {
      id: "stellar_symphony",
      name: "Stellar Symphony",
      weapon_type: "Rectifier",
      rarity: 5,
      ranks: [
        {
          rank: 1,
          stats: {
            id: "stellar_symphony",
            name: "Stellar Symphony",
            base_atk: 412.5,
            atk_pct: 0,
            crit_rate: 0,
            crit_dmg: 0,
            energy_regen: 0.77,
            dmg_bonus: 0,
          },
        },
      ],
    },
  ],
  toa_floors: [
    {
      id: "hazard-4",
      cycle_id: "2026-11",
      tower: "Hazard Tower",
      floor: 4,
      boss_name: "Fallacy of No Return",
      enemy_level: 100,
      total_hp: 3000000,
      three_star_time_limit_secs: 120,
      resistances: { Havoc: 0.1, Spectro: 0.4 },
      stage_buff_note: "ATK +15%, Havoc DMG +20%, Skill DMG +25%, DEF Ignore +10%.",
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
        skill_dmg_bonus: 0.25,
        liberation_dmg_bonus: 0,
        amplification_bonus: 0.1,
        def_ignore: 0.1,
        res_shred: 0.05,
      },
    },
    {
      id: "echoing-4",
      cycle_id: "2026-11",
      tower: "Echoing Tower",
      floor: 4,
      boss_name: "Mourning Aix",
      enemy_level: 100,
      total_hp: 2400000,
      three_star_time_limit_secs: 120,
      resistances: { Havoc: 0.1 },
      stage_buff_note: null,
      stage_buffs: {
        atk_pct: 0.3,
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
        res_shred: 0.15,
      },
    },
  ],
};

const SAMPLE_ECHOES: Echo[] = [
  {
    id: "echo-phro-1",
    name: "Nightmare Hecate",
    cost: "Cost4",
    sonata_set: "Midnight Veil",
    main_stat_kind: "CritRate",
    main_stat_value: 0.22,
    substats: [{ kind: "CritDmg", value: 0.18 }],
    locked_by_resonator: "Phrolova", // OCR-style capitalized display name!
  },
  {
    id: "echo-phro-2",
    name: "Havoc Dreadmane",
    cost: "Cost3",
    sonata_set: "Midnight Veil",
    main_stat_kind: { ElementalDmg: "Havoc" },
    main_stat_value: 0.3,
    substats: [{ kind: "EnergyRegen", value: 0.1 }],
    locked_by_resonator: "phrolova", // ID-style lowercase!
  },
  {
    id: "echo-sk-1",
    name: "Fallacy of No Return",
    cost: "Cost4",
    sonata_set: "Rejuvenating Glow",
    main_stat_kind: "HealingBonus",
    main_stat_value: 0.264,
    substats: [{ kind: "EnergyRegen", value: 0.12 }],
    locked_by_resonator: "Shorekeeper",
  },
];

describe("TeamsRosterPage", () => {
  it("saves and deletes a Resonator build and counts locked echoes matching ID or name case-insensitively", async () => {
    const user = userEvent.setup();
    let storedBuilds: SavedResonatorBuild[] = [];

    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockImplementation(async () => [...storedBuilds]);
    const mockUpsertBuild = vi
      .fn<(build: SavedResonatorBuild) => Promise<void>>()
      .mockImplementation(async (build) => {
        storedBuilds = [...storedBuilds.filter((item) => item.id !== build.id), build];
      });
    const mockDeleteBuild = vi
      .fn<(id: string) => Promise<boolean>>()
      .mockImplementation(async (id) => {
        storedBuilds = storedBuilds.filter((item) => item.id !== id);
        return true;
      });
    const mockListTeams = vi.fn<() => Promise<SavedTeam[]>>().mockResolvedValue([]);
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        onListResonatorBuilds={mockListBuilds}
        onUpsertResonatorBuild={mockUpsertBuild}
        onDeleteResonatorBuild={mockDeleteBuild}
        onListTeams={mockListTeams}
        onListEchoes={mockListEchoes}
      />,
    );

    await user.selectOptions(screen.getByLabelText("Résonateur"), "phrolova");
    const levelInput = screen.getByLabelText("Niveau (1–90)");
    await user.clear(levelInput);
    await user.type(levelInput, "90");
    await user.selectOptions(screen.getByLabelText("Séquence (S0–S6)"), "2");
    await user.selectOptions(screen.getByLabelText("Arme"), "lethean_elegy");
    await user.selectOptions(screen.getByLabelText("Rang d'arme (R1–R5)"), "3");
    const weaponLevelInput = screen.getByLabelText("Niv. arme");
    expect(weaponLevelInput).toHaveValue(90);
    await user.clear(weaponLevelInput);
    await user.type(weaponLevelInput, "80");

    await user.click(screen.getByRole("button", { name: "Enregistrer le build" }));

    await waitFor(() => {
      expect(mockUpsertBuild).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "build-phrolova",
          resonator_id: "phrolova",
          level: 90,
          sequence_node: 2,
          weapon_id: "lethean_elegy",
          weapon_rank: 3,
          weapon_level: 80,
        }),
      );
    });

    const card = await screen.findByTestId("build-card-phrolova");
    expect(card).toHaveTextContent("Phrolova");
    expect(card).toHaveTextContent("Havoc");
    expect(card).toHaveTextContent("Lv.90 · S2");
    expect(card).toHaveTextContent("Lethean Elegy · Lv.80 R3");
    // Both "Phrolova" and "phrolova" locked echoes matched!
    expect(screen.getByTestId("build-echo-count-phrolova")).toHaveTextContent("2 / 5 Écho(s)");

    // Clicking Modifier populates Niv. arme from the saved build
    await user.clear(weaponLevelInput);
    await user.type(weaponLevelInput, "70");
    await user.click(within(card).getByRole("button", { name: "Modifier" }));
    expect(screen.getByLabelText("Niv. arme")).toHaveValue(80);

    // Delete build requires inline 2-step confirmation (cancel first, then confirm)
    await user.click(within(card).getByRole("button", { name: "Supprimer le build Phrolova" }));
    expect(mockDeleteBuild).not.toHaveBeenCalled();
    await user.click(
      within(card).getByRole("button", { name: "Annuler la suppression du build Phrolova" }),
    );
    expect(mockDeleteBuild).not.toHaveBeenCalled();

    await user.click(within(card).getByRole("button", { name: "Supprimer le build Phrolova" }));
    await user.click(
      within(card).getByRole("button", { name: "Confirmer la suppression du build Phrolova" }),
    );

    await waitFor(() => {
      expect(mockDeleteBuild).toHaveBeenCalledWith("build-phrolova");
    });
    expect(screen.queryByTestId("build-card-phrolova")).not.toBeInTheDocument();
  });

  it("saves a 3-member team, pre-fills editable stage buffs, simulates 3-member DPS with ER alerts, and sends preset to Telemetry", async () => {
    const user = userEvent.setup();
    let storedTeams: SavedTeam[] = [];

    const initialBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 1,
        weapon_id: "lethean_elegy",
        weapon_rank: 1,
        updated_at: "2026-11-29T10:00:00Z",
      },
      {
        id: "build-shorekeeper",
        resonator_id: "shorekeeper",
        level: 90,
        sequence_node: 0,
        weapon_id: "stellar_symphony",
        weapon_rank: 1,
        updated_at: "2026-11-29T10:00:00Z",
      },
    ];

    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockResolvedValue(initialBuilds);
    const mockListTeams = vi
      .fn<() => Promise<SavedTeam[]>>()
      .mockImplementation(async () => [...storedTeams]);
    const mockUpsertTeam = vi
      .fn<(team: SavedTeam) => Promise<void>>()
      .mockImplementation(async (team) => {
        storedTeams = [...storedTeams.filter((t) => t.id !== team.id), team];
      });
    const mockDeleteTeam = vi
      .fn<(id: string) => Promise<boolean>>()
      .mockImplementation(async (id) => {
        storedTeams = storedTeams.filter((t) => t.id !== id);
        return true;
      });
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);

    const mockSummary: RotationSummary = {
      rotation_name: "Phrolova Hypercarry",
      duration_secs: 25,
      total_damage: 1125000,
      team_dps: 45000,
      member_contributions: [
        {
          resonator_id: "phrolova",
          total_damage: 787500,
          dps: 31500,
          share_pct: 70.0,
          energy_regen: 1.1,
          min_energy_regen: 1.2,
        },
        {
          resonator_id: "cantarella",
          total_damage: 270000,
          dps: 10800,
          share_pct: 24.0,
          energy_regen: 1.4,
          min_energy_regen: 1.35,
        },
        {
          resonator_id: "shorekeeper",
          total_damage: 67500,
          dps: 2700,
          share_pct: 6.0,
          energy_regen: 1.89,
          min_energy_regen: 1.5,
        },
      ],
      step_breakdown: [],
      er_alerts: [
        {
          resonator_id: "phrolova",
          current_er: 1.1,
          required_er: 1.2,
          deficit: 0.1,
        },
      ],
      clearability: {
        required_dps: 25000,
        theoretical_dps: 45000,
        margin_pct: 80.0,
        is_clearable: true,
      },
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(mockSummary);
    const mockSendToTelemetry = vi.fn<(preset: TelemetryTeamPreset) => void>();

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={SAMPLE_CATALOG}
        onListResonatorBuilds={mockListBuilds}
        onListTeams={mockListTeams}
        onUpsertTeam={mockUpsertTeam}
        onDeleteTeam={mockDeleteTeam}
        onListEchoes={mockListEchoes}
        onEvaluateTeamRotation={mockEvaluate}
        onSendTeamToTelemetry={mockSendToTelemetry}
      />,
    );

    // Stage buffs pre-filled from Hazard Tower F4 with distinct Basic/Heavy/Skill/Liberation fields
    expect(screen.getByLabelText("ATK %")).toHaveValue(15);
    expect(screen.getByLabelText("Elemental DMG %")).toHaveValue(20);
    expect(screen.getByLabelText("Basic DMG %")).toHaveValue(0);
    expect(screen.getByLabelText("Heavy DMG %")).toHaveValue(0);
    expect(screen.getByLabelText("Skill DMG %")).toHaveValue(25);
    expect(screen.getByLabelText("Liberation DMG %")).toHaveValue(0);
    expect(screen.getByLabelText("Amplification %")).toHaveValue(10);
    expect(screen.getByLabelText("DEF Ignore %")).toHaveValue(10);
    expect(screen.getByLabelText("RES Shred %")).toHaveValue(5);
    expect(screen.getByTestId("roster-stage-buff-note")).toHaveTextContent(/ATK \+15%/);

    // Switch floor and verify stage buffs update, then switch back
    await user.selectOptions(screen.getByLabelText("Étage Tower of Adversity (3★)"), "echoing-4");
    expect(screen.getByLabelText("ATK %")).toHaveValue(30);
    expect(screen.getByLabelText("RES Shred %")).toHaveValue(15);

    await user.selectOptions(screen.getByLabelText("Étage Tower of Adversity (3★)"), "hazard-4");
    expect(screen.getByLabelText("ATK %")).toHaveValue(15);

    // Manually edit ATK% stage buff to 25%
    const atkBuffInput = screen.getByLabelText("ATK %");
    await user.clear(atkBuffInput);
    await user.type(atkBuffInput, "25");

    // Fill team form and save
    const nameInput = screen.getByLabelText("Nom de l'équipe");
    await user.clear(nameInput);
    await user.type(nameInput, "Phrolova Hypercarry");
    await user.selectOptions(screen.getByLabelText("Slot 1 (Main DPS)"), "phrolova");
    await user.selectOptions(screen.getByLabelText("Slot 2 (Sub-DPS)"), "cantarella");
    await user.selectOptions(screen.getByLabelText("Slot 3 (Support)"), "shorekeeper");

    await user.click(screen.getByRole("button", { name: "Enregistrer l'équipe" }));

    await waitFor(() => {
      expect(mockUpsertTeam).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "team-phrolova-hypercarry",
          name: "Phrolova Hypercarry",
          member_ids: ["phrolova", "cantarella", "shorekeeper"],
          target_rotation_secs: 25,
        }),
      );
    });

    const teamCard = await screen.findByTestId("team-card-team-phrolova-hypercarry");
    expect(teamCard).toHaveTextContent("Phrolova · Cantarella · Shorekeeper");

    // Simulate 3-member team DPS
    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));

    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });

    const evalArg = mockEvaluate.mock.calls[0][0];
    expect(evalArg.members).toHaveLength(3);
    expect(evalArg.members[0].resonator.id).toBe("phrolova");
    expect(evalArg.members[0].weapon.id).toBe("lethean_elegy");
    expect(evalArg.members[0].echoes).toHaveLength(2);
    expect(evalArg.members[2].weapon.id).toBe("stellar_symphony");
    expect(evalArg.members[2].echoes).toHaveLength(1);
    // Editable stage buffs applied in step_buffs (no double-counting in enemy)
    expect(evalArg.steps[0].step_buffs.atk_pct).toBeCloseTo(0.25);
    expect(evalArg.steps[0].step_buffs.elemental_dmg_bonus).toBeCloseTo(0.2);
    expect(evalArg.steps[0].step_buffs.skill_dmg_bonus).toBeCloseTo(0.25);
    expect(evalArg.steps[0].step_buffs.def_ignore).toBeCloseTo(0.1);
    expect(evalArg.steps[0].step_buffs.res_shred).toBeCloseTo(0.05);
    expect(evalArg.enemy.def_ignore).toBe(0);
    expect(evalArg.enemy.resistance_shred).toBe(0);

    // Check rendered results
    const results = await screen.findByTestId("team-simulation-results");
    expect(within(results).getByTestId("team-sim-dps")).toHaveTextContent("45,000.0 DPS");
    expect(within(results).getByTestId("team-sim-clearability")).toHaveTextContent(
      "Clearable ✅ +80.0%",
    );
    expect(within(results).getByTestId("member-contrib-phrolova")).toHaveTextContent("70.0%");
    expect(within(results).getByTestId("er-deficit-alert-phrolova")).toHaveTextContent(
      "Déficit ER -10.0%",
    );

    // 1-click send to Runs ToA / WhiWa
    await user.click(screen.getByRole("button", { name: "Envoyer vers Runs ToA / WhiWa →" }));
    expect(mockSendToTelemetry).toHaveBeenCalledWith({
      teamId: "team-phrolova-hypercarry",
      teamName: "Phrolova Hypercarry",
      floorId: "hazard-4",
      theoreticalTeamDps: 45000,
      targetRotationSecs: 25,
      memberNames: ["Phrolova", "Cantarella", "Shorekeeper"],
    });
  });

  it("auto-merges Slot 2 & 3 Resonator Outro buffs onto Slot 1 Main DPS when enabled and skips them when unchecked", async () => {
    const user = userEvent.setup();
    const catalogWithOutros: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
        SAMPLE_CATALOG.resonators[0],
        {
          ...SAMPLE_CATALOG.resonators[1],
          outro_buff_note: "+20% Havoc / +25% Skill Amp",
          outro_buffs: {
            atk_pct: 0,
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
            skill_dmg_bonus: 0.25,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0,
            def_ignore: 0,
            res_shred: 0,
          },
        },
        {
          ...SAMPLE_CATALOG.resonators[2],
          outro_is_teamwide: true,
          outro_buff_note: "+12.5% CR / +25% CD / +15% All-DMG Amp",
          outro_buffs: {
            atk_pct: 0,
            flat_atk: 0,
            hp_pct: 0,
            flat_hp: 0,
            def_pct: 0,
            flat_def: 0,
            crit_rate: 0.125,
            crit_dmg: 0.25,
            energy_regen: 0,
            elemental_dmg_bonus: 0,
            basic_dmg_bonus: 0,
            heavy_dmg_bonus: 0,
            skill_dmg_bonus: 0,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0.15,
            def_ignore: 0,
            res_shred: 0,
          },
        },
      ],
    };

    const mockSummary: RotationSummary = {
      rotation_name: "Équipe Principale",
      duration_secs: 25,
      total_damage: 1200000,
      team_dps: 48000,
      member_contributions: [],
      step_breakdown: [],
      er_alerts: [],
      clearability: null,
    };
    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(mockSummary);

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={catalogWithOutros}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    const outroCheckbox = screen.getByLabelText(
      "Appliquer les Outros des supports (Slots 2 & 3) sur le Main DPS (Slot 1)",
    );
    expect(outroCheckbox).toBeChecked();

    const outroPills = screen.getByTestId("teammate-outro-pills");
    expect(outroPills).toHaveTextContent("Cantarella: +20% Havoc / +25% Skill Amp");
    expect(outroPills).toHaveTextContent("Shorekeeper: +12.5% CR / +25% CD / +15% All-DMG Amp");

    // Run simulation with Outro auto-merge enabled
    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });

    const firstEval = mockEvaluate.mock.calls[0][0];
    const slot1Steps = firstEval.steps.filter((s) => s.resonator_id === "phrolova");
    const slot2Steps = firstEval.steps.filter((s) => s.resonator_id === "cantarella");
    expect(slot1Steps.length).toBeGreaterThan(0);
    expect(slot2Steps.length).toBeGreaterThan(0);

    // Slot 1 gets Hazard F4 stage buffs (0.20 elem, 0.25 skill, 0.10 amp) + Cantarella (+0.20 elem, +0.25 skill) + Shorekeeper (+0.125 CR, +0.25 CD, +0.15 amp)
    expect(slot1Steps[0].step_buffs.elemental_dmg_bonus).toBeCloseTo(0.4);
    expect(slot1Steps[0].step_buffs.skill_dmg_bonus).toBeCloseTo(0.5);
    expect(slot1Steps[0].step_buffs.crit_rate).toBeCloseTo(0.125);
    expect(slot1Steps[0].step_buffs.crit_dmg).toBeCloseTo(0.25);
    expect(slot1Steps[0].step_buffs.amplification_bonus).toBeCloseTo(0.25);

    // Slot 2 gets ToA stage buffs + Shorekeeper's teamwide Outro (+0.125 CR, +0.25 CD, +0.15 amp), NOT its own Outro
    expect(slot2Steps[0].step_buffs.elemental_dmg_bonus).toBeCloseTo(0.2);
    expect(slot2Steps[0].step_buffs.crit_rate).toBeCloseTo(0.125);
    expect(slot2Steps[0].step_buffs.amplification_bonus).toBeCloseTo(0.25);

    // Uncheck Outro toggle and re-simulate -> Slot 1 only gets stage buffs
    await user.click(outroCheckbox);
    expect(outroCheckbox).not.toBeChecked();

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(2);
    });

    const secondEval = mockEvaluate.mock.calls[1][0];
    const slot1NoOutro = secondEval.steps.filter((s) => s.resonator_id === "phrolova");
    expect(slot1NoOutro[0].step_buffs.elemental_dmg_bonus).toBeCloseTo(0.2);
    expect(slot1NoOutro[0].step_buffs.skill_dmg_bonus).toBeCloseTo(0.25);
    expect(slot1NoOutro[0].step_buffs.crit_rate).toBeCloseTo(0);
    expect(slot1NoOutro[0].step_buffs.amplification_bonus).toBeCloseTo(0.1);
  });

  it("renders Teamwide vs Swap-Cancel Outro badges and uses Resonator scaling_stat (Hp) & primary_damage_kind in rotation steps", async () => {
    const user = userEvent.setup();
    const catalogWithMeta: StaticCatalogResponse = {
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
        {
          ...SAMPLE_CATALOG.resonators[1],
          outro_buff_note: "+20% Havoc / +25% Skill Amp",
          outro_is_teamwide: false,
          outro_buffs: {
            atk_pct: 0,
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
            skill_dmg_bonus: 0.25,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0,
            def_ignore: 0,
            res_shred: 0,
          },
        },
        {
          ...SAMPLE_CATALOG.resonators[2],
          scaling_stat: "Hp",
          outro_buff_note: "+12.5% CR / +25% CD / +15% All-DMG Amp",
          outro_is_teamwide: true,
          outro_buffs: {
            atk_pct: 0,
            flat_atk: 0,
            hp_pct: 0,
            flat_hp: 0,
            def_pct: 0,
            flat_def: 0,
            crit_rate: 0.125,
            crit_dmg: 0.25,
            energy_regen: 0,
            elemental_dmg_bonus: 0,
            basic_dmg_bonus: 0,
            heavy_dmg_bonus: 0,
            skill_dmg_bonus: 0,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0.15,
            def_ignore: 0,
            res_shred: 0,
          },
        },
      ],
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue({
        rotation_name: "Équipe Principale",
        duration_secs: 25,
        total_damage: 900000,
        team_dps: 36000,
        member_contributions: [],
        step_breakdown: [],
        er_alerts: [],
        clearability: null,
      });

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={catalogWithMeta}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    expect(screen.getByTestId("outro-scope-cantarella")).toHaveTextContent("Swap-Cancel");
    expect(screen.getByTestId("outro-scope-shorekeeper")).toHaveTextContent("Équipe entière");

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });

    const evalArg = mockEvaluate.mock.calls[0][0];
    const cartStep = evalArg.steps.find((s) => s.resonator_id === "cartethyia");
    expect(cartStep?.scaling_stat).toBe("Hp");
    expect(cartStep?.damage_kind).toBe("Basic");
  });

  it("loads, applies, saves, and deletes custom Patch Stage / WhiWa Token buff presets", async () => {
    const user = userEvent.setup();
    let presetStore: SavedStageBuffPreset[] = [
      {
        id: "preset-whiwa-seal",
        name: "WhiWa — Reveler Captain's Seal",
        mode: "WhiWa",
        patch_label: "Cycle Nov 2026",
        note: null,
        buffs: {
          atk_pct: 0.25,
          flat_atk: 0,
          hp_pct: 0,
          flat_hp: 0,
          def_pct: 0,
          flat_def: 0,
          crit_rate: 0,
          crit_dmg: 0,
          energy_regen: 0,
          elemental_dmg_bonus: 0.35,
          basic_dmg_bonus: 0,
          heavy_dmg_bonus: 0,
          skill_dmg_bonus: 0.2,
          liberation_dmg_bonus: 0.2,
          amplification_bonus: 0.15,
          def_ignore: 0.1,
          res_shred: 0.12,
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
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onListCustomStageBuffs={mockListPresets}
        onUpsertCustomStageBuff={mockUpsertPreset}
        onDeleteCustomStageBuff={mockDeletePreset}
      />,
    );

    const presetBar = await screen.findByTestId("roster-stage-buff-presets");
    await waitFor(() => {
      expect(mockListPresets).toHaveBeenCalledTimes(1);
    });

    // Apply saved WhiWa preset onto editable buff fields in 1 click
    const presetSelect = within(presetBar).getByLabelText("Charger un preset");
    await user.selectOptions(presetSelect, "preset-whiwa-seal");

    expect(screen.getByLabelText("ATK %")).toHaveValue(25);
    expect(screen.getByLabelText("Elemental DMG %")).toHaveValue(35);
    expect(screen.getByLabelText("Basic DMG %")).toHaveValue(0);
    expect(screen.getByLabelText("Heavy DMG %")).toHaveValue(0);
    expect(screen.getByLabelText("Skill DMG %")).toHaveValue(20);
    expect(screen.getByLabelText("Liberation DMG %")).toHaveValue(20);
    expect(screen.getByLabelText("Amplification %")).toHaveValue(15);
    expect(screen.getByLabelText("DEF Ignore %")).toHaveValue(10);
    expect(screen.getByLabelText("RES Shred %")).toHaveValue(12);

    // Save a new custom ToA patch preset
    const nameInput = within(presetBar).getByLabelText("Nom du preset");
    await user.clear(nameInput);
    await user.type(nameInput, "Patch 2.8 — Hazard F1 Havoc +30%");
    await user.selectOptions(within(presetBar).getByLabelText("Mode"), "ToA");
    const patchInput = within(presetBar).getByLabelText("Patch / Cycle");
    await user.clear(patchInput);
    await user.type(patchInput, "2.8");

    await user.click(within(presetBar).getByRole("button", { name: "Enregistrer preset" }));
    await waitFor(() => {
      expect(mockUpsertPreset).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "Patch 2.8 — Hazard F1 Havoc +30%",
          mode: "ToA",
          patch_label: "2.8",
          buffs: expect.objectContaining({
            atk_pct: 0.25,
            elemental_dmg_bonus: 0.35,
            def_ignore: 0.1,
            res_shred: 0.12,
          }),
        }),
      );
    });

    // Delete the newly selected preset
    await user.click(within(presetBar).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => {
      expect(mockDeletePreset).toHaveBeenCalledTimes(1);
    });
  });

  it("passes apply_loadout_passives toggle and renders active Sonata & Main-Slot Echo badges on team member rows", async () => {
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

    const summaryWithPassives: RotationSummary = {
      rotation_name: "Équipe Principale",
      duration_secs: 25,
      total_damage: 1350000,
      team_dps: 54000,
      member_contributions: [
        {
          resonator_id: "phrolova",
          total_damage: 1080000,
          dps: 43200,
          share_pct: 80.0,
          energy_regen: 1.2,
          min_energy_regen: 1.2,
          active_passives: {
            sonata_bonuses: [
              {
                set_name: "Dream of the Lost",
                pieces_equipped: 3,
                tier_activated: 3,
                description: "3p: +20% Crit Rate, +35% Echo Skill DMG (0 Énergie)",
                buffs: { ...zeroBuffs, crit_rate: 0.2 },
              },
              {
                set_name: "Sun-sinking Eclipse",
                pieces_equipped: 2,
                tier_activated: 2,
                description: "2p: +10% Havoc DMG",
                buffs: { ...zeroBuffs, elemental_dmg_bonus: 0.1 },
              },
            ],
            main_slot_passive: {
              echo_name: "Nightmare: Hecate",
              description: "+12% Havoc DMG, +12% Skill DMG (synergie Echo/Skill)",
              buffs: { ...zeroBuffs, elemental_dmg_bonus: 0.12, skill_dmg_bonus: 0.12 },
            },
            combined_buffs: {
              ...zeroBuffs,
              crit_rate: 0.2,
              elemental_dmg_bonus: 0.22,
              skill_dmg_bonus: 0.12,
            },
          },
        },
        {
          resonator_id: "shorekeeper",
          total_damage: 270000,
          dps: 10800,
          share_pct: 20.0,
          energy_regen: 2.5,
          min_energy_regen: 1.5,
          active_passives: {
            sonata_bonuses: [
              {
                set_name: "Rejuvenating Glow",
                pieces_equipped: 5,
                tier_activated: 5,
                description: "5p: +10% Healing Bonus, +15% ATK (équipe)",
                buffs: { ...zeroBuffs, atk_pct: 0.15 },
              },
            ],
            main_slot_passive: {
              echo_name: "Fallacy of No Return",
              description: "+10% ER, +10% ATK",
              buffs: { ...zeroBuffs, energy_regen: 0.1, atk_pct: 0.1 },
            },
            combined_buffs: { ...zeroBuffs, energy_regen: 0.1, atk_pct: 0.25 },
          },
        },
      ],
      step_breakdown: [],
      er_alerts: [],
      clearability: null,
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(summaryWithPassives);

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    const toggle = screen.getByLabelText("Appliquer auto. bonus Sonata & Écho principal (Slot 1)");
    expect(toggle).toBeChecked();

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });
    expect(mockEvaluate.mock.calls[0][0].apply_loadout_passives).toBe(true);

    const phroPassives = await screen.findByTestId("member-active-passives-phrolova");
    expect(phroPassives).toHaveTextContent("Bonus Sonata & Écho Principal actifs");
    expect(phroPassives).toHaveTextContent("3p Dream of the Lost");
    expect(phroPassives).toHaveTextContent("2p Sun-sinking Eclipse");
    expect(phroPassives).toHaveTextContent("Slot 1 : Nightmare: Hecate");

    const skPassives = screen.getByTestId("member-active-passives-shorekeeper");
    expect(skPassives).toHaveTextContent("5p Rejuvenating Glow");
    expect(skPassives).toHaveTextContent("Slot 1 : Fallacy of No Return");

    // Uncheck toggle and re-simulate -> passes apply_loadout_passives: false
    await user.click(toggle);
    expect(toggle).not.toBeChecked();

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(2);
    });
    expect(mockEvaluate.mock.calls[1][0].apply_loadout_passives).toBe(false);
  });

  it("applies 1-click WuWa 2.x Meta Team Templates into the Team Creation form", async () => {
    const user = userEvent.setup();
    const expandedCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
        ...SAMPLE_CATALOG.resonators,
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
          skill_multipliers: { incarnation_epiphany_base: 3.48 },
          recommended_er_pct: 120,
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
            base_hp: 12250,
            base_def: 1197,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { manifestation_skill: 3.31 },
          recommended_er_pct: 130,
        },
        {
          id: "aemeath",
          name: "Aemeath",
          element: "Fusion",
          rarity: 5,
          base_stats_lvl90: {
            id: "aemeath",
            name: "Aemeath",
            element: "Fusion",
            level: 90,
            base_atk: 462.5,
            base_hp: 10450,
            base_def: 1124,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { polestar_nova_liberation: 15.12 },
          recommended_er_pct: 125,
        },
        {
          id: "lupa",
          name: "Lupa",
          element: "Fusion",
          rarity: 5,
          base_stats_lvl90: {
            id: "lupa",
            name: "Lupa",
            element: "Fusion",
            level: 90,
            base_atk: 387.5,
            base_hp: 11912.5,
            base_def: 1185,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { dance_with_the_wolf_liberation: 10.48 },
          recommended_er_pct: 130,
        },
        {
          id: "mornye",
          name: "Mornye",
          element: "Fusion",
          rarity: 5,
          base_stats_lvl90: {
            id: "mornye",
            name: "Mornye",
            element: "Fusion",
            level: 90,
            base_atk: 287.5,
            base_hp: 13250,
            base_def: 1588,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { starfield_sanctuary_liberation: 8.42 },
          scaling_stat: "Def",
          recommended_er_pct: 240,
        },
      ],
    };

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={expandedCatalog}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const templatesDrawer = screen.getByTestId("meta-team-templates-drawer");
    expect(templatesDrawer).not.toHaveAttribute("open");
    await user.click(screen.getByText("Templates d'Équipes Méta 2.x–3.1 (1 clic)"));
    expect(templatesDrawer).toHaveAttribute("open");

    const templateBar = screen.getByTestId("meta-team-templates-bar");
    const templateSelect = within(templateBar).getByLabelText("Template d'équipe (1 clic)");
    expect(within(templateSelect).getAllByRole("option")).toHaveLength(14);

    // Apply Jinhsi Hypercarry template
    await user.selectOptions(templateSelect, "jinhsi-hypercarry");
    await user.click(within(templateBar).getByRole("button", { name: "Appliquer template" }));

    expect(screen.getByLabelText("Nom de l'équipe")).toHaveValue("Jinhsi Hypercarry");
    expect(screen.getByLabelText("Slot 1 (Main DPS)")).toHaveValue("jinhsi");
    expect(screen.getByLabelText("Slot 2 (Sub-DPS)")).toHaveValue("zhezhi");
    expect(screen.getByLabelText("Slot 3 (Support)")).toHaveValue("shorekeeper");
    expect(screen.getByLabelText("Durée de rotation cible (s)")).toHaveValue(25);

    // Switch to Phrolova Echo-Havoc template and apply
    await user.selectOptions(templateSelect, "phrolova-echo-havoc");
    await user.click(within(templateBar).getByRole("button", { name: "Appliquer template" }));

    expect(screen.getByLabelText("Nom de l'équipe")).toHaveValue("Phrolova Echo-Havoc");
    expect(screen.getByLabelText("Slot 1 (Main DPS)")).toHaveValue("phrolova");
    expect(screen.getByLabelText("Slot 2 (Sub-DPS)")).toHaveValue("cantarella");
    expect(screen.getByLabelText("Slot 3 (Support)")).toHaveValue("shorekeeper");

    // Switch to Aemeath 3.1 Fusion Burst template and apply (with Mornye 240% ER)
    await user.selectOptions(templateSelect, "aemeath-fusion-burst");
    await user.click(within(templateBar).getByRole("button", { name: "Appliquer template" }));

    expect(screen.getByLabelText("Nom de l'équipe")).toHaveValue("Aemeath 3.1 Fusion Burst");
    expect(screen.getByLabelText("Slot 1 (Main DPS)")).toHaveValue("aemeath");
    expect(screen.getByLabelText("Slot 2 (Sub-DPS)")).toHaveValue("lupa");
    expect(screen.getByLabelText("Slot 3 (Support)")).toHaveValue("mornye");
    expect(screen.getByLabelText("ER Min Slot 3 (%)")).toHaveValue(240);
  });

  it("renders ToA Vigor Planner, toggles 30★/36★ mode, assigns teams, and alerts on Vigor over-budget and elemental resistance", async () => {
    const user = userEvent.setup();
    const savedTeams: SavedTeam[] = [
      {
        id: "team-phrolova",
        name: "Phrolova Echo-Havoc",
        member_ids: ["phrolova", "cantarella", "shorekeeper"],
        target_rotation_secs: 25,
        updated_at: "2026-11-29T10:00:00Z",
      },
    ];

    const buildMockResponse = (plan: ToaVigorPlan): ToaVigorPlanResponse => {
      const slots: ToaVigorPlanResponse["evaluation"]["slots"] = [
        ...[1, 2, 3, 4].map((floor) => ({
          slot_id: `resonant_f${floor}`,
          wing: "Resonant" as const,
          floor,
          label: `Resonant Tower — Floor ${floor}`,
          vigor_cost: floor,
          max_crests: 3,
          resistant_elements: [],
        })),
        ...[1, 2, 3, 4].map((floor) => ({
          slot_id: `echoing_f${floor}`,
          wing: "Echoing" as const,
          floor,
          label: `Echoing Tower — Floor ${floor}`,
          vigor_cost: floor,
          max_crests: 3,
          resistant_elements: floor === 4 ? (["Havoc"] as const).slice() : [],
        })),
        ...(plan.include_extended_hazard ? [1, 2, 3, 4] : [1, 2]).map((floor) => ({
          slot_id: `hazard_f${floor}`,
          wing: "Hazard" as const,
          floor,
          label: `Hazard Tower — Floor ${floor}`,
          vigor_cost: 5,
          max_crests: 3,
          resistant_elements: floor === 1 ? (["Spectro"] as const).slice() : [],
        })),
      ];

      const usageMap = new Map<string, { vigor: number; slots: string[] }>();
      const conflicts: ToaVigorPlanResponse["evaluation"]["resistance_conflicts"] = [];
      let totalCrests = 0;

      for (const slot of slots) {
        const assigned = plan.assignments.find((a) => a.slot_id === slot.slot_id);
        if (!assigned || assigned.resonator_ids.length === 0) continue;
        totalCrests += Math.min(assigned.expected_crests, 3);
        for (const resId of assigned.resonator_ids) {
          const prev = usageMap.get(resId) ?? { vigor: 0, slots: [] };
          prev.vigor += slot.vigor_cost;
          prev.slots.push(slot.slot_id);
          usageMap.set(resId, prev);

          const el = SAMPLE_CATALOG.resonators.find((r) => r.id === resId)?.element;
          if (el && slot.resistant_elements.includes(el)) {
            conflicts.push({
              slot_id: slot.slot_id,
              resonator_id: resId,
              element: el,
              message: `${resId} (${el}) faces high ${el} resistance on ${slot.label}`,
            });
          }
        }
      }

      const usage = Array.from(usageMap.entries()).map(([resonator_id, entry]) => ({
        resonator_id,
        vigor_used: entry.vigor,
        vigor_remaining: 10 - entry.vigor,
        over_budget: entry.vigor > 10,
        assigned_slots: entry.slots,
      }));
      const overBudget = usage.filter((u) => u.over_budget).map((u) => u.resonator_id);

      return {
        plan,
        evaluation: {
          slots,
          resonator_usage: usage,
          over_budget_resonators: overBudget,
          resistance_conflicts: conflicts,
          total_expected_crests: totalCrests,
          max_possible_crests: plan.include_extended_hazard ? 36 : 30,
          is_valid: overBudget.length === 0,
        },
      };
    };

    let storedPlan: ToaVigorPlan = { include_extended_hazard: false, assignments: [] };
    const mockGetToaPlan = vi
      .fn<() => Promise<ToaVigorPlanResponse>>()
      .mockImplementation(async () => buildMockResponse(storedPlan));
    const mockSaveToaPlan = vi
      .fn<(plan: ToaVigorPlan) => Promise<ToaVigorPlanResponse>>()
      .mockImplementation(async (plan) => {
        storedPlan = plan;
        return buildMockResponse(plan);
      });

    render(
      <TeamsRosterPage
        initialSubTab="toa"
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue(savedTeams)}
        onGetToaVigorPlan={mockGetToaPlan}
        onSaveToaVigorPlan={mockSaveToaPlan}
      />,
    );

    const planner = await screen.findByTestId("toa-vigor-planner-section");
    await waitFor(() => {
      expect(mockGetToaPlan).toHaveBeenCalledTimes(1);
    });

    // Initially 30★ mode (Hazard F1–F2 only)
    expect(within(planner).getByTestId("toa-vigor-crests-pill")).toHaveTextContent("0 / 30★");
    expect(within(planner).queryByTestId("toa-slot-hazard_f3")).not.toBeInTheDocument();

    // Toggle to 36★ mode -> Hazard F3 and F4 appear
    await user.click(within(planner).getByRole("button", { name: "Mode 36★ (Hazard F3–F4)" }));
    await waitFor(() => {
      expect(within(planner).getByTestId("toa-vigor-crests-pill")).toHaveTextContent("0 / 36★");
    });
    expect(within(planner).getByTestId("toa-slot-hazard_f3")).toBeInTheDocument();
    expect(within(planner).getByTestId("toa-slot-hazard_f4")).toBeInTheDocument();

    // Assign Phrolova team to Resonant F4 (4V), Echoing F4 (4V, Havoc RES), and Hazard F1 (5V, Spectro RES) -> 13/10 Vigor!
    await user.selectOptions(
      within(planner).getByTestId("toa-slot-select-resonant_f4"),
      "team-phrolova",
    );
    await user.selectOptions(
      within(planner).getByTestId("toa-slot-select-echoing_f4"),
      "team-phrolova",
    );
    await user.selectOptions(
      within(planner).getByTestId("toa-slot-select-hazard_f1"),
      "team-phrolova",
    );

    await waitFor(() => {
      expect(within(planner).getByTestId("toa-vigor-crests-pill")).toHaveTextContent("9 / 36★");
    });
    expect(within(planner).getByTestId("toa-vigor-validity-pill")).toHaveTextContent(
      "⚠️ 3 dépassement(s)",
    );
    expect(within(planner).getByTestId("toa-vigor-usage-shorekeeper")).toHaveTextContent(
      "13 / 10 Vigor",
    );
    expect(within(planner).getByTestId("toa-over-budget-shorekeeper")).toHaveTextContent(
      "⚠️ Dépassement Vigor !",
    );
    expect(within(planner).getByTestId("toa-resistance-warnings")).toHaveTextContent("Phrolova");
    expect(within(planner).getByTestId("toa-resistance-warnings")).toHaveTextContent("Shorekeeper");
  });

  it("optimizes team echoes conflict-free with priority order, meta Sonata constraints, and transactional team equip", async () => {
    const user = userEvent.setup();

    const metaCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      sonata_sets: [
        {
          id: "dream_of_the_lost",
          name: "Dream of the Lost",
          two_piece_effect: "Havoc DMG +10%.",
          five_piece_effect: "Crit Rate +20% at 0 Resonance Energy.",
          element_bonus: "Havoc",
        },
        {
          id: "midnight_veil",
          name: "Midnight Veil",
          two_piece_effect: "Havoc DMG +10%.",
          five_piece_effect: "Outro triggers Havoc DMG +15%.",
          element_bonus: "Havoc",
        },
        {
          id: "rejuvenating_glow",
          name: "Rejuvenating Glow",
          two_piece_effect: "Healing Bonus +10%.",
          five_piece_effect: "Party ATK +15%.",
          element_bonus: null,
        },
      ],
      resonators: SAMPLE_CATALOG.resonators.map((res) => {
        if (res.id === "phrolova") {
          return {
            ...res,
            scaling_stat: "Atk",
            recommended_sonata_id: "dream_of_the_lost",
            recommended_sonata_pieces: 3,
            recommended_secondary_sonata_id: "midnight_veil",
            recommended_er_pct: 120,
          };
        }
        if (res.id === "cantarella") {
          return {
            ...res,
            scaling_stat: "Atk",
            recommended_sonata_id: "midnight_veil",
            recommended_sonata_pieces: 5,
            recommended_er_pct: 135,
          };
        }
        return {
          ...res,
          scaling_stat: "Hp",
          recommended_sonata_id: "rejuvenating_glow",
          recommended_sonata_pieces: 5,
          recommended_er_pct: 230,
        };
      }),
    };

    const savedBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 0,
        weapon_id: "lethean_elegy",
        weapon_rank: 3,
        updated_at: "2026-11-30T10:00:00Z",
      },
      {
        id: "build-shorekeeper",
        resonator_id: "shorekeeper",
        level: 90,
        sequence_node: 0,
        weapon_id: "stellar_symphony",
        weapon_rank: 1,
        updated_at: "2026-11-30T10:00:00Z",
      },
    ];

    const mockResult: TeamEchoAllocationResult = {
      allocations: [
        {
          resonator_id: "cantarella",
          resonator_name: "Cantarella",
          priority_rank: 1,
          loadout: {
            echo_ids: ["echo-phro-1"],
            total_cost: 4,
            total_er_bonus: 0.1,
            total_roll_value: 1.5,
            expected_damage: 14500,
            relative_to_best_pct: 100,
            aggregated_stats: {
              atk: 2150,
              hp: 15200,
              def: 1200,
              crit_rate: 0.725,
              crit_dmg_multiplier: 2.48,
              energy_regen: 1.25,
              elemental_dmg_bonus: 0.4,
              basic_dmg_bonus: 0,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0.12,
              liberation_dmg_bonus: 0,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: {
              sonata_bonuses: [
                {
                  set_name: "Midnight Veil",
                  pieces_equipped: 5,
                  tier_activated: 5,
                  description: "Havoc DMG +10% · Outro Havoc +15%",
                  buffs: {
                    atk_pct: 0,
                    flat_atk: 0,
                    hp_pct: 0,
                    flat_hp: 0,
                    def_pct: 0,
                    flat_def: 0,
                    crit_rate: 0,
                    crit_dmg: 0,
                    energy_regen: 0,
                    elemental_dmg_bonus: 0.1,
                    basic_dmg_bonus: 0,
                    heavy_dmg_bonus: 0,
                    skill_dmg_bonus: 0,
                    liberation_dmg_bonus: 0,
                    amplification_bonus: 0,
                    def_ignore: 0,
                    res_shred: 0,
                  },
                },
              ],
              main_slot_passive: null,
              combined_buffs: {
                atk_pct: 0,
                flat_atk: 0,
                hp_pct: 0,
                flat_hp: 0,
                def_pct: 0,
                flat_def: 0,
                crit_rate: 0,
                crit_dmg: 0,
                energy_regen: 0,
                elemental_dmg_bonus: 0.1,
                basic_dmg_bonus: 0,
                heavy_dmg_bonus: 0,
                skill_dmg_bonus: 0,
                liberation_dmg_bonus: 0,
                amplification_bonus: 0,
                def_ignore: 0,
                res_shred: 0,
              },
            },
            crit_ratio_warning: null,
          },
          warning: null,
        },
        {
          resonator_id: "phrolova",
          resonator_name: "Phrolova",
          priority_rank: 2,
          loadout: {
            echo_ids: ["echo-phro-2"],
            total_cost: 3,
            total_er_bonus: 0.1,
            total_roll_value: 1.1,
            expected_damage: 12100,
            relative_to_best_pct: 100,
            aggregated_stats: {
              atk: 2320,
              hp: 14100,
              def: 1180,
              crit_rate: 0.68,
              crit_dmg_multiplier: 2.35,
              energy_regen: 1.1,
              elemental_dmg_bonus: 0.3,
              basic_dmg_bonus: 0,
              heavy_dmg_bonus: 0,
              skill_dmg_bonus: 0.2,
              liberation_dmg_bonus: 0,
              amplification_bonus: 0,
              def_ignore: 0,
              res_shred: 0,
            },
            active_passives: null,
            crit_ratio_warning: null,
          },
          warning: null,
        },
        {
          resonator_id: "shorekeeper",
          resonator_name: "Shorekeeper",
          priority_rank: 3,
          loadout: null,
          warning:
            "Aucun loadout valide pour Shorekeeper avec les Échos restants (5p Rejuvenating Glow).",
        },
      ],
      total_echoes_assigned: 2,
      all_members_satisfied: false,
    };

    const mockOptimizeTeam = vi
      .fn<(req: OptimizeTeamEchoesRequest) => Promise<TeamEchoAllocationResult>>()
      .mockResolvedValue(mockResult);
    const mockEquipTeam = vi
      .fn<(assignments: TeamEquipAssignment[]) => Promise<number>>()
      .mockResolvedValue(2);
    const refreshedEchoes: Echo[] = [
      { ...SAMPLE_ECHOES[0], locked_by_resonator: "cantarella" },
      { ...SAMPLE_ECHOES[1], locked_by_resonator: "phrolova" },
      { ...SAMPLE_ECHOES[2], locked_by_resonator: null },
    ];
    const mockListEchoes = vi
      .fn<() => Promise<Echo[]>>()
      .mockResolvedValueOnce(SAMPLE_ECHOES)
      .mockResolvedValue(refreshedEchoes);
    const mockEchoesChanged = vi.fn<(echoes: Echo[]) => void>();

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={metaCatalog}
        onListResonatorBuilds={vi.fn().mockResolvedValue(savedBuilds)}
        onListTeams={vi.fn().mockResolvedValue([])}
        onListEchoes={mockListEchoes}
        onOptimizeTeamEchoes={mockOptimizeTeam}
        onEquipTeamEchoLoadouts={mockEquipTeam}
        onEchoesChanged={mockEchoesChanged}
      />,
    );

    const allocator = await screen.findByTestId("team-echo-allocator-panel");

    // Ensure slots are populated with phrolova, cantarella, shorekeeper
    await user.selectOptions(screen.getByLabelText("Slot 1 (Main DPS)"), "phrolova");
    await user.selectOptions(screen.getByLabelText("Slot 2 (Sub-DPS)"), "cantarella");
    await user.selectOptions(screen.getByLabelText("Slot 3 (Support)"), "shorekeeper");

    // Swap priority to Slot 2 -> Slot 1 -> Slot 3 and enable Meta Sonata constraints
    await user.selectOptions(
      within(allocator).getByLabelText("Ordre de priorité d'allocation"),
      "1,0,2",
    );
    await user.click(
      within(allocator).getByLabelText("Respecter les sets Sonata méta de chaque perso"),
    );

    await user.click(
      within(allocator).getByRole("button", { name: "Optimiser les Échos de l'équipe" }),
    );

    await waitFor(() => {
      expect(mockOptimizeTeam).toHaveBeenCalledTimes(1);
    });

    const sentRequest = mockOptimizeTeam.mock.calls[0][0];
    expect(sentRequest.ignore_existing_team_locks).toBe(true);
    expect(sentRequest.apply_loadout_passives).toBe(true);
    expect(sentRequest.members.map((m) => m.resonator_id)).toEqual([
      "cantarella",
      "phrolova",
      "shorekeeper",
    ]);
    // Phrolova inherits saved weapon Lethean Elegy R3 + 3p Dream of the Lost + 2p Midnight Veil
    const phroMember = sentRequest.members[1];
    expect(phroMember.weapon_id).toBe("lethean_elegy");
    expect(phroMember.weapon_rank).toBe(3);
    expect(phroMember.constraints.required_sonata).toEqual(["Dream of the Lost", 3]);
    expect(phroMember.constraints.secondary_sonata_set).toBe("Midnight Veil");
    expect(phroMember.constraints.secondary_sonata_pieces).toBe(2);
    expect(phroMember.constraints.min_energy_regen_bonus).toBeCloseTo(0.2, 5);

    // Verify 3-column results render assigned echoes, stats, passives, and warning
    const grid = await within(allocator).findByTestId("team-alloc-results-grid");
    expect(within(allocator).getByTestId("team-alloc-summary-badge")).toHaveTextContent(
      "2 Écho(s) assigné(s) · 0 conflit",
    );
    expect(within(grid).getByTestId("team-alloc-echoes-cantarella")).toHaveTextContent(
      "Nightmare Hecate",
    );
    expect(within(grid).getByTestId("team-alloc-stats-cantarella")).toHaveTextContent("72.5%");
    expect(within(grid).getByTestId("member-active-passives-alloc-cantarella")).toHaveTextContent(
      "5p Midnight Veil",
    );
    expect(within(grid).getByTestId("team-alloc-echoes-phrolova")).toHaveTextContent(
      "Havoc Dreadmane",
    );
    expect(within(grid).getByTestId("team-alloc-warning-shorekeeper")).toHaveTextContent(
      "5p Rejuvenating Glow",
    );

    // Click atomic team equip button
    await user.click(
      within(allocator).getByRole("button", {
        name: "Équiper toute l'équipe (Verrouiller les Échos)",
      }),
    );

    await waitFor(() => {
      expect(mockEquipTeam).toHaveBeenCalledWith([
        { resonator_id: "cantarella", echo_ids: ["echo-phro-1"] },
        { resonator_id: "phrolova", echo_ids: ["echo-phro-2"] },
      ]);
    });

    expect(await within(allocator).findByTestId("team-equip-status")).toHaveTextContent(
      "Équipe équipée : 2 Écho(s) verrouillé(s) sur 2 membre(s) sans conflit !",
    );
    expect(mockEchoesChanged).toHaveBeenCalledWith(refreshedEchoes);
  });

  it("passes saved build sequence_node as member_sequences in team simulation and renders S0-S6 badges", async () => {
    const user = userEvent.setup();

    const seqCatalog: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: SAMPLE_CATALOG.resonators.map((res) =>
        res.id === "phrolova"
          ? {
              ...res,
              sequence_notes: {
                "1": "+30% Skill / Echo DMG",
                "2": "+32% Crit DMG (Scarlet Coda)",
              },
            }
          : res,
      ),
    };

    const savedBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 2,
        weapon_id: "lethean_elegy",
        weapon_rank: 1,
        updated_at: "2026-11-30T10:00:00Z",
      },
      {
        id: "build-cantarella",
        resonator_id: "cantarella",
        level: 90,
        sequence_node: 1,
        weapon_id: "stellar_symphony",
        weapon_rank: 1,
        updated_at: "2026-11-30T10:00:00Z",
      },
    ];

    const simSummary: RotationSummary = {
      rotation_name: "Équipe Principale",
      duration_secs: 25,
      total_damage: 900000,
      team_dps: 36000,
      member_contributions: [
        {
          resonator_id: "phrolova",
          total_damage: 630000,
          dps: 25200,
          share_pct: 70,
          energy_regen: 1.25,
          min_energy_regen: 1.2,
        },
        {
          resonator_id: "cantarella",
          total_damage: 216000,
          dps: 8640,
          share_pct: 24,
          energy_regen: 1.4,
          min_energy_regen: 1.35,
        },
        {
          resonator_id: "shorekeeper",
          total_damage: 54000,
          dps: 2160,
          share_pct: 6,
          energy_regen: 2.5,
          min_energy_regen: 1.5,
        },
      ],
      step_breakdown: [],
      er_alerts: [],
      clearability: {
        required_dps: 25000,
        theoretical_dps: 36000,
        margin_pct: 44,
        is_clearable: true,
      },
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(simSummary);

    render(
      <TeamsRosterPage
        catalog={seqCatalog}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue(savedBuilds)}
        onListTeams={vi.fn().mockResolvedValue([])}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    await screen.findByTestId("build-card-phrolova");
    await user.click(screen.getByTestId("roster-subtab-teams"));
    await user.selectOptions(screen.getByLabelText("Slot 1 (Main DPS)"), "phrolova");
    await user.selectOptions(screen.getByLabelText("Slot 2 (Sub-DPS)"), "cantarella");
    await user.selectOptions(screen.getByLabelText("Slot 3 (Support)"), "shorekeeper");

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));

    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });
    expect(mockEvaluate.mock.calls[0][0].member_sequences).toEqual([2, 1, 0]);

    expect(await screen.findByTestId("member-seq-badge-phrolova")).toHaveTextContent("S2");
    expect(screen.getByTestId("member-seq-badge-phrolova")).toHaveAttribute(
      "title",
      expect.stringContaining("S1: +30% Skill / Echo DMG"),
    );
    expect(screen.getByTestId("member-seq-badge-cantarella")).toHaveTextContent("S1");
    expect(screen.getByTestId("member-seq-badge-shorekeeper")).toHaveTextContent("S0");
  });

  it("supports 0-Touch roster scanning, Watch & Scan toggle, ROI visual preview & calibration, and community JSON roster import", async () => {
    const user = userEvent.setup();
    let storedBuilds: SavedResonatorBuild[] = [];
    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockImplementation(async () => [...storedBuilds]);
    const mockListEchoes = vi.fn<() => Promise<Echo[]>>().mockResolvedValue(SAMPLE_ECHOES);
    const mockOnEchoesChanged = vi.fn<(echoes: Echo[]) => void>();

    const mockScanOnce = vi.fn().mockImplementation(async (activeId?: string | null) => {
      const savedBuild: SavedResonatorBuild = {
        id: `build-${activeId ?? "phrolova"}`,
        resonator_id: activeId ?? "phrolova",
        level: 90,
        sequence_node: 2,
        weapon_id: "lethean_elegy",
        weapon_rank: 3,
        updated_at: "2026-12-01T08:00:00Z",
      };
      storedBuilds = [savedBuild];
      return {
        scanned: {
          source_screen: "resonator_weapon",
          resonator_id: null,
          resonator_name: null,
          resonator_level: null,
          sequence: null,
          weapon_id: "lethean_elegy",
          weapon_name: "Lethean Elegy",
          weapon_level: 90,
          weapon_rank: 3,
          warnings: [],
          raw_ocr_text: "Lethean Elegy\nLv. 90/90\nSyntonize Rank 3",
        },
        saved_build: savedBuild,
        updated: true,
      };
    });

    const mockStartWatch = vi.fn().mockResolvedValue(true);
    const mockStopWatch = vi.fn().mockResolvedValue(true);
    const mockTestDiag = vi.fn().mockResolvedValue({
      capture_target: "auto",
      hud_profile: "16:9",
      frame_width: 1920,
      frame_height: 1080,
      mean_luma: 48.5,
      looks_black: false,
      resonator_roi: { x: 0.085, y: 0.085, w: 0.3, h: 0.42 },
      raw_crop_png_base64: "data:image/png;base64,iVBORw0KGgo=",
      preprocessed_png_base64: "data:image/png;base64,iVBORw0KGgo=",
      raw_ocr_text: "Phrolova\nLv. 90/90\nSequence 2",
      parsed: {
        source_screen: "resonator_overview",
        resonator_id: "phrolova",
        resonator_name: "Phrolova",
        resonator_level: 90,
        sequence: 2,
        weapon_id: null,
        weapon_name: null,
        weapon_level: null,
        weapon_rank: null,
        overview_stats: {
          hp: 15360,
          atk: 2415,
          def: 1180,
          energy_regen_pct: 124.8,
          crit_rate_pct: 74.2,
          crit_dmg_pct: 232.4,
        },
        warnings: [],
      },
    });
    const mockGetCaptureSettings = vi.fn().mockResolvedValue({
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "F7",
        toggle_overlay: "F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
      roi_overrides: {
        stage_timer: null,
        echo_details_panel: null,
        resonator_panel: null,
      },
    });
    const mockUpdateCaptureSettings = vi.fn().mockImplementation(async (settings) => settings);
    const mockImportCommunity = vi.fn().mockImplementation(async () => {
      const importedBuild: SavedResonatorBuild = {
        id: "build-shorekeeper",
        resonator_id: "shorekeeper",
        level: 90,
        sequence_node: 1,
        weapon_id: "stellar_symphony",
        weapon_rank: 1,
        updated_at: "2026-12-01T08:05:00Z",
      };
      storedBuilds = [...storedBuilds, importedBuild];
      return {
        source_format: "community_roster_json",
        echoes_imported: 2,
        builds_imported: 1,
        skipped_echoes: [],
        skipped_characters: [],
        builds: [importedBuild],
      };
    });

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        onListResonatorBuilds={mockListBuilds}
        onListTeams={vi.fn().mockResolvedValue([])}
        onListEchoes={mockListEchoes}
        onEchoesChanged={mockOnEchoesChanged}
        onScanScreenRosterOnce={mockScanOnce}
        onStartWatchAndScanRoster={mockStartWatch}
        onStopWatchAndScanRoster={mockStopWatch}
        onTestRosterCaptureDiagnostics={mockTestDiag}
        onGetCaptureSettings={mockGetCaptureSettings}
        onUpdateCaptureSettings={mockUpdateCaptureSettings}
        onImportCommunityRosterJson={mockImportCommunity}
      />,
    );

    // 1. One-click scan passes selected resonator ID ("phrolova") and refreshes builds
    await user.click(screen.getByRole("button", { name: "Scanner écran Perso / Arme" }));
    await waitFor(() => {
      expect(mockScanOnce).toHaveBeenCalledWith("phrolova");
    });
    expect(await screen.findByTestId("build-card-phrolova")).toHaveTextContent(
      "Lethean Elegy · Lv.90 R3",
    );
    expect(screen.getByTestId("roster-last-scan-linked")).toHaveTextContent("Arme Lv.90 R3");

    // 2. Watch & Scan Passif toggle starts and stops cleanly
    const watchBtn = screen.getByTestId("roster-watch-toggle-btn");
    await user.click(watchBtn);
    await waitFor(() => {
      expect(mockStartWatch).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByTestId("roster-watch-active-badge")).toBeInTheDocument();

    await user.click(watchBtn);
    await waitFor(() => {
      expect(mockStopWatch).toHaveBeenCalledTimes(1);
    });

    // 3. Visual ROI preview + fine-tuning save
    await user.click(screen.getByRole("button", { name: "Aperçu Visuel ROI" }));
    expect(await screen.findByTestId("roster-diag-preview")).toBeInTheDocument();
    expect(screen.getByTestId("roster-diag-raw-img")).toHaveAttribute(
      "src",
      "data:image/png;base64,iVBORw0KGgo=",
    );
    expect(screen.getByTestId("roster-diag-raw-ocr")).toHaveTextContent("Phrolova");
    expect(screen.getByTestId("roster-diag-overview-stats")).toHaveTextContent("Crit. DMG 232.4%");
    expect(screen.getByTestId("roster-diag-overview-stats")).toHaveTextContent("Crit. Rate 74.2%");

    const xInput = screen.getByLabelText("X (%)");
    await user.clear(xInput);
    await user.type(xInput, "10");
    await user.click(screen.getByRole("button", { name: "Sauvegarder ROI" }));
    await waitFor(() => {
      expect(mockUpdateCaptureSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          roi_overrides: expect.objectContaining({
            resonator_panel: expect.objectContaining({ x: 0.1 }),
          }),
        }),
      );
    });

    // 4. Community JSON import refreshes both Roster builds and shared Echoes
    const jsonArea = screen.getByLabelText("Payload JSON complet (characters / weapons / echoes)");
    await user.click(jsonArea);
    await user.paste('{"characters":[{"name":"Shorekeeper","level":90}],"echoes":[]}');
    await user.click(screen.getByRole("button", { name: "Importer Roster & Échos JSON" }));

    expect(await screen.findByTestId("community-import-summary")).toHaveTextContent(
      "1 build(s) importé(s)",
    );
    expect(screen.getByTestId("community-import-summary")).toHaveTextContent(
      "2 écho(s) importé(s)",
    );
    expect(await screen.findByTestId("build-card-shorekeeper")).toBeInTheDocument();
    expect(mockOnEchoesChanged).toHaveBeenCalledWith(SAMPLE_ECHOES);
  });

  it("switches cleanly between Mes Persos & Scan, Équipes & Simulateur, and Planificateur ToA sub-tabs", async () => {
    const user = userEvent.setup();
    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    const subtabRoster = screen.getByTestId("roster-subtab-roster");
    const subtabTeams = screen.getByTestId("roster-subtab-teams");
    const subtabToa = screen.getByTestId("roster-subtab-toa");

    // Defaults to Mes Persos & Scan (ToA planner and Team Simulator stay out of sight)
    expect(subtabRoster).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText(/Mes Résonateurs \(Builds sauvegardés\)/)).toBeInTheDocument();
    expect(screen.queryByTestId("team-echo-allocator-panel")).not.toBeInTheDocument();
    expect(screen.queryByTestId("toa-vigor-planner-section")).not.toBeInTheDocument();

    // Switch to Équipes & Simulateur
    await user.click(subtabTeams);
    expect(subtabTeams).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("team-echo-allocator-panel")).toBeInTheDocument();
    expect(screen.queryByTestId("toa-vigor-planner-section")).not.toBeInTheDocument();

    // Switch to Planificateur ToA
    await user.click(subtabToa);
    expect(subtabToa).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("toa-vigor-planner-section")).toBeInTheDocument();
    expect(screen.queryByTestId("team-echo-allocator-panel")).not.toBeInTheDocument();
  });

  it("displays Forte levels and bonus nodes on saved build cards, persists on save, hydrates on edit, and renders resonator_forte scanner output", async () => {
    const user = userEvent.setup();
    let storedBuilds: SavedResonatorBuild[] = [];

    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockImplementation(async () => [...storedBuilds]);
    const mockUpsertBuild = vi
      .fn<(build: SavedResonatorBuild) => Promise<void>>()
      .mockImplementation(async (build) => {
        storedBuilds = [...storedBuilds.filter((item) => item.id !== build.id), build];
      });
    const mockScanOnce = vi.fn().mockImplementation(async () => {
      const scannedBuild: SavedResonatorBuild = {
        id: "build-cantarella",
        resonator_id: "cantarella",
        level: 90,
        sequence_node: 1,
        weapon_id: "stellar_symphony",
        weapon_rank: 1,
        weapon_level: 90,
        forte_levels: [8, 10, 10, 9, 7],
        forte_bonus_nodes_unlocked: 10,
        updated_at: "2026-12-03T15:00:00Z",
      };
      storedBuilds = [...storedBuilds.filter((item) => item.id !== scannedBuild.id), scannedBuild];
      return {
        scanned: {
          source_screen: "resonator_forte",
          resonator_id: "cantarella",
          resonator_name: "Cantarella",
          resonator_level: null,
          sequence: null,
          weapon_id: null,
          weapon_name: null,
          weapon_level: null,
          weapon_rank: null,
          forte_levels: [8, 10, 10, 9, 7] as [number, number, number, number, number],
          forte_bonus_nodes_unlocked: 10,
          warnings: [],
        },
        saved_build: scannedBuild,
        updated: true,
      };
    });

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={mockListBuilds}
        onUpsertResonatorBuild={mockUpsertBuild}
        onListTeams={vi.fn().mockResolvedValue([])}
        onScanScreenRosterOnce={mockScanOnce}
      />,
    );

    // 1. Edit the 5 Forte levels + bonus nodes and save
    await user.selectOptions(screen.getByLabelText("Résonateur"), "phrolova");
    await user.selectOptions(screen.getByLabelText("Normal"), "10");
    await user.selectOptions(screen.getByLabelText("Compétence"), "10");
    await user.selectOptions(screen.getByLabelText("Forte"), "10");
    await user.selectOptions(screen.getByLabelText("Libération"), "9");
    await user.selectOptions(screen.getByLabelText("Intro"), "8");
    await user.selectOptions(screen.getByLabelText("Nœuds bonus"), "9");

    await user.click(screen.getByRole("button", { name: "Enregistrer le build" }));

    await waitFor(() => {
      expect(mockUpsertBuild).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "build-phrolova",
          resonator_id: "phrolova",
          forte_levels: [10, 10, 10, 9, 8],
          forte_bonus_nodes_unlocked: 9,
        }),
      );
    });

    // 2. Saved build card displays Forte badge
    const card = await screen.findByTestId("build-card-phrolova");
    expect(within(card).getByTestId("build-forte-badge-phrolova")).toHaveTextContent(
      "Forte 10/10/10/9/8 · 9/10 nœuds",
    );

    // 3. Clicking Modifier re-hydrates the Forte fields from the saved build
    await user.selectOptions(screen.getByLabelText("Normal"), "1");
    await user.selectOptions(screen.getByLabelText("Nœuds bonus"), "0");
    await user.click(within(card).getByRole("button", { name: "Modifier" }));
    expect(screen.getByLabelText("Normal")).toHaveValue("10");
    expect(screen.getByLabelText("Compétence")).toHaveValue("10");
    expect(screen.getByLabelText("Forte")).toHaveValue("10");
    expect(screen.getByLabelText("Libération")).toHaveValue("9");
    expect(screen.getByLabelText("Intro")).toHaveValue("8");
    expect(screen.getByLabelText("Nœuds bonus")).toHaveValue("9");

    // 4. Scanner resonator_forte renders badge, summary, and linked saved_build Forte badge
    await user.click(screen.getByRole("button", { name: "Scanner écran Perso / Arme" }));
    const summaryBox = await screen.findByTestId("roster-last-scan-summary");
    expect(summaryBox).toHaveTextContent("Forte (Compétences & Nœuds)");
    expect(summaryBox).toHaveTextContent("Forte 8/10/10/9/7 · 10/10 nœuds");
    expect(screen.getByTestId("roster-last-scan-forte-badge")).toHaveTextContent(
      "Forte 8/10/10/9/7 · 10/10 nœuds",
    );
    expect(await screen.findByTestId("build-forte-badge-cantarella")).toHaveTextContent(
      "Forte 8/10/10/9/7 · 10/10 nœuds",
    );
  });

  it("filters weapon dropdown by resonator.weapon_type, respects element-compatible Outros & per-member RES, preserves Basic/Heavy/Skill/Lib buffs, and uses 2-step team delete", async () => {
    const user = userEvent.setup();
    let storedTeams: SavedTeam[] = [
      {
        id: "team-jinhsi-zhezhi",
        name: "Jinhsi Zhezhi",
        member_ids: ["jinhsi", "zhezhi", "shorekeeper"],
        target_rotation_secs: 25,
        updated_at: "2026-12-08T10:00:00Z",
      },
    ];

    const customCatalog: StaticCatalogResponse = {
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
          skill_multipliers: { incarnation_epiphany_skill: 12.0 },
        },
        {
          id: "zhezhi",
          name: "Zhezhi",
          element: "Glacio",
          rarity: 5,
          weapon_type: "Rectifier",
          base_stats_lvl90: {
            id: "zhezhi",
            name: "Zhezhi",
            element: "Glacio",
            level: 90,
            base_atk: 375,
            base_hp: 12250,
            base_def: 1197,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { manifestation_skill: 3.3 },
          outro_is_teamwide: false,
          outro_buff_note: "+20% Glacio / +25% Skill Amp",
          outro_buffs: {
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
            elemental_amp: 0.2,
            skill_amp: 0.25,
            def_ignore: 0,
            res_shred: 0,
          },
        },
        {
          ...SAMPLE_CATALOG.resonators[2],
          weapon_type: "Rectifier",
          outro_is_teamwide: true,
          outro_buff_note: "+12.5% CR / +15% All-DMG Amp",
          outro_buffs: {
            atk_pct: 0,
            flat_atk: 0,
            hp_pct: 0,
            flat_hp: 0,
            def_pct: 0,
            flat_def: 0,
            crit_rate: 0.125,
            crit_dmg: 0,
            energy_regen: 0,
            elemental_dmg_bonus: 0,
            basic_dmg_bonus: 0,
            heavy_dmg_bonus: 0,
            skill_dmg_bonus: 0,
            liberation_dmg_bonus: 0,
            amplification_bonus: 0.15,
            def_ignore: 0,
            res_shred: 0,
          },
        },
      ],
      weapons: [
        ...SAMPLE_CATALOG.weapons,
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
      toa_floors: [
        {
          id: "mixed-res-floor",
          cycle_id: "2026-12",
          tower: "Hazard Tower",
          floor: 1,
          boss_name: "Mixed RES Boss",
          enemy_level: 100,
          total_hp: 2500000,
          three_star_time_limit_secs: 120,
          resistances: { Spectro: 0.1, Glacio: 0.4 },
          stage_buffs: {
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
            basic_dmg_bonus: 0.15,
            heavy_dmg_bonus: 0.2,
            skill_dmg_bonus: 0.25,
            liberation_dmg_bonus: 0.3,
            amplification_bonus: 0,
            def_ignore: 0,
            res_shred: 0.05,
          },
        },
      ],
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue({
        rotation_name: "Jinhsi Zhezhi",
        duration_secs: 25,
        total_damage: 1000000,
        team_dps: 40000,
        member_contributions: [],
        step_breakdown: [],
        er_alerts: [],
        clearability: null,
      });
    const mockDeleteTeam = vi
      .fn<(id: string) => Promise<boolean>>()
      .mockImplementation(async (id) => {
        storedTeams = storedTeams.filter((t) => t.id !== id);
        return true;
      });
    const mockRuntimeStatus = vi.fn().mockResolvedValue({
      telemetry_running: false,
      active_watch_scanner: "roster",
      latest_overlay_snapshot: null,
    });

    render(
      <TeamsRosterPage
        catalog={customCatalog}
        echoes={[]}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockImplementation(async () => [...storedTeams])}
        onDeleteTeam={mockDeleteTeam}
        onEvaluateTeamRotation={mockEvaluate}
        onGetRuntimeStatus={mockRuntimeStatus}
      />,
    );

    // Weapon dropdown in Build form filters strictly to Broadblade for Jinhsi
    const weaponSelect = screen.getByLabelText("Arme") as HTMLSelectElement;
    const jinhsiWeaponValues = Array.from(weaponSelect.options).map((o) => o.value);
    expect(jinhsiWeaponValues).toEqual(["", "ages_of_harvest"]);
    expect(weaponSelect.value).toBe("ages_of_harvest");

    // RosterScannerSection hydrates active Watch & Scan state from getRuntimeStatus
    expect(await screen.findByTestId("roster-watch-active-badge")).toHaveTextContent(
      "Watch & Scan actif",
    );

    // Switch to Teams tab
    await user.click(screen.getByTestId("roster-subtab-teams"));
    expect(screen.getByLabelText("Basic DMG %")).toHaveValue(15);
    expect(screen.getByLabelText("Heavy DMG %")).toHaveValue(20);
    expect(screen.getByLabelText("Skill DMG %")).toHaveValue(25);
    expect(screen.getByLabelText("Liberation DMG %")).toHaveValue(30);

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });

    const simInput = mockEvaluate.mock.calls[0][0];
    const jinhsiStep = simInput.steps.find((s) => s.resonator_id === "jinhsi");
    const zhezhiStep = simInput.steps.find((s) => s.resonator_id === "zhezhi");
    expect(jinhsiStep).toBeDefined();
    expect(zhezhiStep).toBeDefined();

    // Distinct stage buffs preserved without collapsing
    expect(jinhsiStep?.step_buffs.basic_dmg_bonus).toBeCloseTo(0.15);
    expect(jinhsiStep?.step_buffs.heavy_dmg_bonus).toBeCloseTo(0.2);
    expect(jinhsiStep?.step_buffs.skill_dmg_bonus).toBeCloseTo(0.25);
    expect(jinhsiStep?.step_buffs.liberation_dmg_bonus).toBeCloseTo(0.3);

    // Glacio Zhezhi's elemental_amp (0.2) MUST NOT apply to Spectro Jinhsi, while skill_amp (0.25) DOES apply
    expect(jinhsiStep?.step_buffs.elemental_amp ?? 0).toBeCloseTo(0);
    expect(jinhsiStep?.step_buffs.skill_amp).toBeCloseTo(0.25);

    // Per-member elemental RES: Jinhsi (Spectro 0.1) keeps 0.05 shred; Zhezhi (Glacio 0.4) gets 0.05 + (0.1 - 0.4) = -0.25
    expect(jinhsiStep?.step_buffs.res_shred).toBeCloseTo(0.05);
    expect(zhezhiStep?.step_buffs.res_shred).toBeCloseTo(-0.25);

    // 2-step confirm/cancel on saved team delete
    const teamCard = await screen.findByTestId("team-card-team-jinhsi-zhezhi");
    await user.click(
      within(teamCard).getByRole("button", { name: "Supprimer l'équipe Jinhsi Zhezhi" }),
    );
    expect(mockDeleteTeam).not.toHaveBeenCalled();
    await user.click(
      within(teamCard).getByRole("button", {
        name: "Annuler la suppression de l'équipe Jinhsi Zhezhi",
      }),
    );
    expect(mockDeleteTeam).not.toHaveBeenCalled();
    await user.click(
      within(teamCard).getByRole("button", { name: "Supprimer l'équipe Jinhsi Zhezhi" }),
    );
    await user.click(
      within(teamCard).getByRole("button", {
        name: "Confirmer la suppression de l'équipe Jinhsi Zhezhi",
      }),
    );
    await waitFor(() => {
      expect(mockDeleteTeam).toHaveBeenCalledWith("team-jinhsi-zhezhi");
    });
  });

  it("supports picking 1-3 individual Resonators (solo/duo) in ToaVigorPlannerSection and rolls back state if saveToaVigorPlan fails", async () => {
    const user = userEvent.setup();
    let persistedPlan: ToaVigorPlan = { include_extended_hazard: false, assignments: [] };
    const buildResponse = (plan: ToaVigorPlan): ToaVigorPlanResponse => ({
      plan,
      evaluation: {
        slots: [
          {
            slot_id: "resonant_f1",
            wing: "Resonant",
            floor: 1,
            label: "Resonant Tower — Floor 1",
            vigor_cost: 1,
            max_crests: 3,
            resistant_elements: [],
          },
        ],
        resonator_usage: plan.assignments.flatMap((a) =>
          a.resonator_ids.map((id) => ({
            resonator_id: id,
            vigor_used: 1,
            vigor_remaining: 9,
            over_budget: false,
            assigned_slots: [a.slot_id],
          })),
        ),
        over_budget_resonators: [],
        resistance_conflicts: [],
        total_expected_crests: plan.assignments.length * 3,
        max_possible_crests: 3,
        is_valid: true,
      },
    });

    const mockGetPlan = vi.fn().mockImplementation(async () => buildResponse(persistedPlan));
    const mockSavePlan = vi
      .fn<(plan: ToaVigorPlan) => Promise<ToaVigorPlanResponse>>()
      .mockImplementationOnce(async (plan) => {
        persistedPlan = plan;
        return buildResponse(plan);
      })
      .mockRejectedValueOnce({ code: "DB_ERROR", message: "disk full" });

    render(
      <TeamsRosterPage
        initialSubTab="toa"
        catalog={SAMPLE_CATALOG}
        echoes={[]}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onGetToaVigorPlan={mockGetPlan}
        onSaveToaVigorPlan={mockSavePlan}
      />,
    );

    const planner = await screen.findByTestId("toa-vigor-planner-section");
    const addSelect = await within(planner).findByTestId("toa-slot-add-resonator-resonant_f1");

    // Pick 1 Resonator (Solo F1 clear!)
    await user.selectOptions(addSelect, "phrolova");
    await waitFor(() => {
      expect(mockSavePlan).toHaveBeenCalledWith(
        expect.objectContaining({
          assignments: [
            expect.objectContaining({
              slot_id: "resonant_f1",
              team_id: null,
              resonator_ids: ["phrolova"],
            }),
          ],
        }),
      );
    });
    expect(within(planner).getByTestId("toa-slot-member-resonant_f1-phrolova")).toBeInTheDocument();

    // Try adding a 2nd Resonator when saveToaVigorPlan fails -> rolls back to solo Phrolova and shows error
    await user.selectOptions(
      within(planner).getByTestId("toa-slot-add-resonator-resonant_f1"),
      "cantarella",
    );
    expect(await within(planner).findByTestId("toa-vigor-error")).toHaveTextContent("disk full");
    expect(
      within(planner).queryByTestId("toa-slot-member-resonant_f1-cantarella"),
    ).not.toBeInTheDocument();
    expect(within(planner).getByTestId("toa-slot-member-resonant_f1-phrolova")).toBeInTheDocument();
  });

  it("enables Negative Statuses in Team Simulator, auto-detects synergies, passes floor-element RES in negative_status_procs, and renders team-negative-status-summary with Havoc Bane -12% DEF", async () => {
    const user = userEvent.setup();
    const catalogWithSynergies: StaticCatalogResponse = {
      ...SAMPLE_CATALOG,
      resonators: [
        ...SAMPLE_CATALOG.resonators,
        {
          id: "phoebe",
          name: "Phoebe",
          element: "Spectro",
          rarity: 5,
          base_stats_lvl90: {
            id: "phoebe",
            name: "Phoebe",
            element: "Spectro",
            level: 90,
            base_atk: 412,
            base_hp: 10800,
            base_def: 1200,
            base_crit_rate: 0.05,
            base_crit_dmg: 1.5,
            base_energy_regen: 1.0,
          },
          skill_multipliers: { absolution_heavy: 6.5 },
        },
      ],
    };

    const mockSummary: RotationSummary = {
      rotation_name: "Équipe Principale",
      duration_secs: 25,
      total_damage: 1_250_000,
      team_dps: 50_000,
      member_contributions: [
        {
          resonator_id: "phrolova",
          total_damage: 1_000_000,
          dps: 40_000,
          share_pct: 80,
          energy_regen: 1.25,
          min_energy_regen: 1.2,
        },
      ],
      step_breakdown: [],
      er_alerts: [],
      clearability: null,
      negative_status_total_damage: 125_000,
      negative_status_dps: 5_000,
      havoc_bane_def_reduction_pct: 12,
      negative_status_breakdown: [
        {
          kind: "HavocBane",
          stacks: 6,
          ticks: 2,
          damage_per_tick: 62_500,
          total_damage: 125_000,
          dps: 5_000,
          def_reduction_applied: 0.12,
        },
      ],
    };

    const mockEvaluate = vi
      .fn<(input: TeamRotationInput) => Promise<RotationSummary>>()
      .mockResolvedValue(mockSummary);

    render(
      <TeamsRosterPage
        initialSubTab="teams"
        catalog={catalogWithSynergies}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onEvaluateTeamRotation={mockEvaluate}
      />,
    );

    // Default team (Phrolova / Cantarella / Shorekeeper) has no negative status synergy -> unchecked
    const toggle = screen.getByTestId("team-negative-status-toggle");
    expect(toggle).not.toBeChecked();

    // Manually enable and pick HavocBane + 25% status amplification
    await user.click(toggle);
    expect(toggle).toBeChecked();

    await user.selectOptions(screen.getByTestId("team-negative-status-kind"), "HavocBane");
    expect(screen.getByTestId("team-negative-status-stacks")).toHaveValue(6);
    expect(screen.getByTestId("team-negative-status-ticks")).toHaveValue(2);

    const ampInput = screen.getByTestId("team-negative-status-amp");
    await user.clear(ampInput);
    await user.type(ampInput, "25");

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));

    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(1);
    });

    const firstCall = mockEvaluate.mock.calls[0][0];
    expect(firstCall.negative_status_procs).toEqual([
      {
        kind: "HavocBane",
        applicator_level: 90,
        stacks: 6,
        ticks: 2,
        status_amplification: 0.25,
        enemy_resistance: 0.1,
      },
    ]);

    const statusSummary = await screen.findByTestId("team-negative-status-summary");
    expect(statusSummary).toHaveTextContent("Statuts Négatifs");
    expect(statusSummary).toHaveTextContent("125,000");
    expect(statusSummary).toHaveTextContent("5,000.0 DPS");
    expect(statusSummary).toHaveTextContent("10.0%");
    expect(statusSummary).toHaveTextContent("-12% DEF équipe");

    // Switching Slot 2 to Phoebe auto-detects Spectro Frazzle (10 stacks / 6 ticks) and uses Hazard F4 Spectro RES (0.4)
    await user.selectOptions(screen.getByLabelText("Slot 2 (Sub-DPS)"), "phoebe");
    expect(screen.getByTestId("team-negative-status-toggle")).toBeChecked();
    expect(screen.getByTestId("team-negative-status-kind")).toHaveValue("SpectroFrazzle");
    expect(screen.getByTestId("team-negative-status-stacks")).toHaveValue(10);
    expect(screen.getByTestId("team-negative-status-ticks")).toHaveValue(6);
    expect(screen.getByTestId("team-negative-status-synergy")).toHaveTextContent(/Spectro Frazzle/);

    await user.click(screen.getByRole("button", { name: "Simuler DPS de l'Équipe" }));
    await waitFor(() => {
      expect(mockEvaluate).toHaveBeenCalledTimes(2);
    });

    const secondCall = mockEvaluate.mock.calls[1][0];
    expect(secondCall.negative_status_procs).toEqual([
      {
        kind: "SpectroFrazzle",
        applicator_level: 90,
        stacks: 10,
        ticks: 6,
        status_amplification: 0.25,
        enemy_resistance: 0.4,
      },
    ]);
  });

  it("opens ToA Cycle Manager drawer, pastes JSON to invoke onImportToaCycleJson, updates simulator floors, and invokes onResetToaCycle", async () => {
    const user = userEvent.setup();
    const importedFloors: ToaFloorDefinition[] = [
      {
        id: "custom-hazard-1",
        cycle_id: "2027-01",
        tower: "Hazard Tower",
        floor: 1,
        boss_name: "Lorelei Custom Boss",
        enemy_level: 100,
        total_hp: 3_600_000,
        three_star_time_limit_secs: 120,
        resistances: { Havoc: 0.4, Spectro: 0.1 },
        stage_buff_note: "Custom Cycle Buff",
      },
    ];
    const customJson = JSON.stringify(importedFloors);

    const mockImportToaCycle = vi
      .fn<(jsonPayload: string) => Promise<ToaFloorDefinition[]>>()
      .mockResolvedValue(importedFloors);
    const mockResetToaCycle = vi
      .fn<() => Promise<ToaFloorDefinition[]>>()
      .mockResolvedValue(SAMPLE_CATALOG.toa_floors);
    const mockGetToaPlan = vi.fn().mockRejectedValue({
      code: "TAURI_UNAVAILABLE",
      message: "offline",
    });

    render(
      <TeamsRosterPage
        initialSubTab="toa"
        catalog={SAMPLE_CATALOG}
        echoes={[]}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onGetToaVigorPlan={mockGetToaPlan}
        onImportToaCycleJson={mockImportToaCycle}
        onResetToaCycle={mockResetToaCycle}
      />,
    );

    const cycleManager = await screen.findByTestId("toa-cycle-manager");
    expect(within(cycleManager).getByTestId("toa-cycle-active-badge")).toHaveTextContent(
      "Cycle intégré · 2 étages",
    );
    expect(within(cycleManager).queryByTestId("reset-toa-cycle-btn")).not.toBeInTheDocument();

    // Open the collapsible drawer
    await user.click(within(cycleManager).getByText("Mettre à jour le cycle ToA (JSON)"));

    const jsonInput = within(cycleManager).getByTestId("toa-cycle-json-input");
    await user.click(jsonInput);
    await user.paste(customJson);

    await user.click(within(cycleManager).getByTestId("import-toa-cycle-btn"));

    await waitFor(() => {
      expect(mockImportToaCycle).toHaveBeenCalledWith(customJson);
    });

    expect(within(cycleManager).getByTestId("toa-cycle-active-badge")).toHaveTextContent(
      "Cycle personnalisé actif",
    );
    expect(within(cycleManager).getByTestId("reset-toa-cycle-btn")).toBeInTheDocument();

    // Switch to Teams Simulator tab -> ToA floor dropdown immediately reflects the imported cycle!
    await user.click(screen.getByTestId("roster-subtab-teams"));
    const floorSelect = screen.getByLabelText("Étage Tower of Adversity (3★)") as HTMLSelectElement;
    expect(floorSelect.options[0]?.textContent).toContain("Lorelei Custom Boss");

    // Switch back to ToA tab and click Réinitialiser (défaut)
    await user.click(screen.getByTestId("roster-subtab-toa"));
    const refreshedManager = await screen.findByTestId("toa-cycle-manager");
    await user.click(within(refreshedManager).getByText("Mettre à jour le cycle ToA (JSON)"));
    await user.click(within(refreshedManager).getByTestId("reset-toa-cycle-btn"));

    await waitFor(() => {
      expect(mockResetToaCycle).toHaveBeenCalledTimes(1);
    });
    expect(within(refreshedManager).getByTestId("toa-cycle-active-badge")).toHaveTextContent(
      "Cycle intégré · 2 étages",
    );
  });

  it("opens the Armes & Ressources sub-tab and wires owned weapons & account resources callbacks", async () => {
    const user = userEvent.setup();
    const mockListOwnedWeapons = vi.fn().mockResolvedValue([
      {
        id: "ow-1",
        weapon_id: "lethean_elegy",
        level: 90,
        rank: 1,
        equipped_by_resonator: "phrolova",
        locked: false,
        updated_at: "2026-12-09T12:00:00Z",
      },
    ]);
    const mockGetAccountResources = vi.fn().mockResolvedValue({
      mode: "quick" as const,
      shell_credits: 500_000,
      resonator_exp: 50,
      weapon_exp: 20,
      echo_exp: 100,
      premium_tuners: 400,
      crystal_solvents: 5,
      generic_forgery_gold: 12,
      generic_weekly_boss_mats: 4,
      forgery_gold_by_weapon_type: {},
      weekly_boss_mats_by_key: {},
      overworld_boss_mats_by_key: {},
      ascension_flowers_by_key: {},
      updated_at: "2026-12-09T12:00:00Z",
    });

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onListOwnedWeapons={mockListOwnedWeapons}
        onGetAccountResources={mockGetAccountResources}
      />,
    );

    // Default sub-tab remains "roster"
    expect(screen.getByTestId("roster-subtab-roster")).toHaveAttribute("aria-selected", "true");

    // Switch to Armes & Ressources sub-tab
    const accountTab = screen.getByTestId("roster-subtab-account");
    expect(accountTab).toHaveTextContent("Armes & Ressources");
    await user.click(accountTab);

    expect(accountTab).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("account-inventory-section")).toBeInTheDocument();
    expect(await screen.findByTestId("owned-weapon-card-ow-1")).toHaveTextContent("Lethean Elegy");
    expect(screen.getByTestId("account-summary-echoes")).toHaveTextContent(
      String(SAMPLE_ECHOES.length),
    );
    expect(screen.getByLabelText("Shell Credits")).toHaveValue(500_000);
  });

  it("opens the Recommandations Teams sub-tab, runs account recommendations, and saves a recommended team with toast", async () => {
    const user = userEvent.setup();
    let storedTeams: SavedTeam[] = [];

    const initialBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 0,
        weapon_id: "lethean_elegy",
        weapon_rank: 1,
        updated_at: "2026-12-09T12:00:00Z",
      },
      {
        id: "build-cantarella",
        resonator_id: "cantarella",
        level: 90,
        sequence_node: 0,
        weapon_id: "stellar_symphony",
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

    const sampleRecommendations: AccountTeamRecommendations = {
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      sort_by: "current_dps",
      owned_resonator_count: 3,
      owned_weapon_count: 3,
      owned_echo_count: 3,
      evaluated_candidates: 1,
      best_team: {
        team_key: "phrolova|cantarella|shorekeeper",
        suggested_name: "Phrolova Havoc Core",
        members: [
          {
            resonator_id: "phrolova",
            resonator_name: "Phrolova",
            element: "Havoc",
            role: "Main DPS",
            level: 90,
            sequence_node: 0,
            assigned_owned_weapon_id: "ow-1",
            assigned_weapon_id: "lethean_elegy",
            assigned_weapon_name: "Lethean Elegy",
            assigned_weapon_level: 90,
            assigned_weapon_rank: 1,
            assigned_echo_ids: ["echo-phro-1", "echo-phro-2"],
            assigned_sonata_summary: "Midnight Veil (2pc)",
            current_dps: 45_000,
            current_dps_share_pct: 72.0,
            potential_dps: 50_000,
            effective_er_pct: 120,
            required_er_pct: 120,
            er_deficit_pct: 0,
          },
          {
            resonator_id: "cantarella",
            resonator_name: "Cantarella",
            element: "Havoc",
            role: "Sub-DPS",
            level: 90,
            sequence_node: 0,
            assigned_owned_weapon_id: "ow-2",
            assigned_weapon_id: "stellar_symphony",
            assigned_weapon_name: "Stellar Symphony",
            assigned_weapon_level: 90,
            assigned_weapon_rank: 1,
            assigned_echo_ids: [],
            assigned_sonata_summary: "Aucun set complet",
            current_dps: 14_000,
            current_dps_share_pct: 22.4,
            potential_dps: 16_000,
            effective_er_pct: 135,
            required_er_pct: 130,
            er_deficit_pct: 0,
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
            assigned_echo_ids: ["echo-sk-1"],
            assigned_sonata_summary: "Rejuvenating Glow (2pc)",
            current_dps: 3_500,
            current_dps_share_pct: 5.6,
            potential_dps: 4_000,
            effective_er_pct: 250,
            required_er_pct: 250,
            er_deficit_pct: 0,
          },
        ],
        rotation_style: "standard",
        effective_quickswap_active: false,
        rotation_secs: 24.5,
        current_dps: 62_500,
        potential_dps: 70_000,
        potential_upside_pct: 12.0,
        negative_status_damage: 0,
        synergy_reasons: ["Cantarella Outro +20% Havoc / +25% Skill Amp"],
        er_warnings: [],
        elements: ["Havoc", "Spectro"],
      },
      top_teams: [],
      disjoint_teams: [],
      disjoint_total_current_dps: 62_500,
      disjoint_total_potential_dps: 70_000,
      unused_owned_resonator_ids: [],
      warnings: [],
    };

    const mockListTeams = vi
      .fn<() => Promise<SavedTeam[]>>()
      .mockImplementation(async () => [...storedTeams]);
    const mockUpsertTeam = vi
      .fn<(team: SavedTeam) => Promise<void>>()
      .mockImplementation(async (team) => {
        storedTeams = [...storedTeams.filter((t) => t.id !== team.id), team];
      });
    const mockRecommend = vi
      .fn<(request: AccountTeamRecommendationRequest) => Promise<AccountTeamRecommendations>>()
      .mockResolvedValue(sampleRecommendations);
    const mockNotify = vi.fn();

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue(initialBuilds)}
        onListTeams={mockListTeams}
        onUpsertTeam={mockUpsertTeam}
        onRecommendAccountTeams={mockRecommend}
        onNotify={mockNotify}
      />,
    );

    // Default sub-tab remains "roster"
    expect(screen.getByTestId("roster-subtab-roster")).toHaveAttribute("aria-selected", "true");

    // Wait for builds to hydrate so auto-run triggers on tab switch
    await screen.findByTestId("build-card-phrolova");

    const recommenderTab = screen.getByTestId("roster-subtab-recommender");
    expect(recommenderTab).toHaveTextContent("Recommandations Teams");
    await user.click(recommenderTab);

    expect(recommenderTab).toHaveAttribute("aria-selected", "true");
    expect(await screen.findByTestId("account-team-recommender-section")).toBeInTheDocument();

    await waitFor(() => {
      expect(mockRecommend).toHaveBeenCalledTimes(1);
    });

    const saveBtn = await screen.findByTestId("save-best-team-btn");
    await user.click(saveBtn);

    await waitFor(() => {
      expect(mockUpsertTeam).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "team-phrolova-havoc-core",
          name: "Phrolova Havoc Core",
          member_ids: ["phrolova", "cantarella", "shorekeeper"],
          target_rotation_secs: 24.5,
        }),
      );
    });

    expect(mockNotify).toHaveBeenCalledWith(
      expect.objectContaining({
        tone: "success",
        title: "Équipe recommandée sauvegardée",
      }),
    );

    // Saved team count in subtab updates after refreshTeams()
    await waitFor(() => {
      expect(screen.getByTestId("roster-subtab-teams")).toHaveTextContent("(1)");
    });
  });

  it("wires Account checklist CTAs and Recommender 1-click Roadmap Focus & Equip Echoes bridges", async () => {
    const user = userEvent.setup();
    const mockOpenRoadmap = vi.fn<(focusMemberIds?: string[], focusTeamName?: string) => void>();
    const mockEquipTeam = vi
      .fn<(assignments: TeamEquipAssignment[]) => Promise<number>>()
      .mockResolvedValue(3);
    const mockRecommend = vi.fn().mockResolvedValue({
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      sort_by: "current_dps",
      owned_resonator_count: 3,
      owned_weapon_count: 3,
      owned_echo_count: 3,
      evaluated_candidates: 1,
      best_team: {
        team_key: "phrolova|cantarella|shorekeeper",
        suggested_name: "Phrolova Havoc Core",
        members: [
          {
            resonator_id: "phrolova",
            resonator_name: "Phrolova",
            element: "Havoc",
            role: "Main DPS",
            level: 90,
            sequence_node: 0,
            assigned_owned_weapon_id: "ow-1",
            assigned_weapon_id: "lethean_elegy",
            assigned_weapon_name: "Lethean Elegy",
            assigned_weapon_level: 90,
            assigned_weapon_rank: 1,
            assigned_echo_ids: ["echo-phro-1", "echo-phro-2"],
            assigned_sonata_summary: "Midnight Veil (2pc)",
            current_dps: 45_000,
            current_dps_share_pct: 72.0,
            potential_dps: 50_000,
            effective_er_pct: 120,
            required_er_pct: 120,
            er_deficit_pct: 0,
          },
          {
            resonator_id: "cantarella",
            resonator_name: "Cantarella",
            element: "Havoc",
            role: "Sub-DPS",
            level: 90,
            sequence_node: 0,
            assigned_owned_weapon_id: "ow-2",
            assigned_weapon_id: "stellar_symphony",
            assigned_weapon_name: "Stellar Symphony",
            assigned_weapon_level: 90,
            assigned_weapon_rank: 1,
            assigned_echo_ids: [],
            assigned_sonata_summary: "Aucun set complet",
            current_dps: 14_000,
            current_dps_share_pct: 22.4,
            potential_dps: 16_000,
            effective_er_pct: 135,
            required_er_pct: 130,
            er_deficit_pct: 0,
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
            assigned_echo_ids: ["echo-sk-1"],
            assigned_sonata_summary: "Rejuvenating Glow (2pc)",
            current_dps: 3_500,
            current_dps_share_pct: 5.6,
            potential_dps: 4_000,
            effective_er_pct: 250,
            required_er_pct: 250,
            er_deficit_pct: 0,
          },
        ],
        rotation_style: "standard",
        effective_quickswap_active: false,
        rotation_secs: 24.5,
        current_dps: 62_500,
        potential_dps: 70_000,
        potential_upside_pct: 12.0,
        negative_status_damage: 0,
        synergy_reasons: [],
        er_warnings: [],
        elements: ["Havoc", "Spectro"],
      },
      top_teams: [],
      disjoint_teams: [],
      disjoint_total_current_dps: 62_500,
      disjoint_total_potential_dps: 70_000,
      unused_owned_resonator_ids: [],
      warnings: [],
    });

    render(
      <TeamsRosterPage
        initialSubTab="account"
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={vi.fn().mockResolvedValue([
          {
            id: "build-phrolova",
            resonator_id: "phrolova",
            level: 90,
            sequence_node: 0,
            weapon_id: "lethean_elegy",
            weapon_rank: 1,
            updated_at: "2026-12-09T12:00:00Z",
          },
        ])}
        onListTeams={vi.fn().mockResolvedValue([])}
        onListEchoes={vi.fn().mockResolvedValue(SAMPLE_ECHOES)}
        onListOwnedWeapons={vi.fn().mockResolvedValue([])}
        onGetAccountResources={vi.fn().mockResolvedValue({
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
        })}
        onRecommendAccountTeams={mockRecommend}
        onEquipTeamEchoLoadouts={mockEquipTeam}
        onOpenAccountRoadmap={mockOpenRoadmap}
      />,
    );

    // 1. Account Phase CTA -> Voir ma Roadmap
    await user.click(await screen.findByTestId("phase-cta-roadmap"));
    expect(mockOpenRoadmap).toHaveBeenCalledWith();

    // 2. Account Phase CTA -> Analyser mes Teams switches to recommender sub-tab
    await user.click(screen.getByTestId("phase-cta-recommender"));
    expect(screen.getByTestId("roster-subtab-recommender")).toHaveAttribute(
      "aria-selected",
      "true",
    );

    // 3. Recommender 1-click Roadmap Focus forwards member IDs + team name
    await user.click(await screen.findByTestId("roadmap-focus-best-team-btn"));
    expect(mockOpenRoadmap).toHaveBeenLastCalledWith(
      ["phrolova", "cantarella", "shorekeeper"],
      "Phrolova Havoc Core",
    );

    // 4. Recommender 1-click Equip Echoes forwards non-empty assignments
    await user.click(screen.getByTestId("equip-best-team-btn"));
    await waitFor(() => {
      expect(mockEquipTeam).toHaveBeenCalledWith([
        { resonator_id: "phrolova", echo_ids: ["echo-phro-1", "echo-phro-2"] },
        { resonator_id: "shorekeeper", echo_ids: ["echo-sk-1"] },
      ]);
    });
  });

  it("loads and saves rover_nickname via onUpdateCaptureSettings and displays 'Arme non scannée' when weapon_id is null", async () => {
    const user = userEvent.setup();
    let storedBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 90,
        sequence_node: 0,
        weapon_id: null,
        weapon_rank: 1,
        updated_at: "2026-12-09T19:00:00Z",
      },
    ];

    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockImplementation(async () => [...storedBuilds]);
    const mockUpsertBuild = vi
      .fn<(build: SavedResonatorBuild) => Promise<void>>()
      .mockImplementation(async (build) => {
        storedBuilds = [...storedBuilds.filter((item) => item.id !== build.id), build];
      });
    const mockGetCaptureSettings = vi.fn().mockResolvedValue({
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "F7",
        toggle_overlay: "F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
      roi_overrides: {
        stage_timer: null,
        echo_details_panel: null,
        resonator_panel: null,
      },
      rover_nickname: "OldRover",
    });
    const mockUpdateCaptureSettings = vi.fn().mockImplementation(async (settings) => settings);

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={mockListBuilds}
        onUpsertResonatorBuild={mockUpsertBuild}
        onListTeams={vi.fn().mockResolvedValue([])}
        onGetCaptureSettings={mockGetCaptureSettings}
        onUpdateCaptureSettings={mockUpdateCaptureSettings}
      />,
    );

    // 1. Saved build with weapon_id: null renders muted "Arme non scannée" badge
    const buildCard = await screen.findByTestId("build-card-phrolova");
    expect(within(buildCard).getByTestId("build-weapon-unscanned-phrolova")).toHaveTextContent(
      "Arme non scannée",
    );

    // 2. Editing that build keeps the manual weapon selector on "" ("Aucune / Non scannée")
    await user.click(within(buildCard).getByRole("button", { name: "Modifier" }));
    const weaponSelect = screen.getByLabelText("Arme") as HTMLSelectElement;
    expect(weaponSelect.value).toBe("");
    expect(weaponSelect.options[0]?.textContent).toBe("Aucune / Non scannée");

    // Picking a weapon and then switching back to "Aucune / Non scannée" persists weapon_id: null cleanly
    await user.selectOptions(weaponSelect, "lethean_elegy");
    expect(weaponSelect.value).toBe("lethean_elegy");
    await user.selectOptions(weaponSelect, "");
    expect(weaponSelect.value).toBe("");

    await user.click(screen.getByRole("button", { name: "Enregistrer le build" }));
    await waitFor(() => {
      expect(mockUpsertBuild).toHaveBeenCalledWith(
        expect.objectContaining({
          resonator_id: "phrolova",
          weapon_id: null,
        }),
      );
    });

    // 3. Rover nickname input hydrates from CaptureSettings, displays helper hint, and saves trimmed value & null
    const nicknameInput = screen.getByLabelText("Pseudo Rover en jeu (optionnel)");
    await waitFor(() => {
      expect(nicknameInput).toHaveValue("OldRover");
    });
    expect(screen.getByTestId("roster-rover-nickname-hint")).toHaveTextContent(
      /Rover \(Havoc\/Spectro\/Aero\/Electro\)/,
    );
    expect(screen.getByTestId("roster-rover-nickname-hint")).toHaveTextContent(
      /passez 1s sur Aperçu \(Overview\)/,
    );

    await user.clear(nicknameInput);
    await user.type(nicknameInput, "  CrazzyBuilds  ");
    await user.click(screen.getByTestId("roster-rover-nickname-save-btn"));

    await waitFor(() => {
      expect(mockUpdateCaptureSettings).toHaveBeenCalledWith(
        expect.objectContaining({
          rover_nickname: "CrazzyBuilds",
        }),
      );
    });
    expect(await screen.findByTestId("roster-rover-nickname-status")).toHaveTextContent(
      "Pseudo Rover enregistré : « CrazzyBuilds ».",
    );

    // Clearing nickname sends rover_nickname: null
    await user.clear(nicknameInput);
    await user.click(screen.getByTestId("roster-rover-nickname-save-btn"));

    await waitFor(() => {
      expect(mockUpdateCaptureSettings).toHaveBeenLastCalledWith(
        expect.objectContaining({
          rover_nickname: null,
        }),
      );
    });
  });

  it("switches to Tableau Édition Rapide, edits Forte/sequence/weapon inline, highlights dirty row, and saves via onUpsertResonatorBuild", async () => {
    const user = userEvent.setup();
    let storedBuilds: SavedResonatorBuild[] = [
      {
        id: "build-phrolova",
        resonator_id: "phrolova",
        level: 80,
        sequence_node: 0,
        weapon_id: "lethean_elegy",
        weapon_rank: 1,
        weapon_level: 80,
        forte_levels: [6, 6, 8, 6, 1],
        forte_bonus_nodes_unlocked: 4,
        updated_at: "2026-12-09T19:00:00Z",
      },
      {
        id: "build-cantarella",
        resonator_id: "cantarella",
        level: 70,
        sequence_node: 1,
        weapon_id: null,
        weapon_rank: 1,
        weapon_level: 90,
        forte_levels: [1, 1, 1, 1, 1],
        forte_bonus_nodes_unlocked: 0,
        updated_at: "2026-12-09T19:00:00Z",
      },
    ];

    const mockListBuilds = vi
      .fn<() => Promise<SavedResonatorBuild[]>>()
      .mockImplementation(async () => [...storedBuilds]);
    const mockUpsertBuild = vi
      .fn<(build: SavedResonatorBuild) => Promise<void>>()
      .mockImplementation(async (build) => {
        storedBuilds = storedBuilds.map((item) => (item.id === build.id ? build : item));
      });

    render(
      <TeamsRosterPage
        catalog={SAMPLE_CATALOG}
        echoes={SAMPLE_ECHOES}
        onListResonatorBuilds={mockListBuilds}
        onUpsertResonatorBuild={mockUpsertBuild}
        onListTeams={vi.fn().mockResolvedValue([])}
      />,
    );

    // Default view is Vue Cartes
    await screen.findByTestId("saved-builds-list");
    expect(screen.getByTestId("roster-view-cards")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("roster-view-table")).toHaveAttribute("aria-pressed", "false");

    // Switch to Tableau Édition Rapide
    await user.click(screen.getByTestId("roster-view-table"));
    expect(screen.getByTestId("roster-view-table")).toHaveAttribute("aria-pressed", "true");
    expect(screen.queryByTestId("saved-builds-list")).not.toBeInTheDocument();

    const table = await screen.findByTestId("roster-quick-edit-table");
    const phroRow = within(table).getByTestId("quick-edit-row-phrolova");
    const cantaRow = within(table).getByTestId("quick-edit-row-cantarella");

    // Cantarella has no weapon -> weapon Lv and Rank are disabled
    expect(within(cantaRow).getByTestId("quick-edit-weapon-level-cantarella")).toBeDisabled();
    expect(within(cantaRow).getByTestId("quick-edit-weapon-rank-cantarella")).toBeDisabled();

    // Edit Phrolova row inline: Lv 90, S2, Weapon Lv 90 R3, Forte Skill -> 10, Forte -> 10, Nœuds -> 10
    expect(phroRow.className).not.toContain("quick-edit-row--dirty");

    const levelInput = within(phroRow).getByTestId("quick-edit-level-phrolova");
    await user.clear(levelInput);
    await user.type(levelInput, "90");

    await user.selectOptions(within(phroRow).getByTestId("quick-edit-seq-phrolova"), "2");

    const weaponLvInput = within(phroRow).getByTestId("quick-edit-weapon-level-phrolova");
    await user.clear(weaponLvInput);
    await user.type(weaponLvInput, "90");
    await user.selectOptions(within(phroRow).getByTestId("quick-edit-weapon-rank-phrolova"), "3");

    const forteSkillInput = within(phroRow).getByTestId("quick-edit-forte-1-phrolova");
    await user.clear(forteSkillInput);
    await user.type(forteSkillInput, "10");

    const forteCircuitInput = within(phroRow).getByTestId("quick-edit-forte-2-phrolova");
    await user.clear(forteCircuitInput);
    await user.type(forteCircuitInput, "10");

    const nodesInput = within(phroRow).getByTestId("quick-edit-nodes-phrolova");
    await user.clear(nodesInput);
    await user.type(nodesInput, "10");

    // Row is highlighted as dirty
    expect(phroRow.className).toContain("quick-edit-row--dirty");

    // Click Enregistrer on Phrolova row
    await user.click(within(phroRow).getByTestId("quick-edit-save-phrolova"));

    await waitFor(() => {
      expect(mockUpsertBuild).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "build-phrolova",
          resonator_id: "phrolova",
          level: 90,
          sequence_node: 2,
          weapon_id: "lethean_elegy",
          weapon_level: 90,
          weapon_rank: 3,
          forte_levels: [6, 10, 10, 6, 1],
          forte_bonus_nodes_unlocked: 10,
        }),
      );
    });

    expect(await within(phroRow).findByTestId("quick-edit-saved-phrolova")).toHaveTextContent(
      "Enregistré ✓",
    );
    expect(phroRow.className).not.toContain("quick-edit-row--dirty");
  });
});
