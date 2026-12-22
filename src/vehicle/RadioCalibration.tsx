// VEHICLE > Radio Calibration (ArduPilot), after Mission Planner's page: every RC input's live
// PWM against its calibrated range, and a calibration that records the range of each stick and
// switch, then the centers. Beyond Mission Planner: both sticks drawn as the pilot holds them,
// which way each stick should move its PWM (to set Reversed right), channels that didn't move
// left alone, checks before writing (narrow travel, uncentered trims, throttle failsafe margin),
// the flight mode switch's position and mode, and each channel's RCn_OPTION in place. Spektrum
// satellite bind (DSM2 / DSMX / DSM8) as on Mission Planner's page.
import { Trans } from "@lingui/react/macro";
import { plural, t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import {
  AXES,
  AXIS_LABEL,
  type Axis,
  type CalRow,
  type Capture,
  DIRECTION_HINT,
  capture,
  emptyCapture,
  modeParams,
  modeSlot,
  RCMAP_PARAM,
  planCalibration,
  rcChannels,
  rcMap,
  remapWrites,
  stickPos,
  throttleFailsafe,
  validPwm,
} from "./radioCal";
import { barFraction } from "./servoParams";
import type { DsmProtocol } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import {
  ParamField,
  Px4Note,
  RebootBanner,
  type SetupState,
  SetupSection,
  SetupToolbar,
  calBlocked,
  useParamWriter,
  useSetupCommand,
  useSetupState,
  type ParamWriter,
} from "./setupKit";
import "./servo.css";

export const STICK_MODE_KEY = "setup.radio.stickMode";

type Phase = { kind: "idle" } | { kind: "capture" } | { kind: "center" } | { kind: "writing"; done: number; total: number };

export function RadioCalibration() {
  const st = useSetupState(50);
  const w = useParamWriter(t`Radio Calibration`);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [cap, setCap] = useState<Capture>(emptyCapture);
  const [skip, setSkip] = useState<Set<number>>(new Set());
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const [stickMode, setStickMode] = useSetting<1 | 2>(STICK_MODE_KEY, 2);
  const v = st.vehicle;
  const pwm = st.live ? (v?.rcChannels ?? []) : [];
  const sysid = v?.sysid;
  const ardupilot = st.live && v?.firmware !== "Px4";

  // RC_CHANNELS at 10 Hz while the page is open (2 Hz otherwise).
  useEffect(() => {
    if (sysid === undefined || !ardupilot) return;
    api.setupCommand(sysid, { kind: "rcFast", fast: true }).catch(() => {});
    return () => void api.setupCommand(sysid, { kind: "rcFast", fast: false }).catch(() => {});
  }, [sysid, ardupilot]);

  // Record the range while capturing.
  useEffect(() => {
    if (phase.kind === "capture") setCap((c) => capture(c, pwm));
  }, [pwm, phase.kind]);

  // Which channels are moving now (to find a stick or switch by wiggling it).
  const last = useRef<number[]>([]);
  const movedAt = useRef<number[]>([]);
  const now = Date.now();
  pwm.forEach((p, i) => {
    if (last.current[i] !== undefined && Math.abs(p - last.current[i]) > 15) movedAt.current[i] = now;
    last.current[i] = p;
  });

  if (st.firmware === "Px4") return <Px4Note what={t`Radio calibration`} />;

  const get = (name: string) => w.value(st.s.byName.get(name));
  const has = (name: string) => st.s.byName.has(name);
  const channels = rcChannels(has);
  const map = rcMap(get);
  const fs = throttleFailsafe(get);
  const mode = modeParams(has);
  const modeCh = mode ? get(mode.channel) : undefined;
  const blocked = calBlocked(st) ?? (!st.editable ? t`Read this vehicle's parameters first` : null);
  const noRc = st.live && !pwm.some(validPwm);
  const plan = phase.kind === "center" || phase.kind === "writing" ? planCalibration(cap, pwm, channels, map, fs) : null;
  const axisOf = (ch: number): Axis | undefined => AXES.find((a) => map[a] === ch);

  const startCal = () => {
    setCap(capture(emptyCapture(), pwm));
    setSkip(new Set());
    setResult(null);
    setPhase({ kind: "capture" });
  };
  const save = async () => {
    if (!plan) return;
    const rows = plan.filter((r) => r.moved && !skip.has(r.ch));
    const writes: [string, number][] = rows.flatMap(
      (r) =>
        [
          [`RC${r.ch}_MIN`, r.min],
          [`RC${r.ch}_MAX`, r.max],
          [`RC${r.ch}_TRIM`, r.trim],
        ] as [string, number][],
    );
    let failed = 0;
    for (let i = 0; i < writes.length; i++) {
      setPhase({ kind: "writing", done: i, total: writes.length });
      const [name, value] = writes[i];
      if (get(name) === value) continue;
      if (!(await w.write(name, value))) failed++;
    }
    setPhase({ kind: "idle" });
    const total = writes.length;
    const count = rows.length;
    const list = rows.map((r) => r.ch).join(", ");
    setResult(
      failed
        ? { ok: false, text: t`${failed} of ${total} parameters weren't written: see the error above.` }
        : { ok: true, text: plural(count, { one: `Calibrated # channel (${list}).`, other: `Calibrated # channels (${list}).` }) },
    );
  };

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`radio channels`}>
        <span className="muted">
          <Trans context="transmitter sticks">Sticks</Trans>
        </span>
        <div className="mode-switch radio-stick-mode" role="radiogroup" aria-label={t`Transmitter mode`}>
          {([1, 2] as const).map((m) => (
            <button
              key={m}
              role="radio"
              aria-checked={stickMode === m}
              className={stickMode === m ? "active" : ""}
              title={m === 2 ? t`Throttle and yaw on the left stick` : t`Throttle and roll on the right stick`}
              onClick={() => setStickMode(m)}
            >
              <Trans context="transmitter stick mode (Mode 1 / Mode 2)">Mode {m}</Trans>
            </button>
          ))}
        </div>
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        <div className="radio-top">
          <Sticks st={st} map={map} get={get} pwm={pwm} mode={stickMode} />
          <div className="radio-cal-box">
            <CalibrationSteps
              phase={phase}
              blocked={blocked}
              noRc={noRc}
              onStart={startCal}
              onNext={() => setPhase({ kind: "center" })}
              onSave={save}
              onCancel={() => setPhase({ kind: "idle" })}
              plan={plan}
              skip={skip}
              result={result}
            />
            <SpektrumBind st={st} />
            {mode && <ModeSwitch st={st} w={w} channel={mode.channel} slotParam={mode.mode} pwm={modeCh ? pwm[modeCh - 1] : undefined} />}
          </div>
        </div>
        <SetupSection title={t`Channels`}>
          {channels.length === 0 ? (
            <div className="muted">{st.s.params.length ? t`No RC channel parameters (RC1_MIN …).` : t`Read the parameters to see the channels.`}</div>
          ) : (
            <table className="setup-table radio-table">
              <thead>
                <tr>
                  <th>
                    <Trans context="radio table column: channel number">Ch</Trans>
                  </th>
                  <th
                    title={t`Sticks 1-4: which axis the channel is (RCMAP_*; picking one swaps the two channels). Others: what the channel does (RCn_OPTION)`}
                  >
                    <Trans context="radio table column: the channel's function">Option</Trans>
                  </th>
                  <th>
                    <Trans>Input now</Trans>
                  </th>
                  <th title={t`Reverse this input (RCn_REVERSED)`}>
                    <Trans context="radio table column: reversed">Rev</Trans>
                  </th>
                  <th title="RCn_MIN">
                    <Trans context="radio table column: RCn_MIN">Min</Trans>
                  </th>
                  <th title={t`RCn_TRIM: center / rest position`}>
                    <Trans context="radio table column: RCn_TRIM">Trim</Trans>
                  </th>
                  <th title="RCn_MAX">
                    <Trans context="radio table column: RCn_MAX">Max</Trans>
                  </th>
                  {plan && (
                    <th>
                      <Trans context="radio table column: write the calibration">Calibrate</Trans>
                    </th>
                  )}
                </tr>
              </thead>
              <tbody>
                {channels.map((ch) => (
                  <ChannelRow
                    key={ch}
                    ch={ch}
                    st={st}
                    w={w}
                    axis={axisOf(ch)}
                    isMode={modeCh === ch}
                    pwm={pwm[ch - 1]}
                    moving={now - (movedAt.current[ch - 1] ?? 0) < 600}
                    seen={phase.kind !== "idle" ? [cap.min[ch - 1], cap.max[ch - 1]] : null}
                    row={plan?.find((r) => r.ch === ch)}
                    included={!skip.has(ch)}
                    onInclude={(on) =>
                      setSkip((s) => {
                        const n = new Set(s);
                        if (on) n.delete(ch);
                        else n.add(ch);
                        return n;
                      })
                    }
                    get={get}
                    onRemap={async (axis) => {
                      for (const [name, value] of remapWrites(map, ch, axis)) if (!(await w.write(name, value))) break;
                    }}
                  />
                ))}
              </tbody>
            </table>
          )}
        </SetupSection>
      </div>
    </div>
  );
}

