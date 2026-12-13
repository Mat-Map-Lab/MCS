// Building blocks of the VEHICLE setup pages (Accelerometer, Compass, Radio Calibration, Battery
// Monitor): the vehicle and its parameters, a parameter written straight away, the toolbar, the
// reboot banner, running a calibration command and the vehicle's messages meanwhile.
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useStore, useThrottledStore } from "../core/store";
import { autopilotOf, messagesStore, vehicleStore } from "../core/telemetry";
import type { Param, ParamMeta, SetupCommand, VehicleState } from "../core/types";
import { ValueInput, fmt } from "./FullParamTree";
import { fromAutopilot, isIntegerParam, listMeta, loadMeta, metaStore, paramStore, refreshParams, type ParamState } from "./paramStore";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { clearReboot, rebootStore, writeSetupParam } from "./setupParams";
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
  /** Parameter name → the value being written (shown meanwhile). */
  writing: Map<string, number>;
  /** Write now; a change while one is in flight is queued (only the newest counts). Resolves
   *  true when written, false when the user said no or it failed (the error is a toast). */
  write: (name: string, value: number) => Promise<boolean>;
  /** The value shown for a parameter: the one being written, else the vehicle's. */
  value: (p: Param | undefined) => number | undefined;
}

/** Parameter writes for a page (one at a time per parameter: two at once could each see the
 *  other's echo). `title`: the "are you sure?" window's title. */
export function useParamWriter(title: string): ParamWriter {
  const [writing, setWriting] = useState<Map<string, number>>(new Map());
  /** Parameters being written → the value to write next (null = none waiting). */
  const queue = useRef(new Map<string, number | null>());
  const confirm = (text: string) => ask(text, { title, kind: "warning" });
  const write = async (name: string, value: number): Promise<boolean> => {
    setWriting((w) => new Map(w).set(name, value));
    if (queue.current.has(name)) {
      queue.current.set(name, value);
      return true;
    }
    queue.current.set(name, null);
    let v = value;
    let ok = true;
    try {
      for (;;) {
        ok = await writeSetupParam(name, v, confirm);
        const next = queue.current.get(name);
        if (next === null || next === undefined) break;
        queue.current.set(name, null);
        v = next;
      }
    } catch (e) {
      ok = false;
      toast(`${name}: ${e}`);
    } finally {
      queue.current.delete(name);
      const done = () =>
        setWriting((w) => {
          if (!w.has(name) || (ok && w.get(name) !== v)) return w; // a newer write took over
          const next = new Map(w);
          next.delete(name);
          return next;
        });
      // Keep showing the written value until the (throttled) parameter list has it too.
      if (!ok) done();
      else window.setTimeout(done, PARAMS_REDRAW_MS + 50);
    }
    return ok;
  };
  return { writing, write, value: (p) => (p ? writing.get(p.name) ?? p.value : undefined) };
}

