// "System Log" panel (Debug column of the add-panel menu): what MCS's Rust side logged (link,
// tiles, terrain, SITL, panics) and errors from the UI, live. Also in %LOCALAPPDATA%\MCS\mcs.log.
// Report an Issue (⚙ menu) attaches the end of the same log.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import { useStore } from "../../core/store";
import type { LogLevel } from "../../core/types";
import { toast } from "../../shell/toast";
import { LEVELS, atLeast, lineText, logLinesStore, timeText, useSystemLogPolling } from "./logStore";

const levelLabel = (l: LogLevel): string =>
  ({
    error: t({ message: "Error", context: "log level" }),
    warn: t({ message: "Warning", context: "log level" }),
    info: t({ message: "Info", context: "log level" }),
    debug: t({ message: "Debug", context: "log level" }),
    trace: t({ message: "Trace", context: "log level" }),
  })[l];

export function SystemLogPanel() {
  useSystemLogPolling();
  const lines = useStore(logLinesStore);
  const [min, setMin] = useSetting<LogLevel>("debug.log.level", "info");
  const [filter, setFilter] = useState("");
  // "Clear" hides what is there now (the log itself keeps it, for reports).
  const [clearedAt, setClearedAt] = useState(0);
  const [follow, setFollow] = useState(true);
  const [logFile, setLogFile] = useState<string | null>(null);
  const body = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api.debugInfo().then(
      (d) => setLogFile(d.logFile),
      () => {},
    );
  }, []);

  const shown = useMemo(() => {
    const f = filter.trim().toLowerCase();
    return lines.filter((l) => l.seq > clearedAt && atLeast(l.level, min) && (!f || `${l.target} ${l.text}`.toLowerCase().includes(f)));
  }, [lines, min, filter, clearedAt]);

  // Keep the newest line in view while following; scrolling up stops following.
  useLayoutEffect(() => {
    if (follow && body.current) body.current.scrollTop = body.current.scrollHeight;
  }, [shown, follow]);
  const onScroll = () => {
    const el = body.current;
    if (el) setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
  };

  /** `doc`: the panel's window (it may be popped out), for the toast. */
  const copy = (doc: Document) => {
    navigator.clipboard?.writeText(shown.map(lineText).join("\n")).then(
      () => toast(plural(shown.length, { one: "Copied # line", other: "Copied # lines" }), { severity: "info", doc }),
      () => toast(t`Could not copy`, { doc }),
    );
  };

  return (
    <div className="system-log">
      <div className="panel-toolbar">
        <select value={min} onChange={(e) => setMin(e.target.value as LogLevel)} title={t`Lowest level shown: it and everything more serious`}>
          {LEVELS.map((l) => (
            <option key={l} value={l}>
              {levelLabel(l)}
            </option>
          ))}
        </select>
        <input className="system-log-filter" placeholder={t`Filter…`} value={filter} onChange={(e) => setFilter(e.target.value)} />
        <button onClick={(e) => copy(e.currentTarget.ownerDocument)} disabled={!shown.length}>
          <Trans>Copy</Trans>
        </button>
        <button onClick={() => setClearedAt(lines.length ? lines[lines.length - 1].seq : 0)} title={t`Hide the lines shown now (they stay in the log file)`}>
          <Trans context="hide the log lines shown">Clear</Trans>
        </button>
        {logFile && (
          <button
            onClick={(e) => {
              const doc = e.currentTarget.ownerDocument;
              revealItemInDir(logFile).catch(() => toast(t`Could not open the folder`, { doc }));
            }}
            title={logFile}
          >
            <Trans>Show file</Trans>
          </button>
        )}
        <span className="system-log-count muted small" title={t`Lines shown / kept (the last 2000; MCS_LOG=debug for more detail)`}>
          {shown.length} / {lines.length}
        </span>
      </div>
      <div className="system-log-lines" ref={body} onScroll={onScroll}>
        {shown.length === 0 ? (
          <div className="panel-empty">{lines.length ? t`No lines match.` : t`Nothing logged yet.`}</div>
        ) : (
          shown.map((l) => (
            <div key={l.seq} className={`system-log-line level-${l.level}`}>
              <span className="system-log-time">{timeText(l.timeMs)}</span>
              <span className="system-log-level">{l.level.toUpperCase()}</span>
              <span className="system-log-target">{l.target}</span>
              <span className="system-log-text">{l.text}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
