// Breadcrumbs, an example MCS plugin in Node: it draws the vehicle's track on the MCS maps, puts a
// "Base" marker the user can drag, reports the distance from the vehicle to it, and sends RTL when
// its page asks. Started two ways (see mcs-plugin.json):
//   node main.mjs page <run folder>   a run: puts the page in the run folder, then exits
//   node main.mjs service             the service: talks to MCS until told to stop
import { copyFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { connect } from "./mcs-plugin.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const [mode, runDir] = process.argv.slice(2);

if (mode === "page") {
  copyFileSync(join(here, "page.html"), join(runDir, "page.html"));
  console.log("Page ready"); // a run's output lines show as its progress
} else {
  service();
}

function service() {
  const mcs = connect();
  let maxPoints = 300;
  let track = []; // [lon, lat], GeoJSON order
  let base = null; // { lat, lon }
  let tracked = null; // the vehicle followed (sysid)

  mcs.on("hello", (m) => {
    maxPoints = m.params.trackLength ?? maxPoints;
    if (!m.granted.includes("telemetry")) return mcs.status("Needs the telemetry permission (CONFIG > Plugins)");
    mcs.send({ type: "subscribe", topics: ["telemetry"], hz: 2 });
    mcs.status("Waiting for a vehicle");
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
    const distanceM = metres(v, base);
    mcs.status(`${v.modeName}, ${Math.round(distanceM)} m from base`);
    mcs.send({ type: "page", data: { sysid: v.sysid, mode: v.modeName, distanceM } });
  });

  // The user dragged the marker: it is where they left it.
  mcs.on("markerMoved", ({ id, lat, lon }) => {
    if (id === "base") base = { lat, lon };
  });

  // The page's RTL button (sent here as { type: "service", data }).
  mcs.on("page", ({ data }) => {
    if (data?.action === "rtl") mcs.send({ type: "command", id: "rtl", sysid: tracked ?? undefined, kind: "rtl" });
  });

  // What became of the command: accepted, refused, or not sent (the user said no).
  mcs.on("commandResult", (r) => {
    mcs.log(`${r.what}: ${r.detail}`, r.ok ? "info" : "warn");
    mcs.send({ type: "page", data: { result: `${r.what}: ${r.detail}` } });
  });

  mcs.on("refused", ({ what, why }) => mcs.log(`refused ${what}: ${why}`, "warn"));
}

/** Great-circle distance, m. */
function metres(a, b) {
  const rad = Math.PI / 180;
  const dLat = (b.lat - a.lat) * rad;
  const dLon = (b.lon - a.lon) * rad;
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(dLon / 2) ** 2;
  return 2 * 6371008.8 * Math.asin(Math.sqrt(h));
}
