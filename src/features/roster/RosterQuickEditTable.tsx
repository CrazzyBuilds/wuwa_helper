import { useMemo, useState } from "react";
import {
  type IpcError,
  type SavedResonatorBuild,
  type StaticCatalogResponse,
  parseIpcError,
} from "../../shared/ipc";
import { filterWeaponsForResonator, getElementToneClass } from "../../shared/wuwaHelpers";

export interface RosterQuickEditTableProps {
  builds: SavedResonatorBuild[];
  catalog: StaticCatalogResponse | null;
  onSaveBuild: (build: SavedResonatorBuild) => Promise<void>;
}

interface RowDraft {
  level: string;
  sequenceNode: number;
  weaponId: string;
  weaponLevel: string;
  weaponRank: number;
  forteLevels: [string, string, string, string, string];
  forteBonusNodes: string;
}

const SEQUENCE_NODES = [0, 1, 2, 3, 4, 5, 6] as const;
const WEAPON_RANKS = [1, 2, 3, 4, 5] as const;
const FORTE_SHORT_LABELS = ["NA", "Skill", "Forte", "Lib", "Intro"] as const;

function clampInt(raw: string, min: number, max: number, fallback: number): number {
  const trimmed = raw.trim();
  if (!trimmed) {
    return fallback;
  }
  const parsed = Number(trimmed);
  if (!Number.isFinite(parsed)) {
    return fallback;
  }
  return Math.min(max, Math.max(min, Math.round(parsed)));
}

function buildToDraft(build: SavedResonatorBuild): RowDraft {
  const fl = build.forte_levels;
  return {
    level: String(build.level),
    sequenceNode: build.sequence_node,
    weaponId: build.weapon_id ?? "",
    weaponLevel: String(build.weapon_level ?? 90),
    weaponRank: build.weapon_rank || 1,
    forteLevels:
      fl && fl.length === 5
        ? [String(fl[0]), String(fl[1]), String(fl[2]), String(fl[3]), String(fl[4])]
        : ["1", "1", "1", "1", "1"],
    forteBonusNodes: String(build.forte_bonus_nodes_unlocked ?? 0),
  };
}

function isDraftDirty(build: SavedResonatorBuild, draft: RowDraft): boolean {
  const base = buildToDraft(build);
  const baseLevel = clampInt(base.level, 1, 90, build.level);
  const draftLevel = clampInt(draft.level, 1, 90, build.level);
  if (draftLevel !== baseLevel) {
    return true;
  }
  if (draft.sequenceNode !== base.sequenceNode) {
    return true;
  }
  if (draft.weaponId !== base.weaponId) {
    return true;
  }
  if (draft.weaponId) {
    const baseWeaponLv = clampInt(base.weaponLevel, 1, 90, 90);
    const draftWeaponLv = clampInt(draft.weaponLevel, 1, 90, 90);
    if (draftWeaponLv !== baseWeaponLv || draft.weaponRank !== base.weaponRank) {
      return true;
    }
  }
  for (let i = 0; i < 5; i += 1) {
    const baseForte = clampInt(base.forteLevels[i], 1, 10, 1);
    const draftForte = clampInt(draft.forteLevels[i], 1, 10, 1);
    if (draftForte !== baseForte) {
      return true;
    }
  }
  const baseNodes = clampInt(base.forteBonusNodes, 0, 10, 0);
  const draftNodes = clampInt(draft.forteBonusNodes, 0, 10, 0);
  return draftNodes !== baseNodes;
}

