// VEHICLE > Tuning as panels for any screen (panels/registry.ts):
// - PID Tuning: one of the page's sections at a time (each is many fields), picked from the
//   sections the vehicle has. Each copy picks its own (`pidTuning.section`), so a screen can hold
//   two sections side by side. More PID terms / Roll and pitch together are the page's settings.
// - PID Graph: the page's live graph, mirrored (same loop, window and rate settings), with the
//   shared GCS_PID_MASK editor.
import { usePanelSetting } from "../panels/instances";
import { Px4Note, RebootBanner, useSetupState } from "./setupKit";
import { PidLiveGraph } from "./PidLiveGraph";
import { TuningSection, TuningToggles, usePidGraph, useTuning } from "./Tuning";
import "./tuning.css";

export function PidTuningPanel() {
  const t = useTuning("PID Tuning");
  const { st, sections } = t;
  const [saved, setSection] = usePanelSetting<string>("pidTuning.section", "");
  const { loop } = usePidGraph(st);
  if (st.firmware === "Px4") return <Px4Note what="Tuning" />;
  const s = sections.find((x) => x.id === saved) ?? sections[0];
  const graphed = new Set([loop?.section, loop?.vtolSection].filter(Boolean));

  return (
    <div className="param-page setup-page tune-panel">
      <div className="panel-toolbar">
        <select aria-label="Tuning section" value={s?.id ?? ""} disabled={!sections.length} onChange={(e) => setSection(e.target.value)}>
          {!sections.length && <option value="">No tuning sections</option>}
          {sections.map((x) => (
            <option key={x.id} value={x.id}>
              {x.title}
              {graphed.has(x.id) ? " ●" : ""}
            </option>
          ))}
        </select>
        <TuningToggles t={t} />
      </div>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {!st.s.params.length ? (
          <div className="panel-empty">Read the parameters (VEHICLE &gt; Tuning) to see the tuning.</div>
        ) : !s ? (
          <div className="panel-empty">No tuning parameters in this vehicle's list.</div>
        ) : (
          <div className="tune-section">
            <TuningSection s={s} st={st} w={t.w} more={t.more} together={t.together} open graphed={graphed.has(s.id)} />
          </div>
        )}
      </div>
    </div>
  );
}

export function PidGraphPanel() {
  const st = useSetupState(250);
  const { loops, loop, setLoopId, maskOn } = usePidGraph(st);
  if (st.firmware === "Px4") return <Px4Note what="Tuning" />;
  if (!loops.length)
    return (
      <div className="panel-empty">
        {st.s.params.length ? "This vehicle lists no PID loops to stream (GCS_PID_MASK)." : "Read the parameters (VEHICLE > Tuning) to graph a PID loop."}
      </div>
    );
  return (
    <div className="tune-panel tune-graph-panel">
      <PidLiveGraph loops={loops} loop={loop} onLoop={(l) => setLoopId(l.id)} maskOn={maskOn} />
    </div>
  );
}
