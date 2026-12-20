// "Link Stats" panel (Data column of the add-panel menu): how well the telemetry link is doing.
// Mission Planner's Link Stats window (totals, rates, quality, longest gap between packets), plus
// trends of the last minutes (quality and losses, throughput, gaps, radio signal), what each
// sender on the link loses, and the telemetry radio's own report. Rust counts (mcs-vehicle
// link_stats.rs); this polls it once a second while the panel is open. Each copy keeps its own
// layout (Full, or Compact: just the main numbers, for a small window), graph and time span, so
// one can watch quality and another the radio.
import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { api } from "../../core/api";
import type { LinkSecond, LinkStatsSnapshot } from "../../core/types";
import { niceTicks } from "../graph/graphs";
import { useLineColors } from "../tuning/LivePlot";
import { usePanelSetting } from "../instances";
import { refitPopout } from "../../shell/popoutFit";
import "./linkStats.css";

const POLL_MS = 1000;
/** No packet for this long: the link reads as silent. */
const SILENT_MS = 3000;

export type TrendKind = "quality" | "throughput" | "gaps" | "signal";
const TRENDS: { id: TrendKind; label: string; tip: string }[] = [
  { id: "quality", label: "Quality", tip: "Percent of packets received each second, and packets lost (red)" },
  { id: "throughput", label: "Throughput", tip: "Bytes per second received and sent" },
  { id: "gaps", label: "Gaps", tip: "The longest wait for a packet each second: dropouts show as spikes" },
  { id: "signal", label: "Signal", tip: "Telemetry radio signal over noise, dB, at the ground and at the vehicle (RADIO_STATUS)" },
];
const SPANS = [60, 300, 600];
/** A stored setting (a profile may bring any value) if it is one of these, else the default. */
const oneOf = <T,>(value: T, allowed: readonly T[], fallback: T): T => (allowed.includes(value) ? value : fallback);

const EMPTY: LinkStatsSnapshot = {
  epoch: 0,
  closed: false,
  countedMs: 0,
  rxBytes: 0,
  rxPackets: 0,
  lost: 0,
  txBytes: 0,
  txPackets: 0,
  rxBytesPerSec: 0,
  rxPacketsPerSec: 0,
  txBytesPerSec: 0,
  txPacketsPerSec: 0,
  quality: null,
  qualityTotal: null,
  maxGapMs: 0,
  silenceMs: null,
  radio: null,
  senders: [],
  history: [],
};

export function bytesText(n: number): string {
  if (n < 1000) return `${Math.round(n)} B`;
  if (n < 1e6) return `${(n / 1e3).toFixed(n < 1e4 ? 2 : 1)} kB`;
  return `${(n / 1e6).toFixed(n < 1e7 ? 2 : 1)} MB`;
}

export const percentText = (p: number | null) => (p === null ? "–" : `${p >= 99.95 ? 100 : p.toFixed(1)}%`);

export function durationText(ms: number): string {
  const s = Math.floor(ms / 1000);
  const [h, m, sec] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), s % 60];
  return h ? `${h} h ${m} min` : m ? `${m} min ${sec} s` : `${sec} s`;
}

/** How the link reads now: a word for it and its color class. */
export function health(s: LinkStatsSnapshot): { level: "good" | "fair" | "poor" | "none"; text: string } {
  if (s.rxPackets === 0) return { level: "none", text: s.closed ? "Link closed" : "Waiting for packets" };
  if (s.closed) return { level: "none", text: "Link closed" };
  if (s.silenceMs !== null && s.silenceMs >= SILENT_MS) return { level: "poor", text: `No packets for ${(s.silenceMs / 1000).toFixed(1)} s` };
  const q = s.quality ?? 100;
  if (q >= 95) return { level: "good", text: "Good link" };
  if (q >= 80) return { level: "fair", text: "Losing some packets" };
  return { level: "poor", text: "Losing many packets" };
}

/** Signal over noise in dB (SiK radios: about 1.9 units per dB). */
const snr = (s: number, n: number) => (s - n) / 1.9;

function usePoll(): [LinkStatsSnapshot, () => void] {
  const [snap, setSnap] = useState<LinkStatsSnapshot>(EMPTY);
  const pollNow = useRef<() => void>(() => {});
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      clearTimeout(timer);
      try {
        const s = await api.linkStats();
        if (alive) setSnap(s);
      } catch {
        /* not running under Tauri (tests) or the command failed: keep what we have */
      }
      if (alive) timer = setTimeout(poll, POLL_MS);
    };
    pollNow.current = poll;
    poll();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, []);
  return [snap, () => pollNow.current()];
}

