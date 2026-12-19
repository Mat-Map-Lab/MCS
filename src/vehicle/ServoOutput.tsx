// VEHICLE > Servo Output, after Mission Planner's page of the same name (ArduPilot): for each
// output, its live position, Reverse, Function, Min, Trim and Max. A change is written to the
// vehicle straight away (asking first while armed or outside the documented range).
import { useEffect, useMemo, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { autopilotOf, vehicleStore } from "../core/telemetry";
import type { Param, ParamMeta } from "../core/types";
import { ValueInput, fmt, stepValue } from "./FullParamTree";
import { toast } from "../shell/toast";
import { fromAutopilot, listMeta, loadMeta, metaStore, paramStore, refreshParams } from "./paramStore";
import {
  BAR_MAX,
  BAR_MIN,
  DEFAULT_STEPS,
  EQUIDISTANT_KEY,
  MAX_STEP,
  STEP_INDEX_KEY,
  STEPS_KEY,
  type ServoRow,
  barFraction,
  clampPwm,
  equidistant,
  parseStep,
  servoRows,
  validSteps,
  writeServoParam,
} from "./servoParams";
import "./servo.css";

/** How often the page redraws from the parameter list. */
const PARAMS_REDRAW_MS = 100;

const confirmWrite = (text: string) => ask(text, { title: "Servo Output", kind: "warning" });

export function ServoOutput() {
  const s = useThrottledStore(paramStore, PARAMS_REDRAW_MS);
  const meta = listMeta(useStore(metaStore), s);
  const vehicle = useThrottledStore(vehicleStore, 100);
  /** Writes in progress: parameter name → the value being written (shown meanwhile). */
  const [writing, setWriting] = useState<Map<string, number>>(new Map());
  const [reading, setReading] = useState(false);
  const [savedSteps, setSteps] = useSetting<number[]>(STEPS_KEY, DEFAULT_STEPS);
  const [savedIdx, setStepIdx] = useSetting<number>(STEP_INDEX_KEY, 0);
  const steps = validSteps(savedSteps);
  const stepIdx = Number.isInteger(savedIdx) && savedIdx >= 0 && savedIdx < steps.length ? savedIdx : 0;
  const mult = steps[stepIdx];
  const [equi, setEqui] = useSetting<boolean>(EQUIDISTANT_KEY, false);

  const rows = useMemo(() => servoRows(s.byName), [s.byName]);
  const firmware = (vehicle?.connected ? vehicle.firmware : null) ?? s.firmware;
  const connected = fromAutopilot(s, vehicle);
  const vehicleId = vehicle?.connected ? vehicle.sysid : undefined; // parameter dictionary for its version

  useEffect(() => {
    if (firmware) loadMeta(firmware, vehicleId);
  }, [firmware, vehicleId]);

  /** Parameters being written → the value to write next (null = none waiting). One write per
   *  parameter at a time: two at once could each see the other's echo. */
  const queue = useRef(new Map<string, number | null>());
  const write = async (name: string, value: number, confirm = confirmWrite) => {
    setWriting((w) => new Map(w).set(name, value));
    if (queue.current.has(name)) {
      queue.current.set(name, value); // only the newest waiting value matters
      return;
    }
    queue.current.set(name, null);
    let v = value;
    let failed = false;
    try {
      for (;;) {
        await writeServoParam(name, v, confirm);
        const next = queue.current.get(name);
        if (next === null || next === undefined) break;
        queue.current.set(name, null);
        v = next;
      }
    } catch (e) {
      failed = true;
      toast(`${name}: ${e}`);
    } finally {
      queue.current.delete(name);
      const done = () =>
        setWriting((w) => {
          if (!w.has(name) || (!failed && w.get(name) !== v)) return w; // a newer write took over
          const next = new Map(w);
          next.delete(name);
          return next;
        });
      // Keep showing the written value until the (throttled) parameter list has it too.
      if (failed) done();
      else window.setTimeout(done, PARAMS_REDRAW_MS + 50);
    }
  };

  /** Several parameters of one output at once (the trim slider with Equidistant): asks once
   *  while armed, not once per parameter. The values are already within their documented ranges. */
  const writeMany = async (changes: [string, number][]) => {
    const todo = changes.filter(([n, v]) => (writing.get(n) ?? paramStore.get().byName.get(n)?.value) !== v);
    if (todo.length <= 1) {
      todo.forEach(([n, v]) => void write(n, v));
      return;
    }
    let confirm = confirmWrite;
    if (vehicleStore.get()?.armed) {
      if (!(await confirmWrite(`Set ${todo.map(([n, v]) => `${n} to ${v}`).join(", ")}?\n\nThe vehicle is ARMED.`))) return;
      confirm = async () => true;
    }
    for (const [n, v] of todo) void write(n, v, confirm);
  };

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

  if (firmware === "Px4") {
    return (
      <div className="param-page">
        <div className="panel-empty">
          Servo Output is for ArduPilot vehicles. PX4 assigns its outputs with its own actuator parameters (PWM_MAIN_…, PWM_AUX_…): see VEHICLE › Full Parameter
          Tree.
        </div>
      </div>
    );
  }

  let note: React.ReactNode = null;
  if (s.loading) note = <span className="muted">Reading parameters… {s.loading.total ? `${s.loading.done} / ${s.loading.total}` : ""}</span>;
  else if (!s.params.length)
    note = <span className="muted">{vehicle?.connected ? "No parameters read yet: Refresh Params." : "Connect a vehicle to see its servo outputs."}</span>;
  else if (!connected)
    note = (
      <span className="warn-text">
        These parameters weren't read from the connected vehicle on this connection ({s.source}): shown only, not written. Refresh Params reads them.
      </span>
    );
  else note = <span className="muted">Changes are written to the vehicle straight away.</span>;

  return (
    <div className="param-page servo-page">
      <div className="param-toolbar">
        <button className="danger" onClick={onRefresh} disabled={!vehicle?.connected || reading || !!s.loading} title="Read all parameters from the vehicle">
          ⟳ Refresh Params
        </button>
        <span className="sep" />
        <StepSelector steps={steps} index={stepIdx} onPick={setStepIdx} onSave={setSteps} />
        <span className="sep" />
        <button
          className={`servo-equi ${equi ? "active" : ""}`}
          aria-pressed={equi}
          title={
            equi
              ? "On: dragging a trim slider also sets Min and Max the same distance either side of the trim (half the present Min … Max span)"
              : "Off: a trim slider moves only the trim. Turn on to keep Min and Max the same distance either side of it"
          }
          onClick={() => setEqui(!equi)}
        >
          Equidistant
        </button>
        <span className="sep" />
        {note}
      </div>
      {s.params.length > 0 && rows.length === 0 && <div className="panel-empty">This parameter list has no servo outputs (SERVO1_FUNCTION …).</div>}
      {rows.length > 0 && (
        <div className="servo-scroll">
          <table className="servo-table">
            <thead>
              <tr>
                <th>#</th>
                <th>Position</th>
                <th title={`Drag to set the trim (${BAR_MIN} … ${BAR_MAX} µs, the Position bar's scale); written when let go`}>Drag trim</th>
                <th>Reverse</th>
                <th>Function</th>
                <th title="Lowest PWM the output sends (µs)">Min</th>
                <th title="PWM at the center / neutral position (µs)">Trim</th>
                <th title="Highest PWM the output sends (µs)">Max</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <ServoRowView
                  key={r.n}
                  row={r}
                  pwm={vehicle?.connected ? (vehicle.servoOutputs[r.n - 1] ?? 0) : 0}
                  meta={meta?.params}
                  writing={writing}
                  editable={connected}
                  mult={mult}
                  equidistant={equi}
                  onWrite={write}
                  onWriteMany={writeMany}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

/**
 * "Arrow step": the multiplier for ▲ ▼ clicks, the wheel and the Up / Down keys, as one merged
 * box of choices (like PLAN's Mission / Fence / Rally switch). ✎ turns the four choices into
 * boxes to type other amounts into (same size, so nothing moves); ✓ saves them.
 */
function StepSelector(props: { steps: number[]; index: number; onPick: (i: number) => void; onSave: (steps: number[]) => void }) {
  const { steps, index } = props;
  /** The amounts being typed; null = not editing. */
  const [draft, setDraft] = useState<string[] | null>(null);
  const parsed = draft?.map(parseStep);
  const valid = !!parsed && parsed.every((n) => n !== null);
  const done = () => {
    if (!parsed || !valid) return;
    props.onSave(parsed as number[]);
    setDraft(null);
  };
  return (
    <>
      <span className="muted">Arrow step</span>
      <div className={`mode-switch servo-step ${draft ? "editing" : ""}`} role={draft ? "group" : "radiogroup"} aria-label="Arrow step">
        {draft
          ? draft.map((t, i) => (
              <input
                key={i}
                className={parseStep(t) === null ? "bad" : ""}
                aria-label={`Arrow step ${i + 1}`}
                title={`A whole number, 1 … ${MAX_STEP}`}
                value={t}
                autoFocus={i === 0}
                onFocus={(e) => e.target.select()}
                onChange={(e) => setDraft(draft.map((x, j) => (j === i ? e.target.value : x)))}
                onKeyDown={(e) => {
                  if (e.key === "Enter") done();
                  if (e.key === "Escape") setDraft(null);
                }}
              />
            ))
          : steps.map((m, i) => (
              <button
                key={i}
                role="radio"
                aria-checked={i === index}
                className={i === index ? "active" : ""}
                title={`Each ▲ ▼ click, wheel notch or Up / Down key changes the value by ${m} µs`}
                onClick={() => props.onPick(i)}
              >
                {m}×
              </button>
            ))}
      </div>
      <button
        className="servo-step-edit"
        aria-label={draft ? "Save arrow steps" : "Edit arrow steps"}
        title={draft ? (valid ? "Save these amounts (Enter)" : `Each amount must be a whole number, 1 … ${MAX_STEP}`) : "Edit the four amounts"}
        disabled={!!draft && !valid}
        onClick={draft ? done : () => setDraft(steps.map(String))}
      >
        {draft ? "✓" : "✎"}
      </button>
      {draft && (
        <>
          <button onClick={() => setDraft(DEFAULT_STEPS.map(String))} title={`Back to ${DEFAULT_STEPS.join(" / ")}`}>
            Defaults
          </button>
          <button onClick={() => setDraft(null)} title="Keep the amounts as they were (Esc)">
            Cancel
          </button>
        </>
      )}
    </>
  );
}

function ServoRowView(props: {
  row: ServoRow;
  pwm: number;
  meta: Record<string, ParamMeta> | undefined;
  writing: Map<string, number>;
  editable: boolean;
  mult: number;
  equidistant: boolean;
  onWrite: (name: string, value: number) => void;
  onWriteMany: (changes: [string, number][]) => Promise<void>;
}) {
  const { row, pwm, meta, writing, editable, mult, onWrite } = props;
  /** The value written (or being written). */
  const stored = (p: Param | undefined) => (p ? (writing.get(p.name) ?? p.value) : undefined);
  // Not locked while writing: a change meanwhile is queued (see `write`).
  const off = (p: Param | undefined) => !p || !editable;
  const { REVERSED: rev, FUNCTION: func, MIN: min, TRIM: trim, MAX: max } = row.params;

  /** The trim slider being dragged (not written yet); null = not dragging. */
  const [drag, setDrag] = useState<number | null>(null);
  const carry = props.equidistant && !off(min) && !off(max);
  /** What a drag to `t` writes: the trim, and with Equidistant Min and Max too. */
  const dragged = (t: number): [string, number][] => {
    if (!trim) return [];
    const tv = clampPwm(t, meta?.[trim.name]?.range);
    if (!carry || !min || !max) return [[trim.name, tv]];
    const e = equidistant(tv, stored(min)!, stored(max)!, meta?.[min.name]?.range, meta?.[max.name]?.range);
    // The widening side first, so the vehicle's trim stays between its Min and Max meanwhile.
    return tv >= stored(trim)!
      ? [
          [max.name, e.max],
          [trim.name, tv],
          [min.name, e.min],
        ]
      : [
          [min.name, e.min],
          [trim.name, tv],
          [max.name, e.max],
        ];
  };
  const preview = new Map(drag !== null ? dragged(drag) : []);
  /** The value shown: the drag's while dragging. */
  const value = (p: Param | undefined) => (p ? (preview.get(p.name) ?? stored(p)) : undefined);
  const [lo, mid, hi] = [value(min), value(trim), value(max)];
  const badTrim = lo !== undefined && hi !== undefined && mid !== undefined && (mid < lo || mid > hi);
  const badRange = lo !== undefined && hi !== undefined && lo >= hi;
  const funcValue = value(func) ?? 0;

  const num = (p: Param | undefined, bad: boolean, label: string) =>
    p ? (
      <SpinBox
        p={p}
        value={value(p)!}
        meta={meta?.[p.name]}
        readOnly={off(p)}
        bad={bad}
        label={`${label} of output ${row.n}`}
        mult={mult}
        title={bad ? (badRange ? "Min must be below Max" : "Trim must be between Min and Max") : undefined}
        onWrite={onWrite}
      />
    ) : (
      <span className="muted">–</span>
    );

  return (
    <tr className={funcValue === 0 ? "servo-disabled" : undefined}>
      <td className="servo-n">{row.n}</td>
      <td>
        <PositionBar pwm={pwm} min={lo} trim={mid} max={hi} />
      </td>
      <td>
        <TrimSlider
          n={row.n}
          value={stored(trim)}
          drag={drag}
          readOnly={off(trim)}
          carry={carry}
          onDrag={setDrag}
          onCommit={async (t) => {
            try {
              await props.onWriteMany(dragged(t));
            } finally {
              setDrag(null);
            }
          }}
        />
      </td>
      <td className="servo-rev">
        {rev ? (
          <input
            type="checkbox"
            aria-label={`Reverse output ${row.n}`}
            checked={(value(rev) ?? 0) !== 0}
            disabled={off(rev)}
            onChange={(e) => onWrite(rev.name, e.target.checked ? 1 : 0)}
          />
        ) : (
          <span className="muted">–</span>
        )}
      </td>
      <td>
        <FunctionCell p={func} value={funcValue} meta={func ? meta?.[func.name] : undefined} disabled={off(func)} onWrite={onWrite} n={row.n} />
      </td>
      <td>{num(min, badRange, "Min")}</td>
      <td>{num(trim, badTrim, "Trim")}</td>
      <td>{num(max, badRange, "Max")}</td>
    </tr>
  );
}

/** After the last arrow click, how long to wait before writing (one write for many clicks). */
export const SPIN_WRITE_DELAY_MS = 500;
/** Holding an arrow: first repeat after this, then one step every SPIN_REPEAT_MS. */
const SPIN_HOLD_MS = 400;
const SPIN_REPEAT_MS = 60;

/**
 * A number box with ▲ ▼ arrows, like Mission Planner's: a click steps by the parameter's
 * documented increment (else 1) times the chosen multiplier, within its range; holding repeats,
 * and the Up / Down keys step the typed value. Arrow steps are written once,
 * SPIN_WRITE_DELAY_MS after the last one.
 */
function SpinBox(props: {
  p: Param;
  value: number;
  meta: ParamMeta | undefined;
  readOnly: boolean;
  bad: boolean;
  label: string;
  /** Arrow-click multiplier (1, 5, 10, 100). */
  mult: number;
  title?: string;
  onWrite: (name: string, value: number) => void;
}) {
  const { p, value, meta, readOnly, onWrite } = props;
  const step = (meta?.increment && meta.increment > 0 ? meta.increment : 1) * props.mult;
  const range = meta?.range ?? null;
  /** Stepped by the arrows, not written yet. */
  const [draft, setDraft] = useState<number | null>(null);
  const draftRef = useRef<number | null>(null);
  const writeTimer = useRef<number | undefined>(undefined);
  const holdTimer = useRef<number | undefined>(undefined);
  const latest = useRef({ value, p, onWrite });
  latest.current = { value, p, onWrite };

  const flush = () => {
    window.clearTimeout(writeTimer.current);
    const v = draftRef.current;
    draftRef.current = null;
    setDraft(null);
    const { p: param, onWrite: write } = latest.current;
    if (v !== null && v !== param.value) write(param.name, v);
  };
  const bump = (dir: 1 | -1) => {
    const next = stepValue(draftRef.current ?? latest.current.value, dir, step, range);
    draftRef.current = next;
    setDraft(next);
    window.clearTimeout(writeTimer.current);
    writeTimer.current = window.setTimeout(flush, SPIN_WRITE_DELAY_MS);
  };
  const stopHold = () => {
    window.clearTimeout(holdTimer.current);
    window.clearInterval(holdTimer.current);
    holdTimer.current = undefined;
  };
  const startHold = (dir: 1 | -1) => {
    stopHold();
    bump(dir);
    holdTimer.current = window.setTimeout(() => {
      holdTimer.current = window.setInterval(() => bump(dir), SPIN_REPEAT_MS);
    }, SPIN_HOLD_MS);
  };
  // Leaving the page (or the vehicle going away) mid-wait still writes what was stepped to.
  useEffect(
    () => () => {
      stopHold();
      if (draftRef.current !== null) flush();
    },
    [],
  );

  const arrow = (dir: 1 | -1) => (
    <button
      type="button"
      className="servo-spin-btn"
      aria-label={`${props.label} ${dir > 0 ? "up" : "down"}`}
      title={`${dir > 0 ? "+" : "−"}${fmt(step)}`}
      tabIndex={-1}
      disabled={readOnly}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault(); // no focus moves: the box keeps (or gets) no caret
        // Being typed in (or wheel-stepped): finish that first, so the arrows step from it.
        const box = e.currentTarget.closest(".servo-spin")?.querySelector("input");
        if (box && document.activeElement === box) box.blur();
        startHold(dir);
      }}
      onPointerUp={stopHold}
      onPointerLeave={stopHold}
      onPointerCancel={stopHold}
    >
      {dir > 0 ? "▲" : "▼"}
    </button>
  );

  return (
    <span className="servo-spin">
      <ValueInput
        className={`param-value servo-num ${props.bad ? "bad" : ""} ${draft !== null ? "pending" : ""}`}
        value={draft ?? value}
        integer
        readOnly={readOnly}
        step={step}
        range={range}
        ariaLabel={props.label}
        autoCommitMs={SPIN_WRITE_DELAY_MS}
        onCommit={(v) => {
          latest.current.value = v; // an arrow click right after steps from this
          if (v !== p.value) onWrite(p.name, v);
        }}
        title={draft !== null ? "Writing shortly…" : props.title}
      />
      <span className="servo-spin-btns">
        {arrow(1)}
        {arrow(-1)}
      </span>
    </span>
  );
}

function FunctionCell(props: {
  p: Param | undefined;
  value: number;
  meta: ParamMeta | undefined;
  disabled: boolean;
  n: number;
  onWrite: (name: string, value: number) => void;
}) {
  const { p, value, meta, disabled, onWrite } = props;
  if (!p) return <span className="muted">–</span>;
  if (!meta?.values.length) {
    // No parameter docs (offline, no Mission Planner install): the number itself.
    return <ValueInput className="param-value servo-num" value={value} integer readOnly={disabled} onCommit={(v) => v !== p.value && onWrite(p.name, v)} />;
  }
  const known = meta.values.some(([v]) => v === value);
  return (
    <select
      className="servo-func"
      aria-label={`Function of output ${props.n}`}
      value={String(value)}
      disabled={disabled}
      onChange={(e) => onWrite(p.name, Number(e.target.value))}
      title={meta.values.find(([v]) => v === value)?.[1]}
    >
      {!known && <option value={String(value)}>{fmt(value)} (not a listed option)</option>}
      {/* The function number beside its name ("Throttle - 70"), as in ArduPilot's docs. */}
      {meta.values.map(([v, label]) => (
        <option key={v} value={String(v)}>
          {`${label} - ${v}`}
        </option>
      ))}
    </select>
  );
}

/**
 * Drag to set an output's trim, on the Position bar's scale (so the thumb sits under its trim
 * tick). Shown while dragging, written when let go; with the keyboard, SPIN_WRITE_DELAY_MS after
 * the last key.
 */
function TrimSlider(props: {
  n: number;
  /** The trim written (undefined: no SERVOn_TRIM). */
  value: number | undefined;
  drag: number | null;
  readOnly: boolean;
  /** Equidistant: Min and Max move with it. */
  carry: boolean;
  onDrag: (v: number | null) => void;
  onCommit: (v: number) => void;
}) {
  const { value, drag } = props;
  const dragRef = useRef<number | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const latest = useRef(props.onCommit);
  latest.current = props.onCommit;
  const commit = () => {
    window.clearTimeout(timer.current);
    const v = dragRef.current;
    dragRef.current = null;
    if (v !== null) latest.current(v);
  };
  // Leaving the page mid-drag still writes where it was let go.
  useEffect(() => () => commit(), []);
  if (value === undefined) return <span className="muted">–</span>;
  return (
    <input
      type="range"
      className="servo-trim-slider"
      aria-label={`Trim slider of output ${props.n}`}
      min={BAR_MIN}
      max={BAR_MAX}
      step={1}
      value={drag ?? value}
      disabled={props.readOnly}
      title={`${drag ?? value} µs${props.carry ? ": Min and Max move with it (Equidistant)" : ""}`}
      onChange={(e) => {
        const v = Number(e.target.value);
        dragRef.current = v;
        props.onDrag(v);
        window.clearTimeout(timer.current);
        timer.current = window.setTimeout(commit, SPIN_WRITE_DELAY_MS); // keys, or a drag held still
      }}
      onPointerUp={commit}
      onBlur={commit}
    />
  );
}

/** The output's PWM now (filled bar + number), with ticks at its Min, Trim and Max. */
function PositionBar(props: { pwm: number; min?: number; trim?: number; max?: number }) {
  const { pwm } = props;
  const tick = (v: number | undefined, cls: string) =>
    v !== undefined && v > 0 ? <span className={`servo-tick ${cls}`} style={{ left: `${barFraction(v) * 100}%` }} /> : null;
  return (
    <div className="servo-bar" title={pwm ? `${pwm} µs` : "No output reported"}>
      {pwm > 0 && <span className="servo-fill" style={{ width: `${barFraction(pwm) * 100}%` }} />}
      {tick(props.min, "min")}
      {tick(props.trim, "trim")}
      {tick(props.max, "max")}
      <span className="servo-pwm">{pwm > 0 ? pwm : "–"}</span>
    </div>
  );
}
