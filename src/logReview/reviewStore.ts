// LOG REVIEW: the flight log open (.bin, .ulg or .tlog), what is plotted from it and where the graph looks.
// Kept outside React so the graph, the field list and the map share it and it survives the
// screen being hidden. The log itself stays in Rust (src-tauri/src/review.rs); the graph asks
// for the stretch it shows.
import { t } from "@lingui/core/macro";
import { api } from "../core/api";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { reviewLogStore } from "../core/openLog";
import { loadLogPaused, logName } from "../core/tlog";
import type { LogDocs, MetaSet, ReviewFit, ReviewSeries, ReviewSummary, TlogMatch } from "../core/types";

export type Axis = "left" | "right";

/** A field on the graph: its id ("GPS[1].Alt"), the axis it is read on and its line color
 *  (index into the line colors; kept while it is plotted). */
export interface Plotted {
  id: string;
  axis: Axis;
  color: number;
}

/** A stretch of the log, seconds from its start. */
export interface Span {
  from: number;
  to: number;
}

export interface DocState {
  summary: ReviewSummary | null;
  /** Which opening of a log this is (another log, or the same opened again, has another; a
   *  .tlog linked keeps it): what was worked out for the log before is out of date. */
  id: number;
  /** The file being opened. */
  opening: string | null;
  error: string | null;
}

export const docStore = createStore<DocState>({ summary: null, id: 0, opening: null, error: null });

/** A .tlog linked to the open .bin for its texts' severities (a .bin records none for them). */
export interface LinkState {
  /** The .tlog linked (null: none). */
  path: string | null;
  /** Its texts found in the .bin, of how many without a severity. */
  matched: number;
  total: number;
  /** Linking now. */
  busy: boolean;
  error: string | null;
  /** .tlogs recorded while the .bin was logging, the likeliest first (null: still looking). */
  found: TlogMatch[] | null;
  /** The .bin's texts as opened (to unlink). */
  original: ReviewSummary["texts"] | null;
}
const NO_LINK: LinkState = { path: null, matched: 0, total: 0, busy: false, error: null, found: null, original: null };
export const linkStore = createStore<LinkState>(NO_LINK);

/** The logs opened last, the latest first. */
export const RECENT_KEY = "logReview.recent";
const RECENT_MAX = 8;
export const recentLogs = () => getSetting<string[]>(RECENT_KEY, []);
function remember(path: string, ok: boolean) {
  const rest = recentLogs().filter((p) => p !== path);
  setSetting(RECENT_KEY, ok ? [path, ...rest].slice(0, RECENT_MAX) : rest);
}
export const forgetRecent = (path: string) => remember(path, false);
export const plotStore = createStore<Plotted[]>([]);
/** What the graph shows. */
export const viewStore = createStore<Span>({ from: 0, to: 1 });
/** The moment pointed at on the graph (seconds), shown on the map too; null: none. */
export const cursorStore = createStore<number | null>(null);
/** The stretch dragged out on the graph. */
export const selectionStore = createStore<Span | null>(null);
/** Lines fitted to the selection, per plotted field. */
export const fitStore = createStore<{ span: Span; fits: ReviewFit[] } | null>(null);
/** The plotted fields' values for the stretch shown (the graph's last answer), by id. */
export const seriesStore = createStore(new Map<string, ReviewSeries>());
/** The log's parameter documentation (null: none, or not loaded yet). */
export const docsStore = createStore<MetaSet | null>(null);
/** What the open .bin's messages and fields are (ArduPilot's log documentation; null: none). */
export const fieldDocsStore = createStore<LogDocs | null>(null);

/** Show the mission on the graph and the map: waypoints reached, the mission as stored. */
export const MISSION_KEY = "logReview.mission";

/** Show the vehicle's messages on the graph and the map. */
export const MESSAGES_KEY = "logReview.messages";
/** Which messages are shown (Messages tab, graph, map), by level. */
export const LEVELS_KEY = "logReview.levels";

export type Level = "error" | "warn" | "info";
export const LEVELS: { id: Level; label: string }[] = [
  {
    id: "error",
    get label() {
      return t({ message: "Error", context: "message level" });
    },
  },
  {
    id: "warn",
    get label() {
      return t({ message: "Warning", context: "message level" });
    },
  },
  {
    id: "info",
    get label() {
      return t({ message: "Info", context: "message level" });
    },
  },
];
export const ALL_LEVELS: Record<Level, boolean> = { error: true, warn: true, info: true };

