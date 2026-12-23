// VEHICLE > ESC Calibration (ArduPilot): teach PWM ESCs the throttle range. Built from the
// parameters the vehicle has: Copter's calibration at the next start (ESC_CALIBRATION, what Mission
// Planner's page sets too), a QuadPlane's VTOL motors (Q_ESC_CAL), and by hand for a plane's
// throttle and Rover. Docs and what each value does: escCal.ts.
//
// MCS never restarts the autopilot into a calibration: Copter's needs the ESCs to power up with it,
// and with the battery already in, a restart runs every motor at full throttle. MCS's own reboot
// buttons refuse while it is set (setupParams.ts rebootAutopilot).
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { type ReactNode, useEffect, useState } from "react";
import { api } from "../core/api";
import { logMessage } from "../core/telemetry";
import { openVehiclePage } from "../shell/navigation";
import { ConfirmButton } from "../shell/ConfirmButton";
import { ServoStepTools, ServoTable } from "./ServoOutput";
import {
  COPTER_CAL_AUTO,
  COPTER_CAL_DISABLED,
  COPTER_CAL_NONE,
  MANUAL_MODE,
  NO_PROGRESS,
  type PwmKind,
  QUAD_CAL_FULL,
  QUAD_CAL_STICK,
  THROTTLE_STEPS,
  type ThrottleLive,
  type ThrottleStep,
  advanceThrottle,
  copterCalPending,
  isThrottle,
  pwmEnd,
  pwmKind,
  quadCalSet,
  throttleStep,
  uncalibratedOutput,
} from "./escCal";
import { servoRows } from "./servoParams";
import { pageStatus } from "./setupStatus";
import {
  ParamField,
  type ParamWriter,
  Px4Note,
  RebootBanner,
  type SetupState,
  SetupSection,
  SetupToolbar,
  VehicleMessages,
  calBlocked,
  useParamWriter,
  useSetupState,
} from "./setupKit";
import "./escCal.css";

/** ArduPlane's mode number: https://ardupilot.org/plane/docs/parameters.html#fltmode1 */
const QSTABILIZE = 17;

type Get = (name: string) => number | undefined;

/** Why this motor output type isn't calibrated, or null when it is (or isn't known). */
function noNeed(kind: PwmKind): string | null {
  if (kind === "digital") return t`These motors use DShot, a digital protocol: its ESCs need no calibration.`;
  if (kind === "brushed") return t`These motors are set as brushed: there is no ESC range to calibrate.`;
  if (kind === "fixed") return t`This output type is for ESCs that can't be calibrated: set each output's Min and Max on Servo Output instead.`;
  return null;
}

/** Why a calibration can't be set now, or null. */
function startBlocked(st: SetupState, kind: PwmKind): string | null {
  return (
    calBlocked(st) ??
    (st.editable ? null : t`Read this vehicle's parameters first (Refresh Params)`) ??
    (kind === "pwm" || kind === "unknown" ? null : noNeed(kind))
  );
}

export function EscCalibration() {
  const st = useSetupState(200);
  const w = useParamWriter(t`ESC Calibration`);
  if (st.firmware === "Px4") return <Px4Note what={t`ESC calibration`} />;
  const get: Get = (name) => st.s.byName.get(name)?.value;
  const rows = servoRows(st.s.byName).filter((r) => isThrottle(r.params.FUNCTION?.value, st.firmware));
  // ArduCopter's helicopters (H_…) have the parameter, but their start-up ignores it.
  const heli = get("H_RSC_MODE") !== undefined && st.firmware !== "ArduPlane";
  const copter = get("ESC_CALIBRATION") !== undefined && !heli;
  const quad = get("Q_ESC_CAL") !== undefined;
  const nothing = st.s.params.length > 0 && !copter && !quad && !rows.length;
  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`ESC settings`} />
      <div className="setup-scroll">
        <div className="setup-banner bad esc-props" role="alert">
          <b>
            ⚠ <Trans>Remove all propellers before calibrating ESCs.</Trans>
          </b>
          <span>
            <Trans>Calibrating sends full throttle to the motors. An ESC that doesn't enter calibration spins its motor at full speed.</Trans>
          </span>
        </div>
        {/* Not while a calibration waits for the next start: its button would run it. */}
        {copterCalPending(get) === null && <RebootBanner st={st} />}
        {!st.s.params.length && (
          <div className="panel-empty">
            <Trans>Read the parameters to see how this vehicle's ESCs are calibrated.</Trans>
          </div>
        )}
        {st.s.params.length > 0 && (
          <p className="setup-help muted">
            <Trans>
              Only ESCs driven by PWM (normal, OneShot, OneShot125) are calibrated; DShot and CAN ESCs don't need it. Calibrate the radio first. Beeps differ
              between ESCs: follow your ESC's manual where it says otherwise.
            </Trans>
          </p>
        )}
        {nothing && (
          <div className="panel-empty">
            {heli
              ? t`ArduPilot has no ESC calibration for helicopters: follow the ESC's manual.`
              : t`No ESC to calibrate in these parameters: no output is set to a throttle or motor function.`}
          </div>
        )}
        {copter && <CopterCal st={st} w={w} get={get} />}
        {quad && <QuadCal st={st} w={w} get={get} />}
        {rows.length > 0 && <ThrottleCal st={st} get={get} rows={rows} />}
      </div>
    </div>
  );
}

