// GCS mode of the Mission panel: the plan's ground stations, where the 3D Flight Map's Antenna
// LOS checks the line of sight to the path from (mission/gcs.ts). Home is one (while on); each
// point another crew's, placed by a click on the PLAN map, Pick on map (the PLAN map or a 3D map's
// terrain) or typed. Below them the radio criterion, Earth curvature and the cruise speed the
// obstructed stretches are timed at, and what the 3D map found (map3d/antennaLos.ts
// losReportStore): the obstructed stretches, the handover windows and the line to the vehicle now.
// All of it is in the plan (.mission), never sent to the vehicle.
import { useEffect, useRef, useState } from "react";
import { formatPosition, parsePosition, useCoordFormat } from "../../core/coords";
import { WEB } from "../../core/platform";
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { formatQ, unit, useUnits } from "../../core/units";
import { type GcsPoint, type LosCriterion, HOME_GCS_COLOR, gcsStore, setGcs } from "../../mission/gcs";
import { gcsPickStore, removeGcsPoint, updateGcsPoint } from "../../mission/gcsEdit";
import { planStore } from "../../mission/planStore";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { UnitInput } from "../../shell/UnitInput";
import {
  CRITERIA,
  LOS_CSS,
  LOS_LABEL,
  type LiveLos,
  type LosReport,
  type Obstruction,
  type Overlap,
  homePosition,
  losReportStore,
  obstructedTime,
} from "../map3d/antennaLos";
import { NameCell } from "./OverlayListPanel";
import { PlanModeSwitch } from "./PlanModeSwitch";

export function GcsPanel() {
  const units = useUnits();
  const g = useStore(gcsStore);
  const picking = useStore(gcsPickStore);
  const report = useStore(losReportStore)?.report ?? null;
  const missionHome = useThrottledStore(planStore, 250).home;
  const vehicleHome = useThrottledStore(vehicleStore, 1000)?.home ?? null;
  const home = homePosition(vehicleHome, missionHome);
  const liveOf = (key: "home" | number): LiveLos | null | undefined => {
    const i = report?.stations.findIndex((s) => s.key === key) ?? -1;
    return i < 0 ? undefined : (report!.live[i] ?? null);
  };
  const checked = (g.home ? 1 : 0) + g.points.filter((p) => p.enabled).length;
  const cruise = g.cruise ?? report?.vehicleCruise ?? null;
  const several = (report?.stations.length ?? 0) > 1;
  const custom = g.criterion === "custom";
  const heightLabel = `Height (${unit("alt", units).label})`;
  return (
    <div className="wp-table-panel">
      <div className="panel-toolbar">
        <PlanModeSwitch />
        <span className="toolbar-sep" />
        <button
          className={picking === "new" ? "active" : undefined}
          aria-pressed={picking === "new"}
          title={
            picking === "new"
              ? "Click the MISSION map or a 3D map's terrain to place it (Esc cancels)"
              : "Add a ground station where you next click the MISSION map or a 3D map's terrain"
          }
          onClick={() => gcsPickStore.set(picking === "new" ? null : "new")}
        >
          Add on map
        </button>
        <span className="muted">
          {checked} ground station{checked === 1 ? "" : "s"} checked · for Antenna LOS on the 3D Flight Map, never sent to the vehicle
        </span>
      </div>
      <div className="wp-table-scroll">
        <table className="wp-table overlay-table gcs-table">
          <thead>
            <tr>
              <th title="Checked for line of sight (off: kept in the plan, not checked)">Use</th>
              <th title="Its marker on the maps, and its name where the path is hovered">Color</th>
              <th>Name</th>
              <th>Position</th>
              <th title="The antenna's height above the ground">{heightLabel}</th>
              <th title="The line of sight to the vehicle now">Vehicle now</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            <tr className={g.home ? "" : "hidden-overlay"}>
              <td className="center">
                <input type="checkbox" aria-label="Use home" checked={g.home} onChange={(e) => setGcs({ home: e.target.checked })} />
              </td>
              <td className="center">
                <span className="gcs-swatch" style={{ background: HOME_GCS_COLOR }} />
              </td>
              <td title="Home: the vehicle's, else the mission's">Home</td>
              <td className="muted">{home ? <HomePosition at={home} /> : "No home yet"}</td>
              <td>
                <UnitInput q="alt" value={g.homeHeight} decimals={1} onChange={(v) => setGcs({ homeHeight: Math.max(0, v ?? 0) })} />
              </td>
              <td>
                <LiveCell live={g.home ? liveOf("home") : undefined} units={units} />
              </td>
              <td></td>
            </tr>
            {g.points.map((p) => (
              <PointRow key={p.id} p={p} picking={picking === p.id} live={p.enabled ? liveOf(p.id) : undefined} units={units} />
            ))}
          </tbody>
        </table>
        {g.points.length === 0 && (
          <div className="panel-empty">
            Home is the only ground station. Click the map (or <b>Add on map</b>) to place another crew's, to check where the link can be handed over.
          </div>
        )}
        <div className="layers-fields gcs-settings" role="group" aria-label="Antenna LOS radio">
          <span className="layers-field-label">Criterion</span>
          <select
            value={g.criterion}
            onChange={(e) => setGcs({ criterion: e.target.value as LosCriterion })}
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
              <NumberField value={g.customMhz} min={1} aria="Frequency (MHz)" onChange={(v) => setGcs({ customMhz: v })} />
              <span className="layers-field-label">% of F1</span>
              <NumberField value={g.customPct} min={0} max={100} aria="Fresnel zone clearance (% of its radius)" onChange={(v) => setGcs({ customPct: v })} />
            </>
          )}
          <span className="layers-field-label">Curvature</span>
          <span className="layers-inline">
            <input
              type="checkbox"
              checked={g.curvature}
              onChange={(e) => setGcs({ curvature: e.target.checked })}
              aria-label="Earth curvature"
              title="The Earth's bulge between the antenna and the vehicle, with the effective Earth radius factor k (4/3 in a standard atmosphere)"
            />
            k =
            <NumberField
              value={g.kFactor}
              min={0.1}
              step={0.01}
              aria="Effective Earth radius factor k"
              disabled={!g.curvature}
              onChange={(v) => setGcs({ kFactor: v })}
            />
          </span>
          <span className="layers-field-label" title="The speed the obstructed stretches are timed at">
            Cruise ({unit("speed", units).label})
          </span>
          <UnitInput
            q="speed"
            value={g.cruise ?? report?.vehicleCruise ?? null}
            decimals={1}
            placeholder="Not known"
            onChange={(v) => setGcs({ cruise: v !== null && v > 0 ? v : null })}
          />
          <Findings report={report} several={several} cruise={cruise} units={units} />
        </div>
      </div>
    </div>
  );
}

