---
name: mcs-vehicle-link
description: "Use when changing connections (serial, UDP, TCP), the Hub, vehicle state and telemetry, flight modes, vehicle commands, MAVLink message handling, the GCS relay, or telemetry logs (.tlog recording and playback); also when upgrading the mavlink crate or comparing with Mission Planner's behavior."
---

# The vehicle link

`crates/mcs-vehicle/src/`: `link.rs` (transports, reader and GCS heartbeat threads, `LinkConfig`),
`hub.rs` (owns the link, per-vehicle state, commands, events), `vehicle.rs` (`VehicleState`: telemetry
in SI), `modes.rs` (flight modes per firmware). In the app: `src/telemetry.rs` (watches the Hub),
`src/connection.rs` (the top bar), `src/actions/` (`Commands`).

## Rules
- **Data flows one way:** link thread → `Hub` → `telemetry.rs` → a repaint. The window never waits on the
  link. Commands go through `Commands::run`: a thread, and the answer in Messages.
- **A driver can hold a write or an open for seconds** (a board on USB that restarts). Never send with
  the Hub's `link` locked: the window looks at it every frame. Closing waits `CLOSE_WAIT` at most.
- **Never crash:** link callbacks run inside `catch_unwind`; the shipped profiles in `Cargo.toml` keep
  `panic = "unwind"`. Panics are in the system log (`mcs-logging`).
- GCS identity: system id 255 (the user's choice: `link::gcs_sysid()`, never a literal), component 190.
  Its one editor: `src/gcs_id.rs`.
- Long texts come in pieces: use the Hub's `pass_on`, not STATUSTEXT.
- Radios and other non-vehicle heartbeats are never vehicles (`is_vehicle_heartbeat`).
- `VehicleState.has_position` is false within 0.001° of 0,0 (what an autopilot reports before it has
  a position).
- CONNECT listens for UDP on every network (a vehicle on Wi-Fi). `--connect` and runs by script (`--do`,
  `--screenshot`, `--bench`) listen on this PC only unless given `--lan`.
- A dropped serial link is opened again by `reconnect.rs`: same COM port only, dead handle closed
  first; any `connect` / `disconnect` ends the wait.
- An answer belongs to a vehicle **and a link**: the same ids on another link may be another
  vehicle.

## Terrain requests (`terrain.rs`)
- MCS answers ArduPilot's TERRAIN_REQUEST from the terrain store (`data_dir::answer_vehicles`). Grid
  points are placed as ArduPilot looks them up: from the corner of their 1° square.
- Answers come from a sender thread, paced; a block not available yet is skipped (the vehicle asks
  again) and its area shown (`VehicleState.terrain_supply`).

## GCS relay (`relay.rs`; page `src/services/relay/`)
- Endpoints get all vehicle messages of a live link. Monitor: nothing reaches the vehicle; control:
  `Link::send_as` (the other station's ids). Reads are answered from what MCS overheard: the relay
  never sends the vehicle messages of its own.

## Telemetry logs (`tlog.rs`, `playback.rs`)
- The Hub records every live link into the folder `crates/ui/mcs-pages/src/tlog.rs` gives it: on by default; SETTINGS >
  General changes both, from the next connection.
- Mission Planner's format, by default in Documents\MCS\logs (`MCS_TLOG_DIR` for trial runs). Link
  threads only encode; a writer thread writes.
- Playback is a link (`LinkConfig::Tlog`) through the same Hub path, so panels work unchanged; a .bin
  or .ulg too (`dataflash_playback.rs`, `ulog_playback.rs`). Sends fail; mission and parameter reads
  answer from the log.
- Anything time-based must use the log's time during playback, not `Instant` (heartbeat age:
  `Player::heartbeat_age_ms`; motion: `src/motion.rs`).

## mavlink crate notes
- Dialect `mavlink::dialects::ardupilotmega`; `MavHeader.system_id` is `u32` (MCS uses u8 ids, ignores
  > 255). `mav2-message-extensions` is on: build messages with `..Default::default()`.
- Serial: `serial.rs`, not the crate's: a blocked read holds up sends on Windows.

## Trying it
Fake vehicles: `drive-mcs`. Tests: `crates/mcs-vehicle/tests/*_loopback.rs`; those named `*_live.rs`
need real SITL and are `#[ignore]`d.
