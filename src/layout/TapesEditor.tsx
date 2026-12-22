// LAYOUT > AHRS / HUD > "Speed tape" and "Altitude tape": which airspeed the speed tape shows,
// its color bands (where each limit comes from, which bands show, how wide), which altitude the
// altitude tape shows, and each tape's target marker. Saved as they change; the HUD preview next
// to them follows.
import type { ReactNode } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { unit, useUnits } from "../core/units";
import { currentName, isKnownAirspeed, limitSpeeds, speedParam } from "../panels/hud/speedParams";
import {
  ALT_SOURCES,
  ALT_SOURCE_KEY,
  type AltTapeSource,
  BAND_COLOR,
  type Band,
  DEFAULT_ALT_SOURCE,
  DEFAULT_SPEED_BANDS,
  DEFAULT_SPEED_SOURCE,
  DEFAULT_TARGETS,
  type Limit,
  type LimitSource,
  MAX_MARKER,
  MAX_WIDTH,
  MIN_MARKER,
  MIN_WIDTH,
  SPEED_BANDS_KEY,
  SPEED_SOURCES,
  SPEED_SOURCE_KEY,
  type SpeedTapeSource,
  TARGETS_KEY,
  type Tape,
  type TargetShape,
  getSpeedBands,
  getSpeedTapeSource,
  getTargetStyles,
  getAltTapeSource,
  resetSpeedBands,
  setAltTapeSource,
  setSpeedBands,
  setSpeedTapeSource,
  setTargetStyle,
} from "../panels/hud/tapeStyle";
import { UnitInput } from "../shell/UnitInput";
import { metaFor, metaStore, paramStore, singleParamStore } from "../vehicle/paramStore";
import "./layout.css";

// Labels and hints are getters / functions: read when shown, in the language of the moment.
const LIMIT_ROWS: { key: Limit; label: string; hint: string; from: string }[] = [
  {
    key: "max",
    get label() {
      return t({ message: "Maximum", context: "airspeed limit" });
    },
    get hint() {
      return t`Yellow above this speed`;
    },
    get from() {
      return t`Maximum speed from`;
    },
  },
  {
    key: "min",
    get label() {
      return t({ message: "Minimum", context: "airspeed limit" });
    },
    get hint() {
      return t`Green from this speed up to the maximum`;
    },
    get from() {
      return t`Minimum speed from`;
    },
  },
  {
    key: "stall",
    get label() {
      return t({ message: "Stall", context: "airspeed limit" });
    },
    get hint() {
      return t`Red below this speed, yellow from it up to the minimum. 0 or missing: red below the minimum, as ArduPilot then uses the minimum as the stall speed`;
    },
    get from() {
      return t`Stall speed from`;
    },
  },
];
const BAND_ROWS: { key: Band; label: string }[] = [
  {
    key: "high",
    get label() {
      return t`Yellow above maximum`;
    },
  },
  {
    key: "normal",
    get label() {
      return t`Green, minimum to maximum`;
    },
  },
  {
    key: "caution",
    get label() {
      return t`Yellow, stall to minimum`;
    },
  },
  {
    key: "low",
    get label() {
      return t`Red below stall`;
    },
  },
];
/** A tape's target marker texts (one message each, so each can be translated whole). */
function targetText(tape: Tape) {
  return tape === "speed"
    ? {
        style: t`Airspeed target style`,
        showMarker: t`Show airspeed target marker`,
        size: t`Airspeed target marker size`,
        showBar: t`Show airspeed target bar`,
        width: t`Airspeed target bar width`,
        reset: t`Default airspeed target marker`,
      }
    : {
        style: t`Altitude target style`,
        showMarker: t`Show altitude target marker`,
        size: t`Altitude target marker size`,
        showBar: t`Show altitude target bar`,
        width: t`Altitude target bar width`,
        reset: t`Default altitude target marker`,
      };
}
const shapeLabel = (shape: TargetShape) =>
  shape === "tick" ? t({ message: "Tick", context: "target marker shape" }) : t({ message: "Chevron", context: "target marker shape" });
