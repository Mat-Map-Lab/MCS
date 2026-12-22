// LOG REVIEW graph: the plotted fields over the stretch shown, read on a left and a right axis
// (values of very different sizes side by side, e.g. airspeed and servo outputs), flight modes
// shaded behind them. Drag: select a stretch (zoom to it, fit lines; drag its edges to change
// it); Shift+drag: pan; wheel: zoom at the pointer; double-click: the whole log. Values are asked of Rust for the stretch
// shown, thinned to the graph's width, so a long log draws as fast as a short one. When the log
// is the one in DATA > Log Playback the graph is its timeline too: the moment playing and the
// bookmarks drawn, a click plays from there (timeline.ts).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../core/api";
import { getSetting, useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { themeStore } from "../core/theme";
import { bookmarkStore } from "../core/openLog";
import { snapshotStore } from "../core/telemetry";
import { tlogStore } from "../core/tlog";
import { bookmarksHere, playheadAt, seekHere } from "./timeline";
import { BookmarkMenu, type BookmarkMenuAt } from "./BookmarkMenu";
import type { ReviewFit, ReviewSeries, ReviewSummary } from "../core/types";
import { axisRange, useLineColors } from "../panels/tuning/LivePlot";
import { GraphTip } from "../panels/graph/GraphTip";
import {
  type Axis,
  type Plotted,
  type Span,
  ALL_LEVELS,
  LEVELS_KEY,
  MESSAGES_KEY,
  MISSION_KEY,
  cursorStore,
  levelOf,
  docStore,
  fitSelection,
  fitStore,
  fmtTime,
  fmtValue,
  hoverMoment,
  missionEventNear,
  missionEventText,
  modeAt,
  panBy,
  plotStore,
  selectionStore,
  seriesStore,
  setSelection,
  showAll,
  showMoment,
  showSpan,
  textNear,
  unitOf,
  valueAt,
  viewStore,
  zoomAt,
} from "./reviewStore";

const PAD = { left: 58, right: 58, top: 18, bottom: 20 };
/** Pixels a press must move to be a drag (else it is a click). */
const DRAG_PX = 4;
/** How near the pointer must be to an edge of the selection to drag it (px). */
const EDGE_PX = 5;
/** How near a bookmark's line a right-click must be to be its (px). */
const MARK_PX = 5;
/** How long a selection must stay put before its stats are asked for (ms): not on every move of
 *  a drag. */
const STATS_WAIT_MS = 150;

interface Drawn {
  plotted: Plotted;
  data: ReviewSeries;
}

/** The line's value at `t` between the samples either side (null: outside them). */
function lineAt(data: ReviewSeries, t: number): number | null {
  const { time, value } = data;
  let i = 0;
  while (i < time.length && time[i] < t) i++;
  if (i < time.length && time[i] === t) return value[i];
  if (i === 0 || i === time.length) return null;
  const f = (t - time[i - 1]) / (time[i] - time[i - 1]);
  return value[i - 1] + f * (value[i] - value[i - 1]);
}

function axisOf(drawn: Drawn[], axis: Axis, view: Span, ticks: number) {
  let lo = Infinity;
  let hi = -Infinity;
  const take = (v: number | null) => {
    if (v === null || !Number.isFinite(v)) return;
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  };
  for (const { plotted, data } of drawn) {
    if (plotted.axis !== axis) continue;
    for (let i = 0; i < data.time.length; i++) {
      const t = data.time[i];
      if (t >= view.from && t <= view.to) take(data.value[i]);
    }
    // Where the line crosses the edges (a stretch between two samples has none inside it).
    take(lineAt(data, view.from));
    take(lineAt(data, view.to));
  }
  if (lo > hi) return null;
  return axisRange(lo, hi, 0, ticks);
}

function draw(canvas: HTMLCanvasElement, summary: ReviewSummary | null, drawn: Drawn[], colors: string[]) {
  const w = canvas.clientWidth;
  const h = canvas.clientHeight;
  const win = canvas.ownerDocument.defaultView;
  if (!w || !h || !win) return;
  const dpr = win.devicePixelRatio || 1;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const css = win.getComputedStyle(canvas);
  const ink = (name: string) => css.getPropertyValue(name).trim();
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.font = `11px ${css.fontFamily}`;

  const view = viewStore.get();
  const span = view.to - view.from;
  const pw = Math.max(1, w - PAD.left - PAD.right);
  const ph = Math.max(1, h - PAD.top - PAD.bottom);
  const x = (t: number) => PAD.left + ((t - view.from) / span) * pw;
  const target = Math.max(2, Math.floor(ph / 36));
  const axes = { left: axisOf(drawn, "left", view, target), right: axisOf(drawn, "right", view, target) };
  const yOf = (axis: Axis) => {
    const a = axes[axis];
    return a ? (v: number) => PAD.top + (1 - (v - a.lo) / (a.hi - a.lo || 1)) * ph : null;
  };

  // Flight modes: a band each, named at the top.
  const modes = summary?.modes ?? [];
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";
  for (let i = 0; i < modes.length; i++) {
    const a = Math.max(modes[i].time, view.from);
    const b = Math.min(modes[i + 1]?.time ?? summary!.duration, view.to);
    if (b <= a) continue;
    const x0 = x(a);
    const x1 = x(b);
    ctx.globalAlpha = 0.09;
    ctx.fillStyle = colors[modes[i].number % colors.length];
    ctx.fillRect(x0, PAD.top, x1 - x0, ph);
    ctx.globalAlpha = 1;
    ctx.fillStyle = ink("--text-muted");
    ctx.strokeStyle = ink("--row-line");
    ctx.beginPath();
    ctx.moveTo(Math.round(x0) + 0.5, 2);
    ctx.lineTo(Math.round(x0) + 0.5, PAD.top + ph);
    ctx.stroke();
    if (x1 - x0 > 30) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(x0, 0, x1 - x0 - 2, PAD.top);
      ctx.clip();
      ctx.fillText(modes[i].name, x0 + 3, PAD.top - 5);
      ctx.restore();
    }
  }

  // Grid and axis labels.
  ctx.lineWidth = 1;
  ctx.strokeStyle = ink("--row-line");
  ctx.textBaseline = "middle";
  const places = (ticks: number[]) => {
    const step = ticks.length > 1 ? ticks[1] - ticks[0] : 1;
    return Math.min(6, Math.max(0, -Math.floor(Math.log10(step) + 1e-9)));
  };
  for (const axis of ["left", "right"] as const) {
    const a = axes[axis];
    const y = yOf(axis);
    if (!a || !y) continue;
    const p = places(a.ticks);
    const tint = drawn.filter((d) => d.plotted.axis === axis);
    ctx.fillStyle = tint.length === 1 ? colors[tint[0].plotted.color] : ink("--text-muted");
    ctx.textAlign = axis === "left" ? "right" : "left";
    for (const tick of a.ticks) {
      const py = Math.round(y(tick)) + 0.5;
      if (py < PAD.top - 1 || py > PAD.top + ph + 1) continue;
      if (axis === "left" || !axes.left) {
        ctx.beginPath();
        ctx.moveTo(PAD.left, py);
        ctx.lineTo(PAD.left + pw, py);
        ctx.stroke();
      }
      ctx.fillText(tick.toFixed(p), axis === "left" ? PAD.left - 5 : PAD.left + pw + 5, py);
    }
  }
  const tTicks = timeTicks(view, Math.max(2, Math.floor(pw / 90)));
  ctx.fillStyle = ink("--text-muted");
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "center";
  for (const t of tTicks.ticks) {
    const px = Math.round(x(t)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(px, PAD.top);
    ctx.lineTo(px, PAD.top + ph);
    ctx.stroke();
    ctx.fillText(fmtTime(t, tTicks.places), px, h - 5);
  }

  // Mission items as they started (waypoints reached): a dashed line each, numbered at the bottom.
  if (summary && getSetting(MISSION_KEY, true)) {
    ctx.save();
    ctx.strokeStyle = ink("--accent");
    ctx.setLineDash([3, 3]);
    ctx.textAlign = "center";
    ctx.textBaseline = "bottom";
    let lastLabel = -Infinity;
    for (const e of summary.missionEvents) {
      if (e.time < view.from || e.time > view.to) continue;
      const px = Math.round(x(e.time)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(px, PAD.top);
      ctx.lineTo(px, PAD.top + ph);
      ctx.stroke();
      if (px - lastLabel < 24) continue; // crowded: the line alone
      lastLabel = px;
      // A tag at the foot of the line: the item's number.
      const label = String(e.seq);
      const tw = Math.max(14, ctx.measureText(label).width + 6);
      ctx.fillStyle = ink("--accent");
      ctx.fillRect(px - tw / 2, PAD.top + ph - 15, tw, 14);
      ctx.fillStyle = ink("--bg-panel");
      ctx.fillText(label, px, PAD.top + ph - 3);
    }
    ctx.restore();
  }

  // The vehicle's messages: a short tick each at the top, colored by level.
  if (summary && getSetting(MESSAGES_KEY, true)) {
    const levels = getSetting(LEVELS_KEY, ALL_LEVELS);
    const color = { error: ink("--danger"), warn: ink("--warn"), info: ink("--text-muted") };
    ctx.lineWidth = 2;
    // Errors last, so they are drawn over the others.
    for (const level of ["info", "warn", "error"] as const) {
      if (!levels[level]) continue;
      ctx.strokeStyle = color[level];
      ctx.beginPath();
      for (const m of summary.texts) {
        if (m.time < view.from || m.time > view.to || levelOf(m.severity) !== level) continue;
        const px = Math.round(x(m.time)) + 0.5;
        ctx.moveTo(px, PAD.top);
        ctx.lineTo(px, PAD.top + (level === "info" ? 6 : 10));
      }
      ctx.stroke();
    }
    ctx.lineWidth = 1;
  }

  // The selection: a light band between two edge lines (unlike a flight mode's band).
  const sel = selectionStore.get();
  if (sel) {
    ctx.fillStyle = ink("--accent-dim");
    ctx.globalAlpha = 0.18;
    ctx.fillRect(x(sel.from), PAD.top, x(sel.to) - x(sel.from), ph);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = ink("--accent");
    ctx.beginPath();
    for (const t of [sel.from, sel.to]) {
      const px = Math.round(x(t)) + 0.5;
      ctx.moveTo(px, PAD.top);
      ctx.lineTo(px, PAD.top + ph);
    }
    ctx.stroke();
  }

  ctx.save();
  ctx.beginPath();
  ctx.rect(PAD.left, PAD.top - 2, pw, ph + 4);
  ctx.clip();
  ctx.lineWidth = 1.5;
  ctx.lineJoin = "round";
  for (const { plotted, data } of drawn) {
    const y = yOf(plotted.axis);
    if (!y || !data.time.length) continue;
    ctx.strokeStyle = colors[plotted.color];
    ctx.beginPath();
    ctx.moveTo(x(data.time[0]), y(data.value[0]));
    for (let i = 1; i < data.time.length; i++) ctx.lineTo(x(data.time[i]), y(data.value[i]));
    ctx.stroke();
    if (data.time.length < pw / 6) {
      // Few samples: show each.
      ctx.fillStyle = colors[plotted.color];
      for (let i = 0; i < data.time.length; i++) ctx.fillRect(x(data.time[i]) - 1.5, y(data.value[i]) - 1.5, 3, 3);
    }
  }
  // Fitted lines, dashed, over the stretch they were fitted to.
  const fit = fitStore.get();
  if (fit) {
    ctx.setLineDash([6, 4]);
    ctx.lineWidth = 2;
    for (const f of fit.fits) {
      const p = drawn.find((d) => d.plotted.id === f.id)?.plotted;
      const y = p && yOf(p.axis);
      if (!p || !y || f.slope === null || f.intercept === null) continue;
      ctx.strokeStyle = colors[p.color];
      ctx.beginPath();
      ctx.moveTo(x(fit.span.from), y(f.intercept));
      ctx.lineTo(x(fit.span.to), y(f.intercept + f.slope * (fit.span.to - fit.span.from)));
      ctx.stroke();
    }
    ctx.setLineDash([]);
  }
  ctx.restore();

  // Bookmarks of the log playing (DATA > Log Playback): a dashed line each, numbered at the top.
  ctx.save();
  ctx.strokeStyle = ink("--warn");
  ctx.setLineDash([2, 3]);
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  for (const b of bookmarksHere()) {
    if (b.time < view.from || b.time > view.to) continue;
    const px = Math.round(x(b.time)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(px, PAD.top);
    ctx.lineTo(px, PAD.top + ph);
    ctx.stroke();
    const label = String(b.n);
    const tw = Math.max(14, ctx.measureText(label).width + 6);
    ctx.fillStyle = ink("--warn");
    ctx.fillRect(px - tw / 2, PAD.top + 1, tw, 14);
    ctx.fillStyle = ink("--bg-panel");
    ctx.fillText(label, px, PAD.top + 2);
  }
  ctx.restore();

  // The moment playing: a solid line, a mark at its top.
  const head = playheadAt();
  if (head !== null && head >= view.from && head <= view.to) {
    const px = Math.round(x(head)) + 0.5;
    ctx.strokeStyle = ink("--text");
    ctx.fillStyle = ink("--text");
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(px, PAD.top);
    ctx.lineTo(px, PAD.top + ph);
    ctx.stroke();
    ctx.beginPath();
    ctx.moveTo(px - 5, PAD.top - 6);
    ctx.lineTo(px + 5, PAD.top - 6);
    ctx.lineTo(px, PAD.top);
    ctx.fill();
    ctx.lineWidth = 1;
  }

  // The moment pointed at.
  const at = cursorStore.get();
  if (at === null || at < view.from || at > view.to) return;
  ctx.strokeStyle = ink("--text-muted");
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(x(at), PAD.top);
  ctx.lineTo(x(at), PAD.top + ph);
  ctx.stroke();
  for (const { plotted, data } of drawn) {
    const y = yOf(plotted.axis);
    const v = valueAt(data, at);
    if (!y || v === null) continue;
    ctx.beginPath();
    ctx.arc(x(at), y(v), 4, 0, 2 * Math.PI);
    ctx.fillStyle = colors[plotted.color];
    ctx.strokeStyle = ink("--bg-panel");
    ctx.lineWidth = 2;
    ctx.fill();
    ctx.stroke();
  }
}

/** Time grid lines: round seconds, minutes or hours, about `target` of them. */
export function timeTicks(view: Span, target: number): { ticks: number[]; places: number } {
  const raw = (view.to - view.from) / target;
  const steps = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200];
  const step = steps.find((s) => s >= raw) ?? steps[steps.length - 1];
  const ticks: number[] = [];
  for (let t = Math.ceil(view.from / step) * step; t <= view.to + step * 1e-9; t += step) ticks.push(t);
  return { ticks, places: step >= 1 ? 0 : Math.min(3, -Math.floor(Math.log10(step) + 1e-9)) };
}

/** The plotted fields' values for the stretch shown, asked again when it or the fields change.
 *  `el`: an element of the graph, for its own window's animation frames (it may be popped out). */
function useSeries(width: number, el: React.RefObject<HTMLElement | null>): Map<string, ReviewSeries> {
  const plotted = useStore(plotStore);
  const view = useStore(viewStore);
  const { summary, id: doc } = useStore(docStore);
  const data = useStore(seriesStore);
  const setData = (m: Map<string, ReviewSeries>) => seriesStore.set(m);
  const asked = useRef(0);
  const ids = plotted.map((p) => p.id).join("\n");
  useEffect(() => {
    if (!summary || !ids || width < 10) {
      asked.current++; // an answer still coming is out of date
      setData(new Map());
      return;
    }
    const me = ++asked.current;
    const win = el.current?.ownerDocument.defaultView ?? window;
    // At most one request a frame while zooming or panning; the newest answer wins.
    const raf = win.requestAnimationFrame(() => {
      api
        .reviewSeries(ids.split("\n"), view.from, view.to, Math.round(width))
        .then((list) => me === asked.current && setData(new Map(list.map((s) => [s.id, s]))))
        .catch(() => {});
    });
    return () => {
      win.cancelAnimationFrame(raf);
      // Out of date (or the graph is gone: another log's graph mustn't get this answer).
      if (asked.current === me) asked.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the log, not its texts (a .tlog linked)
  }, [doc, ids, view.from, view.to, width]);
  return data;
}

/**
 * Each plotted field's samples, min, max and mean over the selection (for the hover readout),
 * from Rust over every sample (the graph's own values are thinned): asked once the selection
 * stays put, taken from a Fit line of the same stretch and fields if there is one. Null: no
 * selection, or not known yet.
 */
function useSelectionStats(): Map<string, ReviewFit> | null {
  const sel = useStore(selectionStore);
  const plotted = useStore(plotStore);
  const fit = useStore(fitStore);
  const ids = plotted.map((p) => p.id).join("\n");
  const [got, setGot] = useState<{ sel: Span; ids: string; stats: Map<string, ReviewFit> } | null>(null);
  const fitted = !!fit && fit.span === sel && fit.fits.map((f) => f.id).join("\n") === ids;
  useEffect(() => {
    if (!sel || !ids || fitted) return;
    let live = true;
    const wait = setTimeout(() => {
      api
        .reviewFit(ids.split("\n"), sel.from, sel.to)
        .then((fits) => live && setGot({ sel, ids, stats: new Map(fits.map((f) => [f.id, f])) }))
        .catch(() => {}); // the log closed meanwhile
    }, STATS_WAIT_MS);
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [sel, ids, fitted]);
  if (!sel || !ids) return null;
  if (fitted) return new Map(fit.fits.map((f) => [f.id, f]));
  return got && got.sel === sel && got.ids === ids ? got.stats : null;
}

export function LogGraph() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const { summary } = useStore(docStore);
  const plotted = useStore(plotStore);
  const data = useSeries(Math.max(0, width - PAD.left - PAD.right), canvas);
  const colors = useLineColors();
  // Redraw when the theme changes (the canvas reads its colors as it draws).
  useStore(themeStore);
  // Redraw when these are turned on / off.
  useSetting(MISSION_KEY, true);
  useSetting(MESSAGES_KEY, true);
  useSetting(LEVELS_KEY, ALL_LEVELS);
  const drawn: Drawn[] = plotted.flatMap((p) => {
    const d = data.get(p.id);
    return d ? [{ plotted: p, data: d }] : [];
  });
  const stats = useSelectionStats();
  const redraw = useRef(() => {});
  redraw.current = () => canvas.current && draw(canvas.current, summary, drawn, colors);
  useEffect(() => redraw.current());
  useEffect(() => {
    const go = () => redraw.current();
    // The moment playing and the bookmarks move without React (a redraw only).
    // Each snapshot moves the moment playing: redrawn only while this log plays.
    let head: number | null = null;
    const moved = () => {
      const t = playheadAt();
      if (t !== head) {
        head = t;
        go();
      }
    };
    const off = [
      cursorStore.subscribe(go),
      selectionStore.subscribe(go),
      fitStore.subscribe(go),
      tlogStore.subscribe(go),
      bookmarkStore.subscribe(go),
      snapshotStore.subscribe(moved),
    ];
    setWidth(canvas.current?.clientWidth ?? 0);
    const ro = new ResizeObserver(() => {
      setWidth(canvas.current?.clientWidth ?? 0);
      go();
    });
    ro.observe(canvas.current!);
    return () => {
      off.forEach((f) => f());
      ro.disconnect();
    };
  }, []);

  // Right-click: a menu for the moment there (Play from here, Add bookmark here), or for the
  // bookmark whose line is within MARK_PX (Remove bookmark).
  const box = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<BookmarkMenuAt | null>(null);

  // Pointer → moment.
  const timeAt = (clientX: number) => {
    const r = canvas.current!.getBoundingClientRect();
    const v = viewStore.get();
    const frac = (clientX - r.left - PAD.left) / Math.max(1, r.width - PAD.left - PAD.right);
    return v.from + Math.min(1, Math.max(0, frac)) * (v.to - v.from);
  };
  /** The right-click menu at the pointer: a bookmark's when its line is within MARK_PX. */
  const menuAt = (clientX: number, clientY: number): BookmarkMenuAt => {
    const t = timeAt(clientX);
    const v = viewStore.get();
    const pxPerS = Math.max(1, canvas.current!.clientWidth - PAD.left - PAD.right) / Math.max(1e-9, v.to - v.from);
    let near: { n: number; time: number } | null = null;
    for (const b of bookmarksHere()) if (Math.abs(b.time - t) * pxPerS <= MARK_PX && (!near || Math.abs(b.time - t) < Math.abs(near.time - t))) near = b;
    return near ? { x: clientX, y: clientY, passes: [near.time], bookmark: near } : { x: clientX, y: clientY, passes: [t] };
  };
  /** The selection's edge (its time) within EDGE_PX of `clientX`, the nearer one; null: none. */
  const edgeAt = (clientX: number) => {
    const sel = selectionStore.get();
    if (!sel) return null;
    const r = canvas.current!.getBoundingClientRect();
    const v = viewStore.get();
    const px = (t: number) => r.left + PAD.left + ((t - v.from) / (v.to - v.from || 1)) * Math.max(1, r.width - PAD.left - PAD.right);
    const near = [sel.from, sel.to].map((t) => ({ t, d: Math.abs(px(t) - clientX) })).filter((e) => e.d <= EDGE_PX);
    near.sort((a, b) => a.d - b.d);
    return near[0]?.t ?? null;
  };
  // `t`: where the drag started; for an edge, the other edge (which stays).
  const press = useRef<{ x: number; t: number; pan: boolean; moved: boolean; edge?: boolean } | null>(null);
  // The pointer is on the graph: its readout shows (not when the moment comes from elsewhere).
  const [hovering, setHovering] = useState(false);
  const onDown = (e: React.PointerEvent) => {
    if (e.button !== 0 || !summary) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const edge = e.shiftKey ? null : edgeAt(e.clientX);
    const sel = selectionStore.get();
    if (edge !== null && sel) {
      // An edge of the selection: dragged, the other edge stays.
      press.current = { x: e.clientX, t: edge === sel.from ? sel.to : sel.from, pan: false, moved: false, edge: true };
      return;
    }
    press.current = { x: e.clientX, t: timeAt(e.clientX), pan: e.shiftKey, moved: false };
  };
  const onMove = (e: React.PointerEvent) => {
    cursorStore.set(summary ? timeAt(e.clientX) : null);
    if (!hovering) setHovering(true);
    const p = press.current;
    // Over an edge of the selection (or dragging one): the resize pointer.
    canvas.current!.style.cursor = p?.edge || (!p && edgeAt(e.clientX) !== null) ? "ew-resize" : "";
    if (!p) return;
    if (!p.moved && Math.abs(e.clientX - p.x) < DRAG_PX) return;
    p.moved = true;
    if (p.pan) {
      panBy(p.t - timeAt(e.clientX));
    } else {
      const t = timeAt(e.clientX);
      setSelection({ from: Math.min(p.t, t), to: Math.max(p.t, t) });
    }
  };
  const onUp = () => {
    const p = press.current;
    press.current = null;
    if (!p || p.moved || p.pan || p.edge) return;
    // A click: plays from there when this log is the one in Log Playback (the selection stays:
    // its ✕ clears it); else it clears the selection and keeps the moment (Play from here and
    // + Bookmark act on it).
    if (!seekHere(p.t)) {
      setSelection(null);
      showMoment(p.t);
    }
  };
  useEffect(() => {
    // Wheel: zoom at the pointer (sideways wheel or Shift: pan). Not passive, to keep the page
    // from scrolling.
    const el = canvas.current!;
    const onWheel = (e: WheelEvent) => {
      if (!docStore.get().summary) return;
      e.preventDefault();
      const v = viewStore.get();
      const sideways = e.shiftKey ? e.deltaY : e.deltaX;
      if (sideways) panBy((sideways / Math.max(1, el.clientWidth)) * (v.to - v.from));
      else if (e.deltaY) zoomAt(timeAt(e.clientX), e.deltaY > 0 ? 1.25 : 0.8);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  return (
    <div className="log-graph" ref={box}>
      <canvas
        ref={canvas}
        role="img"
        aria-label={t`Log graph`}
        onContextMenu={(e) => {
          e.preventDefault();
          if (summary) setMenu(menuAt(e.clientX, e.clientY));
        }}
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onPointerLeave={() => {
          setHovering(false);
          if (!press.current) hoverMoment(null);
        }}
        onDoubleClick={showAll}
      />
      {summary && !plotted.length && (
        <div className="log-graph-hint">
          <Trans>Click a field on the left to plot it on the left axis, right-click for the right axis.</Trans>
        </div>
      )}
      <SelectionOverlay width={width} colors={colors} />
      {hovering && !press.current?.pan && <LogGraphTip width={width} drawn={drawn} colors={colors} stats={stats} />}
      {menu && <BookmarkMenu at={menu} container={box.current!} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** The readout at the moment pointed at (as the Mission Graph's): the time and flight mode, each
 *  plotted field's value, the waypoint or message there; inside the selection, each field's min,
 *  max and mean over it too. */
function LogGraphTip({ width, drawn, colors, stats }: { width: number; drawn: Drawn[]; colors: string[]; stats: Map<string, ReviewFit> | null }) {
  const at = useStore(cursorStore);
  const sel = useStore(selectionStore);
  const view = useStore(viewStore);
  const { summary } = useStore(docStore);
  const [mission] = useSetting(MISSION_KEY, true);
  const [messages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  if (at === null || at < view.from || at > view.to || !drawn.length) return null;
  const pw = Math.max(1, width - PAD.left - PAD.right);
  const x = PAD.left + ((at - view.from) / (view.to - view.from || 1)) * pw;
  const mode = modeAt(summary, at);
  // A waypoint or message line under the pointer (as the graph bar names it).
  const near = (view.to - view.from) / 150;
  const item = mission ? missionEventNear(summary, at, near) : null;
  const text = messages ? textNear(summary, at, near, levels) : null;
  const selLength = sel ? fmtTime(sel.to - sel.from, 2) : "";
  return (
    <GraphTip x={x} w={width}>
      <div className="muted">
        {fmtTime(at, 2)}
        {mode ? ` · ${mode}` : ""}
      </div>
      {drawn.map(({ plotted: p, data }) => {
        const v = valueAt(data, at);
        const unit = unitOf(summary, p.id);
        return (
          <div key={p.id}>
            <i style={{ background: colors[p.color] }} />
            {p.id}: <b>{v === null ? "—" : fmtValue(v)}</b>
            {v !== null && unit ? ` ${unit}` : ""}
          </div>
        );
      })}
      {item && <div className="muted">{missionEventText(item)}</div>}
      {text && <div className="muted">{text.text}</div>}
      {sel && at >= sel.from && at <= sel.to && (
        <>
          <div className="muted log-tip-section">
            <Trans>Selection ({selLength})</Trans>
          </div>
          {stats ? (
            drawn.map(({ plotted: p }) => {
              const f = stats.get(p.id);
              const min = f ? fmtValue(f.min) : "";
              const max = f ? fmtValue(f.max) : "";
              const mean = f ? fmtValue(f.mean) : "";
              return (
                <div key={p.id}>
                  <i style={{ background: colors[p.color] }} />
                  {f && f.count ? (
                    <Trans>
                      min <b>{min}</b> · max <b>{max}</b> · mean <b>{mean}</b>
                    </Trans>
                  ) : (
                    <span className="muted">
                      <Trans>no samples</Trans>
                    </span>
                  )}
                </div>
              );
            })
          ) : (
            <div className="muted">…</div>
          )}
        </>
      )}
    </GraphTip>
  );
}

/**
 * The stretch selected (drag on the graph): its length and what to do with it, floating at the
 * foot of its band so the graph never changes size: zoom to it, fit a line to each plotted field
 * over it (the table opens above the bar, the lines are drawn on the graph), clear it.
 */
function SelectionOverlay({ width, colors }: { width: number; colors: string[] }) {
  const sel = useStore(selectionStore);
  const fit = useStore(fitStore);
  const view = useStore(viewStore);
  const plotted = useStore(plotStore);
  const { summary } = useStore(docStore);
  const [busy, setBusy] = useState(false);
  // Its own width (the bar, and the fit table once open), so it is kept inside the graph.
  const box = useRef<HTMLDivElement>(null);
  const [boxW, setBoxW] = useState(0);
  useLayoutEffect(() => {
    const w = box.current?.offsetWidth ?? 0;
    if (w !== boxW) setBoxW(w);
  });
  if (!sel || width <= 0) return null;
  const pw = Math.max(1, width - PAD.left - PAD.right);
  const x = (t: number) => PAD.left + Math.min(1, Math.max(0, (t - view.from) / (view.to - view.from || 1))) * pw;
  const from = x(sel.from);
  const to = x(sel.to);
  // From the band's edge toward the side with more room (as the hover readout), moved back in
  // when it is wider than the room there.
  const room = Math.max(0, width - boxW);
  const side = (from + to) / 2 < width / 2 ? { left: Math.min(from, room) } : { right: Math.min(width - to, room) };
  const doFit = async () => {
    setBusy(true);
    try {
      await fitSelection();
    } catch {
      // The log closed meanwhile: nothing to fit.
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="log-selection" ref={box} style={{ ...side, bottom: PAD.bottom + 4, maxHeight: `calc(100% - ${PAD.top + PAD.bottom + 8}px)` }}>
      {fit && (
        <div className="log-fit">
          <table className="log-fit-table">
            <thead>
              <tr>
                <th>
                  <Trans context="table column: a log field">Field</Trans>
                </th>
                <th>
                  <Trans context="table column">Samples</Trans>
                </th>
                <th>
                  <Trans context="table column: minimum">Min</Trans>
                </th>
                <th>
                  <Trans context="table column: maximum">Max</Trans>
                </th>
                <th>
                  <Trans context="table column: average">Mean</Trans>
                </th>
                <th>
                  <Trans context="table column: fitted line's slope per second">Slope (/s)</Trans>
                </th>
                <th>
                  <Trans context="table column: fitted line's value at the selection's start">At start</Trans>
                </th>
                <th title={t`How well the line fits: 1 is every sample on it`}>R²</th>
              </tr>
            </thead>
            <tbody>
              {fit.fits.map((f) => {
                const p = plotted.find((q) => q.id === f.id);
                const unit = unitOf(summary, f.id);
                return (
                  <tr key={f.id}>
                    <td>
                      <span className="log-swatch" style={{ background: p ? colors[p.color] : "transparent" }} /> {f.id}
                      {unit ? ` (${unit})` : ""}
                    </td>
                    <td>{f.count.toLocaleString()}</td>
                    <td>{fmtValue(f.min)}</td>
                    <td>{fmtValue(f.max)}</td>
                    <td>{fmtValue(f.mean)}</td>
                    <td>{fmtValue(f.slope)}</td>
                    <td>{fmtValue(f.intercept)}</td>
                    <td>{f.r2 === null ? "–" : f.r2.toFixed(4)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <div className="log-selection-bar">
        <span>
          {fmtTime(sel.to - sel.from, 2)}{" "}
          <span className="muted">
            ({fmtTime(sel.from, 2)} – {fmtTime(sel.to, 2)})
          </span>
        </span>
        <button onClick={() => showSpan(sel)} title={t`Show only the stretch selected`}>
          <Trans>Zoom to selection</Trans>
        </button>
        <button
          onClick={doFit}
          disabled={!plotted.length || busy}
          title={t`Fit a straight line to each plotted field over the selection (least squares): min, max, mean, slope`}
        >
          <Trans>Fit line</Trans>
        </button>
        <button
          className="log-remove"
          onClick={() => setSelection(null)}
          title={t`Clear the selection (or click the graph)`}
          aria-label={t`Clear the selection`}
        >
          ✕
        </button>
      </div>
    </div>
  );
}
