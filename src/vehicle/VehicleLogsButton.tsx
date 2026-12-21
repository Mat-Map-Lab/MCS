// "Download via MAVLink…": the button on DATA > Log Playback and on REVIEW, and its window: the
// vehicle's onboard logs, the latest first; tick the ones wanted, download them into the logs
// folder, open one on REVIEW. The same button and window on both pages (vehicleLogs.ts has the state,
// so a download started on one shows on the other, and goes on with the window closed).
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useStore, useStoreValue } from "../core/store";
import { linkStore, selectedSysidStore, vehicleStore } from "../core/telemetry";
import { logName } from "../core/tlog";
import type { VehicleLog } from "../core/types";
import { toast } from "../shell/toast";
import { formatSize, transferRate } from "./ftpStore";
import { canOpen, cancelLogs, downloadLogs, isCurrent, listLogs, reviewLog, startVehicleLogs, vehicleLogsStore } from "./vehicleLogs";
import "./vehicleLogs.css";

/** Why logs can't be downloaded now, or null. */
function useBlocked(): string | null {
  const link = useStore(linkStore);
  const armed = useStoreValue(vehicleStore, (v) => v?.armed ?? null);
  if (!link.connected || link.playback || armed === null) return "Connect to the vehicle first";
  return armed ? "Disarm first: the vehicle sends its logs only while disarmed" : null;
}

const percent = (done: number, total: number) => (total ? Math.min(100, Math.floor((100 * done) / total)) : 0);

/** `onOpen`: who shows the window instead (the top bar's LOG menu: the window outlives the menu,
 *  VehicleLogsWindow). */
export function VehicleLogsButton({ onOpen, className }: { onOpen?: (doc: Document) => void; className?: string } = {}) {
  const [doc, setDoc] = useState<Document | null>(null);
  const { transfer } = useStore(vehicleLogsStore);
  const blocked = useBlocked();
  useEffect(startVehicleLogs, []);
  const pct = transfer ? percent(transfer.done, transfer.total) : 0;
  return (
    <>
      <button
        className={className}
        onClick={(e) => (onOpen ?? setDoc)(e.currentTarget.ownerDocument)}
        disabled={!!blocked && !transfer}
        title={
          transfer
            ? `Downloading log ${transfer.id}: ${pct}%`
            : (blocked ?? "Download the vehicle's onboard logs over the MAVLink connection (several times faster than MAVFTP)")
        }
        style={
          transfer
            ? { backgroundImage: `linear-gradient(to right, color-mix(in srgb, var(--accent) 45%, transparent) ${pct}%, transparent ${pct}%)` }
            : undefined
        }
      >
        Download via MAVLink…
      </button>
      {doc && <VehicleLogsDialog doc={doc} blocked={blocked} onClose={() => setDoc(null)} />}
    </>
  );
}

/** The download window, shown by its own owner (VehicleLogsButton's `onOpen`). */
export function VehicleLogsWindow({ doc, onClose }: { doc: Document; onClose: () => void }) {
  return <VehicleLogsDialog doc={doc} blocked={useBlocked()} onClose={onClose} />;
}

