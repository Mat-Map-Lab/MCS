// DATA "Gyro / Accel" tab (issue #115): every onboard gyro and accelerometer the vehicle reports,
// together on one graph per axis, with how far each is from the others: to see one that drifts,
// is noisy or reads wrong.
import { useRef } from "react";
import { useStore } from "../../core/store";
import { linkStore } from "../../core/telemetry";
import { usePanelSetting } from "../instances";
import { GraphControls, rateOf, useGraphCss, useView, windowOf } from "./controls";
import { AXES, AVERAGE_MS, IMUS, IMU_IDS, LIMITS, type Sensor, compare, differences, imuId } from "./imu";
import { type Line, LivePlot, type View, momentOf, useLineColors, useLiveNumbers } from "./LivePlot";
import { type Buffer, useFeed } from "./samples";

type Graphed = "readings" | "differences";

const SENSORS: { sensor: Sensor; name: string; unit: string; least: number }[] = [
  { sensor: "Gyro", name: "Gyro", unit: "°/s", least: 0.5 },
  { sensor: "Acc", name: "Accel", unit: "m/s²", least: 0.2 },
];
const DECIMALS = 2;

export function ImuPanel() {
  const root = useRef<HTMLDivElement>(null);
  useGraphCss(root);
  const [savedWindow, setSeconds] = usePanelSetting<number>("imu.window", 30);
  const [savedRate, setRate] = usePanelSetting<number>("imu.rate", 0);
  const [savedGraphed, setGraphed] = usePanelSetting<Graphed>("imu.view", "readings");
  const rate = rateOf(savedRate);
  const seconds = windowOf(savedWindow);
  const graphed: Graphed = savedGraphed === "differences" ? "differences" : "readings";
  const feed = useFeed(IMU_IDS, rate, root);
  const { view, setPaused } = useView(feed, seconds);
  return (
    <div className="live-graphs" ref={root}>
      <div className="panel-toolbar live-toolbar">
        <select
          value={graphed}
          onChange={(e) => setGraphed(e.target.value as Graphed)}
          aria-label="What is graphed"
          title="Readings: what each sensor measures. Differences: how far each is from the middle one (of two: from halfway between them), averaged over 1 s, which shows drift"
        >
          <option value="readings">Readings</option>
          <option value="differences">Differences</option>
        </select>
        <GraphControls seconds={seconds} setSeconds={setSeconds} rate={rate} setRate={setRate} paused={view.paused !== null} setPaused={setPaused} />
      </div>
      <div className="imu-grid">
        {AXES.flatMap((axis, row) =>
          SENSORS.map((s) => <AxisGraph key={s.sensor + axis} view={view} axis={axis} graphed={graphed} showTimes={row === AXES.length - 1} {...s} />),
        )}
      </div>
      <Note view={view} />
    </div>
  );
}

const signed = (v: number, decimals: number) => {
  const size = Math.abs(v).toFixed(decimals);
  return Number(size) === 0 ? size : `${v < 0 ? "−" : "+"}${size}`;
};

type AxisGraphProps = (typeof SENSORS)[number] & { view: View; axis: string; graphed: Graphed; showTimes: boolean };

/** One axis of the gyros, or of the accelerometers. */
function AxisGraph({ view, axis, sensor, name, unit, least, graphed, showTimes }: AxisGraphProps) {
  useLiveNumbers(view);
  const colors = useLineColors();
  const { feed } = view;
  const buffers = () => IMUS.map((n) => feed.buffers.get(imuId(n, sensor, axis)));
  // Worked out once per drawing, for all its lines.
  const worked = useRef<{ now: number; from: number; out: Buffer[] } | null>(null);
  const difference = (i: number) => {
    const from = (view.paused ?? feed.now) - view.seconds * 1000;
    if (worked.current?.now !== feed.now || worked.current.from !== from) {
      worked.current = { now: feed.now, from, out: differences(buffers(), from) };
    }
    return worked.current.out[i];
  };
  const lines: Line[] = IMUS.map((n, i) => ({
    id: String(n),
    color: colors[i],
    factor: 1,
    get: () => (graphed === "readings" ? feed.buffers.get(imuId(n, sensor, axis)) : difference(i)),
  }));
  const { means, off, spread, odd } = compare(buffers(), momentOf(view));
  const high = spread !== null && spread > LIMITS[sensor];
  return (
    <section className="live-lane" aria-label={`${name} ${axis}`}>
      <div className="live-legend">
        <span className="live-title">{name} {axis} <span className="muted">{unit}</span></span>
        {IMUS.map((n, i) => {
          const mean = means[i];
          const from = off[i];
          if (mean === null) return null;
          return (
            <span key={n} className="live-key" title={`IMU ${n}: ${mean.toFixed(3)} ${unit}${from === null ? "" : `, ${signed(from, 3)} from the middle`}`}>
              <i style={{ background: colors[i] }} />
              {n} <b>{graphed === "readings" ? mean.toFixed(DECIMALS) : from === null ? "--" : signed(from, DECIMALS)}</b>
            </span>
          );
        })}
        {spread !== null && (
          <span className={`imu-spread ${high ? "high" : "muted"}`} title={`Between the highest and the lowest. ⚠ above ${LIMITS[sensor]} ${unit}`}>
            {high ? "⚠ " : ""}spread {spread.toFixed(DECIMALS)}{high && odd !== null ? ` (IMU ${IMUS[odd]})` : ""}
          </span>
        )}
      </div>
      <LivePlot view={view} lines={lines} least={least} showTimes={showTimes} label={`${name} ${axis} of each IMU over time`} />
    </section>
  );
}

/** The line under the graphs: what the numbers are, and what can't be told. */
function Note({ view }: { view: View }) {
  useLiveNumbers(view);
  const connected = useStore(linkStore).connected;
  const heard = IMUS.filter((n) => view.feed.buffers.get(imuId(n, "Gyro", "X"))?.t.length);
  let text = `1, 2, 3: the IMUs. Numbers are averages over ${AVERAGE_MS / 1000} s.`;
  if (!connected) text = "Not connected.";
  else if (!heard.length) text = "No gyro or accelerometer values received from the vehicle yet.";
  else if (heard.length === 1) text = `The vehicle reports only IMU ${heard[0]}: nothing to compare it with.`;
  else if (heard.length === 2) text += " With two, which one is wrong can't be told from this alone.";
  return <div className="live-note muted" title={text}>{text}</div>;
}
