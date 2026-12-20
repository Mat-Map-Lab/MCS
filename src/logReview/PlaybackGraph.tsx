// DATA "Log Graph" tab: REVIEW's graph of the log loaded (the same fields plotted, the same
// view, bar and legend: one plot for both), with the playback controls of DATA > Log Playback
// and the log's bookmarks (panels/tlog/PlaybackControls.tsx TimelineControls, the same set as
// REVIEW's graph): the graph is the log's timeline (the moment playing drawn, a click plays
// from there; not playing: Play from here, a bookmark of the moment clicked). Fields are picked from LOG
// REVIEW's field list, shown beside the graph on demand. No log loaded: the add-panel menu
// greys it out (registry.ts), and a copy already in a layout says so.
import { useState } from "react";
import { useStore } from "../core/store";
import { logName } from "../core/tlog";
import { TimelineControls } from "../panels/tlog/PlaybackControls";
import { LogFields } from "./LogFields";
import { LogGraph } from "./LogGraph";
import { GraphBar, LogLegend } from "./LogReview";
import { docStore, keptMoment, showMoment } from "./reviewStore";

export function PlaybackGraph() {
  const { summary, opening } = useStore(docStore);
  const [fields, setFields] = useState(false);
  if (!summary)
    return (
      <div className="panel-empty muted">
        {opening ? `Reading ${logName(opening)}…` : "No log loaded. Load a .tlog or .bin in Log Playback (or open one on REVIEW) to graph it here."}
      </div>
    );
  return (
    <div className="playback-graph">
      <div className="playback-graph-controls">
        <TimelineControls path={summary.path} moment={keptMoment} onShow={showMoment} />
        <div className="tlog-row">
          <button
            className={fields ? "active" : ""}
            onClick={() => setFields(!fields)}
            title="Show or hide the log's fields: click one to plot it (left axis), right-click for the right axis"
            aria-pressed={fields}
          >
            Fields
          </button>
        </div>
      </div>
      <div className="playback-graph-body">
        {fields && (
          <div className="playback-graph-fields">
            <LogFields />
          </div>
        )}
        <div className="log-panel">
          <GraphBar />
          <LogLegend />
          <LogGraph />
        </div>
      </div>
    </div>
  );
}
