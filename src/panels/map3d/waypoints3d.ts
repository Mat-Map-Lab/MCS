// The 3D Flight Map's waypoint markers: numbered as on the 2D maps (the same .wp-marker look; home
// is H, the current item green while armed), HTML over the map at each waypoint's altitude. The
// scene projects the points every frame (Scene3d.onMarks) and they are moved there. Read-only
// (clicks pass through to the camera controls) unless editable (the map in Plan mode): then a
// marker takes the pointer (onDown; a right-click: onMenu) and the selected ones are highlighted.
import type { Point3 } from "./scene3d";

/** A mission point and its marker's label ("H", or the item number as in the table). */
export interface Mark {
  p: Point3;
  label: string;
  /** The item's index in the mission (-1: home); a rally point's in the rally list, a ground
   *  station's id. */
  index: number;
  /** The row id of the item it stands for (a mission item, a rally point): what a press acts on,
   *  as the list may have changed since it was drawn. */
  uid?: number;
  /** Its classes in place of the waypoint's (a rally point's, a ground station's). */
  cls?: string;
  /** Its border color (a ground station's). */
  color?: string;
  /** Stands on its point (a ground station's tag on its antenna) rather than centered on it. */
  bottom?: boolean;
  /** Has a place, so a box or lasso finds it, but no marker (a survey's waypoint). */
  hidden?: boolean;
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
  /** Which mark each element is for: all but the hidden ones. */
  private shown: number[] = [];
  /** Editable: a press on a marker (its mark, the event); null: read-only. */
  private onDown: ((mark: Mark, e: PointerEvent) => void) | null = null;
  /** Editable: a right-click on a marker. */
  private onMenu: ((mark: Mark, e: MouseEvent) => void) | null = null;
  /** Where each marker is on screen, as last placed. */
  private at: readonly ([number, number] | null)[] = [];
  private selected: ReadonlySet<number> = new Set();

  constructor(private box: HTMLElement) {}

  /** Editable (`onDown` for a press on a marker, `onMenu` for a right-click) or read-only (null). */
  setEditable(onDown: ((mark: Mark, e: PointerEvent) => void) | null, onMenu: ((mark: Mark, e: MouseEvent) => void) | null = null) {
    this.onDown = onDown;
    this.onMenu = onMenu;
    this.els.forEach((el, i) => this.style(el, this.markOf(i)));
  }

  /** The selected items (their indexes in the mission; -1: home). */
  setSelected(indexes: ReadonlySet<number>) {
    this.selected = indexes;
    this.els.forEach((el, i) => this.style(el, this.markOf(i)));
  }

  /** The mark element `i` is for. */
  private markOf(i: number): Mark | undefined {
    return this.marks[this.shown[i]];
  }

  private style(el: HTMLDivElement, m: Mark | undefined) {
    if (!m) return;
    el.classList.toggle("editable", this.onDown !== null);
    el.classList.toggle("selected", this.selected.has(m.index));
  }

  set(marks: Mark[]) {
    this.marks = marks;
    this.shown = marks.flatMap((m, k) => (m.hidden ? [] : [k]));
    while (this.els.length > this.shown.length) this.els.pop()!.remove();
    this.shown.forEach((k, i) => {
      const m = marks[k];
      let el = this.els[i];
      if (!el) {
        el = this.box.ownerDocument.createElement("div");
        el.style.position = "absolute";
        el.style.left = el.style.top = "0";
        el.style.display = "none";
        const at = this.els.length;
        el.addEventListener("pointerdown", (e) => {
          const mark = this.markOf(at);
          if (!this.onDown || !mark) return;
          e.stopPropagation();
          this.onDown(mark, e);
        });
        el.addEventListener("contextmenu", (e) => {
          const mark = this.markOf(at);
          if (!this.onDown || !mark) return;
          e.preventDefault();
          e.stopPropagation();
          this.onMenu?.(mark, e);
        });
        this.box.appendChild(el);
        this.els.push(el);
      }
      el.className = m.cls ?? (m.index < 0 ? "wp-marker home" : "wp-marker");
      el.style.borderColor = m.color ?? "";
      el.textContent = m.label;
      this.style(el, m);
    });
  }

  /** Moves each marker to its point on screen (`xy`, by mark; null: hidden). `current`: the item
   * index the vehicle is flying to, or null. */
  place(xy: readonly ([number, number] | null)[], current: number | null) {
    this.at = xy;
    this.els.forEach((el, i) => {
      const at = xy[this.shown[i]];
      const mark = this.markOf(i);
      if (!at) {
        el.style.display = "none";
        return;
      }
      el.style.display = "";
      const up = mark?.bottom ? -100 : -50;
      el.style.transform = `translate(${at[0].toFixed(1)}px, ${at[1].toFixed(1)}px) translate(-50%, ${up}%)`;
      // Not home: ArduPilot's current item 0 (home) comes as -1, home's index here.
      el.classList.toggle("current", current !== null && current >= 0 && mark?.index === current);
    });
  }

  /** The marks (hidden ones too) whose place on screen `hit` says is inside (a box or lasso drawn over them). */
  inside(hit: (p: [number, number]) => boolean): Mark[] {
    return this.marks.filter((_, i) => {
      const p = this.at[i];
      return !!p && hit(p);
    });
  }

  dispose() {
    for (const el of this.els) el.remove();
    this.els = [];
  }
}
