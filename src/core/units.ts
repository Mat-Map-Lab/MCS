// Display units, chosen per quantity on SYSTEM > Settings. Everything inside MCS (telemetry, the
// mission / fence / rally documents, files, what is sent to the vehicle) stays SI: meters, m/s.
// Conversion happens only where a value is shown or typed in. Parameters are never converted.
import { getSetting, setSetting, subscribeSetting, useSetting } from "./settings";

/** alt: altitudes. dist: distances along the ground (to WP / home, legs, measure).
 *  short: radii and other short lengths (loiter / accept / fence radius, crosstrack).
 *  The list is Rust's (readouts.rs `Quantity`). */
export type { Quantity } from "./generated/Quantity";
import type { Quantity } from "./generated/Quantity";

interface UnitDef {
  id: string;
  label: string;
  /** Name in menus. */
  name: string;
  /** display = SI * factor */
  factor: number;
  /** Extra decimals over a quantity's usual precision (miles and nautical miles need them). */
  extraDecimals?: number;
}

// Exact definitions (international foot / mile, nautical mile), so a typed 300 ft is 91.44 m.
const FT = 1 / 0.3048;
const MI = 1609.344;
const NM = 1852;

export const UNIT_CHOICES: Record<Quantity, UnitDef[]> = {
  speed: [
    { id: "m/s", label: "m/s", name: "Meters per second (m/s)", factor: 1 },
    { id: "kph", label: "kph", name: "Kilometers per hour (kph)", factor: 3.6 },
    { id: "mph", label: "mph", name: "Miles per hour (mph)", factor: 3600 / MI },
    { id: "kts", label: "kts", name: "Knots (kts)", factor: 3600 / NM },
  ],
  alt: [
    { id: "m", label: "m", name: "Meters (m)", factor: 1 },
    { id: "ft", label: "ft", name: "Feet (ft)", factor: FT },
  ],
  dist: [
    { id: "m", label: "m", name: "Meters (m)", factor: 1 },
    { id: "ft", label: "ft", name: "Feet (ft)", factor: FT },
    { id: "mi", label: "mi", name: "Statute miles (mi, 5280 ft)", factor: 1 / MI, extraDecimals: 2 },
    { id: "nm", label: "nm", name: "Nautical miles (nm, 1852 m)", factor: 1 / NM, extraDecimals: 2 },
  ],
  short: [
    { id: "m", label: "m", name: "Meters (m)", factor: 1 },
    { id: "ft", label: "ft", name: "Feet (ft)", factor: FT },
  ],
  vspeed: [
    { id: "m/s", label: "m/s", name: "Meters per second (m/s)", factor: 1 },
    { id: "ft/min", label: "ft/min", name: "Feet per minute (ft/min)", factor: FT * 60, extraDecimals: -1 },
    { id: "ft/s", label: "ft/s", name: "Feet per second (ft/s)", factor: FT },
  ],
};

/** The chosen unit id for each quantity. */
export type Units = Record<Quantity, string>;

export const METRIC: Units = { speed: "m/s", alt: "m", dist: "m", short: "m", vspeed: "m/s" };

/** Old single "units" setting (metric / aviation / imperial), for people upgrading. */
const PRESETS: Record<string, Units> = {
  metric: METRIC,
  aviation: { speed: "kts", alt: "ft", dist: "m", short: "m", vspeed: "ft/min" },
  imperial: { speed: "mph", alt: "ft", dist: "ft", short: "ft", vspeed: "ft/s" },
};

const KEY = "units.v2";
const OLD_KEY = "units";

function defaults(): Units {
  return PRESETS[getSetting<string>(OLD_KEY, "metric")] ?? METRIC;
}

let cached: { saved: unknown; units: Units } | null = null;

/** Saved choices over the defaults, dropping anything unknown. The same object until a choice
 *  changes, so it is safe in React dependency lists. */
export function getUnits(): Units {
  const saved = getSetting<Partial<Units>>(KEY, {});
  if (cached?.saved === saved) return cached.units;
  const out = { ...defaults() };
  for (const q of Object.keys(UNIT_CHOICES) as Quantity[]) {
    if (saved[q] && UNIT_CHOICES[q].some((u) => u.id === saved[q])) out[q] = saved[q]!;
  }
  cached = { saved, units: out };
  return out;
}

export function setUnit(q: Quantity, id: string) {
  setSetting(KEY, { ...getUnits(), [q]: id });
}

export function resetUnits() {
  setSetting(KEY, METRIC);
}

/** Current units; re-renders when any choice changes. */
export function useUnits(): Units {
  useSetting(KEY, {}); // re-render on change
  return getUnits();
}

/** For non-React drawing code (HUD, map): call `fn` when any unit choice changes. */
export const subscribeUnits = (fn: () => void) => subscribeSetting(KEY, fn);

export function unit(q: Quantity, units: Units = getUnits()): UnitDef {
  return UNIT_CHOICES[q].find((u) => u.id === units[q]) ?? UNIT_CHOICES[q][0];
}

/** SI → display. */
export function convert(q: Quantity, si: number, units: Units = getUnits()): number {
  return si * unit(q, units).factor;
}

/** Display → SI (for values typed in). */
export function toSI(q: Quantity, shown: number, units: Units = getUnits()): number {
  return shown / unit(q, units).factor;
}

/** Decimals to show: a quantity's usual precision adjusted for the unit (e.g. 1.24 mi, not 1 mi). */
export function decimalsFor(q: Quantity, base: number, units: Units = getUnits()): number {
  return Math.max(0, base + (unit(q, units).extraDecimals ?? 0));
}

/** "523 m", "1.24 nm": value in the chosen unit, with its label. */
export function formatQ(q: Quantity, si: number, base: number, units: Units = getUnits()): string {
  return `${convert(q, si, units).toFixed(decimalsFor(q, base, units))} ${unit(q, units).label}`;
}
