// One live graph: lines over the last seconds, on a canvas redrawn (outside React) whenever new
// samples arrive. Time runs to the right edge: now, or the moment it was paused. Pointing at it
// marks that moment on every graph sharing its `cursor`, whose numbers are then of that moment.
import { useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { type Store, useStore } from "../../core/store";
import { themeStore } from "../../core/theme";
import { niceTicks } from "../graph/graphs";
import { type Buffer, type Feed, GAP_MS, indexAfter, valueAt } from "./samples";

/** Line colors for dark and light themes, told apart with any color vision in this order (checked
 *  on both built-in themes' panel color). A line keeps its number, whatever else is shown. */
const DARK = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
const LIGHT = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];

export function useLineColors(): string[] {
  return useStore(themeStore).scheme === "light" ? LIGHT : DARK;
}

/** Room for the labels (px). */
const PAD = { left: 46, right: 8, top: 6, bottom: 4 };
const TIMES_HEIGHT = 14;
const TIME_STEPS = [1, 2, 5, 10, 15, 30, 60, 120];

export interface Line {
  id: string;
  color: string;
  /** Its samples now. */
  get: () => Buffer | undefined;
  /** What is shown is the sample times this (display units). */
  factor: number;
}

/** Where the pointer is, as a fraction of the time shown (0 oldest, 1 now); null: nowhere. */
export type Cursor = Store<number | null>;

export interface View {
  feed: Feed;
  /** Seconds shown. */
  seconds: number;
  /** The moment it was paused at, on the samples' clock; null: live. */
  paused: number | null;
  cursor: Cursor;
}

/** The moment whose numbers are shown: under the pointer, else the newest. */
export function momentOf({ feed, seconds, paused, cursor }: View): number {
  const end = paused ?? feed.now;
  const at = cursor.get();
  return at === null ? end : end - (1 - at) * seconds * 1000;
}

/** Re-render about 5 times a second while samples arrive, and at once when the pointer moves:
 *  for the numbers beside a graph. */
export function useLiveNumbers({ feed, cursor }: View) {
  const [, render] = useState(0);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const now = () => {
      clearTimeout(timer);
      timer = undefined;
      render((n) => n + 1);
    };
    const offFeed = feed.subscribe(() => {
      timer ??= setTimeout(now, 200);
    });
    const offCursor = cursor.subscribe(now);
    return () => {
      offFeed();
      offCursor();
      clearTimeout(timer);
    };
  }, [feed, cursor]);
}

/** An axis round the values drawn, at least `least` long, its ends on half steps so it doesn't
 *  creep with every sample. */
export function axisRange(min: number, max: number, least: number, target: number): { lo: number; hi: number; ticks: number[] } {
  const grow = Math.max(0, least - (max - min)) / 2;
  const ticks = niceTicks(min - grow, max + grow, target);
  const half = (ticks.length > 1 ? ticks[1] - ticks[0] : max - min + 2 * grow || 1) / 2;
  const lo = Math.floor((min - grow) / half) * half;
  const hi = Math.ceil((max + grow) / half) * half;
  return { lo, hi, ticks: niceTicks(lo, hi, target) };
}

/** "−30 s", "−2 min", "now". */
export const timeLabel = (s: number) =>
  s === 0 ? t({ message: "now", context: "graph's right edge: the present" }) : s >= 120 && s % 60 === 0 ? `−${s / 60} min` : `−${s} s`;

