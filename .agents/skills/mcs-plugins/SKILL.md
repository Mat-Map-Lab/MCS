---
name: mcs-plugins
description: "Use when changing plugins: crates/mcs-plugin (supervisor, manifest, registry), crates/ui/mcs-services/src/plugins, SETTINGS > Plugins, plugin services, permissions, their vehicle commands or what they draw on the maps, the Plugin panel, a plugin's window or browser pages."
---

# Plugins

A plugin is a program outside MCS, in any language, with an `mcs-plugin.json` in its folder.
MCS never loads plugin code into its own process: a plugin crashing, hanging or flooding output
can't stall the window or the link. Authors' guide `docs/plugins.md`, examples `examples/plugins/`
(run by `crates/mcs-plugin/tests/examples.rs`): a protocol change updates all three.

## Where things are
- `crates/mcs-plugin/src/` (depends on `mcs-util` only): `run.rs` (the supervisor: no window, low
  priority, kill-on-close job, time limit, cancel, output capped), `manifest.rs`, `registry.rs`
  (`plugins.json`), `service.rs` (protocol 2, documented there; bounded outbox), `view.rs` (a panel's
  widgets and limits), `pages.rs` (the server of browser pages).
- `crates/ui/mcs-services/src/plugins/`: `run.rs` (inputs of one run), `service.rs` (feeding and hearing services, 10 Hz),
  `command.rs` (vehicle commands), `drawings.rs` (what they draw on maps), `host.rs` (their threads),
  `panel.rs` (the Plugin panel), `view_ui.rs` (drawing a view), `pages.rs` (opening browser pages),
  `mod.rs` (the page). The app connects plugins to the Hub, the plan and terrain: the crate knows
  none of them.
- Home: `MCS_PLUGIN_HOME`, else `%LOCALAPPDATA%\MCS`: `plugins.json`, `plugins\`, `plugin-runs\<id>\` (cleared
  each run).

## Manifest rules
- `protocol` is 2; bump it for a change old plugins can't follow. Unknown fields are refused.
- `exe`: a file in the plugin folder wins, else a bare name (`python`) on PATH. `args` use `{mission}`,
  `{terrainDir}`, `{run}`, `{job}`, `{plugin}`, `{<paramId>}`; an arg that is one placeholder is dropped
  when empty or off.
- Param values are SI; `quantity` makes the page show and take them in the user's units. A saved
  value that no longer fits falls back to the default.

## Services and permissions
- Permissions (`telemetry`, `mission`, `map`, `command`) are asked in the manifest and granted by the
  user; Rust refuses a message beyond them and tells the plugin `refused`. Granting stops the
  service. Nothing a plugin sends may make MCS wait.
- Vehicle commands only through mcs-logic's `Logic::request`: it asks Send / Don't send unless the
  user lets this plugin send without asking (disarmed only, unless also ticked for armed; **arm /
  disarm always ask**), and says the answer in Messages.
- What a plugin draws on a map is named as its own ("Plugin: <name>").

## How a plugin is seen (`ui`, its author's choice; #322)
- `panel`: views are checked in `mcs_plugin::view` off the UI thread; a new widget needs limits there, a
  drawing in `view_ui.rs` and a line in the authors' guide. No web view, no plugin code in MCS.
- `window`: the plugin's own; MCS only sends `show`.
- `browser`: 127.0.0.1 only, a server (so an origin) per plugin, a new secret each time. A page talks to
  its service and nothing else, so permissions are checked in one place. Opened only by a click.
- Start, Stop, Run and Open are one set of functions for the panel and SETTINGS > Plugins.

## Tests
`cargo test -p mcs-plugin` (`fake_plugin` can fail, hang, flood, go deaf); `cargo test -p mcs-services -- plugins`
(the test program starts itself again as the plugin). Trial runs set
`MCS_PLUGIN_HOME` (`drive-mcs`): with the user's folder, their services would start.
