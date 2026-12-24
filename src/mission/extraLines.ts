// The mission's dashed orange lines, on the 2D maps (missionOverlay.ts) and in 3D (Map3dPanel.tsx)
// alike: each DO_JUMP's line back to its target, each loiter's exit tangent to the next waypoint,
// and the leg back after a RETURN_TO_LAUNCH; the jumps and the return labeled.
import { plural, t } from "@lingui/core/macro";
import type { MissionItem } from "../core/types";
import { COPTER, type Family } from "./catalog";
import { missionPath } from "./geo";
import { type LonLat, greatCirclePath } from "./greatCircle";
import { rallyUnreadNote } from "./groundCheck";
import type { JumpLine } from "./jumps";
import type { RadiusCircle } from "./radii";
import { type Pt, curveLonLat, jumpCurve } from "./spline";
import { type TangentLine, missionTangents } from "./tangents";
import { type Visit, loiterPaths } from "./terrainLegs";

/** A leg's points: along its spline curve, if it has one, else a great circle; longitudes
 *  continuous across the antimeridian. */
export function legPoints(a: Pt, b: Pt, curve?: readonly Pt[] | null): LonLat[] {
  return curve
    ? curveLonLat(curve)
    : greatCirclePath([
        [a.lon, a.lat],
        [b.lon, b.lat],
      ]);
}

export interface ExtraLines {
  /** Each DO_JUMP's line (by its index in the list). */
  jumpPts: Map<number, LonLat[]>;
  tangents: TangentLine[];
  /** The leg back after a RETURN_TO_LAUNCH: to home or the rally point the vehicle picks. */
  rtl: { index: number; pts: LonLat[]; rally: number | undefined } | null;
  /** Every line, by the index of the item it belongs to. */
  lines: { index: number; pts: LonLat[] }[];
  /** The labeled ones: a label at the middle, an arrowhead near the end. */
  labels: { pts: LonLat[]; text: string; title: string }[];
}

/** `visits`: the mission as flown (terrainLegs.flownVisits; only needed with a RETURN_TO_LAUNCH or
 *  a copter's jump to a spline waypoint); `rallyRead`: the rally points the return may go to are
 *  known. */
export function extraLines(
  home: MissionItem | null,
  items: MissionItem[],
  family: Family,
  circles: readonly RadiusCircle[],
  jumps: readonly JumpLine[],
  visits: readonly Visit[],
  seq0: number,
  rallyRead: boolean,
): ExtraLines {
  // A DO_JUMP right after a loiter jumps from where the loiter is left (its exit), not its center.
  const exits = loiterPaths(items, family, circles);
  const fromOf = (j: JumpLine) => exits.get(j.fromIndex)?.exit ?? j.from;
  // Such a loiter's exit-tangent line is the jump's own line (it leaves toward the jump's target).
  const leftByJump = new Set(jumps.filter((j) => j.repeat !== 0 && exits.get(j.fromIndex)?.exit).map((j) => j.fromIndex));
  const tangents = missionTangents(items, family, circles);
  // A DO_JUMP's line: to a copter's spline waypoint, the curve the walk flies (from where it is
  // when it jumps, aimed on at what it flies next, as the ground check flies it); else straight.
  const path = missionPath(home, items);
  const jumpPts = new Map(
    jumps.map((j) => {
      const v = visits.find((x) => x.jump === j.index && x.curve);
      const curve = v?.curve ?? jumpCurve(path, items, j, family === COPTER);
      return [j.index, legPoints(fromOf(j), j.to, curve)] as const;
    }),
  );
  const rtlVisit = visits.find((v) => v.rtl);
  const rtl = rtlVisit ? { index: rtlVisit.to, pts: legPoints(rtlVisit.a, rtlVisit.b), rally: rtlVisit.rally } : null;
  const lines = [
    ...[...jumpPts].map(([index, pts]) => ({ index, pts })),
    ...tangents.filter((t) => !leftByJump.has(t.index)).map((t) => ({ index: t.index, pts: greatCirclePath([t.from, t.to]) })),
    ...(rtl ? [{ index: rtl.index, pts: rtl.pts }] : []),
  ];
  const labels: ExtraLines["labels"] = [];
  for (const j of jumps) {
    // Row numbers as on the markers and in the table (PX4's sequence numbers start at 0).
    const row = j.index + 1;
    const targetRow = j.target - seq0 + 1;
    const times = j.repeat < 0 ? "∞" : `×${j.repeat}`;
    labels.push({
      // Along the line drawn: a jump the walk flies from elsewhere has one even when its list
      // ends are the same point.
      pts: jumpPts.get(j.index)!,
      text: `${row} ↪ ${targetRow} ${times}`,
      title:
        j.repeat < 0
          ? t`DO_JUMP (item ${row}): back to item ${targetRow}, forever`
          : plural(j.repeat, {
              one: `DO_JUMP (item ${row}): back to item ${targetRow}, # time`,
              other: `DO_JUMP (item ${row}): back to item ${targetRow}, # times`,
            }),
    });
  }
  if (rtl) {
    const row = rtl.index + 1;
    const rally = (rtl.rally ?? 0) + 1;
    const unsure = rtl.rally === undefined && !rallyRead ? ` ${rallyUnreadNote()}` : "";
    labels.push({
      pts: rtl.pts,
      text: `${row} ↪ ${rtl.rally === undefined ? "H" : `R${rtl.rally + 1}`}`,
      title:
        (rtl.rally === undefined ? t`RETURN_TO_LAUNCH (item ${row}): back to home.` : t`RETURN_TO_LAUNCH (item ${row}): back to rally point ${rally}.`) +
        unsure,
    });
  }
  return { jumpPts, tangents, rtl, lines, labels };
}
