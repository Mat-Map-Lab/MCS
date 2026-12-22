// LAYOUT > HUD: drag HUD elements on a live preview, resize them (mouse wheel or slider), show or
// hide them. Changes save immediately (settings) and the DATA screen's HUD follows live.
import { useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { HorizonEditor } from "./HorizonEditor";
import { AoaZonesEditor } from "./AoaZonesEditor";
import { AltitudeTapeEditor, SpeedTapeEditor } from "./TapesEditor";
import { HudPresets } from "./HudPresets";
import { UserItemEditor } from "./UserItemEditor";
import { ConfirmButton } from "../shell/ConfirmButton";
import { USER_ITEMS_KEY, USER_PREFIX, addUserItem, deleteUserItem, extraSourcesStore } from "../panels/hud/userItems";
import { HudCanvas, dataHudSizeStore } from "../panels/hud/HudCanvas";
import {
  HUD_LAYOUT_KEY,
  type HudLayout,
  type WidgetPlacement,
  getHudLayout,
  hudWidgets,
  resetHudLayout,
  setHudLayout,
  widgetBox,
  widgetById,
} from "../panels/hud/hudWidgets";
import { isUiLocked, useUiLocked } from "../shell/uiLock";
import "./layout.css";

/** "match" previews at the DATA screen HUD's exact size (zoomed to fit), so it is 1:1. */
const ASPECTS: { id: string; label: string; ratio: number }[] = [
  {
    id: "match",
    get label() {
      return t`Match FLIGHT HUD`;
    },
    ratio: 0,
  },
  { id: "4:3", label: "4:3", ratio: 4 / 3 },
  { id: "16:9", label: "16:9", ratio: 16 / 9 },
  {
    id: "1:1",
    get label() {
      return t({ message: "Square", context: "HUD preview shape" });
    },
    ratio: 1,
  },
  {
    id: "3:4",
    get label() {
      return t({ message: "Tall", context: "HUD preview shape" });
    },
    ratio: 3 / 4,
  },
];
const MIN_SCALE = 0.4;
const MAX_SCALE = 3;
/** For elements with their own width (the climb rate bar is thin: more room to widen it). */
const MAX_WIDTH_SCALE = 6;
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

// ---------------------------------------------------------------------------------------------
// Snapping. Smart guides, as in drawing programs: while dragging, an element's edges or center
// snap to the HUD center lines (the horizon center), the HUD edges, other elements' edges and
// centers, and the mirror image of other elements about the center line (so the speed and
// altitude tapes sit symmetrically). It only snaps within a few pixels, so anywhere in between
// stays free; hold Alt to drag without snapping. The optional grid is off by default.
// ---------------------------------------------------------------------------------------------

/** How close (screen px) an edge or center must come to a guide before it snaps. */
const SNAP_PX = 6;
const GRID_OPTIONS = [0, 4, 8, 12, 16, 24];

type GuideKind = "center" | "edge" | "element" | "mirror" | "grid";
interface Target {
  pos: number;
  kind: GuideKind;
  /** Mirror guides: the other element's matching edge/center, on the other side of the center. */
  from?: number;
}
interface Guide extends Target {
  axis: "x" | "y";
}
interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Everything an element can snap to on one axis, from the other (fixed) elements. */
function axisTargets(span: number, others: Box[], axis: "x" | "y", grid: number): Target[] {
  const t: Target[] = [
    { pos: span / 2, kind: "center" },
    { pos: 0, kind: "edge" },
    { pos: span, kind: "edge" },
  ];
  for (const b of others) {
    const lo = axis === "x" ? b.x : b.y;
    const size = axis === "x" ? b.w : b.h;
    for (const p of [lo, lo + size / 2, lo + size]) {
      t.push({ pos: p, kind: "element" });
      t.push({ pos: span - p, kind: "mirror", from: p });
    }
  }
  for (let i = 1; i < grid; i++) t.push({ pos: (span * i) / grid, kind: "grid" });
  return t;
}

/** Best snap for a box spanning lo..lo+size: the shift to apply, and the guides it lines up
 *  with afterwards. Grid lines give way to real alignments when both are in reach. */
function snapAxis(lo: number, size: number, targets: Target[], threshold: number, axis: "x" | "y") {
  const anchors = [lo, lo + size / 2, lo + size];
  let best: { delta: number; score: number } | null = null;
  for (const t of targets) {
    for (const a of anchors) {
      const d = t.pos - a;
      if (Math.abs(d) > threshold) continue;
      const score = Math.abs(d) + (t.kind === "grid" ? threshold : 0);
      if (!best || score < best.score) best = { delta: d, score };
    }
  }
  if (!best) return { delta: 0, guides: [] as Guide[] };
  const delta = best.delta;
  const guides: Guide[] = [];
  const seen = new Set<string>();
  for (const t of targets) {
    if (!anchors.some((a) => Math.abs(a + delta - t.pos) < 0.5)) continue;
    const key = `${t.kind}:${Math.round(t.pos)}`;
    if (seen.has(key)) continue;
    seen.add(key);
    guides.push({ ...t, axis });
  }
  return { delta, guides };
}

const lockedText = () => t`Screens and panels are locked (🔓 in the top bar unlocks them)`;

/** Which side of the HUD an element sits on (its center): its settings are listed on that side,
 *  the middle third under the HUD. */
type Side = "left" | "center" | "right";
export const sideOf = (x: number): Side => (x < 0.4 ? "left" : x > 0.6 ? "right" : "center");

export function HudLayoutEditor() {
  // Re-render on any layout change; read the merged layout (defaults + saved).
  useSetting(HUD_LAYOUT_KEY, {});
  useSetting(USER_ITEMS_KEY, []);
  useStore(extraSourcesStore); // names user items without a text
  const locked = useUiLocked();
  const layout = getHudLayout();
  const widgets = hudWidgets();
  const [source, setSource] = useSetting<"demo" | "live">("layout.hud.preview", "demo");
  const [aspect, setAspect] = useSetting<string>("layout.hud.shape", "match");
  const dataHud = useStore(dataHudSizeStore);
  const [selected, setSelectedId] = useState<string | null>(null);
  /** The column the selected element's settings show in: its side when it was selected (kept
   *  while it is dragged across, so they don't jump); the middle ones' in the right column. */
  const [detailSide, setDetailSide] = useState<"left" | "right">("right");
  const setSelected = (id: string | null) => {
    setSelectedId(id);
    if (id) setDetailSide(sideOf(getHudLayout()[id]?.x ?? 0.5) === "left" ? "left" : "right");
  };
  /** The HUD's logical size (layout is computed at this size) and the zoom it is shown at. */
  const [frame, setFrame] = useState({ w: 0, h: 0, zoom: 1 });
  const stageRef = useRef<HTMLDivElement>(null);
  const drag = useRef<{
    id: string;
    px: number;
    py: number;
    x0: number;
    y0: number;
    tx: Target[];
    ty: Target[];
  } | null>(null);
  const [snapOn, setSnapOn] = useSetting<boolean>("layout.hud.snap", true);
  const [grid, setGrid] = useSetting<number>("layout.hud.grid", 0);
  /** Guides currently lined up with the element being dragged (only shown while dragging). */
  const [guides, setGuides] = useState<Guide[]>([]);
  const matching = aspect === "match" && !!dataHud;
  const hudW = dataHud?.w ?? 0;
  const hudH = dataHud?.h ?? 0;

  // Fit the preview into the stage: at the DATA HUD's real size zoomed to fit ("match"), or at
  // the chosen shape.
  useEffect(() => {
    const stage = stageRef.current!;
    const fit = () => {
      const sw = stage.clientWidth - 24;
      const sh = stage.clientHeight - 24;
      if (sw <= 0 || sh <= 0) return;
      if (aspect === "match" && dataHud) {
        const zoom = Math.min(sw / dataHud.w, sh / dataHud.h);
        setFrame({ w: dataHud.w, h: dataHud.h, zoom });
        return;
      }
      const ratio = ASPECTS.find((a) => a.id === aspect)?.ratio || 4 / 3;
      const w = Math.min(sw, sh * ratio);
      setFrame({ w: Math.floor(w), h: Math.floor(w / ratio), zoom: 1 });
    };
    const ro = new ResizeObserver(fit);
    ro.observe(stage);
    fit();
    return () => ro.disconnect();
  }, [aspect, dataHud]);

  /** Where an element's box is actually drawn, as a center fraction (it may be pushed in from
   *  an edge), so dragging/nudging starts from what you see. */
  const drawnCenter = (id: string) => {
    const b = widgetBox(widgetById(id)!, getHudLayout()[id], frame.w, frame.h);
    return { x: (b.x + b.w / 2) / frame.w, y: (b.y + b.h / 2) / frame.h };
  };

  const update = (id: string, patch: Partial<WidgetPlacement>) => {
    const cur = getHudLayout();
    const next: HudLayout = { ...cur, [id]: { ...cur[id], ...patch } };
    setHudLayout(next);
  };

  const onPointerDown = (e: React.PointerEvent, id: string) => {
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setSelected(id);
    stageRef.current?.focus();
    const c = drawnCenter(id);
    // The other elements don't move during the drag, so their snap targets are fixed now.
    const cur = getHudLayout();
    const others = widgets.filter((w) => w.id !== id && cur[w.id].visible).map((w) => widgetBox(w, cur[w.id], frame.w, frame.h));
    drag.current = {
      id,
      px: e.clientX,
      py: e.clientY,
      x0: c.x,
      y0: c.y,
      tx: axisTargets(frame.w, others, "x", grid),
      ty: axisTargets(frame.h, others, "y", grid),
    };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d || !frame.w) return;
    // Screen pixels → HUD pixels (the preview may be zoomed) → fractions.
    let x = clamp(d.x0 + (e.clientX - d.px) / frame.zoom / frame.w, 0, 1);
    let y = clamp(d.y0 + (e.clientY - d.py) / frame.zoom / frame.h, 0, 1);
    let found: Guide[] = [];
    if (snapOn && !e.altKey) {
      // Snap the box as it will be drawn (it may be pushed in from an edge).
      const b = widgetBox(widgetById(d.id)!, { ...getHudLayout()[d.id], x, y }, frame.w, frame.h);
      const threshold = SNAP_PX / frame.zoom;
      const sx = snapAxis(b.x, b.w, d.tx, threshold, "x");
      const sy = snapAxis(b.y, b.h, d.ty, threshold, "y");
      x = clamp((b.x + b.w / 2 + sx.delta) / frame.w, 0, 1);
      y = clamp((b.y + b.h / 2 + sy.delta) / frame.h, 0, 1);
      found = [...sx.guides, ...sy.guides];
    }
    update(d.id, { x, y });
    setGuides(found);
  };
  const onPointerUp = () => {
    drag.current = null;
    setGuides([]);
  };

  const onWheel = (e: React.WheelEvent, id: string) => {
    const p = getHudLayout()[id];
    const step = (n: number, max: number) => clamp(+(n * (e.deltaY < 0 ? 1.06 : 1 / 1.06)).toFixed(3), MIN_SCALE, max);
    // The wheel resizes the whole element; one with its own width keeps its shape.
    const own = widgetById(id)?.ownWidth ? { widthScale: step(p.widthScale ?? p.scale, MAX_WIDTH_SCALE) } : {};
    update(id, { scale: step(p.scale, MAX_SCALE), ...own });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!selected || !frame.w) return;
    const step = e.shiftKey ? 10 : 1;
    const p = drawnCenter(selected);
    const moves: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const m = moves[e.key];
    if (m) {
      e.preventDefault();
      update(selected, { x: clamp(p.x + (m[0] * step) / frame.w, 0, 1), y: clamp(p.y + (m[1] * step) / frame.h, 0, 1) });
    } else if (e.key === "Escape") setSelected(null);
  };

  const sel = widgets.find((w) => w.id === selected);
  const selP = selected ? layout[selected] : undefined;
  const isUserItem = sel?.id.startsWith(USER_PREFIX);

  // Show the selected element's row and settings (a column may be scrolled).
  const selectedRow = useRef<HTMLLabelElement>(null);
  useEffect(() => {
    // In braces: scrollIntoView returns a promise in newer WebView2s, which React would take for a cleanup.
    selectedRow.current?.scrollIntoView?.({ block: "nearest" });
  }, [selected]);

  const bySide = (side: Side) => widgets.filter((w) => sideOf(layout[w.id].x) === side);
  /** A side's element list: show / hide, click to select. */
  const elementRows = (list: typeof widgets) =>
    list.map((def) => (
      <label
        key={def.id}
        ref={selected === def.id ? selectedRow : undefined}
        className={`hud-element ${selected === def.id ? "selected" : ""}`}
        title={def.hint}
      >
        <input type="checkbox" checked={layout[def.id].visible} onChange={(e) => update(def.id, { visible: e.target.checked })} />
        <span
          onClick={(e) => {
            e.preventDefault();
            setSelected(def.id);
          }}
        >
          {def.label}
        </span>
      </label>
    ));
  const sideList = (side: "left" | "right") => (
    <div className="hud-side-elements">
      <div className="side-head">
        <span>{side === "left" ? t`Left side` : t`Right side`}</span>
        <span className="muted small">{side === "left" ? t`left third of the HUD` : t`right third of the HUD`}</span>
      </div>
      <div className="hud-element-list">
        {elementRows(bySide(side))}
        {bySide(side).length === 0 && (
          <div className="muted small hud-empty">
            <Trans>Nothing here: drag an element over.</Trans>
          </div>
        )}
      </div>
      {sel && selP && detailSide === side && detail}
    </div>
  );

  /** A new user item, shown in the middle under the horizon (each a line lower than the last). */
  const addItem = () => {
    if (isUiLocked()) return;
    const line = widgets.filter((w) => w.id.startsWith(USER_PREFIX)).length % 6;
    const id = addUserItem();
    update(id, { x: 0.5, y: 0.6 + line * 0.05, visible: true });
    setSelected(id);
  };

  /** The selected element's settings, in the column on its side. */
  const detail = sel && selP && (
    <div className="hud-element-detail">
      <div className="detail-title">{sel.label}</div>
      <div className="muted small">{sel.hint}</div>
      {isUserItem && <UserItemEditor key={sel.id} id={sel.id} />}
      <ScaleRow
        label={sel.ownWidth ? t`Height` : t`Size`}
        value={selP.scale}
        max={MAX_SCALE}
        // A width that still follows the height is fixed first, so only the height changes.
        onChange={(scale) => update(sel.id, sel.ownWidth ? { scale, widthScale: selP.widthScale ?? selP.scale } : { scale })}
      />
      {sel.ownWidth && (
        <ScaleRow label={t`Width`} value={selP.widthScale ?? selP.scale} max={MAX_WIDTH_SCALE} onChange={(widthScale) => update(sel.id, { widthScale })} />
      )}
      <div className="position-row">
        <span>
          <Trans>Position</Trans>
        </span>
        <PercentInput label="X" value={selP.x} onChange={(x) => update(sel.id, { x })} />
        <PercentInput label="Y" value={selP.y} onChange={(y) => update(sel.id, { y })} />
      </div>
      <div className="detail-actions">
        <button onClick={() => update(sel.id, { x: 0.5 })} title={t`Center on the HUD's vertical center line (left-right)`}>
          <Trans context="button: center an element">Center</Trans> ↔
        </button>
        <button onClick={() => update(sel.id, { y: 0.5 })} title={t`Center on the horizon line (up-down)`}>
          <Trans context="button: center an element">Center</Trans> ↕
        </button>
      </div>
      <div className="detail-actions">
        <button onClick={() => update(sel.id, { visible: !selP.visible })}>{selP.visible ? t`Hide` : t`Show`}</button>
        {isUserItem ? (
          <ConfirmButton
            key={sel.id} // another item: asks again
            confirmId="delete"
            label={t`Delete item`}
            confirmLabel={t`Delete it?`}
            disabled={locked}
            title={locked ? lockedText() : t`Delete this item (Hide keeps it for later)`}
            onConfirm={() => {
              if (isUiLocked()) return;
              setSelected(null);
              deleteUserItem(sel.id);
              resetHudLayout(sel.id);
            }}
          />
        ) : (
          <button onClick={() => resetHudLayout(sel.id)}>
            <Trans>Reset element</Trans>
          </button>
        )}
      </div>
    </div>
  );

  return (
    <div className="hud-editor">
      <aside className="hud-editor-side left">
        <HudPresets
          onLoaded={() => setSelected(null)}
          action={
            <button
              onClick={() => {
                resetHudLayout();
                setSelected(null);
              }}
              title={t`Put every element back to its default place and size; your own items are hidden, not deleted`}
            >
              <Trans>Reset HUD</Trans>
            </button>
          }
        />
        {sideList("left")}
        <SpeedTapeEditor />
      </aside>
      <div className="hud-editor-main">
        <div className="hud-editor-toolbar">
          <span className="muted">
            <Trans>Preview</Trans>
          </span>
          <label>
            <input type="radio" checked={source === "demo"} onChange={() => setSource("demo")} /> <Trans>Sample data</Trans>
          </label>
          <label>
            <input type="radio" checked={source === "live"} onChange={() => setSource("live")} /> <Trans>Live vehicle</Trans>
          </label>
          <span className="sep" />
          <span className="muted">
            <Trans>Shape</Trans>
          </span>
          <select
            value={aspect}
            onChange={(e) => setAspect(e.target.value)}
            title={t`Match FLIGHT HUD previews at the exact size of the HUD on the FLIGHT screen (what you see is what you get); the other shapes check how the layout adapts`}
          >
            {ASPECTS.map((a) => (
              <option key={a.id} value={a.id}>
                {a.id === "match" ? (dataHud ? t`Match FLIGHT HUD (${hudW}×${hudH})` : t`Match FLIGHT HUD (open FLIGHT once)`) : a.label}
              </option>
            ))}
          </select>
          <span className="sep" />
          <label
            title={t`While dragging, line elements up with the HUD center (horizon), the edges, other elements, and the mirror image of other elements. Hold Alt to drag freely.`}
          >
            <input type="checkbox" checked={snapOn} onChange={(e) => setSnapOn(e.target.checked)} /> <Trans>Snap</Trans>
          </label>
          <span className="muted">
            <Trans>Grid</Trans>
          </span>
          <select
            value={grid}
            onChange={(e) => setGrid(Number(e.target.value))}
            title={t`Show a grid that divides the HUD into equal parts (the center lines are always on it). With Snap on, elements also snap to it.`}
          >
            {GRID_OPTIONS.map((n) => (
              <option key={n} value={n}>
                {n === 0 ? t({ message: "Off", context: "no grid" }) : `${n} × ${n}`}
              </option>
            ))}
          </select>
          <span className="sep" />
          <span className="muted hint">
            <Trans>Drag to move (Alt: no snap) · scroll to resize · arrows nudge (Shift ×10)</Trans>
          </span>
        </div>
        <div className="hud-editor-stage" ref={stageRef} tabIndex={0} onKeyDown={onKeyDown} onPointerDown={() => setSelected(null)}>
          <div className="hud-editor-frame" style={{ width: frame.w * frame.zoom, height: frame.h * frame.zoom }}>
            <div className="hud-editor-zoom" style={{ width: frame.w, height: frame.h, transform: matching ? `scale(${frame.zoom})` : undefined }}>
              <HudCanvas source={source} editing redrawKey={source} resolution={matching ? frame.zoom : 1} />
              <div className="hud-editor-overlay" onPointerMove={onPointerMove} onPointerUp={onPointerUp}>
                {frame.w > 0 && <GuideLayer w={frame.w} h={frame.h} zoom={matching ? frame.zoom : 1} grid={grid} guides={guides} />}
                {frame.w > 0 &&
                  widgets
                    .filter((w) => layout[w.id].visible)
                    .map((def) => {
                      const b = widgetBox(def, layout[def.id], frame.w, frame.h);
                      return (
                        <div
                          key={def.id}
                          className={`hud-edit-box ${selected === def.id ? "selected" : ""}`}
                          style={{ left: b.x, top: b.y, width: b.w, height: b.h }}
                          title={def.label}
                          onPointerDown={(e) => {
                            e.stopPropagation();
                            onPointerDown(e, def.id);
                          }}
                          onWheel={(e) => onWheel(e, def.id)}
                        >
                          {selected === def.id && <span className="hud-edit-label">{def.label}</span>}
                        </div>
                      );
                    })}
              </div>
            </div>
          </div>
        </div>
        <div className="hud-center-bar">
          <span className="hud-center-title" title={t`Elements in the middle third of the HUD; their settings show in the right column`}>
            <Trans context="the middle of the HUD">Center</Trans>
          </span>
          <div className="hud-center-list">{elementRows(bySide("center"))}</div>
          <button
            className="hud-center-add"
            onClick={addItem}
            disabled={locked}
            title={locked ? lockedText() : t`Add a line of your own text with a live value in it: any of the vehicle's readouts, sensors, batteries, servos…`}
          >
            <Trans>Add user item</Trans>
          </button>
        </div>
      </div>

      <aside className="hud-editor-side right">
        {sideList("right")}
        <AltitudeTapeEditor />
        <AoaZonesEditor />
        <HorizonEditor />
      </aside>
    </div>
  );
}

