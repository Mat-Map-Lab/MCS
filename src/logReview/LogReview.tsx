// REVIEW screen: a flight log from disk, an ArduPilot DataFlash log (.bin, the onboard log)
// or a telemetry log (.tlog, what the ground station received), in the log panels (Review column
// of the add-panel menu, offered on every screen like any module): Log Graph (its field list beside
// it; left and right axes, flight modes, waypoints, messages; select a stretch to zoom or fit a
// line; PlaybackGraph.tsx), Log Map (the flight paths, GPS and EKF), Log Parameters and Log Messages.
// One log open for all of them, in the top bar (shell/LogChip.tsx; its menu here, LogMenu: open,
// download from the vehicle (shared with FLIGHT > Log Playback: vehicle/VehicleLogsButton.tsx),
// recent, close, the log's details).
// REVIEW (shell/ReviewView.tsx) is a workspace screen of them by default. A .bin's messages
// carry no severity: link the .tlog of the same flight to take them from it (Log Messages).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { type FunctionComponent, type ReactNode, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getSetting, useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { tlogFolderStore, tlogStore } from "../core/tlog";
import { LAST_LOG_DIR_KEY, dirOf, pickLog } from "../core/logPicker";
import { useLineColors } from "../panels/tuning/LivePlot";
import { VehicleLogsButton } from "../vehicle/VehicleLogsButton";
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
  latestAt,
  levelOf,
  linkStore,
  linkTlog,
  missionEventNear,
  missionEventText,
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
import "./logReview.css";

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
    t`Link the telemetry log (.tlog) of the same flight`,
    [{ name: t`Telemetry logs (.tlog)`, extensions: ["tlog"] }],
    found ? dirOf(found) : (tlogFolderStore.get()?.dir ?? getSetting<string | undefined>(LAST_LOG_DIR_KEY, undefined)),
  );
  if (path) await linkTlog(path);
}

const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

// ------------------------------------------------------------------ the log panels

/** The top bar's log menu (shell/LogChip.tsx): the log open and its details, open another (a
 *  file, one downloaded from the vehicle, a recent one), close it. `done` closes the menu;
 *  `onDownload` shows the download window (kept by the chip: it outlives the menu). */
export function LogMenu({ done, onDownload }: { done: () => void; onDownload: (doc: Document) => void }) {
  const doc = useStore(docStore);
  const [recent] = useSetting<string[]>(RECENT_KEY, []);
  const opening = doc.opening ? fileName(doc.opening) : "";
  return (
    <div className="log-menu">
      {doc.summary && !doc.opening && <LogInfo />}
      {doc.opening && (
        <div className="log-status">
          <Trans>Opening {opening}…</Trans>
        </div>
      )}
      {doc.error && <div className="log-status bad">{doc.error}</div>}
      <button
        className="settings-item"
        onClick={() => {
          done();
          void pickAndOpenLog();
        }}
        disabled={!!doc.opening}
        title={t`Open a .bin (the onboard log) or a .tlog (the telemetry log MCS recorded)`}
      >
        <Trans>Open log…</Trans>
      </button>
      <VehicleLogsButton
        className="settings-item"
        onOpen={(d) => {
          done();
          onDownload(d);
        }}
      />
      {recent.length > 0 && (
        <>
          <div className="settings-title">
            <Trans context="recently opened logs">Recent</Trans>
          </div>
          {recent.map((p) => (
            <button
              key={p}
              className="settings-item log-menu-recent"
              onClick={() => {
                done();
                void openLogForBoth(p);
              }}
              disabled={!!doc.opening}
              title={p}
            >
              {fileName(p)}
            </button>
          ))}
        </>
      )}
      <hr />
      <button
        className="settings-item"
        onClick={() => {
          done();
          closeLog();
        }}
        disabled={!doc.summary}
        title={t`Close the log (every log panel shows the one open)`}
      >
        <Trans>Close log</Trans>
      </button>
    </div>
  );
}

