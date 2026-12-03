// LAYOUT > Actions tab: the tab's button grid (the only place it can be arranged). Columns ×
// rows; drag a tile to move it, drag its corner to resize it (it must stay on free cells); add
// and remove tiles; "Lock grid" freezes it all. Below: how the tab's risky buttons confirm.
import { useRef, useState } from "react";
import { useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { DEMO_VEHICLE } from "../panels/hud/hudDemo";
import { ActionsGridView } from "../panels/actions/ActionsPanel";
import {
  type ActionsGrid, DEFAULT_GRID, type GridTile, MAX_COLS, MAX_ROWS, fits, freeSpot, newTileKey, resetGrid, setGrid, useGrid,
} from "../panels/actions/actionsGrid";
import { QUICK_MODES, QUICK_SLOTS, TILE_BY_TYPE, TILE_DEFS, type TileType, tileName, useModes } from "../panels/actions/actionTiles";
import { ConfirmButton } from "../shell/ConfirmButton";
import { ConfirmTable } from "./ConfirmationsEditor";

const STAGE_W = 620;
/** Same as a full-size row on the tab (ActionsPanel ROW), so the preview looks like it. */
const ROW_H = 30;
const GAP = 4;
const PAD = 6;

/** Every mode name any firmware's quick list uses (for a fixed-mode button), sorted. */
const MODE_NAMES = [...new Set(Object.values(QUICK_MODES).flat())].sort((a, b) => a.localeCompare(b));

export function ActionsLayoutEditor() {
  const grid = useGrid();
  const live = useThrottledStore(vehicleStore, 500);
  // The preview shows the connected vehicle, else sample data (sysid 0: modes by firmware).
  const v = live ?? { ...DEMO_VEHICLE, sysid: 0, outputsActive: false };
  const modes = useModes(v);
  const [selected, setSelected] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const sel = grid.tiles.find((t) => t.key === selected) ?? null;
  const locked = grid.locked;

  const save = (g: ActionsGrid) => {
    setGrid(g);
    setNote(null);
  };
  const changed = JSON.stringify({ ...grid, locked: false }) !== JSON.stringify({ ...DEFAULT_GRID, locked: false });

  const resize = (cols: number, rows: number) => {
    const out = grid.tiles.find((t) => t.x + t.w > cols || t.y + t.h > rows);
    if (out) {
      setNote(`"${tileName(out)}" is in the way: move or remove it first.`);
      return;
    }
    save({ ...grid, cols, rows });
  };

  const add = (type: TileType) => {
    const def = TILE_BY_TYPE.get(type)!;
    // Its usual size if there's room, else as small as it gets.
    const w = Math.min(def.w, grid.cols);
    const spot = freeSpot(grid, w, def.h) ?? freeSpot(grid, 1, 1);
    if (!spot) {
      setNote("No free cell: add a row or a column, or remove a tile.");
      return;
    }
    const size = freeSpot(grid, w, def.h) ? { w, h: def.h } : { w: 1, h: 1 };
    const tile: GridTile = {
      key: newTileKey(),
      type,
      ...spot,
      ...size,
      ...(def.hasMode ? { mode: "quick:0" } : {}),
      ...(type === "heading" ? { text: "Heading" } : {}),
    };
    save({ ...grid, tiles: [...grid.tiles, tile] });
    setSelected(tile.key);
  };

  const update = (t: GridTile) => save({ ...grid, tiles: grid.tiles.map((x) => (x.key === t.key ? t : x)) });
  const remove = (t: GridTile) => {
    save({ ...grid, tiles: grid.tiles.filter((x) => x.key !== t.key) });
    setSelected(null);
  };

  return (
    <div className="layout-page">
      <div className="layout-page-head">
        <h2>Actions tab</h2>
        <ConfirmButton label="Default grid" confirmLabel="Replace with the default?" disabled={locked || !changed} onConfirm={() => { resetGrid(); setSelected(null); }} />
      </div>
      <p className="muted small layout-page-intro">
        The Actions tab is a grid of tiles, arranged only here. Drag a tile to move it and drag its corner to make it
        span more cells; it can only go on free cells. On the tab the grid always fits the panel: the tiles and their
        text get smaller or larger with it, so there is never a scroll bar.
      </p>

      <div className="act-editor-bar">
        <label>
          Columns{" "}
          <select value={grid.cols} disabled={locked} onChange={(e) => resize(Number(e.target.value), grid.rows)}>
            {Array.from({ length: MAX_COLS }, (_, i) => i + 1).map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
        <label>
          Rows{" "}
          <select value={grid.rows} disabled={locked} onChange={(e) => resize(grid.cols, Number(e.target.value))}>
            {Array.from({ length: MAX_ROWS }, (_, i) => i + 1).map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
        <select className="act-add" value="" disabled={locked} onChange={(e) => e.target.value && add(e.target.value as TileType)}>
          <option value="">＋ Add a tile…</option>
          {[...new Set(TILE_DEFS.map((d) => d.group))].map((g) => (
            <optgroup key={g} label={g}>
              {TILE_DEFS.filter((d) => d.group === g).map((d) => (
                <option key={d.type} value={d.type} title={d.hint}>{d.label}</option>
              ))}
            </optgroup>
          ))}
        </select>
        <span className="logic-spacer" />
        <label className={`act-lock ${locked ? "on" : ""}`} title="Freeze the grid: no moving, resizing, adding or removing tiles until unlocked">
          <input type="checkbox" checked={locked} onChange={(e) => { save({ ...grid, locked: e.target.checked }); setSelected(null); }} />
          {locked ? "🔒 Grid locked" : "Lock grid"}
        </label>
      </div>
      {note && <div className="small act-note">{note}</div>}

      <div className="act-editor">
        <GridStage grid={grid} v={v} modes={modes} locked={locked} selected={selected} onSelect={setSelected} onChange={save} onRefused={setNote} />
        <aside className="act-detail">
          {sel ? (
            <>
              <div className="detail-title">{tileName(sel)}</div>
              <div className="muted small">{TILE_BY_TYPE.get(sel.type)?.hint}</div>
              {TILE_BY_TYPE.get(sel.type)?.hasMode && (
                <label className="act-detail-row">
                  Mode{" "}
                  <select value={sel.mode ?? "quick:0"} disabled={locked} onChange={(e) => update({ ...sel, mode: e.target.value })}>
                    <optgroup label="Quick mode (follows the vehicle type)">
                      {Array.from({ length: QUICK_SLOTS }, (_, i) => (
                        <option key={i} value={`quick:${i}`}>
                          Quick {i + 1} ({QUICK_MODES.ArduPlane[i] ?? "–"} / {QUICK_MODES.ArduCopter[i] ?? "–"})
                        </option>
                      ))}
                    </optgroup>
                    <optgroup label="Always this mode">
                      {MODE_NAMES.map((m) => <option key={m} value={m}>{m}</option>)}
                    </optgroup>
                  </select>
                </label>
              )}
              {sel.type === "heading" && (
                <>
                  <label className="act-detail-row">
                    Text{" "}
                    <input value={sel.text ?? ""} maxLength={60} disabled={locked} onChange={(e) => update({ ...sel, text: e.target.value })} />
                  </label>
                  <label className="act-detail-row">
                    Also show{" "}
                    <select value={sel.info ?? ""} disabled={locked} onChange={(e) => update({ ...sel, info: (e.target.value || undefined) as GridTile["info"] })}>
                      <option value="">Nothing</option>
                      <option value="mode">The current flight mode</option>
                      <option value="mission">The current mission item</option>
                    </select>
                  </label>
                </>
              )}
              <div className="muted small act-detail-row">
                {sel.w} × {sel.h} cell{sel.w * sel.h === 1 ? "" : "s"}, column {sel.x + 1}, row {sel.y + 1}
              </div>
              <ConfirmButton label="Remove tile" confirmId="delete" confirmLabel="Remove it?" disabled={locked} onConfirm={() => remove(sel)} />
            </>
          ) : (
            <div className="muted small">
              {locked ? "The grid is locked. Untick Lock grid to change it." : "Click a tile to choose its options or remove it."}
              <br />
              <br />
              Quick mode buttons show the vehicle type's usual modes (Plane: Auto, Loiter, RTL…; Copter: Auto, Loiter, RTL,
              AltHold…). A cell stays empty when the vehicle has no such mode.
            </div>
          )}
        </aside>
      </div>

      <h3 className="layout-page-sub">Confirmations</h3>
      <p className="muted small layout-page-intro">
        How the tab's risky buttons ask before acting. Every button in MCS that asks is on LAYOUT › Confirmations.
      </p>
      <ConfirmTable where="Actions tab" />
    </div>
  );
}

interface Drag {
  key: string;
  kind: "move" | "size";
  px: number;
  py: number;
  /** Where it would go now. */
  target: GridTile;
}

/** The preview (real tiles, not clickable) with a layer on top for selecting, moving and
 *  resizing tiles cell by cell. */
function GridStage(props: {
  grid: ActionsGrid;
  v: Parameters<typeof ActionsGridView>[0]["v"];
  modes: Parameters<typeof ActionsGridView>[0]["modes"];
  locked: boolean;
  selected: string | null;
  onSelect: (k: string | null) => void;
  onChange: (g: ActionsGrid) => void;
  onRefused: (msg: string) => void;
}) {
  const { grid, locked } = props;
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const H = PAD * 2 + grid.rows * ROW_H + GAP * (grid.rows - 1);
  const cellW = (STAGE_W - 2 * PAD - GAP * (grid.cols - 1)) / grid.cols;
  const box = (t: { x: number; y: number; w: number; h: number }) => ({
    left: PAD + t.x * (cellW + GAP),
    top: PAD + t.y * (ROW_H + GAP),
    width: t.w * cellW + (t.w - 1) * GAP,
    height: t.h * ROW_H + (t.h - 1) * GAP,
  });

  const start = (e: React.PointerEvent, t: GridTile, kind: Drag["kind"]) => {
    e.stopPropagation();
    props.onSelect(t.key);
    if (locked || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const d = { key: t.key, kind, px: e.clientX, py: e.clientY, target: t };
    dragRef.current = d;
    setDrag(d);
  };
  const move = (e: React.PointerEvent) => {
    const d = dragRef.current;
    if (!d) return;
    const t = grid.tiles.find((x) => x.key === d.key)!;
    const dc = Math.round((e.clientX - d.px) / (cellW + GAP));
    const dr = Math.round((e.clientY - d.py) / (ROW_H + GAP));
    const target =
      d.kind === "move"
        ? { ...t, x: Math.max(0, Math.min(grid.cols - t.w, t.x + dc)), y: Math.max(0, Math.min(grid.rows - t.h, t.y + dr)) }
        : { ...t, w: Math.max(1, Math.min(grid.cols - t.x, t.w + dc)), h: Math.max(1, Math.min(grid.rows - t.y, t.h + dr)) };
    const next = { ...d, target };
    dragRef.current = next;
    setDrag(next);
  };
  const end = () => {
    const d = dragRef.current;
    dragRef.current = null;
    setDrag(null);
    if (!d) return;
    const t = grid.tiles.find((x) => x.key === d.key)!;
    if (d.target.x === t.x && d.target.y === t.y && d.target.w === t.w && d.target.h === t.h) return;
    if (fits(grid, d.target)) props.onChange({ ...grid, tiles: grid.tiles.map((x) => (x.key === d.key ? d.target : x)) });
    else props.onRefused("Those cells are taken: a tile can only go on free cells.");
  };

  const targetFits = drag ? fits(grid, drag.target) : true;
  return (
    <div className={`act-stage ${locked ? "locked" : ""}`} style={{ width: STAGE_W, height: H }} onPointerDown={() => props.onSelect(null)}>
      {/* Cell guides under the preview, so they show only in empty cells. */}
      <div className="act-stage-layer act-stage-cells">
        {Array.from({ length: grid.rows * grid.cols }, (_, i) => (
          <div key={i} className="act-cell" style={box({ x: i % grid.cols, y: Math.floor(i / grid.cols), w: 1, h: 1 })} />
        ))}
      </div>
      <div className="act-stage-preview">
        <ActionsGridView grid={grid} v={props.v} modes={props.modes} preview />
      </div>
      <div className="act-stage-layer" onPointerMove={move} onPointerUp={end} onPointerCancel={end}>
        {grid.tiles.map((t) => (
          <div
            key={t.key}
            className={`act-box ${props.selected === t.key ? "selected" : ""} ${drag?.key === t.key ? "dragging" : ""}`}
            style={box(t)}
            title={locked ? `${tileName(t)} (grid locked)` : `${tileName(t)}: drag to move`}
            onPointerDown={(e) => start(e, t, "move")}
          >
            {props.selected === t.key && <span className="act-box-label">{tileName(t)}</span>}
            {!locked && <span className="act-box-size" title="Drag to change the size" onPointerDown={(e) => start(e, t, "size")} />}
          </div>
        ))}
        {drag && <div className={`act-ghost ${targetFits ? "ok" : "bad"}`} style={box(drag.target)} />}
      </div>
    </div>
  );
}
