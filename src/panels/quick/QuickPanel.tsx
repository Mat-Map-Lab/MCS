// "Quick" tab: big readouts, like Mission Planner's. Right-click anywhere in the tab for
// "Set view count…" (columns × rows) and "Text size…"; right-click a box for "Change color…"
// too. Click ✎ to choose what each box shows. Everything is saved, per copy of the panel
// (panels/instances). Label and number grow to fill their box (each box is a CSS size container,
// see .quick-cell): the height sets the size, the text's length caps it so it never spills out.
import { isStale } from "../../core/staleMarker";
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { FIELDS, FIELD_BY_ID, fieldUnit, formatField } from "../../core/fields";
import { usePanelSetting } from "../instances";
import { useThrottledStore } from "../../core/store";
import { vehicleStore } from "../../core/telemetry";
import { useUnits } from "../../core/units";
import { ColorPicker } from "../../shell/ColorPicker";

const DEFAULT_FIELDS = ["altRel", "groundspeed", "wpDist", "yaw", "climb", "distHome"];
const COLORS = ["#e8e05a", "#6fd3ff", "#ff9a5a", "#9cff6f", "#ff7ad9", "#c9a6ff"];
/** Swatches offered by "Change color…" (the defaults first, then a few more). */
const SWATCHES = [...COLORS, "#ffffff", "#ff5a5a", "#5aff9c", "#5a8cff", "#ffd700", "#a0a0a0"].map((color) => ({ color, label: color }));
const MAX_COLUMNS = 6;
const MAX_ROWS = 12;
/** "Text size…" scale, in percent of the auto-fit size. */
const MIN_SCALE = 50;
const MAX_SCALE = 200;
const SCALE_STEP = 10;
/** A value is sized as if it had at least this many characters, so "0" isn't huge and "9.5" →
 *  "10.5" doesn't jump. */
const MIN_VALUE_CHARS = 4;
/** Labels likewise, so one short label set ("Yaw") isn't shouted. */
const MIN_LABEL_CHARS = 12;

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
  view: "menu" | "count" | "size" | "color";
};

