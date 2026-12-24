// DATA "Log Playback" tab (Mission Planner calls it Telemetry Logs): play back a .tlog, or an
// onboard log (ArduPilot's .bin or PX4's .ulg, turned into the telemetry the vehicle would have
// sent), as if the vehicle were connected (every panel shows the recorded flight; nothing is sent), with play /
// pause, back to the start, back 10 s, speed, bookmarks and a position slider, whether logic
// functions pause meanwhile (PlaybackControls.tsx); and what is being recorded now. With no log
// playing it shows the same start screen as Log Graph (logReview/LogStart.tsx: Open log…,
// Download via MAVLink…, Logs folder, the logs opened last); while one plays, the same tools sit
// above the player. A log opened here plays and opens on REVIEW too, and one opened there is
// loaded here, paused (logReview/reviewStore.ts). A log is a link (core/tlog.ts): Stop, or
// DISCONNECT in the connection bar, ends it; a live vehicle link is never replaced by a log.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useState } from "react";
import { useThrottledStore } from "../../core/store";
import { linkStore, logMessage } from "../../core/telemetry";
import { seekPlayback } from "../../core/openLog";
import { logName, playLog, tlogStore } from "../../core/tlog";
import type { PlaybackStatus } from "../../core/types";
import { openLog, openLogForBoth } from "../../logReview/reviewStore";
import { LogStart, LogTools, RecordingStatus, type OpenLogFn } from "../../logReview/LogStart";
import { BookmarkList, PlaybackBar, SliderBookmarks } from "./PlaybackControls";
import "./tlog.css";
import { toast } from "../../shell/toast";

/** Open a log here: play it (and open it on REVIEW); connected to a vehicle, only open it there
 *  (a log never replaces the vehicle link). */
const playAndOpen: OpenLogFn = async (path, doc) => {
  const link = linkStore.get();
  if (link.connected && !link.playback) return openLogForBoth(path);
  try {
    await playLog(path);
    // On REVIEW as well, ready to look at (a log it can't read only says so there).
    void openLog(path);
  } catch (err) {
    const name = logName(path);
    const error = String(err);
    const text = t`Could not play ${name}: ${error}`;
    logMessage(text, 3);
    toast(text, { doc });
  }
};

export function TlogPanel() {
  const tlog = useThrottledStore(tlogStore, 100);
  if (!tlog.playback) return <LogStart open={playAndOpen} />;
  return (
    <div className="tlog-panel">
      <div className="tlog-row">
        <LogTools open={playAndOpen} />
        <RecordingStatus className="tlog-recording" />
      </div>
      <Player p={tlog.playback} />
    </div>
  );
}

/** When the log was recorded and how many messages it holds. */
function recordedText(when: string, count: number): string {
  const messages = count.toLocaleString();
  return plural(count, { one: `recorded ${when} · ${messages} message`, other: `recorded ${when} · ${messages} messages` });
}

function Player({ p }: { p: PlaybackStatus }) {
  // The slider's position while it is dragged (sent on release: each seek rebuilds the state).
  const [dragging, setDragging] = useState<number | null>(null);
  const position = dragging ?? p.position;
  const commit = () => {
    if (dragging === null) return;
    seekPlayback(dragging).catch((err) => {
      const error = String(err);
      toast(t`Could not move in the log: ${error}`);
    });
    setDragging(null);
  };

  return (
    <div className="tlog-player">
      <div className="tlog-file" title={p.path}>
        <b>{logName(p.path)}</b>
        <span className="muted small"> {recordedText(new Date(p.startTime).toLocaleString(), p.messages)}</span>
      </div>
      <PlaybackBar p={p} dragging={dragging} />
      <div className="tlog-seek-wrap">
        <SliderBookmarks path={p.path} duration={p.duration} />
        <input
          className="tlog-seek"
          type="range"
          min={0}
          max={Math.max(p.duration, 0.001)}
          step={0.1}
          value={Math.min(position, p.duration)}
          onChange={(e) => setDragging(Number(e.target.value))}
          onPointerUp={commit}
          onKeyUp={commit}
          onBlur={commit}
          aria-label={t`Position in the log`}
          title={t`Drag to move in the log`}
        />
      </div>
      <BookmarkList path={p.path} />
      {p.ended && (
        <div className="muted small">
          <Trans>End of the log. Play starts it over; drag the slider to see another moment.</Trans>
        </div>
      )}
    </div>
  );
}
