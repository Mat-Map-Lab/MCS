// Map panning benchmark: how quickly the Flight Map's tiles load while it is dragged, with no
// overlay and with overlays (the method of PR #31's "Tile loading while panning"), plus the
// frame rate during the drag. Needs MCS running with the debug port (.agents/skills/drive-mcs,
// throwaway profile: this clears its settings). See README.md next to this file.
//
//   node scripts/map-bench/pan.mjs <scenario> [--overlays none,terrain] [--passes 1]
//        [--no-warmup] [--out results.json]
//
// Scenarios fix the view, so runs on different days or branches compare:
//   radar    PR #31's: shown zoom level 7.5 over the central US, overlays none,iem (add noaa
//            only on purpose: NOAA blocks addresses that ask for too much)
//   terrain  shown level 10 over Ohio-Indiana (N40, W077-W086: SRTM squares on the dev PC),
//            overlays none,terrain
// Any scenario also takes `plugin`: no tiles, a plugin's drawing (see pluginDrawing); and `mission`
// and `expected`: a long mission, without and with its Expected path (see longMission).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const { connect, sleep } = await import(pathToFileURL(path.join(here, "../lib/cdp.mjs")).href);

const SCENARIOS = {
  radar: { center: [-98.0, 38.5], level: 7.5, overlays: ["none", "iem"] },
  terrain: { center: [-85.2, 40.5], level: 10, overlays: ["none", "terrain"] },
};
/** Tile layers that belong to an overlay (the rest of mcstile:// is the base map). */
const OVERLAY_LAYER = {
  terrain: /^TerrainHeatmap$/,
  iem: /^IemRadar@/,
  noaa: /^NoaaRadar@/,
  sectional: /^FaaVfrSectional$/,
  plugin: /^$/,
  mission: /^$/,
  expected: /^$/,
};
/** `plugin`: no tiles; what a plugin draws (src/panels/map/pluginOverlay.ts), as heavy as Antenna
 *  LOS's: a 4000-point track in 20 colored pieces over the whole drag, a filled polygon, points
 *  and two pins (one draggable), put straight into the UI's store as a plugin service would. */
const PLUGIN_POINTS = 4000;
const PLUGIN_PIECES = 20;
function pluginDrawing([lon0, lat0]) {
  const colors = ["#1a9e4b", "#e08a00", "#d42a2a"];
  const span = 25; // degrees of longitude: from a little west of the view to past the last drag
  const pts = Array.from({ length: PLUGIN_POINTS }, (_, i) => [
    +(lon0 - 5 + (span * i) / (PLUGIN_POINTS - 1)).toFixed(6),
    +(lat0 + 2 * Math.sin(i / 40)).toFixed(6),
  ]);
  const per = PLUGIN_POINTS / PLUGIN_PIECES;
  const track = Array.from({ length: PLUGIN_PIECES }, (_, k) => ({
    type: "Feature",
    properties: { stroke: colors[k % 3], "stroke-width": 3 },
    geometry: { type: "LineString", coordinates: pts.slice(k * per, (k + 1) * per + 1) },
  }));
  const box = (lon, lat, d) => [
    [lon - d, lat - d],
    [lon + d, lat - d],
    [lon + d, lat + d],
    [lon - d, lat + d],
    [lon - d, lat - d],
  ];
  const area = {
    type: "Feature",
    properties: { fill: "#3399ff", "fill-opacity": 0.25, stroke: "#3399ff" },
    geometry: { type: "Polygon", coordinates: [box(lon0, lat0, 1.5)] },
  };
  const dots = Array.from({ length: 50 }, (_, i) => ({ type: "Feature", properties: {}, geometry: { type: "Point", coordinates: pts[i * 80] } }));
  return {
    overlay: { type: "FeatureCollection", features: [...track, area, ...dots] },
    markers: [
      { id: "gcs", lat: lat0, lon: lon0, label: "GCS antenna", draggable: true },
      { id: "end", lat: lat0, lon: lon0 + 10, label: "End", draggable: false },
    ],
  };
}
/** `mission`, `expected`: 80 legs zigzagging along the whole `terrain` drag, put straight into the
 *  UI's stores as read from a plane with ArduPlane's default parameters; `expected` with the
 *  Expected path on (src/panels/map/ExpectedPathLayer.tsx). */
