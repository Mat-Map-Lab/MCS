// How the HUD's speed and altitude tapes look (LAYOUT > AHRS / HUD): the airspeed color bands on
// the speed tape's inside edge (toward the horizon), and the target marker on each tape's outside
// edge. Settings and pure geometry only; parameter values come from speedParams.ts.
import { getSetting, setSetting } from "../../core/settings";

const clamped = (n: unknown, lo: number, hi: number, def: number) => (typeof n === "number" && Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : def);
const clampWidth = (n: unknown, def: number) => clamped(n, MIN_WIDTH, MAX_WIDTH, def);
/** Widths are in px at Mission Planner's default HUD size; they scale with the tape. */
export const MIN_WIDTH = 2;
export const MAX_WIDTH = 16;
/** Target marker sizes (how far it reaches into the tape). At most 15, so it stays clear of a
 *  3-digit number when it is over the value box. */
export const MIN_MARKER = 4;
export const MAX_MARKER = 15;

// ---------------------------------------------------------------------------------------------
// Airspeed color bands
// ---------------------------------------------------------------------------------------------

export type Limit = "stall" | "min" | "max";
export const LIMITS: Limit[] = ["stall", "min", "max"];

/** Where a limit's speed comes from: a vehicle parameter (in m/s), or the user's own number. */
export interface LimitSource {
  from: "param" | "value";
  param: string;
  /** The user's own speed, m/s. */
  value: number;
}

/** Bands from the bottom: low = red, caution = yellow, normal = green, high = yellow. */
export type Band = "low" | "caution" | "normal" | "high";

export interface SpeedBands {
  limits: Record<Limit, LimitSource>;
  show: Record<Band, boolean>;
  width: number;
}

export const SPEED_BANDS_KEY = "hud.speedBands.v1";
export const DEFAULT_SPEED_BANDS: SpeedBands = {
  limits: {
    stall: { from: "param", param: "AIRSPEED_STALL", value: 10 },
    min: { from: "param", param: "AIRSPEED_MIN", value: 14 },
    max: { from: "param", param: "AIRSPEED_MAX", value: 30 },
  },
  show: { low: true, caution: true, normal: true, high: true },
  width: 5,
};
export const BAND_COLOR: Record<Band, string> = { low: "#e0281e", caution: "#f0c000", normal: "#27a33a", high: "#f0c000" };

type Saved<T> = { [K in keyof T]?: T[K] extends object ? Saved<T[K]> : T[K] };

/** The saved bands over the defaults (anything unusable in a saved file falls back too). */
export function getSpeedBands(): SpeedBands {
  const s = getSetting<Saved<SpeedBands> | null>(SPEED_BANDS_KEY, {}) ?? {}; // null: an edited profile
  const d = DEFAULT_SPEED_BANDS;
  const limit = (k: Limit): LimitSource => {
    const l = s.limits?.[k];
    return {
      from: l?.from === "value" ? "value" : "param",
      param: typeof l?.param === "string" && l.param ? l.param : d.limits[k].param,
      value: typeof l?.value === "number" && l.value > 0 ? l.value : d.limits[k].value,
    };
  };
  const show = (b: Band) => s.show?.[b] !== false;
  return {
    limits: { stall: limit("stall"), min: limit("min"), max: limit("max") },
    show: { low: show("low"), caution: show("caution"), normal: show("normal"), high: show("high") },
    width: clampWidth(s.width, d.width),
  };
}

export const setSpeedBands = (patch: Partial<SpeedBands>) => setSetting<SpeedBands>(SPEED_BANDS_KEY, { ...getSpeedBands(), ...patch });
export const resetSpeedBands = () => setSetting(SPEED_BANDS_KEY, {});

/** The limits' speeds, m/s; null = not known or not set. */
export type LimitSpeeds = Record<Limit, number | null>;

export interface BandSegment {
  band: Band;
  /** m/s; the outer ends are infinite (the tape cuts them off). */
  from: number;
  to: number;
}

