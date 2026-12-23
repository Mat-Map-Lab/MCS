---
name: mcs-startup
description: "Use when a change touches what runs while MCS starts: Tauri setup or window creation in src-tauri/src/lib.rs, main.tsx, App / Workspace mounting, anything imported by the first screen, a new dependency or large module, or when check:bundle / check:startup fails."
---

# Keeping startup fast

MCS shows its window about 0.5 s after launch and the first screen's first frame about 0.75 s
after it (release build, warm; most of the rest is WebView2 starting). It must stay that way.
Budgets: `scripts/startup-budget.json`.

## The checks
- `npm run check:bundle` (part of `npm run check`): the JS and CSS loaded before the first render
  (the entry chunk, its static imports, their CSS; not `import()` chunks or workers) stay in
  budget. Bytes are the same on every PC.
- `npm run analyze`: opens a tree of which file loads which, with a treemap of what is in
  each (`-- --mode web` or `demo` for the web builds). Use it to find what made `check:bundle` grow.
  `npm run analyze:exe` does it for all of mcs.exe: Rust crates and functions, UI, data (Windows; a release build).
- `npm run check:startup`: launches the release exe 11 times (`npx tauri build --no-bundle`
  first) and checks the timing budget: window shown, first frame (warm median, cold). Run it
  after a change to the startup path and before a release. It is machine-dependent: compare
  with a run of `main` on the same PC when it fails by a little. When the first screen shows a
  map, startup ends at `ui:map-ready` (its code loads after the first frame): budgeted too.
- The timeline (`node scripts/startup-bench/run.mjs`) shows where time goes, step by step:
  Rust marks in `src-tauri/src/startup.rs` (`startup::mark`), UI marks in `src/core/startup.ts`
  (`startupMark`). Add a mark for a new startup step.

## Rules for the startup path
- Tauri `setup` creates the window first and does nothing slow before it returns: no network,
  no waiting on a vehicle, no large file reads. Slow work goes to a thread or happens on demand.
- The UI renders without waiting for Rust. The data folder (`applyDataDir`, capped at 2 s) is the
  one exception, because maps must not load tiles from the wrong folder.
- Code for what the first screen doesn't show (other screens, dialogs, editors, big libraries
  used only there) is loaded with `import()` when first needed, not imported at the top.
- Panel modules: a new one is a `lazyModule` in `src/panels/registry.ts` unless it is small and
  on DATA by default. Everything loaded with `import()` goes through `lazyRetry` (`src/core/lazyRetry.ts`), which loads it all once startup is over (`preloadAll`). The maps are
  lazy (MapLibre is about 1 MB): a module that imports a map file or `maplibre-gl` values is lazy.
- A new dependency: check its size (`npm run check:bundle` prints the total) before adopting it.
- Raising a budget is allowed when a change is worth it: in the same change, with the reason in
  the commit message. Lowering it after a saving keeps the headroom honest.
