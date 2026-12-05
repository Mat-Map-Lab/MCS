---
name: mcs-logic
description: "Use when changing logic functions (CONFIG > Logic Functions, crates/mcs-logic, Logic Controls) or adding a readout."
---

# Logic functions

"When all / any conditions, do actions", running in Rust beside the link.

- **Logic functions** run in Rust (`crates/mcs-logic`, started in Tauri setup; commands + the `logic`
  event in `src-tauri/src/logic.rs`), beside the link, so a UI reload, a busy JS thread or a crashed
  WebView doesn't stop them (measured: `scripts/logic-bench/README.md`). "When all/any conditions →
  actions". Saved by Rust in `%LOCALAPPDATA%\MCS\logic.json` (export format; `MCS_LOGIC_FILE` overrides;
  the old `logic.rules.v1` / `logic.controls.v1` settings are migrated once when Rust has no file, then
  left as a backup). Inputs and actions: `catalogue.rs` (every numeric readout is an input; numbers SI,
  edited in display units; `arg: "point"` inputs take a lat, lon), generated for the editor as
  `core/generated/logicCatalogue.ts`; `logic/model.ts` adds the editor's side (choices from the
  vehicle's modes / mission commands, operator words, defaults, examples). A new action: an
  `ActionKind` + catalogue entry + a case in `runner.rs` (`carry_out` / `execute`) + its words in
  `catalogue::describe` and `logic/engine.ts` `describeAction` (`logic-describe-samples.json` checks
  both agree). The engine (`engine.rs`, pure, clock passed in) evaluates 20 Hz, chains settle in one
  step. **Each function watches one vehicle** (maintainer decision, PR #12): "Vehicle"
  (`LogicRule.vehicle`: the one selected in the UI, `logic_select_vehicle`, else the first; or a
  fixed system id) and "For" (`vehicleKind`: any / fixed wing incl. VTOL / multirotor incl. heli,
  from `VehicleClass`; with "selected", the selected vehicle if it is of that kind, else the first
  of that kind). Defaults (selected, any) = nothing to set up with one vehicle; radios etc. are
  never vehicles (`is_vehicle_heartbeat`). No vehicle of its kind: it doesn't apply (stops without
  "end" actions, as if disabled; `LogicState.watching` lacks it, the editor says so). When the
  vehicle a function watches changes (another one selected), it takes that vehicle's state without
  running actions, and so do functions that follow it ("function X is active") in that step. Vehicle commands run once per activation, only to a connected vehicle,
  ask first unless the function's "Prompt for confirmation" (`LogicRule.confirm`) is off (Send /
  Don't send shown by the UI, answered with `logic_answer`; 20 s, no answer = not sent, counted in
  Rust; arm / disarm always ask, reading never does: `asks_first`), and don't repeat within 30 s;
  other one-off actions not within 5 s; that guard is skipped when a button press started the
  function. "Write mission" asks the UI for the plan (`needPlan` → `logic_plan_reply`, 5 s) and
  refuses an empty one. The UI (`logic/engine.ts`) mirrors the state (active, switches, pressed,
  live condition values, HUD texts through the `logicText` widget, open questions) and does what
  only it can: messages, speech, sounds, switching screens, PLAN updates. Buttons / switches
  (switch positions not saved, all start off) are inputs `ctrl:<id>`, pressed in the "Logic
  Controls" module (`panels/logic`, home: config, opened on DATA). Export / import: JSON
  `{ format: "mcs-logic-functions" }`, imported as copies with new ids (references remapped; unknown
  parts left out; function off). Keep it easy to read: the editor shows a one-sentence summary and
  each condition's live value (from Rust).
- **Adding a readout:** readouts are computed in Rust (`mcs-vehicle/src/readouts.rs`: `READOUTS` + a case in
  `value`, sent as `VehicleState.readouts`); `npm run check:contract -- --write` regenerates the UI list
  (`core/generated/readouts.ts`) and the samples; add its old-style formula to `src/test/readoutReference.ts`
  (`core/fields.test.ts` checks both agree). Quick, Status and logic conditions pick it up.
