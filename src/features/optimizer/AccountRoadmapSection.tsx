import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { NotifyToastFn } from "../../shared/DashboardToastStack";
import { EchoCostBadge, FarmSourceIcon } from "../../shared/WuWaIcons";
import {
  type AccountRoadmapMode,
  type AccountRoadmapReport,
  type AccountRoadmapRequest,
  type EchoFarmDifficulty,
  type EchoFarmSource,
  type EchoSlotDiagnostic,
  type EchoSlotVerdict,
  type EchoStoppingProfile,
  type EchoUpgradeGoal,
  type EchoUpgradePolicy,
  type GearSharingPolicy,
  type IpcError,
  type RoadmapActionKind,
  type RoadmapMaterialRequirement,
  type RotationStyle,
  type SavedResonatorBuild,
  type SavedTeam,
  type StaticCatalogResponse,
  generateAccountRoadmap,
  listResonatorBuilds,
  listTeams,
  parseIpcError,
} from "../../shared/ipc";
import { formatEchoCost, formatMainStatKind, formatNumber } from "../../shared/wuwaHelpers";

function resolveRoutineGroupFarmSource(
  groupKey: string,
  firstSlotSource?: EchoFarmSource,
): EchoFarmSource {
  if (firstSlotSource) {
    return firstSlotSource;
  }
  if (groupKey.includes("nightmare_nest")) {
    return "nightmare_nest";
  }
  if (groupKey.includes("nightmare_boss")) {
    return "nightmare_boss";
  }
  if (groupKey.includes("overworld")) {
    return "overworld_route";
  }
  return "tacet_field_or_gateways";
}

export interface AccountRoadmapSectionProps {
  catalog?: StaticCatalogResponse | null;
  savedBuilds?: SavedResonatorBuild[];
  savedTeams?: SavedTeam[];
  requestedMode?: AccountRoadmapMode;
  requestedFocusMemberIds?: string[];
  requestedFocusTeamName?: string;
  requestedFocusKey?: number;
  onListResonatorBuilds?: () => Promise<SavedResonatorBuild[]>;
  onListTeams?: () => Promise<SavedTeam[]>;
  onGenerateAccountRoadmap?: (request: AccountRoadmapRequest) => Promise<AccountRoadmapReport>;
  onNotify?: NotifyToastFn;
}

const CUSTOM_FOCUS_TEAM_VALUE = "__custom_focus_team__";

type VerdictFilter = "all" | EchoSlotVerdict;

const ROADMAP_MODES: ReadonlyArray<{ value: AccountRoadmapMode; label: string }> = [
  { value: "toa_multi_team", label: "ToA Multi-Teams" },
  { value: "focus_team", label: "Focus 1 Team" },
  { value: "global_account", label: "Compte Global" },
];

const STOPPING_PROFILES: ReadonlyArray<{ value: EchoStoppingProfile; label: string }> = [
  { value: "resource_saver", label: "Économe (< 1,0 % / 1000 WP)" },
  { value: "balanced", label: "Équilibré (< 0,5 % / 1000 WP)" },
  { value: "min_max", label: "Min-Max (< 0,25 % / 1000 WP)" },
];

const ECHO_UPGRADE_POLICIES: ReadonlyArray<{ value: EchoUpgradePolicy; label: string }> = [
  { value: "auto", label: "Auto (Stock + Source)" },
  { value: "ultra_eco_plus5", label: "Gros farm · Cutoff +5" },
  { value: "eco_plus10", label: "Économe · Cutoff +10" },
  { value: "balanced_plus15", label: "Équilibré · Cutoff +10/+15" },
  { value: "fast_plus20", label: "Rapide · Cutoff +20" },
  { value: "rush_plus25", label: "Rush · +25 direct" },
];

const POLICY_CUTOFF_LABELS: Record<EchoUpgradePolicy, string> = {
  auto: "Auto",
  ultra_eco_plus5: "+5",
  eco_plus10: "+10",
  balanced_plus15: "+15",
  fast_plus20: "+20",
  rush_plus25: "+25",
};

const FARM_DIFFICULTY_LABELS: Record<EchoFarmDifficulty, string> = {
  very_easy: "Très facile",
  easy: "Facile",
  moderate: "Modéré",
  hard: "Difficile",
};

const UPGRADE_GOAL_LABELS: Record<EchoUpgradeGoal, string> = {
  double_crit: "Double Crit",
  double_crit_plus_one: "Double Crit + 1",
  three_useful: "3+ utiles",
};

const ACTION_KIND_LABELS: Record<RoadmapActionKind, string> = {
  weapon_level: "Arme",
  forte_skill: "Forte",
  forte_bonus_nodes: "Nœuds",
  resonator_level: "Niveau",
  echo_tune_stock: "Tuner +0",
  echo_refarm: "Re-farm Écho",
};

const ACTION_KIND_TONE_CLASSES: Record<RoadmapActionKind, string> = {
  weapon_level: "roadmap-kind-badge--weapon",
  forte_skill: "roadmap-kind-badge--forte",
  forte_bonus_nodes: "roadmap-kind-badge--nodes",
  resonator_level: "roadmap-kind-badge--level",
  echo_tune_stock: "roadmap-kind-badge--tune",
  echo_refarm: "roadmap-kind-badge--refarm",
};

function formatSignedPct(value: number, decimals = 2): string {
  const safe = Number.isFinite(value) ? value : 0;
  return `${safe >= 0 ? "+" : ""}${safe.toFixed(decimals)}%`;
}

function escapeMarkdownCell(value: string): string {
  return value.replace(/\|/g, "\\|").replace(/\r?\n/g, " ");
}

function formatRoadmapModeLabel(mode: AccountRoadmapMode): string {
  return ROADMAP_MODES.find((opt) => opt.value === mode)?.label ?? mode;
}

function formatStoppingProfileLabel(profile: EchoStoppingProfile): string {
  return STOPPING_PROFILES.find((opt) => opt.value === profile)?.label ?? profile;
}

function formatEchoUpgradePolicyLabel(policy: EchoUpgradePolicy): string {
  return ECHO_UPGRADE_POLICIES.find((opt) => opt.value === policy)?.label ?? policy;
}

function formatFarmMinutes(minutes: number): string {
  const safe = Number.isFinite(minutes) && minutes > 0 ? minutes : 0;
  const rounded = Math.round(safe);
  if (rounded < 60) {
    return `~${rounded} min`;
  }
  const hours = Math.floor(rounded / 60);
  const rem = rounded % 60;
  return `~${rounded} min (${hours}h${String(rem).padStart(2, "0")})`;
}

function formatEchoVerdictMarkdown(diag: EchoSlotDiagnostic): string {
  if (diag.verdict === "sufficient_stop") {
    return "Suffisant ✓";
  }
  if (diag.verdict === "tune_owned_stock") {
    return `Tuner +0 (×${diag.matching_plus0_stock_count})`;
  }
  return "Re-farmer";
}