/** The bands for these limits. A band whose limit isn't known is left out, except red: with no
 *  stall speed (AIRSPEED_STALL = 0, or firmware without it) red goes up to the minimum, as
 *  ArduPilot itself then takes the minimum as the stall speed. Never overlapping, even when the
 *  limits are out of order. */
export function bandSegments({ stall, min, max }: LimitSpeeds): BandSegment[] {
  const out: BandSegment[] = [];
  const add = (band: Band, from: number, to: number) => {
    if (to > from) out.push({ band, from, to });
  };
  const redTop = stall ?? min;
  if (redTop !== null) add("low", -Infinity, redTop);
  if (stall !== null && min !== null) add("caution", stall, min);
  const bottom = Math.max(stall ?? -Infinity, min ?? -Infinity);
  if (min !== null && max !== null) add("normal", bottom, max);
  if (max !== null) add("high", Math.max(max, bottom), Infinity);
  return out;
}

// ---------------------------------------------------------------------------------------------
// Target markers
// ---------------------------------------------------------------------------------------------

export type Tape = "speed" | "alt";
export type TargetShape = "tick" | "chevron";
export interface TargetStyle {
  /** Draw the tick / chevron at the target. */
  showMarker: boolean;
  /** Draw the bar from the current value to the target. */
  showBar: boolean;
  shape: TargetShape;
  /** The tick's / chevron's size. */
  size: number;
  /** The width of the bar from the current value to the target. */
  width: number;
}
export type TargetStyles = Record<Tape, TargetStyle>;

export const TARGETS_KEY = "hud.targets.v1";
export const DEFAULT_TARGETS: TargetStyles = {
  speed: { showMarker: true, showBar: true, shape: "tick", size: 12, width: 5 },
  alt: { showMarker: true, showBar: true, shape: "tick", size: 12, width: 5 },
};

export function getTargetStyles(): TargetStyles {
  const s = getSetting<Saved<TargetStyles> | null>(TARGETS_KEY, {}) ?? {};
  const one = (t: Tape): TargetStyle => ({
    showMarker: s[t]?.showMarker !== false,
    showBar: s[t]?.showBar !== false,
    shape: s[t]?.shape === "chevron" ? "chevron" : "tick",
    size: clamped(s[t]?.size, MIN_MARKER, MAX_MARKER, DEFAULT_TARGETS[t].size),
    width: clampWidth(s[t]?.width, DEFAULT_TARGETS[t].width),
  });
  return { speed: one("speed"), alt: one("alt") };
}

export function setTargetStyle(tape: Tape, patch: Partial<TargetStyle>) {
  const cur = getTargetStyles();
  setSetting<TargetStyles>(TARGETS_KEY, { ...cur, [tape]: { ...cur[tape], ...patch } });
}
export const resetTargetStyles = () => setSetting(TARGETS_KEY, {});

// ---------------------------------------------------------------------------------------------
// Which airspeed the speed tape shows (planes and VTOLs; others show ground speed)
// ---------------------------------------------------------------------------------------------

/** autopilot: the one the autopilot flies on (TECS), switching with it; reported: VFR_HUD as the
 *  autopilot sends it; synthetic: MCS's ground speed minus wind. */
export type SpeedTapeSource = "autopilot" | "reported" | "synthetic";
export const SPEED_SOURCES: SpeedTapeSource[] = ["autopilot", "reported", "synthetic"];
export const SPEED_SOURCE_KEY = "hud.speedSource.v1";
export const DEFAULT_SPEED_SOURCE: SpeedTapeSource = "autopilot";

export function getSpeedTapeSource(): SpeedTapeSource {
  const s = getSetting<unknown>(SPEED_SOURCE_KEY, DEFAULT_SPEED_SOURCE);
  return SPEED_SOURCES.includes(s as SpeedTapeSource) ? (s as SpeedTapeSource) : DEFAULT_SPEED_SOURCE;
}
export const setSpeedTapeSource = (s: SpeedTapeSource) => setSetting(SPEED_SOURCE_KEY, s);

