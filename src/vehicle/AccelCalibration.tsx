// VEHICLE > Accelerometer (ArduPilot), after Mission Planner's Accel Calibration page: the
// six-position calibration the autopilot drives, board level, the one-position calibration for
// large vehicles, gyros and barometer. Beyond Mission Planner: a picture of each position, a live
// check that the vehicle is in it (its attitude), an optional "continue by itself once held
// still", and which IMUs look calibrated.
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { useSetting } from "../core/settings";
import type { AccelCalStep, AccelPosition } from "../core/types";
import { HOLD_MS, POSITIONS, POSITION_TEXT, type AttitudeSample, heldStill, imuStatus, inPosition } from "./accelCal";
import { noteReboot } from "./setupParams";
import {
  CommandResult,
  ParamField,
  Px4Note,
  RebootBanner,
  RebootButton,
  SetupSection,
  SetupToolbar,
  VehicleMessages,
  calBlocked,
  useParamWriter,
  useSetupCommand,
  useSetupState,
} from "./setupKit";

export const AUTO_CONTINUE_KEY = "setup.accel.autoContinue";

/** Vehicles (system id) whose reported success has been noted as needing a reboot. Kept outside the
 *  page: the vehicle state still says "success" after the reboot, and opening the page again must
 *  not ask for another. */
const successNoted = new Set<number>();

export function AccelCalibration() {
  const st = useSetupState(50); // attitude for the position check
  const w = useParamWriter(t`Accelerometer`);
  const cmd = useSetupCommand(st);
  const [since, setSince] = useState<number | null>(null);
  const [auto, setAuto] = useSetting<boolean>(AUTO_CONTINUE_KEY, false);
  const v = st.vehicle;
  const step = st.live ? (v?.accelCal ?? null) : null;
  // ArduPilot won't arm after the six-position calibration until it has rebooted, as with the
  // compasses (the one-position, level, gyro and barometer ones need no reboot).
  const sysid = st.live ? v?.sysid : undefined;
  const success = step?.kind === "success";
  useEffect(() => {
    if (sysid === undefined) return;
    if (!success) successNoted.delete(sysid);
    else if (!successNoted.has(sysid)) {
      successNoted.add(sysid);
      noteReboot(sysid, t`Accelerometer calibration`);
    }
  }, [success, sysid]);
  if (st.firmware === "Px4") return <Px4Note what={t`Accelerometer calibration`} />;

  const blocked = calBlocked(st);
  const running = !!step && step.kind !== "success" && step.kind !== "failed";
  const get = (name: string) => st.s.byName.get(name)?.value;
  const imus = imuStatus(get);
  const roll = v ? v.roll.toFixed(1) : "";
  const pitch = v ? v.pitch.toFixed(1) : "";

  const holdSeconds = HOLD_MS / 1000;
  const start = (command: Parameters<typeof cmd.run>[0], label: string) => {
    setSince(Date.now());
    return cmd.run(command, label);
  };

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`accelerometers`}>
        <CommandResult cmd={cmd} />
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        <SetupSection
          title={t`Accelerometer calibration (6 positions)`}
          aside={
            <label className="setup-check" title={t`Send "done" by itself once the vehicle has been in the asked position and still for ${holdSeconds} s`}>
              <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> <Trans>Continue by itself when in position and still</Trans>
            </label>
          }
        >
          <p className="muted setup-help">
            <Trans>
              Calibrates every accelerometer: the autopilot asks for six positions in turn. Hold the vehicle still in each one, then click Done (or let it
              continue by itself). Do this with the autopilot mounted in the vehicle.
            </Trans>
          </p>
          <AccelSteps
            step={step}
            st={st}
            auto={auto}
            busy={cmd.busy}
            onDone={(p) => {
              const position = POSITION_TEXT[p].label;
              return start({ kind: "accelPosition", position: p }, t`${position} done`);
            }}
          />
          {running && (
            <div className="setup-row muted">
              <Trans>ArduPilot waits for each position as long as it takes, and can't be stopped: to abandon the calibration, reboot the autopilot.</Trans>
              <RebootButton st={st} cmd={cmd} />
            </div>
          )}
          <div className="setup-row">
            <button
              className="primary"
              disabled={!!blocked || running || cmd.busy !== null}
              title={blocked ?? t`Start the six-position calibration`}
              onClick={() => start({ kind: "accelFull" }, t`Calibrate accelerometers`)}
            >
              {step?.kind === "success" || step?.kind === "failed" ? t`Calibrate again` : t`Calibrate Accel`}
            </button>
            {imus.length > 0 && (
              <span className="setup-imus">
                {imus.map((i) => {
                  const n = i.n;
                  const offsets = i.offsets ? i.offsets.map((o) => o.toFixed(3)).join(", ") : "";
                  return (
                    <span key={n} className={`setup-chip ${i.calibrated ? "ok" : "warn"}`} title={i.offsets ? t`Offsets ${offsets}` : undefined}>
                      {i.calibrated ? t`IMU ${n}: calibrated` : t`IMU ${n}: not calibrated`}
                    </span>
                  );
                })}
              </span>
            )}
          </div>
        </SetupSection>

        <SetupSection title={t`Level (board orientation)`}>
          <p className="muted setup-help">
            <Trans>
              Sets the attitude the autopilot calls level (AHRS_TRIM). Put the vehicle as it flies level (a plane at its cruise angle of attack, a multicopter
              flat), hold it still, then click.
            </Trans>
          </p>
          <div className="setup-row">
            <button
              disabled={!!blocked || running || cmd.busy !== null}
              title={blocked ?? t`Take the attitude now as level`}
              onClick={() => start({ kind: "level" }, t`Calibrate level`)}
            >
              <Trans>Calibrate Level</Trans>
            </button>
            <ParamField name="AHRS_TRIM_X" label={t`Trim roll`} st={st} w={w} />
            <ParamField name="AHRS_TRIM_Y" label={t`Trim pitch`} st={st} w={w} />
            {v && st.live && <span className="muted">{t`Now: roll ${roll}°, pitch ${pitch}°`}</span>}
          </div>
        </SetupSection>

        <SetupSection title={t`Other sensors`}>
          <div className="setup-grid2">
            <div>
              <button
                disabled={!!blocked || running || cmd.busy !== null}
                title={blocked ?? t`One position only: for vehicles too large to turn over`}
                onClick={() => start({ kind: "accelSimple" }, t`Simple accel calibration`)}
              >
                <Trans>Simple Accel Cal</Trans>
              </button>
              <p className="muted setup-help">
                <Trans>For vehicles too large to turn over: the vehicle level, one position only (less accurate).</Trans>
              </p>
            </div>
            <div>
              <button
                disabled={!!blocked || running || cmd.busy !== null}
                title={blocked ?? t`Measure the gyro offsets: keep the vehicle still`}
                onClick={() => start({ kind: "gyro" }, t`Calibrate gyros`)}
              >
                <Trans>Calibrate Gyros</Trans>
              </button>
              <p className="muted setup-help">
                <Trans>Keep the vehicle perfectly still. ArduPilot also does this at every boot (INS_GYR_CAL).</Trans>
              </p>
            </div>
            <div>
              <button
                disabled={!!blocked || running || cmd.busy !== null}
                title={blocked ?? t`Take the air pressure now as the ground's`}
                onClick={() => start({ kind: "baro" }, t`Calibrate barometer`)}
              >
                <Trans>Calibrate Baro</Trans>
              </button>
              <p className="muted setup-help">
                <Trans>Resets the barometer's ground pressure (altitude 0 here). Shade the board from wind and sun.</Trans>
              </p>
            </div>
          </div>
        </SetupSection>
        <VehicleMessages since={since} sysid={v?.sysid} />
      </div>
    </div>
  );
}

