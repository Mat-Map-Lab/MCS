// What is on the vehicle: its mission, geofence and rally points (shown on the DATA map), and
// transfer progress. Each list is read automatically when a vehicle connects.
import { plural, t } from "@lingui/core/macro";
import { onEvent } from "../core/events";
import { api } from "../core/api";
import { createStore } from "../core/store";
import { linkStore, logMessage, selectedSysidStore, snapshotStore, vehicleStore } from "../core/telemetry";
import { tlogStore } from "../core/tlog";
import type { Firmware, Mission, MissionKind, TransferProgress } from "../core/types";
import { type ToastSeverity, toast } from "../shell/toast";
import { adoptVehicleHome, docStore, loadMission, markSaved, planStore, toMission } from "./planStore";
import { type HomeMatch, matchHome, noHome } from "./homeMatch";
import { vehicleHolds } from "./vehicleHolds";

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

const count = (m: Mission, kind: MissionKind) =>
  kind === "mission" ? plural(m.items.length, { one: "# item", other: "# items" }) : plural(m.items.length, { one: "# point", other: "# points" });

/** While a telemetry log plays, the "vehicle's" lists come from the log (mcs_vehicle::playback). */
function readMessage(kind: MissionKind, m: Mission): string {
  const what = count(m, kind);
  if (linkStore.get().playback)
    return kind === "mission"
      ? t`Mission from the telemetry log: ${what}`
      : kind === "fence"
        ? t`Fence from the telemetry log: ${what}`
        : t`Rally points from the telemetry log: ${what}`;
  return kind === "mission"
    ? t`Mission read from vehicle: ${what}`
    : kind === "fence"
      ? t`Fence read from vehicle: ${what}`
      : t`Rally points read from vehicle: ${what}`;
}

function writtenMessage(kind: MissionKind, m: Mission): string {
  const what = count(m, kind);
  return kind === "mission"
    ? t`Mission written to vehicle: ${what}`
    : kind === "fence"
      ? t`Fence written to vehicle: ${what}`
      : t`Rally points written to vehicle: ${what}`;
}

export async function readFromVehicle(sysid: number, kind: MissionKind = "mission"): Promise<Mission> {
  try {
    const mission = await api.missionDownload(sysid, kind);
    lists[kind].set({ sysid, mission });
    logMessage(readMessage(kind, mission));
    return mission;
  } finally {
    transferStore.set(null);
  }
}

/** A vehicle's firmware, for `vehicleHolds`. */
export const firmwareOf = (sysid: number | null): Firmware => snapshotStore.get().vehicles.find((v) => v.sysid === sysid)?.firmware ?? "Unknown";

/** The home a vehicle reports now (it sets it again as it arms), else null. */
const reportedHome = (sysid: number | null) => {
  const h = snapshotStore.get().vehicles.find((v) => v.sysid === sysid)?.home;
  return h ? { x: h.lat, y: h.lon, z: h.alt } : null;
};

/** How the selected vehicle's home compares with the plan's, live: the home it reports, else the one
 *  last read. */
export function homeMatchNow(): HomeMatch {
  const sysid = selectedSysidStore.get();
  const read = vehicleMissionStore.get();
  return matchHome(planStore.get().home, reportedHome(sysid) ?? (read?.sysid === sysid ? read.mission.home : null));
}

/** What a Read says of a mission identical to the plan's, with how its home compares. */
function identicalMission(sysid: number, mission: Mission): { text: string; severity: ToastSeverity } {
  // PX4's mission has no home item: the home it reports.
  const home = matchHome(planStore.get().home, noHome(mission.home) ? reportedHome(sysid) : mission.home);
  switch (home.is) {
    case "same":
      return { text: t`The mission on the vehicle is identical: no changes. Home matches.`, severity: "info" };
    case "noVehicle":
      return { text: t`The mission on the vehicle is identical. The vehicle has no home yet.`, severity: "warn" };
    case "noPlan":
      return { text: t`The mission on the vehicle is identical: no changes`, severity: "info" };
    case "off": {
      const { distance, height } = home;
      const text = home.higher
        ? t`The mission on the vehicle is identical, but the vehicle's home is ${distance} from the plan's and ${height} higher.`
        : t`The mission on the vehicle is identical, but the vehicle's home is ${distance} from the plan's and ${height} lower.`;
      return { text, severity: "warn" };
    }
  }
}

