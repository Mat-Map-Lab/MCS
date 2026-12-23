// The recovery page's HUD: the default HUD's look and places in plain SVG and text. Not the real one
// (panels/hud/): that is part of what may have crashed.
import { t } from "@lingui/core/macro";
import type { VehicleState } from "../core/types";
import type { Show } from "./show";

/** SVG units per degree of pitch. */
const PPD = 2.6;
const LADDER = [-60, -50, -40, -30, -20, -10, 10, 20, 30, 40, 50, 60];
const BANK = [-60, -45, -30, -20, -10, 0, 10, 20, 30, 45, 60];

export function Hud({ v, show }: { v: VehicleState | null; show: Show }) {
  // Right wing down and nose up are positive.
  const roll = v?.roll ?? 0;
  const pitch = v?.pitch ?? 0;
  const r = Math.round(roll);
  const p = Math.round(pitch);
  return (
    <div className="recovery-hud" dir="ltr">
      <svg viewBox="-100 -75 200 150" preserveAspectRatio="xMidYMid slice" role="img" aria-label={t`Roll ${r}°, pitch ${p}°`}>
        <defs>
          <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0.75" stopColor="#0f4fb0" />
            <stop offset="1" stopColor="#6fb4ff" />
          </linearGradient>
          <linearGradient id="ground" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#9a6a2c" />
            <stop offset="0.3" stopColor="#4a3010" />
          </linearGradient>
        </defs>
        <g data-testid="horizon" transform={`rotate(${-roll}) translate(0 ${pitch * PPD})`}>
          <rect x={-500} y={-500} width={1000} height={500} fill="url(#sky)" />
          <rect x={-500} y={0} width={1000} height={500} fill="url(#ground)" />
          <line x1={-500} x2={500} y1={0} y2={0} stroke="#fff" strokeWidth={0.8} />
          {LADDER.map((d) => (
            <g key={d} transform={`translate(0 ${-d * PPD})`}>
              <line x1={-16} x2={16} y1={0} y2={0} stroke="#fff" strokeWidth={0.7} />
              <text x={18} y={1.6} fontSize={4.5} fill="#fff">
                {d}
              </text>
            </g>
          ))}
        </g>
        <g transform={`rotate(${-roll})`} stroke="#fff" fill="none" strokeWidth={0.7}>
          <path d="M-45.03 -26A52 52 0 0 1 45.03 -26" />
          {BANK.map((a) => (
            <line key={a} y1={-52} y2={-55} transform={`rotate(${a})`} />
          ))}
        </g>
        <path d="M0 -51L-2.5 -46.5H2.5Z" fill="#ff2020" />
        <path d="M-24 0H-9L-4.5 4.5L0 0L4.5 4.5L9 0H24" fill="none" stroke="#ff2020" strokeWidth={1.4} />
      </svg>
      <div className="recovery-hud-heading">{show("heading")}</div>
      <div className="recovery-hud-box start">{show("groundspeed")}</div>
      <div className="recovery-hud-box end">{show("altRel")}</div>
      <div className="recovery-hud-corner start">
        <span>AS {show("airspeed")}</span>
        <span>GS {show("groundspeed")}</span>
        <span>
          {show("batteryVoltage")} {show("batteryCurrent")} {show("batteryRemaining")}
        </span>
      </div>
      <div className="recovery-hud-corner end">
        <b>{v?.modeName ?? "--"}</b>
        <span>
          GPS {show("gpsFix")} {show("gpsSats")}
        </span>
        <span>{show("linkQuality")}</span>
      </div>
      {v && <b className={`recovery-hud-armed${v.armed ? " armed" : ""}`}>{v.armed ? t`ARMED` : t`DISARMED`}</b>}
    </div>
  );
}
