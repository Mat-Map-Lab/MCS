// The web demo's note in the top bar, before the connection controls: the vehicle is pretend,
// and where the real app is.
import { DOWNLOAD_URL } from "../core/platform";

export function DemoBar() {
  return (
    <div className="conn web-planner-bar">
      <span className="web-planner-text" title="Everything here runs in your browser. The vehicle is simulated: nothing is sent anywhere.">
        <strong>Web demo</strong>
        <span className="muted small">Simulated plane, made-up data</span>
      </span>
      <a className="web-planner-link" href={DOWNLOAD_URL} target="_blank" rel="noopener" title="Download MCS for Windows to fly a real vehicle">
        Get MCS
      </a>
    </div>
  );
}
