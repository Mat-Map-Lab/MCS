// Endless map dragging: while a map is being panned with the mouse and the cursor reaches the
// map's edge, the cursor jumps to the opposite edge (as Blender does), so the drag can go on
// without letting go. Only the map's own pan drag wraps (not marker drags, measuring, etc.).
// `CursorWrap` is the part any drag can use (the 3D Flight Map's Orbit drags use it too).
//
// The browser can't move the cursor, so Rust does (`move_cursor_by`). MapLibre's mouse-pan
// handler then sees a jump of a whole map width and would pan the map back; we shift its last
// point by the same jump, in a window capture listener that runs before MapLibre's own (which
// listens on the document). That handler is internal: recheck `_mousePan` / `_lastPoint` /
// `_moved` when upgrading MapLibre (6.20).
import type { Map as MlMap } from "maplibre-gl";
import { api } from "../../core/api";

interface PointLike {
  x: number;
  y: number;
  clone(): PointLike;
}
interface MousePanInternals {
  _lastPoint?: PointLike | null;
  _moved?: boolean;
}

/** How close to an edge (CSS px) the cursor wraps, and how far inside the other edge it lands. */
const EDGE = 2;
const LAND = 6;
/** A wrap Rust hasn't made within this time (ms) is given up. */
const PENDING_MS = 500;

/** How a drag's cursor wraps: at an edge it asks Rust to move the cursor to the opposite edge,
 *  then recognizes the first move from after that jump, so the drag adds the jump to its last
 *  point instead of seeing a sweep across the whole area. */
export class CursorWrap {
  // The jump asked of Rust (CSS px), until the first mouse event from after it arrives.
  private pending: { dx: number; dy: number; at: number } | null = null;

  constructor(private win: Window) {}

  /** No drag (or another one): forget a jump in flight. */
  reset() {
    this.pending = null;
  }

  /** The cursor is at (x, y) in an area `w` × `h` (CSS px from its top-left), and the drag's last
   *  point was `last` (same units). Returns the jump to add to `last` when this is the first move
   *  after a wrap (and the move is then no movement), else null; at an edge, starts a wrap. */
  move(x: number, y: number, w: number, h: number, last: { x: number; y: number }): { dx: number; dy: number } | null {
    if (w < 4 * LAND || h < 4 * LAND) return null;
    const pending = this.pending;
    if (pending) {
      // Has the cursor arrived (moved by about the jump since the last point)? Real movement
      // between two events is far smaller than half the area.
      const mx = x - last.x;
      const my = y - last.y;
      const arrived =
        (pending.dx === 0 || Math.abs(mx - pending.dx) < Math.abs(pending.dx) / 2) &&
        (pending.dy === 0 || Math.abs(my - pending.dy) < Math.abs(pending.dy) / 2);
      if (arrived) {
        this.pending = null;
        return { dx: pending.dx, dy: pending.dy };
      }
      if (performance.now() - pending.at > PENDING_MS) this.pending = null;
      return null;
    }
    const wrap = (v: number, size: number) => {
      if (v <= EDGE) return Math.min(v + size - 2 * LAND, size - LAND) - v;
      if (v >= size - 1 - EDGE) return Math.max(v - size + 2 * LAND, LAND) - v;
      return 0;
    };
    const dx = wrap(x, w);
    const dy = wrap(y, h);
    if (dx === 0 && dy === 0) return null;
    this.pending = { dx, dy, at: performance.now() };
    const dpr = this.win.devicePixelRatio || 1;
    api.moveCursorBy(dx * dpr, dy * dpr).catch(() => (this.pending = null));
    return null;
  }
}

/** Turn edge wrapping on for a map; returns the function that turns it off. */
export function enableDragWrap(map: MlMap): () => void {
  const pan = (map.dragPan as unknown as { _mousePan?: MousePanInternals })._mousePan;
  if (!pan || !("_lastPoint" in pan || "_moved" in pan)) return () => {}; // MapLibre changed: no wrapping
  const canvas = map.getCanvas();
  const win = canvas.ownerDocument.defaultView ?? window;
  const wrap = new CursorWrap(win);

  const onMove = (e: MouseEvent) => {
    const last = pan._lastPoint;
    if (!last || !pan._moved || !(e.buttons & 1)) {
      wrap.reset();
      return;
    }
    const r = canvas.getBoundingClientRect();
    if (canvas.clientWidth === 0 || r.width === 0) return;
    const scale = r.width / canvas.clientWidth; // MapLibre's points are in unscaled canvas px
    const x = e.clientX - r.left - canvas.clientLeft;
    const y = e.clientY - r.top - canvas.clientTop;
    const jump = wrap.move(x, y, r.width, r.height, { x: last.x * scale, y: last.y * scale });
    if (jump) {
      const p = last.clone();
      p.x += jump.dx / scale;
      p.y += jump.dy / scale;
      pan._lastPoint = p;
    }
  };

  win.addEventListener("mousemove", onMove, true);
  return () => win.removeEventListener("mousemove", onMove, true);
}
