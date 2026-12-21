// DATA "Data Graph" tab (module id "tuning"): any of the vehicle's numbers as live graphs (issue #115). Values of one unit
// share a graph, the others get their own above or below it on the same time: volts over amps,
// pitch with demanded pitch. Any readout, extra source (Rust's sources.rs) or named value can be
// picked; each copy of the panel has its own (settings `tuning.*`).
import { useEffect, useRef, useState } from "react";
import { fieldUnit } from "../../core/fields";
import { useStore } from "../../core/store";
import { linkStore } from "../../core/telemetry";
import { convert, decimalsFor, useUnits } from "../../core/units";
import { SourcePicker } from "../hud/SourcePicker";
import { extraSourcesStore, loadExtraSources, setGraphedSources, sourceInfo } from "../hud/userItems";
import { usePanelSetting } from "../instances";
import { PidStream } from "../../vehicle/PidStream";
import { GraphControls, rateOf, useGraphCss, useView, windowOf } from "./controls";
import { type Line, LivePlot, type View, momentOf, timeLabel, useLineColors, useLiveNumbers } from "./LivePlot";
import { useFeed, valueAt } from "./samples";
import { DEFAULT_LINES, type GraphLine, LINE_SETS, MAX_LINES, addLine, cleanLines, linesOf } from "./series";

/** A line as drawn and listed. */
interface Listed extends Line {
  label: string;
  unit: string;
  decimals: number;
}

export function TuningPanel() {
  const root = useRef<HTMLDivElement>(null);
  useGraphCss(root);
  const [saved, setLines] = usePanelSetting<GraphLine[]>("tuning.series.v1", DEFAULT_LINES);
  const lines = cleanLines(saved);
  const [savedWindow, setSeconds] = usePanelSetting<number>("tuning.window", 30);
  const [savedRate, setRate] = usePanelSetting<number>("tuning.rate", 0);
  const seconds = windowOf(savedWindow);
  const rate = rateOf(savedRate);
  const [picking, setPicking] = useState(false);
  const units = useUnits();
  const colors = useLineColors();
  useStore(extraSourcesStore);
  useEffect(loadExtraSources, []);

  const ids = lines.map((l) => l.id);
  const feed = useFeed(ids, rate, root);
  const { view, setPaused } = useView(feed, seconds);
  const key = ids.join("\n");
  useEffect(() => {
    const who = {};
    setGraphedSources(who, key ? key.split("\n") : []);
    return () => setGraphedSources(who, []);
  }, [key]);

  // One graph per unit, in the order their first value was added.
  const groups = new Map<string, Listed[]>();
  for (const l of lines) {
    const f = sourceInfo(l.id);
    const unit = f ? fieldUnit(f, units) : "";
    const line: Listed = {
      id: l.id,
      label: f?.label ?? l.id,
      unit,
      color: colors[l.color],
      factor: f?.quantity ? convert(f.quantity, 1, units) : 1,
      decimals: f?.quantity ? decimalsFor(f.quantity, f.decimals, units) : (f?.decimals ?? 2),
      get: () => feed.buffers.get(l.id),
    };
    groups.set(unit, [...(groups.get(unit) ?? []), line]);
  }
  const remove = (id: string) => setLines(lines.filter((l) => l.id !== id));

  return (
    <div className="live-graphs" ref={root}>
      <div className="panel-toolbar live-toolbar">
        <button className={picking ? "active" : ""} aria-expanded={picking} onClick={() => setPicking(!picking)} title="Choose the values to graph">
          ＋ Values
        </button>
        <select
          className="live-sets"
          value=""
          aria-label="Show a set"
          title="Show one of these sets instead of the values now on the graph"
          onChange={(e) => {
            const set = LINE_SETS.find((s) => s.name === e.target.value);
            if (set) setLines(linesOf(set.ids));
          }}
        >
          <option value="" hidden>
            Sets…
          </option>
          {LINE_SETS.map((s) => (
            <option key={s.name} value={s.name}>
              {s.name}
            </option>
          ))}
        </select>
        <button disabled={!lines.length} onClick={() => setLines([])} title="Remove every value from the graph">
          Clear
        </button>
        <GraphControls seconds={seconds} setSeconds={setSeconds} rate={rate} setRate={setRate} paused={view.paused !== null} setPaused={setPaused} />
      </div>
      {/* GCS_PID_MASK's one editor (as on VEHICLE > Tuning), while a PID value is graphed. */}
      {ids.some((id) => /^pid\d/.test(id)) && (
        <div className="panel-toolbar live-toolbar">
          <PidStream />
        </div>
      )}
      <div className="live-main">
        <div className="live-body">
          {[...groups].map(([unit, list], i) => (
            <section key={unit} className="live-lane">
              <Legend view={view} lines={list} onRemove={remove} />
              <LivePlot
                view={view}
                lines={list}
                least={4 * 10 ** -Math.min(...list.map((l) => l.decimals))}
                showTimes={i === groups.size - 1}
                label={`${list.map((l) => l.label).join(", ")} over time`}
              />
            </section>
          ))}
          {!groups.size && <div className="live-empty muted">Pick the values to graph with ＋ Values, or a set.</div>}
        </div>
        {picking && (
          <div className="live-picker">
            <div className="muted small">
              {lines.length >= MAX_LINES
                ? `${MAX_LINES} values at most: remove one, or add another copy of this panel.`
                : "Click a value to add it, again to remove it."}
            </div>
            <SourcePicker chosen={ids} numbersOnly onPick={(id) => (ids.includes(id) ? remove(id) : setLines(addLine(lines, id)))} />
            <button onClick={() => setPicking(false)}>Done</button>
          </div>
        )}
      </div>
      <Note view={view} ids={ids} />
    </div>
  );
}

/** Each line's name and its value now, or at the moment pointed at. */
function Legend({ view, lines, onRemove }: { view: View; lines: Listed[]; onRemove: (id: string) => void }) {
  useLiveNumbers(view);
  const at = momentOf(view);
  return (
    <div className="live-legend">
      {lines.map((l) => {
        const v = valueAt(l.get(), at);
        return (
          <span key={l.id} className="live-key">
            <i style={{ background: l.color }} />
            {l.label} <b>{v === null ? "--" : (v * l.factor).toFixed(l.decimals)}</b>
            {l.unit && <span className="muted">{l.unit}</span>}
            <button className="live-remove" onClick={() => onRemove(l.id)} aria-label={`Remove ${l.label}`} title="Remove from the graph">
              ✕
            </button>
          </span>
        );
      })}
    </div>
  );
}

/** The line under the graphs: the moment pointed at, else why a value has no line. Its room is
 *  always there, so nothing moves. */
function Note({ view, ids }: { view: View; ids: string[] }) {
  useLiveNumbers(view);
  const connected = useStore(linkStore).connected;
  const at = view.cursor.get();
  const missing = ids.filter((id) => !view.feed.buffers.get(id)?.t.length);
  let text = "";
  if (at !== null) text = `Values at ${timeLabel(Number(((1 - at) * view.seconds).toFixed(1)))}`;
  else if (!connected) text = "Not connected.";
  else if (missing.some((id) => /^pid\d/.test(id))) text = "ArduPilot sends PID values only for the loops ticked under Stream (GCS_PID_MASK).";
  else if (missing.length) text = `Not received from the vehicle yet: ${missing.map((id) => sourceInfo(id)?.label ?? id).join(", ")}.`;
  return (
    <div className="live-note muted" title={text}>
      {text}
    </div>
  );
}
