// A web browser showing another PC's MCS (core/platform REMOTE): in the top bar, before the
// connection controls, which MCS this is, what the browser may do there, and whether it still
// hears it. The bridge (bridge.ts) keeps that state on window.__MCS_REMOTE__.
import { useEffect, useState } from "react";
import type { RemoteState } from "./bridge";

const remoteState = () => (window as unknown as { __MCS_REMOTE__?: RemoteState }).__MCS_REMOTE__;

export function RemoteBar() {
  const state = remoteState();
  const [, rerender] = useState(0);
  useEffect(() => {
    if (!state) return;
    const f = () => rerender((n) => n + 1);
    state.onChange.add(f);
    return () => void state.onChange.delete(f);
  }, [state]);
  if (!state) return null;
  const s = state.session;
  const control = s?.access === "control";
  const status = state.ended
    ? { text: "Disconnected by the MCS PC", cls: "bad" }
    : state.online
      ? { text: control ? "Full control" : "Monitor only", cls: control ? "control" : "" }
      : { text: "Reconnecting…", cls: "bad" };
  return (
    <div
      className="conn web-planner-bar remote-bar"
      title={
        control
          ? "This browser runs MCS on that PC: what you do here (arming, modes, missions, parameters) happens there. MCS's own settings are set on that PC."
          : "This browser shows MCS on that PC. It can't command the vehicle: SYSTEM > GCS Relay on that PC gives it full control."
      }
    >
      <span className="web-planner-text">
        <strong>MCS{s?.pc ? ` on ${s.pc}` : ""}</strong>
        <span className={`small remote-bar-status ${status.cls}`}>{status.text}</span>
      </span>
      {state.ended ? (
        <button onClick={() => location.reload()}>Pair again</button>
      ) : (
        <button title="Sign this browser out: it needs the pairing code again" onClick={() => void state.leave()}>
          Sign out
        </button>
      )}
    </div>
  );
}
