// LOG REVIEW field list: every message in the log (each instance apart: GPS[0], GPS[1]) and its
// number fields. Click a field: plot it on the left axis; right-click: the right axis; again on
// the same axis: off.
import { useMemo, useState } from "react";
import { useStore } from "../core/store";
import { useLineColors } from "../panels/tuning/LivePlot";
import { docStore, fieldId, plotStore, togglePlot } from "./reviewStore";

export function LogFields() {
  const { summary } = useStore(docStore);
  const plotted = useStore(plotStore);
  const colors = useLineColors();
  const [filter, setFilter] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());
  const q = filter.trim().toLowerCase();
  const shown = useMemo(() => {
    const messages = summary?.messages.filter((m) => m.fields.length) ?? [];
    if (!q) return messages.map((m) => ({ m, fields: m.fields }));
    return messages.flatMap((m) => {
      const fields = m.name.toLowerCase().includes(q) ? m.fields : m.fields.filter((f) => fieldId(m.name, f.name).toLowerCase().includes(q));
      return fields.length ? [{ m, fields }] : [];
    });
  }, [summary, q]);
  if (!summary) return null;
  const byId = new Map(plotted.map((p) => [p.id, p]));
  const toggle = (name: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (!n.delete(name)) n.add(name);
      return n;
    });
  return (
    <div className="log-fields">
      <input className="log-fields-filter" type="search" placeholder="Filter (ATT, GPS.Alt…)" value={filter} onChange={(e) => setFilter(e.target.value)} aria-label="Filter fields" />
      <div className="log-fields-hint">Click: left axis · right-click: right axis</div>
      <div className="log-fields-list" role="tree">
        {shown.map(({ m, fields }) => {
          const expanded = !!q || open.has(m.name);
          const count = fields.filter((f) => byId.has(fieldId(m.name, f.name))).length;
          return (
            <div key={m.name} role="treeitem" aria-expanded={expanded}>
              <button className="log-msg" onClick={() => toggle(m.name)} title={`${m.count.toLocaleString()} messages`}>
                <span className="log-caret">{expanded ? "▾" : "▸"}</span>
                {m.name}
                {count > 0 && <span className="log-msg-count">{count}</span>}
              </button>
              {expanded &&
                fields.map((f) => {
                  const id = fieldId(m.name, f.name);
                  const p = byId.get(id);
                  return (
                    <button
                      key={id}
                      className={`log-field ${p ? "plotted" : ""}`}
                      onClick={() => togglePlot(id, "left")}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        togglePlot(id, "right");
                      }}
                      title={`${id}${f.unit ? ` (${f.unit})` : ""}: click for the left axis, right-click for the right`}
                    >
                      <span className="log-swatch" style={{ background: p ? colors[p.color] : "transparent" }} />
                      <span className="log-field-name">{f.name}</span>
                      {f.unit && <span className="log-field-unit">{f.unit}</span>}
                      <span className="log-axis-tag">{p ? (p.axis === "left" ? "L" : "R") : ""}</span>
                    </button>
                  );
                })}
            </div>
          );
        })}
        {!shown.length && <div className="panel-empty">No field matches.</div>}
      </div>
    </div>
  );
}
