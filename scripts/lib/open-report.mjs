import { spawn } from "node:child_process";

/** Opens a report in the browser. */
export function openReport(file) {
  const cmd = { win32: "explorer.exe", darwin: "open" }[process.platform] ?? "xdg-open";
  spawn(cmd, [file], { detached: true, stdio: "ignore" })
    .on("error", () => {})
    .unref();
}
