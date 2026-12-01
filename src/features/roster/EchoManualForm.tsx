import { type FormEvent, useEffect, useRef, useState } from "react";
import {
  type Echo,
  type EchoCost,
  type IpcError,
  type SonataSetDefinition,
  type SubstatKind,
  type SubstatRoll,
  parseIpcError,
} from "../../shared/ipc";
import {
  ALL_SUBSTATS,
  MAIN_STAT_OPTIONS,
  SUBSTAT_LABELS,
  SUBSTAT_ROLL_OPTIONS,
  isFlatSubstat,
  mainStatKeyFromKind,
  mainStatKindFromKey,
} from "../../shared/wuwaHelpers";

interface SubstatSlotInput {
  kind: "" | SubstatKind;
  value: string;
}

type FiveSubstatSlots = [
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
  SubstatSlotInput,
];

interface ManualEchoFormState {
  id: string;
  name: string;
  cost: EchoCost;
  sonataSet: string;
  mainStatKey: string;
  mainStatPct: string;
  substatSlots: FiveSubstatSlots;
  lockedByResonator: string;
}

const DEFAULT_SUBSTAT_SLOTS: FiveSubstatSlots = [
  { kind: "CritRate", value: "8.1" },
  { kind: "CritDmg", value: "16.2" },
  { kind: "AtkPct", value: "" },
  { kind: "EnergyRegen", value: "" },
  { kind: "", value: "" },
];

function createDefaultManualForm(): ManualEchoFormState {
  return {
    id: "",
    name: "",
    cost: "Cost4",
    sonataSet: "Celestial Light",
    mainStatKey: "CritRate",
    mainStatPct: "22.0",
    substatSlots: [
      { ...DEFAULT_SUBSTAT_SLOTS[0] },
      { ...DEFAULT_SUBSTAT_SLOTS[1] },
      { ...DEFAULT_SUBSTAT_SLOTS[2] },
      { ...DEFAULT_SUBSTAT_SLOTS[3] },
      { ...DEFAULT_SUBSTAT_SLOTS[4] },
    ],
    lockedByResonator: "",
  };
}

function buildSubstatSlotsFromEcho(substats: ReadonlyArray<SubstatRoll>): FiveSubstatSlots {
  const slots: SubstatSlotInput[] = [];
  for (let i = 0; i < 5; i += 1) {
    const roll = substats[i];
    if (roll) {
      slots.push({
        kind: roll.kind,
        value: isFlatSubstat(roll.kind)
          ? String(Math.round(roll.value))
          : (roll.value * 100).toFixed(1),
      });
    } else {
      slots.push({ kind: "", value: "" });
    }
  }
  return slots as FiveSubstatSlots;
}

function defaultMainStatForCost(cost: EchoCost): { key: string; pct: string } {
  switch (cost) {
    case "Cost4":
      return { key: "CritRate", pct: "22.0" };
    case "Cost3":
      return { key: "ElementalDmg:Spectro", pct: "30.0" };
    case "Cost1":
      return { key: "AtkPct", pct: "18.0" };
  }
}

export interface EchoManualFormProps {
  sonataOptions: ReadonlyArray<SonataSetDefinition>;
  editingEcho: Echo | null;
  isModal?: boolean;
  incompleteQueuePosition?: number;
  incompleteQueueTotal?: number;
  hasNextIncomplete?: boolean;
  onUpsertEcho: (echo: Echo) => Promise<void>;
  onCancelEdit: () => void;
  onClearStatus: () => void;
  onSaved: (echo: Echo, wasEditing: boolean) => Promise<void>;
  onSaveAndNext?: (echo: Echo) => Promise<void>;
}

