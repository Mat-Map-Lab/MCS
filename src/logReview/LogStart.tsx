// The start screen of every log page with no log open: Log Graph (PlaybackGraph.tsx) and DATA >
// Log Playback (panels/tlog/TlogPanel.tsx) show this same component, so they offer the same
// buttons, wording and recent list. What the kinds of log are; Open log…, Download via MAVLink…
// (vehicle/VehicleLogsButton.tsx), Logs folder and what is being recorded; the logs opened last.
// Opening a log opens it on every log page (reviewStore.ts openLogForBoth); Log Playback passes
// `open` to play it straight away instead of loading it paused.
import { useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { linkStore as vehicleLinkStore } from "../core/telemetry";
import { logName, tlogFolderStore, tlogStore } from "../core/tlog";
import { dirOf, pickLog } from "../core/logPicker";
import { toast } from "../shell/toast";
import { VehicleLogsButton } from "../vehicle/VehicleLogsButton";
import { RECENT_KEY, docStore, forgetRecent, openLogForBoth } from "./reviewStore";
import "./logStart.css";

/** How a page opens a log path (default: on every log page, paused for playback). */
export type OpenLogFn = (path: string, doc: Document) => Promise<void>;

const openBoth: OpenLogFn = (path) => openLogForBoth(path);

/** Open a log picked (starting where the last one was, on any log page). */
export async function pickAndOpenLog() {
  const path = await pickLog();
  if (path) await openLogForBoth(path);
}

/** "Logs folder": shows the log being recorded, else the folder logs are recorded in. */
export function LogsFolderButton() {
  const folder = useStore(tlogFolderStore);
  const recording = useStore(tlogStore).recording;
  const show = (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    const target = recording ?? folder?.dir;
    if (target) revealItemInDir(target).catch(() => toast("Could not open the logs folder (no log recorded there yet?)", { doc }));
  };
  return (
    <button onClick={show} disabled={!folder} title={folder ? `Show the logs folder: ${folder.dir}` : ""}>
      Logs folder
    </button>
  );
}

/** What is being recorded now (or why nothing is). */
export function RecordingStatus({ className = "" }: { className?: string }) {
  const link = useStore(vehicleLinkStore);
  const folder = useStore(tlogFolderStore);
  const recording = useStore(tlogStore).recording;
  return (
    <span className={`log-recording muted small ${className}`} title={recording ?? ""}>
      {recording ? (
        <>
          <span className="log-rec-dot">●</span> Recording {logName(recording)}
        </>
      ) : folder && !folder.recording ? (
        "Not recording logs (SETTINGS > General)"
      ) : link.connected && !link.playback ? (
        "Not recording this connection"
      ) : (
        "A log is recorded while a vehicle is connected"
      )}
    </span>
  );
}

/** "Open log…": pick a log and open it with `open`; its width stays while it reads. */
export function OpenLogButton({ open = openBoth, className = "" }: { open?: OpenLogFn; className?: string }) {
  const doc = useStore(docStore);
  const [busy, setBusy] = useState(false);
  const reading = busy || !!doc.opening;
  const click = async (e: React.MouseEvent) => {
    const d = e.currentTarget.ownerDocument;
    const path = await pickLog();
    if (!path) return;
    setBusy(true);
    try {
      await open(path, d);
    } finally {
      setBusy(false);
    }
  };
  return (
    <button
      className={className}
      onClick={click}
      disabled={reading}
      title="Open a .bin (the onboard log) or a .tlog (the telemetry log MCS or Mission Planner recorded): graph it and play it back; every panel shows the recorded flight"
    >
      <span className="size-stack">
        <span className={reading ? "size-hidden" : ""} aria-hidden={reading}>
          Open log…
        </span>
        <span className={reading ? "" : "size-hidden"} aria-hidden={!reading}>
          Reading…
        </span>
      </span>
    </button>
  );
}

/** The log page's tools, on the start screen and above Log Playback's player. */
export function LogTools({ open = openBoth }: { open?: OpenLogFn }) {
  return (
    <div className="log-tools">
      <OpenLogButton open={open} className="primary" />
      <VehicleLogsButton />
      <LogsFolderButton />
    </div>
  );
}

/** What a log page shows with no log open: the kinds of log, the tools, the logs opened last. */
export function LogStart({ open = openBoth }: { open?: OpenLogFn }) {
  const folder = useStore(tlogFolderStore);
  const link = useStore(vehicleLinkStore);
  const live = link.connected && !link.playback;
  return (
    <div className="log-start">
      <div className="log-empty">
        <p>
          Open a flight log to graph it, play it back, and see its flight path, parameters and messages. The HUD, maps and other panels show the flight as it
          was; nothing is sent to any vehicle.
        </p>
        <ul className="log-kinds">
          <li>
            <b>.bin</b>: the onboard log the vehicle writes to its SD card (get it with Download via MAVLink), or from a simulator. Every field, at full rate.
          </li>
          <li>
            <b>.tlog</b>: the telemetry log MCS records of every connection, in {folder?.dir ?? "Documents\\MCS\\logs"}. What the ground station received, with
            each message&apos;s severity.
          </li>
        </ul>
        <p className="log-hint">Opened a .bin? Link the .tlog of the same flight to give its messages their severities: MCS looks for it.</p>
        {live && <p className="log-hint">Connected to a vehicle: a log opens to graph, and plays back once you disconnect.</p>}
        <LogTools open={open} />
        <RecordingStatus />
        <RecentList open={open} />
      </div>
    </div>
  );
}

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** The logs opened last, to open again. */
function RecentList({ open }: { open: OpenLogFn }) {
  const [recent] = useSetting<string[]>(RECENT_KEY, []);
  const doc = useStore(docStore);
  if (!recent.length) return null;
  return (
    <div className="log-recent">
      <h4>Recent</h4>
      {recent.map((p) => (
        <div key={p} className="log-recent-row">
          <button className="log-recent-open" onClick={(e) => void open(p, e.currentTarget.ownerDocument)} disabled={!!doc.opening} title={p}>
            <span className="log-recent-kind">{p.toLowerCase().endsWith(".tlog") ? ".tlog" : ".bin"}</span>
            <b>{fileName(p)}</b>
            <span className="log-recent-dir">{dirOf(p)}</span>
          </button>
          <button className="log-remove" onClick={() => forgetRecent(p)} title="Take it off this list (the file stays)" aria-label={`Forget ${fileName(p)}`}>
            ✕
          </button>
        </div>
      ))}
    </div>
  );
}
