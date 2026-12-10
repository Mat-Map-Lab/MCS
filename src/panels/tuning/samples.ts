// The samples a live graph draws: Rust records them (crates/mcs-vehicle graphs.rs: one per message,
// at its time) from the first time they are asked for; this fetches the new ones while the graph
// is on screen. Kept outside React: a graph redraws on every fetch, its numbers more slowly.
import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { api } from "../../core/api";
import { useStore } from "../../core/store";
import { linkStore, vehicleStore } from "../../core/telemetry";
import type { GraphSamples } from "../../core/types";

/** Fetching (and drawing) while shown, and while its screen is hidden: then only so the history
 *  goes on, at the vehicle's own rate. */
const SHOWN_MS = 50;
const HIDDEN_MS = 1000;
/** As far back as Rust keeps them. */
const HISTORY_MS = 10 * 60_000;
/** No sample for this long: the line breaks, and the value is not known. */
export const GAP_MS = 3000;

export interface Buffer {
  /** ms on the samples' clock, ascending. */
  t: number[];
  /** SI, or the value's fixed unit. */
  v: number[];
}

/** First index whose time is after `t`. */
export function indexAfter(times: number[], t: number): number {
  let lo = 0;
  let hi = times.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (times[mid] > t) hi = mid;
    else lo = mid + 1;
  }
  return lo;
}

/** The value as it was known at `t`; null when nothing came shortly before. */
export function valueAt(b: Buffer | undefined, t: number): number | null {
  if (!b) return null;
  const i = indexAfter(b.t, t) - 1;
  return i >= 0 && t - b.t[i] <= GAP_MS ? b.v[i] : null;
}

/** The average of the `ms` before `t`; null with no sample in it. */
export function meanBefore(b: Buffer | undefined, t: number, ms: number): number | null {
  if (!b) return null;
  const end = indexAfter(b.t, t);
  let sum = 0;
  let i = end;
  while (i > 0 && b.t[i - 1] > t - ms) sum += b.v[--i];
  return end > i ? sum / (end - i) : null;
}

/** One graph's samples by value id. */
export class Feed {
  buffers = new Map<string, Buffer>();
  /** The samples' clock at the last fetch. */
  now = 0;
  next = 0;
  /** Another one: the clock started over (another link, a jump in a played log). */
  epoch: number | null = null;
  private listeners = new Set<() => void>();

  /** What Rust answered for `ids`. */
  take(ids: string[], r: GraphSamples) {
    // Another link, or a played log jumped: what was drawn is of another time.
    if (r.epoch !== this.epoch) this.buffers.clear();
    this.epoch = r.epoch;
    this.now = r.now;
    this.next = r.next;
    ids.forEach((id, i) => {
      const add = r.series[i];
      if (!add?.t.length) return;
      const b = this.buffers.get(id) ?? { t: [], v: [] };
      this.buffers.set(id, b);
      for (let k = 0; k < add.t.length; k++) {
        b.t.push(add.t[k]);
        b.v.push(add.v[k]);
      }
      const old = indexAfter(b.t, r.now - HISTORY_MS);
      if (old > 1000) {
        b.t.splice(0, old);
        b.v.splice(0, old);
      }
    });
    this.listeners.forEach((f) => f());
  }

  clear() {
    this.buffers.clear();
    this.next = 0;
    this.listeners.forEach((f) => f());
  }

  subscribe(f: () => void): () => void {
    this.listeners.add(f);
    return () => this.listeners.delete(f);
  }
}

/** The samples of `ids` of the vehicle shown, kept up to date while `root` is on a page. `hz`: how
 *  often the vehicle is asked to send them while on screen (0: as it does already). */
export function useFeed(ids: string[], hz: number, root: React.RefObject<HTMLElement | null>): Feed {
  const feed = useMemo(() => new Feed(), []);
  const sysid = useSyncExternalStore(vehicleStore.subscribe, () => vehicleStore.get()?.sysid ?? null);
  const playback = useStore(linkStore).playback;
  const rate = useRef<number | null>(null);
  rate.current = hz > 0 && !playback ? hz : null;
  const key = ids.join("\n");
  useEffect(() => {
    feed.clear();
    if (sysid === null || !key) return;
    const asked = key.split("\n");
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const fetchNew = async () => {
      const shown = !!root.current?.clientWidth;
      try {
        const r = await api.graphSamples({ sysid, ids: asked, after: feed.next, hz: shown ? rate.current : null });
        if (alive && r) feed.take(asked, r);
      } catch {
        /* not running under Tauri (tests) or the command failed: keep what we have */
      }
      if (alive) timer = setTimeout(fetchNew, shown ? SHOWN_MS : HIDDEN_MS);
    };
    void fetchNew();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [feed, key, sysid, root]);
  return feed;
}