export type LinkStatsView = "full" | "compact";
const VIEWS: { id: LinkStatsView; label: string; tip: string }[] = [
  { id: "full", label: "Full", tip: "Every total, the radio's report, trends and each sender" },
  { id: "compact", label: "Compact", tip: "The main numbers only (as Mission Planner's Link Stats), for a small window" },
];

export function LinkStatsPanel() {
  const [snap, pollNow] = usePoll();
  const [storedView, setView] = usePanelSetting<LinkStatsView>("linkStats.view", "full");
  const view = oneOf(
    storedView,
    VIEWS.map((v) => v.id),
    "full",
  );
  const reset = async () => {
    try {
      // The counting shown: one that a new link replaced meanwhile isn't cleared.
      await api.linkStatsReset(snap.epoch);
    } finally {
      pollNow();
    }
  };
  const compact = view === "compact";
  // Full ⇄ Compact in a pop-out: the window takes the new layout's size.
  const root = useRef<HTMLDivElement>(null);
  const shownView = useRef(view);
  useEffect(() => {
    if (shownView.current === view) return;
    shownView.current = view;
    refitPopout(root.current);
  }, [view]);

  return (
    <div ref={root} className={compact ? "linkstats compact" : "linkstats"}>
      <HealthBar snap={snap} onReset={reset}>
        <div className="mode-switch linkstats-view" role="tablist" aria-label="Layout">
          {VIEWS.map((v) => (
            <button
              key={v.id}
              role="tab"
              aria-selected={view === v.id}
              className={view === v.id ? "active" : undefined}
              title={v.tip}
              onClick={() => setView(v.id)}
            >
              {/* The hidden bold copy keeps the width when this one becomes active (bold). */}
              <span className="size-stack">
                <span>{v.label}</span>
                <span className="size-hidden" aria-hidden>
                  {v.label}
                </span>
              </span>
            </button>
          ))}
        </div>
      </HealthBar>
      {compact ? <CompactStats snap={snap} /> : <FullStats snap={snap} />}
    </div>
  );
}

/** The link's health in a word, with the quality ring, the layout switch (children) and Reset. */
function HealthBar({ snap, onReset, children }: { snap: LinkStatsSnapshot; onReset: () => void; children: ReactNode }) {
  const h = health(snap);
  const counted = snap.rxPackets ? `${percentText(snap.qualityTotal)} received over ${durationText(snap.countedMs)}` : "Counting starts with the first packet";
  return (
    <div className={`linkstats-health ${h.level}`}>
      <QualityRing value={h.level === "none" ? null : snap.quality} level={h.level} />
      <div className="linkstats-health-text">
        <div className="linkstats-health-word">{h.text}</div>
        {/* The title: the whole line, when a narrow panel cuts it. */}
        <div className="muted small" title={counted}>
          {counted}
        </div>
      </div>
      {children}
      <button className="linkstats-reset" title="Start counting again (totals, longest gap and the graphs)" onClick={onReset}>
        Reset
      </button>
    </div>
  );
}

const lastPacketText = (s: LinkStatsSnapshot) => (s.silenceMs === null ? "–" : `${s.silenceMs} ms ago`);

/** Compact: Mission Planner's rates, losses, quality and longest gap, plus the radio's fade margin and buffer. */
function CompactStats({ snap }: { snap: LinkStatsSnapshot }) {
  const r = snap.radio;
  return (
    <div className="linkstats-compact">
      <h4>Download</h4>
      <Stat label="Bytes/s" value={bytesText(snap.rxBytesPerSec)} />
      <Stat label="Packets/s" value={snap.rxPacketsPerSec.toFixed(0)} />
      <Stat
        label="Lost"
        value={snap.lost.toLocaleString()}
        tip="Missed packets since counting started: gaps in each sender's MAVLink sequence numbers"
        warn={snap.lost > 0}
      />
      <Stat label="Quality" value={percentText(snap.quality)} tip="Packets received out of those sent, over the last 3 s" />
      <Stat label="Max gap" value={`${snap.maxGapMs} ms`} tip="The longest wait between two packets since counting started" />
      <Stat label="Last packet" value={lastPacketText(snap)} warn={(snap.silenceMs ?? 0) >= SILENT_MS} />
      <h4>Upload</h4>
      <Stat label="Bytes/s" value={bytesText(snap.txBytesPerSec)} />
      <Stat label="Packets/s" value={snap.txPacketsPerSec.toFixed(1)} />
      {r && (
        <>
          <h4 title={`RADIO_STATUS from the telemetry radio, ${(r.ageMs / 1000).toFixed(0)} s ago`}>Radio</h4>
          <Stat
            label="Fade margin"
            value={`${r.localSnrDb.toFixed(0)} / ${r.remoteSnrDb.toFixed(0)} dB`}
            tip="Signal over noise at the ground / at the vehicle"
            warn={Math.min(r.localSnrDb, r.remoteSnrDb) < 10}
          />
          <Stat
            label="TX buffer"
            value={`${r.txbuf}%`}
            tip="Free space in the radio's transmit buffer: low means the air rate is too slow for what is sent"
            warn={r.txbuf < 50}
          />
        </>
      )}
    </div>
  );
}

