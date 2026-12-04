---
name: mcs-hud-layout
description: "Use when adding or changing a HUD element, the AOA gauge, the LAYOUT screen or one of its editors."
---

# HUD and the LAYOUT screen

The HUD is a canvas of movable widgets; LAYOUT edits it and other arrangements.

- **Adding a HUD element:** add a `WidgetDef` to `HUD_WIDGETS` in `panels/hud/hudWidgets.ts`
  (default placement = centre as a fraction of the HUD + scale; draw into its own box, sizes x `k`).
  The LAYOUT editor and saved layouts (`hud.layout.v1`, merged over defaults) pick it up.
  Clickable widgets open a popup in `HudPanel`. The AOA gauge (Mission Planner's, from ArduPilot
  AOA_SSA) takes its zone angles from LAYOUT (`panels/hud/aoaZones.ts`, setting `hud.aoaZones.v1`,
  defaults = MP's 0 / 15.6 / 25°; there is no AOA_CRIT parameter in ArduPilot).
- **Adding something to LAYOUT:** add an entry to `ITEMS` in `shell/LayoutView.tsx` with its editor.
  LAYOUT has: AHRS / HUD, Actions tab (the tile grid editor, see "Actions tab = a grid of tiles"),
  Confirmations.
