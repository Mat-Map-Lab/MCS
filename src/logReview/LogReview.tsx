// REVIEW screen: a flight log from disk, an ArduPilot DataFlash log (.bin, the onboard log)
// or a telemetry log (.tlog, what the ground station received). A toolbar (open, download from the
// vehicle (shared with DATA > Log Playback: vehicle/VehicleLogsButton.tsx), recent, close,
// the log's details, its .tlog link) over a dock workspace of this page's own panels: the fields,
// the graph (left and right axes, flight modes, waypoints, messages; select a stretch to zoom or
// fit a line), the map of the flight paths (GPS and EKF), the parameters the log recorded and its
// messages. Drag them into tabs and splits or pop them out like any panel; they are not in the
// registry (MODULES), so no other screen offers them and this page offers no other module. A
// .bin's messages carry no severity: link the .tlog of the same flight to take them from it.
import { type FunctionComponent, useEffect, useMemo, useRef, useState } from "react";
import type { DockviewApi } from "dockview-react";
import { open } from "@tauri-apps/plugin-dialog";
import { getSetting, useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { tlogFolderStore, tlogStore } from "../core/tlog";
import { LAST_LOG_DIR_KEY, dirOf, pickLog } from "../core/logPicker";
import { lazyRetry } from "../core/lazyRetry";
import type { PanelDef } from "../panels/registry";
import { useLineColors } from "../panels/tuning/LivePlot";
import { screensStore } from "../shell/screens";
import { Workspace, type WorkspaceDef, addModule } from "../shell/Workspace";
import { VehicleLogsButton } from "../vehicle/VehicleLogsButton";
import { LogFields } from "./LogFields";
import { LogGraph } from "./LogGraph";
import { LogParams } from "./LogParams";
import {
  ALL_LEVELS,
  LEVELS,
  LEVELS_KEY,
  MESSAGES_KEY,
  MISSION_KEY,
  SEVERITY_NAMES,
  closeLog,
  cursorStore,
  docStore,
  fmtTime,
  fmtValue,
  forgetRecent,
  hoverMoment,
  keptMoment,
  latestAt,
  levelOf,
  linkStore,
  linkTlog,
  missionEventNear,
  missionItemLabel,
  missionVerb,
  modeAt,
  openLogForBoth,
  plotStore,
  RECENT_KEY,
  removePlot,
  seriesStore,
  showAll,
  showMoment,
  textNear,
  togglePlot,
  unitOf,
  unlinkTlog,
  valueAt,
  viewStore,
  zoomAt,
} from "./reviewStore";
import { playbackHere } from "./timeline";
import { TimelineControls } from "../panels/tlog/PlaybackControls";
import "./logReview.css";

// MapLibre is large: loaded when the map is first shown.
const LogMap = lazyRetry(() => import("./LogMap").then((m) => m.LogMap), <div className="panel-empty">Loading map…</div>).component;

/** Bytes skipped worth a warning. */
const SKIPPED_WARN = 4096;

/** Ask for a file: its path, or null. */
async function pickFile(title: string, filters: { name: string; extensions: string[] }[], defaultPath: string | undefined): Promise<string | null> {
  const path = await open({ title, filters, multiple: false, directory: false, defaultPath });
  return typeof path === "string" ? path : null;
}

/** Open a log picked (starting where the last one was, here or on Log Playback). */
export async function pickAndOpenLog() {
  const path = await pickLog();
  if (path) await openLogForBoth(path);
}

/** Link a .tlog picked (starting in the telemetry log folder) to the open .bin. */
async function pickAndLinkTlog() {
  const found = linkStore.get().found?.[0]?.path;
  const path = await pickFile(
    "Link the telemetry log (.tlog) of the same flight",
    [{ name: "Telemetry logs (.tlog)", extensions: ["tlog"] }],
    found ? dirOf(found) : (tlogFolderStore.get()?.dir ?? getSetting<string | undefined>(LAST_LOG_DIR_KEY, undefined)),
  );
  if (path) await linkTlog(path);
}

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

// ------------------------------------------------------------------ the page's own panels

/** A panel's content once a log is open (the workspace is hidden until then, but a popped-out
 *  panel stays open after the log is closed). */
const withLog = (Content: FunctionComponent): FunctionComponent =>
  function LogPanel() {
    const { summary } = useStore(docStore);
    if (!summary) return <div className="panel-empty">No log open: open one in REVIEW.</div>;
    return (
      <div className="log-panel">
        <Content />
      </div>
    );
  };

/** The graph with its bar, legend and the selection's tools; over it the log's playback controls
 *  and bookmarks (the same as the Log Graph tab's). */
function GraphContent() {
  const { summary } = useStore(docStore);
  return (
    <>
      {summary && (
        <div className="log-timeline">
          <TimelineControls path={summary.path} moment={keptMoment} onShow={showMoment} />
        </div>
      )}
      <GraphBar />
      <LogLegend />
      <LogGraph />
    </>
  );
}

/** The map, made the first time its tab is shown (MapLibre is slow to start), then kept (the
 *  panel's renderer is "always"). */
function MapContent() {
  const ref = useRef<HTMLDivElement>(null);
  const [made, setMade] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el || made) return;
    if (el.clientWidth > 0) return setMade(true);
    const ro = new ResizeObserver(() => el.clientWidth > 0 && setMade(true));
    ro.observe(el);
    return () => ro.disconnect();
  }, [made]);
  return (
    <div className="log-map-host" ref={ref}>
      {made && <LogMap />}
    </div>
  );
}

