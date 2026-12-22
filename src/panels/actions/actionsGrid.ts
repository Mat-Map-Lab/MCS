// The Actions tab's button grids: columns × rows and the tiles placed in them (actionTiles.tsx).
// Arranged only on LAYOUT > Actions tab; "Lock grid" freezes that editor. On the tab the grid
// always fills the panel (no scroll bar): tiles and text scale.
//
// Presets: "Main" (setting `actions.grid.v2`, as before presets existed) and up to MAX_PRESETS
// more (`actions.presets.v1`), each used automatically for the vehicle types ticked on it. A type
// is ticked on one preset at most; Main is used for every type no other preset has. The lock is
// one for all (Main's `locked`).
import { t } from "@lingui/core/macro";
import { getSetting, setSetting, useSetting } from "../../core/settings";
import type { VehicleClass } from "../../core/types";
import { validColor } from "../../shell/buttonColor";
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
  /** A user's button / switch (SYSTEM > Buttons & Switches): its id. */
  control?: string;
  /** Its button's color ("#rrggbb"), on tiles that can have one (TileDef `color`). A user's
   *  button / switch has its own instead (LogicControl `color`). */
  color?: string;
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

const cell = (type: TileType, x: number, y: number, w = 1, h = 1, mode?: string): GridTile => ({
  key: `${type}-${x}-${y}`,
  type,
  x,
  y,
  w,
  h,
  ...(mode ? { mode } : {}),
});
const heading = (y: number, text: string, info?: GridTile["info"], w = 4): GridTile => ({ ...cell("heading", 0, y, w), text, ...(info ? { info } : {}) });

/** The default: the original Actions tab (headed sections), with Reboot Vehicle above Force and
 *  Do Action under the arming row, as a 4 × 14 grid. */
