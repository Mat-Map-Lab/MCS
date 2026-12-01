// Window operations on a workspace's panel groups (a group = a tab bar and its panels):
//  - float:   a window over the workspace, dragged anywhere inside MCS (edges snap: Smart Guides)
//  - tile:    float it at an exact half / quarter / full size of the workspace
//  - pop out: a real OS window (drag it anywhere, other monitors, Windows Snap). The panel keeps
//             running in the main window's JavaScript, so it shares telemetry and edits live.
//  - dock:    back into the tiled grid
import type { DockviewApi, DockviewGroupPanel } from "dockview-react";

export type Tile = "tl" | "top" | "tr" | "left" | "full" | "right" | "bl" | "bottom" | "br";

/** 3 x 3 picker order, as drawn in the menu. */
export const TILES: { id: Tile; label: string }[] = [
  { id: "tl", label: "Top-left quarter" },
  { id: "top", label: "Top half" },
  { id: "tr", label: "Top-right quarter" },
  { id: "left", label: "Left half" },
  { id: "full", label: "Full workspace" },
  { id: "right", label: "Right half" },
  { id: "bl", label: "Bottom-left quarter" },
  { id: "bottom", label: "Bottom half" },
  { id: "br", label: "Bottom-right quarter" },
];

export type GroupLocation = "grid" | "floating" | "popout";

export const locationOf = (group: DockviewGroupPanel): GroupLocation => group.api.location.type as GroupLocation;

/** Float a group (from the grid or a popout) over the workspace. */
export function floatGroup(api: DockviewApi, group: DockviewGroupPanel, bounds?: { x: number; y: number; width: number; height: number }) {
  const W = api.width;
  const H = api.height;
  const width = bounds?.width ?? Math.min(Math.max(group.width, 360), W * 0.6);
  const height = bounds?.height ?? Math.min(Math.max(group.height, 260), H * 0.6);
  api.addFloatingGroup(group, {
    x: bounds?.x ?? Math.round((W - width) / 2),
    y: bounds?.y ?? Math.round((H - height) / 3),
    width: Math.round(width),
    height: Math.round(height),
  });
}

/** Float a group at an exact part of the workspace. */
export function tileGroup(api: DockviewApi, group: DockviewGroupPanel, tile: Tile) {
  const W = api.width;
  const H = api.height;
  const hw = Math.floor(W / 2);
  const hh = Math.floor(H / 2);
  const boxes: Record<Tile, [number, number, number, number]> = {
    tl: [0, 0, hw, hh],
    top: [0, 0, W, hh],
    tr: [hw, 0, W - hw, hh],
    left: [0, 0, hw, H],
    full: [0, 0, W, H],
    right: [hw, 0, W - hw, H],
    bl: [0, hh, hw, H - hh],
    bottom: [0, hh, W, H - hh],
    br: [hw, hh, W - hw, H - hh],
  };
  const [x, y, width, height] = boxes[tile];
  floatGroup(api, group, { x, y, width, height });
}

/** Pop a group out into its own OS window, placed where the group is now. */
export async function popOutGroup(api: DockviewApi, group: DockviewGroupPanel): Promise<boolean> {
  const r = group.element.getBoundingClientRect();
  // Screen position of the page's top-left (outer window minus its title bar / frame).
  const frameX = (window.outerWidth - window.innerWidth) / 2;
  const frameY = window.outerHeight - window.innerHeight - frameX;
  return api.addPopoutGroup(group, {
    popoutUrl: "/popout.html",
    position: {
      left: Math.round(window.screenX + frameX + r.left + 30),
      top: Math.round(window.screenY + frameY + r.top + 30),
      width: Math.round(Math.max(r.width, 360)),
      height: Math.round(Math.max(r.height, 260)),
    },
  });
}

/** Put a floating or popped-out group back into the tiled grid (at the right-hand side). */
export function dockGroup(group: DockviewGroupPanel) {
  group.api.moveTo({ position: "right" });
}
