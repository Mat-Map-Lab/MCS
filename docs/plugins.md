# Writing an MCS plugin

A plugin adds a tool to MCS. Examples: a line-of-sight check for a planned mission, a tracker that
draws on the maps, a panel with buttons that send vehicle commands. It is an ordinary program, in
any language: MCS starts it, talks to it in JSON, and shows its page in a panel.

This guide is for plugin authors. It covers protocol 1. Two working examples, identical apart from
the language, are in [`examples/plugins/`](../examples/plugins/): `node/breadcrumbs` and
`python/breadcrumbs`. Each has a helper file (`mcs-plugin.mjs`, `mcs_plugin.py`) that you can copy
into your own plugin.

## What a plugin can do

A plugin can do these things, in any combination:

- **Run** when the user clicks _Run now_. MCS can give it the PLAN mission and SRTM terrain, and
  shows its output lines as progress. When it finishes, its HTML page opens in a Plugin panel.
- **Run as a service:** keep running beside MCS and exchange JSON messages with it:
  - get telemetry and the PLAN mission;
  - draw on the maps;
  - send vehicle commands;
  - talk to its page.
- **Show a page:** HTML in a Plugin panel, which can do much of what a service does through
  `postMessage`.

**What MCS guarantees.** A plugin runs in its own process, so it can't crash MCS or slow its
display:

- MCS never waits on a plugin;
- it starts a plugin with no console window and at below-normal priority;
- it ends every plugin when MCS closes.

**What it can't guarantee.** A plugin runs with the user's own rights, like any program they
install, so installing one means trusting it. Permissions limit only what a plugin can get from MCS
or do through it: telemetry, the mission, the maps and vehicle commands.

## Quick start

1. Copy `examples/plugins/node/breadcrumbs` (or the Python one) to a folder of your own.
2. In MCS, open **SETTINGS > Plugins**, click **Add plugin folder…** and pick that folder.
3. Tick the permissions it asks for, then click **Start** under _Service_.
4. Click **Run now** to make its page, then right-click a tab bar and pick
   **Plan > Breadcrumbs (…)** to open the page.
5. Connect a vehicle. The track and a draggable _Base_ marker appear on the maps.

