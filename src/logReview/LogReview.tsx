// LOG REVIEW screen: a flight log from disk, an ArduPilot DataFlash log (.bin, the onboard log)
// or a telemetry log (.tlog, what the ground station received). The fields on the left, the
// graph (left and right axes, flight modes, waypoints, messages; select a stretch to zoom or fit
// a line) and under it a drawer, closed at first: the map of the flight paths (GPS and EKF), the
// parameters the log recorded and its messages. A .bin's messages carry no severity: link the
// .tlog of the same flight to take them from it. A fixed page (like VEHICLE and SYSTEM), not
// dockable panels.
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getSetting, setSetting, useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { tlogFolderStore } from "../core/tlog";
import { lazyRetry } from "../core/lazyRetry";
import { useLineColors } from "../panels/tuning/LivePlot";
import { PanelErrorBoundary } from "../shell/PanelErrorBoundary";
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
  fitSelection,
  fitStore,
  fmtTime,
  fmtValue,
  forgetRecent,
  levelOf,
  linkStore,
  linkTlog,
  missionEventNear,
  missionItemLabel,
  missionVerb,
  modeAt,
  openLog,
  plotStore,
  RECENT_KEY,
  removePlot,
  selectionStore,
  seriesStore,
  setSelection,
  showAll,
  showMoment,
  showSpan,
  textNear,
  togglePlot,
  unitOf,
  unlinkTlog,
  valueAt,
  viewStore,
  zoomAt,
} from "./reviewStore";
import "./logReview.css";

// MapLibre is large: loaded when the map is first shown.
const LogMap = lazyRetry(() => import("./LogMap").then((m) => m.LogMap), <div className="panel-empty">Loading map…</div>).component;

const LAST_DIR_KEY = "logReview.lastDir";
const SPLIT_KEY = "logReview.split";
/** What the drawer under the graph shows: null, closed (as at first). */
const DRAWER_KEY = "logReview.drawer";

type Drawer = "map" | "params" | "messages";

/** Bytes skipped worth a warning. */
const SKIPPED_WARN = 4096;

const dirOf = (p: string) => p.replace(/[\\/][^\\/]*$/, "");

/** Ask for a file: its path, or null. */
async function pickFile(title: string, filters: { name: string; extensions: string[] }[], defaultPath: string | undefined): Promise<string | null> {
  const path = await open({ title, filters, multiple: false, directory: false, defaultPath });
  return typeof path === "string" ? path : null;
}

/** Open a log picked (starting where the last one was). */
export async function pickAndOpenLog() {
  const path = await pickFile(
    "Open a flight log",
    [
      { name: "Flight logs (.bin, .tlog)", extensions: ["bin", "tlog"] },
      { name: "Onboard logs (.bin)", extensions: ["bin"] },
      { name: "Telemetry logs (.tlog)", extensions: ["tlog"] },
    ],
    getSetting<string | undefined>(LAST_DIR_KEY, undefined),
  );
  if (!path) return;
  setSetting(LAST_DIR_KEY, dirOf(path));
  await openLog(path);
}