/** REVIEW's panels: offered by its workspace only (its add-panel menu, "Review" column). */
export const LOG_PANELS: PanelDef[] = [
  { id: "logGraph", title: "Graph", component: withLog(GraphContent), home: "log", resizePriority: "high" },
  { id: "logFields", title: "Fields", component: withLog(LogFields), home: "log", resizePriority: "low" },
  { id: "logMap", title: "Map", component: withLog(MapContent), home: "log", renderer: "always" },
  { id: "logParams", title: "Parameters", component: withLog(LogParams), home: "log" },
  { id: "logMessages", title: "Messages", component: withLog(LogMessages), home: "log" },
];

const FIELDS_WIDTH = 250;
const MESSAGES_WIDTH = 400;

/** The fields down the left, the messages down the right, the graph over the map between them.
 *  Parameters isn't open at first: add it from the window menu. */
function defaultLayout(api: DockviewApi) {
  api.clear();
  const add = (id: string, opts: Parameters<typeof addModule>[2] = {}) => addModule(api, id, opts, LOG_PANELS);
  add("logGraph");
  add("logFields", { position: { referencePanel: "logGraph", direction: "left" }, initialWidth: FIELDS_WIDTH });
  // Beside the graph before the map goes under it, so the messages run the full height.
  add("logMessages", { position: { referencePanel: "logGraph", direction: "right" }, initialWidth: MESSAGES_WIDTH });
  add("logMap", { position: { referencePanel: "logGraph", direction: "below" } });
  // Splitting re-flows the grid: size the side columns and the map afterwards.
  api.getPanel("logFields")?.group.api.setSize({ width: FIELDS_WIDTH });
  api.getPanel("logMessages")?.group.api.setSize({ width: MESSAGES_WIDTH });
  api.getPanel("logMap")?.group.api.setSize({ height: Math.round(api.height / 2) });
}

export const LOG_WORKSPACE: WorkspaceDef = { id: "logReview", label: "REVIEW", panels: LOG_PANELS, defaultLayout, resettable: true };

// ------------------------------------------------------------------ the page

