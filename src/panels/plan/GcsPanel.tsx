// GCS mode of the Mission panel: the plan's ground stations, where the 3D Flight Map's Antenna
// LOS checks the line of sight to the path from (mission/gcs.ts). Home is one (while on); each
// point another crew's, placed by a click on the PLAN map, Pick on map (the PLAN map or a 3D map's
// terrain) or typed. Below them the radio criterion, Earth curvature and the cruise speed the
// obstructed stretches are timed at, and what the 3D map found (map3d/antennaLos.ts
// losReportStore): the obstructed stretches, the handover windows and the line to the vehicle now.
// All of it is in the plan (.mission), never sent to the vehicle.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
  const altUnit = unit("alt", units).label;
  const speedUnit = unit("speed", units).label;
  const heightLabel = t`Height (${altUnit})`;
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
              ? t`Click the MISSION map or a 3D map's terrain to place it (Esc cancels)`
              : t`Add a ground station where you next click the MISSION map or a 3D map's terrain`
          }
          onClick={() => gcsPickStore.set(picking === "new" ? null : "new")}
        >
          <Trans>Add on map</Trans>
        </button>
        <span className="muted">
          {plural(checked, {
            one: "# ground station checked · for Antenna LOS on a map in 3D, never sent to the vehicle",
            other: "# ground stations checked · for Antenna LOS on a map in 3D, never sent to the vehicle",
          })}
        </span>
      </div>
      <div className="wp-table-scroll">
        <table className="wp-table overlay-table gcs-table">
          <thead>
            <tr>
              <th title={t`Checked for line of sight (off: kept in the plan, not checked)`}>
                <Trans context="column: checked for line of sight">Use</Trans>
              </th>
              <th title={t`Its marker on the maps, and its name where the path is hovered`}>
                <Trans>Color</Trans>
              </th>
              <th>
                <Trans>Name</Trans>
              </th>
              <th>
                <Trans>Position</Trans>
              </th>
              <th title={t`The antenna's height above the ground`}>{heightLabel}</th>
              <th title={t`The line of sight to the vehicle now`}>
                <Trans>Vehicle now</Trans>
              </th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            <tr className={g.home ? "" : "hidden-overlay"}>
              <td className="center">
                <input type="checkbox" aria-label={t`Use home`} checked={g.home} onChange={(e) => setGcs({ home: e.target.checked })} />
              </td>
              <td className="center">
                <span className="gcs-swatch" style={{ background: HOME_GCS_COLOR }} />
              </td>
              <td title={t`Home: the vehicle's, else the mission's`}>
                <Trans context="ground station at the home position">Home</Trans>
              </td>
              <td className="muted">{home ? <HomePosition at={home} /> : t`No home yet`}</td>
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
            <Trans>
              Home is the only ground station. Click the map (or <b>Add on map</b>) to place another crew's, to check where the link can be handed over.
            </Trans>
          </div>
        )}
        <div className="layers-fields gcs-settings" role="group" aria-label={t`Antenna LOS radio`}>
          <span className="layers-field-label">
            <Trans>Criterion</Trans>
          </span>
          <select
            value={g.criterion}
            onChange={(e) => setGcs({ criterion: e.target.value as LosCriterion })}
            aria-label={t`Obstruction criterion`}
            title={t`What must be clear of the terrain: the straight line only, or also part of the radio's first Fresnel zone`}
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
              <NumberField value={g.customMhz} min={1} aria={t`Frequency (MHz)`} onChange={(v) => setGcs({ customMhz: v })} />
              <span className="layers-field-label">
                <Trans comment="Share of the first Fresnel zone's radius">% of F1</Trans>
              </span>
              <NumberField
                value={g.customPct}
                min={0}
                max={100}
                aria={t`Fresnel zone clearance (% of its radius)`}
                onChange={(v) => setGcs({ customPct: v })}
              />
            </>
          )}
          <span className="layers-field-label">
            <Trans context="Earth curvature">Curvature</Trans>
          </span>
          <span className="layers-inline">
            <input
              type="checkbox"
              checked={g.curvature}
              onChange={(e) => setGcs({ curvature: e.target.checked })}
              aria-label={t`Earth curvature`}
              title={t`The Earth's bulge between the antenna and the vehicle, with the effective Earth radius factor k (4/3 in a standard atmosphere)`}
            />
            k =
            <NumberField
              value={g.kFactor}
              min={0.1}
              step={0.01}
              aria={t`Effective Earth radius factor k`}
              disabled={!g.curvature}
              onChange={(v) => setGcs({ kFactor: v })}
            />
          </span>
          <span className="layers-field-label" title={t`The speed the obstructed stretches are timed at`}>
            <Trans context="cruise speed, with its unit">Cruise ({speedUnit})</Trans>
          </span>
          <UnitInput
            q="speed"
            value={g.cruise ?? report?.vehicleCruise ?? null}
            decimals={1}
            placeholder={t`Not known`}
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
  const name = p.name;
  return (
    <tr className={p.enabled ? "" : "hidden-overlay"}>
      <td className="center">
        <input type="checkbox" aria-label={t`Use ${name}`} checked={p.enabled} onChange={(e) => updateGcsPoint(p.id, { enabled: e.target.checked })} />
      </td>
      <td className="center">
        <input
          type="color"
          value={p.color}
          aria-label={t`${name} color`}
          title={t`Its marker on the maps, and its name where the path is hovered`}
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
            aria-label={t`Pick ${name} on the map`}
            title={
              picking
                ? t`Click the MISSION map or a 3D map's terrain to place it (Esc cancels)`
                : t`Place it with a click on the MISSION map or a 3D map's terrain`
            }
            onClick={() => gcsPickStore.set(picking ? null : p.id)}
          >
            <Trans context="button: pick a position on the map">Pick</Trans>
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
          confirmLabel={t`Remove?`}
          title={t`Remove this ground station from the plan`}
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
  if (live === null)
    return (
      <span className="muted">
        <Trans>No vehicle position</Trans>
      </span>
    );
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
        <span className="layers-field-label">
          <Trans context="the mission's flight path">Path</Trans>
        </span>
        <span className="muted">{WEB ? t`Checked on MCS's map in 3D (Antenna LOS)` : t`Not checked: turn Antenna LOS on in the Layers of a map in 3D`}</span>
      </>
    );
  if (report.error)
    return (
      <>
        <span className="layers-field-label">
          <Trans context="the mission's flight path">Path</Trans>
        </span>
        <span className="layers-los-error">{report.error}</span>
      </>
    );
  return (
    <>
      <span className="layers-field-label" title={several ? t`Where no ground station sees the path clearly` : undefined}>
        <Trans>Obstructed</Trans>
      </span>
      <span className="layers-los-now">{withUnknown(obstructedText(report.obstructed, cruise, units), report.unknown, report.partial)}</span>
      {several && (
        <>
          <span className="layers-field-label" title={t`Where two or more ground stations see the path clearly: the windows to hand the link over in`}>
            <Trans>Overlap</Trans>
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
  const name = props.name;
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
    const typed = draft.trim();
    if (typed === shownText || typed === "") {
      setDraft(null);
      setBad(false);
      return;
    }
    const p = parsePosition(typed);
    if (!p) return setBad(true);
    props.onSet(p.lat, p.lon);
    setDraft(null);
    setBad(false);
  };
  return (
    <input
      type="text"
      aria-label={t`${name} position`}
      aria-invalid={bad || undefined}
      className={bad ? "invalid" : undefined}
      title={t`The antenna's position, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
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
  if (unknown === null) return t`Not checked yet`;
  if (unknown <= 0 && !partial) return text ?? t`Nowhere along the path`;
  const percent = Math.min(100, Math.max(1, Math.round(unknown * 100)));
  if (text) return partial ? t`${text}; altitude or terrain not known for part of the path` : t`${text}; terrain not known for ${percent}% of the path`;
  return partial ? t`None found, altitude or terrain not known for part of the path` : t`None found, terrain not known for ${percent}% of the path`;
}

/** How much of the path is obstructed: its stretches' total time at `cruise` (their length while
 *  no speed is known). */
function obstructedText(obstructed: Obstruction[], cruise: number | null, units: ReturnType<typeof useUnits>): string | null {
  if (!obstructed.length) return null;
  const length = obstructed.reduce((s, o) => s + o.length, 0);
  if (cruise) {
    const time = obstructedTime(length / cruise);
    return plural(obstructed.length, { one: `# stretch, ~${time} in all`, other: `# stretches, ~${time} in all` });
  }
  const distance = formatQ("dist", length, 0, units);
  return plural(obstructed.length, {
    one: `# stretch, ${distance} (no cruise speed for a time)`,
    other: `# stretches, ${distance} (no cruise speed for a time)`,
  });
}

/** The handover windows: how many, and the shortest (the tightest handover) at `cruise` (its
 *  length while no speed is known). */
function overlapText(overlapped: Overlap[], cruise: number | null, units: ReturnType<typeof useUnits>): string | null {
  if (!overlapped.length) return null;
  const shortest = Math.min(...overlapped.map((o) => o.length));
  const handover = cruise ? `~${obstructedTime(shortest / cruise)}` : formatQ("dist", shortest, 0, units);
  return plural(overlapped.length, { one: `# stretch, ${handover}`, other: `# stretches, shortest ${handover}` });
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
