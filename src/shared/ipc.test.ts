import { describe, expect, it, vi } from "vitest";
import {
  type ActiveBuffs,
  type CommandInvoker,
  type CompareWeaponsRequest,
  type EstimateRefarmRequest,
  type SavedResonatorBuild,
  type SavedTeam,
  type TeamRotationInput,
  compareWeaponsAb,
  estimateRefarmGains,
  evaluateTeamRotation,
  exportInventoryJson,
  getStaticCatalog,
  importEchoesJson,
  listResonatorBuilds,
  listTeams,
  parseDiscordCardOcr,
  upsertResonatorBuild,
  upsertTeam,
} from "./ipc";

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

describe("Phase 2 typed Tauri IPC client helpers", () => {
  it("dispatches catalog, build, team, and export commands with exact Tauri command names", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const build: SavedResonatorBuild = {
      id: "build-1",
      resonator_id: "jinhsi",
      level: 90,
      sequence_node: 0,
      weapon_id: "ages_of_harvest",
      weapon_rank: 1,
      updated_at: "",
    };
    const team: SavedTeam = {
      id: "team-1",
      name: "Jinhsi Hypercarry",
      member_ids: ["jinhsi"],
      target_rotation_secs: 25,
      updated_at: "",
    };

    await getStaticCatalog(invoker);
    await listResonatorBuilds(invoker);
    await upsertResonatorBuild(build, invoker);
    await listTeams(invoker);
    await upsertTeam(team, invoker);
    await exportInventoryJson(invoker);

    expect(calls).toEqual([
      { cmd: "get_static_catalog", args: undefined },
      { cmd: "list_resonator_builds", args: undefined },
      { cmd: "upsert_resonator_build", args: { build } },
      { cmd: "list_teams", args: undefined },
      { cmd: "upsert_team", args: { team } },
      { cmd: "export_inventory_json", args: undefined },
    ]);
  });

  it("dispatches rotation, A/B weapon, refarm, JSON import, and OCR commands with exact argument keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const resonator = {
      id: "jinhsi",
      name: "Jinhsi",
      element: "Spectro" as const,
      level: 90,
      base_atk: 412.5,
      base_hp: 10825,
      base_def: 1258,
      base_crit_rate: 0.05,
      base_crit_dmg: 1.5,
      base_energy_regen: 1.0,
    };
    const weapon = {
      id: "ages_of_harvest",
      name: "Ages of Harvest",
      base_atk: 587.5,
      atk_pct: 0,
      crit_rate: 0.243,
      crit_dmg: 0,
      energy_regen: 0,
      dmg_bonus: 0.12,
    };
    const step = {
      resonator_id: "jinhsi",
      label: "Illuminous Epiphany",
      damage_kind: "Skill" as const,
      scaling_stat: "Atk" as const,
      skill_multiplier: 12,
      hits: 1,
      flat_damage_bonus: 0,
      step_buffs: EMPTY_BUFFS,
      negative_status: null,
    };
    const enemy = {
      level: 90,
      base_resistance: 0.1,
      resistance_shred: 0,
      def_ignore: 0,
      def_reduction: 0,
    };

    const rotationInput: TeamRotationInput = {
      name: "Test Rotation",
      target_duration_secs: 20,
      members: [{ resonator, weapon, echoes: [], min_energy_regen: 1.2 }],
      steps: [step],
      enemy,
      toa_target: null,
    };
    const compareReq: CompareWeaponsRequest = {
      resonator,
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: null,
        min_energy_regen_bonus: 0,
        resonator_id: null,
        top_n: 3,
      },
      option_a: { label: "A", weapon },
      option_b: { label: "B", weapon },
      steps: [step],
      duration_secs: 20,
      enemy,
      min_energy_regen: 1.0,
    };
    const refarmReq: EstimateRefarmRequest = {
      resonator,
      weapon,
      echo_ids: ["e1"],
      desired_substats: ["CritRate", "CritDmg"],
      steps: [step],
      duration_secs: 20,
      enemy,
    };

    await evaluateTeamRotation(rotationInput, invoker);
    await compareWeaponsAb(compareReq, invoker);
    await estimateRefarmGains(refarmReq, invoker);
    await importEchoesJson('{"echoes":[]}', invoker);
    await parseDiscordCardOcr("Resonator: Jinhsi Lv. 90", invoker);

    expect(calls).toEqual([
      { cmd: "evaluate_team_rotation_cmd", args: { input: rotationInput } },
      { cmd: "compare_weapons_ab", args: { request: compareReq } },
      { cmd: "estimate_refarm_gains_cmd", args: { request: refarmReq } },
      { cmd: "import_echoes_json", args: { raw_json: '{"echoes":[]}' } },
      { cmd: "parse_discord_card_ocr_cmd", args: { raw_text: "Resonator: Jinhsi Lv. 90" } },
    ]);
  });

  it("propagates structured IpcError rejections unchanged", async () => {
    const failingInvoker: CommandInvoker = vi.fn().mockRejectedValue({
      code: "NOT_FOUND",
      message: "echo 'missing' not found in inventory",
    });

    await expect(importEchoesJson("{}", failingInvoker)).rejects.toEqual({
      code: "NOT_FOUND",
      message: "echo 'missing' not found in inventory",
    });
  });
});