/** The motor outputs' type and range: MOT_… on Copter, Q_M_… on a QuadPlane. */
function MotorFields({ st, w, prefix }: { st: SetupState; w: ParamWriter; prefix: "MOT" | "Q_M" }) {
  return (
    <div className="esc-fields">
      <ParamField name={`${prefix}_PWM_TYPE`} label={t`Output type`} st={st} w={w} />
      <ParamField name={`${prefix}_PWM_MIN`} label={t`PWM minimum`} st={st} w={w} />
      <ParamField name={`${prefix}_PWM_MAX`} label={t`PWM maximum`} st={st} w={w} />
      <ParamField name={`${prefix}_SPIN_ARM`} label={t`Spin when armed`} number st={st} w={w} />
      <ParamField name={`${prefix}_SPIN_MIN`} label={t`Spin minimum`} number st={st} w={w} />
      <ParamField name={`${prefix}_SPIN_MAX`} label={t`Spin maximum`} number st={st} w={w} />
    </div>
  );
}

function CopterCal({ st, w, get }: { st: SetupState; w: ParamWriter; get: Get }) {
  const [since, setSince] = useState<number | null>(null);
  const pending = copterCalPending(get);
  const kind = pwmKind(get("MOT_PWM_TYPE"), st.firmware);
  const blocked = startBlocked(st, kind);
  const none = noNeed(kind);
  const radioOff = pageStatus("radio", get)?.level === "warn";
  const canOutputs = [1, 2, 3].some((d) => get(`CAN_D${d}_UC_ESC_BM`));
  return (
    <SetupSection title={t`Copter motors: all ESCs at once`}>
      <MotorFields st={st} w={w} prefix="MOT" />
      {none && <div className="setup-banner">{none}</div>}
      {canOutputs && (
        <p className="setup-help muted">
          <Trans>Some outputs are sent over DroneCAN (CAN_Dn_UC_ESC_BM): those ESCs need no calibration.</Trans>
        </p>
      )}
      {pending !== null && (
        <div className="setup-banner bad" role="alert">
          <b>
            <Trans>ESC calibration is set (ESC_CALIBRATION = {pending}): it runs the next time the autopilot starts.</Trans>
          </b>
          <span>
            <Trans>
              Never restart the autopilot with the battery connected now: the motors could run at full throttle. If the calibration is done already, Refresh
              Params shows the parameter back at 0.
            </Trans>
          </span>
        </div>
      )}
      {radioOff && !none && (
        <div className="setup-banner warn">
          <Trans>The radio isn't calibrated: ArduCopter then skips the ESC calibration.</Trans>
          <button onClick={() => openVehiclePage("radio")}>
            <Trans>Radio Calibration ›</Trans>
          </button>
        </div>
      )}
      <ol className="esc-steps">
        <li>
          <Trans>Propellers off, battery disconnected: the autopilot runs on USB only.</Trans>
        </li>
        <li>
          <Trans>Press "Calibrate at next start". It only sets ESC_CALIBRATION to 3: nothing moves yet.</Trans>
        </li>
        <li>
          <Trans>Unplug USB too, so the autopilot powers down.</Trans>
        </li>
        <li>
          <Trans>Connect the battery (not USB). If there is a safety switch, press it until its light is solid.</Trans>
        </li>
        <li>
          <Trans>
            The ESCs play a tone and two beeps (full throttle learned). A few seconds later come beeps for the battery's cells and one long beep: done.
          </Trans>
        </li>
        <li>
          <Trans>Disconnect the battery, then power up normally and Refresh Params: ESC_CALIBRATION is back at 0.</Trans>
        </li>
        <li>
          <Trans>Still without propellers, check on Motor Test that every motor starts at the same throttle.</Trans>
        </li>
      </ol>
      <div className="setup-row">
        <ConfirmButton
          label={t`Calibrate at next start`}
          confirmLabel={t`Props off? Set it?`}
          confirmId="escCalibration"
          className="danger"
          armed={st.vehicle?.armed}
          disabled={!!blocked || pending !== null}
          title={blocked ?? (pending !== null ? t`Already set` : t`Set ESC_CALIBRATION to 3; the calibration runs when you power the autopilot off and on`)}
          onConfirm={() => {
            setSince(Date.now());
            void w.write("ESC_CALIBRATION", COPTER_CAL_AUTO);
          }}
        />
        <button
          disabled={!st.editable || pending === null}
          title={t`Set ESC_CALIBRATION back to 0: the next start is a normal one`}
          onClick={() => void w.write("ESC_CALIBRATION", COPTER_CAL_NONE)}
        >
          <Trans>Cancel calibration</Trans>
        </button>
        <button onClick={() => openVehiclePage("motors")}>
          <Trans>Motor Test ›</Trans>
        </button>
        {blocked && !none && <span className="warn-text">{blocked}</span>}
      </div>
      {get("ESC_CALIBRATION") === COPTER_CAL_DISABLED && (
        <p className="setup-help muted">
          <Trans>
            ESC_CALIBRATION is 9 (off, also for a start with the throttle stick high). The calibration leaves it at 0: set it to 9 again afterwards if you want
            it off.
          </Trans>
        </p>
      )}
      <VehicleMessages since={since} sysid={st.vehicle?.sysid} />
    </SetupSection>
  );
}

