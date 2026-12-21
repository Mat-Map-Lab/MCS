// The tiles of the Actions tab grid (arranged on LAYOUT > Actions tab, actionsGrid.ts). Each tile
// fills its grid cell(s); text scales with the cell size (ActionsPanel sets the font size).
import { useEffect, useState } from "react";
import { REBOOT_COLOR } from "../../shell/buttonColor";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { api } from "../../core/api";
import { createStore, useStore } from "../../core/store";
import { shortCommandName } from "../../mission/abbrev";
import { catalogStore } from "../../mission/catalog";
import { LOITER_RADIUS_PARAMS } from "../../mission/radii";
import { vehicleMissionStore } from "../../mission/vehicleMission";
import { logMessage } from "../../core/telemetry";
import type { Firmware, ModeInfo, VehicleState } from "../../core/types";
import { useSetting } from "../../core/settings";
import { type Quantity, convert, decimalsFor, unit, useUnits } from "../../core/units";
import { findParam, isIntegerParam, paramStore, writeParamNow } from "../../vehicle/paramStore";
import { clearReboot } from "../../vehicle/setupParams";
import { UnitInput } from "../../shell/UnitInput";
import { DO_ACTIONS } from "../../logic/commonCommands";
import { ControlButton } from "../../logic/ControlButton";
import { controlsStore } from "../../logic/engine";
import { joystickStore, presetOf, startJoystick, stopJoystick } from "../../joystick/joystick";
import { toast } from "../../shell/toast";
import type { GridTile } from "./actionsGrid";

/** Quick mode buttons per firmware, by mode name ("Quick mode 1…7" tiles pick from these). */
export const QUICK_MODES: Record<Firmware, string[]> = {
  ArduPlane: ["Auto", "Loiter", "RTL", "FBWA", "Manual", "QLoiter", "QLand"],
  ArduCopter: ["Auto", "Loiter", "RTL", "AltHold", "Stabilize", "Land", "Brake"],
  ArduRover: ["Auto", "Hold", "RTL", "Manual", "Loiter"],
  ArduSub: ["Manual", "Stabilize", "AltHold", "Surface"],
  Px4: ["Auto", "Loiter", "RTL", "Position Control", "Auto: Landing"],
  Unknown: [],
};
export const QUICK_SLOTS = 7;

export async function run(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(`Sent: ${what}`);
  } catch (e) {
    logMessage(`${what} failed: ${e}`, 3);
  }
}

/** The "Force" box, shared by the Force tile and the Arm tile. For one arm / disarm command only
 *  (user requirement): sending it unticks the box, whatever the vehicle answers. Off when MCS starts. */
export const forceStore = createStore(false);

/** The vehicle's flight modes (asked once per vehicle / firmware). */
const modeCache = new Map<string, Promise<ModeInfo[]>>();
export function useModes(v: VehicleState | null): ModeInfo[] {
  const [modes, setModes] = useState<ModeInfo[]>([]);
  const key = v ? `${v.sysid}:${v.firmware}` : "";
  useEffect(() => {
    if (!v || v.sysid < 0) return setModes([]);
    let p = modeCache.get(key);
    if (!p) {
      p = (v.sysid === 0 ? api.modesFor(v.firmware) : api.getModes(v.sysid)).catch(() => []);
      modeCache.set(key, p);
    }
    let live = true;
    p.then((m) => live && setModes(m));
    return () => {
      live = false;
    };
  }, [key]);
  return modes;
}

export interface TileProps {
  v: VehicleState;
  modes: ModeInfo[];
  tile: GridTile;
}

// ------------------------------------------------------------------ arming

/** Colors show the vehicle's state, not the action (user choice): armed = green ("Disarm"),
 *  disarmed = red ("Arm"), like the armed indicator. */
function ArmTile({ v }: TileProps) {
  const send = (on: boolean) => {
    const force = forceStore.get();
    forceStore.set(false);
    void run(`${force ? "Force " : ""}${on ? "Arm" : "Disarm"}`, api.arm(v.sysid, on, force));
  };
  return v.armed ? (
    <ConfirmButton label="Disarm" confirmId="disarm" armed={v.armed} className="primary" onConfirm={() => send(false)} />
  ) : (
    <ConfirmButton label="Arm" confirmId="arm" className="danger" onConfirm={() => send(true)} />
  );
}

