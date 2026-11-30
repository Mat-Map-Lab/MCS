// The mission currently on the vehicle (shown on the DATA map) and transfer progress.
import { listen } from "@tauri-apps/api/event";
import { api } from "../core/api";
import { createStore } from "../core/store";
import { linkStore, logMessage, snapshotStore, vehicleStore } from "../core/telemetry";
import type { Mission, TransferProgress } from "../core/types";
import { loadMission, planStore } from "./planStore";

export const vehicleMissionStore = createStore<{ sysid: number; mission: Mission } | null>(null);
export const transferStore = createStore<TransferProgress | null>(null);

export async function readFromVehicle(sysid: number): Promise<Mission> {
  try {
    const mission = await api.missionDownload(sysid);
    vehicleMissionStore.set({ sysid, mission });
    logMessage(`Mission read from vehicle: ${mission.items.length} items`);
    return mission;
  } finally {
    transferStore.set(null);
  }
}

export async function writeToVehicle(sysid: number, mission: Mission): Promise<void> {
  try {
    await api.missionUpload(sysid, mission);
    vehicleMissionStore.set({ sysid, mission });
    logMessage(`Mission written to vehicle: ${mission.items.length} items`);
  } finally {
    transferStore.set(null);
  }
}

const isZero = (m: { x: number; y: number } | null) => !m || (m.x === 0 && m.y === 0);

let started = false;
export async function startVehicleMission() {
  if (started) return;
  started = true;
  await listen<TransferProgress>("mission-progress", (e) => transferStore.set(e.payload));

  // Like Mission Planner: fetch each vehicle's mission shortly after it appears. Driven by the
  // live vehicle list (not a one-off event) so it also works after a UI reload.
  const fetched = new Set<number>();
  snapshotStore.subscribe(() => {
    for (const v of snapshotStore.get().vehicles) {
      if (fetched.has(v.sysid) || !v.connected) continue;
      fetched.add(v.sysid);
      setTimeout(() => {
        readFromVehicle(v.sysid)
          .then((m) => {
            // Show it in the PLAN editor too, unless the user is already working on a plan.
            const p = planStore.get();
            if (!p.dirty && p.items.length === 0) loadMission(m);
          })
          .catch((err) => {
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
      vehicleMissionStore.set(null);
      fetched.clear();
    }
  });
}
