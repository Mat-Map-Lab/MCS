// LOG REVIEW graph: the plotted fields over the stretch shown, read on a left and a right axis
// (values of very different sizes side by side, e.g. airspeed and servo outputs), flight modes
// shaded behind them. Drag: select a stretch (zoom to it, fit lines); Shift+drag: pan; wheel:
// zoom at the pointer; double-click: the whole log. Values are asked of Rust for the stretch
// shown, thinned to the graph's width, so a long log draws as fast as a short one.
import { useEffect, useRef, useState } from "react";
import { api } from "../core/api";
import { getSetting, useSetting } from "../core/settings";
import { useStore } from "../core/store";
import type { ReviewSeries, ReviewSummary } from "../core/types";
import { axisRange, useLineColors } from "../panels/tuning/LivePlot";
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
  fitStore,
  fmtTime,
  panBy,
  plotStore,
  selectionStore,
  seriesStore,
  setSelection,
  showAll,
  valueAt,
  viewStore,
  zoomAt,
} from "./reviewStore";

const PAD = { left: 58, right: 58, top: 18, bottom: 20 };
/** Pixels a press must move to be a drag (else it is a click). */
const DRAG_PX = 4;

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

  // The selection.
  const sel = selectionStore.get();
  if (sel) {
    ctx.fillStyle = ink("--accent-dim");
    ctx.globalAlpha = 0.35;
    ctx.fillRect(x(sel.from), PAD.top, x(sel.to) - x(sel.from), ph);
    ctx.globalAlpha = 1;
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

/** The plotted fields' values for the stretch shown, asked again when it or the fields change. */
function useSeries(width: number): Map<string, ReviewSeries> {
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
    // At most one request a frame while zooming or panning; the newest answer wins.
    const raf = requestAnimationFrame(() => {
      api
        .reviewSeries(ids.split("\n"), view.from, view.to, Math.round(width))
        .then((list) => me === asked.current && setData(new Map(list.map((s) => [s.id, s]))))
        .catch(() => {});
    });
    return () => {
      cancelAnimationFrame(raf);
      // Out of date (or the graph is gone: another log's graph mustn't get this answer).
      if (asked.current === me) asked.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the log, not its texts (a .tlog linked)
  }, [doc, ids, view.from, view.to, width]);
  return data;
}

export function LogGraph() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const { summary } = useStore(docStore);
  const plotted = useStore(plotStore);
  const data = useSeries(Math.max(0, width - PAD.left - PAD.right));
  const colors = useLineColors();
  // Redraw when these are turned on / off.
  useSetting(MISSION_KEY, true);
  useSetting(MESSAGES_KEY, true);
  useSetting(LEVELS_KEY, ALL_LEVELS);
  const drawn: Drawn[] = plotted.flatMap((p) => {
    const d = data.get(p.id);
    return d ? [{ plotted: p, data: d }] : [];
  });
  const redraw = useRef(() => {});
  redraw.current = () => canvas.current && draw(canvas.current, summary, drawn, colors);
  useEffect(() => redraw.current());
  useEffect(() => {
    const go = () => redraw.current();
    const off = [cursorStore.subscribe(go), selectionStore.subscribe(go), fitStore.subscribe(go)];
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

  // Pointer → moment.
  const timeAt = (clientX: number) => {
    const r = canvas.current!.getBoundingClientRect();
    const v = viewStore.get();
    const frac = (clientX - r.left - PAD.left) / Math.max(1, r.width - PAD.left - PAD.right);
    return v.from + Math.min(1, Math.max(0, frac)) * (v.to - v.from);
  };
  const press = useRef<{ x: number; t: number; pan: boolean; moved: boolean } | null>(null);
  const onDown = (e: React.PointerEvent) => {
    if (e.button !== 0 || !summary) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    press.current = { x: e.clientX, t: timeAt(e.clientX), pan: e.shiftKey, moved: false };
  };
  const onMove = (e: React.PointerEvent) => {
    cursorStore.set(summary ? timeAt(e.clientX) : null);
    const p = press.current;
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
    if (p && !p.moved && !p.pan) setSelection(null); // a click clears the selection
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
    <div className="log-graph">
      <canvas
        ref={canvas}
        role="img"
        aria-label="Log graph"
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onPointerLeave={() => !press.current && cursorStore.set(null)}
        onDoubleClick={showAll}
      />
      {summary && !plotted.length && (
        <div className="log-graph-hint">Click a field on the left to plot it on the left axis, right-click for the right axis.</div>
      )}
    </div>
  );
}
