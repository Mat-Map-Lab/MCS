---
name: mcs-joystick
description: "Use when changing joystick / gamepad control: the mcs-joystick crate (reading XInput gamepads and HID joysticks, mapping, the sender and its safety rules), RC_CHANNELS_OVERRIDE / MANUAL_CONTROL, the Joystick panel, or device buttons."
---

# Joystick / gamepad control

A game controller drives the vehicle as a radio would. Behavior is from ardupilot.org's
`common-joystick` and `common-radio-control-calibration` pages and the parameter docs, cited in
the code.

## Where it is
- `crates/mcs-joystick/src/`: `pad.rs` (devices as numbered axes and buttons; XInput; a fake for tests),
  `hid.rs` (all other controllers, raw HID), `mapping.rs` (setups, presets, axis → PWM or
  MANUAL_CONTROL), `runner.rs` (the thread; `Core` with a passed-in clock). No MAVLink: the Hub builds
  the messages (`Hub::rc_override`, `Hub::manual_control`).
  `cargo run -p mcs-joystick --example pads` lists what MCS sees on this PC.
- `crates/ui/mcs-services/src/joystick/`: `engine.rs` (owns it, beside the window), `setups.rs` (named profiles per kind of
  vehicle, one selected, setting `joystick.setups.v3`), `checks.rs` (what the vehicle's parameters say against it),
  `buttons.rs` (device buttons), `panel.rs`.

## Safety rules (user requirement)
- Its own thread reads and sends, never the UI: a busy window must not freeze the sticks.
- XInput and raw HID, not Windows.Gaming.Input: that stops reporting while MCS isn't focused,
  freezing the sticks at their last place.
- Off at every start. On only for one vehicle on one link: setup valid and fitting its devices,
  every device plugged in and heard, every bound axis read (an unread one isn't centered:
  `PadState::unread`), RC ranges known, sticks centered and levers at idle, by what
  they would send too (`not_at_rest`: expo below 0 makes much of a little).
- Off by itself when a device, the link or the vehicle goes, another vehicle is selected (its
  setup may be the same: two subs), the setup changes, a "Joystick off"
  button is pressed, or the loop panics. Then it sends the release (RC: 0 on chan1-8; Sub: neutral) a
  few times, never the last sticks: ArduPilot keeps an override for RC_OVERRIDE_TIME. Closing the
  link or the window releases first, within a bounded time.
- Turning off never asks; turning on asks, and is refused on an error from `checks.rs`.
- The send rate is the setup's (`rate_hz`, 5 to 50 Hz); `checks.rs` refuses one too slow for the vehicle's
  timeouts. The release keeps its own pace.
- RC ranges come from RCn_MIN / TRIM / MAX read by name (never the full list: `mcs-params`); saved
  setups never keep them.
- Device buttons work only while it is on, and keep the confirmation of what they press: "Click
  twice" = press twice, "Click, then hold" = hold. "Allow while armed" is checked again.

## Tests
`cargo test -p mcs-joystick` (rules on fake devices and clock); `tests/joystick.rs` (a fake vehicle:
releases on unplugging, closing the link and the window). A real gamepad was never tried with the
Rust UI: say so when a change depends on one.
