// DATA "Gyro / Accel" tab (issue #115): every onboard gyro and accelerometer the vehicle reports,
// together on one graph per axis, with how far each is from the others: to see one that drifts,
// is noisy or reads wrong. "ArduPilot check" compares them as ArduPilot's pre-arm check does
// (imu.ts): sample by sample, against the primary, as one vector.
import { useRef } from "react";
import { useStore } from "../../core/store";
import { linkStore, vehicleStore } from "../../core/telemetry";
import { findParam, paramStore } from "../../vehicle/paramStore";
import { usePanelSetting } from "../instances";
import { GraphControls, rateOf, useGraphCss, useView, windowOf } from "./controls";
import {
  ACC_THRESH_DEFAULT, AXES, AVERAGE_MS, CONSISTENT_MS, IMUS, IMU_IDS, LIMITS, type Sensor,
  axisFromPrimary, checkAt, checkDifferences, compare, differences, imuId, primaryOf,
} from "./imu";
import { type Line, LivePlot, type View, momentOf, useLineColors, useLiveNumbers } from "./LivePlot";
import { type Buffer, useFeed, valueAt } from "./samples";

type Graphed = "readings" | "differences";

const SENSORS: { sensor: Sensor; name: string; unit: string; least: number }[] = [
  { sensor: "Gyro", name: "Gyro", unit: "°/s", least: 0.5 },
  { sensor: "Acc", name: "Accel", unit: "m/s²", least: 0.2 },
];
const DECIMALS = 2;

const CHECK_TITLE =
  "Compare the IMUs the way ArduPilot's pre-arm check does (\"Gyros inconsistent\", \"Accels inconsistent\").\n\n" +
  `Unticked (MCS's own view, to find a sensor that drifts or reads wrong): each axis on its own; each IMU's ${AVERAGE_MS / 1000} s ` +
  "average against the middle one; ⚠ when the highest and lowest are more than 5 °/s or 0.75 m/s² apart. " +
  "Averaging hides short spikes.\n\n" +
  "Ticked (ArduPilot's rule): every sample, no averaging; each IMU against the primary one (IMU 1 unless it has failed) " +
  "as one difference of all three axes together; the accelerometers' Z part of that difference is halved; limits 5 °/s for gyros, " +
  "ARMING_ACCTHRESH (0.75 m/s² by default) for accelerometers and three times that for IMU 3. One sample over the limit " +
  `fails the check, and it stays failed until every sample has agreed for ${CONSISTENT_MS / 1000} s, so a bump or vibration ` +
  "shows the message for at least that long. After a reboot ArduPilot reports it for about that long even when the IMUs agree.\n\n" +
  "MCS sees only the samples the vehicle sends (at most 50 a second; raise the message rate), while the board checks every one, " +
  "so a spike that falls between them shows only in the board's own log.";

export function ImuPanel() {
  const root = useRef<HTMLDivElement>(null);
  useGraphCss(root);
  const [savedWindow, setSeconds] = usePanelSetting<number>("imu.window", 30);
  const [savedRate, setRate] = usePanelSetting<number>("imu.rate", 0);
  const [savedGraphed, setGraphed] = usePanelSetting<Graphed>("imu.view", "readings");
  const [savedCheck, setCheck] = usePanelSetting<boolean>("imu.apCheck", true);
  const rate = rateOf(savedRate);
  const seconds = windowOf(savedWindow);
  const graphed: Graphed = savedGraphed === "differences" ? "differences" : "readings";
  const check = savedCheck !== false;
  const feed = useFeed(IMU_IDS, rate, root);
  const { view, setPaused } = useView(feed, seconds);
  return (
    <div className="live-graphs" ref={root}>
      <div className="panel-toolbar live-toolbar">
        <select
          value={graphed}
          onChange={(e) => setGraphed(e.target.value as Graphed)}
          aria-label="What is graphed"
          title={
            check
              ? "Readings: what each sensor measures. Differences: each sample's difference from the primary IMU's, not averaged"
              : "Readings: what each sensor measures. Differences: how far each is from the middle one (of two: from halfway between them), averaged over 1 s, which shows drift"
          }
        >
          <option value="readings">Readings</option>
          <option value="differences">Differences</option>
        </select>
        <label title={CHECK_TITLE}>
          <input type="checkbox" checked={check} onChange={(e) => setCheck(e.target.checked)} /> ArduPilot check
        </label>
        <GraphControls seconds={seconds} setSeconds={setSeconds} rate={rate} setRate={setRate} paused={view.paused !== null} setPaused={setPaused} />
      </div>
      {check && <CheckLine view={view} />}
      <div className="imu-grid">
        {AXES.flatMap((axis, row) =>
          SENSORS.map((s) => (
            <AxisGraph key={s.sensor + axis} view={view} axis={axis} graphed={graphed} check={check} showTimes={row === AXES.length - 1} {...s} />
          )),
        )}
      </div>
      <Note view={view} check={check} />
    </div>
  );
}

