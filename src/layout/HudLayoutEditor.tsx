// LAYOUT > HUD: drag HUD elements on a live preview, resize them (mouse wheel or slider), show or
// hide them. Changes save immediately (settings) and the DATA screen's HUD follows live.
import { useEffect, useRef, useState } from "react";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { HorizonEditor } from "./HorizonEditor";
import { HudCanvas, dataHudSizeStore } from "../panels/hud/HudCanvas";
import {
  HUD_LAYOUT_KEY,
  HUD_WIDGETS,
  type HudLayout,
  WIDGET_BY_ID,
  type WidgetPlacement,
  getHudLayout,
  resetHudLayout,
  setHudLayout,
  widgetBox,
} from "../panels/hud/hudWidgets";

/** "match" previews at the DATA screen HUD's exact size (zoomed to fit), so it is 1:1. */
const ASPECTS: { id: string; label: string; ratio: number }[] = [
  { id: "match", label: "Match DATA HUD", ratio: 0 },
  { id: "4:3", label: "4:3", ratio: 4 / 3 },
  { id: "16:9", label: "16:9", ratio: 16 / 9 },
  { id: "1:1", label: "Square", ratio: 1 },
  { id: "3:4", label: "Tall", ratio: 3 / 4 },
];
const MIN_SCALE = 0.4;
const MAX_SCALE = 3;
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

export function HudLayoutEditor() {
  // Re-render on any layout change; read the merged layout (defaults + saved).
  useSetting(HUD_LAYOUT_KEY, {});
  const layout = getHudLayout();
  const [source, setSource] = useSetting<"demo" | "live">("layout.hud.preview", "demo");
  const [aspect, setAspect] = useSetting<string>("layout.hud.shape", "match");
  const dataHud = useStore(dataHudSizeStore);
  const [selected, setSelected] = useState<string | null>(null);
  /** The HUD's logical size (layout is computed at this size) and the zoom it is shown at. */
  const [frame, setFrame] = useState({ w: 0, h: 0, zoom: 1 });
  const stageRef = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: string; px: number; py: number; x0: number; y0: number } | null>(null);
  const matching = aspect === "match" && !!dataHud;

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

  /** Where an element's box is actually drawn, as a centre fraction (it may be pushed in from
   *  an edge), so dragging/nudging starts from what you see. */
  const drawnCentre = (id: string) => {
    const b = widgetBox(WIDGET_BY_ID.get(id)!, getHudLayout()[id], frame.w, frame.h);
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
    const c = drawnCentre(id);
    drag.current = { id, px: e.clientX, py: e.clientY, x0: c.x, y0: c.y };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d || !frame.w) return;
    // Screen pixels → HUD pixels (the preview may be zoomed) → fractions.
    update(d.id, {
      x: clamp(d.x0 + (e.clientX - d.px) / frame.zoom / frame.w, 0, 1),
      y: clamp(d.y0 + (e.clientY - d.py) / frame.zoom / frame.h, 0, 1),
    });
  };
  const onPointerUp = () => (drag.current = null);

  const onWheel = (e: React.WheelEvent, id: string) => {
    const p = getHudLayout()[id];
    update(id, { scale: clamp(+(p.scale * (e.deltaY < 0 ? 1.06 : 1 / 1.06)).toFixed(3), MIN_SCALE, MAX_SCALE) });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!selected || !frame.w) return;
    const step = e.shiftKey ? 10 : 1;
    const p = drawnCentre(selected);
    const moves: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const m = moves[e.key];
    if (m) {
      e.preventDefault();
      update(selected, { x: clamp(p.x + (m[0] * step) / frame.w, 0, 1), y: clamp(p.y + (m[1] * step) / frame.h, 0, 1) });
    } else if (e.key === "Escape") setSelected(null);
  };

  const sel = selected ? WIDGET_BY_ID.get(selected) : undefined;
  const selP = selected ? layout[selected] : undefined;

  return (
    <div className="hud-editor">
      <div className="hud-editor-main">
        <div className="hud-editor-toolbar">
          <span className="muted">Preview</span>
          <label><input type="radio" checked={source === "demo"} onChange={() => setSource("demo")} /> Sample data</label>
          <label><input type="radio" checked={source === "live"} onChange={() => setSource("live")} /> Live vehicle</label>
          <span className="sep" />
          <span className="muted">Shape</span>
          <select
            value={aspect}
            onChange={(e) => setAspect(e.target.value)}
            title="Match DATA HUD previews at the exact size of the HUD on the DATA screen (what you see is what you get); the other shapes check how the layout adapts"
          >
            {ASPECTS.map((a) => (
              <option key={a.id} value={a.id}>
                {a.id === "match" ? (dataHud ? `Match DATA HUD (${dataHud.w}×${dataHud.h})` : "Match DATA HUD (open DATA once)") : a.label}
              </option>
            ))}
          </select>
          <span className="sep" />
          <span className="muted hint">Drag to move · scroll to resize · arrows nudge (Shift ×10)</span>
        </div>
        <div className="hud-editor-stage" ref={stageRef} tabIndex={0} onKeyDown={onKeyDown} onPointerDown={() => setSelected(null)}>
          <div className="hud-editor-frame" style={{ width: frame.w * frame.zoom, height: frame.h * frame.zoom }}>
           <div
            className="hud-editor-zoom"
            style={{ width: frame.w, height: frame.h, transform: matching ? `scale(${frame.zoom})` : undefined }}
           >
            <HudCanvas source={source} editing redrawKey={source} resolution={matching ? frame.zoom : 1} />
            <div className="hud-editor-overlay" onPointerMove={onPointerMove} onPointerUp={onPointerUp}>
              {frame.w > 0 &&
                HUD_WIDGETS.filter((w) => layout[w.id].visible).map((def) => {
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
      </div>

      <aside className="hud-editor-side">
        <div className="side-head">
          <span>HUD elements</span>
          <button onClick={() => { resetHudLayout(); setSelected(null); }} title="Put every element back to its default place and size">
            Reset all
          </button>
        </div>
        <div className="hud-element-list">
          {HUD_WIDGETS.map((def) => (
            <label key={def.id} className={`hud-element ${selected === def.id ? "selected" : ""}`} title={def.hint}>
              <input
                type="checkbox"
                checked={layout[def.id].visible}
                onChange={(e) => update(def.id, { visible: e.target.checked })}
              />
              <span onClick={(e) => { e.preventDefault(); setSelected(def.id); }}>{def.label}</span>
            </label>
          ))}
        </div>
        {sel && selP && (
          <div className="hud-element-detail">
            <div className="detail-title">{sel.label}</div>
            <div className="muted small">{sel.hint}</div>
            <label className="size-row">
              Size
              <input
                type="range"
                min={MIN_SCALE}
                max={MAX_SCALE}
                step={0.05}
                value={selP.scale}
                onChange={(e) => update(sel.id, { scale: Number(e.target.value) })}
              />
              <span>{Math.round(selP.scale * 100)}%</span>
            </label>
            <div className="detail-actions">
              <button onClick={() => update(sel.id, { visible: !selP.visible })}>{selP.visible ? "Hide" : "Show"}</button>
              <button onClick={() => resetHudLayout(sel.id)}>Reset element</button>
            </div>
          </div>
        )}
        <HorizonEditor />
      </aside>
    </div>
  );
}
