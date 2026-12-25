// What a runway is called: like a real one, by the magnetic headings of its two directions in tens of
// degrees ("RWY 09/27", the lower number first). Names are stored in the plan, so not translated.
import type { Runway } from "../core/types";
import { declinationDeg } from "./declination";
import { type RunwayEnds, runwayHeading } from "./runwayGeo";

/** What a runway's two directions are called: as on the maps, else by their headings. */
export function directionNames(r: Runway): [string, string] {
  const labels = runwayEndLabels(r);
  return labels[1] ? labels : runwayNumbers(r);
}

const two = (n: number) => String(n).padStart(2, "0");

/** The runway's two numbers, 01 to 36: landing over its threshold, and over its far end. */
export function runwayNumbers(r: RunwayEnds): [string, string] {
  const magnetic = runwayHeading(r) - declinationDeg(r.lat, r.lon);
  const n = ((Math.round(magnetic / 10) % 36) + 36) % 36 || 36;
  return [two(n), two(n > 18 ? n - 18 : n + 18)];
}

const baseName = (r: RunwayEnds) => `RWY ${runwayNumbers(r).sort().join("/")}`;

/** The name a runway gets by itself; a second one with the same numbers: "RWY 09/27 (2)". */
export function defaultRunwayName(r: RunwayEnds, others: readonly Runway[]): string {
  const base = baseName(r);
  const taken = new Set(others.map((o) => o.name));
  let name = base;
  for (let n = 2; taken.has(name); n++) name = `${base} (${n})`;
  return name;
}

/** Whether a runway still has the name it got by itself (so a turn renames it). */
export const hasDefaultName = (r: Runway) => r.name.replace(/ \(\d+\)$/, "") === baseName(r);

/** What the maps write on the runway's ends (threshold, far end): each direction's number, as its
 *  name has them ("RWY 09L/27R", typed or not); a name without them: all of it, on the threshold. */
export function runwayEndLabels(r: Runway): [string, string] {
  const m = /(?<!\d)(\d{1,2})([LCR]?)\/(\d{1,2})([LCR]?)(?!\d)/.exec(r.name);
  if (!m || Math.abs(Number(m[1]) - Number(m[3])) !== 18) return [r.name, ""];
  const a = m[1] + m[2];
  const b = m[3] + m[4];
  const off = Math.abs(((runwayHeading(r) - Number(m[1]) * 10 + 540) % 360) - 180);
  return off <= 90 ? [a, b] : [b, a];
}
