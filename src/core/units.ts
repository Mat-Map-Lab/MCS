// Display units. Telemetry is always SI internally; conversion happens only when drawing.
import { getSetting, setSetting, useSetting } from "./settings";

export type UnitSystem = "metric" | "aviation" | "imperial";
export type Quantity = "alt" | "dist" | "speed" | "vspeed";

interface UnitDef {
  label: string;
  factor: number; // display = SI * factor
}

const UNITS: Record<UnitSystem, Record<Quantity, UnitDef>> = {
  metric: {
    alt: { label: "m", factor: 1 },
    dist: { label: "m", factor: 1 },
    speed: { label: "m/s", factor: 1 },
    vspeed: { label: "m/s", factor: 1 },
  },
  aviation: {
    alt: { label: "ft", factor: 3.28084 },
    dist: { label: "m", factor: 1 },
    speed: { label: "kt", factor: 1.943844 },
    vspeed: { label: "ft/min", factor: 196.8504 },
  },
  imperial: {
    alt: { label: "ft", factor: 3.28084 },
    dist: { label: "ft", factor: 3.28084 },
    speed: { label: "mph", factor: 2.236936 },
    vspeed: { label: "ft/s", factor: 3.28084 },
  },
};

export const UNIT_SYSTEMS: { id: UnitSystem; label: string }[] = [
  { id: "metric", label: "Metric (m, m/s)" },
  { id: "aviation", label: "Aviation (ft, kt)" },
  { id: "imperial", label: "Imperial (ft, mph)" },
];

const KEY = "units";
export const getUnitSystem = () => getSetting<UnitSystem>(KEY, "metric");
export const setUnitSystem = (u: UnitSystem) => setSetting(KEY, u);
export const useUnitSystem = () => useSetting<UnitSystem>(KEY, "metric");

export function unit(q: Quantity, sys: UnitSystem = getUnitSystem()): UnitDef {
  return UNITS[sys][q];
}

export function convert(q: Quantity, si: number, sys: UnitSystem = getUnitSystem()): number {
  return si * UNITS[sys][q].factor;
}
