---
name: mcs-vehicle-link
description: "Use when changing connections (serial, UDP, TCP), the Hub, vehicle state and telemetry, flight modes, vehicle commands, MAVLink message handling, or telemetry logs (.tlog recording and playback); also when upgrading the mavlink crate or comparing with Mission Planner's behavior."
---

# The vehicle link

`src-tauri/crates/mcs-vehicle/`: `link.rs` (transports, reader + GCS heartbeat threads,
`LinkConfig`), `hub.rs` (owns the link, per-vehicle state, commands, events), `vehicle.rs`
(`VehicleState`: telemetry decoded into SI), `modes.rs` (flight modes per firmware). Map:
`docs/architecture.md`.

## Rules
- **Data flows one way:** link thread → `Hub` → snapshot at a fixed 30 Hz → UI. The UI never
  waits on the link. Commands go UI → Tauri command → `Hub` method → link.
- **Nothing blocks the UI thread:** Tauri commands are `async`; blocking work uses
  `spawn_blocking`.
- **Never crash:** link callbacks run inside `catch_unwind`; release builds keep
  `panic = "unwind"` (`src-tauri/Cargo.toml`), never abort. Panics are appended to
  `%LOCALAPPDATA%\MCS\crash.log`.
- GCS identity sysid 255 (user's choice: `link::gcs_sysid()`, never a literal) / compid 190.
- Radios and other non-vehicle heartbeats are never vehicles (`is_vehicle_heartbeat`).
- `VehicleState.has_position` is false within 0.001° of 0,0 (what an autopilot reports before
  it has a position).

- A dropped serial link is opened again by `reconnect.rs`: same COM port only, dead handle closed
  first; any `connect` / `disconnect` ends the wait.

## Terrain requests (`terrain.rs`)
- MCS answers ArduPilot's TERRAIN_REQUEST with TERRAIN_DATA from a `TerrainSource` the app
  sets (`Hub::set_terrain_source`: SRTM via `srtm::lookup`, downloads follow the Online box).
- Grid points are placed as ArduPilot looks them up: from the corner of their 1° square, not
  the grid's (`grid_points_are_where_the_vehicle_looks`; SITL check:
  `real_arduplane_loads_terrain_from_mcs`).
- Answers come from a sender thread (never the reader), paced at `SEND_GAP`; a block that isn't
  available yet is skipped (the vehicle asks again every 2 s) and its area shown
  (`VehicleState.terrain_supply`, one `gcs-message` per area, the pre-arm popup).

## GCS relay (`relay.rs`)
- Endpoints get all vehicle messages of a live link. Monitor: nothing reaches the vehicle;
  control: `Link::send_as` (the secondary's ids). Answers come from what MCS overheard: the
  relay never sends the vehicle its own messages.

## Telemetry logs (`tlog.rs`, `playback.rs`)
- Recorded by default for every live link into Documents\MCS\logs (SYSTEM > Settings), Mission
  Planner's format. Link threads only encode; a writer thread writes. On close the file moves
  to `<vehicle type>\<sysid>\`; no vehicle heard, no file.
- Playback is a link (`LinkConfig::Tlog`, `MCS_AUTOCONNECT=tlog:<path>`) through the same Hub
  path, so panels work unchanged; a .bin too (`dataflash_playback.rs`). Sends fail
  (`PLAYBACK_SENDS_NOTHING`); mission / param reads answer from the log at the moment shown.
  `LinkStatus.playback` tells the UI. Logic functions pause meanwhile unless unticked
  (`Logic::set_hold_in_playback`).
- Anything time-based on the Hub side must use the log's time during playback, not `Instant`
  (heartbeat age: `Player::heartbeat_age_ms`; paused, the vehicle stays connected).

## mavlink crate notes
- `mavlink` 0.21: dialect path is `mavlink::dialects::ardupilotmega`; `MavHeader.system_id` is
  `u32` (MCS uses u8 ids and ignores > 255). The `mav2-message-extensions` feature is on (needed
  for `mission_type`), so build messages with `..Default::default()`.
- Serial `recv()` retries timeouts forever: the serial reader uses `try_recv()`.

## Trying it
- No vehicle: `cargo run -p mcs-vehicle --example sim_vehicle` (fake ArduPlane, from `src-tauri/`),
  or real SITL from the SIMULATION screen.
- `cargo run -p mcs-vehicle --example vehicle_lists`: mission / fence / rally as stored (SITL 5762).
