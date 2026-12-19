// The controls of the log playing, one set shared by DATA > Log Playback and the Log Graph tab
// (logReview/PlaybackGraph.tsx), so both offer the same: back to the start, back 10 s, play /
// pause, speed, the time, a bookmark of the moment shown, Stop, whether logic functions pause,
// whether the HUD smooths the playback;
// the bookmarks (click: play from there). Log Playback adds the position slider, with the
// bookmarks marked on it; on the Log Graph the graph is the timeline.
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import { useStore } from "../../core/store";
import { addBookmark, bookmarkStore, removeBookmark, seekPlayback, shownPosition } from "../../core/logBookmarks";
import {
  PLAYBACK_SPEEDS,
  SKIP_BACK_S,
  TLOG_PAUSE_LOGIC_DEFAULT,
  TLOG_PAUSE_LOGIC_KEY,
  TLOG_SMOOTH_DEFAULT,
  TLOG_SMOOTH_KEY,
  formatDuration,
  setLogicPause,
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
      <button onClick={addBookmark} title="Bookmark the moment shown, to come back to it (kept until another log plays)">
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

/** The bookmarks, in time order: click one to play from there, ✕ to remove it. */
export function BookmarkList() {
  const { list } = useStore(bookmarkStore);
  if (!list.length) return null;
  return (
    <div className="tlog-bookmarks" aria-label="Bookmarks">
      {list.map((b) => (
        <span key={b.n} className="tlog-bookmark">
          <button
            className="tlog-bookmark-go"
            onClick={() => seek(b.position)}
            title={`Play from bookmark ${b.n} (${formatDuration(b.position)})`}
            aria-label={`Play from bookmark ${b.n} (${formatDuration(b.position)})`}
          >
            <b>{b.n}</b> {formatDuration(b.position)}
          </button>
          <button className="log-remove" onClick={() => removeBookmark(b.n)} title="Remove this bookmark" aria-label={`Remove bookmark ${b.n}`}>
            ✕
          </button>
        </span>
      ))}
    </div>
  );
}

/** Marks on the position slider at each bookmark (click: play from there). Placed as a range
 *  input places its thumb: its centre travels from half a thumb in from each end. */
export function SliderBookmarks({ duration }: { duration: number }) {
  const { list } = useStore(bookmarkStore);
  if (!list.length || duration <= 0) return null;
  return (
    <div className="tlog-seek-marks">
      {list.map((b) => (
        <button
          key={b.n}
          className="tlog-seek-mark"
          style={{ left: `calc(var(--thumb) / 2 + (100% - var(--thumb)) * ${Math.min(1, b.position / duration)})` }}
          onClick={() => seek(b.position)}
          title={`Bookmark ${b.n} (${formatDuration(b.position)}): play from here`}
          aria-label={`Bookmark ${b.n}`}
        >
          {b.n}
        </button>
      ))}
    </div>
  );
}
