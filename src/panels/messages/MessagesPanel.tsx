// "Messages" tab: vehicle STATUSTEXT plus GCS events (connects, command results), newest first.
import { useState } from "react";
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
          Show{" "}
          <select value={minSeverity} onChange={(e) => setMinSeverity(Number(e.target.value))}>
            <option value={7}>Everything</option>
            <option value={6}>Info and above</option>
            <option value={4}>Warnings and errors</option>
            <option value={3}>Errors only</option>
          </select>
        </label>
        <button onClick={() => messagesStore.set([])}>Clear</button>
      </div>
      <div className="messages-list">
        {shown.length === 0 && <div className="panel-empty">No messages.</div>}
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
