import { type FormEvent, useState } from "react";
import {
  type DamageResult,
  type DirectHitInput,
  type IpcError,
  computeDirectDamage,
  parseIpcError,
} from "../../shared/ipc";

export interface DamagePreviewProps {
  onCompute?: (input: DirectHitInput) => Promise<DamageResult>;
}

interface DamageFormState {
  attackerLevel: string;
  totalScalingStat: string;
  skillMultiplierPct: string;
  dmgBonusPct: string;
  amplificationPct: string;
  critRatePct: string;
  critDmgPct: string;
  enemyLevel: string;
  baseResPct: string;
  defIgnorePct: string;
}

const DEFAULT_FORM: DamageFormState = {
  attackerLevel: "90",
  totalScalingStat: "2400",
  skillMultiplierPct: "250",
  dmgBonusPct: "60",
  amplificationPct: "20",
  critRatePct: "75",
  critDmgPct: "260",
  enemyLevel: "100",
  baseResPct: "10",
  defIgnorePct: "0",
};

const FIELD_LABELS: Record<keyof DamageFormState, string> = {
  attackerLevel: "Attacker Level",
  totalScalingStat: "Total Scaling Stat",
  skillMultiplierPct: "Skill Multiplier %",
  dmgBonusPct: "DMG Bonus %",
  amplificationPct: "Amplification %",
  critRatePct: "Crit Rate %",
  critDmgPct: "Crit DMG %",
  enemyLevel: "Enemy Level",
  baseResPct: "Base RES %",
  defIgnorePct: "DEF Ignore %",
};

const FIELD_ORDER: ReadonlyArray<keyof DamageFormState> = [
  "attackerLevel",
  "totalScalingStat",
  "skillMultiplierPct",
  "dmgBonusPct",
  "amplificationPct",
  "critRatePct",
  "critDmgPct",
  "enemyLevel",
  "baseResPct",
  "defIgnorePct",
];

function formatDamage(value: number): string {
  return value.toLocaleString("en-US", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

function parseFormValues(
  form: DamageFormState,
): { ok: true; values: Record<keyof DamageFormState, number> } | { ok: false; error: IpcError } {
  const values = {} as Record<keyof DamageFormState, number>;
  for (const key of FIELD_ORDER) {
    const trimmed = form[key].trim();
    const parsed = Number(trimmed);
    if (trimmed === "" || !Number.isFinite(parsed)) {
      return {
        ok: false,
        error: {
          code: "INVALID_INPUT",
          message: `Please enter a valid number for ${FIELD_LABELS[key]}.`,
        },
      };
    }
    values[key] = parsed;
  }
  return { ok: true, values };
}

export function DamagePreview({ onCompute = computeDirectDamage }: DamagePreviewProps) {
  const [form, setForm] = useState<DamageFormState>(DEFAULT_FORM);
  const [result, setResult] = useState<DamageResult | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [isComputing, setIsComputing] = useState(false);

  const updateField = (key: keyof DamageFormState, value: string) => {
    setForm((prev) => ({ ...prev, [key]: value }));
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError(null);

    const parsed = parseFormValues(form);
    if (!parsed.ok) {
      setResult(null);
      setError(parsed.error);
      return;
    }

    const v = parsed.values;
    const payload: DirectHitInput = {
      attacker_level: Math.trunc(v.attackerLevel),
      total_scaling_stat: v.totalScalingStat,
      skill_multiplier: v.skillMultiplierPct / 100,
      flat_damage_bonus: 0,
      elemental_dmg_bonus: v.dmgBonusPct / 100,
      skill_type_dmg_bonus: 0,
      amplification_bonus: v.amplificationPct / 100,
      crit_rate: v.critRatePct / 100,
      crit_dmg_multiplier: v.critDmgPct / 100,
      enemy: {
        level: Math.trunc(v.enemyLevel),
        base_resistance: v.baseResPct / 100,
        resistance_shred: 0,
        def_ignore: v.defIgnorePct / 100,
        def_reduction: 0,
      },
    };

    setIsComputing(true);
    try {
      const computed = await onCompute(payload);
      setResult(computed);
    } catch (err) {
      setResult(null);
      setError(parseIpcError(err));
    } finally {
      setIsComputing(false);
    }
  };

  return (
    <section className="card" aria-labelledby="damage-preview-heading">
      <h2 id="damage-preview-heading" className="card-title">
        Direct Hit Damage Calculator
      </h2>
      <p className="card-description">
        Deterministic Wuthering Waves damage pipeline evaluated in the Rust core engine via typed
        Tauri IPC.
      </p>

      <form onSubmit={handleSubmit}>
        <div className="form-grid">
          <div className="field">
            <label htmlFor="attacker-level">Attacker Level</label>
            <input
              id="attacker-level"
              type="number"
              step="1"
              value={form.attackerLevel}
              onChange={(e) => updateField("attackerLevel", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="total-scaling-stat">Total Scaling Stat</label>
            <input
              id="total-scaling-stat"
              type="number"
              step="any"
              value={form.totalScalingStat}
              onChange={(e) => updateField("totalScalingStat", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="skill-multiplier">Skill Multiplier %</label>
            <input
              id="skill-multiplier"
              type="number"
              step="any"
              value={form.skillMultiplierPct}
              onChange={(e) => updateField("skillMultiplierPct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="dmg-bonus">DMG Bonus %</label>
            <input
              id="dmg-bonus"
              type="number"
              step="any"
              value={form.dmgBonusPct}
              onChange={(e) => updateField("dmgBonusPct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="amplification">Amplification %</label>
            <input
              id="amplification"
              type="number"
              step="any"
              value={form.amplificationPct}
              onChange={(e) => updateField("amplificationPct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="crit-rate">Crit Rate %</label>
            <input
              id="crit-rate"
              type="number"
              step="any"
              value={form.critRatePct}
              onChange={(e) => updateField("critRatePct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="crit-dmg">Crit DMG %</label>
            <input
              id="crit-dmg"
              type="number"
              step="any"
              value={form.critDmgPct}
              onChange={(e) => updateField("critDmgPct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="enemy-level">Enemy Level</label>
            <input
              id="enemy-level"
              type="number"
              step="1"
              value={form.enemyLevel}
              onChange={(e) => updateField("enemyLevel", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="base-res">Base RES %</label>
            <input
              id="base-res"
              type="number"
              step="any"
              value={form.baseResPct}
              onChange={(e) => updateField("baseResPct", e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="def-ignore">DEF Ignore %</label>
            <input
              id="def-ignore"
              type="number"
              step="any"
              value={form.defIgnorePct}
              onChange={(e) => updateField("defIgnorePct", e.target.value)}
            />
          </div>
        </div>

        <div className="form-footer">
          <button type="submit" className="btn btn-primary" disabled={isComputing}>
            {isComputing ? "Calculating..." : "Calculate Damage"}
          </button>
        </div>
      </form>

      {error && (
        <div className="error-banner" role="alert">
          <span className="error-code">{error.code}</span>
          <span>{error.message}</span>
        </div>
      )}

      {result && (
        <div className="result-grid" aria-live="polite">
          <div className="result-tile">
            <div className="result-label">Non-Crit</div>
            <div className="result-value" data-testid="result-non-crit">
              {formatDamage(result.non_crit)}
            </div>
          </div>
          <div className="result-tile">
            <div className="result-label">Crit</div>
            <div className="result-value" data-testid="result-crit">
              {formatDamage(result.crit)}
            </div>
          </div>
          <div className="result-tile">
            <div className="result-label">Average</div>
            <div className="result-value" data-testid="result-average">
              {formatDamage(result.average)}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