/** A mission just read, with the plan's home when the vehicle has none yet (ArduPilot without a
 *  position answers 0, 0): a home the user set isn't lost for one that says nothing. A home the
 *  vehicle reports (PX4's mission has none) is filled in by startVehicleMission. */
function withPlanHome(sysid: number, mission: Mission): Mission {
  const home = planStore.get().home;
  return noHome(home) || !noHome(mission.home) || !noHome(reportedHome(sysid)) ? mission : { ...mission, home };
}

/** Put a list just read from a vehicle in the plan. When it is what the plan already holds, the plan
 *  stays as it is (the vehicle has a survey's waypoints, not the survey) and a toast says so. */
export function showInPlan(sysid: number, mission: Mission, kind: MissionKind = "mission", doc?: Document) {
  if (!vehicleHolds(toMission(kind).items, mission.items, firmwareOf(sysid))) {
    const shown = kind === "mission" ? withPlanHome(sysid, mission) : mission;
    loadMission(shown, false, kind);
    if (shown !== mission) toast(t`The vehicle has no home yet: the plan keeps its own.`, { severity: "warn", doc });
    return;
  }
  markSaved(kind);
  if (kind === "mission") {
    const { text, severity } = identicalMission(sysid, mission);
    toast(text, { severity, doc });
    return;
  }
  const text = kind === "fence" ? t`The fence on the vehicle is identical: no changes` : t`The rally points on the vehicle are identical: no changes`;
  toast(text, { severity: "info", doc });
}

export async function writeToVehicle(sysid: number, mission: Mission, kind: MissionKind = "mission", fast = false): Promise<void> {
  try {
    await api.missionUpload(sysid, kind, mission, fast);
    lists[kind].set({ sysid, mission });
    logMessage(writtenMessage(kind, mission));
  } finally {
    transferStore.set(null);
  }
}

/** Read a vehicle's mission, fence and rally points one after another (one transfer at a time),
 *  showing each in its PLAN document unless the user is already working on that one. */
async function readAll(sysid: number) {
  for (const kind of ["mission", "fence", "rally"] as MissionKind[]) {
    try {
      const m = await readFromVehicle(sysid, kind);
      const p = docStore(kind).get();
      if (!p.dirty && p.items.length === 0 && m.items.length > 0) loadMission(kind === "mission" ? withPlanHome(sysid, m) : m, false, kind);
    } catch (err) {
      if (kind === "mission") throw err;
      // Old firmware may not support fences/rally points over the mission protocol: not an error.
      const error = String(err);
      logMessage(
        kind === "fence" ? t`Could not read fence from vehicle ${sysid}: ${error}` : t`Could not read rally points from vehicle ${sysid}: ${error}`,
        6,
      );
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
          const sysid = v.sysid;
          const error = String(err);
          logMessage(t`Could not read mission from vehicle ${sysid}: ${error}`, 4);
        });
      }, 1500);
    }
  });

  // A vehicle sets home once it has GPS; fill it into the plan if the plan has none yet.
  vehicleStore.subscribe(() => {
    const v = vehicleStore.get();
    const p = planStore.get();
    if (v?.home && noHome(p.home) && (v.home.lat !== 0 || v.home.lon !== 0)) {
      adoptVehicleHome(v.home.lat, v.home.lon, v.home.alt);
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
      readAllQueued(sysid).catch((err) => {
        const error = String(err);
        logMessage(t`Could not read the mission of vehicle ${sysid} from the log: ${error}`, 4);
      });
    }
  });
}
