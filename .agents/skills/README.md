# Skills for working on MCS

Rules and how-tos for coding assistants (and people) working on MCS, one folder per skill in
the [Agent Skills](https://agentskills.io) format. `AGENTS.md` routes to them;
`node scripts/check-agents.mjs` keeps the router, this table and the folders consistent.

`.claude/skills` is a symlink to this folder so Claude Code finds them by itself. On Windows git
checks it out as a link only with symlinks on (Developer Mode, then `git config core.symlinks true`
and check it out again); otherwise it's a small text file and agents read the skills by path from
`AGENTS.md`.

| Skill | Loads when the agent |
|---|---|
| [`mcs-features`](mcs-features/SKILL.md) | adds or changes anything shown, used or edited on more than one page (read first) |
| [`mcs-constants`](mcs-constants/SKILL.md) | writes a number from outside MCS, shared math, or a citation |
| [`mcs-ui`](mcs-ui/SKILL.md) | writes UI code: a panel, a page, state, saved settings, work off the UI thread, startup, a dependency |
| [`mcs-ui-controls`](mcs-ui-controls/SKILL.md) | adds a button, a confirmation, a color, a shown or typed quantity, a toast, or wording |
| [`mcs-i18n`](mcs-i18n/SKILL.md) | adds or changes text the user reads, or translates it |
| [`mcs-ui-shell`](mcs-ui-shell/SKILL.md) | changes screens, tiling, panel copies, pop-out windows, the layout lock, resets, saved layouts |
| [`mcs-gpu`](mcs-gpu/SKILL.md) | changes how maps are drawn: wgpu, shaders, tile atlas, tracks, markers, 3D |
| [`mcs-hud-layout`](mcs-hud-layout/SKILL.md) | adds or changes a HUD element |
| [`mcs-vehicle-link`](mcs-vehicle-link/SKILL.md) | changes connections, the Hub, telemetry, flight modes, MAVLink, the GCS relay, .tlog files |
| [`mcs-mission`](mcs-mission/SKILL.md) | changes the plan, the waypoint table and its columns, fence / rally, KML, plan files or the mission protocol |
| [`mcs-actions`](mcs-actions/SKILL.md) | changes the Actions panel, the safety switch, how commands are sent, Fly To Here |
| [`mcs-params`](mcs-params/SKILL.md) | changes how parameters are read, written, documented or shown, or a VEHICLE page |
| [`mcs-firmware`](mcs-firmware/SKILL.md) | changes how a flight controller or its bootloader is flashed, or the command-line tools' bin folder |
| [`mcs-logic`](mcs-logic/SKILL.md) | changes logic functions, the user's buttons and switches, or adds a readout |
| [`mcs-joystick`](mcs-joystick/SKILL.md) | changes joystick / gamepad control |
| [`mcs-rtk`](mcs-rtk/SKILL.md) | changes RTK / GPS Inject |
| [`mcs-plugins`](mcs-plugins/SKILL.md) | changes plugins: supervisor, manifests, services, permissions, SETTINGS > Plugins |
| [`mcs-maps`](mcs-maps/SKILL.md) | changes map types and sources, Google / Bing downloads, attribution, tile servers |
| [`mcs-map-data`](mcs-map-data/SKILL.md) | changes the data folder, the tile cache, the FAA chart, radar loops or terrain |
| [`mcs-network`](mcs-network/SKILL.md) | adds an outside request or service, or changes online mode, mirrors, the proxy, the policy |
| [`mcs-logging`](mcs-logging/SKILL.md) | adds or changes a log line, the system log |
| [`mcs-tests`](mcs-tests/SKILL.md) | writes, places or runs tests |
| [`mcs-format`](mcs-format/SKILL.md) | commits code, or a formatting check complains |
| [`mcs-packaging`](mcs-packaging/SKILL.md) | changes the packages, the bundled SITL, licenses, notices, a dependency or the release workflows |
| [`drive-mcs`](drive-mcs/SKILL.md) | runs MCS from a script: clicks, fake vehicles, screenshots for a PR |
| [`mcs-docs`](mcs-docs/SKILL.md) | writes or changes the website's user guide (`site/`) |
| [`mcs-skills`](mcs-skills/SKILL.md) | edits AGENTS.md, this README or a skill |
