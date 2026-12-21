// MCS color themes (SETTINGS > General > Theme). A theme is a set of values for the CSS variables in
// styles.css (:root), plus the light / dark scheme of native controls and the base text size.
// Built-in themes: "MCS Default" (the original colors) and "High Contrast (Sunlight)". The user
// can edit the colors live, save presets, and export / import a theme as a file.
//
// The theme is a <style> element setting the variables on :root, in the main window and in every
// pop-out window (dockview copies styles into a pop-out only when it opens, so open pop-outs are
// updated here too).
import { getSetting, setSetting } from "./settings";
import { createStore } from "./store";

export type ThemeVar =
  | "bg"
  | "bg-panel"
  | "bg-raised"
  | "bg-input"
  | "bg-bar"
  | "topbar-top"
  | "topbar-bottom"
  | "border"
  | "row-line"
  | "text"
  | "text-muted"
  | "accent"
  | "accent-dim"
  | "danger"
  | "danger-dim"
  | "danger-text"
  | "warn"
  | "mcs-accent"
  | "jump"
  | "loiter"
  | "survey"
  | "los-overlap"
  | "chip"
  | "led-off"
  | "connect-bg"
  | "disconnect-bg";

export interface Theme {
  name: string;
  /** Native controls (drop-down lists, scroll bars, date pickers) drawn light or dark. */
  scheme: "dark" | "light";
  /** Base text size in px (most text; some small labels keep their own size). */
  fontSize: number;
  colors: Record<ThemeVar, string>;
}

export const THEME_VARS: { key: ThemeVar; label: string; group: string; hint?: string }[] = [
  { key: "bg", label: "Window background", group: "Backgrounds" },
  { key: "bg-panel", label: "Panels", group: "Backgrounds" },
  { key: "bg-raised", label: "Buttons and controls", group: "Backgrounds" },
  { key: "bg-input", label: "Text boxes", group: "Backgrounds" },
  { key: "bg-bar", label: "Tab bars, table headers", group: "Backgrounds" },
  { key: "topbar-top", label: "Top menu (top)", group: "Backgrounds" },
  { key: "topbar-bottom", label: "Top menu (bottom)", group: "Backgrounds" },
  { key: "text", label: "Text", group: "Text and lines" },
  { key: "text-muted", label: "Secondary text", group: "Text and lines" },
  { key: "border", label: "Borders", group: "Text and lines" },
  { key: "row-line", label: "Row separators", group: "Text and lines" },
  { key: "accent", label: "Accent", group: "Highlights", hint: "Selected tabs, focused borders, OK / good states" },
  { key: "accent-dim", label: "Accent background", group: "Highlights", hint: "Primary and active buttons" },
  { key: "danger", label: "Danger", group: "Highlights", hint: "Errors, confirm-to-click buttons" },
  { key: "danger-dim", label: "Danger background", group: "Highlights", hint: "Disarm and other danger buttons" },
  { key: "danger-text", label: "Danger text", group: "Highlights", hint: "Red text on a control, e.g. a service set to Off" },
  { key: "warn", label: "Warning", group: "Highlights" },
  { key: "mcs-accent", label: "SETTINGS screen", group: "Highlights", hint: "Its color, apart from VEHICLE's (the accent)" },
  { key: "jump", label: "Mission jumps", group: "Highlights", hint: "DO_JUMP legs on the Mission Graph" },
  { key: "loiter", label: "Mission loiters", group: "Highlights", hint: "Loiter circles on the Mission Graph" },
  { key: "survey", label: "Survey areas", group: "Highlights", hint: "MISSION's Survey mode: the surveys in the mission (list dot, pattern buttons)" },
  {
    key: "los-overlap",
    label: "Antenna LOS overlap",
    group: "Highlights",
    hint: "The mission path where two or more ground stations see the vehicle (Antenna LOS, a map in 3D)",
  },
  { key: "chip", label: "Badges", group: "Highlights", hint: "Small status badges" },
  { key: "led-off", label: "Lights off", group: "Highlights", hint: "Indicator lights that are off" },
  { key: "connect-bg", label: "Connect button", group: "Highlights", hint: "The CONNECT button (not connected)" },
  { key: "disconnect-bg", label: "Disconnect button", group: "Highlights", hint: "The DISCONNECT button (connected)" },
];

