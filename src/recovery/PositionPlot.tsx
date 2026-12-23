// Where the Flight Map is on FLIGHT: the vehicle around home, north up, with its track since the page
// opened and range rings. Plain SVG, no map: maps are what most likely crashed.
import { useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { formatPosition } from "../core/coords";
import type { VehicleState } from "../core/types";
import { formatQ, useUnits } from "../core/units";

const M_PER_DEG = 111_320;
/** The outer ring's radius in SVG units. */
const RING = 85;
/** Track points kept, and the least distance between two (meters). */
const MAX_TRACK = 600;
const TRACK_STEP = 3;

type Place = { lat: number; lon: number };

/** Meters east and north of `o` (flat: good enough to see where it is). */
function offset(o: Place, p: Place): [east: number, north: number] {
  const dLon = ((p.lon - o.lon + 540) % 360) - 180;
  return [dLon * M_PER_DEG * Math.cos((o.lat * Math.PI) / 180), (p.lat - o.lat) * M_PER_DEG];
}

/** The outer ring's distance: 1, 2 or 5 × 10ⁿ m, at least `m` and 100 m. */
export function ringFor(m: number): number {
  if (!(m > 100)) return 100;
  const ten = 10 ** Math.floor(Math.log10(m));
  return [1, 2, 5, 10].map((k) => k * ten).find((r) => r >= m) ?? 10 * ten;
}

/** Give it a `key` per vehicle: it holds that vehicle's track. */
export function PositionPlot({ v }: { v: VehicleState | null }) {
  const units = useUnits();
  const track = useRef<Place[]>([]);
  if (!v?.hasPosition)
    return (
      <div className="recovery-plot panel-empty">
        <Trans>No position yet.</Trans>
      </div>
    );

  const here = { lat: v.lat, lon: v.lon };
  const list = track.current;
  if (!list.length || Math.hypot(...offset(list[list.length - 1], here)) >= TRACK_STEP) {
    list.push(here);
    if (list.length > MAX_TRACK) list.shift();
  }
  const center = v.home ?? list[0];
  const [east, north] = offset(center, here);
  const ring = ringFor(Math.hypot(east, north));
  const at = (p: Place) => {
    const [e, n] = offset(center, p);
    return `${((e / ring) * RING).toFixed(2)},${((-n / ring) * RING).toFixed(2)}`;
  };
  return (
    <div className="recovery-plot" dir="ltr">
      <svg viewBox="-100 -100 200 200" role="img" aria-label={t`The vehicle around home, north up`}>
        {[1, 0.5].map((k) => (
          <g key={k}>
            <circle r={RING * k} className="ring" />
            <text y={RING * k - 1.5} textAnchor="middle">
              {formatQ("dist", ring * k, 0, units)}
            </text>
          </g>
        ))}
        <path d={`M0 ${-RING}V${RING}M${-RING} 0H${RING}`} className="ring" />
        <text y={-RING - 3} textAnchor="middle" className="north">
          N
        </text>
        <polyline points={[...list, here].map(at).join(" ")} className="track" />
        {v.home && (
          <g>
            <circle r={4} fill="#fff" stroke="#c02020" strokeWidth={1.2} />
            <text y={1.9} textAnchor="middle" className="home">
              H
            </text>
          </g>
        )}
        <g data-testid="vehicle" transform={`translate(${at(here)}) rotate(${v.heading})`}>
          <path d="M0 -6L4.5 5L0 2.5L-4.5 5Z" fill="#ff2020" stroke="#000" strokeWidth={0.6} />
        </g>
      </svg>
      <span className="recovery-plot-position">{formatPosition(v.lat, v.lon)}</span>
    </div>
  );
}
