// "Messages" tab: vehicle STATUSTEXT plus GCS events (connects, command results), newest first.
import { useState } from "react";
import { Trans } from "@lingui/react/macro";
import { useThrottledStore } from "../../core/store";
import { messagesStore } from "../../core/telemetry";

const SEVERITY = ["EMERG", "ALERT", "CRIT", "ERROR", "WARN", "NOTICE", "INFO", "DEBUG"];

export function MessagesPanel() {
  const messages = useThrottledStore(messagesStore, 150);
  const [minSeverity, setMinSeverity] = useState(7);
  const shown = messages.filter((m) => m.severity <= minSeverity);

  return (
    <div className="messages-panel">
      <div className="panel-toolbar">
        <label>
          <Trans context="messages filter: which severities to show">Show</Trans>{" "}
          <select value={minSeverity} onChange={(e) => setMinSeverity(Number(e.target.value))}>
            <option value={7}>
              <Trans>Everything</Trans>
            </option>
            <option value={6}>
              <Trans>Info and above</Trans>
            </option>
            <option value={4}>
              <Trans>Warnings and errors</Trans>
            </option>
            <option value={3}>
              <Trans>Errors only</Trans>
            </option>
          </select>
        </label>
        <button onClick={() => messagesStore.set([])}>
          <Trans context="clear the message list">Clear</Trans>
        </button>
      </div>
      <div className="messages-list">
        {shown.length === 0 && (
          <div className="panel-empty">
            <Trans>No messages.</Trans>
          </div>
        )}
        {shown.map((m) => (
          <div key={m.id} className={`msg sev-${m.severity} src-${m.source}`}>
            <span className="msg-time">{new Date(m.time).toLocaleTimeString()}</span>
            <span className="msg-src">{m.source === "vehicle" ? `SYS${m.sysid}` : "GCS"}</span>
            <span className="msg-sev">{SEVERITY[m.severity] ?? m.severity}</span>
            <span className="msg-text">{m.text}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
