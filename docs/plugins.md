# Writing an MCS plugin

A plugin adds a tool to MCS. Examples: a line-of-sight check for a planned mission, a tracker that
draws on the maps, a panel with buttons that send vehicle commands. It is an ordinary program, in
any language: MCS starts it and talks to it in JSON. It is seen in a panel MCS draws, in a window of
its own, or on a page in the user's browser: you choose.

This guide is for plugin authors. It covers protocol 2; for a plugin made for protocol 1, see
[Moving from protocol 1](#moving-from-protocol-1). Working examples are in
[`examples/plugins/`](../examples/plugins/): Breadcrumbs, a panel, in Node and in Python; one with a
window of its own; and one with a page in the browser. Each has a helper file (`mcs-plugin.mjs`,
`mcs_plugin.py`) that you can copy into your own plugin.

## What a plugin can do

A plugin can do these things, in any combination:

- **Run** when the user clicks _Run now_. MCS can give it the planned mission and SRTM terrain, and
  shows its output lines as progress. When it finishes, MCS can show the result it wrote.
- **Run as a service:** keep running beside MCS and exchange JSON messages with it:
  - get telemetry and the planned mission;
  - draw on the maps;
  - send vehicle commands;
  - show something and hear what the user does with it.
- **Be seen** the way you choose: see [What the user sees](#what-the-user-sees).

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
4. Right-click a tab bar and pick **Mission > Plugin**, then choose Breadcrumbs in the panel.
5. Connect a vehicle. The track and a draggable _Base_ marker appear on the maps.

Installed plugins live in `%LOCALAPPDATA%\MCS\plugins\<folder>\`. MCS finds them by itself, and
each one starts turned off. A folder added with _Add plugin folder…_ stays where it is, which is
handy while you develop. Each plugin folder needs a manifest, `mcs-plugin.json`.

## The manifest: `mcs-plugin.json`

```json
{
  "protocol": 2,
  "id": "breadcrumbs-node",
  "name": "Breadcrumbs (Node example)",
  "version": "1.0.0",
  "description": "Draws the vehicle's track and a Base marker you can drag.",
  "exe": "node",
  "args": ["{plugin}/main.mjs", "legs", "{mission}", "{run}"],
  "timeoutS": 10,
  "inputs": ["mission"],
  "ui": { "type": "panel" },
  "result": "legs.json",
  "params": [{ "id": "trackLength", "label": "Track points", "type": "number", "default": 300, "min": 10, "max": 5000 }],
  "service": { "args": ["{plugin}/main.mjs", "service"] },
  "permissions": ["telemetry", "map", "command"]
}
```

| Field                            |                                                                                              |
| -------------------------------- | -------------------------------------------------------------------------------------------- |
| `protocol`                       | `2`.                                                                                         |
| `id`                             | Unique: 1–40 lowercase letters, digits and `-`.                                              |
| `name`, `version`, `description` | Shown in SETTINGS > Plugins.                                                                 |
| `exe`                            | The program to run. See [The program](#the-program).                                         |
| `args`                           | Arguments for a run, with [placeholders](#placeholders).                                     |
| `inputs`                         | What MCS prepares for a run: `"mission"`, `"terrain"`.                                       |
| `terrainMarginM`                 | How far around the mission to fetch terrain, in m. Default 3000.                             |
| `timeoutS`                       | A run is stopped after this many seconds: 1–3600, default 300.                               |
| `ui`                             | How it is seen. See [What the user sees](#what-the-user-sees).                               |
| `result`                         | The file a run writes for the user, relative to the run folder. See [Results](#results).     |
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

| Placeholder    |                                                                                                          |
| -------------- | -------------------------------------------------------------------------------------------------------- |
| `{plugin}`     | The plugin's folder.                                                                                     |
| `{run}`        | The run folder. The run writes its result here. Runs only.                                               |
| `{job}`        | `job.json` in the run folder: everything below as JSON. Runs only.                                       |
| `{mission}`    | The planned mission as a Mission Planner `.waypoints` file (`QGC WPL 110`). Needs `inputs: ["mission"]`. Runs only. |
| `{terrainDir}` | MCS's SRTM folder (`.hgt` tiles), filled for the mission's area. Needs `inputs: ["terrain"]`. Runs only. |
| `{<param id>}` | A param's value. A flag that is on becomes its `arg`.                                                    |

`job.json` has `protocol`, `plugin`, `run`, `params`, and when asked for: `mission` (the file),
`home` (`lat`, `lon`, `altM`), `terrainDir` and `terrainHasOcean`. A run that asks for the mission
fails if fewer than two places are in it, home counted.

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
4. When the program exits with code 0, MCS shows the [result](#results), if the manifest names one.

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
| `mission`       | `mission`: the planned mission whenever it changes, unsaved edits included. `null` when there is none.  |
| `uiAction`      | `id`, `revision`, `value`: what the user did in its [panel](#a-panel).                                  |
| `show`          | The user clicked _Open window_: open [its window](#a-window-of-its-own) or bring it to the front.       |
| `pageOpened`    | One of its [pages](#pages-in-the-browser) was opened and knows nothing yet.                             |
| `page`          | `data`: what one of its pages sent.                                                                     |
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
| `view`         | `view`: what its [panel](#a-panel) shows from now on; `null` empties it.                                                                                |
| `page`         | `data`: any JSON, sent to its open [pages](#pages-in-the-browser).                                                                                      |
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

The full list is `VehicleState` in MCS's `crates/mcs-vehicle/src/`.

### Missions

A mission is `{ home, items }`. `home` and each item is `{ command, frame, param1…param4, x, y, z,
autocontinue }`, where `command` is the MAV_CMD number and `frame` is the MAV_FRAME number. For a
positional command, `x` and `y` are latitude and longitude in degrees and `z` is the altitude in m.
The `frame` says what the altitude is relative to.

## What the user sees

`ui` in the manifest says how your plugin is seen. Choose one:

| `ui`                                              | The user sees                          | Good for                                                 |
| ------------------------------------------------- | -------------------------------------- | -------------------------------------------------------- |
| `{ "type": "panel" }`                             | A Plugin panel that MCS draws          | Most plugins: readouts, buttons, settings, tables, lines |
| `{ "type": "window" }`                            | A window your service opens itself     | An interface of your own, with any toolkit               |
| `{ "type": "browser", "page": "web/page.html" }` | A page in the user's browser           | An interface in HTML                                     |
| left out                                          | Only SETTINGS > Plugins, and the maps | A plugin that only draws on the maps or works by itself  |

For all of them the user adds a **Plugin** panel to a screen and chooses your plugin in it. It has the
buttons to start and stop the service, to run, and to open the window or page. The same buttons are
on SETTINGS > Plugins.

### A panel

Your service sends the whole view each time something in it changes, and MCS draws it in the user's
theme:

```json
{
  "type": "view",
  "view": {
    "revision": 12,
    "items": [
      { "type": "value", "label": "From base", "value": 111.2, "quantity": "dist" },
      { "type": "button", "id": "rtl", "label": "Return to launch" }
    ]
  }
}
```

| Item        | Fields                                                                                                                       |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `text`      | `text`; `style`: `normal`, `heading`, `big`, `muted`, `warning` or `error`.                                                  |
| `value`     | `label`, `value` (a number, or `null` when not known); `quantity` or `unit`, `decimals`.                                     |
| `progress`  | `value` (0 to 1); `label`.                                                                                                   |
| `separator` | None.                                                                                                                        |
| `section`   | `title`, `items`: the user can fold it.                                                                                      |
| `row`       | `items`, side by side.                                                                                                       |
| `button`    | `id`, `label`; `primary`, `enabled`.                                                                                         |
| `checkbox`  | `id`, `label`, `value` (`true` or `false`); `enabled`.                                                                       |
| `choice`    | `id`, `label`, `value`, `choices` (`[{ "value", "label" }, …]`); `enabled`.                                                  |
| `number`    | `id`, `label`, `value`; `quantity` or `unit`, `min`, `max`, `decimals` (default 2), `enabled`.                               |
| `input`     | `id`, `label`, `value` (a line of text); `hint`, `enabled`.                                                                  |
| `table`     | `columns` (`[{ "title", "quantity", "decimals" }, …]`), `rows` (lists of numbers, texts and `null`, one per column).         |
| `chart`     | `series` (`[{ "name", "points": [[x, y], …] }, …]`); `title`, `x` and `y` (`{ "label", "quantity" }`).                        |

`quantity` is one of those of a [param](#params). Such numbers are SI in both directions; MCS shows and
takes them in the user's units.

**What the user does** comes back as `uiAction`:

```json
{ "type": "uiAction", "id": "height", "revision": 12, "value": 30.5 }
```

- `value` is the control's new value. A button has none.
- `revision` is that of the view it was done in: your own count, 0 if you don't send one. Use it to
  ignore a click made on a view that has since changed.
- Send a view with the new value. Until one comes, MCS shows what the user chose, for up to 1.5 s.
- Keep a control's `id` the same from view to view. MCS doesn't overwrite a field while the user is
  typing in it, and drops a click on a button whose `id` or `label` changed while it was pressed.

**Limits.** A view that breaks one of these is refused, and the last good one stays:

- 500 items, 6 levels of sections and rows, and no `id` used twice;
- 4000 characters in a text, 200 in a label or cell;
- 20 columns and 1000 rows in a table;
- 8 lines of 2000 points in a chart;
- 1 MiB in all, as for every message.

The view goes away when the service stops.

### A window of its own

Your service opens the window, with any toolkit, and gets its data and sends its commands as usual.
When the user clicks _Open window_, MCS starts the service if needed and sends `show`: open the window
then, or bring it to the front. Close it on `stop`.

MCS doesn't place the window, or keep its size and position: that is up to you.

### Pages in the browser

MCS serves your page on this PC only, at an address with a secret in it that changes each time, and
opens it in the user's browser when they click _Open page_. All of the folder `page` is in is served
with it, so put your scripts and images there, and nothing else.

A page talks to your service, and to nothing else: the service has the telemetry and sends the
commands. Load `../mcs.js` from a page directly in that folder:

```html
<script src="../mcs.js"></script>
<script>
  mcs.on("init", ({ theme, running }) => {}); // now, and when the service starts or stops
  mcs.on("service", ({ data }) => {}); // what the service sent with { "type": "page", "data": … }
  mcs.on("closed", () => {}); // MCS closed, or the plugin was turned off
  mcs.send({ action: "rtl" }); // the service gets { "type": "page", "data": { "action": "rtl" } }
</script>
```

- `theme` has `scheme` (`dark` or `light`), `fontSize` and `colors` (`bg`, `text`, `accent`, …), as they
  were when the page was opened.
- `mcs.send` fails with the reason when the service isn't running.
- The page can load nothing from the internet: only its own files, and `data:` and `blob:` images,
  video and audio.
- Up to 4 pages of a plugin can be open at once.

### Results

A run can write a file for the user, named by `result`:

- For a `panel`, a `.json` file with a view (`{ "items": […] }`) without controls: a run has ended, so nobody
  would hear them. The panel shows it.
- For the `browser`, an `.html` file. _Open result_ opens it, and it can use other files in its folder.

A plugin with only runs needs no service.

## The maps

- **Overlays:** GeoJSON shapes, styled by [simplestyle](https://github.com/mapbox/simplestyle-spec)
  properties: `stroke`, `stroke-width`, `stroke-opacity`, `fill`, `fill-opacity`,
  `marker-color` and `title`. Without them, MCS uses its theme's accent color.
- **Markers:** points with an optional label. A draggable marker reports where the user dropped
  it with `markerMoved`.
- Everything a plugin draws shows **"Plugin: \<name\>"** in the maps' attribution.
- Drawings go away:
  - when the `map` permission is taken back or the plugin is turned off;
  - when the service stops.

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
Reading or writing a mission from a plugin never changes the MISSION screen.

## Permissions

| Permission  | Lets it                                                 |
| ----------- | ------------------------------------------------------- |
| `telemetry` | Subscribe to every vehicle's state (≤ 10 Hz).           |
| `mission`   | Subscribe to the planned mission as it is edited.       |
| `map`       | Draw shapes and markers on the MISSION and FLIGHT maps. |
| `command`   | Send vehicle commands; see above.                       |

The manifest asks for permissions, and the user grants them one by one. A message that needs a
permission it wasn't granted is refused (`refused`). Check `granted` in `hello` and tell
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

## Moving from protocol 1

MCS 0.11 has no web view, so protocol 1's page in a panel is gone. MCS doesn't run a plugin that says
`"protocol": 1`. To update one:

1. Set `"protocol": 2`. A service without a page needs nothing else.
2. Replace `page` with `ui`, and `result` if a run made the page.
   - Keeping the HTML: use `browser`. For a fixed page, put it in a folder of the plugin and name it in
     `ui`; for one a run writes, name it in `result`.
   - Otherwise describe a `panel`.
3. A page has only `mcs.js` now, not `postMessage`. Its telemetry, drawings, commands and saved data go
   through the service, which can keep files of its own.
