// Toasts: short messages over the bottom of the window that fade away on their own. They float
// above everything, so nothing in the layout moves when one appears or goes. Use them for the
// outcome of something the user just did (done, refused, failed); a message about a field the
// user is filling in stays next to that field.
import { t } from "@lingui/core/macro";

export type ToastSeverity = "info" | "warn" | "bad";

export interface ToastOptions {
  /** Color and the default time it stays: info (blue), warn (amber), bad (red, the default). */
  severity?: ToastSeverity;
  /** The window to show it in: the document of the element clicked. Default: the window the
   *  user last worked in (a pop-out window, or the main one). */
  doc?: Document;
  /** How long it stays, in milliseconds (hovering it keeps it up). */
  ms?: number;
}

const DEFAULT_MS: Record<ToastSeverity, number> = { info: 4000, warn: 6000, bad: 8000 };
/** At most this many at once; the oldest goes first. */
const MAX_SHOWN = 4;
const FADE_MS = 200;

// The window the user last worked in. A popped-out panel runs in the main window's JS, so a
// message from a store (not from a click) would otherwise always show in the main window.
let activeWindow: Window = window;
function track(win: Window) {
  const mark = () => (activeWindow = win);
  win.addEventListener("focus", mark);
  win.addEventListener("pointerdown", mark, true);
  // A pop-out closing hands back to the main window. Not on the main window itself: nothing is left
  // to hand to, and Chromium refuses unload listeners there (Permissions-Policy: unload).
  if (win === window) return;
  win.addEventListener("unload", () => {
    if (activeWindow === win) activeWindow = window;
  });
}
track(window);
/** Called for each new pop-out window (windowing.ts). */
export const trackToastWindow = track;

function stackIn(doc: Document): HTMLElement {
  let stack = doc.querySelector<HTMLElement>(".toast-stack");
  if (!stack) {
    stack = doc.createElement("div");
    stack.className = "toast-stack";
    stack.setAttribute("role", "status");
    stack.setAttribute("aria-live", "polite");
    doc.body.appendChild(stack);
  }
  return stack;
}

function dismiss(el: HTMLElement) {
  if (el.classList.contains("leaving")) return;
  el.classList.add("leaving");
  setTimeout(() => el.remove(), FADE_MS);
}

/** Show a toast. The same text shown again while it is up restarts its time instead of
 *  adding a second one. Click a toast to close it. */
export function toast(text: string, opts: ToastOptions = {}) {
  const severity = opts.severity ?? "bad";
  const ms = opts.ms ?? DEFAULT_MS[severity];
  const doc = opts.doc ?? (activeWindow.closed ? document : activeWindow.document);
  const stack = stackIn(doc);
  const same = [...stack.querySelectorAll<HTMLElement>(".toast:not(.leaving)")].find((t) => t.textContent === text && t.classList.contains(severity));
  const el = same ?? doc.createElement("div");
  if (!same) {
    el.className = `toast ${severity}`;
    el.textContent = text;
    el.title = t`Click to close`;
    el.addEventListener("click", () => dismiss(el));
    stack.appendChild(el);
    const shown = stack.querySelectorAll<HTMLElement>(".toast:not(.leaving)");
    for (let i = 0; i < shown.length - MAX_SHOWN; i++) dismiss(shown[i]!);
  }
  // Time it out; hovering holds it, leaving restarts the time.
  const timers = el as HTMLElement & { _toastTimer?: number; _toastArm?: () => void };
  const arm = () => {
    clearTimeout(timers._toastTimer);
    timers._toastTimer = window.setTimeout(() => dismiss(el), ms);
  };
  if (timers._toastArm) {
    el.removeEventListener("mouseleave", timers._toastArm);
  } else {
    el.addEventListener("mouseenter", () => clearTimeout(timers._toastTimer));
  }
  timers._toastArm = arm;
  el.addEventListener("mouseleave", arm);
  arm();
}
