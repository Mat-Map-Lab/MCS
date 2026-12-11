// The UI's part of the startup timeline (src-tauri/src/startup.rs): marks, and the report sent
// once the first frame is on screen. Benchmark: scripts/startup-bench.
import { api } from "./api";
import type { StartupMark } from "./types";

const marked = (name: string) => performance.getEntriesByName(name, "mark").length > 0;

export function startupMark(name: string) {
  if (marked(name)) return;
  performance.mark(name);
  if (awaited.delete(name) && framed && !awaited.size) send();
}

/** Longest the report waits for an awaited mark after the first frame (a map whose code or style
 *  doesn't load still ends startup). */
const AWAIT_MAX_MS = 3000;

/** Marks the report waits for (startupAwait), besides the first frame. */
const awaited = new Set<string>();
let reported = false;
let framed = false;
let sent = false;
const after: (() => void)[] = [];

/**
 * The first screen shows something drawn after its first frame (a map, whose code loads with
 * import()): the report waits for `name` too, so the timeline shows when it is ready and startup
 * ends after it. Ignored once the first frame is reported.
 */
export function startupAwait(name: string) {
  if (!reported && !marked(name)) awaited.add(name);
}

/** Run `fn` when startup is over (the report is sent), or now if it is. */
export function afterStartup(fn: () => void) {
  if (sent) fn();
  else after.push(fn);
}

/** Called when the app shell has rendered: marks the next painted frame and sends the timeline
 *  (after the awaited marks, if any). */
export function reportFirstFrame() {
  if (reported) return;
  reported = true;
  // Two frames: the first callback runs before the paint, the second after it.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      startupMark("ui:first-frame");
      framed = true;
      if (!awaited.size) send();
      else setTimeout(send, AWAIT_MAX_MS);
    }),
  );
}

/** The timeline to Rust (scripts/startup-bench), then what waits for startup to be over. */
function send() {
  if (sent) return;
  sent = true;
  const at = (ms: number) => performance.timeOrigin + ms;
  const marks: StartupMark[] = [{ name: "ui:navigation-start", atMs: at(0) }];
  const nav = performance.getEntriesByType("navigation")[0] as PerformanceNavigationTiming | undefined;
  if (nav) {
    marks.push({ name: "ui:html-received", atMs: at(nav.responseEnd) });
    marks.push({ name: "ui:dom-content-loaded", atMs: at(nav.domContentLoadedEventEnd) });
  }
  for (const p of performance.getEntriesByType("paint")) marks.push({ name: `ui:${p.name}`, atMs: at(p.startTime) });
  for (const m of performance.getEntriesByType("mark")) if (m.name.startsWith("ui:")) marks.push({ name: m.name, atMs: at(m.startTime) });
  api.startupReport(marks).catch(() => {});
  for (const fn of after.splice(0)) fn();
}
