// The controls of the log playing (Log Playback, panels/tlog/TlogPanel.tsx): back to the start,
// back 10 s, play / pause, speed, the time, a bookmark of the moment shown, Stop, whether logic
// functions pause, whether the HUD smooths the playback; the log's bookmarks (click: play from
// there). Log Playback adds the position slider, with the bookmarks marked on it. The Log Graph
// and the Log Map have no controls of their own: they are the timeline, and their right-click
// menu plays from a moment or bookmarks it (logReview/BookmarkMenu.tsx).
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import { useStore } from "../../core/store";
import { addPlaybackBookmark, bookmarkStore, bookmarksOf, playFrom, playbackOf, removeBookmark, seekPlayback, shownPosition } from "../../core/openLog";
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
} from "../../core/tlog";
import type { PlaybackStatus } from "../../core/types";
import { toast } from "../../shell/toast";
import "./tlog.css";

/** A toast for a failed action: `message` gets the error's text. */
const failed = (message: (error: string) => string) => (err: unknown) => toast(message(String(err)));
const seek = (to: number) => seekPlayback(to).catch(failed((error) => t`Could not move in the log: ${error}`));

/** The buttons. `dragging`: the slider's position while it is dragged. */
export function PlaybackBar({ p, dragging = null }: { p: PlaybackStatus; dragging?: number | null }) {
  const [pauseLogic] = useSetting(TLOG_PAUSE_LOGIC_KEY, TLOG_PAUSE_LOGIC_DEFAULT);
  const [smooth, setSmooth] = useSetting(TLOG_SMOOTH_KEY, TLOG_SMOOTH_DEFAULT);
  const playing = p.playing;
  const position = dragging ?? p.position;
  const back = plural(SKIP_BACK_S, { one: "Back # second", other: "Back # seconds" });
  return (
    <div className="tlog-row">
      <button onClick={() => seek(0)} title={t`Back to the start of the log`} aria-label={t`Back to the start`}>
        ⏮
      </button>
      <button
        // From the moment shown now, not the time on the button row (a few times a second).
        onClick={() => seek((dragging ?? shownPosition(p)) - SKIP_BACK_S)}
        title={back}
        aria-label={back}
      >
        ⟲ {SKIP_BACK_S} s
      </button>
      <button
        className={`tlog-play${playing ? " active" : ""}`}
        onClick={() => api.tlogSetPlaying(!playing).catch(failed((error) => t`Could not play / pause: ${error}`))}
        title={playing ? t`Pause` : p.ended ? t`Play again from the start` : t`Play`}
      >
        <span className="size-stack">
          <span className={playing ? "" : "size-hidden"}>
            ⏸ <Trans>Pause</Trans>
          </span>
          <span className={playing ? "size-hidden" : ""}>
            ▶ <Trans>Play</Trans>
          </span>
        </span>
      </button>
      <label className="tlog-speed" title={t`Playback speed (1× = as recorded)`}>
        <Trans context="playback speed">Speed</Trans>
        <select value={p.speed} onChange={(e) => api.tlogSetSpeed(Number(e.target.value)).catch(failed((error) => t`Could not change the speed: ${error}`))}>
          {(PLAYBACK_SPEEDS.includes(p.speed) ? PLAYBACK_SPEEDS : [...PLAYBACK_SPEEDS, p.speed].sort((a, b) => a - b)).map((s) => (
            <option key={s} value={s}>
              {s}×
            </option>
          ))}
        </select>
      </label>
      <span className="tlog-time" title={t`Position / length of the log`}>
        {formatDuration(position)} / {formatDuration(p.duration)}
      </span>
      <button onClick={addPlaybackBookmark} title={t`Bookmark the moment shown, to come back to it (kept while this log is open on REVIEW or playing)`}>
        + <Trans context="add a bookmark">Bookmark</Trans>
      </button>
      <button onClick={() => api.disconnect().catch(failed((error) => t`Could not stop: ${error}`))} title={t`Stop playing this log (as DISCONNECT does)`}>
        ■ <Trans context="stop playing the log">Stop</Trans>
      </button>
      <label
        className="tlog-logic"
        title={t`Logic functions don't act on the recorded flight (no questions, nothing sent, no sounds or HUD texts from them). Untick to watch them run on the log as they would live; vehicle commands are still never sent.`}
      >
        <input
          type="checkbox"
          checked={pauseLogic}
          onChange={(e) => setLogicPause(e.target.checked).catch(failed((error) => t`Could not change it: ${error}`))}
        />{" "}
        <Trans>Pause logic functions</Trans>
      </label>
      <label
        className="tlog-logic"
        title={t`The HUD glides between the logged values of the attitude (horizon, heading) and the flight path marker, instead of stepping at each one. Untick to see each value as logged.`}
      >
        <input type="checkbox" checked={smooth} onChange={(e) => setSmooth(e.target.checked)} /> <Trans>Smooth playback</Trans>
      </label>
    </div>
  );
}

/** Go to a bookmark of log `path`: the player moves there if it has the log, else the log plays
 *  from there (not while a vehicle is connected: `onShow` still shows the moment). */
function goTo(path: string, time: number, onShow?: (time: number) => void) {
  onShow?.(time);
  const go = playbackOf(path) ? seekPlayback(time) : playFrom(path, time);
  const name = logName(path);
  go.catch(failed((error) => t`Could not play ${name}: ${error}`));
}

/** Log `path`'s bookmarks, in time order: click one to play from there, ✕ to remove it. */
export function BookmarkList({ path, onShow }: { path: string; onShow?: (time: number) => void }) {
  useStore(bookmarkStore);
  const list = bookmarksOf(path);
  if (!list.length) return null;
  return (
    <div className="tlog-bookmarks" aria-label={t`Bookmarks`}>
      {list.map((b) => {
        const n = b.n;
        const at = formatDuration(b.time);
        const playFromIt = t`Play from bookmark ${n} (${at})`;
        return (
          <span key={b.n} className="tlog-bookmark">
            <button className="tlog-bookmark-go" onClick={() => goTo(path, b.time, onShow)} title={playFromIt} aria-label={playFromIt}>
              <b>{b.n}</b> {at}
            </button>
            <button className="log-remove" onClick={() => removeBookmark(path, b.n)} title={t`Remove this bookmark`} aria-label={t`Remove bookmark ${n}`}>
              ✕
            </button>
          </span>
        );
      })}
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
      {list.map((b) => {
        const n = b.n;
        const at = formatDuration(b.time);
        return (
          <button
            key={b.n}
            className="tlog-seek-mark"
            style={{ left: `calc(var(--thumb) / 2 + (100% - var(--thumb)) * ${Math.min(1, b.time / duration)})` }}
            onClick={() => seek(b.time)}
            title={t`Bookmark ${n} (${at}): play from here`}
            aria-label={t`Bookmark ${n}`}
          >
            {b.n}
          </button>
        );
      })}
    </div>
  );
}
