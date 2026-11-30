// Typed wrappers around the Rust commands (app/src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import type { LinkConfig, LinkStatus, ModeInfo, PortInfo } from "./types";

export const api = {
  listPorts: () => invoke<PortInfo[]>("list_ports"),
  connect: (config: LinkConfig) => invoke<void>("connect", { config }),
  disconnect: () => invoke<void>("disconnect"),
  linkStatus: () => invoke<LinkStatus>("link_status"),
  arm: (sysid: number, arm: boolean, force = false) => invoke<void>("arm", { sysid, arm, force }),
  setMode: (sysid: number, mode: number) => invoke<void>("set_mode", { sysid, mode }),
  rtl: (sysid: number) => invoke<void>("rtl", { sysid }),
  getModes: (sysid: number) => invoke<ModeInfo[]>("get_modes", { sysid }),
  setMapOnline: (online: boolean) => invoke<void>("set_map_online", { online }),
  mapCacheDir: () => invoke<string>("map_cache_dir"),
};

/** Base URL of the custom tile protocol (Windows serves custom schemes as http://<scheme>.localhost). */
export const TILE_BASE = navigator.userAgent.includes("Windows")
  ? "http://mcstile.localhost"
  : "mcstile://localhost";
