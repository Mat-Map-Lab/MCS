// The controls of the log playing, one set shared by DATA > Log Playback, the Log Graph tab
// (logReview/PlaybackGraph.tsx) and REVIEW's graph, so all offer the same: back to the start,
// back 10 s, play / pause, speed, the time, a bookmark of the moment shown, Stop, whether logic
// functions pause, whether the HUD smooths the playback; the log's bookmarks (click: play from
// there). Log Playback adds the position slider, with the bookmarks marked on it; on the Log
// Graph and REVIEW the graph is the timeline, and a log not playing offers Play from here and
// a bookmark of the moment clicked (TimelineControls).
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import {
  addBookmark,
  addPlaybackBookmark,
  bookmarkStore,
  bookmarksOf,
  playFrom,
  playbackOf,
  removeBookmark,
  seekPlayback,
  shownPosition,
} from "../../core/openLog";
import {
  PLAYBACK_SPEEDS,
  SKIP_BACK_S,
  TLOG_PAUSE_LOGIC_DEFAULT,
  TLOG_PAUSE_LOGIC_KEY,
  TLOG_SMOOTH_DEFAULT,
  TLOG_SMOOTH_KEY,
  formatDuration,
  logName,
  setLogicPause,
  tlogStore,
} from "../../core/tlog";
import type { PlaybackStatus } from "../../core/types";
import { toast } from "../../shell/toast";
import "./tlog.css";

const failed = (what: string) => (err: unknown) => toast(`${what}: ${err}`);
const seek = (to: number) => seekPlayback(to).catch(failed("Could not move in the log"));

/** The buttons. `dragging`: the slider's position while it is dragged. */
export function PlaybackBar({ p, dragging = null }: { p: PlaybackStatus; dragging?: number | null }) {
  const [pauseLogic] = useSetting(TLOG_PAUSE_LOGIC_KEY, TLOG_PAUSE_LOGIC_DEFAULT);
  const [smooth, setSmooth] = useSetting(TLOG_SMOOTH_KEY, TLOG_SMOOTH_DEFAULT);
  const playing = p.playing;
  const position = dragging ?? p.position;
  return (
    <div className="tlog-row">
      <button onClick={() => seek(0)} title="Back to the start of the log" aria-label="Back to the start">
        ⏮
      </button>
      <button
        // From the moment shown now, not the time on the button row (a few times a second).
        onClick={() => seek((dragging ?? shownPosition(p)) - SKIP_BACK_S)}
        title={`Back ${SKIP_BACK_S} seconds`}
        aria-label={`Back ${SKIP_BACK_S} seconds`}
      >
        ⟲ {SKIP_BACK_S} s
      </button>
      <button
        className={`tlog-play${playing ? " active" : ""}`}
        onClick={() => api.tlogSetPlaying(!playing).catch(failed("Could not play / pause"))}
        title={playing ? "Pause" : p.ended ? "Play again from the start" : "Play"}
      >
        <span className="size-stack">
          <span className={playing ? "" : "size-hidden"}>⏸ Pause</span>
          <span className={playing ? "size-hidden" : ""}>▶ Play</span>
        </span>
      </button>
      <label className="tlog-speed" title="Playback speed (1× = as recorded)">
        Speed
        <select value={p.speed} onChange={(e) => api.tlogSetSpeed(Number(e.target.value)).catch(failed("Could not change the speed"))}>
          {(PLAYBACK_SPEEDS.includes(p.speed) ? PLAYBACK_SPEEDS : [...PLAYBACK_SPEEDS, p.speed].sort((a, b) => a - b)).map((s) => (
            <option key={s} value={s}>
              {s}×
            </option>
          ))}
        </select>
      </label>
      <span className="tlog-time" title="Position / length of the log">
        {formatDuration(position)} / {formatDuration(p.duration)}
      </span>
      <button onClick={addPlaybackBookmark} title="Bookmark the moment shown, to come back to it (kept while this log is open on REVIEW or playing)">
        + Bookmark
      </button>
      <button onClick={() => api.disconnect().catch(failed("Could not stop"))} title="Stop playing this log (as DISCONNECT does)">
        ■ Stop
      </button>
      <label
        className="tlog-logic"
        title="Logic functions don't act on the recorded flight (no questions, nothing sent, no sounds or HUD texts from them). Untick to watch them run on the log as they would live; vehicle commands are still never sent."
      >
        <input type="checkbox" checked={pauseLogic} onChange={(e) => setLogicPause(e.target.checked).catch(failed("Could not change it"))} /> Pause logic
        functions
      </label>
      <label
        className="tlog-logic"
        title="The HUD glides between the logged values of the attitude (horizon, heading) and the flight path marker, instead of stepping at each one. Untick to see each value as logged."
      >
        <input type="checkbox" checked={smooth} onChange={(e) => setSmooth(e.target.checked)} /> Smooth playback
      </label>
    </div>
  );
}