function VehicleLogsDialog({ doc, blocked, onClose }: { doc: Document; blocked: string | null; onClose: () => void }) {
  const s = useStore(vehicleLogsStore);
  const [ticked, setTicked] = useState<number[]>([]);
  const box = useRef<HTMLDivElement>(null);
  const t = s.transfer;
  const busy = s.listing || !!t;
  const logs = s.logs ?? [];
  const chosen = logs.filter((l) => ticked.includes(l.id));
  const sysid = useStore(selectedSysidStore);
  const link = useStoreValue(linkStore, (l) => l.link);

  useEffect(() => {
    const before = doc.activeElement as HTMLElement | null;
    box.current?.focus();
    return () => before?.focus?.();
  }, [doc]);

  // On opening, and when another vehicle or link is chosen meanwhile: at once, or once the listing
  // or download running ends.
  useEffect(() => {
    const now = vehicleLogsStore.get();
    if (now.transfer || now.listing || isCurrent(now)) return;
    setTicked([]);
    if (!blocked) void listLogs();
  }, [sysid, link, blocked, busy]);

  const toggle = (id: number) => setTicked((x) => (x.includes(id) ? x.filter((i) => i !== id) : [...x, id]));
  const download = async () => {
    // Oldest first when several are picked, as they were flown.
    const r = await downloadLogs([...chosen].reverse());
    const saved = vehicleLogsStore.get().saved;
    setTicked((x) => x.filter((id) => !saved[id]));
    if (r.failed.length) toast(`Not downloaded:\n${r.failed.join("\n")}`, { doc });
    else if (r.saved.length) toast(`Downloaded ${r.saved.length === 1 ? logName(r.saved[0]) : `${r.saved.length} logs`}`, { severity: "info", doc });
  };

  return createPortal(
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div
        className="modal vehicle-logs"
        role="dialog"
        aria-modal="true"
        aria-label="Download logs from the vehicle"
        ref={box}
        tabIndex={-1}
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
          // Tab and Shift+Tab go round the window, never to the app behind it.
          if (e.key === "Tab") {
            const stops = [...e.currentTarget.querySelectorAll<HTMLElement>("input:not(:disabled), button:not(:disabled)")];
            const i = stops.indexOf(e.target as HTMLElement);
            const next = e.shiftKey ? (i <= 0 ? stops.length - 1 : i - 1) : i === stops.length - 1 ? 0 : i + 1;
            e.preventDefault();
            stops[next]?.focus();
          }
        }}
      >
        <div className="modal-head vehicle-logs-head">
          Download logs from the vehicle
          <button onClick={() => void listLogs()} disabled={busy || !!blocked} title="Ask the vehicle for its logs again">
            Refresh
          </button>
        </div>
        <div className="vehicle-logs-list">
          {s.listing && <div className="panel-empty">Asking the vehicle for its logs… (a full card takes a few seconds)</div>}
          {!s.listing && s.error && <div className="panel-empty">Could not list the logs: {s.error}</div>}
          {!s.listing && !s.error && s.logs?.length === 0 && <div className="panel-empty">No logs on the vehicle.</div>}
          {!s.listing && logs.length > 0 && (
            <table>
              <thead>
                <tr>
                  <th />
                  <th>Log</th>
                  <th>Date</th>
                  <th className="num">Size</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {logs.map((l) => (
                  <LogRow
                    key={l.id}
                    log={l}
                    ticked={ticked.includes(l.id)}
                    busy={busy}
                    saved={s.saved[l.id]}
                    doc={doc}
                    onToggle={() => toggle(l.id)}
                    onOpened={onClose}
                  />
                ))}
              </tbody>
            </table>
          )}
        </div>
        <div className="vehicle-logs-progress" aria-live="polite">
          {t ? (
            <>
              <progress max={Math.max(t.total, 1)} value={t.done} aria-label="Progress" />
              <span>
                Log {t.id}
                {t.count > 1 ? ` (${t.index} of ${t.count})` : ""}: {percent(t.done, t.total)}% of {formatSize(t.total)}
                {withDot(transferRate({ ...t, path: "", direction: "download", batch: null }, performance.now()))}
              </span>
            </>
          ) : (
            <span className="muted">{blocked ?? "Saved in the logs folder, in this vehicle's own folder. You can close this window while it downloads."}</span>
          )}
        </div>
        <div className="modal-actions">
          <span className="vehicle-logs-count muted small">
            {chosen.length > 0 && `${chosen.length} selected, ${formatSize(chosen.reduce((n, l) => n + l.size, 0))}`}
          </span>
          <button className="primary" disabled={busy || !!blocked || !chosen.length} onClick={() => void download()}>
            Download
          </button>
          <button disabled={!busy} onClick={() => void cancelLogs()}>
            Cancel
          </button>
          <button onClick={onClose}>Close</button>
        </div>
      </div>
    </div>,
    doc.body,
  );
}

const withDot = (rate: string | null) => (rate ? ` · ${rate}` : "");

function LogRow(p: { log: VehicleLog; ticked: boolean; busy: boolean; saved: string | undefined; doc: Document; onToggle: () => void; onOpened: () => void }) {
  const { log, saved, doc } = p;
  const empty = log.size === 0;
  const reveal = (path: string) => revealItemInDir(path).catch(() => toast(`Could not show ${path}`, { doc }));
  return (
    <tr className={empty ? "empty" : undefined}>
      <td>
        <input type="checkbox" id={`vehicle-log-${log.id}`} aria-label={`Log ${log.id}`} checked={p.ticked} disabled={p.busy || empty} onChange={p.onToggle} />
      </td>
      <td>
        <label htmlFor={`vehicle-log-${log.id}`}>{log.id}</label>
      </td>
      <td>
        <label htmlFor={`vehicle-log-${log.id}`} title={log.timeUtc === null ? "The vehicle had no GPS time when it wrote this log" : undefined}>
          {log.timeUtc === null ? <span className="muted">unknown</span> : new Date(log.timeUtc * 1000).toLocaleString()}
        </label>
      </td>
      <td className="num">{empty ? "empty" : formatSize(log.size)}</td>
      <td className="vehicle-logs-saved">
        {saved && (
          <>
            {canOpen(saved) && (
              <button
                onClick={() => {
                  reviewLog(saved);
                  p.onOpened();
                }}
                title={`Open on REVIEW: ${saved}`}
              >
                Review
              </button>
            )}
            <button onClick={() => void reveal(saved)} title={`Show in its folder: ${saved}`}>
              Show file
            </button>
          </>
        )}
      </td>
    </tr>
  );
}
