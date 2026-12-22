/// <reference types="vitest/config" />
import { type Plugin, defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { lingui } from "@lingui/vite-plugin";
import postcss from "postcss";
import process from "node:process";
import { execSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
const host = process.env.TAURI_DEV_HOST;

/** The one dockview theme MCS uses (DOCK_THEME in src/shell/Workspace.tsx; src/styles.css sets
 *  its colors from the MCS theme). */
const DOCKVIEW_THEME = "abyss";

/**
 * dockview.css carries every dockview theme (dark, light, dracula, nord, the "-spaced" ones, …):
 * about 100 kB of the startup CSS that no element ever matches. This drops the rules of every
 * theme but DOCKVIEW_THEME, and fails the build rather than ship a workspace without its theme.
 */
function dockviewOneTheme(): Plugin {
  const name = DOCKVIEW_THEME[0].toUpperCase() + DOCKVIEW_THEME.slice(1);
  return {
    name: "mcs-dockview-one-theme",
    enforce: "pre",
    transform(code, id) {
      if (!/[\\/]dockview[\w-]*[\\/]dist[\\/]styles[\\/]dockview\.css$/.test(id.split("?")[0])) return null;
      if (!readFileSync("src/shell/Workspace.tsx", "utf8").includes(`theme${name}`)) {
        this.error(`Workspace.tsx no longer uses theme${name}: update DOCKVIEW_THEME in vite.config.ts`);
      }
      const root = postcss.parse(code);
      let kept = 0;
      root.walkRules((rule) => {
        const themes = (s: string) => [...s.matchAll(/\.dockview-theme-([\w-]+)/g)].map((m) => m[1]);
        const keep = rule.selectors.filter((s) => themes(s).every((t) => t === DOCKVIEW_THEME));
        kept += rule.selectors.filter((s) => themes(s).includes(DOCKVIEW_THEME)).length;
        if (!keep.length) rule.remove();
        else if (keep.length < rule.selectors.length) rule.selectors = keep;
      });
      root.walkAtRules((at) => {
        if (at.nodes && !at.nodes.length) at.remove();
      });
      if (!kept) this.error(`dockview.css has no .dockview-theme-${DOCKVIEW_THEME} rules: update DOCKVIEW_THEME in vite.config.ts`);
      return { code: root.toString(), map: null };
    },
  };
}

/** The browser builds, both with a relative base ("./") so they run from any path:
 *  - the web planner (`--mode web`; the GitHub Pages site at /MCS/plan/, the container image at /,
 *    a release's zip anywhere): the same UI, with the Tauri modules replaced by src/web/tauri/
 *    (no Rust process; src/web/backend.ts answers the commands it can);
 *  - the web demo (`--mode demo`; the site at /MCS/demo/): the same stand-ins, but commands go to
 *    src/demo/tauri/core.ts first (a pretend vehicle), then to the web planner's backend. */
const WEB_BASE = "./";
const BROWSER_MODES: Record<string, string> = { web: "dist-web", demo: "dist-demo" };
const browserAliases = (mode: string) =>
  Object.fromEntries(
    [
      ["@tauri-apps/api/core", mode === "demo" ? "../../demo/tauri/core.ts" : "core.ts"],
      ["@tauri-apps/api/event", "event.ts"],
      ["@tauri-apps/api/app", "app.ts"],
      ["@tauri-apps/plugin-dialog", "dialog.ts"],
      ["@tauri-apps/plugin-opener", "opener.ts"],
    ].map(([m, f]) => [m, fileURLToPath(new URL(`./src/web/tauri/${f}`, import.meta.url))]),
  );

/** What the Lingui React macros compile to (lingui.config.ts runtimeConfigModule). */
const I18N_ALIAS = { "mcs-i18n-react": fileURLToPath(new URL("./src/core/i18nReact.tsx", import.meta.url)) };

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
export default defineConfig(({ mode }) => ({
  // Lingui (lingui.config.ts): its macros compiled natively (no Babel), catalogs (.po) compiled when
  // imported; a message without a translation in a catalog is shown in English, in builds too (a
  // release needs them all: `npm run check:i18n:release`).
  // descriptorFields is given here too: the plugin's native transform doesn't read it from
  // lingui.config.ts and strips the English messages from production builds (only ids shown).
  plugins: [react(), lingui({ macroTransform: { macro: { descriptorFields: "message" } } }), dockviewOneTheme()],
  resolve: { alias: { ...I18N_ALIAS, ...(mode in BROWSER_MODES ? browserAliases(mode) : {}) } },
  ...(mode in BROWSER_MODES ? { base: WEB_BASE } : {}),
  // Build stamp shown on the HELP page: the commit this build was made from (when Vite started,
  // in dev), its date, and whether there were uncommitted changes.
  define: {
    __MCS_COMMIT__: JSON.stringify(git("rev-parse HEAD")),
    __MCS_COMMIT_DATE__: JSON.stringify(git("log -1 --format=%cs")),
    __MCS_DIRTY__: JSON.stringify(git("status --porcelain --untracked-files=no") !== ""),
    __MCS_SITL_COMMITS__: JSON.stringify(sitlCommits()),
    __MCS_WEB__: JSON.stringify(mode in BROWSER_MODES),
    __MCS_DEMO__: JSON.stringify(mode === "demo"),
    __MCS_VERSION__: JSON.stringify(JSON.parse(readFileSync("package.json", "utf8")).version),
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
  // The desktop build has one more file, mcs-remote.js (src/remote/entry.ts): for a web browser on
  // another device (SYSTEM > GCS Relay > Web browser), MCS serves index.html with it put first
  // (src-tauri/src/remote). It imports nothing of the app, so the app's own chunks are unchanged.
  build: {
    chunkSizeWarningLimit: 4000,
    ...(mode in BROWSER_MODES
      ? { outDir: BROWSER_MODES[mode] }
      : {
          rollupOptions: {
            input: { index: fileURLToPath(new URL("./index.html", import.meta.url)), remote: fileURLToPath(new URL("./src/remote/entry.ts", import.meta.url)) },
            output: { entryFileNames: (chunk: { name: string }) => (chunk.name === "remote" ? "mcs-remote.js" : "assets/[name]-[hash].js") },
          },
        }),
  },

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
      //    .pdb files under target/ cause EBUSY errors) or the reference material.
      ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**", "**/reference-code/**"],
    },
  },
}));
