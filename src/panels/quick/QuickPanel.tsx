// "Quick" tab: big readouts, like Mission Planner's. Right-click anywhere in the tab for
// "Set view count…" (columns × rows); right-click a box for "Change color…" too. Click ✎ to
// choose what each box shows. Everything is saved, per copy of the panel (panels/instances).
import { useEffect, useState } from "react";
import { FIELDS, FIELD_BY_ID, fieldUnit, formatField } from "../../core/fields";
import { usePanelSetting } from "../instances";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUnits } from "../../core/units";

const DEFAULT_FIELDS = ["altRel", "groundspeed", "wpDist", "yaw", "climb", "distHome"];
const COLORS = ["#e8e05a", "#6fd3ff", "#ff9a5a", "#9cff6f", "#ff7ad9", "#c9a6ff"];
/** Swatches offered by "Change color…" (the defaults first, then a few more). */
const SWATCHES = [...COLORS, "#ffffff", "#ff5a5a", "#5aff9c", "#5a8cff", "#ffd700", "#a0a0a0"];
const MAX_COLUMNS = 6;
const MAX_ROWS = 12;

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, Math.round(n) || lo));
const defaultColor = (i: number) => COLORS[i % COLORS.length];

/** `ids` grown to `count` entries, new boxes taking readouts not already in the list. */
function fillTo(ids: string[], count: number): string[] {
  if (ids.length >= count) return ids;
  const out = [...ids];
  const unused = FIELDS.map((f) => f.id).filter((id) => !out.includes(id));
  while (out.length < count) out.push(unused.shift() ?? DEFAULT_FIELDS[out.length % DEFAULT_FIELDS.length]);
  return out;
}

type Menu = {
  x: number;
  y: number;
  /** Box that was right-clicked, if any. */
  cell: number | null;
  /** The item list, or one of the small editors it opens in place. */
  view: "menu" | "count" | "color";
};

