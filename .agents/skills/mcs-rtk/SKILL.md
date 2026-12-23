---
name: mcs-rtk
description: "Use when changing RTK / GPS Inject: the mcs-rtk crate (RTCM 3 and UBX framing, NTRIP client, u-blox survey-in, the connection thread), GPS_RTCM_DATA (rtcm_inject.rs, Hub::send_rtcm), or the SETTINGS > RTK / GPS Inject page."
---

# RTK / GPS Inject

Corrections for the vehicle's RTK GPS, as Mission Planner's RTK / GPS Inject (ardupilot.org,
common-rtk-correction.html): a base GPS on a serial port surveyed in (accuracy m, time s), its
position saved and used again; an NTRIP caster; TCP or UDP.

- `crates/mcs-rtk/` (no MAVLink): `lib.rs` (`Rtk`: one source at a time on its own
  thread; open, read, send on, open again after `RETRY_AFTER`; status), `packets.rs` (RTCM 3 with
  CRC-24Q, UBX), `ubx.rs`, `ntrip.rs`, `nmea.rs`, `geo.rs`, `rtcm.rs`. Each module cites its source.
- App: `src-tauri/src/rtk.rs` (commands; the sink is `Hub::send_rtcm`, the caster's position the
  first vehicle with one). UI: `src/system/RtkInject.tsx`, `src/core/rtk.ts`; the Vehicle GPS
  plots (fix-type scatter and timeline, from telemetry, theme status colors): `GpsPlot.tsx`, `gpsTrack.ts`;
  the base's survey fixes (UBX-NAV-PVT, `RtkStatus.baseFix`) in the same scatter: `BasePlot.tsx`.

## Rules
- Protocol details come from documents, cited in the code: the u-blox F9 HPG Interface Description
  (UBX-22008968), BKG's Ntrip 1.0 definition, mavlink.io GPS_RTCM_DATA. The RTCM 10403 standard
  isn't public: nothing decodes message contents (1005's position) without a source.
- GPS_RTCM_DATA: 180 bytes each, at most 4 fragments; a fragmented frame whose length is a
  multiple of 180 ends with an empty fragment (`rtcm_inject.rs`). Longer frames are counted
  (`too_long`), never cut. The base is set to MSM4, which fits.
- One u-blox path for M8 and F9: CFG-TMODE3 and the 3-byte CFG-MSG (rate on the port it arrives
  on). A NAK (a message the receiver lacks) is counted, not an error.
- A survey-in that ends goes to time mode and stops averaging (Integration Manual 3.1.5.5.1). It
  starts again only as off, then (after the TMODE3 ACK and a second, `survey_step`) on, on connect
  too; a base still reporting its finished survey-in afterwards is `survey_in_error`, not hidden.
- NTRIP goes through the gate: `mcs_net::connect_tcp`, service `NtripCasters` (`mcs-network`).
  Serial, TCP and UDP sources are links, like the vehicle's. MCS sends an Ntrip 1.0 request
  and reads 1.0 ("ICY 200 OK") or 2.0 (HTTP, chunked) answers.
- The vehicle's position goes to a caster only when "Send the vehicle's position" is on (GGA every
  `GGA_EVERY`); a mountpoint whose STR `nmea` is 1 turns it on when picked.
- The connection is per session: never opened at start. `rtk.settings.v1` (COM port, NTRIP
  password) is never in a profile; `rtk.positions.v1` is ("This computer", off by default).
- "Send corrections to the vehicle" off: frames are shown and counted, nothing is sent.

## Tests
`cargo test -p mcs-rtk` (framing, UBX, GGA, base64 / chunked vectors; `tests/loopback.rs`: fake
casters and a fake TCP base on 127.0.0.1); `rtk_corrections_reach_the_vehicle` in
`src-tauri/src/ipc_tests.rs`; `src/system/RtkInject.test.tsx`, `GpsPlot.test.tsx`, `BasePlot.test.tsx`, `src/core/rtk.test.ts`.
No hardware: `cargo run -p mcs-rtk --example fake_base` (from the repository root) streams RTCM on
127.0.0.1:2101, as TCP or as an NTRIP caster with mountpoints (`MCS_FAKE_BASE_PORT` moves it).
