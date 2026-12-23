// The web planner's stand-in for the Rust process: every Tauri command the UI sends
// (src/core/api.ts → tauri/core.ts) arrives here. Mission data goes to crates/mcs-web (the same
// Rust code as the desktop app, as WebAssembly), files to the browser (files.ts), terrain to
// terrain.ts. A command that needs a vehicle or the PC is refused with a readable message, the
// way the desktop app refuses one that can't run, and the UI shows that as it would there.
import { t } from "@lingui/core/macro";
import type { Commands } from "../core/generated/commands";
import { desktopOnly } from "../core/platform";
import type { Catalog, LoadedFile, PlanFile, Shape, TilePolicy } from "../core/generated";
import { readBytes, readText, writeFile } from "./files";
import { rangeAround, setTerrainOnline, terrainAt } from "./terrain";
import { load as loadWasm, wasmCall } from "./wasm";

type Cmd = keyof Commands;
type Handlers = { [K in Cmd]?: (args: Commands[K]["args"]) => Promise<Commands[K]["result"]> | Commands[K]["result"] };

/** Google / Bing: never on the web (the planner offers open sources only). */
const NO_COMMERCIAL: TilePolicy = { commercialDownloads: false, lockedOff: true };

const handlers: Handlers = {
  // PLAN: the catalog, .mission, .waypoints and KML files (crates/mcs-web, as src-tauri/src/plan.rs does).
  mission_catalog: () => wasmCall<Catalog>("mission_catalog"),
  plan_load_file: ({ path }) =>
    /\.(bin|log|tlog)$/i.test(path)
      ? Promise.reject(desktopOnly(t`Reading a flight log`))
      : wasmCall<LoadedFile>("plan_load", readBytes(path)).catch((e) => Promise.reject(`${path}: ${e}`)),
  plan_save_file: async ({ path, plan }) => writeFile(path, await wasmCall<string>("missionfile_write", JSON.stringify(plan))),
  plan_export: async ({ path, plan, format, vehicle }) => {
    const name = (path.split(/[\\/]/).pop() ?? path).replace(/\.[^.]*$/, "");
    const out = await wasmCall<{ text: string; warnings: string[] }>("plan_export", JSON.stringify({ plan, format, name, vehicle }));
    await writeFile(path, out.text);
    return out.warnings;
  },
  mission_save_file: async ({ path, mission }) => writeFile(path, await wasmCall<string>("wpfile_write", JSON.stringify(mission))),
  // The plan kept across visits (mission/planAutosave.ts): a .mission file in the browser's storage.
  plan_restore: () => restorePlan(),
  plan_autosave: async ({ plan }) => {
    if (keepOff) throw t`the kept plan couldn't be read, so it isn't replaced: reload the page`;
    keep(PLAN_STORAGE, await wasmCall<string>("missionfile_write", JSON.stringify(plan)));
  },
  plan_files_existing: () => [],
  kml_load_file: ({ path }) => wasmCall<Shape[]>("kml_parse", readBytes(path)).catch((e) => Promise.reject(`${path}: ${e}`)),
  text_file_read: ({ path }) => readText(path),
  text_file_write: ({ path, text }) => writeFile(path, text),

  // Terrain (terrain.ts): the cursor readout and lookups.
  terrain_at: ({ lat, lon, fetch }) => terrainAt(lat, lon, fetch),
  // The 3D Flight Map's color scale (its terrain comes straight from the tiles: terrain3d.ts).
  terrain_range_around: ({ lat, lon, radius }) => rangeAround(lat, lon, radius),
  terrain_elevations: ({ points }) => Promise.all(points.map(([lat, lon]) => terrainAt(lat, lon, true).then((h) => h.elevation))),

  // Maps: tiles come straight from the open sources (mapTypes.ts tileUrl). Terrain downloads
  // follow the Terrain box (the desktop app: its network state).
  set_map_online: ({ online }) => setTerrainOnline(online),
  tile_policy: () => NO_COMMERCIAL,
  set_commercial_tiles: () => NO_COMMERCIAL,
  set_custom_tile_servers: ({ servers }) => (servers.length ? Promise.reject(desktopOnly(t`Your own tile servers`)) : undefined),
  set_data_dir: () => ({ dir: "", defaultDir: "", exists: false, mapLayers: [], terrainTiles: null, terrariumTiles: null }),
  // The web planner always reads the Terrain Tiles (terrain.ts): the desktop app's choice is ignored.
  set_terrain_settings: () => undefined,
  set_terrain_memory: () => undefined,
  move_cursor_by: () => undefined,

  // The app around PLAN.
  link_status: () => ({ link: 0, connected: false, description: "", error: null, playback: false, reconnecting: false }),
  startup_screen: () => "plan",
  startup_report: () => undefined,
  set_keep_awake: () => undefined,
  set_auto_reconnect: () => undefined,
  plugins_mission: () => undefined,
  // The browser has no WebView2 to recover (page_crash.rs).
  take_page_crash: () => null,
  system_log_write: ({ level, text }) => {
    (level === "error" ? console.error : level === "warn" ? console.warn : console.log)(text);
  },
};

