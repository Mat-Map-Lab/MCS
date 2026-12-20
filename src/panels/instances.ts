// Panel instances: some modules can be open more than once on a screen (two Quick panels with
// different readouts, two Flight Maps…). A panel's dockview id is its instance id:
//  - the first copy's id is the module id itself ("quick"), and it uses the module's plain
//    settings keys (shared with the first copy on every other screen, as before copies existed);
//  - extra copies are "<module>~<unique>" ("quick~lq3x8a"), and their settings are stored under
//    "<key>@<instance id>", starting from the first copy's values.
// The module is always the part before "~" (dockview's component name is the module id too).
import { createContext, useContext } from "react";
import { getSetting, useSetting } from "../core/settings";

const SEP = "~";

export const moduleOf = (instanceId: string) => instanceId.split(SEP)[0];
export const isCopy = (instanceId: string) => instanceId.includes(SEP);

/** A new, globally unique copy id (its suffix sorts in creation order). */
export function newCopyId(moduleId: string): string {
  return `${moduleId}${SEP}${Date.now().toString(36)}${Math.floor(Math.random() * 36 ** 2)
    .toString(36)
    .padStart(2, "0")}`;
}

/** The settings key a panel instance uses for `base`. */
export const instanceKey = (base: string, instanceId: string | null) => (instanceId && isCopy(instanceId) ? `${base}@${instanceId}` : base);

/** The instance id of the panel a component is rendered in (null outside a dock panel, e.g. on
 *  the VEHICLE screen, which then uses the plain keys). Provided by Workspace's PanelHost. */
export const PanelInstanceContext = createContext<string | null>(null);

export function usePanelInstance(): string | null {
  return useContext(PanelInstanceContext);
}

/** `base` as this panel instance's settings key. */
export function usePanelKey(base: string): string {
  return instanceKey(base, usePanelInstance());
}

/** useSetting for one panel instance: a copy starts with the first copy's value. */
export function usePanelSetting<T>(base: string, fallback: T): [T, (v: T) => void] {
  const key = usePanelKey(base);
  return useSetting<T>(key, key === base ? fallback : getSetting<T>(base, fallback));
}

/** Replace the panel a component is rendered in with a panel of module `moduleId`, in the same
 *  tab (a classic map's "Unlock: switch to Map"). `settings`: base keys → values the new panel
 *  starts with (stored under its instance's keys). Null outside a dock panel (the phone layout),
 *  where nothing can be replaced. Provided by Workspace's PanelHost. */
export type ReplacePanel = (moduleId: string, settings: Record<string, unknown>) => void;
export const PanelReplaceContext = createContext<ReplacePanel | null>(null);

export function useReplacePanel(): ReplacePanel | null {
  return useContext(PanelReplaceContext);
}
