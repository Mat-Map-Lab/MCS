// The Actions tab's button grid (setting `actions.grid.v1`): columns × rows and the tiles placed
// in it (actionTiles.tsx). It is arranged only on LAYOUT > Actions tab; "Lock grid" freezes that
// editor. On the tab the grid always fills the panel (no scroll bar): tiles and text scale.
import { getSetting, setSetting, useSetting } from "../../core/settings";
import type { TileType } from "./actionTiles";

export interface GridTile {
  /** Unique within the grid. */
  key: string;
  type: TileType;
  /** Column / row of the top-left cell (0-based) and the span in cells. */
  x: number;
  y: number;
  w: number;
  h: number;
  /** Mode button: "quick:<n>" (the vehicle type's n-th quick mode) or a mode name. */
  mode?: string;
  /** Heading: its text, and what it shows after it ("— current: …"). */
  text?: string;
  info?: "mission" | "mode";
}

export interface ActionsGrid {
  cols: number;
  rows: number;
  locked: boolean;
  tiles: GridTile[];
}

export const MAX_COLS = 12;
export const MAX_ROWS = 24;
// v2: rows keep the normal button height (no longer stretched to the panel) and the default has
// section headings like the original tab.
const KEY = "actions.grid.v2";

let n = 0;
export const newTileKey = () => `t${Date.now().toString(36)}${(n++).toString(36)}`;

const t = (type: TileType, x: number, y: number, w = 1, h = 1, mode?: string): GridTile => ({ key: `${type}-${x}-${y}`, type, x, y, w, h, ...(mode ? { mode } : {}) });
const heading = (y: number, text: string, info?: GridTile["info"]): GridTile => ({ ...t("heading", 0, y, 4), text, ...(info ? { info } : {}) });

/** The default: the original Actions tab (headed sections) as a 4 × 13 grid. */
export const DEFAULT_GRID: ActionsGrid = {
  cols: 4,
  rows: 13,
  locked: false,
  tiles: [
    heading(0, "Arming"),
    t("arm", 0, 1), t("force", 1, 1), t("armedState", 2, 1), t("safety", 3, 1),
    heading(2, "Mission", "mission"),
    t("wpPick", 0, 3, 3), t("restartMission", 3, 3),
    t("wpPrev", 0, 4, 2), t("wpNext", 2, 4, 2),
    heading(5, "Flight mode", "mode"),
    t("modeSelect", 0, 6, 4),
    t("mode", 0, 7, 1, 1, "quick:0"), t("mode", 1, 7, 1, 1, "quick:1"), t("mode", 2, 7, 1, 1, "quick:2"), t("mode", 3, 7, 1, 1, "quick:3"),
    t("mode", 0, 8, 1, 1, "quick:4"), t("mode", 1, 8, 1, 1, "quick:5"), t("mode", 2, 8, 1, 1, "quick:6"),
    heading(9, "Speed, altitude & loiter radius"),
    t("speed", 0, 10, 4),
    t("altitude", 0, 11, 4),
    t("loiter", 0, 12, 4),
  ],
};

const overlaps = (a: GridTile, b: GridTile) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

/** Does `tile` fit (inside the grid, on no other tile)? `ignore` = its own key when moving it. */
export function fits(g: Pick<ActionsGrid, "cols" | "rows" | "tiles">, tile: GridTile, ignore = tile.key): boolean {
  if (tile.x < 0 || tile.y < 0 || tile.w < 1 || tile.h < 1 || tile.x + tile.w > g.cols || tile.y + tile.h > g.rows) return false;
  return !g.tiles.some((o) => o.key !== ignore && overlaps(o, tile));
}

/** The first free place for a w × h tile (left to right, top to bottom), or null. */
export function freeSpot(g: ActionsGrid, w: number, h: number): { x: number; y: number } | null {
  for (let y = 0; y + h <= g.rows; y++) {
    for (let x = 0; x + w <= g.cols; x++) {
      if (fits(g, { key: "", type: "arm", x, y, w, h }, "")) return { x, y };
    }
  }
  return null;
}

/** A valid grid from anything saved: sizes clamped, tiles outside or on top of others dropped. */
function clean(s: Partial<ActionsGrid> | null | undefined): ActionsGrid {
  if (!s || !Array.isArray(s.tiles)) return structuredClone(DEFAULT_GRID);
  const cols = Math.max(1, Math.min(MAX_COLS, Math.round(Number(s.cols)) || DEFAULT_GRID.cols));
  const rows = Math.max(1, Math.min(MAX_ROWS, Math.round(Number(s.rows)) || DEFAULT_GRID.rows));
  const g: ActionsGrid = { cols, rows, locked: !!s.locked, tiles: [] };
  for (const raw of s.tiles) {
    const tile: GridTile = {
      key: String(raw.key ?? newTileKey()),
      type: raw.type,
      x: Math.round(Number(raw.x)),
      y: Math.round(Number(raw.y)),
      w: Math.max(1, Math.round(Number(raw.w)) || 1),
      h: Math.max(1, Math.round(Number(raw.h)) || 1),
      ...(typeof raw.mode === "string" ? { mode: raw.mode } : {}),
      ...(typeof raw.text === "string" ? { text: raw.text.slice(0, 60) } : {}),
      ...(raw.info === "mission" || raw.info === "mode" ? { info: raw.info } : {}),
    };
    if (g.tiles.some((o) => o.key === tile.key)) tile.key = newTileKey();
    if (fits(g, tile)) g.tiles.push(tile);
  }
  return g;
}

export function getGrid(): ActionsGrid {
  return clean(getSetting<Partial<ActionsGrid> | null>(KEY, null));
}

export function useGrid(): ActionsGrid {
  useSetting<Partial<ActionsGrid> | null>(KEY, null);
  return getGrid();
}

export function setGrid(g: ActionsGrid) {
  setSetting<ActionsGrid>(KEY, g);
}

export function resetGrid() {
  setSetting<ActionsGrid | null>(KEY, { ...structuredClone(DEFAULT_GRID), locked: getGrid().locked });
}
