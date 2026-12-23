// The web demo's stand-in for the Rust process, in front of the web planner's
// (src/web/backend.ts): commands about the vehicle go to the pretend plane (vehicle.ts) and are
// answered as the desktop app answers them, with the events its hub would send (telemetry,
// status text, acks, transfer progress, ADS-B). Every other command falls through to the web
// planner's backend: mission files, KML, terrain, maps, and the "needs the desktop app" refusal.
import { t } from "@lingui/core/macro";
import type { Commands } from "../core/generated/commands";
import type { Events } from "../core/generated/events";
import type { LinkStatus, Mission, MissionKind } from "../core/types";
import { emit } from "../web/tauri/event";
import { wasmCall } from "../web/wasm";
import { terrainAt } from "../web/terrain";
import { META, MODES, MODE, paramList, paramValue, resetParams, setParam } from "./data";
import { DemoGraphs, DemoSensors } from "./graphs";
import { DemoPlane, DemoTraffic, SYSID, statusText } from "./vehicle";
import missionFile from "../../samples/Meigs Field Mission.waypoints?raw";
import fenceFile from "../../samples/Meigs geofence.waypoints?raw";

type Cmd = keyof Commands;
type Handlers = { [K in Cmd]?: (args: Commands[K]["args"]) => Promise<Commands[K]["result"]> | Commands[K]["result"] };

const send = <K extends keyof Events>(name: K, payload: Events[K]) => void emit(name, payload);
const say = (text: string, severity = 6) => send("status-text", statusText(text, severity));
const ack = (command: string, accepted: boolean, result = accepted ? "ACCEPTED" : "DENIED") => send("command-ack", { sysid: SYSID, command, result, accepted });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const plane = new DemoPlane(say);
const traffic = new DemoTraffic();
const sensors = new DemoSensors();
const graphs = new DemoGraphs();

// ---- the link ----------------------------------------------------------------------------------

const DESCRIPTION = "Demo vehicle (simulated, in this browser)";
let link: LinkStatus = { link: 1, connected: true, description: DESCRIPTION, error: null, playback: false, reconnecting: false };
let version = 0;

function setConnected(connected: boolean) {
  link = { ...link, link: link.link + (connected ? 1 : 0), connected };
  send("link-status", link);
  if (connected) {
    graphs.clear();
    send("vehicle-found", SYSID);
    say("ArduPlane V4.6.2 (demo)");
  } else {
    send("telemetry", { version: ++version, link: link.link, vehicles: [], components: [], playbackMs: null });
  }
}

// The simulator, as SIMULATE shows it: "running" from the start (the plane is already flying),
// stopped and started again there (Start puts the plane on the ground at the start position).
let running = true;
let speedup = 1;

// The simulation runs while the simulator runs (the plane keeps flying while disconnected; what
// is sent stops). Real time × speed-up, in steps of at most 0.1 s, so a throttled background tab
// catches up.
let last = performance.now();
let lastTraffic = 0;
setInterval(() => {
  const now = performance.now();
  let dt = Math.min((now - last) / 1000, 60) * speedup;
  last = now;
  if (!running) return;
  const simulated = dt;
  while (dt > 0) {
    const s = Math.min(dt, 0.1);
    plane.step(s);
    traffic.step(s);
    dt -= s;
  }
  const snapshot = plane.snapshot();
  const sensed = sensors.values(plane, snapshot, simulated);
  if (!link.connected) return;
  graphs.record(now, { ...snapshot.readouts, ...sensed });
  send("telemetry", {
    version: ++version,
    link: link.link,
    vehicles: [snapshot],
    components: [{ sysid: SYSID, compid: 1, name: "FIXED_WING", autopilot: true }],
    playbackMs: null,
  });
  if (now - lastTraffic >= 500) {
    lastTraffic = now;
    send("adsb", traffic.list());
  }
}, 100);

// The plane starts in the air, flying the Meigs Field mission (samples/) inside its geofence.
void Promise.all([wasmCall<Mission>("wpfile_parse", missionFile), wasmCall<Mission>("wpfile_parse", fenceFile)])
  .then(([mission, fence]) => {
    plane.startFlying(mission);
    plane.setMission("fence", fence);
  })
  .catch((e) => console.error("demo: the sample mission did not load", e));

// ---- commands ----------------------------------------------------------------------------------

function vehicle(sysid: number) {
  if (!link.connected) throw "not connected";
  if (sysid !== SYSID) throw `no vehicle with system id ${sysid}`;
  return plane;
}

/** An altitude in `frame` (0 above sea level, 3 above home, 10 above terrain: taken as above
 *  home, the demo has no terrain database) as MSL. */
