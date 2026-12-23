---
name: mcs-i18n
description: "Use when writing or changing any text the UI shows (labels, buttons, tooltips, toasts, errors, spoken alerts), adding a language, editing src/locales, or laying out UI that must work right to left (Hebrew)."
---

# Translations (Lingui)

Setup: `lingui.config.ts`, `src/core/i18n.ts` (languages, loading, direction), SETTINGS >
General > Language. English in the code is the message; `src/locales/<locale>/` holds
the translations (es, he, zh-Hans, pt-BR, uk, ja, de; `pseudo` is generated, dev builds only).

## Every string the user reads is a message
- JSX text: `<Trans>Write Params</Trans>` (`import { Trans } from "@lingui/react/macro"`). Markup
  and values stay inside one message: `<Trans>Saved to <b>{path}</b></Trans>`.
- Any other string (attributes, toasts, errors, `ConfirmButton` labels, options):
  `` t`Disconnect` `` (`import { t } from "@lingui/core/macro"`), in components too: the whole
  UI is drawn again on a language change (main.tsx `LocaleRoot`), so no `useLingui` is needed.
- Never `t` at module top level (it runs once, in English). A module-level table: make the field a
  getter (`` get label() { return t`Speed`; } ``), or `` msg`…` `` and `i18n._(d)` where shown.
- One message per sentence; never build one from pieces or put a variable word in one. Values are
  plain variables, named for the translator: `` t`Connected to ${port}` `` (a const first, not
  `${v.port.name}`, which becomes `{0}`).
- A local named `t` (a time, a tile count) hides the macro: rename it (`npx tsc` finds most).
- Counts: `plural(n, { one: "# waypoint", other: "# waypoints" })` (core macro) or `<Plural>`,
  never `n === 1 ? "" : "s"`.
- A short or ambiguous word gets a comment or context: `t({ message: "Land", context: "flight mode
  action" })`, `<Trans comment="…">`.

## Not translated
Log lines (`console.*`, `log::…!`, `systemLogWrite`, the report in `mcs-logging`; the Messages
tab's `logMessage` lines are UI text: translated); Rust's
messages; what is stored, compared or sent (setting keys and values, ids, file contents, plan
fields, test ids); the vehicle's and ArduPilot's text (parameter names and docs, flight mode
names, MAVLink names, STATUSTEXT, mission command names); names (MCS, ArduPilot, Mission
Planner, SITL, Google, Bing, Windows); unit symbols (m, m/s, ft, kn); keyboard keys. A built-in
name the user can rename (a theme, a preset) is stored as English: translate where shown only.

## Catalogs
- One `.po` per folder of `src/` and per panel folder (`panels/plan.po`), listed by
  `scripts/lib/i18n-catalogs.mjs`. A message used in two folders is in both, the same.
- `npm run i18n:extract` (not `lingui extract`: it keeps moved translations) after changing
  messages or moving a source; commit the catalogs with the code.
- `npm run check:i18n` (in `npm run check`) fails when a catalog is out of date or two differ
  on a message.
- Merging main into a branch with `messages.po` files: keep them, then extract.
- Translate new messages in each catalog when you can. One left empty (`msgstr ""`) is shown in
  English and fails no PR or nightly. `npm run i18n:missing` lists them, as does CI's Translations job
  (check.yml). A release needs them all: `npm run check:i18n:release`, in release.yml's preflight.
- A new language: `locales` in `lingui.config.ts`, `LANGUAGES`, `resolveLocale` and
  `loadCatalog` in `src/core/i18n.ts`, its `src/locales/<locale>/index.ts`, the locale lists in
  `scripts/i18n-missing.mjs` and `e2e/tests/smoke.spec.ts`.
- Tests run in English; assert English text as before.

## Right to left
Hebrew sets `dir="rtl"` on each window's `<html>` (`applyDirection`, pop-outs via
`localizeWindow`). CSS uses logical properties (`margin-inline-start`, `inset-inline-end`,
`text-align: start`, `border-inline-start`), not left / right, for the UI's chrome. Maps, the
HUD, graphs, canvases, numbers, positions and code stay left to right: `.ltr` (styles.css) or
`dir="ltr"` on the element.
