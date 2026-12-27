MCS's command-line tools, shipped with MCS (installed as `<install folder>\bin`; add that folder
to PATH to run them from anywhere):

- `mcs-convert`: plan files between formats (mission, fence, rally, KML, .plan, .waypoints).
- `mcs-flash`: flash ArduPilot / PX4 firmware (.apj, .px4) onto a flight controller over USB.
- `mcs-mcp`: mission planning for AI assistants (MCP), which start it themselves.

Built by `node scripts/build-tools.mjs`; everything here except
this file is git-ignored. `<tool> --help` lists what each does.
