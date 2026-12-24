// The Mission Graph panel's graphs: each is a few series of values along the route (one per
// profile point, SI), the lines worth comparing against, and the y quantity for units. Pure.
import { t } from "@lingui/core/macro";
import { distanceM } from "../../core/fields";
import { CLEARANCE_M, curveId } from "../../mission/terrainLegs";
import type { GroundMark } from "../../mission/groundCheck";
import type { ClimbLimits } from "../../mission/pitchLimits";
import { type RouteProfile, climbAngles, distanceFromHome, elevationFromHome, heightAboveGround } from "../../mission/profile";

/** Stored in the panel's setting `plan.graph`: never rename one. */
export type GraphKind = "agl" | "alt" | "angle" | "homeDist" | "homeElev" | "turn";

/** How a y value is shown: an altitude or distance (converted to the user's units), or degrees. */
export type YQuantity = "alt" | "dist" | "deg";

export interface GraphSeries {
  name: string;
  /** A theme variable (styles.css :root). */
  color: string;
  /** One per profile point (SI); null: a gap. */
  values: (number | null)[];
  /** Drawn as a filled area down to the bottom of the graph (the ground). */
  area?: boolean;
  /** Drawn as a thin dashed line (a line to read the others against, as a dashed GraphRef). */
  dashed?: boolean;
}

/** A horizontal line to read the series against (a limit, the ground). */
export interface GraphRef {
  y: number;
  label: string;
  color: string;
  dashed?: boolean;
  /** Shade from this line down to the bottom of the graph (below the ground). */
  shadeBelow?: boolean;
}

/** A value at a waypoint only (turns): one bar per waypoint, in order, from 0. */
export interface GraphBar {
  /** Item index. */
  index: number;
  value: number;
}

export interface Graph {
  y: YQuantity;
  series: GraphSeries[];
  refs: GraphRef[];
  /** A bar chart by waypoint instead of series along the route. */
  bars?: GraphBar[];
  /** Needs the ground: says so while it's being looked up. */
  needsGround: boolean;
  /** Under the graph: what it assumes. */
  note: string;
  /** The series the ground check's marks sit on (routeMarks), if this graph shows them. */
  markSeries?: number;
}

export interface GraphDef {
  id: GraphKind;
  label: string;
  /** The menu's tooltip: what the graph is for. */
  title: string;
}

// Getters: `t` runs where the menu is shown, in the language of the moment.
export const GRAPHS: GraphDef[] = [
  {
    id: "agl",
    get label() {
      return t`Height above terrain`;
    },
    get title() {
      return t`How high above the ground (SRTM) the vehicle flies along the route; the clearance line marks too close`;
    },
  },
  {
    id: "alt",
    get label() {
      return t`Altitude and terrain`;
    },
    get title() {
      return t`The altitude flown (above mean sea level) over the ground below it`;
    },
  },
  {
    id: "angle",
    get label() {
      return t`Climb / descent angle`;
    },
    get title() {
      return t`The path's slope along the route, against the plane's pitch limits (once its parameters are read)`;
    },
  },
  {
    id: "homeDist",
    get label() {
      return t`Distance from home`;
    },
    get title() {
      return t`How far the vehicle is from home along the route: radio and visual range`;
    },
  },
  {
    id: "homeElev",
    get label() {
      return t`Elevation angle from home`;
    },
    get title() {
      return t`How high above the horizon the vehicle is, seen from home: where a ground antenna points`;
    },
  },
  {
    id: "turn",
    get label() {
      return t`Turn at each waypoint`;
    },
    get title() {
      return t`How sharply the route turns at each waypoint (+ right, − left)`;
    },
  },
];

export const isGraphKind = (v: unknown): v is GraphKind => GRAPHS.some((g) => g.id === v);

const routeNote = () =>
  t`Along the route as flown, each jump taken once (its loop flown twice); each loiter circle flown once round (a plane's LOITER_TURNS of less than a turn: its turns).`;

/** The caution distance (SYSTEM > Settings > Mission planning): meters, and as shown. */
export interface Caution {
  m: number;
  text: string;
}

/** The graph `kind` of profile `p`. `limits`: a plane's climb / descent limits (null: none known).
 *  `caution`: where the clearance line is drawn (the mission table's yellow marks). */
