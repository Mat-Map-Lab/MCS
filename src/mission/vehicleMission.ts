// What is on the vehicle: its mission, geofence and rally points (shown on the DATA map), and
// transfer progress. Each list is read automatically when a vehicle connects.
import { onEvent } from "../core/events";
import { api } from "../core/api";
import { createStore } from "../core/store";
import { linkStore, logMessage, snapshotStore, vehicleStore } from "../core/telemetry";
import { tlogStore } from "../core/tlog";
import type { Mission, MissionKind, TransferProgress } from "../core/types";
import { docStore, kindNoun, loadMission, planStore } from "./planStore";

type VehicleList = { sysid: number; mission: Mission } | null;
const lists: Record<MissionKind, ReturnType<typeof createStore<VehicleList>>> = {
  mission: createStore<VehicleList>(null),
  fence: createStore<VehicleList>(null),
  rally: createStore<VehicleList>(null),
};
/** The list of each kind as last read from / written to the vehicle. */
export const vehicleListStore = (kind: MissionKind) => lists[kind];
export const vehicleMissionStore = lists.mission;
export const transferStore = createStore<TransferProgress | null>(null);

const count = (m: Mission, kind: MissionKind) => `${m.items.length} ${kind === "mission" ? "items" : "points"}`;
const capital = (s: string) => s[0].toUpperCase() + s.slice(1);

/** While a telemetry log plays, the "vehicle's" lists come from the log (mcs_vehicle::playback). */
const source = () => (linkStore.get().playback ? "from the telemetry log" : "read from vehicle");

export async function readFromVehicle(sysid: number, kind: MissionKind = "mission"): Promise<Mission> {
  try {
    const mission = await api.missionDownload(sysid, kind);
    lists[kind].set({ sysid, mission });
    logMessage(`${capital(kindNoun(kind))} ${source()}: ${count(mission, kind)}`);
    return mission;
  } finally {
    transferStore.set(null);
  }
}

export async function writeToVehicle(sysid: number, mission: Mission, kind: MissionKind = "mission"): Promise<void> {
  try {
    await api.missionUpload(sysid, kind, mission);
    lists[kind].set({ sysid, mission });
    logMessage(`${capital(kindNoun(kind))} written to vehicle: ${count(mission, kind)}`);
  } finally {
    transferStore.set(null);
  }
}

const isZero = (m: { x: number; y: number } | null) => !m || (m.x === 0 && m.y === 0);

/** Read a vehicle's mission, fence and rally points one after another (one transfer at a time),
 *  showing each in its PLAN document unless the user is already working on that one. */
async function readAll(sysid: number) {
  for (const kind of ["mission", "fence", "rally"] as MissionKind[]) {
    try {
      const m = await readFromVehicle(sysid, kind);
      const p = docStore(kind).get();
      if (!p.dirty && p.items.length === 0 && m.items.length > 0) loadMission(m, false, kind);
    } catch (err) {
      if (kind === "mission") throw err;
      // Old firmware may not support fences/rally points over the mission protocol: not an error.
      logMessage(`Could not read ${kindNoun(kind)} from vehicle ${sysid}: ${err}`, 6);
    }
  }
}

// One transfer at a time (Rust refuses a second one): each read waits for the one before.
let queue: Promise<unknown> = Promise.resolve();
function readAllQueued(sysid: number): Promise<void> {
  const next = queue.then(() => readAll(sysid));
  queue = next.catch(() => {});
  return next;
}

let started = false;
export async function startVehicleMission() {
  if (started) return;
  started = true;
  await onEvent("mission-progress", (payload) => transferStore.set(payload));

  // Like Mission Planner: fetch each vehicle's lists shortly after it appears. Driven by the
  // live vehicle list (not a one-off event) so it also works after a UI reload.
  const fetched = new Set<number>();
  snapshotStore.subscribe(() => {
    for (const v of snapshotStore.get().vehicles) {
      if (fetched.has(v.sysid) || !v.connected) continue;
      fetched.add(v.sysid);
      setTimeout(() => {
        readAllQueued(v.sysid).catch((err) => {
          fetched.delete(v.sysid); // try again next time it's seen
          logMessage(`Could not read mission from vehicle ${v.sysid}: ${err}`, 4);
        });
      }, 1500);
    }
  });

  // A vehicle sets home once it has GPS; fill it into the plan if the plan has none yet.
  vehicleStore.subscribe(() => {
    const v = vehicleStore.get();
    const p = planStore.get();
    if (v?.home && isZero(p.home) && (v.home.lat !== 0 || v.home.lon !== 0)) {
      const base = p.home ?? { command: 16, frame: 0, param1: 0, param2: 0, param3: 0, param4: 0, autocontinue: true, x: 0, y: 0, z: 0 };
      planStore.set({ ...p, home: { ...base, x: v.home.lat, y: v.home.lon, z: v.home.alt } });
    }
  });

  linkStore.subscribe(() => {
    if (!linkStore.get().connected) {
      for (const s of Object.values(lists)) s.set(null);
      fetched.clear();
    }
  });

  // A telemetry log playing: the lists that apply changed (the log passed a mission transfer, or
  // jumped elsewhere). Read them again (from the log: quick, nothing sent).
  let generation = tlogStore.get().playback?.generation ?? null;
  tlogStore.subscribe(() => {
    const g = tlogStore.get().playback?.generation ?? null;
    if (g === generation) return;
    generation = g;
    if (g === null || !linkStore.get().playback) return;
    for (const sysid of fetched) {
      readAllQueued(sysid).catch((err) => logMessage(`Could not read the mission of vehicle ${sysid} from the log: ${err}`, 4));
    }
  });
}