/** Link a .tlog picked (starting in the telemetry log folder) to the open .bin. */
async function pickAndLinkTlog() {
  const found = linkStore.get().found?.[0]?.path;
  const path = await pickFile(
    "Link the telemetry log (.tlog) of the same flight",
    [{ name: "Telemetry logs (.tlog)", extensions: ["tlog"] }],
    found ? dirOf(found) : (tlogFolderStore.get()?.dir ?? getSetting<string | undefined>(LAST_DIR_KEY, undefined)),
  );
  if (path) await linkTlog(path);
}

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export function LogReview() {
  const doc = useStore(docStore);
  const { summary } = doc;
  const folder = useStore(tlogFolderStore);
  const [drawer, setDrawer] = useSetting<Drawer | null>(DRAWER_KEY, null);
  // The map stays made once shown (MapLibre is slow to start).
  const [mapMade, setMapMade] = useState(drawer === "map");
  const [split, setSplit] = useSetting<number>(SPLIT_KEY, 0.58);
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (drawer === "map") setMapMade(true);
  }, [drawer]);

  // A drag of the splitter ends when the pointer is let go or canceled, or the screen goes.
  const endDrag = useRef<(() => void) | null>(null);
  useEffect(() => () => endDrag.current?.(), []);
  const dragSplit = (e: React.PointerEvent) => {
    const el = body.current;
    if (!el) return;
    endDrag.current?.();
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const r = el.getBoundingClientRect();
      setSplit(Math.min(0.85, Math.max(0.2, (ev.clientY - r.top) / Math.max(1, r.height))));
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      endDrag.current = null;
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    endDrag.current = end;
  };

  return (
    <div className="log-review">
      <div className="log-toolbar">
        <button onClick={() => pickAndOpenLog()} disabled={!!doc.opening} title="Open a .bin (the onboard log) or a .tlog (the telemetry log MCS recorded)">
          Open log…
        </button>
        <RecentMenu />
        <button onClick={closeLog} disabled={!summary}>
          Close
        </button>
        {doc.opening && <span className="log-status">Opening {fileName(doc.opening)}…</span>}
        {doc.error && <span className="log-status bad">{doc.error}</span>}
        {summary && !doc.opening && <LogInfo />}
        {summary && !doc.opening && <LinkControl />}
      </div>
      {!summary ? (
        <div className="log-empty">
          <p>Open a flight log to graph it, see its flight path, parameters and messages.</p>
          <ul className="log-kinds">
            <li>
              <b>.bin</b>: the onboard log the vehicle writes to its SD card (download it with VEHICLE › MAVFTP), or from a simulator. Every field, at full rate.
            </li>
            <li>
              <b>.tlog</b>: the telemetry log MCS records of every connection, in {folder?.dir ?? "Documents\\MCS\\logs"}. What the ground station received, with each message&apos;s
              severity.
            </li>
          </ul>
          <p className="log-hint">Opened a .bin? Link the .tlog of the same flight to give its messages their severities: MCS looks for it.</p>
          <button className="primary" onClick={() => pickAndOpenLog()} disabled={!!doc.opening}>
            Open log…
          </button>
          <RecentList />
        </div>
      ) : (
        <div className="log-main">
          <aside className="log-side">
            <LogFields />
          </aside>
          <div className="log-body" ref={body}>
            <div className={`log-top ${drawer ? "" : "full"}`} style={drawer ? { flexBasis: `${split * 100}%` } : undefined}>
              <GraphBar />
              <LogLegend />
              <PanelErrorBoundary name="Log graph">
                <LogGraph />
              </PanelErrorBoundary>
              <SelectionBar />
            </div>
            {drawer && <div className="log-split" role="separator" aria-orientation="horizontal" onPointerDown={dragSplit} title="Drag to resize" />}
            <div className="log-drawer-bar" role="tablist" aria-label="Drawer">
              {(
                [
                  ["map", "Map"],
                  ["params", `Parameters (${summary.params.length})`],
                  ["messages", `Messages (${summary.texts.length})`],
                ] as [Drawer, string][]
              ).map(([id, label]) => (
                <button
                  key={id}
                  role="tab"
                  aria-selected={drawer === id}
                  className={drawer === id ? "active" : ""}
                  onClick={() => setDrawer(drawer === id ? null : id)}
                  title={drawer === id ? "Close the drawer" : undefined}
                >
                  {label}
                </button>
              ))}
              {drawer && (
                <button className="log-drawer-close" onClick={() => setDrawer(null)} title="Close the drawer" aria-label="Close the drawer">
                  ▾
                </button>
              )}
            </div>
            {(drawer || mapMade) && (
              <div className="log-drawer" style={drawer ? undefined : { display: "none" }}>
                {mapMade && (
                  <div className="log-tab-page" style={{ display: drawer === "map" ? "flex" : "none" }}>
                    <PanelErrorBoundary name="Log map">
                      <LogMap />
                    </PanelErrorBoundary>
                  </div>
                )}
                {drawer === "params" && <LogParams />}
                {drawer === "messages" && <LogMessages />}
              </div>
            )}
          </div>
        </div>
      )}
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
function GraphBar() {
  const view = useStore(viewStore);
  const at = useStore(cursorStore);
  const { summary } = useStore(docStore);
  const [mission, setMission] = useSetting(MISSION_KEY, true);
  const [messages, setMessages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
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
        {at === null ? "" : `${fmtTime(at, 2)}${mode ? ` · ${mode}` : ""}${item ? ` · ${missionItemLabel(item)} ${missionVerb(item)}` : ""}${text ? ` · ${text.text}` : ""}`}
      </span>
      {!!summary?.missionEvents.length && (
        <label title="The mission items as they started (.bin) or were reached (.tlog) on the graph, and the mission on the map">
          <input type="checkbox" checked={mission} onChange={(e) => setMission(e.target.checked)} /> Waypoints ({summary.missionEvents.length})
        </label>
      )}
      {!!summary?.texts.length && (
        <label title="The vehicle's messages on the graph and the map (the levels shown are picked in the Messages drawer)">
          <input type="checkbox" checked={messages} onChange={(e) => setMessages(e.target.checked)} /> Messages
        </label>
      )}
      <span className="log-graph-help">Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all</span>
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
function LogLegend() {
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
            <button className="log-axis-btn" onClick={() => togglePlot(p.id, p.axis === "left" ? "right" : "left")} title={`On the ${p.axis} axis: click for the ${p.axis === "left" ? "right" : "left"}`}>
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

/** The stretch selected: zoom to it, fit lines to it. */
function SelectionBar() {
  const sel = useStore(selectionStore);
  const fit = useStore(fitStore);
  const plotted = useStore(plotStore);
  const { summary } = useStore(docStore);
  const colors = useLineColors();
  const [busy, setBusy] = useState(false);
  if (!sel) return null;
  const doFit = async () => {
    setBusy(true);
    try {
      await fitSelection();
    } catch {
      // The log closed meanwhile: nothing to fit.
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="log-selection">
      <div className="log-selection-bar">
        <span>
          Selected {fmtTime(sel.from, 2)} – {fmtTime(sel.to, 2)} ({fmtTime(sel.to - sel.from, 2)})
        </span>
        <button onClick={() => showSpan(sel)}>Zoom to selection</button>
        <button onClick={doFit} disabled={!plotted.length || busy} title="Fit a straight line to each plotted field over the selection (least squares)">
          Fit line
        </button>
        <button onClick={() => setSelection(null)}>Clear</button>
      </div>
      {fit && (
        <table className="log-fit-table">
          <thead>
            <tr>
              <th>Field</th>
              <th>Samples</th>
              <th>Min</th>
              <th>Max</th>
              <th>Mean</th>
              <th>Slope (/s)</th>
              <th>At start</th>
              <th title="How well the line fits: 1 is every sample on it">R²</th>
            </tr>
          </thead>
          <tbody>
            {fit.fits.map((f) => {
              const p = plotted.find((x) => x.id === f.id);
              const unit = unitOf(summary, f.id);
              return (
                <tr key={f.id}>
                  <td>
                    <span className="log-swatch" style={{ background: p ? colors[p.color] : "transparent" }} /> {f.id}
                    {unit ? ` (${unit})` : ""}
                  </td>
                  <td>{f.count.toLocaleString()}</td>
                  <td>{fmtValue(f.min)}</td>
                  <td>{fmtValue(f.max)}</td>
                  <td>{fmtValue(f.mean)}</td>
                  <td>{fmtValue(f.slope)}</td>
                  <td>{fmtValue(f.intercept)}</td>
                  <td>{f.r2 === null ? "–" : f.r2.toFixed(4)}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </div>
  );
}

/** The vehicle's texts: filter by level and words; click one to see its moment on the graph. A
 *  .bin's texts have no severity until a .tlog is linked. */
function LogMessages() {
  const { summary } = useStore(docStore);
  const link = useStore(linkStore);
  const [filter, setFilter] = useState("");
  const [levels, setLevels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  if (!summary) return null;
  const q = filter.trim().toLowerCase();
  const counts = { error: 0, warn: 0, info: 0 };
  for (const t of summary.texts) counts[levelOf(t.severity)]++;
  const texts = summary.texts.filter((t) => levels[levelOf(t.severity)] && (!q || t.text.toLowerCase().includes(q)));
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
          A .bin records how serious its errors (ERR) and events (EV) are, not its text messages: those count as Info until the .tlog of the same flight is linked.
        </div>
      )}
      <div className="log-messages-list">
        {texts.map((t, i) => (
          <button key={i} className="log-message" onClick={() => showMoment(t.time)}>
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
 *  picked, or unlink. The same in the toolbar and the Messages drawer. */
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
        {link.error ?? (link.found === null ? "Looking for this flight's .tlog…" : best ? "A .tlog recorded during this flight" : "No .tlog of this flight found")}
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
          <button className="log-recent-open" onClick={() => openLog(p)} disabled={!!doc.opening} title={p}>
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
      onChange={(e) => e.target.value && openLog(e.target.value)}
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
