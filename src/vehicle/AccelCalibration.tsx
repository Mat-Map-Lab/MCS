// VEHICLE > Accelerometer (ArduPilot), after Mission Planner's Accel Calibration page: the
// six-position calibration the autopilot drives, board level, the one-position calibration for
// large vehicles, gyros and barometer. Beyond Mission Planner: a picture of each position, a live
// check that the vehicle is in it (its attitude), an optional "continue by itself once held
// still", and which IMUs look calibrated.
import { useEffect, useRef, useState } from "react";
import { useSetting } from "../core/settings";
import type { AccelCalStep, AccelPosition } from "../core/types";
import { HOLD_MS, POSITIONS, POSITION_TEXT, type AttitudeSample, heldStill, imuStatus, inPosition } from "./accelCal";
import { noteReboot } from "./setupParams";
import { CommandResult, ParamField, Px4Note, RebootBanner, RebootButton, SetupSection, SetupToolbar, VehicleMessages, calBlocked, useParamWriter, useSetupCommand, useSetupState } from "./setupKit";

export const AUTO_CONTINUE_KEY = "setup.accel.autoContinue";

/** Vehicles (system id) whose reported success has been noted as needing a reboot. Kept outside the
 *  page: the vehicle state still says "success" after the reboot, and opening the page again must
 *  not ask for another. */
const successNoted = new Set<number>();