/** Where the six-position calibration is: the positions done, the one asked for (picture, live
 *  check, Done), or the result. */
function AccelSteps(props: {
  step: AccelCalStep | null;
  st: ReturnType<typeof useSetupState>;
  auto: boolean;
  busy: string | null;
  onDone: (p: AccelPosition) => void;
}) {
  const { step, st, auto } = props;
  const v = st.vehicle;
  const current = step && (step.kind === "place" || step.kind === "sampling") ? step.position : null;
  const index = current ? POSITIONS.indexOf(current) : step?.kind === "success" ? POSITIONS.length : -1;
  const matched = !!current && !!v && inPosition(current, v.roll, v.pitch);

  // Attitude history for "held still", and auto-continue (once per asked position).
  const samples = useRef<AttitudeSample[]>([]);
  const sent = useRef<AccelPosition | null>(null);
  const [still, setStill] = useState(false);
  useEffect(() => {
    if (!v) return;
    const now = Date.now();
    samples.current = [...samples.current.filter((s) => now - s.t <= HOLD_MS * 1.5), { t: now, roll: v.roll, pitch: v.pitch }];
    setStill(heldStill(samples.current, now));
  }, [v?.roll, v?.pitch]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (step?.kind !== "place") sent.current = null;
  }, [step?.kind]);
  const placing = step?.kind === "place" ? step.position : null;
  useEffect(() => {
    if (!auto || !placing || !matched || !still || props.busy || sent.current === placing) return;
    sent.current = placing;
    props.onDone(placing);
  }, [auto, placing, matched, still, props.busy]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!step) return null;
  const position = current ? POSITION_TEXT[current].label : "";
  const number = index + 1;
  const roll = v ? v.roll.toFixed(0) : "";
  const pitch = v ? v.pitch.toFixed(0) : "";
  const holdSeconds = HOLD_MS / 1000;
  const lower = position.toLocaleLowerCase();
  return (
    <div className="accel-steps">
      <ol className="accel-dots" aria-label={t`Positions`}>
        {POSITIONS.map((p, i) => (
          <li key={p} className={i < index ? "done" : i === index && current ? "now" : ""} title={POSITION_TEXT[p].label}>
            <PositionPicture position={p} size={44} />
            <span>{POSITION_TEXT[p].label}</span>
          </li>
        ))}
      </ol>
      {step.kind === "starting" && (
        <div className="accel-now muted">
          <Trans>Starting… waiting for the autopilot to ask for the first position.</Trans>
        </div>
      )}
      {current && (
        <div className="accel-now">
          <PositionPicture position={current} size={150} matched={matched} />
          <div className="accel-now-text">
            <div className="accel-now-title">
              <Trans>
                {number} / 6: {position}
              </Trans>
            </div>
            <div>{POSITION_TEXT[current].how}</div>
            {step.kind === "sampling" ? (
              <div className="warn-text">
                <Trans>Hold still: the autopilot is measuring…</Trans>
              </div>
            ) : (
              <>
                <div className={matched ? "good-text" : "warn-text"} title={t`From the vehicle's attitude estimate: a guide, the autopilot checks for itself`}>
                  {matched ? (still ? t`✓ In position and still` : t`✓ In position: hold it still`) : t`Not in this position yet`}
                  {v && <span className="muted"> {t`(roll ${roll}°, pitch ${pitch}°)`}</span>}
                </div>
                <button className="primary accel-done" disabled={props.busy !== null} onClick={() => props.onDone(current)}>
                  {t`Done: vehicle is ${lower}`}
                </button>
                {auto && (
                  <div className="muted">
                    <Trans>Continues by itself once in position and still for {holdSeconds} s.</Trans>
                  </div>
                )}
              </>
            )}
          </div>
        </div>
      )}
      {step.kind === "success" && (
        <div className="accel-now good-text">
          ✓ <Trans>Accelerometer calibration successful.</Trans>
        </div>
      )}
      {step.kind === "failed" && (
        <div className="accel-now bad-text">
          ✗ <Trans>Calibration failed: see the messages below, then try again (hold the vehicle still in each position).</Trans>
        </div>
      )}
    </div>
  );
}

