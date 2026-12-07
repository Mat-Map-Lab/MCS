---
name: mcs-plugins
description: "Use when changing plugins: crates/mcs-plugin (supervisor, manifest, registry), src-tauri/src/plugins.rs, mcsplugin://, CONFIG > Plugins, the Plugin panel or a plugin page's bridge, plugin services, permissions or what plugins draw on the maps."
---

# Plugins

A plugin is a program outside MCS, in any language, with an `mcs-plugin.json` in its folder.
MCS never loads plugin code into its own process: a plugin crashing, hanging or flooding output
can't stall the UI or the link. Authors' guide `docs/plugins.md`, examples `examples/plugins/`
(run by `tests/examples.rs`): a protocol change updates all three.

## Where things are
- `crates/mcs-plugin` (depends on `mcs-util` only): `run.rs` Supervisor (no window, below-normal
  priority, kill-on-close job, time limit, cancel, output on reader threads, lines capped);
  `manifest.rs` (format, checks, args); `registry.rs` (`plugins.json`: folders, on / off, values,
  granted, autostart); `service.rs` (protocol 1, documented there; outbox: newest per topic + 64).
- `src-tauri/src/plugins.rs`: commands, a run's inputs, the `mcsplugin://` protocol;
  `plugin_services.rs`: services, permission checks, a 10 Hz pump (telemetry, map, page). The app is
  what connects plugins to the Hub, the mission and terrain: the crate knows none of them.
- UI: `src/plugins/` (pluginStore, pageBridge, pluginServices), `src/panels/map/pluginOverlay.ts`, `src/panels/plugin/`, `src/config/PluginsSettings.tsx`
  (CONFIG > Plugins: a column of plugins, Add plugin folder at its top, one plugin's page beside it).
  The add-panel menu lists each usable plugin by name (`pluginVariants`, `PanelDef.variants`).
- Home: `MCS_PLUGIN_HOME`, else `%LOCALAPPDATA%\MCS`: `plugins.json`, `plugins\` (installed, start
  off), `plugin-runs\<id>\` (cleared each run).

## Manifest rules
- `protocol` is 1; bump it for a change old plugins can't follow. Unknown fields are refused.
- `exe` (`find_exe`): a file in the plugin folder wins, else a bare name (`python`) on PATH. `args` use `{mission}`, `{terrainDir}`, `{run}`, `{job}`,
  `{plugin}`, `{<paramId>}`. An arg that is exactly one placeholder is dropped when empty / off.
- Param values are SI; `quantity` (alt, dist, short, speed, vspeed) makes the UI show and take them
  in the user's units. Validated in Rust (`PluginParam::accepts`); a saved value that no longer
  fits falls back to the default.
- A run also gets `job.json` and `MCS_PLUGIN_RUN`, `MCS_PLUGIN_JOB`, `PYTHONUNBUFFERED=1`.

## Services and permissions
- Permissions (`telemetry`, `mission`, `map`, `command`) are asked in the manifest and granted by the user;
  Rust refuses a service's message, `pageBridge` a page's, and tells it `refused`. Granting stops
  the service. Nothing a plugin sends may make MCS wait (no blocking write, bounded queues).
- Vehicle commands (`plugin_commands.rs`) only via mcs-logic `Logic::request`: it asks Send /
  Don't send unless Send without asking (disarmed only, unless also ticked for armed; arm /
  disarm always ask), logs the ACK; max 4 waiting.

## Pages
- `mcsplugin://` serves the run folder with a CSP sandbox into a `sandbox="allow-scripts"` iframe:
  no network, storage or reach into MCS; media only `data:` / `blob:`. Own WebView2 renderer
  process; never relax the sandbox or the CSP to make a page work.
- The only channel is `pageBridge.ts` (`{ mcs: 1, type }`): the message list is at its top. Only messages from that iframe's window are read; data ≤ 256 kB.
  MCS's messages must come from the iframe's parent (pages check `e.source === parent`), also in
  a pop-out: they're sent with `senderIn(win)`, never `contentWindow.postMessage` directly.
- New messages are a protocol change: document them in pageBridge.ts and keep old ones working.

## Tests
- `cargo test -p mcs-plugin` (fake_plugin: hello, fail, hang, flood, service, deaf); the IPC tests
  `a_plugin_is_added_configured_and_run`, `a_plugin_service_gets_what_it_was_granted_and_stops`;
  `src/plugins/pluginServices.test.ts` (a page's permissions, drawings, dragged markers).
- Driving the app: set `MCS_PLUGIN_HOME` to a scratch folder so the user's plugins aren't touched.