export function EchoManualForm({
  sonataOptions,
  editingEcho,
  isModal = false,
  incompleteQueuePosition,
  incompleteQueueTotal,
  hasNextIncomplete = false,
  onUpsertEcho,
  onCancelEdit,
  onClearStatus,
  onSaved,
  onSaveAndNext,
}: EchoManualFormProps) {
  const [manualForm, setManualForm] = useState<ManualEchoFormState>(createDefaultManualForm);
  const [isSavingManual, setIsSavingManual] = useState(false);
  const [manualError, setManualError] = useState<IpcError | null>(null);
  const prevEditingEchoRef = useRef<Echo | null>(null);

  useEffect(() => {
    if (editingEcho) {
      setManualError(null);
      setManualForm({
        id: editingEcho.id,
        name: editingEcho.name,
        cost: editingEcho.cost,
        sonataSet: editingEcho.sonata_set,
        mainStatKey: mainStatKeyFromKind(editingEcho.main_stat_kind),
        mainStatPct: (editingEcho.main_stat_value * 100).toFixed(1),
        substatSlots: buildSubstatSlotsFromEcho(editingEcho.substats),
        lockedByResonator: editingEcho.locked_by_resonator ?? "",
      });
    } else if (prevEditingEchoRef.current !== null) {
      setManualError(null);
      setManualForm(createDefaultManualForm());
    }
    prevEditingEchoRef.current = editingEcho;
  }, [editingEcho]);

  const editingEchoId = editingEcho?.id ?? null;
  const editingEchoOriginalName = editingEcho?.name ?? null;

  const handleManualCostChange = (cost: EchoCost) => {
    const defaults = defaultMainStatForCost(cost);
    setManualForm((prev) => ({
      ...prev,
      cost,
      mainStatKey: defaults.key,
      mainStatPct: defaults.pct,
    }));
  };

  const handleManualMainStatChange = (key: string) => {
    const matched = MAIN_STAT_OPTIONS.find((opt) => opt.value === key);
    setManualForm((prev) => ({
      ...prev,
      mainStatKey: key,
      mainStatPct: matched ? matched.defaultPct.toFixed(1) : prev.mainStatPct,
    }));
  };

  const handleUpdateSubstatSlot = (index: number, patch: Partial<SubstatSlotInput>) => {
    setManualForm((prev) => {
      const nextSlots = prev.substatSlots.map((slot, slotIdx) => {
        if (slotIdx !== index) {
          return slot;
        }
        const merged = { ...slot, ...patch };
        if (patch.kind !== undefined && patch.value === undefined) {
          if (patch.kind === "") {
            merged.value = "";
          } else {
            const legal = SUBSTAT_ROLL_OPTIONS[patch.kind];
            if (!legal.includes(merged.value.trim())) {
              merged.value = "";
            }
          }
        }
        return merged;
      }) as FiveSubstatSlots;
      return { ...prev, substatSlots: nextSlots };
    });
  };

  const handleCancelClick = () => {
    setManualError(null);
    setManualForm(createDefaultManualForm());
    onCancelEdit();
  };

  const saveCurrentEcho = async (advanceToNext: boolean) => {
    setManualError(null);
    onClearStatus();

    const name = manualForm.name.trim();
    const sonataSet = manualForm.sonataSet.trim();
    const mainStatPct = Number(manualForm.mainStatPct);

    if (!name) {
      setManualError({
        code: "INVALID_INPUT",
        message: "Veuillez saisir le nom de l'Écho.",
      });
      return;
    }
    if (!sonataSet) {
      setManualError({
        code: "INVALID_INPUT",
        message: "Veuillez sélectionner ou saisir un Set Sonata.",
      });
      return;
    }
    if (!Number.isFinite(mainStatPct) || mainStatPct <= 0) {
      setManualError({
        code: "INVALID_INPUT",
        message: "La valeur de stat principale (%) doit être un nombre positif.",
      });
      return;
    }

    const substats: SubstatRoll[] = [];
    const seenKinds = new Set<SubstatKind>();

    for (let idx = 0; idx < manualForm.substatSlots.length; idx += 1) {
      const slot = manualForm.substatSlots[idx];
      const trimmedVal = slot.value.trim();
      if (!slot.kind && !trimmedVal) {
        continue;
      }
      if (!slot.kind && trimmedVal) {
        setManualError({
          code: "INVALID_INPUT",
          message: `Sélectionnez un type de substat pour le slot ${idx + 1}.`,
        });
        return;
      }
      if (!trimmedVal) {
        continue;
      }
      const kind = slot.kind as SubstatKind;
      const parsed = Number(trimmedVal);
      if (!Number.isFinite(parsed) || parsed < 0) {
        setManualError({
          code: "INVALID_INPUT",
          message: `Valeur invalide pour ${SUBSTAT_LABELS[kind]} (slot ${idx + 1}).`,
        });
        return;
      }
      if (parsed === 0) {
        continue;
      }
      if (seenKinds.has(kind)) {
        setManualError({
          code: "DUPLICATE_SUBSTAT",
          message: `Substat en double : ${SUBSTAT_LABELS[kind]} ne peut apparaître qu'une seule fois.`,
        });
        return;
      }
      seenKinds.add(kind);
      substats.push({
        kind,
        value: isFlatSubstat(kind) ? Math.round(parsed) : Math.round(parsed * 10000) / 1_000_000,
      });
    }

    const echoId =
      editingEchoId ??
      (manualForm.id.trim() ||
        `echo-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${Date.now()}`);
    const wasEditing = editingEchoId !== null;

    const payload: Echo = {
      id: echoId,
      name,
      cost: manualForm.cost,
      sonata_set: sonataSet,
      main_stat_kind: mainStatKindFromKey(manualForm.mainStatKey),
      main_stat_value: Math.round(mainStatPct * 10000) / 1_000_000,
      substats,
      locked_by_resonator: manualForm.lockedByResonator.trim() || null,
    };

    setIsSavingManual(true);
    try {
      await onUpsertEcho(payload);
      if (advanceToNext && onSaveAndNext) {
        await onSaveAndNext(payload);
      } else {
        if (wasEditing || isModal) {
          setManualForm(createDefaultManualForm());
          onCancelEdit();
        } else {
          setManualForm((prev) => ({ ...prev, id: "", name: "" }));
        }
        await onSaved(payload, wasEditing);
      }
    } catch (err) {
      setManualError(parseIpcError(err));
    } finally {
      setIsSavingManual(false);
    }
  };

  const handleManualSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    await saveCurrentEcho(false);
  };

  const hasCustomSonata =
    sonataOptions.length > 0 &&
    manualForm.sonataSet.trim() !== "" &&
    !sonataOptions.some((set) => set.name === manualForm.sonataSet);

  const formBody = (
    <>
      <div className={isModal ? "echo-modal-header" : undefined}>
        <div>
          <div className="echo-modal-title-row">
            <h2 id="manual-echo-heading" className="card-title">
              {editingEchoId ? "Modification d'un Écho" : "Ajout rapide d'un Écho"}
            </h2>
            {isModal &&
              incompleteQueuePosition !== undefined &&
              incompleteQueueTotal !== undefined && (
                <span className="badge-incomplete-queue" data-testid="echo-modal-incomplete-badge">
                  Écho {incompleteQueuePosition} / {incompleteQueueTotal} incomplet
                </span>
              )}
          </div>
          <p className="card-description">
            {editingEchoId
              ? "Sélectionnez les paliers officiels 5★ Wuthering Waves et enregistrez en un clic."
              : "Ajoutez ou mettez à jour une pièce manuellement dans votre base SQLite locale."}
          </p>
        </div>
        {isModal && (
          <button
            type="button"
            className="btn btn-sm echo-modal-close"
            aria-label="Fermer la fenêtre d'édition"
            onClick={handleCancelClick}
          >
            ×
          </button>
        )}
      </div>

      {editingEchoId && (
        <div className="edit-mode-banner" data-testid="manual-echo-edit-banner">
          <span>
            Modification de l'écho <strong>{editingEchoOriginalName ?? editingEchoId}</strong> (
            <code>{editingEchoId}</code>)
          </span>
          <button type="button" className="btn btn-sm" onClick={handleCancelClick}>
            Annuler
          </button>
        </div>
      )}

      <form onSubmit={handleManualSubmit}>
        <div className="form-grid">
          <div className="field">
            <label htmlFor="manual-echo-name">Nom de l'Écho</label>
            <input
              id="manual-echo-name"
              type="text"
              placeholder="ex. Jue, Mourning Aix..."
              value={manualForm.name}
              onChange={(e) => setManualForm((prev) => ({ ...prev, name: e.target.value }))}
            />
          </div>

          <div className="field">
            <label htmlFor="manual-echo-id">ID (optionnel)</label>
            <input
              id="manual-echo-id"
              type="text"
              placeholder="Auto-généré si vide"
              value={manualForm.id}
              disabled={editingEchoId !== null}
              onChange={(e) => setManualForm((prev) => ({ ...prev, id: e.target.value }))}
            />
          </div>

          <div className="field">
            <label htmlFor="manual-echo-cost">Coût</label>
            <select
              id="manual-echo-cost"
              value={manualForm.cost}
              onChange={(e) => handleManualCostChange(e.target.value as EchoCost)}
            >
              <option value="Cost4">Cost 4</option>
              <option value="Cost3">Cost 3</option>
              <option value="Cost1">Cost 1</option>
            </select>
          </div>

          <div className="field">
            <label htmlFor="manual-echo-sonata">Set Sonata</label>
            {sonataOptions.length > 0 ? (
              <select
                id="manual-echo-sonata"
                value={manualForm.sonataSet}
                onChange={(e) => setManualForm((prev) => ({ ...prev, sonataSet: e.target.value }))}
              >
                {hasCustomSonata && (
                  <option value={manualForm.sonataSet}>{manualForm.sonataSet}</option>
                )}
                {sonataOptions.map((set) => (
                  <option key={set.id} value={set.name}>
                    {set.name}
                  </option>
                ))}
              </select>
            ) : (
              <input
                id="manual-echo-sonata"
                type="text"
                value={manualForm.sonataSet}
                onChange={(e) => setManualForm((prev) => ({ ...prev, sonataSet: e.target.value }))}
              />
            )}
          </div>

          <div className="field">
            <label htmlFor="manual-echo-main-kind">Stat principale</label>
            <select
              id="manual-echo-main-kind"
              value={manualForm.mainStatKey}
              onChange={(e) => handleManualMainStatChange(e.target.value)}
            >
              {MAIN_STAT_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </div>

          <div className="field">
            <label htmlFor="manual-echo-main-val">Valeur stat principale (%)</label>
            <input
              id="manual-echo-main-val"
              type="number"
              step="any"
              value={manualForm.mainStatPct}
              onChange={(e) => setManualForm((prev) => ({ ...prev, mainStatPct: e.target.value }))}
            />
          </div>

          <div className="field field-span-2">
            <label htmlFor="manual-echo-lock">Verrouillé sur Résonateur (optionnel)</label>
            <input
              id="manual-echo-lock"
              type="text"
              placeholder="ex. jinhsi"
              value={manualForm.lockedByResonator}
              onChange={(e) =>
                setManualForm((prev) => ({ ...prev, lockedByResonator: e.target.value }))
              }
            />
          </div>
        </div>

        <div className="manual-substat-slots" data-testid="manual-substat-slots">
          <div className="manual-substat-slots-header">
            <span className="capture-hotkeys-title">Substats (5 slots — paliers 5★ officiels)</span>
            <span className="text-muted">
              Choisissez directement un palier exact Wuthering Waves pour chaque substat
            </span>
          </div>
          {manualForm.substatSlots.map((slot, idx) => {
            const slotNum = idx + 1;
            const flat = slot.kind !== "" && isFlatSubstat(slot.kind);
            const legalOptions = slot.kind !== "" ? SUBSTAT_ROLL_OPTIONS[slot.kind] : [];
            const trimmedVal = slot.value.trim();
            const isOutOfTier =
              slot.kind !== "" && trimmedVal !== "" && !legalOptions.includes(trimmedVal);

            return (
              <div
                key={`substat-slot-${slotNum}`}
                className="manual-substat-row"
                data-testid={`manual-substat-slot-${slotNum}`}
              >
                <div className="field">
                  <label htmlFor={`manual-substat-kind-${slotNum}`}>Substat {slotNum} — Type</label>
                  <select
                    id={`manual-substat-kind-${slotNum}`}
                    value={slot.kind}
                    onChange={(e) =>
                      handleUpdateSubstatSlot(idx, {
                        kind: e.target.value as "" | SubstatKind,
                      })
                    }
                  >
                    <option value="">(Vide)</option>
                    {ALL_SUBSTATS.map((kind) => (
                      <option key={kind} value={kind}>
                        {SUBSTAT_LABELS[kind]}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="field">
                  <label htmlFor={`manual-substat-val-${slotNum}`}>
                    Substat {slotNum} — Valeur ({flat ? "flat" : "%"})
                  </label>
                  <select
                    id={`manual-substat-val-${slotNum}`}
                    value={slot.value}
                    disabled={slot.kind === ""}
                    onChange={(e) => handleUpdateSubstatSlot(idx, { value: e.target.value })}
                  >
                    <option value="">
                      {slot.kind === "" ? "(Sélectionner un type)" : "(Choisir un palier)"}
                    </option>
                    {isOutOfTier && (
                      <option value={slot.value}>
                        {flat ? slot.value : `${slot.value}%`} (actuel — hors palier)
                      </option>
                    )}
                    {legalOptions.map((opt) => (
                      <option key={opt} value={opt}>
                        {flat ? opt : `${opt}%`}
                      </option>
                    ))}
                  </select>
                </div>
              </div>
            );
          })}
        </div>

        {manualError && (
          <div className="error-banner" role="alert">
            <span className="error-code">{manualError.code}</span>
            <span>{manualError.message}</span>
          </div>
        )}

        <div className="form-footer">
          <button type="submit" className="btn btn-primary" disabled={isSavingManual}>
            {isSavingManual
              ? "Enregistrement..."
              : editingEchoId
                ? "Mettre à jour l'écho"
                : "Ajouter l'Écho"}
          </button>
          {isModal && editingEchoId && hasNextIncomplete && onSaveAndNext && (
            <button
              type="button"
              className="btn btn-amber"
              data-testid="save-and-next-echo-btn"
              onClick={() => void saveCurrentEcho(true)}
              disabled={isSavingManual}
            >
              {isSavingManual ? "Enregistrement..." : "Enregistrer & Suivant →"}
            </button>
          )}
          {(editingEchoId || isModal) && (
            <button
              type="button"
              className="btn"
              onClick={handleCancelClick}
              disabled={isSavingManual}
            >
              Annuler
            </button>
          )}
        </div>
      </form>
    </>
  );

  if (isModal) {
    return <div className="echo-modal-content">{formBody}</div>;
  }

  return (
    <section className="card" aria-labelledby="manual-echo-heading">
      {formBody}
    </section>
  );
}