function ForceTile() {
  const force = useStore(forceStore);
  return (
    <label className="act-check" title="Bypass pre-arm checks / disarm in flight, for the next Arm / Disarm only (sending it unticks this). Use with care.">
      <input type="checkbox" checked={force} onChange={(e) => forceStore.set(e.target.checked)} /> Force
    </label>
  );
}

function ArmedStateTile({ v }: TileProps) {
  return <span className={`act-pill pill ${v.armed ? "pill-armed" : ""}`}>{v.armed ? "ARMED" : "DISARMED"}</span>;
}

/** Restart the autopilot: PREFLIGHT_REBOOT_SHUTDOWN (246), P1 = 1, as the VEHICLE pages' button.
 *  Sent while armed too, as Mission Planner does: the autopilot refuses, and Messages says so. */
function RebootTile({ v }: TileProps) {
  return (
    <ConfirmButton
      label="Reboot Vehicle"
      confirmLabel="Reboot now?"
      confirmId="rebootVehicle"
      armed={v.armed}
      title="Restart the autopilot (the link drops for a few seconds). It refuses while armed."
      onConfirm={() => run("Reboot Vehicle", api.setupCommand(v.sysid, { kind: "reboot" }).then(clearReboot))}
    />
  );
}

/** Pick a ready-made command (the same list as on Buttons & Switches) and send it. */
function DoActionTile({ v }: TileProps) {
  const [picked, setPicked] = useState("");
  const a = DO_ACTIONS.find((x) => x.label === picked);
  return (
    <span className="act-field" title={a?.hint ?? "Pick an action to send to the vehicle"}>
      <select value={picked} aria-label="Action" onChange={(e) => setPicked(e.target.value)}>
        <option value="" disabled>
          Choose an action…
        </option>
        {DO_ACTIONS.map((x) => (
          <option key={x.label} value={x.label} title={x.hint}>
            {x.label}
          </option>
        ))}
      </select>
      {/* key: picking another action while it asks starts over, so a confirmation is never for
          an action picked after the first click. */}
      <ConfirmButton
        key={picked}
        label="Do Action"
        confirmLabel="Confirm?"
        confirmId="doAction"
        armed={v.armed}
        disabled={!a}
        onConfirm={() => a && run(a.label, api.sendCommand(v.sysid, a.command, a.params))}
      />
    </span>
  );
}

/** The hardware safety switch (ArduPilot; as Mission Planner's "Toggle Safety Switch"):
 *  DO_SET_MODE with base mode 128, custom mode 1 = safety on / 0 = off. State from SYS_STATUS. */
function SafetyTile({ v }: TileProps) {
  if (v.outputsActive === null)
    return (
      <span className="act-empty muted" title="The vehicle doesn't report a safety switch">
        No safety switch
      </span>
    );
  const set = (live: boolean) =>
    run(live ? "Servos active (safety off)" : "Servos safed (safety on)", api.sendCommand(v.sysid, 176, [128, live ? 0 : 1, 0, 0, 0, 0, 0]));
  return v.outputsActive ? (
    <ConfirmButton
      label="Servos Active"
      confirmLabel="Safe the servos?"
      confirmId="servosSafe"
      armed={v.armed}
      className="safety-btn safety-active"
      title="Servos and motors are live (safety switch off). Click, then confirm, to safe them (safety on)."
      onConfirm={() => set(false)}
    />
  ) : (
    <ConfirmButton
      label="Servos Safed"
      confirmLabel="Make servos live?"
      confirmId="servosLive"
      armed={v.armed}
      className="safety-btn safety-safed"
      title="Servos and motors are safed (safety switch on). Confirm to make them live (safety off)."
      onConfirm={() => set(true)}
    />
  );
}

// ------------------------------------------------------------------ flight modes

/** The mode a "Mode button" tile stands for: a quick slot ("quick:2" = the 3rd quick mode of the
 *  vehicle's firmware) or a fixed mode name. */
export function tileMode(tile: GridTile, v: VehicleState, modes: ModeInfo[]): ModeInfo | undefined {
  const m = tile.mode ?? "quick:0";
  const name = m.startsWith("quick:") ? QUICK_MODES[v.firmware]?.[Number(m.slice(6))] : m;
  return name ? modes.find((x) => x.name.toLowerCase() === name.toLowerCase()) : undefined;
}