Installed plugins live in `%LOCALAPPDATA%\MCS\plugins\<folder>\`. MCS finds them by itself, and
each one starts turned off. A folder added with _Add plugin folder…_ stays where it is, which is
handy while you develop. Each plugin folder needs a manifest, `mcs-plugin.json`.

## The manifest: `mcs-plugin.json`

```json
{
  "protocol": 1,
  "id": "breadcrumbs-node",
  "name": "Breadcrumbs (Node example)",
  "version": "1.0.0",
  "description": "Draws the vehicle's track and a Base marker you can drag.",
  "exe": "node",
  "args": ["{plugin}/main.mjs", "page", "{run}"],
  "timeoutS": 10,
  "page": "page.html",
  "params": [{ "id": "trackLength", "label": "Track points", "type": "number", "default": 300, "min": 10, "max": 5000 }],
  "service": { "args": ["{plugin}/main.mjs", "service"] },
  "permissions": ["telemetry", "map", "command"]
}
```

| Field                            |                                                                                              |
| -------------------------------- | -------------------------------------------------------------------------------------------- |
| `protocol`                       | `1`.                                                                                         |
| `id`                             | Unique: 1–40 lowercase letters, digits and `-`.                                              |
| `name`, `version`, `description` | Shown in SETTINGS > Plugins.                                                                 |
| `exe`                            | The program to run. See [The program](#the-program).                                         |
| `args`                           | Arguments for a run, with [placeholders](#placeholders).                                     |
| `inputs`                         | What MCS prepares for a run: `"mission"`, `"terrain"`.                                       |
| `terrainMarginM`                 | How far around the mission to fetch terrain, in m. Default 3000.                             |
| `timeoutS`                       | A run is stopped after this many seconds: 1–3600, default 300.                               |
| `page`                           | The HTML page a run writes, relative to the run folder.                                      |
| `params`                         | Settings the user changes in SETTINGS > Plugins. See [Params](#params).                      |
| `service`                        | `{ "args": [...] }`: the program can also run as a service.                                  |
| `permissions`                    | What it asks for: `telemetry`, `mission`, `map`, `command`. See [Permissions](#permissions). |

Unknown fields are an error, so a typo doesn't go unnoticed. SETTINGS > Plugins shows what is
wrong.

## The program

`exe` is found in this order:

1. **A file in the plugin's folder**, such as `"dist/MyTool.exe"` or `"tool.exe"`. A program you
   ship always wins.
2. **A bare name with no folder**, such as `"tool"`. MCS also tries `tool.exe` in the plugin's
   folder.
3. **Otherwise, the name is looked up on PATH.** This is how a script plugin names its
   interpreter: `"exe": "python"` or `"node"` or `"pwsh"`, with the script in `args`
   (`"{plugin}/main.py"`).
4. An absolute path is used as it is.

If the program can't be found, SETTINGS > Plugins says so, for example "python isn't installed (not
in the plugin's folder or on PATH)". On Windows, `python` can be the Microsoft Store's "install
Python" shortcut. MCS recognizes it and says Python isn't installed.

**Scripts or a packaged program.** A script needs its interpreter installed on the user's PC.
To ship one file the user can run without that, package the plugin, for example with
PyInstaller. Prefer `--onedir` to `--onefile`: a one-file build unpacks itself on every start,
which takes seconds.

**How it runs.** It runs with no console window, at below-normal priority, and is ended when MCS
closes. Its working folder is the run folder for a run and the plugin's folder for a service.
These environment variables are set:

- `PYTHONUNBUFFERED=1`, so Python's output arrives line by line;
- for a run: `MCS_PLUGIN_RUN` (the run folder) and `MCS_PLUGIN_JOB` (`job.json`);
- for a service: `MCS_PLUGIN_SERVICE=1`.

### Placeholders

Each `{name}` in `args` is filled in. An argument that is exactly one placeholder is left out
when the value is empty, or when it is a flag that is off.

| Placeholder    |                                                                                                       |
| -------------- | ----------------------------------------------------------------------------------------------------- |
| `{plugin}`     | The plugin's folder.                                                                                  |
| `{run}`        | The run folder. The run writes its page here. Runs only.                                              |
| `{job}`        | `job.json` in the run folder: everything below as JSON. Runs only.                                    |
| `{mission}`    | The PLAN mission as a Mission Planner `.waypoints` file (`QGC WPL 110`). Needs `inputs: ["mission"]`. |
| `{terrainDir}` | MCS's SRTM folder (`.hgt` tiles), filled for the mission's area. Needs `inputs: ["terrain"]`.         |
| `{<param id>}` | A param's value. A flag that is on becomes its `arg`.                                                 |

`job.json` has `protocol`, `plugin`, `run`, `params`, and when asked for: `mission` (the file),
`home` (`lat`, `lon`, `altM`), `terrainDir` and `terrainHasOcean`.

### Params

```json
{ "id": "gcsAgl", "label": "Antenna height", "help": "Above the ground", "type": "number", "quantity": "alt", "default": 1.5, "min": 0, "max": 100 }
```

| `type`   |                                                                                                                                         |
| -------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `number` | Optional `quantity`: `alt`, `dist`, `short`, `speed` or `vspeed`. Shown in the user's units, always given to the plugin in SI (m, m/s). |
| `text`   | A string.                                                                                                                               |
| `choice` | `choices: [{ "value": "geo", "label": "Geometric" }, …]`.                                                                               |
| `flag`   | On or off. When on, it becomes `arg` (e.g. `"--allow-missing"`).                                                                        |

## Runs

A run happens when the user clicks _Run now_:

1. MCS makes a fresh run folder and prepares the inputs.
2. It starts `exe` with `args`.
3. Each line on standard output is shown as progress. Standard error lines are shown as errors,
   and the last ones explain a failure.
4. When the program exits with code 0, MCS shows `page` from the run folder in a Plugin panel.

A run is stopped after `timeoutS`, and the user can cancel it.

## Services

A service is the same program, started with `service.args`. It starts when the user clicks
_Start_ in SETTINGS > Plugins, or when MCS opens if they ticked _Start with MCS_. It stops when they
click _Stop_, change its permissions, or close MCS.

MCS and the service exchange JSON, one object per line, in UTF-8. MCS writes to the service's
standard input and reads its standard output. Write a whole line and flush it.

- A line that isn't JSON goes to MCS's system log, as does standard error.
- A JSON line MCS can't read is answered with `refused` (`what`: `"message"`) and the reason.

### MCS → service

| `type`          | Fields                                                                                                  |
| --------------- | ------------------------------------------------------------------------------------------------------- |
| `hello`         | First message: `protocol`, `plugin` (its id), `granted` (the permissions given), `params` (values, SI). |
| `telemetry`     | `vehicles`: every vehicle's state, at the rate subscribed. Newest only: a slow reader skips frames.     |
| `mission`       | `mission`: the PLAN mission whenever it changes, unsaved edits included. `null` when there is none.     |
| `page`          | `data`: what its page sent (`{ type: "service", data }`).                                               |
| `markerMoved`   | `id`, `lat`, `lon`: the user dragged one of its markers.                                                |
| `commandResult` | `id`, `what`, `ok`, `detail`, `mission`: what became of a `command`.                                    |
| `refused`       | `what`, `why`: a message it sent was refused, for example because a permission isn't granted.           |
| `stop`          | Exit now. MCS ends the process 2 s later.                                                               |

When MCS closes, the service's standard input closes; exit then too.

### Service → MCS

| `type`         | Fields                                                                                                                                                  |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `subscribe`    | `topics`: `"telemetry"` (needs `telemetry`) and/or `"mission"` (needs `mission`). `hz`: telemetry rate, 0.2–10, default 2. Replaces the last subscribe. |
| `status`       | `text`: one line about what it is doing, shown in SETTINGS > Plugins.                                                                                   |
| `log`          | `text`, `level` (`"info"` or `"warn"`): a line in MCS's system log.                                                                                     |
| `page`         | `data`: any JSON, sent to its open pages.                                                                                                               |
| `overlay`      | `id`, `geojson`: draw GeoJSON on the maps; `null` removes it. Needs `map`.                                                                              |
| `marker`       | `id`, `lat`, `lon`, optional `label` and `draggable`. Needs `map`.                                                                                      |
| `removeMarker` | `id`.                                                                                                                                                   |
| `command`      | A vehicle command. See [Vehicle commands](#vehicle-commands). Needs `command`.                                                                          |

**Limits.** These limits keep a plugin from slowing MCS:

- A message line can be at most 1 MiB.
- Up to 64 messages wait for a service that isn't reading; the oldest are dropped. Telemetry and
  the mission are never queued: a service that reads slowly gets the newest.
- The system log takes 20 lines per 10 s from a service; the rest are counted, not logged.

### Telemetry

`vehicles` is a list with one entry per vehicle. Units: angles are in degrees, distances in m and
speeds in m/s. The fields you'll use most:

- identity and state: `sysid`, `connected`, `armed`, `modeName`, `vehicleClass`;
- position: `lat`, `lon`, `hasPosition`, `altMsl`, `altRel`;
- attitude and motion: `roll`, `pitch`, `yaw`, `heading`, `groundspeed`, `airspeed`, `climb`;
- battery: `batteryVoltage`, `batteryRemaining` (in %, or -1 when unknown);
- GPS: `gpsFix`, `gpsSats`;
- mission progress: `currentWp`, `wpDist`;
- `home`.

The full list is in MCS's `src/core/generated/VehicleState.ts`.

### Missions

A mission is `{ home, items }`. `home` and each item is `{ command, frame, param1…param4, x, y, z,
autocontinue }`, where `command` is the MAV_CMD number and `frame` is the MAV_FRAME number. For a
positional command, `x` and `y` are latitude and longitude in degrees and `z` is the altitude in m.
The `frame` says what the altitude is relative to.

## Pages

A plugin's page is HTML shown in a Plugin panel, inside a sandboxed iframe:

- Inline scripts and styles work.
- It has no network access, no storage and no access to MCS itself.
- Images, video and audio work only from inside the page: a `data:` URL, or a `blob:` URL the
  page makes itself (for example a clip embedded as base64, turned into a `Blob`). A `<video>`
  starts muted: browsers only play sound after a click in the page.
- Everything goes through `window.postMessage`, and every message is `{ mcs: 1, type, … }`.

```js
const send = (msg) => parent.postMessage({ mcs: 1, ...msg }, "*");
window.addEventListener("message", (e) => {
  if (e.source !== parent || e.data?.mcs !== 1) return;
  // e.data.type: "init", "telemetry", "service", ...
});
send({ type: "ready" });
```

| page → MCS                          |                                                                                  |
| ----------------------------------- | -------------------------------------------------------------------------------- |
| `ready`                             | The page is listening; MCS answers `init`.                                       |
| `save`                              | `data`: keep this JSON for the plugin (at most 256 kB). It comes back in `init`. |
| `subscribe`                         | `topics`, `hz`, as for a service.                                                |
| `service`                           | `data`: to its service, which gets it as a `page` message.                       |
| `overlay`, `marker`, `removeMarker` | As for a service. Needs `map`.                                                   |
| `command`                           | `id`, `sysid`, `kind`, `params`, `mission`, as for a service. Needs `command`.   |

| MCS → page                                |                                                                                           |
| ----------------------------------------- | ----------------------------------------------------------------------------------------- |
| `init`                                    | `theme` (`scheme`, `fontSize`, `colors`), `data` (saved last time, or `null`), `granted`. |
| `theme`                                   | The user changed MCS's theme.                                                             |
| `telemetry`, `mission`                    | As for a service.                                                                         |
| `service`                                 | `data`: what its service sent.                                                            |
| `markerMoved`, `commandResult`, `refused` | As for a service.                                                                         |

Use `theme.colors` (`bg`, `text`, `accent`, …) so the page matches MCS's theme.

## The maps

- **Overlays:** GeoJSON shapes, styled by [simplestyle](https://github.com/mapbox/simplestyle-spec)
  properties: `stroke`, `stroke-width`, `stroke-opacity`, `fill`, `fill-opacity`,
  `marker-color` and `title`. Without them, MCS uses its theme's accent color.
- **Markers:** points with an optional label. A draggable marker reports where the user dropped
  it with `markerMoved`, to whoever placed it: the service or the page.
- Everything a plugin draws shows **"Plugin: \<name\>"** in the maps' attribution.
- Drawings go away:
  - when the `map` permission is taken back or the plugin is turned off;
  - a service's drawings, when the service stops;
  - a page's drawings, when its last page closes.

## Vehicle commands

```json
{ "type": "command", "id": "rtl-1", "kind": "setMode", "params": { "mode": "RTL" } }
```

`id` is yours and comes back in the result. `sysid` picks the vehicle; the default is the vehicle
selected in MCS, else the first one. Numbers are SI.

| `kind`          | `params`                                                                             |
| --------------- | ------------------------------------------------------------------------------------ |
| `setMode`       | `mode`: a mode name of the vehicle's firmware (`"RTL"`, `"Loiter"`, `"AUTO"`).       |
| `rtl`           | None.                                                                                |
| `gotoWp`        | `seq`: the mission item to fly to, in the vehicle's numbering (ArduPilot: home = 0). |
| `setServo`      | `servo`, `pwm` (µs).                                                                 |
| `setRelay`      | `relay` (the first is 0), `state` (`"on"` or `"off"`).                               |
| `setParam`      | `name`, `value`.                                                                     |
| `arm`, `disarm` | None.                                                                                |
| `readMission`   | None. The vehicle's mission comes back in the result's `mission`.                    |
| `writeMission`  | None, but `mission` is required (`{ home, items }`). An empty mission is refused.    |
| `command`       | Any COMMAND_LONG: `command` (the MAV_CMD number), `p1`…`p7`.                         |

The result:

```json
{ "type": "commandResult", "id": "rtl-1", "what": "change mode to RTL", "ok": true, "detail": "accepted", "mission": null }
```

`detail` is `accepted`, `sent`, `read` or `written`, or says why not. For example: `denied`,
`not supported by the vehicle`, `no answer`, `not sent (the user said no)`, `not sent (no answer)`,
`no vehicle connected`, or `the command permission isn't granted (SETTINGS > Plugins)`.

