// VEHICLE > Tuning (ArduPilot): every PID loop and the navigation, speed / height (TECS), position
// and pilot-feel settings on one page, in the order ArduPilot's tuning guides take them, instead of
// scattered across the parameter tree. Built from the parameters the vehicle has (tuningLayout.ts): Plane
// (and QuadPlane VTOL), Copter / Heli, Rover / Boat and Sub each name them their own way, and
// releases rename some. PID loops are grids (one row per axis, one column per term); every value is
// the setup pages' shared ParamField, written straight away (asks while armed or out of range).
import { useMemo, useState } from "react";
import { openExternal } from "../core/externalLinks";
import { useSetting } from "../core/settings";
import { MORE_TERMS, type Section, type ShownGrid, rollPitchPairs, tuningSections } from "./tuningLayout";
import { ParamField, type ParamWriter, Px4Note, RebootBanner, type SetupState, SetupSection, SetupToolbar, useParamWriter, useSetupState } from "./setupKit";
import "./tuning.css";

export const MORE_TERMS_KEY = "tuning.moreTerms";
export const ROLL_PITCH_KEY = "tuning.rollPitchTogether";

export function Tuning() {
  const st = useSetupState(250);
  const base = useParamWriter("Tuning");
  const [more, setMore] = useSetting<boolean>(MORE_TERMS_KEY, false);
  const [together, setTogether] = useSetting<boolean>(ROLL_PITCH_KEY, false);
  const [flash, setFlash] = useState<string | null>(null);
  const names = st.s.params;
  const sections = useMemo(() => tuningSections(names.map((p) => p.name)), [names]);
  const pairs = useMemo(() => rollPitchPairs(sections), [sections]);
  if (st.firmware === "Px4") return <Px4Note what="Tuning" />;

  // Roll and pitch together: a roll gain written also writes its pitch twin (and back).
  const w: ParamWriter = together
    ? {
        ...base,
        write: (name, value) => {
          const twin = pairs.get(name);
          if (twin && st.s.byName.has(twin) && base.value(st.s.byName.get(twin)) !== value) void base.write(twin, value);
          return base.write(name, value);
        },
      }
    : base;
  const jump = (id: string) => {
    document.getElementById(`tune-${id}`)?.scrollIntoView?.({ behavior: "smooth", block: "start" });
    setFlash(id);
    window.setTimeout(() => setFlash((f) => (f === id ? null : f)), 1200);
  };
  const hasRollPitch = sections.some((s) => s.grids.some((g) => g.rollPitch));
  const hasMore = sections.some((s) => s.grids.some((g) => g.columns.some((c) => MORE_TERMS.has(c.label))));

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what="tuning">
        {hasMore && (
          <label className="tune-toggle" title="Also show D_FF, PDMX, the notch filter indexes and ILMI in the PID grids">
            <input type="checkbox" checked={more} onChange={(e) => setMore(e.target.checked)} />
            More PID terms
          </label>
        )}
        {hasRollPitch && (
          <label
            className="tune-toggle"
            title="On a symmetrical multirotor, a roll gain written also writes the same pitch gain (and back). ArduPilot tunes roll and pitch together only when the frame is symmetrical."
          >
            <input type="checkbox" checked={together} onChange={(e) => setTogether(e.target.checked)} />
            Roll and pitch together
          </label>
        )}
      </SetupToolbar>
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {!names.length ? (
          <div className="panel-empty">Read the parameters to see the tuning.</div>
        ) : !sections.length ? (
          <div className="panel-empty">No tuning parameters in this vehicle's list.</div>
        ) : (
          <nav className="tune-jump" aria-label="Tuning sections">
            {sections.map((s) => (
              <button key={s.id} onClick={() => jump(s.id)}>
                {s.title}
              </button>
            ))}
          </nav>
        )}
        {sections.map((s) => (
          <div key={s.id} id={`tune-${s.id}`} className={`tune-section ${flash === s.id ? "flash" : ""}`}>
            <TuningSection s={s} st={st} w={w} more={more} together={together} />
          </div>
        ))}
      </div>
    </div>
  );
}

function TuningSection(props: { s: Section; st: SetupState; w: ParamWriter; more: boolean; together: boolean }) {
  const { s, st, w } = props;
  return (
    <SetupSection
      title={s.title}
      aside={
        <button onClick={() => openExternal(s.doc).catch(() => {})} title={`ArduPilot's guide: ${s.doc}`}>
          ArduPilot docs ↗
        </button>
      }
    >
      <div className="muted small tune-blurb">{s.blurb}</div>
      {s.grids.map((g, i) => (
        <PidGrid key={i} g={g} st={st} w={w} more={props.more} together={props.together} />
      ))}
      {s.fields.length > 0 && (
        <div className="tune-fields">
          {s.fields.map((f) => (
            <ParamField
              key={f.name}
              name={f.name}
              label={<FieldLabel name={f.name} label={f.label ?? st.meta?.[f.name]?.displayName} />}
              bits={f.bits ?? !!st.meta?.[f.name]?.bitmask.length}
              number={numeric(st, f.name)}
              st={st}
              w={w}
            />
          ))}
        </div>
      )}
    </SetupSection>
  );
}

function FieldLabel({ name, label }: { name: string; label?: string }) {
  return (
    <>
      <span className="tune-label">{label || name}</span>
      {label && <span className="tune-name">{name}</span>}
    </>
  );
}

function PidGrid(props: { g: ShownGrid; st: SetupState; w: ParamWriter; more: boolean; together: boolean }) {
  const { g, st, w } = props;
  const cols = g.columns.map((c, i) => ({ ...c, i })).filter((c) => props.more || !MORE_TERMS.has(c.label));
  const rp = props.together ? g.rollPitch : undefined;
  return (
    <table className="setup-table tune-grid">
      {g.title && <caption>{g.title}</caption>}
      <thead>
        <tr>
          <th />
          {cols.map((c) => (
            <th key={c.label} title={c.title}>
              {c.label}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {g.rows.map((r, ri) => (
          <tr key={r.label} className={rp && (ri === rp[0] || ri === rp[1]) ? "tune-linked" : undefined}>
            <th scope="row" title={rowTitle(r.cells)}>
              {r.label}
            </th>
            {cols.map((c) => {
              const name = r.cells[c.i];
              return <td key={c.label}>{name ? <ParamField name={name} unit="" number={numeric(st, name)} st={st} w={w} /> : null}</td>;
            })}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** The row's parameter names' common start ("ATC_RAT_RLL_"), so a tuner can find them in the tree. */
function rowTitle(cells: (string | null)[]): string {
  const names = cells.filter((c): c is string => c !== null);
  if (!names.length) return "";
  let p = names[0];
  for (const n of names) while (!n.startsWith(p)) p = p.slice(0, -1);
  return names.length > 1 ? `${p}…` : names[0];
}

/** A number box, not a drop-down, when the listed values are suggestions, not choices: the
 *  parameter has a documented range (ATC_INPUT_TC "Crisp" … "Soft", ATC_ACC_R_MAX per frame size)
 *  or a fractional listed value (MOT_SPIN_ARM). A tuned value is rarely one of them. A drop-down
 *  stays for a choice (MOT_HOVER_LEARN, ATC_RATE_FF_ENAB: whole numbers, no range). */
function numeric(st: SetupState, name: string): boolean {
  const m = st.meta?.[name];
  return !!m && (!!m.range || m.values.some(([v]) => !Number.isInteger(v)));
}