/** A text's level: error (emergency … error), warning, info (notice, info, debug). Unknown (a
 *  .bin's texts, without a .tlog linked) counts as info. */
export function levelOf(severity: number | null): Level {
  if (severity === null) return "info";
  return severity <= 3 ? "error" : severity === 4 ? "warn" : "info";
}

/** MAV_SEVERITY's short names (as the Messages panel shows them). */
export const SEVERITY_NAMES = ["EMERG", "ALERT", "CRIT", "ERROR", "WARN", "NOTICE", "INFO", "DEBUG"];

/** Link a .tlog to the open .bin: its texts take the .tlog's severities. */
export async function linkTlog(path: string): Promise<void> {
  const me = shown;
  linkStore.set({ ...linkStore.get(), busy: true, error: null });
  try {
    const r = await api.reviewLinkTlog(path);
    const doc = docStore.get();
    if (me !== shown || !doc.summary) return;
    const original = linkStore.get().original ?? doc.summary.texts;
    docStore.set({ ...doc, summary: { ...doc.summary, texts: r.texts } });
    linkStore.set({ ...linkStore.get(), path, matched: r.matched, total: r.total, busy: false, original });
  } catch (e) {
    if (me === shown) linkStore.set({ ...linkStore.get(), busy: false, error: String(e) });
  }
}

/** Back to the .bin's own severities (none for its texts). */
export function unlinkTlog() {
  const { original } = linkStore.get();
  const doc = docStore.get();
  if (original && doc.summary) docStore.set({ ...doc, summary: { ...doc.summary, texts: original } });
  linkStore.set({ ...linkStore.get(), path: null, matched: 0, total: 0, error: null, original: null });
}

/** The text nearest moment t, within `within` seconds, among the levels shown. */
export function textNear(summary: ReviewSummary | null, t: number, within: number, levels: Record<Level, boolean>) {
  let best: ReviewSummary["texts"][number] | null = null;
  for (const x of summary?.texts ?? [])
    if (levels[levelOf(x.severity)] && Math.abs(x.time - t) <= within && (!best || Math.abs(x.time - t) < Math.abs(best.time - t))) best = x;
  return best;
}

/** Line colors there are (LivePlot's palette). */
export const COLORS = 8;
/** The shortest stretch the graph zooms to (s). */
export const MIN_SPAN = 0.01;

export const fieldId = (message: string, field: string) => `${message}.${field}`;

/** Opens and closes asked of Rust, numbered (counting up, from the clock so a reload keeps
 *  counting up): asks can arrive out of order, Rust goes by the number. */
let asked = Date.now() * 1000;
/** The ask whose log is shown (its answers to later asks are the ones still wanted). */
let shown = asked;

/** Open a log; what was plotted stays plotted where the new log has it. Until it is open the
 *  log shown before stays, linking and all (a log that fails to open changes nothing). */
export async function openLog(path: string): Promise<void> {
  const me = ++asked;
  docStore.set({ ...docStore.get(), opening: path, error: null });
  try {
    const summary = await api.reviewOpen(path, me);
    if (me !== asked) return;
    shown = me;
    const ids = new Set(summary.messages.flatMap((m) => m.fields.map((f) => fieldId(m.name, f.name))));
    plotStore.update((p) => p.filter((x) => ids.has(x.id)));
    viewStore.set({ from: 0, to: Math.max(summary.duration, MIN_SPAN) });
    selectionStore.set(null);
    fitStore.set(null);
    cursorStore.set(null);
    kept = null;
    seriesStore.set(new Map()); // the log before's values
    docsStore.set(null);
    fieldDocsStore.set(null);
    docStore.set({ summary, id: me, opening: null, error: null });
    reviewLogStore.set(summary.path);
    if (summary.format === "bin")
      api
        .reviewFieldDocs()
        .then((d) => me === shown && fieldDocsStore.set(d))
        .catch(() => {}); // offline, none kept: names only
    linkStore.set(NO_LINK);
    remember(path, true);
    // A .bin: look for the .tlog recorded during the same flight.
    if (summary.format === "bin")
      api
        .reviewFindTlogs()
        .then((found) => me === shown && linkStore.set({ ...linkStore.get(), found }))
        .catch(() => me === shown && linkStore.set({ ...linkStore.get(), found: [] }));
    if (summary.firmware !== "Unknown" && summary.params.length)
      api
        .reviewParamDocs()
        .then((d) => me === shown && docsStore.set(d))
        .catch(() => {}); // offline, no docs: names only
  } catch (e) {
    if (me !== asked) return; // a later open or close took over
    docStore.set({ ...docStore.get(), opening: null, error: String(e) });
    remember(path, false); // gone or not a log: off the recent list
  }
}

