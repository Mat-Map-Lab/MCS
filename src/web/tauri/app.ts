// `@tauri-apps/api/app` in the web planner.

export function getVersion(): Promise<string> {
  return Promise.resolve(__MCS_VERSION__);
}
