// HUD layout presets: the built-in system default plus a few user slots. A preset is a full
// snapshot of every element's placement; loading one replaces the current layout (which itself
// is always saved live under HUD_LAYOUT_KEY).
import { t } from "@lingui/core/macro";
import { getSetting, setSetting } from "../core/settings";
import { type HudLayout, getHudLayout, hudWidgets, resetHudLayout, setHudLayout } from "../panels/hud/hudWidgets";

export const PRESETS_KEY = "hud.presets.v1";
export const USER_SLOTS = [1, 2, 3] as const;
export type PresetId = "default" | `${(typeof USER_SLOTS)[number]}`;

export interface SavedPreset {
  layout: HudLayout;
  /** ms since epoch. */
  savedAt: number;
}
type PresetStore = Partial<Record<string, SavedPreset>>;

export function getPresets(): PresetStore {
  return getSetting<PresetStore>(PRESETS_KEY, {});
}

/** The system default: every element at its built-in place. */
function defaultLayout(): HudLayout {
  const out: HudLayout = {};
  for (const w of hudWidgets()) out[w.id] = { ...w.defaults };
  return out;
}

/** A preset's layout over the defaults (elements added since it was saved appear at their
 *  default place; user items made since are hidden), or null for an empty slot. */
export function presetLayout(id: PresetId): HudLayout | null {
  if (id === "default") return defaultLayout();
  const saved = getPresets()[id];
  if (!saved) return null;
  const out: HudLayout = {};
  for (const w of hudWidgets()) out[w.id] = { ...w.defaults, ...saved.layout[w.id] };
  return out;
}

/** Comparable form of a layout (tiny float differences don't count as changes). */
function canonical(layout: HudLayout): string {
  return JSON.stringify(
    hudWidgets().map((w) => {
      const p = layout[w.id];
      return [w.id, p.x.toFixed(4), p.y.toFixed(4), p.scale.toFixed(3), (p.widthScale ?? p.scale).toFixed(3), p.visible];
    }),
  );
}

/** Which presets the current layout is identical to. */
export function matchingPresets(): PresetId[] {
  const cur = canonical(getHudLayout());
  const ids: PresetId[] = ["default", ...USER_SLOTS.map((n) => `${n}` as PresetId)];
  return ids.filter((id) => {
    const l = presetLayout(id);
    return l !== null && canonical(l) === cur;
  });
}

export function saveCurrentAsPreset(slot: (typeof USER_SLOTS)[number]) {
  setSetting(PRESETS_KEY, { ...getPresets(), [slot]: { layout: getHudLayout(), savedAt: Date.now() } });
}

export function loadPreset(id: PresetId) {
  if (id === "default") return resetHudLayout();
  const l = presetLayout(id);
  if (l) setHudLayout(l);
}

/** A preset's name, as shown. */
export function presetName(id: PresetId): string {
  return id === "default" ? t`Default (system)` : t({ message: `Preset ${id}`, context: "a HUD layout preset" });
}