// Getters: `t` runs when the button is shown, in the language of the moment.
const DSM_BIND: { protocol: DsmProtocol; label: string; title: string }[] = [
  {
    protocol: "dsm2",
    get label() {
      return t`Bind DSM2`;
    },
    get title() {
      return t`Bind mode for a DSM2 transmitter`;
    },
  },
  {
    protocol: "dsmx",
    get label() {
      return t`Bind DSMX`;
    },
    get title() {
      return t`Bind mode for a DSMX transmitter`;
    },
  },
  {
    protocol: "dsmx8",
    get label() {
      return t`Bind DSM8`;
    },
    get title() {
      return t`Bind mode for DSMX at 8 channels (MAVLink RC_SUB_TYPE_SPEKTRUM_DSMX8)`;
    },
  },
];

/** Spektrum satellite receivers have no bind button: the autopilot puts the one on its DSM port
 *  into bind mode (MAV_CMD_START_RX_PAIR; https://ardupilot.org/copter/docs/common-spektrum-rc.html). */
function SpektrumBind({ st }: { st: SetupState }) {
  const cmd = useSetupCommand(st);
  const box = useRef<HTMLDivElement>(null);
  const blocked = calBlocked(st);
  const bind = async (b: (typeof DSM_BIND)[number]) => {
    const doc = box.current?.ownerDocument;
    const label = b.label;
    const answer = await cmd.run({ kind: "spektrumBind", protocol: b.protocol }, label);
    if (answer === "accepted") toast(t`${label}: the receiver is in bind mode. Bind the transmitter now.`, { severity: "info", doc });
    // Started but not confirmed: say so, so the operator checks the receiver before binding.
    else if (answer)
      toast(t`${label}: the autopilot has started bind mode but hasn't confirmed it (${answer}). Check the receiver before binding the transmitter.`, {
        severity: "warn",
        doc,
      });
  };
  useEffect(() => {
    if (cmd.result && !cmd.result.ok) toast(cmd.result.text, { doc: box.current?.ownerDocument });
  }, [cmd.result]);
  return (
    <div className="radio-step" ref={box}>
      <div className="radio-step-title">
        <Trans>Spektrum bind</Trans>
      </div>
      <p className="muted setup-help">
        <Trans>
          For a Spektrum satellite receiver on the autopilot's SPKT / DSM port: puts it into bind mode, then bind the transmitter as usual with the same
          protocol.
        </Trans>
      </p>
      <div className="setup-row">
        {DSM_BIND.map((b) => (
          <ConfirmButton
            key={`${st.vehicle?.sysid}:${b.protocol}`} // another vehicle: confirm again
            label={b.label}
            confirmLabel={t`Bind now?`}
            confirmId="spektrumBind"
            armed={st.vehicle?.armed}
            disabled={!!blocked || cmd.busy !== null}
            title={blocked ?? b.title}
            onConfirm={() => void bind(b)}
          />
        ))}
      </div>
    </div>
  );
}