export function RosterQuickEditTable({ builds, catalog, onSaveBuild }: RosterQuickEditTableProps) {
  const resonators = catalog?.resonators ?? [];
  const weapons = catalog?.weapons ?? [];

  const resonatorById = useMemo(
    () => new Map(resonators.map((res) => [res.id, res])),
    [resonators],
  );
  const weaponById = useMemo(() => new Map(weapons.map((w) => [w.id, w])), [weapons]);

  const [draftsById, setDraftsById] = useState<Record<string, RowDraft>>({});
  const [savingRowId, setSavingRowId] = useState<string | null>(null);
  const [savedRowIds, setSavedRowIds] = useState<Record<string, boolean>>({});
  const [rowError, setRowError] = useState<IpcError | null>(null);

  const getDraft = (build: SavedResonatorBuild): RowDraft =>
    draftsById[build.id] ?? buildToDraft(build);

  const updateDraft = (build: SavedResonatorBuild, updater: (prev: RowDraft) => RowDraft) => {
    setRowError(null);
    setSavedRowIds((prev) => {
      if (!prev[build.id]) {
        return prev;
      }
      const next = { ...prev };
      delete next[build.id];
      return next;
    });
    setDraftsById((prev) => {
      const current = prev[build.id] ?? buildToDraft(build);
      return {
        ...prev,
        [build.id]: updater(current),
      };
    });
  };

  const handleSaveRow = async (build: SavedResonatorBuild) => {
    const draft = getDraft(build);
    const hasWeapon = Boolean(draft.weaponId);
    const nextForteLevels: [number, number, number, number, number] = [
      clampInt(draft.forteLevels[0], 1, 10, 1),
      clampInt(draft.forteLevels[1], 1, 10, 1),
      clampInt(draft.forteLevels[2], 1, 10, 1),
      clampInt(draft.forteLevels[3], 1, 10, 1),
      clampInt(draft.forteLevels[4], 1, 10, 1),
    ];

    const updated: SavedResonatorBuild = {
      ...build,
      level: clampInt(draft.level, 1, 90, build.level),
      sequence_node: Math.min(6, Math.max(0, Math.round(draft.sequenceNode))),
      weapon_id: hasWeapon ? draft.weaponId : null,
      weapon_level: hasWeapon
        ? clampInt(draft.weaponLevel, 1, 90, build.weapon_level ?? 90)
        : (build.weapon_level ?? 90),
      weapon_rank: hasWeapon
        ? Math.min(5, Math.max(1, Math.round(draft.weaponRank)))
        : build.weapon_rank || 1,
      forte_levels: nextForteLevels,
      forte_bonus_nodes_unlocked: clampInt(
        draft.forteBonusNodes,
        0,
        10,
        build.forte_bonus_nodes_unlocked ?? 0,
      ),
      updated_at: new Date().toISOString(),
    };

    setRowError(null);
    setSavingRowId(build.id);
    try {
      await onSaveBuild(updated);
      setDraftsById((prev) => {
        const next = { ...prev };
        delete next[build.id];
        return next;
      });
      setSavedRowIds((prev) => ({ ...prev, [build.id]: true }));
    } catch (err) {
      setRowError(parseIpcError(err));
    } finally {
      setSavingRowId(null);
    }
  };

  return (
    <div className="quick-edit-container" data-testid="roster-quick-edit-container">
      {rowError && (
        <div className="error-banner field-spaced" role="alert" data-testid="quick-edit-error">
          <span className="error-code">{rowError.code}</span>
          <span>{rowError.message}</span>
        </div>
      )}

      <div className="quick-edit-table-wrap">
        <table className="echo-table quick-edit-table" data-testid="roster-quick-edit-table">
          <thead>
            <tr>
              <th>Résonateur</th>
              <th>Lv</th>
              <th>Séq.</th>
              <th>Arme · Lv · R</th>
              <th>Forte (NA / Skill / Forte / Lib / Intro)</th>
              <th>Nœuds</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            {builds.map((build) => {
              const resDef = resonatorById.get(build.resonator_id);
              const resonatorName = resDef?.name ?? build.resonator_id;
              const compatibleWeapons = filterWeaponsForResonator(weapons, resDef);
              const draft = getDraft(build);
              const dirty = isDraftDirty(build, draft);
              const isSaving = savingRowId === build.id;
              const isSaved = Boolean(savedRowIds[build.id]) && !dirty;
              const hasWeapon = Boolean(draft.weaponId);

              const currentWeaponMissingFromList =
                draft.weaponId && !compatibleWeapons.some((w) => w.id === draft.weaponId);
              const currentWeaponDef = draft.weaponId ? weaponById.get(draft.weaponId) : undefined;

              return (
                <tr
                  key={build.id}
                  className={`echo-row quick-edit-row ${dirty ? "quick-edit-row--dirty" : ""}`}
                  data-testid={`quick-edit-row-${build.resonator_id}`}
                >
                  <td className="quick-edit-name-cell">
                    <div className="quick-edit-identity">
                      <strong>{resonatorName}</strong>
                      {resDef && (
                        <span className={`elem-badge ${getElementToneClass(resDef.element)}`}>
                          {resDef.element}
                        </span>
                      )}
                    </div>
                  </td>

                  <td>
                    <input
                      type="number"
                      min={1}
                      max={90}
                      className="quick-edit-input quick-edit-input-sm"
                      aria-label={`Niveau ${resonatorName}`}
                      data-testid={`quick-edit-level-${build.resonator_id}`}
                      value={draft.level}
                      onChange={(e) =>
                        updateDraft(build, (prev) => ({ ...prev, level: e.target.value }))
                      }
                    />
                  </td>

                  <td>
                    <select
                      className="quick-edit-select quick-edit-select-xs"
                      aria-label={`Séquence ${resonatorName}`}
                      data-testid={`quick-edit-seq-${build.resonator_id}`}
                      value={draft.sequenceNode}
                      onChange={(e) =>
                        updateDraft(build, (prev) => ({
                          ...prev,
                          sequenceNode: Number(e.target.value),
                        }))
                      }
                    >
                      {SEQUENCE_NODES.map((node) => (
                        <option key={node} value={node}>
                          S{node}
                        </option>
                      ))}
                    </select>
                  </td>

                  <td>
                    <div className="quick-edit-weapon-group">
                      <select
                        className="quick-edit-select quick-edit-weapon-select"
                        aria-label={`Arme ${resonatorName}`}
                        data-testid={`quick-edit-weapon-${build.resonator_id}`}
                        value={draft.weaponId}
                        onChange={(e) =>
                          updateDraft(build, (prev) => ({ ...prev, weaponId: e.target.value }))
                        }
                      >
                        <option value="">Aucune / Non scannée</option>
                        {currentWeaponMissingFromList && (
                          <option value={draft.weaponId}>
                            {currentWeaponDef?.name ?? draft.weaponId}
                          </option>
                        )}
                        {compatibleWeapons.map((weapon) => (
                          <option key={weapon.id} value={weapon.id}>
                            {weapon.name}
                          </option>
                        ))}
                      </select>

                      <input
                        type="number"
                        min={1}
                        max={90}
                        disabled={!hasWeapon}
                        className="quick-edit-input quick-edit-input-sm"
                        aria-label={`Niveau arme ${resonatorName}`}
                        data-testid={`quick-edit-weapon-level-${build.resonator_id}`}
                        title="Niveau d'arme (1–90)"
                        value={draft.weaponLevel}
                        onChange={(e) =>
                          updateDraft(build, (prev) => ({ ...prev, weaponLevel: e.target.value }))
                        }
                      />

                      <select
                        disabled={!hasWeapon}
                        className="quick-edit-select quick-edit-select-xs"
                        aria-label={`Rang arme ${resonatorName}`}
                        data-testid={`quick-edit-weapon-rank-${build.resonator_id}`}
                        title="Rang d'arme (R1–R5)"
                        value={draft.weaponRank}
                        onChange={(e) =>
                          updateDraft(build, (prev) => ({
                            ...prev,
                            weaponRank: Number(e.target.value),
                          }))
                        }
                      >
                        {WEAPON_RANKS.map((rank) => (
                          <option key={rank} value={rank}>
                            R{rank}
                          </option>
                        ))}
                      </select>
                    </div>
                  </td>

                  <td>
                    <div className="quick-edit-forte-group">
                      {FORTE_SHORT_LABELS.map((shortLabel, idx) => (
                        <input
                          key={shortLabel}
                          type="number"
                          min={1}
                          max={10}
                          className="quick-edit-input quick-edit-input-xs"
                          aria-label={`Forte ${shortLabel} ${resonatorName}`}
                          data-testid={`quick-edit-forte-${idx}-${build.resonator_id}`}
                          title={`${shortLabel} (1–10)`}
                          value={draft.forteLevels[idx]}
                          onChange={(e) => {
                            const nextVal = e.target.value;
                            updateDraft(build, (prev) => {
                              const nextForte: [string, string, string, string, string] = [
                                ...prev.forteLevels,
                              ];
                              nextForte[idx] = nextVal;
                              return { ...prev, forteLevels: nextForte };
                            });
                          }}
                        />
                      ))}
                    </div>
                  </td>

                  <td>
                    <input
                      type="number"
                      min={0}
                      max={10}
                      className="quick-edit-input quick-edit-input-xs"
                      aria-label={`Nœuds ${resonatorName}`}
                      data-testid={`quick-edit-nodes-${build.resonator_id}`}
                      title="Nœuds bonus Forte (0–10)"
                      value={draft.forteBonusNodes}
                      onChange={(e) =>
                        updateDraft(build, (prev) => ({
                          ...prev,
                          forteBonusNodes: e.target.value,
                        }))
                      }
                    />
                  </td>

                  <td className="quick-edit-action-cell">
                    <div className="quick-edit-action-stack">
                      <button
                        type="button"
                        className={`btn btn-sm ${dirty ? "btn-primary" : ""}`}
                        data-testid={`quick-edit-save-${build.resonator_id}`}
                        disabled={isSaving}
                        onClick={() => void handleSaveRow(build)}
                      >
                        {isSaving ? "..." : "Enregistrer"}
                      </button>
                      {isSaved && (
                        <span
                          className="quick-edit-saved-pill"
                          data-testid={`quick-edit-saved-${build.resonator_id}`}
                        >
                          Enregistré ✓
                        </span>
                      )}
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
