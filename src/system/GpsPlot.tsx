// RTK page: the vehicle's GPS at a glance. A precision scatter (its recent positions around their
// average, rings at round distances, colored by fix type: the cloud shrinks to a dot when RTK
// Fixed takes hold) beside the fix type and satellite count over the last five minutes.
//
// The history is kept while MCS runs (from when the page first opens), for the selected vehicle.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useRef, useState } from "react";
import { snapshotStore, vehicleStore } from "../core/telemetry";
import { formatQ, useUnits } from "../core/units";
import { currentRun, fixClass, fixLegend, HISTORY_S, MAX_SAMPLES, ringDecimals, rings, SAMPLE_HZ, spread, type GpsSample, type LocalPoint } from "./gpsTrack";

let history: GpsSample[] = [];
/** Whose history it is: the connection and the vehicle's system id (another vehicle with the same
 *  id on a later connection starts over). */
let historyOf: string | null = null;

function ownerOf(sysid: number): string {
  return `${snapshotStore.get().link}:${sysid}`;
}

/** Drop what is older than HISTORY_S (the page may have been closed a while) or past MAX_SAMPLES. */
function prune(now: number) {
  const from = now - HISTORY_S * 1000;
  let old = 0;
  while (old < history.length && history[old].t < from) old++;
  if (old) history.splice(0, old);
  if (history.length > MAX_SAMPLES) history.splice(0, history.length - MAX_SAMPLES);
}

function sample() {
  const v = vehicleStore.get();
  // Only a current position: the last one heard, repeated, would look like a perfect fix.
  if (!v?.connected || !v.positionFresh) return;
  const owner = ownerOf(v.sysid);
  if (historyOf !== owner) {
    history = [];
    historyOf = owner;
  }
  history.push({ t: Date.now(), lat: v.lat, lon: v.lon, fix: v.gpsFix, sats: v.gpsSats, hdop: v.gpsHdop });
  prune(Date.now());
}

/** Test hook: start over with these samples, for vehicle `sysid` on the current connection. */
export function setGpsHistory(samples: GpsSample[], sysid: number | null) {
  history = samples;
  historyOf = sysid === null ? null : ownerOf(sysid);
}

const SIZE = 240;
const HALF = SIZE / 2;
/** The history's length, minutes. */
const minutes = HISTORY_S / 60;