export function LogReview() {
  const doc = useStore(docStore);
  const { summary } = doc;
  const folder = useStore(tlogFolderStore);
  // Pop-out titles and "Reset … layout" carry the screen's name (it can be renamed).
  const label = useStore(screensStore).find((s) => s.id === "logReview")?.label ?? "REVIEW";
  const def = useMemo(() => ({ ...LOG_WORKSPACE, label }), [label]);

  return (
    <div className="log-review">
      <div className="log-toolbar">
        <button onClick={() => pickAndOpenLog()} disabled={!!doc.opening} title="Open a .bin (the onboard log) or a .tlog (the telemetry log MCS recorded)">
          Open log…
        </button>
        <VehicleLogsButton />
        <RecentMenu />
        <button onClick={closeLog} disabled={!summary}>
          Close
        </button>
        {doc.opening && <span className="log-status">Opening {fileName(doc.opening)}…</span>}
        {doc.error && <span className="log-status bad">{doc.error}</span>}
        {summary && !doc.opening && <LogInfo />}
        {summary && !doc.opening && <LinkControl />}
      </div>
      {!summary && (
        <div className="log-empty">
          <p>Open a flight log to graph it, see its flight path, parameters and messages.</p>
          <ul className="log-kinds">
            <li>
              <b>.bin</b>: the onboard log the vehicle writes to its SD card (get it with Download via MAVLink above), or from a simulator. Every field, at full
              rate.
            </li>
            <li>
              <b>.tlog</b>: the telemetry log MCS records of every connection, in {folder?.dir ?? "Documents\\MCS\\logs"}. What the ground station received,
              with each message&apos;s severity.
            </li>
          </ul>
          <p className="log-hint">Opened a .bin? Link the .tlog of the same flight to give its messages their severities: MCS looks for it.</p>
          <button className="primary" onClick={() => pickAndOpenLog()} disabled={!!doc.opening}>
            Open log…
          </button>
          <RecentList />
        </div>
      )}
      {/* Mounted from the start (its layout waits until it is first shown), hidden with no log. */}
      <div className="log-workspace" style={summary ? undefined : { display: "none" }}>
        <Workspace def={def} />
      </div>
    </div>
  );
}

function LogInfo() {
  const { summary } = useStore(docStore);
  if (!summary) return null;
  const start = summary.startUtcMs === null ? null : new Date(summary.startUtcMs);
  return (
    <span className="log-info" title={summary.path}>
      <b>{fileName(summary.path)}</b>
      <span>{(summary.bytes / 1e6).toFixed(1)} MB</span>
      <span>{fmtTime(summary.duration, 0)}</span>
      {start && <span title="When the log started (from GPS time), this PC's time zone">{start.toLocaleString()}</span>}
      <span className="log-format">{summary.format === "tlog" ? "Telemetry log" : "DataFlash log"}</span>
      {summary.banner && <span>{summary.banner}</span>}
      {/* A log cut off at the end (the board lost power) skips a message or two: only more is damage. */}
      {summary.skippedBytes > SKIPPED_WARN && (
        <span className="warn" title="Damaged or cut-off data in the file was skipped">
          ⚠ {summary.skippedBytes.toLocaleString()} bytes skipped
        </span>
      )}
    </span>
  );
}

