// The screens in the top menu: built-in ones plus screens the user adds. A workspace
// screen is a saved dock layout (any modules, tabs, splits, pop-outs) started from a template;
// a page screen (VEHICLE, SETTINGS) is a fixed page, shown locked for now.
// Order, names and icons are saved in `screens.v1`; each workspace's layout under its own key
// (Workspace: `layout.<workspace id>.v<n>`).
import { t } from "@lingui/core/macro";
import { PLANNER } from "../core/platform";
import { getSetting, setSetting } from "../core/settings";
import { createStore } from "../core/store";

/** Default layouts a workspace screen starts from (and returns to on "Reset layout"). */
export type TemplateId = "data" | "plan" | "sim" | "review" | "empty";

// Labels are getters: `t` runs where they are shown, in the language of the moment.
export const TEMPLATES: { id: TemplateId; label: string }[] = [
  {
    id: "data",
    get label() {
      return t`FLIGHT layout`;
    },
  },
  {
    id: "plan",
    get label() {
      return t`MISSION layout`;
    },
  },
  {
    id: "sim",
    get label() {
      return t`SIMULATE layout`;
    },
  },
  {
    id: "review",
    get label() {
      return t`REVIEW layout`;
    },
  },
  {
    id: "empty",
    get label() {
      return t({ message: "Empty", context: "new screen template" });
    },
  },
];

export interface ScreenEntry {
  id: string;
  label: string;
  icon: string;
  kind: "workspace" | "page";
  /** Built-in screens can't be deleted (pages are locked altogether for now). */
  builtIn?: boolean;
  /** Workspace screens: the layout it starts from. */
  template?: TemplateId;
  /** Built-in screens can be hidden from the top menu (shown again from its + menu). */
  hidden?: boolean;
}

/** In the default order: what is used for every flight, then what is set up once. SETTINGS isn't
 *  called SETUP: in Mission Planner that is the vehicle's setup
 *  (https://ardupilot.org/planner/docs/mission-planner-initial-setup.html). */
const ALL_BUILT_IN: ScreenEntry[] = [
  { id: "data", label: "FLIGHT", icon: "✈", kind: "workspace", builtIn: true, template: "data" },
  { id: "plan", label: "MISSION", icon: "⌖", kind: "workspace", builtIn: true, template: "plan" },
  // Flight logs (.bin, .tlog) from disk: the log panels (graphs, flight paths, parameters,
  // messages; they need the app's Rust side, so not in a browser).
  { id: "logReview", label: "REVIEW", icon: "∿", kind: "workspace", builtIn: true, template: "review" },
  { id: "sim", label: "SIMULATE", icon: "◈", kind: "workspace", builtIn: true, template: "sim" },
  // The aircraft: its setup, parameters and files.
  { id: "vehicle", label: "VEHICLE", icon: "⚒", kind: "page", builtIn: true },
  // This program on this PC: buttons, logic functions, the HUD and Actions tab, plugins, settings.
  { id: "system", label: "SETTINGS", icon: "☰", kind: "page", builtIn: true },
];

/** The built-in screens' names in the UI's language (their stored names stay English). */
const builtInLabels = (): Record<string, string> => ({
  data: t({ message: "FLIGHT", context: "screen name" }),
  plan: t({ message: "MISSION", context: "screen name" }),
  logReview: t({ message: "REVIEW", context: "screen name" }),
  sim: t({ message: "SIMULATE", context: "screen name" }),
  vehicle: t({ message: "VEHICLE", context: "screen name" }),
  system: t({ message: "SETTINGS", context: "screen name" }),
});

/** A screen's name as shown: a built-in screen still called by its built-in name shows that name
 *  in the UI's language; a name the user chose is shown as it is. */
export function screenLabel(s: Pick<ScreenEntry, "id" | "label">): string {
  const b = ALL_BUILT_IN.find((x) => x.id === s.id);
  return b && s.label === b.label ? (builtInLabels()[s.id] ?? s.label) : s.label;
}

