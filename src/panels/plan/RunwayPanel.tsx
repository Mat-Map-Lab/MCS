// RWY mode of the Mission panel: the plan's runways (mission/runways.ts), drawn on the map with two
// clicks. Their ends, landing heading and length can be typed; waypoints are held on a runway's approach
// from the Command list's Runway column or a waypoint's right-click menu. Part of the plan
// (.mission), never sent to the vehicle.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useThrottledStore } from "../../core/store";
import type { Runway } from "../../core/types";
import { unit, useUnits } from "../../core/units";
import { ALT_FRAMES } from "../../mission/catalog";
import { heightFrame, planStore, removeRunway } from "../../mission/planStore";
import { runwayHeading, runwayLength } from "../../mission/runwayGeo";
import {
  heldOn,
  moveRunwayEnd,
  renameRunway,
  reverseRunway,
  setRunwayAngle,
  setRunwayHeight,
  setRunwayHeightFrame,
  setRunwayHeading,
  setRunwayLength,
} from "../../mission/runways";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { UnitInput } from "../../shell/UnitInput";
import { NumCell } from "./NumCell";
import { NameCell } from "./OverlayListPanel";
import { PlanModeSwitch } from "./PlanModeSwitch";
import { PositionInput } from "./PositionInput";

export function RunwayPanel() {
  const units = useUnits();
  const plan = useThrottledStore(planStore, 100);
  const runways = plan.runways ?? [];
  const lengthUnit = unit("short", units).label;
  const altUnit = unit("alt", units).label;
  return (
    <div className="wp-table-panel">
      <div className="panel-toolbar">
        <PlanModeSwitch />
        <span className="toolbar-sep" />
        <span className="muted">{plural(runways.length, { one: "# runway · never sent to the vehicle", other: "# runways · never sent to the vehicle" })}</span>
      </div>
      <div className="wp-table-scroll">
        {runways.length > 0 ? (
          <table className="wp-table overlay-table gcs-table runway-table">
            <thead>
              <tr>
                <th>
                  <Trans>Name</Trans>
                </th>
                <th title={t`The end landed over`}>
                  <Trans context="runway: the end landed over">Threshold</Trans>
                </th>
                <th>
                  <Trans context="runway: the end away from the threshold">Far end</Trans>
                </th>
                <th title={t`The landing direction, true: typed, the runway turns about its threshold`}>
                  <Trans context="runway: its landing direction">Heading (°)</Trans>
                </th>
                <th title={t`Typed, the far end moves`}>
                  <Trans context="runway: its length, with the unit">Length ({lengthUnit})</Trans>
                </th>
                <th
                  title={t`The approach angle above horizontal: waypoints held on the approach get their altitude from it, down to the elevation at the threshold. Empty: their altitudes are free`}
                >
                  <Trans context="runway: its approach angle">Approach angle (°)</Trans>
                </th>
                <th
                  title={t`How high the approach angle is at the threshold, in the frame next to it. 0 above the terrain: it meets the ground there; 15: it crosses the threshold 15 up`}
                >
                  <Trans context="runway: its threshold's elevation, with the unit">Elevation ({altUnit})</Trans>
                </th>
                <th
                  title={t`What the elevation is measured from: home (Rel), sea level (Abs) or the ground at the threshold (Terrain). Changing it keeps the approach where it is`}
                >
                  <Trans context="mission table column: altitude frame">Frame</Trans>
                </th>
                <th title={t`Mission waypoints held on its approach (the Command list's Runway column)`}>
                  <Trans context="runway: the waypoints held on its approach">On approach</Trans>
                </th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {runways.map((r) => (
                <RunwayRow key={r.id} r={r} held={plan.items.flatMap((it, i) => (heldOn(r.id, [it]).length ? [i + 1] : []))} />
              ))}
            </tbody>
          </table>
        ) : (
          <div className="panel-empty">
            <Trans>
              No runways. Pick <b>RWY</b> in the map's tools, then click the landing threshold and the far end.
            </Trans>
          </div>
        )}
      </div>
    </div>
  );
}

function RunwayRow({ r, held }: { r: Runway; held: number[] }) {
  const runwayName = r.name;
  return (
    <tr>
      <td>
        <NameCell value={r.name} onCommit={(name) => renameRunway(r.id, name)} />
      </td>
      <td>
        <PositionInput
          name={t`${runwayName} threshold`}
          title={t`In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
          at={{ lat: r.lat, lon: r.lon }}
          onSet={(lat, lon) => moveRunwayEnd(r.id, 0, lat, lon)}
        />
      </td>
      <td>
        <PositionInput
          name={t`${runwayName} far end`}
          title={t`In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
          at={{ lat: r.endLat, lon: r.endLon }}
          onSet={(lat, lon) => moveRunwayEnd(r.id, 1, lat, lon)}
        />
      </td>
      <td>
        <NumCell value={runwayHeading(r)} decimals={1} onCommit={(v) => setRunwayHeading(r.id, v)} />
      </td>
      <td>
        <UnitInput q="short" value={runwayLength(r)} decimals={1} onChange={(v) => v !== null && setRunwayLength(r.id, v)} />
      </td>
      <td>
        <NumCell
          value={r.angle ?? NaN}
          decimals={2}
          validate={(v) => v > 0 && v < 89}
          label={t`${runwayName} approach angle`}
          onCommit={(v) => setRunwayAngle(r.id, v)}
          onClear={() => setRunwayAngle(r.id, null)}
        />
      </td>
      <td>
        <UnitInput q="alt" value={r.height ?? 0} decimals={1} onChange={(v) => setRunwayHeight(r.id, v ?? 0)} />
      </td>
      <td>
        <select
          className="frame"
          value={heightFrame(r)}
          aria-label={t`${runwayName} elevation frame`}
          onChange={(e) => setRunwayHeightFrame(r.id, Number(e.target.value))}
        >
          {ALT_FRAMES.map((f) => (
            <option key={f.id} value={f.id} title={f.label}>
              {f.short}
            </option>
          ))}
        </select>
      </td>
      <td className="center">{held.join(", ") || "–"}</td>
      <td className="row-actions">
        <button title={t`Land the other way: the waypoints held on its approach move to the other end`} onClick={() => reverseRunway(r.id)}>
          <Trans context="button: land on the runway from its other end">Reverse</Trans>
        </button>
        <ConfirmButton
          keepSize={false}
          confirmId="delete"
          label="✕"
          confirmLabel={t`Remove?`}
          title={t`Remove this runway: the waypoints held on its approach stay where they are, unlocked`}
          onConfirm={() => removeRunway(r.id)}
        />
      </td>
    </tr>
  );
}
