// DO_JUMP lines for the maps: from the waypoint the vehicle has just reached when the jump runs
// (the last positional item before it, else home) to where it jumps to (the target item, or the
// first positional item after it if the target is itself a command like DO_CHANGE_SPEED).
// Target and repeat count are read ONLY through the fixed-column mapping ("jumpTo", "repeat").
import type { MissionItem } from "../core/types";
import { type Family, getField, isPositional } from "./catalog";

export interface JumpLine {
  /** Index of the DO_JUMP item in the list. */
  index: number;
  from: { lat: number; lon: number };
  to: { lat: number; lon: number };
  /** Indexes of the items the line runs from (-1: home) and to. */
  fromIndex: number;
  toIndex: number;
  /** Target as the table shows it ("Jump to #"). */
  target: number;
  /** Index of the target item itself: the walk runs on from it (a RETURN_TO_LAUNCH there returns;
   *  `toIndex` is only where the line is drawn to). */
  targetIndex: number;
  /** Repeat count; -1 = forever. */
  repeat: number;
}

/**
 * @param firstSeq mission sequence number of items[0] (1 on ArduPilot, where home is 0; 0 on PX4).
 */
export function missionJumps(home: MissionItem | null, items: MissionItem[], family: Family, firstSeq: number): JumpLine[] {
  const out: JumpLine[] = [];
  const homeOk = home && (home.x !== 0 || home.y !== 0) ? home : null;
  items.forEach((it, index) => {
    const target = getField(it, "jumpTo", family);
    if (target === undefined || !Number.isInteger(target)) return;
    const ti = target - firstSeq;
    if (ti < 0 || ti >= items.length) return; // not an item in this mission
    let fromIndex = -1;
    for (let k = index - 1; k >= 0; k--)
      if (isPositional(items[k])) {
        fromIndex = k;
        break;
      }
    const from = fromIndex < 0 ? homeOk : items[fromIndex];
    const toIndex = items.findIndex((x, k) => k >= ti && isPositional(x));
    const to = toIndex < 0 ? null : items[toIndex];
    if (!from || !to) return;
    out.push({
      index,
      from: { lat: from.x, lon: from.y },
      to: { lat: to.x, lon: to.y },
      fromIndex,
      toIndex,
      target,
      targetIndex: ti,
      repeat: getField(it, "repeat", family) ?? 0,
    });
  });
  return out;
}
