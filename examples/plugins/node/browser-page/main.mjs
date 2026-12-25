// An example MCS plugin whose interface is a page in the user's browser (web/page.html). MCS serves
// the page; the page talks only to this service, which has the telemetry and sends the command.
import { connect } from "./mcs-plugin.mjs";

const mcs = connect();
let last = { sysid: null };
const tell = (data) => mcs.send({ type: "page", data });

mcs.on("hello", (m) => {
  if (!m.granted.includes("telemetry")) return mcs.status("Needs the telemetry permission (SETTINGS > Plugins)");
  mcs.send({ type: "subscribe", topics: ["telemetry"], hz: 2 });
  mcs.status("Waiting for a vehicle");
});

mcs.on("telemetry", ({ vehicles }) => {
  const v = vehicles.find((v) => v.connected);
  if (!v) return;
  last = { sysid: v.sysid, mode: v.modeName, altRel: v.altRel };
  mcs.status(`Vehicle ${v.sysid}, ${v.modeName}`);
  tell(last);
});

// A page was opened: it knows nothing yet.
mcs.on("pageOpened", () => tell(last));

// What the page sent with mcs.send().
mcs.on("page", ({ data }) => {
  if (data?.action === "rtl" && last.sysid !== null) mcs.send({ type: "command", id: "rtl", sysid: last.sysid, kind: "rtl" });
});

mcs.on("commandResult", (r) => tell({ result: `${r.what}: ${r.detail}` }));
mcs.on("refused", ({ what, why }) => mcs.log(`refused ${what}: ${why}`, "warn"));