**The user decides.** By default, every command asks the user _Send / Don't send_, naming the
plugin; with no answer in 20 s it isn't sent. In SETTINGS > Plugins the user can tick these:

- _Send without asking_: commands go straight to the vehicle while it is disarmed.
- _…also while armed_: commands go straight to the vehicle in flight too.

**Arm and disarm always ask.** Write your plugin so that "not sent" is a normal outcome.

A plugin can have at most 4 commands waiting, for the user or the vehicle; more are refused.
Reading or writing a mission from a plugin never changes the PLAN screen.

## Permissions

| Permission  | Lets it                                            |
| ----------- | -------------------------------------------------- |
| `telemetry` | Subscribe to every vehicle's state (≤ 10 Hz).      |
| `mission`   | Subscribe to the PLAN mission as it is edited.     |
| `map`       | Draw shapes and markers on the PLAN and DATA maps. |
| `command`   | Send vehicle commands; see above.                  |

The manifest asks for permissions, and the user grants them one by one. A message that needs a
permission it wasn't granted is refused (`refused`). Check `granted` in `hello` or `init` and tell
the user what is missing, as the examples do.

## Units and numbers

- Everything MCS gives a plugin, or takes from it, is in SI: meters, m/s and degrees for angles,
  latitude and longitude. MCS converts only what it shows the user.
- Vehicle parameters (`setParam`) are the exception: they are passed exactly as the autopilot
  defines them.

## Sharing a plugin

A plugin is its folder. To install it, the user copies the folder into
`%LOCALAPPDATA%\MCS\plugins\` or adds it with _Add plugin folder…_. MCS doesn't download or bundle
plugins: a plugin's license is its author's, and anything it depends on is its author's to ship.
If it's a script, say which interpreter it needs.
