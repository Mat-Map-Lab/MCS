// Colour zones of the HUD's angle-of-attack gauge (LAYOUT > AHRS / HUD > Angle of attack gauge):
// the angles (degrees) where green, yellow and red start; blue is below green. The defaults give
// Mission Planner's gauge exactly (0° at the top of the blue band, 25° at the bottom of the red,
// yellow from 60 % of the bar).
import { getSetting, setSetting } from "../../core/settings";

export interface AoaZones {
  /** Green from this angle (blue below it). */
  green: number;
  /** Yellow from this angle. */
  yellow: number;
  /** Red from this angle (the critical angle of attack). */
  red: number;
}

export const AOA_ZONES_KEY = "hud.aoaZones.v1";
export const DEFAULT_AOA_ZONES: AoaZones = { green: 0, yellow: 15.6, red: 25 };

/** True when the angles go up from green to yellow to red. */
export function validAoaZones(z: AoaZones): boolean {
  return [z.green, z.yellow, z.red].every(Number.isFinite) && z.green < z.yellow && z.yellow < z.red;
}

/** The saved zones, or the defaults if none are saved or they don't go up. */
export function getAoaZones(): AoaZones {
  const z = { ...DEFAULT_AOA_ZONES, ...getSetting<Partial<AoaZones>>(AOA_ZONES_KEY, {}) };
  return validAoaZones(z) ? z : DEFAULT_AOA_ZONES;
}

export function setAoaZones(z: AoaZones) {
  setSetting<AoaZones>(AOA_ZONES_KEY, z);
}

export function resetAoaZones() {
  setSetting<Partial<AoaZones>>(AOA_ZONES_KEY, {});
}

/** Where an angle sits on the gauge, 0 = bottom … 1 = top (clamped). The bar shows a little more
 *  than green..red: an eighth of that span below green (blue) and above red (red), which makes the
 *  defaults 10 % blue and 10 % red as on Mission Planner. */
export function aoaFraction(z: AoaZones, deg: number): number {
  const margin = (z.red - z.green) / 8;
  const lo = z.green - margin;
  const hi = z.red + margin;
  return Math.max(0, Math.min(1, (deg - lo) / (hi - lo)));
}
