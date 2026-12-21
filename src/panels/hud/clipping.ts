// Recent accelerometer clipping for the Vibration panel. The vehicle's counts (VIBRATION
// clipping_0..2) only go up from the moment it boots, so an old total looks the same as clipping
// happening now. This keeps when each count changed, which gives how much each one rose recently.

/** "Recent" means within this long before now. */
export const RECENT_CLIP_MS = 10_000;

/** Counts as first seen at `t`. */
interface Change {
  t: number;
  counts: number[];
}

export interface ClipHistory {
  sysid: number | undefined;
  /** Oldest first; one entry per change in the counts. */
  changes: Change[];
}

export const emptyClipHistory = (): ClipHistory => ({ sysid: undefined, changes: [] });

const same = (a: number[], b: number[]) => a.length === b.length && a.every((n, i) => n === b[i]);

/** `history` with the counts seen at `now` added. Seeing the same counts again changes nothing, so
 *  it is safe to call on every render. Another vehicle, or a count that went down (the vehicle
 *  rebooted), starts over. */
export function recordClips(history: ClipHistory, sysid: number | undefined, now: number, counts: number[]): ClipHistory {
  const last = history.changes.at(-1);
  if (sysid !== history.sysid || !last || last.counts.length !== counts.length || counts.some((n, i) => n < last.counts[i])) {
    return { sysid, changes: [{ t: now, counts }] };
  }
  if (same(last.counts, counts)) return history;
  // Keep the newest change from before the window: it holds the counts at the window's start.
  const cutoff = now - RECENT_CLIP_MS;
  let first = 0;
  while (first + 1 < history.changes.length && history.changes[first + 1].t <= cutoff) first++;
  return { sysid, changes: [...history.changes.slice(first), { t: now, counts }] };
}

export interface RecentClips {
  /** How much each count rose in the last `spanMs`. */
  rise: number[];
  /** RECENT_CLIP_MS, or less if the counts have been watched for less time than that. */
  spanMs: number;
}

/** How much each count rose in the RECENT_CLIP_MS before `now`. */
export function recentClips(history: ClipHistory, now: number): RecentClips | null {
  const { changes } = history;
  if (!changes.length) return null;
  const cutoff = now - RECENT_CLIP_MS;
  // The counts at the window's start: the newest change at or before it, else the first one seen.
  let start = 0;
  while (start + 1 < changes.length && changes[start + 1].t <= cutoff) start++;
  const from = changes[start];
  const to = changes[changes.length - 1];
  return {
    rise: to.counts.map((n, i) => n - from.counts[i]),
    spanMs: Math.min(RECENT_CLIP_MS, Math.max(0, now - changes[0].t)),
  };
}