/** Open a log from LOG REVIEW or at startup (Open with): shown here, and loaded, paused, on
 *  DATA > Log Playback as well (not while a vehicle is connected). Log Playback's own Open log
 *  (LogStart.tsx, `open`) plays it and opens it here with `openLog`. */
export function openLogForBoth(path: string): Promise<void> {
  loadLogPaused(path).catch((err) => {
    const name = logName(path);
    const error = String(err);
    logMessage(t`Could not load ${name} for playback: ${error}`, 3);
  });
  return openLog(path);
}

export function closeLog() {
  const me = ++asked;
  shown = me;
  docStore.set({ summary: null, id: me, opening: null, error: null });
  linkStore.set(NO_LINK);
  selectionStore.set(null);
  fitStore.set(null);
  cursorStore.set(null);
  kept = null;
  seriesStore.set(new Map());
  docsStore.set(null);
  fieldDocsStore.set(null);
  reviewLogStore.set(null);
  api.reviewClose(me).catch(() => {});
}

/** Click on a field: on `axis` if it isn't, off if it already is there. */
export function togglePlot(id: string, axis: Axis) {
  const list = plotStore.get();
  const now = list.find((p) => p.id === id);
  if (now?.axis === axis) plotStore.set(list.filter((p) => p.id !== id));
  else if (now) plotStore.set(list.map((p) => (p.id === id ? { ...p, axis } : p)));
  else {
    const used = new Set(list.map((p) => p.color));
    const color = [...Array(COLORS).keys()].find((c) => !used.has(c)) ?? list.length % COLORS;
    plotStore.set([...list, { id, axis, color }]);
  }
  fitStore.set(null);
}

export function removePlot(id: string) {
  plotStore.update((l) => l.filter((p) => p.id !== id));
  fitStore.update((f) => f && { ...f, fits: f.fits.filter((x) => x.id !== id) });
}

const duration = () => Math.max(docStore.get().summary?.duration ?? 1, MIN_SPAN);

/** Show `span`, kept inside the log and at least MIN_SPAN long. */
export function showSpan({ from, to }: Span) {
  const d = duration();
  let width = Math.min(Math.max(to - from, MIN_SPAN), d);
  if (!Number.isFinite(width)) width = d;
  const start = Math.min(Math.max(from, 0), d - width);
  viewStore.set({ from: start, to: start + width });
}

/** Zoom by `factor` (> 1: out) keeping the moment `at` where it is. */
export function zoomAt(at: number, factor: number) {
  const { from, to } = viewStore.get();
  showSpan({ from: at - (at - from) * factor, to: at + (to - at) * factor });
}

/** Move the view by `seconds`. */
export function panBy(seconds: number) {
  const { from, to } = viewStore.get();
  showSpan({ from: from + seconds, to: to + seconds });
}

export const showAll = () => showSpan({ from: 0, to: duration() });

/** The moment clicked last (a message, a waypoint, a point of a track): the mark goes back to it
 *  when the pointer leaves what it was pointing at. */
let kept: number | null = null;

/** The moment clicked last (showMoment), or null. */
export const keptMoment = () => kept;

/** Show `t` on the graph (moved there if it is outside the stretch shown) and point at it; kept
 *  there when the pointer moves off (hoverMoment(null)). */
export function showMoment(t: number) {
  const v = viewStore.get();
  if (t < v.from || t > v.to) {
    const half = (v.to - v.from) / 2;
    showSpan({ from: t - half, to: t + half });
  }
  kept = t;
  cursorStore.set(t);
}

/** Point at `t` while the pointer is on something of that moment (the graph doesn't move);
 *  null: off it, back to the moment kept. Every view follows the cursor: the graph's line, the
 *  tracks' dots, the message and the waypoint of that moment. */
export function hoverMoment(t: number | null) {
  cursorStore.set(t ?? kept);
}

/** The latest of `times` (sorted) at or before the cursor `t`: its index, or -1. */
export const latestAt = (times: number[], t: number | null) => (t === null ? -1 : indexAtOrBefore(times, t));

/** The EKF's track: POS in a .bin, vehicle_global_position in a .ulg
 *  (vehicle_global_position[0] with several), GLOBAL_POSITION_INT in a .tlog. */
