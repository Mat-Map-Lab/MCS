// `@tauri-apps/plugin-opener` in the web planner.
import { t } from "@lingui/core/macro";
import { desktopOnly } from "../../core/platform";

export function openUrl(url: string | URL): Promise<void> {
  window.open(String(url), "_blank", "noopener");
  return Promise.resolve();
}

export function revealItemInDir(_path: string | string[]): Promise<void> {
  return Promise.reject(desktopOnly(t`Showing a file in its folder`));
}