export function formatAccountRoadmapMarkdown(report: AccountRoadmapReport): string {
  const lines: string[] = [];
  const styleLabel = report.rotation_style === "quickswap" ? "Quickswap" : "Classique (Standard)";
  const policyLabel =
    report.gear_sharing_policy === "strict_no_share"
      ? "Strict (Zéro partage)"
      : "ToA (Swap entre teams)";
  const invModeLabel =
    report.resource_inventory_mode === "detailed" ? "Mode Détaillé" : "Mode Rapide";

  lines.push("# Roadmap Compte — Wuthering Waves");
  lines.push("");
  lines.push(
    `- **Mode** : ${formatRoadmapModeLabel(report.mode)} · **Style** : ${styleLabel} · **Partage** : ${policyLabel}`,
  );
  lines.push(
    `- **Seuil d'arrêt Échos** : ${formatStoppingProfileLabel(report.stopping_profile)} (< ${report.stopping_threshold_pct_per_1000_wp.toFixed(2)}% DPS / 1000 WP)`,
  );
  lines.push(
    `- **Seuil équipe prête** : ${formatNumber(report.target_ready_dps, 0)} DPS · **Stock déduit** : ${invModeLabel}`,
  );

  lines.push("");
  lines.push("## Maturité des Équipes");
  lines.push("");
  if (report.teams.length === 0) {
    lines.push("_Aucune équipe retenue._");
  } else {
    lines.push("| Team | DPS Actuel | Seuil | Statut | Prochain Focus |");
    lines.push("| --- | ---: | ---: | --- | --- |");
    for (const team of report.teams) {
      const status = team.is_ready ? "Prête ✓" : `À monter (${team.readiness_pct.toFixed(0)}%)`;
      lines.push(
        `| ${escapeMarkdownCell(team.team_name)} | ${formatNumber(team.current_dps, 0)} DPS | ${formatNumber(team.target_ready_dps, 0)} DPS | ${status} | ${escapeMarkdownCell(team.recommended_next_focus)} |`,
      );
    }
  }

  lines.push("");
  lines.push("## Liste de Courses Nette");
  lines.push("");
  const savedWp =
    report.total_gross_waveplates > report.total_net_waveplates
      ? report.total_gross_waveplates - report.total_net_waveplates
      : 0;
  const wpSummary =
    savedWp > 0
      ? `**${formatNumber(report.total_net_waveplates, 0)} WP nettes** (brut ${formatNumber(report.total_gross_waveplates, 0)} WP · -${formatNumber(savedWp, 0)} WP stock)`
      : `**${formatNumber(report.total_net_waveplates, 0)} WP nettes** (brut ${formatNumber(report.total_gross_waveplates, 0)} WP)`;
  lines.push(
    `- **Waveplates** : ${wpSummary} · **Durée estimée** : ~${report.total_estimated_days.toFixed(1)} jours`,
  );

  const mat = report.shopping_list;
  const forgeryLabel = mat.forgery_weapon_type
    ? `Forgery (Or · ${mat.forgery_weapon_type})`
    : "Forgery (Or)";
  const materialEntries: Array<[string, number]> = [
    ["Shell Credits", mat.shell_credits],
    ["EXP Perso", mat.resonator_exp],
    ["EXP Arme", mat.weapon_exp],
    ["EXP Écho", mat.echo_exp],
    [forgeryLabel, mat.forgery_gold],
    ["Boss Hebdo", mat.weekly_boss_mats],
    ["Premium Tuners", mat.premium_tuners],
    ["Runs Tacet Field", mat.tacet_field_runs],
  ];
  for (const [label, amount] of materialEntries) {
    if (amount > 0) {
      lines.push(`- **${label}** : ${formatNumber(amount, 0)}`);
    }
  }

  lines.push("");
  lines.push("## Plan d'Action Prioritaire");
  lines.push("");
  if (report.actions.length === 0) {
    lines.push("_Aucune action prioritaire restante._");
  } else {
    for (const action of report.actions) {
      const kindLabel = ACTION_KIND_LABELS[action.kind] ?? action.kind;
      lines.push(
        `${action.rank}. **[#${action.rank} · ${kindLabel}] ${action.resonator_name} (${action.team_name})** — ${action.title} (${action.current_state} → ${action.target_state}) : **${formatSignedPct(action.team_dps_gain_pct)} DPS** (+${formatNumber(action.team_dps_gain, 0)} DPS), **${formatNumber(action.net_waveplates, 0)} WP nettes** (~${action.estimated_days.toFixed(1)} j), ROI **${formatSignedPct(action.roi_pct_per_100_wp)} / 100 WP**`,
      );
    }
  }

  if (report.echo_farming_plan) {
    const plan = report.echo_farming_plan;
    lines.push("");
    lines.push("## Plan de Farm & d'Upgrade d'Échos");
    lines.push("");
    lines.push(
      `- **Stratégie** : ${formatEchoUpgradePolicyLabel(plan.selected_policy)} · **Slots à farmer** : ${plan.total_slots_to_farm} (~${plan.total_expected_plus0_echoes.toFixed(1)} Échos +0)`,
    );
    lines.push(
      `- **Budget estimé vs Stock** : ${formatNumber(plan.total_expected_net_echo_exp, 0)} EXP (${plan.stock_echo_exp_coverage_pct.toFixed(0)}% couvert) · ${formatNumber(plan.total_expected_net_tuners, 0)} Tuners (${plan.stock_tuners_coverage_pct.toFixed(0)}% couvert) · ${formatNumber(plan.total_expected_waveplates, 0)} WP · ${formatFarmMinutes(plan.total_expected_farm_minutes)}`,
    );
    if (plan.total_slots_to_farm === 0) {
      lines.push("_Tous vos slots d'Échos sont déjà « Suffisant ✓ » selon votre seuil d'arrêt !_");
    } else {
      for (const group of plan.routine_groups) {
        lines.push("");
        lines.push(
          `### ${group.title_fr} (${group.waveplates_label} · ~${group.total_expected_plus0_echoes.toFixed(1)} +0 · ${formatNumber(group.total_expected_waveplates, 0)} WP · ${formatFarmMinutes(group.total_expected_farm_minutes)})`,
        );
        for (const slot of group.slots) {
          const stockPart =
            slot.owned_plus0_count > 0 ? ` · Stock +0 ×${slot.owned_plus0_count}` : "";
          lines.push(
            `- **${slot.resonator_name} (T${slot.team_index} · #${slot.slot_index})** — ${formatEchoCost(slot.cost)} ${slot.sonata_set} (${formatMainStatKind(slot.target_main_stat)}) · ${FARM_DIFFICULTY_LABELS[slot.farm_difficulty]} · Cutoff **${POLICY_CUTOFF_LABELS[slot.recommended_policy]}**${stockPart} : ${slot.tuning_rule_fr}`,
          );
        }
      }
    }
  }

  lines.push("");
  lines.push("## Diagnostic Échos & Seuils d'Arrêt");
  lines.push("");
  lines.push(
    `- **Suffisant ✓** : ${report.stopped_echo_count} · **Tuner +0** : ${report.tune_stock_echo_count} · **Re-farmer** : ${report.refarm_echo_count}`,
  );
  if (report.echo_diagnostics.length > 0) {
    lines.push("");
    lines.push("| Perso | Slot | Écho | RV% | Gain / 1000 WP | Verdict |");
    lines.push("| --- | --- | --- | ---: | ---: | --- |");
    for (const diag of report.echo_diagnostics) {
      lines.push(
        `| ${escapeMarkdownCell(diag.resonator_name)} | #${diag.slot_index + 1} | ${escapeMarkdownCell(diag.echo_name)} (C${diag.cost} · ${escapeMarkdownCell(diag.sonata_set)}) | ${diag.roll_value_pct.toFixed(1)}% | ${formatSignedPct(diag.marginal_team_dps_gain_pct_per_1000_wp)} | ${formatEchoVerdictMarkdown(diag)} |`,
      );
    }
  }

  if (report.warnings.length > 0) {
    lines.push("");
    lines.push("## Avertissements");
    lines.push("");
    for (const warning of report.warnings) {
      lines.push(`- ⚠ ${warning}`);
    }
  }

  return lines.join("\n");
}

