// The mission against the ground: each leg flown straight and each loiter circle, how close it
// comes to the ground (SRTM), as the mission table marks it (on the waypoint's Alt, a DO_JUMP's on
// its Jump to) and the PLAN map shows it (a mark at the lowest point). One hook for both, so they
// always say the same; the ground is looked up once (terrainLegs.ts: one cache).
import { t } from "@lingui/core/macro";
import { useMemo } from "react";
import { WEB } from "../core/platform";
import { useStore } from "../core/store";
import { datasetsFor, terrainStore } from "../core/terrainSource";
import type { MissionItem, TerrainDataset } from "../core/types";
import { type Units, convert, unit, useUnits } from "../core/units";
import { COPTER, type Family, PLANE, catalogStore, getField } from "./catalog";
import { ASSUMED_PARAMS, useFallbackValues } from "./fallbacks";
import { missionJumps } from "./jumps";
import { missionRadii } from "./radii";
import {
  ALT_SLOPE_MIN_DEFAULT,
  type Clearance,
  type Impact,
  type LoiterState,
  type TerrainLegState,
  loiterPaths,
  useClearance,
  useLoiterClearances,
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
  /** How high the flown path is above the ground there (m; 0 at a point of impact): the 3D Flight
   *  Map puts the mark on the path (map3d/groundMarks3d.ts). */
  above?: number;
  /** A leg mark: where its leg starts, so it goes on that leg only (a row's legs after a DO_JUMP
   *  end at the same waypoint; graphs.routeMarks). */
  start?: { lat: number; lon: number };
  /** A spline leg's: which curve (terrainLegs.curveId; a spline flown again from the same start
   *  can curve another way). */
  curveId?: string;
}

/** NAV_RETURN_TO_LAUNCH. */
const RTL = 20;

/** Where on a loiter circle a point is, by compass octant (0 north, clockwise). */
const compassSide = (octant: number): string => {
  switch (octant) {
    case 0:
      return t`on its north side`;
    case 1:
      return t`on its northeast side`;
    case 2:
      return t`on its east side`;
    case 3:
      return t`on its southeast side`;
    case 4:
      return t`on its south side`;
    case 5:
      return t`on its southwest side`;
    case 6:
      return t`on its west side`;
    default:
      return t`on its northwest side`;
  }
};

export interface MarkOptions {
  /** The caution distance (m; useClearance). */
  caution: number;
  /** The connected plane flies Terrain altitudes above home (TERRAIN_ENABLE 0: terrainOff.ts). */
  terrainOffPlane: boolean;
  units: Units;
  /** The vehicle's rally points haven't been read yet (DATA, just after connecting): a
   *  RETURN_TO_LAUNCH checked to home may go to one instead, and its marks say so. */
  rallyUnread?: boolean;
  /** The terrain mission checks read, in order (datasetsFor "mission"; default SRTM). */
  terrain?: readonly TerrainDataset[];
}

/** What a check measures against, per dataset. SRTM is a radar surface model: it partly
 *  includes buildings and tree canopy, so a city or a forest reads higher than the bare ground
 *  (marked too: flying below the rooftops is the danger); towers and wires aren't in it. The AWS
 *  Terrain Tiles (Mapzen) mix SRTM with bare-ground models (USGS 3DEP in the US), which leave
 *  buildings and trees out. */
const SURFACE: Record<TerrainDataset, string> = {
  get srtm() {
    return t`the SRTM surface (ground, buildings or trees)`;
  },
  get terrainTiles() {
    return t`the terrain (Mapzen Terrain Tiles: bare ground in some regions, such as the US, so buildings and trees may not be in it)`;
  },
};

/** Every item's ground marks (by index), from the legs (useTerrainLegs) and loiter circles
 *  (useLoiterClearances). Pure. */