function ModeTile({ v, modes, tile }: TileProps) {
  const m = tileMode(tile, v, modes);
  if (!m) return null; // this vehicle has no such mode: leave the cell empty
  const active = v.modeNum === m.number ? "active" : "";
  return m.name === "RTL" ? (
    <ConfirmButton label="RTL" confirmId="rtl" armed={v.armed} className={active} onConfirm={() => run("RTL", api.rtl(v.sysid))} />
  ) : (
    <button className={active} onClick={() => run(`Set mode ${m.name}`, api.setMode(v.sysid, m.number))}>
      {m.name}
    </button>
  );
}

function ModeSelectTile({ v, modes }: TileProps) {
  const [selected, setSelected] = useState<number | null>(null);
  return (
    <span className="act-field" title={`Current mode: ${v.modeName}`}>
      <select value={selected ?? v.modeNum} onChange={(e) => setSelected(Number(e.target.value))}>
        {modes.map((m) => (
          <option key={m.number} value={m.number}>
            {m.name}
          </option>
        ))}
      </select>
      <button
        onClick={() => {
          const m = selected ?? v.modeNum;
          run(`Set mode ${modes.find((x) => x.number === m)?.name ?? m}`, api.setMode(v.sysid, m));
        }}
      >
        Set Mode
      </button>
    </span>
  );
}

function CurrentModeTile({ v }: TileProps) {
  return (
    <span className="act-readout" title="Current flight mode">
      <span className="muted">Mode</span> <b>{v.modeName || "–"}</b>
    </span>
  );
}

// ------------------------------------------------------------------ mission

/** The mission on the vehicle and where it is in it. "WP" is loose: DO commands count too, like
 *  the table's # column; numbers are the table's, sent as the vehicle's sequence (ArduPilot:
 *  home = 0). */
function useMissionNav(v: VehicleState) {
  const vm = useStore(vehicleMissionStore);
  useStore(catalogStore); // re-render once command names are loaded
  const items = vm && vm.sysid === v.sysid ? vm.mission.items : [];
  const first = v.firmware === "Px4" ? 0 : 1;
  const currentIdx = v.currentWp - first;
  const hasCurrent = currentIdx >= 0 && currentIdx < items.length;
  const label = (i: number) => `${i + 1} - ${shortCommandName(items[i].command)}`;
  const go = (i: number) => run(`Set current to ${label(i)}`, api.setMissionCurrent(v.sysid, i + first));
  return { items, currentIdx, hasCurrent, label, go };
}

function WpPickTile({ v }: TileProps) {
  const nav = useMissionNav(v);
  /** The drop-down follows the current item until the user picks another. */
  const [picked, setPicked] = useState<number | null>(null);
  const shown = picked ?? (nav.hasCurrent ? nav.currentIdx : 0);
  return (
    <span className="act-field" title={`Current: ${nav.hasCurrent ? nav.label(nav.currentIdx) : nav.items.length ? "–" : "no mission read"}`}>
      <select value={nav.items.length ? shown : ""} disabled={!nav.items.length} onChange={(e) => setPicked(Number(e.target.value))}>
        {!nav.items.length && <option value="">No mission on the vehicle</option>}
        {nav.items.map((_, i) => (
          <option key={i} value={i}>
            {nav.label(i)}
            {i === nav.currentIdx ? "  (current)" : ""}
          </option>
        ))}
      </select>
      <button
        className="primary"
        disabled={!nav.items.length}
        onClick={() => {
          setPicked(null);
          nav.go(shown);
        }}
        title="Make the selected item the current one (the vehicle goes to it in AUTO)"
      >
        Execute
      </button>
    </span>
  );
}

function WpStepTile({ v, step }: TileProps & { step: -1 | 1 }) {
  const nav = useMissionNav(v);
  const to = nav.hasCurrent ? nav.currentIdx + step : step > 0 ? 0 : -1;
  const ok = to >= 0 && to < nav.items.length;
  return (
    <button
      disabled={!ok}
      onClick={() => nav.go(to)}
      title={ok ? `Go to ${nav.label(to)}` : step < 0 ? "Already at the first item" : "Already at the last item"}
    >
      {step < 0 ? "◀ Execute Previous WP" : "Execute Next WP ▶"}
    </button>
  );
}

/** Restart the mission: make its first item the current one (ArduPilot 1, as home is 0; PX4 0).
 *  The flight mode doesn't change: in AUTO the vehicle heads there at once, otherwise when it is
 *  next switched to AUTO. */
