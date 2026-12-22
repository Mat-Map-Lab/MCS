// The Log Graph panel (REVIEW's, and on any screen: one plot of the log open, the same fields,
// view, bar and legend everywhere; the log open is the top bar's, shell/LogChip.tsx). While its log
// is the one in Log Playback the graph is its timeline (timeline.ts: the moment playing drawn, a
// click plays from there); the controls are Log Playback's own panel. The log's bookmarks are drawn
// playing or not; right-click plays from a moment or bookmarks it (BookmarkMenu.tsx). Fields are
// picked from the log's field list beside the graph (Fields in the graph's bar shows or hides it).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useState } from "react";
import { useStore } from "../core/store";
import { LogFields } from "./LogFields";
import { LogGraph } from "./LogGraph";
import { GraphBar, LogLegend } from "./LogReview";
import { LogStart } from "./LogStart";
import { docStore } from "./reviewStore";

export function PlaybackGraph() {
  const { summary } = useStore(docStore);
  const [fields, setFields] = useState(true);
  if (!summary)
    return (
      <div className="playback-graph">
        <LogStart />
      </div>
    );
  return (
    <div className="playback-graph">
      <div className="playback-graph-body">
        {fields && (
          <div className="playback-graph-fields">
            <LogFields />
          </div>
        )}
        <div className="log-panel">
          <GraphBar
            before={
              <button
                className={fields ? "active" : ""}
                onClick={() => setFields(!fields)}
                title={t`Show or hide the log's fields: click one to plot it (left axis), right-click for the right axis`}
                aria-pressed={fields}
              >
                <Trans context="button: show the log's field list">Fields</Trans>
              </button>
            }
          />
          <LogLegend />
          <LogGraph />
        </div>
      </div>
    </div>
  );
}