/** Go to a bookmark of log `path`: the player moves there if it has the log, else the log plays
 *  from there (not while a vehicle is connected: `onShow` still shows the moment). */
function goTo(path: string, time: number, onShow?: (t: number) => void) {
  onShow?.(time);
  const go = playbackOf(path) ? seekPlayback(time) : playFrom(path, time);
  go.catch(failed(`Could not play ${logName(path)}`));
}

/** Log `path`'s bookmarks, in time order: click one to play from there, ✕ to remove it. */
export function BookmarkList({ path, onShow }: { path: string; onShow?: (t: number) => void }) {
  useStore(bookmarkStore);
  const list = bookmarksOf(path);
  if (!list.length) return null;
  return (
    <div className="tlog-bookmarks" aria-label="Bookmarks">
      {list.map((b) => (
        <span key={b.n} className="tlog-bookmark">
          <button
            className="tlog-bookmark-go"
            onClick={() => goTo(path, b.time, onShow)}
            title={`Play from bookmark ${b.n} (${formatDuration(b.time)})`}
            aria-label={`Play from bookmark ${b.n} (${formatDuration(b.time)})`}
          >
            <b>{b.n}</b> {formatDuration(b.time)}
          </button>
          <button className="log-remove" onClick={() => removeBookmark(path, b.n)} title="Remove this bookmark" aria-label={`Remove bookmark ${b.n}`}>
            ✕
          </button>
        </span>
      ))}
    </div>
  );
}

/** Marks on the position slider at each bookmark of log `path` (click: play from there). Placed
 *  as a range input places its thumb: its centre travels from half a thumb in from each end. */
export function SliderBookmarks({ path, duration }: { path: string; duration: number }) {
  useStore(bookmarkStore);
  const list = bookmarksOf(path);
  if (!list.length || duration <= 0) return null;
  return (
    <div className="tlog-seek-marks">
      {list.map((b) => (
        <button
          key={b.n}
          className="tlog-seek-mark"
          style={{ left: `calc(var(--thumb) / 2 + (100% - var(--thumb)) * ${Math.min(1, b.time / duration)})` }}
          onClick={() => seek(b.time)}
          title={`Bookmark ${b.n} (${formatDuration(b.time)}): play from here`}
          aria-label={`Bookmark ${b.n}`}
        >
          {b.n}
        </button>
      ))}
    </div>
  );
}

/** A graph used as log `path`'s timeline (the Log Graph tab, REVIEW): the playback controls while
 *  the log plays; else Play from here and a bookmark, at `moment()` (the moment clicked on the
 *  graph; null: none, Play starts at the beginning). Then the log's bookmarks. */
export function TimelineControls({ path, moment, onShow }: { path: string; moment: () => number | null; onShow?: (t: number) => void }) {
  const p = playbackOf(path, useThrottledStore(tlogStore, 100).playback);
  const bookmark = () => {
    const t = moment();
    if (t === null) toast("Click the graph at the moment to bookmark");
    else addBookmark(path, t);
  };
  return (
    <>
      {p ? (
        <PlaybackBar p={p} />
      ) : (
        <div className="tlog-row">
          <span className="muted">{logName(path)} isn&apos;t playing.</span>
          <button
            onClick={() => playFrom(path, moment() ?? 0).catch(failed(`Could not play ${logName(path)}`))}
            title="Play this log from the moment clicked on the graph (from its start if none): every panel shows the recorded flight. Not while a vehicle is connected."
          >
            ▶ Play from here
          </button>
          <button onClick={bookmark} title="Bookmark the moment clicked on the graph, to play from it later (kept while this log is open on REVIEW or playing)">
            + Bookmark
          </button>
        </div>
      )}
      <BookmarkList path={path} onShow={onShow} />
    </>
  );
}
