---
name: mcs-params
description: "Use when changing how parameters are read, written, compared or saved to files, parameter documentation, the VEHICLE pages (parameter tree, groups)."
---

# Parameters

Vehicle parameters: MAVFTP or the list protocol, confirmed writes, docs from ArduPilot.

- **Parameter protocol:** ArduPilot values are numeric floats ("C cast"); PX4 integer params are
  bytewise in the float: `params::encode_value/decode_value` handle both, the UI sees numbers.
  Downloads try MAVFTP `@PARAM/param.pck?withdefaults=1` first (gives defaults, ~2 s on SITL),
  then fall back to the list protocol. A write is "done" only when the echoed
  PARAM_VALUE matches; `*_ENABLE` params are written last and trigger a re-read (new params appear).
  **MCS never reads the full parameter list on its own (user requirement).** Only: Refresh Params,
  the read on connect when "Pull params on connect" is ticked (setting
  `conn.pullParams`, default on; checked at connect time), and the re-read after writing an
  `*_ENABLE` param. **Armed vehicle:** every full read or write asks first while armed (Refresh
  Params, Write Params, the post-`*_ENABLE` re-read), and the read on connect waits until the
  vehicle disarms (`paramStore.waitingForDisarm`; reading all params over a weak link in flight
  takes minutes).
- **Which component:** the parameter tree and groups use the component picked in the connection bar's vehicle list
  (`selectedComponentStore`, default the autopilot); param commands take a `compid` (null =
  autopilot). Other components: list protocol only, plain floats, no dictionary (`listMeta`).
  Picking never starts a read. VEHICLE, Actions, the map and logic functions use only the
  autopilot's list (`findParam`, `fromAutopilot`); flight commands always go to the autopilot.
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
  shown docs lack ("Not in the ArduPilot 4.5.7 dictionary"). **Offline:** SYSTEM > Online services >
  Parameter dictionary downloads releases ahead of time, removes them (✕, `param_docs_remove`) and
  exports / imports them as one `.mcsdict` file, chosen per vehicle type and version in
  `ParamDictDialog` (`src/system/paramDictFile.ts`; Import… also takes a UI profile). A UI
  profile file can carry every docs file (part `paramDocs`, unticked by default;
  `param_docs_export` / `param_docs_import`: adds missing releases, replaces the latest only with
  a newer one).
- **VEHICLE pages** (`src/vehicle/`, ArduPilot only) write each change straight away
  (`writeSetupParam`: asks while armed or out of range; bound to the list it was made on;
  drops the tree's edit once taken; notes reboot-needing ones). Calibrations: `setup_command` (module docs of
  `mcs-vehicle/src/calibration.rs`; live check `sitl_live.rs`). Servo Output: one row per
  `SERVO<n>_FUNCTION` (1-32); ▲▼, wheel and Up / Down steps × the multipliers
  (`setup.servoSteps.v1`) are written once, 0.5 s after the last. Live position: `servoOutputs`.
