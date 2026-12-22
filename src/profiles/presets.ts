// UI profile presets saved on this computer (LAYOUT > Profiles), up to MAX_PRESETS. Kept in the
// WebView's storage like every other setting, but never part of a profile and never touched by
// the resets. A save that doesn't fit (a HUD background picture is big) fails with a message
// instead of being kept only until MCS closes.
import { t } from "@lingui/core/macro";
import { getSetting, writeSettings } from "../core/settings";
import { createStore } from "../core/store";
import { PRESETS_KEY, type Profile, parseProfile } from "./profile";

export const MAX_PRESETS = 10;
export const MAX_NAME = 40;

export interface Preset {
  id: string;
  name: string;
  savedAt: number;
  profile: Profile;
}

function load(): Preset[] {
  const raw = getSetting<unknown>(PRESETS_KEY, []);
  if (!Array.isArray(raw)) return [];
  const out: Preset[] = [];
  for (const p of raw) {
    try {
      out.push({ id: String(p.id), name: String(p.name ?? "Preset").slice(0, MAX_NAME), savedAt: Number(p.savedAt) || 0, profile: parseProfile(p.profile) });
    } catch {
      /* a damaged preset is dropped, the others stay */
    }
  }
  return out.slice(0, MAX_PRESETS);
}

export const presetsStore = createStore<Preset[]>(load());

function store(list: Preset[]) {
  try {
    writeSettings([[PRESETS_KEY, list]]);
  } catch {
    throw new Error(t`there isn't enough room to save this preset (a HUD background picture takes a lot); export it to a file instead, or delete a preset`);
  }
  presetsStore.set(list);
}

/** Save a profile as a new preset, or over preset `id`. */
export function savePreset(name: string, profile: Profile, id?: string) {
  const list = presetsStore.get();
  const entry: Preset = {
    id: id ?? `p${Date.now().toString(36)}`,
    name: name.trim().slice(0, MAX_NAME) || t`Preset`,
    savedAt: Date.now(),
    profile: { ...profile, name: name.trim() || profile.name },
  };
  if (id && list.some((p) => p.id === id)) return store(list.map((p) => (p.id === id ? entry : p)));
  if (list.length >= MAX_PRESETS) {
    const max = MAX_PRESETS;
    throw new Error(t`there are already ${max} presets: save over one, or delete one first`);
  }
  store([...list, entry]);
}

export function renamePreset(id: string, name: string) {
  const n = name.trim().slice(0, MAX_NAME);
  if (!n) return;
  store(presetsStore.get().map((p) => (p.id === id ? { ...p, name: n, profile: { ...p.profile, name: n } } : p)));
}

export function deletePreset(id: string) {
  store(presetsStore.get().filter((p) => p.id !== id));
}
