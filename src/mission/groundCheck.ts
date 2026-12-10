// The mission against the ground: each leg flown straight and each loiter circle, how close it
// comes to the ground (SRTM), as the mission table marks it (on the waypoint's Alt, a DO_JUMP's on
// its Jump to) and the PLAN map shows it (a mark at the lowest point). One hook for both, so they
// always say the same; the ground is looked up once (terrainLegs.ts: one cache).
import { useMemo } from "react";
import { WEB } from "../core/platform";
import { useStore } from "../core/store";
import type { MissionItem } from "../core/types";
import { type Units, convert, unit, useUnits } from "../core/units";
import { COPTER, type Family, PLANE, catalogStore, getField } from "./catalog";
import { useFallbackValues } from "./fallbacks";
import { missionJumps } from "./jumps";
import { missionRadii } from "./radii";
import {
  ALT_SLOPE_MIN_DEFAULT, type CircleClearance, type Clearance, type LoiterState, type TerrainLegState, loiterPaths, useClearance, useLoiterClearances,
  useTerrainLegs,
} from "./terrainLegs";
import { terrainOffStore } from "./terrainOff";

export type Level = "warn" | "danger";

/** A mark on a waypoint: yellow (caution) or red (into the ground), with why; `lat` / `lon`: the
 *  lowest point, where there is one (not for "no terrain data"). */
export interface GroundMark {
  level: Level;
  text: string;
  /** What it is about: the leg to the item (a DO_JUMP's: the jump), or its loiter circle. */
  kind: "leg" | "loiter";
  lat?: number;
  lon?: number;
}

const COMPASS = ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"];

export interface MarkOptions {
  /** The caution distance (m; useClearance). */
  caution: number;
  /** The connected plane flies Terrain altitudes above home (TERRAIN_ENABLE 0: terrainOff.ts). */
  terrainOffPlane: boolean;
  units: Units;
}

/** Every item's ground marks (by index), from the legs (useTerrainLegs) and loiter circles
 *  (useLoiterClearances). Pure. */
export function groundMarksOf(
  items: readonly MissionItem[],
  family: Family,
  legs: ReadonlyMap<number, TerrainLegState>,
  loiters: ReadonlyMap<number, LoiterState>,
  { caution, terrainOffPlane, units }: MarkOptions,
): Map<number, GroundMark[]> {
  const fmt = (q: "dist" | "alt", m: number) => `${convert(q, m, units).toFixed(0)} ${unit(q, units).label}`;
  // SRTM is a radar surface model: it partly includes buildings and tree canopy, so a city or a
  // forest reads higher than the bare ground (marked too: flying below the rooftops is the
  // danger); towers and wires aren't in it. The web planner's Mapzen Terrain Tiles (web/terrain.ts)
  // mix SRTM with bare-ground models (USGS 3DEP in the US), which leave buildings and trees out.
  const surface = WEB
    ? "the terrain (Mapzen Terrain Tiles: bare ground in some regions, such as the US, so buildings and trees may not be in it)"
    : "the SRTM surface (ground, buildings or trees)";
  /** Below the ground: red; within the caution distance of it (SYSTEM > Settings): yellow. */
  const clearanceMark = (kind: GroundMark["kind"], c: Clearance | null, flown: string, leg: string, at?: string): GroundMark | null => {
    if (!c || c.m >= caution) return null;
    const where = `${at ?? `${fmt("dist", c.at)} along it`} (towers and wires aren't checked)`;
    const pos = { kind, lat: c.lat, lon: c.lon };
    return c.m < 0
      ? { level: "danger", text: `${flown}, ${leg} passes ${fmt("alt", -c.m)} below ${surface} ${where}. Raise the waypoints.`, ...pos }
      : { level: "warn", text: `${flown}, ${leg} comes within ${fmt("alt", c.m)} of ${surface} ${where}.`, ...pos };
  };
  /** The leg *to* a waypoint (a DO_JUMP's: the jump, `leg` naming it): how close a straight leg
   *  (or, with the plane's TERRAIN_ENABLE 0, a Terrain leg flown above home) comes to the ground,
   *  or that MCS has no terrain data to check it. */
  const legMarks = (ter: TerrainLegState | undefined, leg: string): GroundMark[] => {
    if (!ter) return [];
    // A known clearance is marked whatever the status: a row with a second departure (after a
    // DO_JUMP) can know one and still be loading or missing the other.
    // A row flown to more than one way (after a DO_JUMP): a mark for each leg, where it is.
    const passes = ter.passes ?? [{ clearance: ter.clearance, aboveHome: ter.aboveHome?.clearance ?? null }];
    const out: GroundMark[] = [];
    for (const p of passes) {
      const m = ter.terrain && terrainOffPlane
        ? clearanceMark("leg", p.aboveHome, "Flown above home", leg)
        : ter.checked ? clearanceMark("leg", p.clearance, "Flown straight", leg) : null;
      if (m) out.push(m);
    }
    // The worst first (the table's Alt cell reads them in order).
    out.sort((x, y) => (x.level === y.level ? 0 : x.level === "danger" ? -1 : 1));
    if (ter.status === "missing" && (ter.terrain || ter.checked)) {
      out.push({ level: "warn", kind: "leg", text: `MCS has no terrain data along ${leg} (offline, or none for this area), so it can't check it against the ground.` });
    }
    return out;
  };
  /** A loiter's circle: how close it comes to the ground at the loiter's altitude (LOITER_TO_ALT:
   *  the lower of the altitude it arrives at and its own). */
  const loiterMarks = (l: LoiterState | undefined): GroundMark[] => {
    if (!l) return [];
    // As legMarks: what is known is marked, whatever the status.
    const side = (c: CircleClearance | null) => (c ? `on its ${COMPASS[Math.round(c.bearing / 45) % 8]} side` : undefined);
    const m = terrainOffPlane && l.terrain
      ? clearanceMark("loiter", l.aboveHome, "Flown above home", "the loiter circle", side(l.aboveHome))
      : l.checked ? clearanceMark("loiter", l.clearance, "Loitering", "the circle", side(l.clearance)) : null;
    const out = m ? [m] : [];
    if (l.status === "missing") {
      out.push({ level: "warn", kind: "loiter", text: "MCS has no terrain data around this loiter circle, or where it is arrived from (offline, or none for this area), so it can't check all of it against the ground." });
    }
    return out;
  };
  const out = new Map<number, GroundMark[]>();
  items.forEach((it, i) => {
    const jump = getField(it as MissionItem, "jumpTo", family) !== undefined;
    const marks = [
      ...legMarks(legs.get(i), jump ? "the jump from the waypoint before it to its target" : "the leg to this waypoint"),
      ...loiterMarks(loiters.get(i)),
    ];
    if (marks.length) out.set(i, marks);
  });
  return out;
}

