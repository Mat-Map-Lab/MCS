// A trial run of MCS keeps every file it writes in a folder of its own, never the user's: the
// variables that say so, for the program's environment. A file MCS learns to keep is added here.
import fs from "node:fs";
import path from "node:path";

/** Makes the folder ready; `online`: MCS may download. */
export function ownFiles(folder, online = false) {
  const at = (f) => path.join(path.resolve(folder), f);
  for (const d of ["data", "logs", "services", "docs", "plugins", "sitl"]) fs.mkdirSync(at(d), { recursive: true });
  fs.writeFileSync(at("network.json"), online ? "{}" : '{"state":"off"}');
  return {
    MCS_QUIET: "1",
    MCS_NETWORK_FILE: at("network.json"),
    MCS_NATIVE_LAYOUT: at("layout.json"),
    MCS_NATIVE_SETTINGS: at("settings.json"),
    MCS_NATIVE_LOG: at("mcs.log"),
    MCS_LOGIC_FILE: at("logic.json"),
    MCS_PLAN_FILE: at("plan.mission"),
    MCS_PASSTHROUGH_FILE: at("passthrough.json"),
    MCS_DATA_DIR: at("data"),
    MCS_TLOG_DIR: at("logs"),
    MCS_SERVICES_DIR: at("services"),
    MCS_PARAM_DOCS_DIR: at("docs"),
    MCS_PLUGIN_HOME: at("plugins"),
    MCS_SITL_DIR: at("sitl"),
    MCS_MCP_FILE: at("mcp.json"),
  };
}