const signed = (v: number, decimals: number) => {
  const size = Math.abs(v).toFixed(decimals);
  return Number(size) === 0 ? size : `${v < 0 ? "−" : "+"}${size}`;
};

/** One sensor's three axes, `[axis][imu]`. */
const axesOf = (view: View, sensor: Sensor) => AXES.map((a) => IMUS.map((n) => view.feed.buffers.get(imuId(n, sensor, a))));

/** ARMING_ACCTHRESH as the vehicle has it, when its parameters were read. */
function useAccThresh(): { value: number; known: boolean } {
  useStore(paramStore);
  const v = useStore(vehicleStore);
  const p = v ? findParam(v.sysid, ["ARMING_ACCTHRESH"]) : undefined;
  return p ? { value: p.value, known: true } : { value: ACC_THRESH_DEFAULT, known: false };
}

/** What ArduPilot's pre-arm check would say at the moment shown, gyros then accelerometers. */
function CheckLine({ view }: { view: View }) {
  useLiveNumbers(view);
  const thresh = useAccThresh();
  const at = momentOf(view);
  const thresholdNote = thresh.known
    ? `ARMING_ACCTHRESH ${thresh.value} m/s², from the vehicle.`
    : `ARMING_ACCTHRESH not read from the vehicle: its default, ${ACC_THRESH_DEFAULT} m/s², is used.`;
  return (
    <div className="imu-check" aria-label="ArduPilot check">
      {SENSORS.map(({ sensor, name, unit }) => {
        const axes = axesOf(view, sensor);
        const primary = primaryOf(axes);
        const r = checkAt(checkDifferences(axes, sensor, at - CONSISTENT_MS), sensor, thresh.value, at);
        const compared = r.peak.some((p) => p !== null);
        const word = `${name}s ${r.failing ? "inconsistent" : "consistent"}`;
        const title =
          `Each IMU's largest difference from the primary (IMU ${primary === null ? "?" : IMUS[primary]}) in the last ${CONSISTENT_MS / 1000} s, ` +
          `against ArduPilot's limit, ${unit}.` + (sensor === "Acc" ? ` ${thresholdNote}` : "");
        return (
          <span key={sensor} className="imu-check-sensor" title={title}>
            {!compared ? (
              <span className="muted">{name}s: nothing to compare</span>
            ) : (
              <>
                <b className={r.failing ? "high" : ""}>{r.failing ? `⚠ ${word}` : `✓ ${word}`}</b>
                {r.peak.map((p, i) =>
                  p === null ? null : (
                    <span key={i} className={p > r.limit[i] ? "high" : ""}>
                      {IMUS[i]}: {p.toFixed(DECIMALS)} / {r.limit[i].toFixed(DECIMALS)}
                    </span>
                  ),
                )}
                {r.failing && <span className="muted">passes {Math.ceil(r.passesIn / 1000)} s after they agree</span>}
              </>
            )}
          </span>
        );
      })}
    </div>
  );
}

