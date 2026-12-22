// LAYOUT > AHRS / HUD > "Angle of attack gauge": the angles where the gauge's color zones start
// (green, yellow, red; blue below green). Saved only when they go up, so the gauge always has
// valid zones; the HUD preview next to it shows the result straight away.
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { AOA_ZONES_KEY, type AoaZones, DEFAULT_AOA_ZONES, getAoaZones, resetAoaZones, setAoaZones, validAoaZones } from "../panels/hud/aoaZones";
import "./layout.css";

/** "Green: enter a number of degrees." */
function notANumber(k: keyof AoaZones): string {
  if (k === "green") return t`Green: enter a number of degrees.`;
  if (k === "yellow") return t`Yellow: enter a number of degrees.`;
  return t`Red: enter a number of degrees.`;
}

// Labels and hints are getters: read when shown, in the language of the moment.
const ROWS: { key: keyof AoaZones; label: string; color: string; hint: string }[] = [
  {
    key: "red",
    get label() {
      return t`Red from`;
    },
    color: "#ff0000",
    get hint() {
      return t`The critical angle of attack: red at and above it (the gauge's caption turns red too)`;
    },
  },
  {
    key: "yellow",
    get label() {
      return t`Yellow from`;
    },
    color: "#ffff00",
    get hint() {
      return t`Yellow from this angle up to red`;
    },
  },
  {
    key: "green",
    get label() {
      return t`Green from`;
    },
    color: "#008000",
    get hint() {
      return t`Green from this angle up to yellow; blue below it`;
    },
  },
];

export function AoaZonesEditor() {
  useSetting(AOA_ZONES_KEY, {}); // re-render on change
  const saved = getAoaZones();
  /** What is being typed, per field, until it's committed. */
  const [draft, setDraft] = useState<Partial<Record<keyof AoaZones, string>>>({});
  const [error, setError] = useState<string | null>(null);
  const isDefault = (Object.keys(DEFAULT_AOA_ZONES) as (keyof AoaZones)[]).every((k) => saved[k] === DEFAULT_AOA_ZONES[k]);
  /** Typed but not saved (differs from what the gauge uses). */
  const pending = (k: keyof AoaZones) => draft[k] !== undefined && Number(draft[k]!.replace(",", ".")) !== saved[k];

  /** Check all three boxes together (what is typed, else what is saved): when they go up, save
   *  them all. So typing red 13 while yellow is still 15.6 waits, and is saved as soon as yellow
   *  is lowered, instead of being dropped while the box still shows 13. */
  const commit = (next: Partial<Record<keyof AoaZones, string>> = draft) => {
    const keys = Object.keys(DEFAULT_AOA_ZONES) as (keyof AoaZones)[];
    if (!keys.some((k) => next[k] !== undefined)) return;
    const z = {} as AoaZones;
    for (const k of keys) {
      const text = next[k] ?? String(saved[k]);
      const n = Number(text.trim().replace(",", "."));
      if (text.trim() === "" || !Number.isFinite(n)) {
        setError(notANumber(k));
        return;
      }
      z[k] = n;
    }
    if (!validAoaZones(z)) {
      const { green, yellow, red } = z;
      setError(z.yellow <= z.green ? t`Yellow (${yellow}°) must be above green (${green}°).` : t`Red (${red}°) must be above yellow (${yellow}°).`);
      return;
    }
    setAoaZones(z);
    setDraft({});
    setError(null);
  };

  return (
    <details className="horizon-section" open>
      <summary>
        <Trans>Angle of attack gauge</Trans>
      </summary>
      <div className="horizon-body">
        <div className="muted small">
          <Trans>Where each color starts on the AOA gauge. Defaults are Mission Planner's (green 0°, yellow 15.6°, red 25°).</Trans>
        </div>
        {ROWS.map((r) => {
          const uses = saved[r.key];
          return (
            <label key={r.key} className="color-row aoa-row" title={r.hint}>
              <span className="aoa-swatch" style={{ background: r.color }} />
              <span className="aoa-label">{r.label}</span>
              <input
                type="text"
                inputMode="decimal"
                className={`num aoa-input ${pending(r.key) && error ? "bad" : ""}`}
                title={pending(r.key) && error ? t`Not saved: the gauge still uses ${uses}°` : r.hint}
                value={draft[r.key] ?? String(saved[r.key])}
                onChange={(e) => setDraft({ ...draft, [r.key]: e.target.value })}
                onBlur={() => commit()}
                onKeyDown={(e) => {
                  if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                  if (e.key === "Escape") {
                    const { [r.key]: _, ...rest } = draft;
                    setDraft(rest);
                    if (!Object.keys(rest).length) setError(null);
                  }
                }}
              />
              °
              {pending(r.key) && error && (
                <span className="small aoa-unsaved">
                  <Trans>uses {uses}°</Trans>
                </span>
              )}
            </label>
          );
        })}
        <label className="color-row aoa-row" title={t`Below the green angle`}>
          <span className="aoa-swatch" style={{ background: "#0000ff" }} />
          <span className="aoa-label">
            <Trans>Blue below</Trans>
          </span>
          <span className="muted">{saved.green}°</span>
        </label>
        {error && <div className="small aoa-error">{error}</div>}
        <button
          disabled={isDefault}
          onClick={() => {
            resetAoaZones();
            setDraft({});
            setError(null);
          }}
          title={t`Back to Mission Planner's angles (0°, 15.6°, 25°)`}
        >
          <Trans>Default angles</Trans>
        </button>
      </div>
    </details>
  );
}
