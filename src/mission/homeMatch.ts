// The plan's home against the vehicle's, beside the comparison of their lists (vehicleHolds.ts), which
// leaves home out: ArduPilot answers a read with the home it has now, not the one written
// (AP_Mission.cpp `read_cmd_from_storage`, command 0). It matters because relative altitudes are
// measured from it. Told by Read's toast (vehicleMission.ts) and the maps' legend (ListsLegend.tsx).
import { distanceM } from "../core/fields";
import { formatQ } from "../core/units";

interface Place {
  x: number;
  y: number;
  z: number;
}

/** Homes this close count as the same: GPS wanders by a few meters, more in height. */
const HOME_NEAR_M = 10;
const HOME_NEAR_ALT_M = 5;

/** All zeros: not set yet. */
export const noHome = (h: { x: number; y: number } | null): boolean => !h || (h.x === 0 && h.y === 0);

/** `off`: how far the vehicle's home is from the plan's, and how much higher or lower, in the
 *  units chosen. `noPlan`: the plan has none; it takes the vehicle's (startVehicleMission). */
export type HomeMatch = { is: "same" | "noVehicle" | "noPlan" } | { is: "off"; distance: string; height: string; higher: boolean };

export function matchHome(plan: Place | null, vehicle: Place | null): HomeMatch {
  if (noHome(vehicle)) return { is: "noVehicle" };
  if (noHome(plan)) return { is: "noPlan" };
  const [p, v] = [plan as Place, vehicle as Place];
  const away = distanceM(p.x, p.y, v.x, v.y);
  const up = v.z - p.z;
  if (away <= HOME_NEAR_M && Math.abs(up) <= HOME_NEAR_ALT_M) return { is: "same" };
  return { is: "off", distance: formatQ("dist", away, 0), height: formatQ("alt", Math.abs(up), 0), higher: up >= 0 };
}