/** Refresh Params, what the page can do with the parameters it has, and the page's own tools. */
/** `readOnly`: the page only shows parameters (it never writes). */
export function SetupToolbar(props: { st: SetupState; children?: ReactNode; what: string; readOnly?: boolean }) {
  const { s, vehicle } = props.st;
  const [reading, setReading] = useState(false);
  const onRefresh = async () => {
    if (vehicle?.armed && !(await ask("The vehicle is ARMED. Read all parameters anyway?", { title: "Refresh Params", kind: "warning" }))) return;
    setReading(true);
    try {
      await refreshParams(autopilotOf(vehicle?.sysid)); // the autopilot, whatever is picked in the vehicle list
    } catch (e) {
      toast(`Refresh Params failed: ${e}`);
    } finally {
      setReading(false);
    }
  };
  let note: ReactNode;
  if (s.loading) note = <span className="muted">Reading parameters… {s.loading.total ? `${s.loading.done} / ${s.loading.total}` : ""}</span>;
  else if (!s.params.length) note = <span className="muted">{vehicle?.connected ? "No parameters read yet: Refresh Params." : `Connect a vehicle to see its ${props.what}.`}</span>;
  else if (props.readOnly) note = <span className="muted">Read-only, from the parameters ({s.source}).</span>;
  else if (!props.st.editable) note = <span className="warn-text">These parameters weren't read from the connected vehicle on this connection ({s.source}): shown only, not written. Refresh Params reads them.</span>;
  else note = <span className="muted">Changes are written to the vehicle straight away.</span>;
  return (
    <div className="param-toolbar">
      <button className="danger" onClick={onRefresh} disabled={!vehicle?.connected || reading || !!s.loading} title="Read all parameters from the vehicle">
        ⟳ Refresh Params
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
}) {
  const { st, w, name } = props;
  const p = st.s.byName.get(name);
  const meta = st.meta?.[name];
  const value = w.value(p);
  const off = !p || !st.editable || props.disabled || meta?.readOnly;
  const unit = props.unit ?? meta?.units ?? "";
  const title = [meta?.displayName, meta?.description].filter(Boolean).join(": ") || name;
  let box: ReactNode;
  if (!p || value === undefined) box = <span className="muted" title={`${name} isn't in this vehicle's parameter list`}>–</span>;
  else if (props.bits && meta?.bitmask.length) {
    box = (
      <span className={`setup-bits ${w.writing.has(name) ? "pending" : ""}`} role="group" aria-label={name}>
        {meta.bitmask.map(([bit, label]) => (
          <label key={bit} className="setup-bit">
            <input type="checkbox" checked={(value & (1 << bit)) !== 0} disabled={!!off} onChange={(e) => w.write(name, e.target.checked ? value | (1 << bit) : value & ~(1 << bit))} />
            {label}
          </label>
        ))}
      </span>
    );
  } else if (meta?.values.length && !props.number) {
    // A float32 parameter reads back as 0.800000011920929, not the documented 0.8.
    const known = meta.values.find(([v]) => Math.abs(v - value) <= 1e-6 * Math.max(1, Math.abs(v)));
    box = (
      <select className={`setup-select ${w.writing.has(name) ? "pending" : ""}`} aria-label={name} title={known?.[1]} value={String(known ? known[0] : value)} disabled={off} onChange={(e) => w.write(name, Number(e.target.value))}>
        {!known && <option value={String(value)}>{fmt(value)} (not a listed option)</option>}
        {meta.values.map(([v, label]) => (
          <option key={v} value={String(v)}>
            {label}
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
        onCommit={(v) => v !== p.value && w.write(name, v)}
      />
    );
  }
  // Check boxes have their own labels (a label can't hold labels).
  const Outer = props.bits && meta?.bitmask.length ? "div" : "label";
  return (
    <Outer className={`setup-field ${props.className ?? ""}`} title={title}>
      {props.label !== undefined && <span className="setup-field-label">{props.label}</span>}
      {box}
      {unit && p && <span className="muted setup-unit">{unit}</span>}
    </Outer>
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
  return (
    <div className="setup-banner warn">
      <span>
        <b>Reboot needed:</b> {r.reasons.join(", ")} take{r.reasons.length === 1 ? "s" : ""} effect after the autopilot restarts.
      </span>
      <RebootButton st={st} cmd={cmd} />
      <CommandResult cmd={cmd} />
    </div>
  );
}

export function RebootButton({ st, cmd }: { st: SetupState; cmd: SetupCommandRunner }) {
  return (
    <ConfirmButton
      label="⟳ Reboot autopilot"
      confirmLabel="Reboot now?"
      confirmId="reboot"
      className="danger"
      disabled={!st.live || st.vehicle?.armed || cmd.busy !== null}
      title={st.vehicle?.armed ? "Disarm first: the autopilot refuses to reboot while armed" : "Restart the autopilot (the link drops for a few seconds)"}
      onConfirm={async () => {
        if (await cmd.run({ kind: "reboot" }, "Reboot")) clearReboot();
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
  /** Send and wait for the vehicle's answer; true when accepted. */
  run: (command: SetupCommand, label: string) => Promise<boolean>;
}

export function useSetupCommand(st: SetupState): SetupCommandRunner {
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  const sysid = st.vehicle?.sysid;
  const run = async (command: SetupCommand, label: string) => {
    if (sysid === undefined) return false;
    setBusy(label);
    setResult(null);
    try {
      const r = await api.setupCommand(sysid, command);
      setResult({ ok: true, text: `${label}: ${r}` });
      return true;
    } catch (e) {
      setResult({ ok: false, text: `${label}: ${e}` });
      return false;
    } finally {
      setBusy(null);
    }
  };
  return { busy, result, setResult, run };
}

export function CommandResult({ cmd }: { cmd: SetupCommandRunner }) {
  if (cmd.busy) return <span className="muted">{cmd.busy}: waiting for the vehicle…</span>;
  if (!cmd.result) return null;
  return <span className={cmd.result.ok ? "good-text" : "bad-text"}>{cmd.result.text}</span>;
}

/** The vehicle's messages (STATUSTEXT) since `since` (ms), oldest first: what the autopilot
 *  says while it calibrates ("Calibration successful", "PreArm: …"). */
export function VehicleMessages(props: { since: number | null; sysid: number | undefined; title?: string; max?: number }) {
  const all = useStore(messagesStore);
  const { since, sysid } = props;
  const list = useMemo(
    () => (since === null ? [] : all.filter((m) => m.source === "vehicle" && m.sysid === sysid && m.time >= since).slice(0, props.max ?? 8).reverse()),
    [all, since, sysid, props.max],
  );
  if (since === null) return null;
  return (
    <div className="setup-messages" aria-label="Vehicle messages">
      <div className="setup-messages-title">{props.title ?? "Messages from the vehicle"}</div>
      {list.length === 0 && <div className="muted">None yet.</div>}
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
      <div className="panel-empty">{what} is for ArduPilot vehicles. On PX4 use QGroundControl's Sensors / Radio / Power pages, or VEHICLE › Full Parameter Tree.</div>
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
  if (!st.vehicle) return "Connect a vehicle first";
  if (!st.live) return "The vehicle isn't connected (no heartbeat)";
  if (st.vehicle.armed) return "Disarm first: the autopilot calibrates only while disarmed";
  return null;
}