function longMission([lon0, lat0]) {
  const wp = (x, y, z, frame = 3) => ({ command: 16, frame, param1: 0, param2: 0, param3: 0, param4: 0, x, y, z, autocontinue: true });
  const items = Array.from({ length: 80 }, (_, i) => wp(lat0 + (i % 2 ? 0.03 : -0.03), lon0 + 0.1 * i, 100));
  const params = {
    AIRSPEED_CRUISE: 20,
    TECS_CLMB_MAX: 5,
    TECS_SINK_MAX: 5,
    ROLL_LIMIT_DEG: 45,
    NAVL1_PERIOD: 17,
    NAVL1_DAMPING: 0.75,
    WP_RADIUS: 90,
    WP_LOITER_RAD: 60,
  };
  return { mission: { home: wp(lat0, lon0 - 0.1, 200, 0), items }, params };
}
const VIEWPORT = { width: 1600, height: 900 };
const MAP_TYPE = "open-sat";
const DRAGS = 3;
const STROKES = 3;
const STROKE_PX = 650;
/** One stroke takes about 0.8 s (three ≈ 2.4 s, as in PR #31): 50 moves 16 ms apart. */
const STROKE_STEPS = 50;
const STEP_MS = 16;
/** The network is idle after this long without a request in flight (or a new one). */
const IDLE_MS = 1500;
const IDLE_MAX_MS = 30000;

// ---------------------------------------------------------------- arguments
const args = process.argv.slice(2);
const scenarioName = args[0];
const scenario = SCENARIOS[scenarioName];
if (!scenario) {
  console.error(`usage: node scripts/map-bench/pan.mjs <${Object.keys(SCENARIOS).join("|")}> [--overlays a,b] [--passes n] [--no-warmup] [--out file]`);
  process.exit(2);
}
const opt = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const overlays = (opt("--overlays") ?? scenario.overlays.join(",")).split(",");
const passes = Number(opt("--passes") ?? 1);
const warmup = !args.includes("--no-warmup");
const outFile = opt("--out");
for (const o of overlays) {
  if (o !== "none" && !OVERLAY_LAYER[o]) throw new Error(`unknown overlay ${o}`);
}
if (overlays.includes("noaa")) console.warn("warning: NOAA blocks addresses that ask for too much; keep NOAA runs few and far apart");

// ---------------------------------------------------------------- the app
let m = await connect();

/** Fresh page with the scenario's view, map type and `overlay`: settings written straight to
 *  the throwaway profile, then a reload (MapLibre's memory and the WebView cache start empty). */