/** The worst of some marks: red if any is, else yellow if any; null for none. */
export const marksLevel = (marks: readonly { level: Level }[]): Level | null =>
  marks.some((m) => m.level === "danger") ? "danger" : marks.length ? "warn" : null;

export interface GroundCheck {
  /** Each leg's slope over the ground and clearance (the table's Angle cells read it too). */
  legs: Map<number, TerrainLegState>;
  /** Each item's marks, by index (none: not in the map). */
  marks: Map<number, GroundMark[]>;
}

/** The mission against the ground, as the table and the PLAN map show it. `enabled` false (not the
 *  mission list): nothing. Clearance is checked for aircraft only; `seq0`: the first sequence
 *  number DO_JUMPs count from (planStore.firstSeq). */
export function useGroundCheck(home: MissionItem | null, items: MissionItem[], family: Family, seq0: number, enabled: boolean): GroundCheck {
  const fallbacks = useFallbackValues(family);
  const units = useUnits();
  const caution = useClearance();
  const terrainOff = useStore(terrainOffStore);
  const aircraft = family === PLANE || family === COPTER;
  // A plane's small descents at the lower altitude, as ALT_SLOPE_MIN makes it fly them.
  const slopeMin = family === PLANE ? fallbacks.get("ALT_SLOPE_MIN") ?? ALT_SLOPE_MIN_DEFAULT : null;
  /** Loiter circles (radius as flown: the parameter where the firmware uses it), for their own
   *  check and the legs that leave them on the exit tangent. */
  // Which column is a radius comes from the catalog, which may arrive after the mission.
  const catalog = useStore(catalogStore);
  const circles = useMemo(
    () => (enabled ? missionRadii(items, family, (n) => fallbacks.get(n)) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [items, family, fallbacks, enabled, catalog],
  );
  // DO_JUMPs as legs of their own, on the DO_JUMP's row; a LOITER_TO_ALT one jumps to can also be
  // arrived at from where the jump leaves.
  const legs = useTerrainLegs(home, items, enabled, aircraft, slopeMin, { family, firstSeq: seq0 }, circles);
  const jumps = useMemo(
    () => (enabled ? missionJumps(home, items, family, seq0) : []),
    // `catalog`: which column is a jump's target (getField).
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [home, items, family, seq0, enabled, catalog],
  );
  // Where each loiter is left (its exit tangent), for the arrivals at a LOITER_TO_ALT after it.
  const paths = useMemo(() => loiterPaths(items, family, circles), [items, family, circles]);
  const loiters = useLoiterClearances(home, items, circles, enabled && aircraft, jumps, paths);
  const terrainOffPlane = !!terrainOff?.plane;
  const marks = useMemo(
    () => groundMarksOf(items, family, legs, loiters, { caution, terrainOffPlane, units }),
    [items, family, legs, loiters, caution, terrainOffPlane, units],
  );
  return { legs, marks };
}
