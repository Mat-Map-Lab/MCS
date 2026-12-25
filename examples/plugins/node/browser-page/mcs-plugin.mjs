// A small helper for MCS plugin services in Node 18+ (plugin protocol 2). No packages needed:
// copy this file next to your plugin. MCS talks to a service in JSON, one object per line, on its
// standard input and output; see docs/plugins.md in the MCS repository.
//
//   import { connect } from "./mcs-plugin.mjs";
//   const mcs = connect();
//   mcs.on("hello", (m) => mcs.send({ type: "subscribe", topics: ["telemetry"], hz: 2 }));
//   mcs.on("telemetry", (m) => mcs.status(`${m.vehicles.length} vehicles`));
import { createInterface } from "node:readline";

export function connect() {
  const handlers = new Map();
  /** Send one message to MCS. */
  const send = (msg) => process.stdout.write(JSON.stringify(msg) + "\n");
  const log = (text, level = "info") => send({ type: "log", level, text: String(text) });

  const lines = createInterface({ input: process.stdin });
  lines.on("line", (line) => {
    let msg;
    try {
      msg = JSON.parse(line);
    } catch {
      return;
    }
    const handler = handlers.get(msg.type);
    if (msg.type === "stop") {
      // MCS asks once, then ends the process 2 s later.
      try {
        handler?.(msg);
      } finally {
        process.exit(0);
      }
    }
    try {
      handler?.(msg);
    } catch (e) {
      log(e?.stack ?? e, "warn");
    }
  });
  // MCS closed (or crashed): nothing more will come.
  lines.on("close", () => process.exit(0));

  return {
    /** Handle messages of this `type` from MCS ("hello", "telemetry", "mission", "uiAction", …). */
    on: (type, handler) => void handlers.set(type, handler),
    send,
    /** One line about what the plugin is doing (SETTINGS > Plugins, its panels). */
    status: (text) => send({ type: "status", text: String(text) }),
    /** A line in MCS's system log ("info" or "warn"). */
    log,
  };
}
