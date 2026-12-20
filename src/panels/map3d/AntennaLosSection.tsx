// The 3D Flight Map's Antenna LOS settings, in its Layers panel under "On this map": the switch,
// and while it is on, where the antenna stands (Home by default, a typed position, or Pick on map),
// its height, the obstruction criterion and Earth curvature, the cruise speed the obstructed
// stretches are timed at, and how much of the path is obstructed; a second ground station (another
// crew's) with its own position and height, and what the path's colors then mean. The model:
// antennaLos.ts.
import { useEffect, useState } from "react";
import type { LosStatus } from "../../core/types";
import { formatPosition, parsePosition, useCoordFormat } from "../../core/coords";
import { formatQ, unit, useUnits } from "../../core/units";
import { UnitInput } from "../../shell/UnitInput";
import { LayerToggle } from "../map/MapControls";
import {
  type AntennaLosConfig,
  CRITERIA,
  type GcsSource,
  LOS_CSS,
  LOS_LABEL,
  type LosCriterion,
  ONLY_CSS,
  type Obstruction,
  type Overlap,
  type PickTarget,
  obstructedTime,
} from "./antennaLos";

/** The line of sight to the vehicle now (null: no vehicle position, or not checked yet). */
export interface LiveLos {
  status: LosStatus;
  /** m against the criterion (negative: obstructed by that much); null when not known. */
  clearance: number | null;
}

const SWATCH = `linear-gradient(90deg, ${LOS_CSS.clear} 0 33%, ${LOS_CSS.fresnel} 33% 66%, ${LOS_CSS.blocked} 66%)`;

