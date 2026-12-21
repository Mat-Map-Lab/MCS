// The log graph as the playback's timeline: when the log open on REVIEW is the one playing in
// DATA > Log Playback, the Log Graph draws the moment playing and
// the bookmarks, a click plays from there, and the view pages along while it plays. The player
// counts from its first message; a .bin's starts after the log's first record, where the graph's
// time axis starts: `logOffset` apart. Loaded with the graphs, not at startup.
import { addBookmarkAt, bookmarkStore, seekPlayback, shownPosition } from "../core/logBookmarks";
import { logMessage, snapshotStore } from "../core/telemetry";
import { samePath, tlogStore } from "../core/tlog";
import type { ReviewSummary } from "../core/types";
import { docStore, showSpan, viewStore } from "./reviewStore";

/** The log playing when it is the one open here, with how far its positions are from this log's
 *  time axis. Null: none playing, or another log. */
export function playbackHere(summary: ReviewSummary | null = docStore.get().summary, playback = tlogStore.get().playback) {
  return summary && playback && samePath(summary.path, playback.path) ? { playback, offset: playback.logOffset } : null;
}

/** The moment playing, on this log's time axis (null: see playbackHere). */
export function playheadAt(): number | null {
  const here = playbackHere();
  return here ? shownPosition(here.playback) + here.offset : null;
}

/** Each bookmark's moment on this log's time axis (none: see playbackHere). */
export function bookmarksHere(): { n: number; time: number }[] {
  const here = playbackHere();
  const marks = bookmarkStore.get();
  if (!here || !samePath(marks.path, here.playback.path)) return [];
  return marks.list.map((b) => ({ n: b.n, time: b.position + here.offset }));
}

/** Bookmark moment `t` of this log's time axis. False: the log isn't the one playing. */
export function bookmarkHere(t: number): boolean {
  const here = playbackHere();
  if (!here) return false;
  addBookmarkAt(t - here.offset);
  return true;
}

/** Play from moment `t` of this log's time axis. False: the log isn't the one playing. */
export function seekHere(t: number): boolean {
  const here = playbackHere();
  if (!here) return false;
  seekPlayback(t - here.offset).catch((e) => logMessage(`Could not move in the log: ${e}`, 3));
  return true;
}

/** The moment playing at the last look, if it was in view then. */
let inView: number | null = null;
/** The view is being moved by followPlayhead (not by the user). */
let paging = false;

/** While it plays, the graph keeps the moment playing in view: when it runs off the right of the
 *  stretch shown, the next stretch (of the same length) is shown, starting a little before it.
 *  Not when the user had moved the graph away from it (it wasn't in view at the last look), nor
 *  after a seek out of view (a jump back, not playing on). */
function followPlayhead() {
  const t = playheadAt();
  const playing = !!playbackHere()?.playback.playing;
  const { from, to } = viewStore.get();
  const was = inView;
  inView = t !== null && t >= from && t <= to ? t : null;
  if (t === null || !playing || inView !== null || was === null || t < was) return;
  const span = to - from;
  paging = true;
  showSpan({ from: t - span * 0.05, to: t + span * 0.95 });
  paging = false;
  inView = t;
}
tlogStore.subscribe(followPlayhead);
snapshotStore.subscribe(followPlayhead); // the moment shown moves with each snapshot
// The user moved the graph: followed again only if the moment playing is still in view.
viewStore.subscribe(() => {
  if (paging) return;
  const t = playheadAt();
  const { from, to } = viewStore.get();
  inView = t !== null && t >= from && t <= to ? t : null;
});
