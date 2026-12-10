import { useMemo, useState } from "react";
import {
  type Echo,
  type EchoLoadoutPassiveBreakdown,
  type IpcError,
  type OptimizeTeamEchoesRequest,
  type OptimizerConstraints,
  type ResonatorDefinition,
  type SavedResonatorBuild,
  type SonataSetDefinition,
  type TeamEchoAllocateMemberRequest,
  type TeamEchoAllocationResult,
  type TeamEquipAssignment,
  type WeaponDefinition,
  parseIpcError,
} from "../../shared/ipc";
import {
  filterWeaponsForResonator,
  formatEchoCost,
  formatMainStatKind,
  formatNumber,
  formatPercentFromDecimal,
  indexEchoesById,
  isOnePieceSonataSet,
} from "../../shared/wuwaHelpers";

const TEAM_PRIORITY_ORDERS: ReadonlyArray<{
  key: string;
  indices: readonly [number, number, number];
  shortLabel: string;
}> = [
  { key: "0,1,2", indices: [0, 1, 2], shortLabel: "Slot 1 → Slot 2 → Slot 3" },
  { key: "1,0,2", indices: [1, 0, 2], shortLabel: "Slot 2 → Slot 1 → Slot 3" },
  { key: "0,2,1", indices: [0, 2, 1], shortLabel: "Slot 1 → Slot 3 → Slot 2" },
  { key: "2,0,1", indices: [2, 0, 1], shortLabel: "Slot 3 → Slot 1 → Slot 2" },
  { key: "1,2,0", indices: [1, 2, 0], shortLabel: "Slot 2 → Slot 3 → Slot 1" },
  { key: "2,1,0", indices: [2, 1, 0], shortLabel: "Slot 3 → Slot 2 → Slot 1" },
];

export function renderMemberActivePassives(
  passives: EchoLoadoutPassiveBreakdown | null | undefined,
  resonatorId: string,
) {
  if (!passives) {
    return null;
  }
  const hasSonata = passives.sonata_bonuses.length > 0;
  const hasMainSlot = passives.main_slot_passive !== null;
  if (!hasSonata && !hasMainSlot) {
    return null;
  }

  return (
    <div className="passive-badges-box" data-testid={`member-active-passives-${resonatorId}`}>
      <div className="passive-badges-title">Bonus Sonata &amp; Écho Principal actifs</div>
      <div className="passive-badges-list">
        {passives.sonata_bonuses.map((bonus) => {
          const isUnmetThreshold = bonus.description.toLowerCase().includes("non atteint");
          return (
            <span
              key={`${bonus.set_name}-${bonus.tier_activated}`}
              className={`passive-pill ${isUnmetThreshold ? "passive-pill--warn" : "passive-pill--sonata"}`}
              title={bonus.description}
            >
              <strong>
                {bonus.tier_activated}p {bonus.set_name}
              </strong>
              <span>{bonus.description}</span>
            </span>
          );
        })}
        {passives.main_slot_passive && (
          <span
            className="passive-pill passive-pill--main-slot"
            title={passives.main_slot_passive.description}
          >
            <strong>Slot 1 : {passives.main_slot_passive.echo_name}</strong>
            <span>{passives.main_slot_passive.description}</span>
          </span>
        )}
      </div>
    </div>
  );
}

export interface TeamEchoAllocatorSectionProps {
  slotIds: readonly [string, string, string];
  applyLoadoutPassives: boolean;
  weapons: ReadonlyArray<WeaponDefinition>;
  sonataSets: ReadonlyArray<SonataSetDefinition>;
  echoes: ReadonlyArray<Echo>;
  resonatorById: Map<string, ResonatorDefinition>;
  weaponById: Map<string, WeaponDefinition>;
  buildByResonatorId: Map<string, SavedResonatorBuild>;
  onOptimizeTeamEchoes: (request: OptimizeTeamEchoesRequest) => Promise<TeamEchoAllocationResult>;
  onEquipTeamEchoLoadouts: (assignments: TeamEquipAssignment[]) => Promise<number>;
  onRefreshEchoes: () => Promise<void>;
}

