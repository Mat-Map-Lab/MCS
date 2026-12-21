// Theme names are a stored and shared format: theme files users exported, the theme saved in
// settings, the stylesheet's CSS variables, and `theme.colors` sent to plugin pages
// (docs/plugins.md). Never rename or respell one; a new color is added beside the others.
import fs from "node:fs";
import { describe, expect, it } from "vitest";
import { SUNLIGHT_THEME, THEME_VARS, themeFromText, themeToText } from "./theme";

const NAMES = [
  "bg",
  "bg-panel",
  "bg-raised",
  "bg-input",
  "bg-bar",
  "topbar-top",
  "topbar-bottom",
  "text",
  "text-muted",
  "border",
  "row-line",
  "accent",
  "accent-dim",
  "danger",
  "danger-dim",
  "danger-text",
  "warn",
  "mcs-accent",
  "jump",
  "loiter",
  "survey",
  "los-overlap",
  "chip",
  "led-off",
  "connect-bg",
  "disconnect-bg",
];

/** A theme file as MCS wrote it (format version 1): every color, none at its default. */
const V1_FILE = `{
  "format": "mcs-theme",
  "version": 1,
  "theme": {
    "name": "Field",
    "scheme": "light",
    "fontSize": 15,
    "colors": {
      "bg": "#010101", "bg-panel": "#020202", "bg-raised": "#030303", "bg-input": "#040404", "bg-bar": "#050505",
      "topbar-top": "#060606", "topbar-bottom": "#070707", "text": "#080808", "text-muted": "#090909",
      "border": "#0a0a0a", "row-line": "#0b0b0b", "accent": "#0c0c0c", "accent-dim": "#0d0d0d", "danger": "#0e0e0e",
      "danger-dim": "#0f0f0f", "warn": "#101010", "chip": "#111111", "led-off": "#121212", "connect-bg": "#131313",
      "disconnect-bg": "#141414"
    }
  }
}`;

describe("theme names never change", () => {
  it("the colors a theme holds keep their names", () => {
    expect(THEME_VARS.map((v) => v.key)).toEqual(NAMES);
  });

  it("every theme color is a CSS variable of the stylesheet", () => {
    const css = fs.readFileSync("src/styles.css", "utf8");
    const root = css.match(/:root\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(NAMES.filter((n) => !new RegExp(`--${n}\\s*:`).test(root))).toEqual([]);
  });

  it("a version 1 theme file reads with every color, and writes back the same", () => {
    const t = themeFromText(V1_FILE);
    expect(t).toMatchObject({ name: "Field", scheme: "light", fontSize: 15 });
    // Colors added since the file was written ("jump", "loiter", "survey", "danger-text", "mcs-accent", "los-overlap") come from the built-in of its scheme.
    const added = {
      jump: SUNLIGHT_THEME.colors.jump,
      loiter: SUNLIGHT_THEME.colors.loiter,
      survey: SUNLIGHT_THEME.colors.survey,
      "danger-text": SUNLIGHT_THEME.colors["danger-text"],
      "mcs-accent": SUNLIGHT_THEME.colors["mcs-accent"],
      "los-overlap": SUNLIGHT_THEME.colors["los-overlap"],
    };
    expect(t.colors).toEqual({ ...JSON.parse(V1_FILE).theme.colors, ...added });
    const file = JSON.parse(V1_FILE);
    expect(JSON.parse(themeToText(t))).toEqual({ ...file, theme: { ...file.theme, colors: { ...file.theme.colors, ...added } } });
  });
});