async function openView(overlay) {
  const view = { center: scenario.center, zoom: scenario.level - 1 }; // MapLibre zoom = shown level - 1
  const settings = {
    "mcs.omniMap.view": view,
    "mcs.omniMap.type": MAP_TYPE,
    "mcs.map.online": true,
    "mcs.map3d.expectedPath": overlay === "expected",
    "mcs.map.overlay": { id: ["plugin", "mission", "expected"].includes(overlay) ? "none" : overlay, opacity: {} },
  };
  await m.ev(
    `localStorage.clear(); ${Object.entries(settings)
      .map(([k, v]) => `localStorage.setItem(${JSON.stringify(k)}, ${JSON.stringify(JSON.stringify(v))});`)
      .join(" ")} location.reload(); true`,
  );
  m.close();
  await sleep(4000);
  m = await connect();
  await m.cmd("Emulation.setDeviceMetricsOverride", { ...VIEWPORT, deviceScaleFactor: 1, mobile: false });
  await m.cmd("Network.enable");
  await m.cmd("Network.setCacheDisabled", { cacheDisabled: true });
  // Wait for the Flight Map and its first tiles.
  for (let i = 0; i < 40; i++) {
    if (await m.ev(`!!document.querySelector(".maplibregl-canvas")`)) break;
    await sleep(250);
  }
  if (overlay === "plugin") {
    const d = pluginDrawing(scenario.center);
    const n = await m.ev(`(async () => {
      const s = await import("/src/plugins/pluginServices.ts");
      s.applyMapChange("service", { change: "overlay", plugin: "bench", id: "track", geojson: ${JSON.stringify(d.overlay)} });
      for (const k of ${JSON.stringify(d.markers)}) s.applyMapChange("service", { change: "marker", plugin: "bench", ...k });
      await new Promise((r) => setTimeout(r, 500));
      return document.querySelectorAll(".map-plugin-pin").length;
    })()`);
    if (!n) throw new Error("the plugin drawing did not reach the map");
  }
  if (overlay === "mission" || overlay === "expected") {
    const d = longMission(scenario.center);
    const n = await m.ev(`(async () => {
      const tel = await import("/src/core/telemetry.ts");
      const { paramStore } = await import("/src/vehicle/paramStore.ts");
      const { vehicleMissionStore } = await import("/src/mission/vehicleMission.ts");
      const params = Object.entries(${JSON.stringify(d.params)}).map(([name, value], index) => ({ name, value, ptype: 9, index }));
      paramStore.set({ ...paramStore.get(), sysid: 1, compid: 1, component: null, link: tel.linkStore.get().link, params, byName: new Map(params.map((p) => [p.name, p])) });
      // A vehicle with no position: it never moves the map.
      const { DEMO_VEHICLE } = await import("/src/panels/hud/hudDemo.ts");
      tel.snapshotStore.set({ ...tel.snapshotStore.get(), vehicles: [{ ...DEMO_VEHICLE, sysid: 1, connected: false, armed: false, hasPosition: false, home: null }] });
      // MCS's own telemetry (no vehicle) would take it off again.
      tel.snapshotStore.set = tel.linkStore.set = () => {};
      tel.selectedSysidStore.set(1);
      vehicleMissionStore.set({ sysid: 1, mission: ${JSON.stringify(d.mission)} });
      await new Promise((r) => setTimeout(r, 1500));
      return document.querySelectorAll(".wp-marker").length;
    })()`);
    if (n < d.mission.items.length) throw new Error("the mission did not reach the map");
  }
  await waitIdle(await collect());
}

