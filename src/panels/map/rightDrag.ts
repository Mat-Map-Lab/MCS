// A right-button drag turns the map (2D: rotate and tilt; 3D: the view), and the browser still sends
// a contextmenu event when the button is let go: no map menu for it. A right-click (or the menu
// key) still opens one.

/** How far the pointer may move between a right press and its release for it to be a click (px). */
export const RIGHT_DRAG_PX = 4;

/** Watches right presses on `el` (capture: ahead of the map's own handlers). `dragged(e)`, asked
 *  by a contextmenu handler: the press before it moved more than RIGHT_DRAG_PX. */
export function rightDragGuard(el: HTMLElement) {
  let down: { x: number; y: number } | null = null;
  const onDown = (e: PointerEvent | MouseEvent) => {
    if (e.button === 2) down = { x: e.clientX, y: e.clientY };
  };
  el.addEventListener("pointerdown", onDown, true);
  el.addEventListener("mousedown", onDown, true);
  return {
    dragged(e: MouseEvent): boolean {
      const d = down;
      down = null;
      return !!d && Math.hypot(e.clientX - d.x, e.clientY - d.y) > RIGHT_DRAG_PX;
    },
    dispose() {
      el.removeEventListener("pointerdown", onDown, true);
      el.removeEventListener("mousedown", onDown, true);
    },
  };
}
