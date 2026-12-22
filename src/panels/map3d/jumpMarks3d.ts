// The labels and arrowheads of the missions' dashed orange lines in 3D (mission/extraLines.ts), as
// on the 2D maps (missionOverlay.ts): a label at the middle of each labeled line, an arrowhead near
// its end pointing along it. Placed every frame from the scene's projection (scene3d.ts
// jumpPoints: three per line, its middle, its arrowhead and a point a little past it).
import { type LonLat, alongLine } from "../../mission/greatCircle";
import type { ExtraLines } from "../../mission/extraLines";
import type { LayerGroup } from "../map/layerGroups";
import type { Point3 } from "./scene3d";

export interface JumpMark3d {
  text: string;
  title: string;
  group: LayerGroup;
}

/** One mission's lines at altitude, their labels, and the points to place them by. `pts`: the
 *  mission's points at their altitudes (m AMSL), each line's ends at the nearest one's. */
export function jumpLines3d(extra: ExtraLines, pts: readonly Point3[], group: LayerGroup): { lines: Point3[][]; points: Point3[]; marks: JumpMark3d[] } {
  if (!pts.length) return { lines: [], points: [], marks: [] };
  const altAt = ([lon, lat]: LonLat) => {
    let best = pts[0];
    let bestD = Infinity;
    for (const p of pts) {
      const d = (p[0] - lon) ** 2 + (p[1] - lat) ** 2;
      if (d < bestD) [best, bestD] = [p, d];
    }
    return best[2];
  };
  /** A line's points at altitude: from its start's to its end's, evenly along it. */
  const lift = (line: readonly LonLat[]): Point3[] => {
    const [a, b] = [altAt(line[0]), altAt(line[line.length - 1])];
    return line.map(([lon, lat], i) => [lon, lat, a + ((b - a) * i) / Math.max(1, line.length - 1)]);
  };
  const at = (line: readonly LonLat[], f: number): Point3 | null => {
    const p = alongLine(line, f)?.at;
    if (!p) return null;
    const [a, b] = [altAt(line[0]), altAt(line[line.length - 1])];
    return [p[0], p[1], a + (b - a) * f];
  };
  const points: Point3[] = [];
  const marks: JumpMark3d[] = [];
  for (const l of extra.labels) {
    // A line with no length (a jump back to the waypoint it is at): the label at that point.
    const mid = at(l.pts, 0.5) ?? lift(l.pts.slice(0, 1))[0];
    const tip = at(l.pts, 0.8) ?? mid;
    const past = at(l.pts, 0.85) ?? mid;
    points.push(mid, tip, past);
    marks.push({ text: l.text, title: l.title, group });
  }
  return { lines: extra.lines.map((l) => lift(l.pts)), points, marks };
}

export class JumpMarks3d {
  private labels: HTMLDivElement[] = [];
  private arrows: HTMLDivElement[] = [];

  constructor(private box: HTMLElement) {}

  set(marks: readonly JumpMark3d[]) {
    for (const el of [...this.labels, ...this.arrows]) el.remove();
    const doc = this.box.ownerDocument;
    const make = (cls: string, text: string) => {
      const el = doc.createElement("div");
      el.className = cls;
      el.textContent = text;
      el.style.position = "absolute";
      el.style.left = el.style.top = "0";
      el.style.display = "none";
      this.box.appendChild(el);
      return el;
    };
    this.labels = marks.map((m) => {
      const el = make(`jump-label lg-${m.group}`, m.text);
      el.title = m.title;
      return el;
    });
    this.arrows = marks.map((m) => make(`jump-arrow lg-${m.group}`, "▲"));
  }

  /** `xy`: three per mark (scene3d.ts jumpPoints); null: not on screen. */
  place(xy: readonly ([number, number] | null)[]) {
    this.labels.forEach((label, i) => {
      const [mid, tip, past] = [xy[3 * i], xy[3 * i + 1], xy[3 * i + 2]];
      const arrow = this.arrows[i];
      label.style.display = mid ? "" : "none";
      if (mid) label.style.transform = `translate(${mid[0].toFixed(1)}px, ${mid[1].toFixed(1)}px) translate(-50%, -50%)`;
      const on = tip && past && (tip[0] !== past[0] || tip[1] !== past[1]);
      arrow.style.display = on ? "" : "none";
      if (!on) return;
      // ▲ points up: turned to the line's direction on screen.
      const deg = (Math.atan2(past[0] - tip[0], tip[1] - past[1]) * 180) / Math.PI;
      arrow.style.transform = `translate(${tip[0].toFixed(1)}px, ${tip[1].toFixed(1)}px) translate(-50%, -50%) rotate(${deg.toFixed(1)}deg)`;
    });
  }
}
