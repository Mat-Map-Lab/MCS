// DATA "Log Playback" tab (Mission Planner calls it Telemetry Logs): play back a .tlog, or an
// ArduPilot DataFlash log (.bin, turned into the telemetry the vehicle would have sent), as if the
// vehicle were connected (every panel shows the recorded flight; nothing is sent), with play /
// pause, back to the start, back 10 s, speed, bookmarks and a position slider, whether logic
// functions pause meanwhile (PlaybackControls.tsx, shared with the Log Graph tab); and what is
// being recorded now. "Download via MAVLink…" (shared with REVIEW: vehicle/VehicleLogsButton.tsx)
// fetches the connected vehicle's onboard logs. A log loaded here opens on REVIEW too, and one
// opened there is loaded here, paused (logReview/reviewStore.ts). A log is a link
// (core/tlog.ts): Stop, or DISCONNECT in the connection bar, ends it.
import { useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useStore, useThrottledStore } from "../../core/store";
import { linkStore, logMessage } from "../../core/telemetry";
import { seekPlayback } from "../../core/openLog";
import { pickLog } from "../../core/logPicker";
import { logName, playLog, tlogFolderStore, tlogStore } from "../../core/tlog";
import type { PlaybackStatus } from "../../core/types";
import { openLog } from "../../logReview/reviewStore";
import { BookmarkList, PlaybackBar, SliderBookmarks } from "./PlaybackControls";
import { VehicleLogsButton } from "../../vehicle/VehicleLogsButton";
import "./tlog.css";
import { toast } from "../../shell/toast";

export function TlogPanel() {
  const link = useStore(linkStore);
  const tlog = useThrottledStore(tlogStore, 100);
  const folder = useStore(tlogFolderStore);
  const [loading, setLoading] = useState(false);
  const live = link.connected && !link.playback;

  const load = async (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    // Opens where the last log was picked, here or on REVIEW.
    const path = await pickLog();
    if (!path) return;
    setLoading(true);
    try {
      await playLog(path);
      // On REVIEW as well, ready to look at (a .tlog or .bin it can't read only says so there).
      openLog(path);
    } catch (err) {
      logMessage(`Could not play ${logName(path)}: ${err}`, 3);
      toast(`Could not play ${logName(path)}: ${err}`, { doc });
    } finally {
      setLoading(false);
    }
  };

  const openFolder = (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    const target = tlog.recording ?? folder?.dir;
    if (target) revealItemInDir(target).catch(() => toast("Could not open the logs folder (no log recorded there yet?)", { doc }));
  };

  return (
    <div className="tlog-panel">
      <div className="tlog-row">
        <button
          className="primary"
          onClick={load}
          disabled={loading || live}
          title={
            live
              ? "Disconnect from the vehicle first: a log is played instead of the vehicle link"
              : "Play back a telemetry log (.tlog, from MCS or Mission Planner) or the vehicle's DataFlash log (.bin): every panel shows the recorded flight"
          }
        >
          <span className="size-stack">
            <span className={loading ? "size-hidden" : ""}>Load Log…</span>
            <span className={loading ? "" : "size-hidden"}>Reading…</span>
          </span>
        </button>
        <VehicleLogsButton />
        <button onClick={openFolder} disabled={!folder} title={folder ? `Show the logs folder: ${folder.dir}` : ""}>
          Logs folder
        </button>
        <span className="tlog-recording muted small" title={tlog.recording ?? ""}>
          {tlog.recording ? (
            <>
              <span className="tlog-rec-dot">●</span> Recording {logName(tlog.recording)}
            </>
          ) : folder && !folder.recording ? (
            "Not recording logs (SETTINGS > General)"
          ) : link.connected && !link.playback ? (
            "Not recording this connection"
          ) : (
            "A log is recorded while a vehicle is connected"
          )}
        </span>
      </div>
      {tlog.playback ? (
        <Player p={tlog.playback} />
      ) : (
        <div className="panel-empty">
          {live
            ? "Connected to a vehicle: its onboard logs can be downloaded. Disconnect to play back a log."
            : "Load a telemetry log to watch a recorded flight. The HUD, maps, mission, parameters and messages show it as it was; nothing is sent to any vehicle."}
        </div>
      )}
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
