// DATA "Log Playback" tab (Mission Planner calls it Telemetry Logs): play back a .tlog, or an
// ArduPilot DataFlash log (.bin, turned into the telemetry the vehicle would have sent), as if the
// vehicle were connected (every panel shows the recorded flight; nothing is sent), with play /
// pause, back to the start, back 10 s, speed, bookmarks and a position slider, whether logic
// functions pause meanwhile (PlaybackControls.tsx); and what is being recorded now. With no log
// playing it shows the same start screen as Log Graph (logReview/LogStart.tsx: Open log…,
// Download via MAVLink…, Logs folder, the logs opened last); while one plays, the same tools sit
// above the player. A log opened here plays and opens on REVIEW too, and one opened there is
// loaded here, paused (logReview/reviewStore.ts). A log is a link (core/tlog.ts): Stop, or
// DISCONNECT in the connection bar, ends it; a live vehicle link is never replaced by a log.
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
    // On REVIEW as well, ready to look at (a .tlog or .bin it can't read only says so there).
    void openLog(path);
  } catch (err) {
    logMessage(`Could not play ${logName(path)}: ${err}`, 3);
    toast(`Could not play ${logName(path)}: ${err}`, { doc });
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

function Player({ p }: { p: PlaybackStatus }) {
  // The slider's position while it is dragged (sent on release: each seek rebuilds the state).
  const [dragging, setDragging] = useState<number | null>(null);
  const position = dragging ?? p.position;
  const commit = () => {
    if (dragging === null) return;
    seekPlayback(dragging).catch((err) => toast(`Could not move in the log: ${err}`));
    setDragging(null);
  };

  return (
    <div className="tlog-player">
      <div className="tlog-file" title={p.path}>
        <b>{logName(p.path)}</b>
        <span className="muted small">
          {" "}
          recorded {new Date(p.startTime).toLocaleString()} · {p.messages.toLocaleString()} messages
        </span>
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
          aria-label="Position in the log"
          title="Drag to move in the log"
        />
      </div>
      <BookmarkList path={p.path} />
      {p.ended && <div className="muted small">End of the log. Play starts it over; drag the slider to see another moment.</div>}
    </div>
  );
}
