# Map panning benchmark

How quickly the Flight Map loads its tiles while it is dragged, and whether it keeps its frame
rate, with no overlay and with each overlay. It is the measurement first made by hand for PR #31
(weather radar loops), made repeatable. Run it for any change to map layers, overlays or how
tiles are served, and put the table in the PR (before and after the change when it could slow
the map).

`pan.mjs` drives a running MCS over the WebView2 debug port (`.agents/skills/drive-mcs`):

- **Page:** a 1600 × 900 page (the Flight Map is 1080 × 803 on the default DATA layout).
- **Map:** the Open satellite map (Sentinel-2, USGS), WebView cache off.
- **Drags:** each drag is three 650 px strokes right to left, each about 0.8 s (2.4 s a drag), so
  the view moves east over ground not seen yet. Each overlay gets 3 drags from the same start.
- **Network:** every request is timed with CDP `Network.requestWillBeSent` (when it left
  MapLibre's queue, 16 at a time, 8 while moving) and `loadingFinished`.
- **Frames:** the frame rate is counted with `requestAnimationFrame` while dragging.

## Scenarios

| Scenario  | View (shown zoom level)                       | Overlays by default |
| --------- | --------------------------------------------- | ------------------- |
| `radar`   | 7.5 over the central US (-98, 38.5): PR #31's | none, iem           |
| `terrain` | 10 over Ohio-Indiana (-85.2, 40.5)            | none, terrain       |

`terrain` crosses SRTM squares N40 W077-W086. Have them in the terrain folder first, or Terrain
downloads them during the run and its numbers include the downloads.

`--overlays none,plugin` (either scenario) measures what plugins draw (`pluginOverlay.ts`): no
tiles, but a drawing as heavy as Antenna LOS's (a 4000-point track in 20 colored pieces along
the whole drag, a filled polygon, 50 points, two pins) put into the UI's store as a plugin
service would. Its cost shows in FPS / worst frame and in the base tile times.

`--overlays none,mission,expected` (with `terrain`) measures the Expected path
(`ExpectedPathLayer.tsx`): 80 legs zigzagging along the whole drag, as read from a plane, without
and with the path. They are put into the UI's stores, with MCS's own telemetry held off.

NOAA (`--overlays none,iem,noaa`) only on purpose and rarely: NOAA blocked the dev PC for 10-20
minutes after a few thousand requests while PR #31 was measured, which also stops NOAA Radar in
every MCS on that network. For heavy runs use IEM, or a local fake tile server as a user
overlay server.

## Run

From Git Bash at the repo root, with the app started on a throwaway profile (the script clears
its settings). When the user asks for background testing, launch with `--background`
(opt-in, see `.agents/skills/drive-mcs/SKILL.md`): the window stays behind their programs and
the numbers are the same as in front (the script emulates a 1600 × 900 viewport, and the
launch keeps Chromium from slowing a covered window down):

```sh
S="<scratchpad>\\mcs"
node .agents/skills/drive-mcs/launch.mjs "$S"     # or: launch.mjs --background "$S"
node scripts/map-bench/pan.mjs radar   --out "$S/bench/radar.json"
node scripts/map-bench/pan.mjs terrain --no-warmup --out "$S/bench/terrain.json"
node .agents/skills/drive-mcs/launch.mjs --stop "$S"
```

- **Warm-up:** each run starts with one pass without an overlay, not reported, so base tiles are
  in the data folder and every overlay meets the same cache. `--no-warmup` skips it when the
  previous run warmed the same view.
- **More passes:** `--passes 2` repeats the measured runs (a second pass shows warm overlay
  caches).
- **Order:** overlays run in the order given.
- **Cold numbers:** the Rust side keeps overlay data between runs (radar frames, terrain grids):
  restart MCS for cold numbers.
- **Clean-up:** the script leaves the map without an overlay.

Read the table:

- **Drag:** how long the three strokes took (2.4 s expected; much longer means the PC was busy).
- **Moved:** how far the map moved (1950 px expected). Less means some strokes were lost (a
  stroke started before the map took input): that drag requested fewer tiles, so its row does
  not compare with the others. The script warns about it.
- **Base tiles / median sent / all loaded:** the satellite tiles; times in s from the drag's
  first request. An overlay must not move these: if base tiles are sent later than without it,
  its requests are crowding MapLibre's queue (PR #31's bug).
- **Overlay requests (empty):** the overlay's tile requests (404s: nothing there, e.g. no terrain
  data). **All overlay loaded / overlay tile median:** when the last one finished, and how long
  one takes.
- **Range calls:** the Terrain overlay's color-scale requests (`terrain_range`), with their
  median time.
- **FPS / worst frame:** frames drawn while dragging. The monitor's refresh rate (and a worst
  frame of one refresh) means no frame was dropped.

## Results

### 2026-12-24, Expected path on the 2D maps

