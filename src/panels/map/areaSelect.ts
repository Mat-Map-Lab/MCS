// Box and lasso selection on a map: drag a rectangle, or draw a loop freehand, and get the outline
// it drew in screen pixels. The PLAN map uses it to select waypoints, fence points and rally
// points. It takes the mouse before MapLibre does (capture phase on the map's container), so the
// drag neither pans the map nor box-zooms, and the click that follows adds nothing.
import type { Map as MlMap } from "maplibre-gl";

export type AreaTool = "box" | "lasso";
export type Pt = [number, number];

/** A drag shorter than this (px) is a click. */
const CLICK_PX = 4;
/** Lasso points closer than this (px) to the last one are skipped. */
const LASSO_STEP_PX = 3;

/** Is `p` inside the outline `poly`? Even-odd rule, so a lasso that crosses itself still works. */
export function pointInPolygon(p: Pt, poly: Pt[]): boolean {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > p[1] !== yj > p[1] && p[0] < ((xj - xi) * (p[1] - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

/** The four corners of the box with opposite corners `a` and `b`. */
export const boxOutline = (a: Pt, b: Pt): Pt[] => [a, [b[0], a[1]], b, [a[0], b[1]]];

export interface AreaSelectOptions {
  /** The tool picked in the toolbar, or null: then only Shift+drag draws (a box). */
  tool: () => AreaTool | null;
  /** Shift+drag draws a box with no tool picked (default true; the 3D view moves with it). */
  shiftBox?: boolean;
  /** False when there is nothing to select (e.g. Overlay mode, measuring). */
  enabled: () => boolean;
  /** A drag ended: the outline in px from the map container's top-left, and whether Ctrl was
   *  held (add to the selection). An empty outline: the tool was clicked without a drag. */
  onSelect: (outline: Pt[], add: boolean) => void;
}

export class AreaSelect {
  private root: HTMLElement;
  private svg: SVGSVGElement;
  private shape: SVGPolygonElement;
  private swallowClick = false;
  private stopDrag: (() => void) | null = null;

  constructor(
    map: MlMap,
    private opts: AreaSelectOptions,
  ) {
    this.root = map.getContainer();
    const doc = this.root.ownerDocument;
    this.svg = doc.createElementNS("http://www.w3.org/2000/svg", "svg");
    this.svg.setAttribute("class", "area-select");
    this.shape = doc.createElementNS("http://www.w3.org/2000/svg", "polygon");
    this.svg.appendChild(this.shape);
    this.svg.style.display = "none";
    this.root.appendChild(this.svg);
    this.root.addEventListener("mousedown", this.onDown, true);
    this.root.addEventListener("click", this.onClick, true);
  }

  /** Show the selecting cursor while a tool is picked. */
  setTool(tool: AreaTool | null) {
    this.root.classList.toggle("area-selecting", tool !== null);
  }

  private onClick = (e: MouseEvent) => {
    if (!this.swallowClick) return;
    this.swallowClick = false;
    e.stopPropagation();
  };

  private onDown = (e: MouseEvent) => {
    if (e.button !== 0 || !this.opts.enabled()) return;
    const tool = this.opts.tool() ?? (e.shiftKey && this.opts.shiftBox !== false ? "box" : null);
    const target = e.target as HTMLElement | null;
    // Markers keep their own clicks and drags; the zoom buttons and attribution theirs.
    if (!tool || !target?.closest(".maplibregl-canvas-container") || target.closest(".maplibregl-marker")) return;
    e.preventDefault();
    e.stopPropagation();
    this.stopDrag?.();
    const r = this.root.getBoundingClientRect();
    const at = (ev: MouseEvent): Pt => [ev.clientX - r.left, ev.clientY - r.top];
    const pts: Pt[] = [at(e)];
    let moved = false;
    const win = this.root.ownerDocument.defaultView ?? window;
    const outline = () => (tool === "box" ? boxOutline(pts[0], pts[pts.length - 1]) : pts);
    const move = (ev: MouseEvent) => {
      const p = at(ev);
      const last = pts[pts.length - 1];
      if (!moved && Math.hypot(p[0] - pts[0][0], p[1] - pts[0][1]) < CLICK_PX) return;
      moved = true;
      if (tool === "box") pts[1] = p;
      else if (Math.hypot(p[0] - last[0], p[1] - last[1]) >= LASSO_STEP_PX) pts.push(p);
      this.shape.setAttribute(
        "points",
        outline()
          .map((q) => q.join(","))
          .join(" "),
      );
      this.svg.style.display = "";
    };
    const stop = () => {
      win.removeEventListener("mousemove", move, true);
      win.removeEventListener("mouseup", up, true);
      this.svg.style.display = "none";
      this.stopDrag = null;
    };
    const up = (ev: MouseEvent) => {
      stop();
      // The click that follows this mouseup (if it lands on the map) must not add a point.
      this.swallowClick = true;
      setTimeout(() => (this.swallowClick = false), 0);
      const add = ev.ctrlKey || ev.metaKey;
      this.opts.onSelect(moved && (tool === "box" || pts.length >= 3) ? outline() : [], add);
    };
    this.stopDrag = stop;
    win.addEventListener("mousemove", move, true);
    win.addEventListener("mouseup", up, true);
  };

  remove() {
    this.stopDrag?.();
    this.root.removeEventListener("mousedown", this.onDown, true);
    this.root.removeEventListener("click", this.onClick, true);
    this.root.classList.remove("area-selecting");
    this.svg.remove();
  }
}
