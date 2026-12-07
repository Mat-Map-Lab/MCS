---
name: mcs-ui-controls
description: "Use when adding or changing a button (especially a risky one), a confirmation, a color or theme variable, a typed-in or displayed quantity (speed, altitude, distance), or a UI setting."
---

# Buttons, confirmations, units and themes

User requirements that apply to every panel.

- **Buttons never change size when clicked (user requirement):** a button that grows wraps to the
  next row and moves away from the cursor. `ConfirmButton` reserves room for its confirm label
  (`.confirm-stack`; `keepSize={false}` only for ✕ icons at a row end and full-width menu items);
  a label with a changing count reserves its widest text (`.size-stack`, e.g. Write Params);
  progress is shown inside the button (MissionButtons `progressFill`), not as text beside it.
- **Confirmations (user choice per button):** every risky button is a `ConfirmButton` with a
  `confirmId` registered in `CONFIRMABLE` (`shell/confirmStyles.ts`, setting `confirm.styles.v1`):
  styles "Click twice" (default), "Click, then hold" (hold time; a double click or a bouncing mouse
  can't trigger it; default for safing the servos, 3 s), "Confirm window" (plain-DOM modal, works in
  pop-outs; Confirm enabled after 400 ms) and "No confirmation". LAYOUT > Confirmations lists them
  all with a "Try it" button. A new risky button: add a `CONFIRMABLE` entry and pass its id.
  Each row also has "Allow while armed" (`allowArmed`, checked by default; none for Arm / Disarm,
  `alwaysAllowArmed`; the user's buttons keep it in Rust `LogicControl.allow_armed`). Unchecked,
  `ConfirmButton` works only while disarmed, checked again just before it runs. A button that acts
  on one vehicle passes `armed={v.armed}`; otherwise any vehicle on the link counts.
- **Units (user requirement):** everything internal is SI (telemetry, plan documents, files, and
  everything sent to the vehicle). Convert only where a value is shown or typed in, via
  `core/units.ts` (`useUnits`/`getUnits`, `convert`/`toSI`, `formatQ`, `decimalsFor`; per-quantity
  choice on CONFIG > System, setting `units.v2`). Quantities: speed, alt, dist (ground distances),
  short (radii / crosstrack), vspeed. Mission columns that hold lengths/speeds are listed in
  `FIELD_QUANTITY` (catalog.ts; negative speed = "no change" flag, never converted); Raw P1-P4
  and **parameters are never converted**. Typed-in values: `shell/UnitInput`.
  Positions are shown with `core/coords.ts` (`formatPosition`, `useCoordFormat`; decimal degrees,
  degrees-minutes-seconds, UTM or MGRS, setting `coords.format.v1`, same System section; the mission table then has one
  `pos` column for Lat / Lon; right-clicking a position cell enters or copies it in any format,
  `parsePosition`); stored positions stay degrees.
- **Themes (CONFIG > System > Theme, `core/theme.ts`, `config/ThemeSettings.tsx`):** a theme = values
  for the CSS variables in `styles.css` :root (+ light / dark `color-scheme`, base text size),
  written as a `<style id="mcs-theme">` in the main window and in every pop-out (`themeWindow`,
  kept updated). Built-ins: "MCS Default" (= the stylesheet's own values) and "High Contrast
  (Sunlight)"; user presets `theme.presets.v1`, current `theme.current.v1`; export / import
  `.mcstheme` (`{ format: "mcs-theme" }`). **New UI colors must use the theme variables** (or
  `color-mix` of them), not fixed hex, unless the element sets both its background and its text
  (badges, map markers, toasts). Adding a variable: add it to `:root`, `ThemeVar` / `THEME_VARS`
  and both built-ins (saved themes missing it take it from their built-in / scheme: `cleanTheme`).
- **Messages about what the user just did are toasts (user requirement):** done, refused or
  failed (export / import results, "that conflicts with the locks", a write that failed) go
  through `toast(text, { severity, doc })` (`shell/toast.ts`: info / warn / bad, stacked over the
  bottom of the window, fade on their own, hover holds, click closes, a repeat restarts the
  time). Never a line or bar that appears in the layout and pushes things around, or a
  hand-made `.toast` div. `doc`: the clicked element's `ownerDocument` (pop-outs); without it the
  window the user last worked in. A message about a field being filled in (a form's validation)
  stays next to that field; a state that lasts (offline, locked by policy) stays inline.
- `getSetting(key, fallback)` caches the first fallback it is given as the value; to know whether
  the user really saved a setting use `isSettingSaved(key)`.
- **A new setting must be placed in UI profiles:** in a `CATEGORIES` entry, `PANEL_SETTING_KEYS`
  or `NOT_IN_PROFILES` (`profiles/profile.ts`; `profile.test.ts` scans the code and fails
  otherwise). See "UI profiles" in `.agents/skills/mcs-hud-layout/SKILL.md`.