/** The original MCS colors (the stylesheet's own defaults). */
export const DEFAULT_THEME: Theme = {
  name: "MCS Default",
  scheme: "dark",
  fontSize: 13,
  colors: {
    bg: "#1e2022",
    "bg-panel": "#26292c",
    "bg-raised": "#30343a",
    "bg-input": "#1a1c1e",
    "bg-bar": "#1b1d20",
    "topbar-top": "#2c3034",
    "topbar-bottom": "#212427",
    border: "#3c4148",
    "row-line": "#2c3034",
    text: "#e4e6e8",
    "text-muted": "#9aa0a6",
    accent: "#8cc63f",
    "accent-dim": "#5d8a26",
    danger: "#e04040",
    "danger-dim": "#6a2020",
    // Danger lightened to read on the controls' background (the confirm buttons' border red).
    "danger-text": "#ff8080",
    warn: "#f0b030",
    "mcs-accent": "#5fb0f0",
    jump: "#ff9f43",
    loiter: "#e879f9",
    survey: "#ff9f43",
    "los-overlap": "#9b5cff",
    chip: "#34383e",
    "led-off": "#4a4f56",
    "connect-bg": "#3a2020",
    "disconnect-bg": "#2b3a1c",
  },
};

/** For a laptop outdoors in bright sun: black on white (a dark screen mostly shows reflections),
 *  strong borders, darker accent colors that stay readable on white, slightly larger text. */
export const SUNLIGHT_THEME: Theme = {
  name: "High Contrast (Sunlight)",
  scheme: "light",
  fontSize: 14,
  colors: {
    bg: "#d9d9d9",
    "bg-panel": "#ffffff",
    "bg-raised": "#ececec",
    "bg-input": "#ffffff",
    "bg-bar": "#c4c4c4",
    "topbar-top": "#ffffff",
    "topbar-bottom": "#d0d0d0",
    border: "#1a1a1a",
    "row-line": "#8c8c8c",
    text: "#000000",
    "text-muted": "#2a2a2a",
    accent: "#006b00",
    "accent-dim": "#9fe39a",
    danger: "#c00000",
    "danger-dim": "#ffb0b0",
    "danger-text": "#c00000",
    warn: "#8f5300",
    "mcs-accent": "#00529b",
    jump: "#b34d00",
    loiter: "#a21caf",
    survey: "#b34d00",
    "los-overlap": "#6d28d9",
    chip: "#c8c8c8",
    "led-off": "#7a7a7a",
    "connect-bg": "#ffcccc",
    "disconnect-bg": "#c4ecbf",
  },
};

export const BUILTIN_THEMES: Theme[] = [DEFAULT_THEME, SUNLIGHT_THEME];

const CURRENT_KEY = "theme.current.v1";
const PRESETS_KEY = "theme.presets.v1";

const HEX = /^#[0-9a-f]{6}$/i;

/** A complete, valid theme from anything. Missing / bad colors (e.g. a color added to MCS after
 *  the theme was saved) come from the built-in theme of the same name, else from the built-in of
 *  the same light / dark scheme, so a saved light theme never gets dark gaps. */
export function cleanTheme(t: Partial<Theme> | null | undefined): Theme {
  const base = BUILTIN_THEMES.find((b) => b.name === t?.name) ?? (t?.scheme === "light" ? SUNLIGHT_THEME : DEFAULT_THEME);
  const colors = { ...base.colors };
  for (const v of THEME_VARS) {
    const c = t?.colors?.[v.key];
    if (typeof c === "string" && HEX.test(c.trim())) colors[v.key] = c.trim().toLowerCase();
  }
  const size = Number(t?.fontSize);
  return {
    name: typeof t?.name === "string" && t.name.trim() ? t.name.trim().slice(0, 60) : "Custom",
    scheme: t?.scheme === "light" ? "light" : "dark",
    fontSize: Number.isFinite(size) ? Math.max(11, Math.min(18, Math.round(size))) : base.fontSize,
    colors,
  };
}

export const sameColors = (a: Theme, b: Theme) =>
  a.scheme === b.scheme && a.fontSize === b.fontSize && THEME_VARS.every((v) => a.colors[v.key] === b.colors[v.key]);

/** The theme in use (edited live on SETTINGS > General). */
export const themeStore = createStore<Theme>(cleanTheme(getSetting<Partial<Theme> | null>(CURRENT_KEY, DEFAULT_THEME)));
/** The user's saved presets (built-ins aren't stored). */
export const themePresetsStore = createStore<Theme[]>((getSetting<Partial<Theme>[]>(PRESETS_KEY, []) ?? []).map(cleanTheme));

