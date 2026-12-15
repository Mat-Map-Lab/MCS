// The 3D Flight Map's waypoint markers: numbered as on the 2D maps (the same .wp-marker look; home
// is H, the current item green while armed), HTML over the map at each waypoint's altitude. The
// scene projects the points every frame (Scene3d.onMarks) and they are moved there; read-only, so
// clicks pass through to the camera controls.
import type { Point3 } from "./scene3d";

/** A mission point and its marker's label ("H", or the item number as in the table). */
export interface Mark {
  p: Point3;
  label: string;
  /** The item's index in the mission (-1: home). */
  index: number;
}

/** Column-major 4×4 `m` (Mercator units relative to the scene's origin → clip space) applied to
 * `p`, then to CSS pixels in a `w` × `h` view; null behind the camera. */
export function project(m: ArrayLike<number>, p: readonly [number, number, number], w: number, h: number): [number, number] | null {
  const c = (r: number) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r];
  const cw = c(3);
  if (cw <= 1e-9) return null;
  return [((c(0) / cw + 1) / 2) * w, ((1 - c(1) / cw) / 2) * h];
}

export class WaypointMarks {
  private els: HTMLDivElement[] = [];
  private marks: Mark[] = [];

  constructor(private box: HTMLElement) {}

  set(marks: Mark[]) {
    this.marks = marks;
    while (this.els.length > marks.length) this.els.pop()!.remove();
    marks.forEach((m, i) => {
      let el = this.els[i];
      if (!el) {
        el = this.box.ownerDocument.createElement("div");
        el.style.position = "absolute";
        el.style.left = el.style.top = "0";
        el.style.display = "none";
        this.box.appendChild(el);
        this.els.push(el);
      }
      el.className = m.index < 0 ? "wp-marker home" : "wp-marker";
      el.textContent = m.label;
    });
  }

  /** Moves each marker to its point on screen (`xy`, by mark; null: hidden). `current`: the item
   * index the vehicle is flying to, or null. */
  place(xy: readonly ([number, number] | null)[], current: number | null) {
    this.els.forEach((el, i) => {
      const at = xy[i];
      if (!at) {
        el.style.display = "none";
        return;
      }
      el.style.display = "";
      el.style.transform = `translate(${at[0].toFixed(1)}px, ${at[1].toFixed(1)}px) translate(-50%, -50%)`;
      // Not home: ArduPilot's current item 0 (home) comes as -1, home's index here.
      el.classList.toggle("current", current !== null && current >= 0 && this.marks[i]?.index === current);
    });
  }

  dispose() {
    for (const el of this.els) el.remove();
    this.els = [];
  }
}