/** What a log panel shows with no log open: the kinds of log, and the ones opened last. */
export function LogIntro() {
  const doc = useStore(docStore);
  const folder = useStore(tlogFolderStore);
  const dir = folder?.dir ?? "Documents\\MCS\\logs";
  return (
    <div className="log-empty">
      <p>
        <Trans>Open a flight log to graph it, see its flight path, parameters and messages.</Trans>
      </p>
      <ul className="log-kinds">
        <li>
          <Trans>
            <b>.bin</b>: the onboard log the vehicle writes to its SD card (get it with Download via MAVLink, in the top bar's LOG menu), or from a simulator.
            Every field, at full rate.
          </Trans>
        </li>
        <li>
          <Trans>
            <b>.tlog</b>: the telemetry log MCS records of every connection, in {dir}. What the ground station received, with each message&apos;s severity.
          </Trans>
        </li>
      </ul>
      <p className="log-hint">
        <Trans>Opened a .bin? Link the .tlog of the same flight to give its messages their severities: MCS looks for it.</Trans>
      </p>
      <button className="primary" onClick={() => pickAndOpenLog()} disabled={!!doc.opening}>
        <Trans>Open log…</Trans>
      </button>
      <RecentList />
    </div>
  );
}

/** A log panel: its content once a log is open (the top bar's LOG names it); else a line saying
 *  none is, with Open log…. */
const withLog = (Content: FunctionComponent): FunctionComponent =>
  function LogPanel() {
    const { summary } = useStore(docStore);
    if (!summary) return <NoLog />;
    return (
      <div className="log-panel">
        <Content />
      </div>
    );
  };

/** A log panel with no log open. */
export function NoLog() {
  const doc = useStore(docStore);
  const opening = doc.opening ? fileName(doc.opening) : "";
  return (
    <div className="panel-empty muted log-none">
      <span>{doc.opening ? t`Opening ${opening}…` : t`No log open.`}</span>
      <button onClick={() => pickAndOpenLog()} disabled={!!doc.opening}>
        <Trans>Open log…</Trans>
      </button>
    </div>
  );
}

/** The log panels (registry.ts: Review column; Log Graph is PlaybackGraph.tsx, Log Map a Map
 *  panel in Review mode). */
export const LogParamsPanel = withLog(LogParams);
export const LogMessagesPanel = withLog(LogMessages);

function LogInfo() {
  const { summary } = useStore(docStore);
  if (!summary) return null;
  const start = summary.startUtcMs === null ? null : new Date(summary.startUtcMs);
  const skipped = summary.skippedBytes.toLocaleString();
  return (
    <span className="log-info" title={summary.path}>
      <b>{fileName(summary.path)}</b>
      <span>{(summary.bytes / 1e6).toFixed(1)} MB</span>
      <span>{fmtTime(summary.duration, 0)}</span>
      {start && <span title={t`When the log started (from GPS time), this PC's time zone`}>{start.toLocaleString()}</span>}
      <span className="log-format">{summary.format === "tlog" ? t`Telemetry log` : t`DataFlash log`}</span>
      {summary.banner && <span>{summary.banner}</span>}
      {/* A log cut off at the end (the board lost power) skips a message or two: only more is damage. */}
      {summary.skippedBytes > SKIPPED_WARN && (
        <span className="warn" title={t`Damaged or cut-off data in the file was skipped`}>
          ⚠ <Trans>{skipped} bytes skipped</Trans>
        </span>
      )}
    </span>
  );
}

/** The time shown and the zoom buttons. */
/** The graph's bar: what is shown, the moment pointed at, Waypoints / Messages, zoom. `before`:
 *  first in it (the Log Graph's Fields button). */
export function GraphBar({ before }: { before?: ReactNode } = {}) {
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
  const eventCount = summary?.missionEvents.length ?? 0;
  const help = timeline
    ? t`Click: play from there · Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all`
    : t`Drag: select · Shift+drag: pan · Wheel: zoom · Double-click: all`;
  return (
    <div className="log-graph-bar">
      {before}
      <span>
        {fmtTime(view.from)} – {fmtTime(view.to)} ({fmtTime(view.to - view.from)})
      </span>
      <span className="log-cursor-time">
        {at === null ? "" : `${fmtTime(at, 2)}${mode ? ` · ${mode}` : ""}${item ? ` · ${missionEventText(item)}` : ""}${text ? ` · ${text.text}` : ""}`}
      </span>
      {!!summary?.missionEvents.length && (
        <label title={t`The mission items as they started (.bin) or were reached (.tlog) on the graph, and the mission on the map`}>
          <input type="checkbox" checked={mission} onChange={(e) => setMission(e.target.checked)} /> <Trans>Waypoints ({eventCount})</Trans>
        </label>
      )}
      {!!summary?.texts.length && (
        <label title={t`The vehicle's messages on the graph and the map (the levels shown are picked in the Messages panel)`}>
          <input type="checkbox" checked={messages} onChange={(e) => setMessages(e.target.checked)} />{" "}
          <Trans context="log graph: show the vehicle's messages">Messages</Trans>
        </label>
      )}
      <span className="log-graph-help">{help}</span>
      <button onClick={() => zoomAt((view.from + view.to) / 2, 2)} title={t`Show twice as much`}>
        <Trans>Zoom out</Trans>
      </button>
      <button onClick={showAll} title={t`Show the whole log`}>
        <Trans context="button: show the whole log">All</Trans>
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
  const leftTag = t({ message: "L", context: "graph axis tag: left axis" });
  const rightTag = t({ message: "R", context: "graph axis tag: right axis" });
  return (
    <div className="log-legend">
      {plotted.map((p) => {
        const unit = unitOf(summary, p.id);
        const id = p.id;
        return (
          <span key={p.id} className="log-legend-item">
            <span className="log-swatch" style={{ background: colors[p.color] }} />
            <button
              className="log-axis-btn"
              onClick={() => togglePlot(p.id, p.axis === "left" ? "right" : "left")}
              title={p.axis === "left" ? t`On the left axis: click for the right` : t`On the right axis: click for the left`}
            >
              {p.axis === "left" ? leftTag : rightTag}
            </button>
            <span className="log-legend-id">{p.id}</span>
            <span className="log-legend-value">
              {at === null ? "" : fmtValue(valueAt(series.get(p.id), at))}
              {at !== null && unit ? ` ${unit}` : ""}
            </span>
            <button className="log-remove" onClick={() => removePlot(p.id)} title={t`Take it off the graph`} aria-label={t`Remove ${id}`}>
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
  for (const m of summary.texts) counts[levelOf(m.severity)]++;
  const texts = summary.texts.filter((m) => levels[levelOf(m.severity)] && (!q || m.text.toLowerCase().includes(q)));
  times.current = texts.map((m) => m.time);
  const unknown = summary.format === "bin" && !link.path && summary.texts.some((m) => m.severity === null);
  return (
    <div className="log-messages">
      <div className="log-messages-bar">
        <input
          type="search"
          placeholder={t({ message: "Filter", context: "placeholder: filter messages by text" })}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          aria-label={t`Filter messages`}
        />
        {LEVELS.map((l) => {
          const level = l.label;
          const count = counts[l.id];
          return (
            <label key={l.id} className={`log-level ${l.id}`}>
              <input type="checkbox" checked={levels[l.id]} onChange={(e) => setLevels({ ...levels, [l.id]: e.target.checked })} />{" "}
              {t({ message: `${level} (${count})`, comment: "a message level and how many messages have it" })}
            </label>
          );
        })}
        <LinkControl />
      </div>
      {unknown && (
        <div className="log-messages-note">
          <Trans>
            A .bin records how serious its errors (ERR) and events (EV) are, not its text messages: those count as Info until the .tlog of the same flight is
            linked.
          </Trans>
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
        {texts.map((m, i) => (
          <button
            key={i}
            className="log-message"
            onPointerEnter={() => hoverMoment(m.time)}
            onPointerLeave={() => hoverMoment(null)}
            onClick={() => showMoment(m.time)}
          >
            <span className="log-message-time">{fmtTime(m.time)}</span>
            <span className={`log-severity ${levelOf(m.severity)}`}>{m.severity === null ? "" : (SEVERITY_NAMES[m.severity] ?? m.severity)}</span>
            {m.text}
          </button>
        ))}
        {!texts.length && (
          <div className="panel-empty">
            <Trans>No messages.</Trans>
          </div>
        )}
      </div>
    </div>
  );
}

/** A .bin's link to the .tlog of the same flight (its texts' severities): the one found, another
 *  picked, or unlink (in Log Messages: what the severities are for). */
function LinkControl() {
  const { summary } = useStore(docStore);
  const link = useStore(linkStore);
  if (summary?.format !== "bin") return null;
  if (link.busy)
    return (
      <span className="log-link">
        <span className="log-status">
          <Trans>Linking…</Trans>
        </span>
      </span>
    );
  if (link.path) {
    const path = link.path;
    const name = fileName(path);
    const matched = link.matched;
    const total = link.total;
    return (
      <span className="log-link linked" title={t`Message severities from ${path}`}>
        <span>
          <Trans>
            Severities from <b>{name}</b> ({matched} of {total} messages)
          </Trans>
        </span>
        {/* Matched by their texts only: few in common, likely another flight. */}
        {link.matched * 2 < link.total && (
          <span className="log-status bad" title={t`Most of this log's messages aren't in that .tlog: it may be another flight`}>
            ⚠ <Trans>few matched</Trans>
          </span>
        )}
        <button onClick={unlinkTlog} title={t`Back to this log's own severities (its errors and events only)`}>
          <Trans>Unlink</Trans>
        </button>
      </span>
    );
  }
  const best = link.found?.[0];
  const bestPath = best?.path ?? "";
  const bestName = best ? fileName(best.path) : "";
  const overlap = best ? fmtTime(best.overlap, 0) : "";
  return (
    <span className="log-link">
      {best && (
        <button
          className="primary"
          onClick={() => linkTlog(best.path)}
          title={`${bestPath}\n${t`Recording for ${overlap} of this flight. Its messages' severities (error, warning, info) go on this log's messages.`}`}
        >
          <Trans>Link {bestName}</Trans>
        </button>
      )}
      <button onClick={pickAndLinkTlog} title={t`Pick the telemetry log (.tlog) of the same flight: its messages' severities go on this log's messages`}>
        {best ? t`Other .tlog…` : t`Link a .tlog…`}
      </button>
      <span className={`log-status ${link.error ? "bad" : ""}`}>
        {link.error ??
          (link.found === null ? t`Looking for this flight's .tlog…` : best ? t`A .tlog recorded during this flight` : t`No .tlog of this flight found`)}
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
      <h4>
        <Trans context="recently opened logs">Recent</Trans>
      </h4>
      {recent.map((p) => {
        const name = fileName(p);
        return (
          <div key={p} className="log-recent-row">
            <button className="log-recent-open" onClick={() => openLogForBoth(p)} disabled={!!doc.opening} title={p}>
              <span className="log-recent-kind">{p.toLowerCase().endsWith(".tlog") ? ".tlog" : ".bin"}</span>
              <b>{fileName(p)}</b>
              <span className="log-recent-dir">{dirOf(p)}</span>
            </button>
            <button className="log-remove" onClick={() => forgetRecent(p)} title={t`Take it off this list (the file stays)`} aria-label={t`Forget ${name}`}>
              ✕
            </button>
          </div>
        );
      })}
    </div>
  );
}
