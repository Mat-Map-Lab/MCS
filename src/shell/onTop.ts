// "Keep on top" for pop-out windows (the 📌 button, GroupActions): whether each pop-out is pinned,
// shared by every tab bar in that window. Rust keeps pinned pop-outs above the main window,
// stacked in pop-out order, the newest on top (src-tauri/src/popouts.rs).
import { t } from "@lingui/core/macro";
import { useSyncExternalStore } from "react";
import { api } from "../core/api";
import { logMessage } from "../core/telemetry";

/** Set in each pop-out by Rust (`create_popout_window`): its window label. */
type PopoutWindow = Window & { __MCS_WINDOW_LABEL__?: string };

const pinned = new WeakMap<Window, boolean>();
const listeners = new Set<() => void>();

export function isOnTop(win: Window): boolean {
  return pinned.get(win) ?? false;
}

export async function setOnTop(win: Window, on: boolean): Promise<void> {
  const label = (win as PopoutWindow).__MCS_WINDOW_LABEL__;
  if (!label) return;
  try {
    await api.setPopoutOnTop(label, on);
  } catch (e) {
    const error = String(e);
    logMessage(on ? t`Couldn't keep the window on top: ${error}` : t`Couldn't stop keeping the window on top: ${error}`, 4);
    return;
  }
  pinned.set(win, on);
  listeners.forEach((f) => f());
}

/** Whether `win` is kept on top, re-rendering when it changes. */
export function useOnTop(win: Window | undefined): boolean {
  return useSyncExternalStore(
    (f) => {
      listeners.add(f);
      return () => listeners.delete(f);
    },
    () => (win ? isOnTop(win) : false),
  );
}