/** The vehicle in a calibration position: from behind for level / sides / back, from its left
 *  for nose up / down. The top is marked in the accent color, the nose with an arrow. */
export function PositionPicture({ position, size, matched }: { position: AccelPosition; size: number; matched?: boolean }) {
  const side = position === "noseDown" || position === "noseUp";
  const angle = { level: 0, left: -90, right: 90, back: 180, noseDown: 90, noseUp: -90 }[position];
  // Turned about a point that keeps it in the frame, resting near the ground line.
  const [cx, cy] = position === "back" ? [50, 61] : position === "level" ? [50, 56] : [50, 40];
  return (
    <svg
      className={`accel-pic ${matched ? "matched" : ""}`}
      width={size}
      height={size * 0.8}
      viewBox="0 0 100 80"
      role="img"
      aria-label={POSITION_TEXT[position].label}
    >
      <line x1="5" y1="76" x2="95" y2="76" className="accel-ground" />
      <g transform={`rotate(${angle} ${cx} ${cy})`}>
        {side ? (
          <>
            {/* From the left: nose on the right. */}
            <rect x="22" y="40" width="52" height="12" rx="2" className="accel-body" />
            <rect x="22" y="40" width="52" height="3" className="accel-top" />
            <path d="M74 40 L86 46 L74 52 Z" className="accel-nose" />
          </>
        ) : (
          <>
            {/* From behind: arms / wings left and right, top up. */}
            <rect x="15" y="52" width="70" height="8" rx="2" className="accel-body" />
            <rect x="40" y="46" width="20" height="14" rx="2" className="accel-body" />
            <rect x="40" y="46" width="20" height="3" className="accel-top" />
            <text x="20" y="70" className="accel-label">
              {t({ message: "L", comment: "accelerometer position picture: the vehicle's left side" })}
            </text>
            <text x="74" y="70" className="accel-label">
              {t({ message: "R", comment: "accelerometer position picture: the vehicle's right side" })}
            </text>
          </>
        )}
      </g>
    </svg>
  );
}
