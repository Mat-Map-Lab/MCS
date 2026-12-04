---
name: mcs-actions
description: "Use when changing the DATA Actions tab: its tile grid and the LAYOUT editor for it, arm / mode / waypoint / speed / altitude / loiter actions, or the hardware safety switch."
---

# The Actions tab

Commands the operator sends in flight, laid out as a grid of tiles.

- **Actions tab = a grid of tiles (user requirement: arranged ONLY on LAYOUT > Actions tab, never
  on the tab itself).** `panels/actions/actionsGrid.ts` (setting `actions.grid.v2`: cols × rows,
  `locked`, tiles with x / y / w / h; `fits` = inside and on free cells only), tiles in
  `actionTiles.tsx` (`TILE_DEFS`: arm, force, armed indicator, safety, mode button (quick slot of
  the firmware's `QUICK_MODES` or a fixed mode), mode list, current mode, WP pick / prev / next,
  restart mission (MISSION_SET_CURRENT to the first item: 1 on ArduPilot, 0 on PX4; mode unchanged; Mission
  Planner's sends 0), speed / altitude / loiter, heading). `ActionsGridView`: rows are a normal button (30 px, 13 px
  text) and never grow (user: big stretched buttons were rejected); only a too-short panel shrinks
  rows + text to fit, so no scroll bar. Default = the original tab with section headings. Editor `layout/ActionsLayoutEditor.tsx`: real tiles as a preview, drag to
  move, corner to resize, add / remove, "Lock grid" freezes it. A new action: add a tile type.
- **Actions tab "Change Altitude"** = MISSION_ITEM_INT with `current = 3` (ArduPilot's "altitude
  change only", as Mission Planner), answered by MISSION_ACK, so it shares the mission-transfer lock
  (`plan::change_altitude`). "Change Speed" = DO_CHANGE_SPEED; ArduPlane accepts it only in Auto /
  Guided (FAILED otherwise; verified on SITL). Loiter radius writes WP_LOITER_RAD / LOIT_RADIUS
  via `paramStore.writeParamNow` (keeps a negative = anticlockwise sign). Hardware safety switch
  ("Servos Safed" / "Servos Active"): state = SYS_STATUS MOTOR_OUTPUTS enabled
  (`VehicleState.outputs_active`); toggle = DO_SET_MODE base mode 128
  (MAV_MODE_FLAG_DECODE_POSITION_SAFETY), custom 1 = safe, 0 = live (as Mission Planner); safing
  is click-then-hold 3 s by default. Verified on SITL.
