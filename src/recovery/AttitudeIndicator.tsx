// A plain SVG artificial horizon for the recovery page. Not the HUD (panels/hud/): that is part of
// what may have crashed.
import { t } from "@lingui/core/macro";

/** SVG units per degree of pitch. */
const PPD = 2;
const LADDER = [-60, -50, -40, -30, -20, -10, 10, 20, 30, 40, 50, 60];

/** `roll`, `pitch` in degrees: right wing down and nose up are positive. */
export function AttitudeIndicator({ roll, pitch }: { roll: number; pitch: number }) {
  const r = Math.round(roll);
  const p = Math.round(pitch);
  return (
    <svg className="recovery-horizon ltr" viewBox="-100 -75 200 150" role="img" aria-label={t`Roll ${r}°, pitch ${p}°`}>
      <g data-testid="horizon" transform={`rotate(${-roll}) translate(0 ${pitch * PPD})`}>
        <rect x={-400} y={-600} width={800} height={600} fill="#2f6fb5" />
        <rect x={-400} y={0} width={800} height={600} fill="#7a5a2c" />
        <line x1={-400} x2={400} y1={0} y2={0} stroke="#fff" strokeWidth={1.5} />
        {LADDER.map((d) => (
          <g key={d} transform={`translate(0 ${-d * PPD})`}>
            <line x1={-18} x2={18} y1={0} y2={0} stroke="#fff" strokeWidth={0.8} />
            <text x={22} y={2.5} fontSize={7} fill="#fff">
              {Math.abs(d)}
            </text>
          </g>
        ))}
      </g>
      <path d="M-45 0H-15L-8 7M45 0H15L8 7" fill="none" stroke="#ffe14d" strokeWidth={3} />
      <circle r={2} fill="#ffe14d" />
      <text x={-96} y={70} fontSize={9} fill="#fff">{`R ${r}°`}</text>
      <text x={96} y={70} fontSize={9} fill="#fff" textAnchor="end">{`P ${p}°`}</text>
    </svg>
  );
}