export function AntennaLosSection({
  shown,
  setShown,
  config,
  setConfig,
  home,
  picking,
  setPicking,
  live,
  secondPlaced = false,
  error,
  vehicleCruise = null,
  obstructed = [],
  overlapped = [],
  unknown = 0,
  partial = false,
}: {
  shown: boolean;
  setShown: (on: boolean) => void;
  config: AntennaLosConfig;
  setConfig: (c: AntennaLosConfig) => void;
  /** The home position Home stands for (null: none known yet). */
  home: { lat: number; lon: number } | null;
  /** Which ground station Pick on map is placing. */
  picking: PickTarget;
  setPicking: (p: PickTarget) => void;
  /** The line to the vehicle now from each ground station (the first's, then the second's). */
  live: (LiveLos | null)[];
  /** The second ground station is on and placed (the path is colored by who sees it). */
  secondPlaced?: boolean;
  /** Why the check failed (Rust's text), or null. */
  error: string | null;
  /** The vehicle's cruise airspeed (m/s), shown until a speed is typed; null while not read. */
  vehicleCruise?: number | null;
  /** The path's obstructed stretches. */
  obstructed?: Obstruction[];
  /** With two ground stations: the stretches both see clearly (the handover windows). */
  overlapped?: Overlap[];
  /** The share (0..1) of the path whose terrain isn't known yet; null while not checked yet. */
  unknown?: number | null;
  /** Parts of the path are missing from the check: their altitude isn't known. */
  partial?: boolean;
}) {
  const units = useUnits();
  const set = (patch: Partial<AntennaLosConfig>) => setConfig({ ...config, ...patch });
  const at = config.source === "home" ? home : config.lat !== null && config.lon !== null ? { lat: config.lat, lon: config.lon } : null;
  const at2 = config.lat2 !== null && config.lon2 !== null ? { lat: config.lat2, lon: config.lon2 } : null;
  const toggle = (
    <LayerToggle
      label="Antenna LOS"
      swatch={SWATCH}
      checked={shown}
      onChange={(on) => {
        setShown(on);
        if (!on) setPicking(null);
      }}
      title="Line of sight from the ground station's antenna: the mission path green where it is clear, orange where the Fresnel zone is obstructed, red where terrain blocks it, and a line from the antenna to the vehicle"
    />
  );
  if (!shown) return toggle;
  const custom = config.criterion === "custom";
  const cruise = config.cruise ?? vehicleCruise;
  return (
    <>
      {toggle}
      <div className="layers-fields layers-sub" role="group" aria-label="Antenna LOS settings">
        <span className="layers-field-label">GCS</span>
        <select
          value={config.source}
          onChange={(e) => set({ source: e.target.value as GcsSource })}
          aria-label="GCS location"
          title="Where the ground station's antenna stands: the home position (the vehicle's, else the mission's), or a position typed in or picked on the map"
        >
          <option value="home">Home</option>
          <option value="coords">Coordinates</option>
        </select>
        <PositionField
          name="GCS"
          at={at}
          placeholder={config.source === "home" ? "No home yet" : "Type or pick a position"}
          onSet={(lat, lon) => set({ source: "coords", lat, lon })}
          picking={picking === "first"}
          setPicking={(on) => setPicking(on ? "first" : null)}
        />
        <span className="layers-field-label" title="The antenna's height above the ground">
          Height ({unit("alt", units).label})
        </span>
        <UnitInput q="alt" value={config.height} decimals={1} onChange={(v) => set({ height: Math.max(0, v ?? 0) })} />
        <span className="layers-field-label">Second GCS</span>
        <span className="layers-inline">
          <input
            type="checkbox"
            checked={config.second}
            onChange={(e) => {
              set({ second: e.target.checked });
              if (!e.target.checked && picking === "second") setPicking(null);
            }}
            aria-label="Second GCS"
            title="Another crew's ground station, to hand the link over to: the path is then colored by which of the two sees it (same radio and criterion)"
          />
        </span>
        {config.second && (
          <>
            <PositionField
              name="Second GCS"
              at={at2}
              placeholder="Type or pick a position"
              onSet={(lat, lon) => set({ lat2: lat, lon2: lon })}
              picking={picking === "second"}
              setPicking={(on) => setPicking(on ? "second" : null)}
            />
            <span className="layers-field-label" title="The second antenna's height above the ground">
              Height ({unit("alt", units).label})
            </span>
            <UnitInput q="alt" value={config.height2} decimals={1} onChange={(v) => set({ height2: Math.max(0, v ?? 0) })} />
          </>
        )}
        {secondPlaced && (
          <>
            <span className="layers-field-label">Path</span>
            <span className="layers-los-legend" aria-label="Path colors">
              <Legend color={LOS_CSS.clear} text="Both" />
              <Legend color={ONLY_CSS.first} text="GCS 1 only" />
              <Legend color={ONLY_CSS.second} text="GCS 2 only" />
              <Legend
                color={LOS_CSS.blocked}
                text="Neither"
                title="Orange where the better of the two lines has only its Fresnel zone obstructed, red where terrain blocks both"
              />
            </span>
          </>
        )}
        <span className="layers-field-label">Criterion</span>
        <select
          value={config.criterion}
          onChange={(e) => set({ criterion: e.target.value as LosCriterion })}
          aria-label="Obstruction criterion"
          title="What must be clear of the terrain: the straight line only, or also part of the radio's first Fresnel zone"
        >
          {CRITERIA.map((c) => (
            <option key={c.id} value={c.id}>
              {c.label}
            </option>
          ))}
        </select>
        {custom && (
          <>
            <span className="layers-field-label">MHz</span>
            <NumberField value={config.customMhz} min={1} aria="Frequency (MHz)" onChange={(v) => set({ customMhz: v })} />
            <span className="layers-field-label">% of F1</span>
            <NumberField value={config.customPct} min={0} max={100} aria="Fresnel zone clearance (% of its radius)" onChange={(v) => set({ customPct: v })} />
          </>
        )}
        <span className="layers-field-label">Curvature</span>
        <span className="layers-inline">
          <input
            type="checkbox"
            checked={config.curvature}
            onChange={(e) => set({ curvature: e.target.checked })}
            aria-label="Earth curvature"
            title="The Earth's bulge between the antenna and the vehicle, with the effective Earth radius factor k (4/3 in a standard atmosphere)"
          />
          k =
          <NumberField
            value={config.kFactor}
            min={0.1}
            step={0.01}
            aria="Effective Earth radius factor k"
            disabled={!config.curvature}
            onChange={(v) => set({ kFactor: v })}
          />
        </span>
        <span className="layers-field-label" title="The speed the obstructed stretches are timed at">
          Cruise ({unit("speed", units).label})
        </span>
        <UnitInput
          q="speed"
          value={config.cruise ?? vehicleCruise}
          decimals={1}
          placeholder="Not known"
          onChange={(v) => set({ cruise: v !== null && v > 0 ? v : null })}
        />
        <span className="layers-field-label" title={secondPlaced ? "Where neither GCS sees the path clearly" : undefined}>
          Obstructed
        </span>
        <span className="layers-los-now">{withUnknown(obstructedText(obstructed, cruise, units), unknown, partial)}</span>
        {secondPlaced && (
          <>
            <span className="layers-field-label" title="Where both GCSs see the path clearly: the windows to hand the link over in">
              Overlap
            </span>
            <span className="layers-los-now">{withUnknown(overlapText(overlapped, cruise, units), unknown, partial)}</span>
          </>
        )}
        <span className="layers-field-label">{secondPlaced ? "GCS 1 now" : "Vehicle"}</span>
        <span className="layers-los-now" aria-live="polite">
          {error ? <span className="layers-los-error">{error}</span> : !at ? "No antenna position" : <LiveText live={live[0] ?? null} units={units} />}
        </span>
        {secondPlaced && !error && (
          <>
            <span className="layers-field-label">GCS 2 now</span>
            <span className="layers-los-now" aria-live="polite">
              <LiveText live={live[1] ?? null} units={units} />
            </span>
          </>
        )}
      </div>
    </>
  );
}

