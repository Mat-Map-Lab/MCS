// Building blocks of the VEHICLE setup pages (Accelerometer, Compass, Radio Calibration, Battery
// Monitor): the vehicle and its parameters, a parameter written straight away, the toolbar, the
// reboot banner, running a calibration command and the vehicle's messages meanwhile.
import { Plural, Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { createStore, useStore, useThrottledStore } from "../core/store";
import { autopilotOf, messagesStore, vehicleStore } from "../core/telemetry";
import type { Param, ParamMeta, SetupCommand, VehicleState } from "../core/types";
import { ValueInput, fmt } from "./FullParamTree";
import {
  type ParamTarget,
  currentTarget,
  fromAutopilot,
  isIntegerParam,
  listMeta,
  loadMeta,
  metaStore,
  paramStore,
  refreshParams,
  type ParamState,
} from "./paramStore";
import { ParamWarning, editedParamWarning } from "./paramWarnings";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { clearReboot, rebootAutopilot, rebootStore, writeSetupParam } from "./setupParams";
import "./setup.css";

/** How often the pages redraw from the parameter list and telemetry. */
export const PARAMS_REDRAW_MS = 100;

export interface SetupState {
  s: ParamState;
  meta: Record<string, ParamMeta> | undefined;
  vehicle: VehicleState | null;
  /** Connected now (heartbeats arriving). */
  live: boolean;
  /** The parameters are the connected vehicle's autopilot's: they can be written. */
  editable: boolean;
  firmware: VehicleState["firmware"] | null;
}

/** The shown vehicle and its parameters (with their docs, loaded for its firmware version). */
export function useSetupState(telemetryMs = PARAMS_REDRAW_MS): SetupState {
  const s = useThrottledStore(paramStore, PARAMS_REDRAW_MS);
  const metaSet = listMeta(useStore(metaStore), s);
  const vehicle = useThrottledStore(vehicleStore, telemetryMs);
  const firmware = (vehicle?.connected ? vehicle.firmware : null) ?? s.firmware;
  const vehicleId = vehicle?.connected ? vehicle.sysid : undefined;
  useEffect(() => {
    if (firmware) loadMeta(firmware, vehicleId);
  }, [firmware, vehicleId]);
  return { s, meta: metaSet?.params, vehicle, live: !!vehicle?.connected, editable: fromAutopilot(s, vehicle), firmware };
}

export interface ParamWriter {
  /** Parameter name → the value being written to the list shown (shown meanwhile). */
  writing: Map<string, number>;
  /** Write now; a change while one is in flight is queued (only the newest counts). Resolves
   *  true when written, false when the user said no, it failed or a newer change replaced it
   *  before it was sent (errors are a toast). */
  write: (name: string, value: number) => Promise<boolean>;
  /** Set or clear one bit of a bitmask, on top of the value being written (if any): two quick
   *  clicks keep each other's bits. */
  toggleBit: (name: string, bit: number, on: boolean) => Promise<boolean>;
  /** The value shown for a parameter: the one being written, else the vehicle's. */
  value: (p: Param | undefined) => number | undefined;
}

/** One parameter of one list being written: what to send after the write in flight (null: none),
 *  and who waits for that. */
interface WriteSlot {
  next: { value: number; done: ((ok: boolean) => void)[] } | null;
}

// Shared by every setup page and kept when a page closes: Failsafes and Battery Monitor edit the
// same battery parameters, and leaving a page mid-write must not start a second, competing write.
// Keyed by the list written to (link, vehicle, list loaded) and the name.
const slots = new Map<string, WriteSlot>();
/** Key → the newest value asked for (shown until the vehicle's list has it). */
const intendedStore = createStore<ReadonlyMap<string, number>>(new Map());
const slotKey = (target: ParamTarget, name: string) => `${target.link}/${target.sysid}/${target.generation}/${name}`;

function setIntended(key: string, value: number | null) {
  const m = new Map(intendedStore.get());
  if (value === null) m.delete(key);
  else m.set(key, value);
  intendedStore.set(m);
}

async function queueWrite(name: string, value: number, confirm: (text: string) => Promise<boolean>): Promise<boolean> {
  const target = currentTarget();
  if (!target) {
    toast(t`${name}: Vehicle not connected`);
    return false;
  }
  const key = slotKey(target, name);
  setIntended(key, value);
  const busy = slots.get(key);
  if (busy) {
    // Replaces any value still waiting: that one is never sent.
    busy.next?.done.forEach((d) => d(false));
    return new Promise((resolve) => (busy.next = { value, done: [resolve] }));
  }
  const slot: WriteSlot = { next: null };
  slots.set(key, slot);
  let v = value;
  let waiting: ((ok: boolean) => void)[] = [];
  let ok = true;
  try {
    for (;;) {
      ok = await writeSetupParam(name, v, confirm, target);
      waiting.forEach((d) => d(ok));
      waiting = [];
      if (!slot.next) break;
      ({ value: v, done: waiting } = slot.next);
      slot.next = null;
    }
  } catch (e) {
    ok = false;
    waiting.forEach((d) => d(false));
    const dropped = slot.next;
    slot.next = null;
    dropped?.done.forEach((d) => d(false));
    const error = String(e);
    const newer = dropped ? fmt(dropped.value) : "";
    toast(dropped ? t`${name}: ${error} (your newer change to ${newer} wasn't sent either: set it again)` : `${name}: ${error}`);
  } finally {
    slots.delete(key);
    const done = () => {
      if (!slots.has(key) && (!ok || intendedStore.get().get(key) === v)) setIntended(key, null);
    };
    // Keep showing the written value until the (throttled) parameter list has it too.
    if (!ok) done();
    else window.setTimeout(done, PARAMS_REDRAW_MS + 50);
  }
  return ok;
}

/** Parameter writes for a page (one at a time per parameter: two at once could each see the
 *  other's echo). `title`: the "are you sure?" window's title. */
export function useParamWriter(title: string): ParamWriter {
  const intended = useStore(intendedStore);
  const s = useThrottledStore(paramStore, PARAMS_REDRAW_MS);
  const confirm = (text: string) => ask(text, { title, kind: "warning" });
  const prefix = s.sysid === null || s.component !== null ? null : `${s.link}/${s.sysid}/${s.generation}/`;
  const writing = new Map<string, number>();
  if (prefix) for (const [k, v] of intended) if (k.startsWith(prefix)) writing.set(k.slice(prefix.length), v);
  const write = (name: string, value: number) => queueWrite(name, value, confirm);
  const toggleBit = (name: string, bit: number, on: boolean) => {
    const base = writing.get(name) ?? s.byName.get(name)?.value;
    if (base === undefined) return Promise.resolve(false);
    return write(name, on ? base | (1 << bit) : base & ~(1 << bit));
  };
  return { writing, write, toggleBit, value: (p) => (p ? (writing.get(p.name) ?? p.value) : undefined) };
}

/** Refresh Params, what the page can do with the parameters it has, and the page's own tools. */
/** `readOnly`: the page only shows parameters (it never writes). */
/** `note`: what happens to the parameters, on a page that doesn't write each change straight away. */
export function SetupToolbar(props: { st: SetupState; children?: ReactNode; what: string; readOnly?: boolean; note?: string }) {
  const { s, vehicle } = props.st;
  const [reading, setReading] = useState(false);
  const onRefresh = async () => {
    if (vehicle?.armed && !(await ask(t`The vehicle is ARMED. Read all parameters anyway?`, { title: t`Refresh Params`, kind: "warning" }))) return;
    setReading(true);
    try {
      await refreshParams(autopilotOf(vehicle?.sysid)); // the autopilot, whatever is picked in the vehicle list
    } catch (e) {
      const error = String(e);
      toast(t`Refresh Params failed: ${error}`);
    } finally {
      setReading(false);
    }
  };
  let note: ReactNode;
  const what = props.what;
  const source = s.source;
  if (s.loading) {
    const progress = s.loading.total ? `${s.loading.done} / ${s.loading.total}` : "";
    note = (
      <span className="muted">
        <Trans>Reading parameters… {progress}</Trans>
      </span>
    );
  } else if (!s.params.length)
    note = <span className="muted">{vehicle?.connected ? t`No parameters read yet: Refresh Params.` : t`Connect a vehicle to see its ${what}.`}</span>;
  else if (props.readOnly)
    note = (
      <span className="muted">
        <Trans>Read-only, from the parameters ({source}).</Trans>
      </span>
    );
  else if (!props.st.editable)
    note = (
      <span className="warn-text">
        <Trans>
          These parameters weren't read from the connected vehicle on this connection ({source}): shown only, not written. Refresh Params reads them.
        </Trans>
      </span>
    );
  else note = <span className="muted">{props.note ?? t`Changes are written to the vehicle straight away.`}</span>;
  return (
    <div className="param-toolbar">
      <button className="danger" onClick={onRefresh} disabled={!vehicle?.connected || reading || !!s.loading} title={t`Read all parameters from the vehicle`}>
        ⟳ <Trans>Refresh Params</Trans>
      </button>
      {props.children && <span className="sep" />}
      {props.children}
      <span className="sep" />
      {note}
    </div>
  );
}

/**
 * One parameter, written as soon as it is changed: a drop-down of its documented values, else a
 * number box (Enter / leaving the box writes). Units from its docs. "–" when the vehicle lacks it.
 */
export function ParamField(props: {
  name: string;
  st: SetupState;
  w: ParamWriter;
  label?: ReactNode;
  /** Shown after the box instead of the documented units. */
  unit?: string;
  className?: string;
  disabled?: boolean;
  /** No drop-down even when documented (a number is clearer, e.g. a pin). */
  number?: boolean;
  /** A bitmask: one check box per documented bit (a number box when undocumented). */
  bits?: boolean;
  /** Each drop-down option shows its number beside its name ("Loiter - 5"). */
  showValue?: boolean;
}) {
  const { st, w, name } = props;
  const p = st.s.byName.get(name);
  const meta = st.meta?.[name];
  const value = w.value(p);
  const off = !p || !st.editable || props.disabled || meta?.readOnly;
  const unit = props.unit ?? meta?.units ?? "";
  const title = [meta?.displayName, meta?.description].filter(Boolean).join(": ") || name;
  let box: ReactNode;
  if (!p || value === undefined)
    box = (
      <span className="muted" title={t`${name} isn't in this vehicle's parameter list`}>
        –
      </span>
    );
  else if (props.bits && meta?.bitmask.length) {
    box = (
      <span className={`setup-bits ${w.writing.has(name) ? "pending" : ""}`} role="group" aria-label={name}>
        {meta.bitmask.map(([bit, label]) => (
          <label key={bit} className="setup-bit">
            <input type="checkbox" checked={(value & (1 << bit)) !== 0} disabled={!!off} onChange={(e) => w.toggleBit(name, bit, e.target.checked)} />
            {label}
          </label>
        ))}
      </span>
    );
  } else if (meta?.values.length && !props.number) {
    // A float32 parameter reads back as 0.800000011920929, not the documented 0.8.
    const known = meta.values.find(([v]) => Math.abs(v - value) <= 1e-6 * Math.max(1, Math.abs(v)));
    const shown = fmt(value);
    box = (
      <select
        className={`setup-select ${w.writing.has(name) ? "pending" : ""}`}
        aria-label={name}
        title={known?.[1]}
        value={String(known ? known[0] : value)}
        disabled={off}
        onChange={(e) => w.write(name, Number(e.target.value))}
      >
        {!known && <option value={String(value)}>{t`${shown} (not a listed option)`}</option>}
        {meta.values.map(([v, label]) => (
          <option key={v} value={String(v)}>
            {props.showValue ? `${label} - ${v}` : label}
          </option>
        ))}
      </select>
    );
  } else {
    box = (
      <ValueInput
        className={`param-value setup-num ${w.writing.has(name) ? "pending" : ""}`}
        value={value}
        integer={isIntegerParam(p)}
        readOnly={!!off}
        range={meta?.range}
        step={meta?.increment ?? undefined}
        ariaLabel={name}
        // Against the value shown (the one being written, if any): putting back the vehicle's value
        // while a write is in flight must still queue it, or the write in flight would win.
        onCommit={(v) => v !== value && w.write(name, v)}
      />
    );
  }
  // Check boxes have their own labels (a label can't hold labels).
  const Outer = props.bits && meta?.bitmask.length ? "div" : "label";
  const warning = editedParamWarning(name, p?.value, value);
  return (
    <>
      <Outer className={`setup-field ${warning ? "param-danger" : ""} ${props.className ?? ""}`} title={title}>
        {props.label !== undefined && <span className="setup-field-label">{props.label}</span>}
        {box}
        {unit && p && <span className="muted setup-unit">{unit}</span>}
      </Outer>
      <ParamWarning text={warning} />
    </>
  );
}

/** "Reboot to apply": shown while parameters written on these pages (or a calibration) wait for
 *  the autopilot to restart. */
export function RebootBanner({ st }: { st: SetupState }) {
  const r = useStore(rebootStore);
  const sysid = st.vehicle?.sysid;
  const cmd = useSetupCommand(st);
  useEffect(() => {
    if (r && sysid !== undefined && r.sysid !== sysid) clearReboot();
  }, [r, sysid]);
  if (!r || r.sysid !== sysid) return null;
  const reasons = r.reasons.join(", ");
  const count = r.reasons.length;
  return (
    <div className="setup-banner warn">
      <span>
        <Plural
          value={count}
          one={
            <Trans>
              <b>Reboot needed:</b> {reasons} takes effect after the autopilot restarts.
            </Trans>
          }
          other={
            <Trans>
              <b>Reboot needed:</b> {reasons} take effect after the autopilot restarts.
            </Trans>
          }
        />
      </span>
      <RebootButton st={st} cmd={cmd} />
      <CommandResult cmd={cmd} />
    </div>
  );
}

export function RebootButton({ st, cmd }: { st: SetupState; cmd: SetupCommandRunner }) {
  return (
    <ConfirmButton
      label={t`⟳ Reboot autopilot`}
      confirmLabel={t`Reboot now?`}
      confirmId="reboot"
      className="danger"
      disabled={!st.live || st.vehicle?.armed || cmd.busy !== null}
      title={st.vehicle?.armed ? t`Disarm first: the autopilot refuses to reboot while armed` : t`Restart the autopilot (the link drops for a few seconds)`}
      onConfirm={async () => {
        await cmd.run({ kind: "reboot" }, t({ message: "Reboot", context: "command being sent: reboot the autopilot" }));
      }}
    />
  );
}

export interface SetupCommandRunner {
  /** The command being sent (its label), null when none. */
  busy: string | null;
  /** The last answer: accepted, or why not. */
  result: { ok: boolean; text: string } | null;
  setResult: (r: { ok: boolean; text: string } | null) => void;
  /** Send and wait for the vehicle's answer: "accepted", "in progress" (started, not confirmed),
   *  or null when refused or unanswered. */
  run: (command: SetupCommand, label: string) => Promise<string | null>;
}

export function useSetupCommand(st: SetupState): SetupCommandRunner {
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const sysid = st.vehicle?.sysid;
  const run = async (command: SetupCommand, label: string) => {
    if (sysid === undefined) return null;
    setBusy(label);
    setResult(null);
    try {
      const r = command.kind === "reboot" ? await rebootAutopilot(sysid) : await api.setupCommand(sysid, command);
      setResult({ ok: true, text: `${label}: ${r}` });
      return r;
    } catch (e) {
      setResult({ ok: false, text: `${label}: ${e}` });
      return null;
    } finally {
      setBusy(null);
    }
  };
  return { busy, result, setResult, run };
}

export function CommandResult({ cmd }: { cmd: SetupCommandRunner }) {
  const busy = cmd.busy;
  if (busy)
    return (
      <span className="muted">
        <Trans>{busy}: waiting for the vehicle…</Trans>
      </span>
    );
  if (!cmd.result) return null;
  return <span className={cmd.result.ok ? "good-text" : "bad-text"}>{cmd.result.text}</span>;
}

/** The vehicle's messages (STATUSTEXT) since `since` (ms), oldest first: what the autopilot
 *  says while it calibrates ("Calibration successful", "PreArm: …"). */
export function VehicleMessages(props: { since: number | null; sysid: number | undefined; title?: string; max?: number }) {
  const all = useStore(messagesStore);
  const { since, sysid } = props;
  const list = useMemo(
    () =>
      since === null
        ? []
        : all
            .filter((m) => m.source === "vehicle" && m.sysid === sysid && m.time >= since)
            .slice(0, props.max ?? 8)
            .reverse(),
    [all, since, sysid, props.max],
  );
  if (since === null) return null;
  return (
    <div className="setup-messages" aria-label={t`Vehicle messages`}>
      <div className="setup-messages-title">{props.title ?? t`Messages from the vehicle`}</div>
      {list.length === 0 && (
        <div className="muted">
          <Trans>None yet.</Trans>
        </div>
      )}
      {list.map((m) => (
        <div key={m.id} className={m.severity <= 3 ? "bad-text" : m.severity === 4 ? "warn-text" : undefined}>
          {m.text}
        </div>
      ))}
    </div>
  );
}

/** These pages are for ArduPilot: what to use on PX4 instead. */
export function Px4Note({ what }: { what: string }) {
  return (
    <div className="param-page">
      <div className="panel-empty">
        <Trans>{what} is for ArduPilot vehicles. On PX4 use QGroundControl's Sensors / Radio / Power pages, or VEHICLE › Full Parameter Tree.</Trans>
      </div>
    </div>
  );
}

/** A labeled group of fields on a setup page. */
export function SetupSection(props: { title: ReactNode; children: ReactNode; aside?: ReactNode; className?: string }) {
  return (
    <section className={`setup-section ${props.className ?? ""}`}>
      <div className="setup-section-head">
        <h3>{props.title}</h3>
        {props.aside}
      </div>
      {props.children}
    </section>
  );
}

/** Why a calibration button is disabled now, or null when it can run. */
export function calBlocked(st: SetupState): string | null {
  if (!st.vehicle) return t`Connect a vehicle first`;
  if (!st.live) return t`The vehicle isn't connected (no heartbeat)`;
  if (st.vehicle.armed) return t`Disarm first: the autopilot calibrates only while disarmed`;
  return null;
}
