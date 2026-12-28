---
name: mcs-actions
description: "Use when changing the Actions panel: arm / mode / waypoint / speed / altitude / loiter actions, the hardware safety switch, how commands are sent, or a map's Fly To Here / Fly To Here Alt."
---

# The Actions panel and Fly To Here

`crates/ui/mcs-services/src/actions/`: the panel (`mod.rs`), the grid and its presets (`grid.rs`), the
tiles (`tiles.rs`), the page that arranges them (`editor.rs`: SETTINGS > Actions tab).
`crates/ui/mcs-pages/src/commands.rs`: `Commands` (sending, for the whole app).
`src/map_ui/fly_to.rs`, `src/map_ui/guided.rs`: Fly To Here and its pin.

- **Commands** go out on a thread each (`Commands::run`) and say in Messages what was sent or why not.
  They go to the selected vehicle's autopilot, never to another component.
- **The grid is arranged only on a SETTINGS page, never on the panel (user requirement).** Rows are a
  normal button high and never grow (big stretched buttons were rejected); a panel too short
  shrinks them, so there is no scroll bar.
- **A tile's text is as large as fits it** (user requirement: read in sunlight on a small laptop):
  `Cell::fitted`, `draw::fitted_size`. A new tile uses them, never a fixed size; a field's
  text keeps one size while typing (`WIDEST_NUMBER`).
- **Presets** are by vehicle type; Main has every type no other preset has. The user's own buttons and
  switches and Joystick On / Off are tiles too; deleting a button takes its tiles off every preset.
- **A new tile:** a `Kind` (saved by name: never rename one), a line in `TILE_DEFS`, its drawing in `tiles.rs`.
- **Risky buttons ask** (`mcs-ui-controls`). **Force is for one command:** sending Arm / Disarm clears
  it, accepted or not.
- **Restart mission** sends item 0 (`Hub::restart_mission`): ArduPilot then goes to item 1 and starts the
  DO_JUMP counters over, which asking for item 1 doesn't; on PX4 0 is the first item.
- **Do Action's list** is the logic functions': `COMMON` (`crates/ui/mcs-services/src/logic/common.rs`).
- **Change Altitude** is MISSION_ITEM_INT with `current = 3` (ArduPilot's "altitude change only"),
  only ArduPlane acts on it (others answer "accepted" and do nothing: `takes_altitude_change`).
  Answered by MISSION_ACK, so it takes the mission transfer lock (`Commands.transfer`).
- **Change Speed** is DO_CHANGE_SPEED; ArduPlane takes it only in Auto / Guided (FAILED otherwise).
- **Loiter radius** writes WP_LOITER_RAD / LOIT_RADIUS and keeps its sign: negative = anticlockwise.
- **Hardware safety switch** ("Servos Safed" / "Servos Active"): state = SYS_STATUS MOTOR_OUTPUTS
  enabled (`VehicleState.outputs_active`); toggle = DO_SET_MODE base mode 128
  (MAV_MODE_FLAG_DECODE_POSITION_SAFETY), custom 1 = safe, 0 = live. Safing is click, then hold 3 s by
  default (SETTINGS > Confirmations).

## Fly To Here
- `mcs_vehicle::mission::fly_to`: DO_SET_MODE Guided, up to 3 s for the heartbeat to show it (else
  nothing is sent), then MISSION_ITEM_INT `current = 2` at the point. It takes the transfer lock now
  or not at all: a point sent minutes later would be a surprise.
- "Fly To Here" = current altitude, asks first. "Fly To Here Alt…" asks altitude and frame in
  a window, the frame starting as `plan.defaultFrame`; its Fly button runs on the first click by default.
- An accepted point gets a green pin, with the loiter circle for planes and rovers, while the
  vehicle stays in the Guided mode number `fly_to` returned.
- ArduPilot only: PX4 would need DO_REPOSITION (`blocked` says so).

## Tests
`crates/mcs-vehicle/tests/fly_to_loopback.rs` (order and refusals), `cargo test -p mcs-services actions`, `cargo test -p mcs --lib -- map_ui`.
The tiles are only tried by hand: `sim_vehicle` with `MCS_SIM_RECORD=<file>` writes every message it
gets (`drive-mcs`).
