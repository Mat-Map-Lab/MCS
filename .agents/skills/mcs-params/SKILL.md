---
name: mcs-params
description: "Use when changing how parameters are read, written, compared or saved to files, parameter documentation, CONFIG > Full Parameter Tree, parameter groups or SETUP > Servo Output."
---

# Parameters

Vehicle parameters: MAVFTP or the list protocol, confirmed writes, docs from ArduPilot.

- **Parameter protocol:** ArduPilot values are numeric floats ("C cast"); PX4 integer params are
  bytewise in the float: `params::encode_value/decode_value` handle both, the UI sees numbers.
  Downloads try MAVFTP `@PARAM/param.pck?withdefaults=1` first (gives defaults; ~1400 plane params
  in ~2 s on SITL), then fall back to the list protocol. A write is "done" only when the echoed
  PARAM_VALUE matches; `*_ENABLE` params are written last and trigger a re-read (new params appear).
  **MCS never reads the full parameter list on its own (user requirement).** Only: Refresh Params,
  the read on connect when "Pull params on connect" is ticked (box under the connection fields,
  setting `conn.pullParams`, default on; checked at connect time), and the re-read after writing an
  `*_ENABLE` param. **Armed vehicle:** every full read or write asks first while armed (Refresh
  Params, Write Params, the post-`*_ENABLE` re-read), and the read on connect waits until the
  vehicle disarms (`paramStore.waitingForDisarm`; reading all params over a weak link in flight
  takes minutes).
- **Parameter docs aren't bundled** (ArduPilot's, GPL): downloaded from autotest.ardupilot.org and
  cached a week, else read from Mission Planner's install (`param_meta::load`).
- **SETUP > Servo Output** (`src/setup/`, ArduPilot only): one row per `SERVO<n>_FUNCTION` the
  vehicle has (1-32). Unlike the parameter tree, each change is written straight away
  (`writeServoParam`, queued per parameter), asking first while armed or outside the documented
  range; an unwritten tree edit of that parameter is dropped. ▲▼, wheel (focused box) and Up /
  Down steps × the user-editable multipliers (`setup.servoSteps.v1`) are written once, 0.5 s
  after the last. Live position: `servoOutputs` (SERVO_OUTPUT_RAW ports 0-1).