/** Where the web planner keeps its plan (the desktop app: %LOCALAPPDATA%\MCS\plan.mission): a
 *  browser storage entry of its own, outside the settings ("mcs." keys, core/settings.ts). */
export const PLAN_STORAGE = "mcs-web.plan.mission";

function keep(key: string, text: string | null) {
  try {
    if (text === null) localStorage.removeItem(key);
    else localStorage.setItem(key, text);
  } catch {
    if (text !== null) throw t`the browser's storage is full or turned off`;
  }
}

/** Set when the kept plan couldn't be read at all (the module didn't load): autosave leaves it
 *  alone, as plan.rs `KEEP_OFF`. */
let keepOff = false;

/** As plan.rs `restore_from`: a kept plan that can't be read is moved aside, not lost. */
async function restorePlan(): Promise<{ plan: PlanFile | null; problem: string | null }> {
  let text: string | null = null;
  try {
    text = localStorage.getItem(PLAN_STORAGE);
  } catch {
    /* storage turned off: nothing kept */
  }
  if (text === null) return { plan: null, problem: null };
  // The module not loading says nothing about the plan: it stays, and isn't replaced.
  try {
    await loadWasm();
  } catch (e) {
    keepOff = true;
    const error = String(e);
    return { plan: null, problem: t`The plan from the last visit couldn't be read (${error}); it is kept as it is: reload the page to open it` };
  }
  try {
    return { plan: await wasmCall<PlanFile>("missionfile_parse", text), problem: null };
  } catch (e) {
    const error = String(e);
    // Not moved aside (storage full or off): it stays where it is, and autosave leaves it alone.
    try {
      keep(`${PLAN_STORAGE}.unreadable`, text);
    } catch (m) {
      keepOff = true;
      const reason = String(m);
      return {
        plan: null,
        problem: t`The plan from the last visit couldn't be opened: ${error}; it couldn't be moved aside (${reason}), so it is kept as it is and changes aren't kept until the page is reloaded`,
      };
    }
    keep(PLAN_STORAGE, null);
    return { plan: null, problem: t`The plan from the last visit couldn't be opened: ${error}` };
  }
}

/** Answer a command as the Rust side would (`args` as the UI sends them). */
export async function call(cmd: string, args: Record<string, unknown>): Promise<unknown> {
  const h = handlers[cmd as Cmd] as ((a: unknown) => unknown) | undefined;
  if (!h) throw desktopOnly(describe(cmd));
  return h(args);
}

/** "Mission download" for mission_download: what the refusal says couldn't be done. */
function describe(cmd: string): string {
  const s = cmd.replace(/_/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}