function RestartMissionTile({ v }: TileProps) {
  const nav = useMissionNav(v);
  const ok = nav.items.length > 0;
  return (
    <ConfirmButton
      label="Restart Mission"
      confirmLabel="Restart from 1?"
      confirmId="restartMission"
      armed={v.armed}
      disabled={!ok}
      title={ok ? `Make ${nav.label(0)} the current item (the vehicle goes there in AUTO)` : "No mission read from the vehicle"}
      onConfirm={() => nav.go(0)}
    />
  );
}

// ------------------------------------------------------------------ speed / altitude / loiter

const ALT_FRAMES = [
  { frame: 3, label: "Relative", hint: "Above the home position" },
  { frame: 0, label: "MSL", hint: "Above mean sea level" },
  { frame: 10, label: "Terrain", hint: "Above the ground below (needs terrain data on the vehicle)" },
];

function useFmt() {
  const units = useUnits();
  return {
    units,
    u: (q: Quantity) => unit(q, units).label,
    fmt: (q: Quantity, si: number) => `${convert(q, si, units).toFixed(decimalsFor(q, 1, units))} ${unit(q, units).label}`,
  };
}

/** Change speed: MAV_CMD_DO_CHANGE_SPEED (airspeed for planes, ground speed for others); ArduPlane
 *  accepts it only in Auto / Guided. */
function SpeedTile({ v }: TileProps) {
  const { units, u, fmt } = useFmt();
  const [speed, setSpeed] = useState<number | null>(null);
  const isPlane = v.vehicleClass === "plane" || v.vehicleClass === "vtol";
  const kind = isPlane ? "airspeed" : "ground speed";
  const wrongMode = isPlane && v.firmware === "ArduPlane" && !/^(auto|guided)$/i.test(v.modeName);
  return (
    <span className="act-field">
      <span
        className={`act-label ${wrongMode ? "warn" : ""}`}
        title={wrongMode ? "ArduPlane only changes speed in Auto or Guided; in other modes it refuses" : `Target ${kind}`}
      >
        {isPlane ? "Airspeed" : "Speed"}
        {wrongMode ? " ⚠" : ""}
      </span>
      <UnitInput q="speed" value={speed} onChange={setSpeed} placeholder={convert("speed", isPlane ? v.airspeed : v.groundspeed, units).toFixed(1)} />
      <span className="muted act-unit">{u("speed")}</span>
      <button
        disabled={speed === null || !(speed > 0)}
        onClick={() => speed && run(`Change ${kind} to ${fmt("speed", speed)}`, api.sendCommand(v.sysid, 178, [isPlane ? 0 : 1, speed, -1, 0, 0, 0, 0]))}
      >
        Change Speed
      </button>
    </span>
  );
}

/** Change altitude: MISSION_ITEM "altitude change only" (current = 3) in the chosen frame. */
function AltitudeTile({ v }: TileProps) {
  const { units, u, fmt } = useFmt();
  const [alt, setAlt] = useState<number | null>(null);
  const [frame, setFrame] = useSetting<number>("actions.altFrame", 3);
  const f = ALT_FRAMES.find((x) => x.frame === frame) ?? ALT_FRAMES[0];
  return (
    <span className="act-field">
      <span className="act-label" title="New target altitude; where the vehicle is going stays the same">
        Altitude
      </span>
      <UnitInput q="alt" value={alt} onChange={setAlt} placeholder={convert("alt", v.altRel, units).toFixed(0)} />
      <span className="muted act-unit">{u("alt")}</span>
      <select value={frame} onChange={(e) => setFrame(Number(e.target.value))} title={f.hint}>
        {ALT_FRAMES.map((x) => (
          <option key={x.frame} value={x.frame} title={x.hint}>
            {x.label}
          </option>
        ))}
      </select>
      <button
        disabled={alt === null}
        onClick={() => alt !== null && run(`Change altitude to ${fmt("alt", alt)} (${f.label})`, api.changeAltitude(v.sysid, alt, f.frame))}
      >
        Change Altitude
      </button>
    </span>
  );
}

