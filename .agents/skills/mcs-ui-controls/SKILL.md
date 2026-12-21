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
  progress is shown inside the button (MissionButtons `progressFill`), not beside it.
- **Right-click menus** are one component, `shell/ContextMenu.tsx`: `ContextMenu` (on the body of
  its window, closes on Escape / a press elsewhere / its `container` hidden, kept on screen, arrow
  keys), `MenuItem` entries (a risky one: `ConfirmButton role="menuitem"`), `SubMenu` (▸ flyout).
  Never a hand-made `.context-menu`.
- **Confirmations (user choice per button):** every risky button is a `ConfirmButton` with a
  `confirmId` registered in `CONFIRMABLE` (`shell/confirmStyles.ts`, setting `confirm.styles.v1`):
  "Click twice" (default), "Click, then hold" (default for safing the servos, 3 s), "Confirm
  window" (plain-DOM modal, works in pop-outs) or "No confirmation"; SETTINGS > Confirmations lists
  them with "Try it". Each also has "Allow while armed" (`allowArmed`, on by default; not for Arm
  / Disarm / DISCONNECT; user buttons keep it in Rust `LogicControl.allow_armed`): off, it works only while
  disarmed, checked again just before it runs. "Ask only while armed" (`onlyArmed`): only where the default sets it
  (DISCONNECT). A one-vehicle button passes `armed={v.armed}`.
- **Units (user requirement):** everything internal is SI (telemetry, plans, files, all sent to
  the vehicle). Convert only where a value is shown or typed in, via `core/units.ts` (`useUnits`,
  `convert`/`toSI`, `formatQ`, `decimalsFor`; SETTINGS > General, `units.v2`; typed-in values:
  `shell/UnitInput`). Mission length/speed columns: `FIELD_QUANTITY` (catalog.ts; negative speed
  = "no change", never converted). Raw P1-P4 and **parameters are never converted**. Positions:
  `core/coords.ts` (`formatPosition`, `parsePosition`; degrees, DMS, UTM or MGRS,
  `coords.format.v1`); stored positions stay degrees.
- **Themes** (`core/theme.ts`, SETTINGS > General > Theme): a theme = values for the CSS variables
  in `styles.css` :root, written into the main window and every pop-out (`themeWindow`).
  **New UI colors use the theme variables** (or `color-mix` of them), not fixed hex, unless the
  element sets both its background and its text (badges, map markers, toasts). A new variable:
  `:root`, `ThemeVar` / `THEME_VARS` and both built-ins ("MCS Default", "High Contrast").
- **What the user just did is a toast (user requirement):** done, refused or failed goes through
  `toast(text, { severity, doc })` (`shell/toast.ts`; `doc`: the clicked element's
  `ownerDocument`, for pop-outs). Never a line that appears in the layout and pushes things
  around, nor a hand-made `.toast`. Form validation stays next to its field; a lasting state
  (offline, locked by policy) stays inline.
- `getSetting(key, fallback)` caches the first fallback it is given as the value; to know whether
  the user really saved a setting use `isSettingSaved(key)`.
- **A new setting must be placed in UI profiles:** in a `CATEGORIES` entry, `PANEL_SETTING_KEYS`
  or `NOT_IN_PROFILES` (`profiles/profile.ts`; `profile.test.ts` scans the code and fails
  otherwise). See "UI profiles" in `.agents/skills/mcs-hud-layout/SKILL.md`.