function Check({ ok, children }: { ok: boolean | null; children: ReactNode }) {
  return <span className={`setup-chip ${ok ? "ok" : ok === false ? "warn" : ""}`}>{children}</span>;
}

function QuadCal({ st, w, get }: { st: SetupState; w: ParamWriter; get: Get }) {
  const [since, setSince] = useState<number | null>(null);
  const v = st.live ? st.vehicle : null;
  const set = quadCalSet(get);
  const kind = pwmKind(get("Q_M_PWM_TYPE"), st.firmware);
  const blocked = startBlocked(st, kind);
  const none = noNeed(kind);
  const start = (value: number) => {
    setSince(Date.now());
    void w.write("Q_ESC_CAL", value);
  };
  const mode = v?.modeName ?? "–";
  return (
    <SetupSection title={t`QuadPlane VTOL motors`}>
      <MotorFields st={st} w={w} prefix="Q_M" />
      {none && <div className="setup-banner">{none}</div>}
      {set !== null && (
        <div className="setup-banner bad" role="alert">
          <b>
            <Trans>ESC calibration is on (Q_ESC_CAL = {set}): don't fly.</Trans>
          </b>
          <span>
            {set === QUAD_CAL_FULL
              ? t`Armed in QSTABILIZE, every VTOL motor runs at full throttle.`
              : t`Armed in QSTABILIZE, every VTOL motor follows the throttle stick directly, with no stabilization.`}
          </span>
          <button disabled={!st.editable} title={t`Set Q_ESC_CAL to 0`} onClick={() => void w.write("Q_ESC_CAL", 0)}>
            <Trans>Turn calibration off</Trans>
          </button>
        </div>
      )}
      <ol className="esc-steps">
        <li>
          <Trans>Propellers off. Power the autopilot only (USB), not the ESCs: battery disconnected.</Trans>
        </li>
        <li>
          <Trans>
            Turn calibration on with one of the buttons below: "Throttle stick" (you move the stick) or "Full throttle" (arming sends full throttle, disarming
            zero).
          </Trans>
        </li>
        <li>
          <Trans>Switch to QSTABILIZE, turn the safety switch off and arm.</Trans>
        </li>
        <li>
          <Trans>With "Throttle stick": move the throttle stick to maximum.</Trans>
        </li>
        <li>
          <Trans>Connect the battery and wait for the beeps that say full throttle is learned.</Trans>
        </li>
        <li>
          <Trans>Lower the throttle stick to zero and disarm. The ESCs beep again: done.</Trans>
        </li>
        <li>
          <Trans>Turn calibration off (Q_ESC_CAL back to 0). The autopilot also does that at every start.</Trans>
        </li>
      </ol>
      <div className="setup-row">
        <ConfirmButton
          label={t`Throttle stick`}
          confirmLabel={t`Props off?`}
          confirmId="escCalibration"
          className="danger"
          armed={st.vehicle?.armed}
          disabled={!!blocked || set === QUAD_CAL_STICK}
          title={blocked ?? t`Set Q_ESC_CAL to 1: the motors follow the throttle stick while armed in QSTABILIZE`}
          onConfirm={() => start(QUAD_CAL_STICK)}
        />
        <ConfirmButton
          label={t({ message: "Full throttle", context: "ESC calibration method: button" })}
          confirmLabel={t`Props off?`}
          confirmId="escCalibration"
          className="danger"
          armed={st.vehicle?.armed}
          disabled={!!blocked || set === QUAD_CAL_FULL}
          title={blocked ?? t`Set Q_ESC_CAL to 2: the motors run at full throttle while armed in QSTABILIZE`}
          onConfirm={() => start(QUAD_CAL_FULL)}
        />
        {blocked && !none && !(set !== null && v?.armed) && <span className="warn-text">{blocked}</span>}
      </div>
      {set !== null && v && (
        <div className="setup-row esc-checks" aria-label={t`Now`}>
          <Check ok={v.modeNum === QSTABILIZE}>
            <Trans>Mode: {mode}</Trans>
          </Check>
          <Check ok={v.outputsActive}>
            {v.outputsActive === null
              ? t`Safety switch: not reported`
              : v.outputsActive
                ? t`Safety switch: off (outputs live)`
                : t`Safety switch: on (press it)`}
          </Check>
          <Check ok={null}>{v.armed ? t`ARMED` : t`DISARMED`}</Check>
        </div>
      )}
      <VehicleMessages since={since} sysid={st.vehicle?.sysid} />
    </SetupSection>
  );
}