type AxisGraphProps = (typeof SENSORS)[number] & { view: View; axis: string; graphed: Graphed; check: boolean; showTimes: boolean };

/** One axis of the gyros, or of the accelerometers. */
function AxisGraph({ view, axis, sensor, name, unit, least, graphed, check, showTimes }: AxisGraphProps) {
  useLiveNumbers(view);
  const colors = useLineColors();
  const { feed } = view;
  const buffers = () => IMUS.map((n) => feed.buffers.get(imuId(n, sensor, axis)));
  const primaryIndex = () => {
    const i = buffers().findIndex((b) => !!b?.t.length);
    return i < 0 ? null : i;
  };
  // Worked out once per drawing, for all its lines.
  const worked = useRef<{ now: number; from: number; check: boolean; out: Buffer[] } | null>(null);
  const difference = (i: number, from = (view.paused ?? feed.now) - view.seconds * 1000) => {
    const w = worked.current;
    if (w?.now !== feed.now || w.from !== from || w.check !== check) {
      const out = check ? axisFromPrimary(buffers(), primaryIndex(), from) : differences(buffers(), from);
      worked.current = { now: feed.now, from, check, out };
    }
    return worked.current!.out[i];
  };
  const lines: Line[] = IMUS.map((n, i) => ({
    id: String(n),
    color: colors[i],
    factor: 1,
    get: () => (graphed === "readings" ? feed.buffers.get(imuId(n, sensor, axis)) : difference(i)),
  }));
  const at = momentOf(view);
  const { means, off, spread, odd } = compare(buffers(), at);
  const high = spread !== null && spread > LIMITS[sensor];
  // Ticked: the sample at the moment, not an average, and its difference from the primary's.
  const sample = (i: number): { value: number | null; from: number | null } => {
    if (!check) return { value: means[i], from: off[i] };
    const value = valueAt(buffers()[i], at);
    const p = primaryIndex();
    const theirs = p === null ? null : valueAt(buffers()[p], at);
    return { value, from: value === null || theirs === null ? null : value - theirs };
  };
  const relative = check ? "from the primary" : "from the middle";
  return (
    <section className="live-lane" aria-label={`${name} ${axis}`}>
      <div className="live-legend">
        <span className="live-title">{name} {axis} <span className="muted">{unit}</span></span>
        {IMUS.map((n, i) => {
          const { value, from } = sample(i);
          if (value === null) return null;
          return (
            <span key={n} className="live-key" title={`IMU ${n}: ${value.toFixed(3)} ${unit}${from === null ? "" : `, ${signed(from, 3)} ${relative}`}`}>
              <i style={{ background: colors[i] }} />
              {n} <b>{graphed === "readings" ? value.toFixed(DECIMALS) : from === null ? "--" : signed(from, DECIMALS)}</b>
            </span>
          );
        })}
        {!check && spread !== null && (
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
function Note({ view, check }: { view: View; check: boolean }) {
  useLiveNumbers(view);
  const connected = useStore(linkStore).connected;
  const heard = IMUS.filter((n) => view.feed.buffers.get(imuId(n, "Gyro", "X"))?.t.length);
  let text = check
    ? "1, 2, 3: the IMUs. Numbers are single samples, compared as ArduPilot's pre-arm check does."
    : `1, 2, 3: the IMUs. Numbers are averages over ${AVERAGE_MS / 1000} s.`;
  if (!connected) text = "Not connected.";
  else if (!heard.length) text = "No gyro or accelerometer values received from the vehicle yet.";
  else if (heard.length === 1) text = `The vehicle reports only IMU ${heard[0]}: nothing to compare it with.`;
  else if (heard.length === 2 && !check) text += " With two, which one is wrong can't be told from this alone.";
  return <div className="live-note muted" title={text}>{text}</div>;
}
