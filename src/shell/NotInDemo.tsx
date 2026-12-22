// The web demo's marks on what it lists but can't run (issue #112: the desktop app's features are
// still seen there): the tag on a SYSTEM / VEHICLE page, a setting or a module in the add-panel
// menu, and the panel shown in place of a module that needs the desktop app. Only the web demo
// shows them (core/platform.ts DEMO).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { FunctionComponent } from "react";
import { DOWNLOAD_URL, notInDemo } from "../core/platform";

/** Its tooltip, wherever the tag is (call it where it is shown: the UI's language of the moment). */
export const notInDemoTitle = () => t`Not available in the web demo: needs the MCS desktop app`;

/** The tag: the same words wherever it is. */
export function NotInDemoTag() {
  return (
    <span className="not-in-demo" title={notInDemoTitle()}>
      {notInDemo()}
    </span>
  );
}

/** The panel the web demo shows for a module it can't run: its name, the tag, where the app is. */
export const notInDemoPanel = (title: () => string): FunctionComponent =>
  function NotInDemoPanel() {
    return (
      <div className="panel-empty not-in-demo-panel">
        <b>{title()}</b>
        <NotInDemoTag />
        <span className="muted small">
          <Trans>
            It needs the MCS desktop app:{" "}
            <a href={DOWNLOAD_URL} target="_blank" rel="noopener">
              get MCS
            </a>
          </Trans>
        </span>
      </div>
    );
  };
