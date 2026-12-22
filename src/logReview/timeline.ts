// REVIEW's graph as the playback's timeline (the Log Graph tab, and REVIEW while its log plays):
// the moment playing, the bookmarks, a click plays from there, and the view pages along while it
// plays. The player and the graph count time alike (core/openLog.ts). Loaded with the graphs,
// not at startup.
import { t } from "@lingui/core/macro";
import { addBookmark, bookmarksOf, playFrom, playbackOf, seekPlayback, shownPosition } from "../core/openLog";
import { logMessage, snapshotStore } from "../core/telemetry";
import { tlogStore } from "../core/tlog";
import type { ReviewSummary } from "../core/types";
import { docStore, showSpan, viewStore } from "./reviewStore";

/** The log playing when it is the one open here. Null: none playing, or another log. */
export function playbackHere(summary: ReviewSummary | null = docStore.get().summary, playback = tlogStore.get().playback) {
  return summary ? playbackOf(summary.path, playback) : null;
}

/** The moment playing (null: see playbackHere). */
export function playheadAt(): number | null {
  const p = playbackHere();
  return p ? shownPosition(p) : null;
}

/** This log's bookmarks (made here or while it played). */
export function bookmarksHere(): { n: number; time: number }[] {
  return bookmarksOf(docStore.get().summary?.path);
}

/** Bookmark moment `t` of the log open here (playing or not). False: no log open. */
export function bookmarkHere(t: number): boolean {
  const path = docStore.get().summary?.path;
  if (!path) return false;
  addBookmark(path, t);
  return true;
}

/** Play the log open here from moment `t` (loaded in the player if another log or none plays;
 *  refused while a vehicle is connected). Null: no log open. */
export function playHere(t: number): Promise<void> | null {
  const path = docStore.get().summary?.path;
  return path ? playFrom(path, t) : null;
}

/** Move the player to moment `time` when it has this log. False: it doesn't. */
export function seekHere(time: number): boolean {
  if (!playbackHere()) return false;
  seekPlayback(time).catch((e) => {
    const error = String(e);
    logMessage(t`Could not move in the log: ${error}`, 3);
  });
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
  const playing = !!playbackHere()?.playing;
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