- **Build:** dev build (debug Rust).
- **PC:** RTX 4080, 240 Hz monitor.
- **Runs:** `terrain --no-warmup --passes 2`, with `--overlays none,mission,expected`, then
  `expected,mission`.

| Overlay  | Run              | Drag              | Base tiles   | Median base tile sent | All base tiles loaded | FPS             | Worst frame      |
| -------- | ---------------- | ----------------- | ------------ | --------------------- | --------------------- | --------------- | ---------------- |
| none     | 1                | 2.4 / 2.4 / 2.4 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.2 / 1.9 s     | 240 / 240 / 240 | 4 / 4 / 5 ms     |
| none     | 2                | 2.5 / 2.4 / 2.4 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.2 / 1.9 s     | 240 / 225 / 240 | 5 / 25 / 8 ms    |
| mission  | 1                | 2.5 / 2.5 / 2.5 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.3 / 2.0 s     | 233 / 181 / 197 | 21 / 17 / 21 ms  |
| mission  | 2                | 2.5 / 2.5 / 2.5 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.3 / 2.0 s     | 238 / 162 / 172 | 8 / 21 / 13 ms   |
| mission  | 3                | 2.5 / 2.6 / 2.5 s | 48 / 64 / 56 | 0.8 / 1.2 / 1.0 s     | 1.6 / 2.4 / 2.0 s     | 235 / 146 / 125 | 13 / 33 / 21 ms  |
| mission  | 4                | 2.5 / 2.5 / 2.5 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.3 / 1.9 s     | 239 / 199 / 200 | 8 / 17 / 17 ms   |
| expected | 1                | 2.5 / 2.5 / 2.5 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.3 / 1.9 s     | 239 / 178 / 187 | 8 / 17 / 13 ms   |
| expected | 2 (PC busy)      | 2.8 / 2.7 / 4.2 s | 48 / 64 / 56 | 1.0 / 1.3 / 2.3 s     | 1.9 / 2.5 / 3.7 s     | 195 / 149 / 118 | 46 / 46 / 104 ms |
| expected | 3                | 2.5 / 2.5 / 2.6 s | 48 / 64 / 56 | 0.8 / 1.1 / 1.0 s     | 1.6 / 2.3 / 2.0 s     | 207 / 95 / 96   | 21 / 21 / 29 ms  |
| expected | 4 (strokes lost) | 2.5 / 2.5 / 2.5 s | 48 / 48 / 48 | 0.8 / 0.8 / 1.3 s     | 1.6 / 1.7 / 2.1 s     | 231 / 127 / 137 | 8 / 37 / 17 ms   |

**What these show:**

- **Base tiles load at the same times** with the path as without (it makes no requests).
- **Some frame rate:** without the busy run, 166 FPS on average with the path, 194 with only the
  mission. The same overlay varies more than that from run to run, so the size of the difference
  is uncertain.
- **The mission itself costs more than its path:** 240 FPS without either. This one is far longer
  than most (80 legs, 800 km).
- **The script was fixed for this:** since the maps became one Map panel it set the view and map
  type under old names, and read 0 px moved. Runs from between those changes don't compare.

### 2026-12-05, plugin drawings (PR #49)

- **Build:** dev build (debug Rust).
- **PC:** RTX 4070 Ti SUPER, 144 Hz monitor.
- **Code:** commit 8969c91 (plugins phase 2).
- **Runs:** `--overlays none,plugin --passes 2`.

`radar`:

| Overlay | Pass | Drag              | Moved                 | Base tiles     | Median base tile sent | All base tiles loaded | FPS             | Worst frame   |
| ------- | ---- | ----------------- | --------------------- | -------------- | --------------------- | --------------------- | --------------- | ------------- |
| none    | 1    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1352 px | 60 / 100 / 80  | 1.9 / 1.2 / 1.6 s     | 2.4 / 2.2 / 2.3 s     | 144             | 8 / 7 / 8 ms  |
| plugin  | 1    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 60 / 100 / 110 | 1.9 / 1.2 / 1.2 s     | 2.4 / 2.3 / 2.3 s     | 142 / 144 / 144 | 35 / 8 / 8 ms |
| none    | 2    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 60 / 100 / 110 | 1.9 / 1.2 / 1.1 s     | 2.4 / 2.2 / 2.3 s     | 144             | 8 / 7 / 8 ms  |
| plugin  | 2    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 60 / 100 / 110 | 1.9 / 1.2 / 1.2 s     | 2.4 / 2.2 / 2.3 s     | 144             | 8 / 8 / 8 ms  |

`terrain` view (no Terrain overlay):

