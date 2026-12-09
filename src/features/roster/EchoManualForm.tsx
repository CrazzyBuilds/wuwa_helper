import { type FormEvent, type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import {
  type Echo,
  type EchoCost,
  type IpcError,
  type ResonatorDefinition,
  type SonataSetDefinition,
  type StaticCatalogResponse,
  type SubstatKind,
  type SubstatRoll,
  parseIpcError,
} from "../../shared/ipc";
import {
  ALL_SUBSTATS,
  type KnownEchoCatalogEntry,
  SUBSTAT_LABELS,
  SUBSTAT_ROLL_OPTIONS,
  formatEchoCost,
  getDefaultMainStatPct,
  getEchoCatalogSuggestions,
  getEchoQuantity,
  getLegalMainStatOptionsForCost,
  inferSonataElement,
  isFlatSubstat,
  isMainStatLegalForCost,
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
  quantity: string;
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
    quantity: "1",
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
  resonatorOptions?: ReadonlyArray<ResonatorDefinition>;
  catalog?: StaticCatalogResponse | null;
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
  resonatorOptions,
  catalog = null,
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
  const [isComboOpen, setIsComboOpen] = useState(false);
  const [comboActiveIndex, setComboActiveIndex] = useState(-1);
  const prevEditingEchoRef = useRef<Echo | null>(null);
  const comboContainerRef = useRef<HTMLDivElement | null>(null);

  const resolvedResonators = useMemo(
    () => resonatorOptions ?? catalog?.resonators ?? [],
    [catalog?.resonators, resonatorOptions],
  );

  const echoSuggestionsSource = useMemo(() => getEchoCatalogSuggestions(catalog), [catalog]);

  useEffect(() => {
    if (editingEcho) {
      setManualError(null);
      const rawMainStatKey = mainStatKeyFromKind(editingEcho.main_stat_kind);
      const isLegal = isMainStatLegalForCost(editingEcho.cost, rawMainStatKey);
      const fallbackDefaults = defaultMainStatForCost(editingEcho.cost);
      const rawLocked = editingEcho.locked_by_resonator?.trim() ?? "";
      const matchedResonator = rawLocked
        ? resolvedResonators.find(
            (res) =>
              res.id.toLowerCase() === rawLocked.toLowerCase() ||
              res.name.toLowerCase() === rawLocked.toLowerCase(),
          )
        : undefined;
      setManualForm({
        id: editingEcho.id,
        name: editingEcho.name,
        cost: editingEcho.cost,
        sonataSet: editingEcho.sonata_set,
        mainStatKey: isLegal ? rawMainStatKey : fallbackDefaults.key,
        mainStatPct: isLegal
          ? (editingEcho.main_stat_value * 100).toFixed(1)
          : fallbackDefaults.pct,
        substatSlots: buildSubstatSlotsFromEcho(editingEcho.substats),
        lockedByResonator: matchedResonator ? matchedResonator.id : rawLocked,
        quantity: String(getEchoQuantity(editingEcho)),
      });
    } else if (prevEditingEchoRef.current !== null) {
      setManualError(null);
      setManualForm(createDefaultManualForm());
    }
    prevEditingEchoRef.current = editingEcho;
  }, [editingEcho, resolvedResonators]);

  const editingEchoId = editingEcho?.id ?? null;
  const editingEchoOriginalName = editingEcho?.name ?? null;

  const legalMainStatOptions = useMemo(
    () => getLegalMainStatOptionsForCost(manualForm.cost),
    [manualForm.cost],
  );

  const filteredEchoSuggestions = useMemo(() => {
    const query = manualForm.name.trim().toLowerCase();
    if (!query) {
      return echoSuggestionsSource.slice(0, 12);
    }
    const prefixMatches: KnownEchoCatalogEntry[] = [];
    const substringMatches: KnownEchoCatalogEntry[] = [];
    for (const entry of echoSuggestionsSource) {
      const lower = entry.name.toLowerCase();
      if (lower.startsWith(query)) {
        prefixMatches.push(entry);
      } else if (lower.includes(query)) {
        substringMatches.push(entry);
      }
    }
    return [...prefixMatches, ...substringMatches].slice(0, 12);
  }, [echoSuggestionsSource, manualForm.name]);

  const showEchoSuggestions = isComboOpen && filteredEchoSuggestions.length > 0;

  const handleSelectCatalogEcho = (entry: KnownEchoCatalogEntry) => {
    setManualForm((prev) => {
      if (editingEchoId !== null) {
        return { ...prev, name: entry.name };
      }

      const defaults = defaultMainStatForCost(entry.cost);
      let nextMainStatKey = defaults.key;
      const nextMainStatPct = defaults.pct;
      if (entry.cost === "Cost3" && entry.defaultSonata) {
        const sonataElem = inferSonataElement(entry.defaultSonata);
        if (sonataElem) {
          nextMainStatKey = `ElementalDmg:${sonataElem}`;
        }
      }

      let nextSonataSet = prev.sonataSet;
      if (entry.defaultSonata) {
        if (sonataOptions.length === 0) {
          nextSonataSet = entry.defaultSonata;
        } else {
          const matched = sonataOptions.find(
            (set) => set.name.toLowerCase() === entry.defaultSonata?.toLowerCase(),
          );
          if (matched) {
            nextSonataSet = matched.name;
          }
        }
      }

      return {
        ...prev,
        name: entry.name,
        cost: entry.cost,
        sonataSet: nextSonataSet,
        mainStatKey: nextMainStatKey,
        mainStatPct: nextMainStatPct,
      };
    });
    setIsComboOpen(false);
    setComboActiveIndex(-1);
  };

  const handleEchoNameKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (!isComboOpen) {
        setIsComboOpen(true);
        setComboActiveIndex(filteredEchoSuggestions.length > 0 ? 0 : -1);
      } else if (filteredEchoSuggestions.length > 0) {
        setComboActiveIndex((prev) => (prev + 1) % filteredEchoSuggestions.length);
      }
      return;
    }

    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (!isComboOpen) {
        setIsComboOpen(true);
        setComboActiveIndex(
          filteredEchoSuggestions.length > 0 ? filteredEchoSuggestions.length - 1 : -1,
        );
      } else if (filteredEchoSuggestions.length > 0) {
        setComboActiveIndex((prev) => (prev <= 0 ? filteredEchoSuggestions.length - 1 : prev - 1));
      }
      return;
    }

    if (event.key === "Enter" && showEchoSuggestions && comboActiveIndex >= 0) {
      const selected = filteredEchoSuggestions[comboActiveIndex];
      if (selected) {
        event.preventDefault();
        handleSelectCatalogEcho(selected);
      }
      return;
    }

    if (event.key === "Escape" && isComboOpen) {
      event.preventDefault();
      event.stopPropagation();
      setIsComboOpen(false);
      setComboActiveIndex(-1);
    }
  };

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
    setManualForm((prev) => {
      const defaultPct = getDefaultMainStatPct(prev.cost, key);
      return {
        ...prev,
        mainStatKey: key,
        mainStatPct: defaultPct !== undefined ? defaultPct.toFixed(1) : prev.mainStatPct,
      };
    });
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
    if (!isMainStatLegalForCost(manualForm.cost, manualForm.mainStatKey)) {
      setManualError({
        code: "INVALID_INPUT",
        message: `La stat principale sélectionnée n'est pas valide pour un Écho ${formatEchoCost(manualForm.cost)}.`,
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

    const rawQuantity = manualForm.quantity.trim();
    const parsedQuantity = rawQuantity === "" ? 1 : Number(rawQuantity);
    if (!Number.isInteger(parsedQuantity) || parsedQuantity < 1 || parsedQuantity > 999) {
      setManualError({
        code: "INVALID_INPUT",
        message: "La quantité (stack) doit être un entier compris entre 1 et 999.",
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
      quantity: parsedQuantity,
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
          setManualForm((prev) => ({ ...prev, id: "", name: "", quantity: "1" }));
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

  const hasLegacyLockedResonator =
    manualForm.lockedByResonator.trim() !== "" &&
    !resolvedResonators.some((res) => res.id === manualForm.lockedByResonator);

  const hasFilledSubstats = manualForm.substatSlots.some((slot) => {
    const trimmed = slot.value.trim();
    if (!slot.kind || !trimmed) {
      return false;
    }
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) && parsed > 0;
  });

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
          <div className="field echo-combobox" ref={comboContainerRef}>
            <label htmlFor="manual-echo-name">Nom de l'Écho</label>
            <input
              id="manual-echo-name"
              type="text"
              role="combobox"
              aria-expanded={showEchoSuggestions}
              aria-autocomplete="list"
              aria-controls="manual-echo-name-listbox"
              aria-activedescendant={
                showEchoSuggestions && comboActiveIndex >= 0
                  ? `manual-echo-name-option-${comboActiveIndex}`
                  : undefined
              }
              autoComplete="off"
              placeholder="ex. Jue, Nightmare: Tambourinist..."
              value={manualForm.name}
              onFocus={() => setIsComboOpen(true)}
              onBlur={(event) => {
                const nextFocused = event.relatedTarget as Node | null;
                if (!nextFocused || !comboContainerRef.current?.contains(nextFocused)) {
                  setIsComboOpen(false);
                  setComboActiveIndex(-1);
                }
              }}
              onKeyDown={handleEchoNameKeyDown}
              onChange={(e) => {
                setManualForm((prev) => ({ ...prev, name: e.target.value }));
                setIsComboOpen(true);
                setComboActiveIndex(-1);
              }}
            />
            {showEchoSuggestions && (
              <div
                id="manual-echo-name-listbox"
                // biome-ignore lint/a11y/useSemanticElements: WAI-ARIA searchable combobox popup requires custom listbox.
                role="listbox"
                tabIndex={-1}
                aria-label="Suggestions d'Échos WuWa"
                className="echo-combobox-list"
                data-testid="echo-name-combobox-list"
              >
                {filteredEchoSuggestions.map((entry, idx) => {
                  const isActive = idx === comboActiveIndex;
                  return (
                    <button
                      key={entry.name}
                      id={`manual-echo-name-option-${idx}`}
                      type="button"
                      // biome-ignore lint/a11y/useSemanticElements: WAI-ARIA searchable combobox option button.
                      role="option"
                      tabIndex={-1}
                      aria-selected={isActive}
                      className={`echo-combobox-option ${isActive ? "echo-combobox-option--active" : ""}`}
                      onMouseDown={(event) => {
                        event.preventDefault();
                        handleSelectCatalogEcho(entry);
                      }}
                    >
                      <span className="echo-combobox-option-name">{entry.name}</span>
                      <span className="echo-combobox-option-meta">
                        <span className={`badge-cost badge-${entry.cost.toLowerCase()}`}>
                          {formatEchoCost(entry.cost)}
                        </span>
                        {entry.defaultSonata && (
                          <span className="text-muted">{entry.defaultSonata}</span>
                        )}
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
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
              {legalMainStatOptions.map((option) => (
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
            <select
              id="manual-echo-lock"
              value={manualForm.lockedByResonator}
              onChange={(e) =>
                setManualForm((prev) => ({ ...prev, lockedByResonator: e.target.value }))
              }
            >
              <option value="">Non équipé</option>
              {hasLegacyLockedResonator && (
                <option value={manualForm.lockedByResonator}>
                  {manualForm.lockedByResonator} (actuel)
                </option>
              )}
              {resolvedResonators.map((res) => (
                <option key={res.id} value={res.id}>
                  {res.name} ({res.element})
                </option>
              ))}
            </select>
          </div>

          <div className="field">
            <label htmlFor="manual-echo-quantity">Quantité (stack)</label>
            <input
              id="manual-echo-quantity"
              type="number"
              min={1}
              max={999}
              step={1}
              data-testid="echo-quantity-input"
              value={manualForm.quantity}
              onChange={(e) => setManualForm((prev) => ({ ...prev, quantity: e.target.value }))}
            />
            {!hasFilledSubstats && (
              <span className="field-hint text-muted" data-testid="echo-quantity-hint">
                Stack +0 (ex: Owned: 4)
              </span>
            )}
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
