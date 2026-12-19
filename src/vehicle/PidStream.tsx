// Which PID loops the vehicle streams (GCS_PID_MASK): one check box per loop and Restore. The one
// editor for it, on VEHICLE > Tuning (its live graph) and DATA > Data Graph. MCS never changes the
// mask on its own: only a tick does, and Restore puts back the value it had before the first tick
// (the mask is kept on the autopilot and costs a little telemetry while set).
import { createStore, useStore } from "../core/store";
import { PID_MASK, type PidLoop, pidLoops } from "./pidLoops";
import { useParamWriter, useSetupState } from "./setupKit";

/** Vehicle sysid → GCS_PID_MASK before MCS's first change to it (shared by both pages). */
const before = createStore<ReadonlyMap<number, number>>(new Map());

function setBefore(sysid: number, value: number | null) {
  const m = new Map(before.get());
  if (value === null) m.delete(sysid);
  else m.set(sysid, value);
  before.set(m);
}

/** One check box per loop the shown vehicle can stream. */
export function PidStream() {
  const st = useSetupState(250);
  const w = useParamWriter("PID streaming");
  const was = useStore(before);
  const loops = pidLoops(st.firmware, (n) => st.s.byName.get(n)?.value, st.meta?.[PID_MASK]);
  const p = st.s.byName.get(PID_MASK);
  const value = w.value(p);
  const sysid = st.vehicle?.sysid;
  if (!p || value === undefined || !loops.length || sysid === undefined) return null;
  const old = was.get(sysid);
  const off = !st.editable;
  const toggle = (l: PidLoop, on: boolean) => {
    if (old === undefined) setBefore(sysid, p.value);
    void w.toggleBit(PID_MASK, l.bit, on);
  };
  return (
    <span
      className={`pid-stream ${w.writing.has(PID_MASK) ? "pending" : ""}`}
      role="group"
      aria-label="PID loops streamed"
      title={off ? "Shown only: these parameters weren't read from the connected vehicle" : "GCS_PID_MASK: the loops the vehicle sends PID_TUNING for"}
    >
      <span className="muted">Stream</span>
      {loops.map((l) => (
        <label key={l.id} className="pid-stream-loop" title={l.when}>
          <input type="checkbox" checked={(value & (1 << l.bit)) !== 0} disabled={off} onChange={(e) => toggle(l, e.target.checked)} />
          {l.label}
        </label>
      ))}
      {old !== undefined && old !== value && (
        <button
          disabled={off}
          title={`Put GCS_PID_MASK back to ${old}, the value it had before you changed it here`}
          onClick={async () => {
            if (await w.write(PID_MASK, old)) setBefore(sysid, null);
          }}
        >
          Restore ({old})
        </button>
      )}
    </span>
  );
}
