// LAYOUT > Actions tab: the button bank, every button the grid can hold. One entry per tile type,
// except mode buttons (one per quick slot: each is a different button) and the user's own
// buttons / switches (one each, SYSTEM > Buttons & Switches). Headings can be placed any number
// of times, so they are never "used".
import type { LogicControl } from "../logic/model";
import type { ActionsGrid, GridTile } from "../panels/actions/actionsGrid";
import { QUICK_SLOTS, TILE_DEFS, type TileDef, type TileType } from "../panels/actions/actionTiles";

export interface BankItem {
  /** Unique in the bank: the tile type, or "mode:quick:<n>". */
  id: string;
  type: TileType;
  /** Mode buttons: "quick:<n>". */
  mode?: string;
  /** A user's button / switch: its id. */
  control?: string;
  label: string;
  hint: string;
  group: TileDef["group"];
  /** Usual size in cells. */
  w: number;
  h: number;
  /** Can be on the grid any number of times (a heading): never hidden as used. */
  repeatable: boolean;
}

/** Every entry, with these buttons / switches of the user's. */
export const bankItems = (controls: LogicControl[]): BankItem[] =>
  TILE_DEFS.flatMap((d): BankItem[] => {
    const base = { type: d.type, hint: d.hint, group: d.group, w: d.w, h: d.h, repeatable: d.type === "heading" };
    if (d.perControl) {
      return controls.map((c) => ({
        ...base,
        id: `control:${c.id}`,
        control: c.id,
        label: c.name || "(unnamed)",
        hint: `Your ${c.type} (SETTINGS > Buttons & Switches)`,
      }));
    }
    if (!d.hasMode) return [{ ...base, id: d.type, label: d.label }];
    return Array.from({ length: QUICK_SLOTS }, (_, i) => ({
      ...base,
      id: `mode:quick:${i}`,
      mode: `quick:${i}`,
      label: `Quick mode ${i + 1}`,
      hint: `The vehicle type's quick mode ${i + 1} (pick a fixed mode instead in the tile's options)`,
    }));
  });

export const BANK_GROUPS = [...new Set(TILE_DEFS.map((d) => d.group))];

/** The grid's tiles that are this bank entry (empty for a heading: it's never used up). */
export function tilesOf(grid: ActionsGrid, item: BankItem): GridTile[] {
  if (item.repeatable) return [];
  return grid.tiles.filter(
    (t) =>
      t.type === item.type && (item.mode === undefined || (t.mode ?? "quick:0") === item.mode) && (item.control === undefined || t.control === item.control),
  );
}

/** A new grid tile for a bank entry at a place and size. */
export function tileFor(item: BankItem, key: string, at: { x: number; y: number; w: number; h: number }): GridTile {
  return {
    key,
    type: item.type,
    ...at,
    ...(item.mode ? { mode: item.mode } : {}),
    ...(item.control ? { control: item.control } : {}),
    ...(item.type === "heading" ? { text: "Heading" } : {}),
  };
}
