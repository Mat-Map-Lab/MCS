// Typed wrappers around the Rust commands (src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Catalogue, ChartStatus, DataDirInfo, Firmware, KmlShape, LinkConfig, LinkStatus, MetaSet, Mission, MissionKind, ModeInfo, ParamSet, PortInfo, SitlOptions, TerrainAt } from "./types";

export const api = {
  listPorts: () => invoke<PortInfo[]>("list_ports"),
  connect: (config: LinkConfig) => invoke<void>("connect", { config }),
  disconnect: () => invoke<void>("disconnect"),
  linkStatus: () => invoke<LinkStatus>("link_status"),
  arm: (sysid: number, arm: boolean, force = false) => invoke<void>("arm", { sysid, arm, force }),
  setMode: (sysid: number, mode: number) => invoke<void>("set_mode", { sysid, mode }),
  rtl: (sysid: number) => invoke<void>("rtl", { sysid }),
  /** Make mission item `seq` (vehicle numbering: ArduPilot home = 0) the current one. */
  setMissionCurrent: (sysid: number, seq: number) => invoke<void>("set_mission_current", { sysid, seq }),
  runPrearmChecks: (sysid: number) => invoke<void>("run_prearm_checks", { sysid }),
  getModes: (sysid: number) => invoke<ModeInfo[]>("get_modes", { sysid }),
  /** Flight modes of a firmware (no vehicle needed). */
  modesFor: (firmware: Firmware) => invoke<ModeInfo[]>("modes_for", { firmware }),
  /** Any MAVLink command (COMMAND_LONG) by number, params P1-P7. */
  sendCommand: (sysid: number, command: number, params: number[]) => invoke<void>("send_command", { sysid, command, params }),
  textFileRead: (path: string) => invoke<string>("text_file_read", { path }),
  textFileWrite: (path: string, text: string) => invoke<void>("text_file_write", { path, text }),
  setMapOnline: (online: boolean) => invoke<void>("set_map_online", { online }),
  mapCacheDir: () => invoke<string>("map_cache_dir"),
  /** FAA VFR sectional: which edition is shown, for the out-of-date advisory. */
  chartStatus: () => invoke<ChartStatus>("chart_status"),
  /** Move the mouse cursor by (dx, dy) physical pixels (map drag wrap-around). */
  moveCursorBy: (dx: number, dy: number) => invoke<void>("move_cursor_by", { dx, dy }),

  // PLAN
  missionCatalogue: () => invoke<Catalogue>("mission_catalogue"),
  missionDownload: (sysid: number, kind: MissionKind) => invoke<Mission>("mission_download", { sysid, kind }),
  missionUpload: (sysid: number, kind: MissionKind, mission: Mission) => invoke<void>("mission_upload", { sysid, kind, mission }),
  kmlLoadFile: (path: string) => invoke<KmlShape[]>("kml_load_file", { path }),
  missionLoadFile: (path: string) => invoke<Mission>("mission_load_file", { path }),
  missionSaveFile: (path: string, mission: Mission) => invoke<void>("mission_save_file", { path, mission }),
  /** New target altitude only (m; frame 3 relative to home, 0 MSL, 10 terrain); resolves on the
   *  vehicle's acceptance. */
  changeAltitude: (sysid: number, alt: number, frame: number) => invoke<void>("change_altitude", { sysid, alt, frame }),

  // CONFIG: parameters
  paramsDownload: (sysid: number) => invoke<ParamSet>("params_download", { sysid }),
  paramSet: (sysid: number, name: string, value: number, ptype: number) => invoke<number>("param_set", { sysid, name, value, ptype }),
  paramsCommit: (sysid: number) => invoke<void>("params_commit", { sysid }),
  paramMeta: (firmware: Firmware) => invoke<MetaSet>("param_meta", { firmware }),
  paramsLoadFile: (path: string) => invoke<[string, number][]>("params_load_file", { path }),
  paramsSaveFile: (path: string, params: [string, number][]) => invoke<void>("params_save_file", { path, params }),
  /** Ground elevation (m AMSL) per point, null where unknown; missing tiles start downloading. */
  terrainElevations: (points: [number, number][]) => invoke<(number | null)[]>("terrain_elevations", { points }),
  /** Ground elevation at one point; `fetch` downloads its tile if missing (when allowed). */
  terrainAt: (lat: number, lon: number, fetch: boolean) => invoke<TerrainAt>("terrain_at", { lat, lon, fetch }),
  /** Data folder for map tiles + terrain: null = Mission Planner's. */
  setDataDir: (dir: string | null) => invoke<DataDirInfo>("set_data_dir", { dir }),

  // SIMULATION
  sitlStart: (options: SitlOptions) => invoke<void>("sitl_start", { options }),
  sitlStop: () => invoke<void>("sitl_stop"),
  sitlStatus: () => invoke<{ running: boolean }>("sitl_status"),
  startupScreen: () => invoke<string | null>("startup_screen"),
};

/** Base URL of the custom tile protocol (Windows serves custom schemes as http://<scheme>.localhost). */
export const TILE_BASE = navigator.userAgent.includes("Windows")
  ? "http://mcstile.localhost"
  : "mcstile://localhost";
