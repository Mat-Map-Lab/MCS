// DO_JUMP lines for the maps: from the waypoint the vehicle has just reached when the jump runs
// (the last positional item before it, else home) to where it jumps to (the target item, or the
// first positional item after it if the target is itself a command like DO_CHANGE_SPEED).
// Target and repeat count are read ONLY through the fixed-column mapping ("jumpTo", "repeat").
import type { MissionItem } from "../core/types";
import { type Family, getField, isPositional } from "./catalogue";

export interface JumpLine {
  /** Index of the DO_JUMP item in the list. */
  index: number;
  from: { lat: number; lon: number };
  to: { lat: number; lon: number };
  /** Target as the table shows it ("Jump to #"). */
  target: number;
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
    let from: MissionItem | null = homeOk;
    for (let k = index - 1; k >= 0; k--)
      if (isPositional(items[k])) {
        from = items[k];
        break;
      }
    const to = items.slice(ti).find(isPositional);
    if (!from || !to) return;
    out.push({
      index,
      from: { lat: from.x, lon: from.y },
      to: { lat: to.x, lon: to.y },
      target,
      repeat: getField(it, "repeat", family) ?? 0,
    });
  });
  return out;
}