function draw(canvas: HTMLCanvasElement, view: View, lines: Line[], least: number, showTimes: boolean) {
  const w = canvas.clientWidth;
  const h = canvas.clientHeight;
  const win = canvas.ownerDocument.defaultView;
  if (!w || !h || !win) return; // hidden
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

  const pw = Math.max(1, w - PAD.left - PAD.right);
  const bottom = h - PAD.bottom - (showTimes ? TIMES_HEIGHT : 0);
  const ph = Math.max(1, bottom - PAD.top);
  const end = view.paused ?? view.feed.now;
  const span = view.seconds * 1000;
  const start = end - span;

  // The samples on screen, with one before them so the line comes in from the edge.
  const shown = lines.flatMap((l) => {
    const b = l.get();
    if (!b) return [];
    const from = Math.max(0, indexAfter(b.t, start) - 1);
    const to = indexAfter(b.t, end);
    return to > from ? [{ ...l, b, from, to }] : [];
  });
  let lo = Infinity;
  let hi = -Infinity;
  for (const { b, from, to, factor } of shown) {
    for (let i = from; i < to; i++) {
      if (b.t[i] < start) continue;
      const v = b.v[i] * factor;
      if (v < lo) lo = v;
      if (v > hi) hi = v;
    }
  }
  const axis = lo > hi ? axisRange(0, 1, 0, 2) : axisRange(lo, hi, least, Math.max(2, Math.floor(ph / 32)));
  const x = (t: number) => PAD.left + ((t - start) / span) * pw;
  const y = (v: number) => PAD.top + (1 - (v - axis.lo) / (axis.hi - axis.lo)) * ph;

  // Grid and labels, recessive.
  ctx.lineWidth = 1;
  ctx.strokeStyle = ink("--row-line");
  ctx.fillStyle = ink("--text-muted");
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  const step = axis.ticks.length > 1 ? axis.ticks[1] - axis.ticks[0] : 1;
  const places = Math.min(6, Math.max(0, -Math.floor(Math.log10(step) + 1e-9)));
  for (const tick of axis.ticks) {
    const py = Math.round(y(tick)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(PAD.left, py);
    ctx.lineTo(PAD.left + pw, py);
    ctx.stroke();
    if (shown.length) ctx.fillText(tick.toFixed(places), PAD.left - 5, py);
  }
  const every = TIME_STEPS.find((s) => view.seconds / s <= Math.max(2, pw / 70)) ?? TIME_STEPS[TIME_STEPS.length - 1];
  ctx.textBaseline = "alphabetic";
  for (let s = 0; s <= view.seconds; s += every) {
    const px = Math.round(x(end - s * 1000)) + 0.5;
    ctx.beginPath();
    ctx.moveTo(px, PAD.top);
    ctx.lineTo(px, bottom);
    ctx.stroke();
    if (!showTimes) continue;
    ctx.textAlign = s === 0 ? "right" : s >= view.seconds ? "left" : "center";
    ctx.fillText(s === 0 && view.paused !== null ? t({ message: "paused", context: "graph's right edge while paused" }) : timeLabel(s), px, h - 3);
  }

  ctx.save();
  ctx.beginPath();
  ctx.rect(PAD.left, PAD.top - 2, pw, ph + 4);
  ctx.clip();
  ctx.lineWidth = 2;
  ctx.lineJoin = "round";
  for (const { b, from, to, factor, color } of shown) {
    ctx.strokeStyle = color;
    ctx.beginPath();
    let last = -Infinity;
    // More than two samples a pixel: the lowest and highest of each pixel, in their order.
    const thin = to - from > pw * 2;
    for (let i = from; i < to;) {
      let low = i;
      let high = i;
      const column = Math.floor(x(b.t[i]));
      i++;
      while (thin && i < to && Math.floor(x(b.t[i])) === column) {
        if (b.v[i] < b.v[low]) low = i;
        if (b.v[i] > b.v[high]) high = i;
        i++;
      }
      for (const k of low === high ? [low] : low < high ? [low, high] : [high, low]) {
        if (b.t[k] - last > GAP_MS) ctx.moveTo(x(b.t[k]), y(b.v[k] * factor));
        ctx.lineTo(x(b.t[k]), y(b.v[k] * factor));
        last = b.t[k];
      }
      last = b.t[i - 1];
    }
    ctx.stroke();
  }
  ctx.restore();

  // The moment pointed at.
  const at = view.cursor.get();
  if (at === null) return;
  const moment = start + at * span;
  ctx.strokeStyle = ink("--text-muted");
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(x(moment), PAD.top);
  ctx.lineTo(x(moment), bottom);
  ctx.stroke();
  for (const { b, factor, color } of shown) {
    const v = valueAt(b, moment);
    if (v === null) continue;
    ctx.beginPath();
    ctx.arc(x(moment), y(v * factor), 4, 0, 2 * Math.PI);
    ctx.fillStyle = color;
    ctx.strokeStyle = ink("--bg-panel");
    ctx.lineWidth = 2;
    ctx.fill();
    ctx.stroke();
  }
}

/** `least`: the smallest range of values the axis spans, in display units (so noise in the last
 *  digit isn't blown up). `label`: what it shows, for screen readers. */
export function LivePlot({ view, lines, least, showTimes, label }: { view: View; lines: Line[]; least: number; showTimes: boolean; label: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const redraw = useRef(() => {});
  redraw.current = () => {
    if (canvas.current) draw(canvas.current, view, lines, least, showTimes);
  };
  useEffect(() => redraw.current());
  useEffect(() => {
    const go = () => redraw.current();
    const off = [view.feed.subscribe(go), view.cursor.subscribe(go)];
    const ro = new ResizeObserver(go);
    ro.observe(canvas.current!);
    return () => {
      off.forEach((f) => f());
      ro.disconnect();
    };
  }, [view.feed, view.cursor]);
  const point = (e: React.MouseEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    const at = (e.clientX - r.left - PAD.left) / Math.max(1, r.width - PAD.left - PAD.right);
    view.cursor.set(Math.min(1, Math.max(0, at)));
  };
  return (
    <div className="live-plot">
      <canvas ref={canvas} role="img" aria-label={label} onMouseMove={point} onMouseLeave={() => view.cursor.set(null)} />
    </div>
  );
}
