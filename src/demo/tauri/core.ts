// `@tauri-apps/api/core` in the web demo (vite.config.ts aliases it here in `--mode demo`): the
// pretend vehicle (src/demo/backend.ts) answers first, the web planner's backend the rest. Only
// src/core/api.ts calls invoke.
import { call } from "../../web/backend";
import { demoCall } from "../backend";

export function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return demoCall(cmd, args ?? {}, call) as Promise<T>;
}