export function GpsPlot() {
  const [, setTick] = useState(0);
  const [all, setAll] = useState(false);
  useEffect(() => {
    const id = setInterval(() => {
      sample();
      setTick((n) => n + 1);
    }, 1000 / SAMPLE_HZ);
    return () => clearInterval(id);
  }, []);

  const v = vehicleStore.get();
  if (v) prune(Date.now());
  const samples = v && historyOf === ownerOf(v.sysid) ? history : [];
  const last = samples[samples.length - 1];
  const now = fixClass(v?.connected ? v.gpsFix : 0);

  return (
    <section className="rtk-stream" aria-label={t`Vehicle GPS`}>
      <h3>
        <Trans>Vehicle GPS</Trans>
      </h3>
      {!v?.connected ? (
        <p className="muted">
          <Trans>No vehicle connected.</Trans>
        </p>
      ) : (
        <>
          <div className="gps-now">
            <span className={`gps-fix-chip ${now.cls}`}>
              <i aria-hidden="true" />
              {now.label}
            </span>
            <span>
              <span className="muted">
                <Trans>Satellites</Trans>
              </span>{" "}
              {v.gpsSats === 255 ? "–" : v.gpsSats}
            </span>
            <span>
              <span className="muted">HDOP</span> {v.gpsHdop >= 99 ? "–" : v.gpsHdop.toFixed(2)}
            </span>
            <span className="relay-access gps-scope" role="group" aria-label={t`Scatter shows`}>
              <button
                type="button"
                className={all ? "" : "active"}
                aria-pressed={!all}
                onClick={() => setAll(false)}
                title={t`The positions since the fix type last changed`}
              >
                <Trans comment="scatter plot: only the positions since the fix type last changed">This fix</Trans>
              </button>
              <button
                type="button"
                className={all ? "active" : ""}
                aria-pressed={all}
                onClick={() => setAll(true)}
                title={plural(minutes, { one: "Every position of the last minute", other: "Every position of the last # minutes" })}
              >
                <Trans context="scatter plot: every position kept">All</Trans>
              </button>
            </span>
            <button
              type="button"
              disabled={!samples.length}
              onClick={() => {
                history = [];
                setTick((n) => n + 1);
              }}
              title={t`Start the plots over (after moving the vehicle, say)`}
            >
              <Trans context="button: start the plots over">Clear</Trans>
            </button>
          </div>
          {!last ? (
            <p className="muted">
              <Trans>Waiting for a position…</Trans>
            </p>
          ) : (
            <div className="gps-plots">
              <Scatter samples={all ? samples : currentRun(samples)} />
              <Timeline samples={samples} />
            </div>
          )}
          <ul className="gps-legend" aria-label={t`Fix types`}>
            {fixLegend().map((f) => (
              <li key={f.cls}>
                <i className={f.cls} aria-hidden="true" />
                {f.cls === "fix-3d" ? "2D / 3D" : f.cls === "fix-dgps" ? "DGPS / PPP" : f.label}
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

export function Scatter({ samples }: { samples: GpsSample[] }) {
  const units = useUnits();
  const [hover, setHover] = useState<LocalPoint | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const s = spread(samples)!;
  const { extent, rings: rs } = rings(s.max);
  const px = (HALF - 14) / extent;
  const x = (e: number) => HALF + e * px;
  const y = (n: number) => HALF - n * px;
  const dist = (m: number) => formatQ("short", m, ringDecimals(extent / 10), units);
  const newest = s.points[s.points.length - 1];
  const t0 = samples[0].t;
  const span = Math.max(1, newest.sample.t - t0);
  const count = samples.length;

  const onMove = (ev: React.MouseEvent) => {
    const r = svg.current!.getBoundingClientRect();
    const mx = ((ev.clientX - r.left) / r.width) * SIZE;
    const my = ((ev.clientY - r.top) / r.height) * SIZE;
    let best: LocalPoint | null = null;
    let bd = 12 * 12;
    for (const p of s.points) {
      const d = (x(p.e) - mx) ** 2 + (y(p.n) - my) ** 2;
      if (d <= bd) [best, bd] = [p, d];
    }
    setHover(best);
  };

  return (
    <figure className="gps-scatter">
      <svg
        ref={svg}
        className="ltr"
        viewBox={`0 0 ${SIZE} ${SIZE}`}
        role="img"
        aria-label={scatterLabel(dist(s.cep50), dist(s.r95))}
        onMouseMove={onMove}
        onMouseLeave={() => setHover(null)}
      >
        <line className="gps-axis" x1={HALF} y1={6} x2={HALF} y2={SIZE - 6} />
        <line className="gps-axis" x1={6} y1={HALF} x2={SIZE - 6} y2={HALF} />
        <text className="gps-tick" x={HALF + 4} y={14}>
          {t({ message: "N", context: "compass point" })}
        </text>
        {rs.map((r) => (
          <g key={r}>
            <circle className="gps-ring" cx={HALF} cy={HALF} r={r * px} />
            {r * px >= 28 && (
              <text className="gps-tick" x={HALF + r * px * 0.707 + 3} y={HALF - r * px * 0.707 - 3}>
                {formatQ("short", r, ringDecimals(r), units)}
              </text>
            )}
          </g>
        ))}
        <circle className="gps-cep" cx={HALF} cy={HALF} r={s.cep50 * px} />
        {s.points.map((p, i) =>
          p === newest ? null : (
            <circle
              key={i}
              className={`gps-dot ${fixClass(p.sample.fix).cls}`}
              cx={x(p.e)}
              cy={y(p.n)}
              r={2.5}
              opacity={0.25 + (0.75 * (p.sample.t - t0)) / span}
            />
          ),
        )}
        <circle className={`gps-dot gps-newest ${fixClass(newest.sample.fix).cls}`} cx={x(newest.e)} cy={y(newest.n)} r={5} />
        {hover && <circle className="gps-hover" cx={x(hover.e)} cy={y(hover.n)} r={7} />}
      </svg>
      {hover && (
        <div className="gps-tip" style={{ left: `${(x(hover.e) / SIZE) * 100}%`, top: `${(y(hover.n) / SIZE) * 100}%` }}>
          <b>{fixClass(hover.sample.fix).label}</b>
          <span>{offsetText(dist(Math.abs(hover.e)), hover.e >= 0, dist(Math.abs(hover.n)), hover.n >= 0)}</span>
          <span className="muted">{ago(Date.now() - hover.sample.t)}</span>
        </div>
      )}
      <figcaption>
        <span>
          <span className="muted">
            <Trans comment="half the positions are within this distance of their average">Half within</Trans>
          </span>{" "}
          {dist(s.cep50)}
        </span>
        <span>
          <span className="muted">
            <Trans comment="95% of the positions are within this distance of their average">95% within</Trans>
          </span>{" "}
          {dist(s.r95)}
        </span>
        <span className="muted">{plural(count, { one: "# position", other: "# positions" })}</span>
      </figcaption>
    </figure>
  );
}

const TL_W = 340;
const GUTTER = 22;
const BAND_H = 12;
const SATS_H = 80;

function Timeline({ samples }: { samples: GpsSample[] }) {
  const [hover, setHover] = useState<GpsSample | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  // The right edge is "now": the newest sample is drawn as old as it is.
  const end = Math.max(Date.now(), samples[samples.length - 1].t);
  const start = end - HISTORY_S * 1000;
  const x = (t: number) => GUTTER + ((t - start) / (end - start)) * (TL_W - GUTTER);
  const maxSats = Math.max(12, ...samples.map((s) => (s.sats === 255 ? 0 : s.sats)));
  const satTop = Math.ceil(maxSats / 5) * 5;
  const sy = (n: number) => BAND_H + 10 + (1 - n / satTop) * (SATS_H - 4);
  const gap = 3000 / SAMPLE_HZ;

  // The fix band: a run of one class is one rectangle; a gap in the samples breaks it.
  const runs: { from: number; to: number; cls: string; label: string }[] = [];
  samples.forEach((s, i) => {
    const f = fixClass(s.fix);
    const prev = runs[runs.length - 1];
    const next = samples[i + 1]?.t ?? s.t + 1000 / SAMPLE_HZ;
    if (prev && prev.cls === f.cls && i > 0 && s.t - samples[i - 1].t <= gap) prev.to = Math.min(next, s.t + gap);
    else runs.push({ from: s.t, to: Math.min(next, s.t + gap), cls: f.cls, label: f.label });
  });
  let path = "";
  samples.forEach((s, i) => {
    if (s.sats === 255) return;
    const brk = i === 0 || s.t - samples[i - 1].t > gap || samples[i - 1].sats === 255;
    path += `${brk ? "M" : "L"}${x(s.t).toFixed(1)},${sy(s.sats).toFixed(1)}`;
  });

  const onMove = (ev: React.MouseEvent) => {
    const r = svg.current!.getBoundingClientRect();
    const t = start + ((((ev.clientX - r.left) / r.width) * TL_W - GUTTER) / (TL_W - GUTTER)) * (end - start);
    let best: GpsSample | null = null;
    for (const s of samples) if (!best || Math.abs(s.t - t) < Math.abs(best.t - t)) best = s;
    setHover(best && Math.abs(best.t - t) < gap ? best : null);
  };
  const H = BAND_H + SATS_H + 24;

  return (
    <figure className="gps-timeline">
      <div className="gps-label muted">{plural(minutes, { one: "Fix type, satellites: last minute", other: "Fix type, satellites: last # minutes" })}</div>
      <svg
        ref={svg}
        className="ltr"
        viewBox={`0 0 ${TL_W} ${H}`}
        role="img"
        aria-label={t`Fix type and satellite count over time`}
        onMouseMove={onMove}
        onMouseLeave={() => setHover(null)}
      >
        {runs.map((r, i) => (
          <rect key={i} className={`gps-band ${r.cls}`} x={x(r.from)} y={0} width={Math.max(1, x(r.to) - x(r.from) - 1)} height={BAND_H} rx={3} />
        ))}
        {[0, satTop / 2, satTop].map((n) => (
          <g key={n}>
            <line className="gps-grid" x1={GUTTER} x2={TL_W} y1={sy(n)} y2={sy(n)} />
            <text className="gps-tick" x={GUTTER - 4} y={sy(n) + 3} textAnchor="end">
              {n}
            </text>
          </g>
        ))}
        <path className="gps-sats" d={path} />
        <text className="gps-tick" x={GUTTER} y={H - 2}>
          −{minutes} min
        </text>
        <text className="gps-tick" x={TL_W} y={H - 2} textAnchor="end">
          {t({ message: "now", context: "graph's right edge: the present" })}
        </text>
        {hover && (
          <>
            <line className="gps-cross" x1={x(hover.t)} x2={x(hover.t)} y1={0} y2={BAND_H + SATS_H + 10} />
            {hover.sats !== 255 && <circle className="gps-sats-dot" cx={x(hover.t)} cy={sy(hover.sats)} r={4} />}
          </>
        )}
      </svg>
      {hover && (
        <div className="gps-tip" style={{ left: `${(x(hover.t) / TL_W) * 100}%`, top: "0" }}>
          <b>{fixClass(hover.fix).label}</b>
          <span>{satsText(hover.sats === 255 ? "–" : String(hover.sats), hover.hdop >= 99 ? "–" : hover.hdop.toFixed(2))}</span>
          <span className="muted">{ago(end - hover.t)}</span>
        </div>
      )}
    </figure>
  );
}

function scatterLabel(half: string, most: string): string {
  return t`Position scatter: half the positions within ${half} of the average, 95% within ${most}`;
}

/** A point's offset from the average: "1.2 m E, 0.4 m N". */
function offsetText(east: string, isEast: boolean, north: string, isNorth: boolean): string {
  const ew = isEast ? t({ message: "E", context: "compass point" }) : t({ message: "W", context: "compass point" });
  const ns = isNorth ? t({ message: "N", context: "compass point" }) : t({ message: "S", context: "compass point" });
  return t({ message: `${east} ${ew}, ${north} ${ns}`, comment: "a point's distance east or west, then north or south, of the average" });
}

function satsText(sats: string, hdop: string): string {
  return t`${sats} satellites, HDOP ${hdop}`;
}

function ago(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 2) return t({ message: "now", context: "how long ago: just now" });
  if (s < 60) return t`${s} s ago`;
  const min = Math.floor(s / 60);
  const sec = s % 60;
  return t`${min} min ${sec} s ago`;
}
