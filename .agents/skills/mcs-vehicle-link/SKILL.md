---
name: mcs-vehicle-link
description: "Use when changing connections (serial, UDP, TCP), the Hub, vehicle state and telemetry, flight modes, vehicle commands, or MAVLink message handling; also when upgrading the mavlink crate or comparing with Mission Planner's behaviour."
---

# The vehicle link

`src-tauri/crates/mcs-vehicle/`: `link.rs` (transports, reader + GCS heartbeat threads,
`LinkConfig`), `hub.rs` (owns the link, per-vehicle state, commands, events), `vehicle.rs`
(`VehicleState`: telemetry decoded into SI), `modes.rs` (flight modes per firmware). The whole
map: `docs/architecture.md`.

## Rules
- **Data flows one way:** link thread → `Hub` → snapshot at a fixed 30 Hz → UI. The UI never
  waits on the link. Commands go UI → Tauri command → `Hub` method → link.
- **Nothing blocks the UI thread:** Tauri commands are `async`; blocking work uses
  `spawn_blocking`.
- **Never crash:** link callbacks run inside `catch_unwind`; release builds keep
  `panic = "unwind"` (`src-tauri/Cargo.toml`), never abort. Panics are appended to
  `%LOCALAPPDATA%\MCS\crash.log`.
- **Mission Planner compatibility:** GCS identity sysid 255 / compid 190. Mission Planner is a
  reference for behaviour and formats only: re-implement from the MAVLink spec and observed
  behaviour, never copy or port its code.
- Radios and other non-vehicle heartbeats are never vehicles (`is_vehicle_heartbeat`).
- `VehicleState.has_position` is false within 0.001° of 0,0 (what an autopilot reports before
  it has a position).

## mavlink crate notes (versions that bit us)
- `mavlink` 0.21: dialect path is `mavlink::dialects::ardupilotmega`; `MavHeader.system_id` is
  `u32` (MCS uses u8 ids and ignores > 255). The `mav2-message-extensions` feature is on (needed
  for `mission_type`), so build messages with `..Default::default()`.
- Serial `recv()` retries timeouts forever: the reader uses `try_recv()` for serial.

## Trying it
- No vehicle: `cargo run -p mcs-vehicle --example sim_vehicle` (fake ArduPlane, from `src-tauri/`),
  or real SITL from the SIMULATION screen.
- `cargo run -p mcs-vehicle --example vehicle_lists` dumps mission / fence / rally as stored on the
  vehicle (SITL's second port 127.0.0.1:5762, so MCS can stay on 5760).
- Mission Planner often holds UDP 14550: use another port (e.g. 14560) when testing.
- Tests and the fake vehicle bind 127.0.0.1 only: `mcs-tests`.