function CalibrationSteps(props: {
  phase: Phase;
  blocked: string | null;
  noRc: boolean;
  onStart: () => void;
  onNext: () => void;
  onSave: () => void;
  onCancel: () => void;
  plan: CalRow[] | null;
  skip: Set<number>;
  result: { ok: boolean; text: string } | null;
}) {
  const { phase, plan } = props;
  if (phase.kind === "idle")
    return (
      <div className="radio-step">
        <div className="radio-step-title">
          <Trans>Calibration</Trans>
        </div>
        <p className="muted setup-help">
          <Trans>Records the lowest and highest PWM of every stick and switch, then the center of each. Props off: the motors may respond to the sticks.</Trans>
        </p>
        {props.noRc && (
          <div className="warn-text">
            <Trans>No RC input: is the transmitter on and the receiver bound?</Trans>
          </div>
        )}
        <button className="primary" disabled={!!props.blocked || props.noRc} title={props.blocked ?? t`Start recording`} onClick={props.onStart}>
          <Trans>Calibrate Radio</Trans>
        </button>
        {props.result && <div className={props.result.ok ? "good-text" : "bad-text"}>{props.result.text}</div>}
      </div>
    );
  if (phase.kind === "capture")
    return (
      <div className="radio-step">
        <div className="radio-step-title">
          <Trans>1 / 2 · Move everything to both ends</Trans>
        </div>
        <p>
          <Trans>Move both sticks all the way round their edges, and every switch and knob to each end, a few times. The ranges fill in below.</Trans>
        </p>
        <div className="setup-row">
          <button className="primary" onClick={props.onNext}>
            <Trans>Next: center the sticks</Trans>
          </button>
          <button onClick={props.onCancel}>
            <Trans context="button: cancel radio calibration">Cancel</Trans>
          </button>
        </div>
      </div>
    );
  const warnings = plan?.filter((r) => !props.skip.has(r.ch)).flatMap((r) => r.warnings) ?? [];
  const writing = phase.kind === "writing";
  const done = writing ? String(phase.done) : "000";
  const total = writing ? String(phase.total) : "000";
  return (
    <div className="radio-step">
      <div className="radio-step-title">
        <Trans>2 / 2 · Center the sticks</Trans>
      </div>
      <p>
        <Trans>Center roll, pitch and yaw, put the throttle all the way down and the switches in their normal position. Then Save.</Trans>
      </p>
      {warnings.length > 0 && (
        <ul className="radio-warnings">
          {warnings.map((warning) => (
            <li key={warning} className="warn-text">
              {warning}
            </li>
          ))}
        </ul>
      )}
      <div className="setup-row">
        <button
          className="primary"
          disabled={writing || !plan?.some((r) => r.moved && !props.skip.has(r.ch))}
          onClick={props.onSave}
          title={t`Write RCn_MIN, RCn_TRIM and RCn_MAX of the ticked channels`}
        >
          <span className="size-stack">
            <span className={writing ? "size-hidden" : ""}>
              <Trans>Save calibration</Trans>
            </span>
            <span className={writing ? "" : "size-hidden"}>{t`Writing ${done} / ${total}`}</span>
          </span>
        </button>
        <button disabled={writing} onClick={props.onCancel}>
          <Trans context="button: cancel radio calibration">Cancel</Trans>
        </button>
      </div>
    </div>
  );
}