export const DEFAULT_GRID: ActionsGrid = {
  cols: 4,
  rows: 14,
  locked: false,
  tiles: [
    heading(0, "Arming", undefined, 1),
    cell("reboot", 1, 0),
    cell("arm", 0, 1),
    cell("force", 1, 1),
    cell("armedState", 2, 1),
    cell("safety", 3, 1),
    cell("doAction", 0, 2, 4),
    heading(3, "Mission", "mission"),
    cell("wpPick", 0, 4, 2),
    cell("restartMission", 2, 4),
    cell("wpPrev", 0, 5, 2),
    cell("wpNext", 2, 5, 2),
    heading(6, "Flight mode", "mode"),
    cell("modeSelect", 0, 7, 2),
    cell("mode", 0, 8, 1, 1, "quick:0"),
    cell("mode", 1, 8, 1, 1, "quick:1"),
    cell("mode", 2, 8, 1, 1, "quick:2"),
    cell("mode", 3, 8, 1, 1, "quick:3"),
    cell("mode", 0, 9, 1, 1, "quick:4"),
    cell("mode", 1, 9, 1, 1, "quick:5"),
    cell("mode", 2, 9, 1, 1, "quick:6"),
    heading(10, "Speed, altitude & loiter radius"),
    cell("speed", 0, 11, 4),
    cell("altitude", 0, 12, 4),
    cell("loiter", 0, 13, 4),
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

/** Where a new tile of usual size w × h dropped on cell (x, y) goes: that size with its top-left
 *  on the cell (moved left / up to stay inside the grid), else 1 × 1 on the cell. `ok` false =
 *  neither fits (the usual size is returned, to show where it would have gone). */
export function dropSpot(g: ActionsGrid, w: number, h: number, x: number, y: number): { x: number; y: number; w: number; h: number; ok: boolean } {
  const cw = Math.min(w, g.cols);
  const ch = Math.min(h, g.rows);
  const full = { x: Math.max(0, Math.min(g.cols - cw, x)), y: Math.max(0, Math.min(g.rows - ch, y)), w: cw, h: ch };
  if (fits(g, { key: "", type: "arm", ...full }, "")) return { ...full, ok: true };
  const one = { x, y, w: 1, h: 1 };
  if (fits(g, { key: "", type: "arm", ...one }, "")) return { ...one, ok: true };
  return { ...full, ok: false };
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
      ...(typeof raw.control === "string" ? { control: raw.control } : {}),
      ...(validColor(raw.color) ? { color: validColor(raw.color)! } : {}),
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

// ------------------------------------------------------------------ presets

export const MAIN = "main";
const PRESETS_KEY = "actions.presets.v1";
/** Presets besides Main. */
export const MAX_PRESETS = 8;

/** The vehicle types a preset can be ticked for, in the order shown ("other" always uses Main). */
// Labels are getters: read when shown, in the language of the moment.
export const PRESET_VEHICLES: { id: VehicleClass; label: string }[] = [
  {
    id: "plane",
    get label() {
      return t`Fixed wing`;
    },
  },
  {
    id: "vtol",
    get label() {
      return t`VTOL / QuadPlane`;
    },
  },
  {
    id: "copter",
    get label() {
      return t`Multicopter`;
    },
  },
  {
    id: "heli",
    get label() {
      return t`Helicopter`;
    },
  },
  {
    id: "rover",
    get label() {
      return t({ message: "Rover", context: "kind of vehicle" });
    },
  },
  {
    id: "boat",
    get label() {
      return t({ message: "Boat", context: "kind of vehicle" });
    },
  },
  {
    id: "sub",
    get label() {
      return t({ message: "Sub", context: "kind of vehicle: submarine" });
    },
  },
];
const VEHICLE_IDS = new Set<string>(PRESET_VEHICLES.map((p) => p.id));

export interface ActionsPreset {
  id: string;
  name: string;
  /** Used automatically for these vehicle types. */
  vehicles: VehicleClass[];
  /** Its `locked` is not used: the lock is Main's. */
  grid: ActionsGrid;
}

export interface ActionsPresets {
  /** Main's name (its grid is `actions.grid.v2`). */
  mainName: string;
  presets: ActionsPreset[];
}

/** Valid presets from anything saved: unique ids, known vehicle types each on one preset only. */
function cleanPresets(s: Partial<ActionsPresets> | null | undefined): ActionsPresets {
  const out: ActionsPresets = { mainName: typeof s?.mainName === "string" && s.mainName.trim() ? s.mainName.slice(0, 40) : "Main", presets: [] };
  const taken = new Set<string>();
  for (const raw of Array.isArray(s?.presets) ? s.presets : []) {
    if (!raw || typeof raw !== "object" || out.presets.length >= MAX_PRESETS) continue;
    const id = String(raw.id ?? "");
    if (!id || id === MAIN || out.presets.some((p) => p.id === id)) continue;
    const vehicles = (Array.isArray(raw.vehicles) ? raw.vehicles : []).filter((c): c is VehicleClass => VEHICLE_IDS.has(c) && !taken.has(c));
    vehicles.forEach((c) => taken.add(c));
    out.presets.push({
      id,
      name: typeof raw.name === "string" && raw.name.trim() ? raw.name.slice(0, 40) : "Preset",
      vehicles,
      grid: { ...clean(raw.grid), locked: false },
    });
  }
  return out;
}

export function getPresets(): ActionsPresets {
  return cleanPresets(getSetting<Partial<ActionsPresets> | null>(PRESETS_KEY, null));
}

/** The presets, re-rendering when they or Main's grid change. */
export function usePresets(): ActionsPresets {
  useSetting<Partial<ActionsPresets> | null>(PRESETS_KEY, null);
  useSetting<Partial<ActionsGrid> | null>(KEY, null);
  return getPresets();
}

function savePresets(p: ActionsPresets) {
  setSetting<ActionsPresets>(PRESETS_KEY, p);
}

/** A preset's name as shown: the built-in names ("Main", "Preset 3") are stored in English and
 *  shown in the language of the moment; a name the user gave as it is. */
export function shownPresetName(name: string): string {
  if (name === "Main") return t({ message: "Main", context: "the main Actions tab preset" });
  if (name === "Preset") return t({ message: "Preset", context: "an Actions tab preset" });
  const m = /^Preset (\d+)$/.exec(name);
  if (m) {
    const n = m[1];
    return t({ message: `Preset ${n}`, context: "an Actions tab preset" });
  }
  return name;
}

/** A preset's name, as shown. */
export function presetName(id: string, p = getPresets()): string {
  return shownPresetName(id === MAIN ? p.mainName : (p.presets.find((x) => x.id === id)?.name ?? p.mainName));
}

/** The preset the Actions tab uses for a vehicle type. */
export function presetFor(cls: VehicleClass | null | undefined, p = getPresets()): string {
  return (cls && p.presets.find((x) => x.vehicles.includes(cls))?.id) || MAIN;
}

/** The vehicle types a preset is used for (Main: every type no other preset has). */
export function vehiclesOf(id: string, p = getPresets()): VehicleClass[] {
  return PRESET_VEHICLES.map((v) => v.id).filter((c) => presetFor(c, p) === id);
}

/** A preset's grid, with the one lock (an unknown id = Main's). */
export function getPresetGrid(id: string, p = getPresets()): ActionsGrid {
  const main = getGrid();
  const preset = id === MAIN ? null : p.presets.find((x) => x.id === id);
  return preset ? { ...preset.grid, locked: main.locked } : main;
}

/** Change a preset's grid; a change of `locked` locks / unlocks them all. */
export function setPresetGrid(id: string, g: ActionsGrid) {
  const p = getPresets();
  if (id === MAIN || !p.presets.some((x) => x.id === id)) return setGrid(g);
  if (g.locked !== getGrid().locked) setGrid({ ...getGrid(), locked: g.locked });
  savePresets({ ...p, presets: p.presets.map((x) => (x.id === id ? { ...x, grid: { ...g, locked: false } } : x)) });
}

/** The grid the Actions tab shows for this vehicle (its type's preset). */
export function useTabGrid(cls: VehicleClass | null | undefined): ActionsGrid {
  const p = usePresets();
  return getPresetGrid(presetFor(cls, p), p);
}

/** A new preset holding a copy of `grid`, ticked for no vehicle; its id, or null when there are
 *  MAX_PRESETS already. */
export function addPreset(grid: ActionsGrid): string | null {
  const p = getPresets();
  if (p.presets.length >= MAX_PRESETS) return null;
  const names = new Set([p.mainName, ...p.presets.map((x) => x.name)]);
  let n = p.presets.length + 2;
  while (names.has(`Preset ${n}`)) n++;
  const id = `p${newTileKey()}`;
  savePresets({ ...p, presets: [...p.presets, { id, name: `Preset ${n}`, vehicles: [], grid: { ...structuredClone(grid), locked: false } }] });
  return id;
}

export function renamePreset(id: string, name: string) {
  const p = getPresets();
  const n = name.slice(0, 40);
  if (id === MAIN) savePresets({ ...p, mainName: n });
  else savePresets({ ...p, presets: p.presets.map((x) => (x.id === id ? { ...x, name: n } : x)) });
}

export function deletePreset(id: string) {
  const p = getPresets();
  savePresets({ ...p, presets: p.presets.filter((x) => x.id !== id) });
}

/** The presets whose grid has this button / switch (their names). */
export function presetsWithControl(control: string): string[] {
  const p = getPresets();
  return [MAIN, ...p.presets.map((x) => x.id)].filter((id) => getPresetGrid(id, p).tiles.some((t) => t.control === control)).map((id) => presetName(id, p));
}

/** A button / switch was deleted: take its tiles off every preset. */
export function removeControlTiles(control: string) {
  const main = getGrid();
  if (main.tiles.some((t) => t.control === control)) setGrid({ ...main, tiles: main.tiles.filter((t) => t.control !== control) });
  const p = getPresets();
  if (p.presets.some((x) => x.grid.tiles.some((t) => t.control === control))) {
    savePresets({ ...p, presets: p.presets.map((x) => ({ ...x, grid: { ...x.grid, tiles: x.grid.tiles.filter((t) => t.control !== control) } })) });
  }
}

/** Tick / untick a vehicle type on a preset. Ticking takes it off any other preset; Main is
 *  never ticked (it has what no other preset has). */
export function setPresetVehicle(id: string, cls: VehicleClass, on: boolean) {
  if (id === MAIN) return;
  const p = getPresets();
  savePresets({
    ...p,
    presets: p.presets.map((x) => {
      const rest = x.vehicles.filter((c) => c !== cls);
      return { ...x, vehicles: x.id === id && on ? [...rest, cls] : rest };
    }),
  });
}
