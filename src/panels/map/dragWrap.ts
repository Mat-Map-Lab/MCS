// Endless map dragging: while a map is being panned with the mouse and the cursor reaches the
// map's edge, the cursor jumps to the opposite edge (as Blender does), so the drag can go on
// without letting go. Only the map's own pan drag wraps (not marker drags, measuring, etc.).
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

/** Turn edge wrapping on for a map; returns the function that turns it off. */
export function enableDragWrap(map: MlMap): () => void {
  const pan = (map.dragPan as unknown as { _mousePan?: MousePanInternals })._mousePan;
  if (!pan || !("_lastPoint" in pan || "_moved" in pan)) return () => {}; // MapLibre changed: no wrapping
  const canvas = map.getCanvas();
  const win = canvas.ownerDocument.defaultView ?? window;
  // The jump asked of Rust (CSS px), until the first mouse event from after it arrives.
  let pending: { dx: number; dy: number; at: number } | null = null;

  const onMove = (e: MouseEvent) => {
    const last = pan._lastPoint;
    if (!last || !pan._moved || !(e.buttons & 1)) {
      pending = null;
      return;
    }
    const r = canvas.getBoundingClientRect();
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (w < 4 * LAND || h < 4 * LAND || r.width === 0) return;
    const scale = r.width / w; // MapLibre's points are in unscaled canvas px
    const x = e.clientX - r.left - canvas.clientLeft;
    const y = e.clientY - r.top - canvas.clientTop;

    if (pending) {
      // Has the cursor arrived (moved by about the jump since MapLibre's last point)? Real
      // movement between two events is far smaller than half a map.
      const mx = x / scale - last.x;
      const my = y / scale - last.y;
      const arrived =
        (pending.dx === 0 || Math.abs(mx - pending.dx / scale) < Math.abs(pending.dx / scale) / 2) &&
        (pending.dy === 0 || Math.abs(my - pending.dy / scale) < Math.abs(pending.dy / scale) / 2);
      if (arrived) {
        const p = last.clone();
        p.x += pending.dx / scale;
        p.y += pending.dy / scale;
        pan._lastPoint = p;
        pending = null;
      } else if (performance.now() - pending.at > PENDING_MS) {
        pending = null;
      }
      return;
    }

    const wrap = (v: number, size: number) => {
      if (v <= EDGE) return Math.min(v + size - 2 * LAND, size - LAND) - v;
      if (v >= size - 1 - EDGE) return Math.max(v - size + 2 * LAND, LAND) - v;
      return 0;
    };
    const dx = wrap(x, r.width);
    const dy = wrap(y, r.height);
    if (dx === 0 && dy === 0) return;
    pending = { dx, dy, at: performance.now() };
    const dpr = win.devicePixelRatio || 1;
    api.moveCursorBy(dx * dpr, dy * dpr).catch(() => (pending = null));
  };

  win.addEventListener("mousemove", onMove, true);
  return () => win.removeEventListener("mousemove", onMove, true);
}