/** The line of sight to the vehicle now from one ground station. */
function LiveText({ live, units }: { live: LiveLos | null; units: ReturnType<typeof useUnits> }) {
  if (!live) return <>No vehicle position</>;
  return (
    <>
      <span className="layer-swatch" style={{ background: live.status === "unknown" ? "var(--text-muted)" : LOS_CSS[live.status] }} />
      {LOS_LABEL[live.status]}
      {live.clearance !== null && ` (${formatQ("alt", live.clearance, 0, units)})`}
    </>
  );
}

function Legend({ color, text, title }: { color: string; text: string; title?: string }) {
  return (
    <span className="layers-los-key" title={title}>
      <span className="layer-swatch" style={{ background: color }} />
      {text}
    </span>
  );
}

/** A ground station's position: typed (any format MCS reads, taken on Enter or blur; a bad one is
 *  marked, not taken) or picked on the map. */
function PositionField(props: {
  name: string;
  at: { lat: number; lon: number } | null;
  placeholder: string;
  onSet: (lat: number, lon: number) => void;
  picking: boolean;
  setPicking: (on: boolean) => void;
}) {
  const format = useCoordFormat();
  const shownText = props.at ? formatPosition(props.at.lat, props.at.lon, 6, format) : "";
  const [draft, setDraft] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  // Another position (picked, Home chosen, home moved): what was being typed goes.
  useEffect(() => {
    setDraft(null);
    setBad(false);
  }, [shownText]);
  const commit = () => {
    if (draft === null) return;
    const t = draft.trim();
    if (t === shownText || t === "") {
      setDraft(null);
      setBad(false);
      return;
    }
    const p = parsePosition(t);
    if (!p) return setBad(true);
    props.onSet(p.lat, p.lon);
    setDraft(null);
    setBad(false);
  };
  const first = props.name === "GCS";
  return (
    <>
      <span className="layers-field-label">Position</span>
      <input
        type="text"
        aria-label={`${props.name} position`}
        aria-invalid={bad || undefined}
        className={bad ? "invalid" : undefined}
        placeholder={props.placeholder}
        title="The antenna's position, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it"
        value={draft ?? shownText}
        onFocus={() => setDraft(shownText)}
        onChange={(e) => {
          setDraft(e.target.value);
          setBad(false);
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") {
            setDraft(null);
            setBad(false);
            (e.target as HTMLInputElement).blur();
          }
        }}
      />
      <span />
      <button
        type="button"
        className={props.picking ? "active" : undefined}
        aria-pressed={props.picking}
        aria-label={first ? undefined : "Pick the second GCS on the map"}
        title={props.picking ? "Click the terrain to place the antenna (Esc cancels)" : "Place the antenna by clicking the terrain"}
        onClick={() => props.setPicking(!props.picking)}
      >
        Pick on map
      </button>
    </>
  );
}