const msl = (alt: number, frame: number) => (frame === 0 ? alt : plane.home.alt + alt);

/** Mission transfers take a moment and report progress, as over a radio. */
async function transfer(op: "download" | "upload", kind: MissionKind, total: number) {
  for (let done = 0; done <= total; done++) {
    send("mission-progress", { op, kind, done, total });
    await sleep(25);
  }
}

const ACK_NAMES: Record<number, string> = {
  20: "NAV_RETURN_TO_LAUNCH",
  176: "DO_SET_MODE",
  178: "DO_CHANGE_SPEED",
  246: "PREFLIGHT_REBOOT_SHUTDOWN",
  300: "MISSION_START",
  400: "COMPONENT_ARM_DISARM",
};

function setMode(sysid: number, mode: number) {
  const p = vehicle(sysid);
  if (!MODES.some((m) => m.number === mode)) {
    ack("DO_SET_MODE", false);
    throw `mode ${mode} is not a mode of this vehicle`;
  }
  p.setMode(mode);
  ack("DO_SET_MODE", true);
}

function reboot(sysid: number) {
  const refused = vehicle(sysid).armed;
  ack("PREFLIGHT_REBOOT_SHUTDOWN", !refused);
  if (refused) throw "Reboot refused: the vehicle is armed";
  say("Demo vehicle: reboot is pretend, nothing restarts");
}

function arm(sysid: number, on: boolean, force: boolean) {
  const refused = vehicle(sysid).arm(on, force);
  ack("COMPONENT_ARM_DISARM", !refused, refused ? "DENIED" : "ACCEPTED");
  if (refused) throw refused;
}