/** Loiter radius: writes WP_LOITER_RAD / LOIT_RADIUS (keeps a negative = anticlockwise sign). */
function LoiterTile({ v }: TileProps) {
  const { u } = useFmt();
  useStore(paramStore); // follows the parameter list
  const [radius, setRadius] = useState<number | null>(null);
  const p = findParam(v.sysid, LOITER_RADIUS_PARAMS);
  const shown = radius ?? (p ? Math.abs(p.value) : null);
  const set = () => {
    if (!p || shown === null || !(shown > 0)) return;
    const value = (p.value < 0 ? -1 : 1) * (isIntegerParam(p) ? Math.round(shown) : shown);
    run(
      `Set ${p.name} to ${value} m`,
      writeParamNow(v.sysid, p.name, value).then(() => setRadius(null)),
    );
  };
  return (
    <span className="act-field">
      <span
        className="act-label"
        title={
          p
            ? `Sets ${p.name}${isIntegerParam(p) ? " (whole meters)" : ""}${p.value < 0 ? "; anticlockwise kept" : ""}`
            : "Needs the vehicle's parameters (WP_LOITER_RAD on planes)"
        }
      >
        Loiter radius
      </span>
      <UnitInput q="short" value={shown} onChange={setRadius} disabled={!p} decimals={0} />
      <span className="muted act-unit">{u("short")}</span>
      <button disabled={!p || shown === null || !(shown > 0) || radius === null} onClick={set}>
        Set Loiter Radius
      </button>
    </span>
  );
}

// ------------------------------------------------------------------ headings

/** A section heading, as on the original tab ("FLIGHT MODE — current: Manual"). */
function HeadingTile({ v, tile }: TileProps) {
  const nav = useMissionNav(v);
  const info =
    tile.info === "mode"
      ? v.modeName || "–"
      : tile.info === "mission"
        ? nav.hasCurrent
          ? nav.label(nav.currentIdx)
          : nav.items.length
            ? "–"
            : "no mission read"
        : null;
  return (
    <span className="act-heading">
      {tile.text ?? "Heading"}
      {info !== null && <span className="muted"> — current: {info}</span>}
    </span>
  );
}

/** The joystick or gamepad (Joystick panel): turn it on (asks, as set for "joystickOn") or off (never asks). */
function JoystickTile({ v }: TileProps) {
  const js = useStore(joystickStore);
  if (js.active !== null) {
    return (
      <button className="danger" title="Hand the sticks back to the RC radio" onClick={() => void stopJoystick()}>
        Joystick Off
      </button>
    );
  }
  const ok = v.connected && presetOf(v.firmware) !== null;
  return (
    <ConfirmButton
      // A confirmation started for one vehicle never turns it on for another one.
      key={v.sysid}
      label="Joystick On"
      confirmLabel="Drive with the joystick?"
      confirmId="joystickOn"
      armed={v.armed}
      disabled={!ok}
      title={ok ? "The joystick drives the vehicle (set it up in the Joystick panel)" : `No joystick for ${v.firmware}`}
      onConfirm={() => startJoystick(v.sysid).catch((e) => toast(`Joystick not turned on: ${e instanceof Error ? e.message : e}`))}
    />
  );
}

/** A user's button / switch (SYSTEM > Buttons & Switches). */
function ControlTile({ tile }: TileProps) {
  const c = useStore(controlsStore).find((x) => x.id === tile.control);
  if (!c)
    return (
      <span className="act-empty muted" title="Its button / switch was deleted (SETTINGS > Buttons & Switches)">
        Deleted button
      </span>
    );
  return <ControlButton control={c} className="act-ctl" />;
}

// ------------------------------------------------------------------ catalog

export type TileType =
  | "heading"
  | "arm"
  | "force"
  | "armedState"
  | "safety"
  | "reboot"
  | "doAction"
  | "mode"
  | "modeSelect"
  | "currentMode"
  | "wpPick"
  | "wpPrev"
  | "wpNext"
  | "restartMission"
  | "speed"
  | "altitude"
  | "loiter"
  | "joystick"
  | "control";

export interface TileDef {
  type: TileType;
  label: string;
  hint: string;
  group: "Layout" | "Arming" | "Flight mode" | "Mission" | "Speed, altitude & loiter" | "Joystick" | "Your buttons & switches";
  /** Size when added. */
  w: number;
  h: number;
  /** Has a mode to choose (Mode button). */
  hasMode?: boolean;
  /** One per user button / switch (SYSTEM > Buttons & Switches), not one in all. */
  perControl?: boolean;
  /** Its button can be given a color. Not Arm and the safety switch, whose color is the
   *  vehicle's state. */
  color?: boolean;
  /** Its button's color until the user picks one (missing = the usual button color). */
  defaultColor?: string;
  render: (p: TileProps) => React.ReactNode;
}

