// "Joystick" panel (a SYSTEM module, on any screen): drive the vehicle with joysticks or a gamepad,
// as Mission Planner's Joystick window (ardupilot.org/copter/docs/common-joystick.html), in a dock
// panel. Each axis row picks its device and axis (a stick for roll and pitch, rudder pedals for
// yaw, a throttle unit for throttle: any mix of what Rust lists; or Detect, then move it), its job (RC channel, or Sub
// axis), stick or lever, reverse, expo, deadzone; each button row picks a device's button and its
// job (an Actions tab button, Joystick off, or a Sub button); then the vehicle's checks, and
// On / Off. One setup per kind of vehicle (joystick.ts); the kind shown is the vehicle's, else
// picked here. While on, the setup can't be edited (a change would turn it off: Rust's rule).
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import type { AxisBinding, AxisTarget, ButtonAction, JoystickConfig, JoystickPreset, JoystickSnapshot, ManualAxis, PadInfo, PadState } from "../../core/types";
import { vehicleChecks } from "../../joystick/checks";
import {
  FIRMWARE_OF,
  MANUAL_AXIS_LABEL,
  PRESET_LABEL,
  SETUPS_KEY,
  STOP_TEXT,
  type Setups,
  deviceName,
  devicesOf,
  devicesStore,
  isSaved,
  joystickStore,
  paramsNeeded,
  presetOf,
  resetSetup,
  saveSetup,
  startJoystick,
  stopJoystick,
  useSetup,
  withRanges,
} from "../../joystick/joystick";
import { padItems } from "../../joystick/padActions";
import { controlsStore } from "../../logic/engine";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { toast } from "../../shell/toast";
import { autopilotParamValue, paramStore, readParamsByName, singleParamStore } from "../../vehicle/paramStore";
import "./joystick.css";

const PRESETS: JoystickPreset[] = ["plane", "copter", "rover", "sub"];
const MANUAL_AXES: ManualAxis[] = ["x", "y", "z", "r"];
const POLL_MS = 100;

type Readings = Partial<Record<string, PadState>>;

/** The devices, what would be sent, polled while the panel is shown. */
function useJoystickState(): JoystickSnapshot | null {
  const [s, setS] = useState<JoystickSnapshot | null>(null);
  useEffect(() => {
    let live = true;
    const tick = () =>
      api
        .joystickState()
        .then((x) => live && setS(x))
        .catch(() => {});
    tick();
    const id = setInterval(tick, POLL_MS);
    return () => {
      live = false;
      clearInterval(id);
    };
  }, []);
  return s;
}

const targetKey = (target: AxisTarget) => (target.kind === "channel" ? `ch:${target.channel}` : `man:${target.axis}`);
const targetOf = (key: string): AxisTarget =>
  key.startsWith("ch:") ? { kind: "channel", channel: Number(key.slice(3)) } : { kind: "manual", axis: key.slice(4) as ManualAxis };
const actionKey = (a: ButtonAction | undefined) => (!a ? "" : a.kind === "bank" ? `bank:${a.item}` : a.kind === "vehicleButton" ? `vb:${a.index}` : "off");
const actionOf = (key: string): ButtonAction | null =>
  key === ""
    ? null
    : key === "off"
      ? { kind: "joystickOff" }
      : key.startsWith("vb:")
        ? { kind: "vehicleButton", index: Number(key.slice(3)) }
        : { kind: "bank", item: key.slice(5) };

/** A bank item that sets one named mode ("mode:Loiter", not a quick slot "mode:quick:n"). */
const isFixedMode = (item: string) => item.startsWith("mode:") && !item.startsWith("mode:quick:");

/** "device|index", for selects and held buttons. */
const key = (device: string, i: number) => `${device}|${i}`;
const unkey = (k: string): [string, number] => {
  const at = k.lastIndexOf("|");
  return [k.slice(0, at), Number(k.slice(at + 1))];
};

