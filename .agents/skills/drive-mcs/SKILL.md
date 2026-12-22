---
name: drive-mcs
description: Launch MCS (the Tauri desktop app) and drive it from a script with the e2e driver (Playwright over CDP) - click through the UI, read state, take screenshots of the main window and pop-out windows. Use to check a UI change in the real app or to make screenshots (e.g. for a PR) and attach them to the PR.
---

# Driving MCS

MCS's UI runs in WebView2 (Chromium). Started with a debug port, every MCS window is a Chrome
DevTools Protocol (CDP) target, and Playwright attaches to it (no browser download). Scripts use
the end-to-end tests' driver (`e2e/README.md`): the page object `e2e/driver/mcs.ts`, which waits
on MCS's readiness markers, never on a sleep. Run everything from Git Bash; prepend
`$HOME/.cargo/bin` and `/c/Program Files/nodejs` to PATH.

## 1. Launch (throwaway profile + debug port)

Always give WebView2 its own profile folder in the scratchpad. MCS keeps every setting
(screens, layouts, units…) in the WebView's localStorage: with the user's real profile, driving
the app would change their setup. Logic functions are saved by Rust outside the profile: give them
a scratch file too (`MCS_LOGIC_FILE`), or the run edits the user's own functions; the same for
the plan (`MCS_PLAN_FILE`, else the run changes the plan the user left), the data folder
(`MCS_DATA_DIR`: tile cache, terrain) and telemetry logs (`MCS_TLOG_DIR`). `launch.mjs` sets them all.

```sh
S="<scratchpad, Windows path>\\mcs"                # e.g. C:\Users\…\scratchpad\mcs
# optional: a fake ArduPlane flying circles (Mission Planner often holds 14550). From the repo root:
# build it first (foreground): a cargo build running while the app launches makes the Tauri CLI
# panic. Then run it as a background task. LNK1104 here = one is already running: use that one.
cargo build -q -p mcs-vehicle --example sim_vehicle
MCS_SIM_TARGET=127.0.0.1:14560 MCS_SIM_ARMED=1 cargo run -q -p mcs-vehicle --example sim_vehicle
# the app (foreground, from the repo root): returns once the window has rendered, leaves it running
MCS_AUTOCONNECT=udp:14560 node .agents/skills/drive-mcs/launch.mjs "$S"
```

`launch.mjs` (the command line of `e2e/driver/launch.ts`) runs `tauri dev` with the profile
(`$S\wv2`), the logic file (`$S\logic.json`) and the debug port 9334, logs to `$S\mcs.log`, and
exits 0 with `READY in … s`. **MCS starts in about a second:** once `mcs.exe` runs, the launcher
gives the window 15 s, and stops after 20 s with no output, 180 s of silent compiling, or the
first compile error, a locked exe, or a busy port. On failure it prints `FAILED: <why>` and the
log tail, and stops what it started. Read that message and fix the cause: don't retry the same
command, and don't wait on the app with your own loop. An up-to-date build is ready in ~7 s; only
a cold build takes minutes. Stop it with `node .agents/skills/drive-mcs/launch.mjs --stop "$S"`
(launching again with the same `$S` restarts it).

**Background launch (opt-in, for now):** `launch.mjs --background "$S"` opens the window
1600 × 900 behind every other window; it never takes the focus (no console window either) and
keeps its full frame rate while covered, so the user keeps working undisturbed. Use it only when
the user asks: "test in the background", "background testing", "don't steal my mouse / focus",
or a standing instruction (CLAUDE.md, memory). Otherwise launch as above. Scripts never move the
real cursor (CDP input goes to the page), but the map's edge wrap does (`move_cursor_by`): keep
drags more than 2 px inside the map.

`launch.mjs --exe <mcs.exe> "$S"` starts a release build instead (an install, or the portable
zip unpacked), isolated the same way; check a CSP or packaging change there.

`MCS_START_SCREEN=data|plan|sim` picks the opening screen. Windows Firewall may ask once for a
new exe (Cancel is fine: everything here is on 127.0.0.1).

**The user's own session:** a plain `npm run tauri dev` opens debug port 9333 (`src-tauri/src/main.rs`;
release builds never do). To look at what the user sees in it, run scripts with
`MCS_CDP_PORT=9333`, without `--reset`. It is their real profile: read and screenshot freely, but
change settings or data there only when they ask. Your own instances keep 9334.

## 2. Drive it from a script