const SHAPES: TargetShape[] = ["tick", "chevron"];
const OWN = "(own value)";
const isAirspeed = (name: string) => /AIRSPEED|AIRSPD|ARSPD/.test(name);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The speed tape's airspeed modes, as the editor offers them. */
export const SPEED_SOURCE_TEXT: Record<SpeedTapeSource, { label: string; hint: string }> = {
  autopilot: {
    get label() {
      return t`Autopilot's airspeed`;
    },
    get hint() {
      return t`Switches by itself to the airspeed the autopilot flies on: the sensor (AIR), the synthetic estimate (SYN; worked out by MCS while an unused sensor still reports), or the reported airspeed dimmed when it flies on none (NO SRC). PX4 and others: the reported airspeed.`;
    },
  },
  reported: {
    get label() {
      return t`Reported airspeed`;
    },
    get hint() {
      return t`The airspeed the autopilot sends (VFR_HUD): the sensor's reading whenever a sensor works, even one the autopilot no longer uses. Dimmed when the autopilot isn't flying on it.`;
    },
  },
  synthetic: {
    get label() {
      return t`Synthetic estimate`;
    },
    get hint() {
      return t`Ground speed minus the autopilot's wind estimate, worked out by MCS the way ArduPilot works out its synthetic airspeed (close to it, not identical). "---" until there is a wind estimate; dimmed when the autopilot isn't flying on it.`;
    },
  },
};

function PxSlider(props: { text: string; label: string; min?: number; max?: number; disabled?: boolean; value: number; onChange: (n: number) => void }) {
  const { text, label, min = MIN_WIDTH, max = MAX_WIDTH, disabled, value, onChange } = props;
  return (
    <label className="size-row" title={t`In px at the default HUD size; it grows and shrinks with the tape`}>
      {text}
      <input
        type="range"
        aria-label={label}
        disabled={disabled}
        min={min}
        max={max}
        step={1}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
      />
      <span>{value} px</span>
    </label>
  );
}

function ShowBox({ text, label, on, onChange }: { text: string; label: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <label className="color-row">
      <input type="checkbox" aria-label={label} checked={on} onChange={(e) => onChange(e.target.checked)} />
      {text}
    </label>
  );
}

/** A titled part of a tape's section. */
function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="tape-part">
      <div className="tape-part-title">{title}</div>
      {children}
    </div>
  );
}

/** Which airspeed the speed tape shows. */
export function SpeedSourceFields() {
  useSetting(SPEED_SOURCE_KEY, DEFAULT_SPEED_SOURCE); // re-render on change
  const mode = getSpeedTapeSource();
  return (
    <div className="speed-source" role="radiogroup" aria-label={t`Airspeed shown`}>
      {SPEED_SOURCES.map((s) => (
        <label key={s} className={`speed-source-option ${mode === s ? "on" : ""}`} title={SPEED_SOURCE_TEXT[s].hint}>
          <input type="radio" name="hud-speed-source" checked={mode === s} onChange={() => setSpeedTapeSource(s)} />
          <span>
            <span className="speed-source-label">
              {SPEED_SOURCE_TEXT[s].label}
              {s === DEFAULT_SPEED_SOURCE ? ` ${t`(default)`}` : ""}
            </span>
            <span className="muted small">{SPEED_SOURCE_TEXT[s].hint}</span>
          </span>
        </label>
      ))}
    </div>
  );
}

/** The altitude tape's references, as the editor offers them. */
export const ALT_SOURCE_TEXT: Record<AltTapeSource, { label: string; hint: string }> = {
  relative: {
    get label() {
      return t`Relative (above home)`;
    },
    get hint() {
      return t`Height above the home position, as the autopilot reports it. Shown with its unit alone, as before.`;
    },
  },
  msl: {
    get label() {
      return t`Absolute (MSL)`;
    },
    get hint() {
      return t`Height above mean sea level, as the autopilot reports it. "MSL" shows after the unit.`;
    },
  },
  terrain: {
    get label() {
      return t`Above terrain (AGL)`;
    },
    get hint() {
      return t`Height above the ground under the vehicle, from the vehicle's own terrain database (ArduPilot TERRAIN_ENABLE). "AGL" shows after the unit; "---" while the vehicle reports no terrain height there; yellow when its terrain reports have paused for over 3 s (the last height it sent). The target bar keeps the climb or descent still to go.`;
    },
  },
};

