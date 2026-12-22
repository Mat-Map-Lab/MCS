// Display units, chosen per quantity on SYSTEM > Settings. Everything inside MCS (telemetry, the
// mission / fence / rally documents, files, what is sent to the vehicle) stays SI: meters, m/s.
// Conversion happens only where a value is shown or typed in. Parameters are never converted.
import { t } from "@lingui/core/macro";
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

/** A unit whose label is its id (a symbol, never translated) and whose menu name is `name()`, in
 *  the UI's language when read. */
function def(id: string, name: () => string, factor: number, extraDecimals?: number): UnitDef {
  return {
    id,
    label: id,
    get name() {
      return name();
    },
    factor,
    ...(extraDecimals === undefined ? {} : { extraDecimals }),
  };
}

const meters = () => def("m", () => t`Meters (m)`, 1);
const feet = () => def("ft", () => t`Feet (ft)`, FT);
const metersPerSecond = () => def("m/s", () => t`Meters per second (m/s)`, 1);

export const UNIT_CHOICES: Record<Quantity, UnitDef[]> = {
  speed: [
    metersPerSecond(),
    def("kph", () => t`Kilometers per hour (kph)`, 3.6),
    def("mph", () => t`Miles per hour (mph)`, 3600 / MI),
    def("kts", () => t`Knots (kts)`, 3600 / NM),
  ],
  alt: [meters(), feet()],
  dist: [meters(), feet(), def("mi", () => t`Statute miles (mi, 5280 ft)`, 1 / MI, 2), def("nm", () => t`Nautical miles (nm, 1852 m)`, 1 / NM, 2)],
  short: [meters(), feet()],
  vspeed: [metersPerSecond(), def("ft/min", () => t`Feet per minute (ft/min)`, FT * 60, -1), def("ft/s", () => t`Feet per second (ft/s)`, FT)],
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
