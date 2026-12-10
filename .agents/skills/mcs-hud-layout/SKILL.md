---
name: mcs-hud-layout
description: "Use when adding or changing a HUD element, the AOA gauge, the LAYOUT screen or one of its editors, UI profiles."
---

# HUD and the LAYOUT screen

The HUD is a canvas of movable widgets; LAYOUT edits it and other arrangements.

- **Adding a HUD element:** add a `WidgetDef` to `HUD_WIDGETS` in `panels/hud/hudWidgets.ts`
  (default placement = center as a fraction of the HUD + scale; draw into its own box, sizes x `k`).
  The editor and saved layouts (`hud.layout.v1`, merged over defaults) pick it up.
  Clickable widgets open a popup in `HudPanel`. The AOA gauge (Mission Planner's, from ArduPilot
  AOA_SSA) takes its zone angles from LAYOUT (`panels/hud/aoaZones.ts`, setting `hud.aoaZones.v1`,
  defaults = MP's 0 / 15.6 / 25°; there is no AOA_CRIT parameter in ArduPilot).
  The tapes' airspeed bands and target markers: `tapeStyle.ts`; the bands' parameters, with the
  names older ArduPlane and PX4 use: `speedParams.ts`. `ownWidth` = separate width and height.
- **User items** (own text + a live value, `userItems.ts`, setting `hud.userItems.v1`) are widgets too:
  list them with `hudWidgets()` / `widgetById()`, not `HUD_WIDGETS`. Their sources: the readouts, and
  Rust's `sources.rs` (a row in `build()`; only the watched ones are sent).
- **Adding something to LAYOUT:** add an entry to `ITEMS` in `shell/LayoutView.tsx` with its editor.
  LAYOUT has: AHRS / HUD, Actions tab (the tile grid editor), Confirmations, ADS-B traffic
  (`layout/AdsbEditor.tsx`, `panels/map/adsb.ts`), Profiles (these two loaded with `lazy()`: not
  needed at startup). The HUD editor's styles: `layout/hudEditor.css`, not `styles.css`.
- **UI profiles (LAYOUT > Profiles, `profiles/profile.ts`, `presets.ts`, `layout/ProfilesEditor.tsx`):**
  the user's setup as one JSON document (`{ format: "mcs-ui-profile" }`, file `.mcsprofile`), made of
  *parts* with stable ids and the label the writer gave them: one per workspace screen
  (`screen:<id>`: its `layout.<ws>.*` keys + the settings of the panels in its layout:
  `PANEL_SETTING_KEYS` for first copies, `…@<copy id>` for copies), the setting `CATEGORIES` (screen
  list, HUD, Actions tab, confirmations, theme, units, maps, param groups, simulator, other;
  planning defaults (altitude, frame, radii, vehicle type) are left out by user choice, the Google /
  Bing opt-in too (accepted per PC); "This
  computer" ones (connection fields, data folder) unticked by default) and logic functions (from /
  to Rust, replacing; `cleanLogic` in logic/engine.ts). Up to 10 presets in setting
  `profiles.presets.v1` (a save that doesn't fit fails with a message). A dialog picks the parts for
  export / save / load. **Compatibility both ways (user requirement):** `planImport` names, before
  anything changes, every part / setting / panel / HUD element / Actions tile / confirmation / unit /
  logic input-operator-action this version doesn't have, and leaves it out; a key in another format
  version (`x.v1` vs `x.v2`, layouts too) isn't read and the current value stays (leftover old-format
  layouts are never exported); a logic function that loses anything comes in switched OFF.
  **Merging (user requirement):** each part lists what its writer knew (`knows`: setting keys;
  `knowsItems`: HUD element / confirmation / unit-quantity ids, `ITEM_SETTINGS`, merged item by item).
  Known but absent = at its default there → default here; not known (newer than that MCS, or a
  profile without `knows`) → this computer's value stays. Applying: pop-outs close, logic goes to
  Rust, settings are written (`writeSettings`), `freezeSettings()` stops later writes, the main
  window reloads and LAYOUT > Profiles shows what came in (`profiles/appliedNote.ts`). Import never
  deletes a screen. **A new setting must be placed:** in a category, `PANEL_SETTING_KEYS` or
  `NOT_IN_PROFILES` (`profile.test.ts` scans the code and fails otherwise). A new HUD widget / tile /
  confirmation is picked up automatically.
