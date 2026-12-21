// The ⊕ insert markers (mission legs, fence edges) stay hidden until the mouse comes near one:
// a map full of them hides the path. A finger can't hover, so touch or pen input shows them all,
// until a mouse moves over the map again (a touchscreen laptop uses both).
//
// A ⊕ far from the mouse is not on the map at all (its marker removed, not just hidden): MapLibre
// restyles every marker on the map on every frame of a pan or zoom, hidden or not, and with one ⊕
// per leg that was a third of what slowed panning (and the waypoint table with it) on a long
// mission. Where a ⊕ is comes from the map (`project`), never from the DOM: reading an element's
// rectangle right after MapLibre moved the markers makes the browser lay out the whole page again.
import type { LngLat, Map as MlMap } from "maplibre-gl";

/** How near (px) the mouse must be to a ⊕ for it to show. */
export const REVEAL_PX = 60;
/** A ⊕ this near (px) is on the map, still invisible, so that it fades in when it comes nearer. */
export const ATTACH_PX = 2 * REVEAL_PX;

/** What this needs of a MapLibre Marker. */
export interface RevealMarker {
  getElement(): HTMLElement;
  getLngLat(): LngLat;
  addTo(map: MlMap): unknown;
  remove(): unknown;
}

export interface Reveal {
  /** Check again now (next frame): the ⊕s changed (added, moved, made active or inactive). */
  refresh(): void;
  stop(): void;
}

/** Puts on the map the markers `markers` returns that are near the mouse, toggling `near` on the
 *  ones near enough to show, and all of them (and `inserts-all` on the map's container) while the
 *  last input was touch or pen (styles.css shows every ⊕ then). One check per frame, however fast
 *  the mouse reports. The markers are made off the map: this puts them on it. A ⊕ hidden
 *  (`display: none`: its leg too short on screen) or `inactive` stays off. The ⊕ pressed stays on
 *  until the button is let go, however far the mouse goes: MapLibre ends a marker's drag, with no
 *  `dragend`, when it is removed. */
export function revealNearMouse(map: MlMap, markers: () => readonly RevealMarker[]): Reveal {
  const container = map.getContainer();
  let frame = 0;
  /** The mouse in map container pixels (as `map.project` gives), or null: not over the map. */
  let at: { x: number; y: number } | null = null;
  // Every ⊕ shown: the last input was touch or pen. Until any input, a device with a touch
  // screen starts that way (its user may never move a mouse).
  let all = matchMedia("(any-pointer: coarse)").matches;
  /** What the button went down on, while it is held (a ⊕ being dragged is never taken off). */
  let pressed: Element | null = null;
  container.classList.toggle("inserts-all", all);
  /** Screen distance from the mouse to the marker: to the nearest of its copies a world left or
   *  right (a marker off the map isn't wrapped next to the view by MapLibre). */
  const distance = (m: RevealMarker, p: { x: number; y: number }) => {
    const { lng, lat } = m.getLngLat();
    let d = Infinity;
    for (const w of [0, -360, 360]) {
      const q = map.project([lng + w, lat]);
      d = Math.min(d, Math.hypot(p.x - q.x, p.y - q.y));
    }
    return d;
  };
  const apply = () => {
    frame = 0;
    let again = false;
    for (const m of markers()) {
      const el = m.getElement();
      const usable = el.style.display !== "none" && !el.classList.contains("inactive");
      const d = usable && at ? distance(m, at) : Infinity;
      const attach = usable && (all || d <= ATTACH_PX);
      let near = d <= REVEAL_PX;
      if (attach && !el.isConnected) {
        m.addTo(map);
        // Shown the next frame, so its fade-in runs (from the invisible style it starts with).
        if (near) {
          near = false;
          again = true;
        }
      } else if (!attach && el.isConnected && !(pressed && el.contains(pressed))) m.remove();
      // Only when it changes: a class written (even the same) can make the next frame restyle.
      if (el.classList.contains("near") !== near) el.classList.toggle("near", near);
    }
    if (again) schedule();
  };
  const schedule = () => {
    if (!frame) frame = requestAnimationFrame(apply);
  };
  const onPointer = (e: PointerEvent) => {
    all = e.pointerType !== "mouse";
    container.classList.toggle("inserts-all", all);
    if (all) at = null;
    else {
      // Read at the event (as MapLibre does for its own mouse events), not in the frame after
      // the markers moved; scaled as MapLibre's mousePos, for a scaled (UI zoom) page. The
      // container doesn't move while the map pans under a still mouse.
      const r = container.getBoundingClientRect();
      const sx = container.offsetWidth ? r.width / container.offsetWidth : 1;
      const sy = container.offsetHeight ? r.height / container.offsetHeight : 1;
      at = { x: (e.clientX - r.left) / sx - container.clientLeft, y: (e.clientY - r.top) / sy - container.clientTop };
    }
    schedule();
  };
  const onDown = (e: PointerEvent) => {
    pressed = e.target instanceof Element ? e.target : null;
    onPointer(e);
  };
  const onUp = () => {
    if (!pressed) return;
    pressed = null;
    schedule(); // a ⊕ let go far from the mouse comes off
  };
  const onLeave = (e: PointerEvent) => {
    if (e.pointerType !== "mouse") return; // a lifted finger: keep them shown
    at = null;
    schedule();
  };
  // The map moves under a still mouse too (zoom, pan by keys, follow), and a zoom hides or shows
  // the ⊕s of short legs.
  const onMapMove = () => {
    if (at || all) schedule();
  };
  container.addEventListener("pointermove", onPointer);
  container.addEventListener("pointerdown", onDown);
  container.addEventListener("pointerleave", onLeave);
  // On the window: the button can be let go off the map.
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onUp);
  map.on("move", onMapMove);
  schedule();
  return {
    refresh: schedule,
    stop: () => {
      cancelAnimationFrame(frame);
      container.removeEventListener("pointermove", onPointer);
      container.removeEventListener("pointerdown", onDown);
      container.removeEventListener("pointerleave", onLeave);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      map.off("move", onMapMove);
    },
  };
}
