// The system log as the UI has fetched it (src-tauri/src/syslog.rs keeps the last 2000 lines).
// Fetched only while it is wanted: a System Log panel polls while it is open, Report an Issue
// fetches once.
import { useEffect } from "react";
import { api } from "../../core/api";
import { createStore } from "../../core/store";
import type { LogLevel, LogLine } from "../../core/types";

const KEEP = 2000;

export const logLinesStore = createStore<LogLine[]>([]);

let fetching: Promise<void> | null = null;

/** Fetch the lines not seen yet. */
export function refreshSystemLog(): Promise<void> {
  fetching ??= (async () => {
    try {
      const have = logLinesStore.get();
      const more = await api.systemLog(have.length ? have[have.length - 1].seq : undefined);
      if (more.length) logLinesStore.set([...have, ...more].slice(-KEEP));
    } catch {
      /* not running under Tauri (tests) or the command failed: keep what we have */
    } finally {
      fetching = null;
    }
  })();
  return fetching;
}

let pollers = 0;
let timer: ReturnType<typeof setInterval> | undefined;

/** Fetch new lines every second while a component using this is mounted (one timer however
 *  many System Log panels are open). */
export function useSystemLogPolling() {
  useEffect(() => {
    if (pollers++ === 0) {
      refreshSystemLog();
      timer = setInterval(refreshSystemLog, 1000);
    }
    return () => {
      if (--pollers === 0) clearInterval(timer);
    };
  }, []);
}

/** Most serious first, as in Rust (error < warn < … means "at least as serious"). */
export const LEVELS: LogLevel[] = ["error", "warn", "info", "debug", "trace"];
export const atLeast = (level: LogLevel, min: LogLevel) => LEVELS.indexOf(level) <= LEVELS.indexOf(min);

/** Local time with ms, e.g. 14:05:09.123. */
export function timeText(ms: number): string {
  const d = new Date(ms);
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

/** One line as text, for copying and reports. */
export const lineText = (l: LogLine) => `${timeText(l.timeMs)} ${l.level.toUpperCase().padEnd(5)} ${l.target}: ${l.text}`;