/** A placed ground station's row. */
function PointRow({ p, picking, live, units }: { p: GcsPoint; picking: boolean; live: LiveLos | null | undefined; units: ReturnType<typeof useUnits> }) {
  return (
    <tr className={p.enabled ? "" : "hidden-overlay"}>
      <td className="center">
        <input type="checkbox" aria-label={`Use ${p.name}`} checked={p.enabled} onChange={(e) => updateGcsPoint(p.id, { enabled: e.target.checked })} />
      </td>
      <td className="center">
        <input
          type="color"
          value={p.color}
          aria-label={`${p.name} color`}
          title="Its marker on the maps, and its name where the path is hovered"
          onChange={(e) => updateGcsPoint(p.id, { color: e.target.value })}
        />
      </td>
      <td>
        <NameCell value={p.name} onCommit={(name) => updateGcsPoint(p.id, { name })} />
      </td>
      <td>
        <span className="layers-inline">
          <PositionInput name={p.name} at={p} onSet={(lat, lon) => updateGcsPoint(p.id, { lat, lon })} />
          <button
            className={picking ? "active" : undefined}
            aria-pressed={picking}
            aria-label={`Pick ${p.name} on the map`}
            title={
              picking
                ? "Click the MISSION map or a 3D map's terrain to place it (Esc cancels)"
                : "Place it with a click on the MISSION map or a 3D map's terrain"
            }
            onClick={() => gcsPickStore.set(picking ? null : p.id)}
          >
            Pick
          </button>
        </span>
      </td>
      <td>
        <UnitInput q="alt" value={p.height} decimals={1} onChange={(v) => updateGcsPoint(p.id, { height: Math.max(0, v ?? 0) })} />
      </td>
      <td>
        <LiveCell live={live} units={units} />
      </td>
      <td className="row-actions">
        <ConfirmButton
          keepSize={false}
          confirmId="delete"
          label="✕"
          confirmLabel="Remove?"
          title="Remove this ground station from the plan"
          onConfirm={() => removeGcsPoint(p.id)}
        />
      </td>
    </tr>
  );
}