```sh
node e2e/drive.ts --reset e2e/scripts/example.mjs "$S\\shots"   # --reset: MCS's defaults first
node e2e/drive.ts --trace "$S\\run.zip" my-script.mjs            # every step kept: npx playwright show-trace
```

A script exports one function; `e2e/scripts/example.mjs` is a complete one (copy it to the
scratchpad):

```js
export default async ({ mcs, page, shot, expect, args }) => {
  await mcs.screen("data");                            // shown, laid out, code loaded, maps drawn
  await shot(page, `${args[0]}/flight.png`);
  const menu = await mcs.windowMenu("Quick");          // the ▾ menu of the group holding Quick
  await menu.getByRole("menuitem", { name: "Pop out" }).click();
};
```

- `mcs` (`e2e/driver/mcs.ts`): `screen(id)`, `ready(id)`, `mapsDrawn(id)`, `tab(title)`,
  `group(title)`, `panelTitles(id)`, `windowMenu(title)`, `tabMenu(title)`, `closeMenu()`,
  `popOut(title)` (returns the window's page), `settingsPage(name)`, `setLanguage(locale)`,
  `reset()`. Anything else: Playwright locators on `mcs.page` (`getByRole`, `getByText`,
  `locator`), which wait until the element is visible, enabled and still before acting, and
  send real mouse events (right-click: `click({ button: "right" })`; drag: `dragTo`; hover:
  `hover()`). A two-click confirm button: `mcs.confirmTwice("Arm")` (its name changes while it
  asks). A vehicle: `mcs.connectUdp(port)` returns once its heartbeat is in; markers in
  `e2e/README.md`.
- Check state with `expect(locator).toHaveText(…)` and the like: they retry until true.
- `shot(pageOrLocator, file, { clip })` (`e2e/driver/shot.ts`): animations off, caret hidden,
  taken again until two frames match. Wait for what it shows first (`mcs.screen`, `mapsDrawn`).
- What a script needs often belongs in the page object: add it there, not in the script.

**Pop-out windows** are pages of their own: `const win = await mcs.popOut("Quick")`, then
locators and `shot` on `win`; `win.setViewportSize(…)` sizes it, `win.close()` closes it (the
panel goes back). Their DOM is still run by the main window's JS.

## 3. Look at the images

Read every screenshot before using it. A blank or gray area means something wasn't ready: wait
for it with a locator or a readiness marker (`e2e/README.md`), and add a marker to MCS when there
is none.

## 4. Put them on the pull request

Screenshots and other media never go in the repo, and never on an orphan or media branch (the
old `pr-assets/*` branches are not used any more). Upload them to the PR itself with the GitHub
CLI (gh 2.103 or newer):

```sh
gh pr create --body-file body.md --attach './before.png#<alt>' --attach './after.png#<alt>'
gh pr edit <N> --attach './after.png#<alt>'      # add to an existing PR
```

Write the body with the images where you want them (`![alt](./after.png)`), then attach the
files: gh replaces each such reference with the uploaded asset link. Logs and other text go in
a gist that the PR links.

Capture your own evidence and attach it yourself. Look at each image before uploading: the
uploaded links can be opened by anyone who has them, so nothing private (real locations, names,
vehicle ids) and no Google / Bing imagery. If the upload is refused (attaching needs push
access, so this can happen on a fork PR), say in the PR body which files are waiting and leave
them for a maintainer. Never commit images as a workaround.

## Pitfalls (each cost time once)

- **The user's own MCS dev build:** every dev mcs.exe loads its screens from the one Vite server
  on :1420. `scripts/dev.mjs` refuses a second launch ("MCS is already running from this
  repository"): close that MCS first, with the user's leave.
- **React StrictMode (dev):** every component mounts, unmounts and mounts again. Code that
  registers in a callback that fires once (dockview's `onReady`) and unregisters on unmount
  must register again on the second mount (see `Workspace`).
- **Menus** close on Escape or a mousedown elsewhere: `mcs.closeMenu()` before the next shot.
- **A window opened after attaching** isn't announced by WebView2: `mcs.popOut` finds it in the
  CDP target list. A pop-out opened some other way: `attachTarget` in `e2e/driver/attach.ts`.

## 5. Stop

`node .agents/skills/drive-mcs/launch.mjs --stop "$S"`, and stop the `sim_vehicle` background
task. Closing the MCS window also ends `tauri dev`. The scratchpad `wv2` profile can be deleted
afterwards.