function buildMissingMaterialsPills(mat: RoadmapMaterialRequirement): string[] {
  const pills: string[] = [];
  if (mat.shell_credits > 0) {
    pills.push(`${formatNumber(mat.shell_credits, 0)} Shell Credits`);
  }
  if (mat.resonator_exp > 0) {
    pills.push(`${formatNumber(mat.resonator_exp, 0)} EXP Perso`);
  }
  if (mat.weapon_exp > 0) {
    pills.push(`${formatNumber(mat.weapon_exp, 0)} EXP Arme`);
  }
  if (mat.echo_exp > 0) {
    pills.push(`${formatNumber(mat.echo_exp, 0)} EXP Écho`);
  }
  if (mat.forgery_gold > 0) {
    const suffix = mat.forgery_weapon_type ? ` (${mat.forgery_weapon_type})` : "";
    pills.push(`${formatNumber(mat.forgery_gold, 0)} Forgery Or${suffix}`);
  }
  if (mat.weekly_boss_mats > 0) {
    pills.push(`${formatNumber(mat.weekly_boss_mats, 0)} Boss Hebdo`);
  }
  if (mat.premium_tuners > 0) {
    pills.push(`${formatNumber(mat.premium_tuners, 0)} Tuners`);
  }
  if (mat.tacet_field_runs > 0) {
    pills.push(`${formatNumber(mat.tacet_field_runs, 0)} Tacet Field`);
  }
  return pills;
}

function renderVerdictBadge(diag: EchoSlotDiagnostic) {
  if (diag.verdict === "sufficient_stop") {
    return (
      <span
        className="roadmap-verdict-badge roadmap-verdict-badge--stop"
        data-testid={`roadmap-echo-verdict-${diag.resonator_id}-${diag.slot_index}`}
      >
        Suffisant ✓ — Stop ici
      </span>
    );
  }
  if (diag.verdict === "tune_owned_stock") {
    return (
      <span
        className="roadmap-verdict-badge roadmap-verdict-badge--tune"
        data-testid={`roadmap-echo-verdict-${diag.resonator_id}-${diag.slot_index}`}
      >
        Tuner +0 (×{diag.matching_plus0_stock_count})
      </span>
    );
  }
  return (
    <span
      className="roadmap-verdict-badge roadmap-verdict-badge--refarm"
      data-testid={`roadmap-echo-verdict-${diag.resonator_id}-${diag.slot_index}`}
    >
      Re-farmer
    </span>
  );
}

