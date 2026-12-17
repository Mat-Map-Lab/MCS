// DATA "Log Graph" tab: REVIEW's graph of the log loaded (the same fields plotted, the same
// view, bar and legend: one plot for both), with the playback controls of DATA > Log Playback
// (panels/tlog/PlaybackControls.tsx, the same set) and its bookmarks: the graph is the log's
// timeline (the moment playing drawn, a click plays from there). Fields are picked from LOG
// REVIEW's field list, shown beside the graph on demand. No log loaded: the add-panel menu
// greys it out (registry.ts), and a copy already in a layout says so.
import { useState } from "react";
import { useStore, useThrottledStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { loadLogPaused, logName, tlogStore } from "../core/tlog";
import { BookmarkList, PlaybackBar } from "../panels/tlog/PlaybackControls";
import { LogFields } from "./LogFields";
import { LogGraph } from "./LogGraph";
import { GraphBar, LogLegend } from "./LogReview";
import { docStore } from "./reviewStore";
import { playbackHere } from "./timeline";

export function PlaybackGraph() {
  const { summary, opening } = useStore(docStore);
  const playback = useThrottledStore(tlogStore, 100).playback;
  const [fields, setFields] = useState(false);
  if (!summary)
    return (
      <div className="panel-empty muted">
        {opening ? `Reading ${logName(opening)}…` : "No log loaded. Load a .tlog or .bin in Log Playback (or open one on REVIEW) to graph it here."}
      </div>
    );
  const here = playbackHere(summary, playback);
  return (
    <div className="playback-graph">
      <div className="playback-graph-controls">
        {here ? (
          <PlaybackBar p={here.playback} />
        ) : (
          <div className="tlog-row">
            <span className="muted">{logName(summary.path)} isn&apos;t playing.</span>
            <button
              onClick={() => loadLogPaused(summary.path).catch((e) => logMessage(`Could not load ${logName(summary.path)} for playback: ${e}`, 3))}
              title="Load it in Log Playback (paused at its start): the graph becomes its timeline. Not while a vehicle is connected."
            >
              Load for playback
            </button>
          </div>
        )}
        <div className="tlog-row">
          <button
            className={fields ? "active" : ""}
            onClick={() => setFields(!fields)}
            title="Show or hide the log's fields: click one to plot it (left axis), right-click for the right axis"
            aria-pressed={fields}
          >
            Fields
          </button>
          {here && <BookmarkList />}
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
