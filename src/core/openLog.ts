// The flight log open in MCS, one log for REVIEW and playback (Rust reads it once and shares
// it: mcs_vehicle::open_log). REVIEW says which log it has open (`reviewLogStore`, set by
// logReview/reviewStore.ts); the player's status comes as `tlog` events (core/tlog.ts). Both
// count time alike: seconds from the log's own time zero (a .bin's first record, a .tlog's first
// message), so a moment on REVIEW's graph is the player's position, with no conversion.
//
// Bookmarks belong to the log, not the player: made on REVIEW without playing it, or of the
// moment playing; kept, this session only, while the log is open on REVIEW or playing, gone when
// it is neither. Not on the first screen's path: loaded with the panels that show them
// (.agents/skills/mcs-startup/SKILL.md).
import { api } from "./api";
import { createStore } from "./store";
import { snapshotStore } from "./telemetry";
import { playLogFrom, samePath, tlogStore } from "./tlog";
import type { PlaybackStatus } from "./types";

/** The log open on REVIEW (null: none). */
export const reviewLogStore = createStore<string | null>(null);

/** A moment marked: `time` in seconds on the log's time axis. Numbered in the order added. */
export interface Bookmark {
  n: number;
  time: number;
}

/** Each log's bookmarks in time order, by its path (lowercased: Windows paths match whatever
 *  their case, as `samePath` matches them). One list per log, so REVIEW's log and the one
 *  playing keep theirs when they differ. */
export const bookmarkStore = createStore<Record<string, Bookmark[]>>({});

const keyOf = (path: string) => path.toLowerCase();

/** The player's status when `path` is the log playing; null: another log plays, or none. */
export function playbackOf(path: string | null | undefined, playback = tlogStore.get().playback): PlaybackStatus | null {
  return playback && samePath(playback.path, path) ? playback : null;
}

/** The moment shown (s on the log's axis): the latest telemetry snapshot's, read with it 30 times
 *  a second, while a log plays; else the playback status's, which comes at most 5 times a second
 *  (at 50× up to 10 s behind). */
export function shownPosition(p: PlaybackStatus): number {
  const ms = snapshotStore.get().playbackMs;
  return ms === null ? p.position : Math.min(ms / 1000, p.duration);
}

/** The bookmarks of `path` (none: they are of another log). */
export function bookmarksOf(path: string | null | undefined): Bookmark[] {
  return (path && bookmarkStore.get()[keyOf(path)]) || [];
}

/** Mark moment `time` of log `path` (once per moment). */
export function addBookmark(path: string, time: number): void {
  const list = bookmarksOf(path);
  if (!Number.isFinite(time) || list.some((b) => Math.abs(b.time - time) < 0.05)) return;
  const n = list.reduce((m, b) => Math.max(m, b.n), 0) + 1;
  bookmarkStore.set({ ...bookmarkStore.get(), [keyOf(path)]: [...list, { n, time }].sort((a, b) => a.time - b.time) });
}

/** Mark the moment the player shows. */
export function addPlaybackBookmark(): void {
  const p = tlogStore.get().playback;
  if (p) addBookmark(p.path, shownPosition(p));
}

/** Remove bookmark `n` of log `path`. */
export function removeBookmark(path: string, n: number): void {
  const list = bookmarksOf(path);
  if (list.some((b) => b.n === n)) bookmarkStore.set({ ...bookmarkStore.get(), [keyOf(path)]: list.filter((b) => b.n !== n) });
}

const clamp = (t: number, p: PlaybackStatus | null) => Math.max(0, Math.min(t, p?.duration ?? t));

/** Show the log playing from `time` (s on its axis). */
export function seekPlayback(time: number): Promise<void> {
  return api.tlogSeek(clamp(time, tlogStore.get().playback));
}

/** Why log `path` can't be played now (a vehicle is connected: a log never replaces it); null:
 *  it can. */
export async function whyNotPlayable(): Promise<string | null> {
  const link = await api.linkStatus();
  return link.connected && !link.playback ? "A vehicle is connected: disconnect it to play a log." : null;
}

/** Play log `path` from `time`: the player moves there if it has this log, else it is loaded
 *  there in one step (replacing a log playing; Rust refuses it while a vehicle is connected,
 *  checked as the link changes). */
export async function playFrom(path: string, time: number): Promise<void> {
  if (!playbackOf(path)) {
    const why = await whyNotPlayable();
    if (why) throw new Error(why);
    return playLogFrom(path, Math.max(0, time), true);
  }
  await api.tlogSeek(clamp(time, playbackOf(path)));
  await api.tlogSetPlaying(true);
}

// A log's bookmarks go when it is neither open on REVIEW nor playing.
function drop() {
  const all = bookmarkStore.get();
  const keep = Object.keys(all).filter((k) => samePath(k, reviewLogStore.get()) || playbackOf(k));
  if (keep.length < Object.keys(all).length) bookmarkStore.set(Object.fromEntries(keep.map((k) => [k, all[k]])));
}
tlogStore.subscribe(drop);
reviewLogStore.subscribe(drop);
