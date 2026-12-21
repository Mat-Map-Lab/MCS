// Report an Issue (⚙ menu > Report an issue…; loaded with import() when first opened): describe
// the problem, and MCS adds its version, platform, vehicle and recent system log. The report is
// shown in full before it goes anywhere: Copy puts it on the clipboard, "Open on GitHub" opens a
// new issue in the browser with it filled in (the user still submits it there). Closes on the
// backdrop, Close or Escape; what was typed is kept until MCS closes.
import { useEffect, useMemo, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { openExternal } from "../core/externalLinks";
import { api } from "../core/api";
import { createStore, useStore } from "../core/store";
import { linkStore, vehicleStore } from "../core/telemetry";
import type { DebugInfo } from "../core/types";
import { missingFeatures, webviewVersion } from "../core/webviewSupport";
import { logLinesStore, refreshSystemLog } from "../panels/debug/logStore";
import { REPO_URL } from "../shell/AboutDialog";
import { type ReportInput, newIssueUrl, reportText } from "./report";
import "./reportIssue.css";

/** Log lines attached to a report. */
const REPORT_LINES = 100;

/** What the user typed, kept while MCS runs (closing the dialog by accident loses nothing). */
const draftStore = createStore({ summary: "", whatHappened: "", steps: "", withLog: true, withCrash: true });

export function ReportIssueDialog({ onClose }: { onClose: () => void }) {
  const draft = useStore(draftStore);
  const set = (patch: Partial<typeof draft>) => draftStore.set({ ...draftStore.get(), ...patch });
  const [version, setVersion] = useState("");
  const [info, setInfo] = useState<DebugInfo | null>(null);
  const [note, setNote] = useState("");
  const lines = useStore(logLinesStore);
  const vehicle = useStore(vehicleStore);
  const link = useStore(linkStore);

  useEffect(() => {
    getVersion().then(setVersion, () => {});
    api.debugInfo().then(setInfo, () => {});
    refreshSystemLog();
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const withCrash = draft.withCrash && !!info?.crashLogTail;
  const input: ReportInput = useMemo(
    () => ({
      summary: draft.summary,
      whatHappened: draft.whatHappened,
      steps: draft.steps,
      version,
      commit: __MCS_COMMIT__,
      dirty: __MCS_DIRTY__,
      platform: [
        info?.platform,
        navigator.userAgent.match(/Windows NT [\d.]+/)?.[0],
        webviewVersion() && `WebView2 ${webviewVersion()}${missingFeatures().length ? ` (lacks ${missingFeatures().join(", ")})` : ""}`,
      ]
        .filter(Boolean)
        .join(", "),
      vehicle: vehicle
        ? `${vehicle.firmware} (sysid ${vehicle.sysid})${link.connected ? `, ${link.description}` : ""}`
        : link.connected
          ? `none seen on ${link.description}`
          : "not connected",
      log: draft.withLog ? lines.slice(-REPORT_LINES) : [],
      crashLog: withCrash ? (info?.crashLogTail ?? null) : null,
      network: info?.network,
    }),
    [draft, version, info, vehicle, link, lines, withCrash],
  );
  const text = useMemo(() => reportText(input), [input]);

  const copy = () =>
    navigator.clipboard?.writeText(text).then(
      () => true,
      () => false,
    ) ?? Promise.resolve(false);

  const openOnGitHub = async () => {
    const { url, full } = newIssueUrl(REPO_URL, input);
    if (!full && !(await copy())) {
      setNote("The report is too long for a link and could not be copied: use Copy report, then paste it on GitHub.");
      return;
    }
    openExternal(url).then(
      () =>
        setNote(
          full
            ? "Opened GitHub in your browser: check the report there and submit it."
            : "Opened GitHub; the full report is on the clipboard: paste it in the description.",
        ),
      () => setNote("Could not open the browser."),
    );
  };

  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal report-dialog" role="dialog" aria-label="Report an issue" onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-head">Report an issue</div>
        <div className="report-body">
          <div className="report-form">
            <label>
              <span>Summary</span>
              <input autoFocus value={draft.summary} onChange={(e) => set({ summary: e.target.value })} placeholder="One line: what went wrong" />
            </label>
            <label>
              <span>What happened</span>
              <textarea
                rows={4}
                value={draft.whatHappened}
                onChange={(e) => set({ whatHappened: e.target.value })}
                placeholder="What you expected, and what MCS did instead"
              />
            </label>
            <label>
              <span>Steps to reproduce</span>
              <textarea rows={4} value={draft.steps} onChange={(e) => set({ steps: e.target.value })} placeholder={"1. Connect to …\n2. Click …"} />
            </label>
            <div className="report-options">
              <label>
                <input type="checkbox" checked={draft.withLog} onChange={(e) => set({ withLog: e.target.checked })} /> Last {REPORT_LINES} system log lines
              </label>
              <label title={info?.crashLogFile ?? undefined}>
                <input type="checkbox" checked={withCrash} onChange={(e) => set({ withCrash: e.target.checked })} disabled={!info?.crashLogTail} /> End of
                crash.log
                {info && !info.crashLogTail && <span className="muted"> (none)</span>}
              </label>
            </div>
            <div className="muted small">
              Read the report before you send it: logs can hold file paths (with your user name) and connection details. Nothing is sent until you submit it on
              GitHub.
            </div>
          </div>
          <div className="report-preview">
            <div className="settings-title">Report</div>
            <pre>{text}</pre>
          </div>
        </div>
        <div className="modal-actions">
          <button onClick={() => copy().then((ok) => setNote(ok ? "Report copied." : "Could not copy."))}>Copy report</button>
          <button onClick={openOnGitHub} disabled={!draft.summary.trim()} title={draft.summary.trim() ? `New issue on ${REPO_URL}` : "Write a summary first"}>
            Open on GitHub
          </button>
          <span className="muted small report-note">{note}</span>
          <button onClick={onClose}>Close</button>
        </div>
      </div>
    </div>
  );
}
