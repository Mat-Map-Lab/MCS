// Why a vehicle may be "waiting for terrain data": its terrain database (TERRAIN_REPORT) and
// what MCS sent it for its terrain requests (Rust: mcs-vehicle terrain.rs). Shown under the
// pre-arm failures when one is about terrain.
import type { TerrainArea, VehicleState } from "../../core/types";

const names = (areas: TerrainArea[]) => areas.map((a) => a.name).join(", ");

/** Sentences about the vehicle's terrain, most important first; empty when there is nothing to say. */
export function terrainNote(v: VehicleState): string[] {
  const out: string[] = [];
  const supply = v.terrainSupply;
  const areas = supply?.areas ?? [];
  const offline = areas.filter((a) => a.gap === "offline");
  const downloading = areas.filter((a) => a.gap === "downloading");
  const noData = areas.filter((a) => a.gap === "noData");
  if (offline.length)
    out.push(
      `MCS can't send terrain for ${names(offline)}: it isn't in the terrain folder, and MCS can't download it ` +
        "(MCS is offline, ArduPilot terrain is off in SYSTEM > Online services, or there is no internet).",
    );
  if (downloading.length) out.push(`Downloading terrain for ${names(downloading)}; MCS sends it to the vehicle when it arrives.`);
  if (noData.length) out.push(`The terrain data has no height in ${names(noData)}.`);
  const report = v.terrain;
  if (report) {
    const sent = supply?.requested ? `; MCS has sent ${supply.blocksSent}` : "";
    out.push(`The vehicle lacks ${report.pending} terrain blocks and holds ${report.loaded}${sent}.`);
    // ArduPilot's check also wants the terrain height under the vehicle and under home, so it
    // keeps "waiting for terrain data" with nothing pending until it has a position and a home.
    if (report.pending === 0) {
      if (!v.hasPosition || !v.home)
        out.push(
          `It has all the blocks it asked for. The autopilot also needs its own position and home ` +
            `(a GPS fix) before this check passes.`,
        );
      else if (report.terrainHeight === null)
        out.push("It has no terrain under its position yet: it will ask for it.");
    }
  }
  return out;
}
