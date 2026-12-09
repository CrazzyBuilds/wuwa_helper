import { useCallback, useEffect, useMemo, useState } from "react";
import {
  type Element,
  type IpcError,
  type ResonatorDefinition,
  type SavedTeam,
  type ToaFloorAssignment,
  type ToaFloorDefinition,
  type ToaResistanceConflict,
  type ToaVigorEvaluation,
  type ToaVigorFloorSlot,
  type ToaVigorPlan,
  type ToaVigorPlanResponse,
  type ToaWing,
  importToaCycleJson,
  parseIpcError,
  resetToaCycle,
} from "../../shared/ipc";

const MAX_RESONATOR_VIGOR = 10;

const TOA_WINGS_META: ReadonlyArray<{ wing: ToaWing; title: string; subtitle: string }> = [
  { wing: "Resonant", title: "Resonant Tower", subtitle: "F1–F4 · 1V à 4V (12★)" },
  { wing: "Echoing", title: "Echoing Tower", subtitle: "F1–F4 · 1V à 4V (12★)" },
  { wing: "Hazard", title: "Hazard Tower", subtitle: "5V par étage (6★ / 12★)" },
];

const EMPTY_TOA_PLAN: ToaVigorPlan = {
  include_extended_hazard: false,
  assignments: [],
};

