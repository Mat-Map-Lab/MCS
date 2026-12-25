// Breadcrumbs, an example MCS plugin in Node: it draws the vehicle's track on the MCS maps, puts a
// "Base" marker the user can drag, reports the distance from the vehicle to it, and sends RTL when
// its panel's button is clicked. Started two ways (see mcs-plugin.json):
//   node main.mjs legs <mission> <run folder>   a run: writes the mission's legs as its result, then exits
//   node main.mjs service                       the service: talks to MCS until told to stop
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { connect } from "./mcs-plugin.mjs";

const [mode, mission, runDir] = process.argv.slice(2);

if (mode === "legs") {
  legs();
} else {
  service();
}

/** A run's result: a view without controls, written to the file named in the manifest. */
function legs() {
  // A .waypoints file: a heading, then a line per item: number, current, frame, command, 4 params, lat, lon, alt, …
  const lines = readFileSync(mission, "utf8").trim().split(/\r?\n/).slice(1).map((l) => l.split("\t"));
  const points = lines.map((i) => ({ n: i[0], command: +i[3], lat: +i[8], lon: +i[9] })).filter((p) => p.command < 96 && (p.lat || p.lon));
  const rows = points.slice(1).map((p, i) => [`${points[i].n} to ${p.n}`, meters(points[i], p)]);
  const items = [
    { type: "value", label: "Total", value: rows.reduce((sum, r) => sum + r[1], 0), quantity: "dist" },
    { type: "table", columns: [{ title: "Leg" }, { title: "Length", quantity: "dist" }], rows },
  ];
  writeFileSync(join(runDir, "legs.json"), JSON.stringify({ items }));
  console.log(`${rows.length} legs`); // a run's output lines show as its progress
}

function service() {
  const mcs = connect();
  let maxPoints = 300;
  let track = []; // [lon, lat], GeoJSON order
  let base = null; // { lat, lon }
  let tracked = null; // the vehicle followed (sysid)
  let revision = 0;
  const shown = { mode: "", distanceM: null, result: "" };

  // What the panel shows: sent whole, whenever something in it changed.
  const show = () => {
    const items = [
      { type: "text", style: "muted", text: tracked === null ? "Waiting for a vehicle" : `Vehicle ${tracked}, ${shown.mode}` },
      { type: "value", label: "From base", value: shown.distanceM, quantity: "dist" },
      { type: "button", id: "rtl", label: "Return to launch", enabled: tracked !== null },
      { type: "text", style: "muted", text: shown.result },
    ];
    mcs.send({ type: "view", view: { revision: ++revision, items } });
  };

  mcs.on("hello", (m) => {
    maxPoints = m.params.trackLength ?? maxPoints;
    if (!m.granted.includes("telemetry")) return mcs.status("Needs the telemetry permission (SETTINGS > Plugins)");
    mcs.send({ type: "subscribe", topics: ["telemetry"], hz: 2 });
    mcs.status("Waiting for a vehicle");
    show();
  });

  mcs.on("telemetry", ({ vehicles }) => {
    const v = vehicles.find((v) => v.connected && v.hasPosition);
    if (!v) return mcs.status("Waiting for a vehicle");
    if (v.sysid !== tracked) [tracked, track] = [v.sysid, []];
    track.push([v.lon, v.lat]);
    if (track.length > maxPoints) track.shift();
    if (track.length >= 2) {
      const line = { type: "Feature", properties: { stroke: "#ff9800", "stroke-width": 3 }, geometry: { type: "LineString", coordinates: track } };
      mcs.send({ type: "overlay", id: "track", geojson: line });
    }
    if (!base) {
      base = { lat: v.lat, lon: v.lon };
      mcs.send({ type: "marker", id: "base", ...base, label: "Base", draggable: true });
    }
    const distanceM = meters(v, base);
    mcs.status(`${v.modeName}, ${Math.round(distanceM)} m from base`);
    Object.assign(shown, { mode: v.modeName, distanceM });
    show();
  });

  // The user dragged the marker: it is where they left it.
  mcs.on("markerMoved", ({ id, lat, lon }) => {
    if (id === "base") base = { lat, lon };
  });

  // A click in the panel.
  mcs.on("uiAction", ({ id }) => {
    if (id === "rtl") mcs.send({ type: "command", id: "rtl", sysid: tracked ?? undefined, kind: "rtl" });
  });

  // What became of the command: accepted, refused, or not sent (the user said no).
  mcs.on("commandResult", (r) => {
    mcs.log(`${r.what}: ${r.detail}`, r.ok ? "info" : "warn");
    shown.result = `${r.what}: ${r.detail}`;
    show();
  });

  mcs.on("refused", ({ what, why }) => mcs.log(`refused ${what}: ${why}`, "warn"));
}

/** Great-circle distance, m. */
function meters(a, b) {
  const rad = Math.PI / 180;
  const dLat = (b.lat - a.lat) * rad;
  const dLon = (b.lon - a.lon) * rad;
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(dLon / 2) ** 2;
  return 2 * 6371008.8 * Math.asin(Math.sqrt(h));
}
