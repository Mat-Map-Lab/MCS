---
name: mcs-ui-shell
description: "Use when changing the screen buttons, adding or renaming a panel module, panel copies, tabs, the layout lock or the resets."
---

# Screens, panels and tabs

The top menu, the dockable panels (modules) and their copies. Windows and pop-outs: `mcs-windows`.

- **Screens (`shell/screens.ts`, setting `screens.v1`):** the top menu is a list of
  workspace screens (DATA, PLAN, SIMULATION and screens the user adds with "+": a copy of a screen, or the
  DATA / PLAN / SIMULATION / empty template) and built-in pages (VEHICLE: talks to the vehicle; SYSTEM: this PC only; LAYOUT: locked,
  drawn with 🔒, special-cased in App). The screen buttons scroll sideways in their own
  strip when they don't fit (wheel, ‹ › arrows at an edge with more past it, ▾ lists all); +, ▾, RESET SCREENS stay
  outside it, always visible. Drag screen buttons to reorder. Right-click a screen:
  rename, icon, duplicate, delete (user screens), hide (built-ins; + menu shows them again), reset
  layout (DATA / PLAN / SIMULATION only: user screens have no default, they only start from a template:
  `WorkspaceDef.resettable`). A screen's layout is saved under
  its workspace id (`workspaceIdOf`: DATA is "flightData", as before). User screens mount on
  first visit. The Logic "Switch screen" action lists the screens live (`SCREEN_CHOICES()`).
  Resets name what they reset: "⟲ RESET SCREENS" at the end of the screen buttons (emergency, two
  clicks: built-in screens all shown, default names, default order ahead of user screens; DATA /
  PLAN layouts to default, their pop-outs closed; user screens are never touched); "Reset <SCREEN> layout" in the window menu,
  ⚙ menu and screen right-click menu; "Reset HUD" on LAYOUT; ⚙ > "Reset all UI…" (`resetAllUi`:
  deletes user screens and panel-copy settings, built-ins + DATA / PLAN layouts to default; keeps
  units, HUD, logic functions, param groups, data folder).
- **Adding a module (panel):** create `src/panels/<name>/`, add one entry to `MODULES` in
  `panels/registry.ts` with its `home` (data / plan / vehicle / system / sim / debug: its add-panel menu column).
  Every workspace screen offers every module. Ids are global and saved in layouts: to rename one,
  add the old id to `MODULE_ID_ALIASES`. Default layouts use `addModule()`: titles come from the
  registry. `resizePriority` (high: maps, low: HUD) drives window-resize behavior.
- **Adding panels / copies (`panels/instances.ts`):** the window menu (tab-bar ▾ or right-click)
  *adds* a module as a tab in that group. `multi: true` modules (Quick, Status, Messages, Flight
  Map, Mission) get another copy; others are one per screen and are moved there instead. A panel's
  dockview id is its instance id: the first copy's is the module id (plain settings keys, shared
  across screens as before), extra copies are `<module>~<unique>` with settings under
  `<key>@<instance id>` (starting from the first copy's). Always use `moduleOf(panel.id)` /
  `moduleDef(id)` (accepts instance ids), never compare panel ids to module ids for multi modules.
  In a panel use `usePanelSetting` / `usePanelKey` for settings that should differ per copy. Titles
  are renumbered ("Quick 2"). Unknown modules in a saved layout are dropped, not the layout.
- **Layout lock** (🔒 button under the ⚙ in the top bar, `shell/uiLock.tsx`, setting `ui.locked`):
  dockview `disableDnd` (no dragging, pop-outs included; resizing panels still works by user choice), no tab-bar ⇱ ▾,
  tab ✕, tab / window menus, middle-click close or "Add panel…"; screen buttons can't be dragged,
  right-clicked, added (+) or reset; ⚙ hides the resets. Switching screens / tabs and everything
  inside panels still work. `.ui-locked` on each window's <html> for CSS. New layout-changing UI
  must check `useUiLocked()` / `isUiLocked()`.
- **Tabs:** right-click a tab: Close, Close other tabs, Pop out this tab, Add another copy;
  middle-click closes. `hideTabClose` (DATA template) only hides the ✕.
