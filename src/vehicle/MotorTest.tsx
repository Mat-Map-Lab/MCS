// VEHICLE > Motor Test (ArduCopter, QuadPlane): spin each motor on its own to check that it is
// connected to the right output and turns the right way, with a diagram of where each motor sits
// and which way it should turn, from FRAME_CLASS / FRAME_TYPE (Q_FRAME_… on a QuadPlane).
//
// The autopilot tests by letter (A = the first motor clockwise from the front), spins one motor at
// a time and stops by itself after the duration; "all in sequence" is its own sequence (each motor
// in turn). It arms the motors while a test runs and disarms them when it ends, so the vehicle's
// armed state is the truth: armed = a test may be running (Stop), and a new test starts only from
// disarmed. The page's own record of its test (which motor turns now) is only for the drawing; a
// disarmed report clears it. "Accepted" is never proof of a stop: see `stop`.
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import type { SetupCommand } from "../core/types";
import { FRAME_CLASS_NAMES, type FrameLayout, type MotorPos, frameLayout, frameParams, motorCount, testLetter } from "./motorLayout";
import { SetupSection, SetupToolbar, VehicleMessages, useSetupState } from "./setupKit";
import { api } from "../core/api";
import "./motorTest.css";

const DEFAULT_THROTTLE = 5; // percent
const DEFAULT_DURATION = 2; // s
/** Longest test per motor, s: ArduCopter's (calibration.rs MOTOR_TEST_MAX_S), ArduPlane's
 *  (QuadPlane, MOTOR_TEST_TIMEOUT_MS_MAX). */
const MAX_DURATION_COPTER = 600;
const MAX_DURATION_PLANE = 30;
/** After a start or a stop, a disarmed report counts from this long after it (heartbeats come at
 *  1 Hz; one sent before the command arrived must not count), ms. */
export const STOP_SETTLE_MS = 1500;
/** Still armed this long after Stop: not confirmed, ms. */
export const STOP_CONFIRM_MS = 4000;
/** ArduPlane runs at most this many motors in one sequence. */
const PLANE_MAX_SEQUENCE = 8;

/** A test the page started: which motor (test order) from when, for how long. */
interface Running {
  first: number;
  count: number;
  duration: number;
  /** Date.now() when the vehicle accepted it. */
  start: number;
}

/** When a running test ends: each motor runs `duration`, then rests half that before the next. */
const endOf = (r: Running) => r.start + 1000 * r.duration * (r.count + 0.5 * (r.count - 1));

/** The motor (test order) a running test spins at `now`, or null while it rests between two. */
export function spinningNow(r: Running, now: number): number | null {
  const t = (now - r.start) / 1000;
  if (t < 0 || now >= endOf(r)) return null;
  const slot = r.duration * 1.5;
  const i = Math.floor(t / slot);
  return t - i * slot < r.duration ? r.first + i : null;
}

