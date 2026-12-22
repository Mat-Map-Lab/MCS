// The tiles of the Actions tab grid (arranged on LAYOUT > Actions tab, actionsGrid.ts). Each tile
// fills its grid cell(s); text scales with the cell size (ActionsPanel sets the font size).
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
import { rebootAutopilot } from "../../vehicle/setupParams";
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

/** Sends a command and says on the Messages tab that it was sent, or why it failed (`what`: the
 *  action, in the UI's language). */
export async function run(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(t`Sent: ${what}`);
  } catch (e) {
    const error = String(e);
    logMessage(t`${what} failed: ${error}`, 3);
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
    const what = force ? (on ? t`Force Arm` : t`Force Disarm`) : on ? t({ message: "Arm", context: "action" }) : t({ message: "Disarm", context: "action" });
    void run(what, api.arm(v.sysid, on, force));
  };
  return v.armed ? (
    <ConfirmButton
      label={t({ message: "Disarm", context: "button: disarm the vehicle" })}
      confirmId="disarm"
      armed={v.armed}
      className="primary"
      onConfirm={() => send(false)}
    />
  ) : (
    <ConfirmButton label={t({ message: "Arm", context: "button: arm the vehicle" })} confirmId="arm" className="danger" onConfirm={() => send(true)} />
  );
}

function ForceTile() {
  const force = useStore(forceStore);
  return (
    <label className="act-check" title={t`Bypass pre-arm checks / disarm in flight, for the next Arm / Disarm only (sending it unticks this). Use with care.`}>
      <input type="checkbox" checked={force} onChange={(e) => forceStore.set(e.target.checked)} /> <Trans context="checkbox: force arm / disarm">Force</Trans>
    </label>
  );
}

function ArmedStateTile({ v }: TileProps) {
  return <span className={`act-pill pill ${v.armed ? "pill-armed" : ""}`}>{v.armed ? t`ARMED` : t`DISARMED`}</span>;
}

/** Restart the autopilot: PREFLIGHT_REBOOT_SHUTDOWN (246), P1 = 1, as the VEHICLE pages' button.
 *  Sent while armed too, as Mission Planner does: the autopilot refuses, and Messages says so. */
function RebootTile({ v }: TileProps) {
  return (
    <ConfirmButton
      label={t`Reboot Vehicle`}
      confirmLabel={t`Reboot now?`}
      confirmId="rebootVehicle"
      armed={v.armed}
      title={t`Restart the autopilot (the link drops for a few seconds). It refuses while armed.`}
      onConfirm={() =>
        run(
          t`Reboot Vehicle`,
          rebootAutopilot(v.sysid).then(() => {}),
        )
      }
    />
  );
}

/** Pick a ready-made command (the same list as on Buttons & Switches) and send it. */
function DoActionTile({ v }: TileProps) {
  // Picked by its place in the list (the label changes with the language).
  const [picked, setPicked] = useState("");
  const a = picked === "" ? undefined : DO_ACTIONS[Number(picked)];
  return (
    <span className="act-field" title={a?.hint ?? t`Pick an action to send to the vehicle`}>
      <select value={picked} aria-label={t`Action`} onChange={(e) => setPicked(e.target.value)}>
        <option value="" disabled>
          {t`Choose an action…`}
        </option>
        {DO_ACTIONS.map((x, i) => (
          <option key={i} value={String(i)} title={x.hint}>
            {x.label}
          </option>
        ))}
      </select>
      {/* key: picking another action while it asks starts over, so a confirmation is never for
          an action picked after the first click. */}
      <ConfirmButton
        key={picked}
        label={t`Do Action`}
        confirmLabel={t`Confirm?`}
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
      <span className="act-empty muted" title={t`The vehicle doesn't report a safety switch`}>
        <Trans>No safety switch</Trans>
      </span>
    );
  const set = (live: boolean) =>
    run(live ? t`Servos active (safety off)` : t`Servos safed (safety on)`, api.sendCommand(v.sysid, 176, [128, live ? 0 : 1, 0, 0, 0, 0, 0]));
  return v.outputsActive ? (
    <ConfirmButton
      label={t`Servos Active`}
      confirmLabel={t`Safe the servos?`}
      confirmId="servosSafe"
      armed={v.armed}
      className="safety-btn safety-active"
      title={t`Servos and motors are live (safety switch off). Click, then confirm, to safe them (safety on).`}
      onConfirm={() => set(false)}
    />
  ) : (
    <ConfirmButton
      label={t`Servos Safed`}
      confirmLabel={t`Make servos live?`}
      confirmId="servosLive"
      armed={v.armed}
      className="safety-btn safety-safed"
      title={t`Servos and motors are safed (safety switch on). Confirm to make them live (safety off).`}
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
    <button
      className={active}
      onClick={() => {
        const mode = m.name;
        void run(t`Set mode ${mode}`, api.setMode(v.sysid, m.number));
      }}
    >
      {m.name}
    </button>
  );
}

