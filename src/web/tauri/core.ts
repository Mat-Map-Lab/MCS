// `@tauri-apps/api/core` in the web planner (vite.config.ts aliases it here): commands go to
// src/web/backend.ts instead of a Rust process. Only src/core/api.ts calls invoke.
import { call } from "../backend";

export function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return call(cmd, args ?? {}) as Promise<T>;
}