/** Full: every total, the radio's report, a trend and each sender. */
function FullStats({ snap }: { snap: LinkStatsSnapshot }) {
  const [storedTrend, setTrend] = usePanelSetting<TrendKind>("linkStats.trend", "quality");
  const [storedSpan, setSpan] = usePanelSetting<number>("linkStats.span", 300);
  const trend = oneOf(
    storedTrend,
    TRENDS.map((t) => t.id),
    "quality",
  );
  const span = oneOf(storedSpan, SPANS, 300);
  const r = snap.radio;

  return (
    <>
      <div className="linkstats-cards">
        <section className="linkstats-card">
          <h4>Download</h4>
          <Stat label="Bytes" value={bytesText(snap.rxBytes)} tip="Received, as MAVLink 2 frames (signatures not counted)" />
          <Stat label="Bytes/s" value={bytesText(snap.rxBytesPerSec)} />
          <Stat label="Packets" value={snap.rxPackets.toLocaleString()} />
          <Stat label="Packets/s" value={snap.rxPacketsPerSec.toFixed(0)} />
          <Stat label="Lost" value={snap.lost.toLocaleString()} tip="Missed packets: gaps in each sender's MAVLink sequence numbers" warn={snap.lost > 0} />
          <Stat label="Quality" value={percentText(snap.quality)} tip="Packets received out of those sent, over the last 3 s" />
          <Stat label="Max gap" value={`${snap.maxGapMs} ms`} tip="The longest wait between two packets since counting started" />
          <Stat label="Last packet" value={lastPacketText(snap)} warn={(snap.silenceMs ?? 0) >= SILENT_MS} />
        </section>
        <section className="linkstats-card">
          <h4>Upload</h4>
          <Stat label="Bytes" value={bytesText(snap.txBytes)} tip="Sent by MCS, as MAVLink 2 frames" />
          <Stat label="Bytes/s" value={bytesText(snap.txBytesPerSec)} />
          <Stat label="Packets" value={snap.txPackets.toLocaleString()} />
          <Stat label="Packets/s" value={snap.txPacketsPerSec.toFixed(1)} />
        </section>
        {r && (
          <section className="linkstats-card" title={`RADIO_STATUS from the telemetry radio, ${(r.ageMs / 1000).toFixed(0)} s ago`}>
            <h4>Radio</h4>
            <Stat label="Signal, ground" value={`${r.levels.rssi} / noise ${r.levels.noise}`} tip="The ground radio's RSSI and noise, raw 0-255 units" />
            <Stat
              label="Signal, vehicle"
              value={`${r.levels.remrssi} / noise ${r.levels.remnoise}`}
              tip="The vehicle radio's RSSI and noise, raw 0-255 units"
            />
            <Stat
              label="Fade margin"
              value={`${r.localSnrDb.toFixed(0)} / ${r.remoteSnrDb.toFixed(0)} dB`}
              tip="Signal over noise at the ground / at the vehicle"
              warn={Math.min(r.localSnrDb, r.remoteSnrDb) < 10}
            />
            <Stat
              label="TX buffer"
              value={`${r.txbuf}%`}
              tip="Free space in the radio's transmit buffer: low means the air rate is too slow for what is sent"
              warn={r.txbuf < 50}
            />
            <Stat label="RX errors" value={r.rxerrors.toLocaleString()} />
            <Stat label="Corrected" value={r.fixed.toLocaleString()} tip="Packets the radio's error correction repaired" />
          </section>
        )}
      </div>

      <div className="linkstats-trend-bar">
        {TRENDS.map((t) => (
          <button key={t.id} className={trend === t.id ? "active" : undefined} title={t.tip} onClick={() => setTrend(t.id)}>
            {t.label}
          </button>
        ))}
        <span className="linkstats-spans">
          {SPANS.map((s) => (
            <button key={s} className={span === s ? "active" : undefined} onClick={() => setSpan(s)}>
              {s / 60} min
            </button>
          ))}
        </span>
      </div>
      <Trend kind={trend} history={snap.history.slice(-span)} span={span} />

      {snap.senders.length > 0 && (
        <table className="linkstats-senders">
          <thead>
            <tr title="Each system / component on the link, with its own sequence numbers">
              <th>Sender</th>
              <th>Type</th>
              <th>Packets</th>
              <th>Lost</th>
              <th>Quality</th>
              <th>Pkt/s</th>
            </tr>
          </thead>
          <tbody>
            {snap.senders.map((s) => (
              <tr key={`${s.sysid}/${s.compid}`}>
                <td>
                  {s.sysid}/{s.compid}
                </td>
                <td className="muted">{s.mavType ?? "–"}</td>
                <td>{s.packets.toLocaleString()}</td>
                <td className={s.lost ? "warn" : undefined}>{s.lost.toLocaleString()}</td>
                <td>{percentText(s.quality)}</td>
                <td>{s.packetsPerSec.toFixed(1)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </>
  );
}

function Stat({ label, value, tip, warn }: { label: string; value: string; tip?: string; warn?: boolean }) {
  return (
    <div className="linkstats-stat" title={tip}>
      <span className="muted">{label}</span>
      <span className={warn ? "linkstats-value warn" : "linkstats-value"}>{value}</span>
    </div>
  );
}

function QualityRing({ value, level }: { value: number | null; level: string }) {
  const R = 22;
  const C = 2 * Math.PI * R;
  const part = value === null ? 0 : Math.max(0, Math.min(100, value)) / 100;
  return (
    <svg className={`linkstats-ring ${level}`} viewBox="0 0 56 56" aria-label="Link quality">
      <circle cx="28" cy="28" r={R} className="linkstats-ring-track" />
      <circle cx="28" cy="28" r={R} className="linkstats-ring-fill" strokeDasharray={`${C * part} ${C}`} transform="rotate(-90 28 28)" />
      <text x="28" y="32" textAnchor="middle">
        {value === null ? "–" : `${Math.round(value)}%`}
      </text>
    </svg>
  );
}

interface Series {
  label: string;
  color: string;
  values: (number | null)[];
  /** Drawn as bars from 0 instead of a line. */
  bars?: boolean;
  unit: string;
  format: (v: number) => string;
}

/** The series a trend draws from the history. */
export function trendSeries(kind: TrendKind, history: LinkSecond[], colors: string[]): { series: Series[]; min?: number; max?: number; empty?: string } {
  switch (kind) {
    case "quality":
      return {
        min: 0,
        max: 100,
        series: [
          { label: "Lost", color: "var(--danger)", bars: true, unit: "", values: history.map((h) => h.lost), format: (v) => `${v}` },
          {
            label: "Received",
            color: colors[0],
            unit: "%",
            format: (v) => `${v.toFixed(1)}%`,
            values: history.map((h) => (h.rxPackets + h.lost ? (100 * h.rxPackets) / (h.rxPackets + h.lost) : null)),
          },
        ],
      };
    case "throughput":
      return {
        min: 0,
        series: [
          { label: "Received", color: colors[0], unit: "/s", values: history.map((h) => h.rxBytes), format: (v) => `${bytesText(v)}/s` },
          { label: "Sent", color: colors[1], unit: "/s", values: history.map((h) => h.txBytes), format: (v) => `${bytesText(v)}/s` },
        ],
      };
    case "gaps":
      return {
        min: 0,
        series: [
          {
            label: "Longest gap",
            color: colors[3],
            bars: true,
            unit: "ms",
            values: history.map((h) => h.maxGapMs ?? (h.rxPackets ? 0 : null)),
            format: (v) => `${Math.round(v)} ms`,
          },
        ],
      };
    case "signal": {
      if (!history.some((h) => h.radio)) return { series: [], empty: "No telemetry radio report (RADIO_STATUS) in this time" };
      // No fixed floor: signal under the noise is below 0 dB.
      return {
        series: [
          {
            label: "Ground",
            color: colors[0],
            unit: "dB",
            values: history.map((h) => (h.radio ? snr(h.radio.rssi, h.radio.noise) : null)),
            format: (v) => `${v.toFixed(0)} dB`,
          },
          {
            label: "Vehicle",
            color: colors[1],
            unit: "dB",
            values: history.map((h) => (h.radio ? snr(h.radio.remrssi, h.radio.remnoise) : null)),
            format: (v) => `${v.toFixed(0)} dB`,
          },
        ],
      };
    }
  }
}

const H = 140;
const PAD = { left: 40, right: 6, top: 6, bottom: 16 };

function Trend({ kind, history, span }: { kind: TrendKind; history: LinkSecond[]; span: number }) {
  const colors = useLineColors();
  const [hover, setHover] = useState<number | null>(null);
  // Drawn at the width it is shown at, so its labels aren't stretched.
  const box = useRef<HTMLDivElement>(null);
  const [W, setW] = useState(600);
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(([e]) => setW(Math.max(200, Math.round(e.contentRect.width))));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const { series, min, max, empty } = useMemo(() => trendSeries(kind, history, colors), [kind, history, colors]);
  const plotW = W - PAD.left - PAD.right;
  const plotH = H - PAD.top - PAD.bottom;
  // The newest second at the right edge; a short history starts part way along.
  const x = (i: number) => PAD.left + ((span - history.length + i + 0.5) / span) * plotW;

  const lineSeries = series.filter((s) => !s.bars);
  const barSeries = series.filter((s) => s.bars);
  const all = series.flatMap((s) => s.values).filter((v): v is number => v !== null);
  const lo = min ?? Math.min(0, ...all);
  let hi = max ?? Math.max(1, ...all) * 1.1;
  if (kind === "quality") hi = 100;
  const ticks = niceTicks(lo, hi, 4);
  hi = Math.max(hi, ticks[ticks.length - 1] ?? hi);
  const y = (v: number) => PAD.top + plotH - ((v - lo) / (hi - lo || 1)) * plotH;
  // Lost packets: their own scale, on the bottom quarter, so a few stand out against 100%.
  const barMax = Math.max(1, ...barSeries.flatMap((s) => s.values.filter((v): v is number => v !== null)));
  const barScale = kind === "quality" ? (v: number) => (v / barMax) * plotH * 0.25 : (v: number) => PAD.top + plotH - y(v);

  const onMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const px = ((e.clientX - box.left) / box.width) * W;
    const i = Math.round(((px - PAD.left) / plotW) * span - 0.5 - (span - history.length));
    setHover(i >= 0 && i < history.length ? i : null);
  };
  const at = hover ?? history.length - 1;
  const barW = Math.max(1, plotW / span - 0.5);

  return (
    <div className="linkstats-trend" ref={box}>
      <div className="linkstats-legend small">
        {series.map((s) => {
          const v = at >= 0 ? s.values[at] : null;
          return (
            <span key={s.label}>
              <i style={{ background: s.color }} />
              {s.label} <b>{v === null || v === undefined ? "–" : s.format(v)}</b>
            </span>
          );
        })}
        <span className="muted linkstats-when">{hover === null ? "now" : `${history.length - hover} s ago`}</span>
      </div>
      {empty ? (
        <div className="linkstats-empty muted">{empty}</div>
      ) : (
        <svg
          className="linkstats-chart"
          viewBox={`0 0 ${W} ${H}`}
          onPointerMove={onMove}
          onPointerLeave={() => setHover(null)}
          role="img"
          aria-label={`${kind} trend`}
        >
          {ticks.map((t) => (
            <g key={t}>
              <line x1={PAD.left} x2={W - PAD.right} y1={y(t)} y2={y(t)} className="linkstats-grid" />
              <text x={PAD.left - 4} y={y(t) + 3} textAnchor="end" className="linkstats-tick">
                {kind === "throughput" ? bytesText(t) : t}
              </text>
            </g>
          ))}
          <text x={PAD.left} y={H - 3} className="linkstats-tick">
            −{span / 60} min
          </text>
          <text x={W - PAD.right} y={H - 3} textAnchor="end" className="linkstats-tick">
            now
          </text>
          {barSeries.map((s) =>
            s.values.map((v, i) => {
              if (!v) return null;
              const hgt = barScale(v);
              return <rect key={`${s.label}${i}`} x={x(i) - barW / 2} width={barW} y={PAD.top + plotH - hgt} height={hgt} fill={s.color} />;
            }),
          )}
          {lineSeries.map((s) => (
            <path key={s.label} d={path(s.values, x, y)} stroke={s.color} className="linkstats-line" />
          ))}
          {hover !== null && <line x1={x(hover)} x2={x(hover)} y1={PAD.top} y2={PAD.top + plotH} className="linkstats-cursor" />}
        </svg>
      )}
    </div>
  );
}

/** An SVG path through the values; a missing one breaks the line. */
function path(values: (number | null)[], x: (i: number) => number, y: (v: number) => number): string {
  let d = "";
  let pen = false;
  values.forEach((v, i) => {
    if (v === null) {
      pen = false;
      return;
    }
    d += `${pen ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`;
    pen = true;
  });
  return d;
}
