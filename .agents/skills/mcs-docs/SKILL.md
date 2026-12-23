---
name: mcs-docs
description: "Use when writing or changing the website or its user guide (site/): a guide page, its pictures, the site/shots scripts that take them, the sidebar, or when a UI change makes a guide page or picture wrong."
---

# The website and user guide

VitePress in `site/`, with its own `package.json`. A push to main that changes `site/` publishes
at once (`.github/workflows/pages.yml`), while the app reaches users with a release: don't merge
steps that a user's build can't do yet, or that a known bug breaks.

## A page
- `site/docs/guide/<page>.md`, a `description` in its front matter, and a line in the sidebar
  (`site/docs/.vitepress/config.mts`). One topic a page: surveys and the 3D view are two pages.
- Written for someone who flies, not a developer: what it's for, then numbered steps. Short
  sentences, American English.
- Screens, buttons and fields are named exactly as MCS shows them, in **bold** (screens in
  capitals: FLIGHT, MISSION). Check them in the running app or the code, not from memory.
- ArduPilot behavior comes from its docs, with a link (`mcs-features`). Safety steps first:
  props off, what can move, what can't be undone.
- A tip that works around a bug names its issue in an HTML comment, so it goes when the bug does.

## Pictures
- Of the full desktop release build, never the web demo or `tauri dev`; open map sources only.
- Every picture comes from a script in `site/shots/`, never a hand-made screenshot.
- **Nothing private.** Look at every picture for user names, computer names, network addresses and
  real places. `run.mjs` refuses names in the window's text, but can't read the HUD (a canvas),
  where SITL's message shows the computer name for a few seconds after connecting.

### Take them
From the repo root, with a scratch folder that has no name of yours in it (MCS shows its path):
```sh
npx tauri build --no-bundle      # once, and after any UI change; also fetches SITL's files
D='C:\Users\Public\mcs-docs\slot1'
node site/shots/app.mjs start 1 "$D" plane                  # or copter, none
node site/shots/run.mjs --reset 1 site/shots/<page>.mjs     # --reset: MCS's default settings
node site/shots/app.mjs stop 1 "$D"
```
- The top of each script says which vehicle it needs and any extra step. Start again before each
  script: many end in the air or disconnected. Slots 1-9 run side by side, except scripts that use
  a fixed port (`simulator.mjs`, `connections.mjs`): one copy of each at a time.
- On failure `run.mjs` prints the error and the path of a picture of the window. `SHOTS_PNG=<folder>`
  keeps PNGs.
- Stop only your slots, then delete your scratch folder.

### Write one
- `site/shots/<page>.mjs` exports one function, `async ({ mcs, page, pic, expect })`; a header
  comment names its guide page, vehicle and extra steps. The tour's is `overview.mjs`.
- `pic(what, "<page>/<name>")` writes `images/<page>/<name>.webp`. The page shows it with alt text
  that says what it shows. No script leaves pictures that no page uses.
- Wait for state with `expect` or `mcs` (`drive-mcs`), not a sleep. The slot is
  `mcs.cdpPort - 9340`: never a fixed number.
- Reuse helpers: `flight.mjs` (`ready`, `takeOff`, `setMode`), `simulator.mjs` (`pickFile`),
  `maps.mjs` (`flying`, `clipOf`).
- Fly at Meigs Field, Chicago; pretend servers on 127.0.0.1 only.

## Before pushing
- `npm run dev` in `site/` shows pages as you write. Neither it nor a local build proves the
  commit is whole: they read files git ignores. The root `.gitignore` has broad names (`logs`,
  `dist`), which hid the Logs page's pictures until CI failed. This must list no guide file:
  `git status --short --ignored site/docs/guide`. If it does, add an exception to `.gitignore`.
- `npm run build` in `site/` fails on a missing picture or a dead page link, not on a wrong
  `#section`: check those yourself.
- The PR has before / after screenshots. Only `site/` or skills changed: CI skips the app.
