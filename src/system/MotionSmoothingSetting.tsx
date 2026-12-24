// SETTINGS > General > Motion smoothing: whether vehicles glide between telemetry messages on the
// maps and the HUD (core/motionSmoothing.ts); the only place it is edited.
import { Trans } from "@lingui/react/macro";
import { MOTION_SMOOTHING_DEFAULT, MOTION_SMOOTHING_KEY } from "../core/motionSmoothing";
import { useSetting } from "../core/settings";
import "./system.css";

export function MotionSmoothingSetting() {
  const [on, setOn] = useSetting(MOTION_SMOOTHING_KEY, MOTION_SMOOTHING_DEFAULT);
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Motion smoothing</Trans>
        </h3>
      </div>
      <div className="system-choices">
        <label className="system-choice">
          <input type="checkbox" checked={on} onChange={(e) => setOn(e.target.checked)} />
          <span className="system-choice-text">
            <b>
              <Trans>Smooth vehicle motion between telemetry messages</Trans>
            </b>
            <span className="muted small">
              <Trans>
                Vehicles on the maps (2D and 3D) and the HUD's flight path marker glide, with the position between messages estimated from the last speed and
                turn rate. Untick to see each value as reported, in steps. While a log plays, the HUD follows Smooth playback in Log Playback instead.
              </Trans>
            </span>
          </span>
        </label>
      </div>
    </section>
  );
}