function ScaleRow({ label, value, max, onChange }: { label: string; value: number; max: number; onChange: (n: number) => void }) {
  return (
    <label className="size-row">
      {label}
      <input type="range" min={MIN_SCALE} max={max} step={0.05} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <span>{Math.round(value * 100)}%</span>
    </label>
  );
}

const GUIDE_COLORS: Record<GuideKind, string> = {
  center: "#ff4fd8",
  edge: "#33d6ff",
  element: "#33d6ff",
  mirror: "#ffb020",
  grid: "rgba(255,255,255,0.9)",
};

/** The optional grid (faint, center lines a little brighter) and the guides the dragged element
 *  is lined up with. Lines are 1 screen pixel whatever the preview zoom. */
function GuideLayer({ w, h, zoom, grid, guides }: { w: number; h: number; zoom: number; grid: number; guides: Guide[] }) {
  const t = 1 / zoom;
  const line = (axis: "x" | "y", pos: number, style: React.CSSProperties, key: string) => (
    <div
      key={key}
      className="hud-guide"
      style={axis === "x" ? { left: pos - t / 2, top: 0, width: t, height: h, ...style } : { top: pos - t / 2, left: 0, height: t, width: w, ...style }}
    />
  );
  const lines: React.ReactNode[] = [];
  for (let i = 1; i < grid; i++) {
    const mid = i * 2 === grid;
    const bg = mid ? "rgba(255,255,255,0.32)" : "rgba(255,255,255,0.14)";
    lines.push(line("x", (w * i) / grid, { background: bg }, `gx${i}`));
    lines.push(line("y", (h * i) / grid, { background: bg }, `gy${i}`));
  }
  guides.forEach((g, i) => {
    const color = GUIDE_COLORS[g.kind];
    lines.push(line(g.axis, g.pos, { background: color }, `g${i}`));
    if (g.kind === "mirror" && g.from !== undefined) {
      // Show what it mirrors: the other element's line and the center line between them.
      const dashed = (dir: string) => `repeating-linear-gradient(${dir}, ${color} 0 ${4 * t}px, transparent ${4 * t}px ${8 * t}px)`;
      const dir = g.axis === "x" ? "to bottom" : "to right";
      lines.push(line(g.axis, g.from, { background: dashed(dir) }, `gm${i}`));
      lines.push(line(g.axis, (g.axis === "x" ? w : h) / 2, { background: dashed(dir), opacity: 0.6 }, `gc${i}`));
    }
  });
  return <div className="hud-guides">{lines}</div>;
}

/** A center position as a percentage of the HUD (one decimal); commits on Enter or leaving. */
function PercentInput({ label, value, onChange }: { label: string; value: number; onChange: (v: number) => void }) {
  const shown = (value * 100).toFixed(1);
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    const n = Number(draft);
    if (draft.trim() !== "" && Number.isFinite(n)) onChange(clamp(n / 100, 0, 1));
    setDraft(null);
  };
  return (
    <label title={label === "X" ? t`Center left-right, as % of the HUD (50 = center)` : t`Center up-down, as % of the HUD (50 = center)`}>
      {label}
      <input
        value={draft ?? shown}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          else if (e.key === "Escape") setDraft(null);
        }}
      />
      %
    </label>
  );
}