const handlers: Handlers = {
  // The link: always the demo vehicle, whatever is picked.
  list_ports: () => [],
  link_status: () => link,
  connect: () => setConnected(true),
  disconnect: () => setConnected(false),
  startup_screen: () => null,
  // DATA > Data Graph and Gyro / Accel.
  graph_samples: ({ request }) => graphs.read(performance.now(), request),
  // HUD user items: the demo plane has the main readouts only.
  watch_sources: () => undefined,
  named_values: () => [],
  system_log: () => [],
  // This GCS ID (SYSTEM > Settings, VEHICLE > Failsafes): kept as a setting; the pretend plane
  // answers whichever id is set.
  set_gcs_sysid: () => undefined,

  // Flying.
  arm: ({ sysid, arm: on, force }) => arm(sysid, on, force),
  set_mode: ({ sysid, mode }) => setMode(sysid, mode),
  rtl: ({ sysid }) => setMode(sysid, MODE.RTL),
  get_modes: ({ sysid }) => (vehicle(sysid), MODES),
  modes_for: ({ firmware }) => (firmware === "ArduPlane" ? MODES : []),
  set_mission_current: ({ sysid, seq }) => {
    vehicle(sysid).setCurrent(seq);
    ack("DO_SET_MISSION_CURRENT", true);
  },
  run_prearm_checks: ({ sysid }) => {
    vehicle(sysid);
    ack("RUN_PREARM_CHECKS", true);
  },
  fly_to: async ({ sysid, lat, lon, alt, frame }) => {
    const p = vehicle(sysid);
    if (![0, 3, 10].includes(frame)) throw `altitude frame ${frame} is not supported`;
    await sleep(150);
    p.flyTo(lat, lon, msl(alt, frame));
    return MODE.GUIDED;
  },
  change_altitude: ({ sysid, alt, frame }) => {
    vehicle(sysid).changeAltitude(msl(alt, frame));
    ack("DO_CHANGE_ALTITUDE", true);
  },
  send_command: ({ sysid, command, params }) => {
    const p = vehicle(sysid);
    const name = ACK_NAMES[command] ?? `COMMAND_${command}`;
    switch (command) {
      case 400:
        return arm(sysid, params[0] === 1, params[1] === 21196 || (params[0] === 1 && params[1] === 2989));
      case 176:
        return setMode(sysid, params[1]);
      case 20:
        return setMode(sysid, MODE.RTL);
      case 300:
        p.setCurrent(params[0] >= 1 ? params[0] : 1);
        p.setMode(MODE.AUTO);
        break;
      case 178:
        if (params[1] > 0) setParam("AIRSPEED_CRUISE", params[1]);
        break;
      case 17:
        return setMode(sysid, MODE.LOITER);
      case 246:
        return reboot(sysid);
    }
    ack(name, true);
  },

  // The Actions tab's Reboot Vehicle (the VEHICLE pages' calibrations and motor test are marked
  // "Not available in the web demo": the pretend plane has no sensors to calibrate, no motors to spin).
  setup_command: ({ sysid, command }) => {
    if (command.kind === "motorTest" || command.kind === "motorPwm" || command.kind === "motorTestStop")
      throw t`Motor test is not available in the web demo: it needs the MCS desktop app`;
    if (command.kind !== "reboot") throw t`Calibration is not available in the web demo: it needs the MCS desktop app`;
    reboot(sysid);
    return "accepted";
  },

  // Mission, fence and rally points on the vehicle.
  mission_download: async ({ sysid, kind }) => {
    const p = vehicle(sysid);
    const m = p.lists[kind];
    await transfer("download", kind, m.items.length);
    return { home: kind === "mission" ? { ...(m.home ?? homeItem()), x: plane.home.lat, y: plane.home.lon, z: plane.home.alt } : m.home, items: m.items };
  },
  mission_upload: async ({ sysid, kind, mission }) => {
    const p = vehicle(sysid);
    await transfer("upload", kind, mission.items.length);
    p.setMission(kind, mission);
    say(`${kind === "mission" ? "Flight plan" : kind === "fence" ? "Fence" : "Rally points"} received`);
  },

  // Parameters.
  params_download: async ({ sysid, compid }) => {
    vehicle(sysid);
    if (compid != null && compid !== 1) throw `component ${compid} has no parameters`;
    const params = paramList();
    for (let done = 0; done <= params.length; done += 7) {
      send("param-progress", { done, total: params.length });
      await sleep(30);
    }
    return { params, hasDefaults: true, via: "ftp" };
  },
  param_read: ({ sysid, name }) => {
    vehicle(sysid);
    const v = paramValue(name);
    if (v === undefined) throw `${name}: no such parameter`;
    return v;
  },
  param_set: ({ sysid, name, value }) => (vehicle(sysid), setParam(name, value)),
  params_commit: ({ sysid }) => void vehicle(sysid),
  param_meta: ({ firmware }) => {
    if (firmware !== "ArduPlane") throw `no ${firmware} parameter dictionary in the demo`;
    return META;
  },
  param_docs_catalog: () => [],

  // SIMULATE: the plane is the simulator, on the same screen as SITL. Start puts it at the
  // start position (on the ground, disarmed, a full battery) and connects; Stop ends it, as
  // stopping SITL does. What only SITL has (release, re-download, own program, arguments) is
  // ignored.
  sitl_frames: () => [{ frame: "plane", vehicle: "plane", label: "Plane", default: true }],
  sitl_status: () => ({ running }),
  sitl_start: async ({ options: o }) => {
    if (o.vehicle !== "plane") throw t`the web demo simulates a plane only: pick Plane, or use the desktop app for the others`;
    const sitl = (ev: Events["sitl-event"]) => send("sitl-event", ev);
    sitl({ kind: "status", message: "Preparing the demo plane", progress: null });
    const ground =
      o.homeAlt ??
      (await terrainAt(o.homeLat, o.homeLon, true)
        .then((h) => h.elevation)
        .catch(() => null)) ??
      0;
    await sleep(300);
    if (o.wipe) resetParams();
    plane.restart({ lat: o.homeLat, lon: o.homeLon, alt: ground }, o.heading, o.wipe);
    speedup = Math.max(1, o.speedup);
    running = true;
    sitl({
      kind: "started",
      pid: 1000 + Math.floor(Math.random() * 30000),
      command: `demo plane at ${o.homeLat.toFixed(6)}, ${o.homeLon.toFixed(6)}, ${ground.toFixed(0)} m, heading ${o.heading}°, ${speedup}× speed${o.wipe ? ", parameters reset" : ""}`,
    });
    if (!link.connected) setConnected(true);
    else say("ArduPlane V4.6.2 (demo)");
  },
  sitl_stop: () => {
    if (!running) return;
    running = false;
    send("sitl-event", { kind: "exited", message: "stopped" });
    if (link.connected) setConnected(false);
  },
};

function homeItem() {
  return { command: 16, frame: 0, param1: 0, param2: 0, param3: 0, param4: 0, x: 0, y: 0, z: 0, autocontinue: true };
}

/** Answer a command as the Rust side would, or pass it on (`next`: the web planner's backend). */
export function demoCall(cmd: string, args: Record<string, unknown>, next: (cmd: string, args: Record<string, unknown>) => Promise<unknown>): Promise<unknown> {
  const h = handlers[cmd as Cmd] as ((a: unknown) => unknown) | undefined;
  if (!h) return next(cmd, args);
  try {
    return Promise.resolve(h(args));
  } catch (e) {
    return Promise.reject(e);
  }
}
