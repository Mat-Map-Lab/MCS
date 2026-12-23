// Waypoint table with FIXED column meanings (see crates/mcs-vehicle/src/mission_commands.rs).
// Unlike Mission Planner, a column never changes its name/meaning with the selected command:
// columns that don't apply to a row show "–" and can't be edited. All writes go through
// mission/catalog.ts (setField), which changes only the one mapped P1-P4 slot.
// Rows: click selects, Ctrl+click adds / removes, Shift+click selects a range; drag a row's
// number to move it (with every other selected row); Reverse / Swap / Shortest in the toolbar.
// Shift / Ctrl+click in an editable column (not position or leg) also marks that column's cells
// in the selected rows: an edit in one of them goes to all (commitCol), as one undo step.
// Mission constraints: Dist, Bearing and Angle can be typed in (solved: mission/constraints.ts), and
// every Lat / Lon / Alt / Dist / Bearing / Angle cell has a lock (on a selected row: the whole
// selection's); locked values hold while anything else is edited or dragged on the map.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useMemo, useReducer, useRef, useState } from "react";
import { usePanelSetting } from "../instances";
import { ContextMenu, MenuItem } from "../../shell/ContextMenu";
import { type EditAction, editActions, editableField } from "../../shell/editMenu";
import { MissionButtons } from "./MissionButtons";
import { EditButtons, MissionSummary, PlanFor } from "./MissionStatus";
import { PlanModeSwitch } from "./PlanModeSwitch";
import { OverlayListPanel } from "./OverlayListPanel";
import { lazyRetry } from "../../core/lazyRetry";
import { SurveyPanel } from "./SurveyPanel";
import { TableRow } from "./TableRow";
import { CAM_TRIGG_DIST } from "../../mission/survey";
import { convertSurvey, selectSurvey, updateSurvey } from "../../mission/surveyStore";
import { PHONE, PLANNER, WEB } from "../../core/platform";
import { useStore, useThrottledStore } from "../../core/store";
import type { Choice, FieldDef, MissionItem, MissionKind } from "../../core/types";
import { convert, decimalsFor, toSI, unit, useUnits } from "../../core/units";
import { type CoordFormat, formatPosition, parsePosition, positionTitle, useCoordFormat } from "../../core/coords";
import {
  ALT_FRAMES,
  COPTER,
  type Family,
  catalogStore,
  changeCommand,
  commandDef,
  commandName,
  commandsFor,
  fieldFromDisplay,
  fieldLabel,
  fieldToDisplay,
  fieldsUsedBy,
  getField,
  isPositional,
  loadCatalog,
  mapping,
  setField,
} from "../../mission/catalog";
import { fieldFallback, loiterTimeRadiusMisleads, radiusIgnored, useFallbackValues } from "../../mission/fallbacks";
import { FRAME_TERRAIN, legDistances, missionPath, nextLegs } from "../../mission/geo";
import { splineStopNote, splineStops } from "../../mission/spline";
import { climbLimits, legIsSloped, steepLeg, steepTerrainLeg } from "../../mission/pitchLimits";
import { SLOPE_WINDOW_M, type TerrainLegState } from "../../mission/terrainLegs";
import { type GroundMark, type Level as GroundLevel, marksLevel, useGroundCheck } from "../../mission/groundCheck";
import { terrainOffStore } from "../../mission/terrainOff";

/** How a cell is marked: yellow (caution) or red (into the ground). */
type Level = GroundLevel;
import { paramStore } from "../../vehicle/paramStore";
import {
  type LegAttr,
  type LockAttr,
  type PlanItem,
  type RowKey,
  activePlanStore,
  clearLocks,
  litLegsStore,
  editLeg,
  editPoint,
  firstSeq,
  historyEpoch,
  hasAltitude,
  isVertex,
  legTouchesSurvey,
  listRows,
  locksOf,
  moveItem,
  moveItems,
  pointDragStore,
  removeItem,
  reverseItems,
  routeRun,
  shortestRoute,
  select,
  selectMany,
  selectRange,
  selectedUids,
  setAllFrames,
  setLock,
  setFenceType,
  setPlanMode,
  setHome,
  swapItems,
  toggleSelect,
  updateItem,
  useDefaultAlt,
  useDefaultFenceRadius,
  useDefaultFrame,
  useDefaultWpRadius,
  usePlanFamily,
  usePlanMode,
  rallyStore,
  withCreationDefaults,
} from "../../mission/planStore";
/** GCS mode (ground stations for Antenna LOS): loaded when first shown, not at startup. */
const GcsPanel = lazyRetry(() => import("./GcsPanel").then((m) => m.GcsPanel), <div className="panel-empty">{t`Loading…`}</div>).component;

const SLOTS = [1, 2, 3, 4] as const;
/** Columns MCS fills in itself (a fence polygon's corner count): shown, not editable. */
const AUTO_FIELDS = new Set(["vertices"]);
const slotKey = (s: 1 | 2 | 3 | 4) => `param${s}` as const;

/** The table shows the plan's changes at most this often (ms); while a waypoint is dragged on the map,
 *  less often, and only the rows in view: one drag can move every waypoint its locks hold (every
 *  row), each frame, and the map needs that time to keep up with the mouse. */
const TABLE_MS = 50;
const TABLE_DRAG_MS = 250;

/** Mouse-wheel ticks less than this apart are one change (one undo step). */
const WHEEL_BURST_MS = 1000;
/** The altitude cells' mouse-wheel step (shown units), from the altitudes typed in the same frame:
 *  about 1 % of their range, as 1, 2 or 5 × a power of ten and at least 1, so a mission spanning
 *  300 m steps 2 m a tick and one spanning 3000 ft steps 20 ft. Null when there is no range (one
 *  altitude, or all the same): the step then grows with the value (wheelScaled). */
export function altWheelStep(values: readonly number[]): number | null {
  if (values.length < 2) return null;
  const range = Math.max(...values) - Math.min(...values);
  if (!(range > 0) || !Number.isFinite(range)) return null;
  const raw = range / 100;
  if (raw <= 1) return 1;
  const p = 10 ** Math.floor(Math.log10(raw));
  const m = raw / p;
  return (m >= 5 ? 5 : m >= 2 ? 2 : 1) * p;
}

/** Latitude / longitude cells: a wheel tick moves this many degrees (~1 m; Shift ~11 m). */
const POS_WHEEL_DEG = 1e-5;
/** Parameter columns whose wheel step grows with the value (lengths, PWM; three significant
 *  figures): a 400 m radius moves 1 m a tick, a 4 km one 10 m, a 1500 µs PWM 10. The rest (turns,
 *  seconds, degrees, item numbers) step by 1. */
const WHEEL_SCALED_FIELDS = new Set(["radius", "acceptRadius", "passRadius", "distance", "abortAlt", "value"]);

/** Text input for a number: commits on Enter/blur only if the text was actually changed. With
 *  `wheelStep`, the mouse wheel steps the value while the cell has the focus (Shift ×10,
 *  Ctrl ×0.1); otherwise the wheel scrolls the table as usual. */
