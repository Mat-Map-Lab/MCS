// Tiny Chrome DevTools Protocol client for the benchmarks (scripts/logic-bench, scripts/map-bench):
// raw CDP (evaluate in a dev MCS, network events) on a running MCS with the debug port. Driving
// MCS otherwise (checks, screenshots, tests) uses the e2e driver: e2e/README.md.
//
//   import { connect, page } from "../lib/cdp.mjs";
//   const m = await connect();                 // the main window
//   await m.ev("document.title");              // evaluate in the page (awaits promises)
//   await m.shot("out/data.png");              // screenshot (whole page, or { clip })
//   const p = await connect(page.popout);      // a popped-out window
import fs from "node:fs";
import path from "node:path";

export const PORT = Number(process.env.MCS_CDP_PORT ?? 9334);
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Target filters: the main window, and pop-out windows (dockview loads /popout.html). */
export const page = {
  main: (t) => t.type === "page" && t.url.startsWith("http://localhost:1420/") && !t.url.includes("popout"),
  popout: (t) => t.type === "page" && t.url.includes("popout"),
};

/** Every debuggable target (pages, workers). */
export async function targets() {
  return await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
}

/** Wait up to `ms` for a target matching `filter`. */
export async function waitFor(filter = page.main, ms = 120000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try {
      const t = (await targets()).find(filter);
      if (t) return t;
    } catch {
      /* not up yet */
    }
    await sleep(500);
  }
  throw new Error("no matching CDP target (is MCS running with the debug port?)");
}

/**
 * Connect to a target. Returns:
 *  - cmd(method, params): a raw CDP call
 *  - ev(expression): Runtime.evaluate (awaits promises, returns by value, user gesture on);
 *    logs and returns the exception text on error
 *  - shot(file, { clip }): PNG screenshot; clip = { x, y, width, height } in CSS px
 *  - hover(selector): force :hover on an element (CSS.forcePseudoState), for hover-only UI
 *  - onEvent(f) / offEvents(): CDP events ({ method, params }) after e.g. cmd("Network.enable")
 *  - close()
 */
export async function connect(filter = page.main) {
  const t = await waitFor(filter);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await new Promise((r, j) => {
    ws.onopen = r;
    ws.onerror = j;
  });
  let n = 0;
  const pending = new Map();
  const listeners = new Set();
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id && pending.has(d.id)) {
      pending.get(d.id)(d);
      pending.delete(d.id);
    } else if (d.method) {
      for (const f of listeners) f(d);
    }
  };
  const cmd = (method, params = {}) =>
    new Promise((r) => {
      const id = ++n;
      pending.set(id, r);
      ws.send(JSON.stringify({ id, method, params }));
    });
  const ev = async (expression) => {
    const r = await cmd("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    const err = r.error?.message ?? r.result?.exceptionDetails?.exception?.description;
    if (err) {
      console.log("EVAL ERROR:", err.split("\n")[0]);
      return err;
    }
    return r.result?.result?.value;
  };
  const shot = async (file, { clip } = {}) => {
    const r = await cmd("Page.captureScreenshot", { format: "png", ...(clip ? { clip: { ...clip, scale: 1 } } : {}) });
    if (!r.result) throw new Error(`screenshot failed: ${JSON.stringify(r.error)}`);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, Buffer.from(r.result.data, "base64"));
    console.log("shot", file);
  };
  const hover = async (selector) => {
    await cmd("DOM.enable");
    await cmd("CSS.enable");
    const { result: doc } = await cmd("DOM.getDocument", { depth: -1 });
    const { result } = await cmd("DOM.querySelector", { nodeId: doc.root.nodeId, selector });
    if (!result?.nodeId) return false;
    await cmd("CSS.forcePseudoState", { nodeId: result.nodeId, forcedPseudoClasses: ["hover"] });
    return true;
  };
  const onEvent = (f) => listeners.add(f);
  const offEvents = () => listeners.clear();
  return { cmd, ev, shot, hover, onEvent, offEvents, close: () => ws.close(), target: t };
}

/**
 * In-page helpers, installed as `window.T` by `await m.ev(INSTALL_HELPERS)`. Dev mode only: they
 * import MCS's own modules from the Vite dev server (same instances the app uses).
 *  T.W / T.S / T.nav / T.settings / T.inst: shell/Workspace, shell/screens, shell/navigation,
 *    core/settings, panels/instances; T.load("/src/…") for any other module (same instance the
 *    app uses)
 *  T.api(wsId): a workspace's dockview api ("flightData", "plan", or a user screen's id)
 *  T.screen(id): switch screen
 *  T.q(sel, text?): first visible element matching sel (and containing text)
 *  T.click(sel, text?), T.rightClick(sel, text?): real DOM events (React handles them)
 *  T.group(tabText): the dock group whose tab bar contains tabText
 *  T.escape(): close open menus
 */
export const INSTALL_HELPERS = `(async () => {
  const T = (window.T = {});
  // The URL the app itself loaded the module from: after a hot reload Vite imports it as
  // "…/Workspace.tsx?t=…", and a plain import would load a second, separate copy of it.
  const load = (p) =>
    import(performance.getEntriesByType("resource").map((e) => e.name).filter((n) => new URL(n).pathname === p).pop() ?? p);
  T.load = load;
  T.W = await load("/src/shell/Workspace.tsx");
  T.S = await load("/src/shell/screens.ts");
  T.nav = await load("/src/shell/navigation.ts");
  T.settings = await load("/src/core/settings.ts");
  T.inst = await load("/src/panels/instances.ts");
  T.api = (id) => T.W.workspaces.get()[id]?.api;
  T.screen = (id) => T.nav.screenStore.set(id);
  const visible = (el) => !!(el.offsetParent || el.getClientRects().length);
  T.q = (sel, text, root = document) =>
    [...root.querySelectorAll(sel)].find((e) => visible(e) && (!text || e.textContent.includes(text)));
  const at = (el) => { const r = el.getBoundingClientRect(); return { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }; };
  T.click = (sel, text, root) => { const el = T.q(sel, text, root); if (!el) throw new Error("no " + sel + " " + (text ?? "")); el.click(); return true; };
  // Fired on the innermost element under the target's center, as a real right-click would be
  // (a handler on a child, e.g. a dock tab's, never sees an event dispatched on its parent).
  T.rightClick = (sel, text, root) => {
    const el = T.q(sel, text, root); if (!el) throw new Error("no " + sel + " " + (text ?? ""));
    const p = at(el);
    const hit = el.ownerDocument.elementFromPoint(p.clientX, p.clientY);
    (hit && el.contains(hit) ? hit : el).dispatchEvent(
      new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2, view: el.ownerDocument.defaultView, ...p }));
    return true;
  };
  T.group = (tabText, root = document) =>
    [...root.querySelectorAll(".dv-groupview")].find((g) => [...g.querySelectorAll(".dv-tab")].some((t) => t.textContent.trim() === tabText));
  T.escape = (win = window) => win.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  return "helpers ready";
})()`;
