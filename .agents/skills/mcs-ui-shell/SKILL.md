---
name: mcs-ui-shell
description: "Use when changing screens and their buttons, tiling (tabs, splits), panel copies, pop-out windows, the layout lock, resets, default or saved layouts; also when upgrading egui_tiles."
---

# Screens, tiling and windows

`src/screens.rs` (the list of screens), `src/dock.rs` (`Dock`: a layout per screen, saving),
`src/tiling.rs` (tabs, splits, menus, resizing), `src/popout.rs` (OS windows), `src/top_bar.rs`.
Adding a panel: `mcs-ui`.

## Rules (user requirements)
- **No floating windows inside MCS.** Panels are tiled, or popped out into real OS windows (another
  egui viewport). Dialogs are `egui::Modal`.
- Every panel can be opened on every tiled screen. Each gets another copy, with its own
  settings (`Many`); only what there is one of (`One`: simulator, joystick) moves.
- VEHICLE is the aircraft, SETTINGS this program: fixed pages, never mixed.
- Resets name what they reset. RESET SCREENS and "Reset … layout" are for built-in screens only and never
  touch the user's; only "Reset all UI…" (⚙) deletes those, and says so.
- **Layout lock** (`Dock::locked`): no dragging, closing, adding, popping out or changing screens;
  menus that change a layout are hidden; resizing, tabs and panel contents still work. New UI that
  changes a layout checks it.
- When the window grows, `First` panels (maps, graphs) take the room and `Last` (the HUD) keep their
  size: `Room` in `crates/ui/mcs-pages/src/registry.rs`, `tiling::resized`.

## How it works
- A `Pane` is a panel and its copy (`""` the first, which has the plain settings keys). A screen made
  as a copy gets copies with settings started from the originals.
- `Place` tells a panel where it is drawn: `screen`, and `kind`, the built-in screen a user's one was
  made from.
- A popped-out group stays in its screen's layout, hidden, so its place is kept; a saved layout has
  it there. Windows of all screens are drawn whichever screen shows.
- Every window has MCS's own title bar (`src/popout_bar.rs`; the main one with the menus, `src/menus.rs`), and a tab bar only for two panels or more. A panel
  with a size of its own tells it (`mcs_ui::fit`) and its window is made to fit.
- Dragging between windows: `src/window_drag.rs`. The window the button went down in gets the pointer
  everywhere; the one under it shades the place and takes the panels.
- What a tab bar is asked for is an `Act`, carried out after it is drawn: never change a tree while
  egui_tiles draws it.
- Where a dragged tab lands is chosen in `src/tile_drop.rs`, not by egui_tiles, which also makes tabs
  of whole rows and columns ("Horizontal", "Vertical"): a tab is always a panel.
- A map opened in any way is pushed to `Dock::opened` with the one beside it, to start at its view.
- Planning keys (`mission_ui::shortcuts`) work only where the mission is seen, and in windows that show
  it: Delete must not reach it from another screen.

## Saved layouts
- One file, `%LOCALAPPDATA%\MCS\layout.json`, written whole (`mcs_util::file::write_whole`). A panel this
  version doesn't know is dropped, not the layout.
- `VERSION` in `src/dock.rs` goes up only when old layouts no longer fit: users then get the
  defaults (allowed before 1.0). A new field needs a serde default, or it loses everything in
  `Kept`.
- Default layouts: `Screen::default_tree`. A new panel in one appears only after a reset.
- Benchmarks use `Dock::map_only`; trial runs their own file (`drive-mcs`).

## Tests
`cargo test -p mcs --lib -- tile_drop tiling dock screens popout registry window`: they loop over the registry, so a new
panel is covered for adding, copying and closing.
