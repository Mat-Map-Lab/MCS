// The web planner's corner of the top bar, where the desktop app has its connection controls:
// what this is and where the app that flies the plan is.
import { DOWNLOAD_URL } from "../core/platform";

const SITE_URL = "https://mat-map-lab.github.io/MCS/";

export function WebPlannerBar() {
  return (
    <div className="conn web-planner-bar">
      <span className="web-planner-text" title="Plans are kept in this browser and saved to files. Reading from and writing to a vehicle needs the MCS desktop app.">
        <strong>Web planner</strong>
        <span className="muted small">Plan, open and save .mission and .waypoints files in your browser</span>
      </span>
      <a className="web-planner-link" href={DOWNLOAD_URL} target="_blank" rel="noopener" title="Download MCS for Windows to fly the plan">
        Get MCS to fly it
      </a>
      <a className="web-planner-link" href={SITE_URL} title="The MCS website">
        MCS site
      </a>
    </div>
  );
}