const axisName = (d: PadInfo | undefined, i: number) => {
  const n = i + 1;
  return d?.axes[i]?.name ?? t`Axis ${n}`;
};
const buttonName = (d: PadInfo | undefined, i: number) => {
  const n = i + 1;
  return d?.buttons[i] ?? t`Button ${n}`;
};
/** Every held button, as "device|index". */
const heldButtons = (pads: Readings) => Object.entries(pads).flatMap(([id, p]) => (p ? p.buttons.flatMap((b, i) => (b ? [key(id, i)] : [])) : []));

/** How far (of the -1..1 range) an axis must move from where it was for Detect to take it. */
export const DETECT_TRAVEL = 0.5;
/** How long Detect waits for a move. */
export const DETECT_MS = 15_000;
/** How often RC ranges the vehicle didn't answer for are asked again while the panel is open. */
const RANGE_RETRY_MS = 5_000;
const RANGE_PARAM = /^RC\d+_(MIN|TRIM|MAX)$/;

/** The axis moved furthest from `before` (at least DETECT_TRAVEL), on any device: [device, axis]. */
export function movedAxis(before: Readings, now: Readings): [string, number] | null {
  let best: [string, number] | null = null;
  let most = DETECT_TRAVEL;
  for (const [id, p] of Object.entries(now)) {
    const was = before[id];
    if (!p || !was) continue;
    p.axes.forEach((v, i) => {
      const moved = Math.abs(v - (was.axes[i] ?? v));
      if (moved >= most) [best, most] = [[id, i], moved];
    });
  }
  return best;
}

/** A live value as a bar: a stick from the middle, a lever from its idle end. */
function Bar({ value, lever, reverse }: { value: number; lever: boolean; reverse: boolean }) {
  const v = Math.max(-1, Math.min(1, value));
  const travel = reverse ? (1 - v) / 2 : (v + 1) / 2;
  const style = lever
    ? { left: 0, width: `${travel * 100}%` }
    : v >= 0
      ? { left: "50%", width: `${v * 50}%` }
      : { left: `${50 + v * 50}%`, width: `${-v * 50}%` };
  return (
    <span className="js-bar" title={value.toFixed(2)}>
      {!lever && <span className="js-bar-mid" />}
      <span className="js-bar-fill" style={style} />
    </span>
  );
}

