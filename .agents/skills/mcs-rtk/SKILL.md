---
name: mcs-rtk
description: "Use when changing RTK / GPS Inject: the mcs-rtk crate (RTCM 3 and UBX framing, NTRIP client, u-blox survey-in, the connection thread), GPS_RTCM_DATA (rtcm_inject.rs, Hub::send_rtcm), or the SETTINGS > RTK / GPS Inject page."
---

# RTK / GPS Inject

Corrections for the vehicle's RTK GPS, as Mission Planner's RTK / GPS Inject (ardupilot.org,
common-rtk-correction.html): a base GPS on a serial port surveyed in (accuracy m, time s), its
position saved and used again; an NTRIP caster; TCP or UDP.

- `crates/mcs-rtk/src/` (no MAVLink): `lib.rs` (`Rtk`: one source at a time on its own thread; open, read,
  send on, open again after `RETRY_AFTER`), `packets.rs` (RTCM 3, UBX), `ubx.rs`, `ntrip.rs`, `nmea.rs`,
  `rtcm.rs`; Earth-centered positions are `mcs-geo`'s `ecef`. Each module cites its source.
- `crates/ui/mcs-services/src/rtk/`: `page.rs`, `plot.rs` (the GPS plots), `settings.rs`, `track.rs`. The sink is
  `Hub::send_rtcm`; it works whether or not the window draws.

## Rules
- Protocol details come from documents, cited in the code: the u-blox F9 HPG Interface Description
  (UBX-22008968), BKG's Ntrip 1.0 definition, mavlink.io GPS_RTCM_DATA. The RTCM 10403 standard
  isn't public: nothing decodes message contents (1005's position) without a source.
- GPS_RTCM_DATA: 180 bytes each, at most 4 fragments; a fragmented frame whose length is a
  multiple of 180 ends with an empty fragment, unless it fills all 4 (`rtcm_inject.rs`). Longer
  frames are counted (`too_long`), never cut. The base is set to MSM4, which fits.
- One u-blox path for M8 and F9: CFG-TMODE3 and the 3-byte CFG-MSG. A NAK (a message the receiver
  lacks) is counted, not an error.
- A survey-in that ends goes to time mode and stops averaging (Integration Manual 3.1.5.5.1). It
  starts again only as off, then (after the TMODE3 ACK and a second) on; a base still reporting its
  finished survey-in afterwards is `survey_in_error`, not hidden.
- NTRIP goes through the gate: `mcs_net::connect_tcp`, service `NtripCasters` (`mcs-network`). Serial, TCP
  and UDP sources are links, like the vehicle's.
- The vehicle's position goes to a caster only when "Send the vehicle's position to the caster" is on; a
  mountpoint that needs it (STR `nmea` 1) turns it on when picked.
- Never connected at start. "Send corrections to the vehicle" off: frames are shown and counted,
  nothing is sent.
- `rtk.settings.v1` holds the NTRIP password: a file of its own (`crates/ui/mcs-services/src/store.rs`), never among the
  settings that can be shared, never in a log line.

## Tests
`cargo test -p mcs-rtk` (`crates/mcs-rtk/tests/loopback.rs`: fake casters and a fake base on 127.0.0.1),
`tests/rtk.rs` (to the vehicle, only while sending is on), `cargo test -p mcs-services -- rtk`.
No hardware: `cargo run -p mcs-rtk --example fake_base` streams RTCM on 127.0.0.1:2101, as TCP or as a
caster (`MCS_FAKE_BASE_PORT` moves it). A real serial base was not tried with the Rust UI.
