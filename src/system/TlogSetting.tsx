// SYSTEM > Settings: whether a telemetry log (.tlog) is recorded for each connection, and where
// (core/tlog.ts; Rust records them, mcs_vehicle::tlog). Played back on DATA > Log Playback.
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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

  const defaultDir = "Documents\\MCS\\logs";
  const folder = info?.dir ?? "…";
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Telemetry logs</Trans>
        </h3>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={record} onChange={(e) => run(setTlogRecording(e.target.checked))} />
          <span className="system-choice-text">
            <b>
              <Trans>Record a telemetry log (.tlog) while connected</Trans>
            </b>
            <span className="muted small">
              <Trans>
                Every MAVLink message to and from the vehicle, as Mission Planner records them (either program plays the other's logs). Each connection gets its
                own file, named by the time it started, filed under the vehicle type and system id (e.g. <code>QUADROTOR\1\</code>) when the connection closes;
                a connection that heard no vehicle leaves no file. Play them back on DATA &gt; Log Playback. Applies from the next connection.
              </Trans>
            </span>
          </span>
        </label>
        <div className="system-path-row">
          <input
            type="text"
            value={draft}
            placeholder={info?.defaultDir ?? defaultDir}
            title={t`Folder for telemetry logs (empty: the default, ${defaultDir})`}
            spellCheck={false}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commitDraft}
            onKeyDown={(e) => {
              if (e.key === "Enter") commitDraft();
              if (e.key === "Escape") setDraft(saved);
            }}
          />
          <button onClick={() => browse().catch((e) => setError(String(e)))}>
            <Trans>Browse…</Trans>
          </button>
          <button onClick={useDefault} disabled={!saved} title={t`Back to ${defaultDir}`}>
            <Trans context="button: back to the default value">Default</Trans>
          </button>
          <button
            onClick={() =>
              info && revealItemInDir(recording ?? info.dir).catch(() => setError(t`the folder doesn't exist yet (it is made with the first log)`))
            }
            disabled={!info}
          >
            <Trans context="button: show the folder">Show</Trans>
          </button>
        </div>
      </div>
      {error ? (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      ) : (
        <div className="system-status">
          {recording ? (
            <div className="good">
              ✓ <Trans>Recording now: {recording}</Trans>
            </div>
          ) : (
            <div className="muted">{record ? t`Logs go to ${folder}` : t`Not recording.`}</div>
          )}
        </div>
      )}
    </section>
  );
}
