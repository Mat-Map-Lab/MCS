// VEHICLE > Tuning's live graph: one PID loop as the vehicle runs it (PID_TUNING), desired over
// achieved on top and the P / I / D / FF terms under it on the same time, while its gains are
// edited below. ArduPilot's tuning guides tune by this comparison (rover-tuning-steering-rate.html:
// "compare pidachieved with piddesired"). Built on DATA > Data Graph's graphs (samples kept in Rust,
// graphs.rs; the faster rate asked only while the graph shows), and the shared GCS_PID_MASK editor.
import { t } from "@lingui/core/macro";
import { useRef } from "react";
import { useStore } from "../core/store";
import { linkStore } from "../core/telemetry";
import { GraphControls, rateOf, useGraphCss, useView, windowOf } from "../panels/tuning/controls";
import { type Line, LivePlot, type View, momentOf, timeLabel, useLineColors, useLiveNumbers } from "../panels/tuning/LivePlot";
import { useFeed, valueAt } from "../panels/tuning/samples";
import { useSetting } from "../core/settings";
import { type PidLoop, pidIds } from "./pidLoops";
import { PidStream } from "./PidStream";

export const GRAPH_LOOP_KEY = "vehicleTuning.graph.loop";
const WINDOW_KEY = "vehicleTuning.graph.window";
const RATE_KEY = "vehicleTuning.graph.rate";
/** Asked of the vehicle while the graph shows: its own rate for PID_TUNING may be slow or none. */
const DEFAULT_HZ = 10;

interface Named extends Line {
  label: string;
  unit?: string;
}

export function PidLiveGraph(props: { loops: PidLoop[]; loop: PidLoop | undefined; onLoop: (l: PidLoop) => void; maskOn: boolean }) {
  const { loops, loop } = props;
  const root = useRef<HTMLDivElement>(null);
  useGraphCss(root);
  const [savedWindow, setSeconds] = useSetting<number>(WINDOW_KEY, 10);
  const [savedRate, setRate] = useSetting<number>(RATE_KEY, DEFAULT_HZ);
  const seconds = windowOf(savedWindow);
  const rate = rateOf(savedRate);
  const colors = useLineColors();
  const ids = loop ? pidIds(loop) : { response: [], terms: [] };
  const feed = useFeed([...ids.response, ...ids.terms], rate, root);
  const { view, setPaused } = useView(feed, seconds);
  const line = (id: string, label: string, color: number, unit?: PidLoop["unit"]): Named => ({
    id,
    label,
    unit: unit?.label,
    color: colors[color],
    factor: unit?.scale ?? 1,
    get: () => feed.buffers.get(id),
  });
  const u = loop?.unit;
  const response = ids.response.length
    ? [
        line(ids.response[0], t({ message: "Desired", context: "PID graph line" }), 0, u),
        line(ids.response[1], t({ message: "Achieved", context: "PID graph line" }), 1, u),
      ]
    : [];
  const loopName = loop?.label ?? "PID";
  const terms = ids.terms.map((id, i) => line(id, ["P", "I", "D", "FF"][i], i + 2));

  return (
    <div className="pid-graph live-graphs" ref={root}>
      <div className="panel-toolbar live-toolbar">
        <select
          aria-label={t`Loop graphed`}
          value={loop?.id ?? ""}
          onChange={(e) => {
            const l = loops.find((x) => x.id === e.target.value);
            if (l) props.onLoop(l);
          }}
          title={t`The PID loop graphed`}
        >
          {loops.map((l) => (
            <option key={l.id} value={l.id}>
              {l.label}
            </option>
          ))}
        </select>
        <GraphControls seconds={seconds} setSeconds={setSeconds} rate={rate} setRate={setRate} paused={view.paused !== null} setPaused={setPaused} />
        <span className="sep" />
        <PidStream />
      </div>
      <div className="pid-graph-lanes">
        <section className="live-lane">
          <Legend view={view} lines={response} />
          <LivePlot view={view} lines={response} least={u ? 1 : 0.02} showTimes={false} label={t`${loopName} desired and achieved over time`} />
        </section>
        <section className="live-lane">
          <Legend view={view} lines={terms} />
          <LivePlot view={view} lines={terms} least={0.02} showTimes label={t`${loopName} P, I, D and feed-forward over time`} />
        </section>
      </div>
      <Note view={view} ids={ids.response} loop={loop} maskOn={props.maskOn} />
    </div>
  );
}

function Legend({ view, lines }: { view: View; lines: Named[] }) {
  useLiveNumbers(view);
  const at = momentOf(view);
  return (
    <div className="live-legend">
      {lines.map((l) => {
        const v = valueAt(l.get(), at);
        return (
          <span key={l.id} className="live-key">
            <i style={{ background: l.color }} />
            {l.label} <b>{v === null ? "--" : (v * l.factor).toFixed(l.unit ? 1 : 3)}</b>
            {l.unit && <span className="muted">{l.unit}</span>}
          </span>
        );
      })}
    </div>
  );
}

/** Why there are no lines, or the moment pointed at. Its room is always there, so nothing moves. */
function Note({ view, ids, loop, maskOn }: { view: View; ids: string[]; loop: PidLoop | undefined; maskOn: boolean }) {
  useLiveNumbers(view);
  const connected = useStore(linkStore).connected;
  const at = view.cursor.get();
  const none = !ids.some((id) => view.feed.buffers.get(id)?.t.length);
  const unit = loop?.unit?.label;
  const name = loop?.label ?? "";
  const when = loop?.when ?? "";
  let text = unit
    ? t`Desired and achieved in ${unit}; P, I, D and FF as the vehicle sends them (PID_TUNING).`
    : t`Values as the vehicle sends them (PID_TUNING).`;
  if (at !== null) {
    const moment = timeLabel(Number(((1 - at) * view.seconds).toFixed(1)));
    text = t`Values at ${moment}`;
  } else if (!connected) text = t`Not connected.`;
  else if (!loop) text = t`This vehicle has no PID loops to stream (no GCS_PID_MASK).`;
  else if (none && !maskOn) text = t`Tick ${name} under Stream to have the vehicle send it.`;
  else if (none) text = when ? t`Nothing received yet for ${name}. ${when}` : t`Nothing received yet for ${name}.`;
  return (
    <div className="live-note muted" title={text}>
      {text}
    </div>
  );
}
