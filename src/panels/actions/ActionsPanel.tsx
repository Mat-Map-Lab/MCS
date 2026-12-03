// "Actions" tab (layout: LAYOUT > Actions tab): arm/disarm + hardware safety switch, mission item (go to / previous / next), speed / altitude / loiter
// radius, mode change, RTL. Dangerous actions use a two-click confirm (the
// button turns red and must be clicked again within 3 s), so there are no blocking dialogs.
import { useEffect, useState } from "react";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { api } from "../../core/api";
import { useStore, useThrottledStore } from "../../core/store";
import { shortCommandName } from "../../mission/abbrev";
import { catalogueStore } from "../../mission/catalogue";
import { vehicleMissionStore } from "../../mission/vehicleMission";
import { logMessage, vehicleStore } from "../../core/telemetry";
import type { Firmware, ModeInfo, VehicleState } from "../../core/types";
import { useSetting } from "../../core/settings";
import { type Quantity, convert, decimalsFor, unit, useUnits } from "../../core/units";
import { findParam, isIntegerParam, paramStore, writeParamNow } from "../../config/paramStore";
import { UnitInput } from "../../shell/UnitInput";
import { SECTION_TITLES, type SectionId, useActionsLayout } from "./actionsLayout";

/** Shortcut buttons per firmware, by mode name. */
const QUICK_MODES: Record<Firmware, string[]> = {
  ArduPlane: ["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
  ArduCopter: ["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
  ArduRover: ["Auto", "Hold", "RTL", "Manual", "Loiter"],
  ArduSub: ["Manual", "Stabilize", "AltHold", "Surface"],
  Px4: ["Auto", "Loiter", "RTL", "Position Control", "Auto: Landing"],
  Unknown: [],
};


async function run(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(`Sent: ${what}`);
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
  }
}

/**
 * Mission controls: pick any item of the mission on the vehicle and make it the current one
 * (Execute), or step to the previous / next item. "WP" is loose: DO commands count too, like the
 * table's # column. Numbers are the table's; sent as the vehicle's sequence (ArduPilot: home = 0).
 * Layout: drop-down + Execute in one row that never wraps; Previous / Next below, side by side.
 */
function MissionControl({ sysid, firmware, currentSeq }: { sysid: number; firmware: Firmware; currentSeq: number }) {
  const vm = useStore(vehicleMissionStore);
  useStore(catalogueStore); // re-render once command names are loaded
  const items = vm && vm.sysid === sysid ? vm.mission.items : [];
  // Sequence of items[0]: ArduPilot counts home as item 0, PX4 doesn't.
  const first = firmware === "Px4" ? 0 : 1;
  const currentIdx = currentSeq - first;
  const hasCurrent = currentIdx >= 0 && currentIdx < items.length;
  /** The drop-down follows the current item until the user picks another. */
  const [picked, setPicked] = useState<number | null>(null);
  const shown = picked ?? (hasCurrent ? currentIdx : 0);
  const label = (i: number) => `${i + 1} - ${shortCommandName(items[i].command)}`;
  const go = (i: number) => {
    setPicked(null);
    run(`Set current to ${label(i)}`, api.setMissionCurrent(sysid, i + first));
  };
  const prev = hasCurrent ? currentIdx - 1 : -1;
  const next = hasCurrent ? currentIdx + 1 : 0;

  return (
    <section>
      <h4>
        Mission <span className="muted">— current: {hasCurrent ? label(currentIdx) : items.length ? "–" : "no mission read"}</span>
      </h4>
      <div className="wp-control">
        <div className="wp-control-pick">
          <select
            value={items.length ? shown : ""}
            disabled={!items.length}
            onChange={(e) => setPicked(Number(e.target.value))}
            title="Mission item to go to (numbers as in the Waypoints table)"
          >
            {!items.length && <option value="">No mission on the vehicle</option>}
            {items.map((_, i) => (
              <option key={i} value={i}>
                {label(i)}
                {i === currentIdx ? "  (current)" : ""}
              </option>
            ))}
          </select>
          <button
            className="primary"
            disabled={!items.length}
            onClick={() => go(shown)}
            title="Make the selected item the current one (the vehicle goes to it in AUTO)"
          >
            Execute
          </button>
        </div>
        <div className="wp-control-step">
          <button disabled={prev < 0} onClick={() => go(prev)} title={prev >= 0 ? `Go back to ${label(prev)}` : "Already at the first item"}>
            ◀ Execute Previous WP
          </button>
          <button
            disabled={next >= items.length}
            onClick={() => go(next)}
            title={next < items.length ? `Skip ahead to ${label(next)}` : "Already at the last item"}
          >
            Execute Next WP ▶
          </button>
        </div>
      </div>
    </section>
  );
}

/**
 * The hardware safety switch, from the ground (ArduPilot; as Mission Planner's "Toggle Safety
 * Switch"): MAV_CMD_DO_SET_MODE with base mode MAV_MODE_FLAG_DECODE_POSITION_SAFETY (128) and
 * custom mode 1 = safety on (outputs off) / 0 = safety off. Its state comes from SYS_STATUS
 * (motor outputs enabled = live). Making servos live asks first (two clicks); making them safe
 * doesn't. Hidden when the vehicle doesn't report a safety state.
 */
function SafetySwitch({ sysid, active }: { sysid: number; active: boolean | null }) {
  if (active === null) return null;
  const set = (live: boolean) =>
    run(live ? "Servos active (safety off)" : "Servos safed (safety on)", api.sendCommand(sysid, 176, [128, live ? 0 : 1, 0, 0, 0, 0, 0]));
  return active ? (
    <ConfirmButton
      label="Servos Active"
      confirmLabel="Safe the servos?"
      confirmId="servosSafe"
      className="safety-btn safety-active"
      title="Servos and motors are live (safety switch off). Click, then confirm, to safe them (safety on)."
      onConfirm={() => set(false)}
    />
  ) : (
    <ConfirmButton
      label="Servos Safed"
      confirmLabel="Make servos live?"
      confirmId="servosLive"
      className="safety-btn safety-safed"
      title="Servos and motors are safed (safety switch on). Click twice to make them live (safety off)."
      onConfirm={() => set(true)}
    />
  );
}

const ALT_FRAMES = [
  { frame: 3, label: "Relative (home)", hint: "Above the home position" },
  { frame: 0, label: "Absolute (MSL)", hint: "Above mean sea level" },
  { frame: 10, label: "Terrain", hint: "Above the ground below (needs terrain data on the vehicle)" },
];

/** Loiter radius parameter per vehicle (Plane WP_LOITER_RAD, Rover LOIT_RADIUS), in metres. */
const LOITER_PARAMS = ["WP_LOITER_RAD", "LOIT_RADIUS"];

/**
 * Change speed / altitude / loiter radius in flight (Mission Planner's Actions tab fields).
 * Typed in the display units, always sent in metres and m/s:
 *  - speed: MAV_CMD_DO_CHANGE_SPEED (airspeed for planes, ground speed for others);
 *  - altitude: MISSION_ITEM "altitude change only" (current = 3) in the chosen frame;
 *  - loiter radius: the WP_LOITER_RAD / LOIT_RADIUS parameter (keeps a negative = anticlockwise sign).
 */
function FlightTargets({ v }: { v: VehicleState }) {
  const units = useUnits();
  useStore(paramStore); // loiter radius follows the parameter list
  const [speed, setSpeed] = useState<number | null>(null);
  const [alt, setAlt] = useState<number | null>(null);
  const [frame, setFrame] = useSetting<number>("actions.altFrame", 3);
  const [radius, setRadius] = useState<number | null>(null);

  const isPlane = v.vehicleClass === "plane" || v.vehicleClass === "vtol";
  const speedKind = isPlane ? "airspeed" : "ground speed";
  const loiterParam = findParam(v.sysid, LOITER_PARAMS);
  // Show the vehicle's radius until the user types another.
  const radiusShown = radius ?? (loiterParam ? Math.abs(loiterParam.value) : null);
  const u = (q: Quantity) => unit(q, units).label;
  const fmt = (q: Quantity, si: number) => `${convert(q, si, units).toFixed(decimalsFor(q, 1, units))} ${u(q)}`;

  const changeSpeed = () => {
    if (speed === null || !(speed > 0)) return;
    // P1 speed type: 0 airspeed, 1 ground speed; P3 throttle -1 = no change.
    run(`Change ${speedKind} to ${fmt("speed", speed)}`, api.sendCommand(v.sysid, 178, [isPlane ? 0 : 1, speed, -1, 0, 0, 0, 0]));
  };
  const changeAlt = () => {
    if (alt === null) return;
    const f = ALT_FRAMES.find((x) => x.frame === frame) ?? ALT_FRAMES[0];
    run(`Change altitude to ${fmt("alt", alt)} (${f.label})`, api.changeAltitude(v.sysid, alt, f.frame));
  };
  const setLoiterRadius = () => {
    if (!loiterParam || radiusShown === null || !(radiusShown > 0)) return;
    // Keep the direction: a negative WP_LOITER_RAD means loiter anticlockwise.
    const value = (loiterParam.value < 0 ? -1 : 1) * (isIntegerParam(loiterParam) ? Math.round(radiusShown) : radiusShown);
    run(`Set ${loiterParam.name} to ${value} m`, writeParamNow(v.sysid, loiterParam.name, value).then(() => setRadius(null)));
  };

  return (
    <section>
      <h4>Speed, altitude &amp; loiter radius</h4>
      <div className="flight-targets">
        <label title={`Target ${speedKind} (MAV_CMD_DO_CHANGE_SPEED). Now: ${fmt("speed", isPlane ? v.airspeed : v.groundspeed)}`}>
          {isPlane ? "Airspeed" : "Speed"}
        </label>
        <span className="ft-value">
          <UnitInput q="speed" value={speed} onChange={setSpeed} placeholder={convert("speed", isPlane ? v.airspeed : v.groundspeed, units).toFixed(1)} style={{ width: 70 }} />
          <span className="muted">{u("speed")}</span>
        </span>
        {/* ArduPlane accepts a speed change only in Auto / Guided (FAILED in Loiter, RTL, manual modes). */}
        {isPlane && v.firmware === "ArduPlane" && !/^(auto|guided)$/i.test(v.modeName) ? (
          <span className="small ft-warn" title="ArduPlane only changes speed in Auto or Guided; in other modes it refuses (FAILED)">
            Auto / Guided only
          </span>
        ) : (
          <span />
        )}
        <button disabled={speed === null || !(speed > 0)} onClick={changeSpeed}>Change Speed</button>

        <label title="New target altitude; where the vehicle is going stays the same">Altitude</label>
        <span className="ft-value">
          <UnitInput q="alt" value={alt} onChange={setAlt} placeholder={convert("alt", v.altRel, units).toFixed(0)} style={{ width: 70 }} />
          <span className="muted">{u("alt")}</span>
        </span>
        <select value={frame} onChange={(e) => setFrame(Number(e.target.value))} title={ALT_FRAMES.find((x) => x.frame === frame)?.hint}>
          {ALT_FRAMES.map((f) => (
            <option key={f.frame} value={f.frame} title={f.hint}>{f.label}</option>
          ))}
        </select>
        <button disabled={alt === null} onClick={changeAlt}>Change Altitude</button>

        <label
          title={
            loiterParam
              ? `Sets ${loiterParam.name}${isIntegerParam(loiterParam) ? " (whole metres)" : ""}${loiterParam.value < 0 ? "; anticlockwise kept" : ""}`
              : "Needs the vehicle's parameters (WP_LOITER_RAD on planes)"
          }
        >
          Loiter radius
        </label>
        <span className="ft-value">
          <UnitInput q="short" value={radiusShown} onChange={setRadius} disabled={!loiterParam} decimals={0} style={{ width: 70 }} />
          <span className="muted">{u("short")}</span>
        </span>
        <span className="muted small ft-note">{loiterParam ? (loiterParam.value < 0 ? "anticlockwise" : "") : "no parameter"}</span>
        <button disabled={!loiterParam || radiusShown === null || !(radiusShown > 0) || radius === null} onClick={setLoiterRadius}>
          Set Loiter Radius
        </button>
      </div>
    </section>
  );
}

export function ActionsPanel() {
  const v = useThrottledStore(vehicleStore, 200);
  const [modes, setModes] = useState<ModeInfo[]>([]);
  const [selectedMode, setSelectedMode] = useState<number | null>(null);
  const [force, setForce] = useState(false);
  const layout = useActionsLayout();
  const sysid = v?.sysid;
  const firmware = v?.firmware;

  useEffect(() => {
    if (sysid === undefined) return setModes([]);
    api.getModes(sysid).then(setModes).catch(() => setModes([]));
  }, [sysid, firmware]);

  if (!v) return <div className="panel-empty">No vehicle connected.</div>;

  const quick = QUICK_MODES[v.firmware]
    .map((name) => modes.find((m) => m.name === name))
    .filter((m): m is ModeInfo => !!m);

  const sections: Record<SectionId, React.ReactNode> = {
    arming: (
      <section>
        <h4>Arming</h4>
        <div className="row">
          {v.armed ? (
            <ConfirmButton label="Disarm" confirmId="disarm" className="danger" onConfirm={() => run("Disarm", api.arm(v.sysid, false, force))} />
          ) : (
            <ConfirmButton label="Arm" confirmId="arm" className="primary" onConfirm={() => run("Arm", api.arm(v.sysid, true, force))} />
          )}
          <label title="Bypass pre-arm checks / disarm in flight. Use with care.">
            <input type="checkbox" checked={force} onChange={(e) => setForce(e.target.checked)} /> Force
          </label>
          <span className={`pill ${v.armed ? "pill-armed" : ""}`}>{v.armed ? "ARMED" : "DISARMED"}</span>
          <SafetySwitch sysid={v.sysid} active={v.outputsActive} />
        </div>
      </section>
    ),
    mission: <MissionControl sysid={v.sysid} firmware={v.firmware} currentSeq={v.currentWp} />,
    targets: <FlightTargets v={v} />,
    modes: (
      <section>
        <h4>Flight mode <span className="muted">— current: {v.modeName}</span></h4>
        <div className="row">
          <select
            value={selectedMode ?? v.modeNum}
            onChange={(e) => setSelectedMode(Number(e.target.value))}
          >
            {modes.map((m) => <option key={m.number} value={m.number}>{m.name}</option>)}
          </select>
          <button
            onClick={() => {
              const m = selectedMode ?? v.modeNum;
              run(`Set mode ${modes.find((x) => x.number === m)?.name ?? m}`, api.setMode(v.sysid, m));
            }}
          >
            Set Mode
          </button>
        </div>
        <div className="mode-grid">
          {quick.map((m) =>
            m.name === "RTL" ? (
              <ConfirmButton key={m.number} label="RTL" confirmId="rtl" className={v.modeNum === m.number ? "active" : ""} onConfirm={() => run("RTL", api.rtl(v.sysid))} />
            ) : (
              <button
                key={m.number}
                className={v.modeNum === m.number ? "active" : ""}
                onClick={() => run(`Set mode ${m.name}`, api.setMode(v.sysid, m.number))}
              >
                {m.name}
              </button>
            ),
          )}
        </div>
      </section>
    ),
  };

  // Sections hidden on LAYOUT > Actions tab are left out; ▲ ▼ move among the shown ones.
  const shown = layout.order.filter((id) => !layout.hidden.has(id));

  return (
    <div className="actions-panel">
      {shown.map((id, i) => (
        <div key={id} className="actions-block">
          <div className="actions-move">
            <button title={`Move "${SECTION_TITLES[id]}" up`} disabled={i === 0} onClick={() => layout.move(id, -1, shown)}>▲</button>
            <button title={`Move "${SECTION_TITLES[id]}" down`} disabled={i === shown.length - 1} onClick={() => layout.move(id, 1, shown)}>▼</button>
          </div>
          {sections[id]}
        </div>
      ))}
      {!shown.length && <div className="panel-empty">Every section is hidden (LAYOUT › Actions tab).</div>}
    </div>
  );
}
