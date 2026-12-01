// Typed wrappers around the Rust commands (src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Catalogue, Firmware, KmlShape, LinkConfig, LinkStatus, MetaSet, Mission, MissionKind, ModeInfo, ParamSet, PortInfo, SitlOptions } from "./types";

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
  setMapOnline: (online: boolean) => invoke<void>("set_map_online", { online }),
  mapCacheDir: () => invoke<string>("map_cache_dir"),

  // PLAN
  missionCatalogue: () => invoke<Catalogue>("mission_catalogue"),
  missionDownload: (sysid: number, kind: MissionKind) => invoke<Mission>("mission_download", { sysid, kind }),
  missionUpload: (sysid: number, kind: MissionKind, mission: Mission) => invoke<void>("mission_upload", { sysid, kind, mission }),
  kmlLoadFile: (path: string) => invoke<KmlShape[]>("kml_load_file", { path }),
  missionLoadFile: (path: string) => invoke<Mission>("mission_load_file", { path }),
  missionSaveFile: (path: string, mission: Mission) => invoke<void>("mission_save_file", { path, mission }),

  // CONFIG: parameters
  paramsDownload: (sysid: number) => invoke<ParamSet>("params_download", { sysid }),
  paramSet: (sysid: number, name: string, value: number, ptype: number) => invoke<number>("param_set", { sysid, name, value, ptype }),
  paramsCommit: (sysid: number) => invoke<void>("params_commit", { sysid }),
  paramMeta: (firmware: Firmware) => invoke<MetaSet>("param_meta", { firmware }),
  paramsLoadFile: (path: string) => invoke<[string, number][]>("params_load_file", { path }),
  paramsSaveFile: (path: string, params: [string, number][]) => invoke<void>("params_save_file", { path, params }),
  terrainElevations: (points: [number, number][]) => invoke<(number | null)[]>("terrain_elevations", { points }),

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
