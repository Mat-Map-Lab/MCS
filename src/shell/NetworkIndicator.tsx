// The network status in the top bar (RFC #148): Online, Mirrors only, Offline or No connection,
// with Metered or the policy's lock under it. A click opens the state's choice (the same editor as
// SYSTEM > Online services) unless the policy locks it. Also the question asked when a group set
// to Ask first, or a large download on a metered connection, needs the network (NetworkAsk).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
  const label = noConnection ? t`No connection` : STATE_LABELS[status.state];
  const kind = noConnection ? "bad" : status.state === "online" ? "on" : status.state === "off" ? "off" : "mirrors";
  const note = status.locked ? "🔒" : status.metered ? t`metered` : "";
  const title =
    (noConnection ? t`Requests are failing: the network seems down.` : t`Network: ${label}.`) +
    " " +
    (status.locked ? t`Set by your organization's policy.` : t`Click to change.`) +
    " " +
    (status.metered ? t`The connection is metered: large downloads ask first.` + " " : "") +
    t`Vehicle links are never affected.`;
  return (
    <div className="net-indicator settings" ref={ref}>
      <button className={`net-button ${kind}`} onClick={() => setOpen(!open)} title={title} aria-label={title}>
        <span className="net-dot" aria-hidden />
        <span className="net-label">{label}</span>
        <span className="net-note">{note}</span>
      </button>
      {open && (
        <div className="settings-menu net-menu">
          <div className="settings-title">
            <Trans>Network</Trans>
          </div>
          <NetworkStateChoice onChanged={() => setOpen(false)} />
          <hr />
          <button
            className="settings-item"
            onClick={() => {
              openSystemPage("net");
              setOpen(false);
            }}
          >
            <Trans>Online services…</Trans>
          </button>
        </div>
      )}
    </div>
  );
}

const ASK_TEXT = {
  ask: (label: string) => t`MCS wants to download from ${label}.`,
  metered: (label: string) => t`The connection is metered. Download from ${label} on it?`,
};

/** The first question waiting, as a small modal in the main window. */
export function NetworkAsk() {
  const asks = useStore(netAskStore);
  const ask = asks[0];
  if (!ask) return null;
  const answer = (a: "allow" | "justThisOnce" | "notNow") => void answerAsk(ask, a).catch((e) => console.error("network answer failed", e));
  return (
    <div className="modal-backdrop">
      <div className="modal confirm-dialog" role="alertdialog" aria-label={t`Download?`}>
        <h3>{ask.metered ? ASK_TEXT.metered(ask.label) : ASK_TEXT.ask(ask.label)}</h3>
        <p className="muted small">
          {ask.metered
            ? t`Large downloads (simulators, firmware, radar loops) ask first on a metered connection.`
            : t`Its setting is Ask first (SETTINGS > Online services).`}
        </p>
        <div className="confirm-dialog-buttons">
          {!ask.metered && (
            <button onClick={() => answer("allow")} title={t`Turn it On: not asked again`}>
              <Trans>Allow</Trans>
            </button>
          )}
          <button onClick={() => answer("justThisOnce")} title={t`Allowed until MCS closes`}>
            {ask.metered ? t`Download` : t`Just this once`}
          </button>
          <button onClick={() => answer("notNow")} title={t`Not asked again until MCS closes`}>
            <Trans>Not now</Trans>
          </button>
        </div>
      </div>
    </div>
  );
}
