// The UI's part of the startup timeline (src-tauri/src/startup.rs): marks, and the report sent
// once the first frame is on screen. Benchmark: scripts/startup-bench.
import { api } from "./api";
import type { StartupMark } from "./types";

export function startupMark(name: string) {
  if (!performance.getEntriesByName(name, "mark").length) performance.mark(name);
}

let reported = false;

/** Called when the app shell has rendered: marks the next painted frame and sends the timeline. */
export function reportFirstFrame() {
  if (reported) return;
  reported = true;
  // Two frames: the first callback runs before the paint, the second after it.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      startupMark("ui:first-frame");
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
    }),
  );
}
