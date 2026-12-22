// The release under test (project app-release): MCS_E2E_APP_EXE names a release mcs.exe, or a
// portable zip (unpacked first). It starts isolated in a scratch folder on the app-release port,
// and is stopped, its folder removed, when the run ends. Without MCS_E2E_APP_EXE nothing starts.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { launchApp, stopApp } from "./driver/launch.ts";

// Also in .github/workflows/e2e-packages.yml (the WebView2 policy for the elevated runner).
export const RELEASE_PORT = 9335;

/** The mcs.exe in a folder (the portable zip has one folder inside). */
function findExe(dir: string): string {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (entry.isFile() && entry.name.toLowerCase() === "mcs.exe") return path.join(entry.parentPath, entry.name);
  }
  throw new Error(`no mcs.exe in ${dir}`);
}

export default async function globalSetup() {
  const given = process.env.MCS_E2E_APP_EXE;
  if (!given) return;
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "mcs-e2e-"));
  const removeDir = () => fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  try {
    return await start(given, dir, removeDir);
  } catch (e) {
    removeDir();
    throw e;
  }
}

async function start(given: string, dir: string, removeDir: () => void) {
  let exe = path.resolve(given);
  if (exe.toLowerCase().endsWith(".zip")) {
    const unpacked = path.join(dir, "app");
    execFileSync(
      "powershell.exe",
      [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        `Expand-Archive -LiteralPath '${exe.replace(/'/g, "''")}' -DestinationPath '${unpacked.replace(/'/g, "''")}'`,
      ],
      {
        stdio: "inherit",
      },
    );
    exe = findExe(unpacked);
  }
  const app = await launchApp({ exe, dir: path.join(dir, "run"), port: RELEASE_PORT, progress: console.log });
  console.log(`MCS release ready in ${app.readyS.toFixed(1)} s: ${exe} (scratch ${dir})`);
  // For the tests (workers inherit the environment): where this run's data must go.
  process.env.MCS_E2E_DATA_DIR = process.env.MCS_DATA_DIR || path.join(app.dir, "data");
  return () => {
    stopApp(app.dir);
    // WebView2 may still hold its profile a moment after the process ends (retries).
    removeDir();
  };
}
