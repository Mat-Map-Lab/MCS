// The web demo's note in the top bar, before the connection controls: the vehicle is pretend,
// that it is not the whole app (what it can't run is marked NOT_IN_DEMO where it is listed), and
// where the real app is.
import { DOWNLOAD_URL } from "../core/platform";

export function DemoBar() {
  return (
    <div className="conn web-planner-bar">
      <span
        className="web-planner-text"
        title={
          "Everything here runs in your browser. The vehicle is simulated: nothing is sent anywhere.\n" +
          "Not every feature is in the demo: real vehicles, ArduPilot's simulator, calibrations, MAVFTP, telemetry logs, " +
          "buttons and switches, logic functions, plugins, Google / Bing maps and weather radar need the desktop app. " +
          'They are marked "Not available in the web demo".'
        }
      >
        <strong>Web demo</strong>
        <span className="muted small">Simulated plane, made-up data · not every feature</span>
      </span>
      <a className="web-planner-link" href={DOWNLOAD_URL} target="_blank" rel="noopener" title="Download MCS for Windows to fly a real vehicle">
        Get MCS
      </a>
    </div>
  );
}
