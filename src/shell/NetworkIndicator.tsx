// The network status in the top bar (RFC #148): Online, Mirrors only, Offline or No connection,
// with Metered or the policy's lock under it. A click opens the state's choice (the same editor as
// SYSTEM > Online services) unless the policy locks it. Also the question asked when a group set
// to Ask first, or a large download on a metered connection, needs the network (NetworkAsk).
import { useEffect, useRef, useState } from "react";
import { STATE_LABELS, answerAsk, netAskStore, networkStore } from "../core/network";
import { useStore } from "../core/store";
import { openSystemPage } from "./navigation";
import { NetworkStateChoice } from "../system/netSettings";

export function NetworkIndicator() {
  const status = useStore(networkStore);
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);
  if (!status) return null;
  const noConnection = status.noConnection && status.state !== "off";
  const label = noConnection ? "No connection" : STATE_LABELS[status.state];
  const kind = noConnection ? "bad" : status.state === "online" ? "on" : status.state === "off" ? "off" : "mirrors";
  const note = status.locked ? "🔒" : status.metered ? "metered" : "";
  const title =
    (noConnection ? "Requests are failing: the network seems down. " : `Network: ${label}. `) +
    (status.locked ? "Set by your organization's policy. " : "Click to change. ") +
    (status.metered ? "The connection is metered: large downloads ask first. " : "") +
    "Vehicle links are never affected.";
  return (
    <div className="net-indicator settings" ref={ref}>
      <button className={`net-button ${kind}`} onClick={() => setOpen(!open)} title={title} aria-label={title}>
        <span className="net-dot" aria-hidden />
        <span className="net-label">{label}</span>
        <span className="net-note">{note}</span>
      </button>
      {open && (
        <div className="settings-menu net-menu">
          <div className="settings-title">Network</div>
          <NetworkStateChoice onChanged={() => setOpen(false)} />
          <hr />
          <button
            className="settings-item"
            onClick={() => {
              openSystemPage("net");
              setOpen(false);
            }}
          >
            Online services…
          </button>
        </div>
      )}
    </div>
  );
}

const ASK_TEXT = {
  ask: (label: string) => `MCS wants to download from ${label}.`,
  metered: (label: string) => `The connection is metered. Download from ${label} on it?`,
};

/** The first question waiting, as a small modal in the main window. */
export function NetworkAsk() {
  const asks = useStore(netAskStore);
  const ask = asks[0];
  if (!ask) return null;
  const answer = (a: "allow" | "justThisOnce" | "notNow") => void answerAsk(ask, a).catch((e) => console.error("network answer failed", e));
  return (
    <div className="modal-backdrop">
      <div className="modal confirm-dialog" role="alertdialog" aria-label="Download?">
        <h3>{ask.metered ? ASK_TEXT.metered(ask.label) : ASK_TEXT.ask(ask.label)}</h3>
        <p className="muted small">
          {ask.metered
            ? "Large downloads (simulators, firmware, radar loops) ask first on a metered connection."
            : "Its setting is Ask first (SETTINGS > Online services)."}
        </p>
        <div className="confirm-dialog-buttons">
          {!ask.metered && (
            <button onClick={() => answer("allow")} title="Turn it On: not asked again">
              Allow
            </button>
          )}
          <button onClick={() => answer("justThisOnce")} title="Allowed until MCS closes">
            {ask.metered ? "Download" : "Just this once"}
          </button>
          <button onClick={() => answer("notNow")} title="Not asked again until MCS closes">
            Not now
          </button>
        </div>
      </div>
    </div>
  );
}
