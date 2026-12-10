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
  quantity?: number;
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
  stage_buff_note?: string | null;
  stage_buffs?: ActiveBuffs;
}

export interface OptimizerConstraints {
  max_cost: number;
  max_slots: number;
  required_sonata: [string, number] | null;
  secondary_sonata_set?: string | null;
  secondary_sonata_pieces?: number | null;
  tertiary_sonata_set?: string | null;
  tertiary_sonata_pieces?: number | null;
  min_energy_regen_bonus: number;
  resonator_id: string | null;
  top_n: number;
  project_unmaxed_to_25?: boolean;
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

export interface AggregatedStats {
  atk: number;
  hp: number;
  def: number;
  crit_rate: number;
  crit_dmg_multiplier: number;
  energy_regen: number;
  elemental_dmg_bonus: number;
  basic_dmg_bonus: number;
  heavy_dmg_bonus: number;
  skill_dmg_bonus: number;
  liberation_dmg_bonus: number;
  echo_dmg_bonus?: number;
  coordinated_dmg_bonus?: number;
  amplification_bonus: number;
  basic_amp?: number;
  heavy_amp?: number;
  skill_amp?: number;
  liberation_amp?: number;
  echo_amp?: number;
  coordinated_amp?: number;
  elemental_amp?: number;
  def_ignore: number;
  res_shred: number;
}

export interface SubstatMarginalGain {
  substat: SubstatKind;
  median_roll_value: number;
  dps_gain_pct: number;
}

export interface DpsEchoLoadout {
  echo_ids: string[];
  total_cost: number;
  total_er_bonus: number;
  total_roll_value: number;
  expected_damage: number;
  relative_to_best_pct: number;
  aggregated_stats: AggregatedStats;
  active_passives?: EchoLoadoutPassiveBreakdown | null;
  crit_ratio_warning?: string | null;
}

export interface DpsOptimizeEchoesRequest {
  resonator_id: string;
  weapon_id: string;
  weapon_rank: number;
  constraints: OptimizerConstraints;
  active_buffs?: ActiveBuffs;
  apply_loadout_passives?: boolean;
  top_n?: number;
}

export interface DpsOptimizeEchoesResult {
  loadouts: DpsEchoLoadout[];
  top_substat_sensitivity: SubstatMarginalGain[];
}

export interface TeamEchoAllocateMemberRequest {
  resonator_id: string;
  weapon_id: string;
  weapon_rank: number;
  constraints: OptimizerConstraints;
  active_buffs?: ActiveBuffs;
}

export interface OptimizeTeamEchoesRequest {
  members: TeamEchoAllocateMemberRequest[];
  apply_loadout_passives?: boolean;
  ignore_existing_team_locks?: boolean;
}

export interface TeamMemberEchoAllocation {
  resonator_id: string;
  resonator_name: string;
  priority_rank: number;
  loadout: DpsEchoLoadout | null;
  warning: string | null;
}

export interface TeamEchoAllocationResult {
  allocations: TeamMemberEchoAllocation[];
  total_echoes_assigned: number;
  all_members_satisfied: boolean;
}

export interface TeamEquipAssignment {
  resonator_id: string;
  echo_ids: string[];
}

export type TuningAdviceVerdict = "Roll" | "Risky" | "Trash" | "Complete";

export type TuningStrategyProfile =
  | "Balanced"
  | "SaveExp"
  | "SaveTuners"
  | "MinMaxDoubleCrit"
  | "FastBuild";

export interface EchoTuningAdviceInput {
  current_substats: SubstatRoll[];
  desired_substats: SubstatKind[];
  target_min_roll_value?: number | null;
  strategy?: TuningStrategyProfile;
  stock_quantity?: number;
}

export type EchoTuningAdviceRequest = EchoTuningAdviceInput;

export interface EchoTuningAdvice {
  unlocked_slots: number;
  remaining_slots: number;
  current_roll_value: number;
  expected_final_roll_value: number;
  double_crit_probability_pct: number;
  at_least_one_crit_probability_pct: number;
  hit_3_plus_desired_probability_pct: number;
  beat_target_rv_probability_pct: number | null;
  remaining_tuners: number;
  remaining_echo_exp: number;
  remaining_premium_tubes: number;
  verdict: TuningAdviceVerdict;
  rationale: string;
  strategy?: TuningStrategyProfile;
  recommended_next_level?: number;
  next_step_exp?: number;
  next_step_tuners?: number;
  invested_echo_exp?: number;
  invested_tuners?: number;
  net_exp_loss_if_recycled_now?: number;
  net_tuners_loss_if_recycled_now?: number;
  strategy_note?: string;
  stock_quantity?: number;
  stock_beat_target_probability_pct?: number | null;
  expected_echoes_needed_to_beat_target?: number | null;
  stock_verdict?: string | null;
}

export type WaveplateUpgradeCategory =
  | "ResonatorLevel"
  | "WeaponLevel"
  | "ForteSkill"
  | "ForteBonusNodes"
  | "EchoRefarm";

export interface WaveplateUpgradeOption {
  id: string;
  category: WaveplateUpgradeCategory;
  title: string;
  from_label: string;
  to_label: string;
  baseline_dps: number;
  upgraded_dps: number;
  dps_gain_pct: number;
  estimated_waveplates: number;
  estimated_days: number;
  dps_gain_per_100_wp: number;
  priority_tier: string;
  rationale: string;
}

export interface WaveplatePriorityRequest {
  resonator_id: string;
  weapon_id?: string | null;
  weapon_rank?: number | null;
  enemy_level?: number | null;
  enemy_resistance?: number | null;
}

export interface WaveplatePriorityReport {
  resonator_name: string;
  baseline_dps: number;
  recommendations: WaveplateUpgradeOption[];
  top_pick_summary: string;
}

export type EchoTriageVerdict = "Keep" | "UpgradeCandidate" | "Situational" | "Discard";

export interface EchoResonatorFit {
  resonator_id: string;
  resonator_name: string;
  fit_score: number;
  reason: string;
}

export interface EchoTriageItem {
  echo_id: string;
  echo_name: string;
  verdict: EchoTriageVerdict;
  quality_score: number;
  main_stat_matches_sonata: boolean;
  has_double_crit: boolean;
  top_fits: EchoResonatorFit[];
  reason: string;
}

export interface EchoTriageSummary {
  total_evaluated: number;
  keep_count: number;
  upgrade_count: number;
  situational_count: number;
  discard_count: number;
  items: EchoTriageItem[];
}

export interface ResonatorStats {
  id: string;
  name: string;
  element: Element;
  level: number;
  base_atk: number;
  base_hp: number;
  base_def: number;
  base_crit_rate: number;
  base_crit_dmg: number;
  base_energy_regen: number;
}

export interface WeaponStats {
  id: string;
  name: string;
  base_atk: number;
  atk_pct: number;
  hp_pct?: number;
  def_pct?: number;
  crit_rate: number;
  crit_dmg: number;
  energy_regen: number;
  dmg_bonus: number;
}

export interface SonataSetDefinition {
  id: string;
  name: string;
  one_piece_effect?: string | null;
  two_piece_effect: string;
  five_piece_effect: string;
  element_bonus: Element | null;
  farm_source?: EchoFarmSource | null;
}

export type WeaponType = "Broadblade" | "Sword" | "Pistols" | "Gauntlets" | "Rectifier";

export interface EchoSpeciesDefinition {
  id: string;
  name: string;
  cost: EchoCost | number;
  sonata_set_ids: string[];
}

export interface ResonatorDefinition {
  id: string;
  name: string;
  element: Element;
  rarity: number;
  weapon_type?: WeaponType | null;
  base_stats_lvl90: ResonatorStats;
  skill_multipliers: Record<string, number>;
  outro_buff_note?: string | null;
  outro_buffs?: ActiveBuffs;
  scaling_stat?: ScalingStat;
  primary_damage_kind?: DamageKind;
  role?: string;
  recommended_er_pct?: number;
  recommended_layout?: string;
  recommended_sonata_id?: string | null;
  recommended_secondary_sonata_id?: string | null;
  recommended_tertiary_sonata_id?: string | null;
  recommended_sonata_pieces?: number | null;
  recommended_substats?: SubstatKind[];
  outro_is_teamwide?: boolean;
  sequence_bonuses?: Record<string, ActiveBuffs>;
  sequence_notes?: Record<string, string>;
}

export interface WeaponRankStats {
  rank: number;
  stats: WeaponStats;
}

export interface WeaponDefinition {
  id: string;
  name: string;
  weapon_type: string;
  rarity: number;
  ranks: WeaponRankStats[];
}

export interface StaticCatalogResponse {
  schema_version: string;
  sonata_sets: SonataSetDefinition[];
  resonators: ResonatorDefinition[];
  weapons: WeaponDefinition[];
  toa_floors: ToaFloorDefinition[];
  echoes?: EchoSpeciesDefinition[];
  custom_toa_cycle_active?: boolean;
}

export type StaticCatalog = StaticCatalogResponse;

export interface SavedResonatorBuild {
  id: string;
  resonator_id: string;
  level: number;
  sequence_node: number;
  weapon_id: string | null;
  weapon_rank: number;
  weapon_level?: number;
  forte_levels?: [number, number, number, number, number];
  forte_bonus_nodes_unlocked?: number;
  updated_at: string;
}

export interface SavedTeam {
  id: string;
  name: string;
  member_ids: string[];
  target_rotation_secs: number;
  updated_at: string;
}

export interface ActiveBuffs {
  atk_pct: number;
  flat_atk: number;
  hp_pct: number;
  flat_hp: number;
  def_pct: number;
  flat_def: number;
  crit_rate: number;
  crit_dmg: number;
  energy_regen: number;
  elemental_dmg_bonus: number;
  basic_dmg_bonus: number;
  heavy_dmg_bonus: number;
  skill_dmg_bonus: number;
  liberation_dmg_bonus: number;
  echo_dmg_bonus?: number;
  coordinated_dmg_bonus?: number;
  amplification_bonus: number;
  basic_amp?: number;
  heavy_amp?: number;
  skill_amp?: number;
  liberation_amp?: number;
  echo_amp?: number;
  coordinated_amp?: number;
  elemental_amp?: number;
  def_ignore: number;
  res_shred: number;
}

export type ScalingStat = "Atk" | "Hp" | "Def";

export type DamageKind =
  | "Basic"
  | "Heavy"
  | "Skill"
  | "Liberation"
  | "Intro"
  | "Outro"
  | "Echo"
  | "Coordinated";

export type NegativeStatusKind =
  | "SpectroFrazzle"
  | "AeroErosion"
  | "HavocBane"
  | "GlacioChafe"
  | "ElectroFlare"
  | "FusionBurst";

export interface NegativeStatusProcSpec {
  kind: NegativeStatusKind;
  applicator_level: number;
  stacks: number;
  ticks: number;
  status_amplification?: number;
  enemy_resistance?: number | null;
}

export interface NegativeStatusBreakdownEntry {
  kind: NegativeStatusKind;
  stacks: number;
  ticks: number;
  damage_per_tick: number;
  total_damage: number;
  dps: number;
  def_reduction_applied: number;
}

export interface NegativeStatusStep {
  kind: NegativeStatusKind;
  stacks: number;
  base_damage_per_stack: number;
  status_amplification: number;
  affected_by_def: boolean;
  can_crit: boolean;
}

export interface RotationStep {
  resonator_id: string;
  label: string;
  damage_kind: DamageKind;
  scaling_stat: ScalingStat;
  skill_multiplier: number;
  hits: number;
  flat_damage_bonus: number;
  step_buffs: ActiveBuffs;
  negative_status: NegativeStatusStep | null;
}

export interface TeamMemberBuild {
  resonator: ResonatorStats;
  weapon: WeaponStats;
  echoes: Echo[];
  min_energy_regen: number;
}

export interface ToaClearTarget {
  total_hp: number;
  time_limit_secs: number;
}

export interface ActiveSetBonusSummary {
  set_name: string;
  pieces_equipped: number;
  tier_activated: number;
  description: string;
  buffs: ActiveBuffs;
}

export interface MainSlotEchoPassive {
  echo_name: string;
  description: string;
  buffs: ActiveBuffs;
}

export interface EchoLoadoutPassiveBreakdown {
  sonata_bonuses: ActiveSetBonusSummary[];
  main_slot_passive: MainSlotEchoPassive | null;
  combined_buffs: ActiveBuffs;
}

export interface TeamRotationInput {
  name: string;
  target_duration_secs: number;
  members: TeamMemberBuild[];
  steps: RotationStep[];
  enemy: EnemyProfile;
  toa_target: ToaClearTarget | null;
  apply_loadout_passives?: boolean;
  member_sequences?: number[];
  negative_status_procs?: NegativeStatusProcSpec[];
}

export type TeamRotationRequest = TeamRotationInput;

export interface MemberContribution {
  resonator_id: string;
  total_damage: number;
  dps: number;
  share_pct: number;
  energy_regen: number;
  min_energy_regen: number;
  active_passives?: EchoLoadoutPassiveBreakdown | null;
}

export interface StepDamageBreakdown {
  label: string;
  resonator_id: string;
  average_damage: number;
  crit_damage: number;
  non_crit_damage: number;
}

export interface ErDeficitAlert {
  resonator_id: string;
  current_er: number;
  required_er: number;
  deficit: number;
}

export interface ClearabilityVerdict {
  required_dps: number;
  theoretical_dps: number;
  margin_pct: number;
  is_clearable: boolean;
}

export interface RotationSummary {
  rotation_name: string;
  duration_secs: number;
  total_damage: number;
  team_dps: number;
  member_contributions: MemberContribution[];
  step_breakdown: StepDamageBreakdown[];
  er_alerts: ErDeficitAlert[];
  clearability: ClearabilityVerdict | null;
  negative_status_total_damage?: number;
  negative_status_dps?: number;
  havoc_bane_def_reduction_pct?: number;
  negative_status_breakdown?: NegativeStatusBreakdownEntry[];
}

export type TeamRotationReport = RotationSummary;

export interface WeaponOption {
  label: string;
  weapon: WeaponStats;
}

export interface WeaponEvaluation {
  label: string;
  weapon_id: string;
  best_loadout: ScoredLoadout;
  team_dps: number;
  total_damage: number;
  er_deficit: number;
  active_passives?: EchoLoadoutPassiveBreakdown | null;
}

export type ComparisonWinner = "OptionA" | "OptionB" | "Tie";

export interface WeaponComparisonResult {
  option_a: WeaponEvaluation;
  option_b: WeaponEvaluation;
  dps_delta: number;
  dps_delta_pct: number;
  winner: ComparisonWinner;
}

export interface CompareWeaponsRequest {
  resonator: ResonatorStats;
  constraints: OptimizerConstraints;
  option_a: WeaponOption;
  option_b: WeaponOption;
  steps: RotationStep[];
  duration_secs: number;
  enemy: EnemyProfile;
  min_energy_regen: number;
  apply_loadout_passives?: boolean;
  option_a_sequence?: number;
  option_b_sequence?: number;
}

export interface RefarmSlotEstimate {
  slot_index: number;
  echo_id: string;
  echo_name: string;
  current_dps: number;
  median_replacement_dps: number;
  strong_replacement_dps: number;
  expected_median_gain_pct: number;
  expected_strong_gain_pct: number;
}

export interface EstimateRefarmRequest {
  resonator: ResonatorStats;
  weapon: WeaponStats;
  echo_ids: string[];
  desired_substats: SubstatKind[];
  steps: RotationStep[];
  duration_secs: number;
  enemy: EnemyProfile;
}

export interface ImportItemIssue {
  index: number;
  echo_id: string | null;
  reason: string;
}

export interface ImportEchoesSummary {
  source_format: string;
  imported_count: number;
  imported_ids: string[];
  skipped: ImportItemIssue[];
}

export interface OwnedWeapon {
  id: string;
  weapon_id: string;
  level: number;
  rank: number;
  equipped_by_resonator: string | null;
  locked: boolean;
  updated_at: string;
}

export type ResourceInventoryMode = "quick" | "detailed";

export interface AccountResources {
  mode: ResourceInventoryMode;
  shell_credits: number;
  resonator_exp: number;
  weapon_exp: number;
  echo_exp: number;
  premium_tuners: number;
  crystal_solvents: number;
  generic_forgery_gold: number;
  generic_weekly_boss_mats: number;
  forgery_gold_by_weapon_type: Record<string, number>;
  weekly_boss_mats_by_key: Record<string, number>;
  overworld_boss_mats_by_key: Record<string, number>;
  ascension_flowers_by_key: Record<string, number>;
  updated_at: string;
}

export interface WeaponScanResult {
  weapon_id: string | null;
  weapon_name: string | null;
  level: number | null;
  rank: number | null;
  equipped_by_resonator: string | null;
  saved_weapon: OwnedWeapon | null;
  raw_ocr_text: string;
  warnings: string[];
}

export type RotationStyle = "standard" | "quickswap";
export type GearSharingPolicy = "toa_swap_between_teams" | "strict_no_share";
export type AccountTeamSortMetric = "current_dps" | "potential_dps";

export interface AccountTeamRecommendationRequest {
  rotation_style?: RotationStyle;
  gear_sharing_policy?: GearSharingPolicy;
  sort_by?: AccountTeamSortMetric;
  top_n?: number;
  max_disjoint_teams?: number | null;
  enemy_level?: number;
  enemy_resistance?: number;
  toa_floor_id?: string | null;
  required_elements?: Element[];
  excluded_elements?: Element[];
  pinned_resonator_ids?: string[];
}

export interface RecommendedMemberAssignment {
  resonator_id: string;
  resonator_name: string;
  element: Element;
  role: string;
  level: number;
  sequence_node: number;
  assigned_owned_weapon_id: string | null;
  assigned_weapon_id: string;
  assigned_weapon_name: string;
  assigned_weapon_level: number;
  assigned_weapon_rank: number;
  assigned_echo_ids: string[];
  assigned_sonata_summary: string;
  current_dps: number;
  current_dps_share_pct: number;
  potential_dps: number;
  effective_er_pct: number;
  required_er_pct: number;
  er_deficit_pct: number;
}

export interface RecommendedTeamSummary {
  team_key: string;
  suggested_name: string;
  members: RecommendedMemberAssignment[];
  rotation_style: RotationStyle;
  effective_quickswap_active: boolean;
  rotation_secs: number;
  current_dps: number;
  potential_dps: number;
  potential_upside_pct: number;
  negative_status_damage: number;
  synergy_reasons: string[];
  er_warnings: string[];
  elements: Element[];
}

export interface AccountTeamRecommendations {
  rotation_style: RotationStyle;
  gear_sharing_policy: GearSharingPolicy;
  sort_by: AccountTeamSortMetric;
  owned_resonator_count: number;
  owned_weapon_count: number;
  owned_echo_count: number;
  evaluated_candidates: number;
  best_team: RecommendedTeamSummary | null;
  top_teams: RecommendedTeamSummary[];
  disjoint_teams: RecommendedTeamSummary[];
  disjoint_total_current_dps: number;
  disjoint_total_potential_dps: number;
  unused_owned_resonator_ids: string[];
  warnings: string[];
  active_toa_floor_name?: string | null;
}

export interface OfflineBoxImportRequest {
  source_path: string;
  fps?: number;
  save_to_db?: boolean;
}

export interface OfflineBoxImportReport {
  source_path: string;
  source_kind: "video" | "frames_dir";
  total_frames_scanned: number;
  stable_frames_analyzed: number;
  echoes_saved: number;
  echoes_duplicates: number;
  resonators_updated: number;
  forte_screens_parsed: number;
  chains_parsed: number;
  weapons_saved: number;
  weapons_duplicates: number;
  skipped_frames: number;
  imported_resonator_names: string[];
  imported_weapon_names: string[];
  warnings: string[];
}

export type AccountRoadmapMode = "focus_team" | "toa_multi_team" | "global_account";
export type EchoStoppingProfile = "resource_saver" | "balanced" | "min_max";
export type EchoUpgradePolicy =
  | "auto"
  | "ultra_eco_plus5"
  | "eco_plus10"
  | "balanced_plus15"
  | "fast_plus20"
  | "rush_plus25";
export type EchoFarmSource =
  | "nightmare_nest"
  | "nightmare_boss"
  | "tacet_field_or_gateways"
  | "overworld_route";
export type EchoFarmDifficulty = "very_easy" | "easy" | "moderate" | "hard";
export type EchoUpgradeGoal = "double_crit" | "double_crit_plus_one" | "three_useful";
export type RoadmapActionKind =
  | "weapon_level"
  | "forte_skill"
  | "forte_bonus_nodes"
  | "resonator_level"
  | "echo_tune_stock"
  | "echo_refarm";
export type EchoSlotVerdict = "sufficient_stop" | "tune_owned_stock" | "refarm_priority";

export interface EchoStrategyComparisonInput {
  goal?: EchoUpgradeGoal;
  other_desired_count?: number;
  useful_substat_count?: number | null;
  farm_difficulty?: EchoFarmDifficulty;
  minutes_per_good_plus0?: number;
  waveplates_per_good_plus0?: number;
  stock_echo_exp?: number;
  stock_tuners?: number;
  owned_plus0_count?: number;
}

export interface EchoStrategyComparisonRow {
  policy: EchoUpgradePolicy;
  label_fr: string;
  cutoff_label: string;
  rule_fr: string;
  success_probability_pct: number;
  expected_echoes_needed: number;
  expected_net_echo_exp: number;
  expected_net_premium_tubes: number;
  expected_net_tuners: number;
  expected_waveplates: number;
  expected_farm_minutes: number;
  is_recommended: boolean;
}

export interface EchoStrategyComparisonReport {
  goal: EchoUpgradeGoal;
  farm_difficulty: EchoFarmDifficulty;
  recommended_policy: EchoUpgradePolicy;
  recommendation_reason_fr: string;
  rows: EchoStrategyComparisonRow[];
}

export interface EchoFarmSlotPlan {
  resonator_id: string;
  resonator_name: string;
  team_index: number;
  slot_index: number;
  cost: EchoCost;
  sonata_set: string;
  target_main_stat: MainStatKind;
  current_rv_pct: number;
  verdict: EchoSlotVerdict;
  farm_source: EchoFarmSource;
  farm_difficulty: EchoFarmDifficulty;
  upgrade_goal: EchoUpgradeGoal;
  recommended_policy: EchoUpgradePolicy;
  tuning_rule_fr: string;
  owned_plus0_count: number;
  expected_echoes_needed: number;
  expected_net_echo_exp: number;
  expected_net_tuners: number;
  expected_waveplates: number;
  expected_farm_minutes: number;
  marginal_team_dps_pct_per_1000_wp: number;
}

export interface EchoFarmRoutineGroup {
  group_key: string;
  title_fr: string;
  subtitle_fr: string;
  waveplates_label: string;
  total_expected_plus0_echoes: number;
  total_expected_waveplates: number;
  total_expected_farm_minutes: number;
  slots: EchoFarmSlotPlan[];
}

export interface EchoFarmingPlanReport {
  selected_policy: EchoUpgradePolicy;
  strategy_overview: EchoStrategyComparisonRow[];
  routine_groups: EchoFarmRoutineGroup[];
  total_slots_to_farm: number;
  total_expected_plus0_echoes: number;
  total_expected_net_echo_exp: number;
  total_expected_net_tuners: number;
  total_expected_waveplates: number;
  total_expected_farm_minutes: number;
  stock_echo_exp_available: number;
  stock_tuners_available: number;
  stock_echo_exp_coverage_pct: number;
  stock_tuners_coverage_pct: number;
}

export interface AccountRoadmapRequest {
  mode?: AccountRoadmapMode;
  focus_member_ids?: string[];
  rotation_style?: RotationStyle;
  gear_sharing_policy?: GearSharingPolicy;
  stopping_profile?: EchoStoppingProfile;
  echo_upgrade_policy?: EchoUpgradePolicy;
  target_team_count?: number | null;
  target_clear_dps?: number;
  safety_margin_pct?: number;
  enemy_level?: number;
  enemy_resistance?: number;
}

export interface RoadmapMaterialRequirement {
  shell_credits: number;
  resonator_exp: number;
  weapon_exp: number;
  echo_exp: number;
  premium_tuners: number;
  forgery_gold: number;
  forgery_weapon_type: string | null;
  weekly_boss_mats: number;
  tacet_field_runs: number;
}

export interface RoadmapActionItem {
  rank: number;
  team_key: string;
  team_name: string;
  resonator_id: string;
  resonator_name: string;
  kind: RoadmapActionKind;
  title: string;
  detail: string;
  current_state: string;
  target_state: string;
  team_dps_gain: number;
  team_dps_gain_pct: number;
  gross_waveplates: number;
  net_waveplates: number;
  roi_pct_per_100_wp: number;
  materials_missing: RoadmapMaterialRequirement;
  estimated_days: number;
}

export interface EchoSlotDiagnostic {
  team_key: string;
  team_name: string;
  resonator_id: string;
  resonator_name: string;
  role: string;
  slot_index: number;
  echo_id: string | null;
  echo_name: string;
  cost: number;
  sonata_set: string;
  roll_value_pct: number;
  verdict: EchoSlotVerdict;
  reason: string;
  marginal_team_dps_gain_pct_per_1000_wp: number;
  matching_plus0_stock_count: number;
  stock_upgrade_probability_pct: number | null;
}

export interface RoadmapTeamReadiness {
  team_key: string;
  team_name: string;
  member_ids: string[];
  current_dps: number;
  potential_dps: number;
  target_ready_dps: number;
  readiness_pct: number;
  is_ready: boolean;
  sufficient_echo_slots: number;
  total_echo_slots: number;
  recommended_next_focus: string;
}

export interface AccountRoadmapReport {
  mode: AccountRoadmapMode;
  rotation_style: RotationStyle;
  gear_sharing_policy: GearSharingPolicy;
  stopping_profile: EchoStoppingProfile;
  stopping_threshold_pct_per_1000_wp: number;
  resource_inventory_mode: ResourceInventoryMode;
  target_ready_dps: number;
  teams: RoadmapTeamReadiness[];
  actions: RoadmapActionItem[];
  echo_diagnostics: EchoSlotDiagnostic[];
  stopped_echo_count: number;
  tune_stock_echo_count: number;
  refarm_echo_count: number;
  total_gross_waveplates: number;
  total_net_waveplates: number;
  total_estimated_days: number;
  shopping_list: RoadmapMaterialRequirement;
  echo_farming_plan?: EchoFarmingPlanReport;
  warnings: string[];
}

export interface FullProfileImportSummary {
  imported_echoes: number;
  imported_builds: number;
  imported_teams: number;
  imported_stage_buffs?: number;
  owned_weapons_imported?: number;
  settings_restored: boolean;
  warnings: string[];
}

export type StageBuffPresetMode = "ToA" | "WhiWa";

export interface SavedStageBuffPreset {
  id: string;
  name: string;
  mode: StageBuffPresetMode;
  patch_label: string;
  note?: string | null;
  buffs: ActiveBuffs;
}

export type ToaWing = "Resonant" | "Echoing" | "Hazard";

export interface ToaVigorFloorSlot {
  slot_id: string;
  wing: ToaWing;
  floor: number;
  label: string;
  vigor_cost: number;
  max_crests: number;
  resistant_elements: Element[];
}

export interface ToaFloorAssignment {
  slot_id: string;
  team_id: string | null;
  resonator_ids: string[];
  expected_crests: number;
}

export interface ToaVigorPlan {
  include_extended_hazard: boolean;
  assignments: ToaFloorAssignment[];
}

export interface ResonatorVigorUsage {
  resonator_id: string;
  vigor_used: number;
  vigor_remaining: number;
  over_budget: boolean;
  assigned_slots: string[];
}

export interface ToaResistanceConflict {
  slot_id: string;
  resonator_id: string;
  element: Element;
  message: string;
}

export interface ToaVigorEvaluation {
  slots: ToaVigorFloorSlot[];
  resonator_usage: ResonatorVigorUsage[];
  over_budget_resonators: string[];
  resistance_conflicts: ToaResistanceConflict[];
  total_expected_crests: number;
  max_possible_crests: number;
  is_valid: boolean;
}

export interface ToaVigorPlanResponse {
  plan: ToaVigorPlan;
  evaluation: ToaVigorEvaluation;
}

export interface ParsedDiscordCard {
  resonator_name: string | null;
  resonator_level: number | null;
  weapon_name: string | null;
  weapon_rank: number | null;
  echoes: Echo[];
  warnings: string[];
  raw_ocr_text?: string | null;
}

export type CombatAction =
  | { Swap: number }
  | "BasicAttack"
  | "HeavyAttack"
  | "Skill"
  | "Liberation"
  | "Echo"
  | "Dodge"
  | "Jump";

export interface InputEvent {
  timestamp_ms: number;
  action: CombatAction;
}

export type EndgameMode = "Toa" | "WhiWa";

export interface FrameTelemetrySample {
  timestamp_ms: number;
  boss_hp_pct: number | null;
  timer_remaining_secs: number | null;
  active_slot: number | null;
  concerto_pct: number | null;
  whiwa_score: number | null;
  confidence: number;
}

export interface RunAnalysisInput {
  mode: EndgameMode;
  floor_name: string;
  total_boss_hp: number | null;
  three_star_time_limit_secs: number | null;
  theoretical_team_dps: number | null;
  target_rotation_secs: number;
  member_names: [string, string, string];
  samples: FrameTelemetrySample[];
  inputs: InputEvent[];
  whiwa_target_s_score?: number | null;
}

export interface DpsTimelinePoint {
  elapsed_secs: number;
  boss_hp_pct: number;
  cumulative_dps: number;
  rolling_dps: number;
  required_dps: number | null;
  pace_delta_secs: number | null;
}

export interface FieldTimeSegment {
  slot: number;
  member_name: string;
  start_secs: number;
  end_secs: number;
  duration_secs: number;
}

export interface SlotFieldShare {
  slot: number;
  member_name: string;
  total_secs: number;
  share_pct: number;
}

export type ExecutionFindingKind =
  | "RotationTooLong"
  | "ExcessiveDowntime"
  | "ExcessiveDodging"
  | "SupportFieldTimeHigh"
  | "PotentialErDeficit";

export interface ExecutionFinding {
  kind: ExecutionFindingKind;
  severity: string;
  message: string;
  metric_value: number;
  target_value: number;
}

export type DiagnosticVerdict = "Cleared" | "SkillIssueClearable" | "BuildGap" | "InsufficientData";

export interface WhiwaScoreSummary {
  final_score: number;
  target_s_score: number;
  target_ss_score: number;
  target_sss_score: number;
  points_per_sec: number;
  projected_score: number;
  grade: string;
}

export interface RecordedInputPoint {
  timestamp_secs: number;
  action: string;
}

export interface InputActionSummary {
  total_inputs: number;
  swap_count: number;
  basic_attack_count: number;
  heavy_attack_count: number;
  skill_count: number;
  liberation_count: number;
  echo_count: number;
  dodge_count: number;
  jump_count: number;
  actions_per_minute?: number;
  action_log: RecordedInputPoint[];
}

export interface WhiwaTimelinePoint {
  elapsed_secs: number;
  score: number;
  rolling_points_per_sec: number;
}

export interface RotationCycleSummary {
  cycle_index: number;
  start_secs: number;
  end_secs: number;
  duration_secs: number;
  slots_visited: number[];
  input_count: number;
  liberation_count: number;
}

export interface ConcertoExecutionSummary {
  total_swaps: number;
  outro_ready_swaps: number;
  outro_efficiency_pct: number;
  avg_concerto_at_swap_pct: number;
  peak_concerto_pct: number;
}

export interface RunDiagnosticReport {
  run_id?: string | null;
  mode: EndgameMode;
  floor_name: string;
  duration_secs: number;
  boss_hp_remaining_pct: number;
  observed_dps: number;
  theoretical_team_dps: number | null;
  required_dps: number | null;
  execution_efficiency_pct: number | null;
  pace_delta_secs: number | null;
  measured_avg_rotation_secs: number | null;
  target_rotation_secs: number;
  downtime_secs: number;
  dodge_count: number;
  total_inputs: number;
  field_segments: FieldTimeSegment[];
  field_shares: SlotFieldShare[];
  timeline: DpsTimelinePoint[];
  findings: ExecutionFinding[];
  verdict: DiagnosticVerdict;
  summary_message: string;
  whiwa_summary?: WhiwaScoreSummary | null;
  input_summary?: InputActionSummary;
  note?: string | null;
  whiwa_timeline?: WhiwaTimelinePoint[];
  rotation_cycles?: RotationCycleSummary[];
  concerto_summary?: ConcertoExecutionSummary | null;
  recording_dir?: string | null;
}

export interface LiveOverlaySnapshot {
  status: string;
  mode?: EndgameMode | null;
  elapsed_secs: number;
  boss_hp_pct: number | null;
  active_slot: number;
  rolling_dps: number;
  cumulative_dps: number;
  pace_delta_secs: number | null;
  current_rotation_secs: number;
  outro_buff_remaining_secs: number;
  confidence: number;
  input_count?: number;
  last_action?: string | null;
  whiwa_score?: number | null;
  timer_remaining_secs?: number | null;
  raw_timer_ocr?: string | null;
  concerto_pct?: number | null;
  whiwa_target_s_score?: number | null;
}

export interface RuntimeStatus {
  telemetry_running: boolean;
  active_watch_scanner: string | null;
  latest_overlay_snapshot: LiveOverlaySnapshot | null;
}

export const DEFAULT_RUNTIME_STATUS: RuntimeStatus = {
  telemetry_running: false,
  active_watch_scanner: null,
  latest_overlay_snapshot: null,
};

export interface PlatformCapabilities {
  os: string;
  screen_capture_available: boolean;
  input_polling_available: boolean;
  native_ocr_available: boolean;
  is_elevated_admin?: boolean | null;
  notes: string;
}

export interface CombatRunRecord {
  id: string;
  mode: string;
  floor_id: string | null;
  team_id: string | null;
  duration_secs: number;
  boss_hp_remaining_pct: number;
  observed_dps: number;
  theoretical_dps: number | null;
  required_dps: number | null;
  events: unknown[];
  note?: string | null;
  created_at: string;
}

export interface OverlayStateResponse {
  visible: boolean;
  locked: boolean;
  x: number | null;
  y: number | null;
}

export interface OverlayLockChangedPayload {
  locked: boolean;
}

export type KeyboardLayout = "Azerty" | "Qwerty";

export type HudProfileId = "16:9" | "21:9";

export interface CaptureTargetInfo {
  id: string;
  kind: string;
  title: string;
  width: number;
  height: number;
  is_primary: boolean;
}

export interface HotkeyConfig {
  toggle_run: string;
  toggle_overlay: string;
  toggle_overlay_lock: string;
  scan_echo: string;
}

export interface NormalizedRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface RoiOverrides {
  stage_timer: NormalizedRect | null;
  echo_details_panel: NormalizedRect | null;
  resonator_panel?: NormalizedRect | null;
  whiwa_score?: NormalizedRect | null;
}

export const DEFAULT_ROI_OVERRIDES: RoiOverrides = {
  stage_timer: null,
  echo_details_panel: null,
  resonator_panel: null,
  whiwa_score: null,
};

export const DEFAULT_HUD_ROIS: Record<
  HudProfileId,
  {
    stage_timer: NormalizedRect;
    echo_details_panel: NormalizedRect;
    resonator_panel: NormalizedRect;
    whiwa_score: NormalizedRect;
  }
> = {
  "16:9": {
    stage_timer: { x: 0.448, y: 0.092, w: 0.104, h: 0.076 },
    echo_details_panel: { x: 0.68, y: 0.1, w: 0.31, h: 0.8 },
    resonator_panel: { x: 0.095, y: 0.115, w: 0.215, h: 0.49 },
    whiwa_score: { x: 0.015, y: 0.278, w: 0.145, h: 0.036 },
  },
  "21:9": {
    stage_timer: { x: 0.461, y: 0.092, w: 0.078, h: 0.076 },
    echo_details_panel: { x: 0.735, y: 0.1, w: 0.255, h: 0.8 },
    resonator_panel: { x: 0.14, y: 0.115, w: 0.17, h: 0.49 },
    whiwa_score: { x: 0.012, y: 0.278, w: 0.115, h: 0.036 },
  },
};

export interface CaptureSettings {
  capture_target: string;
  hud_profile: HudProfileId;
  hotkeys: HotkeyConfig;
  roi_overrides?: RoiOverrides;
  rover_nickname?: string | null;
}

export interface ForteScreenDetection {
  skill_levels: [number, number, number, number, number];
  bonus_nodes_unlocked: number;
  bonus_node_flags: boolean[];
  parsed_skill_mask?: [boolean, boolean, boolean, boolean, boolean];
}

export interface CaptureDiagnosticsResult {
  capture_target: string;
  hud_profile: string;
  frame_width: number;
  frame_height: number;
  mean_brightness: number;
  is_likely_black_frame: boolean;
  timer_roi?: NormalizedRect;
  raw_timer_ocr: string | null;
  parsed_timer_secs: number | null;
  pause_modal_visible: boolean;
  timer_crop_png_base64: string;
  timer_bw_png_base64: string;
  whiwa_score_roi?: NormalizedRect | null;
  whiwa_score_crop_png_base64?: string | null;
  whiwa_score_bw_png_base64?: string | null;
  raw_whiwa_score_ocr?: string | null;
  parsed_whiwa_score?: number | null;
  boss_hp_pct?: number | null;
  active_slot?: number | null;
  concerto_pct?: number | null;
  resonance_chain_sequence?: number | null;
  forte_detection?: ForteScreenDetection | null;
}

export interface EchoCaptureDiagnosticsResult {
  capture_target: string;
  hud_profile: string;
  frame_width: number;
  frame_height: number;
  mean_brightness: number;
  is_likely_black_frame: boolean;
  echo_roi: NormalizedRect;
  echo_crop_png_base64: string;
  echo_preprocessed_png_base64: string;
  raw_ocr_text: string | null;
  parsed_card: ParsedDiscordCard | null;
}

export type RosterScanSourceScreen =
  | "resonator_overview"
  | "resonator_weapon"
  | "resonator_chain"
  | "resonator_forte"
  | "backpack_weapon"
  | "unknown";

export interface ScannedResonatorStats {
  hp?: number | null;
  atk?: number | null;
  def?: number | null;
  energy_regen_pct?: number | null;
  crit_rate_pct?: number | null;
  crit_dmg_pct?: number | null;
}

export interface ScannedRosterItem {
  source_screen: RosterScanSourceScreen | string;
  resonator_id: string | null;
  resonator_name: string | null;
  resonator_level: number | null;
  sequence: number | null;
  weapon_id: string | null;
  weapon_name: string | null;
  weapon_level: number | null;
  weapon_rank: number | null;
  overview_stats?: ScannedResonatorStats | null;
  forte_levels?: [number, number, number, number, number] | null;
  forte_bonus_nodes_unlocked?: number | null;
  warnings: string[];
  raw_ocr_text?: string | null;
}

export interface RosterScanResult {
  scanned: ScannedRosterItem;
  saved_build: SavedResonatorBuild | null;
  updated: boolean;
}

export interface RosterCaptureDiagnosticsResult {
  capture_target: string;
  hud_profile: string;
  frame_width: number;
  frame_height: number;
  mean_luma: number;
  looks_black: boolean;
  resonator_roi: NormalizedRect;
  raw_crop_png_base64: string;
  preprocessed_png_base64: string;
  raw_ocr_text: string | null;
  parsed: ScannedRosterItem | null;
}

export interface OfflineImageDiagnosticResult {
  capture: CaptureDiagnosticsResult;
  echo: EchoCaptureDiagnosticsResult;
  roster: RosterCaptureDiagnosticsResult;
  ocr_available: boolean;
}

export interface ImportCommunityRosterSummary {
  source_format: string;
  echoes_imported: number;
  builds_imported: number;
  skipped_echoes: ImportItemIssue[];
  skipped_characters: ImportItemIssue[];
  builds: SavedResonatorBuild[];
}

export const DEFAULT_HOTKEY_CONFIG: HotkeyConfig = {
  toggle_run: "F7",
  toggle_overlay: "F8",
  toggle_overlay_lock: "F9",
  scan_echo: "F10",
};

export const DEFAULT_CAPTURE_SETTINGS: CaptureSettings = {
  capture_target: "auto",
  hud_profile: "16:9",
  hotkeys: DEFAULT_HOTKEY_CONFIG,
  roi_overrides: DEFAULT_ROI_OVERRIDES,
};

export type OverlayHudMode = "auto" | "toa" | "whiwa" | "scan";

export interface OverlaySettings {
  hud_mode?: OverlayHudMode;
  opacity: number;
  compact: boolean;
  scale?: number;
  minimal?: boolean;
  show_pace: boolean;
  show_dps: boolean;
  show_boss_hp: boolean;
  show_rotation: boolean;
  show_outro: boolean;
  show_active_slot: boolean;
}

export const DEFAULT_OVERLAY_SETTINGS: OverlaySettings = {
  hud_mode: "auto",
  opacity: 0.9,
  compact: false,
  scale: 1,
  minimal: false,
  show_pace: true,
  show_dps: true,
  show_boss_hp: true,
  show_rotation: true,
  show_outro: true,
  show_active_slot: true,
};

export interface TelemetryStatusChangedPayload {
  running: boolean;
  auto_mode: boolean;
}

export type EchoScanToastSource = "f10" | "watch_scan";
export type EchoScanToastStatus = "saved" | "duplicate" | "partial" | "error";

export interface EchoScanToastPayload {
  source: EchoScanToastSource | string;
  status: EchoScanToastStatus | string;
  title: string;
  detail: string;
  echo_name: string | null;
  substat_count: number;
  saved_count: number;
  duplicate_count: number;
}

export interface ScannerStatusChangedPayload {
  active: boolean;
  kind: "echoes" | "roster" | "weapons" | "idle" | string;
}

export interface StartLiveTelemetryRequest {
  mode: EndgameMode;
  floor_id?: string | null;
  floor_name?: string | null;
  team_id?: string | null;
  total_boss_hp?: number | null;
  three_star_time_limit_secs?: number | null;
  theoretical_team_dps?: number | null;
  target_rotation_secs?: number | null;
  member_names?: [string, string, string] | null;
  auto_mode?: boolean;
  keyboard_layout?: KeyboardLayout | null;
  whiwa_target_s_score?: number | null;
  record_debug_bundle?: boolean;
}

export type LocalAssetsCategory = "resonators" | "weapons" | "echoes" | "sonatas";

export interface LocalAssetsCounts {
  resonators: number;
  weapons: number;
  echoes: number;
  sonatas: number;
}

export interface LocalAssetsStatus {
  dir: string | null;
  exists: boolean;
  counts: LocalAssetsCounts;
  available_keys: string[];
}

export const OVERLAY_LOCK_CHANGED_EVENT = "overlay://lock-changed";
export const TELEMETRY_OVERLAY_TICK_EVENT = "telemetry://overlay-tick";
export const TELEMETRY_RUN_COMPLETED_EVENT = "telemetry://run-completed";
export const TELEMETRY_STATUS_CHANGED_EVENT = "telemetry://status-changed";
export const SCANNER_ECHO_DETECTED_EVENT = "scanner://echo-detected";
export const SCANNER_ECHO_TOAST_EVENT = "scanner://echo-toast";
export const SCANNER_ROSTER_DETECTED_EVENT = "scanner://roster-detected";
export const SCANNER_WEAPON_DETECTED_EVENT = "scanner://weapon-detected";
export const SCANNER_STATUS_CHANGED_EVENT = "scanner://status-changed";
export const SETTINGS_HOTKEYS_CHANGED_EVENT = "settings://hotkeys-changed";
export const SETTINGS_OVERLAY_CHANGED_EVENT = "settings://overlay-changed";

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

export function triageEchoInventory(invoker?: CommandInvoker): Promise<EchoTriageSummary> {
  return invokeCommand<EchoTriageSummary>("triage_echo_inventory", undefined, invoker);
}

export function equipEchoLoadout(
  resonatorId: string,
  echoIds: string[],
  invoker?: CommandInvoker,
): Promise<number> {
  return invokeCommand<number>(
    "equip_echo_loadout",
    { resonator_id: resonatorId, echo_ids: echoIds },
    invoker,
  );
}

export function equipTeamEchoLoadouts(
  assignments: TeamEquipAssignment[],
  invoker?: CommandInvoker,
): Promise<number> {
  return invokeCommand<number>("equip_team_echo_loadouts", { assignments }, invoker);
}

export function listToaFloors(invoker?: CommandInvoker): Promise<ToaFloorDefinition[]> {
  return invokeCommand<ToaFloorDefinition[]>("list_toa_floors", undefined, invoker);
}

export function importToaCycleJson(
  jsonPayload: string,
  invoker?: CommandInvoker,
): Promise<ToaFloorDefinition[]> {
  return invokeCommand<ToaFloorDefinition[]>(
    "import_toa_cycle_json",
    { json_payload: jsonPayload },
    invoker,
  );
}

export function resetToaCycle(invoker?: CommandInvoker): Promise<ToaFloorDefinition[]> {
  return invokeCommand<ToaFloorDefinition[]>("reset_toa_cycle", undefined, invoker);
}

export function optimizeEchoLoadout(
  request: OptimizeEchoesRequest,
  invoker?: CommandInvoker,
): Promise<OptimizeEchoesResponse> {
  return invokeCommand<OptimizeEchoesResponse>("optimize_echo_loadout", { request }, invoker);
}

export function optimizeEchoesDps(
  request: DpsOptimizeEchoesRequest,
  invoker?: CommandInvoker,
): Promise<DpsOptimizeEchoesResult> {
  return invokeCommand<DpsOptimizeEchoesResult>("optimize_echoes_dps", { request }, invoker);
}

export function optimizeTeamEchoes(
  request: OptimizeTeamEchoesRequest,
  invoker?: CommandInvoker,
): Promise<TeamEchoAllocationResult> {
  return invokeCommand<TeamEchoAllocationResult>("optimize_team_echoes", { request }, invoker);
}

export function adviseEchoTuning(
  input: EchoTuningAdviceInput,
  invoker?: CommandInvoker,
): Promise<EchoTuningAdvice> {
  return invokeCommand<EchoTuningAdvice>("advise_echo_tuning", { input }, invoker);
}

export function evaluateWaveplatePriority(
  request: WaveplatePriorityRequest,
  invoker?: CommandInvoker,
): Promise<WaveplatePriorityReport> {
  return invokeCommand<WaveplatePriorityReport>(
    "evaluate_waveplate_priority",
    { request },
    invoker,
  );
}

export function toggleOverlayWindow(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("toggle_overlay_window", undefined, invoker);
}

export function getStaticCatalog(invoker?: CommandInvoker): Promise<StaticCatalogResponse> {
  return invokeCommand<StaticCatalogResponse>("get_static_catalog", undefined, invoker);
}

export function listResonatorBuilds(invoker?: CommandInvoker): Promise<SavedResonatorBuild[]> {
  return invokeCommand<SavedResonatorBuild[]>("list_resonator_builds", undefined, invoker);
}

export function upsertResonatorBuild(
  build: SavedResonatorBuild,
  invoker?: CommandInvoker,
): Promise<void> {
  return invokeCommand<void>("upsert_resonator_build", { build }, invoker);
}

export function deleteResonatorBuild(id: string, invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("delete_resonator_build", { id }, invoker);
}

export function listOwnedWeapons(invoker?: CommandInvoker): Promise<OwnedWeapon[]> {
  return invokeCommand<OwnedWeapon[]>("list_owned_weapons", undefined, invoker);
}

export function upsertOwnedWeapon(
  weapon: OwnedWeapon,
  invoker?: CommandInvoker,
): Promise<OwnedWeapon> {
  return invokeCommand<OwnedWeapon>("upsert_owned_weapon", { weapon }, invoker);
}

export function deleteOwnedWeapon(id: string, invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("delete_owned_weapon", { id }, invoker);
}

export function syncOwnedWeaponsFromBuilds(invoker?: CommandInvoker): Promise<OwnedWeapon[]> {
  return invokeCommand<OwnedWeapon[]>("sync_owned_weapons_from_builds", undefined, invoker);
}

export function scanScreenWeaponOnce(
  saveToInventory?: boolean,
  invoker?: CommandInvoker,
): Promise<WeaponScanResult> {
  return invokeCommand<WeaponScanResult>(
    "scan_screen_weapon_once",
    { save_to_inventory: saveToInventory ?? false },
    invoker,
  );
}

export function startWatchAndScanWeapons(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("start_watch_and_scan_weapons", undefined, invoker);
}

export function stopWatchAndScanWeapons(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("stop_watch_and_scan_weapons", undefined, invoker);
}

export function getAccountResources(invoker?: CommandInvoker): Promise<AccountResources> {
  return invokeCommand<AccountResources>("get_account_resources", undefined, invoker);
}

export function saveAccountResources(
  resources: AccountResources,
  invoker?: CommandInvoker,
): Promise<AccountResources> {
  return invokeCommand<AccountResources>("save_account_resources", { resources }, invoker);
}

export function recommendAccountTeams(
  request: AccountTeamRecommendationRequest,
  invoker?: CommandInvoker,
): Promise<AccountTeamRecommendations> {
  return invokeCommand<AccountTeamRecommendations>("recommend_account_teams", { request }, invoker);
}

export function generateAccountRoadmap(
  request: AccountRoadmapRequest,
  invoker?: CommandInvoker,
): Promise<AccountRoadmapReport> {
  return invokeCommand<AccountRoadmapReport>("generate_account_roadmap", { request }, invoker);
}

export function compareEchoUpgradeStrategies(
  input: EchoStrategyComparisonInput,
  invoker?: CommandInvoker,
): Promise<EchoStrategyComparisonReport> {
  return invokeCommand<EchoStrategyComparisonReport>(
    "compare_echo_upgrade_strategies",
    { input },
    invoker,
  );
}

export function listTeams(invoker?: CommandInvoker): Promise<SavedTeam[]> {
  return invokeCommand<SavedTeam[]>("list_teams", undefined, invoker);
}

export function upsertTeam(team: SavedTeam, invoker?: CommandInvoker): Promise<void> {
  return invokeCommand<void>("upsert_team", { team }, invoker);
}

export function deleteTeam(id: string, invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("delete_team", { id }, invoker);
}

export function listCustomStageBuffs(invoker?: CommandInvoker): Promise<SavedStageBuffPreset[]> {
  return invokeCommand<SavedStageBuffPreset[]>("list_custom_stage_buffs", undefined, invoker);
}

export function upsertCustomStageBuff(
  preset: SavedStageBuffPreset,
  invoker?: CommandInvoker,
): Promise<SavedStageBuffPreset> {
  return invokeCommand<SavedStageBuffPreset>("upsert_custom_stage_buff", { preset }, invoker);
}

export function deleteCustomStageBuff(
  presetId: string,
  invoker?: CommandInvoker,
): Promise<boolean> {
  return invokeCommand<boolean>("delete_custom_stage_buff", { preset_id: presetId }, invoker);
}

export function getToaVigorPlan(invoker?: CommandInvoker): Promise<ToaVigorPlanResponse> {
  return invokeCommand<ToaVigorPlanResponse>("get_toa_vigor_plan", undefined, invoker);
}

export function saveToaVigorPlan(
  plan: ToaVigorPlan,
  invoker?: CommandInvoker,
): Promise<ToaVigorPlanResponse> {
  return invokeCommand<ToaVigorPlanResponse>("save_toa_vigor_plan", { plan }, invoker);
}

export function evaluateTeamRotation(
  input: TeamRotationInput,
  invoker?: CommandInvoker,
): Promise<RotationSummary> {
  return invokeCommand<RotationSummary>("evaluate_team_rotation_cmd", { input }, invoker);
}

export function compareWeaponsAb(
  request: CompareWeaponsRequest,
  invoker?: CommandInvoker,
): Promise<WeaponComparisonResult> {
  return invokeCommand<WeaponComparisonResult>("compare_weapons_ab", { request }, invoker);
}

export function estimateRefarmGains(
  request: EstimateRefarmRequest,
  invoker?: CommandInvoker,
): Promise<RefarmSlotEstimate[]> {
  return invokeCommand<RefarmSlotEstimate[]>("estimate_refarm_gains_cmd", { request }, invoker);
}

export function importEchoesJson(
  rawJson: string,
  invoker?: CommandInvoker,
): Promise<ImportEchoesSummary> {
  return invokeCommand<ImportEchoesSummary>("import_echoes_json", { raw_json: rawJson }, invoker);
}

export function exportInventoryJson(invoker?: CommandInvoker): Promise<string> {
  return invokeCommand<string>("export_inventory_json", undefined, invoker);
}

export function exportFullProfileJson(invoker?: CommandInvoker): Promise<string> {
  return invokeCommand<string>("export_full_profile_json", undefined, invoker);
}

export function importFullProfileJson(
  jsonPayload: string,
  invoker?: CommandInvoker,
): Promise<FullProfileImportSummary> {
  return invokeCommand<FullProfileImportSummary>(
    "import_full_profile_json",
    { json_payload: jsonPayload },
    invoker,
  );
}

export function parseDiscordCardOcr(
  rawText: string,
  invoker?: CommandInvoker,
): Promise<ParsedDiscordCard> {
  return invokeCommand<ParsedDiscordCard>(
    "parse_discord_card_ocr_cmd",
    { raw_text: rawText },
    invoker,
  );
}

export function getOverlayState(invoker?: CommandInvoker): Promise<OverlayStateResponse> {
  return invokeCommand<OverlayStateResponse>("get_overlay_state", undefined, invoker);
}

export function setOverlayLocked(
  locked: boolean,
  invoker?: CommandInvoker,
): Promise<OverlayStateResponse> {
  return invokeCommand<OverlayStateResponse>("set_overlay_locked", { locked }, invoker);
}

export function saveOverlayPosition(x: number, y: number, invoker?: CommandInvoker): Promise<void> {
  return invokeCommand<void>("save_overlay_position", { x, y }, invoker);
}

export function getOverlaySettings(invoker?: CommandInvoker): Promise<OverlaySettings> {
  return invokeCommand<OverlaySettings>("get_overlay_settings", undefined, invoker);
}

export function updateOverlaySettings(
  settings: OverlaySettings,
  invoker?: CommandInvoker,
): Promise<OverlaySettings> {
  return invokeCommand<OverlaySettings>("update_overlay_settings", { settings }, invoker);
}

export function getCaptureCapabilities(invoker?: CommandInvoker): Promise<PlatformCapabilities> {
  return invokeCommand<PlatformCapabilities>("get_capture_capabilities", undefined, invoker);
}

export function listCaptureTargets(invoker?: CommandInvoker): Promise<CaptureTargetInfo[]> {
  return invokeCommand<CaptureTargetInfo[]>("list_capture_targets", undefined, invoker);
}

export function getCaptureSettings(invoker?: CommandInvoker): Promise<CaptureSettings> {
  return invokeCommand<CaptureSettings>("get_capture_settings", undefined, invoker);
}

export function updateCaptureSettings(
  settings: CaptureSettings,
  invoker?: CommandInvoker,
): Promise<CaptureSettings> {
  return invokeCommand<CaptureSettings>("update_capture_settings", { settings }, invoker);
}

export function testCaptureDiagnostics(
  invoker?: CommandInvoker,
): Promise<CaptureDiagnosticsResult> {
  return invokeCommand<CaptureDiagnosticsResult>("test_capture_diagnostics", undefined, invoker);
}

export function testEchoCaptureDiagnostics(
  invoker?: CommandInvoker,
): Promise<EchoCaptureDiagnosticsResult> {
  return invokeCommand<EchoCaptureDiagnosticsResult>(
    "test_echo_capture_diagnostics",
    undefined,
    invoker,
  );
}

export function getKeyboardLayout(invoker?: CommandInvoker): Promise<KeyboardLayout> {
  return invokeCommand<KeyboardLayout>("get_keyboard_layout", undefined, invoker);
}

export function setKeyboardLayout(
  layout: KeyboardLayout,
  invoker?: CommandInvoker,
): Promise<KeyboardLayout> {
  return invokeCommand<KeyboardLayout>("set_keyboard_layout", { layout }, invoker);
}

export function listCombatRuns(
  limit: number,
  invoker?: CommandInvoker,
): Promise<CombatRunRecord[]> {
  return invokeCommand<CombatRunRecord[]>("list_combat_runs", { limit }, invoker);
}

export function getCombatRunReport(
  id: string,
  invoker?: CommandInvoker,
): Promise<RunDiagnosticReport> {
  return invokeCommand<RunDiagnosticReport>("get_combat_run_report", { id }, invoker);
}

export function deleteCombatRun(id: string, invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("delete_combat_run", { id }, invoker);
}

export function updateCombatRunNote(
  runId: string,
  note: string,
  invoker?: CommandInvoker,
): Promise<boolean> {
  return invokeCommand<boolean>("update_combat_run_note", { run_id: runId, note }, invoker);
}

export function analyzeCombatRun(
  input: RunAnalysisInput,
  invoker?: CommandInvoker,
): Promise<RunDiagnosticReport> {
  return invokeCommand<RunDiagnosticReport>("analyze_combat_run_cmd", { input }, invoker);
}

export function runDemoTelemetrySimulation(
  floorId?: string | null,
  theoreticalTeamDps?: number | null,
  invoker?: CommandInvoker,
): Promise<RunDiagnosticReport> {
  return invokeCommand<RunDiagnosticReport>(
    "run_demo_telemetry_simulation",
    {
      floor_id: floorId ?? null,
      theoretical_team_dps: theoreticalTeamDps ?? null,
    },
    invoker,
  );
}

export function startLiveTelemetry(
  request: StartLiveTelemetryRequest,
  invoker?: CommandInvoker,
): Promise<boolean> {
  return invokeCommand<boolean>("start_live_telemetry", { request }, invoker);
}

export function stopLiveTelemetry(invoker?: CommandInvoker): Promise<RunDiagnosticReport | null> {
  return invokeCommand<RunDiagnosticReport | null>("stop_live_telemetry", undefined, invoker);
}

export function scanImageBase64DiscordCard(
  imageBase64: string,
  invoker?: CommandInvoker,
): Promise<ParsedDiscordCard> {
  return invokeCommand<ParsedDiscordCard>(
    "scan_image_base64_discord_card",
    { image_base64: imageBase64 },
    invoker,
  );
}

export function scanScreenEchoOnce(invoker?: CommandInvoker): Promise<ParsedDiscordCard> {
  return invokeCommand<ParsedDiscordCard>("scan_screen_echo_once", undefined, invoker);
}

export function startWatchAndScanEchoes(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("start_watch_and_scan_echoes", undefined, invoker);
}

export function stopWatchAndScanEchoes(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("stop_watch_and_scan_echoes", undefined, invoker);
}

export function scanScreenRosterOnce(
  activeResonatorId?: string | null,
  invoker?: CommandInvoker,
): Promise<RosterScanResult> {
  return invokeCommand<RosterScanResult>(
    "scan_screen_roster_once",
    { active_resonator_id: activeResonatorId ?? null },
    invoker,
  );
}

export function testRosterCaptureDiagnostics(
  invoker?: CommandInvoker,
): Promise<RosterCaptureDiagnosticsResult> {
  return invokeCommand<RosterCaptureDiagnosticsResult>(
    "test_roster_capture_diagnostics",
    undefined,
    invoker,
  );
}

export async function diagnoseImageBase64(
  imageBase64: string,
  invoker?: CommandInvoker,
): Promise<OfflineImageDiagnosticResult> {
  return invokeCommand<OfflineImageDiagnosticResult>(
    "diagnose_image_base64",
    { image_base64: imageBase64 },
    invoker,
  );
}

export function startWatchAndScanRoster(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("start_watch_and_scan_roster", undefined, invoker);
}

export function stopWatchAndScanRoster(invoker?: CommandInvoker): Promise<boolean> {
  return invokeCommand<boolean>("stop_watch_and_scan_roster", undefined, invoker);
}

export function importCommunityRosterJson(
  rawJson: string,
  invoker?: CommandInvoker,
): Promise<ImportCommunityRosterSummary> {
  return invokeCommand<ImportCommunityRosterSummary>(
    "import_community_roster_json_cmd",
    { raw_json: rawJson },
    invoker,
  );
}

export function importAccountFromVideoOrFolder(
  request: OfflineBoxImportRequest,
  invoker?: CommandInvoker,
): Promise<OfflineBoxImportReport> {
  return invokeCommand<OfflineBoxImportReport>(
    "import_account_from_video_or_folder",
    { request },
    invoker,
  );
}

export async function getRuntimeStatus(invoker?: CommandInvoker): Promise<RuntimeStatus> {
  if (!invoker && !isTauriRuntime()) {
    return { ...DEFAULT_RUNTIME_STATUS };
  }
  try {
    const result = await invokeCommand<RuntimeStatus>("get_runtime_status", undefined, invoker);
    return {
      telemetry_running: Boolean(result?.telemetry_running),
      active_watch_scanner: result?.active_watch_scanner ?? null,
      latest_overlay_snapshot: result?.latest_overlay_snapshot ?? null,
    };
  } catch {
    return { ...DEFAULT_RUNTIME_STATUS };
  }
}

export function getLocalAssetsStatus(invoker?: CommandInvoker): Promise<LocalAssetsStatus> {
  return invokeCommand<LocalAssetsStatus>("get_local_assets_status", undefined, invoker);
}

export function setLocalAssetsDir(
  dir: string | null,
  invoker?: CommandInvoker,
): Promise<LocalAssetsStatus> {
  return invokeCommand<LocalAssetsStatus>("set_local_assets_dir", { dir }, invoker);
}

export function readLocalAssetDataUrl(
  category: LocalAssetsCategory,
  assetId: string,
  invoker?: CommandInvoker,
): Promise<string | null> {
  return invokeCommand<string | null>(
    "read_local_asset_data_url",
    { category, asset_id: assetId },
    invoker,
  );
}