/** What a vehicle's airspeed fields are (VehicleState, m/s EAS). */
export interface AirspeedFields {
  airspeed: number;
  airspeedSource: "sensor" | "synthetic" | "none" | null;
  syntheticAirspeed: number | null;
  tecsAirspeed: number | null;
}

/** The speed tape's number in this mode, m/s (null: not known now, shown as "---"), and whether
 *  it is dimmed: whenever the autopilot is known not to fly on the number shown. `tecsAirspeed`
 *  is the very value shown when it is the one used (Rust copies it), so equality tells. */
export function speedTapeValue(v: AirspeedFields, mode: SpeedTapeSource): { value: number | null; dim: boolean } {
  // Source unknown (PX4 and others, or an ArduPlane before SYS_STATUS): the reported airspeed
  // in every mode, as nothing better is known.
  if (v.airspeedSource === null) return { value: v.airspeed, dim: false };
  const used = v.tecsAirspeed;
  switch (mode) {
    case "autopilot":
      return used !== null ? { value: used, dim: false } : { value: v.airspeed, dim: true };
    case "reported":
      return { value: v.airspeed, dim: used !== v.airspeed };
    case "synthetic": {
      const s = v.syntheticAirspeed;
      return s === null ? { value: null, dim: true } : { value: s, dim: used !== s };
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Which altitude the altitude tape shows
// ---------------------------------------------------------------------------------------------

/** relative: above home (GLOBAL_POSITION_INT.relative_alt); msl: above mean sea level
 *  (GLOBAL_POSITION_INT.alt); terrain: above the ground under the vehicle, from the vehicle's
 *  terrain database (TERRAIN_REPORT.current_height, MAVLink common.xml). */
export type AltTapeSource = "relative" | "msl" | "terrain";
export const ALT_SOURCES: AltTapeSource[] = ["relative", "msl", "terrain"];
export const ALT_SOURCE_KEY = "hud.altSource.v1";
export const DEFAULT_ALT_SOURCE: AltTapeSource = "relative";
/** The tag after the altitude tape's unit; none above home, the usual HUD altitude, so the
 *  default tape looks as it always has. */
export const ALT_SOURCE_TAG: Record<AltTapeSource, string> = { relative: "", msl: "MSL", terrain: "AGL" };

export function getAltTapeSource(): AltTapeSource {
  const s = getSetting<unknown>(ALT_SOURCE_KEY, DEFAULT_ALT_SOURCE);
  return ALT_SOURCES.includes(s as AltTapeSource) ? (s as AltTapeSource) : DEFAULT_ALT_SOURCE;
}
export const setAltTapeSource = (s: AltTapeSource) => setSetting(ALT_SOURCE_KEY, s);

/** What a vehicle's altitude fields are (VehicleState, m). */
export interface AltitudeFields {
  altRel: number;
  altMsl: number;
  targetAltRel: number | null;
  terrain: { currentHeight: number | null; stale: boolean } | null;
}

/** The altitude tape's number in this mode, m (null: not known now, shown as "---"), its target
 *  in the same reference, and whether the number is stale (above terrain: the vehicle's terrain
 *  reports paused, Rust's TERRAIN_REPORT_STALE; shown in yellow). The target (sent above home)
 *  keeps its distance from the vehicle's altitude in every mode: the climb or descent still to go
 *  is the same whatever the reference. Above terrain that is the height over the ground under the
 *  vehicle now, not under the target. No vehicle: unknown above terrain. */
export function altTapeValue(v: AltitudeFields | null, mode: AltTapeSource): { value: number | null; target: number | null; stale: boolean } {
  if (!v) return { value: mode === "terrain" ? null : 0, target: null, stale: false };
  const value = mode === "relative" ? v.altRel : mode === "msl" ? v.altMsl : (v.terrain?.currentHeight ?? null);
  const target = value === null || v.targetAltRel === null ? null : value + (v.targetAltRel - v.altRel);
  const stale = mode === "terrain" && value !== null && v.terrain?.stale === true;
  return { value, target, stale };
}
