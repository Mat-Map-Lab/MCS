# Skills for working on MCS

Rules and how-tos for coding assistants (and people) working on MCS, one folder per skill in
the [Agent Skills](https://agentskills.io) format. `AGENTS.md` routes to them; `npm run check:agents`
keeps the router, this table and the folders consistent.

`.claude/skills` is a symlink to this folder so Claude Code finds them by itself. On Windows git
checks it out as a link only with symlinks on (Developer Mode, then `git config core.symlinks true`
and check it out again); otherwise it's a small text file and agents read the skills by path from
`AGENTS.md`.

| Skill | Loads when the agent |
|---|---|
| [`mcs-features`](mcs-features/SKILL.md) | adds or changes anything shown, used or edited on more than one page (read first) |
| [`mcs-contract`](mcs-contract/SKILL.md) | changes a Tauri command, an event or a Rust type the UI sends or receives |
| [`mcs-format`](mcs-format/SKILL.md) | commits code, or the pre-commit hook or Format CI job complains: rustfmt, Prettier, `npm run format` |
| [`mcs-tests`](mcs-tests/SKILL.md) | writes, places or runs tests, stress tests or the latency benchmark |
| [`mcs-startup`](mcs-startup/SKILL.md) | touches what runs while MCS starts, adds a dependency, or sees check:bundle / check:startup fail |
| [`mcs-vehicle-link`](mcs-vehicle-link/SKILL.md) | changes connections, the Hub, telemetry, flight modes, MAVLink handling, the GCS relay or the mavlink crate |
| [`mcs-mission`](mcs-mission/SKILL.md) | changes PLAN, the waypoint table and its columns, fence / rally, KML, .waypoints files or the mission protocol |
| [`mcs-actions`](mcs-actions/SKILL.md) | changes the Actions tab, its tile grid or the safety switch |
| [`mcs-firmware`](mcs-firmware/SKILL.md) | changes how a flight controller or its bootloader is flashed, or the command-line tools' bin folder |
| [`mcs-params`](mcs-params/SKILL.md) | changes how parameters are read, written, documented or shown |
| [`mcs-logic`](mcs-logic/SKILL.md) | changes logic functions or adds a readout |
| [`mcs-maps`](mcs-maps/SKILL.md) | changes map types and sources, Google / Bing downloads, attribution, tile servers or MapLibre code |
| [`mcs-map-data`](mcs-map-data/SKILL.md) | changes the data folder, the tile cache, the FAA chart or SRTM terrain |
| [`mcs-network`](mcs-network/SKILL.md) | adds an outside request or service, or changes online mode, mirrors, the proxy, the policy or the CSP |
| [`mcs-ui-shell`](mcs-ui-shell/SKILL.md) | changes screens, panel modules and copies, tabs, the layout lock or resets |
| [`mcs-windows`](mcs-windows/SKILL.md) | changes tiling, pop-out windows, saved layouts, or upgrades dockview |
| [`mcs-ui-controls`](mcs-ui-controls/SKILL.md) | adds a button, a confirmation, a color, a displayed or typed-in quantity, or a setting |
| [`mcs-hud-layout`](mcs-hud-layout/SKILL.md) | adds a HUD element or changes its editor or UI profiles |
| [`mcs-i18n`](mcs-i18n/SKILL.md) | writes or changes text the UI shows, a translation or a language, or right-to-left layout |
| [`mcs-logging`](mcs-logging/SKILL.md) | adds or changes a log line, the system log, the System Log panel or Report an issue |
| [`mcs-joystick`](mcs-joystick/SKILL.md) | changes joystick / gamepad control: mcs-joystick (XInput, HID), RC overrides / MANUAL_CONTROL, the Joystick panel, device buttons |
| [`mcs-rtk`](mcs-rtk/SKILL.md) | changes RTK / GPS Inject: mcs-rtk (base GPS, survey-in, NTRIP), GPS_RTCM_DATA, its SETTINGS page |
| [`mcs-plugins`](mcs-plugins/SKILL.md) | changes plugins: the supervisor, manifests, the registry, SETTINGS > Plugins, the Plugin panel or a page's bridge |
| [`mcs-packaging`](mcs-packaging/SKILL.md) | changes the installer, the bundled SITL, licenses, notices or the release steps |
| [`drive-mcs`](drive-mcs/SKILL.md) | launches MCS and drives it from a script with the e2e driver: clicks, state, screenshots |
| [`mcs-docs`](mcs-docs/SKILL.md) | writes or changes the website's user guide (`site/`), its pictures or the scripts that take them |
| [`mcs-skills`](mcs-skills/SKILL.md) | edits AGENTS.md, this README or a skill: size limits, and `npm run check:agents` before pushing |
