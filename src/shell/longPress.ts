// Long-press opens the right-click menu on a touch screen. iOS Safari never sends `contextmenu`,
// so the menus of the PLAN map's markers and the waypoint table could not be opened there. A
// finger held still for LONG_PRESS_MS sends a `contextmenu` event to what it pressed, so every
// existing handler (marker listeners, React onContextMenu) works unchanged. Hold-to-confirm
// buttons (.confirm-holdable) are held on purpose, so a press on one is never a long-press. The
// map itself has MapLibre's own long-press, which ignores this one while a finger is down, so its
// menu doesn't open twice. Browsers that send their own (Android Chrome) keep theirs and the press sends
// nothing more. Mouse and pen never take part.

export const LONG_PRESS_MS = 500;
/** A finger that moves farther than this (px) is panning or dragging, not pressing. */
const SLOP_PX = 10;
/** How long after the finger lifts its compatibility mouse events may still come (ms). */
const COMPAT_MS = 800;

/** Install on a document (main window or a pop-out), before any menu is open; returns the
 *  uninstall. Listens on the window in the capture phase, ahead of the menus' own listeners
 *  (shell/ContextMenu.tsx closes a menu on any mousedown there). */
export function installLongPress(doc: Document): () => void {
  const win = doc.defaultView ?? window;
  let timer: number | undefined;
  let start: { id: number; x: number; y: number; target: EventTarget | null } | null = null;
  // A menu opened for the current press (ours or the browser's).
  let opened = false;
  let sending = false;
  let expire: number | undefined;

  const cancel = () => {
    if (timer !== undefined) win.clearTimeout(timer);
    timer = undefined;
    start = null;
  };

  const drop = (e: Event) => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };

  const onDown = (e: PointerEvent) => {
    if (e.pointerType !== "touch") {
      opened = false; // the mouse: any click from now on is its own
      return;
    }
    cancel(); // a second finger (pinch) ends the first finger's press
    win.clearTimeout(expire); // the last press's guard must not end during this one
    opened = false;
    if (!e.isPrimary || (e.target as Element | null)?.closest?.(".confirm-holdable")) return;
    start = { id: e.pointerId, x: e.clientX, y: e.clientY, target: e.target };
    timer = win.setTimeout(() => {
      const s = start;
      timer = undefined;
      if (!s || opened) return;
      opened = true;
      sending = true;
      try {
        (s.target as Element | null)?.dispatchEvent(
          new MouseEvent("contextmenu", {
            bubbles: true,
            cancelable: true,
            composed: true,
            clientX: s.x,
            clientY: s.y,
            screenX: s.x,
            screenY: s.y,
            button: 2,
            buttons: 0,
          }),
        );
      } finally {
        sending = false;
      }
    }, LONG_PRESS_MS);
  };

  const onMove = (e: PointerEvent) => {
    if (start && e.pointerId === start.id && Math.hypot(e.clientX - start.x, e.clientY - start.y) > SLOP_PX) cancel();
  };

  const onUp = (e: PointerEvent) => {
    if (start && e.pointerId === start.id) cancel();
    // A touch can end with no compatibility click (a cancelled one sends none), and then nothing
    // would clear `opened`: a later click (Enter on Undo) would be dropped. So it lasts only as
    // long as the lift's own mouse events can take to come.
    if (e.pointerType === "touch" && opened) {
      win.clearTimeout(expire);
      expire = win.setTimeout(() => {
        opened = false;
      }, COMPAT_MS);
    }
  };

  // The browser's own long-press menu event: the first of the two wins.
  const onContextMenu = (e: MouseEvent) => {
    if (sending || !e.isTrusted || (start === null && !opened)) return;
    if (opened) return drop(e); // ours already opened a menu for this press
    opened = true; // the browser's goes through; ours won't fire
    cancel();
  };

  // The finger lifting after a menu opened sends the browser's compatibility mousedown / mouseup /
  // click: dropped, or the mousedown would close the menu it just opened and the click would act
  // under it (on the PLAN map it adds a waypoint).
  const onCompat = (e: MouseEvent) => {
    if (!opened) return;
    if (e.type === "click") opened = false;
    drop(e);
  };

  const listeners: [string, (e: never) => void][] = [
    ["pointerdown", onDown],
    ["pointermove", onMove],
    ["pointerup", onUp],
    ["pointercancel", onUp],
    ["contextmenu", onContextMenu],
    ["mousedown", onCompat],
    ["mouseup", onCompat],
    ["click", onCompat],
  ];
  for (const [type, f] of listeners) win.addEventListener(type, f as EventListener, true);
  return () => {
    cancel();
    win.clearTimeout(expire);
    for (const [type, f] of listeners) win.removeEventListener(type, f as EventListener, true);
  };
}