/** Network events from now on (requests by id, with their layer). */
async function collect() {
  const log = { reqs: new Map(), lastEvent: Date.now() };
  m.onEvent((e) => {
    const p = e.params;
    if (e.method === "Network.requestWillBeSent") {
      const u = new URL(p.request.url);
      const tile = u.hostname.startsWith("mcstile") ? u.pathname.split("/").filter(Boolean) : null;
      const ipc = u.hostname.startsWith("ipc") ? u.pathname.replace(/^\//, "") : null;
      // Only what the map asks for: with a vehicle, MCS also asks for other things all the time.
      if (!tile && ipc !== "terrain_range") return;
      log.reqs.set(p.requestId, { sent: p.timestamp, layer: tile ? decodeURIComponent(tile[0]) : null, ipc, done: null, status: null });
    } else {
      const r = log.reqs.get(p.requestId);
      if (!r) return;
      if (e.method === "Network.responseReceived") r.status = p.response.status;
      else if (e.method === "Network.loadingFinished" || e.method === "Network.loadingFailed") r.done = p.timestamp;
      else return;
    }
    log.lastEvent = Date.now();
  });
  return log;
}

async function waitIdle(log) {
  const end = Date.now() + IDLE_MAX_MS;
  while (Date.now() < end) {
    const inFlight = [...log.reqs.values()].some((r) => r.done === null && (r.layer || r.ipc));
    if (!inFlight && Date.now() - log.lastEvent > IDLE_MS) return true;
    await sleep(100);
  }
  return false;
}

async function mapRect() {
  return await m.ev(
    `(() => { const r = document.querySelector(".maplibregl-canvas").getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height }; })()`,
  );
}

/** Three strokes right to left (the view moves east, over ground not seen yet), measuring
 *  animation frames meanwhile. */
async function drag(rect) {
  await m.ev(`(() => { const f = (window.__benchFrames = { n: 0, worst: 0, last: performance.now(), on: true });
    const tick = (t) => { if (!f.on) return; f.worst = Math.max(f.worst, t - f.last); f.last = t; f.n++; requestAnimationFrame(tick); };
    requestAnimationFrame(tick); return true; })()`);
  const t0 = Date.now();
  const y = Math.round(rect.y + rect.h / 2);
  const x0 = Math.round(rect.x + rect.w / 2 + STROKE_PX / 2);
  const mouse = (type, x, extra = {}) => m.cmd("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, ...extra });
  for (let s = 0; s < STROKES; s++) {
    await mouse("mouseMoved", x0, { buttons: 0, button: "none" });
    await mouse("mousePressed", x0, { clickCount: 1 });
    // Paced by the clock (not a sleep per step): CDP round trips would stretch the stroke.
    const start = Date.now();
    for (let i = 1; i <= STROKE_STEPS; i++) {
      await mouse("mouseMoved", Math.round(x0 - (STROKE_PX * i) / STROKE_STEPS));
      await sleep(Math.max(0, start + i * STEP_MS - Date.now()));
    }
    await mouse("mouseReleased", x0 - STROKE_PX, { clickCount: 1 });
  }
  const seconds = (Date.now() - t0) / 1000;
  const frames = await m.ev(`(() => { const f = window.__benchFrames; f.on = false; return { n: f.n, worst: f.worst }; })()`);
  return { seconds, fps: frames.n / seconds, worstFrameMs: frames.worst };
}

const median = (a) => {
  if (!a.length) return null;
  const s = [...a].sort((x, y) => x - y);
  return s.length % 2 ? s[(s.length - 1) / 2] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2;
};
const r1 = (v) => (v === null || v === undefined ? null : Math.round(v * 10) / 10);

/** One drag's numbers, times in s from its first request (as PR #31). */
function summarize(log, overlay, frames) {
  const reqs = [...log.reqs.values()];
  if (!reqs.length) return { dragS: r1(frames.seconds), fps: r1(frames.fps), worstFrameMs: Math.round(frames.worstFrameMs), base: 0 };
  const t0 = Math.min(...reqs.map((r) => r.sent));
  const isOverlay = (r) => overlay !== "none" && r.layer && OVERLAY_LAYER[overlay].test(r.layer);
  const base = reqs.filter((r) => r.layer && !isOverlay(r));
  const over = reqs.filter(isOverlay);
  const ipc = reqs.filter((r) => r.ipc === "terrain_range");
  const lastDone = (a) => (a.length && a.every((r) => r.done) ? Math.max(...a.map((r) => r.done)) - t0 : null);
  return {
    dragS: r1(frames.seconds),
    fps: r1(frames.fps),
    worstFrameMs: Math.round(frames.worstFrameMs),
    base: base.length,
    baseSentMedianS: r1(median(base.map((r) => r.sent - t0))),
    baseAllLoadedS: r1(lastDone(base)),
    overlayReqs: over.length,
    overlayEmpty: over.filter((r) => r.status === 404).length,
    overlayAllLoadedS: r1(lastDone(over)),
    overlayTileMedianMs: over.length ? Math.round(median(over.filter((r) => r.done).map((r) => (r.done - r.sent) * 1000))) : null,
    rangeCalls: ipc.length,
    rangeMedianMs: ipc.length ? Math.round(median(ipc.filter((r) => r.done).map((r) => (r.done - r.sent) * 1000))) : null,
  };
}

let mapSize = null;
async function runOverlay(overlay) {
  await openView(overlay);
  const rect = await mapRect();
  mapSize = { width: Math.round(rect.w), height: Math.round(rect.h) };
  const drags = [];
  // How far the map really moved (the Flight Map saves its view after each move): a stroke the
  // map missed shows here, and that drag's numbers don't compare. The Flight Map is a copy of the
  // Map panel, its view under its own key (src/panels/instances.ts), and an earlier run's may
  // still be there: the one that moved counts.
  const viewLons = async () =>
    JSON.parse(
      await m.ev(
        `JSON.stringify(Object.fromEntries(Object.keys(localStorage).filter((k) => k.startsWith("mcs.omniMap.view")).map((k) => [k, JSON.parse(localStorage.getItem(k)).center[0]])))`,
      ),
    );
  const worldPx = 512 * 2 ** (scenario.level - 1);
  for (let d = 0; d < DRAGS; d++) {
    m.offEvents();
    const log = await collect();
    const before = await viewLons();
    const frames = await drag(rect);
    const idle = await waitIdle(log);
    const moved = Object.entries(await viewLons()).map(([k, lon]) => lon - (before[k] ?? scenario.center[0]));
    const movedPx = Math.round((Math.max(...moved) / 360) * worldPx);
    drags.push({ ...summarize(log, overlay, frames), movedPx, ...(idle ? {} : { stillLoading: true }) });
  }
  m.offEvents();
  if ((overlay === "mission" || overlay === "expected") && !(await m.ev(`document.querySelectorAll(".wp-marker").length`)))
    throw new Error("the mission went off the map");
  return drags;
}

// ---------------------------------------------------------------- run
const results = { scenario: scenarioName, ...scenario, viewport: VIEWPORT, mapType: MAP_TYPE, date: new Date().toISOString(), runs: [] };
if (warmup) {
  console.log("warm-up pass (base tiles into the data folder; not reported)…");
  await runOverlay("none");
}
for (let p = 1; p <= passes; p++) {
  for (const overlay of overlays) {
    console.log(`pass ${p}: ${overlay}…`);
    results.runs.push({ pass: p, overlay, drags: await runOverlay(overlay) });
  }
}
results.map = mapSize;
// Back to a plain map for whoever uses the test instance next.
await openView("none");
m.close();

// ---------------------------------------------------------------- report
const col = (drags, k, unit = "") => drags.map((d) => (d[k] === null || d[k] === undefined ? "-" : `${d[k]}${unit}`)).join(" / ");
console.log(
  `\n${scenarioName}: shown level ${scenario.level} at ${scenario.center.join(", ")}, map ${results.map.width} × ${results.map.height}, ${MAP_TYPE}, ${DRAGS} drags of ${STROKES} × ${STROKE_PX} px\n`,
);
console.log(
  "| Overlay | Pass | Drag | Moved | Base tiles | Median base tile sent | All base tiles loaded | Overlay requests (empty) | All overlay loaded | Overlay tile median | Range calls (median) | FPS while dragging | Worst frame |",
);
console.log("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
for (const r of results.runs) {
  const d = r.drags;
  const over = d.map((x) => `${x.overlayReqs}${x.overlayEmpty ? ` (${x.overlayEmpty})` : ""}`).join(" / ");
  const range = d.map((x) => (x.rangeCalls ? `${x.rangeCalls} (${x.rangeMedianMs} ms)` : "0")).join(" / ");
  console.log(
    `| ${r.overlay} | ${r.pass} | ${col(d, "dragS", " s")} | ${col(d, "movedPx", " px")} | ${col(d, "base")} | ${col(d, "baseSentMedianS", " s")} | ${col(d, "baseAllLoadedS", " s")} | ${over} | ${col(d, "overlayAllLoadedS", " s")} | ${col(d, "overlayTileMedianMs", " ms")} | ${range} | ${col(d, "fps")} | ${col(d, "worstFrameMs", " ms")} |`,
  );
  if (d.some((x) => x.stillLoading)) console.log(`  (${r.overlay}: some drags were still loading after ${IDLE_MAX_MS / 1000} s)`);
  const expect = STROKES * STROKE_PX;
  if (d.some((x) => Math.abs(x.movedPx - expect) > expect * 0.1)) console.log(`  (${r.overlay}: a drag did not move the map ${expect} px: run it again)`);
}
if (outFile) {
  fs.mkdirSync(path.dirname(path.resolve(outFile)), { recursive: true });
  fs.writeFileSync(outFile, JSON.stringify(results, null, 2));
  console.log(`\nwrote ${outFile}`);
}
