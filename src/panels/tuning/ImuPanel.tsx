// DATA "Gyro / Accel" tab (issue #115): every onboard gyro and accelerometer the vehicle reports,
// together on one graph per axis, with how far each is from the others: to see one that drifts,
// is noisy or reads wrong. "ArduPilot check" compares them as ArduPilot's pre-arm check does
// (imu.ts): sample by sample, against the primary, as one vector.
import { useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore } from "../../core/store";
import { linkStore, vehicleStore } from "../../core/telemetry";
import { findParam, paramStore } from "../../vehicle/paramStore";
import { usePanelSetting } from "../instances";
import { GraphControls, rateOf, useGraphCss, useView, windowOf } from "./controls";
import {
  ACC_THRESH_DEFAULT,
  AXES,
  AVERAGE_MS,
  CONSISTENT_MS,
  IMUS,
  IMU_IDS,
  LIMITS,
  type Sensor,
  axisFromPrimary,
  checkAt,
  checkDifferences,
  compare,
  differences,
  imuId,
  primaryOf,
} from "./imu";
import { type Line, LivePlot, type View, momentOf, useLineColors, useLiveNumbers } from "./LivePlot";
import { type Buffer, useFeed, valueAt } from "./samples";

type Graphed = "readings" | "differences";

// Getters: `t` runs where they are shown, in the language of the moment. `consistent`,
// `inconsistent`: ArduPilot's pre-arm check's words for them.
const SENSORS: { sensor: Sensor; name: string; consistent: string; inconsistent: string; nothing: string; unit: string; least: number }[] = [
  {
    sensor: "Gyro",
    get name() {
      return t`Gyro`;
    },
    get consistent() {
      return t`Gyros consistent`;
    },
    get inconsistent() {
      return t`Gyros inconsistent`;
    },
    get nothing() {
      return t`Gyros: nothing to compare`;
    },
    unit: "°/s",
    least: 0.5,
  },
  {
    sensor: "Acc",
    get name() {
      return t`Accel`;
    },
    get consistent() {
      return t`Accels consistent`;
    },
    get inconsistent() {
      return t`Accels inconsistent`;
    },
    get nothing() {
      return t`Accels: nothing to compare`;
    },
    unit: "m/s²",
    least: 0.2,
  },
];
const DECIMALS = 2;

/** The ArduPilot check box's tooltip. */
function checkTitle(): string {
  const averageS = AVERAGE_MS / 1000;
  const consistentS = CONSISTENT_MS / 1000;
  return t`Compare the IMUs the way ArduPilot's pre-arm check does ("Gyros inconsistent", "Accels inconsistent").

Unticked (MCS's own view, to find a sensor that drifts or reads wrong): each axis on its own; each IMU's ${averageS} s average against the middle one; ⚠ when the highest and lowest are more than 5 °/s or 0.75 m/s² apart. Averaging hides short spikes.

Ticked (ArduPilot's rule): every sample, no averaging; each IMU against the primary one (IMU 1 unless it has failed) as one difference of all three axes together; the accelerometers' Z part of that difference is halved; limits 5 °/s for gyros, ARMING_ACCTHRESH (0.75 m/s² by default) for accelerometers and three times that for IMU 3. One sample over the limit fails the check, and it stays failed until every sample has agreed for ${consistentS} s, so a bump or vibration shows the message for at least that long. After a reboot ArduPilot reports it for about that long even when the IMUs agree.

MCS sees only the samples the vehicle sends (at most 50 a second; raise the message rate), while the board checks every one, so a spike that falls between them shows only in the board's own log.`;
}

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
          aria-label={t`What is graphed`}
          title={
            check
              ? t`Readings: what each sensor measures. Differences: each sample's difference from the primary IMU's, not averaged`
              : t`Readings: what each sensor measures. Differences: how far each is from the middle one (of two: from halfway between them), averaged over 1 s, which shows drift`
          }
        >
          <option value="readings">{t`Readings`}</option>
          <option value="differences">{t`Differences`}</option>
        </select>
        <label title={checkTitle()}>
          <input type="checkbox" checked={check} onChange={(e) => setCheck(e.target.checked)} /> <Trans>ArduPilot check</Trans>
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
  const threshold = thresh.value;
  const defaultThreshold = ACC_THRESH_DEFAULT;
  const thresholdNote = thresh.known
    ? t`ARMING_ACCTHRESH ${threshold} m/s², from the vehicle.`
    : t`ARMING_ACCTHRESH not read from the vehicle: its default, ${defaultThreshold} m/s², is used.`;
  return (
    <div className="imu-check" aria-label={t`ArduPilot check`}>
      {SENSORS.map(({ sensor, consistent, inconsistent, nothing, unit }) => {
        const axes = axesOf(view, sensor);
        const primary = primaryOf(axes);
        const r = checkAt(checkDifferences(axes, sensor, at - CONSISTENT_MS), sensor, thresh.value, at);
        const compared = r.peak.some((p) => p !== null);
        const word = r.failing ? inconsistent : consistent;
        const imu = primary === null ? "?" : IMUS[primary];
        const seconds = CONSISTENT_MS / 1000;
        const title =
          t`Each IMU's largest difference from the primary (IMU ${imu}) in the last ${seconds} s, against ArduPilot's limit, ${unit}.` +
          (sensor === "Acc" ? ` ${thresholdNote}` : "");
        return (
          <span key={sensor} className="imu-check-sensor" title={title}>
            {!compared ? (
              <span className="muted">{nothing}</span>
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
                {r.failing && <span className="muted">{passesText(Math.ceil(r.passesIn / 1000))}</span>}
              </>
            )}
          </span>
        );
      })}
    </div>
  );
}