export function JoystickPanel() {
  const v = useThrottledStore(vehicleStore, 250);
  const ui = useStore(joystickStore);
  const snap = useJoystickState();
  const controls = useStore(controlsStore);
  const devices = useStore(devicesStore);
  useStore(paramStore);
  useStore(singleParamStore);
  useSetting<Setups>(SETUPS_KEY, {});
  const vehiclePreset = presetOf(v?.firmware);
  const [picked, setPicked] = useState<JoystickPreset>("rover");
  const preset = vehiclePreset ?? picked;
  const config = useSetup(preset);

  // The parameters it needs, read by name (never the full list) while the panel is open. The RC
  // ranges are asked again while any is missing (a read that timed out would otherwise keep
  // Turn on disabled); the others may simply not exist on this firmware, so they are asked once.
  const sysid = v?.connected ? v.sysid : null;
  useEffect(() => {
    if (sysid === null || !vehiclePreset || !config) return;
    const needed = paramsNeeded(vehiclePreset, config);
    let reading = false;
    const read = (names: string[]) => {
      const missing = names.filter((n) => autopilotParamValue(n) === undefined);
      if (!missing.length || reading) return;
      reading = true;
      void readParamsByName(sysid, missing).finally(() => {
        reading = false;
      });
    };
    read(needed);
    const timer = setInterval(() => read(needed.filter((n) => RANGE_PARAM.test(n))), RANGE_RETRY_MS);
    return () => clearInterval(timer);
  }, [sysid, vehiclePreset, JSON.stringify(config?.axes.map((a) => a.target))]); // eslint-disable-line react-hooks/exhaustive-deps

  // The flight modes a button can set: the connected vehicle's, else its kind's.
  const [modes, setModes] = useState<string[]>([]);
  const modeSysid = vehiclePreset === preset && v?.connected ? v.sysid : null;
  useEffect(() => {
    let live = true;
    setModes([]);
    (modeSysid !== null ? api.getModes(modeSysid) : api.modesFor(FIRMWARE_OF[preset]))
      .then((m) => live && setModes((m ?? []).map((x) => x.name)))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [preset, modeSysid]);

  // Detect: the axis row waiting for a move, and where every axis was when it started.
  const [detecting, setDetecting] = useState<number | null>(null);
  const restAt = useRef<Readings>({});
  const detectingRow = detecting !== null && config && ui.active === null ? config.axes[detecting] : undefined;
  useEffect(() => {
    if (!detectingRow || !snap || detecting === null || !config) return;
    // A device first heard while waiting starts from where it is.
    for (const [id, p] of Object.entries(snap.pads)) if (!restAt.current[id]) restAt.current[id] = p;
    const hit = movedAxis(restAt.current, snap.pads);
    if (!hit) return;
    const [device, input] = hit;
    const lever = devices.find((d) => d.id === device)?.axes[input]?.lever ?? detectingRow.lever;
    saveSetup(preset, { ...config, axes: config.axes.map((x, j) => (j === detecting ? { ...x, device, input, lever } : x)) });
    setDetecting(null);
  }, [snap]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (detecting === null) return;
    const stop = () => setDetecting(null);
    const timer = setTimeout(stop, DETECT_MS);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && stop();
    window.addEventListener("keydown", esc);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("keydown", esc);
    };
  }, [detecting]);
  // The "+ Add button" row, open.
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    setDetecting(null);
    setAdding(false);
  }, [preset]);
  const detect = (i: number) => {
    if (detecting === i) return setDetecting(null);
    restAt.current = { ...(snap?.pads ?? {}) };
    setDetecting(i);
  };

  const items = useMemo(() => padItems(controls), [controls]);
  if (!config)
    return (
      <div className="panel-empty">
        <Trans>Loading the joystick setup…</Trans>
      </div>
    );

  const info = (id: string) => devices.find((d) => d.id === id);
  // The devices to offer: those plugged in, then any the setup uses that aren't.
  const offered: { id: string; d: PadInfo | undefined }[] = [
    ...devices.map((d) => ({ id: d.id, d })),
    ...devicesOf(config)
      .filter((id) => !info(id))
      .map((id) => ({ id, d: undefined })),
  ];
  const on = ui.active !== null;
  const active = String(ui.active);
  const blocked = snap?.blocked;
  const lastStop = ui.stopped && ui.stopped.reason !== "user" ? STOP_TEXT[ui.stopped.reason] : null;
  const plugged = devices.length ? devices.map((d) => d.name).join(", ") : t({ message: "none", context: "no devices" });
  const forThisVehicle = vehiclePreset === preset && !!v?.connected;
  const editable = !on;
  const set = (c: JoystickConfig) => saveSetup(preset, c);
  const setAxis = (i: number, b: Partial<AxisBinding>) => set({ ...config, axes: config.axes.map((x, j) => (j === i ? { ...x, ...b } : x)) });
  const setButton = (device: string, button: number, a: ButtonAction | null) =>
    set({
      ...config,
      buttons: [...config.buttons.filter((b) => !(b.device === device && b.button === button)), ...(a ? [{ device, button, action: a }] : [])],
    });
  const rc = config.output === "rcOverride";
  const presetLabel = PRESET_LABEL[preset];
  const ranged = withRanges(config);
  const checks = forThisVehicle ? vehicleChecks(preset, config, autopilotParamValue).problems : [];
  const pads: Readings = snap?.pads ?? {};
  const out = snap?.output ?? null;
  const sentFor = (target: AxisTarget): string => {
    if (!out) return "–";
    if (out.kind === "rc" && target.kind === "channel") return out.channels[target.channel - 1] ? String(out.channels[target.channel - 1]) : "–";
    if (out.kind === "manual" && target.kind === "manual") return String(out[target.axis]);
    return "–";
  };
  const targets = rc ? [1, 2, 3, 4, 5, 6, 7, 8].map((n) => `ch:${n}`) : MANUAL_AXES.map((a) => `man:${a}`);
  const axisCount = (id: string) => Math.max(info(id)?.axes.length ?? 0, ...config.axes.filter((a) => a.device === id).map((a) => a.input + 1));
  const held = heldButtons(pads);
  const heldNow = held.length
    ? held
        .map((k) => {
          const [id, i] = unkey(k);
          return `${deviceName(id)} › ${buttonName(info(id), i)}`;
        })
        .join(", ")
    : t({ message: "none", context: "no buttons held" });
  const freeButton = devices.some((d) => d.buttons.some((_, i) => !config.buttons.some((b) => b.device === d.id && b.button === i)));
  const freeAxis = devices.flatMap((d) => d.axes.map((_, i) => [d, i] as const)).find(([d, i]) => !config.axes.some((a) => a.device === d.id && a.input === i));

  // A new row starts on the first unused axis and waits for a move (Detect).
  const addAxis = () => {
    if (!freeAxis) return;
    const [d, input] = freeAxis;
    const target = targetOf(targets.find((k) => !config.axes.some((a) => targetKey(a.target) === k)) ?? targets[0]);
    set({ ...config, axes: [...config.axes, { device: d.id, input, lever: d.axes[input].lever, target, reverse: false, expo: 0, deadzone: 5 }] });
    detect(config.axes.length);
  };
  const turnOn = (id: number) =>
    startJoystick(id).catch((e) => {
      const why = e instanceof Error ? e.message : String(e);
      toast(t`Joystick not turned on: ${why}`);
    });

  const actionOptions = (current: ButtonAction | undefined) => {
    // A fixed mode it is bound to ("mode:Loiter"; "mode:quick:n" is an Actions tab button).
    const savedMode = current?.kind === "bank" && isFixedMode(current.item) ? current.item : null;
    const savedModeName = savedMode?.slice(5) ?? "";
    return (
      <>
        <option value="">{t({ message: "Nothing", context: "a joystick button does nothing" })}</option>
        <option value="off">{t`Joystick off`}</option>
        {!rc && (
          <optgroup label={t`Sub: the vehicle's button (BTNn_FUNCTION)`}>
            {Array.from({ length: 16 }, (_, n) => (
              <option key={n} value={`vb:${n}`}>
                {t`Vehicle button ${n} (BTN${n}_FUNCTION)`}
              </option>
            ))}
          </optgroup>
        )}
        <optgroup label={t`Flight modes (set at once; RTL asks as set for it)`}>
          {modes.map((m) => (
            <option key={m} value={`bank:mode:${m}`}>
              {t({ message: `Mode ${m}`, context: "a button that sets this flight mode" })}
            </option>
          ))}
          {savedMode && !modes.some((m) => `mode:${m}` === savedMode) && (
            <option value={`bank:${savedMode}`}>{t({ message: `Mode ${savedModeName}`, context: "a button that sets this flight mode" })}</option>
          )}
        </optgroup>
        <optgroup label={t`Actions tab buttons (their confirmation applies)`}>
          {items.map((it) => (
            <option key={it.id} value={`bank:${it.id}`}>
              {it.label}
            </option>
          ))}
          {current?.kind === "bank" && !savedMode && !items.some((it) => it.id === current.item) && (
            <option value={`bank:${current.item}`}>{t`Deleted button`}</option>
          )}
        </optgroup>
      </>
    );
  };

  return (
    <div className="js-panel">
      <div className="js-head">
        <span className="js-label">
          <Trans>Setup for</Trans>
        </span>
        {vehiclePreset ? (
          <b title={t`The connected vehicle's kind`}>{PRESET_LABEL[preset]}</b>
        ) : (
          <select
            value={preset}
            onChange={(e) => setPicked(e.target.value as JoystickPreset)}
            title={t`No vehicle connected: pick the kind of vehicle to set up`}
          >
            {PRESETS.map((p) => (
              <option key={p} value={p}>
                {PRESET_LABEL[p]}
              </option>
            ))}
          </select>
        )}
        <span className="muted">{rc ? "RC_CHANNELS_OVERRIDE" : "MANUAL_CONTROL"}</span>
        <span className="js-spacer" />
        {on ? (
          <button className="js-onoff danger" onClick={() => void stopJoystick()} title={t`Hand the sticks back to the RC radio (never asks)`}>
            <Trans>Joystick ON · Turn off</Trans>
          </button>
        ) : (
          <ConfirmButton
            // A confirmation started for one vehicle never turns it on for another one.
            key={v?.sysid ?? "none"}
            className="js-onoff primary"
            label={t`Turn joystick on`}
            confirmLabel={t`Drive with the joystick?`}
            confirmId="joystickOn"
            armed={v?.armed}
            disabled={!forThisVehicle || !!snap?.blocked}
            title={!forThisVehicle ? t`Connect a vehicle of this kind` : (snap?.blocked ?? t`Start sending the sticks to the vehicle`)}
            onConfirm={() => v && turnOn(v.sysid)}
          />
        )}
      </div>
      <div className={`js-status ${on ? "on" : ""}`}>
        {on
          ? t`Driving vehicle ${active}. It turns off by itself if any of its devices, the link or the vehicle goes.`
          : !forThisVehicle
            ? t`Off. Connect a vehicle of this kind to drive it.`
            : blocked
              ? t`Off: ${blocked}.`
              : t`Off. Ready.`}
        {!on && lastStop && (
          <span className="js-warn">
            {" "}
            <Trans>Last stop: {lastStop}.</Trans>
          </span>
        )}
      </div>
      <p className="muted js-devices">
        <Trans>Devices plugged in: {plugged}. Each axis and button below can use any of them.</Trans>
      </p>

      {checks.length > 0 && (
        <ul className="js-checks">
          {checks.map((c) => (
            <li key={c.text} className={c.level}>
              {c.text}
            </li>
          ))}
        </ul>
      )}

      <table className="js-table">
        <thead>
          <tr>
            <th>
              <Trans>Device and axis</Trans>
            </th>
            <th>
              <Trans context="live value">Live</Trans>
            </th>
            <th>
              <Trans context="what a joystick axis drives">Drives</Trans>
            </th>
            <th title={t`Rests at one end (trigger, throttle lever, slider, pedal): idle sends the channel's minimum. Off: a stick, centered sends trim.`}>
              <Trans context="a joystick axis that rests at one end">Lever</Trans>
            </th>
            <th title={t`Stick: the other way. Lever: its idle end is the other one.`}>
              <Trans>Reverse</Trans>
            </th>
            <th title={t`-100 to 100: 0 straight, 100 gentle in the middle and fast at the edges`}>
              <Trans>Expo</Trans>
            </th>
            <th title={t`Percent of the travel near rest that counts as rest`}>
              <Trans>Deadzone %</Trans>
            </th>
            {on ? (
              <th title={rc ? t`PWM sent (vehicle's RCn_MIN / TRIM / MAX)` : t`Value sent`}>
                <Trans context="value sent to the vehicle">Sent</Trans>
              </th>
            ) : (
              <th
                title={
                  rc
                    ? t`What would be sent if it were on (nothing goes out while it is off): PWM in the vehicle's RCn_MIN / TRIM / MAX`
                    : t`What would be sent if it were on (nothing goes out while it is off)`
                }
              >
                <Trans>Preview</Trans>
              </th>
            )}
            <th />
          </tr>
        </thead>
        <tbody>
          {config.axes.map((b, i) => {
            const r = ranged.axes[i].range;
            return (
              <tr key={i} className={detecting === i && editable ? "js-detecting" : undefined}>
                <td>
                  <button
                    className="js-detect"
                    disabled={!editable || !snap}
                    onClick={() => detect(i)}
                    title={
                      detecting === i
                        ? t`Move the stick, lever or pedal this row should use (click again or Esc to cancel)`
                        : t`Then move the stick, lever or pedal this row should use, on any device`
                    }
                  >
                    {detecting === i && editable ? t`Move it…` : t`Detect`}
                  </button>
                  <select
                    className="js-axis"
                    value={key(b.device, b.input)}
                    disabled={!editable}
                    onChange={(e) => {
                      const [device, input] = unkey(e.target.value);
                      setAxis(i, { device, input, lever: info(device)?.axes[input]?.lever ?? b.lever });
                    }}
                  >
                    {offered.map(({ id, d }) => {
                      const name = deviceName(id);
                      return (
                        <optgroup key={id} label={d ? d.name : t`${name} (not plugged in)`}>
                          {Array.from({ length: axisCount(id) }, (_, a) => (
                            <option key={a} value={key(id, a)}>
                              {`${d ? d.name : name} › ${axisName(d, a)}`}
                            </option>
                          ))}
                        </optgroup>
                      );
                    })}
                  </select>
                </td>
                <td>
                  <Bar value={pads[b.device]?.axes[b.input] ?? (b.lever ? -1 : 0)} lever={b.lever} reverse={b.reverse} />
                </td>
                <td>
                  <select value={targetKey(b.target)} disabled={!editable} onChange={(e) => setAxis(i, { target: targetOf(e.target.value) })}>
                    {targets.map((k) => {
                      const target = targetOf(k);
                      const channel = target.kind === "channel" ? target.channel : 0;
                      return (
                        <option key={k} value={k}>
                          {target.kind === "channel" ? t`Channel ${channel}` : MANUAL_AXIS_LABEL[target.axis]}
                        </option>
                      );
                    })}
                  </select>
                  {rc && forThisVehicle && (
                    <span className={`js-range ${r ? "muted" : "js-warn"}`} title={t`The vehicle's RCn_MIN / TRIM / MAX`}>
                      {r ? `${r.min} / ${r.trim} / ${r.max}` : t`range not read`}
                    </span>
                  )}
                </td>
                <td>
                  <input type="checkbox" checked={b.lever} disabled={!editable} onChange={(e) => setAxis(i, { lever: e.target.checked })} />
                </td>
                <td>
                  <input type="checkbox" checked={b.reverse} disabled={!editable} onChange={(e) => setAxis(i, { reverse: e.target.checked })} />
                </td>
                <td>
                  <NumberCell value={b.expo} min={-100} max={100} disabled={!editable} onChange={(n) => setAxis(i, { expo: n })} />
                </td>
                <td>
                  <NumberCell value={b.deadzone} min={0} max={50} disabled={!editable} onChange={(n) => setAxis(i, { deadzone: n })} />
                </td>
                <td className="js-sent">{sentFor(b.target)}</td>
                <td>
                  <button
                    className="js-x"
                    disabled={!editable}
                    title={t`Remove this axis`}
                    onClick={() => {
                      setDetecting(null);
                      set({ ...config, axes: config.axes.filter((_, j) => j !== i) });
                    }}
                  >
                    ✕
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="js-row">
        <button
          disabled={!editable || !freeAxis}
          onClick={addAxis}
          title={!freeAxis ? t`Plug a device in to see its axes` : t`Then move the stick, lever or pedal it should use (or pick it in the new row)`}
        >
          <Trans>+ Add axis</Trans>
        </button>
        <ConfirmButton
          label={t`Reset to MCS's default`}
          confirmLabel={t`Reset this setup?`}
          confirmId="delete"
          disabled={!editable || !isSaved(preset)}
          title={t`Back to MCS's ${presetLabel} setup for the devices plugged in`}
          onConfirm={() => {
            // Detect would otherwise put the next move on the restored default's row.
            setDetecting(null);
            resetSetup(preset);
          }}
        />
      </div>

      <table className="js-table js-buttons">
        <thead>
          <tr>
            <th>
              <Trans>Device and button</Trans>
            </th>
            <th />
            <th>
              <Trans>Does (while the joystick is on)</Trans>
            </th>
            <th />
          </tr>
        </thead>
        <tbody>
          {config.buttons.map(({ device, button, action }) => (
            <tr key={key(device, button)}>
              <td>
                {deviceName(device)} › {buttonName(info(device), button)}
              </td>
              <td>
                <span className={`js-led ${held.includes(key(device, button)) ? "on" : ""}`} />
              </td>
              <td>
                <select value={actionKey(action)} disabled={!editable} onChange={(e) => setButton(device, button, actionOf(e.target.value))}>
                  {actionOptions(action)}
                </select>
              </td>
              <td>
                <button className="js-x" disabled={!editable} title={t`Remove this button`} onClick={() => setButton(device, button, null)}>
                  ✕
                </button>
              </td>
            </tr>
          ))}
          {editable && adding && (
            <AddButtonRow
              devices={devices}
              held={snap ? held : null}
              bound={config.buttons.map((b) => key(b.device, b.button))}
              options={actionOptions(undefined)}
              onAdd={(k, a) => {
                setButton(...unkey(k), a);
                setAdding(false);
              }}
              onCancel={() => setAdding(false)}
            />
          )}
        </tbody>
      </table>
      <div className="js-row">
        <button
          disabled={!editable || adding || !freeButton}
          onClick={() => setAdding(true)}
          title={!freeButton ? t`Plug a device with buttons in` : t`Then press the button on any device (or pick it in the new row) and choose what it does`}
        >
          <Trans>+ Add button</Trans>
        </button>
      </div>
      <p className="muted js-held">
        <Trans>Held now: {heldNow}</Trans>
      </p>
      <p className="muted js-note">
        <Trans>
          Devices: Xbox-style gamepads and every other joystick, throttle, pedals or gamepad Windows lists as a game controller, read even while MCS isn't the
          active window. With several, the joystick turns off if any one it uses is unplugged. Actions tab buttons ask as set on SETTINGS › Confirmations:
          "Click twice" = press the button twice, "Click, then hold" = hold it.
        </Trans>
      </p>
    </div>
  );
}

/** A new button binding (opened by "+ Add button"): the button (the next one pressed on any
 *  device, else picked) and what it does. Buttons already held when it opened (latched switches)
 *  don't count as pressed. */
function AddButtonRow(props: {
  devices: PadInfo[];
  held: string[] | null;
  bound: string[];
  options: ReactNode;
  onAdd: (button: string, a: ButtonAction) => void;
  onCancel: () => void;
}) {
  const free = props.devices.flatMap((d) => d.buttons.map((_, i) => key(d.id, i)).filter((k) => !props.bound.includes(k)));
  const [pick, setPick] = useState<string | null>(null);
  // null until the devices' first reading: whatever is held then has been held all along.
  const before = useRef<string[] | null>(null);
  const heldKey = props.held?.join(",") ?? "none";
  useEffect(() => {
    const now = props.held;
    if (!now) return;
    const pressed = before.current ? now.filter((b) => !before.current!.includes(b) && !props.bound.includes(b)) : [];
    before.current = now;
    if (pressed.length) setPick(pressed[0]);
  }, [heldKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const button = pick !== null && free.includes(pick) ? pick : free[0];
  if (button === undefined) return null;
  return (
    <tr className="js-add">
      <td>
        <select value={button} onChange={(e) => setPick(e.target.value)} title={t`Press a button on any device to pick it`}>
          {props.devices
            .filter((d) => d.buttons.length)
            .map((d) => (
              <optgroup key={d.id} label={d.name}>
                {d.buttons.map((name, i) =>
                  props.bound.includes(key(d.id, i)) ? null : (
                    <option key={i} value={key(d.id, i)}>
                      {d.name} › {name}
                    </option>
                  ),
                )}
              </optgroup>
            ))}
        </select>
      </td>
      <td>
        <span className={`js-led ${props.held?.includes(button) ? "on" : ""}`} />
      </td>
      <td>
        <select
          value=""
          onChange={(e) => {
            const a = actionOf(e.target.value);
            if (a) props.onAdd(button, a);
          }}
          title={t`Give the button a job (press a button on a device to pick it first)`}
        >
          {props.options}
        </select>
      </td>
      <td>
        <button className="js-x" title={t`Don't add a button`} onClick={props.onCancel}>
          ✕
        </button>
      </td>
    </tr>
  );
}

/** A number typed in, applied when it is a number in range (else put back). */
function NumberCell(props: { value: number; min: number; max: number; disabled: boolean; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(props.value));
  const { min, max } = props;
  useEffect(() => setText(String(props.value)), [props.value]);
  const apply = () => {
    const n = Number(text);
    if (text.trim() !== "" && Number.isFinite(n) && n >= props.min && n <= props.max) props.onChange(n);
    else setText(String(props.value));
  };
  return (
    <input
      className="js-num"
      value={text}
      disabled={props.disabled}
      onChange={(e) => setText(e.target.value)}
      onBlur={apply}
      onKeyDown={(e) => e.key === "Enter" && apply()}
      title={t`${min} to ${max}`}
    />
  );
}