/** The time shown and the zoom buttons. */
export function GraphBar() {
  const view = useStore(viewStore);
  const at = useStore(cursorStore);
  const { summary } = useStore(docStore);
  const [mission, setMission] = useSetting(MISSION_KEY, true);
  const [messages, setMessages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  // This log is the one in Log Playback: the graph is its timeline.
  const timeline = !!playbackHere(summary, useStore(tlogStore).playback);
  const mode = at === null ? null : modeAt(summary, at);
  // A waypoint or message line under the pointer (within about 1/150 of the graph).
  const near = (view.to - view.from) / 150;
  const item = at === null || !mission ? null : missionEventNear(summary, at, near);
  const text = at === null || !messages ? null : textNear(summary, at, near, levels);
  return (
    <div className="log-graph-bar">
      <span>
        {fmtTime(view.from)} – {fmtTime(view.to)} ({fmtTime(view.to - view.from)})
      </span>
      <span className="log-cursor-time">
        {at === null
          ? ""
          : `${fmtTime(at, 2)}${mode ? ` · ${mode}` : ""}${item ? ` · ${missionItemLabel(item)} ${missionVerb(item)}` : ""}${text ? ` · ${text.text}` : ""}`}
      </span>
      {!!summary?.missionEvents.length && (
        <label title="The mission items as they started (.bin) or were reached (.tlog) on the graph, and the mission on the map">
          <input type="checkbox" checked={mission} onChange={(e) => setMission(e.target.checked)} /> Waypoints ({summary.missionEvents.length})
        </label>
      )}
      {!!summary?.texts.length && (
        <label title="The vehicle's messages on the graph and the map (the levels shown are picked in the Messages panel)">
          <input type="checkbox" checked={messages} onChange={(e) => setMessages(e.target.checked)} /> Messages
        </label>
      )}
      <span className="log-graph-help">{timeline ? "Click: play from there · " : ""}Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all</span>
      <button onClick={() => zoomAt((view.from + view.to) / 2, 2)} title="Show twice as much">
        Zoom out
      </button>
      <button onClick={showAll} title="Show the whole log">
        All
      </button>
    </div>
  );
}

/** Each plotted field: its color, axis (click to move it to the other), value at the cursor. */
export function LogLegend() {
  const plotted = useStore(plotStore);
  const series = useStore(seriesStore);
  const at = useStore(cursorStore);
  const { summary } = useStore(docStore);
  const colors = useLineColors();
  if (!plotted.length) return null;
  return (
    <div className="log-legend">
      {plotted.map((p) => {
        const unit = unitOf(summary, p.id);
        return (
          <span key={p.id} className="log-legend-item">
            <span className="log-swatch" style={{ background: colors[p.color] }} />
            <button
              className="log-axis-btn"
              onClick={() => togglePlot(p.id, p.axis === "left" ? "right" : "left")}
              title={`On the ${p.axis} axis: click for the ${p.axis === "left" ? "right" : "left"}`}
            >
              {p.axis === "left" ? "L" : "R"}
            </button>
            <span className="log-legend-id">{p.id}</span>
            <span className="log-legend-value">
              {at === null ? "" : fmtValue(valueAt(series.get(p.id), at))}
              {at !== null && unit ? ` ${unit}` : ""}
            </span>
            <button className="log-remove" onClick={() => removePlot(p.id)} title="Take it off the graph" aria-label={`Remove ${p.id}`}>
              ✕
            </button>
          </span>
        );
      })}
    </div>
  );
}

/** The vehicle's texts: filter by level and words; point at one to mark its moment on the graph
 *  (and the map), click it to keep the mark (the graph pans to it). The list follows the moment
 *  pointed at anywhere (the graph, the map): its latest message lit and scrolled to. A .bin's
 *  texts have no severity until a .tlog is linked. */
function LogMessages() {
  const { summary } = useStore(docStore);
  const link = useStore(linkStore);
  const [filter, setFilter] = useState("");
  const [levels, setLevels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  const list = useRef<HTMLDivElement>(null);
  // The pointer is in the list: it isn't scrolled under it.
  const inList = useRef(false);
  /** The times of the messages listed (in order), for the row of the moment. */
  const times = useRef<number[]>([]);
  // The row of the moment pointed at, lit through the DOM (a moving pointer doesn't redraw the
  // list); again after the list changes (rows are reused, so every lit one is cleared).
  useEffect(() => {
    let lit: Element | null = null;
    list.current?.querySelectorAll(".log-message.current").forEach((r) => r.classList.remove("current"));
    const follow = () => {
      const i = latestAt(times.current, cursorStore.get());
      const row = i < 0 ? null : (list.current?.children[i] ?? null);
      if (row === lit) return;
      lit?.classList.remove("current");
      row?.classList.add("current");
      lit = row;
      if (row && !inList.current) row.scrollIntoView?.({ block: "nearest" });
    };
    follow();
    return cursorStore.subscribe(follow);
  }, [summary, filter, levels]);
  if (!summary) return null;
  const q = filter.trim().toLowerCase();
  const counts = { error: 0, warn: 0, info: 0 };
  for (const t of summary.texts) counts[levelOf(t.severity)]++;
  const texts = summary.texts.filter((t) => levels[levelOf(t.severity)] && (!q || t.text.toLowerCase().includes(q)));
  times.current = texts.map((t) => t.time);
  const unknown = summary.format === "bin" && !link.path && summary.texts.some((t) => t.severity === null);
  return (
    <div className="log-messages">
      <div className="log-messages-bar">
        <input type="search" placeholder="Filter" value={filter} onChange={(e) => setFilter(e.target.value)} aria-label="Filter messages" />
        {LEVELS.map((l) => (
          <label key={l.id} className={`log-level ${l.id}`}>
            <input type="checkbox" checked={levels[l.id]} onChange={(e) => setLevels({ ...levels, [l.id]: e.target.checked })} /> {l.label} ({counts[l.id]})
          </label>
        ))}
        <LinkControl />
      </div>
      {unknown && (
        <div className="log-messages-note">
          A .bin records how serious its errors (ERR) and events (EV) are, not its text messages: those count as Info until the .tlog of the same flight is
          linked.
        </div>
      )}
      <div
        className="log-messages-list"
        ref={list}
        onPointerEnter={() => (inList.current = true)}
        onPointerLeave={() => {
          inList.current = false;
          hoverMoment(null);
        }}
      >
        {texts.map((t, i) => (
          <button
            key={i}
            className="log-message"
            onPointerEnter={() => hoverMoment(t.time)}
            onPointerLeave={() => hoverMoment(null)}
            onClick={() => showMoment(t.time)}
          >
            <span className="log-message-time">{fmtTime(t.time)}</span>
            <span className={`log-severity ${levelOf(t.severity)}`}>{t.severity === null ? "" : (SEVERITY_NAMES[t.severity] ?? t.severity)}</span>
            {t.text}
          </button>
        ))}
        {!texts.length && <div className="panel-empty">No messages.</div>}
      </div>
    </div>
  );
}

/** A .bin's link to the .tlog of the same flight (its texts' severities): the one found, another
 *  picked, or unlink. The same in the toolbar and the Messages panel. */
function LinkControl() {
  const { summary } = useStore(docStore);
  const link = useStore(linkStore);
  if (summary?.format !== "bin") return null;
  if (link.busy)
    return (
      <span className="log-link">
        <span className="log-status">Linking…</span>
      </span>
    );
  if (link.path)
    return (
      <span className="log-link linked" title={`Message severities from ${link.path}`}>
        <span>
          Severities from <b>{fileName(link.path)}</b> ({link.matched} of {link.total} messages)
        </span>
        {/* Matched by their texts only: few in common, likely another flight. */}
        {link.matched * 2 < link.total && (
          <span className="log-status bad" title="Most of this log's messages aren't in that .tlog: it may be another flight">
            ⚠ few matched
          </span>
        )}
        <button onClick={unlinkTlog} title="Back to this log's own severities (its errors and events only)">
          Unlink
        </button>
      </span>
    );
  const best = link.found?.[0];
  return (
    <span className="log-link">
      {best && (
        <button
          className="primary"
          onClick={() => linkTlog(best.path)}
          title={`${best.path}\nRecording for ${fmtTime(best.overlap, 0)} of this flight. Its messages' severities (error, warning, info) go on this log's messages.`}
        >
          Link {fileName(best.path)}
        </button>
      )}
      <button onClick={pickAndLinkTlog} title="Pick the telemetry log (.tlog) of the same flight: its messages' severities go on this log's messages">
        {best ? "Other .tlog…" : "Link a .tlog…"}
      </button>
      <span className={`log-status ${link.error ? "bad" : ""}`}>
        {link.error ??
          (link.found === null ? "Looking for this flight's .tlog…" : best ? "A .tlog recorded during this flight" : "No .tlog of this flight found")}
      </span>
    </span>
  );
}

/** The logs opened last, to open again. */
function RecentList() {
  const [recent] = useSetting<string[]>(RECENT_KEY, []);
  const doc = useStore(docStore);
  if (!recent.length) return null;
  return (
    <div className="log-recent">
      <h4>Recent</h4>
      {recent.map((p) => (
        <div key={p} className="log-recent-row">
          <button className="log-recent-open" onClick={() => openLogForBoth(p)} disabled={!!doc.opening} title={p}>
            <span className="log-recent-kind">{p.toLowerCase().endsWith(".tlog") ? ".tlog" : ".bin"}</span>
            <b>{fileName(p)}</b>
            <span className="log-recent-dir">{dirOf(p)}</span>
          </button>
          <button className="log-remove" onClick={() => forgetRecent(p)} title="Take it off this list (the file stays)" aria-label={`Forget ${fileName(p)}`}>
            ✕
          </button>
        </div>
      ))}
    </div>
  );
}

/** The recent logs, from the toolbar. */
function RecentMenu() {
  const [recent] = useSetting<string[]>(RECENT_KEY, []);
  const doc = useStore(docStore);
  if (!recent.length) return null;
  return (
    <select
      className="log-recent-menu"
      value=""
      disabled={!!doc.opening}
      onChange={(e) => e.target.value && openLogForBoth(e.target.value)}
      aria-label="Open a recent log"
      title="Open a recent log"
    >
      <option value="">Recent…</option>
      {recent.map((p) => (
        <option key={p} value={p} title={p}>
          {fileName(p)}
        </option>
      ))}
    </select>
  );
}
