// SYSTEM > Settings: reconnect by itself after a serial link drops (core/autoReconnect.ts).
import { useState } from "react";
import { Trans } from "@lingui/react/macro";
import { AUTO_RECONNECT_DEFAULT, AUTO_RECONNECT_KEY, setAutoReconnect } from "../core/autoReconnect";
import { useSetting } from "../core/settings";
import "./system.css";

export function AutoReconnectSetting() {
  const [on] = useSetting(AUTO_RECONNECT_KEY, AUTO_RECONNECT_DEFAULT);
  const [error, setError] = useState<string | null>(null);
  const change = (v: boolean) => {
    setError(null);
    setAutoReconnect(v).catch((e) => setError(String(e)));
  };
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Connection</Trans>
        </h3>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={on} onChange={(e) => change(e.target.checked)} />
          <span className="system-choice-text">
            <b>
              <Trans>Reconnect automatically after a USB / serial link drops</Trans>
            </b>
            <span className="muted small">
              <Trans>
                When the autopilot reboots or its cable is unplugged, MCS waits up to a minute for the same COM port to come back and connects again. Pressing
                DISCONNECT never reconnects. Network links (UDP, TCP) aren't included.
              </Trans>
            </span>
          </span>
        </label>
      </div>
      {error && (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      )}
    </section>
  );
}
