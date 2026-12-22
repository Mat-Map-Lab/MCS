// The web planner's corner of the top bar, where the desktop app has its connection controls:
// what this is and where the app that flies the plan is.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { DOWNLOAD_URL } from "../core/platform";

const SITE_URL = "https://mat-map-lab.github.io/MCS/";

export function WebPlannerBar() {
  return (
    <div className="conn web-planner-bar">
      <span
        className="web-planner-text"
        title={t`Plans are kept in this browser and saved to files. Reading from and writing to a vehicle needs the MCS desktop app.`}
      >
        <strong>
          <Trans>Web planner</Trans>
        </strong>
        <span className="muted small">
          <Trans>Plan, open and save .mission and .waypoints files in your browser</Trans>
        </span>
      </span>
      <a className="web-planner-link" href={DOWNLOAD_URL} target="_blank" rel="noopener" title={t`Download MCS for Windows to fly the plan`}>
        <Trans>Get MCS to fly it</Trans>
      </a>
      <a className="web-planner-link" href={SITE_URL} title={t`The MCS website`}>
        <Trans>MCS site</Trans>
      </a>
    </div>
  );
}