/** Which altitude the altitude tape shows. */
export function AltSourceFields() {
  useSetting(ALT_SOURCE_KEY, DEFAULT_ALT_SOURCE); // re-render on change
  const mode = getAltTapeSource();
  return (
    <div className="speed-source" role="radiogroup" aria-label={t`Altitude shown`}>
      {ALT_SOURCES.map((s) => (
        <label key={s} className={`speed-source-option ${mode === s ? "on" : ""}`} title={ALT_SOURCE_TEXT[s].hint}>
          <input type="radio" name="hud-alt-source" checked={mode === s} onChange={() => setAltTapeSource(s)} />
          <span>
            <span className="speed-source-label">
              {ALT_SOURCE_TEXT[s].label}
              {s === DEFAULT_ALT_SOURCE ? ` ${t`(default)`}` : ""}
            </span>
            <span className="muted small">{ALT_SOURCE_TEXT[s].hint}</span>
          </span>
        </label>
      ))}
    </div>
  );
}

/** The speed tape's color bands. */
export function SpeedBandsFields() {
  useSetting(SPEED_BANDS_KEY, {}); // re-render on change
  useStore(singleParamStore);
  useStore(metaStore);
  const params = useStore(paramStore).params;
  useThrottledStore(vehicleStore, 500); // another vehicle: other parameter names and values
  const units = useUnits();
  const s = getSpeedBands();

  // Parameters that hold a speed in m/s (the dictionary says so), airspeeds first. Kept under
  // their current names, shown as the vehicle calls them (ArduPlane 4.5 renamed them).
  const defaults = LIMIT_ROWS.map((r) => DEFAULT_SPEED_BANDS.limits[r.key].param);
  const speeds = params
    .map((p) => p.name)
    .filter((n) => metaFor(n)?.units === "m/s" || isKnownAirspeed(n))
    .map(currentName);
  const others = speeds.filter((n) => !isAirspeed(n));
  const nameHere = (n: string) => speedParam(n)?.name ?? n;

  const speedsNow = limitSpeeds();
  const { stall, min, max } = speedsNow;
  const wrongOrder =
    (stall !== null && min !== null && stall > min) || (min !== null && max !== null && min >= max) || (stall !== null && max !== null && stall >= max);

  const setLimit = (k: Limit, patch: Partial<LimitSource>) => setSpeedBands({ limits: { ...s.limits, [k]: { ...s.limits[k], ...patch } } });

  return (
    <>
      <div className="muted small">
        <Trans>Color bands on the inside edge (planes and VTOLs). Each limit is a vehicle parameter, or a speed you enter.</Trans>
      </div>
      {LIMIT_ROWS.map((r) => {
        const l = s.limits[r.key];
        const airspeeds = [...new Set([...defaults, ...speeds.filter(isAirspeed), ...(others.includes(l.param) ? [] : [l.param])])];
        const p = l.from === "param" ? speedParam(l.param) : undefined;
        return (
          <div key={r.key} className="speed-limit" title={r.hint}>
            <span>{r.label}</span>
            <select
              aria-label={r.from}
              value={l.from === "value" ? OWN : l.param}
              onChange={(e) =>
                // Your own value starts at the speed used until now.
                e.target.value === OWN
                  ? setLimit(r.key, { from: "value", value: speedsNow[r.key] ?? l.value })
                  : setLimit(r.key, { from: "param", param: e.target.value })
              }
            >
              <option value={OWN}>{t`Enter a speed`}</option>
              <optgroup label={t`Airspeed parameters`}>
                {airspeeds.map((n) => (
                  <option key={n} value={n}>
                    {nameHere(n)}
                  </option>
                ))}
              </optgroup>
              {others.length > 0 && (
                <optgroup label={t`Other speeds (m/s)`}>
                  {others.map((n) => (
                    <option key={n} value={n}>
                      {n}
                    </option>
                  ))}
                </optgroup>
              )}
            </select>
            <span />
            {l.from === "value" ? (
              <label>
                <UnitInput q="speed" value={l.value} onChange={(v) => v !== null && v > 0 && setLimit(r.key, { value: v })} style={{ width: 64 }} />{" "}
                {unit("speed", units).label}
              </label>
            ) : (
              <span className="muted small">
                {!p
                  ? t`Not read from a vehicle`
                  : `${Number(p.speed.toFixed(2))} m/s${p.speed <= 0 ? ` ${r.key === "stall" ? t`(the minimum is used)` : t`(not set)`}` : ""}`}
              </span>
            )}
          </div>
        );
      })}
      {wrongOrder && (
        <div className="small aoa-error">
          <Trans>These speeds don't go up from stall to minimum to maximum, so some bands are missing.</Trans>
        </div>
      )}
      {BAND_ROWS.map((b) => (
        <label key={b.key} className="color-row aoa-row">
          <input type="checkbox" checked={s.show[b.key]} onChange={(e) => setSpeedBands({ show: { ...s.show, [b.key]: e.target.checked } })} />
          <span className="aoa-swatch" style={{ background: BAND_COLOR[b.key] }} />
          {b.label}
        </label>
      ))}
      <PxSlider text={t`Width`} label={t`Airspeed colors width`} value={s.width} onChange={(width) => setSpeedBands({ width })} />
      <button
        disabled={same(s, DEFAULT_SPEED_BANDS)}
        onClick={resetSpeedBands}
        title={t`AIRSPEED_STALL, AIRSPEED_MIN and AIRSPEED_MAX, every band shown, the default width`}
      >
        <Trans>Default airspeed colors</Trans>
      </button>
    </>
  );
}