export function QuickPanel() {
  const v = useThrottledStore(vehicleStore, 100);
  const units = useUnits();
  // The stored list may be longer than the grid: shrinking the grid keeps the hidden boxes'
  // choices so growing it again brings them back.
  const [fieldIds, setFieldIds] = usePanelSetting<string[]>("quick.fields", DEFAULT_FIELDS);
  const [columns, setColumns] = usePanelSetting<number>("quick.columns", 2);
  const [rows, setRows] = usePanelSetting<number>("quick.rows", Math.max(1, Math.ceil(fieldIds.length / columns)));
  /** Per-box color overrides, by box index (null/missing = default color). */
  const [colors, setColors] = usePanelSetting<(string | null)[]>("quick.colors", []);
  const [scale, setScale] = usePanelSetting<number>("quick.textScale", 100);
  const [editing, setEditing] = useState(false);
  const [menu, setMenu] = useState<Menu | null>(null);

  const count = columns * rows;
  const shown = fillTo(fieldIds, count).slice(0, count);
  const colorOf = (i: number) => colors[i] ?? defaultColor(i);
  const fieldOf = (id: string) => FIELD_BY_ID.get(id) ?? FIELDS[0];
  /** "Altitude (m)": label, space, unit in parentheses. */
  const labelLength = (f: (typeof FIELDS)[number]) => {
    const unit = fieldUnit(f, units);
    return f.label.length + (unit ? unit.length + 3 : 0);
  };
  // Every label is sized for the longest one, so labels side by side match.
  const labelChars = Math.max(MIN_LABEL_CHARS, ...shown.map((id) => labelLength(fieldOf(id))));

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
    // No close on window blur: the Custom color input opens a native dialog, which blurs.
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
    };
  }, [menu]);

  return (
    <div className="quick-panel" onContextMenu={onContextMenu} data-stale={isStale(v) || undefined}>
      <div className="panel-toolbar">
        <button className={editing ? "active" : ""} onClick={() => setEditing(!editing)} title={t`Choose readouts`}>
          ✎
        </button>
        {editing && (
          <button onClick={() => setFieldIds(fillTo(DEFAULT_FIELDS, count))}>
            <Trans>Reset readouts</Trans>
          </button>
        )}
      </div>
      <div
        className="quick-grid"
        style={{
          ["--quick-scale" as string]: scale / 100,
          ["--label-chars" as string]: labelChars,
          gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
          // A size container has no content height, so the floor is explicit: past it the grid scrolls.
          gridTemplateRows: `repeat(${rows}, minmax(44px, 1fr))`,
        }}
      >
        {shown.map((id, i) => {
          const f = fieldOf(id);
          const unit = fieldUnit(f, units);
          const value = formatField(f, v, units);
          return (
            <div className="quick-cell" key={i} data-cell={i}>
              {editing ? (
                <div className="quick-edit">
                  <select value={f.id} onChange={(e) => setField(i, e.target.value)}>
                    {FIELDS.map((o) => (
                      <option key={o.id} value={o.id}>
                        {o.label}
                      </option>
                    ))}
                  </select>
                </div>
              ) : (
                <div className="quick-label">
                  {f.label} {unit && <span>({unit})</span>}
                </div>
              )}
              <div className="quick-value" style={{ color: colorOf(i), ["--chars" as string]: Math.max(value.length, MIN_VALUE_CHARS) }}>
                {value}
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
                  <Trans>Change color…</Trans>
                </button>
              )}
              <button className="win-menu-item" onClick={() => setMenu({ ...menu, view: "count" })}>
                <Trans>Set view count…</Trans>
              </button>
              <button className="win-menu-item" onClick={() => setMenu({ ...menu, view: "size" })}>
                <Trans>Text size…</Trans>
              </button>
            </>
          )}

          {menu.view === "count" && (
            <div className="win-menu-form">
              <Stepper label={t`Columns`} value={columns} max={MAX_COLUMNS} titles={[t`Fewer columns`, t`More columns`]} onChange={(c) => setGrid(c, rows)} />
              <Stepper label={t`Rows`} value={rows} max={MAX_ROWS} titles={[t`Fewer rows`, t`More rows`]} onChange={(r) => setGrid(columns, r)} />
            </div>
          )}

          {menu.view === "size" && (
            <div className="win-menu-form">
              <Stepper
                label={t`Text size %`}
                value={scale}
                min={MIN_SCALE}
                max={MAX_SCALE}
                step={SCALE_STEP}
                titles={[t`Smaller text`, t`Larger text`]}
                onChange={(n) => setScale(clamp(n, MIN_SCALE, MAX_SCALE))}
              />
            </div>
          )}

          {menu.view === "color" && menu.cell !== null && (
            <ColorPicker swatches={SWATCHES} value={colorOf(menu.cell)} onPick={(c) => setColor(menu.cell!, c)} onDefault={() => setColor(menu.cell!, null)} />
          )}
        </div>
      )}
    </div>
  );
}

function Stepper(props: {
  label: string;
  value: number;
  min?: number;
  max: number;
  step?: number;
  /** Tooltips of − and +. */
  titles: [string, string];
  onChange: (n: number) => void;
}) {
  const { label, value, min = 1, max, step = 1, onChange } = props;
  const [less, more] = props.titles;
  return (
    <div className="quick-stepper">
      <span>{label}</span>
      <button onClick={() => onChange(value - step)} disabled={value <= min} title={less}>
        −
      </button>
      <input type="number" min={min} max={max} step={step} value={value} aria-label={label} onChange={(e) => onChange(Number(e.target.value))} />
      <button onClick={() => onChange(value + step)} disabled={value >= max} title={more}>
        +
      </button>
    </div>
  );
}
