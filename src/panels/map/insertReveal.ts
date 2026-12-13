// The ⊕ insert markers (mission legs, fence edges) stay hidden until the mouse comes near one:
// a map full of them hides the path. On a touch screen (no hover) they are always shown (CSS).
import type { Map as MlMap } from "maplibre-gl";

/** How near (px) the mouse must be to a ⊕ for it to show. */
export const REVEAL_PX = 60;

/** Toggles `near` on each element `els` returns as the mouse moves over the map; returns the
 *  function that stops it. One check per frame, however fast the mouse reports. */
export function revealNearMouse(map: MlMap, els: () => readonly HTMLElement[]): () => void {
  const container = map.getContainer();
  let frame = 0;
  let at: { x: number; y: number } | null = null;
  const apply = () => {
    frame = 0;
    for (const el of els()) {
      let near = false;
      if (at && el.style.display !== "none") {
        const r = el.getBoundingClientRect();
        near = Math.hypot(at.x - (r.left + r.width / 2), at.y - (r.top + r.height / 2)) <= REVEAL_PX;
      }
      el.classList.toggle("near", near);
    }
  };
  const schedule = () => {
    if (!frame) frame = requestAnimationFrame(apply);
  };
  const onMove = (e: MouseEvent) => {
    at = { x: e.clientX, y: e.clientY };
    schedule();
  };
  const onLeave = () => {
    at = null;
    schedule();
  };
  // The map moves under a still mouse too (zoom, pan by keys, follow).
  const onMapMove = () => {
    if (at) schedule();
  };
  container.addEventListener("mousemove", onMove);
  container.addEventListener("mouseleave", onLeave);
  map.on("move", onMapMove);
  return () => {
    cancelAnimationFrame(frame);
    container.removeEventListener("mousemove", onMove);
    container.removeEventListener("mouseleave", onLeave);
    map.off("move", onMapMove);
  };
}
