import { invoke } from "@tauri-apps/api/core";

export type Element = "Glacio" | "Fusion" | "Electro" | "Aero" | "Spectro" | "Havoc";

export type EchoCost = "Cost4" | "Cost3" | "Cost1";

export type MainStatKind =
  | "CritRate"
  | "CritDmg"
  | "AtkPct"
  | "HpPct"
  | "DefPct"
  | "HealingBonus"
  | "EnergyRegen"
  | { ElementalDmg: Element };

export type SubstatKind =
  | "CritRate"
  | "CritDmg"
  | "AtkPct"
  | "HpPct"
  | "DefPct"
  | "FlatAtk"
  | "FlatHp"
  | "FlatDef"
  | "EnergyRegen"
  | "BasicDmgPct"
  | "HeavyDmgPct"
  | "SkillDmgPct"
  | "LiberationDmgPct";

export interface SubstatRoll {
  kind: SubstatKind;
  value: number;
}

export interface Echo {
  id: string;
  name: string;
  cost: EchoCost;
  sonata_set: string;
  main_stat_kind: MainStatKind;
  main_stat_value: number;
  substats: SubstatRoll[];
  locked_by_resonator: string | null;
}

export interface EnemyProfile {
  level: number;
  base_resistance: number;
  resistance_shred: number;
  def_ignore: number;
  def_reduction: number;
}

export interface DirectHitInput {
  attacker_level: number;
  total_scaling_stat: number;
  skill_multiplier: number;
  flat_damage_bonus: number;
  elemental_dmg_bonus: number;
  skill_type_dmg_bonus: number;
  amplification_bonus: number;
  crit_rate: number;
  crit_dmg_multiplier: number;
  enemy: EnemyProfile;
}

export interface DamageResult {
  non_crit: number;
  crit: number;
  average: number;
}

export interface IpcError {
  code: string;
  message: string;
}

export interface ToaFloorDefinition {
  id: string;
  cycle_id: string;
  tower: string;
  floor: number;
  boss_name: string;
  enemy_level: number;
  total_hp: number;
  three_star_time_limit_secs: number;
  resistances: Partial<Record<Element, number>>;
}

export interface OptimizerConstraints {
  max_cost: number;
  max_slots: number;
  required_sonata: [string, number] | null;
  min_energy_regen_bonus: number;
  resonator_id: string | null;
  top_n: number;
}

export interface ScoredLoadout {
  echo_ids: string[];
  total_cost: number;
  total_energy_regen_bonus: number;
  score: number;
}

export interface WeakLinkReport {
  echo_id: string;
  slot_index: number;
  current_rv: number;
  max_possible_rv: number;
  upgrade_headroom: number;
}

export interface OptimizeEchoesRequest {
  constraints: OptimizerConstraints;
  desired_substats: SubstatKind[];
}

export interface OptimizeEchoesResponse {
  loadouts: ScoredLoadout[];
  weak_links: WeakLinkReport[];
}

export type CommandInvoker = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

export function isIpcError(value: unknown): value is IpcError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return typeof candidate.code === "string" && typeof candidate.message === "string";
}

export function parseIpcError(err: unknown): IpcError {
  if (isIpcError(err)) {
    return err;
  }
  if (typeof err === "string") {
    try {
      const parsed: unknown = JSON.parse(err);
      if (isIpcError(parsed)) {
        return parsed;
      }
    } catch {
      // Fall through to plain string error wrapper.
    }
    return {
      code: "IPC_ERROR",
      message: err,
    };
  }
  if (err instanceof Error) {
    return {
      code: "IPC_ERROR",
      message: err.message,
    };
  }
  return {
    code: "UNKNOWN_ERROR",
    message: "An unexpected IPC error occurred.",
  };
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function invokeCommand<T>(
  cmd: string,
  args?: Record<string, unknown>,
  customInvoker?: CommandInvoker,
): Promise<T> {
  if (customInvoker) {
    try {
      return await customInvoker<T>(cmd, args);
    } catch (err) {
      throw parseIpcError(err);
    }
  }

  if (!isTauriRuntime()) {
    const unavailable: IpcError = {
      code: "TAURI_UNAVAILABLE",
      message: `Command '${cmd}' requires the Tauri desktop runtime.`,
    };
    throw unavailable;
  }

  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw parseIpcError(err);
  }
}

export function computeDirectDamage(
  input: DirectHitInput,
  invoker?: CommandInvoker,
): Promise<DamageResult> {
  return invokeCommand<DamageResult>("compute_direct_damage", { input }, invoker);
}

export function listEchoes(invoker?: CommandInvoker): Promise<Echo[]> {
  return invokeCommand<Echo[]>("list_echoes", undefined, invoker);
}

export function upsertEcho(echo: Echo, invoker?: CommandInvoker): Promise<void> {
  return invokeCommand<void>("upsert_echo", { echo }, invoker);
}

export function deleteEcho(id: string, invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("delete_echo", { id }, invoker);
}

export function listToaFloors(invoker?: CommandInvoker): Promise<ToaFloorDefinition[]> {
  return invokeCommand<ToaFloorDefinition[]>("list_toa_floors", undefined, invoker);
}

export function optimizeEchoLoadout(
  request: OptimizeEchoesRequest,
  invoker?: CommandInvoker,
): Promise<OptimizeEchoesResponse> {
  return invokeCommand<OptimizeEchoesResponse>("optimize_echo_loadout", { request }, invoker);
}

export function toggleOverlayWindow(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("toggle_overlay_window", undefined, invoker);
}
