// Pop-out window sizes, so a small panel doesn't open huge and a map doesn't fill the screen.
// Most panels ("scaled", the default) open at 75% of their size in the grid (popOutGroup,
// windowing.ts). A panel with a fixed layout of its own (`popoutSize: "content"` in the registry:
// Link Stats, Simulator) gets a window just big enough for it: no scroll bars, the least area,
// kept on its monitor (src-tauri/src/popouts.rs). Panels that fill any width (tile grids, lists,
// Actions' buttons) or change size as data arrives (EKF, Vibration) stay "scaled".
//
// Fitted when the panel arrives in the pop-out (a few times as it loads), only while the window
// holds that one group and the user hasn't resized it; a panel whose layout changes on request
// (Link Stats' Full / Compact) refits with `refitPopout`.
import { api } from "../core/api";
import type { PanelDef } from "../panels/registry";

/** Set in each pop-out by Rust (`create_popout_window`): its window label. */
type PopoutWindow = Window & { __MCS_WINDOW_LABEL__?: string };

/** How a module's pop-out window is sized. */
export function popoutSizing(def: PanelDef | undefined): "content" | "scaled" {
  return def?.popoutSize ?? "scaled";
}

/** A "scaled" pop-out: this part of the panel's size in the grid. */
export const SCALED_POPOUT = 0.75;

/** The page size each window was last fitted to (CSS px): another size means the user resized it. */
const fitted = new WeakMap<Window, { w: number; h: number }>();

/** The smallest size the panel in `host` (a PanelHost) needs without scroll bars, in CSS px. */
export function naturalSize(host: HTMLElement): { w: number; h: number } {
  // What takes any width doesn't set it: graphs and canvases (drawn to the width they get) and
  // text cut with an ellipsis (made to be cut).
  const win = host.ownerDocument.defaultView ?? window;
  const anyWidth = [...host.querySelectorAll<HTMLElement | SVGElement>("*")].filter(
    (e) => e instanceof win.SVGSVGElement || e instanceof win.HTMLCanvasElement || win.getComputedStyle(e).textOverflow === "ellipsis",
  );
  const contain = anyWidth.map((e) => e.style.contain);
  anyWidth.forEach((e) => (e.style.contain = "inline-size"));
  const saved = host.style.cssText;
  host.style.flex = "none";
  host.style.height = "max-content";
  host.style.width = "min-content";
  const minW = Math.ceil(host.getBoundingClientRect().width);
  // The narrowest width is often not the smallest window: a little wider, a grid takes a second
  // column and the window gets much shorter. Take the least area (the narrower of near ties).
  const tries: { w: number; h: number }[] = [];
  for (let w = minW; w <= minW * 1.5; w += 4) {
    host.style.width = `${w}px`;
    tries.push({ w, h: Math.ceil(host.getBoundingClientRect().height) });
  }
  host.style.cssText = saved;
  anyWidth.forEach((e, i) => (e.style.contain = contain[i]));
  const least = Math.min(...tries.map((t) => t.w * t.h));
  return tries.find((t) => t.w * t.h <= least * 1.05)!;
}

/** Size the pop-out window showing `host` to fit its panel (`force`: even if the user resized it). */
export function fitPopout(host: HTMLElement | null, force = false) {
  const win = host?.ownerDocument.defaultView as PopoutWindow | null | undefined;
  const label = win?.__MCS_WINDOW_LABEL__;
  if (!host || !win || !label || win.closed) return;
  // A split window is sized by the user; a hidden tab has nothing to measure.
  if (win.document.querySelectorAll(".dv-groupview").length !== 1 || !host.getClientRects().length) return;
  const last = fitted.get(win);
  if (!force && last && (last.w !== win.innerWidth || last.h !== win.innerHeight)) return;
  const box = host.getBoundingClientRect();
  const need = naturalSize(host);
  // The window's page is the panel plus what is around it (tab bar, borders).
  const w = Math.max(160, need.w + win.innerWidth - box.width);
  const h = Math.max(80, need.h + win.innerHeight - box.height);
  if (Math.abs(w - win.innerWidth) < 1 && Math.abs(h - win.innerHeight) < 1) {
    fitted.set(win, { w: win.innerWidth, h: win.innerHeight });
    return;
  }
  const dpr = win.devicePixelRatio || 1;
  fitted.set(win, { w: -1, h: -1 }); // until the new size is known: no other fit meanwhile
  api
    .resizePopout(label, Math.ceil(w * dpr), Math.ceil(h * dpr))
    // What it became (Rust keeps it on the monitor), once the page has its new size.
    .then(() => win.setTimeout(() => fitted.set(win, { w: win.innerWidth, h: win.innerHeight }), 150))
    .catch(() => fitted.delete(win));
}

/** A panel's layout changed on request (Link Stats: Full / Compact): refit its pop-out window. */
export function refitPopout(el: HTMLElement | null) {
  fitPopout(el?.closest<HTMLElement>(".panel-host") ?? null, true);
}
