// A web browser showing another PC's MCS (core/platform REMOTE): in the top bar, before the
// connection controls, which MCS this is, what the browser may do there, and whether it still
// hears it. The bridge (bridge.ts) keeps that state on window.__MCS_REMOTE__.
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
  const pc = s?.pc;
  const control = s?.access === "control";
  const status = state.ended
    ? { text: t`Disconnected by the MCS PC`, cls: "bad" }
    : state.online
      ? { text: control ? t`Full control` : t`Monitor only`, cls: control ? "control" : "" }
      : { text: t`Reconnecting…`, cls: "bad" };
  return (
    <div
      className="conn web-planner-bar remote-bar"
      title={
        control
          ? t`This browser runs MCS on that PC: what you do here (arming, modes, missions, parameters) happens there. MCS's own settings are set on that PC.`
          : t`This browser shows MCS on that PC. It can't command the vehicle: SETTINGS > GCS Relay on that PC gives it full control.`
      }
    >
      <span className="web-planner-text">
        <strong>{pc ? t`MCS on ${pc}` : "MCS"}</strong>
        <span className={`small remote-bar-status ${status.cls}`}>{status.text}</span>
      </span>
      {state.ended ? (
        <button onClick={() => location.reload()}>
          <Trans>Pair again</Trans>
        </button>
      ) : (
        <button title={t`Sign this browser out: it needs the pairing code again`} onClick={() => void state.leave()}>
          <Trans>Sign out</Trans>
        </button>
      )}
    </div>
  );
}
