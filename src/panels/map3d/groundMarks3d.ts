// The mission's ground check (CFIT: mission/groundCheck.ts) on the 3D Flight Map: the same "!"
// marks as the 2D maps and the mission table, a yellow one at the lowest point of each leg or loiter
// circle that comes within the caution distance of the ground (on the path, that high above the
// terrain drawn), a red one where it goes into the ground (on the terrain). HTML over the map,
// placed every frame (Scene3d.onGroundMarks); hover says why. A mark at a waypoint is a badge on
// its marker's corner, as on the 2D maps.
import { t } from "@lingui/core/macro";
import type { GroundMark, Level } from "../../mission/groundCheck";
import { BADGE_OFFSET, atWaypoint } from "../map/groundMarks";

/** A mark to place: where, how high the path is above the ground there (m), and what it says. */
export interface GroundPoint {
  lon: number;
  lat: number;
  above: number;
  level: Level;
  /** The hover text, naming the item as the table numbers it. */
  title: string;
  /** At a waypoint: drawn as a badge on its marker's corner. */
  badge: boolean;
}

/** The marks that have a place (not "no terrain data"), red last so they are drawn on top. */
export function groundPoints(
  marks: ReadonlyMap<number, readonly GroundMark[]>,
  items: readonly { x: number; y: number }[],
  row: (index: number) => string,
): GroundPoint[] {
  const out: GroundPoint[] = [];
  for (const [index, ms] of marks) {
    for (const m of ms) {
      if (m.lat === undefined || m.lon === undefined) continue;
      const item = row(index);
      const why = m.text;
      out.push({
        lon: m.lon,
        lat: m.lat,
        above: Math.max(0, m.above ?? 0),
        level: m.level,
        title: t`Item ${item}: ${why}`,
        badge: atWaypoint(m.lat, m.lon, items),
      });
    }
  }
  return out.sort((a, b) => (a.level === b.level ? 0 : a.level === "danger" ? 1 : -1));
}

export class GroundMarks3d {
  private els: HTMLDivElement[] = [];
  private points: GroundPoint[] = [];

  constructor(private box: HTMLElement) {}

  set(points: GroundPoint[]) {
    this.points = points;
    while (this.els.length > points.length) this.els.pop()!.remove();
    points.forEach((p, i) => {
      let el = this.els[i];
      if (!el) {
        el = this.box.ownerDocument.createElement("div");
        el.style.position = "absolute";
        el.style.left = el.style.top = "0";
        el.style.display = "none";
        el.textContent = "!";
        this.box.appendChild(el);
        this.els.push(el);
      }
      el.className = `ground-mark ground-mark-3d ${p.level}`;
      el.title = p.title;
    });
  }

  /** Moves each mark to its point on screen (`xy`, by point; null: hidden). */
  place(xy: readonly ([number, number] | null)[]) {
    this.els.forEach((el, i) => {
      const at = xy[i];
      if (!at) {
        el.style.display = "none";
        return;
      }
      el.style.display = "";
      const [dx, dy] = this.points[i]?.badge ? BADGE_OFFSET : [0, 0];
      el.style.transform = `translate(${(at[0] + dx).toFixed(1)}px, ${(at[1] + dy).toFixed(1)}px) translate(-50%, -50%)`;
    });
  }

  dispose() {
    for (const el of this.els) el.remove();
    this.els = [];
  }
}
