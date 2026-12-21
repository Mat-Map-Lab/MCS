MCS's command-line tools, shipped with MCS (installed as `<install folder>\bin`; add that folder
to PATH to run them from anywhere):

- `mcs-convert`: plan files between formats (mission, fence, rally, KML, .plan, .waypoints).
- `mcs-flash`: flash ArduPilot / PX4 firmware (.apj, .px4) onto a flight controller over USB.

Built by `scripts/build-tools.mjs` before every `npm run tauri build`; everything here except
this file is git-ignored. `<tool> --help` lists what each does.