/** The web planner has PLAN and SETTINGS (its Settings page) only: the others need a vehicle or the
 *  PC. (The web demo has them all: its SIMULATE runs the pretend plane; REVIEW's log panels say
 *  "Not available in the web demo", shell/NotInDemo.tsx.) */
const BUILT_IN = PLANNER ? ALL_BUILT_IN.filter((s) => s.id === "plan" || s.id === "system") : ALL_BUILT_IN;

/** The built-in screens as they come (names, icons, order, all shown): the "MCS defaults" profile. */
export const defaultScreens = (): ScreenEntry[] => BUILT_IN.map((s) => ({ ...s }));

/** Templates a new screen can start from (the web planner has no DATA, SIMULATE or REVIEW). */
export const NEW_SCREEN_TEMPLATES = PLANNER ? TEMPLATES.filter((tp) => tp.id === "plan" || tp.id === "empty") : TEMPLATES;

/** Icons offered for workspace screens. */
export const SCREEN_ICONS = ["✈", "⌖", "◫", "▣", "◉", "★", "⚑", "⬡", "◆", "☀", "⚙", "⌂"];

const KEY = "screens.v1";

/** Screens that became part of another: LAYOUT's pages are on SETTINGS. Saved logic functions
 *  and MCS_START_SCREEN may still name them. */
const MERGED = new Map([["layout", "system"]]);

/** The screen an id means now. */
export const currentScreenId = (id: string) => MERGED.get(id) ?? id;

/** A saved screen list (this PC's or a profile's) without the merged screens. One that was shown
 *  shows the screen it is part of now, so its pages can't disappear with a hidden SYSTEM. */
export function withoutMergedScreens(list: ScreenEntry[]): ScreenEntry[] {
  const show = new Set(list.filter((s) => s && MERGED.has(s.id) && !s.hidden).map((s) => MERGED.get(s.id)));
  return list.filter((s) => !s || !MERGED.has(s.id)).map((s) => (s && show.has(s.id) && s.hidden ? { ...s, hidden: false } : s));
}

/**
 * The workspace id a screen's layout is saved under. DATA and PLAN keep the ids they had before
 * screens were configurable ("flightData", "plan") so existing layouts carry over.
 */
export const workspaceIdOf = (screenId: string) => (screenId === "data" ? "flightData" : screenId);

/** Built-in screens' former names: a screen still called that takes its current name (one the
 *  user chose stays). */
const OLD_LABELS: Record<string, string> = { data: "DATA", plan: "PLAN", sim: "SIMULATION" };
const savedLabel = (b: ScreenEntry, label: string | undefined) => (!label || label === OLD_LABELS[b.id] ? b.label : label);

/** SIMULATE used to come before REVIEW: a saved list that still has it just before REVIEW (where
 *  it was by default) gets it just after; one the user moved elsewhere keeps its order. */
function simAfterReview(list: ScreenEntry[]): ScreenEntry[] {
  const i = list.findIndex((s) => s?.id === "sim");
  if (i < 0 || list[i + 1]?.id !== "logReview") return list;
  const next = [...list];
  next.splice(i, 2, list[i + 1], list[i]);
  return next;
}

/** Saved list merged with the built-ins: built-ins missing from it (new in this version) are
 *  inserted after the built-in before them; unknown built-ins are dropped. */
function load(): ScreenEntry[] {
  const saved = getSetting<ScreenEntry[] | null>(KEY, null);
  if (!Array.isArray(saved)) return BUILT_IN.map((s) => ({ ...s }));
  const out: ScreenEntry[] = [];
  for (const s of simAfterReview(withoutMergedScreens(saved))) {
    if (!s || typeof s.id !== "string") continue;
    const b = BUILT_IN.find((x) => x.id === s.id);
    // Pages can't be renamed: always their current name.
    if (b)
      out.push({ ...b, label: b.kind === "page" ? b.label : savedLabel(b, s.label), icon: b.kind === "page" ? b.icon : s.icon || b.icon, hidden: !!s.hidden });
    else if (s.kind === "workspace" && !s.builtIn)
      out.push({ id: s.id, label: s.label || "SCREEN", icon: s.icon || "◫", kind: "workspace", template: s.template ?? "empty" });
  }
  BUILT_IN.forEach((b, i) => {
    if (out.some((s) => s.id === b.id)) return;
    const prev = BUILT_IN.slice(0, i)
      .reverse()
      .find((p) => out.some((s) => s.id === p.id));
    out.splice(prev ? out.findIndex((s) => s.id === prev.id) + 1 : 0, 0, { ...b });
  });
  return out;
}

