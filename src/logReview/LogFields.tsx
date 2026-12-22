// LOG REVIEW field list: every message in the log (each instance apart: GPS[0], GPS[1]) and its
// number fields, with what ArduPilot's log documentation says they are (a .bin's; in the
// tooltip). Click a field: plot it on the left axis; right-click: the right axis; again on the
// same axis: off. The search is forgiving (fieldSearch.ts): a field found by its documentation
// shows it under its name.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useMemo, useState } from "react";
import { useStore } from "../core/store";
import { useLineColors } from "../panels/tuning/LivePlot";
import { searchFields } from "./fieldSearch";
import { docStore, fieldDocsStore, fieldId, plotStore, togglePlot } from "./reviewStore";

export function LogFields() {
  const { summary } = useStore(docStore);
  const docs = useStore(fieldDocsStore);
  const plotted = useStore(plotStore);
  const colors = useLineColors();
  const [filter, setFilter] = useState("");
  const [open, setOpen] = useState<Set<string>>(new Set());
  const q = filter.trim();
  const shown = useMemo(() => searchFields(summary?.messages ?? [], docs, q), [summary, docs, q]);
  if (!summary) return null;
  const byId = new Map(plotted.map((p) => [p.id, p]));
  const clickHint = t`Click for the left axis, right-click for the right`;
  const leftTag = t({ message: "L", context: "graph axis tag: left axis" });
  const rightTag = t({ message: "R", context: "graph axis tag: right axis" });
  const toggle = (name: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (!n.delete(name)) n.add(name);
      return n;
    });
  return (
    <div className="log-fields">
      <input
        className="log-fields-filter"
        type="search"
        placeholder={t`Search (GPS.Alt, altitude, elevator…)`}
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
        aria-label={t`Search fields`}
        title={t`Names, units and what each field is; typos and abbreviations are fine`}
      />
      <div className="log-fields-hint">
        <Trans>Click: left axis · right-click: right axis</Trans>
      </div>
      <div className="log-fields-list" role="tree">
        {shown.map(({ m, doc, fields }) => {
          const expanded = !!q || open.has(m.name);
          const count = fields.filter((f) => byId.has(fieldId(m.name, f.name))).length;
          const messages = m.count.toLocaleString();
          const messageCount = plural(m.count, { one: `${messages} message`, other: `${messages} messages` });
          return (
            <div key={m.name} role="treeitem" aria-expanded={expanded}>
              <button
                className="log-msg"
                onClick={() => toggle(m.name)}
                title={`${
                  doc
                    ? `${doc}
`
                    : ""
                }${messageCount}`}
              >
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
                      title={`${id}${f.unit ? ` (${f.unit})` : ""}${f.doc ? `: ${f.doc}` : ""}
${clickHint}`}
                    >
                      <span className="log-swatch" style={{ background: p ? colors[p.color] : "transparent" }} />
                      <span className="log-field-text">
                        <span className="log-field-line">
                          <span className="log-field-name">{f.name}</span>
                          {f.unit && <span className="log-field-unit">{f.unit}</span>}
                        </span>
                        {q && f.byDoc && f.doc && <span className="log-field-doc">{f.doc}</span>}
                      </span>
                      <span className="log-axis-tag">{p ? (p.axis === "left" ? leftTag : rightTag) : ""}</span>
                    </button>
                  );
                })}
            </div>
          );
        })}
        {!shown.length && (
          <div className="panel-empty">
            <Trans>No field matches.</Trans>
          </div>
        )}
      </div>
    </div>
  );
}