function ThrottleCal({ st, get, rows }: { st: SetupState; get: Get; rows: ReturnType<typeof servoRows> }) {
  const rover = st.firmware === "ArduRover";
  const none = rover ? noNeed(pwmKind(get("MOT_PWM_TYPE"), st.firmware)) : null;
  const skip = rows.flatMap((r) => {
    const why = uncalibratedOutput(r.n, get);
    return why ? [{ n: r.n, why }] : [];
  });
  return (
    <SetupSection title={rover ? t`Rover motors: by hand` : t`Throttle (forward motor): by hand`}>
      {none && <div className="setup-banner">{none}</div>}
      {skip.map(({ n, why }) => (
        <div key={n} className="setup-banner">
          {why === "can" ? t`Output ${n} is sent over DroneCAN: its ESC needs no calibration.` : t`Output ${n} uses DShot: its ESC needs no calibration.`}
        </div>
      ))}
      <p className="setup-help muted">
        <Trans>
          Nothing is set here for this method: the throttle stick does it, and the ESC must get its power apart from the autopilot. Each step below ticks itself
          off when the vehicle shows it done.
        </Trans>
      </p>
      <ThrottleWizard st={st} get={get} rows={rows} />
      <h4>
        <Trans>If the ESC can't be calibrated: fit the output to it</Trans>
      </h4>
      <p className="setup-help muted">
        <Trans>
          Raise the output's Min until just below where the motor starts (about 20 µs below), then, at full throttle stick, set Max where the motor reaches its
          highest speed. Reversing and brushed ESCs often have a fixed range: set Min and Max to it, and Trim to where the motor stops. These are the same
          settings as on Servo Output.
        </Trans>
      </p>
      <div className="setup-row">
        <ServoStepTools />
        <button onClick={() => openVehiclePage("servo")}>
          <Trans>Servo Output ›</Trans>
        </button>
      </div>
      <ServoTable rows={rows} />
    </SetupSection>
  );
}