export function buildGraph(
  kind: GraphKind,
  p: RouteProfile,
  limits: ClimbLimits | null,
  caution: Caution = { m: CLEARANCE_M, text: `${CLEARANCE_M} m` },
): Graph {
  const clearance = caution.text;
  const ROUTE_NOTE = routeNote();
  switch (kind) {
    case "agl":
      return {
        y: "alt",
        series: [{ name: t`Above terrain`, color: "var(--accent)", values: heightAboveGround(p) }],
        refs: [
          // No line at 0: the ground line is there.
          ...(caution.m > 0 ? [{ y: caution.m, label: t`Clearance`, color: "var(--warn)", dashed: true }] : []),
          { y: 0, label: t({ message: "Ground", context: "graph line: the terrain" }), color: "var(--danger)", shadeBelow: true },
        ],
        needsGround: true,
        markSeries: 0,
        note: `${t`Ground from SRTM; the clearance line is ${clearance} (SETTINGS > General), as the mission table marks it.`} ${ROUTE_NOTE}`,
      };
    case "alt": {
      const series: GraphSeries[] = [{ name: t`Terrain`, color: "var(--text-muted)", values: p.points.map((q) => q.ground), area: true }];
      // The clearance line over the ground, as on Height above terrain (drawn under the flown line).
      if (caution.m > 0) {
        series.push({ name: t`Clearance`, color: "var(--warn)", values: p.points.map((q) => (q.ground === null ? null : q.ground + caution.m)), dashed: true });
      }
      series.push({ name: t({ message: "Flown", context: "graph line: the altitude flown" }), color: "var(--accent)", values: p.points.map((q) => q.alt) });
      return {
        y: "alt",
        series,
        refs: [],
        needsGround: true,
        markSeries: series.length - 1,
        note: `${
          caution.m > 0
            ? t`Above mean sea level; ground from SRTM. The clearance line is ${clearance} above it (SETTINGS > General), as the mission table marks it.`
            : t`Above mean sea level; ground from SRTM.`
        } ${ROUTE_NOTE}`,
      };
    }
    case "angle": {
      const refs: GraphRef[] = [{ y: 0, label: t({ message: "Level", context: "graph line: zero climb angle" }), color: "var(--text-muted)" }];
      if (limits?.climb) {
        const source = limits.climb.source;
        refs.push({ y: limits.climb.deg, label: t`Climb limit (${source})`, color: "var(--warn)", dashed: true });
      }
      if (limits?.descend) {
        const source = limits.descend.source;
        refs.push({ y: -limits.descend.deg, label: t`Descent limit (${source})`, color: "var(--warn)", dashed: true });
      }
      return {
        y: "deg",
        series: [{ name: t({ message: "Angle", context: "graph line: climb angle" }), color: "var(--accent)", values: climbAngles(p) }],
        refs,
        needsGround: false,
        note: `${t`Over 200 m windows; no angle on takeoff, VTOL and loiter-to-altitude legs.`}${limits ? "" : ` ${t`Limits show for a plane once its parameters are read.`}`} ${ROUTE_NOTE}`,
      };
    }
    case "homeDist":
      return {
        y: "dist",
        series: [{ name: t`From home`, color: "var(--accent)", values: distanceFromHome(p) }],
        refs: [],
        needsGround: false,
        note: `${t`Straight-line distance over the ground.`} ${ROUTE_NOTE}`,
      };
    case "homeElev":
      return {
        y: "deg",
        series: [
          { name: t({ message: "Elevation", context: "graph line: elevation angle from home" }), color: "var(--accent)", values: elevationFromHome(p, 0) },
        ],
        refs: [{ y: 0, label: t`Horizon`, color: "var(--text-muted)" }],
        needsGround: false,
        note: `${t`Seen from home's ground (an antenna on a mast sees a little less).`} ${ROUTE_NOTE}`,
      };
    case "turn":
      return {
        y: "deg",
        series: [],
        refs: [{ y: 0, label: t`Straight on`, color: "var(--text-muted)" }],
        bars: p.waypoints.filter((w) => w.turn !== null).map((w) => ({ index: w.index, value: w.turn! })),
        needsGround: false,
        note: `${t`The change of heading between the legs in and out of each waypoint.`} ${ROUTE_NOTE}`,
      };
  }
}

/** About `target` round numbers spanning lo..hi (1, 2, 5 × 10ⁿ steps). */
export function niceTicks(lo: number, hi: number, target = 5): number[] {
  if (!(hi > lo)) return [lo];
  const raw = (hi - lo) / Math.max(1, target);
  const mag = 10 ** Math.floor(Math.log10(raw));
  const steps = [0.5, 1, 2, 5, 10].map((m) => m * mag);
  let n = steps.findIndex((s) => s >= raw);
  if (n < 0) n = steps.length - 1;
  // Rounding the step up can leave a single tick: at least two (one step) across the range.
  while (n > 0 && (hi - lo) / steps[n] < 2) n--;
  const step = steps[n];
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return out;
}

/** Graphs drawn from the altitude flown, which assumes Terrain waypoints follow the ground. */
const FROM_ALTITUDE: ReadonlySet<GraphKind> = new Set(["agl", "alt", "angle", "homeElev"]);

/** The line shown with a graph drawn from the altitude flown when the mission has Terrain
 *  waypoints: the graph assumes terrain following is on (user decision, PR #104), and says so;
 *  as a warning when the connected vehicle has it off (mission/terrainOff.ts). Null: none. */
