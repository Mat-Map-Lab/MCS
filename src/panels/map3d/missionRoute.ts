// A mission's route (its legs, loiter circles and jumps), and the vehicle's home it falls back to:
// what the 3D view's lines and the Expected path (2D and 3D) are worked out from.
import { useEffect, useState } from "react";
import { vehicleStore } from "../../core/telemetry";
import type { Home, MissionItem } from "../../core/types";
import type { Family } from "../../mission/catalog";
import { missionJumps } from "../../mission/jumps";
import { firstSeq } from "../../mission/planStore";
import { routeLegs } from "../../mission/profile";
import { missionRadii } from "../../mission/radii";
import { loiterPaths } from "../../mission/terrainLegs";

/** A mission's route. Home: the mission's, else the vehicle's. Null with nothing to fly. */
export function missionRoute(
  mission: { home: MissionItem | null; items: MissionItem[] } | null,
  vehicleHome: Home | null,
  family: Family,
  fallbacks: ReadonlyMap<string, number>,
  rally: MissionItem[] | null,
) {
  if (!mission) return null;
  const mh = mission.home && (mission.home.x !== 0 || mission.home.y !== 0) ? mission.home : null;
  const home: MissionItem | null =
    mh ??
    (vehicleHome
      ? { command: 16, frame: 0, param1: 0, param2: 0, param3: 0, param4: 0, x: vehicleHome.lat, y: vehicleHome.lon, z: vehicleHome.alt, autocontinue: true }
      : null);
  const param = (n: string) => fallbacks.get(n);
  const circles = missionRadii(mission.items, family, param);
  const loiters = loiterPaths(mission.items, family, circles);
  const jumps = missionJumps(home, mission.items, family, firstSeq());
  const legs = routeLegs(home, mission.items, jumps, loiters, { family, param, rally: rally ?? [] });
  return legs.length ? { legs, loiters, circles, items: mission.items, home, jumps, rally: rally ?? [] } : null;
}

/** The selected vehicle's home, the same object while unchanged (no render per telemetry). */
export function useVehicleHome(): Home | null {
  const [home, setHome] = useState<Home | null>(null);
  useEffect(() => {
    const read = () => {
      const h = vehicleStore.get()?.home ?? null;
      setHome((was) => (was === h || (was && h && was.lat === h.lat && was.lon === h.lon && was.alt === h.alt) ? was : h));
    };
    read();
    return vehicleStore.subscribe(read);
  }, []);
  return home;
}
