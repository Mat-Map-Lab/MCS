// The flight log open, in the top bar: one for every log panel (Log Graph, Log Map, Log Messages…, on
// any screen), on every screen. Its name, or "No log"; its menu opens one (a file, a recent one, one
// downloaded from the vehicle) or closes it, with the log's details (logReview/LogReview.tsx
// LogMenu, loaded when first opened). Desktop only: the browser builds read no log files. Loaded at
// startup (the top bar): keep it small.
import { useEffect, useRef, useState } from "react";
import { lazyRetry } from "../core/lazyRetry";
import { useStore } from "../core/store";
import { docStore } from "../logReview/reviewStore";

const LogMenu = lazyRetry(() => import("../logReview/LogReview").then((m) => m.LogMenu)).component;
const VehicleLogsWindow = lazyRetry(() => import("../vehicle/VehicleLogsButton").then((m) => m.VehicleLogsWindow)).component;

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export function LogChip() {
  const { summary, opening, error } = useStore(docStore);
  const [open, setOpen] = useState(false);
  /** The download window's document, while it is open. */
  const [download, setDownload] = useState<Document | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);

  const downloadWindow = download && <VehicleLogsWindow doc={download} onClose={() => setDownload(null)} />;
  const label = opening ? `Opening ${fileName(opening)}…` : summary ? fileName(summary.path) : "No log";
  return (
    <div className="log-chip" ref={ref}>
      <button
        className={`log-chip-button${summary ? " open" : ""}${error ? " bad" : ""}`}
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-label="Flight log"
        title={summary ? `${summary.path}\nThe log every log panel shows: open another, or close it` : "Open a flight log (.bin or .tlog) for the log panels"}
      >
        <span className="log-chip-kind">LOG</span>
        <span className="log-chip-name">{label}</span>
        <span aria-hidden>▾</span>
      </button>
      {open && (
        <div className="settings-menu log-chip-menu">
          <LogMenu done={() => setOpen(false)} onDownload={setDownload} />
        </div>
      )}
      {downloadWindow}
    </div>
  );
}