export function terrainAssumption(kind: GraphKind, hasTerrain: boolean, off: { plane: boolean } | null): { text: string; warn: boolean } | null {
  if (!hasTerrain || !FROM_ALTITUDE.has(kind)) return null;
  if (off)
    return {
      text: off.plane
        ? t`This plane has terrain following off (TERRAIN_ENABLE = 0): it flies Terrain waypoints above home, not as drawn here.`
        : t`This copter has terrain following off: at a Terrain waypoint it fails safe (RTL or Land), not as drawn here.`,
      warn: true,
    };
  return { text: t`Assumes terrain following is on (TERRAIN_ENABLE = 1): with it off, Terrain waypoints aren't flown as drawn.`, warn: false };
}

/** The y range to draw: the values, the stems and the refs, with a little room. */
export function yRange(g: Graph): [number, number] {
  let lo = Infinity;
  let hi = -Infinity;
  const take = (v: number) => {
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  };
  for (const s of g.series) for (const v of s.values) if (v !== null && Number.isFinite(v)) take(v);
  for (const b of g.bars ?? []) take(b.value);
  if (lo === Infinity) return [0, 1];
  for (const r of g.refs) take(r.y);
  if (g.bars) take(0);
  const pad = (hi - lo) * 0.08 || 1;
  // An area (the ground) is drawn from the bottom: keep some of it in view.
  return [lo - pad, hi + pad];
}

/** A ground check mark (mission/groundCheck.ts) where it falls on the route. */
export interface RouteMark {
  /** Index into the profile's points. */
  point: number;
  /** The item it is on. */
  index: number;
  mark: GroundMark;
}

/** How far (m) a leg drawn on the graph may pass from a leg mark's point and still carry it:
 *  within the sample spacing (~30 m) and the grid it snaps to, so a leg flown twice (a loop)
 *  carries the mark on each pass the check sampled, and not on a pass that went elsewhere (the leg
 *  out of a loiter, left from another side after a jump back to it). A loiter mark goes on every
 *  lap of its circle, whatever the distance: a lap is the whole circle, sampled from where it was
 *  entered and capped at the samples a big circle gets, so its points needn't be near the check's. */
const MARK_NEAR_M = 100;
const M_PER_DEG = 111_320;

/** The ground check's marks (by item index) on the route, as the mission table and the PLAN map
 *  show them: each at the point nearest its lowest point, on every leg it is about that passes
 *  within MARK_NEAR_M of it (a leg flown twice in a loop: on both; a loiter's: each lap; a
 *  DO_JUMP's: the jump). Marks with no place (no terrain data) are left out. */
export function routeMarks(p: RouteProfile, marks: ReadonlyMap<number, readonly GroundMark[]>): RouteMark[] {
  const out: RouteMark[] = [];
  // Each leg's points, by its index in p.legs.
  const byLeg = new Map<number, number[]>();
  p.points.forEach((q, k) => {
    const list = byLeg.get(q.leg);
    if (list) list.push(k);
    else byLeg.set(q.leg, [k]);
  });
  for (const [index, ms] of marks) {
    for (const mark of ms) {
      if (mark.lat === undefined || mark.lon === undefined) continue;
      const cos = Math.cos((mark.lat * Math.PI) / 180);
      p.legs.forEach((leg, li) => {
        const about =
          mark.kind === "loiter" ? leg.loiter === index : leg.loiter === undefined && (leg.jump !== undefined ? leg.jump === index : leg.to === index);
        const own = about ? byLeg.get(li) : undefined;
        if (!own) return;
        // A leg's first sample is dropped where it is the leg before's last (routeProfile): that
        // point is this leg's start too. Kept (an altitude step there), the leg has its own.
        const before = own[0] - 1;
        const dropped = p.points[own[0]].s - leg.s0 > 1e-6;
        const pts = dropped && before >= 0 && Math.abs(p.points[before].s - leg.s0) < 1e-6 ? [before, ...own] : own;
        let best = pts[0];
        let bestD = Infinity;
        for (const k of pts) {
          const q = p.points[k];
          // The short way round across the antimeridian.
          const dLon = ((((q.lon - mark.lon!) % 360) + 540) % 360) - 180;
          const d = (q.lat - mark.lat!) ** 2 + (dLon * cos) ** 2;
          if (d < bestD) {
            bestD = d;
            best = k;
          }
        }
        // A leg mark that says which leg (where it starts; a spline's, also which curve) goes on
        // that leg's passes only, wherever its point; one that doesn't, on a pass near it.
        const sameCurve = !mark.curveId || mark.curveId === curveId(leg.samples);
        const placed =
          mark.kind === "loiter" ||
          (mark.start ? distanceM(leg.a.lat, leg.a.lon, mark.start.lat, mark.start.lon) < 1 && sameCurve : Math.sqrt(bestD) * M_PER_DEG <= MARK_NEAR_M);
        if (placed) out.push({ point: best, index, mark });
      });
    }
  }
  return out.sort((a, b) => a.point - b.point);
}
