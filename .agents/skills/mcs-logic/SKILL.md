---
name: mcs-logic
description: "Use when changing logic functions (SETTINGS > Logic Functions, Buttons & Switches, crates/mcs-logic, the Logic Controls panel) or adding a readout."
---

# Logic functions

"When all / any conditions, do actions": `crates/mcs-logic` runs them on a thread beside the link,
drawn or not. The app's side is `crates/ui/mcs-services/src/logic/`: the editors (`functions.rs`, `controls.rs`), a
user's button (`button.rs`), the questions (`asks.rs`), and `Link` between window and engine.

## The engine
- `engine.rs` is pure (the clock is passed in): 20 Hz, chains settle in one step. `runner.rs` carries
  actions out. `catalog.rs`: every input and action; numbers SI, edited in display units.
- **Each function watches one vehicle** (maintainer decision): the selected one or a system id, and a
  kind (any, fixed wing with VTOL, multirotor with heli). None of its kind: it doesn't apply, and
  runs no "end" actions. A change of watched vehicle takes its state without running actions.
- **Vehicle commands** run once per activation, only to a connected vehicle, and ask first (Send /
  Don't send, 20 s, no answer = not sent) unless the function's "Prompt for confirmation" is off;
  **arm / disarm always ask**. They don't repeat within 30 s, unless a button press started them.
- "Write mission" asks the app for the plan and refuses an empty one.
- Paused during log playback unless the user unticks that (`Logic::set_hold_in_playback`).

## The user's buttons and switches
Made on SETTINGS > Buttons & Switches, kept with the functions, which can watch them
(`ctrl:<id>`). Draw one anywhere with `logic::of(ctx)` and `button::ui`: it asks in its own style, only
before something goes to the vehicle, and shows the answer. Switches all start off. Also pressed
by joystick buttons (`mcs-joystick`).

## Files
`%LOCALAPPDATA%\MCS\logic.json` (`MCS_LOGIC_FILE` for trial runs): old files must go on loading
(`crates/mcs-logic/testdata/logic-v1.json` is frozen). Export and import (`import.rs`): copies with new
ids; a function that uses something unknown here loses that part and comes in switched off.

## Adding
- **An action:** `ActionKind` (`model.rs`), its entry in `catalog.rs`, a case in `runner.rs`, its words in
  `catalog::describe`; in the app what the editor fills in (`crates/ui/mcs-services/src/logic/model.rs`). Does it send
  something to the vehicle? Then it must ask.
- **A readout:** a line in `READOUTS` and a case in `value` (`crates/mcs-vehicle/src/readouts.rs`), with its
  `Quantity`. Quick, Status and the logic inputs pick it up.

## Tests
`cargo test -p mcs-logic` (`crates/mcs-logic/tests/logic_loopback.rs`: a fake vehicle;
`crates/mcs-logic/tests/engine_stress.rs`: simulated time, its numbers with `-- --nocapture`);
`cargo test -p mcs-services -- logic`.