function ChannelRow(props: {
  ch: number;
  st: SetupState;
  w: ParamWriter;
  axis: Axis | undefined;
  isMode: boolean;
  pwm: number | undefined;
  moving: boolean;
  seen: [number | null, number | null] | null;
  row: CalRow | undefined;
  included: boolean;
  onInclude: (on: boolean) => void;
  get: (name: string) => number | undefined;
  onRemap: (axis: Axis) => void;
}) {
  const { ch, st, w, axis, pwm, get } = props;
  const [min, trim, max] = [get(`RC${ch}_MIN`), get(`RC${ch}_TRIM`), get(`RC${ch}_MAX`)];
  const rev = st.s.byName.get(`RC${ch}_REVERSED`);
  const tick = (v: number | null | undefined, cls: string) =>
    v ? <span className={`servo-tick ${cls}`} style={{ left: `${barFraction(v) * 100}%` }} /> : null;
  const [lo, hi] = props.seen ?? [null, null];
  const hint = axis ? DIRECTION_HINT[axis] : "";
  const plannedMin = props.row?.min;
  const plannedTrim = props.row?.trim;
  const plannedMax = props.row?.max;
  return (
    <tr className={props.moving ? "radio-moving" : undefined}>
      <td className="servo-n">{ch}</td>
      <td className="radio-option">
        {axis ? (
          <select
            className="setup-select radio-axis"
            aria-label={t`Channel ${ch} stick`}
            value={axis}
            disabled={!st.editable || !AXES.every((a) => st.s.byName.has(RCMAP_PARAM[a]))}
            title={t`${hint}. Picking another axis swaps it with the channel that has it now (RCMAP_*, reboot to apply).`}
            onChange={(e) => props.onRemap(e.target.value as Axis)}
          >
            {AXES.map((a) => (
              <option key={a} value={a}>
                {AXIS_LABEL[a]}
              </option>
            ))}
          </select>
        ) : props.isMode ? (
          <span className="setup-chip" title={t`The flight mode switch (set in Flight modes above)`}>
            <Trans>Mode switch</Trans>
          </span>
        ) : (
          <ParamField name={`RC${ch}_OPTION`} st={st} w={w} showValue />
        )}
      </td>
      <td>
        <div className="servo-bar radio-bar" title={validPwm(pwm) ? `${pwm} µs` : t`No signal`}>
          {lo !== null && hi !== null && (
            <span className="radio-seen" style={{ left: `${barFraction(lo) * 100}%`, width: `${(barFraction(hi) - barFraction(lo)) * 100}%` }} />
          )}
          {validPwm(pwm) && <span className="radio-needle" style={{ left: `${barFraction(pwm) * 100}%` }} />}
          {tick(min, "min")}
          {tick(trim, "trim")}
          {tick(max, "max")}
          <span className="servo-pwm">{validPwm(pwm) ? pwm : "–"}</span>
        </div>
      </td>
      <td className="servo-rev">
        {rev ? (
          <input
            type="checkbox"
            aria-label={t`Reverse channel ${ch}`}
            checked={(w.value(rev) ?? 0) !== 0}
            disabled={!st.editable}
            onChange={(e) => w.write(rev.name, e.target.checked ? 1 : 0)}
          />
        ) : (
          <span className="muted">–</span>
        )}
      </td>
      <td>
        <ParamField name={`RC${ch}_MIN`} st={st} w={w} unit="" />
      </td>
      <td>
        <ParamField name={`RC${ch}_TRIM`} st={st} w={w} unit="" />
      </td>
      <td>
        <ParamField name={`RC${ch}_MAX`} st={st} w={w} unit="" />
      </td>
      {props.row !== undefined && (
        <td className="radio-plan">
          {props.row.moved ? (
            <label title={t`Write this channel's new range and trim`}>
              <input type="checkbox" checked={props.included} onChange={(e) => props.onInclude(e.target.checked)} /> {plannedMin} · {plannedTrim} · {plannedMax}
            </label>
          ) : (
            <span className="muted">
              <Trans>not moved: unchanged</Trans>
            </span>
          )}
        </td>
      )}
    </tr>
  );
}