export const isEkfPath = (name: string) => ["POS", "vehicle_global_position", "GLOBAL_POSITION_INT"].includes(name.replace(/\[\d+\]$/, ""));

/** Where the vehicle was at `t` (the EKF's track, else the first): null before any position. */
export function positionAt(summary: ReviewSummary | null, t: number): [number, number] | null {
  const paths = summary?.paths ?? [];
  const p = paths.find((x) => isEkfPath(x.name)) ?? paths[0];
  if (!p) return null;
  const i = indexAtOrBefore(p.time, t);
  return i < 0 ? null : [p.lon[i], p.lat[i]];
}

/** Fit a line to each plotted field over the selection. */
export async function fitSelection(): Promise<void> {
  const span = selectionStore.get();
  const plotted = plotStore.get();
  const ids = plotted.map((p) => p.id);
  if (!span || !ids.length) return;
  const fits = await api.reviewFit(ids, span.from, span.to);
  // Only if the selection and the fields plotted are still the ones fitted.
  if (selectionStore.get() === span && plotStore.get() === plotted) fitStore.set({ span, fits });
}

export function setSelection(span: Span | null) {
  selectionStore.set(span);
  fitStore.set(null);
}

/** "1:05.3", "1:02:03" (from the start of the log). */
export function fmtTime(s: number, places = 1): string {
  // Rounded first, so 59.96 s is 1:00.0, not 0:60.0.
  const scale = 10 ** places;
  const r = Math.round(Math.abs(s) * scale) / scale;
  const neg = s < 0 && r > 0 ? "−" : "";
  s = r;
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  const ss = sec.toFixed(places).padStart(places ? places + 3 : 2, "0");
  return h ? `${neg}${h}:${String(m).padStart(2, "0")}:${ss}` : `${neg}${m}:${ss}`;
}

/** A value as the graph's readouts show it: about 5 significant digits. */
export function fmtValue(v: number | null | undefined): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "–";
  const a = Math.abs(v);
  if (a !== 0 && (a >= 1e7 || a < 1e-4)) return v.toExponential(3);
  return Number(v.toPrecision(6)).toString();
}

/** The unit of a field id, as the log gives it. */
export function unitOf(summary: ReviewSummary | null, id: string): string | undefined {
  if (!summary) return undefined;
  const dot = id.lastIndexOf(".");
  const m = summary.messages.find((x) => x.name === id.slice(0, dot));
  return m?.fields.find((f) => f.name === id.slice(dot + 1))?.unit;
}

/** Index of the last time ≤ t in a sorted array (−1: none). */
export function indexAtOrBefore(times: number[], t: number): number {
  let lo = 0;
  let hi = times.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (times[mid] <= t) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/** The mission item that started nearest moment t, within `within` seconds. */
export function missionEventNear(summary: ReviewSummary | null, t: number, within: number) {
  let best: ReviewSummary["missionEvents"][number] | null = null;
  for (const e of summary?.missionEvents ?? []) if (Math.abs(e.time - t) <= within && (!best || Math.abs(e.time - t) < Math.abs(best.time - t))) best = e;
  return best;
}

/** "WP 3 WAYPOINT": a mission item as the graph and map name it. */
export function missionItemLabel(e: { seq: number; name: string }): string {
  const seq = e.seq;
  const name = e.name;
  return name ? t({ message: `WP ${seq} ${name}`, comment: "WP: waypoint (mission item); name: its MAVLink command, e.g. WAYPOINT" }) : t`WP ${seq}`;
}

/** What a mission event says happened ("WP 3 WAYPOINT reached"): a .tlog and a .ulg
 *  report items reached, a .bin items started. */
export function missionEventText(e: { seq: number; name: string; reached: boolean }): string {
  const item = missionItemLabel(e);
  return e.reached ? t`${item} reached` : t`${item} started`;
}

/** The flight mode at moment t. */
export function modeAt(summary: ReviewSummary | null, t: number): string | null {
  const modes = summary?.modes ?? [];
  const i = indexAtOrBefore(
    modes.map((m) => m.time),
    t,
  );
  return i >= 0 ? modes[i].name : null;
}

/** A series' value at moment t: the last sample at or before it. */
export function valueAt(data: ReviewSeries | undefined, t: number): number | null {
  if (!data) return null;
  const i = indexAtOrBefore(data.time, t);
  return i >= 0 ? data.value[i] : null;
}
