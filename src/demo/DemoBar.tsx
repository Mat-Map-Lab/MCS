// The web demo's note in the top bar, before the connection controls: the vehicle is pretend,
// that it is not the whole app (what it can't run is marked notInDemo() where it is listed), and
// where the real app is.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { DOWNLOAD_URL } from "../core/platform";

export function DemoBar() {
  return (
    <div className="conn web-planner-bar">
      <span
        className="web-planner-text"
        title={
          t`Everything here runs in your browser. The vehicle is simulated: nothing is sent anywhere.` +
          "\n" +
          t`Not every feature is in the demo: real vehicles, ArduPilot's simulator, calibrations, MAVFTP, telemetry logs, buttons and switches, logic functions, plugins, Google / Bing maps and weather radar need the desktop app. They are marked "Not available in the web demo".`
        }
      >
        <strong>
          <Trans>Web demo</Trans>
        </strong>
        <span className="muted small">
          <Trans>Simulated plane, made-up data · not every feature</Trans>
        </span>
      </span>
      <a className="web-planner-link" href={DOWNLOAD_URL} target="_blank" rel="noopener" title={t`Download MCS for Windows to fly a real vehicle`}>
        <Trans>Get MCS</Trans>
      </a>
    </div>
  );
}