export function setTheme(t: Theme) {
  const clean = cleanTheme(t);
  themeStore.set(clean);
  setSetting(CURRENT_KEY, clean);
  applyThemeEverywhere();
}

export function allPresets(): Theme[] {
  return [...BUILTIN_THEMES, ...themePresetsStore.get()];
}

export const isBuiltin = (name: string) => BUILTIN_THEMES.some((b) => b.name.toLowerCase() === name.trim().toLowerCase());

/** Save the current colors as a preset called `name` (replaces a saved preset of that name). */
export function savePreset(name: string): Theme {
  const n = name.trim();
  if (!n) throw new Error("Give the preset a name.");
  if (isBuiltin(n)) throw new Error(`"${n}" is a built-in theme: choose another name.`);
  const preset = cleanTheme({ ...themeStore.get(), name: n });
  const rest = themePresetsStore.get().filter((p) => p.name.toLowerCase() !== n.toLowerCase());
  const list = [...rest, preset];
  themePresetsStore.set(list);
  setSetting(PRESETS_KEY, list);
  setTheme(preset); // the theme in use is now that preset
  return preset;
}

export function deletePreset(name: string) {
  const list = themePresetsStore.get().filter((p) => p.name !== name);
  themePresetsStore.set(list);
  setSetting(PRESETS_KEY, list);
}

// ------------------------------------------------------------------ files

const FILE_FORMAT = "mcs-theme";

export function themeToText(t: Theme = themeStore.get()): string {
  return JSON.stringify({ format: FILE_FORMAT, version: 1, theme: cleanTheme(t) }, null, 2);
}

/** A theme from a file's text (throws when it isn't one). */
export function themeFromText(text: string): Theme {
  let d: { format?: string; theme?: Partial<Theme> };
  try {
    d = JSON.parse(text);
  } catch {
    throw new Error("this isn't an MCS theme file");
  }
  if (d.format !== FILE_FORMAT || !d.theme || typeof d.theme !== "object") throw new Error("this isn't an MCS theme file");
  return cleanTheme(d.theme);
}

// ------------------------------------------------------------------ applying it

/** A `#rrggbb` color as rgba with this opacity. */
export function tint(hex: string, alpha: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/** Opacity of the --accent-tint, --warn-tint and --danger-tint fallbacks (styles.css :root). */
export const TINT_ALPHA = 0.18;

export function cssText(t: Theme): string {
  const vars = THEME_VARS.map((v) => `--${v.key}: ${t.colors[v.key]};`).join(" ");
  // Faint hover highlight: white on a dark theme, black on a light one.
  const hover = t.scheme === "light" ? "rgba(0,0,0,0.07)" : "rgba(255,255,255,0.05)";
  // Only for a WebView2 too old for color mixes (styles.css :root says where they are used).
  const tints = (["accent", "warn", "danger"] as const).map((k) => `--${k}-tint: ${tint(t.colors[k], TINT_ALPHA)};`).join(" ");
  // html:root (more specific than the stylesheet's :root) so the theme wins wherever it's inserted.
  return `html:root { ${vars} ${tints} --hover: ${hover}; --font-size: ${t.fontSize}px; color-scheme: ${t.scheme}; }`;
}

const STYLE_ID = "mcs-theme";
const windows = new Set<Window>();

function applyTo(doc: Document, css: string) {
  let el = doc.getElementById(STYLE_ID) as HTMLStyleElement | null;
  if (!el) {
    el = doc.createElement("style");
    el.id = STYLE_ID;
    doc.head.appendChild(el);
  }
  if (el.textContent !== css) el.textContent = css;
}

function applyThemeEverywhere() {
  const css = cssText(themeStore.get());
  applyTo(document, css);
  for (const w of windows) {
    if (w.closed) windows.delete(w);
    else applyTo(w.document, css);
  }
}

/** Apply the saved theme (main.tsx, before the UI renders, so it doesn't flash). */
export function startTheme() {
  applyThemeEverywhere();
}

/** A new pop-out window: give it the theme and keep it updated (windowing.ts). */
export function themeWindow(win: Window) {
  windows.add(win);
  applyTo(win.document, cssText(themeStore.get()));
  win.addEventListener("unload", () => windows.delete(win));
}
