---
name: mcs-plugins
description: "Use when changing plugins: crates/mcs-plugin (supervisor, manifest, registry), src-tauri/src/plugins.rs, mcsplugin://, CONFIG > Plugins, the Plugin panel or a plugin page's bridge."
---

# Plugins

A plugin is a program outside MCS, in any language, with an `mcs-plugin.json` in its folder.
MCS never loads plugin code into its own process: a plugin crashing, hanging or flooding output
can't stall the UI or the link.

## Where things are
- `crates/mcs-plugin` (depends on `mcs-util` only): `run.rs` Supervisor (no window, below-normal
  priority, kill-on-close job, time limit, cancel, output on reader threads, lines capped);
  `manifest.rs` (format, checks, args); `registry.rs` (`plugins.json`: folders, on / off, values).
- `src-tauri/src/plugins.rs`: commands, a run's inputs, the `mcsplugin://` protocol. The app is
  what connects plugins to the Hub, the mission and terrain: the crate knows none of them.
- UI: `src/plugins/` (pluginStore, pageBridge), `src/panels/plugin/`, `src/config/PluginsSettings.tsx`
  (CONFIG > Plugins: a column of plugins, Add plugin folder at its top, one plugin's page beside it).
  The add-panel menu lists each usable plugin by name (`pluginVariants`, `PanelDef.variants`).
- Home: `MCS_PLUGIN_HOME`, else `%LOCALAPPDATA%\MCS`: `plugins.json`, `plugins\` (installed, start
  off), `plugin-runs\<id>\` (cleared each run).

## Manifest rules
- `protocol` is 1; a change that old plugins can't follow bumps it. Unknown fields are refused.
- `exe` is relative to the plugin folder; `args` use `{mission}`, `{terrainDir}`, `{run}`, `{job}`,
  `{plugin}`, `{<paramId>}`. An arg that is exactly one placeholder is dropped when empty / off.
- Param values are SI; `quantity` (alt, dist, short, speed, vspeed) makes the UI show and take them
  in the user's units. Validated in Rust (`PluginParam::accepts`); a saved value that no longer
  fits falls back to the default.
- Every run also gets `job.json` (mission, home, terrainDir, params) and `MCS_PLUGIN_RUN`,
  `MCS_PLUGIN_JOB`, `PYTHONUNBUFFERED=1`. Plugins print progress lines on stdout (flush them).

## Pages
- Served from the run folder by `mcsplugin://` with a CSP sandbox, into an iframe with
  `sandbox="allow-scripts"`: no network, no storage, no reach into MCS. WebView2 gives it its own
  renderer process; never relax the sandbox or the CSP to make a page work.
- The only channel is `pageBridge.ts` (`{ mcs: 1, type }`): `ready` / `save` from the page,
  `init` / `theme` to it. Only messages from that iframe's window are read; data ≤ 256 kB.
- New messages are a protocol change: document them in pageBridge.ts and keep old ones working.

## Tests
- `cargo test -p mcs-plugin` (fake_plugin: hello, fail, hang, flood); the IPC test
  `a_plugin_is_added_configured_and_run` (cmd.exe as the plugin).
- Driving the app: set `MCS_PLUGIN_HOME` to a scratch folder so the user's plugins aren't touched.