/** A list's text, said to be partial where some of the path's terrain isn't known (yet): none found
 *  there isn't "nowhere". `text`: null for none found; `unknown`: the unknown share of what was
 *  checked, null while the path isn't checked yet; `partial`: parts of the path weren't checked at
 *  all, so no share of the whole can be given. */
function withUnknown(text: string | null, unknown: number | null, partial: boolean): string {
  if (unknown === null) return "Not checked yet";
  if (unknown <= 0 && !partial) return text ?? "Nowhere along the path";
  const share = partial ? "part" : `${Math.min(100, Math.max(1, Math.round(unknown * 100)))}%`;
  return `${text ? `${text};` : "None found,"} ${partial ? "altitude or terrain" : "terrain"} not known for ${share} of the path`;
}

/** How much of the path is obstructed: its stretches' total time at `cruise` (their length while
 *  no speed is known). */
function obstructedText(obstructed: Obstruction[], cruise: number | null, units: ReturnType<typeof useUnits>): string | null {
  if (!obstructed.length) return null;
  const length = obstructed.reduce((s, o) => s + o.length, 0);
  const n = `${obstructed.length} stretch${obstructed.length === 1 ? "" : "es"}`;
  return cruise ? `${n}, ~${obstructedTime(length / cruise)} in all` : `${n}, ${formatQ("dist", length, 0, units)} (no cruise speed for a time)`;
}

/** The handover windows: how many, and the shortest (the tightest handover) at `cruise` (its
 *  length while no speed is known). */
function overlapText(overlapped: Overlap[], cruise: number | null, units: ReturnType<typeof useUnits>): string | null {
  if (!overlapped.length) return null;
  const shortest = Math.min(...overlapped.map((o) => o.length));
  const n = `${overlapped.length} stretch${overlapped.length === 1 ? "" : "es"}`;
  const s = cruise ? `~${obstructedTime(shortest / cruise)}` : formatQ("dist", shortest, 0, units);
  return overlapped.length === 1 ? `${n}, ${s}` : `${n}, shortest ${s}`;
}

/** A plain number (not a unit quantity), taken on Enter or blur; out-of-range values are clamped. */
function NumberField(props: { value: number; min?: number; max?: number; step?: number; aria: string; disabled?: boolean; onChange: (v: number) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    const n = Number(draft.trim().replace(",", "."));
    if (draft.trim() !== "" && Number.isFinite(n)) props.onChange(Math.min(props.max ?? Infinity, Math.max(props.min ?? -Infinity, n)));
    setDraft(null);
  };
  return (
    <input
      type="text"
      inputMode="decimal"
      className="num"
      aria-label={props.aria}
      title={props.aria}
      disabled={props.disabled}
      value={draft ?? String(Number(props.value.toFixed(props.step && props.step < 1 ? 4 : 2)))}
      onFocus={(e) => setDraft(e.target.value)}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setDraft(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
