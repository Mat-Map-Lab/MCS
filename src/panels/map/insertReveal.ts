// The ⊕ insert markers (mission legs, fence edges) stay hidden until the mouse comes near one:
// a map full of them hides the path. A finger can't hover, so touch or pen input shows them all,
// until a mouse moves over the map again (a touchscreen laptop uses both).
import type { Map as MlMap } from "maplibre-gl";

/** How near (px) the mouse must be to a ⊕ for it to show. */
export const REVEAL_PX = 60;

/** Toggles `near` on each element `els` returns as the mouse moves over the map, and
 *  `inserts-all` on the map's container while the last input was touch or pen (styles.css shows
 *  every ⊕ then, new ones too); returns the function that stops it. One check per frame, however
 *  fast the mouse reports. */
export function revealNearMouse(map: MlMap, els: () => readonly HTMLElement[]): () => void {
  const container = map.getContainer();
  let frame = 0;
  let at: { x: number; y: number } | null = null;
  // Every ⊕ shown: the last input was touch or pen. Until any input, a device with a touch
  // screen starts that way (its user may never move a mouse).
  let all = matchMedia("(any-pointer: coarse)").matches;
  container.classList.toggle("inserts-all", all);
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
  const onPointer = (e: PointerEvent) => {
    all = e.pointerType !== "mouse";
    container.classList.toggle("inserts-all", all);
    at = all ? null : { x: e.clientX, y: e.clientY };
    schedule();
  };
  const onLeave = (e: PointerEvent) => {
    if (e.pointerType !== "mouse") return; // a lifted finger: keep them shown
    at = null;
    schedule();
  };
  // The map moves under a still mouse too (zoom, pan by keys, follow).
  const onMapMove = () => {
    if (at) schedule();
  };
  container.addEventListener("pointermove", onPointer);
  container.addEventListener("pointerdown", onPointer);
  container.addEventListener("pointerleave", onLeave);
  map.on("move", onMapMove);
  return () => {
    cancelAnimationFrame(frame);
    container.removeEventListener("pointermove", onPointer);
    container.removeEventListener("pointerdown", onPointer);
    container.removeEventListener("pointerleave", onLeave);
    map.off("move", onMapMove);
  };
}
