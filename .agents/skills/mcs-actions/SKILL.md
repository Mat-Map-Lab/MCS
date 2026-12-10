---
name: mcs-actions
description: "Use when changing the DATA Actions tab: its tile grid and the LAYOUT editor for it, arm / mode / waypoint / speed / altitude / loiter actions, the hardware safety switch, or the DATA map's Fly To Here / Fly To Here Alt."
---

# The Actions tab

Commands the operator sends in flight, laid out as a grid of tiles.

- **Actions tab = a grid of tiles (user requirement: arranged ONLY on LAYOUT > Actions tab, never
  on the tab itself).** `panels/actions/actionsGrid.ts` (setting `actions.grid.v2`: cols × rows,
  `locked`, tiles with x / y / w / h; `fits` = inside and on free cells only), tiles in
  `actionTiles.tsx` (`TILE_DEFS`; a mode button is a quick slot of the firmware's `QUICK_MODES` or a fixed mode;
  restart mission goes to the first item: 1 on ArduPilot, 0 on PX4). `ActionsGridView`: rows are a normal button (30 px, 13 px
  text) and never grow (user: big stretched buttons were rejected); only a too-short panel shrinks
  rows + text to fit, so no scroll bar. Editor `layout/ActionsLayoutEditor.tsx`: real tiles as a preview, drag to
  move, corner to resize, "Lock grid" freezes it; tiles come from the **button bank**
  (`layout/actionsBank.ts`, "Hide used"; dragged back = removed; pointer events, not HTML5 DnD).
  **Presets (user requirement: picked by vehicle type):** Main (`actions.grid.v2`) + more
  (`actions.presets.v1`), each ticked for `VehicleClass`es (one preset per type, Main the rest);
  the tab shows `presetFor(v.vehicleClass)`. The user's own buttons / switches (mcs-logic skill) are
  `control` tiles, one bank entry each; deleting one removes its tiles (`removeControlTiles`). A
  new action: add a tile type (the bank picks it up).
- **Force is for one command (user requirement):** sending Arm / Disarm unticks it, accepted or not.
  Reboot Vehicle = the VEHICLE pages' reboot. Do Action's list: `DO_ACTIONS` (`logic/commonCommands.ts`).
- **Button colors:** `GridTile.color` (tiles with `color` in `TILE_DEFS`; never Arm or the safety
  switch); a user's button has its own (`LogicControl.color`,
  everywhere it is). One editor: `ButtonColorField` (`shell/ColorPicker.tsx`).
- **Actions tab "Change Altitude"** = MISSION_ITEM_INT with `current = 3` (ArduPilot's "altitude
  change only", as Mission Planner), answered by MISSION_ACK, so it shares the mission-transfer lock
  (`plan::change_altitude`). **DATA map right-click "Fly To Here" / "Fly To Here Alt…"**
  (`panels/map/FlyTo.tsx`, `mission::fly_to`, same lock): DO_SET_MODE Guided (`modes::guided_mode`;
  Rust waits up to 3 s for the heartbeat to show it, else sends nothing), then MISSION_ITEM_INT
  `current = 2` (guided target) at the clicked point. Fly To Here = current altitude, relative
  frame, click twice by default; Alt… = a popup asking altitude + frame, frame starting as
  `plan.defaultFrame` (Mission tab), its Fly button unconfirmed by default (both on LAYOUT >
  Confirmations, "Flight map"). The menu closes only on the user's own drag / zoom (`movestart`
  with `originalEvent`): Follow re-centers on every position update. Accepted point → green pin
  + dashed green loiter circle (`guidedOverlay.ts`; radius = `LOITER_RADIUS_PARAMS` from the
  parameter list, none on Copter), kept in `guidedTarget.ts` while the vehicle stays in the Guided
  mode number Rust's `fly_to` returns (dropped on leaving it or disconnect). ArduPilot only (PX4 would
  need DO_REPOSITION). Tests: `tests/fly_to_loopback.rs`, `FlyTo.test.tsx`. "Change Speed" = DO_CHANGE_SPEED; ArduPlane accepts it only in Auto /
  Guided (FAILED otherwise). Loiter radius writes WP_LOITER_RAD / LOIT_RADIUS
  via `writeParamNow` (keeps the sign: negative = anticlockwise). Hardware safety switch
  ("Servos Safed" / "Servos Active"): state = SYS_STATUS MOTOR_OUTPUTS enabled
  (`VehicleState.outputs_active`); toggle = DO_SET_MODE base mode 128
  (MAV_MODE_FLAG_DECODE_POSITION_SAFETY), custom 1 = safe, 0 = live (as Mission Planner); safing
  is click-then-hold 3 s by default.
