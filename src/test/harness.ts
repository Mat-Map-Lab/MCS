// Test harness for code that talks to the Rust side: a fresh copy of the UI modules wired to a
// mocked backend (Tauri's mockIPC with mocked events), so a test can emit "telemetry" exactly as
// the Rust pump does and see every command the UI invokes.
import { mockIPC } from "@tauri-apps/api/mocks";
import { vi } from "vitest";
import type { LinkComponent, LogicEvent, LogicSnapshot, LogicState, Snapshot, VehicleState } from "../core/types";
import type { Action, ActionKind, Condition, LogicControl, LogicRule, Op } from "../logic/model";
import { referenceReadouts } from "./readoutReference";

/** A connected ArduPlane in Auto, battery 80 %; override what the test needs. `readouts` are
 *  computed from the result, as Rust does (unless the override gives them). */
export function vehicle(over: Partial<VehicleState> = {}): VehicleState {
  const v = {
    sysid: 1,
    compid: 1,
    firmware: "ArduPlane",
    mavType: 1,
    vehicleClass: "plane",
    firmwareVersion: null,
    board: null,
    armed: false,
    modeNum: 10,
    modeName: "Auto",
    systemStatus: 4,
    connected: true,
    msSinceHeartbeat: 100,
    roll: 0,
    pitch: 0,
    yaw: 0,
    lat: 41.87,
    lon: -87.61,
    hasPosition: true,
    altMsl: 200,
    altRel: 100,
    heading: 90,
    groundspeed: 20,
    airspeed: 21,
    airspeedSource: null,
    airspeedSensorFitted: false,
    syntheticAirspeed: null,
    tecsAirspeed: null,
    climb: 0,
    throttle: 50,
    wpDist: 300,
    navBearing: 90,
    targetBearing: 90,
    xtrackError: 0,
    altError: 0,
    aspdError: 0,
    currentWp: 1,
    home: null,
    gpsFix: 3,
    gpsSats: 12,
    gpsHdop: 0.8,
    batteryVoltage: 12.6,
    batteryCurrent: 1.5,
    batteryRemaining: 80,
    packetsReceived: 0,
    packetsLost: 0,
    linkQuality: 100,
    prearmOk: true,
    prearmEnabled: true,
    outputsActive: true,
    ekf: null,
    vibration: null,
    radio: null,
    wind: null,
    aoa: null,
    ssa: null,
    rcChannels: [],
    servoOutputs: [],
    fenceBreached: null,
    lastWpReached: null,
    landedState: null,
    terrain: null,
    terrainSupply: null,
    flight: null,
    batteries: [],
    magField: [],
    accelCal: null,
    magCal: [],
    sources: {},
    ...over,
  } as VehicleState;
  return over.readouts ? v : { ...v, readouts: referenceReadouts(v) };
}

let nextId = 0;
const id = () => `t${++nextId}`;

/** "battery left <op> values" etc.: a condition on any INPUTS id. */
export const cond = (input: string, op: Op, values: Condition["values"]): Condition => ({ id: id(), input, op, values });

export const act = (kind: ActionKind, params: Action["params"], when: Action["when"] = "start"): Action => ({ id: id(), kind, when, params });

/** A button / switch (no actions of its own unless given). */
export const control = (id: string, name: string, type: LogicControl["type"], over: Partial<LogicControl> = {}): LogicControl => ({
  id,
  name,
  type,
  actions: [],
  offActions: [],
  confirm: "double",
  holdMs: 3000,
  revertOnRefusal: false,
  allowArmed: true,
  color: null,
  ...over,
});

export function rule(over: Partial<LogicRule> & Pick<LogicRule, "conditions" | "actions">): LogicRule {
  return { id: id(), name: "test rule", enabled: true, confirm: false, match: "all", holdSec: 0, vehicle: { kind: "selected" }, vehicleKind: "any", ...over };
}

export interface Invoked {
  cmd: string;
  args: Record<string, unknown>;
}

/** The logic engine's state with nothing going on; override what the test needs. */
export function logicState(over: Partial<LogicState> = {}): LogicState {
  return { active: {}, switches: {}, pressed: [], live: {}, hud: [], asks: [], watching: {}, ...over };
}

/** Fresh UI modules (no state left from earlier tests) on a mocked backend. Call after
 *  `vi.useFakeTimers()` if the test controls time. `logic`: what the Rust logic engine has on
 *  start (`logic_state`). */
export async function startApp(
  opts: {
    connected?: boolean;
    /** The link is a telemetry log played back (`LinkStatus.playback`). */
    playback?: boolean;
    reply?: (cmd: string, args: Record<string, unknown>) => unknown;
    logic?: Partial<LogicSnapshot>;
  } = {},
) {
  vi.resetModules();
  const calls: Invoked[] = [];
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: a });
      const custom = opts.reply?.(cmd, a);
      if (custom !== undefined) return custom;
      if (cmd === "link_status")
        return { link: 1, connected: opts.connected ?? true, description: "mock", error: null, playback: opts.playback ?? false, reconnecting: false };
      if (cmd === "logic_state") return { rules: [], controls: [], state: logicState(), stored: true, ...opts.logic };
      return null;
    },
    { shouldMockEvents: true },
  );
  const { emit } = await import("@tauri-apps/api/event");
  const telemetry = await import("../core/telemetry");
  await telemetry.startTelemetry();
  const engine = await import("../logic/engine");
  await engine.startLogic();
  let version = 1;
  /** What the Rust telemetry pump sends (one vehicle; `playbackMs`: the log time shown, while one
   *  plays): each vehicle's autopilot in the component
   *  list, plus `others` (an ADS-B receiver, a radio…). */
  const sendTelemetry = async (v: VehicleState | VehicleState[], others: LinkComponent[] = [], playbackMs: number | null = null) => {
    const vehicles = Array.isArray(v) ? v : [v];
    const autopilots = vehicles.map((x) => ({ sysid: x.sysid, compid: x.compid, name: "AUTOPILOT", autopilot: true }));
    const components = [...autopilots, ...others].sort((a, b) => a.sysid - b.sysid || a.compid - b.compid);
    const snap: Snapshot = { version: version++, link: telemetry.linkStore.get().link, vehicles, components, playbackMs };
    await emit("telemetry", snap);
  };
  /** What the Rust logic engine sends (the "logic" event). */
  const sendLogic = (e: LogicEvent) => emit("logic", e);
  /** Commands the UI sent (anything but the event plumbing and status reads). */
  const commands = () => calls.filter((c) => !c.cmd.startsWith("plugin:") && !["link_status", "logic_state", "logic_select_vehicle"].includes(c.cmd));
  return { calls, commands, engine, telemetry, sendTelemetry, sendLogic, emit };
}

export type App = Awaited<ReturnType<typeof startApp>>;