/** Sends a command and says on the Messages tab that it was sent, or why it failed. */
async function send(what: string, p: Promise<void>) {
  try {
    await p;
    logMessage(t`Sent: ${what}`);
  } catch (e) {
    const error = String(e);
    logMessage(t`${what} failed: ${error}`, 3);
  }
}

type End = ReturnType<typeof pwmEnd>;
/** A reversed stick or output reads low at full throttle. */
const flip = (end: End, reversed: boolean): End => (!reversed ? end : end === "high" ? "low" : end === "low" ? "high" : end);

/** The by-hand calibration, step by step: each step ticks itself off from the vehicle's mode,
 *  safety switch, arming, throttle stick (RC_CHANNELS) and throttle outputs (SERVO_OUTPUT_RAW).
 *  The user says only what MCS can't see: propeller off, battery in, the ESC's beeps. */
function ThrottleWizard({ st, get, rows }: { st: SetupState; get: Get; rows: ReturnType<typeof servoRows> }) {
  const v = st.live ? st.vehicle : null;
  const [progress, setProgress] = useState(NO_PROGRESS);
  const [aborted, setAborted] = useState(false);
  const [since, setSince] = useState<number | null>(null);
  const ch = get("RCMAP_THROTTLE") ?? 3;
  const stickUs = v?.rcChannels[ch - 1];
  const outs = rows.map((r) => ({ n: r.n, us: v?.servoOutputs[r.n - 1], max: r.params.MAX?.value }));
  const live: ThrottleLive | null = v && {
    modeNum: v.modeNum,
    outputsActive: v.outputsActive,
    armed: v.armed,
    stick: flip(pwmEnd(stickUs, get(`RC${ch}_MIN`), get(`RC${ch}_MAX`)), get(`RC${ch}_REVERSED`) === 1),
    outputs: rows.map((r, i) => flip(pwmEnd(outs[i].us, r.params.MIN?.value, r.params.MAX?.value), r.params.REVERSED?.value === 1)),
  };
  useEffect(() => {
    if (!live) return;
    const r = advanceThrottle(live, progress);
    if (r.progress === progress) return;
    setProgress(r.progress);
    if (r.aborted) setAborted(true);
  });
  const step = live ? throttleStep(live, progress) : progress.propsOff ? null : "prep";
  const at = step ? THROTTLE_STEPS.indexOf(step) : -1;
  const sysid = v?.sysid;
  const restart = () => {
    setProgress(NO_PROGRESS);
    setAborted(false);
    setSince(null);
  };
  // The stick at full but an output short of its Max: the ESC wouldn't learn full throttle.
  const short = live && live.stick === "high" ? outs.filter((_, i) => live.outputs[i] !== null && live.outputs[i] !== "high") : [];
  const readout = (
    <span className="esc-readout muted">
      <span>
        <Trans>
          Throttle stick (RC{ch}): {stickUs ? `${stickUs} µs` : "–"}
        </Trans>
      </span>
      {outs.map((o) => (
        <span key={o.n}>
          {" · "}
          <Trans>
            Output {o.n}: {o.us ? `${o.us} µs` : "–"}
          </Trans>
        </span>
      ))}
    </span>
  );
  const mode = v?.modeName ?? "–";
  const act = (id: ThrottleStep): ReactNode => {
    switch (id) {
      case "prep":
        return (
          <button
            onClick={() => {
              setSince(Date.now());
              setAborted(false);
              setProgress({ ...NO_PROGRESS, propsOff: true });
            }}
          >
            <Trans>Done: propeller off, battery out</Trans>
          </button>
        );
      case "manual":
        return (
          <>
            <button disabled={sysid === undefined} onClick={() => sysid !== undefined && void send(t`Set mode MANUAL`, api.setMode(sysid, MANUAL_MODE))}>
              <Trans>Switch to MANUAL</Trans>
            </button>
            <span className="muted">
              <Trans>Mode now: {mode}</Trans>
            </span>
          </>
        );
      case "safety":
        return (
          <ConfirmButton
            label={t`Make servos live`}
            confirmLabel={t`Make servos live?`}
            confirmId="servosLive"
            armed={v?.armed}
            disabled={sysid === undefined}
            title={t`Or press the safety switch on the vehicle`}
            onConfirm={() => sysid !== undefined && void send(t`Servos active (safety off)`, api.sendCommand(sysid, 176, [128, 0, 0, 0, 0, 0, 0]))}
          />
        );
      case "arm":
        return (
          <ConfirmButton
            label={t({ message: "Arm", context: "button: arm the vehicle" })}
            confirmId="arm"
            armed={v?.armed}
            className="danger"
            disabled={sysid === undefined}
            onConfirm={() => sysid !== undefined && void send(t({ message: "Arm", context: "action" }), api.arm(sysid, true))}
          />
        );
      case "battery":
        return (
          <>
            <button onClick={() => setProgress({ ...progress, battery: true })}>
              <Trans>Beeps heard</Trans>
            </button>
            {readout}
          </>
        );
      case "check":
        return (
          <>
            <ConfirmButton
              label={t({ message: "Disarm", context: "button: disarm the vehicle" })}
              confirmId="disarm"
              armed={v?.armed}
              disabled={sysid === undefined}
              onConfirm={() => sysid !== undefined && void send(t({ message: "Disarm", context: "action" }), api.arm(sysid, false))}
            />
            {readout}
          </>
        );
      case "stickHigh":
      case "stickLow":
        return readout;
      default:
        return null;
    }
  };
  const text: Record<Exclude<ThrottleStep, "done">, ReactNode> = {
    prep: <Trans>Propeller off. Power the autopilot from USB only: the battery (the ESC's power) stays disconnected.</Trans>,
    manual: <Trans>Switch to MANUAL.</Trans>,
    safety: <Trans>Turn the safety switch off: press it until its light is solid.</Trans>,
    arm: <Trans>Arm. If the vehicle refuses, its reason (PreArm: …) shows below.</Trans>,
    stickHigh: <Trans>Move the throttle stick to maximum.</Trans>,
    battery: <Trans>Connect the battery. The ESC beeps two or three times, and the motor doesn't turn.</Trans>,
    stickLow: <Trans>Lower the throttle stick quickly to zero. The ESC beeps: the range is learned.</Trans>,
    check: <Trans>Raise the throttle slowly and check that the motor follows, then disarm.</Trans>,
  };
  return (
    <div className="esc-wizard">
      {!v && (
        <div className="setup-banner">
          <Trans>Connect the vehicle over USB: each step then ticks itself off from what the vehicle reports.</Trans>
        </div>
      )}
      {aborted && (
        <div className="setup-banner warn" role="alert">
          <Trans>
            The vehicle disarmed before the throttle stick reached zero: the ESC may not have learned its range. Disconnect the battery and start again.
          </Trans>
        </div>
      )}
      <ol className="esc-steps" aria-label={t`ESC calibration steps`}>
        {THROTTLE_STEPS.slice(0, -1).map((id, i) => {
          const state = step === "done" || i < at ? "done" : i === at ? "now" : "todo";
          return (
            <li key={id} className={`esc-step ${state}`} aria-current={state === "now" ? "step" : undefined}>
              <span className="esc-step-mark" aria-hidden>
                {state === "done" ? "✓" : state === "now" ? "›" : ""}
              </span>
              {i + 1}. {text[id as Exclude<ThrottleStep, "done">]}
              {state === "now" && act(id) && <div className="setup-row esc-step-now">{act(id)}</div>}
              {state === "now" && id === "safety" && live?.outputsActive === null && (
                <div className="muted">
                  <Trans>This vehicle doesn't report a safety switch.</Trans>
                </div>
              )}
              {state === "now" &&
                (id === "stickHigh" || id === "battery") &&
                short.map((o) => (
                  <div key={o.n} className="warn-text">
                    <Trans>
                      The stick is at maximum but output {o.n} isn't near its Max ({o.max} µs): the ESC won't learn full throttle. Check THR_MAX and the
                      output's Max.
                    </Trans>
                  </div>
                ))}
              {state === "now" && id === "battery" && (
                <div className="muted">
                  <Trans>If the motor turns instead, the ESC didn't enter calibration: lower the stick, disarm and disconnect the battery.</Trans>
                </div>
              )}
            </li>
          );
        })}
      </ol>
      <div className="setup-row">
        {step === "done" && (
          <span className="good-text">
            <Trans>Calibration finished.</Trans>
          </span>
        )}
        <button disabled={!progress.propsOff && !aborted} onClick={restart}>
          <Trans>Start again</Trans>
        </button>
      </div>
      <VehicleMessages since={since} sysid={v?.sysid} />
    </div>
  );
}