export function groundMarksOf(
  items: readonly MissionItem[],
  family: Family,
  legs: ReadonlyMap<number, TerrainLegState>,
  loiters: ReadonlyMap<number, LoiterState>,
  { caution, terrainOffPlane, units, rallyUnread, terrain = ["srtm"] }: MarkOptions,
): Map<number, GroundMark[]> {
  const fmt = (q: "dist" | "alt", m: number) => `${convert(q, m, units).toFixed(0)} ${unit(q, units).label}`;
  // The web planner always reads the Terrain Tiles (web/terrain.ts).
  const [first, fill] = WEB ? (["terrainTiles"] as const) : terrain;
  const primary = SURFACE[first];
  const secondary = fill ? SURFACE[fill] : "";
  const surface = fill
    ? t({
        message: `${primary}, or where that has none ${secondary}`,
        comment: "Two terrain datasets: the first one, and the second where the first has no data",
      })
    : primary;
  /** Below the ground: red; within the caution distance of it (SYSTEM > Settings): yellow. */
  /** Within the caution distance: one yellow mark at the lowest point. Into the ground: a red
   *  mark at the first point of impact of each stretch below it. `at` says where a point is (a
   *  loiter circle: its side), else how far along the leg. */
  const clearanceMarks = (kind: GroundMark["kind"], c: Clearance | null, flown: string, leg: string, at?: (p: Impact) => string): GroundMark[] => {
    if (!c || c.m >= caution) return [];
    const where = (p: Impact) => {
      const distance = fmt("dist", p.at);
      return at?.(p) ?? t({ message: `${distance} along it`, comment: "Where on a mission leg: a distance from its start" });
    };
    if (c.m >= 0) {
      const distance = fmt("alt", c.m);
      const place = where(c);
      return [
        {
          level: "warn",
          text: t({
            message: `${flown}, ${leg} comes within ${distance} of ${surface} ${place} (towers and wires aren't checked).`,
            comment:
              "Ground check. {flown}: how it is flown (e.g. 'Flown straight'); {leg}: which leg (e.g. 'the leg to this waypoint'); {surface}: the terrain data; {place}: where along it",
          }),
          kind,
          lat: c.lat,
          lon: c.lon,
          above: c.m,
        },
      ];
    }
    const impacts = c.impacts?.length ? c.impacts : [c];
    const depth = fmt("alt", -c.m);
    const total = impacts.length;
    return impacts.map((p, n) => {
      const place = where(p);
      const number = n + 1;
      const text =
        total === 1
          ? t({
              message: `${flown}, ${leg} goes into ${surface} ${place} (towers and wires aren't checked); ${depth} below it at the deepest. Raise the waypoints.`,
              comment: "Ground check, as 'comes within': {depth} is how far below the ground the path goes",
            })
          : n === 0
            ? t({
                message: `${flown}, ${leg} goes into ${surface} ${place} (first) (towers and wires aren't checked); ${depth} below it at the deepest. Raise the waypoints.`,
                comment: "Ground check: the first of several places the path goes into the ground",
              })
            : t({
                message: `${flown}, ${leg} goes into ${surface} ${place} (then again, ${number} of ${total}) (towers and wires aren't checked); ${depth} below it at the deepest. Raise the waypoints.`,
                comment: "Ground check: a later one of several places the path goes into the ground",
              });
      return {
        level: "danger" as const,
        text,
        kind,
        lat: p.lat,
        lon: p.lon,
        above: 0,
      };
    });
  };
  /** The leg *to* a waypoint (a DO_JUMP's: the jump, `leg` naming it): how close a straight leg
   *  (or, with the plane's TERRAIN_ENABLE 0, a Terrain leg flown above home) comes to the ground,
   *  or that MCS has no terrain data to check it. */
  const legMarks = (ter: TerrainLegState | undefined, leg: string): GroundMark[] => {
    if (!ter || ter.skipped) return [];
    // A known clearance is marked whatever the status: a row with a second departure (after a
    // DO_JUMP) can know one and still be loading or missing the other.
    // A row flown to more than one way (after a DO_JUMP): a mark for each leg, where it is.
    const passes = ter.passes ?? [
      { clearance: ter.clearance, aboveHome: ter.aboveHome?.clearance ?? null, start: ter.start, curveId: ter.curveId, assumed: ter.assumed },
    ];
    const aboveHome = ter.terrain && terrainOffPlane;
    const of = (p: (typeof passes)[number]) => (aboveHome ? p.aboveHome : ter.checked ? p.clearance : null);
    // The worst (lowest) first: the table's Alt cell reads them in order.
    const sorted = [...passes].sort((x, y) => (of(x)?.m ?? Infinity) - (of(y)?.m ?? Infinity));
    const out: GroundMark[] = [];
    for (const p of sorted) {
      for (const m of clearanceMarks("leg", of(p), aboveHome ? t`Flown above home` : t`Flown straight`, leg)) {
        // After a takeoff: only into the ground (a low first leg is often meant).
        if (ter.redOnly && m.level !== "danger") continue;
        // Where it meets or leaves a loiter circle of an assumed radius: say so.
        const radius = fmt("dist", ASSUMED_PARAMS.WP_LOITER_RAD);
        const text = p.assumed
          ? `${m.text} ${t`(Where it meets the loiter circle assumes ArduPlane's default WP_LOITER_RAD, ${radius}, until the vehicle's is read.)`}`
          : m.text;
        out.push({ ...m, text, ...(p.start ? { start: p.start } : {}), ...(p.curveId ? { curveId: p.curveId } : {}) });
      }
    }
    if (ter.status === "missing" && (ter.terrain || ter.checked)) {
      out.push({
        level: "warn",
        kind: "leg",
        text: t({
          message: `MCS has no terrain data along ${leg} (offline, or none for this area), so it can't check it against the ground.`,
          comment: "{leg}: which leg (e.g. 'the leg to this waypoint')",
        }),
      });
    }
    return out;
  };
  /** A loiter's circle: how close it comes to the ground at the loiter's altitude (LOITER_TO_ALT:
   *  the lower of the altitude it arrives at and its own). */
  const loiterMarks = (l: LoiterState | undefined): GroundMark[] => {
    if (!l) return [];
    // As legMarks: what is known is marked, whatever the status.
    const side = (p: Impact) => compassSide(Math.round((p.bearing ?? 0) / 45) % 8);
    const ms =
      terrainOffPlane && l.terrain
        ? clearanceMarks("loiter", l.aboveHome, t`Flown above home`, t`the loiter circle`, side)
        : l.checked
          ? clearanceMarks("loiter", l.clearance, t`Loitering`, t({ message: "the circle", context: "a loiter circle" }), side)
          : [];
    // A radius not read from the vehicle yet: say the circle is a guess.
    const radius = fmt("dist", ASSUMED_PARAMS.WP_LOITER_RAD);
    const out = l.assumed
      ? ms.map((m) => ({
          ...m,
          text: `${m.text} ${t`(Its radius is ArduPlane's default WP_LOITER_RAD, ${radius}, until the vehicle's is read.)`}`,
        }))
      : ms;
    if (l.status === "missing") {
      out.push({
        level: "warn",
        kind: "loiter",
        text: t`MCS has no terrain data around this loiter circle, or where it is arrived from (offline, or none for this area), so it can't check all of it against the ground.`,
      });
    }
    return out;
  };
  const out = new Map<number, GroundMark[]>();
  items.forEach((it, i) => {
    const jump = getField(it as MissionItem, "jumpTo", family) !== undefined;
    const rally = (legs.get(i)?.rally ?? 0) + 1;
    const name = jump
      ? t`the jump from the waypoint before it to its target`
      : // RETURN_TO_LAUNCH: to home or the rally point the vehicle picks (terrainLegs.rtlTarget).
        it.command === RTL
        ? legs.get(i)?.rally === undefined
          ? t`the return home`
          : t`the return to rally point ${rally}`
        : t`the leg to this waypoint`;
    const rtlUnsure = it.command === RTL && rallyUnread && legs.get(i)?.rally === undefined;
    const marks = [
      ...legMarks(legs.get(i), name).map((m) => (rtlUnsure ? { ...m, text: `${m.text} ${rallyUnreadNote()}` } : m)),
      ...loiterMarks(loiters.get(i)),
    ];
    if (marks.length) out.set(i, marks);
  });
  return out;
}