export function NumCell(props: {
  value: number;
  decimals: number;
  /** False: the value was refused (shown like a bad number). `continuing`: a mouse-wheel tick
   *  right after another, to be in the same undo step. `from`: a wheel tick's value before it (a
   *  multi-cell edit steps every cell by the same amount); undefined when typed. */
  onCommit: (v: number, continuing?: boolean, from?: number) => boolean | void;
  /** Mouse-wheel step, in the shown units (with `wheelScaled`: the smallest one). */
  wheelStep?: number;
  /** The wheel step grows with the value: about 1 % of it (three significant figures), so a
   *  10 km leg moves 100 m a tick and a 300 m one 1 m. For lengths, not angles. */
  wheelScaled?: boolean;
  /** Values wrap round at this (bearings: 360). */
  wrap?: number;
  validate?: (v: number) => boolean;
  /** How the value is shown when not being edited (default: up to `decimals` decimals). */
  format?: (v: number) => string;
  title?: string;
  className?: string;
  /** One of several cells edited together: what is typed commits even when it is this cell's
   *  value already (the others may differ). */
  multi?: boolean;
  /** Shown instead of the value while another cell edited together is being typed in (its text). */
  mirror?: string | null;
  /** The text as it is typed (null: editing ended), for the other cells edited together. */
  onTyping?: (text: string | null) => void;
}) {
  const plain = (v: number) => (Number.isFinite(v) ? Number(v.toFixed(props.decimals)).toString() : "");
  const fmt = props.format ?? plain;
  const [text, setText] = useState<string | null>(null);
  const initial = useRef("");
  const [bad, setBad] = useState(false);
  const flash = () => {
    setBad(true);
    setTimeout(() => setBad(false), 1200);
  };
  const inputRef = useRef<HTMLInputElement>(null);
  const propsRef = useRef(props);
  propsRef.current = props;
  /** The text being typed (the wheel steps from a valid draft rather than throwing it away). */
  const textRef = useRef(text);
  textRef.current = text;
  /** The last value the wheel set, when, and in which history (the shown value may not have
   *  re-rendered yet). Forgotten when the cell is typed in or focused again, or after an undo /
   *  redo / load (historyEpoch): the next tick starts from the value shown, as a new undo step. */
  const wheeled = useRef<{ value: number; at: number; epoch: number } | null>(null);
  /** Something was typed since the cell was focused. */
  const typedIn = useRef(false);
  const hasWheel = props.wheelStep !== undefined;
  useEffect(() => {
    const el = inputRef.current;
    if (!el || !hasWheel) return;
    const onWheel = (e: WheelEvent) => {
      const p = propsRef.current;
      if (!p.wheelStep || el.ownerDocument.activeElement !== el || e.deltaY === 0) return;
      e.preventDefault(); // not the table's scroll (nor, with Ctrl, the page zoom)
      const now = performance.now();
      const last = wheeled.current;
      const continuing = !!last && now - last.at < WHEEL_BURST_MS && last.epoch === historyEpoch();
      // A new edit starts from a number typed and not yet committed, else from the value shown.
      const draft = textRef.current?.trim() ?? "";
      const typed = draft !== "" && draft !== initial.current.trim() ? Number(draft.replace(",", ".")) : NaN;
      const from = continuing ? last.value : Number.isFinite(typed) ? typed : p.value;
      const base = p.wheelScaled && Math.abs(from) > 0 ? Math.max(p.wheelStep, 10 ** (Math.floor(Math.log10(Math.abs(from))) - 2)) : p.wheelStep;
      const step = base * (e.shiftKey ? 10 : e.ctrlKey ? 0.1 : 1);
      // To the next whole step up or down (133.4 → 134 → 135).
      let v = e.deltaY < 0 ? (Math.floor(from / step + 1e-9) + 1) * step : (Math.ceil(from / step - 1e-9) - 1) * step;
      v = Number(v.toFixed(10));
      if (p.wrap) v = ((v % p.wrap) + p.wrap) % p.wrap;
      if ((p.validate && !p.validate(v)) || p.onCommit(v, continuing, from) === false) return flash();
      wheeled.current = { value: v, at: now, epoch: historyEpoch() };
      const shown = Number.isFinite(v) ? Number(v.toFixed(p.decimals)).toString() : "";
      initial.current = shown; // already committed: leaving the cell doesn't commit it again
      typedIn.current = false;
      setText(shown);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [hasWheel]);

  const commit = () => {
    if (text === null) return;
    const changed = text.trim() !== initial.current.trim() || (!!props.multi && typedIn.current);
    const n = Number(text.trim().replace(",", "."));
    if (changed) {
      if (text.trim() === "" || !Number.isFinite(n) || (props.validate && !props.validate(n)) || props.onCommit(n) === false) flash();
    }
    setText(null);
    props.onTyping?.(null);
  };

  return (
    <input
      ref={inputRef}
      className={`num ${bad ? "bad" : ""} ${props.className ?? ""}`}
      value={text ?? props.mirror ?? fmt(props.value)}
      title={props.title}
      onFocus={(e) => {
        wheeled.current = null;
        typedIn.current = false;
        initial.current = plain(props.value);
        setText(initial.current);
        e.target.select();
      }}
      onChange={(e) => {
        wheeled.current = null;
        typedIn.current = true;
        setText(e.target.value);
        props.onTyping?.(e.target.value);
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setText(null);
          props.onTyping?.(null);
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
      {props.choices.map((c) => (
        <option key={c.value} value={c.value}>
          {c.label}
        </option>
      ))}
    </select>
  );
}

/** A position as one text cell in `format`: the UTM / MGRS column (SYSTEM > Settings > Position),
 *  or a row being entered in a format picked from the position cells' right-click menu. Reads the
 *  text in that format only; commits on Enter / blur only if the text was changed (so a position
 *  isn't moved to the shown meter just by visiting the cell). `autoEdit`: focused when shown;
 *  `onDone` when editing ends. */
function PosCell(props: {
  lat: number;
  lon: number;
  format: CoordFormat;
  onCommit: (lat: number, lon: number) => boolean | void;
  autoEdit?: boolean;
  onDone?: () => void;
}) {
  const shown = formatPosition(props.lat, props.lon, 7, props.format);
  const [text, setText] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (props.autoEdit) ref.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const commit = () => {
    if (text === null) return;
    if (text.trim() !== shown) {
      const p = parsePosition(text, props.format);
      if (!p || props.onCommit(p.lat, p.lon) === false) {
        setBad(true);
        setTimeout(() => setBad(false), 1200);
      }
    }
    setText(null);
    props.onDone?.();
  };
  return (
    <input
      ref={ref}
      className={`num ${bad ? "bad" : ""}`}
      value={text ?? shown}
      placeholder={POS_HINT[props.format]}
      title={`${positionTitle(props.lat, props.lon)}\n${t`Right-click to enter or copy it in another format.`}`}
      onFocus={(e) => {
        setText(shown);
        e.target.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setText(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

const POS_HINT: Record<CoordFormat, string> = {
  get dd() {
    return t({ message: "lat, lon", context: "position format hint: latitude, longitude" });
  },
  dms: `41°51'33.8"N 87°36'30.6"W`,
  utm: "16T 449494 4634344",
  mgrs: "16T DM 49494 34344",
};
const FORMAT_LABEL: Record<CoordFormat, string> = {
  get dd() {
    return t({ message: "Lat, Lon", context: "position format: latitude, longitude" });
  },
  dms: "DMS",
  utm: "UTM",
  mgrs: "MGRS",
};
const POS_FORMATS: CoordFormat[] = ["dd", "dms", "utm", "mgrs"];

/** Padlock (closed when locked); drawn in the text color, so themes apply. */
function LockIcon({ locked }: { locked: boolean }) {
  return (
    <svg width="10" height="12" viewBox="0 0 10 12" aria-hidden="true">
      <path d={locked ? "M2.5 5V3.5a2.5 2.5 0 0 1 5 0V5" : "M2.5 5V3.5a2.5 2.5 0 0 1 5 0"} fill="none" stroke="currentColor" strokeWidth="1.4" />
      <rect x="1" y="5" width="8" height="6.5" rx="1" fill="currentColor" />
    </svg>
  );
}

/** What a lock holds, for its padlock's tooltip: [locked, unlocked]. */
type LockTitles = readonly [string, string];

/** Lock toggle in a cell. Fixed size whatever its state (buttons never change size). */
function LockBtn(props: { locked: boolean; what: LockTitles; onToggle: () => void }) {
  return (
    <button
      type="button"
      className={`lock-btn ${props.locked ? "on" : ""}`}
      title={props.locked ? props.what[0] : props.what[1]}
      onMouseDown={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={props.onToggle}
    >
      <LockIcon locked={props.locked} />
    </button>
  );
}

/** Width of `text` in `el`'s font (for fitting a column to its content). */
let measureCanvas: HTMLCanvasElement | null = null;
function textWidth(el: Element, text: string): number {
  measureCanvas ??= document.createElement("canvas");
  const ctx = measureCanvas.getContext("2d")!;
  ctx.font = getComputedStyle(el).font;
  return ctx.measureText(text).width;
}

/** Small number field for a planning default, shown in display units, stored in SI. Commits on
 *  Enter / blur (so a half-typed value never becomes the default) or a mouse-wheel tick while it
 *  has the focus, as the table's cells; only a real edit is saved (re-saving the rounded display,
 *  e.g. 328.1 ft for 100 m, would shift the stored value just by clicking in and out). */
function DefaultNumber(props: { value: number; factor: number; onChange: (si: number) => void; min?: number }) {
  return (
    <NumCell
      value={props.value * props.factor}
      decimals={1}
      wheelStep={1}
      wheelScaled
      className="default-num"
      validate={(v) => props.min === undefined || v >= props.min}
      onCommit={(v) => props.onChange(v / props.factor)}
    />
  );
}

/** Width of an element's inline content as laid out (text and chips), whatever its own width. */
function contentWidth(el: Element): number {
  const range = el.ownerDocument.createRange();
  range.selectNodeContents(el);
  return range.getBoundingClientRect().width;
}

/** Drag handle on a column header's right edge: drag to resize, double-click to fit content. */
function ColResizer(props: { onResize: (w: number) => void; onAutoFit: () => void }) {
  // `dir`: -1 right to left (Hebrew), where the handle is on the column's left edge.
  const drag = useRef<{ x: number; w: number; dir: number } | null>(null);
  return (
    <span
      className="col-resizer"
      title={t`Drag to resize · double-click to fit the content`}
      onPointerDown={(e) => {
        e.preventDefault();
        e.stopPropagation();
        e.currentTarget.setPointerCapture(e.pointerId);
        const dir = getComputedStyle(e.currentTarget).direction === "rtl" ? -1 : 1;
        drag.current = { x: e.clientX, w: e.currentTarget.parentElement!.getBoundingClientRect().width, dir };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (d) props.onResize(d.w + (e.clientX - d.x) * d.dir);
      }}
      onPointerUp={() => (drag.current = null)}
      onDoubleClick={(e) => {
        e.stopPropagation();
        props.onAutoFit();
      }}
    />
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
    if (!mapped.has(s) && v !== 0) out.push(t`P${s} = ${v} (not used by this command on this vehicle; kept as-is)`);
  }
  return out;
}

/** "Copy as UTM" and the like, in the position cells' menu. */
const copyAs = (format: string) => t`Copy as ${format}`;

/** The tooltip of a lockable column's header padlock. */
function headLockTitle(attr: LockAttr, all: boolean, n: number, total: number): string {
  if (all) {
    switch (attr) {
      case "pos":
        return t`Every position is locked: click to unlock them all`;
      case "alt":
        return t`Every altitude is locked: click to unlock them all`;
      case "dist":
        return t`Every distance is locked: click to unlock them all`;
      case "bearing":
        return t`Every bearing is locked: click to unlock them all`;
      default:
        return t`Every climb angle is locked: click to unlock them all`;
    }
  }
  if (n) {
    switch (attr) {
      case "pos":
        return t`Lock every position (${n} of ${total} locked)`;
      case "alt":
        return t`Lock every altitude (${n} of ${total} locked)`;
      case "dist":
        return t`Lock every distance (${n} of ${total} locked)`;
      case "bearing":
        return t`Lock every bearing (${n} of ${total} locked)`;
      default:
        return t`Lock every climb angle (${n} of ${total} locked)`;
    }
  }
  switch (attr) {
    case "pos":
      return t`Lock every position`;
    case "alt":
      return t`Lock every altitude`;
    case "dist":
      return t`Lock every distance`;
    case "bearing":
      return t`Lock every bearing`;
    default:
      return t`Lock every climb angle`;
  }
}

/** The Mission panel (module id "waypoints"): the table of the list being edited with its vehicle,
 *  file and editing controls and a summary, the overlay list, or the surveys. */
export function WaypointTablePanel() {
  const mode = usePlanMode();
  return mode === "overlay" ? <OverlayListPanel /> : mode === "survey" ? <SurveyPanel /> : mode === "gcs" ? <GcsPanel /> : <ListTable />;
}

function ListTable() {
  // The list being edited: mission, fence or rally points (PlanModeSwitch).
  const dragging = useStore(pointDragStore);
  const plan = useThrottledStore(activePlanStore, dragging ? TABLE_DRAG_MS : TABLE_MS);
  const mode = usePlanMode() as MissionKind; // never "overlay" / "survey" / "gcs" here (see WaypointTablePanel)
  const isMission = mode === "mission";
  const isFence = mode === "fence";
  /** Altitude and frame columns: the mission and rally points have them, fence points don't. */
  const altCols = !isFence;
  const catalog = useStore(catalogStore);
  const { family } = usePlanFamily();
  const units = useUnits();
  const fallbacks = useFallbackValues(family);
  /** DMS / UTM / MGRS: one "pos" column instead of Lat and Lon. */
  const coords = useCoordFormat();
  const grid = coords !== "dd";
  const posLabel = FORMAT_LABEL[coords];
  /** Right-click menu of a row's position cells, and a row being entered in a chosen format. */
  /** `edit`: Cut / Copy / Paste / Select all for the field right-clicked (the menu's first items). */
  const [posMenu, setPosMenu] = useState<{ x: number; y: number; key: RowKey; lat: number; lon: number; edit: EditAction[] } | null>(null);
  const [editAs, setEditAs] = useState<{ key: RowKey; format: CoordFormat } | null>(null);
  const [raw, setRaw] = usePanelSetting("plan.rawParams", false);
  // The web planner on a phone: the toolbar shows its everyday groups (mode, files, undo / redo);
  // the rest (vehicle type, Raw, row tools, defaults) opens with "More".
  const [moreTools, setMoreTools] = useState(false);
  // Defaults for new waypoints / commands (Mission Planner's WP Radius and Default Alt); existing
  // items are never changed by them.
  const [defaultAlt, setDefaultAlt] = useDefaultAlt();
  const [defaultFrame, setDefaultFrame] = useDefaultFrame();
  const [defaultWpRadius, setDefaultWpRadius] = useDefaultWpRadius();
  const [defaultFenceRadius, setDefaultFenceRadius] = useDefaultFenceRadius();
  /** Widths the user dragged columns to (px), by column key ("lat", field id, "P1"…). Columns
   *  not listed here fit their content (fitWidths), re-measured as the mission changes. */
  const [colWidths, setColWidths] = usePanelSetting<Record<string, number>>("plan.colWidths", {});
  const [fitWidths, setFitWidths] = useState<Record<string, number>>({});
  const tableRef = useRef<HTMLTableElement>(null);
  // On a phone # and Command stay pinned while the table scrolls sideways (web/phone.css): Command
  // starts where # ends (--idx-w), kept up as # is resized or hidden (the table's width changes).
  // The table first shows once the command list has loaded.
  const hasCatalog = catalog !== null;
  useEffect(() => {
    const table = tableRef.current;
    if (!PHONE || !hasCatalog || !table) return;
    const measure = () => {
      const w = table.querySelector<HTMLElement>('th[data-col="idx"]')?.offsetWidth ?? 0;
      table.style.setProperty("--idx-w", `${w}px`);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(table);
    return () => ro.disconnect();
  }, [hasCatalog]);
  const clampW = (w: number) => Math.round(Math.min(600, Math.max(28, w)));
  const setColWidth = (key: string, w: number) => setColWidths({ ...colWidths, [key]: clampW(w) });
  const widthOf = (key: string): number | undefined => colWidths[key] ?? fitWidths[key];
  /** Width style for a column's header and cells. */
  const sized = (key: string): React.CSSProperties | undefined => {
    const w = widthOf(key);
    return w ? { width: w, minWidth: w, maxWidth: w } : undefined;
  };
  /** Double-click on a column edge: drop the dragged width, so it fits its content again. */
  const autoFit = (key: string) => {
    const { [key]: _dropped, ...rest } = colWidths;
    setColWidths(rest);
  };
  // Fit every column the user hasn't dragged, shortly after the table's content changes
  // (debounced: dragging a waypoint on the map changes it many times a second). Keyed on the
  // content, not on every render: with a vehicle connected the table re-renders with telemetry,
  // which would keep restarting the timer so it never fired.
  useEffect(() => {
    if (dragging) return; // once it ends
    const t = window.setTimeout(() => {
      const table = tableRef.current;
      if (!table) return;
      const next: Record<string, number> = {};
      for (const th of table.querySelectorAll<HTMLElement>("th[data-col]")) {
        const key = th.dataset.col!;
        const w = fitWidth(key);
        if (w) next[key] = clampW(w);
      }
      setFitWidths((prev) => {
        const keys = Object.keys(next);
        return keys.length === Object.keys(prev).length && keys.every((k) => prev[k] === next[k]) ? prev : next;
      });
    }, 150);
    return () => window.clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plan.items, plan.home, units, coords, raw, colWidths, catalog, family, mode, dragging]);
  /** Width that fits a column's widest content: its header or any row's value. */
  const fitWidth = (key: string): number | null => {
    const table = tableRef.current;
    if (!table) return null;
    let need = 0;
    const label = table.querySelector<HTMLElement>(`th[data-col="${key}"] .th-label`);
    const headSelect = label?.querySelector("select");
    if (label && headSelect) {
      // "Frame [Rel ▾]": the text before the drop-down plus the drop-down itself.
      const text = label.firstChild?.textContent ?? "";
      need = textWidth(label, text) + textWidth(headSelect, headSelect.selectedOptions[0]?.text ?? "") + 30 + 6 + 8 + 6;
    } else if (label) {
      // th padding + handle, and the whole-column padlock before the name (15 px + 2 px margin)
      need = textWidth(label, label.textContent ?? "") + 6 + 8 + 6 + (label.querySelector(".head-lock") ? 17 : 0);
    }
    for (const td of table.querySelectorAll<HTMLElement>(`td[data-col="${key}"]`)) {
      const input = td.querySelector("input");
      const select = td.querySelector("select");
      let w: number;
      if (input) {
        // input padding + border, the cell's own padding, and a lock button beside it
        const cs = getComputedStyle(td);
        const pad = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
        w = textWidth(input, input.value) + 8 + 2 + pad + (td.querySelector(".lock-btn") ? 16 : 0);
      } else if (select)
        w = textWidth(select, select.selectedOptions[0]?.text ?? "") + 30 + 6; // + arrow
      // Plain text, or text plus a chip (the "+n" badge): measure the laid-out content itself
      // (covers the chip's padding; independent of the cell's current width).
      else {
        const cs = getComputedStyle(td);
        const pad = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight);
        // A leg cell's box fills the cell (absolutely placed): measured itself it is the column's
        // current width, and the column would grow at every refit. Its text, plus the box's insets,
        // padding and border.
        const box = td.querySelector<HTMLElement>(".leg-val");
        const inner = box ?? td;
        let extra = 0;
        if (box) {
          const bs = getComputedStyle(box);
          extra = [bs.left, bs.right, bs.paddingLeft, bs.paddingRight, bs.borderLeftWidth, bs.borderRightWidth].reduce((s, v) => s + (parseFloat(v) || 0), 0);
        }
        w = Math.max(textWidth(inner, inner.textContent ?? ""), contentWidth(inner)) + extra + pad + 1;
      }
      need = Math.max(need, w);
    }
    return need > 0 ? Math.ceil(need) + 2 : null;
  };
  /** A column header with a resize handle (drag) and fit-to-content (double-click); a lockable
   *  mission column has its whole-column padlock before the name. */
  const th = (key: string, label: React.ReactNode, cls = "num", title?: string) => (
    <th key={key} className={`${cls} resizable`} title={title} data-col={key} style={sized(key)}>
      <span className="th-label">
        {headLock(key)}
        {label}
      </span>
      <ColResizer onResize={(w) => setColWidth(key, w)} onAutoFit={() => autoFit(key)} />
    </th>
  );
  /** Attributes for a body cell in column `key` (width when the user has sized the column). */
  const cell = (key: string, cls = "") => ({
    "data-col": key,
    style: sized(key),
    className: `${cls} ${widthOf(key) ? "sized" : ""}`.trim() || undefined,
  });
  /** The frame every altitude-bearing item uses, or null when they differ ("Mixed"). */
  const frames = new Set(plan.items.filter(hasAltitude).map((it) => it.frame));
  const commonFrame = frames.size === 1 ? [...frames][0] : null;
  const rowRefs = useRef(new Map<number, HTMLTableRowElement>());
  const scrollRef = useRef<HTMLDivElement>(null);
  /** While a waypoint is dragged on the map: the rows in view (none until the browser has said). */
  const inView = useRef(new Set<Element>());
  /** While a waypoint is dragged: what watches the rows (a row made during the drag is added). */
  const viewObserver = useRef<IntersectionObserver | null>(null);
  /** Draws the table again: rows held out of view came into it. */
  const [, showRows] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const root = scrollRef.current;
    if (!dragging || !root) return;
    const seen = inView.current;
    let timer: number | undefined;
    const io = new IntersectionObserver(
      (es) => {
        let entered = false;
        for (const e of es) {
          if (!e.isIntersecting) seen.delete(e.target);
          else if (!seen.has(e.target)) {
            seen.add(e.target);
            entered = true;
          }
        }
        // A held row scrolled into view shows its values even while the drag pauses: drawn again
        // at the pace the table follows the drag.
        if (entered && timer === undefined)
          timer = window.setTimeout(() => {
            timer = undefined;
            showRows();
          }, TABLE_DRAG_MS);
      },
      { root },
    );
    viewObserver.current = io;
    rowRefs.current.forEach((tr) => io.observe(tr));
    return () => {
      io.disconnect();
      viewObserver.current = null;
      window.clearTimeout(timer);
      seen.clear();
    };
  }, [dragging]);
  const selection = useMemo(() => new Set(selectedUids(plan)), [plan]);
  /** Selected rows as the table shows them (a survey's block is one). */
  const selRows = useMemo(() => listRows(plan.items).filter((r) => selection.has(r[0].uid)).length, [plan.items, selection]);
  /** Item `i` is a survey row after the first of its block (shown in that one row). */
  const inBlock = (i: number) => {
    const g = plan.items[i]?.survey;
    return g !== undefined && i > 0 && plan.items[i - 1].survey === g;
  };
  /** Rows being dragged by their number, and the list position they would drop before. */
  const [drag, setDrag] = useState<{ uids: Set<number>; to: number } | null>(null);
  const dragStart = useRef<{ y: number; uid: number; uids: number[]; moved: boolean } | null>(null);
  const itemsRef = useRef(plan.items);
  itemsRef.current = plan.items;
  /** List position a drop at `clientY` puts the rows before (items.length: the end). */
  const dropIndex = (clientY: number) => {
    const items = itemsRef.current;
    for (let i = 0; i < items.length; i++) {
      const r = rowRefs.current.get(items[i].uid)?.getBoundingClientRect();
      if (r && clientY < r.top + r.height / 2) return i;
    }
    return items.length;
  };
  /** The # cell is the drag handle. Ctrl / Shift clicks on it select, like anywhere on the row. */
  const dragHandle = (uid: number) => ({
    onPointerDown: (e: React.PointerEvent<HTMLElement>) => {
      if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey) return;
      e.preventDefault(); // no text selection while dragging (and no row mousedown: handled here)
      (e.currentTarget.ownerDocument.activeElement as HTMLElement | null)?.blur?.(); // commit a cell being edited
      e.currentTarget.setPointerCapture(e.pointerId);
      const sel = selectedUids(activePlanStore.get());
      // A selected row takes the whole selection along; another row goes alone (and is selected).
      if (!sel.includes(uid)) select(uid);
      dragStart.current = { y: e.clientY, uid, uids: sel.includes(uid) ? sel : [uid], moved: false };
    },
    onPointerMove: (e: React.PointerEvent<HTMLElement>) => {
      const d = dragStart.current;
      if (!d || (!d.moved && Math.abs(e.clientY - d.y) < 4)) return;
      d.moved = true;
      // Scroll when dragging near the top or bottom of the table.
      const sc = scrollRef.current;
      if (sc) {
        const r = sc.getBoundingClientRect();
        if (e.clientY < r.top + 40) sc.scrollTop -= 12;
        else if (e.clientY > r.bottom - 20) sc.scrollTop += 12;
      }
      setDrag({ uids: new Set(d.uids), to: dropIndex(e.clientY) });
    },
    onPointerUp: (e: React.PointerEvent<HTMLElement>) => {
      const d = dragStart.current;
      dragStart.current = null;
      setDrag(null);
      if (!d) return;
      if (d.moved) moveItems(d.uids, dropIndex(e.clientY));
      else select(d.uid); // a click on a selected row's number: just that row
    },
    onPointerCancel: () => {
      dragStart.current = null;
      setDrag(null);
    },
  });
  /** Cells edited together: Shift / Ctrl+click on an editable cell selects rows as anywhere on the
   *  row, and marks the cell's column in the selected rows; a value typed or picked in a marked
   *  cell goes to all of them (the wheel steps each by the same amount), as one undo step. `sel`:
   *  the selection it was made with; changed any other way (a plain click elsewhere, the map, an
   *  undo), it ends. */
  const [multi, setMulti] = useState<{ col: string; sel: string } | null>(null);
  const selKey = useMemo(() => selectedUids(plan).join(","), [plan]);
  const multiRef = useRef(multi);
  multiRef.current = multi;
  useEffect(() => {
    // Against the selection as it is now: the table's copy lags (throttled), and a click right
    // after another would look like a change made elsewhere.
    if (multiRef.current && multiRef.current.sel !== selectedUids(activePlanStore.get()).join(",")) setMulti(null);
  }, [selKey]);
  const multiCol = multi && selection.size > 1 ? multi.col : null;
  /** The text being typed in one of the cells edited together: the others show it as it is typed. */
  const [multiDraft, setMultiDraft] = useState<string | null>(null);
  useEffect(() => setMultiDraft(null), [multiCol]);
  /** The cell of row `it` in column `col` is one of those edited together. */
  const inMulti = (it: PlanItem, col: string) => multiCol === col && selection.has(it.uid) && it.survey === undefined;
  /** Columns whose cells can be edited together: Command, the parameters, Alt and Frame. */
  const multiColumn = (col: string) =>
    col === "command" || col === "alt" || col === "frame" || /^P[1-4]$/.test(col) || (fields.some((f) => f.id === col) && !AUTO_FIELDS.has(col));
  /** The editable column under a mouse event in a row (null: none, or a cell with nothing to edit). */
  const multiColAt = (e: React.MouseEvent): string | null => {
    const td = (e.target as HTMLElement).closest<HTMLElement>("td[data-col]");
    const col = td?.dataset.col;
    return td && col && multiColumn(col) && td.querySelector("input, select") ? col : null;
  };
  /** Row `it` has an editable cell in column `col` (Alt and Frame: items with an altitude; a
   *  parameter: commands that use it). */
  const colApplies = (col: string, it: PlanItem) => {
    if (it.survey !== undefined) return false;
    if (col === "alt" || col === "frame") return hasAltitude(it);
    if (col === "command" || /^P[1-4]$/.test(col)) return true;
    return !AUTO_FIELDS.has(col) && !!mapping(it.command, col, family);
  };
  /** Row `it`'s value in a number column, as shown (for the wheel's step on every cell). */
  const colValue = (col: string, it: PlanItem): number =>
    col === "alt"
      ? it.z * altFactor
      : /^P[1-4]$/.test(col)
        ? it[slotKey(Number(col[1]) as 1 | 2 | 3 | 4)]
        : fieldToDisplay(col, getField(it, col, family) ?? 0, units);
  /** Set one row's cell in column `col` to `v` (as shown). False: refused. */
  const setCol = (col: string, it: PlanItem, v: number, record: boolean): boolean | void => {
    const edit = (fn: (x: MissionItem) => MissionItem) => updateItem(it.uid, fn, record);
    if (col === "alt") {
      if (isMission && (commandDef(it.command)?.hasLocation ?? true)) return editPoint(it.uid, { alt: v / altFactor }, record);
      return edit((x) => ({ ...x, z: v / altFactor }));
    }
    if (col === "frame") return edit((x) => ({ ...x, frame: v }));
    // Fence: changing a corner's type changes its whole polygon (see setFenceType).
    if (col === "command") return isFence ? setFenceType(it.uid, v, changeCommand, record) : edit((x) => withCreationDefaults(changeCommand(x, v)));
    if (/^P[1-4]$/.test(col)) return edit((x) => ({ ...x, [slotKey(Number(col[1]) as 1 | 2 | 3 | 4)]: v }));
    return edit((x) => setField(x, col, fieldFromDisplay(col, v, units), family));
  };
  /** A cell's edit: that row's, or, in cells edited together, every marked one's (one undo step;
   *  a wheel tick, `from` set: each steps by the same amount). Refused only if this row's is. */
  const commitCol = (col: string, it: PlanItem, v: number, continuing = false, from?: number): boolean | void => {
    if (!inMulti(it, col)) return setCol(col, it, v, !continuing);
    const rows = activePlanStore.get().items.filter((x) => selection.has(x.uid) && colApplies(col, x));
    let record = !continuing;
    let ok: boolean | void = true;
    for (const uid of rows.map((x) => x.uid)) {
      // As it is now: an altitude solved round locks may have moved it.
      const row = activePlanStore.get().items.find((x) => x.uid === uid);
      if (!row) continue;
      const value = from === undefined ? v : Number((colValue(col, row) + v - from).toFixed(10));
      const r = setCol(col, row, value, record);
      if (r !== false) record = false; // the first change made is the undo step
      if (uid === it.uid) ok = r;
    }
    return ok;
  };
  /** Row mousedown: plain click selects the row, Ctrl adds / removes it, Shift selects a range. */
  const rowMouseDown = (e: React.MouseEvent, uid: number) => {
    // A leg box belongs to two rows, not to the one it is drawn in: clicking it selects both.
    const legBox = (e.target as HTMLElement).closest<HTMLElement>(".leg-val");
    if (legBox) {
      if (e.button === 0) selectLeg(Number(legBox.dataset.leg), e.ctrlKey || e.metaKey || e.shiftKey);
      return;
    }
    setHomeLeg(null);
    if (e.button !== 0) {
      if (!live.current.selection.has(uid)) select(uid); // right-click on a row outside the selection
    } else if (e.ctrlKey || e.metaKey || e.shiftKey) {
      e.preventDefault(); // don't start editing the cell clicked, or select text
      if (e.shiftKey) selectRange(uid, e.ctrlKey || e.metaKey);
      else toggleSelect(uid);
      const col = multiColAt(e);
      setMulti(col ? { col, sel: selectedUids(activePlanStore.get()).join(",") } : null);
    } else {
      const { multiCol, selection } = live.current;
      if (!(multiCol && selection.has(uid) && multiColAt(e) === multiCol)) select(uid);
    }
    // (A plain click into a cell edited together keeps the selection, to edit them.)
  };

  useEffect(() => {
    loadCatalog().catch(() => {});
  }, []);

  // Scroll the selected row into view (e.g. after clicking a marker on the map).
  useEffect(() => {
    if (plan.selected === null) return;
    // A survey's row is under its first item's uid.
    const it = plan.items.find((x) => x.uid === plan.selected);
    const first = it?.survey === undefined ? it : plan.items.find((x) => x.survey === it.survey);
    if (first) rowRefs.current.get(first.uid)?.scrollIntoView({ block: "nearest" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plan.selected]);

  // Only the columns this list's commands use (the fence has Vertices, the mission has Turns…).
  const fields = useMemo(() => {
    const used = fieldsUsedBy(mode);
    return (catalog?.fields ?? []).filter((f) => used.has(f.id));
  }, [catalog, mode]);
  // A parameter column shows only while some item in the list uses it (its command maps a slot to
  // it on this vehicle type), so there is nothing to choose.
  const visibleFields = useMemo(() => fields.filter((f) => plan.items.some((it) => mapping(it.command, f.id, family))), [fields, plan.items, family]);
  const visibleSet = useMemo(() => new Set(visibleFields.map((f) => f.id)), [visibleFields]);
  // The plane's climb / descent limits (the autopilot's parameters, once read): a steeper leg's
  // Angle is marked until it is fixed.
  const params = useStore(paramStore);
  const limits = useMemo(() => (params.component === null ? climbLimits(family, (n) => params.byName.get(n)?.value) : null), [params, family]);
  const legs = useMemo(() => (isMission ? legDistances(plan.home, plan.items) : []), [plan.home, plan.items, isMission]);
  /** Every leg and loiter circle against the ground (mission/groundCheck.ts, as the PLAN map
   *  marks it): legs with a Terrain end (their slope over the ground) and the clearance of each
   *  straight leg and loiter circle, by the row they go to (a DO_JUMP's: its row). */
  const rallyPlan = useThrottledStore(rallyStore, 100);
  const { legs: terrainLegs, marks: groundMarkMap } = useGroundCheck(plan.home, plan.items, family, firstSeq(), isMission, rallyPlan.items);
  /** The connected vehicle's terrain system is off (mission/terrainOff.ts): Terrain waypoints marked. */
  const terrainOff = useStore(terrainOffStore);
  /** Where a copter's spline path stops for a frame change (as the map's markers note it). */
  const splineStopAt = useMemo(
    () => (isMission ? splineStops(missionPath(plan.home, plan.items), plan.items, family === COPTER) : new Set<number>()),
    [plan.home, plan.items, family, isMission],
  );
  /** For each item, the bearing and climb angle of the leg to it from the previous waypoint, and
   *  that waypoint's row. */
  const { arriving, legFrom, departing, legName } = useMemo(() => {
    const ahead = nextLegs(isMission ? plan.home : null, isMission ? plan.items : []);
    let prev = ahead.home;
    let prevKey: RowKey | null = isMission && ahead.home ? "home" : null;
    const legFrom: (RowKey | null)[] = [];
    const arriving = plan.items.map((it, i) => {
      legFrom.push(null);
      if (!isMission || !isPositional(it)) return null;
      const leg = prev;
      legFrom[i] = prevKey;
      prev = ahead.items[i];
      prevKey = it.uid;
      return leg;
    });
    /** The leg leaving each waypoint (the index of the row it goes to). */
    const departing = new Map<RowKey, number>();
    legFrom.forEach((from, i) => from !== null && departing.set(from, i));
    /** "3 → 4": the leg's two waypoints as the # column numbers them (H = home). */
    const rowNo = new Map<RowKey, string>([["home", "H"]]);
    plan.items.forEach((it, i) => rowNo.set(it.uid, String(i + 1)));
    const legName = legFrom.map((from, i) => (from === null ? null : `${rowNo.get(from)} → ${i + 1}`));
    return { arriving, legFrom, departing, legName };
  }, [plan.home, plan.items, isMission]);
  // Linked highlights between the two halves of the table, driven by the selection: clicking a
  // leg selects its two waypoints; one waypoint selected lights its two legs (in and out), several
  // light the legs between them; these are green and stay while the mouse moves. Hovering
  // previews in gray: a waypoint row lights its legs, a leg outlines its two waypoints. Legs are
  // named by the index of the row they go to.
  const [legHover, setLegHover] = useState<number | null>(null);
  const [legFocus, setLegFocus] = useState<number | null>(null);
  const [rowHover, setRowHover] = useState<RowKey | null>(null);
  /** The home leg's box last clicked (its index), until a row is clicked. */
  const [homeLeg, setHomeLeg] = useState<number | null>(null);
  const legEnds = new Set<RowKey>();
  if (legHover !== null && plan.items[legHover] && legFrom[legHover] != null) legEnds.add(plan.items[legHover].uid).add(legFrom[legHover]!);
  /** Legs lit green (selected) and gray (hovered, not selected). */
  const selLegs = new Set<number>();
  const hovLegs = new Set<number>();
  const legsOf = (key: RowKey, into: Set<number>) => {
    const i = key === "home" ? -1 : plan.items.findIndex((it) => it.uid === key);
    if (i >= 0 && legFrom[i] != null) into.add(i);
    const out = departing.get(key);
    if (out !== undefined) into.add(out);
  };
  // The home leg clicked: home isn't selectable, so its one waypoint is selected, but the leg is
  // what was picked, not that waypoint's two legs.
  const homePicked = homeLeg !== null && selection.size === 1 && legFrom[homeLeg] === "home" && selection.has(plan.items[homeLeg]?.uid);
  if (legFocus !== null)
    selLegs.add(legFocus); // the leg being edited (its waypoints are selected)
  else if (homePicked) selLegs.add(homeLeg);
  else if (selection.size === 1) legsOf([...selection][0], selLegs);
  else if (selection.size > 1) {
    legFrom.forEach((from, i) => {
      if (from !== null && from !== "home" && selection.has(from) && selection.has(plan.items[i].uid)) selLegs.add(i);
    });
  }
  if (legHover !== null) hovLegs.add(legHover);
  else if (rowHover !== null) legsOf(rowHover, hovLegs);
  /** Hovered legs, selected ones too: their gray lines show under the green (the arm the
   *  selection doesn't draw, e.g. from a hovered row to a leg lit from the selected row). */
  const hovLines = [...hovLegs];
  for (const l of selLegs) hovLegs.delete(l);
  /** Connector lines in the gap between the halves, from a lit leg's two waypoint rows to its box
   *  (drawn on the line above row `t`), per row (-1 = home). Each cell is 18 × 100 units,
   *  stretched to the row. Rows between the two (DO_ commands) carry the upper arm down. Lit
   *  from one waypoint (`anchor`: one row selected or hovered), only that row's arms, unless it is
   *  the lower end of a leg round DO_ rows; a leg, both. */
  const gapLines = new Map<number, { d: string; lit: boolean }[]>();
  const addGap = (r: number, d: string, lit: boolean) => gapLines.set(r, [...(gapLines.get(r) ?? []), { d, lit }]);
  const drawLeg = (t: number, lit: boolean, anchor: RowKey | null) => {
    // A survey's own legs are inside its one row: no connector.
    if (inBlock(t)) return;
    const from = legFrom[t];
    const f = from === "home" ? -1 : from == null ? -2 : plan.items.findIndex((it) => it.uid === from);
    if (f < -1 || f >= t) return;
    // A leg round DO_ rows lit from its lower end is drawn whole: that end's arm alone is a stub
    // (the box sits right above it). From its upper end, that end's arm already runs to the box.
    if (f !== t - 1 && anchor === plan.items[t].uid) anchor = null;
    if (anchor === null || anchor === plan.items[t].uid) addGap(t, "M0 50 L18 0", lit);
    if (anchor !== null && anchor !== from) return;
    if (f === t - 1) return addGap(f, "M0 50 L18 100", lit);
    addGap(f, "M0 50 L9 100", lit);
    for (let r = f + 1; r < t - 1; r++) addGap(r, "M9 0 L9 100", lit);
    addGap(t - 1, "M9 0 L9 50 L18 100", lit);
  };
  const selAnchor = legFocus === null && !homePicked && selection.size === 1 ? [...selection][0] : null;
  const hovAnchor = legHover === null ? rowHover : null;
  for (const l of hovLines) drawLeg(l, false, hovAnchor);
  for (const l of selLegs) drawLeg(l, true, selAnchor); // on top of the gray ones
  /** `last`: a survey's row draws the connectors of all its items (r..last) in one cell. */
  const legGap = (r: number, last = r) => {
    const lines = last === r ? gapLines.get(r) : Array.from({ length: last - r + 1 }, (_, k) => gapLines.get(r + k) ?? []).flat();
    return (
      <td className="leg-gap">
        {lines && (
          <svg className="leg-links" viewBox="0 0 18 100" preserveAspectRatio="none" aria-hidden>
            {lines.map((l, k) => (
              <path key={k} d={l.d} className={l.lit ? "lit" : "hov"} vectorEffect="non-scaling-stroke" />
            ))}
          </svg>
        )}
      </td>
    );
  };
  /** What the rows' event handlers need of the latest render (a row keeps its handlers until
   *  something it shows changes: TableRow). */
  const live = useRef({ selection, legFrom, items: plan.items, multiCol, commitCol });
  live.current = { selection, legFrom, items: plan.items, multiCol, commitCol };
  /** Clicking a leg selects its two waypoints (Ctrl / Shift: added to the selection). */
  const selectLeg = (i: number, add: boolean) => {
    const { legFrom, items } = live.current;
    const from = legFrom[i];
    setHomeLeg(from === "home" && !add ? i : null);
    const ends = [...(from !== null && from !== "home" ? [from] : []), items[i].uid];
    selectMany(ends, add);
  };
  // The map lights the same legs.
  const litKey = `${[...selLegs].sort((x, y) => x - y)}|${[...hovLegs].sort((x, y) => x - y)}`;
  useEffect(() => {
    if (!isMission) return;
    const [sel, hov] = litKey.split("|").map((k) => (k ? k.split(",").map(Number) : []));
    litLegsStore.set({ selected: sel, hovered: hov });
    return () => litLegsStore.set({ selected: [], hovered: [] });
  }, [litKey, isMission]);
  /** Row hover, for the waypoint half only (left of the leg columns). */
  const rowHoverProps = (key: RowKey) => ({
    onMouseOver: (e: React.MouseEvent) => setRowHover((e.target as HTMLElement).closest("td.leg") ? null : key),
    onMouseLeave: () => setRowHover(null),
  });
  /** Fence polygons numbered in list order, with their corner counts (for the Polygon column). */
  const polygons = useMemo(() => {
    const out = new Map<number, { n: number; corners: number }>();
    if (isFence)
      for (const it of plan.items)
        if (isVertex(it) && it.poly !== undefined) {
          const p = out.get(it.poly) ?? { n: out.size + 1, corners: 0 };
          p.corners++;
          out.set(it.poly, p);
        }
    return out;
  }, [plan.items, isFence]);

  // Columns besides the parameter ones: shown when something in them is needed. #, Command, Alt
  // and Frame always; the position as Lat + Lon or one DMS / UTM / MGRS column; the leg columns
  // only along a mission path with a leg (Angle: one whose climb angle can be worked out).
  const anyLeg = isMission && arriving.some((l) => l !== null);
  const anyAoc = isMission && arriving.some((l) => l?.aoc != null || l?.terrain);
  const show = (key: string) => {
    if (key === "lat" || key === "lon") return !grid;
    if (key === "pos") return grid;
    if (key === "dist" || key === "bearing") return anyLeg;
    if (key === "aoc") return anyAoc;
    return true;
  };
  /** A column header's right-click menu (`key`: the column's data-col). */
  const [colMenu, setColMenu] = useState<{ x: number; y: number; key: string } | null>(null);

  /** Lock toggle for `attr` on row `key`; on a selected row it locks / unlocks every selected row. */
  const lockFor = (key: RowKey, attr: LockAttr, locks: readonly LockAttr[], what: LockTitles) => {
    const on = locks.includes(attr);
    const toggle = () => {
      const { selection } = live.current;
      setLock(key !== "home" && selection.has(key) ? [...selection] : [key], attr, !on);
    };
    return <LockBtn locked={on} what={what} onToggle={toggle} />;
  };
  /** A number cell with its lock (mission rows). */
  const locked = (input: React.ReactNode, key: RowKey, attr: LockAttr, locks: readonly LockAttr[], what: LockTitles) => (
    <div className={`lock-cell ${locks.includes(attr) ? "is-locked" : ""}`}>
      {lockFor(key, attr, locks, what)}
      {input}
    </div>
  );
  /** The row's position cells: Lat and Lon (degrees) or one UTM / MGRS cell, or, while the row is
   *  being entered in a format chosen from the right-click menu, one cell in that format. */
  const posCells = (
    key: RowKey,
    lat: number,
    lon: number,
    hasLoc: boolean,
    /** Only what was edited (a Lat or Lon cell: that one; the rest from the store as it is now,
     *  not this render's). `record` false: a mouse-wheel tick right after another (one undo step). */
    commit: (pos: { lat?: number; lon?: number }, record?: boolean) => boolean | void,
    wrap: (input: React.ReactNode) => React.ReactNode = (x) => x,
  ) => {
    const cols = ["lat", "lon", "pos"].filter(show);
    if (!cols.length) return null;
    const onContextMenu = (e: React.MouseEvent) => {
      if (!hasLoc) return;
      e.preventDefault();
      // Desktop only, like the edit menu (main.tsx): in a browser its own menu and clipboard rules apply.
      const field = WEB ? null : editableField(e.target);
      const edit = field ? editActions(field) : [];
      setPosMenu({
        x: e.clientX,
        y: e.clientY,
        key,
        lat,
        lon,
        edit,
      });
    };
    if (!hasLoc)
      return cols.map((c) => (
        <td key={c} {...cell(c, "na")}>
          –
        </td>
      ));
    if (editAs?.key === key) {
      return (
        <td key="edit-as" colSpan={cols.length} onContextMenu={onContextMenu}>
          {wrap(
            <PosCell lat={lat} lon={lon} format={editAs.format} autoEdit onCommit={(la, lo) => commit({ lat: la, lon: lo })} onDone={() => setEditAs(null)} />,
          )}
        </td>
      );
    }
    return cols.map((c) => (
      <td key={c} {...cell(c)} onContextMenu={onContextMenu}>
        {wrap(
          c === "pos" ? (
            <PosCell lat={lat} lon={lon} format={coords} onCommit={(la, lo) => commit({ lat: la, lon: lo })} />
          ) : c === "lat" ? (
            <NumCell
              value={lat}
              decimals={7}
              wheelStep={POS_WHEEL_DEG}
              validate={(v) => Math.abs(v) <= 90}
              onCommit={(v, continuing) => commit({ lat: v }, !continuing)}
              title={t`Right-click to enter or copy the position as DMS, UTM or MGRS`}
            />
          ) : (
            <NumCell
              value={lon}
              decimals={7}
              wheelStep={POS_WHEEL_DEG}
              validate={(v) => Math.abs(v) <= 180}
              onCommit={(v, continuing) => commit({ lon: v }, !continuing)}
              title={t`Right-click to enter or copy the position as DMS, UTM or MGRS`}
            />
          ),
        )}
      </td>
    ));
  };
  const fmtLen = (q: "dist" | "alt", m: number) => `${convert(q, m, units).toFixed(0)} ${unit(q, units).label}`;
  /** A cell marked yellow (caution) or red (into the ground), with why. */
  type Mark = Pick<GroundMark, "level" | "text">;
  /** The Angle of a leg with a Terrain end, read-only (it can't be set or locked): the slope flown
   *  over the ground (MCS assumes terrain data on board), or with the plane's TERRAIN_ENABLE 0 the
   *  straight leg above home. Marked when steeper than the vehicle can fly; its ground check is on
   *  the waypoint's Alt (groundMarks). */
  const terrainAngle = (ter: TerrainLegState | undefined, sloped: boolean): { text: string; title: string; faint: boolean; level: Level | null } => {
    const above = ter?.aboveHome ?? null;
    let value: number | null;
    let faint: boolean;
    let lines: string[];
    const marks: (Mark | null)[] = [];
    if (terrainOff?.plane) {
      value = above?.aoc ?? null;
      faint = false;
      lines = [terrainOff.text];
      if (!above) lines.push(t`Set home to work out its slope.`);
      if (sloped && above) {
        const steep = steepLeg(above.aoc, limits);
        marks.push(steep ? { level: "warn", text: steep } : null);
      }
    } else {
      const f = ter?.follow ?? null;
      // Its own leg's status (a row's later legs after a DO_JUMP may still be loading).
      const slope = ter?.slopeStatus ?? ter?.status;
      value = f?.aoc ?? null;
      faint = slope !== "ok";
      // To a Terrain waypoint the leg follows the ground; to an Absolute / Relative one it is flown
      // straight, from the height above the ground at the (Terrain) start.
      const how =
        ter?.follows === false ? t`Flown straight from the previous waypoint's height above the ground` : t`Follows the ground (with terrain data on board)`;
      const angle = f ? Math.abs(f.aoc).toFixed(1) : "";
      const stretch = fmtLen("dist", SLOPE_WINDOW_M);
      const up = f ? f.climb.toFixed(1) : "";
      const down = f ? f.descent.toFixed(1) : "";
      lines = [
        slope === "missing"
          ? t`${how}: no terrain data here, so its slope is unknown.`
          : !f
            ? t`${how}: looking up the terrain…`
            : ter?.follows === false
              ? f.aoc >= 0
                ? t`${how}: climbs ${angle}° from the previous waypoint. Can't be set or locked.`
                : t`${how}: descends ${angle}° from the previous waypoint. Can't be set or locked.`
              : f.aoc >= 0
                ? t`${how}: climbs ${angle}° from the previous waypoint; steepest over ${stretch}: ${up}° up, ${down}° down. Can't be set or locked.`
                : t`${how}: descends ${angle}° from the previous waypoint; steepest over ${stretch}: ${up}° up, ${down}° down. Can't be set or locked.`,
      ];
      const steep = sloped && slope === "ok" && f ? steepTerrainLeg(f.climb, f.descent, fmtLen("dist", SLOPE_WINDOW_M), limits) : null;
      marks.push(steep ? { level: "warn", text: steep } : null);
    }
    const shown = marks.filter((m): m is Mark => !!m);
    return {
      text: value === null ? "–" : (Math.abs(value) < 0.05 ? 0 : value).toFixed(1),
      title: [...shown.map((m) => m.text), ...lines].join(" "),
      faint,
      level: marksLevel(shown),
    };
  };
  /** terrainAngle of the leg to row `i`; null for a leg without a Terrain end. */
  const terrainAngleOf = (i: number) => (arriving[i]?.terrain ? terrainAngle(terrainLegs.get(i), legIsSloped(plan.items[i])) : null);
  /** A leg value typed in: solved (the waypoint at the leg's far end moves); false if refused. */
  const typeLeg = (key: RowKey, attr: LegAttr) => (v: number, continuing?: boolean) => editLeg(key, attr, v, !continuing);
  /** Leg columns (Dist, Bearing, Angle) for the leg *to* row `i` from the previous waypoint, drawn
   *  between the two rows as a nav log does (see .leg in styles.css). Editable, lockable. */
  const legCells = (i: number | "home", key: RowKey, locks: readonly LockAttr[]) => {
    const it = i === "home" ? null : plan.items[i];
    // A leg into or out of a survey is made from its settings: no padlock (planStore.legTouchesSurvey).
    const canLock = i === "home" || !legTouchesSurvey(plan.items, i);
    const lockable = (input: React.ReactNode, attr: LockAttr, what: LockTitles) => (canLock ? locked(input, key, attr, locks, what) : input);
    const dist = i === "home" ? null : legs[i];
    const leg = i === "home" ? null : arriving[i];
    // A row with no position (DO_ commands…) lies inside the leg round it: no line across it.
    const cls = it && !isPositional(it) ? "dist leg leg-through" : "dist leg";
    const at = (node: React.ReactNode, level: Level | null = null) => (
      <div
        className={`leg-val ${typeof i !== "number" ? "" : selLegs.has(i) ? "lit" : hovLegs.has(i) ? "hov" : ""}${level ? ` ${level}` : ""}`}
        data-leg={i}
        onMouseEnter={() => typeof i === "number" && setLegHover(i)}
        onMouseLeave={() => setLegHover(null)}
        onFocus={() => typeof i === "number" && setLegFocus(i)}
        onBlur={() => setLegFocus(null)}
      >
        {node}
      </div>
    );
    const name = i === "home" ? null : legName[i];
    const ter = i === "home" ? null : terrainAngleOf(i);
    /** Why this leg's Angle is marked: steeper than the vehicle can fly. */
    const steep = !it || !leg || leg.terrain || !legIsSloped(it) ? null : steepLeg(leg.aoc, limits);
    const marks: Mark[] = steep ? [{ level: "warn", text: steep }] : [];
    return (
      <>
        {isMission && <td className={`${cls} leg-name`}>{name && at(<span>{name}</span>)}</td>}
        {show("dist") && (
          <td {...cell("dist", cls)}>
            {dist !== null &&
              at(
                lockable(
                  <NumCell
                    value={convert("dist", dist, units)}
                    decimals={decimalsFor("dist", 2, units)}
                    wheelStep={10 ** -decimalsFor("dist", 0, units)}
                    wheelScaled
                    format={(v) => v.toFixed(decimalsFor("dist", 0, units))}
                    validate={(v) => v > 0}
                    title={t`Distance from the previous waypoint`}
                    onCommit={(v, continuing) => editLeg(key, "dist", toSI("dist", v, units), !continuing)}
                  />,
                  "dist",
                  [t`Locked: the distance from the previous waypoint`, t`Lock the distance from the previous waypoint`],
                ),
              )}
          </td>
        )}
        {show("bearing") && (
          <td {...cell("bearing", cls)}>
            {leg &&
              at(
                lockable(
                  <NumCell
                    value={leg.bearing}
                    decimals={2}
                    format={(v) => String(Math.round(v) % 360).padStart(3, "0")}
                    wheelStep={1}
                    wrap={360}
                    title={t`Bearing from the previous waypoint (° true)`}
                    onCommit={typeLeg(key, "bearing")}
                  />,
                  "bearing",
                  [t`Locked: the bearing from the previous waypoint`, t`Lock the bearing from the previous waypoint`],
                ),
              )}
          </td>
        )}
        {show("aoc") && (
          <td {...cell("aoc", cls)} title={leg && leg.aoc === null && !leg.terrain ? t`Can't compare these altitude frames` : undefined}>
            {!leg
              ? ""
              : ter
                ? at(
                    <span className={`terrain-angle${ter.faint ? " faint" : ""}`} title={ter.title}>
                      {ter.text}
                    </span>,
                    ter.level,
                  )
                : at(
                    leg.aoc === null
                      ? "–"
                      : lockable(
                          <NumCell
                            value={leg.aoc}
                            decimals={2}
                            format={(v) => (Math.abs(v) < 0.05 ? 0 : v).toFixed(1)}
                            wheelStep={0.1}
                            validate={(v) => Math.abs(v) < 89}
                            title={marks.length ? marks.map((m) => m.text).join(" ") : t`Climb angle from the previous waypoint (negative = descending)`}
                            onCommit={typeLeg(key, "aoc")}
                          />,
                          "aoc",
                          [t`Locked: the climb angle from the previous waypoint`, t`Lock the climb angle from the previous waypoint`],
                        ),
                    marksLevel(marks),
                  )}
          </td>
        )}
      </>
    );
  };
  const commands = useMemo(() => (catalog ? commandsFor(family, mode) : []), [catalog, family, mode]);
  /** Every row's Command drop-down lists the same options: made once and shared (the same
   *  elements), so the rows made again neither make nor compare them again (a third of a long
   *  mission's table). */
  const commandOptions = useMemo(
    () =>
      commands.map((c) => (
        <option key={c.id} value={c.id}>
          {c.name}
        </option>
      )),
    [commands],
  );
  const commandIds = useMemo(() => new Set(commands.map((c) => c.id)), [commands]);
  const altUnit = unit("alt", units).label;
  const altFactor = convert("alt", 1, units);
  /** The altitude cells' wheel step in each frame (altWheelStep; home counts as Absolute). */
  const altSteps = useMemo(() => {
    const byFrame = new Map<number, number[]>();
    const add = (frame: number, z: number) => byFrame.set(frame, [...(byFrame.get(frame) ?? []), z * altFactor]);
    if (isMission && plan.home && (plan.home.x !== 0 || plan.home.y !== 0)) add(0, plan.home.z);
    for (const it of plan.items) if (hasAltitude(it) && (it.x !== 0 || it.y !== 0)) add(it.frame, it.z);
    return new Map([...byFrame].map(([f, zs]) => [f, altWheelStep(zs)]));
  }, [plan.home, plan.items, altFactor, isMission]);
  /** Wheel props for an altitude cell in `frame`. */
  const altWheel = (frame: number) => {
    const step = altSteps.get(frame) ?? null;
    return step === null ? { wheelStep: 1, wheelScaled: true } : { wheelStep: step };
  };
  const distUnit = unit("dist", units).label;
  const shortUnit = unit("short", units).label;
  const shortFactor = convert("short", 1, units);

  /** A survey in the mission: one row for its whole block (items i..last), its path drawn on the
   *  map. Moved, selected and deleted as one; its settings are edited in Survey mode (Edit), or it
   *  is turned into plain rows (Decompose). */
  const surveyRow = (it: PlanItem, i: number) => {
    let last = i;
    while (last + 1 < plan.items.length && plan.items[last + 1].survey === it.survey) last++;
    const v = plan.surveys?.find((x) => x.id === it.survey);
    const block = plan.items.slice(i, last + 1);
    const wps = block.filter(isPositional).length;
    const cams = block.filter((x) => x.command === CAM_TRIGG_DIST).length;
    const st = v?.settings;
    const frame = ALT_FRAMES.find((f) => f.id === st?.frame);
    const surveyFrame = st?.frame ?? 0;
    // Terrain frame while the vehicle's terrain system is off: marked as on a waypoint row.
    const frameOff = !!terrainOff && st?.frame === FRAME_TERRAIN;
    const span = 1 + (raw ? SLOTS.length : visibleFields.length) + (grid ? 1 : 2);
    const dropCls = !drag ? "" : drag.to === i ? "drop-before" : drag.to === plan.items.length && last === plan.items.length - 1 ? "drop-after" : "";
    const pattern = !st
      ? ""
      : st.pattern === "lines"
        ? t({ message: "Lines", context: "survey pattern" })
        : st.pattern === "crosshatch"
          ? t({ message: "Crosshatch", context: "survey pattern" })
          : st.pattern === "zigzag"
            ? t({ message: "Zigzag", context: "survey pattern" })
            : st.pattern === "spiral"
              ? t({ message: "Spiral", context: "survey pattern" })
              : st.pattern === "sector"
                ? t({ message: "Sector", context: "survey pattern" })
                : st.pattern === "square"
                  ? t({ message: "Expanding square", context: "survey pattern" })
                  : st.pattern === "loops"
                    ? t({ message: "Loops", context: "survey pattern" })
                    : t`Concentric rings`;
    const firstItem = i + 1;
    const lastItem = last + 1;
    const surveyName = v?.name ?? t({ message: "Survey", context: "a survey in the mission" });
    /** Its legs against the ground (as each waypoint row's Alt shows them): the worst, on its Alt. */
    const ground = Array.from({ length: last - i + 1 }, (_, k) =>
      (groundMarkMap.get(i + k) ?? []).map((g) => {
        const item = i + k + 1;
        const text = g.text;
        return { ...g, text: t`Item ${item}: ${text}` };
      }),
    ).flat();
    const groundLevel = marksLevel(ground);
    const groundCls = groundLevel === "danger" ? "ground-danger" : groundLevel ? "ignored-value" : "";
    // The worst first, so a danger mark is never among the ones cut off.
    ground.sort((a, b) => Number(b.level === "danger") - Number(a.level === "danger"));
    const more = ground.length - 6;
    const groundText = ground.length ? [...ground.slice(0, 6).map((g) => g.text), ...(more > 0 ? [t`…and ${more} more`] : [])].join("\n") : null;
    return (
      <tr
        key={it.uid}
        ref={(el) => {
          if (el) rowRefs.current.set(it.uid, el);
          else rowRefs.current.delete(it.uid);
        }}
        className={`survey-row ${selection.has(it.uid) ? "selected" : ""} ${legEnds.has(it.uid) ? "leg-end" : ""} ${dropCls} ${drag?.uids.has(it.uid) ? "dragging" : ""}`}
        onMouseDown={(e) => rowMouseDown(e, it.uid)}
        {...rowHoverProps(it.uid)}
      >
        {show("idx") && (
          <td
            {...cell("idx", "idx drag-handle")}
            {...dragHandle(it.uid)}
            title={t`Items ${firstItem}–${lastItem} (as sent to the vehicle). Drag to move the survey.`}
          >
            {i + 1}–{last + 1}
          </td>
        )}
        <td colSpan={span} className="survey-cell">
          <span className="survey-tag">{t({ message: "SURVEY", context: "tag on a survey's row in the mission table" })}</span>
          <b>{surveyName}</b>
          <span className="muted">
            {" "}
            {cams
              ? plural(wps, { one: `${pattern}, # waypoint + ${cams} camera commands`, other: `${pattern}, # waypoints + ${cams} camera commands` })
              : plural(wps, { one: `${pattern}, # waypoint`, other: `${pattern}, # waypoints` })}
          </span>
          {v && (
            <span className="survey-row-actions">
              <button
                onClick={() => {
                  selectSurvey(v.id);
                  setPlanMode("survey");
                }}
                title={t`Edit this survey's area, pattern, spacing, altitude and camera (Survey mode)`}
              >
                <Trans context="button: edit the survey">Edit</Trans>
              </button>
              <button
                onClick={() => convertSurvey(v.id)}
                title={t`Turn this survey into plain waypoints and commands, edited one by one like any other row. The survey itself is removed (Undo brings it back)`}
              >
                <Trans context="button: turn a survey into plain rows">Decompose</Trans>
              </button>
            </span>
          )}
        </td>
        {/* The survey's altitude and frame: typed here, they change the survey (every one of its waypoints). */}
        {altCols && (
          <td {...cell("alt", groundCls)}>
            {v && st ? (
              <NumCell
                value={st.alt * altFactor}
                decimals={1}
                {...altWheel(st.frame)}
                title={groundText ?? t`Altitude of every survey waypoint`}
                onCommit={(a, continuing) => updateSurvey(v.id, { settings: { alt: a / altFactor } }, { record: !continuing })}
              />
            ) : (
              "–"
            )}
          </td>
        )}
        {altCols && (
          <td {...cell("frame", frameOff ? "ignored-value" : "")}>
            {v && st ? (
              <select
                className="frame"
                value={st.frame}
                title={[frameOff ? terrainOff!.text : "", t`Altitude frame of every survey waypoint`].filter(Boolean).join(" ")}
                onChange={(e) => updateSurvey(v.id, { settings: { frame: Number(e.target.value) } })}
              >
                {!frame && <option value={st.frame}>{t`Frame ${surveyFrame}`}</option>}
                {ALT_FRAMES.map((f) => (
                  <option key={f.id} value={f.id} title={f.label}>
                    {f.short}
                  </option>
                ))}
              </select>
            ) : (
              "–"
            )}
          </td>
        )}
        <td>
          <div className="row-actions">
            <button title={t`Move up`} disabled={i === 0} onClick={() => moveItem(it.uid, -1)}>
              ↑
            </button>
            <button title={t`Move down`} disabled={last === plan.items.length - 1} onClick={() => moveItem(it.uid, 1)}>
              ↓
            </button>
            <button title={t`Delete the survey and its waypoints (Undo brings them back)`} onClick={() => removeItem(it.uid)}>
              ✕
            </button>
          </div>
        </td>
        {legGap(i, last)}
        {legCells(i, it.uid, [])}
      </tr>
    );
  };

  if (!catalog)
    return (
      <div className="panel-empty">
        <Trans>Loading command list…</Trans>
      </div>
    );

  /** What every row is drawn from (TableRow's `deps`). The columns by name: `visibleFields` is a new
   *  list after every edit. */
  const tableDeps = [
    catalog,
    mode,
    family,
    units,
    coords,
    raw,
    colWidths,
    fitWidths,
    fields,
    visibleFields.map((f) => f.id).join(),
    commandOptions,
    anyLeg,
    anyAoc,
    fallbacks,
    limits,
    terrainOff,
  ];

  /** A column's name in its menu. */
  const colLabel = (key: string): string => {
    const named: Record<string, string> = {
      idx: "#",
      command: isMission
        ? t({ message: "Command", context: "mission table column" })
        : t({ message: "Type", context: "mission table column: fence / rally item type" }),
      polygon: t({ message: "Polygon", context: "mission table column: fence polygon number" }),
      lat: t`Latitude`,
      lon: t`Longitude`,
      pos: posLabel,
      alt: t({ message: `Alt (${altUnit})`, context: "mission table column: altitude" }),
      frame: t({ message: "Frame", context: "mission table column: altitude frame" }),
      dist: t({ message: `Dist (${distUnit})`, context: "mission table column: leg distance" }),
      bearing: t({ message: "Bearing (°)", context: "mission table column: leg bearing" }),
      aoc: t({ message: "Angle (°)", context: "mission table column: leg climb angle" }),
    };
    const f = fields.find((x) => x.id === key);
    return named[key] ?? (f ? fieldLabel(f, units) : key);
  };
  /** The lock a mission column's padlocks set (Lat and Lon lock the position together). */
  const colLock = (key: string): LockAttr | null => {
    if (!isMission) return null;
    if (key === "lat" || key === "lon" || key === "pos") return "pos";
    return key === "alt" || key === "dist" || key === "bearing" || key === "aoc" ? key : null;
  };
  /** The rows that have a padlock in this column (as the table draws them): home has none. */
  const lockableRows = (attr: LockAttr): typeof plan.items =>
    plan.items.filter((it, i) => {
      // A survey's waypoints are made from its settings: no locks.
      if (it.survey !== undefined) return false;
      if (attr !== "pos" && attr !== "alt" && legTouchesSurvey(plan.items, i)) return false;
      const def = commandDef(it.command);
      const hasLoc = def?.hasLocation ?? true;
      if (attr === "pos") return hasLoc;
      if (attr === "alt") return hasLoc && (def?.hasAlt ?? true);
      if (attr === "dist") return legs[i] != null;
      if (attr === "bearing") return arriving[i] != null;
      return arriving[i]?.aoc != null;
    });
  /** The padlock in a lockable column's header: closed when every row is locked, closed and faint
   *  when some are, open when none. A click locks the rest, or unlocks all when all are locked
   *  (one undo step). */
  const headLock = (key: string) => {
    const attr = colLock(key);
    if (!attr) return null;
    const rows = lockableRows(attr);
    if (!rows.length) return null;
    const n = rows.filter((it) => locksOf(it).includes(attr)).length;
    const all = n === rows.length;
    const total = rows.length;
    return (
      <button
        type="button"
        className={`lock-btn head-lock ${all ? "on" : n ? "some" : ""}`}
        title={headLockTitle(attr, all, n, total)}
        onMouseDown={(e) => e.stopPropagation()}
        onPointerDown={(e) => e.stopPropagation()}
        onClick={() =>
          setLock(
            rows.map((it) => it.uid),
            attr,
            !all,
          )
        }
      >
        <LockIcon locked={n > 0} />
      </button>
    );
  };
  const openColMenu = (e: React.MouseEvent) => {
    const key = (e.target as HTMLElement).closest<HTMLElement>("th[data-col]")?.dataset.col;
    e.preventDefault();
    if (!key) return setColMenu(null);
    setColMenu({
      x: e.clientX,
      y: e.clientY,
      key,
    });
  };

  return (
    <div className="wp-table-panel">
      {/* Wraps onto more lines when the panel is narrow; each group stays together. */}
      <div className={`panel-toolbar wp-toolbar ${moreTools ? "more" : ""}`}>
        <div className="tb-group">
          <PlanModeSwitch />
        </div>
        {/* The vehicle (Read / Write), files and editing; also from the DATA screen. */}
        <div className="tb-group tb-extra">
          <PlanFor />
          <MissionButtons compact show="vehicle" />
        </div>
        <div className="tb-group">
          <MissionButtons compact show="file" />
        </div>
        <div className="tb-group">
          <EditButtons mode={mode} />
          {PHONE && (
            <button
              className={`tools-toggle ${moreTools ? "active" : ""}`}
              onClick={() => setMoreTools(!moreTools)}
              title={moreTools ? t`Hide the other mission tools` : t`Vehicle type, Raw P1–P4, row tools and defaults for new points`}
            >
              {moreTools ? t({ message: "Less", context: "button: show fewer tools" }) : t({ message: "More", context: "button: show more tools" })}
            </button>
          )}
        </div>
        <div className="tb-group tb-extra">
          <label title={t`Show the raw MAVLink parameters P1-P4 exactly as they are sent to the vehicle`}>
            <input type="checkbox" checked={raw} onChange={(e) => setRaw(e.target.checked)} /> <Trans>Raw P1–P4</Trans>
          </label>
        </div>
        <div className="tb-group tb-extra">
          <button disabled={selRows < 2} onClick={() => reverseItems()} title={t`Reverse the order of the selected rows`}>
            <Trans context="button: reverse the selected rows">Reverse</Trans>
          </button>
          <button disabled={selRows !== 2} onClick={() => swapItems()} title={t`Swap the two selected rows`}>
            <Trans context="button: swap two rows">Swap</Trans>
          </button>
          {isMission && (
            <button
              disabled={!routeRun(plan)}
              onClick={() => shortestRoute()}
              title={t`Shortest path through the selected rows (a survey is one stop, flown from its best corner)`}
            >
              <Trans context="button: shortest order for the selected rows">Shortest</Trans>
            </button>
          )}
          <span className="muted sel-count">{selRows > 1 ? t`${selRows} selected` : ""}</span>
          {isMission && (
            <button
              disabled={!plan.items.some((it) => selection.has(it.uid) && locksOf(it).length > 0)}
              onClick={() => clearLocks([...selection])}
              title={t`Unlock the selected rows`}
            >
              <Trans context="button: unlock the selected rows">Unlock</Trans>
            </button>
          )}
        </div>
        {(isMission || isFence || altCols) && (
          <div className="tb-group tb-extra">
            {isMission && (
              <label
                className="new-defaults"
                title={t`Acceptance radius given to new waypoints (Plane). 0 = use the autopilot's WP_RADIUS. Existing waypoints are not changed.`}
              >
                <Trans>WP Radius</Trans>
                <DefaultNumber value={defaultWpRadius} factor={shortFactor} onChange={setDefaultWpRadius} min={0} />
                <span className="muted">{shortUnit}</span>
              </label>
            )}
            {isFence && (
              <label className="new-defaults" title={t`Radius of new fence circles. Existing circles are not changed.`}>
                <Trans>Circle radius</Trans>
                <DefaultNumber value={defaultFenceRadius} factor={shortFactor} onChange={setDefaultFenceRadius} min={1 * shortFactor} />
                <span className="muted">{shortUnit}</span>
              </label>
            )}
            {altCols && (
              <>
                <label
                  className="new-defaults"
                  title={
                    isMission
                      ? t`Altitude given to new waypoints and commands. Existing ones are not changed.`
                      : t`Altitude given to new rally points. Existing ones are not changed.`
                  }
                >
                  <Trans>Default Alt</Trans>
                  <DefaultNumber value={defaultAlt} factor={altFactor} onChange={setDefaultAlt} />
                  <span className="muted">{altUnit}</span>
                </label>
                <select value={defaultFrame} onChange={(e) => setDefaultFrame(Number(e.target.value))} title={t`Altitude frame for new points`}>
                  {ALT_FRAMES.map((f) => (
                    <option key={f.id} value={f.id}>
                      {f.label}
                    </option>
                  ))}
                </select>
              </>
            )}
          </div>
        )}
      </div>
      <div className="wp-table-scroll" ref={scrollRef}>
        <table className="wp-table" ref={tableRef}>
          <thead onContextMenu={openColMenu} title={t`Right-click a column for its menu`}>
            <tr>
              {show("idx") &&
                th(
                  "idx",
                  "#",
                  "num idx",
                  t`Click a row to select it, Ctrl+click to add or remove one, Shift+click for a range, Ctrl+A for all. Shift / Ctrl+click in Command, a parameter, Alt or Frame also marks that column's cells in the selected rows: a value typed or picked in one goes to all of them. Drag a row's number to move it (with the other selected rows).`,
                )}
              {th("command", colLabel("command"), "")}
              {isFence && th("polygon", colLabel("polygon"), "num", t`Which fence polygon this corner belongs to`)}
              {(raw
                ? SLOTS.map((s) => ({ key: `P${s}`, label: `P${s}`, title: t`Raw MAVLink parameter` }))
                : visibleFields.map((f) => ({ key: f.id, label: fieldLabel(f, units), title: f.hint }))
              ).map((c) => th(c.key, c.label, "num", c.title))}
              {show("lat") && th("lat", t({ message: "Lat", context: "mission table column: latitude" }))}
              {show("lon") && th("lon", t({ message: "Lon", context: "mission table column: longitude" }))}
              {show("pos") &&
                th(
                  "pos",
                  posLabel,
                  "num",
                  t`Position as ${posLabel} (SETTINGS > General > Position). Right-click a cell to enter or copy it in another format.`,
                )}
              {altCols && th("alt", colLabel("alt"))}
              {altCols &&
                th(
                  "frame",
                  <>
                    {colLabel("frame")}{" "}
                    <select
                      className="frame-all"
                      value={commonFrame ?? "mixed"}
                      disabled={!plan.items.some(hasAltitude)}
                      title={isMission ? t`Change the altitude frame of every mission item` : t`Change the altitude frame of every rally point`}
                      onChange={(e) => setAllFrames(Number(e.target.value))}
                    >
                      {commonFrame === null && (
                        <option value="mixed" disabled>
                          {t({ message: "Mixed", context: "altitude frames that differ" })}
                        </option>
                      )}
                      {commonFrame !== null && !ALT_FRAMES.some((f) => f.id === commonFrame) && <option value={commonFrame}>{t`Frame ${commonFrame}`}</option>}
                      {ALT_FRAMES.map((f) => (
                        <option key={f.id} value={f.id} title={f.label}>
                          {f.short}
                        </option>
                      ))}
                    </select>
                  </>,
                  "frame-head",
                )}
              <th></th>
              {isMission && <th className="leg-gap" />}
              {isMission && (
                <th className="leg-head leg-name" title={t`The leg's two waypoints`}>
                  <Trans context="mission table column: a leg between two waypoints">Leg</Trans>
                </th>
              )}
              {show("dist") && th("dist", colLabel("dist"), "num leg-head", t`Distance from the previous waypoint`)}
              {show("bearing") && th("bearing", colLabel("bearing"), "num leg-head", t`Bearing from the previous waypoint (° true)`)}
              {show("aoc") && th("aoc", colLabel("aoc"), "num leg-head", t`Climb angle from the previous waypoint (negative = descending)`)}
            </tr>
          </thead>
          <tbody>
            {isMission && (
              <tr className={`home-row ${legEnds.has("home") ? "leg-end" : ""}`} {...rowHoverProps("home")}>
                {show("idx") && <td {...cell("idx", "idx")}>H</td>}
                <td {...cell("command")}>HOME</td>
                {(raw ? SLOTS.map((s) => `P${s}`) : visibleFields.map((f) => f.id)).map((key) => (
                  <td key={key} style={sized(key)} />
                ))}
                {posCells("home", plan.home?.x ?? 0, plan.home?.y ?? 0, true, (pos, record) => editPoint("home", pos, record))}
                <td {...cell("alt")}>
                  <NumCell
                    value={(plan.home?.z ?? 0) * altFactor}
                    decimals={1}
                    {...altWheel(0)}
                    title={t`Home altitude above sea level: the ground height there when home is moved (set on the map, dragged or its position typed)`}
                    onCommit={(v, continuing) => {
                      // The latest home (`plan` is throttled: a position wheeled just before may not be in it yet).
                      const h = activePlanStore.get().home;
                      setHome(h?.x ?? 0, h?.y ?? 0, v / altFactor, !continuing);
                    }}
                  />
                </td>
                <td {...cell("frame", "na frame")}>{t({ message: "Abs", context: "altitude frame: above mean sea level, abbreviated" })}</td>
                <td />
                {legGap(-1)}
                {legCells("home", "home", locksOf(plan.home))}
              </tr>
            )}
            {plan.items.map((it, i) => {
              if (isMission && it.survey !== undefined) return inBlock(i) ? null : surveyRow(it, i);
              const def = commandDef(it.command);
              const hasLoc = def?.hasLocation ?? true;
              const hasAlt = def?.hasAlt ?? true;
              const forVehicle = !def || (def.vehicles & family) !== 0;
              const edit = (fn: (x: MissionItem) => MissionItem, record = true) => updateItem(it.uid, fn, record);
              /** Commit for this row's cell in column `col` (with the other marked cells, if it is one).
               *  Through `live`: the row keeps its handlers until something it shows changes. */
              const commitTo = (col: string) => (v: number, continuing?: boolean, from?: number) => live.current.commitCol(col, it, v, continuing, from);
              /** Attributes for this row's cell in column `col`, marked when edited together. */
              const mcell = (col: string, cls = "") => cell(col, `${cls}${inMulti(it, col) && colApplies(col, it) ? " multi-edit" : ""}`);
              /** A number cell's props when edited together: what is typed in one shows in all. */
              const typing = (col: string) => (inMulti(it, col) ? { multi: true, mirror: multiDraft, onTyping: setMultiDraft } : {});
              const poly = isFence && it.poly !== undefined ? polygons.get(it.poly) : undefined;
              const locks = locksOf(it);
              const tooSmall = poly !== undefined && poly.corners < 3;
              /** A Terrain altitude the connected vehicle won't follow (its terrain system is off). */
              const frameOff = isMission && !!terrainOff && hasAlt && it.frame === FRAME_TERRAIN;
              /** The leg to this waypoint and its loiter circle against the ground: its Alt is
               *  marked (a DO_JUMP's leg, from the waypoint before it to its target: its Jump to). */
              const ground = (isMission && groundMarkMap.get(i)) || [];
              const groundLevel = marksLevel(ground);
              const groundCls = groundLevel === "danger" ? "ground-danger" : groundLevel ? "ignored-value" : "";
              // A row with no altitude of its own (the leg home after a RETURN_TO_LAUNCH): its marks on
              // the Alt cell anyway. A DO_JUMP's are on its Jump-to cell.
              const altlessGround = ground.length && getField(it, "jumpTo", family) === undefined ? ground.map((g) => g.text).join(" ") : null;
              const last = i === plan.items.length - 1;
              const dropCls = !drag ? "" : drag.to === i ? "drop-before" : drag.to === plan.items.length && last ? "drop-after" : "";
              /** What the firmware uses where this row has 0 (it can come from other rows). */
              const fieldFallbacks = new Map(
                raw || !isMission
                  ? []
                  : visibleFields.flatMap((f) => {
                      if (!mapping(it.command, f.id, family) || getField(it, f.id, family) !== 0) return [];
                      const fb = fieldFallback(plan.items, i, plan.home, f.id, family, (n) => fallbacks.get(n));
                      return fb ? [[f.id, fb] as const] : [];
                    }),
              );
              /** What this row is drawn from, beside `tableDeps`: whatever `row` below (and the
               *  legCells, legGap, posCells, altWheel it calls) reads belongs here. */
              const rowDeps = [
                it,
                i,
                last,
                selection.has(it.uid),
                legEnds.has(it.uid),
                dropCls,
                drag?.uids.has(it.uid) ?? false,
                editAs?.key === it.uid ? editAs.format : null,
                poly?.n,
                tooSmall,
                JSON.stringify(ground.map((g) => [g.level, g.text])),
                JSON.stringify([...fieldFallbacks]),
                altSteps.get(it.frame),
                splineStopAt.has(i),
                legs[i],
                arriving[i]?.bearing,
                arriving[i]?.aoc,
                JSON.stringify(terrainAngleOf(i)),
                legName[i],
                legTouchesSurvey(plan.items, i),
                selLegs.has(i),
                hovLegs.has(i),
                JSON.stringify(gapLines.get(i)),
                // Cells edited together: which column, and what is being typed in them.
                selection.has(it.uid) && it.survey === undefined ? multiCol : null,
                selection.has(it.uid) && multiCol ? multiDraft : null,
              ];
              const row = () => {
                const hidden = raw ? [] : hiddenValues(it, visibleSet, fields, family);
                const commandLabel = commandName(it.command);
                const rowFrame = it.frame;
                return (
                  <tr
                    ref={(el) => {
                      if (el) {
                        rowRefs.current.set(it.uid, el);
                        viewObserver.current?.observe(el); // made during a drag (an undo): watched too
                      } else rowRefs.current.delete(it.uid);
                    }}
                    className={`${selection.has(it.uid) ? "selected" : ""} ${legEnds.has(it.uid) ? "leg-end" : ""} ${tooSmall ? "warn-row" : ""} ${dropCls} ${drag?.uids.has(it.uid) ? "dragging" : ""}`}
                    title={tooSmall ? t`A fence polygon needs at least 3 corners: the vehicle will reject it` : undefined}
                    onMouseDown={(e) => rowMouseDown(e, it.uid)}
                    {...rowHoverProps(it.uid)}
                  >
                    {show("idx") && (
                      <td {...cell("idx", "idx drag-handle")} {...dragHandle(it.uid)}>
                        {i + 1}
                        {hidden.length > 0 && (
                          <span className="hidden-badge" title={`${t`Values not shown in the current columns:`}\n${hidden.join("\n")}`}>
                            +{hidden.length}
                          </span>
                        )}
                      </td>
                    )}
                    <td {...mcell("command")}>
                      <select
                        className={`cmd ${forVehicle ? "" : "warn"}`}
                        value={it.command}
                        title={def ? def.description : t`Command not in MCS's list; parameters shown raw`}
                        onChange={(e) => commitTo("command")(Number(e.target.value))}
                      >
                        {!commandIds.has(it.command) && <option value={it.command}>{def ? t`${commandLabel} (not for this vehicle)` : commandLabel}</option>}
                        {commandOptions}
                      </select>
                    </td>
                    {isFence && <td {...cell("polygon", poly ? "" : "na")}>{poly ? poly.n : "–"}</td>}
                    {raw
                      ? SLOTS.map((s) => (
                          <td key={s} {...mcell(`P${s}`)}>
                            <NumCell value={it[slotKey(s)]} decimals={6} wheelStep={1} wheelScaled {...typing(`P${s}`)} onCommit={commitTo(`P${s}`)} />
                          </td>
                        ))
                      : visibleFields.map((f) => {
                          const m = mapping(it.command, f.id, family);
                          if (!m)
                            return (
                              <td key={f.id} {...cell(f.id, "na")}>
                                –
                              </td>
                            );
                          // Lengths / speeds in the chosen units; the item (and the vehicle) keep SI.
                          const value = fieldToDisplay(f.id, getField(it, f.id, family)!, units);
                          const commitField = commitTo(f.id);
                          // 0 = the firmware decides: show what it will use (faint) when known.
                          const fb = fieldFallbacks.get(f.id);
                          const fbShown = fb === undefined ? undefined : Number(fieldToDisplay(f.id, fb.value, units).toFixed(3)).toString();
                          // A value the firmware never reads (Plane LOITER_TIME radius: only its sign): yellow, like a steep leg.
                          const loiterRad = fallbacks.get("WP_LOITER_RAD");
                          const ignored = radiusIgnored(it.command, f.id, family) && loiterTimeRadiusMisleads(getField(it, f.id, family)!, loiterRad);
                          const ignoredWhy =
                            loiterRad === undefined
                              ? t`ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD. Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction. Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.`
                              : loiterRad < 0
                                ? t`ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD (${loiterRad}). Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction (counter-clockwise: it is negative). Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.`
                                : t`ArduPlane ignores a LOITER_TIME radius: it always flies WP_LOITER_RAD (${loiterRad}). Only the sign is used: negative = counter-clockwise, 0 or positive = WP_LOITER_RAD's direction. Enter 0 or WP_LOITER_RAD's value, negative for counter-clockwise.`;
                          const hint = f.hint;
                          const slot = m.slot;
                          const source = fb?.source ?? "";
                          /** The jump's leg against the ground (its marks, as a waypoint's Alt). */
                          const jumpGround = f.id === "jumpTo" && ground.length ? ground.map((g) => g.text).join(" ") : null;
                          return (
                            <td
                              key={f.id}
                              {...mcell(f.id, `${AUTO_FIELDS.has(f.id) ? "auto" : ""}${ignored ? " ignored-value" : ""}${jumpGround ? ` ${groundCls}` : ""}`)}
                            >
                              {AUTO_FIELDS.has(f.id) ? (
                                <span title={f.hint}>{value}</span>
                              ) : m.choices.length ? (
                                <ChoiceCell value={value} choices={m.choices} onCommit={commitField} title={f.hint} />
                              ) : (
                                <NumCell
                                  value={value}
                                  decimals={3}
                                  onCommit={commitField}
                                  wheelStep={1}
                                  wheelScaled={WHEEL_SCALED_FIELDS.has(f.id)}
                                  {...typing(f.id)}
                                  {...(ignored
                                    ? { title: ignoredWhy }
                                    : jumpGround
                                      ? { title: `${jumpGround} (${f.hint})` }
                                      : fbShown === undefined
                                        ? { title: `${f.hint} (P${m.slot})` }
                                        : { title: t`${hint} (P${slot}). 0: shows ${source}`, format: () => fbShown, className: "fallback" })}
                                />
                              )}
                            </td>
                          );
                        })}
                    {isMission
                      ? posCells(
                          it.uid,
                          it.x,
                          it.y,
                          hasLoc,
                          (pos, record) => editPoint(it.uid, pos, record),
                          (input) => locked(input, it.uid, "pos", locks, [t`Locked: the position`, t`Lock the position`]),
                        )
                      : posCells(it.uid, it.x, it.y, hasLoc, (pos, record) => edit((x) => ({ ...x, x: pos.lat ?? x.x, y: pos.lon ?? x.y }), record))}
                    {altCols && (
                      <td {...mcell("alt", !hasAlt ? `na${altlessGround ? ` ${groundCls}` : ""}` : groundCls)}>
                        {!hasAlt ? (
                          altlessGround ? (
                            <span title={altlessGround}>–</span>
                          ) : (
                            "–"
                          )
                        ) : isMission && hasLoc ? (
                          locked(
                            <NumCell
                              value={it.z * altFactor}
                              decimals={1}
                              {...altWheel(it.frame)}
                              {...typing("alt")}
                              title={ground.length ? ground.map((g) => g.text).join(" ") : t`Altitude`}
                              onCommit={commitTo("alt")}
                            />,
                            it.uid,
                            "alt",
                            locks,
                            [t`Locked: the altitude`, t`Lock the altitude`],
                          )
                        ) : (
                          <NumCell
                            value={it.z * altFactor}
                            decimals={1}
                            {...altWheel(it.frame)}
                            title={t`Altitude`}
                            {...typing("alt")}
                            onCommit={commitTo("alt")}
                          />
                        )}
                      </td>
                    )}
                    {altCols && (
                      <td
                        {...mcell("frame", `${!hasAlt ? "na" : frameOff ? "ignored-value" : ""}${hasAlt && splineStopAt.has(i) ? " has-note" : ""}`)}
                        title={hasAlt && splineStopAt.has(i) ? splineStopNote() : undefined}
                      >
                        {hasAlt ? (
                          <select
                            className="frame"
                            value={it.frame}
                            title={[frameOff ? terrainOff!.text : "", splineStopAt.has(i) ? splineStopNote() : ""].filter(Boolean).join(" ") || undefined}
                            onChange={(e) => commitTo("frame")(Number(e.target.value))}
                          >
                            {!ALT_FRAMES.some((f) => f.id === it.frame) && <option value={it.frame}>{t`Frame ${rowFrame}`}</option>}
                            {ALT_FRAMES.map((f) => (
                              <option key={f.id} value={f.id} title={f.label}>
                                {f.short}
                              </option>
                            ))}
                          </select>
                        ) : (
                          "–"
                        )}
                      </td>
                    )}
                    {/* Before the leg columns: those belong between rows, these to this row. */}
                    <td>
                      <div className="row-actions">
                        <button title={t`Move up`} disabled={i === 0} onClick={() => moveItem(it.uid, -1)}>
                          ↑
                        </button>
                        <button title={t`Move down`} disabled={last} onClick={() => moveItem(it.uid, 1)}>
                          ↓
                        </button>
                        <button title={t({ message: "Delete", context: "button: delete this row" })} onClick={() => removeItem(it.uid)}>
                          ✕
                        </button>
                      </div>
                    </td>
                    {isMission && legGap(i)}
                    {legCells(i, it.uid, locks)}
                  </tr>
                );
              };
              const hold = dragging && !inView.current.has(rowRefs.current.get(it.uid)!);
              return <TableRow key={it.uid} deps={[...tableDeps, ...rowDeps]} hold={hold} render={row} />;
            })}
          </tbody>
        </table>
        {posMenu && (
          <ContextMenu x={posMenu.x} y={posMenu.y} container={tableRef.current} className="panel-menu wp-pos-menu" onClose={() => setPosMenu(null)}>
            {posMenu.edit.length > 0 && (
              <>
                {posMenu.edit.map((a) => (
                  // No focus on mousedown: the field keeps its selection for Cut / Copy.
                  <MenuItem
                    key={a.label}
                    disabled={!a.enabled}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => {
                      setPosMenu(null);
                      a.run();
                    }}
                  >
                    {a.text}
                  </MenuItem>
                ))}
                <hr />
              </>
            )}
            <div className="menu-coords">
              {posMenu.key === "home" ? t({ message: "Home", context: "the home position" }) : t({ message: "Position", context: "a waypoint's position" })}
            </div>
            {POS_FORMATS.map((f) => {
              const example = POS_HINT[f];
              const format = FORMAT_LABEL[f];
              return (
                <MenuItem
                  key={`e${f}`}
                  title={
                    f === "dd"
                      ? t`Type the position as latitude, longitude in degrees (e.g. ${example})`
                      : f === "dms"
                        ? t`Type the position as degrees, minutes, seconds (e.g. ${example})`
                        : t`Type the position as ${format} (e.g. ${example})`
                  }
                  onClick={() => {
                    setEditAs({ key: posMenu.key, format: f });
                    setPosMenu(null);
                  }}
                >
                  {t`Enter as ${format}…`}
                </MenuItem>
              );
            })}
            <hr />
            {POS_FORMATS.map((f) => (
              <MenuItem
                key={`c${f}`}
                title={formatPosition(posMenu.lat, posMenu.lon, 7, f)}
                onClick={() => {
                  void navigator.clipboard?.writeText(formatPosition(posMenu.lat, posMenu.lon, 7, f));
                  setPosMenu(null);
                }}
              >
                {copyAs(FORMAT_LABEL[f])}
              </MenuItem>
            ))}
          </ContextMenu>
        )}
        {colMenu &&
          (() => {
            const close = (fn: () => void) => () => {
              fn();
              setColMenu(null);
            };
            return (
              <ContextMenu x={colMenu.x} y={colMenu.y} container={tableRef.current} className="panel-menu wp-col-menu" onClose={() => setColMenu(null)}>
                <div className="settings-title">{colLabel(colMenu.key)}</div>
                <MenuItem
                  disabled={colWidths[colMenu.key] === undefined}
                  onClick={close(() => autoFit(colMenu.key))}
                  title={t`This column fits its content again (or double-click its edge)`}
                >
                  <Trans>Fit to content</Trans>
                </MenuItem>
                <MenuItem onClick={close(() => setColWidths({}))} title={t`Every column fits its content again`}>
                  <Trans>Reset column widths</Trans>
                </MenuItem>
              </ContextMenu>
            );
          })()}
        {/* The web planner has no Read (no vehicle). */}
        {plan.items.length === 0 && (
          <div className="panel-empty">
            {isMission &&
              (PLANNER ? (
                <Trans>
                  Click on the map to add waypoints, or use <b>Load file</b>.
                </Trans>
              ) : (
                <Trans>
                  Click on the map to add waypoints, or use <b>Read</b> / <b>Load file</b>.
                </Trans>
              ))}
            {isFence &&
              (PLANNER ? (
                <Trans>
                  No fence. Pick a shape in the PLAN map's toolbar and click the map (a polygon gets a corner per click), or use <b>Load</b> / <b>Load KML</b>.
                </Trans>
              ) : (
                <Trans>
                  No fence. Pick a shape in the PLAN map's toolbar and click the map (a polygon gets a corner per click), or use <b>Read</b> / <b>Load</b> /{" "}
                  <b>Load KML</b>.
                </Trans>
              ))}
            {mode === "rally" &&
              (PLANNER ? (
                <Trans>
                  No rally points. Click on the PLAN map to add one, or use <b>Load</b>.
                </Trans>
              ) : (
                <Trans>
                  No rally points. Click on the PLAN map to add one, or use <b>Read</b> / <b>Load</b>.
                </Trans>
              ))}
          </div>
        )}
      </div>
      <MissionSummary mode={mode} />
    </div>
  );
}
