// Which PID loops the vehicle streams (GCS_PID_MASK): one check box per loop and Restore. The one
// editor for it, on VEHICLE > Tuning (its live graph) and DATA > Data Graph. MCS never changes the
// mask on its own: only a tick does, and Restore puts back the value it had before the first tick
// (the mask is kept on the autopilot and costs a little telemetry while set).
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { createStore, useStore } from "../core/store";
import { PID_MASK, type PidLoop, pidLoops } from "./pidLoops";
import { useParamWriter, useSetupState } from "./setupKit";

/** "<link>/<sysid>" → GCS_PID_MASK before MCS's first change to it (shared by every editor). Keyed
 *  by the link too: on a new connection the same sysid (1, by default) may be another vehicle, and
 *  its Restore must never write the first one's mask. */
const before = createStore<ReadonlyMap<string, number>>(new Map());
/** Counts ticks: a Restore keeps the old value when a tick came while it was being written. */
let ticks = 0;

function setBefore(key: string, value: number | null) {
  const m = new Map(before.get());
  if (value === null) m.delete(key);
  else m.set(key, value);
  before.set(m);
}

/** One check box per loop the shown vehicle can stream. */
export function PidStream() {
  const st = useSetupState(250);
  const w = useParamWriter(t`PID streaming`);
  const was = useStore(before);
  const loops = pidLoops(st.firmware, (n) => st.s.byName.get(n)?.value, st.meta?.[PID_MASK]);
  const p = st.s.byName.get(PID_MASK);
  const value = w.value(p);
  const sysid = st.vehicle?.sysid;
  if (!p || value === undefined || !loops.length || sysid === undefined) return null;
  const key = `${st.s.link}/${sysid}`;
  const old = was.get(key);
  const off = !st.editable;
  const toggle = (l: PidLoop, on: boolean) => {
    if (old === undefined) setBefore(key, p.value);
    ticks++;
    void w.toggleBit(PID_MASK, l.bit, on);
  };
  return (
    <span
      className={`pid-stream ${w.writing.has(PID_MASK) ? "pending" : ""}`}
      role="group"
      aria-label={t`PID loops streamed`}
      title={off ? t`Shown only: these parameters weren't read from the connected vehicle` : t`GCS_PID_MASK: the loops the vehicle sends PID_TUNING for`}
    >
      <span className="muted">
        <Trans context="PID loops the vehicle streams (check boxes follow)">Stream</Trans>
      </span>
      {loops.map((l) => (
        <label key={l.id} className="pid-stream-loop" title={l.when}>
          <input type="checkbox" checked={(value & (1 << l.bit)) !== 0} disabled={off} onChange={(e) => toggle(l, e.target.checked)} />
          {l.label}
        </label>
      ))}
      {old !== undefined && old !== value && (
        <button
          disabled={off}
          title={t`Put GCS_PID_MASK back to ${old}, the value it had before you changed it here`}
          onClick={async () => {
            const at = ticks;
            if ((await w.write(PID_MASK, old)) && ticks === at) setBefore(key, null);
          }}
        >
          <Trans>Restore ({old})</Trans>
        </button>
      )}
    </span>
  );
}