/** On a RETURN_TO_LAUNCH's marks while the vehicle's rally points aren't read (MarkOptions). */
export const rallyUnreadNote = () => t`The vehicle's rally points aren't read yet: it may return to one of them instead of home.`;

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
const NO_RALLY: readonly MissionItem[] = [];

/** `rallyPoints`: the rally points a RETURN_TO_LAUNCH may go to instead of home (the plan's, or
 *  the vehicle's for its own mission; null while the vehicle's aren't read yet). */
export function useGroundCheck(
  home: MissionItem | null,
  items: MissionItem[],
  family: Family,
  seq0: number,
  enabled: boolean,
  rallyPoints: readonly MissionItem[] | null = NO_RALLY,
): GroundCheck {
  // Not read yet (null): checked to home, the marks saying it may be a rally point instead.
  const rallyUnread = rallyPoints === null;
  const rally = rallyPoints ?? NO_RALLY;
  const fallbacks = useFallbackValues(family);
  const units = useUnits();
  const caution = useClearance();
  const terrainOff = useStore(terrainOffStore);
  const aircraft = family === PLANE || family === COPTER;
  // A plane's small descents at the lower altitude, as ALT_SLOPE_MIN makes it fly them.
  const slopeMin = family === PLANE ? (fallbacks.get("ALT_SLOPE_MIN") ?? ALT_SLOPE_MIN_DEFAULT) : null;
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
  // RETURN_TO_LAUNCH: home at the vehicle's RTL altitude (its default until read).
  const rtl = useMemo(() => ({ family, param: (n: string) => fallbacks.get(n), rally }), [family, fallbacks, rally]);
  const legs = useTerrainLegs(home, items, enabled, aircraft, slopeMin, { family, firstSeq: seq0 }, circles, rtl);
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
  const terrainSetting = useStore(terrainStore);
  const terrain = useMemo(() => datasetsFor(terrainSetting, "mission"), [terrainSetting]);
  const marks = useMemo(
    () => groundMarksOf(items, family, legs, loiters, { caution, terrainOffPlane, units, rallyUnread, terrain }),
    [items, family, legs, loiters, caution, terrainOffPlane, units, rallyUnread, terrain],
  );
  return { legs, marks };
}
