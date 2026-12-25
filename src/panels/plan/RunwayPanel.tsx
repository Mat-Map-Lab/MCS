// RWY mode of the Mission panel: the plan's runways (mission/runways.ts), drawn on the map with two
// clicks, and the one editor for the selected one: its ends, heading and length, and for each landing
// direction its approach angle, aim point and elevation. Waypoints are held on a runway's approach
// from the Command list's Runway column or a waypoint's right-click menu. Part of the plan
// (.mission), never sent to the vehicle.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import type { Runway, RunwayAim, RunwayApproach } from "../../core/types";
import { unit, useUnits } from "../../core/units";
import { ALT_FRAMES } from "../../mission/catalog";
import { heightFrame, planStore, removeRunway } from "../../mission/planStore";
import { type HeldPoint, RUNWAY_DIMS_KEY } from "../../mission/runwayDims";
import { type RunwayEnd, approachOf, runwayHeading, runwayLength } from "../../mission/runwayGeo";
import { directionNames } from "../../mission/runwayNames";
import {
  heldPoints,
  moveRunwayEnd,
  renameRunway,
  reverseRunway,
  runwaySelStore,
  setRunwayAim,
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
import "./runwayPanel.css";

export function RunwayPanel() {
  const [dims, setDims] = useSetting(RUNWAY_DIMS_KEY, false);
  const plan = useThrottledStore(planStore, 100);
  const selId = useStore(runwaySelStore);
  const runways = plan.runways ?? [];
  const sel = runways.find((r) => r.id === selId) ?? runways[0];
  return (
    <div className="wp-table-panel survey-panel">
      <div className="panel-toolbar">
        <PlanModeSwitch />
        <span className="toolbar-sep" />
        <span className="muted">{plural(runways.length, { one: "# runway · never sent to the vehicle", other: "# runways · never sent to the vehicle" })}</span>
        <label title={t`Draw on the maps how far each waypoint held on an approach is from the runway's nearer end`}>
          <input type="checkbox" checked={dims} onChange={(e) => setDims(e.target.checked)} /> <Trans>Show distances</Trans>
        </label>
      </div>
      <div className="survey-body">
        {sel ? (
          <>
            <div className="survey-list" role="listbox" aria-label={t`Runways`}>
              {runways.map((r) => (
                <div key={r.id} className={`survey-entry ${r === sel ? "active" : ""}`}>
                  <button role="option" aria-selected={r === sel} onClick={() => runwaySelStore.set(r.id)}>
                    {r.name}
                  </button>
                  <ConfirmButton
                    keepSize={false}
                    className="survey-delete"
                    confirmId="delete"
                    label="✕"
                    confirmLabel={t`Remove?`}
                    title={t`Remove this runway: the waypoints held on its approach stay where they are, unlocked`}
                    onConfirm={() => removeRunway(r.id)}
                  />
                </div>
              ))}
            </div>
            {/* Keyed: each runway's fields start from its own values. */}
            <RunwayEditor key={sel.id} r={sel} held={heldPoints(sel.id, plan.items)} />
          </>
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

/** Every setting of one runway (the only editor for them). */
function RunwayEditor({ r, held }: { r: Runway; held: HeldPoint[] }) {
  const units = useUnits();
  const lengthUnit = unit("short", units).label;
  const altUnit = unit("alt", units).label;
  const runwayName = r.name;
  const directions = directionNames(r);
  const each = (cell: (end: RunwayEnd, a: RunwayApproach, direction: string) => React.ReactNode) =>
    ([0, 1] as const).map((end) => <td key={end}>{cell(end, approachOf(r, end), directions[end])}</td>);
  return (
    <div className="runway-editor">
      <div className="survey-form">
        <label>
          <Trans>Name</Trans>
        </label>
        <NameCell value={r.name} onCommit={(name) => renameRunway(r.id, name)} />
        <label title={t`The end landed over`}>
          <Trans context="runway: the end landed over">Threshold</Trans>
        </label>
        <PositionInput
          name={t`${runwayName} threshold`}
          title={t`In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
          at={{ lat: r.lat, lon: r.lon }}
          onSet={(lat, lon) => moveRunwayEnd(r.id, 0, lat, lon)}
        />
        <label>
          <Trans context="runway: the end away from the threshold">Far end</Trans>
        </label>
        <PositionInput
          name={t`${runwayName} far end`}
          title={t`In any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
          at={{ lat: r.endLat, lon: r.endLon }}
          onSet={(lat, lon) => moveRunwayEnd(r.id, 1, lat, lon)}
        />
        <label title={t`The landing direction, true: typed, the runway turns about its threshold`}>
          <Trans context="runway: its landing direction">Heading (°)</Trans>
        </label>
        <NumCell className="survey-num" value={runwayHeading(r)} decimals={1} onCommit={(v) => setRunwayHeading(r.id, v)} />
        <label title={t`Typed, the far end moves`}>
          <Trans context="runway: its length, with the unit">Length ({lengthUnit})</Trans>
        </label>
        <UnitInput q="short" value={runwayLength(r)} decimals={1} onChange={(v) => v !== null && setRunwayLength(r.id, v)} />
        <span />
        <span>
          <button
            title={t`Land the other way: the waypoints held on one approach move to the other. Each end keeps its own approach angle`}
            onClick={() => reverseRunway(r.id)}
          >
            <Trans context="button: land on the runway from its other end">Reverse</Trans>
          </button>
        </span>
      </div>
      <table className="runway-approaches">
        <thead>
          <tr>
            <th title={t`The runway's two landing directions, each with its own approach`}>
              <Trans context="runway: a landing direction, as 09 or 27">Direction</Trans>
            </th>
            <th>{directions[0]}</th>
            <th>{directions[1]}</th>
          </tr>
        </thead>
        <tbody>
          <tr>
            <th
              title={t`The approach angle above horizontal: waypoints held on the approach get their altitude from it, down to the elevation at the aim point. Empty: their altitudes are free`}
            >
              <Trans context="runway: its approach angle">Approach angle (°)</Trans>
            </th>
            {each((end, a, direction) => (
              <NumCell
                className="survey-num"
                value={a.angle ?? NaN}
                decimals={2}
                validate={(v) => v > 0 && v < 89}
                label={t`${runwayName}, direction ${direction}: approach angle`}
                onCommit={(v) => setRunwayAngle(r.id, end, v)}
                onClear={() => setRunwayAngle(r.id, end, null)}
              />
            ))}
          </tr>
          <tr>
            <th title={t`Where on the runway the approach angle leads to, counted from the end landed over`}>
              <Trans context="runway: where on it the approach angle leads to">Aim point</Trans>
            </th>
            {each((end, a, direction) => (
              <select
                value={a.aim ?? "start"}
                aria-label={t`${runwayName}, direction ${direction}: aim point`}
                onChange={(e) => setRunwayAim(r.id, end, e.target.value as RunwayAim)}
              >
                {AIMS.map((o) => (
                  <option key={o.id} value={o.id}>
                    {o.label}
                  </option>
                ))}
              </select>
            ))}
          </tr>
          <tr>
            <th
              title={t`How high the approach angle is at the aim point, in the frame next to it. 0 above the terrain: it meets the ground there; 15: it passes 15 above it`}
            >
              <Trans context="runway: its aim point's elevation, with the unit">Elevation ({altUnit})</Trans>
            </th>
            {each((end, a, direction) => (
              <span className="runway-elevation">
                <UnitInput q="alt" value={a.height ?? 0} decimals={1} onChange={(v) => setRunwayHeight(r.id, end, v ?? 0)} />
                <select
                  className="frame"
                  value={heightFrame(a)}
                  aria-label={t`${runwayName}, direction ${direction}: elevation frame`}
                  title={t`What the elevation is measured from: home (Rel), sea level (Abs) or the ground at the aim point (Terrain). Changing it keeps the approach where it is`}
                  onChange={(e) => setRunwayHeightFrame(r.id, end, Number(e.target.value))}
                >
                  {ALT_FRAMES.map((f) => (
                    <option key={f.id} value={f.id} title={f.label}>
                      {f.short}
                    </option>
                  ))}
                </select>
              </span>
            ))}
          </tr>
          <tr>
            <th title={t`Mission waypoints held on its approach (the Command list's Runway column)`}>
              <Trans context="runway: the waypoints held on its approach">On approach</Trans>
            </th>
            {each(
              (end) =>
                held
                  .filter((p) => p.end === end)
                  .map((p) => p.n)
                  .join(", ") || "–",
            )}
          </tr>
        </tbody>
      </table>
    </div>
  );
}

const AIMS: { id: RunwayAim; readonly label: string }[] = [
  {
    id: "start",
    get label() {
      return t({ message: "Runway start", context: "aim point: the runway end landed over" });
    },
  },
  {
    id: "quarter",
    get label() {
      return t({ message: "1/4 down", context: "aim point: a quarter of the way down the runway" });
    },
  },
  {
    id: "third",
    get label() {
      return t({ message: "1/3 down", context: "aim point: a third of the way down the runway" });
    },
  },
  {
    id: "half",
    get label() {
      return t({ message: "Midpoint", context: "aim point: halfway down the runway" });
    },
  },
  {
    id: "end",
    get label() {
      return t({ message: "Runway end", context: "aim point: the end of the runway away from the one landed over" });
    },
  },
];