export const TILE_DEFS: TileDef[] = [
  {
    type: "heading",
    label: "Heading",
    hint: "A section heading (its text, optionally the current mode / mission item)",
    group: "Layout",
    w: 4,
    h: 1,
    render: (p) => <HeadingTile {...p} />,
  },
  { type: "arm", label: "Arm / Disarm", hint: "Arm, or Disarm when armed", group: "Arming", w: 1, h: 1, render: (p) => <ArmTile {...p} /> },
  {
    type: "force",
    label: "Force",
    hint: "Bypass pre-arm checks / disarm in flight (used by Arm / Disarm)",
    group: "Arming",
    w: 1,
    h: 1,
    render: () => <ForceTile />,
  },
  { type: "armedState", label: "Armed indicator", hint: "ARMED / DISARMED", group: "Arming", w: 1, h: 1, render: (p) => <ArmedStateTile {...p} /> },
  { type: "safety", label: "Safety switch", hint: "Servos Safed / Servos Active", group: "Arming", w: 1, h: 1, render: (p) => <SafetyTile {...p} /> },
  {
    type: "reboot",
    label: "Reboot Vehicle",
    hint: "Restart the autopilot (it refuses while armed)",
    group: "Arming",
    w: 1,
    h: 1,
    color: true,
    defaultColor: REBOOT_COLOR,
    render: (p) => <RebootTile {...p} />,
  },
  {
    type: "doAction",
    label: "Do Action",
    hint: "Pick a ready-made command (calibrate, start the mission, reset a battery…) and send it",
    group: "Arming",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <DoActionTile {...p} />,
  },
  {
    type: "mode",
    label: "Mode button",
    hint: "One flight mode (a quick mode of the vehicle's type, or a fixed mode)",
    group: "Flight mode",
    w: 1,
    h: 1,
    hasMode: true,
    color: true,
    render: (p) => <ModeTile {...p} />,
  },
  {
    type: "modeSelect",
    label: "Mode list + Set Mode",
    hint: "Every mode of the vehicle",
    group: "Flight mode",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <ModeSelectTile {...p} />,
  },
  { type: "currentMode", label: "Current mode", hint: "Shows the flight mode", group: "Flight mode", w: 2, h: 1, render: (p) => <CurrentModeTile {...p} /> },
  {
    type: "wpPick",
    label: "Mission item + Execute",
    hint: "Pick a mission item and make it the current one",
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpPickTile {...p} />,
  },
  {
    type: "wpPrev",
    label: "Execute Previous WP",
    hint: "Back to the previous mission item",
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpStepTile {...p} step={-1} />,
  },
  {
    type: "wpNext",
    label: "Execute Next WP",
    hint: "Skip ahead to the next mission item",
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpStepTile {...p} step={1} />,
  },
  {
    type: "restartMission",
    label: "Restart Mission",
    hint: "Back to mission item 1 (asks first)",
    group: "Mission",
    w: 1,
    h: 1,
    color: true,
    render: (p) => <RestartMissionTile {...p} />,
  },
  {
    type: "speed",
    label: "Change Speed",
    hint: "Target airspeed / ground speed",
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <SpeedTile {...p} />,
  },
  {
    type: "altitude",
    label: "Change Altitude",
    hint: "Target altitude, with its frame",
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <AltitudeTile {...p} />,
  },
  {
    type: "loiter",
    label: "Loiter Radius",
    hint: "WP_LOITER_RAD / LOIT_RADIUS",
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <LoiterTile {...p} />,
  },
  {
    type: "joystick",
    label: "Joystick On / Off",
    hint: "Turn joystick / gamepad control on or off (set up in the Joystick panel)",
    group: "Joystick",
    w: 1,
    h: 1,
    render: (p) => <JoystickTile {...p} />,
  },
  {
    type: "control",
    label: "Your button / switch",
    hint: "A button or switch made on SETTINGS > Buttons & Switches",
    group: "Your buttons & switches",
    w: 1,
    h: 1,
    perControl: true,
    render: (p) => <ControlTile {...p} />,
  },
];

export const TILE_BY_TYPE = new Map(TILE_DEFS.map((d) => [d.type, d]));

/** A tile's name in the editor ("Mode button: Quick 3", "Mode button: Loiter"). */
export function tileName(t: GridTile): string {
  const d = TILE_BY_TYPE.get(t.type);
  if (!d) return t.type;
  if (t.type === "heading") return `Heading: ${t.text ?? ""}`;
  if (t.type === "control") return controlsStore.get().find((c) => c.id === t.control)?.name || "Deleted button";
  if (!d.hasMode) return d.label;
  const m = t.mode ?? "quick:0";
  return m.startsWith("quick:") ? `Quick mode ${Number(m.slice(6)) + 1}` : m;
}
