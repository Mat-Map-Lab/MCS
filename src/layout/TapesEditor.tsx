// LAYOUT > AHRS / HUD > "Airspeed colors" and "Target markers": the speed tape's color bands
// (where each limit comes from, which bands show, how wide) and each tape's target marker. Saved
// as they change; the HUD preview next to it follows.
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { unit, useUnits } from "../core/units";
import { currentName, isKnownAirspeed, limitSpeeds, speedParam } from "../panels/hud/speedParams";
import {
  BAND_COLOR, type Band, DEFAULT_SPEED_BANDS, DEFAULT_TARGETS, type Limit, type LimitSource, MAX_MARKER, MAX_WIDTH, MIN_MARKER, MIN_WIDTH, SPEED_BANDS_KEY, TARGETS_KEY,
  type Tape, type TargetShape, getSpeedBands, getTargetStyles, resetSpeedBands, resetTargetStyles, setSpeedBands, setTargetStyle,
} from "../panels/hud/tapeStyle";
import { UnitInput } from "../shell/UnitInput";
import { metaFor, metaStore, paramStore, singleParamStore } from "../vehicle/paramStore";
import "./layout.css";

const LIMIT_ROWS: { key: Limit; label: string; hint: string }[] = [
  { key: "max", label: "Maximum", hint: "Yellow above this speed" },
  { key: "min", label: "Minimum", hint: "Green from this speed up to the maximum" },
  { key: "stall", label: "Stall", hint: "Red below this speed, yellow from it up to the minimum. 0 or missing: red below the minimum, as ArduPilot then uses the minimum as the stall speed" },
];
const BAND_ROWS: { key: Band; label: string }[] = [
  { key: "high", label: "Yellow above maximum" },
  { key: "normal", label: "Green, minimum to maximum" },
  { key: "caution", label: "Yellow, stall to minimum" },
  { key: "low", label: "Red below stall" },
];
const TAPE_LABEL: Record<Tape, string> = { speed: "Airspeed", alt: "Altitude" };
const SHAPE_LABEL: Record<TargetShape, string> = { tick: "Tick", chevron: "Chevron" };
const OWN = "(own value)";
const isAirspeed = (name: string) => /AIRSPEED|AIRSPD|ARSPD/.test(name);
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function PxSlider(props: { text: string; label: string; min?: number; max?: number; disabled?: boolean; value: number; onChange: (n: number) => void }) {
  const { text, label, min = MIN_WIDTH, max = MAX_WIDTH, disabled, value, onChange } = props;
  return (
    <label className="size-row" title="In px at the default HUD size; it grows and shrinks with the tape">
      {text}
      <input type="range" aria-label={label} disabled={disabled} min={min} max={max} step={1} value={value} onChange={(e) => onChange(Number(e.target.value))} />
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

export function SpeedBandsEditor() {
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
  const speeds = params.map((p) => p.name).filter((n) => metaFor(n)?.units === "m/s" || isKnownAirspeed(n)).map(currentName);
  const others = speeds.filter((n) => !isAirspeed(n));
  const nameHere = (n: string) => speedParam(n)?.name ?? n;

  const speedsNow = limitSpeeds();
  const { stall, min, max } = speedsNow;
  const wrongOrder = (stall !== null && min !== null && stall > min) || (min !== null && max !== null && min >= max) || (stall !== null && max !== null && stall >= max);

  const setLimit = (k: Limit, patch: Partial<LimitSource>) => setSpeedBands({ limits: { ...s.limits, [k]: { ...s.limits[k], ...patch } } });

  return (
    <details className="horizon-section">
      <summary>Airspeed colors</summary>
      <div className="horizon-body">
        <div className="muted small">
          Color bands on the inside edge of the speed tape (planes and VTOLs). Each limit is a vehicle parameter, or a speed you enter.
        </div>
        {LIMIT_ROWS.map((r) => {
          const l = s.limits[r.key];
          const airspeeds = [...new Set([...defaults, ...speeds.filter(isAirspeed), ...(others.includes(l.param) ? [] : [l.param])])];
          const p = l.from === "param" ? speedParam(l.param) : undefined;
          return (
            <div key={r.key} className="speed-limit" title={r.hint}>
              <span>{r.label}</span>
              <select
                aria-label={`${r.label} speed from`}
                value={l.from === "value" ? OWN : l.param}
                onChange={(e) =>
                  // Your own value starts at the speed used until now.
                  e.target.value === OWN ? setLimit(r.key, { from: "value", value: speedsNow[r.key] ?? l.value }) : setLimit(r.key, { from: "param", param: e.target.value })
                }
              >
                <option value={OWN}>Enter a speed</option>
                <optgroup label="Airspeed parameters">
                  {airspeeds.map((n) => <option key={n} value={n}>{nameHere(n)}</option>)}
                </optgroup>
                {others.length > 0 && (
                  <optgroup label="Other speeds (m/s)">
                    {others.map((n) => <option key={n} value={n}>{n}</option>)}
                  </optgroup>
                )}
              </select>
              <span />
              {l.from === "value" ? (
                <label>
                  <UnitInput q="speed" value={l.value} onChange={(v) => v !== null && v > 0 && setLimit(r.key, { value: v })} style={{ width: 64 }} /> {unit("speed", units).label}
                </label>
              ) : (
                <span className="muted small">
                  {!p ? "Not read from a vehicle" : `${Number(p.speed.toFixed(2))} m/s${p.speed <= 0 ? (r.key === "stall" ? " (the minimum is used)" : " (not set)") : ""}`}
                </span>
              )}
            </div>
          );
        })}
        {wrongOrder && <div className="small aoa-error">These speeds don't go up from stall to minimum to maximum, so some bands are missing.</div>}
        {BAND_ROWS.map((b) => (
          <label key={b.key} className="color-row aoa-row">
            <input type="checkbox" checked={s.show[b.key]} onChange={(e) => setSpeedBands({ show: { ...s.show, [b.key]: e.target.checked } })} />
            <span className="aoa-swatch" style={{ background: BAND_COLOR[b.key] }} />
            {b.label}
          </label>
        ))}
        <PxSlider text="Width" label="Airspeed colors width" value={s.width} onChange={(width) => setSpeedBands({ width })} />
        <button disabled={same(s, DEFAULT_SPEED_BANDS)} onClick={resetSpeedBands} title="AIRSPEED_STALL, AIRSPEED_MIN and AIRSPEED_MAX, every band shown, the default width">
          Default airspeed colors
        </button>
      </div>
    </details>
  );
}

export function TargetMarkersEditor() {
  useSetting(TARGETS_KEY, {}); // re-render on change
  const s = getTargetStyles();
  return (
    <details className="horizon-section">
      <summary>Target markers</summary>
      <div className="horizon-body">
        <div className="muted small">The green target bar and marker on the outside edge of the speed and altitude tapes.</div>
        {(Object.keys(TAPE_LABEL) as Tape[]).map((t) => (
          <div key={t} className="target-style">
            <label className="color-row">
              <span className="aoa-label">{TAPE_LABEL[t]}</span>
              <select aria-label={`${TAPE_LABEL[t]} target style`} disabled={!s[t].showMarker} value={s[t].shape} onChange={(e) => setTargetStyle(t, { shape: e.target.value as TargetShape })}>
                {(Object.keys(SHAPE_LABEL) as TargetShape[]).map((x) => <option key={x} value={x}>{SHAPE_LABEL[x]}</option>)}
              </select>
            </label>
            <ShowBox label={`Show ${TAPE_LABEL[t].toLowerCase()} target marker`} text="Show marker" on={s[t].showMarker} onChange={(showMarker) => setTargetStyle(t, { showMarker })} />
            <PxSlider
              disabled={!s[t].showMarker}
              text="Marker size" label={`${TAPE_LABEL[t]} target marker size`} min={MIN_MARKER} max={MAX_MARKER}
              value={s[t].size} onChange={(size) => setTargetStyle(t, { size })}
            />
            <ShowBox label={`Show ${TAPE_LABEL[t].toLowerCase()} target bar`} text="Show bar" on={s[t].showBar} onChange={(showBar) => setTargetStyle(t, { showBar })} />
            <PxSlider disabled={!s[t].showBar} text="Bar width" label={`${TAPE_LABEL[t]} target bar width`} value={s[t].width} onChange={(width) => setTargetStyle(t, { width })} />
          </div>
        ))}
        <button disabled={same(s, DEFAULT_TARGETS)} onClick={resetTargetStyles}>Default target markers</button>
      </div>
    </details>
  );
}