function ModeSelectTile({ v, modes }: TileProps) {
  const [selected, setSelected] = useState<number | null>(null);
  const modeName = v.modeName;
  return (
    <span className="act-field" title={t`Current mode: ${modeName}`}>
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
          const mode = modes.find((x) => x.number === m)?.name ?? String(m);
          void run(t`Set mode ${mode}`, api.setMode(v.sysid, m));
        }}
      >
        <Trans>Set Mode</Trans>
      </button>
    </span>
  );
}

function CurrentModeTile({ v }: TileProps) {
  return (
    <span className="act-readout" title={t`Current flight mode`}>
      <span className="muted">
        <Trans context="flight mode">Mode</Trans>
      </span>{" "}
      <b>{v.modeName || "–"}</b>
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
  const go = (i: number) => {
    const item = label(i);
    return run(t`Set current to ${item}`, api.setMissionCurrent(v.sysid, i + first));
  };
  return { items, currentIdx, hasCurrent, label, go };
}

function WpPickTile({ v }: TileProps) {
  const nav = useMissionNav(v);
  /** The drop-down follows the current item until the user picks another. */
  const [picked, setPicked] = useState<number | null>(null);
  const shown = picked ?? (nav.hasCurrent ? nav.currentIdx : 0);
  const current = nav.hasCurrent ? nav.label(nav.currentIdx) : nav.items.length ? "–" : t`no mission read`;
  return (
    <span className="act-field" title={t`Current: ${current}`}>
      <select value={nav.items.length ? shown : ""} disabled={!nav.items.length} onChange={(e) => setPicked(Number(e.target.value))}>
        {!nav.items.length && <option value="">{t`No mission on the vehicle`}</option>}
        {nav.items.map((_, i) => (
          <option key={i} value={i}>
            {nav.label(i)}
            {i === nav.currentIdx ? `  ${t`(current)`}` : ""}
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
        title={t`Make the selected item the current one (the vehicle goes to it in AUTO)`}
      >
        <Trans>Execute</Trans>
      </button>
    </span>
  );
}

function WpStepTile({ v, step }: TileProps & { step: -1 | 1 }) {
  const nav = useMissionNav(v);
  const to = nav.hasCurrent ? nav.currentIdx + step : step > 0 ? 0 : -1;
  const ok = to >= 0 && to < nav.items.length;
  const target = ok ? nav.label(to) : "";
  return (
    <button disabled={!ok} onClick={() => nav.go(to)} title={ok ? t`Go to ${target}` : step < 0 ? t`Already at the first item` : t`Already at the last item`}>
      {step < 0 ? `◀ ${t`Execute Previous WP`}` : `${t`Execute Next WP`} ▶`}
    </button>
  );
}

/** Restart the mission: make its first item the current one (ArduPilot 1, as home is 0; PX4 0).
 *  The flight mode doesn't change: in AUTO the vehicle heads there at once, otherwise when it is
 *  next switched to AUTO. */
function RestartMissionTile({ v }: TileProps) {
  const nav = useMissionNav(v);
  const ok = nav.items.length > 0;
  const firstItem = ok ? nav.label(0) : "";
  return (
    <ConfirmButton
      label={t`Restart Mission`}
      confirmLabel={t`Restart from 1?`}
      confirmId="restartMission"
      armed={v.armed}
      disabled={!ok}
      title={ok ? t`Make ${firstItem} the current item (the vehicle goes there in AUTO)` : t`No mission read from the vehicle`}
      onConfirm={() => nav.go(0)}
    />
  );
}

// ------------------------------------------------------------------ speed / altitude / loiter

// label and hint are getters (shown, and on the Messages tab).
const ALT_FRAMES = [
  {
    frame: 3,
    get label() {
      return t({ message: "Relative", context: "altitude frame" });
    },
    get hint() {
      return t`Above the home position`;
    },
  },
  {
    frame: 0,
    get label() {
      return t({ message: "MSL", context: "altitude frame: mean sea level" });
    },
    get hint() {
      return t`Above mean sea level`;
    },
  },
  {
    frame: 10,
    get label() {
      return t({ message: "Terrain", context: "altitude frame: above the ground" });
    },
    get hint() {
      return t`Above the ground below (needs terrain data on the vehicle)`;
    },
  },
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
  const wrongMode = isPlane && v.firmware === "ArduPlane" && !/^(auto|guided)$/i.test(v.modeName);
  return (
    <span className="act-field">
      <span
        className={`act-label ${wrongMode ? "warn" : ""}`}
        title={wrongMode ? t`ArduPlane only changes speed in Auto or Guided; in other modes it refuses` : isPlane ? t`Target airspeed` : t`Target ground speed`}
      >
        {isPlane ? t`Airspeed` : t`Speed`}
        {wrongMode ? " ⚠" : ""}
      </span>
      <UnitInput q="speed" value={speed} onChange={setSpeed} placeholder={convert("speed", isPlane ? v.airspeed : v.groundspeed, units).toFixed(1)} />
      <span className="muted act-unit">{u("speed")}</span>
      <button
        disabled={speed === null || !(speed > 0)}
        onClick={() => {
          if (!speed) return;
          const value = fmt("speed", speed);
          void run(
            isPlane ? t`Change airspeed to ${value}` : t`Change ground speed to ${value}`,
            api.sendCommand(v.sysid, 178, [isPlane ? 0 : 1, speed, -1, 0, 0, 0, 0]),
          );
        }}
      >
        <Trans>Change Speed</Trans>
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
      <span className="act-label" title={t`New target altitude; where the vehicle is going stays the same`}>
        <Trans>Altitude</Trans>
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
        onClick={() => {
          if (alt === null) return;
          const value = fmt("alt", alt);
          const frame = f.label;
          void run(t`Change altitude to ${value} (${frame})`, api.changeAltitude(v.sysid, alt, f.frame));
        }}
      >
        <Trans>Change Altitude</Trans>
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
  const name = p?.name ?? "";
  const set = () => {
    if (!p || shown === null || !(shown > 0)) return;
    const value = (p.value < 0 ? -1 : 1) * (isIntegerParam(p) ? Math.round(shown) : shown);
    const param = p.name;
    run(
      t`Set ${param} to ${value} m`,
      writeParamNow(v.sysid, p.name, value).then(() => setRadius(null)),
    );
  };
  return (
    <span className="act-field">
      <span
        className="act-label"
        title={
          p
            ? isIntegerParam(p)
              ? p.value < 0
                ? t`Sets ${name} (whole meters); anticlockwise kept`
                : t`Sets ${name} (whole meters)`
              : p.value < 0
                ? t`Sets ${name}; anticlockwise kept`
                : t`Sets ${name}`
            : t`Needs the vehicle's parameters (WP_LOITER_RAD on planes)`
        }
      >
        <Trans>Loiter radius</Trans>
      </span>
      <UnitInput q="short" value={shown} onChange={setRadius} disabled={!p} decimals={0} />
      <span className="muted act-unit">{u("short")}</span>
      <button disabled={!p || shown === null || !(shown > 0) || radius === null} onClick={set}>
        <Trans>Set Loiter Radius</Trans>
      </button>
    </span>
  );
}

// ------------------------------------------------------------------ headings

/** A heading's text as shown: the built-in ones (the default grid's, a new heading's) are stored
 *  in English and shown in the language of the moment; text the user typed as it is. */
export function headingText(text: string | undefined): string {
  switch (text ?? "Heading") {
    case "Heading":
      return t({ message: "Heading", context: "a section heading on the Actions tab" });
    case "Arming":
      return t({ message: "Arming", context: "Actions tab button group" });
    case "Mission":
      return t({ message: "Mission", context: "Actions tab button group" });
    case "Flight mode":
      return t({ message: "Flight mode", context: "Actions tab button group" });
    case "Speed, altitude & loiter radius":
      return t`Speed, altitude & loiter radius`;
    default:
      return text ?? "";
  }
}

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
            : t`no mission read`
        : null;
  return (
    <span className="act-heading">
      {headingText(tile.text)}
      {info !== null && (
        <span className="muted">
          {" "}
          <Trans>— current: {info}</Trans>
        </span>
      )}
    </span>
  );
}

/** The joystick or gamepad (Joystick panel): turn it on (asks, as set for "joystickOn") or off (never asks). */
function JoystickTile({ v }: TileProps) {
  const js = useStore(joystickStore);
  if (js.active !== null) {
    return (
      <button className="danger" title={t`Hand the sticks back to the RC radio`} onClick={() => void stopJoystick()}>
        <Trans>Joystick Off</Trans>
      </button>
    );
  }
  const ok = v.connected && presetOf(v.firmware) !== null;
  const firmware = v.firmware;
  return (
    <ConfirmButton
      // A confirmation started for one vehicle never turns it on for another one.
      key={v.sysid}
      label={t`Joystick On`}
      confirmLabel={t`Drive with the joystick?`}
      confirmId="joystickOn"
      armed={v.armed}
      disabled={!ok}
      title={ok ? t`The joystick drives the vehicle (set it up in the Joystick panel)` : t`No joystick for ${firmware}`}
      onConfirm={() =>
        startJoystick(v.sysid).catch((e) => {
          const why = e instanceof Error ? e.message : String(e);
          toast(t`Joystick not turned on: ${why}`);
        })
      }
    />
  );
}

/** A user's button / switch (SYSTEM > Buttons & Switches). */
function ControlTile({ tile }: TileProps) {
  const c = useStore(controlsStore).find((x) => x.id === tile.control);
  if (!c)
    return (
      <span className="act-empty muted" title={t`Its button / switch was deleted (SETTINGS > Buttons & Switches)`}>
        <Trans>Deleted button</Trans>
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

// Label and hint are getters: read when shown, in the language of the moment.
export const TILE_DEFS: TileDef[] = [
  {
    type: "heading",
    get label() {
      return t({ message: "Heading", context: "a section heading on the Actions tab" });
    },
    get hint() {
      return t`A section heading (its text, optionally the current mode / mission item)`;
    },
    group: "Layout",
    w: 4,
    h: 1,
    render: (p) => <HeadingTile {...p} />,
  },
  {
    type: "arm",
    get label() {
      return t`Arm / Disarm`;
    },
    get hint() {
      return t`Arm, or Disarm when armed`;
    },
    group: "Arming",
    w: 1,
    h: 1,
    render: (p) => <ArmTile {...p} />,
  },
  {
    type: "force",
    get label() {
      return t({ message: "Force", context: "checkbox: force arm / disarm" });
    },
    get hint() {
      return t`Bypass pre-arm checks / disarm in flight (used by Arm / Disarm)`;
    },
    group: "Arming",
    w: 1,
    h: 1,
    render: () => <ForceTile />,
  },
  {
    type: "armedState",
    get label() {
      return t`Armed indicator`;
    },
    get hint() {
      return t`ARMED / DISARMED`;
    },
    group: "Arming",
    w: 1,
    h: 1,
    render: (p) => <ArmedStateTile {...p} />,
  },
  {
    type: "safety",
    get label() {
      return t`Safety switch`;
    },
    get hint() {
      return t`Servos Safed / Servos Active`;
    },
    group: "Arming",
    w: 1,
    h: 1,
    render: (p) => <SafetyTile {...p} />,
  },
  {
    type: "reboot",
    get label() {
      return t`Reboot Vehicle`;
    },
    get hint() {
      return t`Restart the autopilot (it refuses while armed)`;
    },
    group: "Arming",
    w: 1,
    h: 1,
    color: true,
    defaultColor: REBOOT_COLOR,
    render: (p) => <RebootTile {...p} />,
  },
  {
    type: "doAction",
    get label() {
      return t`Do Action`;
    },
    get hint() {
      return t`Pick a ready-made command (calibrate, start the mission, reset a battery…) and send it`;
    },
    group: "Arming",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <DoActionTile {...p} />,
  },
  {
    type: "mode",
    get label() {
      return t`Mode button`;
    },
    get hint() {
      return t`One flight mode (a quick mode of the vehicle's type, or a fixed mode)`;
    },
    group: "Flight mode",
    w: 1,
    h: 1,
    hasMode: true,
    color: true,
    render: (p) => <ModeTile {...p} />,
  },
  {
    type: "modeSelect",
    get label() {
      return t`Mode list + Set Mode`;
    },
    get hint() {
      return t`Every mode of the vehicle`;
    },
    group: "Flight mode",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <ModeSelectTile {...p} />,
  },
  {
    type: "currentMode",
    get label() {
      return t`Current mode`;
    },
    get hint() {
      return t`Shows the flight mode`;
    },
    group: "Flight mode",
    w: 2,
    h: 1,
    render: (p) => <CurrentModeTile {...p} />,
  },
  {
    type: "wpPick",
    get label() {
      return t`Mission item + Execute`;
    },
    get hint() {
      return t`Pick a mission item and make it the current one`;
    },
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpPickTile {...p} />,
  },
  {
    type: "wpPrev",
    get label() {
      return t`Execute Previous WP`;
    },
    get hint() {
      return t`Back to the previous mission item`;
    },
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpStepTile {...p} step={-1} />,
  },
  {
    type: "wpNext",
    get label() {
      return t`Execute Next WP`;
    },
    get hint() {
      return t`Skip ahead to the next mission item`;
    },
    group: "Mission",
    w: 2,
    h: 1,
    color: true,
    render: (p) => <WpStepTile {...p} step={1} />,
  },
  {
    type: "restartMission",
    get label() {
      return t`Restart Mission`;
    },
    get hint() {
      return t`Back to mission item 1 (asks first)`;
    },
    group: "Mission",
    w: 1,
    h: 1,
    color: true,
    render: (p) => <RestartMissionTile {...p} />,
  },
  {
    type: "speed",
    get label() {
      return t`Change Speed`;
    },
    get hint() {
      return t`Target airspeed / ground speed`;
    },
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <SpeedTile {...p} />,
  },
  {
    type: "altitude",
    get label() {
      return t`Change Altitude`;
    },
    get hint() {
      return t`Target altitude, with its frame`;
    },
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <AltitudeTile {...p} />,
  },
  {
    type: "loiter",
    get label() {
      return t`Loiter Radius`;
    },
    hint: "WP_LOITER_RAD / LOIT_RADIUS",
    group: "Speed, altitude & loiter",
    w: 4,
    h: 1,
    color: true,
    render: (p) => <LoiterTile {...p} />,
  },
  {
    type: "joystick",
    get label() {
      return t`Joystick On / Off`;
    },
    get hint() {
      return t`Turn joystick / gamepad control on or off (set up in the Joystick panel)`;
    },
    group: "Joystick",
    w: 1,
    h: 1,
    render: (p) => <JoystickTile {...p} />,
  },
  {
    type: "control",
    get label() {
      return t`Your button / switch`;
    },
    get hint() {
      return t`A button or switch made on SETTINGS > Buttons & Switches`;
    },
    group: "Your buttons & switches",
    w: 1,
    h: 1,
    perControl: true,
    render: (p) => <ControlTile {...p} />,
  },
];

export const TILE_BY_TYPE = new Map(TILE_DEFS.map((d) => [d.type, d]));

/** A bank group's name as shown (the group itself is a key). */
export function tileGroupLabel(g: TileDef["group"]): string {
  switch (g) {
    case "Layout":
      return t({ message: "Layout", context: "Actions tab button group" });
    case "Arming":
      return t({ message: "Arming", context: "Actions tab button group" });
    case "Flight mode":
      return t({ message: "Flight mode", context: "Actions tab button group" });
    case "Mission":
      return t({ message: "Mission", context: "Actions tab button group" });
    case "Speed, altitude & loiter":
      return t({ message: "Speed, altitude & loiter", context: "Actions tab button group" });
    case "Joystick":
      return t({ message: "Joystick", context: "Actions tab button group" });
    case "Your buttons & switches":
      return t({ message: "Your buttons & switches", context: "Actions tab button group" });
  }
}

/** A tile's name in the editor ("Mode button: Quick 3", "Mode button: Loiter"). */
export function tileName(tile: GridTile): string {
  const d = TILE_BY_TYPE.get(tile.type);
  if (!d) return tile.type;
  const heading = headingText(tile.text);
  if (tile.type === "heading") return t`Heading: ${heading}`;
  if (tile.type === "control") return controlsStore.get().find((c) => c.id === tile.control)?.name || t`Deleted button`;
  if (!d.hasMode) return d.label;
  const m = tile.mode ?? "quick:0";
  const n = Number(m.slice(6)) + 1;
  return m.startsWith("quick:") ? t`Quick mode ${n}` : m;
}