export function QuickPanel() {
  const v = useThrottledStore(vehicleStore, 100);
  const units = useUnits();
  // The stored list may be longer than the grid: shrinking the grid keeps the hidden boxes'
  // choices so growing it again brings them back.
  const [fieldIds, setFieldIds] = usePanelSetting<string[]>("quick.fields", DEFAULT_FIELDS);
  const [columns, setColumns] = usePanelSetting<number>("quick.columns", 2);
  const [rows, setRows] = usePanelSetting<number>("quick.rows", Math.max(1, Math.ceil(fieldIds.length / columns)));
  /** Per-box colour overrides, by box index (null/missing = default colour). */
  const [colors, setColors] = usePanelSetting<(string | null)[]>("quick.colors", []);
  const [editing, setEditing] = useState(false);
  const [menu, setMenu] = useState<Menu | null>(null);

  const count = columns * rows;
  const shown = fillTo(fieldIds, count).slice(0, count);
  const colorOf = (i: number) => colors[i] ?? defaultColor(i);

  const setGrid = (cols: number, rws: number) => {
    const c = clamp(cols, 1, MAX_COLUMNS);
    const r = clamp(rws, 1, MAX_ROWS);
    setColumns(c);
    setRows(r);
    setFieldIds(fillTo(fieldIds, c * r));
  };

  const setField = (i: number, id: string) => {
    const next = fillTo(fieldIds, count);
    next[i] = id;
    setFieldIds(next);
  };

  const setColor = (i: number, color: string | null) => {
    const next = [...colors];
    while (next.length <= i) next.push(null);
    next[i] = color;
    setColors(next);
  };

  const onContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    if (target.closest("input, select")) return;
    e.preventDefault();
    e.stopPropagation();
    const cellEl = target.closest<HTMLElement>("[data-cell]");
    setMenu({
      x: Math.max(0, Math.min(e.clientX, window.innerWidth - 240)),
      y: Math.max(0, Math.min(e.clientY, window.innerHeight - 200)),
      cell: cellEl ? Number(cellEl.dataset.cell) : null,
      view: "menu",
    });
  };

  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e instanceof MouseEvent && (e.target as HTMLElement).closest(".win-menu")) return;
      setMenu(null);
    };
    // No close on window blur: the Custom colour input opens a native dialog, which blurs.
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
    };
  }, [menu]);

  return (
    <div className="quick-panel" onContextMenu={onContextMenu}>
      <div className="panel-toolbar">
        <button className={editing ? "active" : ""} onClick={() => setEditing(!editing)} title="Choose readouts">
          ✎
        </button>
        {editing && (
          <button onClick={() => setFieldIds(fillTo(DEFAULT_FIELDS, count))}>Reset readouts</button>
        )}
      </div>
      <div
        className="quick-grid"
        style={{
          gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
          gridTemplateRows: `repeat(${rows}, minmax(min-content, 1fr))`,
        }}
      >
        {shown.map((id, i) => {
          const f = FIELD_BY_ID.get(id) ?? FIELDS[0];
          return (
            <div className="quick-cell" key={i} data-cell={i}>
              {editing ? (
                <div className="quick-edit">
                  <select value={f.id} onChange={(e) => setField(i, e.target.value)}>
                    {FIELDS.map((o) => <option key={o.id} value={o.id}>{o.label}</option>)}
                  </select>
                </div>
              ) : (
                <div className="quick-label">
                  {f.label} {fieldUnit(f, units) && <span>({fieldUnit(f, units)})</span>}
                </div>
              )}
              <div className="quick-value" style={{ color: colorOf(i) }}>
                {formatField(f, v, units)}
              </div>
            </div>
          );
        })}
      </div>

      {menu && (
        <div className="win-menu" style={{ left: menu.x, top: menu.y }}>
          {menu.view === "menu" && (
            <>
              {menu.cell !== null && (
                <button className="win-menu-item" onClick={() => setMenu({ ...menu, view: "color" })}>
                  Change color…
                </button>
              )}
              <button className="win-menu-item" onClick={() => setMenu({ ...menu, view: "count" })}>
                Set view count…
              </button>
            </>
          )}

          {menu.view === "count" && (
            <div className="win-menu-form">
              <GridStepper label="Columns" value={columns} max={MAX_COLUMNS} onChange={(c) => setGrid(c, rows)} />
              <GridStepper label="Rows" value={rows} max={MAX_ROWS} onChange={(r) => setGrid(columns, r)} />
            </div>
          )}

          {menu.view === "color" && menu.cell !== null && (
            <ColorPicker
              value={colorOf(menu.cell)}
              onPick={(c) => setColor(menu.cell!, c)}
              onDefault={() => setColor(menu.cell!, null)}
            />
          )}
        </div>
      )}
    </div>
  );
}

function GridStepper(props: { label: string; value: number; max: number; onChange: (n: number) => void }) {
  const { label, value, max, onChange } = props;
  return (
    <div className="quick-stepper">
      <span>{label}</span>
      <button onClick={() => onChange(value - 1)} disabled={value <= 1} title={`Fewer ${label.toLowerCase()}`}>−</button>
      <input type="number" min={1} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <button onClick={() => onChange(value + 1)} disabled={value >= max} title={`More ${label.toLowerCase()}`}>+</button>
    </div>
  );
}

function ColorPicker(props: { value: string; onPick: (c: string) => void; onDefault: () => void }) {
  const { value, onPick, onDefault } = props;
  return (
    <div className="win-menu-form">
      <div className="color-swatches">
        {SWATCHES.map((c) => (
          <button
            key={c}
            className={`color-swatch${c.toLowerCase() === value.toLowerCase() ? " selected" : ""}`}
            style={{ background: c }}
            onClick={() => onPick(c)}
            title={c}
          />
        ))}
      </div>
      <div className="color-actions">
        <label title="Any colour">
          Custom <input type="color" value={value} onChange={(e) => onPick(e.target.value)} />
        </label>
        <button onClick={onDefault}>Default</button>
      </div>
    </div>
  );
}