/** Both sticks as the pilot holds them (Mode 2: throttle / yaw left; Mode 1: throttle right). */
function Sticks(props: { st: SetupState; map: Record<Axis, number>; get: (name: string) => number | undefined; pwm: number[]; mode: 1 | 2 }) {
  const { map, get, pwm } = props;
  const pos = (a: Axis) => {
    const ch = map[a];
    return stickPos(pwm[ch - 1], get(`RC${ch}_MIN`), get(`RC${ch}_MAX`), (get(`RC${ch}_REVERSED`) ?? 0) !== 0);
  };
  // Screen y grows down: stick forward / throttle up is up. Pitch forward lowers its PWM.
  const L = AXIS_LABEL;
  const left =
    props.mode === 2 ? { x: pos("yaw"), y: -pos("throttle"), xl: L.yaw, yl: L.throttle } : { x: pos("yaw"), y: pos("pitch"), xl: L.yaw, yl: L.pitch };
  const right =
    props.mode === 2 ? { x: pos("roll"), y: pos("pitch"), xl: L.roll, yl: L.pitch } : { x: pos("roll"), y: -pos("throttle"), xl: L.roll, yl: L.throttle };
  const stickLabel = (s: { xl: string; yl: string }) => {
    const vertical = s.yl;
    const horizontal = s.xl;
    return t`${vertical} / ${horizontal} stick`;
  };
  return (
    <div className="radio-sticks" aria-label={t({ message: "Sticks", context: "transmitter sticks" })}>
      {[left, right].map((s, i) => (
        <div key={i} className="radio-stick">
          <svg viewBox="-60 -60 120 120" width="130" height="130" role="img" aria-label={stickLabel(s)}>
            <rect x="-50" y="-50" width="100" height="100" rx="8" className="radio-gimbal" />
            <line x1="-50" y1="0" x2="50" y2="0" className="radio-cross" />
            <line x1="0" y1="-50" x2="0" y2="50" className="radio-cross" />
            <circle cx={s.x * 44} cy={s.y * 44} r="8" className="radio-knob" />
          </svg>
          <div className="muted small">
            {s.yl} ↕ · {s.xl} ↔
          </div>
        </div>
      ))}
    </div>
  );
}

/** The flight mode switch: its channel, the position it is in and the six modes. */
function ModeSwitch(props: { st: SetupState; w: ParamWriter; channel: string; slotParam: (n: number) => string; pwm: number | undefined }) {
  const { st, w } = props;
  const slot = modeSlot(props.pwm);
  return (
    <div className="radio-step radio-modes">
      <div className="radio-step-title">
        <Trans>Flight modes</Trans> <ParamField name={props.channel} label={t`on channel`} st={st} w={w} number />
        <span className="muted">{validPwm(props.pwm) ? `${props.pwm} µs` : t`no signal`}</span>
      </div>
      <ol>
        {[1, 2, 3, 4, 5, 6].map((n) => (
          <li key={n} className={slot === n ? "active" : ""}>
            <span className="radio-mode-n">{n}</span>
            <ParamField name={props.slotParam(n)} st={st} w={w} showValue />
            <span className="muted small">{["≤1230", "1231-1360", "1361-1490", "1491-1620", "1621-1749", "≥1750"][n - 1]}</span>
          </li>
        ))}
      </ol>
    </div>
  );
}