function HomePosition({ at }: { at: { lat: number; lon: number } }) {
  const format = useCoordFormat();
  return <>{formatPosition(at.lat, at.lon, 6, format)}</>;
}

/** The line to the vehicle now (undefined: not checked: off, or no 3D map checking). */
function LiveCell({ live, units }: { live: LiveLos | null | undefined; units: ReturnType<typeof useUnits> }) {
  if (live === undefined) return <span className="muted">–</span>;
  if (live === null) return <span className="muted">No vehicle position</span>;
  return (
    <span className="layers-los-now">
      <span className="layer-swatch" style={{ background: live.status === "unknown" ? "var(--text-muted)" : LOS_CSS[live.status] }} />
      {LOS_LABEL[live.status]}
      {live.clearance !== null && ` (${formatQ("alt", live.clearance, 0, units)})`}
    </span>
  );
}

/** What the 3D map found along the path, or where to turn the check on. */
function Findings({
  report,
  several,
  cruise,
  units,
}: {
  report: LosReport | null;
  several: boolean;
  cruise: number | null;
  units: ReturnType<typeof useUnits>;
}) {
  if (!report)
    return (
      <>
        <span className="layers-field-label">Path</span>
        <span className="muted">{WEB ? "Checked on MCS's 3D Flight Map (Antenna LOS)" : "Not checked: turn Antenna LOS on in a 3D Flight Map's Layers"}</span>
      </>
    );
  if (report.error)
    return (
      <>
        <span className="layers-field-label">Path</span>
        <span className="layers-los-error">{report.error}</span>
      </>
    );
  return (
    <>
      <span className="layers-field-label" title={several ? "Where no ground station sees the path clearly" : undefined}>
        Obstructed
      </span>
      <span className="layers-los-now">{withUnknown(obstructedText(report.obstructed, cruise, units), report.unknown, report.partial)}</span>
      {several && (
        <>
          <span className="layers-field-label" title="Where two or more ground stations see the path clearly: the windows to hand the link over in">
            Overlap
          </span>
          <span className="layers-los-now">{withUnknown(overlapText(report.overlapped, cruise, units), report.overlapUnknown, report.partial)}</span>
        </>
      )}
    </>
  );
}

/** A ground station's position, in any format MCS reads (taken on Enter or blur; a bad one is
 *  marked, not taken). */
function PositionInput(props: { name: string; at: { lat: number; lon: number }; onSet: (lat: number, lon: number) => void }) {
  const format = useCoordFormat();
  const shownText = formatPosition(props.at.lat, props.at.lon, 6, format);
  const [draft, setDraft] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const cancelled = useRef(false);
  // Another position (picked, dragged): what was being typed goes.
  useEffect(() => {
    setDraft(null);
    setBad(false);
  }, [shownText]);
  const commit = () => {
    // Escape blurs before its draft is cleared: the blur that follows isn't a commit.
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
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
  return (
    <input
      type="text"
      aria-label={`${props.name} position`}
      aria-invalid={bad || undefined}
      className={bad ? "invalid" : undefined}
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
          cancelled.current = true;
          setDraft(null);
          setBad(false);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

/** A list's text, said to be partial where some of the path's terrain isn't known (yet): none found
 *  there isn't "nowhere". `text`: null for none found; `unknown`: the unknown share of what was
 *  checked, null while the path isn't checked yet; `partial`: parts of the path weren't checked at
 *  all, so no share of the whole can be given. */
export function withUnknown(text: string | null, unknown: number | null, partial: boolean): string {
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
  const cancelled = useRef(false);
  const commit = () => {
    // Escape blurs before its draft is cleared: the blur that follows isn't a commit.
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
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
          cancelled.current = true;
          setDraft(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
