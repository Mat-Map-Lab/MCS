// Uncaught errors as system log lines that say where they came from: the message alone ("Invalid
// array length" from a minified library line) doesn't say what code threw it.

/** At most this many stack frames in a line: the thrower and its callers, not the whole render loop. */
export const MAX_FRAMES = 8;

/** The first frames of `error`'s stack, innermost first, joined into one line (the system log is a
 *  line per entry): "fn (file:line:col) < caller (file:line:col)". MCS's own origin and Vite's
 *  cache-busting query are left out. Empty when there is no stack. */
export function stackFrames(error: unknown, max = MAX_FRAMES): string {
  const stack = error instanceof Error && typeof error.stack === "string" ? error.stack : "";
  const frames = stack
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.startsWith("at "))
    .map((l) =>
      l
        .slice(3)
        .replace(/(?:https?|tauri):\/\/[^/\s)]+\//g, "")
        .replace(/\?v=[0-9a-f]+/g, ""),
    );
  if (!frames.length) return "";
  const more = frames.length > max ? ` < … ${frames.length - max} more` : "";
  return frames.slice(0, max).join(" < ") + more;
}

/** Lets the first line of each kind through, then one per `periodMs` with how many were skipped:
 *  an error thrown every frame can't flush the system log (2000 lines). */
export function logThrottle(periodMs: number, now: () => number = Date.now) {
  const seen = new Map<string, { at: number; skipped: number }>();
  return (key: string): number | null => {
    const t = now();
    const s = seen.get(key);
    if (s && t - s.at < periodMs) {
      s.skipped++;
      return null;
    }
    if (seen.size > 256) seen.clear();
    seen.set(key, { at: t, skipped: 0 });
    return s?.skipped ?? 0;
  };
}

/** " (and N more like it)" when a throttle skipped any (as Rust's log_throttle::skipped_note). */
export const skippedNote = (n: number) => (n > 0 ? ` (and ${n} more like it)` : "");
