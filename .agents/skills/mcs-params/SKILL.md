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
- **Which component:** CONFIG reads and writes the component picked in the connection bar's
  vehicle list (`selectedComponentStore`, Mission Planner's sysid list; defaults to the shown
  vehicle's autopilot), e.g. an ADS-B receiver or an mLRS radio: the param commands take a
  `compid` (null = the autopilot); another component gets the list protocol only (no MAVFTP),
  plain float values, and no parameter dictionary (`listMeta`). Picking one never starts a read
  (Refresh Params does). The vehicle's own pages (SETUP, Actions, the map, logic functions) use
  only its autopilot's list (`findParam`, `fromAutopilot`); flight commands always go to the
  autopilot.
- **Parameter dictionary** (the UI's name for ArduPilot's parameter docs; not bundled, GPL): downloaded from autotest.ardupilot.org
  (`param_meta::load`), **matched to the vehicle's firmware version** (`firmware_version.rs`:
  AUTOPILOT_VERSION, which the hub requests on connect, else the "ArduPlane V4.5.7" banner). Order:
  that release's `Parameters/versioned/<Plane|Copter|Rover|Sub>/stable-x.y.z/apm.pdef.xml`
  (`DocsMatch::Exact`); else the nearest published release of the same series (`Closest`: not
  every point release is published); else the latest (`Latest`, refreshed weekly; dev and alpha
  builds go straight here); else Mission Planner's install. Each release is its own file
  (`<cache>\Plane\4.5.7.apm.pdef.xml`) and is never overwritten by another version's, unlike
  Mission Planner. Helicopters use the Copter docs (they hold `H_`). The UI keys the set by
  firmware + version (`paramStore.loadMeta(firmware, sysid)`), reloads when the version arrives,
  says which docs are shown and how well they fit (`describeMeta`), and marks parameters the
  shown docs lack ("Not in the ArduPilot 4.5.7 dictionary"). **Offline:** CONFIG > System >
  Parameter dictionary downloads releases ahead of time, removes them (✕, `param_docs_remove`) and
  exports / imports them as one `.mcsdict` file, chosen per vehicle type and version in
  `ParamDictDialog` (`src/config/paramDictFile.ts`; Import… also takes a UI profile); a UI profile *file* can carry every docs file (part `paramDocs`, "This computer", unticked by default; gzip + base64,
  `param_docs_export` / `param_docs_import`: adds releases the PC lacks, replaces the latest
  only with a newer one).
- **SETUP > Servo Output** (`src/setup/`, ArduPilot only): one row per `SERVO<n>_FUNCTION` the
  vehicle has (1-32). Unlike the parameter tree, each change is written straight away
  (`writeServoParam`, queued per parameter), asking first while armed or outside the documented
  range; an unwritten tree edit of that parameter is dropped. ▲▼, wheel (focused box) and Up /
  Down steps × the user-editable multipliers (`setup.servoSteps.v1`) are written once, 0.5 s
  after the last. Live position: `servoOutputs` (SERVO_OUTPUT_RAW ports 0-1).