export function MotorTest() {
  const st = useSetupState(200);
  // Only the connected vehicle's own parameters: a list kept from another vehicle would label
  // its motors with the wrong frame.
  const get = (name: string) => (st.editable ? st.s.byName.get(name)?.value : undefined);
  const [throttle, setThrottle] = useState(DEFAULT_THROTTLE);
  const [duration, setDuration] = useState(DEFAULT_DURATION);
  const [running, setRunning] = useState<Running | null>(null);
  const [starting, setStarting] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [since, setSince] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  /** Bumped by Stop and by a change of vehicle: a start answered after that isn't shown as running. */
  const generation = useRef(0);
  /** A Stop the vehicle accepted, waiting for it to report disarmed. */
  const [stopWatch, setStopWatch] = useState<{ sysid: number; sent: number; generation: number; doc: Document } | null>(null);

  // Redraw while a test runs (which motor turns), and forget it once it has ended.
  useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(() => {
      const n = Date.now();
      setNow(n);
      if (n >= endOf(running) + 1000) setRunning(null);
    }, 100);
    return () => window.clearInterval(timer);
  }, [running]);

  // A different vehicle (or none): whatever ran there isn't ours to show.
  const sysid = st.vehicle?.sysid;
  useEffect(() => {
    generation.current++;
    setRunning(null);
    setStopWatch(null);
  }, [sysid]);

  // The vehicle disarmed: no test runs, whatever the page's record says (also after a Stop whose
  // confirmation ran out).
  useEffect(() => {
    if (running && st.vehicle?.armed === false && now - running.start >= STOP_SETTLE_MS) setRunning(null);
  }, [running, now, st.vehicle?.armed]);

  // After Stop: stopped once the vehicle reports disarmed (the autopilot disarms the motors when a
  // test ends), seen at least STOP_SETTLE_MS after sending, so a heartbeat from before can't count.
  const armed = st.vehicle?.armed;
  useEffect(() => {
    if (!stopWatch) return;
    const timer = window.setInterval(() => setNow(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [stopWatch]);
  useEffect(() => {
    if (!stopWatch) return;
    if (generation.current !== stopWatch.generation || sysid !== stopWatch.sysid) {
      setStopWatch(null);
      return;
    }
    const age = now - stopWatch.sent;
    if (age >= STOP_SETTLE_MS && armed === false) {
      setStopWatch(null);
      setRunning(null);
      toast(t`Motor test stopped`, { severity: "info", doc: stopWatch.doc });
    } else if (age >= STOP_CONFIRM_MS) {
      setStopWatch(null);
      toast(t`Stop not confirmed: the vehicle still reports armed. Press Stop again.`, { severity: "warn", doc: stopWatch.doc });
    }
  }, [now, stopWatch, armed, sysid]);

  if (st.firmware === "Px4") {
    return <Unsupported text={t`Motor Test is for ArduPilot multicopters and QuadPlanes. On PX4 use QGroundControl's Actuators page.`} />;
  }
  const which = frameParams(get);
  if (st.firmware === "ArduRover" || st.firmware === "ArduSub" || (st.editable && st.s.params.length > 0 && !which)) {
    return (
      <Unsupported
        text={
          st.firmware === "ArduPlane"
            ? t`Motor Test is for multicopters and QuadPlanes: this plane has no VTOL motors (Q_ENABLE is 0). Servo Output shows its outputs.`
            : t`Motor Test is for ArduPilot multicopters and QuadPlanes.`
        }
      />
    );
  }

  const plane = st.firmware === "ArduPlane";
  const maxDuration = plane ? MAX_DURATION_PLANE : MAX_DURATION_COPTER;
  const cls = which ? get(which.cls) : undefined;
  const type = which ? get(which.type) : undefined;
  const layout = frameLayout(cls, type);
  const count = motorCount(layout, get);
  const sequenceCount = plane ? Math.min(count, PLANE_MAX_SEQUENCE) : count;
  const vehicle = st.vehicle;
  const ourTest = running !== null && now < endOf(running) + 1000;
  const blocked = !vehicle
    ? t`Connect a vehicle first`
    : !st.live
      ? t`The vehicle isn't connected (no heartbeat)`
      : !st.editable
        ? t`Read this vehicle's parameters first (Refresh Params): the frame comes from them`
        : vehicle.armed && !ourTest && !stopWatch
          ? t`The vehicle is armed (a motor test arms it too): Stop, or disarm it first`
          : null;
  const badInput = !(throttle >= 0 && throttle <= 100)
    ? t`Throttle is 0 to 100 %`
    : !(duration > 0 && duration <= maxDuration)
      ? plane
        ? t`Duration is above 0 and at most ${maxDuration} s on a QuadPlane`
        : t`Duration is above 0 and at most ${maxDuration} s`
      : null;
  // A new test only from disarmed, with no start or stop still waiting for its answer.
  const canSpin = !blocked && !badInput && !vehicle?.armed && !starting && !stopping && !stopWatch && !ourTest;
  const spinning = running ? spinningNow(running, now) : null;

  const send = async (command: SetupCommand, what: string, doc?: Document): Promise<boolean> => {
    if (sysid === undefined) return false;
    setSince((s) => s ?? Date.now());
    try {
      await api.setupCommand(sysid, command);
      return true;
    } catch (e) {
      // No answer isn't "not sent": the vehicle may have the command and be running it.
      const unsure = String(e) === "no answer" && command.kind === "motorTest";
      const error = String(e);
      toast(unsure ? t`${what}: ${error}. The test may have started: watch the motors and use Stop` : `${what}: ${error}`, { doc });
      return false;
    }
  };
  const spin = async (first: number, n: number) => {
    const g = generation.current;
    setStarting(true);
    try {
      const letter = testLetter(first);
      const ok = await send(
        { kind: "motorTest", motor: first, throttle, duration, count: n },
        n > 1 ? t`Motor test (all in sequence)` : t`Motor test ${letter}`,
      );
      // Not after Stop or another vehicle: that start's answer came too late to show.
      if (ok && generation.current === g) setRunning({ first, count: n, duration, start: Date.now() });
    } finally {
      setStarting(false);
    }
  };
  // Never waits for a start's answer: the motor may already turn. The vehicle's "accepted" isn't
  // taken as proof: a start and a stop are the same command, so a late answer to the start can
  // answer the stop too. Stopped = the vehicle reports disarmed afterwards (stopWatch).
  const stop = async (e: React.MouseEvent) => {
    const doc = e.currentTarget.ownerDocument;
    const g = ++generation.current;
    const target = sysid;
    const sent = Date.now();
    setStopping(true);
    try {
      const what = plane
        ? t`Stop (ArduPlane 4.5 and older can't stop a running test: it ends by itself after the duration)`
        : t({ message: "Stop", context: "command being sent: stop the motor test" });
      const ok = await send({ kind: "motorTestStop" }, what, doc);
      // Not if another vehicle was picked meanwhile: its test isn't this stop's.
      if (ok && target !== undefined && generation.current === g) setStopWatch({ sysid: target, sent, generation: g, doc });
    } finally {
      setStopping(false);
    }
  };

  const letters = Array.from({ length: count }, (_, i) => i + 1);
  const motorAt = (order: number) => layout?.motors.find((m) => m.order === order);
  const spinLabel = (order: number) => {
    const m = motorAt(order);
    const letter = testLetter(order);
    const n = m?.n ?? 0;
    return m ? t`${letter} (Motor ${n})` : letter;
  };
  const frameName = layout?.name ?? "";
  const className = cls !== undefined ? (FRAME_CLASS_NAMES[cls] ?? t`class ${cls}`) : t({ message: "unknown", context: "frame class not known" });
  const frameTitle = layout ? t`Frame: ${frameName}` : type !== undefined ? t`Frame: ${className}, type ${type}` : t`Frame: ${className}`;
  const clsParam = which?.cls ?? "";
  const typeParam = which?.type ?? "";
  const clsValue = cls ?? "–";
  const typeValue = type ?? "–";
  const spinningLabel = spinning !== null ? spinLabel(spinning) : "";

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`frame`} readOnly />
      <div className="setup-scroll">
        <div className="setup-banner bad motor-props" role="alert">
          <b>
            ⚠ <Trans>Remove all propellers before testing motors.</Trans>
          </b>
          <span>
            <Trans>A motor test spins the motor for real, even with the vehicle on the bench, and ignores the arming checks.</Trans>
          </span>
        </div>
        {blocked && st.s.params.length > 0 && <div className="setup-banner warn">{blocked}.</div>}

        <div className="motor-layout">
          <SetupSection title={frameTitle}>
            {layout ? (
              <>
                <MotorDiagram layout={layout} spinning={spinning} />
                <p className="setup-help muted">
                  <Trans>
                    Seen from above, nose up. Each motor shows its test letter and its output (Motor n = the output whose SERVOx_FUNCTION is "Motor n"), and the
                    way its propeller must turn: <span className="motor-key cw">↻ clockwise</span> <span className="motor-key ccw">↺ counter-clockwise</span>.
                  </Trans>
                  {layout.note && <> {layout.note}</>}
                </p>
              </>
            ) : (
              <p className="setup-help muted">
                {which ? t`No diagram for this frame (${clsParam} ${clsValue}, ${typeParam} ${typeValue}).` : t`Read the parameters to see the frame.`}{" "}
                <Trans>Motors are still tested by letter: A is the first motor clockwise from the front.</Trans>
              </p>
            )}
          </SetupSection>

          <SetupSection title={t({ message: "Test", context: "motor test section heading" })}>
            <div className="motor-inputs">
              <label className="setup-field">
                <span className="setup-field-label">
                  <Trans context="motor test throttle">Throttle</Trans>
                </span>
                <input
                  className={`setup-num ${throttle >= 0 && throttle <= 100 ? "" : "bad"}`}
                  type="number"
                  min={0}
                  max={100}
                  step={1}
                  aria-label={t({ message: "Throttle", context: "motor test throttle" })}
                  value={throttle}
                  onChange={(e) => setThrottle(e.target.valueAsNumber)}
                />
                <span className="muted setup-unit">%</span>
              </label>
              <label className="setup-field">
                <span className="setup-field-label">
                  <Trans>Duration</Trans>
                </span>
                <input
                  className={`setup-num ${duration > 0 && duration <= maxDuration ? "" : "bad"}`}
                  type="number"
                  min={0.1}
                  max={maxDuration}
                  step={0.5}
                  aria-label={t`Duration`}
                  value={duration}
                  onChange={(e) => setDuration(e.target.valueAsNumber)}
                />
                <span className="muted setup-unit">s</span>
              </label>
            </div>
            {badInput && <div className="bad-text">{badInput}</div>}
            <p className="setup-help muted">
              <Trans>
                Throttle is a percent of the motor output range: start low (5 %) and raise it only if a motor doesn't turn. The autopilot stops each test by
                itself after the duration.
              </Trans>
            </p>
            {plane && (
              <p className="setup-help warn-text">
                <Trans>
                  QuadPlane: at most {MAX_DURATION_PLANE} s per motor and {PLANE_MAX_SEQUENCE} motors in a sequence. ArduPlane 4.5 and older refuse Stop while a
                  test runs: keep the duration short.
                </Trans>
              </p>
            )}
            <div className="motor-buttons">
              {letters.map((o) => {
                const motor = spinLabel(o);
                const letter = testLetter(o);
                return (
                  <ConfirmButton
                    key={o}
                    label={t`Spin ${motor}`}
                    confirmLabel={t`Spin ${letter}? Props off?`}
                    confirmId="motorTest"
                    className={spinning === o ? "motor-on" : undefined}
                    armed={vehicle?.armed}
                    disabled={!canSpin}
                    title={
                      blocked ??
                      badInput ??
                      (ourTest ? t`A test is running: Stop it or wait for it to end` : t`Spin motor ${letter} at ${throttle} % for ${duration} s`)
                    }
                    onConfirm={() => spin(o, 1)}
                  />
                );
              })}
            </div>
            <div className="motor-buttons">
              <ConfirmButton
                label={t`Spin all in sequence`}
                confirmLabel={t`Spin all? Props off?`}
                confirmId="motorTestAll"
                className="danger"
                armed={vehicle?.armed}
                disabled={!canSpin || sequenceCount === 0}
                title={blocked ?? badInput ?? t`Each motor in turn from A, ${duration} s each (the autopilot spins one motor at a time)`}
                onConfirm={() => spin(1, sequenceCount)}
              />
              <button className="primary" disabled={!st.live || stopping} onClick={stop} title={t`Stop the motor test now`}>
                ■ <Trans context="button: stop the motor test">Stop</Trans>
              </button>
              <span className="motor-status">
                {stopWatch ? (
                  <span className="muted">
                    <Trans>Stopping…</Trans>
                  </span>
                ) : (
                  ourTest &&
                  running &&
                  (spinning !== null ? (
                    <span className="warn-text">
                      <Trans>Spinning {spinningLabel}…</Trans>
                    </span>
                  ) : (
                    <span className="muted">
                      <Trans>Next motor…</Trans>
                    </span>
                  ))
                )}
              </span>
            </div>
            <p className="setup-help muted">
              <Trans>
                Check each motor turns the way the diagram shows. One in the wrong place: swap its output, or set the outputs' functions on Servo Output. One
                turning the wrong way: swap two of its three wires (or reverse it in the ESC's settings).
              </Trans>
            </p>
            <VehicleMessages since={since} sysid={sysid} />
          </SetupSection>
        </div>
      </div>
    </div>
  );
}

function Unsupported({ text }: { text: string }) {
  return (
    <div className="param-page">
      <div className="panel-empty">{text}</div>
    </div>
  );
}

const R = 100; // the frame's radius in the drawing
const PROP = 22;

/** The frame from above: arms, each motor with its letter, output and spin direction. */
export function MotorDiagram({ layout, spinning }: { layout: FrameLayout; spinning: number | null }) {
  // Coaxial pairs: the second of two motors at one place is drawn beside the first.
  const placed: { m: MotorPos; cx: number; cy: number }[] = [];
  for (const m of layout.motors) {
    let cx = m.x * R;
    let cy = -m.y * R;
    const twin = placed.find((p) => Math.abs(p.m.x - m.x) < 0.01 && Math.abs(p.m.y - m.y) < 0.01);
    if (twin) {
      // Apart along the arm's perpendicular.
      const len = Math.hypot(m.x, m.y) || 1;
      const off = PROP * 1.05;
      twin.cx -= (-m.y / len) * off;
      twin.cy -= (-m.x / len) * off;
      cx += (-m.y / len) * off;
      cy += (-m.x / len) * off;
    }
    placed.push({ m, cx, cy });
  }
  const pad = PROP * 2.6;
  const frameName = layout.name;
  const motorLabel = (m: MotorPos) => {
    const n = m.n;
    const letter = testLetter(m.order);
    return m.spin === "cw"
      ? t`Motor ${n}, test ${letter}, clockwise`
      : m.spin === "ccw"
        ? t`Motor ${n}, test ${letter}, counter-clockwise`
        : t`Motor ${n}, test ${letter}, either way`;
  };
  return (
    <svg className="motor-diagram" viewBox={`${-R - pad} ${-R - pad} ${2 * (R + pad)} ${2 * (R + pad)}`} role="img" aria-label={t`${frameName} motor layout`}>
      <polygon className="motor-nose" points={`0,${-R - pad + 6} -9,${-R - pad + 22} 9,${-R - pad + 22}`} />
      <text className="motor-front" x={14} y={-R - pad + 19}>
        <Trans context="motor diagram: the vehicle's front">Front</Trans>
      </text>
      {layout.motors.map((m) => (
        <line key={`arm${m.n}`} className="motor-arm" x1={0} y1={0} x2={m.x * R} y2={-m.y * R} />
      ))}
      <rect className="motor-body" x={-16} y={-22} width={32} height={44} rx={6} />
      {placed.map(({ m, cx, cy }) => (
        <g key={m.n} className={`motor ${m.spin ?? "any"} ${spinning === m.order ? "on" : ""}`} aria-label={motorLabel(m)}>
          <circle className="motor-prop" cx={cx} cy={cy} r={PROP} />
          {m.spin && <SpinArrow cx={cx} cy={cy} cw={m.spin === "cw"} />}
          <text className="motor-letter" x={cx} y={cy - 1}>
            {testLetter(m.order)}
          </text>
          <text className="motor-n" x={cx} y={cy + 12}>
            M{m.n}
          </text>
        </g>
      ))}
    </svg>
  );
}

/** A three-quarter circle around the motor with an arrowhead in the direction it turns. */
function SpinArrow({ cx, cy, cw }: { cx: number; cy: number; cw: boolean }) {
  const r = PROP + 5;
  // From the top, 270° round (screen y points down: clockwise = increasing angle).
  const a0 = -Math.PI / 2;
  const a1 = a0 + (cw ? 1 : -1) * Math.PI * 1.5;
  const p = (a: number, rr = r) => [cx + rr * Math.cos(a), cy + rr * Math.sin(a)];
  const [x0, y0] = p(a0);
  const [x1, y1] = p(a1);
  const sweep = cw ? 1 : 0;
  // Arrowhead at the end, pointing along the turn.
  const dir = cw ? 1 : -1;
  const tip = p(a1 + dir * 0.28);
  const b1 = p(a1, r - 5);
  const b2 = p(a1, r + 5);
  return (
    <g className="motor-spin">
      <path d={`M ${x0} ${y0} A ${r} ${r} 0 1 ${sweep} ${x1} ${y1}`} />
      <polygon points={`${tip[0]},${tip[1]} ${b1[0]},${b1[1]} ${b2[0]},${b2[1]}`} />
    </g>
  );
}
