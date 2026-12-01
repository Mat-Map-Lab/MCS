// DATA map: the autopilot's wind estimate as a small compass. The arrow points where the air is
// going and grows with its strength; under it the speed (display units) and where it comes from.
// Hidden until the vehicle reports wind (ArduPilot WIND / PX4 WIND_COV).
import { useRef } from "react";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { convert, unit, useUnits } from "../../core/units";

/** Wind (m/s) at which the arrow reaches the rim. */
const FULL_SCALE_MS = 15;
/** Below this the arrow is hidden and "Calm" shown. */
const CALM_MS = 0.3;
const R = 38;

export function WindIndicator() {
  const v = useThrottledStore(vehicleStore, 250);
  const units = useUnits();
  // Keep the angle continuous so 350° → 10° turns 20°, not -340°, with the CSS transition.
  const angleRef = useRef<number | null>(null);
  const wind = v?.wind;
  if (!wind) {
    angleRef.current = null;
    return null;
  }

  const to = (wind.direction + 180) % 360; // the way it blows
  const prev = angleRef.current;
  const angle = prev === null ? to : prev + ((((to - prev) % 360) + 540) % 360) - 180;
  angleRef.current = angle;

  const calm = wind.speed < CALM_MS;
  // Square root so light winds still show a clear arrow; capped at the rim.
  const half = 6 + 22 * Math.min(1, Math.sqrt(wind.speed / FULL_SCALE_MS));
  const speed = convert("speed", wind.speed, units);
  const speedUnit = unit("speed", units).label;
  const from = Math.round(wind.direction) % 360;

  // Head / cross wind on the vehicle's current heading, for the tooltip.
  const rel = ((wind.direction - v!.heading) * Math.PI) / 180;
  const head = wind.speed * Math.cos(rel);
  const cross = wind.speed * Math.sin(rel);
  const fmt = (ms: number) => `${convert("speed", Math.abs(ms), units).toFixed(1)} ${speedUnit}`;
  const tip = [
    `Wind from ${String(from).padStart(3, "0")}° at ${fmt(wind.speed)} (autopilot estimate)`,
    `${head >= 0 ? "Headwind" : "Tailwind"} ${fmt(head)}, crosswind ${fmt(cross)} from the ${cross >= 0 ? "right" : "left"}`,
    Math.abs(wind.speedZ) >= 0.1 ? `Vertical ${wind.speedZ > 0 ? "up" : "down"} ${fmt(wind.speedZ)}` : "",
  ].filter(Boolean).join("\n");

  return (
    <div className="wind-indicator" title={tip}>
      <svg viewBox="-42 -42 84 84" width={84} height={84}>
        <circle r={R} className="wind-face" />
        {Array.from({ length: 24 }, (_, i) => {
          const card = i % 6 === 0;
          const a = (i * 15 * Math.PI) / 180;
          const r1 = card ? R - 7 : i % 2 === 0 ? R - 4.5 : R - 2.5;
          return (
            <line
              key={i}
              x1={Math.sin(a) * r1}
              y1={-Math.cos(a) * r1}
              x2={Math.sin(a) * (R - 0.5)}
              y2={-Math.cos(a) * (R - 0.5)}
              className={card ? "wind-tick card" : "wind-tick"}
            />
          );
        })}
        <text y={-R + 13} className="wind-north">N</text>
        {calm ? (
          <circle r={3} className="wind-calm-dot" />
        ) : (
          <g className="wind-arrow" style={{ transform: `rotate(${angle}deg)` }}>
            {/* Tail at the upwind side, head downwind. */}
            <line y1={half} y2={-half + 7} />
            <circle cy={half} r={2.2} />
            <path d={`M 0 ${-half - 1} L 5.5 ${-half + 9} L 0 ${-half + 6.5} L -5.5 ${-half + 9} Z`} />
          </g>
        )}
      </svg>
      <div className="wind-readout">
        {calm ? (
          <span className="wind-speed">Calm</span>
        ) : (
          <>
            <span className="wind-speed">
              {speed.toFixed(speed < 10 ? 1 : 0)}
              <small> {speedUnit}</small>
            </span>
            <span className="wind-from">from {String(from).padStart(3, "0")}°</span>
          </>
        )}
      </div>
    </div>
  );
}
