// The plan's ground stations (crates/mcs-mission/src/missionfile.rs `GroundStations`): where the
// 3D Flight Map's Antenna LOS checks the line of sight to the path from. Home is one while it is
// on; each point placed (on the PLAN map, the 3D map or typed in PLAN > GCS) is another crew's, to
// hand the link over to. With them, the radio criterion, Earth curvature and the cruise speed
// obstructed stretches are timed at. Part of the plan: kept with it across a restart
// (mission/planAutosave.ts, a .mission file), never sent to the vehicle. Not on the undo history
// (as the map overlays). Here: what startup needs (the plan file holds it); editing them, Pick on
// map and the stations checked are mission/gcsEdit.ts, loaded with the pages that use them.
import { createStore } from "../core/store";
import type { GcsPoint, GroundStations, LosCriterion } from "../core/types";

export type { GcsPoint, GroundStations, LosCriterion };

/** As Rust's `GroundStations::default()` (the Antenna LOS plugin's: a 5 ft mast at home,
 *  geometric line of sight, curvature with k = 4/3): what a plan without ground stations has. */
export const DEFAULT_GCS: GroundStations = {
  home: true,
  homeHeight: 1.524,
  points: [],
  criterion: "geometric",
  customMhz: 2400,
  customPct: 60,
  curvature: true,
  kFactor: 4 / 3,
  cruise: null,
};

/** Home's color (its marker, and where the path is hovered). */
export const HOME_GCS_COLOR = "#2f7fd8";

/** Filled from the kept plan at startup (mission/planAutosave.ts). */
export const gcsStore = createStore<GroundStations>(DEFAULT_GCS);

export function setGcs(patch: Partial<GroundStations>) {
  gcsStore.set({ ...gcsStore.get(), ...patch });
}

/** Counts each time another plan's ground stations replace these (a file opened, the kept plan
 *  restored): a pick started for the plan before ends then (gcsEdit.ts), never landing in this one. */
export const gcsReplacedStore = createStore(0);

/** Another plan's ground stations in place of these (mission/planFile.ts). */
export function replaceGcs(g: GroundStations) {
  gcsStore.set(g);
  gcsReplacedStore.set(gcsReplacedStore.get() + 1);
}

/** Before plans held their ground stations, the 3D Flight Map kept one antenna (and an optional
 *  second) per PC in this setting. Read once into the plan (mission/planAutosave.ts, with
 *  gcsEdit.ts `gcsFromOldSetting`), then removed; profile.test.ts lists it as retired. */
export const OLD_ANTENNA_LOS = "antennaLos.v1";
