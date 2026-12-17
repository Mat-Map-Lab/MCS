// DATA "Telemetry Logs" tab (Mission Planner's tab of the same name): play back a .tlog, or an
// ArduPilot DataFlash log (.bin, turned into the telemetry the vehicle would have sent), as if the
// vehicle were connected (every panel shows the recorded flight; nothing is sent), with play /
// pause, back to the start, back 10 s, speed and a position slider, whether logic functions pause
// meanwhile; and what is being recorded now. A log is a link
// (core/tlog.ts): Stop, or DISCONNECT in the connection bar, ends it.
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../../core/api";
import { useStore, useThrottledStore } from "../../core/store";
import { linkStore, logMessage } from "../../core/telemetry";
import { useSetting } from "../../core/settings";
import {
  PLAYBACK_SPEEDS,
  SKIP_BACK_S,
  TLOG_PAUSE_LOGIC_DEFAULT,
  TLOG_PAUSE_LOGIC_KEY,
  formatDuration,
  logName,
  playLog,
  setLogicPause,
  tlogFolderStore,
  tlogStore,
} from "../../core/tlog";
import type { PlaybackStatus } from "../../core/types";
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
    const path = await open({
      multiple: false,
      directory: false,
      defaultPath: folder?.dir,
      filters: [
        { name: "Flight logs (.tlog, .bin)", extensions: ["tlog", "bin"] },
        { name: "Telemetry log (.tlog)", extensions: ["tlog"] },
        { name: "DataFlash log (.bin)", extensions: ["bin"] },
        { name: "All files", extensions: ["*"] },
      ],
    });
    if (typeof path !== "string") return;
    setLoading(true);
    try {
      await playLog(path);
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
            ? "Connected to a vehicle. Disconnect to play back a log."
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
  const failed = (what: string) => (err: unknown) => toast(`${what}: ${err}`);

  const [pauseLogic] = useSetting(TLOG_PAUSE_LOGIC_KEY, TLOG_PAUSE_LOGIC_DEFAULT);
  const seek = (to: number) => api.tlogSeek(Math.max(0, Math.min(to, p.duration))).catch(failed("Could not move in the log"));
  const commit = () => {
    if (dragging === null) return;
    seek(dragging);
    setDragging(null);
  };
  const playing = p.playing;

  return (
    <div className="tlog-player">
      <div className="tlog-file" title={p.path}>
        <b>{logName(p.path)}</b>
        <span className="muted small">
          {" "}
          recorded {new Date(p.startTime).toLocaleString()} · {p.messages.toLocaleString()} messages
        </span>
      </div>
      <div className="tlog-row">
        <button onClick={() => seek(0)} title="Back to the start of the log" aria-label="Back to the start">
          ⏮
        </button>
        <button onClick={() => seek(position - SKIP_BACK_S)} title={`Back ${SKIP_BACK_S} seconds`} aria-label={`Back ${SKIP_BACK_S} seconds`}>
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
      </div>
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
      {p.ended && <div className="muted small">End of the log. Play starts it over; drag the slider to see another moment.</div>}
    </div>
  );
}
