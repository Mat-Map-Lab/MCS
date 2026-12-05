/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";
// @ts-expect-error type error without @types/node package
import { execSync } from "node:child_process";
// @ts-expect-error type error without @types/node package
import { readFileSync } from "node:fs";
const host = process.env.TAURI_DEV_HOST;

/** Output of a git command, or "" when git or the repository isn't there (e.g. a source zip). */
function git(args: string): string {
  try {
    return String(execSync(`git ${args}`, { stdio: ["ignore", "pipe", "ignore"] })).trim();
  } catch {
    return "";
  }
}

/**
 * The ArduPilot commits the bundled SITL simulators were built from, from the VERSION.txt that
 * scripts/fetch-sitl.mjs writes (it runs before the frontend in `tauri build`); [] without a
 * bundle (e.g. `tauri dev`).
 */
function sitlCommits(): string[] {
  try {
    const text = String(readFileSync("src-tauri/sitl-bundle/VERSION.txt", "utf8"));
    return [...new Set([...text.matchAll(/\(([0-9a-f]{7,40})\)/g)].map((m) => m[1]))];
  } catch {
    return [];
  }
}

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react()],
  // Build stamp shown on the HELP page: the commit this build was made from (when Vite started,
  // in dev), its date, and whether there were uncommitted changes.
  define: {
    __MCS_COMMIT__: JSON.stringify(git("rev-parse HEAD")),
    __MCS_COMMIT_DATE__: JSON.stringify(git("log -1 --format=%cs")),
    __MCS_DIRTY__: JSON.stringify(git("status --porcelain --untracked-files=no") !== ""),
    __MCS_SITL_COMMITS__: JSON.stringify(sitlCommits()),
  },
  // Unit / integration tests (Vitest, `npm test`): jsdom stands in for WebView2 and the Rust side
  // is replaced by Tauri's IPC mocks (@tauri-apps/api/mocks), see src/test/setup.ts.
  test: {
    environment: "jsdom",
    setupFiles: ["src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
  },
  // Desktop app loaded from disk: bundle size warnings are not relevant.
  build: { chunkSizeWarningLimit: 4000 },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. Vite runs from the repo root: don't watch the Rust side, its build output (locked
      //    .pdb files under src-tauri/target cause EBUSY errors) or the reference material.
      ignored: ["**/src-tauri/**", "**/reference-code/**"],
    },
  },
}));
