---
name: mcs-hud-layout
description: "Use when adding or changing a HUD element (tapes, horizon, AOA gauge, status texts), its look or motion, or the texts logic functions put on it."
---

# The HUD

`crates/ui/mcs-hud/src/`: drawn with egui's painter (`draw.rs`), each element in a box at its saved place (`layout.rs`),
sized from the HUD's size, so it looks the same at any size. Port looks and places from the earlier app
(`git show react-reference:src/panels/hud/hudWidgets.ts`), not from memory.

- **It must stay readable and true.** Unknown is not 0: a value not received shows as such (dashes,
  or not at all); a disconnected vehicle's instruments are grayed. NO POSITION belongs only to views
  that need a position.
- Fixed colors here are on purpose: sky, ground and warnings look alike in every theme.
- **Motion:** the attitude is carried on between messages (`crates/ui/mcs-pages/src/motion.rs`), the same way as on the
  maps; in log playback at the log's speed (`motion::follow`).
- Values are in the user's units (`mcs-ui-controls`), altitudes named (above home, MSL, ground).
- **A new element:** an `Element` with its line in `ELEMENTS` (`layout.rs`), its drawing in
  `Spot::element`, its id in `HUD_ELEMENTS` (`src/profile/parts.rs`). Ids and the `hud.*` settings are
  saved in layouts and profiles: never change them.
- **What it shows and how** is read from the settings each frame (`Look::saved`): tapes in `tapes.rs`,
  horizon and AOA zones in `style.rs`, the user's own items in `items.rs`.
- **The editor** (SETTINGS > AHRS / HUD, `editor/`) draws the same `Scene`; a new element needs a value in its
  made-up plane (`editor/sample.rs`), a new look a control in `editor/fields.rs`.
- **What it is drawn over** is each copy's own (`background.rs`, `hud.background`). Synthetic Vision
  is a map of its own (`MapView::ui_synthetic`, settings `synthVision.*`), its credits
  behind an "i" in the bottom left corner that a click unfolds (`cursor::credit_fold`). Without a picture or a scene it draws its own horizon: the attitude is always in view.
- **AOA gauge:** Mission Planner's, from ArduPilot's AOA_SSA, zones at 0 / 15.6 / 25° (`style::ZONES`); there
  is no AOA_CRIT parameter in ArduPilot.
- **Messages** shown on it: the latest severe one, a few seconds (`hud::MESSAGE`).
- **Logic functions' texts** are the element `logicText` (`logic::hud_texts`).
- The HUD keeps its width when the window gets wider (`Last` in `crates/ui/mcs-pages/src/registry.rs`) and its shape when it gets
  higher (`tiling::keep_hud_shape`); it is a `Many` panel: a
  setting of one copy is a `Key::at(&at.copy)`.

## Tests
`cargo test -p mcs-hud -p mcs-pages`. How it looks is seen only in a picture: beside a fake vehicle,
armed and not, with a small and a large panel (`drive-mcs`).