function buildFallbackToaSlots(
  includeExtendedHazard: boolean,
  toaFloors: ReadonlyArray<ToaFloorDefinition>,
): ToaVigorFloorSlot[] {
  const resistanceBySlot = new Map<string, Element[]>();
  for (const floorDef of toaFloors) {
    const lower = floorDef.tower.toLowerCase();
    const prefix = lower.includes("resonant")
      ? "resonant"
      : lower.includes("echoing")
        ? "echoing"
        : lower.includes("hazard")
          ? "hazard"
          : null;
    if (!prefix || floorDef.floor < 1 || floorDef.floor > 4) {
      continue;
    }
    const highElements = (Object.entries(floorDef.resistances) as Array<[Element, number]>)
      .filter(([, value]) => typeof value === "number" && Number.isFinite(value) && value >= 0.35)
      .map(([el]) => el);
    if (highElements.length > 0) {
      resistanceBySlot.set(`${prefix}_f${floorDef.floor}`, highElements);
    }
  }

  const slots: ToaVigorFloorSlot[] = [];
  for (let floor = 1; floor <= 4; floor += 1) {
    const slotId = `resonant_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Resonant",
      floor,
      label: `Resonant Tower — Floor ${floor}`,
      vigor_cost: floor,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  for (let floor = 1; floor <= 4; floor += 1) {
    const slotId = `echoing_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Echoing",
      floor,
      label: `Echoing Tower — Floor ${floor}`,
      vigor_cost: floor,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  const hazardMax = includeExtendedHazard ? 4 : 2;
  for (let floor = 1; floor <= hazardMax; floor += 1) {
    const slotId = `hazard_f${floor}`;
    slots.push({
      slot_id: slotId,
      wing: "Hazard",
      floor,
      label: `Hazard Tower — Floor ${floor}`,
      vigor_cost: 5,
      max_crests: 3,
      resistant_elements: resistanceBySlot.get(slotId) ?? [],
    });
  }
  return slots;
}

function evaluateToaPlanLocally(
  plan: ToaVigorPlan,
  resonatorById: Map<string, ResonatorDefinition>,
  toaFloors: ReadonlyArray<ToaFloorDefinition>,
): ToaVigorEvaluation {
  const slots = buildFallbackToaSlots(plan.include_extended_hazard, toaFloors);
  const assignmentMap = new Map<string, ToaFloorAssignment>();
  for (const assignment of plan.assignments) {
    if (assignment.slot_id.trim()) {
      assignmentMap.set(assignment.slot_id.trim(), assignment);
    }
  }

  const usageMap = new Map<string, { vigorUsed: number; assignedSlots: string[] }>();
  const resistanceConflicts: ToaResistanceConflict[] = [];
  let totalExpectedCrests = 0;

  for (const slot of slots) {
    const assigned = assignmentMap.get(slot.slot_id);
    if (!assigned) {
      continue;
    }
    const distinctIds = Array.from(
      new Set(assigned.resonator_ids.map((id) => id.trim()).filter(Boolean)),
    ).slice(0, 3);
    if (distinctIds.length === 0) {
      continue;
    }
    totalExpectedCrests += Math.min(assigned.expected_crests, slot.max_crests);
    distinctIds.forEach((resId, idx) => {
      const prev = usageMap.get(resId) ?? { vigorUsed: 0, assignedSlots: [] };
      prev.vigorUsed += slot.vigor_cost;
      prev.assignedSlots.push(slot.slot_id);
      usageMap.set(resId, prev);

      const element = resonatorById.get(resId)?.element;
      if (element && slot.resistant_elements.includes(element)) {
        resistanceConflicts.push({
          slot_id: slot.slot_id,
          resonator_id: resId,
          element,
          message:
            idx === 0
              ? `${resId} (${element}, Main DPS) faces high ${element} resistance on ${slot.label}`
              : `${resId} (${element}) faces high ${element} resistance on ${slot.label}`,
        });
      }
    });
  }

  const resonatorUsage = Array.from(usageMap.entries())
    .map(([resonator_id, entry]) => ({
      resonator_id,
      vigor_used: entry.vigorUsed,
      vigor_remaining: MAX_RESONATOR_VIGOR - entry.vigorUsed,
      over_budget: entry.vigorUsed > MAX_RESONATOR_VIGOR,
      assigned_slots: entry.assignedSlots,
    }))
    .sort((a, b) => b.vigor_used - a.vigor_used || a.resonator_id.localeCompare(b.resonator_id));

  const overBudgetResonators = resonatorUsage
    .filter((u) => u.over_budget)
    .map((u) => u.resonator_id);

  return {
    slots,
    resonator_usage: resonatorUsage,
    over_budget_resonators: overBudgetResonators,
    resistance_conflicts: resistanceConflicts,
    total_expected_crests: totalExpectedCrests,
    max_possible_crests: slots.reduce((acc, s) => acc + s.max_crests, 0),
    is_valid: overBudgetResonators.length === 0,
  };
}

export interface ToaVigorPlannerSectionProps {
  teams: ReadonlyArray<SavedTeam>;
  toaFloors: ReadonlyArray<ToaFloorDefinition>;
  customToaCycleActive?: boolean;
  resonatorById: Map<string, ResonatorDefinition>;
  onGetToaVigorPlan: () => Promise<ToaVigorPlanResponse>;
  onSaveToaVigorPlan: (plan: ToaVigorPlan) => Promise<ToaVigorPlanResponse>;
  onImportToaCycleJson?: (jsonPayload: string) => Promise<ToaFloorDefinition[]>;
  onResetToaCycle?: () => Promise<ToaFloorDefinition[]>;
}

export function ToaVigorPlannerSection({
  teams,
  toaFloors,
  customToaCycleActive = false,
  resonatorById,
  onGetToaVigorPlan,
  onSaveToaVigorPlan,
  onImportToaCycleJson = importToaCycleJson,
  onResetToaCycle = resetToaCycle,
}: ToaVigorPlannerSectionProps) {
  const [toaPlan, setToaPlan] = useState<ToaVigorPlan>(EMPTY_TOA_PLAN);
  const [toaEvaluation, setToaEvaluation] = useState<ToaVigorEvaluation | null>(null);
  const [isSavingToaPlan, setIsSavingToaPlan] = useState<boolean>(false);
  const [toaPlanStatus, setToaPlanStatus] = useState<string | null>(null);
  const [toaPlanError, setToaPlanError] = useState<IpcError | null>(null);

  // Lot 28B — 1-Click ToA Cycle JSON Importer / Exporter / Reset
  const [toaCycleJsonInput, setToaCycleJsonInput] = useState<string>("");
  const [isUpdatingToaCycle, setIsUpdatingToaCycle] = useState<boolean>(false);
  const [toaCycleStatus, setToaCycleStatus] = useState<string | null>(null);
  const [toaCycleError, setToaCycleError] = useState<IpcError | null>(null);

  const refreshToaVigorPlan = useCallback(async () => {
    try {
      const response = await onGetToaVigorPlan();
      setToaPlan(response.plan);
      setToaEvaluation(response.evaluation);
    } catch (err) {
      const parsed = parseIpcError(err);
      if (parsed.code === "TAURI_UNAVAILABLE") {
        setToaEvaluation(null);
      } else {
        setToaPlanError(parsed);
      }
    }
  }, [onGetToaVigorPlan]);

  useEffect(() => {
    void refreshToaVigorPlan();
  }, [refreshToaVigorPlan]);

  const activeToaEvaluation = useMemo(
    () => toaEvaluation ?? evaluateToaPlanLocally(toaPlan, resonatorById, toaFloors),
    [resonatorById, toaEvaluation, toaFloors, toaPlan],
  );

  const toaAssignmentBySlotId = useMemo(
    () => new Map(toaPlan.assignments.map((item) => [item.slot_id, item])),
    [toaPlan.assignments],
  );

  const allResonators = useMemo(
    () => Array.from(resonatorById.values()).sort((a, b) => a.name.localeCompare(b.name)),
    [resonatorById],
  );

  const persistToaPlan = useCallback(
    async (nextPlan: ToaVigorPlan, statusMessage?: string) => {
      const previousPlan = toaPlan;
      const previousEvaluation = toaEvaluation;
      setToaPlan(nextPlan);
      setToaPlanError(null);
      setToaPlanStatus(null);
      setIsSavingToaPlan(true);
      try {
        const response = await onSaveToaVigorPlan(nextPlan);
        setToaPlan(response.plan);
        setToaEvaluation(response.evaluation);
        setToaPlanStatus(
          statusMessage ??
            `Plan ToA enregistré (${response.evaluation.total_expected_crests} / ${response.evaluation.max_possible_crests}★).`,
        );
      } catch (err) {
        const parsed = parseIpcError(err);
        if (parsed.code === "TAURI_UNAVAILABLE") {
          setToaEvaluation(evaluateToaPlanLocally(nextPlan, resonatorById, toaFloors));
          setToaPlanStatus(statusMessage ?? "Plan ToA évalué localement (hors runtime Tauri).");
        } else {
          setToaPlan(previousPlan);
          setToaEvaluation(previousEvaluation);
          setToaPlanError(parsed);
        }
      } finally {
        setIsSavingToaPlan(false);
      }
    },
    [onSaveToaVigorPlan, resonatorById, toaEvaluation, toaFloors, toaPlan],
  );

  const handleToggleToaMode = (includeExtendedHazard: boolean) => {
    if (toaPlan.include_extended_hazard === includeExtendedHazard) {
      return;
    }
    const nextPlan: ToaVigorPlan = {
      ...toaPlan,
      include_extended_hazard: includeExtendedHazard,
    };
    void persistToaPlan(
      nextPlan,
      includeExtendedHazard ? "Mode 36★ (Hazard F3–F4) activé." : "Mode 30★ (Classique) activé.",
    );
  };

  const handleAssignTeamToToaFloor = (slotId: string, selectedTeamId: string) => {
    const filtered = toaPlan.assignments.filter((item) => item.slot_id !== slotId);
    if (!selectedTeamId) {
      const nextPlan: ToaVigorPlan = {
        ...toaPlan,
        assignments: filtered,
      };
      void persistToaPlan(nextPlan);
      return;
    }
    const matchedTeam = teams.find((team) => team.id === selectedTeamId);
    if (!matchedTeam) {
      return;
    }
    const nextAssignment: ToaFloorAssignment = {
      slot_id: slotId,
      team_id: matchedTeam.id,
      resonator_ids: matchedTeam.member_ids.slice(0, 3),
      expected_crests: 3,
    };
    const nextPlan: ToaVigorPlan = {
      ...toaPlan,
      assignments: [...filtered, nextAssignment],
    };
    void persistToaPlan(nextPlan);
  };

  const handleAddResonatorToToaFloor = (slotId: string, resonatorId: string) => {
    if (!resonatorId) {
      return;
    }
    const existing = toaAssignmentBySlotId.get(slotId);
    const currentIds = existing ? existing.resonator_ids.slice(0, 3) : [];
    if (currentIds.includes(resonatorId) || currentIds.length >= 3) {
      return;
    }
    const nextIds = [...currentIds, resonatorId];
    const filtered = toaPlan.assignments.filter((item) => item.slot_id !== slotId);
    const nextAssignment: ToaFloorAssignment = {
      slot_id: slotId,
      team_id: null,
      resonator_ids: nextIds,
      expected_crests: existing?.expected_crests ?? 3,
    };
    void persistToaPlan({
      ...toaPlan,
      assignments: [...filtered, nextAssignment],
    });
  };

  const handleRemoveResonatorFromToaFloor = (slotId: string, resonatorId: string) => {
    const existing = toaAssignmentBySlotId.get(slotId);
    if (!existing) {
      return;
    }
    const nextIds = existing.resonator_ids.filter((id) => id !== resonatorId);
    const filtered = toaPlan.assignments.filter((item) => item.slot_id !== slotId);
    if (nextIds.length === 0) {
      void persistToaPlan({
        ...toaPlan,
        assignments: filtered,
      });
      return;
    }
    const nextAssignment: ToaFloorAssignment = {
      slot_id: slotId,
      team_id: null,
      resonator_ids: nextIds,
      expected_crests: existing.expected_crests,
    };
    void persistToaPlan({
      ...toaPlan,
      assignments: [...filtered, nextAssignment],
    });
  };

  const handleResetToaPlan = () => {
    const nextPlan: ToaVigorPlan = {
      include_extended_hazard: toaPlan.include_extended_hazard,
      assignments: [],
    };
    void persistToaPlan(nextPlan, "Plan ToA réinitialisé.");
  };

  const handleCopyToaCycleTemplate = async () => {
    setToaCycleError(null);
    const serialized = JSON.stringify(toaFloors, null, 2);
    if (!toaCycleJsonInput.trim()) {
      setToaCycleJsonInput(serialized);
    }
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(serialized);
        setToaCycleStatus(
          `Modèle JSON copié dans le presse-papiers (${toaFloors.length} étage(s)).`,
        );
      } else {
        setToaCycleJsonInput(serialized);
        setToaCycleStatus(`Modèle JSON chargé dans l'éditeur (${toaFloors.length} étage(s)).`);
      }
    } catch {
      setToaCycleJsonInput(serialized);
      setToaCycleStatus(`Modèle JSON chargé dans l'éditeur (${toaFloors.length} étage(s)).`);
    }
  };

  const handleImportToaCycle = async () => {
    setToaCycleError(null);
    setToaCycleStatus(null);
    const trimmed = toaCycleJsonInput.trim();
    if (!trimmed) {
      setToaCycleError({
        code: "INVALID_INPUT",
        message: "Collez un JSON de cycle ToA valide avant d'importer.",
      });
      return;
    }

    setIsUpdatingToaCycle(true);
    try {
      const updatedFloors = await onImportToaCycleJson(trimmed);
      setToaCycleStatus(
        `Cycle ToA personnalisé importé (${updatedFloors.length} étage(s) mis à jour).`,
      );
      await refreshToaVigorPlan();
    } catch (err) {
      setToaCycleError(parseIpcError(err));
    } finally {
      setIsUpdatingToaCycle(false);
    }
  };

  const handleResetToaCycleClick = async () => {
    setToaCycleError(null);
    setToaCycleStatus(null);
    setIsUpdatingToaCycle(true);
    try {
      const restoredFloors = await onResetToaCycle();
      setToaCycleStatus(`Cycle ToA intégré restauré (${restoredFloors.length} étage(s)).`);
      await refreshToaVigorPlan();
    } catch (err) {
      setToaCycleError(parseIpcError(err));
    } finally {
      setIsUpdatingToaCycle(false);
    }
  };

  return (
    <section
      className="card card-wide"
      aria-labelledby="toa-vigor-planner-heading"
      data-testid="toa-vigor-planner-section"
    >
      <details className="toa-vigor-details" open>
        <summary className="toa-vigor-summary">
          <div className="toa-vigor-summary-title">
            <h2 id="toa-vigor-planner-heading" className="card-title">
              Planificateur de Vigor ToA (30★ / 36★)
            </h2>
            <p className="card-description">
              Planifiez vos équipes sur Resonant, Echoing et Hazard Tower (plafond de 10 Vigor par
              Résonateur) avec alertes de dépassement et de résistances élémentaires.
            </p>
          </div>
          <div className="toa-vigor-summary-pills">
            <span className="badge-sonata" data-testid="toa-vigor-crests-pill">
              {activeToaEvaluation.total_expected_crests} /{" "}
              {activeToaEvaluation.max_possible_crests}★
            </span>
            <span
              className={activeToaEvaluation.is_valid ? "badge-zero-touch" : "badge-danger"}
              data-testid="toa-vigor-validity-pill"
            >
              {activeToaEvaluation.is_valid
                ? "Vigor OK"
                : `⚠️ ${activeToaEvaluation.over_budget_resonators.length} dépassement(s)`}
            </span>
          </div>
        </summary>

        <div className="toa-vigor-body">
          <div className="toa-vigor-toolbar">
            <fieldset className="optimizer-mode-bar toa-mode-toggle" aria-label="Mode ToA">
              <button
                type="button"
                className={`optimizer-mode-btn ${
                  !toaPlan.include_extended_hazard ? "optimizer-mode-btn--active" : ""
                }`}
                aria-pressed={!toaPlan.include_extended_hazard}
                onClick={() => handleToggleToaMode(false)}
                disabled={isSavingToaPlan}
              >
                Mode 30★ (Classique)
              </button>
              <button
                type="button"
                className={`optimizer-mode-btn ${
                  toaPlan.include_extended_hazard ? "optimizer-mode-btn--active" : ""
                }`}
                aria-pressed={toaPlan.include_extended_hazard}
                onClick={() => handleToggleToaMode(true)}
                disabled={isSavingToaPlan}
              >
                Mode 36★ (Hazard F3–F4)
              </button>
            </fieldset>

            <div className="toa-vigor-toolbar-actions">
              <button
                type="button"
                className="btn btn-sm"
                onClick={handleResetToaPlan}
                disabled={isSavingToaPlan}
              >
                Réinitialiser
              </button>
              <button
                type="button"
                className="btn btn-sm btn-primary"
                onClick={() => void persistToaPlan(toaPlan)}
                disabled={isSavingToaPlan}
              >
                {isSavingToaPlan ? "Enregistrement..." : "Enregistrer le plan ToA"}
              </button>
            </div>
          </div>

          {toaPlanStatus && (
            <div className="success-banner" aria-live="polite" data-testid="toa-vigor-status">
              {toaPlanStatus}
            </div>
          )}

          {toaPlanError && (
            <div className="error-banner" role="alert" data-testid="toa-vigor-error">
              <span className="error-code">{toaPlanError.code}</span>
              <span>{toaPlanError.message}</span>
            </div>
          )}

          {/* Lot 28B — 1-Click ToA Cycle JSON Importer / Exporter / Reset */}
          <details className="expert-drawer toa-cycle-manager" data-testid="toa-cycle-manager">
            <summary className="expert-drawer-summary">
              <span className="expert-drawer-title">Mettre à jour le cycle ToA (JSON)</span>
              <span
                className={customToaCycleActive ? "badge-zero-touch" : "badge-sonata"}
                data-testid="toa-cycle-active-badge"
              >
                {customToaCycleActive
                  ? "Cycle personnalisé actif"
                  : `Cycle intégré · ${toaFloors.length} étages`}
              </span>
            </summary>
            <div className="expert-drawer-body">
              <p className="text-muted">
                Copiez le modèle JSON du cycle courant pour modifier boss, PV, résistances et buffs
                d'étage, puis importez-le en 1 clic : le Planificateur ToA et le Simulateur d'Équipe
                se mettent immédiatement à jour.
              </p>

              <div className="toa-cycle-actions">
                <button
                  type="button"
                  className="btn btn-sm"
                  data-testid="copy-toa-cycle-json-btn"
                  onClick={() => void handleCopyToaCycleTemplate()}
                  disabled={isUpdatingToaCycle}
                >
                  Copier le modèle JSON
                </button>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  data-testid="import-toa-cycle-btn"
                  onClick={() => void handleImportToaCycle()}
                  disabled={isUpdatingToaCycle}
                >
                  {isUpdatingToaCycle ? "Importation..." : "Importer le cycle ToA"}
                </button>
                {customToaCycleActive && (
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    data-testid="reset-toa-cycle-btn"
                    onClick={() => void handleResetToaCycleClick()}
                    disabled={isUpdatingToaCycle}
                  >
                    Réinitialiser (défaut)
                  </button>
                )}
              </div>

              <div className="field field-spaced">
                <label htmlFor="toa-cycle-json-input">JSON du cycle ToA</label>
                <textarea
                  id="toa-cycle-json-input"
                  data-testid="toa-cycle-json-input"
                  className="json-textarea"
                  rows={6}
                  placeholder='[{"id": "hazard_f1", "cycle_id": "2026-12", "tower": "Hazard Tower", ...}]'
                  value={toaCycleJsonInput}
                  onChange={(e) => setToaCycleJsonInput(e.target.value)}
                  disabled={isUpdatingToaCycle}
                />
              </div>

              {toaCycleStatus && (
                <div className="success-banner" aria-live="polite" data-testid="toa-cycle-status">
                  {toaCycleStatus}
                </div>
              )}

              {toaCycleError && (
                <div className="error-banner" role="alert" data-testid="toa-cycle-error">
                  <span className="error-code">{toaCycleError.code}</span>
                  <span>{toaCycleError.message}</span>
                </div>
              )}
            </div>
          </details>

          <div className="toa-wings-grid" data-testid="toa-wings-grid">
            {TOA_WINGS_META.map(({ wing, title, subtitle }) => {
              const wingSlots = activeToaEvaluation.slots.filter((slot) => slot.wing === wing);
              return (
                <div
                  key={wing}
                  className="toa-wing-column"
                  data-testid={`toa-wing-${wing.toLowerCase()}`}
                >
                  <div className="toa-wing-header">
                    <h3 className="subsection-title">{title}</h3>
                    <span className="text-muted">{subtitle}</span>
                  </div>

                  <div className="toa-wing-slots">
                    {wingSlots.map((slot) => {
                      const assigned = toaAssignmentBySlotId.get(slot.slot_id);
                      const matchingSavedTeam = assigned?.team_id
                        ? teams.find((team) => team.id === assigned.team_id)
                        : undefined;
                      const hasCustomAssignment =
                        Boolean(assigned) &&
                        assigned !== undefined &&
                        assigned.resonator_ids.length > 0 &&
                        !matchingSavedTeam;
                      const selectValue = matchingSavedTeam
                        ? matchingSavedTeam.id
                        : hasCustomAssignment
                          ? "__custom__"
                          : "";
                      const customLabel = hasCustomAssignment
                        ? assigned.resonator_ids
                            .map((id) => resonatorById.get(id)?.name ?? id)
                            .join(" · ")
                        : "";
                      const slotHasConflict = activeToaEvaluation.resistance_conflicts.some(
                        (conflict) => conflict.slot_id === slot.slot_id,
                      );

                      return (
                        <div
                          key={slot.slot_id}
                          className={`toa-slot-card ${
                            slotHasConflict ? "toa-slot-card--warn" : ""
                          }`}
                          data-testid={`toa-slot-${slot.slot_id}`}
                        >
                          <div className="toa-slot-top">
                            <span className="toa-slot-label">Floor {slot.floor}</span>
                            <div className="toa-slot-badges">
                              <span className="badge-cost">{slot.vigor_cost}V</span>
                              <span className="badge-sonata">{slot.max_crests}★</span>
                              {slot.resistant_elements.map((element) => (
                                <span
                                  key={`${slot.slot_id}-res-${element}`}
                                  className="toa-res-pill"
                                  title={`Haute résistance ${element} sur cet étage`}
                                >
                                  RES {element}
                                </span>
                              ))}
                            </div>
                          </div>

                          <select
                            aria-label={`Équipe pour ${slot.label}`}
                            data-testid={`toa-slot-select-${slot.slot_id}`}
                            value={selectValue}
                            disabled={isSavingToaPlan}
                            onChange={(e) =>
                              handleAssignTeamToToaFloor(slot.slot_id, e.target.value)
                            }
                          >
                            <option value="">Aucune</option>
                            {hasCustomAssignment && (
                              <option value="__custom__" disabled>
                                Perso ({assigned.resonator_ids.length}/3) : {customLabel}
                              </option>
                            )}
                            {teams.map((team) => {
                              const memberNames = team.member_ids
                                .map((id) => resonatorById.get(id)?.name ?? id)
                                .join(" · ");
                              return (
                                <option key={team.id} value={team.id}>
                                  {team.name} ({memberNames})
                                </option>
                              );
                            })}
                          </select>

                          <div
                            className="toa-slot-custom-members"
                            data-testid={`toa-slot-members-${slot.slot_id}`}
                          >
                            {assigned && assigned.resonator_ids.length > 0 && (
                              <div className="badge-row">
                                {assigned.resonator_ids.map((resId) => {
                                  const resName = resonatorById.get(resId)?.name ?? resId;
                                  return (
                                    <span
                                      key={`${slot.slot_id}-member-${resId}`}
                                      className="badge-cost"
                                      data-testid={`toa-slot-member-${slot.slot_id}-${resId}`}
                                    >
                                      {resName}{" "}
                                      <button
                                        type="button"
                                        className="btn-link"
                                        aria-label={`Retirer ${resName} de ${slot.label}`}
                                        data-testid={`toa-slot-remove-${slot.slot_id}-${resId}`}
                                        disabled={isSavingToaPlan}
                                        onClick={() =>
                                          handleRemoveResonatorFromToaFloor(slot.slot_id, resId)
                                        }
                                      >
                                        ×
                                      </button>
                                    </span>
                                  );
                                })}
                              </div>
                            )}
                            {allResonators.length > 0 &&
                              (assigned?.resonator_ids.length ?? 0) < 3 && (
                                <select
                                  aria-label={`Ajouter un Résonateur pour ${slot.label}`}
                                  data-testid={`toa-slot-add-resonator-${slot.slot_id}`}
                                  value=""
                                  disabled={isSavingToaPlan}
                                  onChange={(e) =>
                                    handleAddResonatorToToaFloor(slot.slot_id, e.target.value)
                                  }
                                >
                                  <option value="">
                                    + Solo / Duo ({assigned?.resonator_ids.length ?? 0}/3 persos)
                                  </option>
                                  {allResonators
                                    .filter(
                                      (res) => !(assigned?.resonator_ids ?? []).includes(res.id),
                                    )
                                    .map((res) => (
                                      <option key={res.id} value={res.id}>
                                        {res.name} ({res.element})
                                      </option>
                                    ))}
                                </select>
                              )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>

          {activeToaEvaluation.resistance_conflicts.length > 0 && (
            <div className="warning-banner" role="alert" data-testid="toa-resistance-warnings">
              <strong>⚠️ Alertes de Résistance Élémentaire ToA :</strong>
              <ul className="toa-resistance-list">
                {activeToaEvaluation.resistance_conflicts.map((conflict) => {
                  const resName =
                    resonatorById.get(conflict.resonator_id)?.name ?? conflict.resonator_id;
                  return (
                    <li key={`${conflict.slot_id}-${conflict.resonator_id}-${conflict.element}`}>
                      <strong>{resName}</strong> ({conflict.element}) — {conflict.message}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}

          <div className="toa-vigor-usage-section" data-testid="toa-vigor-usage-section">
            <h3 className="subsection-title">
              Compteur de Vigor par Résonateur (Plafond : {MAX_RESONATOR_VIGOR} Vigor)
            </h3>
            {activeToaEvaluation.resonator_usage.length === 0 ? (
              <p className="empty-state">
                Assignez une équipe sauvegardée à un étage ToA pour suivre la consommation de Vigor
                par Résonateur.
              </p>
            ) : (
              <div className="toa-vigor-usage-grid" data-testid="toa-vigor-usage-list">
                {activeToaEvaluation.resonator_usage.map((usage) => {
                  const resDef = resonatorById.get(usage.resonator_id);
                  const resName = resDef?.name ?? usage.resonator_id;
                  const fillPct = Math.min(100, (usage.vigor_used / MAX_RESONATOR_VIGOR) * 100);
                  return (
                    <div
                      key={usage.resonator_id}
                      className={`toa-vigor-usage-card ${
                        usage.over_budget ? "toa-vigor-usage-card--over" : ""
                      }`}
                      data-testid={`toa-vigor-usage-${usage.resonator_id}`}
                    >
                      <div className="toa-vigor-usage-top">
                        <div>
                          <strong>{resName}</strong>
                          {resDef && <span className="text-muted"> ({resDef.element})</span>}
                        </div>
                        <div className="toa-vigor-usage-right">
                          <span
                            className={`toa-vigor-count ${
                              usage.over_budget ? "toa-vigor-count--over" : ""
                            }`}
                          >
                            {usage.vigor_used} / {MAX_RESONATOR_VIGOR} Vigor
                          </span>
                          {usage.over_budget && (
                            <span
                              className="badge-danger"
                              role="alert"
                              data-testid={`toa-over-budget-${usage.resonator_id}`}
                            >
                              ⚠️ Dépassement Vigor !
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="toa-vigor-bar-track" aria-hidden="true">
                        <div
                          className={`toa-vigor-bar-fill ${
                            usage.over_budget ? "toa-vigor-bar-fill--over" : ""
                          }`}
                          style={{ width: `${fillPct}%` }}
                        />
                      </div>

                      <div className="toa-vigor-slots-meta">
                        Étages : {usage.assigned_slots.join(", ")}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </details>
    </section>
  );
}