type AxisGraphProps = (typeof SENSORS)[number] & { view: View; axis: string; graphed: Graphed; check: boolean; showTimes: boolean };

function passesText(seconds: number): string {
  return t`passes ${seconds} s after they agree`;
}

/** An IMU's legend tooltip: its value, and its difference from the primary or the middle one. */
function imuTitle(n: number, value: string, difference: string | null, check: boolean): string {
  if (difference === null) return t`IMU ${n}: ${value}`;
  return check ? t`IMU ${n}: ${value}, ${difference} from the primary` : t`IMU ${n}: ${value}, ${difference} from the middle`;
}

function spreadTitle(limit: string): string {
  return t`Between the highest and the lowest. ⚠ above ${limit}`;
}

/** The spread between the IMUs, and the one that disagrees most when it can be told. */
function spreadText(spread: string, odd: number | null): string {
  return odd === null ? t`spread ${spread}` : t`spread ${spread} (IMU ${odd})`;
}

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
  const sensorAxis = t`${name} ${axis}`;
  return (
    <section className="live-lane" aria-label={sensorAxis}>
      <div className="live-legend">
        <span className="live-title">
          {name} {axis} <span className="muted">{unit}</span>
        </span>
        {IMUS.map((n, i) => {
          const { value, from } = sample(i);
          if (value === null) return null;
          return (
            <span key={n} className="live-key" title={imuTitle(n, `${value.toFixed(3)} ${unit}`, from === null ? null : signed(from, 3), check)}>
              <i style={{ background: colors[i] }} />
              {n} <b>{graphed === "readings" ? value.toFixed(DECIMALS) : from === null ? "--" : signed(from, DECIMALS)}</b>
            </span>
          );
        })}
        {!check && spread !== null && (
          <span className={`imu-spread ${high ? "high" : "muted"}`} title={spreadTitle(`${LIMITS[sensor]} ${unit}`)}>
            {high ? "⚠ " : ""}
            {spreadText(spread.toFixed(DECIMALS), high && odd !== null ? IMUS[odd] : null)}
          </span>
        )}
      </div>
      <LivePlot view={view} lines={lines} least={least} showTimes={showTimes} label={t`${sensorAxis} of each IMU over time`} />
    </section>
  );
}

/** The line under the graphs: what the numbers are, and what can't be told. */
function Note({ view, check }: { view: View; check: boolean }) {
  useLiveNumbers(view);
  const connected = useStore(linkStore).connected;
  const heard = IMUS.filter((n) => view.feed.buffers.get(imuId(n, "Gyro", "X"))?.t.length);
  const averageS = AVERAGE_MS / 1000;
  let text = check
    ? t`1, 2, 3: the IMUs. Numbers are single samples, compared as ArduPilot's pre-arm check does.`
    : t`1, 2, 3: the IMUs. Numbers are averages over ${averageS} s.`;
  if (!connected) text = t`Not connected.`;
  else if (!heard.length) text = t`No gyro or accelerometer values received from the vehicle yet.`;
  else if (heard.length === 1) {
    const only = heard[0];
    text = t`The vehicle reports only IMU ${only}: nothing to compare it with.`;
  } else if (heard.length === 2 && !check) text += ` ${t`With two, which one is wrong can't be told from this alone.`}`;
  return (
    <div className="live-note muted" title={text}>
      {text}
    </div>
  );
}