/** One tape's target marker: the green bar and tick / chevron on its outside edge. */
export function TargetMarkerFields({ tape }: { tape: Tape }) {
  useSetting(TARGETS_KEY, {}); // re-render on change
  const s = getTargetStyles()[tape];
  const text = targetText(tape);
  return (
    <div className="target-style">
      <div className="muted small">
        <Trans>What the autopilot is flying to: a green bar from the current value, and a marker at the target.</Trans>
      </div>
      <label className="color-row">
        <span className="aoa-label">
          <Trans context="target marker">Marker</Trans>
        </span>
        <select
          aria-label={text.style}
          disabled={!s.showMarker}
          value={s.shape}
          onChange={(e) => setTargetStyle(tape, { shape: e.target.value as TargetShape })}
        >
          {SHAPES.map((x) => (
            <option key={x} value={x}>
              {shapeLabel(x)}
            </option>
          ))}
        </select>
      </label>
      <ShowBox label={text.showMarker} text={t`Show marker`} on={s.showMarker} onChange={(showMarker) => setTargetStyle(tape, { showMarker })} />
      <PxSlider
        disabled={!s.showMarker}
        text={t`Marker size`}
        label={text.size}
        min={MIN_MARKER}
        max={MAX_MARKER}
        value={s.size}
        onChange={(size) => setTargetStyle(tape, { size })}
      />
      <ShowBox label={text.showBar} text={t`Show bar`} on={s.showBar} onChange={(showBar) => setTargetStyle(tape, { showBar })} />
      <PxSlider disabled={!s.showBar} text={t`Bar width`} label={text.width} value={s.width} onChange={(width) => setTargetStyle(tape, { width })} />
      <button disabled={same(s, DEFAULT_TARGETS[tape])} onClick={() => setTargetStyle(tape, DEFAULT_TARGETS[tape])}>
        {text.reset}
      </button>
    </div>
  );
}

/** LAYOUT > Speed tape: everything about the speed tape, open by default. */
export function SpeedTapeEditor() {
  return (
    <details className="horizon-section" open>
      <summary>
        <Trans>Speed tape</Trans>
      </summary>
      <div className="horizon-body">
        <Part title={t`Airspeed shown`}>
          <SpeedSourceFields />
        </Part>
        <Part title={t`Airspeed colors`}>
          <SpeedBandsFields />
        </Part>
        <Part title={t`Target marker`}>
          <TargetMarkerFields tape="speed" />
        </Part>
      </div>
    </details>
  );
}

/** LAYOUT > Altitude tape. */
export function AltitudeTapeEditor() {
  return (
    <details className="horizon-section" open>
      <summary>
        <Trans>Altitude tape</Trans>
      </summary>
      <div className="horizon-body">
        <Part title={t`Altitude shown`}>
          <AltSourceFields />
        </Part>
        <Part title={t`Target marker`}>
          <TargetMarkerFields tape="alt" />
        </Part>
      </div>
    </details>
  );
}