export function AccountRoadmapSection({
  savedBuilds: externalSavedBuilds,
  savedTeams: externalSavedTeams,
  requestedMode,
  requestedFocusMemberIds,
  requestedFocusTeamName,
  requestedFocusKey = 0,
  onListResonatorBuilds = listResonatorBuilds,
  onListTeams = listTeams,
  onGenerateAccountRoadmap = generateAccountRoadmap,
  onNotify,
}: AccountRoadmapSectionProps) {
  const hasInitialCustomFocus =
    requestedFocusKey > 0 &&
    Array.isArray(requestedFocusMemberIds) &&
    requestedFocusMemberIds.length > 0;

  const [loadedBuilds, setLoadedBuilds] = useState<SavedResonatorBuild[]>(
    externalSavedBuilds ?? [],
  );
  const [loadedTeams, setLoadedTeams] = useState<SavedTeam[]>(externalSavedTeams ?? []);

  const [mode, setMode] = useState<AccountRoadmapMode>(() =>
    hasInitialCustomFocus ? "focus_team" : (requestedMode ?? "toa_multi_team"),
  );
  const [customFocusTeam, setCustomFocusTeam] = useState<{
    memberIds: string[];
    name: string;
  } | null>(() =>
    hasInitialCustomFocus && requestedFocusMemberIds
      ? {
          memberIds: [...requestedFocusMemberIds],
          name: requestedFocusTeamName?.trim() || requestedFocusMemberIds.join(" · "),
        }
      : null,
  );
  const [selectedFocusTeamId, setSelectedFocusTeamId] = useState<string>(() =>
    hasInitialCustomFocus ? CUSTOM_FOCUS_TEAM_VALUE : "",
  );
  const [rotationStyle, setRotationStyle] = useState<RotationStyle>("standard");
  const [gearSharingPolicy, setGearSharingPolicy] =
    useState<GearSharingPolicy>("toa_swap_between_teams");
  const [stoppingProfile, setStoppingProfile] = useState<EchoStoppingProfile>("balanced");
  const [echoUpgradePolicy, setEchoUpgradePolicy] = useState<EchoUpgradePolicy>("auto");
  const [verdictFilter, setVerdictFilter] = useState<VerdictFilter>("all");

  const [report, setReport] = useState<AccountRoadmapReport | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [copyStatus, setCopyStatus] = useState<string | null>(null);

  const hasRequestedOnceRef = useRef<boolean>(hasInitialCustomFocus);
  const lastAppliedFocusKeyRef = useRef<number>(requestedFocusKey);
  const requestSeqRef = useRef<number>(0);
  const generateFnRef = useRef(onGenerateAccountRoadmap);
  generateFnRef.current = onGenerateAccountRoadmap;

  useEffect(() => {
    if (requestedFocusKey <= 0 || requestedFocusKey === lastAppliedFocusKeyRef.current) {
      return;
    }
    lastAppliedFocusKeyRef.current = requestedFocusKey;
    if (requestedFocusMemberIds && requestedFocusMemberIds.length > 0) {
      hasRequestedOnceRef.current = true;
      setMode("focus_team");
      setCustomFocusTeam({
        memberIds: [...requestedFocusMemberIds],
        name: requestedFocusTeamName?.trim() || requestedFocusMemberIds.join(" · "),
      });
      setSelectedFocusTeamId(CUSTOM_FOCUS_TEAM_VALUE);
    } else if (requestedMode) {
      setMode(requestedMode);
    }
  }, [requestedFocusKey, requestedFocusMemberIds, requestedFocusTeamName, requestedMode]);

  useEffect(() => {
    if (externalSavedBuilds !== undefined) {
      setLoadedBuilds(externalSavedBuilds);
      return;
    }
    let active = true;
    onListResonatorBuilds()
      .then((items) => {
        if (active) {
          setLoadedBuilds(items);
        }
      })
      .catch(() => {
        // Non-blocking outside desktop runtime.
      });
    return () => {
      active = false;
    };
  }, [externalSavedBuilds, onListResonatorBuilds]);

  useEffect(() => {
    if (externalSavedTeams !== undefined) {
      setLoadedTeams(externalSavedTeams);
      return;
    }
    let active = true;
    onListTeams()
      .then((items) => {
        if (active) {
          setLoadedTeams(items);
        }
      })
      .catch(() => {
        // Non-blocking outside desktop runtime.
      });
    return () => {
      active = false;
    };
  }, [externalSavedTeams, onListTeams]);

  const selectedFocusTeam = useMemo(
    () => loadedTeams.find((team) => team.id === selectedFocusTeamId) ?? null,
    [loadedTeams, selectedFocusTeamId],
  );

  const activeRequest = useMemo<AccountRoadmapRequest>(() => {
    const req: AccountRoadmapRequest = {
      mode,
      rotation_style: rotationStyle,
      gear_sharing_policy: gearSharingPolicy,
      stopping_profile: stoppingProfile,
      echo_upgrade_policy: echoUpgradePolicy,
    };
    if (mode === "focus_team") {
      if (
        selectedFocusTeamId === CUSTOM_FOCUS_TEAM_VALUE &&
        customFocusTeam &&
        customFocusTeam.memberIds.length > 0
      ) {
        req.focus_member_ids = customFocusTeam.memberIds;
      } else if (selectedFocusTeam && selectedFocusTeam.member_ids.length > 0) {
        req.focus_member_ids = selectedFocusTeam.member_ids;
      }
    }
    return req;
  }, [
    customFocusTeam,
    echoUpgradePolicy,
    gearSharingPolicy,
    mode,
    rotationStyle,
    selectedFocusTeam,
    selectedFocusTeamId,
    stoppingProfile,
  ]);

  const runGenerate = useCallback(async (request: AccountRoadmapRequest) => {
    const seq = requestSeqRef.current + 1;
    requestSeqRef.current = seq;
    hasRequestedOnceRef.current = true;
    setIsLoading(true);
    setError(null);

    try {
      const result = await generateFnRef.current(request);
      if (requestSeqRef.current === seq) {
        setReport(result);
      }
    } catch (err) {
      if (requestSeqRef.current === seq) {
        setError(parseIpcError(err));
      }
    } finally {
      if (requestSeqRef.current === seq) {
        setIsLoading(false);
      }
    }
  }, []);

  const hasBuilds = loadedBuilds.length > 0;

  useEffect(() => {
    if (!hasBuilds && !hasRequestedOnceRef.current) {
      return;
    }
    void runGenerate(activeRequest);
  }, [activeRequest, hasBuilds, runGenerate]);

  const filteredDiagnostics = useMemo(() => {
    if (!report) {
      return [];
    }
    if (verdictFilter === "all") {
      return report.echo_diagnostics;
    }
    return report.echo_diagnostics.filter((item) => item.verdict === verdictFilter);
  }, [report, verdictFilter]);

  const savedWaveplates =
    report && report.total_gross_waveplates > report.total_net_waveplates
      ? report.total_gross_waveplates - report.total_net_waveplates
      : 0;

  const handleCopyMarkdown = async () => {
    if (!report) {
      return;
    }
    const markdown = formatAccountRoadmapMarkdown(report);
    try {
      if (typeof navigator === "undefined" || !navigator.clipboard?.writeText) {
        throw new Error("Presse-papiers indisponible dans cet environnement.");
      }
      await navigator.clipboard.writeText(markdown);
      setCopyStatus("Roadmap copiée en Markdown ✓");
      onNotify?.({
        tone: "success",
        title: "Roadmap copiée (Markdown)",
        detail: `${report.actions.length} action(s) · ${formatNumber(report.total_net_waveplates, 0)} WP nettes`,
      });
    } catch (err) {
      const parsed = parseIpcError(err);
      setCopyStatus(`Erreur copie : ${parsed.message}`);
      onNotify?.({
        tone: "error",
        title: "Échec de la copie Markdown",
        detail: parsed.message,
      });
    }
  };

  return (
    <div className="page-stack" data-testid="account-roadmap-section">
      {/* Barre de contrôles */}
      <section className="card card-wide" aria-labelledby="roadmap-heading">
        <div className="section-header-row">
          <div>
            <h2 id="roadmap-heading" className="card-title">
              Roadmap Compte Multi-Modes &amp; Seuils d'Arrêt Échos
            </h2>
            <p className="card-description">
              Ordonne vos prochains upgrades (Armes, Forte, Nœuds, Niveaux, Échos) sur le vrai DPS
              d'équipe, déduit votre stock de matériaux et indique précisément quand arrêter de
              farmer un Écho (« Suffisant ✓ »).
            </p>
          </div>
          <div className="roadmap-header-actions">
            <button
              type="button"
              className="btn btn-sm"
              data-testid="roadmap-copy-markdown-btn"
              onClick={() => void handleCopyMarkdown()}
              disabled={!report}
            >
              Copier la Roadmap (Markdown)
            </button>
            <button
              type="button"
              className="btn btn-primary"
              data-testid="roadmap-generate-btn"
              onClick={() => void runGenerate(activeRequest)}
              disabled={isLoading}
            >
              {isLoading ? "Génération..." : "Générer la Roadmap"}
            </button>
          </div>
        </div>

        {copyStatus && (
          <output className="hint-banner field-spaced" data-testid="roadmap-copy-status">
            {copyStatus}
          </output>
        )}

        <div className="recommender-controls-grid" data-testid="roadmap-controls">
          {/* Mode de Roadmap */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Mode de Roadmap</legend>
            <div className="recommender-toggle-row">
              {ROADMAP_MODES.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  className={`btn btn-sm ${mode === opt.value ? "btn-primary" : ""}`}
                  aria-pressed={mode === opt.value}
                  data-testid={`roadmap-mode-${opt.value}`}
                  onClick={() => setMode(opt.value)}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </fieldset>

          {/* Sélecteur de team si Focus 1 Team */}
          {mode === "focus_team" && (
            <div className="field recommender-select-field">
              <label htmlFor="roadmap-focus-team-select">Équipe ciblée (Focus 1 Team)</label>
              <select
                id="roadmap-focus-team-select"
                data-testid="roadmap-focus-team-select"
                value={selectedFocusTeamId}
                onChange={(e) => setSelectedFocusTeamId(e.target.value)}
              >
                <option value="">Meilleure team auto</option>
                {customFocusTeam && (
                  <option value={CUSTOM_FOCUS_TEAM_VALUE}>Focus : {customFocusTeam.name}</option>
                )}
                {loadedTeams.map((team) => (
                  <option key={team.id} value={team.id}>
                    {team.name}
                  </option>
                ))}
              </select>
            </div>
          )}

          {/* Style de rotation */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Style de rotation</legend>
            <div className="recommender-toggle-row">
              <button
                type="button"
                className={`btn btn-sm ${rotationStyle === "standard" ? "btn-primary" : ""}`}
                aria-pressed={rotationStyle === "standard"}
                data-testid="roadmap-rotation-standard"
                onClick={() => setRotationStyle("standard")}
              >
                Classique (Standard)
              </button>
              <button
                type="button"
                className={`btn btn-sm ${rotationStyle === "quickswap" ? "btn-primary" : ""}`}
                aria-pressed={rotationStyle === "quickswap"}
                data-testid="roadmap-rotation-quickswap"
                onClick={() => setRotationStyle("quickswap")}
              >
                Quickswap
              </button>
            </div>
          </fieldset>

          {/* Partage d'équipement */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Partage d'équipement</legend>
            <div className="recommender-toggle-row">
              <button
                type="button"
                className={`btn btn-sm ${
                  gearSharingPolicy === "toa_swap_between_teams" ? "btn-primary" : ""
                }`}
                aria-pressed={gearSharingPolicy === "toa_swap_between_teams"}
                data-testid="roadmap-policy-toa"
                onClick={() => setGearSharingPolicy("toa_swap_between_teams")}
              >
                ToA (Swap entre teams)
              </button>
              <button
                type="button"
                className={`btn btn-sm ${
                  gearSharingPolicy === "strict_no_share" ? "btn-primary" : ""
                }`}
                aria-pressed={gearSharingPolicy === "strict_no_share"}
                data-testid="roadmap-policy-strict"
                onClick={() => setGearSharingPolicy("strict_no_share")}
              >
                Strict (Zéro partage)
              </button>
            </div>
          </fieldset>

          {/* Profil d'arrêt Échos */}
          <fieldset className="recommender-control-group">
            <legend className="kv-label">Profil d'arrêt Échos (rendements décroissants)</legend>
            <div className="recommender-toggle-row">
              {STOPPING_PROFILES.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  className={`btn btn-sm ${stoppingProfile === opt.value ? "btn-primary" : ""}`}
                  aria-pressed={stoppingProfile === opt.value}
                  data-testid={`roadmap-stopping-${opt.value}`}
                  onClick={() => setStoppingProfile(opt.value)}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </fieldset>

          {/* Stratégie d'upgrade Échos (cutoff +5..+25) */}
          <div className="field recommender-select-field">
            <label htmlFor="roadmap-echo-upgrade-policy-select">Stratégie d'upgrade Échos</label>
            <select
              id="roadmap-echo-upgrade-policy-select"
              data-testid="roadmap-echo-upgrade-policy-select"
              value={echoUpgradePolicy}
              onChange={(e) => setEchoUpgradePolicy(e.target.value as EchoUpgradePolicy)}
            >
              {ECHO_UPGRADE_POLICIES.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        </div>

        {report && report.warnings.length > 0 && (
          <output className="recommender-warnings-box" data-testid="roadmap-warnings">
            {report.warnings.map((warning) => (
              <div key={warning} className="recommender-warning-line">
                ⚠ {warning}
              </div>
            ))}
          </output>
        )}

        {error && (
          <div className="error-banner field-spaced" role="alert" data-testid="roadmap-error">
            <span className="error-code">{error.code}</span>
            <span>{error.message}</span>
          </div>
        )}
      </section>

      {/* État vide si aucun build */}
      {!report && !isLoading && !error && (
        <section className="card card-wide">
          <div className="empty-state-card" data-testid="roadmap-empty-state">
            <h3 className="empty-state-title">Aucun build sauvegardé pour générer la roadmap</h3>
            <p className="empty-state-subtitle">
              Enregistrez vos personnages dans « Persos &amp; Équipes » (ou cliquez sur « Générer la
              Roadmap ») pour obtenir votre plan d'investissement multi-teams et vos critères
              d'arrêt Échos.
            </p>
          </div>
        </section>
      )}

      {report && (
        <>
          {/* Vue 1 — Maturité des Teams */}
          <section
            className="card card-wide"
            aria-labelledby="roadmap-teams-heading"
            data-testid="roadmap-teams-section"
          >
            <div className="section-header-row">
              <div>
                <h3 id="roadmap-teams-heading" className="card-title">
                  Maturité des Équipes ({report.teams.length})
                </h3>
                <p className="card-description">
                  Progression de chaque équipe vers le seuil de clear confortable (
                  {formatNumber(report.target_ready_dps, 0)} DPS).
                </p>
              </div>
              <span className="badge-sonata" data-testid="roadmap-target-dps-badge">
                Seuil prête : {formatNumber(report.target_ready_dps, 0)} DPS
              </span>
            </div>

            {report.teams.length === 0 ? (
              <p className="empty-state">
                Aucune équipe retenue pour ce mode. Vérifiez votre roster ou vos équipes
                sauvegardées.
              </p>
            ) : (
              <div className="roadmap-teams-grid" data-testid="roadmap-teams-grid">
                {report.teams.map((team) => {
                  const clampedPct = Math.min(100, Math.max(0, team.readiness_pct));
                  return (
                    <article
                      key={team.team_key}
                      className={`roadmap-team-card ${
                        team.is_ready ? "roadmap-team-card--ready" : "roadmap-team-card--building"
                      }`}
                      data-testid={`roadmap-team-card-${team.team_key}`}
                    >
                      <div className="roadmap-team-card-header">
                        <h4 className="echo-card-title">{team.team_name}</h4>
                        <span
                          className={`roadmap-status-badge ${
                            team.is_ready
                              ? "roadmap-status-badge--ready"
                              : "roadmap-status-badge--building"
                          }`}
                          data-testid={`roadmap-team-status-${team.team_key}`}
                        >
                          {team.is_ready ? "Prête ✓" : "À monter"}
                        </span>
                      </div>

                      <div className="roadmap-progress-header">
                        <span className="text-muted">
                          Actuel <strong>{formatNumber(team.current_dps, 0)} DPS</strong> /{" "}
                          {formatNumber(team.target_ready_dps, 0)} DPS
                        </span>
                        <strong className="roadmap-progress-pct">
                          {team.readiness_pct.toFixed(0)}%
                        </strong>
                      </div>

                      <div className="roadmap-progress-track" aria-hidden="true">
                        <div
                          className={`roadmap-progress-fill ${
                            team.is_ready
                              ? "roadmap-progress-fill--ready"
                              : "roadmap-progress-fill--building"
                          }`}
                          style={{ width: `${clampedPct}%` }}
                        />
                      </div>

                      <div className="roadmap-team-meta">
                        <span className="badge-cost">
                          Potentiel : {formatNumber(team.potential_dps, 0)} DPS
                        </span>
                        <span
                          className="badge-sonata"
                          data-testid={`roadmap-team-echo-count-${team.team_key}`}
                        >
                          Échos suffisants : {team.sufficient_echo_slots} / {team.total_echo_slots}
                        </span>
                      </div>

                      <p
                        className="roadmap-team-focus"
                        data-testid={`roadmap-team-focus-${team.team_key}`}
                      >
                        {team.recommended_next_focus}
                      </p>
                    </article>
                  );
                })}
              </div>
            )}
          </section>

          {/* Vue 2 — Liste de courses nette + Plan d'action ordonné */}
          <section
            className="card card-wide"
            aria-labelledby="roadmap-actions-heading"
            data-testid="roadmap-actions-section"
          >
            <div className="section-header-row">
              <div>
                <h3 id="roadmap-actions-heading" className="card-title">
                  Plan d'Action Ordonné &amp; Liste de Courses Nette
                </h3>
                <p className="card-description">
                  Coûts nets après déduction de votre inventaire ressources, ordonnés par impact DPS
                  d'équipe et priorité de mode.
                </p>
              </div>
              <span className="badge-sonata" data-testid="roadmap-inventory-mode-badge">
                Stock déduit :{" "}
                {report.resource_inventory_mode === "detailed" ? "Mode Détaillé" : "Mode Rapide"}
              </span>
            </div>

            {/* Encart Liste de courses nette */}
            <div className="roadmap-shopping-panel" data-testid="roadmap-shopping-list">
              <div className="roadmap-shopping-header">
                <h4 className="subsection-title">Liste de courses nette (manquant à farmer)</h4>
                <div className="roadmap-shopping-totals">
                  <span
                    className="waveplate-metric-pill waveplate-metric-pill--roi"
                    data-testid="roadmap-total-net-wp"
                  >
                    Total net : <strong>{formatNumber(report.total_net_waveplates, 0)} WP</strong>
                    {savedWaveplates > 0 && (
                      <span className="roadmap-gross-inline">
                        {" "}
                        (brut {formatNumber(report.total_gross_waveplates, 0)} WP · -
                        {formatNumber(savedWaveplates, 0)} WP stock)
                      </span>
                    )}
                  </span>
                  <span className="waveplate-metric-pill" data-testid="roadmap-total-days">
                    Durée estimée : <strong>~{report.total_estimated_days.toFixed(1)} jours</strong>
                  </span>
                </div>
              </div>

              <div className="roadmap-materials-grid">
                <div className="roadmap-material-box">
                  <span className="kv-label">Shell Credits</span>
                  <strong>{formatNumber(report.shopping_list.shell_credits, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">EXP Perso</span>
                  <strong>{formatNumber(report.shopping_list.resonator_exp, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">EXP Arme</span>
                  <strong>{formatNumber(report.shopping_list.weapon_exp, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">EXP Écho</span>
                  <strong>{formatNumber(report.shopping_list.echo_exp, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">
                    Forgery (Or)
                    {report.shopping_list.forgery_weapon_type
                      ? ` · ${report.shopping_list.forgery_weapon_type}`
                      : ""}
                  </span>
                  <strong>{formatNumber(report.shopping_list.forgery_gold, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">Boss Hebdo</span>
                  <strong>{formatNumber(report.shopping_list.weekly_boss_mats, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">Premium Tuners</span>
                  <strong>{formatNumber(report.shopping_list.premium_tuners, 0)}</strong>
                </div>
                <div className="roadmap-material-box">
                  <span className="kv-label">Runs Tacet Field</span>
                  <strong>{formatNumber(report.shopping_list.tacet_field_runs, 0)}</strong>
                </div>
              </div>
            </div>

            {/* Liste ordonnée #1..#N */}
            {report.actions.length === 0 ? (
              <p className="empty-state field-spaced" data-testid="roadmap-actions-empty">
                Aucune action prioritaire restante : vos équipes cibles respectent déjà vos seuils
                d'investissement !
              </p>
            ) : (
              <div className="waveplate-rec-list field-spaced" data-testid="roadmap-actions-list">
                {report.actions.map((action) => {
                  const missingPills = buildMissingMaterialsPills(action.materials_missing);
                  const hasStockDeduction = action.gross_waveplates > action.net_waveplates;
                  return (
                    <article
                      key={`${action.rank}-${action.team_key}-${action.resonator_id}-${action.kind}-${action.title}`}
                      className={`waveplate-rec-card ${
                        action.rank === 1 ? "waveplate-rec-card--top" : ""
                      }`}
                      data-testid={`roadmap-action-${action.rank}`}
                    >
                      <div className="waveplate-rec-header">
                        <div className="waveplate-rec-title-group">
                          <span className="recommender-rank-badge">#{action.rank}</span>
                          <span
                            className={`roadmap-kind-badge ${ACTION_KIND_TONE_CLASSES[action.kind]}`}
                          >
                            {ACTION_KIND_LABELS[action.kind]}
                          </span>
                          <span className="badge-cost">{action.resonator_name}</span>
                          <span className="badge-sonata">{action.team_name}</span>
                          <strong className="waveplate-rec-title">{action.title}</strong>
                          <span className="waveplate-rec-transition">
                            {action.current_state} → {action.target_state}
                          </span>
                        </div>

                        <div className="waveplate-rec-metrics">
                          <span className="waveplate-metric-pill waveplate-metric-pill--gain">
                            <strong>{formatSignedPct(action.team_dps_gain_pct)}</strong> DPS équipe
                            (+{formatNumber(action.team_dps_gain, 0)} DPS)
                          </span>
                          <span className="waveplate-metric-pill">
                            Coût : <strong>{formatNumber(action.net_waveplates, 0)} WP net</strong>
                            {hasStockDeduction && (
                              <span className="roadmap-gross-inline">
                                {" "}
                                (brut {formatNumber(action.gross_waveplates, 0)} WP)
                              </span>
                            )}{" "}
                            · ~{action.estimated_days.toFixed(1)} j
                          </span>
                          <span className="waveplate-metric-pill waveplate-metric-pill--roi">
                            ROI :{" "}
                            <strong>{formatSignedPct(action.roi_pct_per_100_wp)} / 100 WP</strong>
                          </span>
                        </div>
                      </div>

                      <p className="waveplate-rec-rationale">{action.detail}</p>

                      {missingPills.length > 0 && (
                        <div className="roadmap-action-materials">
                          {missingPills.map((pill) => (
                            <span key={pill} className="roadmap-material-pill">
                              {pill}
                            </span>
                          ))}
                        </div>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
          </section>

          {/* Vue 3 — Plan de Farm & d'Upgrade d'Échos */}
          {report.echo_farming_plan && (
            <section
              className="card card-wide"
              aria-labelledby="echo-farming-plan-heading"
              data-testid="echo-farming-plan-section"
            >
              <div className="section-header-row">
                <div>
                  <h3 id="echo-farming-plan-heading" className="card-title">
                    Plan de Farm &amp; d'Upgrade d'Échos
                  </h3>
                  <p className="card-description">
                    Compare les 5 stratégies de cutoff (+5 à +25) sur vos slots non-suffisants et
                    regroupe vos routines de farm par source (0 WP d'abord).
                  </p>
                </div>
                <div className="echo-farm-header-badges">
                  <span className="badge-sonata" data-testid="echo-farm-active-policy-badge">
                    Stratégie :{" "}
                    {formatEchoUpgradePolicyLabel(report.echo_farming_plan.selected_policy)}
                  </span>
                  {echoUpgradePolicy !== "auto" && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      data-testid="echo-strategy-reset-auto-btn"
                      onClick={() => setEchoUpgradePolicy("auto")}
                    >
                      Revenir en Auto
                    </button>
                  )}
                </div>
              </div>

              {/* KPI strip Budget vs Stock */}
              <div className="echo-farm-kpi-grid" data-testid="echo-farm-kpi-strip">
                <div className="roadmap-material-box" data-testid="echo-farm-kpi-slots">
                  <span className="kv-label">Slots à farmer</span>
                  <strong>{report.echo_farming_plan.total_slots_to_farm}</strong>
                  <span className="echo-farm-kpi-sub">
                    ~{report.echo_farming_plan.total_expected_plus0_echoes.toFixed(1)} Échos +0
                    moyens
                  </span>
                </div>
                <div className="roadmap-material-box" data-testid="echo-farm-kpi-exp">
                  <span className="kv-label">Echo EXP net</span>
                  <strong>
                    {formatNumber(report.echo_farming_plan.total_expected_net_echo_exp, 0)} EXP
                  </strong>
                  <span className="echo-farm-kpi-sub">
                    {report.echo_farming_plan.stock_echo_exp_coverage_pct.toFixed(0)}% couvert par
                    stock ({formatNumber(report.echo_farming_plan.stock_echo_exp_available, 0)} EXP)
                  </span>
                </div>
                <div className="roadmap-material-box" data-testid="echo-farm-kpi-tuners">
                  <span className="kv-label">Tuners nets</span>
                  <strong>
                    {formatNumber(report.echo_farming_plan.total_expected_net_tuners, 0)} Tuners
                  </strong>
                  <span className="echo-farm-kpi-sub">
                    {report.echo_farming_plan.stock_tuners_coverage_pct.toFixed(0)}% couvert par
                    stock ({formatNumber(report.echo_farming_plan.stock_tuners_available, 0)})
                  </span>
                </div>
                <div className="roadmap-material-box" data-testid="echo-farm-kpi-wp-time">
                  <span className="kv-label">Waveplates &amp; Temps</span>
                  <strong>
                    {formatNumber(report.echo_farming_plan.total_expected_waveplates, 0)} WP
                  </strong>
                  <span className="echo-farm-kpi-sub">
                    {formatFarmMinutes(report.echo_farming_plan.total_expected_farm_minutes)} estimé
                  </span>
                </div>
              </div>

              {/* Tableau comparatif des 5 stratégies (+5 .. +25) */}
              {report.echo_farming_plan.strategy_overview.length > 0 && (
                <div className="echo-farm-subsection">
                  <h4 className="subsection-title">
                    Comparateur des 5 stratégies d'upgrade (+5 à +25)
                  </h4>
                  <div className="echo-table-wrap">
                    <table
                      className="echo-table echo-strategy-table"
                      data-testid="echo-strategy-comparison-table"
                    >
                      <thead>
                        <tr>
                          <th>Stratégie</th>
                          <th>Règle d'arrêt</th>
                          <th>Échos +0</th>
                          <th>Tubes EXP (nets)</th>
                          <th>Tuners (nets)</th>
                          <th>WP / Temps</th>
                          <th>Action</th>
                        </tr>
                      </thead>
                      <tbody>
                        {report.echo_farming_plan.strategy_overview.map((row) => {
                          const isSelected =
                            report.echo_farming_plan?.selected_policy === row.policy;
                          return (
                            <tr
                              key={row.policy}
                              className={`echo-row ${
                                isSelected
                                  ? "echo-strategy-row--active"
                                  : row.is_recommended
                                    ? "echo-strategy-row--recommended"
                                    : ""
                              }`}
                              data-testid={`echo-strategy-row-${row.policy}`}
                            >
                              <td>
                                <div className="echo-strategy-name-cell">
                                  <strong>{row.label_fr}</strong>
                                  <span className="badge-cost">{row.cutoff_label}</span>
                                  {row.is_recommended && (
                                    <span
                                      className="echo-strategy-badge echo-strategy-badge--recommended"
                                      data-testid={`echo-strategy-recommended-${row.policy}`}
                                    >
                                      Recommandé
                                    </span>
                                  )}
                                  {isSelected && (
                                    <span
                                      className="echo-strategy-badge echo-strategy-badge--active"
                                      data-testid={`echo-strategy-active-${row.policy}`}
                                    >
                                      Actif
                                    </span>
                                  )}
                                </div>
                              </td>
                              <td className="echo-strategy-rule-cell">{row.rule_fr}</td>
                              <td className="roadmap-num-cell">
                                <strong>{row.expected_echoes_needed.toFixed(1)}</strong>
                              </td>
                              <td className="roadmap-num-cell">
                                <strong>{formatNumber(row.expected_net_premium_tubes, 0)}</strong>
                                <div className="text-muted roadmap-diag-sub">
                                  {formatNumber(row.expected_net_echo_exp, 0)} EXP
                                </div>
                              </td>
                              <td className="roadmap-num-cell">
                                <strong>{formatNumber(row.expected_net_tuners, 0)}</strong>
                              </td>
                              <td className="roadmap-num-cell">
                                <div>
                                  <strong>{formatNumber(row.expected_waveplates, 0)} WP</strong>
                                </div>
                                <div className="text-muted roadmap-diag-sub">
                                  {formatFarmMinutes(row.expected_farm_minutes)}
                                </div>
                              </td>
                              <td className="roadmap-num-cell">
                                <button
                                  type="button"
                                  className={`btn btn-sm ${isSelected ? "btn-primary" : ""}`}
                                  aria-pressed={isSelected}
                                  data-testid={`echo-strategy-select-${row.policy}`}
                                  onClick={() => setEchoUpgradePolicy(row.policy)}
                                >
                                  {isSelected ? "Actif ✓" : "Choisir"}
                                </button>
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}

              {/* Routines de farm groupées par source */}
              <div className="echo-farm-subsection" data-testid="echo-farm-routine-groups">
                <h4 className="subsection-title">Routines de farm groupées par source</h4>
                {report.echo_farming_plan.total_slots_to_farm === 0 ? (
                  <div className="echo-farm-empty-state" data-testid="echo-farm-plan-empty">
                    Tous vos slots d'Échos sont déjà « Suffisant ✓ » selon votre seuil d'arrêt !
                  </div>
                ) : (
                  <div className="echo-farm-groups-list">
                    {report.echo_farming_plan.routine_groups.map((group) => {
                      const isZeroWp = group.total_expected_waveplates === 0;
                      const groupSource = resolveRoutineGroupFarmSource(
                        group.group_key,
                        group.slots[0]?.farm_source,
                      );
                      return (
                        <article
                          key={group.group_key}
                          className="echo-farm-group-card"
                          data-testid={`echo-farm-group-${group.group_key}`}
                        >
                          <div className="echo-farm-group-header">
                            <div className="echo-farm-group-title-row">
                              <FarmSourceIcon source={groupSource} size={17} />
                              <h5 className="echo-farm-group-title">{group.title_fr}</h5>
                              <span
                                className={`echo-farm-wp-badge ${
                                  isZeroWp ? "echo-farm-wp-badge--free" : "echo-farm-wp-badge--paid"
                                }`}
                              >
                                {group.waveplates_label}
                              </span>
                            </div>
                            <span className="echo-farm-group-totals">
                              ~{group.total_expected_plus0_echoes.toFixed(1)} +0 ·{" "}
                              {formatNumber(group.total_expected_waveplates, 0)} WP ·{" "}
                              {formatFarmMinutes(group.total_expected_farm_minutes)}
                            </span>
                          </div>
                          <p className="echo-farm-group-subtitle">{group.subtitle_fr}</p>

                          <div className="echo-farm-slot-list">
                            {group.slots.map((slot) => (
                              <div
                                key={`${group.group_key}-${slot.resonator_id}-${slot.team_index}-${slot.slot_index}`}
                                className="echo-farm-slot-row"
                                data-testid={`echo-farm-slot-${slot.resonator_id}-${slot.slot_index}`}
                              >
                                <div className="echo-farm-slot-top">
                                  <div className="echo-farm-slot-identity">
                                    <FarmSourceIcon source={slot.farm_source} size={14} />
                                    <strong>{slot.resonator_name}</strong>
                                    <span className="badge-sonata">
                                      T{slot.team_index} · #{slot.slot_index}
                                    </span>
                                    <EchoCostBadge cost={slot.cost} />
                                    <span className="echo-farm-slot-set">
                                      {slot.sonata_set} ·{" "}
                                      <strong>{formatMainStatKind(slot.target_main_stat)}</strong>
                                    </span>
                                  </div>
                                  <div className="echo-farm-slot-badges">
                                    <span
                                      className={`echo-difficulty-badge echo-difficulty-badge--${slot.farm_difficulty}`}
                                      data-testid={`echo-farm-difficulty-${slot.resonator_id}-${slot.slot_index}`}
                                    >
                                      {FARM_DIFFICULTY_LABELS[slot.farm_difficulty]}
                                    </span>
                                    <span
                                      className="echo-cutoff-badge"
                                      title={`Objectif : ${UPGRADE_GOAL_LABELS[slot.upgrade_goal]}`}
                                      data-testid={`echo-farm-cutoff-${slot.resonator_id}-${slot.slot_index}`}
                                    >
                                      Cutoff {POLICY_CUTOFF_LABELS[slot.recommended_policy]}
                                    </span>
                                    {slot.owned_plus0_count > 0 && (
                                      <span className="badge-echo-quantity">
                                        Stock +0 ×{slot.owned_plus0_count}
                                      </span>
                                    )}
                                  </div>
                                </div>

                                <p className="echo-farm-slot-rule">{slot.tuning_rule_fr}</p>

                                <div className="echo-farm-slot-metrics">
                                  <span>
                                    <strong>~{slot.expected_echoes_needed.toFixed(1)}</strong> +0
                                  </span>
                                  <span>
                                    <strong>{formatNumber(slot.expected_net_echo_exp, 0)}</strong>{" "}
                                    EXP
                                  </span>
                                  <span>
                                    <strong>{formatNumber(slot.expected_net_tuners, 0)}</strong>{" "}
                                    Tuners
                                  </span>
                                  {slot.expected_waveplates > 0 && (
                                    <span>
                                      <strong>{formatNumber(slot.expected_waveplates, 0)}</strong>{" "}
                                      WP
                                    </span>
                                  )}
                                  <span>{formatFarmMinutes(slot.expected_farm_minutes)}</span>
                                </div>
                              </div>
                            ))}
                          </div>
                        </article>
                      );
                    })}
                  </div>
                )}
              </div>
            </section>
          )}

          {/* Vue 4 — Diagnostic Échos & Critères d'Arrêt */}
          <section
            className="card card-wide"
            aria-labelledby="roadmap-echo-diag-heading"
            data-testid="roadmap-echo-diagnostics-section"
          >
            <div className="section-header-row">
              <div>
                <h3 id="roadmap-echo-diag-heading" className="card-title">
                  Diagnostic Échos &amp; Critères d'Arrêt (« Suffisant ✓ »)
                </h3>
                <p className="card-description">
                  Évalue chaque slot d'Écho selon son gain marginal DPS/Waveplate pour savoir quand
                  arrêter de farmer, quand tuner vos +0 en stock ou quand re-farmer en priorité.
                </p>
              </div>
              <span className="badge-cost" data-testid="roadmap-stopping-threshold-badge">
                Seuil d'arrêt : &lt; {report.stopping_threshold_pct_per_1000_wp.toFixed(2)}% DPS /
                1000 WP
              </span>
            </div>

            {/* Filtres rapides par verdict */}
            <fieldset
              className="roadmap-verdict-filters"
              aria-label="Filtrer les diagnostics Échos par verdict"
              data-testid="roadmap-verdict-filters"
            >
              <button
                type="button"
                className={`btn btn-sm ${verdictFilter === "all" ? "btn-primary" : ""}`}
                aria-pressed={verdictFilter === "all"}
                data-testid="roadmap-filter-all"
                onClick={() => setVerdictFilter("all")}
              >
                Tous ({report.echo_diagnostics.length})
              </button>
              <button
                type="button"
                className={`btn btn-sm ${verdictFilter === "sufficient_stop" ? "btn-primary" : ""}`}
                aria-pressed={verdictFilter === "sufficient_stop"}
                data-testid="roadmap-filter-sufficient_stop"
                onClick={() => setVerdictFilter("sufficient_stop")}
              >
                Suffisant ✓ (Stop) ({report.stopped_echo_count})
              </button>
              <button
                type="button"
                className={`btn btn-sm ${
                  verdictFilter === "tune_owned_stock" ? "btn-primary" : ""
                }`}
                aria-pressed={verdictFilter === "tune_owned_stock"}
                data-testid="roadmap-filter-tune_owned_stock"
                onClick={() => setVerdictFilter("tune_owned_stock")}
              >
                Tuner +0 en stock ({report.tune_stock_echo_count})
              </button>
              <button
                type="button"
                className={`btn btn-sm ${verdictFilter === "refarm_priority" ? "btn-primary" : ""}`}
                aria-pressed={verdictFilter === "refarm_priority"}
                data-testid="roadmap-filter-refarm_priority"
                onClick={() => setVerdictFilter("refarm_priority")}
              >
                À re-farmer ({report.refarm_echo_count})
              </button>
            </fieldset>

            {filteredDiagnostics.length === 0 ? (
              <p className="empty-state field-spaced" data-testid="roadmap-echo-diag-empty">
                Aucun slot d'Écho ne correspond à ce filtre.
              </p>
            ) : (
              <div className="echo-table-wrap">
                <table className="echo-table" data-testid="roadmap-echo-diagnostics-table">
                  <thead>
                    <tr>
                      <th>Perso &amp; Slot</th>
                      <th>Écho / Sonata</th>
                      <th>RV%</th>
                      <th>Gain marginal</th>
                      <th>Stock +0</th>
                      <th>Verdict &amp; Conseil</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredDiagnostics.map((diag) => (
                      <tr
                        key={`${diag.team_key}-${diag.resonator_id}-${diag.slot_index}`}
                        className="echo-row"
                        data-testid={`roadmap-echo-row-${diag.resonator_id}-${diag.slot_index}`}
                      >
                        <td>
                          <div className="roadmap-diag-owner">
                            <strong>{diag.resonator_name}</strong>
                            <span className="badge-cost">Slot #{diag.slot_index + 1}</span>
                            {diag.role && <span className="badge-sonata">{diag.role}</span>}
                          </div>
                          <div className="text-muted roadmap-diag-sub">{diag.team_name}</div>
                        </td>
                        <td>
                          <div className="roadmap-diag-echo">
                            <strong>{diag.echo_name}</strong>
                            <EchoCostBadge cost={diag.cost} />
                          </div>
                          <div className="text-muted roadmap-diag-sub">{diag.sonata_set}</div>
                        </td>
                        <td className="roadmap-num-cell">
                          <strong>{diag.roll_value_pct.toFixed(1)}%</strong>
                        </td>
                        <td className="roadmap-num-cell">
                          <span>
                            {formatSignedPct(diag.marginal_team_dps_gain_pct_per_1000_wp)} / 1000 WP
                          </span>
                        </td>
                        <td className="roadmap-num-cell">
                          {diag.matching_plus0_stock_count > 0 ? (
                            <div className="roadmap-stock-cell">
                              <span className="badge-echo-quantity">
                                ×{diag.matching_plus0_stock_count}
                              </span>
                              {diag.stock_upgrade_probability_pct !== null && (
                                <span className="text-muted roadmap-diag-sub">
                                  {diag.stock_upgrade_probability_pct.toFixed(0)}% proba
                                </span>
                              )}
                            </div>
                          ) : (
                            <span className="text-muted">—</span>
                          )}
                        </td>
                        <td className="roadmap-verdict-cell">
                          <div>{renderVerdictBadge(diag)}</div>
                          <p className="roadmap-diag-reason">{diag.reason}</p>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </>
      )}
    </div>
  );
}
