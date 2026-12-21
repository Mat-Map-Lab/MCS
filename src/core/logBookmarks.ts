// Bookmarks of the log playing (Log Playback, drawn on the Log Graph): moments marked to go
// back to, this session only (gone when another log plays, or none). Not on the first screen's
// path: loaded with the panels that show them (.agents/skills/mcs-startup/SKILL.md).
import { api } from "./api";
import { createStore } from "./store";
import { snapshotStore } from "./telemetry";
import { samePath, tlogStore } from "./tlog";
import type { PlaybackStatus } from "./types";

/** A moment marked: `position` as the player counts it (seconds from its start). Numbered in
 *  the order added. */
export interface Bookmark {
  n: number;
  position: number;
}

/** The log the bookmarks are of, and the bookmarks in time order. */
export const bookmarkStore = createStore<{ path: string | null; list: Bookmark[] }>({ path: null, list: [] });

/** The moment shown now (s from the log's start): the latest telemetry snapshot's, read with it
 *  30 times a second, while a log plays; else the playback status's, which comes at most 5 times
 *  a second (at 50× up to 10 s behind). */
export function shownPosition(p: PlaybackStatus): number {
  const ms = snapshotStore.get().playbackMs;
  return ms === null ? p.position : Math.min(ms / 1000, p.duration);
}

/** Mark the moment shown (once per moment). */
export function addBookmark(): void {
  const p = tlogStore.get().playback;
  if (p) addBookmarkAt(shownPosition(p));
}

/** Mark the moment `position` s into the log playing (the Log Graph's right-click menu); once per
 *  moment. */
export function addBookmarkAt(position: number): void {
  const p = tlogStore.get().playback;
  if (!p) return;
  const at = Math.max(0, Math.min(position, p.duration));
  const { list } = bookmarkStore.get();
  if (list.some((b) => Math.abs(b.position - at) < 0.05)) return;
  const n = list.reduce((m, b) => Math.max(m, b.n), 0) + 1;
  bookmarkStore.set({ path: p.path, list: [...list, { n, position: at }].sort((a, b) => a.position - b.position) });
}

export function removeBookmark(n: number): void {
  const s = bookmarkStore.get();
  bookmarkStore.set({ ...s, list: s.list.filter((b) => b.n !== n) });
}

/** Show the log playing from `position` seconds (within it). */
export function seekPlayback(position: number): Promise<void> {
  const p = tlogStore.get().playback;
  return api.tlogSeek(Math.max(0, Math.min(position, p?.duration ?? position)));
}

// Another log, or none: its bookmarks go.
tlogStore.subscribe(() => {
  const path = tlogStore.get().playback?.path ?? null;
  if (!samePath(path, bookmarkStore.get().path)) bookmarkStore.set({ path, list: [] });
});
