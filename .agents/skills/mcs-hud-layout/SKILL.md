---
name: mcs-hud-layout
description: "Use when adding or changing a HUD element (tapes, horizon, AOA gauge, status texts), its look or motion, or the texts logic functions put on it."
---

# The HUD

`src/hud.rs`: drawn with egui's painter, each element in its own place and box, sized from the HUD's
size, so it looks the same at any size. Port looks and places from the earlier app
(`git show react-reference:src/panels/hud/hudWidgets.ts`), not from memory.

- **It must stay readable and true.** Unknown is not 0: a value not received shows as such (dashes,
  or not at all); a disconnected vehicle's instruments are grayed. NO POSITION belongs only to views
  that need a position.
- Fixed colors here are on purpose: sky, ground and warnings look alike in every theme.
- **Motion:** the attitude is carried on between messages (`src/motion.rs`), the same way as on the
  maps; in log playback at the log's speed (`motion::follow`).
- Values are in the user's units (`mcs-ui-controls`), altitudes named (above home, MSL, ground).
- **AOA gauge:** Mission Planner's, from ArduPilot's AOA_SSA, zones at 0 / 15.6 / 25° (`ZONES`); there
  is no AOA_CRIT parameter in ArduPilot.
- **Messages** shown on it: the latest severe one, a few seconds (`hud::MESSAGE`).
- **Logic functions' texts** are drawn over it by `logic::hud_overlay`
  (`src/services/logic/link.rs`).
- The HUD keeps its size when the window grows (`Last` in `src/registry.rs`); it is a `Many` panel: a
  setting of one copy is a `Key::at(&at.copy)`.

## Tests
`cargo test -p mcs --lib -- hud motion`. How it looks is seen only in a picture: beside a fake vehicle,
armed and not, with a small and a large panel (`drive-mcs`).