export function AccelCalibration() {
  const st = useSetupState(50); // attitude for the position check
  const w = useParamWriter("Accelerometer");
  const cmd = useSetupCommand(st);
  const [since, setSince] = useState<number | null>(null);
  const [auto, setAuto] = useSetting<boolean>(AUTO_CONTINUE_KEY, false);
  const v = st.vehicle;
  const step = st.live ? v?.accelCal ?? null : null;
  // ArduPilot won't arm after the six-position calibration until it has rebooted, as with the
  // compasses (the one-position, level, gyro and barometer ones need no reboot).
  const sysid = st.live ? v?.sysid : undefined;
  const success = step?.kind === "success";
  useEffect(() => {
    if (sysid === undefined) return;
    if (!success) successNoted.delete(sysid);
    else if (!successNoted.has(sysid)) {
      successNoted.add(sysid);
      noteReboot(sysid, "Accelerometer calibration");
    }
  }, [success, sysid]);
  if (st.firmware === "Px4") return <Px4Note what="Accelerometer calibration" />;

  const blocked = calBlocked(st);
  const running = !!step && step.kind !== "success" && step.kind !== "failed";
  const get = (name: string) => st.s.byName.get(name)?.value;
  const imus = imuStatus(get);

  const start = (command: Parameters<typeof cmd.run>[0], label: string) => {
    setSince(Date.now());
    return cmd.run(command, label);
  };

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="accelerometers">
        <CommandResult cmd={cmd} />
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        <SetupSection
          title="Accelerometer calibration (6 positions)"
          aside={
            <label className="setup-check" title={`Send "done" by itself once the vehicle has been in the asked position and still for ${HOLD_MS / 1000} s`}>
              <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> Continue by itself when in position and still
            </label>
          }
        >
          <p className="muted setup-help">
            Calibrates every accelerometer: the autopilot asks for six positions in turn. Hold the vehicle still in each one, then click
            Done (or let it continue by itself). Do this with the autopilot mounted in the vehicle.
          </p>
          <AccelSteps step={step} st={st} auto={auto} busy={cmd.busy} onDone={(p) => start({ kind: "accelPosition", position: p }, `${POSITION_TEXT[p].label} done`)} />
          {running && (
            <div className="setup-row muted">
              ArduPilot waits for each position as long as it takes, and can't be stopped: to abandon the calibration, reboot the autopilot.
              <RebootButton st={st} cmd={cmd} />
            </div>
          )}
          <div className="setup-row">
            <button className="primary" disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "Start the six-position calibration"} onClick={() => start({ kind: "accelFull" }, "Calibrate accelerometers")}>
              {step?.kind === "success" || step?.kind === "failed" ? "Calibrate again" : "Calibrate Accel"}
            </button>
            {imus.length > 0 && (
              <span className="setup-imus">
                {imus.map((i) => (
                  <span key={i.n} className={`setup-chip ${i.calibrated ? "ok" : "warn"}`} title={i.offsets ? `Offsets ${i.offsets.map((o) => o.toFixed(3)).join(", ")}` : undefined}>
                    IMU {i.n}: {i.calibrated ? "calibrated" : "not calibrated"}
                  </span>
                ))}
              </span>
            )}
          </div>
        </SetupSection>

        <SetupSection title="Level (board orientation)">
          <p className="muted setup-help">
            Sets the attitude the autopilot calls level (AHRS_TRIM). Put the vehicle as it flies level (a plane at its cruise angle of
            attack, a multicopter flat), hold it still, then click.
          </p>
          <div className="setup-row">
            <button disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "Take the attitude now as level"} onClick={() => start({ kind: "level" }, "Calibrate level")}>
              Calibrate Level
            </button>
            <ParamField name="AHRS_TRIM_X" label="Trim roll" st={st} w={w} />
            <ParamField name="AHRS_TRIM_Y" label="Trim pitch" st={st} w={w} />
            {v && st.live && (
              <span className="muted">
                Now: roll {v.roll.toFixed(1)}°, pitch {v.pitch.toFixed(1)}°
              </span>
            )}
          </div>
        </SetupSection>

        <SetupSection title="Other sensors">
          <div className="setup-grid2">
            <div>
              <button disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "One position only: for vehicles too large to turn over"} onClick={() => start({ kind: "accelSimple" }, "Simple accel calibration")}>
                Simple Accel Cal
              </button>
              <p className="muted setup-help">For vehicles too large to turn over: the vehicle level, one position only (less accurate).</p>
            </div>
            <div>
              <button disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "Measure the gyro offsets: keep the vehicle still"} onClick={() => start({ kind: "gyro" }, "Calibrate gyros")}>
                Calibrate Gyros
              </button>
              <p className="muted setup-help">Keep the vehicle perfectly still. ArduPilot also does this at every boot (INS_GYR_CAL).</p>
            </div>
            <div>
              <button disabled={!!blocked || running || cmd.busy !== null} title={blocked ?? "Take the air pressure now as the ground's"} onClick={() => start({ kind: "baro" }, "Calibrate barometer")}>
                Calibrate Baro
              </button>
              <p className="muted setup-help">Resets the barometer's ground pressure (altitude 0 here). Shade the board from wind and sun.</p>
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
function AccelSteps(props: { step: AccelCalStep | null; st: ReturnType<typeof useSetupState>; auto: boolean; busy: string | null; onDone: (p: AccelPosition) => void }) {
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
  return (
    <div className="accel-steps">
      <ol className="accel-dots" aria-label="Positions">
        {POSITIONS.map((p, i) => (
          <li key={p} className={i < index ? "done" : i === index && current ? "now" : ""} title={POSITION_TEXT[p].label}>
            <PositionPicture position={p} size={44} />
            <span>{POSITION_TEXT[p].label}</span>
          </li>
        ))}
      </ol>
      {step.kind === "starting" && <div className="accel-now muted">Starting… waiting for the autopilot to ask for the first position.</div>}
      {current && (
        <div className="accel-now">
          <PositionPicture position={current} size={150} matched={matched} />
          <div className="accel-now-text">
            <div className="accel-now-title">
              {index + 1} / 6: {POSITION_TEXT[current].label}
            </div>
            <div>{POSITION_TEXT[current].how}</div>
            {step.kind === "sampling" ? (
              <div className="warn-text">Hold still: the autopilot is measuring…</div>
            ) : (
              <>
                <div className={matched ? "good-text" : "warn-text"} title="From the vehicle's attitude estimate: a guide, the autopilot checks for itself">
                  {matched ? (still ? "✓ In position and still" : "✓ In position: hold it still") : "Not in this position yet"}
                  {v && <span className="muted"> (roll {v.roll.toFixed(0)}°, pitch {v.pitch.toFixed(0)}°)</span>}
                </div>
                <button className="primary accel-done" disabled={props.busy !== null} onClick={() => props.onDone(current)}>
                  Done: vehicle is {POSITION_TEXT[current].label.toLowerCase()}
                </button>
                {auto && <div className="muted">Continues by itself once in position and still for {HOLD_MS / 1000} s.</div>}
              </>
            )}
          </div>
        </div>
      )}
      {step.kind === "success" && <div className="accel-now good-text">✓ Accelerometer calibration successful.</div>}
      {step.kind === "failed" && <div className="accel-now bad-text">✗ Calibration failed: see the messages below, then try again (hold the vehicle still in each position).</div>}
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
    <svg className={`accel-pic ${matched ? "matched" : ""}`} width={size} height={size * 0.8} viewBox="0 0 100 80" role="img" aria-label={POSITION_TEXT[position].label}>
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
            <text x="20" y="70" className="accel-label">L</text>
            <text x="74" y="70" className="accel-label">R</text>
          </>
        )}
      </g>
    </svg>
  );
}
