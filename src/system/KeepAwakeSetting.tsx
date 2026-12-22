// SYSTEM > Settings: keep Windows from sleeping or locking while a vehicle is connected (core/
// keepAwake.ts; Rust holds the Windows power request, mcs_vehicle::keep_awake).
import { useState } from "react";
import { Plural, Trans } from "@lingui/react/macro";
import { KEEP_AWAKE_DEFAULT, KEEP_AWAKE_KEY, setKeepAwake } from "../core/keepAwake";
import { useSetting } from "../core/settings";
import { useThrottledStore } from "../core/store";
import { snapshotStore } from "../core/telemetry";
import "./system.css";

export function KeepAwakeSetting() {
  const [on] = useSetting(KEEP_AWAKE_KEY, KEEP_AWAKE_DEFAULT);
  const connected = useThrottledStore(snapshotStore, 1000).vehicles.filter((v) => v.connected).length;
  const [error, setError] = useState<string | null>(null);
  const change = (v: boolean) => {
    setError(null);
    setKeepAwake(v).catch((e) => setError(String(e)));
  };
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Sleep and screen lock</Trans>
        </h3>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={on} onChange={(e) => change(e.target.checked)} />
          <span className="system-choice-text">
            <b>
              <Trans>Prevent Windows from sleeping/locking while a vehicle is connected</Trans>
            </b>
            <span className="muted small">
              <Trans>
                Keeps the screen on and the PC awake, so it doesn't sleep or lock for inactivity during a flight (a simulator counts as a vehicle too). Windows
                goes back to its usual sleep and lock times when the last vehicle disconnects or MCS closes. Locking it yourself (Windows+L) still works, and a
                lock time set by your organization's policy still applies.
              </Trans>
            </span>
          </span>
        </label>
      </div>
      {error ? (
        <div className="system-status bad">
          <Trans>Could not change it: {error}</Trans>
        </div>
      ) : (
        on && (
          <div className="system-status">
            {connected ? (
              <div className="good">
                ✓ <Plural value={connected} one="On now: a vehicle is connected" other="On now: # vehicles are connected" />
              </div>
            ) : (
              <div className="muted">
                <Trans>Takes effect when a vehicle connects.</Trans>
              </div>
            )}
          </div>
        )
      )}
    </section>
  );
}
