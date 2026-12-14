---
name: mcs-joystick
description: "Use when changing joystick / gamepad control: the mcs-joystick crate (reading XInput gamepads and HID joysticks, mapping, the sender and its safety rules), RC_CHANNELS_OVERRIDE / MANUAL_CONTROL, the Joystick panel, the Joystick On / Off tile, or device buttons bound to Actions tab buttons."
---

# Joystick / gamepad control

A game controller drives the vehicle as a radio would. Behavior is from ardupilot.org's
`common-joystick` and `common-radio-control-calibration` pages and the parameter docs, cited in
the code.

## Where it is
- `src-tauri/crates/mcs-joystick/`: `pad.rs` (the device model: numbered axes -1..1 and buttons;
  XInput; `SystemPads`; a fake for tests), `hid.rs` (every other game controller through raw HID:
  VKB, Thrustmaster, pedals...), `mapping.rs` (setup types, each binding on its own device; presets from the devices plugged in; axis → PWM /
  MANUAL_CONTROL arithmetic, validation), `runner.rs` (the thread, `Core` with a passed-in clock
  for tests). No MAVLink: the Hub builds the messages (`Hub::rc_override`,
  `Hub::manual_control`), the app wires them (`src-tauri/src/joystick.rs`).
  `cargo run -p mcs-joystick --example pads` lists what MCS sees on this PC.
- UI: `src/joystick/` (`joystick.ts` engine on the startup path, `padActions.ts` lazy, `checks.ts`),
  the panel `src/panels/joystick/` (home System), the `joystick` tile (`actionTiles.tsx`),
  `joystickOn` in `CONFIRMABLE`, the Sub pilot-input lane (`failsafeFlow.ts`), spoken alert
  `joystick`, setting `joystick.setups.v3`: one setup per kind of vehicle, each axis and button
  naming its own device (a stick, pedals and a throttle together; profile category "Joystick").
  Until edited or turned on, the setup is MCS's default for the devices plugged in (`preset`:
  yaw on pedals, throttle on a throttle unit when there are some); turning on saves it.

## Safety rules (user requirement)
- Rust reads and sends, never the UI: a busy WebView must not freeze the sticks.
- XInput and raw HID reads, not Windows.Gaming.Input: WGI stops reporting while MCS isn't
  focused, freezing the sticks at their last place.
- Off at start. On only for one vehicle on one link: setup valid and fitting its devices, every
  device it uses plugged in and heard, RC ranges known, sticks centered and levers at idle.
- Off by itself when any device it uses, the link or the vehicle goes, the setup changes, a "Joystick off"
  button is pressed, or the loop panics. Then it sends the release (RC: 0 on chan1-8; Sub:
  neutral) a few times, never the last sticks: ArduPilot keeps an override for RC_OVERRIDE_TIME.
  Whatever closes the link sends the whole release first, while it still works: the Hub's
  `on_link_closing` hook (disconnect, a new link, SITL stopped); DroneCAN's SLCAN takeover and MCS
  closing call `release_now` / `release_on_exit` (bounded: a stuck link never holds up exit). A
  release needs the same link, not a fresh heartbeat, and the Hub sends only a real release
  (zeros; Sub neutral) without one.
- `joystick_start` carries the setup the UI checked, for the vehicle the user confirmed for: Rust
  sets and starts it under one lock and `Hub::with_steady_link` (no start during a link change).
  An edit made meanwhile is pushed after the start, which turns it off. Starting needs the mode
  channel parameter read (unread is refused, not assumed clear).
- Events go out in the order the changes happened (`JoystickHandle`'s order lock).
- Turning off never asks; turning on asks (`joystickOn`). The UI refuses on `checks.ts` errors
  (overrides off, another GCS id, the mode channel on a stick).
- RC ranges come from RCn_MIN / TRIM / MAX read by name (never the full list: `mcs-params`);
  saved setups never keep them.
- Device buttons work only while it is on. Actions tab buttons keep their confirmation:
  "Click twice" = press twice, "Click, then hold" = hold; "Allow while armed" checked again.

## Tests
`mcs-joystick` unit tests (rules on fake devices and clock; HID value, hat and naming rules),
`joystick_sticks_reach_the_vehicle_and_turning_off_releases_them` in `src-tauri/src/ipc_tests.rs`,
`src/joystick/joystick.test.tsx`.