export function TeamEchoAllocatorSection({
  slotIds,
  applyLoadoutPassives,
  weapons,
  sonataSets,
  echoes,
  resonatorById,
  weaponById,
  buildByResonatorId,
  onOptimizeTeamEchoes,
  onEquipTeamEchoLoadouts,
  onRefreshEchoes,
}: TeamEchoAllocatorSectionProps) {
  const [enforceMetaSonatas, setEnforceMetaSonatas] = useState<boolean>(false);
  const [ignoreTeamLocks, setIgnoreTeamLocks] = useState<boolean>(true);
  const [priorityOrderKey, setPriorityOrderKey] = useState<string>("0,1,2");
  const [isAllocatingTeam, setIsAllocatingTeam] = useState<boolean>(false);
  const [teamAllocationResult, setTeamAllocationResult] = useState<TeamEchoAllocationResult | null>(
    null,
  );
  const [teamAllocationWeapons, setTeamAllocationWeapons] = useState<Record<string, string>>({});
  const [teamAllocationError, setTeamAllocationError] = useState<IpcError | null>(null);
  const [isEquippingTeam, setIsEquippingTeam] = useState<boolean>(false);
  const [teamEquipStatus, setTeamEquipStatus] = useState<string | null>(null);
  const [teamEquipError, setTeamEquipError] = useState<IpcError | null>(null);

  const sonataById = useMemo(() => new Map(sonataSets.map((set) => [set.id, set])), [sonataSets]);
  const echoById = useMemo(() => indexEchoesById(echoes), [echoes]);

  const resolveWeaponIdAndRank = (
    resonatorId: string,
  ): { weaponId: string; weaponRank: number; label: string } | null => {
    const savedBuild = buildByResonatorId.get(resonatorId);
    if (savedBuild?.weapon_id) {
      const matchedWeapon = weaponById.get(savedBuild.weapon_id);
      if (matchedWeapon) {
        const rank = Math.min(5, Math.max(1, savedBuild.weapon_rank || 1));
        return {
          weaponId: matchedWeapon.id,
          weaponRank: rank,
          label: `${matchedWeapon.name} R${rank}`,
        };
      }
    }
    const compatibleWeapons = filterWeaponsForResonator(weapons, resonatorById.get(resonatorId));
    const fallbackWeapon = compatibleWeapons[0];
    if (fallbackWeapon) {
      return {
        weaponId: fallbackWeapon.id,
        weaponRank: 1,
        label: `${fallbackWeapon.name} R1`,
      };
    }
    return null;
  };

  const buildMetaConstraintsForMember = (
    res: ResonatorDefinition,
    applyMetaSets: boolean,
  ): OptimizerConstraints => {
    const base: OptimizerConstraints = {
      max_cost: 12,
      max_slots: 5,
      required_sonata: null,
      min_energy_regen_bonus: 0,
      resonator_id: res.id,
      top_n: 1,
    };

    if (!applyMetaSets) {
      return base;
    }

    const primarySonata = res.recommended_sonata_id
      ? sonataById.get(res.recommended_sonata_id)
      : undefined;
    const pieces =
      res.recommended_sonata_pieces === 1 || isOnePieceSonataSet(primarySonata)
        ? 1
        : res.recommended_sonata_pieces === 3
          ? 3
          : res.recommended_sonata_pieces === 2
            ? 2
            : 5;
    const secondarySonata =
      primarySonata &&
      (pieces === 1 || pieces === 2 || pieces === 3) &&
      res.recommended_secondary_sonata_id
        ? sonataById.get(res.recommended_secondary_sonata_id)
        : undefined;
    const tertiarySonata =
      primarySonata && pieces === 1 && res.recommended_tertiary_sonata_id
        ? sonataById.get(res.recommended_tertiary_sonata_id)
        : undefined;

    const erBonus = Math.max(0, Math.round((res.recommended_er_pct ?? 100) - 100)) / 100;

    return {
      ...base,
      required_sonata: primarySonata ? [primarySonata.name, pieces] : null,
      ...(secondarySonata &&
      primarySonata &&
      secondarySonata.name.trim().toLowerCase() !== primarySonata.name.trim().toLowerCase()
        ? {
            secondary_sonata_set: secondarySonata.name,
            secondary_sonata_pieces: 2,
          }
        : {}),
      ...(tertiarySonata &&
      primarySonata &&
      tertiarySonata.name.trim().toLowerCase() !== primarySonata.name.trim().toLowerCase() &&
      tertiarySonata.name.trim().toLowerCase() !== secondarySonata?.name.trim().toLowerCase()
        ? {
            tertiary_sonata_set: tertiarySonata.name,
            tertiary_sonata_pieces: 2,
          }
        : {}),
      min_energy_regen_bonus: erBonus,
    };
  };

  const handleOptimizeTeamEchoes = async () => {
    setTeamAllocationError(null);
    setTeamEquipError(null);
    setTeamEquipStatus(null);

    const orderEntry =
      TEAM_PRIORITY_ORDERS.find((item) => item.key === priorityOrderKey) ?? TEAM_PRIORITY_ORDERS[0];

    const orderedMembers: ResonatorDefinition[] = [];
    const seenIds = new Set<string>();
    for (const slotIndex of orderEntry.indices) {
      const id = slotIds[slotIndex];
      if (!id) {
        continue;
      }
      if (seenIds.has(id)) {
        setTeamAllocationError({
          code: "INVALID_INPUT",
          message:
            "Impossible d'optimiser : un même Résonateur est présent dans plusieurs slots d'équipe.",
        });
        return;
      }
      const resDef = resonatorById.get(id);
      if (resDef) {
        seenIds.add(id);
        orderedMembers.push(resDef);
      }
    }

    if (orderedMembers.length === 0) {
      setTeamAllocationError({
        code: "INVALID_INPUT",
        message: "Sélectionnez au moins un Résonateur dans l'équipe avant d'optimiser les Échos.",
      });
      return;
    }

    const memberRequests: TeamEchoAllocateMemberRequest[] = [];
    const weaponLabels: Record<string, string> = {};

    for (const res of orderedMembers) {
      const resolvedWeapon = resolveWeaponIdAndRank(res.id);
      if (!resolvedWeapon) {
        setTeamAllocationError({
          code: "INVALID_INPUT",
          message: "Aucune arme disponible dans le catalogue pour optimiser les Échos de l'équipe.",
        });
        return;
      }
      weaponLabels[res.id] = resolvedWeapon.label;
      memberRequests.push({
        resonator_id: res.id,
        weapon_id: resolvedWeapon.weaponId,
        weapon_rank: resolvedWeapon.weaponRank,
        constraints: buildMetaConstraintsForMember(res, enforceMetaSonatas),
      });
    }

    setIsAllocatingTeam(true);
    try {
      const result = await onOptimizeTeamEchoes({
        members: memberRequests,
        apply_loadout_passives: applyLoadoutPassives,
        ignore_existing_team_locks: ignoreTeamLocks,
      });
      setTeamAllocationResult(result);
      setTeamAllocationWeapons(weaponLabels);
    } catch (err) {
      setTeamAllocationResult(null);
      setTeamAllocationError(parseIpcError(err));
    } finally {
      setIsAllocatingTeam(false);
    }
  };

  const handleEquipTeamEchoLoadouts = async () => {
    if (!teamAllocationResult) {
      return;
    }
    setTeamEquipError(null);
    setTeamEquipStatus(null);

    const assignments: TeamEquipAssignment[] = teamAllocationResult.allocations
      .filter((alloc) => alloc.loadout !== null && alloc.loadout.echo_ids.length > 0)
      .map((alloc) => ({
        resonator_id: alloc.resonator_id,
        echo_ids: alloc.loadout?.echo_ids ?? [],
      }));

    if (assignments.length === 0) {
      setTeamEquipError({
        code: "INVALID_INPUT",
        message: "Aucun loadout valide à équiper dans ce résultat d'allocation.",
      });
      return;
    }

    setIsEquippingTeam(true);
    try {
      const equippedCount = await onEquipTeamEchoLoadouts(assignments);
      setTeamEquipStatus(
        `Équipe équipée : ${equippedCount} Écho(s) verrouillé(s) sur ${assignments.length} membre(s) sans conflit !`,
      );
      await onRefreshEchoes();
    } catch (err) {
      setTeamEquipError(parseIpcError(err));
    } finally {
      setIsEquippingTeam(false);
    }
  };

  return (
    <div className="team-allocator-panel" data-testid="team-echo-allocator-panel">
      <div className="section-header-row">
        <div>
          <h3 className="subsection-title">Optimiseur d'Échos d'Équipe (Sans conflit)</h3>
          <p className="text-muted">
            Alloue automatiquement les meilleurs Échos de l'inventaire à chaque membre de l'équipe
            active sans jamais assigner deux fois la même pièce.
          </p>
        </div>
        {teamAllocationResult && (
          <span
            className={
              teamAllocationResult.all_members_satisfied ? "badge-zero-touch" : "badge-warn"
            }
            data-testid="team-alloc-summary-badge"
          >
            {teamAllocationResult.total_echoes_assigned} Écho(s) assigné(s) · 0 conflit
          </span>
        )}
      </div>

      <div className="team-allocator-controls">
        <div className="field team-allocator-priority-field">
          <label htmlFor="team-alloc-priority">Ordre de priorité d'allocation</label>
          <select
            id="team-alloc-priority"
            value={priorityOrderKey}
            onChange={(e) => setPriorityOrderKey(e.target.value)}
          >
            {TEAM_PRIORITY_ORDERS.map((order) => {
              const slotNames = slotIds.map((id, idx) =>
                id ? (resonatorById.get(id)?.name ?? id) : `Slot ${idx + 1}`,
              );
              const preview = order.indices.map((idx) => slotNames[idx]).join(" → ");
              return (
                <option key={order.key} value={order.key}>
                  {order.shortLabel} ({preview})
                </option>
              );
            })}
          </select>
        </div>

        <div className="team-allocator-checkboxes">
          <label className="telemetry-checkbox-label" htmlFor="team-alloc-enforce-meta">
            <input
              id="team-alloc-enforce-meta"
              type="checkbox"
              checked={enforceMetaSonatas}
              onChange={(e) => setEnforceMetaSonatas(e.target.checked)}
            />
            <span>Respecter les sets Sonata méta de chaque perso</span>
          </label>

          <label className="telemetry-checkbox-label" htmlFor="team-alloc-ignore-locks">
            <input
              id="team-alloc-ignore-locks"
              type="checkbox"
              checked={ignoreTeamLocks}
              onChange={(e) => setIgnoreTeamLocks(e.target.checked)}
            />
            <span>Ré-allouer librement les échos de l'équipe</span>
          </label>
        </div>
      </div>

      {teamAllocationError && (
        <div className="error-banner" role="alert" data-testid="team-alloc-error">
          <span className="error-code">{teamAllocationError.code}</span>
          <span>{teamAllocationError.message}</span>
        </div>
      )}

      {teamEquipStatus && (
        <div className="success-banner" aria-live="polite" data-testid="team-equip-status">
          {teamEquipStatus}
        </div>
      )}

      {teamEquipError && (
        <div className="error-banner" role="alert" data-testid="team-equip-error">
          <span className="error-code">{teamEquipError.code}</span>
          <span>{teamEquipError.message}</span>
        </div>
      )}

      <div className="team-allocator-actions">
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => void handleOptimizeTeamEchoes()}
          disabled={isAllocatingTeam}
        >
          {isAllocatingTeam ? "Optimisation d'équipe..." : "Optimiser les Échos de l'équipe"}
        </button>

        {teamAllocationResult && teamAllocationResult.total_echoes_assigned > 0 && (
          <button
            type="button"
            className="btn btn-equip-team"
            onClick={() => void handleEquipTeamEchoLoadouts()}
            disabled={isEquippingTeam}
          >
            {isEquippingTeam
              ? "Verrouillage en cours..."
              : "Équiper toute l'équipe (Verrouiller les Échos)"}
          </button>
        )}
      </div>

      {teamAllocationResult && (
        <div className="team-alloc-grid" data-testid="team-alloc-results-grid">
          {teamAllocationResult.allocations.map((alloc) => {
            const resDef = resonatorById.get(alloc.resonator_id);
            const scalingStat = resDef?.scaling_stat ?? "Atk";
            const weaponLabel = teamAllocationWeapons[alloc.resonator_id] ?? null;
            const loadout = alloc.loadout;

            return (
              <article
                key={alloc.resonator_id}
                className={`team-alloc-card ${loadout ? "" : "team-alloc-card--warn"}`}
                data-testid={`team-alloc-card-${alloc.resonator_id}`}
              >
                <div className="team-alloc-card-header">
                  <div>
                    <div className="badge-row">
                      <span className="badge-cost">Priorité #{alloc.priority_rank}</span>
                      {resDef && <span className="badge-sonata">{resDef.element}</span>}
                    </div>
                    <h4 className="echo-card-title">{alloc.resonator_name}</h4>
                    {weaponLabel && <span className="text-muted">{weaponLabel}</span>}
                  </div>
                  {loadout && (
                    <span className="badge-zero-touch">
                      {loadout.echo_ids.length} Écho(s) · {loadout.total_cost}/12
                    </span>
                  )}
                </div>

                {loadout ? (
                  <>
                    <div
                      className="team-alloc-stat-sheet"
                      data-testid={`team-alloc-stats-${alloc.resonator_id}`}
                    >
                      <div
                        className={`stat-sheet-chip ${
                          scalingStat === "Atk" ? "stat-sheet-chip--primary" : ""
                        }`}
                      >
                        <span className="stat-sheet-label">
                          {scalingStat === "Hp" ? "HP" : scalingStat === "Def" ? "DEF" : "ATK"}
                        </span>
                        <span className="stat-sheet-value">
                          {formatNumber(
                            scalingStat === "Hp"
                              ? loadout.aggregated_stats.hp
                              : scalingStat === "Def"
                                ? loadout.aggregated_stats.def
                                : loadout.aggregated_stats.atk,
                            0,
                          )}
                        </span>
                      </div>
                      <div className="stat-sheet-chip">
                        <span className="stat-sheet-label">CR / CD</span>
                        <span className="stat-sheet-value">
                          {formatPercentFromDecimal(loadout.aggregated_stats.crit_rate, 1)} /{" "}
                          {formatPercentFromDecimal(
                            loadout.aggregated_stats.crit_dmg_multiplier,
                            1,
                          )}
                        </span>
                      </div>
                      <div className="stat-sheet-chip">
                        <span className="stat-sheet-label">ER</span>
                        <span className="stat-sheet-value">
                          {formatPercentFromDecimal(loadout.aggregated_stats.energy_regen, 1)}
                        </span>
                      </div>
                    </div>

                    <ul
                      className="team-alloc-echo-list"
                      data-testid={`team-alloc-echoes-${alloc.resonator_id}`}
                    >
                      {loadout.echo_ids.map((echoId, echoIdx) => {
                        const echo = echoById.get(echoId);
                        return (
                          <li key={echoId} className="team-alloc-echo-item">
                            <div className="team-alloc-echo-main">
                              {echoIdx === 0 && (
                                <span className="team-alloc-slot1-tag">Slot 1</span>
                              )}
                              <strong>{echo ? echo.name : echoId}</strong>
                            </div>
                            {echo && (
                              <div className="team-alloc-echo-meta">
                                <span>{formatEchoCost(echo.cost)}</span>
                                <span>· {echo.sonata_set}</span>
                                <span>· {formatMainStatKind(echo.main_stat_kind)}</span>
                              </div>
                            )}
                          </li>
                        );
                      })}
                    </ul>

                    {renderMemberActivePassives(
                      loadout.active_passives,
                      `alloc-${alloc.resonator_id}`,
                    )}

                    {loadout.crit_ratio_warning && (
                      <div className="crit-warning-pill">{loadout.crit_ratio_warning}</div>
                    )}
                  </>
                ) : (
                  <div
                    className="warning-banner"
                    role="alert"
                    data-testid={`team-alloc-warning-${alloc.resonator_id}`}
                  >
                    {alloc.warning ??
                      "Aucun loadout compatible trouvé avec les Échos disponibles restants."}
                  </div>
                )}
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
