---
name: mcs-ui
description: "Use when writing or changing UI code in src/ (egui): a panel, a VEHICLE or SETTINGS page, work off the UI thread, state and saved settings, icons, text drawing, what runs before the first frame, or a new dependency."
---

# UI code (egui 0.38, `src/`)

Code map: `docs/frontend.md`; each file's top comment says what it is. The look of buttons, colors
and units: `mcs-ui-controls`. Screens, copies and windows: `mcs-ui-shell`.

## Adding things
- **A panel:** one line in `panels!` (`src/registry.rs`: its top explains the columns) and its arm in
  `App::panels` (`src/lib.rs`). The id is saved in layouts: never rename it.
- **A page:** a struct implementing `setup_screen::Body` and one `page(..)` line in `groups` of
  `crates/ui/mcs-setup/src/vehicle/mod.rs` (the aircraft) or `src/settings_ui/mod.rs` (this program); never mix the two.
  What pages are made of: `vehicle/kit.rs`, `section` / `note` / `check` in `setup_screen.rs` of `mcs-pages`.
- Nothing is listed before it works: no dead buttons or empty pages.
- `src/lib.rs`, `src/dock.rs`, `src/registry.rs` are everybody's: small edits, your work in a module.

## State
- `One` panels may keep state in `App`. A `Many` panel's state is keyed by `at.screen` **and**
  `at.copy`: a window popped out of one screen is drawn while another screen shows.
- Saved settings: `settings::Key` (`mcs_platform::settings`), a constant beside its use; `KEY.at(&at.copy)`
  per copy. Key names and values are the earlier app's, so setups carry over; a new meaning is a new
  key (`….v2`). `Kept` in `src/dock.rs` is only for what the layout file already holds.
- Passwords never go in a `Key` (profiles will carry them): `src/services/store.rs`.

## Never block a frame
- Files, dialogs, network, serial and anything waiting for the vehicle run in a
  `crate::job::Job` (one result), `Commands::run` (a vehicle command, answer in Messages) or
  `Params::away`. The thread calls `ctx.request_repaint()` when done; UI code only looks.
- A frame is drawn only when something happens: what changes by itself asks with
  `request_repaint_after`. Nothing may repaint all the time.
- A frame in which the plan changed is drawn a second time (`request_discard` in `src/lib.rs`), or lines
  lag behind a dragged waypoint. What counts frames looks at `ctx.current_pass_index()`.
- The same UI runs in a browser, where nothing may wait and there are no threads (CI's "Compiles for the
  browser"): one piece of work is `platform::spawn` or a job, work that goes on a `platform::Worker` of
  short steps, files the user picks `platform::FileDialog::open` / `save` `.then(..)`. What a page can't do
  is hidden unless `platform::DESKTOP`; a dependency that can't compile there goes in Cargo.toml's
  "not wasm32" table. `cargo check -p mcs --target wasm32-unknown-unknown` (`rustup target add` it).
- A panel that panics is replaced by a message (`App::panels`, pages in
  `setup_screen.rs`). The rest of a frame is `App::part`s (`src/guard.rs`): new work gets one and
  takes an order before doing it, so no retry repeats it. No `unwrap` on outside data.

## egui 0.38 traps
- Ids: `Id::unique("name")` for one of its kind, `ui.push_id` in loops, `ui.scope_id()` rather than
  `ui.id()`. In a wrapped row a nested `push_id` breaks the wrapping.
- `Slider` reports changes nobody made: act on release (`drag_stopped`).
- `＋` (full width) and rare symbols are empty boxes: look at a picture. App icons: `src/map_ui/icons.rs`.
- Thousands of rows are painted by hand, only those in view (`mcs_ui::draw`, `src/mission/table/draw.rs`).
- Repeated text layout costs: keep galleys, `draw::Breaker` for long lists.

## Startup and dependencies
- Before the first frame (`main`, `run`, `App::new`): no network, no waiting, no large files. Nothing
  measures it now: compare the time to the window by hand after touching it.
- A dependency only when really needed: small, GPL-3.0-or-later compatible, named in the PR, then the
  notices (`mcs-packaging`).
