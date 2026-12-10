// LAYOUT > AHRS / HUD > "Angle of attack gauge": the angles where the gauge's color zones start
// (green, yellow, red; blue below green). Saved only when they go up, so the gauge always has
// valid zones; the HUD preview next to it shows the result straight away.
import { useState } from "react";
import { useSetting } from "../core/settings";
import {
  AOA_ZONES_KEY, type AoaZones, DEFAULT_AOA_ZONES, getAoaZones, resetAoaZones, setAoaZones, validAoaZones,
} from "../panels/hud/aoaZones";
import "./layout.css";

const LABEL: Record<keyof AoaZones, string> = { green: "Green", yellow: "Yellow", red: "Red" };

const ROWS: { key: keyof AoaZones; label: string; color: string; hint: string }[] = [
  { key: "red", label: "Red from", color: "#ff0000", hint: "The critical angle of attack: red at and above it (the gauge's caption turns red too)" },
  { key: "yellow", label: "Yellow from", color: "#ffff00", hint: "Yellow from this angle up to red" },
  { key: "green", label: "Green from", color: "#008000", hint: "Green from this angle up to yellow; blue below it" },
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
        setError(`${LABEL[k]}: enter a number of degrees.`);
        return;
      }
      z[k] = n;
    }
    if (!validAoaZones(z)) {
      setError(
        z.yellow <= z.green
          ? `Yellow (${z.yellow}°) must be above green (${z.green}°).`
          : `Red (${z.red}°) must be above yellow (${z.yellow}°).`,
      );
      return;
    }
    setAoaZones(z);
    setDraft({});
    setError(null);
  };

  return (
    <details className="horizon-section" open>
      <summary>Angle of attack gauge</summary>
      <div className="horizon-body">
        <div className="muted small">
          Where each color starts on the AOA gauge. Defaults are Mission Planner's (green 0°, yellow 15.6°, red 25°).
        </div>
        {ROWS.map((r) => (
          <label key={r.key} className="color-row aoa-row" title={r.hint}>
            <span className="aoa-swatch" style={{ background: r.color }} />
            <span className="aoa-label">{r.label}</span>
            <input
              type="text"
              inputMode="decimal"
              className={`num aoa-input ${pending(r.key) && error ? "bad" : ""}`}
              title={pending(r.key) && error ? `Not saved: the gauge still uses ${saved[r.key]}°` : r.hint}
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
            {pending(r.key) && error && <span className="small aoa-unsaved">uses {saved[r.key]}°</span>}
          </label>
        ))}
        <label className="color-row aoa-row" title="Below the green angle">
          <span className="aoa-swatch" style={{ background: "#0000ff" }} />
          <span className="aoa-label">Blue below</span>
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
          title="Back to Mission Planner's angles (0°, 15.6°, 25°)"
        >
          Default angles
        </button>
      </div>
    </details>
  );
}