export const screensStore = createStore<ScreenEntry[]>(load());
screensStore.subscribe(() => setSetting(KEY, screensStore.get()));

export const screenById = (id: string) => screensStore.get().find((s) => s.id === id);

/** A new screen id (also its workspace id; never one of the built-in ids). */
export const newScreenId = () => `s${Date.now().toString(36)}`;

/** Insert a screen after `afterId` (or at the end). */
export function insertScreen(entry: ScreenEntry, afterId?: string) {
  screensStore.update((list) => {
    const i = afterId ? list.findIndex((s) => s.id === afterId) : -1;
    const next = [...list];
    next.splice(i >= 0 ? i + 1 : next.length, 0, entry);
    return next;
  });
}

export function updateScreen(id: string, patch: Partial<Pick<ScreenEntry, "label" | "icon">>) {
  screensStore.update((list) => list.map((s) => (s.id === id ? { ...s, ...patch } : s)));
}

/** Move a screen to just before or after another (dragging in the top menu). */
export function moveScreenTo(id: string, targetId: string, after: boolean) {
  screensStore.update((list) => {
    const moving = list.find((s) => s.id === id);
    if (!moving || id === targetId) return list;
    const next = list.filter((s) => s.id !== id);
    const t = next.findIndex((s) => s.id === targetId);
    if (t < 0) return list;
    next.splice(after ? t + 1 : t, 0, moving);
    return next;
  });
}

/** RESET SCREENS: the built-in screens back to their defaults (shown, default names and icons, in
 *  their default order) ahead of the user's screens, which keep their order and are unchanged. */
export function resetBuiltInScreens() {
  const custom = screensStore.get().filter((s) => !s.builtIn);
  screensStore.set([...BUILT_IN.map((s) => ({ ...s })), ...custom]);
}

/** Hide a built-in screen from the top menu, or show it again. The last shown screen can't be
 *  hidden. */
export function setScreenHidden(id: string, hidden: boolean) {
  const list = screensStore.get();
  if (hidden && list.filter((s) => !s.hidden && s.id !== id).length === 0) return;
  screensStore.set(list.map((s) => (s.id === id && s.builtIn ? { ...s, hidden } : s)));
}

/** The screen to show instead of `id` (it is being hidden or deleted): its nearest shown
 *  neighbor, left first. */
export function neighborOf(id: string): string {
  const list = screensStore.get();
  const i = list.findIndex((s) => s.id === id);
  const shown = (s: ScreenEntry | undefined) => !!s && !s.hidden && s.id !== id;
  for (let d = 1; d < list.length; d++) {
    if (shown(list[i - d])) return list[i - d].id;
    if (shown(list[i + d])) return list[i + d].id;
  }
  return BUILT_IN[0].id;
}

/** Remove a user screen from the list (its layout is forgotten by the caller). */
export function removeScreen(id: string) {
  screensStore.update((list) => list.filter((s) => s.id !== id || s.builtIn));
}

/** A label not used by another screen: "NAME", "NAME 2", … */
export function uniqueLabel(base: string): string {
  const used = new Set(screensStore.get().map((s) => s.label.toUpperCase()));
  if (!used.has(base.toUpperCase())) return base;
  for (let n = 2; ; n++) if (!used.has(`${base} ${n}`.toUpperCase())) return `${base} ${n}`;
}
