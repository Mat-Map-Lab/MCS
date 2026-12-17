// The web demo's marks on what it lists but can't run (issue #112: the desktop app's features are
// still seen there): the tag on a SYSTEM / VEHICLE page, a setting or a module in the add-panel
// menu, and the panel shown in place of a module that needs the desktop app. Only the web demo
// shows them (core/platform.ts DEMO); a browser showing a PC's MCS (REMOTE) has its own panel for
// what stays on that PC (onThePcPanel).
import type { FunctionComponent } from "react";
import { DOWNLOAD_URL, NOT_IN_DEMO, ON_THE_PC } from "../core/platform";

/** Its tooltip, wherever the tag is. */
export const NOT_IN_DEMO_TITLE = `${NOT_IN_DEMO}: needs the MCS desktop app`;

/** The tag ("Not available in web demo", or `text`). */
export function NotInDemoTag({ text = NOT_IN_DEMO }: { text?: string }) {
  return (
    <span className="not-in-demo" title={NOT_IN_DEMO_TITLE}>
      {text}
    </span>
  );
}

/** The panel the web demo shows for a module it can't run: its name, the tag, where the app is. */
export const notInDemoPanel = (title: string): FunctionComponent =>
  function NotInDemoPanel() {
    return (
      <div className="panel-empty not-in-demo-panel">
        <b>{title}</b>
        <NotInDemoTag />
        <span className="muted small">
          It needs the MCS desktop app:{" "}
          <a href={DOWNLOAD_URL} target="_blank" rel="noopener">
            get MCS
          </a>
        </span>
      </div>
    );
  };

/** A browser showing a PC's MCS: a page that is that PC's own (LOG REVIEW: its one open log). */
export const onThePcPanel = (title: string): FunctionComponent =>
  function OnThePcPanel() {
    return (
      <div className="panel-empty not-in-demo-panel">
        <b>{title}</b>
        <span className="not-in-demo" title={ON_THE_PC}>
          On the MCS PC
        </span>
        <span className="muted small">Open logs on the MCS PC itself.</span>
      </div>
    );
  };
