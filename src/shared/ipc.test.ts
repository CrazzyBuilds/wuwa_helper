import { describe, expect, it, vi } from "vitest";
import {
  type AccountResources,
  type AccountRoadmapRequest,
  type AccountTeamRecommendationRequest,
  type ActiveBuffs,
  type CaptureSettings,
  type CommandInvoker,
  type CompareWeaponsRequest,
  DEFAULT_HUD_ROIS,
  type DpsOptimizeEchoesRequest,
  type EchoStrategyComparisonInput,
  type EchoTuningAdviceInput,
  type EstimateRefarmRequest,
  type KeyboardLayout,
  type NegativeStatusProcSpec,
  type OfflineBoxImportRequest,
  type OptimizeTeamEchoesRequest,
  type OverlaySettings,
  type OwnedWeapon,
  type RunAnalysisInput,
  SCANNER_ECHO_TOAST_EVENT,
  SCANNER_ROSTER_DETECTED_EVENT,
  SCANNER_WEAPON_DETECTED_EVENT,
  SETTINGS_HOTKEYS_CHANGED_EVENT,
  SETTINGS_OVERLAY_CHANGED_EVENT,
  type SavedResonatorBuild,
  type SavedStageBuffPreset,
  type SavedTeam,
  type StartLiveTelemetryRequest,
  TELEMETRY_RUN_COMPLETED_EVENT,
  TELEMETRY_STATUS_CHANGED_EVENT,
  type TeamEquipAssignment,
  type TeamRotationInput,
  type ToaVigorPlan,
  type WaveplatePriorityRequest,
  adviseEchoTuning,
  analyzeCombatRun,
  compareEchoUpgradeStrategies,
  compareWeaponsAb,
  deleteCombatRun,
  deleteCustomStageBuff,
  deleteOwnedWeapon,
  deleteResonatorBuild,
  deleteTeam,
  equipEchoLoadout,
  equipTeamEchoLoadouts,
  estimateRefarmGains,
  evaluateTeamRotation,
  evaluateWaveplatePriority,
  exportFullProfileJson,
  exportInventoryJson,
  generateAccountRoadmap,
  getAccountResources,
  getCaptureCapabilities,
  getCaptureSettings,
  getCombatRunReport,
  getKeyboardLayout,
  getLocalAssetsStatus,
  getOverlaySettings,
  getOverlayState,
  getRuntimeStatus,
  getStaticCatalog,
  getToaVigorPlan,
  importAccountFromVideoOrFolder,
  importCommunityRosterJson,
  importEchoesJson,
  importFullProfileJson,
  importToaCycleJson,
  listCaptureTargets,
  listCombatRuns,
  listCustomStageBuffs,
  listOwnedWeapons,
  listResonatorBuilds,
  listTeams,
  optimizeEchoesDps,
  optimizeTeamEchoes,
  parseDiscordCardOcr,
  readLocalAssetDataUrl,
  recommendAccountTeams,
  resetToaCycle,
  runDemoTelemetrySimulation,
  saveAccountResources,
  saveOverlayPosition,
  saveToaVigorPlan,
  scanImageBase64DiscordCard,
  scanScreenEchoOnce,
  scanScreenRosterOnce,
  scanScreenWeaponOnce,
  setKeyboardLayout,
  setLocalAssetsDir,
  setOverlayLocked,
  startLiveTelemetry,
  startWatchAndScanEchoes,
  startWatchAndScanRoster,
  startWatchAndScanWeapons,
  stopLiveTelemetry,
  stopWatchAndScanEchoes,
  stopWatchAndScanRoster,
  stopWatchAndScanWeapons,
  syncOwnedWeaponsFromBuilds,
  testCaptureDiagnostics,
  testEchoCaptureDiagnostics,
  testRosterCaptureDiagnostics,
  triageEchoInventory,
  updateCaptureSettings,
  updateCombatRunNote,
  updateOverlaySettings,
  upsertCustomStageBuff,
  upsertOwnedWeapon,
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
    await deleteResonatorBuild(build.id, invoker);
    await listTeams(invoker);
    await upsertTeam(team, invoker);
    await deleteTeam(team.id, invoker);
    await equipEchoLoadout("phrolova", ["e1", "e2", "e3"], invoker);
    await exportInventoryJson(invoker);

    expect(calls).toEqual([
      { cmd: "get_static_catalog", args: undefined },
      { cmd: "list_resonator_builds", args: undefined },
      { cmd: "upsert_resonator_build", args: { build } },
      { cmd: "delete_resonator_build", args: { id: "build-1" } },
      { cmd: "list_teams", args: undefined },
      { cmd: "upsert_team", args: { team } },
      { cmd: "delete_team", args: { id: "team-1" } },
      {
        cmd: "equip_echo_loadout",
        args: { resonator_id: "phrolova", echo_ids: ["e1", "e2", "e3"] },
      },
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

  it("dispatches Phase 3 overlay, telemetry, demo simulation, and scanner commands with exact names and argument keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const analysisInput: RunAnalysisInput = {
      mode: "Toa",
      floor_name: "Hazard Tower Floor 1",
      total_boss_hp: 2_150_000,
      three_star_time_limit_secs: 150,
      theoretical_team_dps: 22_000,
      target_rotation_secs: 25,
      member_names: ["Jinhsi", "Zhezhi", "Shorekeeper"],
      samples: [
        {
          timestamp_ms: 0,
          boss_hp_pct: 100,
          timer_remaining_secs: 150,
          active_slot: 1,
          concerto_pct: 20,
          whiwa_score: null,
          confidence: 0.95,
        },
        {
          timestamp_ms: 30_000,
          boss_hp_pct: 80,
          timer_remaining_secs: 120,
          active_slot: 2,
          concerto_pct: 95,
          whiwa_score: null,
          confidence: 0.95,
        },
      ],
      inputs: [{ timestamp_ms: 10_000, action: { Swap: 2 } }],
    };

    const layout: KeyboardLayout = "Azerty";
    const startTelemetryReq: StartLiveTelemetryRequest = {
      mode: "Toa",
      floor_id: "toa_v1_hazard_f1",
      theoretical_team_dps: 24_000,
      target_rotation_secs: 25,
      member_names: ["Jinhsi", "Zhezhi", "Shorekeeper"],
      auto_mode: true,
      keyboard_layout: layout,
    };

    expect(TELEMETRY_RUN_COMPLETED_EVENT).toBe("telemetry://run-completed");
    expect(TELEMETRY_STATUS_CHANGED_EVENT).toBe("telemetry://status-changed");
    expect(SCANNER_ECHO_TOAST_EVENT).toBe("scanner://echo-toast");
    expect(SETTINGS_HOTKEYS_CHANGED_EVENT).toBe("settings://hotkeys-changed");

    const captureSettings: CaptureSettings = {
      capture_target: "window:1001",
      hud_profile: "21:9",
      hotkeys: {
        toggle_run: "Ctrl+Shift+F7",
        toggle_overlay: "Alt+F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
    };

    await getOverlayState(invoker);
    await setOverlayLocked(false, invoker);
    await saveOverlayPosition(1280, 48, invoker);
    await getCaptureCapabilities(invoker);
    await listCaptureTargets(invoker);
    await getCaptureSettings(invoker);
    await updateCaptureSettings(captureSettings, invoker);
    await getKeyboardLayout(invoker);
    await setKeyboardLayout("Qwerty", invoker);
    await listCombatRuns(20, invoker);
    await getCombatRunReport("run-42", invoker);
    await deleteCombatRun("run-42", invoker);
    await analyzeCombatRun(analysisInput, invoker);
    await runDemoTelemetrySimulation("toa_v1_hazard_f1", 22_000, invoker);
    await runDemoTelemetrySimulation(undefined, undefined, invoker);
    await startLiveTelemetry(startTelemetryReq, invoker);
    await stopLiveTelemetry(invoker);
    await scanImageBase64DiscordCard("iVBORw0KGgo=", invoker);
    await scanScreenEchoOnce(invoker);
    await startWatchAndScanEchoes(invoker);
    await stopWatchAndScanEchoes(invoker);

    expect(calls).toEqual([
      { cmd: "get_overlay_state", args: undefined },
      { cmd: "set_overlay_locked", args: { locked: false } },
      { cmd: "save_overlay_position", args: { x: 1280, y: 48 } },
      { cmd: "get_capture_capabilities", args: undefined },
      { cmd: "list_capture_targets", args: undefined },
      { cmd: "get_capture_settings", args: undefined },
      { cmd: "update_capture_settings", args: { settings: captureSettings } },
      { cmd: "get_keyboard_layout", args: undefined },
      { cmd: "set_keyboard_layout", args: { layout: "Qwerty" } },
      { cmd: "list_combat_runs", args: { limit: 20 } },
      { cmd: "get_combat_run_report", args: { id: "run-42" } },
      { cmd: "delete_combat_run", args: { id: "run-42" } },
      { cmd: "analyze_combat_run_cmd", args: { input: analysisInput } },
      {
        cmd: "run_demo_telemetry_simulation",
        args: { floor_id: "toa_v1_hazard_f1", theoretical_team_dps: 22_000 },
      },
      {
        cmd: "run_demo_telemetry_simulation",
        args: { floor_id: null, theoretical_team_dps: null },
      },
      { cmd: "start_live_telemetry", args: { request: startTelemetryReq } },
      { cmd: "stop_live_telemetry", args: undefined },
      { cmd: "scan_image_base64_discord_card", args: { image_base64: "iVBORw0KGgo=" } },
      { cmd: "scan_screen_echo_once", args: undefined },
      { cmd: "start_watch_and_scan_echoes", args: undefined },
      { cmd: "stop_watch_and_scan_echoes", args: undefined },
    ]);
  });

  it("dispatches Lot 6.2 overlay settings and full profile backup/restore commands with exact names and keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    expect(SETTINGS_OVERLAY_CHANGED_EVENT).toBe("settings://overlay-changed");

    const overlaySettings: OverlaySettings = {
      opacity: 0.75,
      compact: true,
      show_pace: true,
      show_dps: false,
      show_boss_hp: true,
      show_rotation: false,
      show_outro: true,
      show_active_slot: false,
    };

    await getOverlaySettings(invoker);
    await updateOverlaySettings(overlaySettings, invoker);
    await exportFullProfileJson(invoker);
    await importFullProfileJson('{"schema_version":"wuwa_helper_profile_v1"}', invoker);

    expect(calls).toEqual([
      { cmd: "get_overlay_settings", args: undefined },
      { cmd: "update_overlay_settings", args: { settings: overlaySettings } },
      { cmd: "export_full_profile_json", args: undefined },
      {
        cmd: "import_full_profile_json",
        args: { json_payload: '{"schema_version":"wuwa_helper_profile_v1"}' },
      },
    ]);
  });

  it("dispatches Lot 7.1 custom stage buff CRUD and WhiWa target S score live telemetry commands", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const preset: SavedStageBuffPreset = {
      id: "preset-whiwa-seal",
      name: "WhiWa — Reveler Captain's Seal",
      mode: "WhiWa",
      patch_label: "2.8",
      note: "ATK +25%, Amp +20%",
      buffs: {
        ...EMPTY_BUFFS,
        atk_pct: 0.25,
        amplification_bonus: 0.2,
      },
    };
    const whiwaReq: StartLiveTelemetryRequest = {
      mode: "WhiWa",
      floor_name: "Whimpering Wastes",
      target_rotation_secs: 25,
      auto_mode: true,
      whiwa_target_s_score: 4500,
    };

    await listCustomStageBuffs(invoker);
    await upsertCustomStageBuff(preset, invoker);
    await deleteCustomStageBuff(preset.id, invoker);
    await startLiveTelemetry(whiwaReq, invoker);

    expect(calls).toEqual([
      { cmd: "list_custom_stage_buffs", args: undefined },
      { cmd: "upsert_custom_stage_buff", args: { preset } },
      { cmd: "delete_custom_stage_buff", args: { preset_id: "preset-whiwa-seal" } },
      { cmd: "start_live_telemetry", args: { request: whiwaReq } },
    ]);
  });

  it("dispatches Lot 8.1 optimizeEchoesDps command with exact command name and request payload", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const dpsReq: DpsOptimizeEchoesRequest = {
      resonator_id: "jinhsi",
      weapon_id: "ages_of_harvest",
      weapon_rank: 1,
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: ["Celestial Light", 5],
        min_energy_regen_bonus: 0.2,
        resonator_id: "jinhsi",
        top_n: 3,
      },
      active_buffs: EMPTY_BUFFS,
      apply_loadout_passives: true,
      top_n: 3,
    };

    await optimizeEchoesDps(dpsReq, invoker);

    expect(calls).toEqual([{ cmd: "optimize_echoes_dps", args: { request: dpsReq } }]);
  });

  it("dispatches Lot 8.2 getToaVigorPlan and saveToaVigorPlan commands with exact names and payload", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const plan: ToaVigorPlan = {
      include_extended_hazard: true,
      assignments: [
        {
          slot_id: "hazard_f1",
          team_id: "team-phrolova",
          resonator_ids: ["phrolova", "cantarella", "shorekeeper"],
          expected_crests: 3,
        },
      ],
    };

    await getToaVigorPlan(invoker);
    await saveToaVigorPlan(plan, invoker);

    expect(calls).toEqual([
      { cmd: "get_toa_vigor_plan", args: undefined },
      { cmd: "save_toa_vigor_plan", args: { plan } },
    ]);
  });

  it("dispatches Lot 10.1 capture diagnostics, echo capture diagnostics, and ROI override settings", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const settingsWithRoi: CaptureSettings = {
      capture_target: "auto",
      hud_profile: "16:9",
      hotkeys: {
        toggle_run: "F7",
        toggle_overlay: "F8",
        toggle_overlay_lock: "F9",
        scan_echo: "F10",
      },
      roi_overrides: {
        stage_timer: { x: 0.43, y: 0.09, w: 0.14, h: 0.07 },
        echo_details_panel: { x: 0.66, y: 0.12, w: 0.32, h: 0.8 },
      },
    };

    await updateCaptureSettings(settingsWithRoi, invoker);
    await testCaptureDiagnostics(invoker);
    await testEchoCaptureDiagnostics(invoker);

    expect(calls).toEqual([
      { cmd: "update_capture_settings", args: { settings: settingsWithRoi } },
      { cmd: "test_capture_diagnostics", args: undefined },
      { cmd: "test_echo_capture_diagnostics", args: undefined },
    ]);
  });

  it("dispatches Lot 10.2 adviseEchoTuning command with exact command name and input payload", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const adviceInput: EchoTuningAdviceInput = {
      current_substats: [
        { kind: "CritRate", value: 0.084 },
        { kind: "AtkPct", value: 0.09 },
      ],
      desired_substats: ["CritRate", "CritDmg", "AtkPct", "EnergyRegen"],
      target_min_roll_value: 2.1,
    };

    await adviseEchoTuning(adviceInput, invoker);

    expect(calls).toEqual([{ cmd: "advise_echo_tuning", args: { input: adviceInput } }]);
  });

  it("dispatches Lot 10.3 optimizeTeamEchoes and equipTeamEchoLoadouts commands with exact names and keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const teamReq: OptimizeTeamEchoesRequest = {
      members: [
        {
          resonator_id: "phrolova",
          weapon_id: "lethean_elegy",
          weapon_rank: 1,
          constraints: {
            max_cost: 12,
            max_slots: 5,
            required_sonata: ["Dream of the Lost", 3],
            secondary_sonata_set: "Midnight Veil",
            secondary_sonata_pieces: 2,
            min_energy_regen_bonus: 0.2,
            resonator_id: "phrolova",
            top_n: 1,
          },
        },
        {
          resonator_id: "cantarella",
          weapon_id: "stellar_symphony",
          weapon_rank: 1,
          constraints: {
            max_cost: 12,
            max_slots: 5,
            required_sonata: null,
            min_energy_regen_bonus: 0,
            resonator_id: "cantarella",
            top_n: 1,
          },
        },
      ],
      apply_loadout_passives: true,
      ignore_existing_team_locks: true,
    };

    const assignments: TeamEquipAssignment[] = [
      { resonator_id: "phrolova", echo_ids: ["e1", "e2"] },
      { resonator_id: "cantarella", echo_ids: ["e3", "e4"] },
    ];

    await optimizeTeamEchoes(teamReq, invoker);
    await equipTeamEchoLoadouts(assignments, invoker);

    expect(calls).toEqual([
      { cmd: "optimize_team_echoes", args: { request: teamReq } },
      { cmd: "equip_team_echo_loadouts", args: { assignments } },
    ]);
  });

  it("dispatches Lot 10.4 HP%/DEF% weapon stats and S0-S6 sequence fields in compareWeaponsAb and evaluateTeamRotation", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const cartethyia = {
      id: "cartethyia",
      name: "Cartethyia",
      element: "Aero" as const,
      level: 90,
      base_atk: 312.5,
      base_hp: 14800,
      base_def: 611,
      base_crit_rate: 0.05,
      base_crit_dmg: 1.5,
      base_energy_regen: 1.0,
    };
    const defiersThorn = {
      id: "defiers_thorn",
      name: "Defier's Thorn",
      base_atk: 412.5,
      atk_pct: 0,
      hp_pct: 0.89,
      def_pct: 0,
      crit_rate: 0,
      crit_dmg: 0,
      energy_regen: 0,
      dmg_bonus: 0.28,
    };
    const guardianSword = {
      id: "guardian_sword",
      name: "Guardian Sword",
      base_atk: 300,
      atk_pct: 0,
      hp_pct: 0.304,
      def_pct: 0,
      crit_rate: 0,
      crit_dmg: 0,
      energy_regen: 0,
      dmg_bonus: 0.12,
    };
    const step = {
      resonator_id: "cartethyia",
      label: "Fleurdelys Sword Combo",
      damage_kind: "Basic" as const,
      scaling_stat: "Hp" as const,
      skill_multiplier: 7.645,
      hits: 1,
      flat_damage_bonus: 0,
      step_buffs: EMPTY_BUFFS,
      negative_status: null,
    };
    const enemy = {
      level: 100,
      base_resistance: 0.1,
      resistance_shred: 0,
      def_ignore: 0,
      def_reduction: 0,
    };

    const compareReq: CompareWeaponsRequest = {
      resonator: cartethyia,
      constraints: {
        max_cost: 12,
        max_slots: 5,
        required_sonata: null,
        min_energy_regen_bonus: 0,
        resonator_id: "cartethyia",
        top_n: 3,
      },
      option_a: { label: "Defier's Thorn R1", weapon: defiersThorn },
      option_b: { label: "Guardian Sword R5 + S2", weapon: guardianSword },
      steps: [step],
      duration_secs: 25,
      enemy,
      min_energy_regen: 1.2,
      apply_loadout_passives: true,
      option_a_sequence: 0,
      option_b_sequence: 2,
    };

    const teamRotInput: TeamRotationInput = {
      name: "Cartethyia S2 Team",
      target_duration_secs: 25,
      members: [{ resonator: cartethyia, weapon: defiersThorn, echoes: [], min_energy_regen: 1.2 }],
      steps: [step],
      enemy,
      toa_target: null,
      apply_loadout_passives: true,
      member_sequences: [2],
    };

    await compareWeaponsAb(compareReq, invoker);
    await evaluateTeamRotation(teamRotInput, invoker);

    expect(calls).toEqual([
      { cmd: "compare_weapons_ab", args: { request: compareReq } },
      { cmd: "evaluate_team_rotation_cmd", args: { input: teamRotInput } },
    ]);
  });

  it("dispatches smart echo triage command with exact Tauri command name", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    await triageEchoInventory(invoker);

    expect(calls).toEqual([{ cmd: "triage_echo_inventory", args: undefined }]);
  });

  it("dispatches Lot 15.1 passive roster scanner & community roster importer commands with exact names", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    expect(SCANNER_ROSTER_DETECTED_EVENT).toBe("scanner://roster-detected");

    await scanScreenRosterOnce("jinhsi", invoker);
    await scanScreenRosterOnce(undefined, invoker);
    await testRosterCaptureDiagnostics(invoker);
    await startWatchAndScanRoster(invoker);
    await stopWatchAndScanRoster(invoker);
    await importCommunityRosterJson('{"characters":[]}', invoker);

    expect(calls).toEqual([
      { cmd: "scan_screen_roster_once", args: { active_resonator_id: "jinhsi" } },
      { cmd: "scan_screen_roster_once", args: { active_resonator_id: null } },
      { cmd: "test_roster_capture_diagnostics", args: undefined },
      { cmd: "start_watch_and_scan_roster", args: undefined },
      { cmd: "stop_watch_and_scan_roster", args: undefined },
      { cmd: "import_community_roster_json_cmd", args: { raw_json: '{"characters":[]}' } },
    ]);
  });

  it("dispatches Lot 15.3 updateCombatRunNote command and exposes default WhiWa score ROIs", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return true as T;
    };

    expect(DEFAULT_HUD_ROIS["16:9"].whiwa_score).toEqual({
      x: 0.015,
      y: 0.278,
      w: 0.145,
      h: 0.036,
    });
    expect(DEFAULT_HUD_ROIS["21:9"].whiwa_score).toEqual({
      x: 0.012,
      y: 0.278,
      w: 0.115,
      h: 0.036,
    });
    expect(DEFAULT_HUD_ROIS["16:9"].resonator_panel).toEqual({
      x: 0.095,
      y: 0.115,
      w: 0.215,
      h: 0.49,
    });
    expect(DEFAULT_HUD_ROIS["16:9"].echo_details_panel).toEqual({
      x: 0.68,
      y: 0.1,
      w: 0.31,
      h: 0.8,
    });

    await updateCombatRunNote("run-99", "Food buff + 24s rot", invoker);

    expect(calls).toEqual([
      {
        cmd: "update_combat_run_note",
        args: { run_id: "run-99", note: "Food buff + 24s rot" },
      },
    ]);
  });

  it("dispatches Lot 25B getRuntimeStatus with exact command name and falls back safely on error or non-Tauri runtime", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {
        telemetry_running: true,
        active_watch_scanner: "echoes",
        latest_overlay_snapshot: null,
      } as T;
    };

    const status = await getRuntimeStatus(invoker);
    expect(status).toEqual({
      telemetry_running: true,
      active_watch_scanner: "echoes",
      latest_overlay_snapshot: null,
    });
    expect(calls).toEqual([{ cmd: "get_runtime_status", args: undefined }]);

    const failingInvoker: CommandInvoker = vi.fn().mockRejectedValue(new Error("unavailable"));
    await expect(getRuntimeStatus(failingInvoker)).resolves.toEqual({
      telemetry_running: false,
      active_watch_scanner: null,
      latest_overlay_snapshot: null,
    });

    await expect(getRuntimeStatus()).resolves.toEqual({
      telemetry_running: false,
      active_watch_scanner: null,
      latest_overlay_snapshot: null,
    });
  });

  it("dispatches Lot 27D evaluateWaveplatePriority, stock_quantity tuning advice, and record_debug_bundle live telemetry", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const wpRequest: WaveplatePriorityRequest = {
      resonator_id: "jinhsi",
      weapon_id: "ages_of_harvest",
      weapon_rank: 1,
      enemy_level: 100,
      enemy_resistance: 0.1,
    };
    const stockAdviceInput: EchoTuningAdviceInput = {
      current_substats: [],
      desired_substats: ["CritRate", "CritDmg", "AtkPct"],
      target_min_roll_value: 2.1,
      strategy: "Balanced",
      stock_quantity: 12,
    };
    const bundleTelemetryReq: StartLiveTelemetryRequest = {
      mode: "Toa",
      floor_id: "toa_v1_hazard_f1",
      auto_mode: true,
      record_debug_bundle: true,
    };

    await evaluateWaveplatePriority(wpRequest, invoker);
    await adviseEchoTuning(stockAdviceInput, invoker);
    await startLiveTelemetry(bundleTelemetryReq, invoker);

    expect(calls).toEqual([
      { cmd: "evaluate_waveplate_priority", args: { request: wpRequest } },
      { cmd: "advise_echo_tuning", args: { input: stockAdviceInput } },
      { cmd: "start_live_telemetry", args: { request: bundleTelemetryReq } },
    ]);
  });

  it("dispatches Lot 28B importToaCycleJson, resetToaCycle, and negative_status_procs in evaluateTeamRotation", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return [] as unknown as T;
    };

    const samplePayload = '[{"id":"hazard_f1","boss_name":"Crownless"}]';
    const procs: NegativeStatusProcSpec[] = [
      {
        kind: "HavocBane",
        applicator_level: 90,
        stacks: 6,
        ticks: 2,
        status_amplification: 0.2,
        enemy_resistance: 0.1,
      },
    ];
    const teamInput: TeamRotationInput = {
      name: "Havoc Bane Rotation",
      target_duration_secs: 25,
      members: [],
      steps: [],
      enemy: {
        level: 100,
        base_resistance: 0.1,
        resistance_shred: 0,
        def_ignore: 0,
        def_reduction: 0,
      },
      toa_target: null,
      negative_status_procs: procs,
    };

    await importToaCycleJson(samplePayload, invoker);
    await resetToaCycle(invoker);
    await evaluateTeamRotation(teamInput, invoker);

    expect(calls).toEqual([
      { cmd: "import_toa_cycle_json", args: { json_payload: samplePayload } },
      { cmd: "reset_toa_cycle", args: undefined },
      { cmd: "evaluate_team_rotation_cmd", args: { input: teamInput } },
    ]);
  });

  it("dispatches Lot A owned weapons, weapon scan, and account resources commands with exact names and keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const ownedWeapon: OwnedWeapon = {
      id: "ow-1",
      weapon_id: "lethean_elegy",
      level: 90,
      rank: 1,
      equipped_by_resonator: "phrolova",
      locked: false,
      updated_at: "2026-12-09T12:00:00Z",
    };

    const resources: AccountResources = {
      mode: "detailed",
      shell_credits: 2_500_000,
      resonator_exp: 120,
      weapon_exp: 80,
      echo_exp: 240,
      premium_tuners: 1_500,
      crystal_solvents: 12,
      generic_forgery_gold: 18,
      generic_weekly_boss_mats: 9,
      forgery_gold_by_weapon_type: {
        Broadblade: 4,
        Sword: 6,
        Pistols: 2,
        Gauntlets: 0,
        Rectifier: 10,
      },
      weekly_boss_mats_by_key: { dreamless_feather: 5 },
      overworld_boss_mats_by_key: { rage_tacet_core: 14 },
      ascension_flowers_by_key: { pecok_flower: 45 },
      updated_at: "2026-12-09T12:00:00Z",
    };

    await listOwnedWeapons(invoker);
    await upsertOwnedWeapon(ownedWeapon, invoker);
    await deleteOwnedWeapon("ow-1", invoker);
    await syncOwnedWeaponsFromBuilds(invoker);
    await scanScreenWeaponOnce(true, invoker);
    await scanScreenWeaponOnce(undefined, invoker);
    await getAccountResources(invoker);
    await saveAccountResources(resources, invoker);

    expect(calls).toEqual([
      { cmd: "list_owned_weapons", args: undefined },
      { cmd: "upsert_owned_weapon", args: { weapon: ownedWeapon } },
      { cmd: "delete_owned_weapon", args: { id: "ow-1" } },
      { cmd: "sync_owned_weapons_from_builds", args: undefined },
      { cmd: "scan_screen_weapon_once", args: { save_to_inventory: true } },
      { cmd: "scan_screen_weapon_once", args: { save_to_inventory: false } },
      { cmd: "get_account_resources", args: undefined },
      { cmd: "save_account_resources", args: { resources } },
    ]);
  });

  it("dispatches Lot C recommendAccountTeams command with exact command name and request payload", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const request: AccountTeamRecommendationRequest = {
      rotation_style: "quickswap",
      gear_sharing_policy: "strict_no_share",
      sort_by: "potential_dps",
      top_n: 5,
      max_disjoint_teams: 3,
      enemy_level: 100,
      enemy_resistance: 0.2,
      required_elements: ["Fusion"],
      excluded_elements: ["Glacio"],
      pinned_resonator_ids: ["changli"],
    };

    await recommendAccountTeams(request, invoker);

    expect(calls).toEqual([{ cmd: "recommend_account_teams", args: { request } }]);
  });

  it("dispatches Lot D generateAccountRoadmap command with exact command name and request payload", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const request: AccountRoadmapRequest = {
      mode: "toa_multi_team",
      rotation_style: "quickswap",
      gear_sharing_policy: "strict_no_share",
      stopping_profile: "resource_saver",
      target_team_count: 3,
      target_clear_dps: 45_000,
      safety_margin_pct: 15,
      enemy_level: 100,
      enemy_resistance: 0.1,
    };

    await generateAccountRoadmap(request, invoker);

    expect(calls).toEqual([{ cmd: "generate_account_roadmap", args: { request } }]);
  });

  it("dispatches Lot 30B startWatchAndScanWeapons and stopWatchAndScanWeapons with exact event and command names", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return true as T;
    };

    expect(SCANNER_WEAPON_DETECTED_EVENT).toBe("scanner://weapon-detected");

    await startWatchAndScanWeapons(invoker);
    await stopWatchAndScanWeapons(invoker);

    expect(calls).toEqual([
      { cmd: "start_watch_and_scan_weapons", args: undefined },
      { cmd: "stop_watch_and_scan_weapons", args: undefined },
    ]);
  });

  it("dispatches Lot 32C importAccountFromVideoOrFolder and toa_floor_id on recommendAccountTeams", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const offlineReq: OfflineBoxImportRequest = {
      source_path: "C:\\Videos\\ma_box_wuwa.mp4",
      fps: 2,
      save_to_db: true,
    };

    const teamReqWithFloor: AccountTeamRecommendationRequest = {
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      sort_by: "current_dps",
      top_n: 5,
      toa_floor_id: "toa_v1_hazard_f1",
    };

    await importAccountFromVideoOrFolder(offlineReq, invoker);
    await recommendAccountTeams(teamReqWithFloor, invoker);

    expect(calls).toEqual([
      { cmd: "import_account_from_video_or_folder", args: { request: offlineReq } },
      { cmd: "recommend_account_teams", args: { request: teamReqWithFloor } },
    ]);
  });

  it("dispatches Lot 35B compareEchoUpgradeStrategies and echo_upgrade_policy on generateAccountRoadmap", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    const compareInput: EchoStrategyComparisonInput = {
      goal: "double_crit",
      other_desired_count: 3,
      farm_difficulty: "easy",
      minutes_per_good_plus0: 1.5,
      waveplates_per_good_plus0: 0,
      stock_echo_exp: 1_200_000,
      stock_tuners: 1_800,
      owned_plus0_count: 4,
    };

    const roadmapReq: AccountRoadmapRequest = {
      mode: "toa_multi_team",
      rotation_style: "standard",
      gear_sharing_policy: "toa_swap_between_teams",
      stopping_profile: "balanced",
      echo_upgrade_policy: "eco_plus10",
    };

    await compareEchoUpgradeStrategies(compareInput, invoker);
    await generateAccountRoadmap(roadmapReq, invoker);

    expect(calls).toEqual([
      { cmd: "compare_echo_upgrade_strategies", args: { input: compareInput } },
      { cmd: "generate_account_roadmap", args: { request: roadmapReq } },
    ]);
  });

  it("dispatches Lot 36A local asset pack commands with exact names and argument keys", async () => {
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const invoker: CommandInvoker = async <T>(cmd: string, args?: Record<string, unknown>) => {
      calls.push({ cmd, args });
      return {} as T;
    };

    await getLocalAssetsStatus(invoker);
    await setLocalAssetsDir("C:\\WuWaAssets", invoker);
    await setLocalAssetsDir(null, invoker);
    await readLocalAssetDataUrl("resonators", "phrolova", invoker);
    await readLocalAssetDataUrl("weapons", "lethean_elegy", invoker);

    expect(calls).toEqual([
      { cmd: "get_local_assets_status", args: undefined },
      { cmd: "set_local_assets_dir", args: { dir: "C:\\WuWaAssets" } },
      { cmd: "set_local_assets_dir", args: { dir: null } },
      {
        cmd: "read_local_asset_data_url",
        args: { category: "resonators", asset_id: "phrolova" },
      },
      {
        cmd: "read_local_asset_data_url",
        args: { category: "weapons", asset_id: "lethean_elegy" },
      },
    ]);
  });
});
