---
name: mcs-windows
description: "Use when changing how panels are tiled, split, popped out into OS windows or docked back, window resizing, saved dock layouts, or code that must work inside a pop-out window (requestAnimationFrame, menus, popups); also when upgrading dockview."
---

# Tiling, pop-out windows and dockview

Panel groups are tiled in each screen's grid or popped out into real OS windows. Screens and panel modules: `mcs-ui-shell`.

- **Windows (tile / pop out):** panel groups are tiled in the workspace grid (tabs and splits, VS Code
  drop zones: `dropZones` in `shell/windowing.ts`) or popped out into a real OS window. There are
  **no floating windows (user requirement)**: never use `addFloatingGroup` / `floating:`. Pop-out:
  (dockview `addPopoutGroup` → `window.open('/popout.html')`, allowed only for MCS's own URLs by
  `create_main_window` in `src-tauri/src/lib.rs`, which opens them as Tauri windows (no URL bar)
  titled from `document.title`, set in `PopoutTitleBar`; the main window is built there, `"create": false`
  in tauri.conf.json). A popped-out panel still runs in the main window's JS, so stores are shared.
  Rules for panel code: use the panel's own window (`el.ownerDocument.defaultView`) for
  `requestAnimationFrame` / `devicePixelRatio`, not the global `window`. A `postMessage` called
  from MCS's JS comes from the main window even in a pop-out (`event.source` is the calling
  script's window): post through a function of the pop-out's own (`senderIn`, plugins/pageBridge.ts). `PanelHost` (Workspace)
  re-creates a panel when it moves to another window, so MapLibre etc. bind to the right one.
  Saved layouts store pop-outs back in their grid spot (`tiledLayout`; they can't reopen without a click).
  Pop-out windows get the tab-bar right-click menu and planning shortcuts through `onPopoutWindow`
  (Workspace), but no ▾ menu. 📌 (on when it opens) keeps a pop-out on top,
  newest pop-out highest (`src-tauri/src/popouts.rs`); sizes: `popoutSize`, popoutFit.ts. Pop-outs have no Windows title bar:
  MCS draws one (`PopoutTitleBar`: 📌, ⇲ if one group; a lone tab bar hidden). Titles carry the
  screen name. Planning shortcuts (`shell/planShortcuts.ts`: Ctrl+Z/Y, Delete) work on any screen
  whose grid holds the Planner Map or a Mission panel, in pop-outs holding one, and wherever a Map
  panel in Plan mode is shown (`markPlanning`).
- Persistent UI settings go through `core/settings.ts` (`mcs.` localStorage keys); dock layouts are
  saved under `layout.<workspace id>.v<n>` — bump a built-in's version if panel ids change incompatibly.


## dockview and Tauri notes (versions that bit us)

- dockview workspaces must not lay out while hidden (zero size squashes panels): `Workspace`
  waits until visible and never saves a zero-size layout. Saved layouts are `layout.<id>.v<n>` (`WorkspaceDef.layoutVersion`,
  default 2; PLAN is 4) — bump a workspace's version when its default layout changes.
- Tauri's file-drop handler blocks HTML drag and drop on Windows (no-entry cursor on panel tabs): keep
  `dragDropEnabled: false` (main window) and `disable_drag_drop_handler()` (pop-outs).
- Window resizes: workspaces use `proportionalLayout={false}` and `applyResizePriorities` (windowing.ts)
  sets each group's internal `_priority` (map groups high, HUD low) so the map absorbs resizes and the
  HUD keeps its size. Recheck when upgrading dockview.
- dockview 8 evens out a row/column when a group leaves it; `keepSizesOnRemove` (windowing.ts) patches
  its internal gridview so only the neighbor grows. Recheck it when upgrading dockview.
- dockview keeps `renderer: "always"` panels (maps, HUD) in a transformed overlay layer, so a
  `position: fixed` element inside a panel is positioned relative to that layer, not the window.
  Context menus / popups go through `createPortal(…, el.ownerDocument.body)` (also right for pop-outs).
- dockview 8: React bindings are the separate `dockview-react` package.
