// SYSTEM > Settings: whether a telemetry log (.tlog) is recorded for each connection, and where
// (core/tlog.ts; Rust records them, mcs_vehicle::tlog). Played back on DATA > Telemetry Logs.
import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { TLOG_DIR_KEY, TLOG_RECORD_DEFAULT, TLOG_RECORD_KEY, setTlogDir, setTlogRecording, tlogFolderStore, tlogStore } from "../core/tlog";
import "./system.css";

export function TlogSetting() {
  const [record] = useSetting(TLOG_RECORD_KEY, TLOG_RECORD_DEFAULT);
  const [saved] = useSetting(TLOG_DIR_KEY, "");
  const info = useStore(tlogFolderStore);
  const recording = useStore(tlogStore).recording;
  const [draft, setDraft] = useState(saved);
  const [error, setError] = useState<string | null>(null);

  const run = (p: Promise<unknown>) => {
    setError(null);
    p.catch((e) => setError(String(e)));
  };
  const commitDraft = () => {
    if (draft.trim() !== saved.trim()) run(setTlogDir(draft));
  };
  const browse = async () => {
    const dir = await open({ directory: true, multiple: false, defaultPath: info?.dir });
    if (typeof dir === "string") {
      setDraft(dir);
      run(setTlogDir(dir));
    }
  };
  const useDefault = () => {
    setDraft("");
    run(setTlogDir(""));
  };

  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Telemetry logs</h3>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={record} onChange={(e) => run(setTlogRecording(e.target.checked))} />
          <span className="system-choice-text">
            <b>Record a telemetry log (.tlog) while connected</b>
            <span className="muted small">
              Every MAVLink message to and from the vehicle, as Mission Planner records them (either program plays the
              other's logs). Each connection gets its own file, named by the time it started, filed under the vehicle
              type and system id (e.g. <code>QUADROTOR\1\</code>) when the connection closes; a connection that heard no
              vehicle leaves no file. Play them back on DATA &gt; Telemetry Logs. Applies from the next connection.
            </span>
          </span>
        </label>
        <div className="system-path-row">
          <input
            type="text"
            value={draft}
            placeholder={info?.defaultDir ?? "Documents\\MCS\\logs"}
            title="Folder for telemetry logs (empty: the default, Documents\MCS\logs)"
            spellCheck={false}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commitDraft}
            onKeyDown={(e) => {
              if (e.key === "Enter") commitDraft();
              if (e.key === "Escape") setDraft(saved);
            }}
          />
          <button onClick={() => browse().catch((e) => setError(String(e)))}>Browse…</button>
          <button onClick={useDefault} disabled={!saved} title="Back to Documents\MCS\logs">
            Default
          </button>
          <button
            onClick={() => info && revealItemInDir(recording ?? info.dir).catch(() => setError("the folder doesn't exist yet (it is made with the first log)"))}
            disabled={!info}
          >
            Show
          </button>
        </div>
      </div>
      {error ? (
        <div className="system-status bad">Could not change it: {error}</div>
      ) : (
        <div className="system-status">
          {recording ? (
            <div className="good">✓ Recording now: {recording}</div>
          ) : (
            <div className="muted">{record ? `Logs go to ${info?.dir ?? "…"}` : "Not recording."}</div>
          )}
        </div>
      )}
    </section>
  );
}
