// The vehicle's recent positions for the RTK page's GPS plot: a short history sampled from the
// telemetry, turned into meters east / north of its own average so the scatter shows how much the
// position wanders (a few meters on a 3D fix, centimeters on RTK Fixed).
import { t } from "@lingui/core/macro";

/** One sample of the vehicle's position and GPS state. */
export interface GpsSample {
  /** ms (Date.now()). */
  t: number;
  lat: number;
  lon: number;
  /** GPS_RAW_INT fix type (0 no GPS … 6 RTK Fixed, 7 static, 8 PPP). */
  fix: number;
  sats: number;
  hdop: number;
}

/** Samples a second, and how long the history is. */
export const SAMPLE_HZ = 2;
export const HISTORY_S = 300;
export const MAX_SAMPLES = SAMPLE_HZ * HISTORY_S;

/** A fix type's class on the plot: its label and the CSS class (theme color) of its marks. */
export interface FixClass {
  label: string;
  cls: "fix-none" | "fix-3d" | "fix-dgps" | "fix-float" | "fix-rtk";
  /** Place on the ladder, for the band's height and the legend order (0 worst). */
  rank: number;
}

/** Its label in the UI's language (when called); 2D, 3D, DGPS and PPP are the same in each. */
export function fixClass(fix: number): FixClass {
  if (fix === 6) return { label: t({ message: "RTK Fixed", context: "GPS fix type" }), cls: "fix-rtk", rank: 4 };
  if (fix === 5) return { label: t({ message: "RTK Float", context: "GPS fix type" }), cls: "fix-float", rank: 3 };
  if (fix === 4) return { label: "DGPS", cls: "fix-dgps", rank: 2 };
  if (fix === 8) return { label: "PPP", cls: "fix-dgps", rank: 2 };
  if (fix === 7) return { label: t({ message: "Static", context: "GPS fix type" }), cls: "fix-3d", rank: 1 };
  if (fix === 3) return { label: "3D", cls: "fix-3d", rank: 1 };
  if (fix === 2) return { label: "2D", cls: "fix-3d", rank: 1 };
  if (fix === 0) return { label: t({ message: "No GPS", context: "GPS fix type" }), cls: "fix-none", rank: 0 };
  return { label: t({ message: "No fix", context: "GPS fix type" }), cls: "fix-none", rank: 0 };
}

/** The legend: one entry per color, best first (a function: the labels are in the language of
 *  the moment). */
export function fixLegend(): FixClass[] {
  return [fixClass(6), fixClass(5), fixClass(4), fixClass(3), fixClass(1)];
}

const EARTH_R = 6_371_008.8;
const RAD = Math.PI / 180;

export interface LocalPoint {
  /** Meters east and north of the average. */
  e: number;
  n: number;
  sample: GpsSample;
}

export interface Spread {
  points: LocalPoint[];
  /** Half the points are this close to the average, m (CEP). */
  cep50: number;
  /** 95% of the points are this close, m. */
  r95: number;
  /** The farthest point, m. */
  max: number;
}

/** The samples as meters from their average position (a flat earth: fine over a few km). */
export function spread(samples: GpsSample[]): Spread | null {
  if (!samples.length) return null;
  // Longitudes taken near the first one, so a track across 180° isn't averaged to 0°.
  const ref = samples[0].lon;
  const near = (lon: number) => ref + ((((lon - ref + 180) % 360) + 360) % 360) - 180;
  const lat0 = samples.reduce((a, s) => a + s.lat, 0) / samples.length;
  const lon0 = samples.reduce((a, s) => a + near(s.lon), 0) / samples.length;
  const k = EARTH_R * RAD;
  const cos = Math.cos(lat0 * RAD);
  const points = samples.map((s) => ({ e: (near(s.lon) - lon0) * k * cos, n: (s.lat - lat0) * k, sample: s }));
  const radii = points.map((p) => Math.hypot(p.e, p.n)).sort((a, b) => a - b);
  const at = (q: number) => radii[Math.min(radii.length - 1, Math.floor(q * radii.length))];
  return { points, cep50: at(0.5), r95: at(0.95), max: radii[radii.length - 1] };
}

/** The samples since the fix class last changed (RTK Fixed alone, once it holds): the scatter's
 *  "This fix" view, centimeters on RTK, not the meters of the 3D fix before it. */
export function currentRun(samples: GpsSample[]): GpsSample[] {
  if (!samples.length) return samples;
  const cls = fixClass(samples[samples.length - 1].fix).cls;
  let i = samples.length - 1;
  while (i > 0 && fixClass(samples[i - 1].fix).cls === cls) i--;
  return samples.slice(i);
}

const STEPS = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000];

/** The plot's radius (a round number a little past the farthest point) and the rings drawn inside
 *  it: the radius and up to two rounder steps below it. */
export function rings(max: number): { extent: number; rings: number[] } {
  const steps = [...STEPS];
  while (steps[steps.length - 1] < max * 1.15) steps.push(steps[steps.length - 3] * 10);
  const extent = steps.find((s) => s >= max * 1.15)!;
  const below = steps.filter((s) => s < extent && s >= extent / 12);
  const inner = [below[0], below[below.length - 1]].filter((v, i, a) => v !== undefined && a.indexOf(v) === i);
  return { extent, rings: [...inner, extent] };
}

/** Decimals that show a ring's size: 1 cm, 0.5 m, 20 m. */
export function ringDecimals(r: number): number {
  return r < 0.1 ? 2 : r < 1 ? 1 : 0;
}
