// Waypoint table with FIXED column meanings (see crates/mcs-core/src/mission_commands.rs).
// Unlike Mission Planner, a column never changes its name/meaning with the selected command:
// columns that don't apply to a row show "–" and can't be edited. All writes go through
// mission/catalogue.ts (setField), which changes only the one mapped P1-P4 slot.
import { useEffect, useMemo, useRef, useState } from "react";
import { useSetting } from "../../core/settings";
import { useStore, useThrottledStore } from "../../core/store";
import type { Choice, FieldDef, MissionItem } from "../../core/types";
import { convert, unit, useUnitSystem } from "../../core/units";
import {
  ALT_FRAMES,
  type Family,
  catalogueStore,
  changeCommand,
  commandDef,
  commandName,
  commandsFor,
  getField,
  loadCatalogue,
  mapping,
  setField,
} from "../../mission/catalogue";
import { legDistances } from "../../mission/geo";
import { moveItem, planStore, removeItem, select, setHome, updateItem, usePlanFamily } from "../../mission/planStore";

const SLOTS = [1, 2, 3, 4] as const;
const slotKey = (s: 1 | 2 | 3 | 4) => `param${s}` as const;

/** Text input for a number: commits on Enter/blur only if the text was actually changed. */
function NumCell(props: {
  value: number;
  decimals: number;
  onCommit: (v: number) => void;
  validate?: (v: number) => boolean;
  title?: string;
  className?: string;
}) {
  const fmt = (v: number) => (Number.isFinite(v) ? Number(v.toFixed(props.decimals)).toString() : "");
  const [text, setText] = useState<string | null>(null);
  const initial = useRef("");
  const [bad, setBad] = useState(false);

  const commit = () => {
    if (text === null) return;
    const changed = text.trim() !== initial.current.trim();
    const n = Number(text);
    if (changed) {
      if (text.trim() === "" || !Number.isFinite(n) || (props.validate && !props.validate(n))) {
        setBad(true);
        setTimeout(() => setBad(false), 1200);
      } else {
        props.onCommit(n);
      }
    }
    setText(null);
  };

  return (
    <input
      className={`num ${bad ? "bad" : ""} ${props.className ?? ""}`}
      value={text ?? fmt(props.value)}
      title={props.title}
      onFocus={(e) => {
        initial.current = fmt(props.value);
        setText(initial.current);
        e.target.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setText(null);
          initial.current = "";
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

function ChoiceCell(props: { value: number; choices: Choice[]; onCommit: (v: number) => void; title?: string }) {
  const known = props.choices.some((c) => c.value === props.value);
  return (
    <select className="choice" value={props.value} title={props.title} onChange={(e) => props.onCommit(Number(e.target.value))}>
      {!known && <option value={props.value}>{props.value} (unknown)</option>}
      {props.choices.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}
    </select>
  );
}

/** Values the row holds that are not visible in the current columns (never silently lost). */
function hiddenValues(item: MissionItem, visible: Set<string>, fields: FieldDef[], family: Family): string[] {
  const out: string[] = [];
  const def = commandDef(item.command);
  const mapped = new Set<number>();
  for (const p of def?.params ?? []) {
    if (!(p.vehicles & family)) continue;
    mapped.add(p.slot);
    const v = item[slotKey(p.slot)];
    if (!visible.has(p.field) && v !== 0) {
      out.push(`${fields.find((f) => f.id === p.field)?.label ?? p.field}: ${v}`);
    }
  }
  for (const s of SLOTS) {
    const v = item[slotKey(s)];
    if (!mapped.has(s) && v !== 0) out.push(`P${s} = ${v} (not used by this command on this vehicle; kept as-is)`);
  }
  return out;
}

export function WaypointTablePanel() {
  const plan = useThrottledStore(planStore, 50);
  const catalogue = useStore(catalogueStore);
  const { family } = usePlanFamily();
  const [units] = useUnitSystem();
  const [raw, setRaw] = useSetting("plan.rawParams", false);
  const [chosenCols, setChosenCols] = useSetting<string[] | null>("plan.columns", null);
  const [chooser, setChooser] = useState(false);
  const rowRefs = useRef(new Map<number, HTMLTableRowElement>());

  useEffect(() => {
    loadCatalogue().catch(() => {});
  }, []);

  // Scroll the selected row into view (e.g. after clicking a marker on the map).
  useEffect(() => {
    if (plan.selected !== null) rowRefs.current.get(plan.selected)?.scrollIntoView({ block: "nearest" });
  }, [plan.selected]);

  const fields = catalogue?.fields ?? [];
  const visibleIds = chosenCols ?? fields.filter((f) => f.defaultVisible).map((f) => f.id);
  const visibleFields = fields.filter((f) => visibleIds.includes(f.id));
  const visibleSet = useMemo(() => new Set(visibleIds), [visibleIds]);
  const legs = useMemo(() => legDistances(plan.home, plan.items), [plan.home, plan.items]);
  const commands = catalogue ? commandsFor(family) : [];
  const altUnit = unit("alt", units).label;
  const altFactor = convert("alt", 1, units);
  const distUnit = unit("dist", units).label;

  if (!catalogue) return <div className="panel-empty">Loading command list…</div>;

  const toggleCol = (id: string) =>
    setChosenCols(visibleIds.includes(id) ? visibleIds.filter((x) => x !== id) : [...visibleIds, id]);

  return (
    <div className="wp-table-panel">
      <div className="panel-toolbar">
        <div className="col-chooser">
          <button onClick={() => setChooser(!chooser)} className={chooser ? "active" : ""}>Columns ▾</button>
          {chooser && (
            <div className="col-chooser-menu" onMouseLeave={() => setChooser(false)}>
              {fields.map((f) => (
                <label key={f.id} title={f.hint}>
                  <input type="checkbox" checked={visibleIds.includes(f.id)} onChange={() => toggleCol(f.id)} /> {f.label}
                </label>
              ))}
              <button onClick={() => setChosenCols(null)}>Default columns</button>
            </div>
          )}
        </div>
        <label title="Show the raw MAVLink parameters P1-P4 exactly as they are sent to the vehicle">
          <input type="checkbox" checked={raw} onChange={(e) => setRaw(e.target.checked)} /> Raw P1–P4
        </label>
        <span className="muted">{plan.items.length} items</span>
      </div>
      <div className="wp-table-scroll">
        <table className="wp-table">
          <thead>
            <tr>
              <th>#</th>
              <th>Command</th>
              {raw
                ? SLOTS.map((s) => <th key={s} title="Raw MAVLink parameter">P{s}</th>)
                : visibleFields.map((f) => <th key={f.id} title={f.hint}>{f.label}</th>)}
              <th>Lat</th>
              <th>Lon</th>
              <th>Alt ({altUnit})</th>
              <th>Frame</th>
              <th>Dist ({distUnit})</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            <tr className="home-row">
              <td>H</td>
              <td>HOME</td>
              {(raw ? SLOTS : visibleFields).map((_, i) => <td key={i} />)}
              <td>
                <NumCell value={plan.home?.x ?? 0} decimals={7} validate={(v) => Math.abs(v) <= 90}
                  onCommit={(v) => setHome(v, plan.home?.y ?? 0)} />
              </td>
              <td>
                <NumCell value={plan.home?.y ?? 0} decimals={7} validate={(v) => Math.abs(v) <= 180}
                  onCommit={(v) => setHome(plan.home?.x ?? 0, v)} />
              </td>
              <td>
                <NumCell value={(plan.home?.z ?? 0) * altFactor} decimals={1} title="Home altitude above sea level"
                  onCommit={(v) => setHome(plan.home?.x ?? 0, plan.home?.y ?? 0, v / altFactor)} />
              </td>
              <td className="na">Abs</td>
              <td />
              <td />
            </tr>
            {plan.items.map((it, i) => {
              const def = commandDef(it.command);
              const hasLoc = def?.hasLocation ?? true;
              const hasAlt = def?.hasAlt ?? true;
              const hidden = raw ? [] : hiddenValues(it, visibleSet, fields, family);
              const forVehicle = !def || (def.vehicles & family) !== 0;
              const edit = (fn: (x: MissionItem) => MissionItem) => updateItem(it.uid, fn);
              return (
                <tr
                  key={it.uid}
                  ref={(el) => {
                    if (el) rowRefs.current.set(it.uid, el);
                    else rowRefs.current.delete(it.uid);
                  }}
                  className={it.uid === plan.selected ? "selected" : ""}
                  onMouseDown={() => select(it.uid)}
                >
                  <td>
                    {i + 1}
                    {hidden.length > 0 && (
                      <span className="hidden-badge" title={"Values not shown in the current columns:\n" + hidden.join("\n")}>
                        +{hidden.length}
                      </span>
                    )}
                  </td>
                  <td>
                    <select
                      className={`cmd ${forVehicle ? "" : "warn"}`}
                      value={it.command}
                      title={def ? def.description : "Command not in MCS's list; parameters shown raw"}
                      onChange={(e) => edit((x) => changeCommand(x, Number(e.target.value)))}
                    >
                      {!commands.some((c) => c.id === it.command) && (
                        <option value={it.command}>{commandName(it.command)}{def ? " (not for this vehicle)" : ""}</option>
                      )}
                      {commands.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                    </select>
                  </td>
                  {raw
                    ? SLOTS.map((s) => (
                        <td key={s}>
                          <NumCell value={it[slotKey(s)]} decimals={6} onCommit={(v) => edit((x) => ({ ...x, [slotKey(s)]: v }))} />
                        </td>
                      ))
                    : visibleFields.map((f) => {
                        const m = mapping(it.command, f.id, family);
                        if (!m) return <td key={f.id} className="na">–</td>;
                        const value = getField(it, f.id, family)!;
                        const commitField = (v: number) => edit((x) => setField(x, f.id, v, family));
                        return (
                          <td key={f.id}>
                            {m.choices.length ? (
                              <ChoiceCell value={value} choices={m.choices} onCommit={commitField} title={f.hint} />
                            ) : (
                              <NumCell value={value} decimals={3} onCommit={commitField} title={`${f.hint} (P${m.slot})`} />
                            )}
                          </td>
                        );
                      })}
                  <td className={hasLoc ? "" : "na"}>
                    {hasLoc ? (
                      <NumCell value={it.x} decimals={7} validate={(v) => Math.abs(v) <= 90} onCommit={(v) => edit((x) => ({ ...x, x: v }))} />
                    ) : "–"}
                  </td>
                  <td className={hasLoc ? "" : "na"}>
                    {hasLoc ? (
                      <NumCell value={it.y} decimals={7} validate={(v) => Math.abs(v) <= 180} onCommit={(v) => edit((x) => ({ ...x, y: v }))} />
                    ) : "–"}
                  </td>
                  <td className={hasAlt ? "" : "na"}>
                    {hasAlt ? (
                      <NumCell value={it.z * altFactor} decimals={1} onCommit={(v) => edit((x) => ({ ...x, z: v / altFactor }))} />
                    ) : "–"}
                  </td>
                  <td className={hasAlt ? "" : "na"}>
                    {hasAlt ? (
                      <select className="frame" value={it.frame} onChange={(e) => edit((x) => ({ ...x, frame: Number(e.target.value) }))}>
                        {!ALT_FRAMES.some((f) => f.id === it.frame) && <option value={it.frame}>Frame {it.frame}</option>}
                        {ALT_FRAMES.map((f) => <option key={f.id} value={f.id} title={f.label}>{f.short}</option>)}
                      </select>
                    ) : "–"}
                  </td>
                  <td className="dist">{legs[i] === null ? "" : convert("dist", legs[i]!, units).toFixed(0)}</td>
                  <td className="row-actions">
                    <button title="Move up" disabled={i === 0} onClick={() => moveItem(it.uid, -1)}>↑</button>
                    <button title="Move down" disabled={i === plan.items.length - 1} onClick={() => moveItem(it.uid, 1)}>↓</button>
                    <button title="Delete" onClick={() => removeItem(it.uid)}>✕</button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {plan.items.length === 0 && (
          <div className="panel-empty">
            Click on the map to add waypoints, or use <b>Read</b> / <b>Load file</b> in the Mission panel.
          </div>
        )}
      </div>
    </div>
  );
}