| Overlay | Pass | Drag              | Moved                 | Base tiles   | Median base tile sent | All base tiles loaded | FPS             | Worst frame   |
| ------- | ---- | ----------------- | --------------------- | ------------ | --------------------- | --------------------- | --------------- | ------------- |
| none    | 1    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 32 / 56 / 64 | 1.8 / 1.2 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 144             | 8 / 7 / 8 ms  |
| plugin  | 1    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 32 / 56 / 64 | 1.8 / 1.1 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 143 / 144 / 144 | 21 / 8 / 8 ms |
| none    | 2    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 32 / 56 / 64 | 1.8 / 1.2 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 144             | 8 / 8 / 7 ms  |
| plugin  | 2    | 2.4 / 2.4 / 2.4 s | 1950 / 1950 / 1950 px | 32 / 56 / 64 | 1.8 / 1.2 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 144             | 8 / 8 / 8 ms  |

**What these show:**

- **Plugin drawings cost the base map nothing:** base tiles are sent and loaded at the same times
  with the drawing as without (they make no requests).
- **No dropped frames once drawn:** 144 FPS with one-refresh frames, except a single slow frame
  (21-35 ms) on the first drag of the first pass only, gone in pass 2 after a fresh reload with
  the same drawing: most likely one-time setup (shader compiles for the new layers), not a
  per-drag cost.
- `radar` pass 1 `none`, drag 3 moved 1352 px (a lost stroke): that drag's 80 tiles don't
  compare; pass 2 is complete.

### 2026-12-05, terrain heatmap overlay

- **Build:** dev build (debug Rust).
- **PC:** RTX 4070 Ti SUPER, 144 Hz monitor.
- **Code:** commit 006b871 + the terrain overlay.

`radar` (PR #31's view):

| Overlay | Drag              | Base tiles     | Median base tile sent | All base tiles loaded | Overlay requests | All overlay loaded | Overlay tile median | FPS | Worst frame |
| ------- | ----------------- | -------------- | --------------------- | --------------------- | ---------------- | ------------------ | ------------------- | --- | ----------- |
| none    | 2.4 / 2.4 / 2.4 s | 60 / 100 / 110 | 1.9 / 1.2 / 1.1 s     | 2.4 / 2.3 / 2.3 s     | 0                | -                  | -                   | 144 | 8 ms        |
| IEM     | 2.4 / 2.4 / 2.4 s | 60 / 100 / 110 | 1.9 / 1.2 / 1.2 s     | 2.4 / 2.3 / 2.3 s     | 31 / 50 / 55     | 2.7 / 2.5 / 2.5 s  | 200 / 155 / 86 ms   | 144 | 8 ms        |

`terrain`:

| Overlay                  | Drag              | Base tiles   | Median base tile sent | All base tiles loaded | Overlay requests | All overlay loaded | Overlay tile median | Range calls      | FPS | Worst frame |
| ------------------------ | ----------------- | ------------ | --------------------- | --------------------- | ---------------- | ------------------ | ------------------- | ---------------- | --- | ----------- |
| none                     | 2.4 / 2.4 / 2.4 s | 32 / 56 / 64 | 1.8 / 1.1 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 0                | -                  | -                   | 0                | 144 | 8 ms        |
| Terrain (cold)           | 2.4 / 2.4 / 2.4 s | 32 / 56 / 64 | 1.8 / 1.2 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 16 / 28 / 32     | 2.4 / 2.2 / 2.3 s  | 96 / 100 / 98 ms    | 6 per drag, 2 ms | 144 | 8 ms        |
| Terrain (warm, 2nd pass) | 2.4 / 2.4 / 2.4 s | 32 / 56 / 64 | 1.8 / 1.1 / 1.1 s     | 2.3 / 2.1 / 2.2 s     | 16 / 28 / 32     | 2.4 / 2.2 / 2.3 s  | 97 / 96 / 95 ms     | 6 per drag, 2 ms | 144 | 8 ms        |

**What these show:**

- **Terrain costs the base map nothing:** the base tiles load at the same times with it as
  without.
- **No dropped frames:** the frame rate stays at the monitor's 144 Hz. Its color scale changes
  only after the map stops (1-2 ms each), so dragging never redraws terrain (Mission Planner's
  heatmap visibly lowers its frame rate while dragging).
- **Tile time:** a terrain tile takes ~95 ms to draw in a debug build (a cubic spline per
  pixel, against the stripes; ~45 ms with bilinear), cold or warm. Every terrain tile is in by
  0.1 s after the drag ends.
- **IEM matches PR #31:** its 25-55 requests a drag and unchanged base tiles.
- **Background run** (`--background`, window behind other programs, the user working): the
  same frame rate and tile times. Every drag moved 1950 px there, so its first-drag base tiles
  (64) are the dependable count; the 32 above came from a first drag that lost strokes (before
  the script checked "Moved").

### PR #31 (2026-12-04), measured by hand before this script

- **Method:** as above (zoom 7.5, US, 3 drags).
- **Base tiles:** counts differed (60 / 132 / 132) because the view moved further per drag.
- **Before PR #31's fix,** NOAA held base tiles back to a median of 3.7 s and loaded up to 660
  radar tiles a drag.
- **After the fix:** IEM 25 / 55 / 55 and NOAA 8 / 24 / 21 requests a drag, with base tiles as
  without an overlay.
