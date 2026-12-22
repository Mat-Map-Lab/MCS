---
name: drive-mcs
description: Launch MCS (the Tauri desktop app) and drive it from a script - click through the UI, read state, take screenshots of the main window and pop-out windows. Use to check a UI change in the real app or to make screenshots (e.g. for a PR) and attach them to the PR. No Playwright needed.
---

# Driving MCS

MCS's UI runs in WebView2 (Chromium). Started with a debug port, every MCS window is a Chrome
DevTools Protocol (CDP) target. `cdp.mjs` (next to this file) is a tiny CDP client using
Node's built-in `fetch` / `WebSocket` (Node 22+): connect, evaluate JS in the page, screenshot.
Run everything from Git Bash; prepend `$HOME/.cargo/bin` and `/c/Program Files/nodejs` to PATH.

## 1. Launch (throwaway profile + debug port)

Always give WebView2 its own profile folder in the scratchpad. MCS keeps every setting
(screens, layouts, units…) in the WebView's localStorage: with the user's real profile, driving
the app would change their setup. Logic functions are saved by Rust outside the profile: give them
a scratch file too (`MCS_LOGIC_FILE`), or the run edits the user's own functions; the same for
the plan (`MCS_PLAN_FILE`, else the run changes the plan the user left). `launch.mjs` sets both.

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

`launch.mjs` runs `tauri dev` with the profile (`$S\wv2`), the logic file (`$S\logic.json`) and
the debug port 9334, logs to `$S\mcs.log`, and exits 0 with `READY in … s`. **MCS starts in about
a second:** once `mcs.exe` runs, the launcher gives the window 15 s, and stops after 20 s with no
output, 180 s of silent compiling, or the first compile error, a locked exe, or a busy port. On
failure it prints `FAILED: <why>` and the log tail, and stops what it started. Read that message
and fix the cause: don't retry the same command, and don't wait on the app with your own loop. An
up-to-date build is ready in ~7 s; only a cold build takes minutes, with compile lines coming in.
Stop it with `node .agents/skills/drive-mcs/launch.mjs --stop "$S"` (launching again with the
same `$S` restarts it).

**Background launch (opt-in, for now):** `launch.mjs --background "$S"` opens the window
1600 × 900 behind every other window; it never takes the focus (no console window either) and
keeps its full frame rate while covered, so the user keeps working undisturbed. Use it only when
the user asks: "test in the background", "background testing", "don't steal my mouse / focus",
or a standing instruction (CLAUDE.md, memory). Otherwise launch as above. It may become the
default once it has proven itself. Scripts never move the real cursor (CDP input goes to the
page), but the map's edge wrap does (`move_cursor_by`): keep synthetic drags > 2 px inside the map.

`MCS_START_SCREEN=data|plan|sim` picks the opening screen. Windows Firewall may ask once for a
new exe (Cancel is fine: everything here is on 127.0.0.1).

**The user's own session:** a plain `npm run tauri dev` opens debug port 9333 (`src-tauri/src/main.rs`;
release builds never do). To look at what the user sees in it, run scripts with
`MCS_CDP_PORT=9333`. It is their real profile: read and screenshot freely, but change settings or
data there only when they ask. Your own test instances keep 9334 and a throwaway profile.

## 2. Drive it from a script

```js
// shots.mjs: node shots.mjs <outdir>
import { connect, page, INSTALL_HELPERS, sleep } from "file:///<repo>/.agents/skills/drive-mcs/cdp.mjs";
const out = process.argv[2];
let m = await connect();                                   // main window
await m.ev(`localStorage.clear(); location.reload()`);    // start clean (throwaway profile only!)
m.close(); await sleep(7000); m = await connect();
// The window may be maximized (2560 px): fix the viewport for consistent images.
await m.cmd("Emulation.setDeviceMetricsOverride", { width: 1600, height: 900, deviceScaleFactor: 1, mobile: false });
await m.ev(INSTALL_HELPERS);                               // window.T, see cdp.mjs
await m.ev(`T.screen("data")`);
await sleep(4000);                                         // map tiles, telemetry
await m.shot(`${out}/data.png`);
await m.ev(`T.click(".group-actions button", "▾", T.group("Quick"))`);   // window menu of a group
await m.shot(`${out}/menu.png`, { clip: { x: 0, y: 0, width: 800, height: 500 } });
await m.ev(`T.escape()`);
await m.ev(`T.rightClick(".dv-tab", "Quick")`);           // tab menu
console.log(await m.ev(`JSON.stringify(T.api("flightData").panels.map(p => p.id))`));
```

`T` (installed by `INSTALL_HELPERS`) imports MCS's own modules from the Vite dev server:
`T.W` (shell/Workspace: `workspaces`, `addPanelHere`, `resetLayout`…), `T.S` (shell/screens),
`T.nav`, `T.settings` (`setSetting`), `T.inst` (`newCopyId`), `T.load("/src/…")` for any other
module, `T.api(workspaceId)` (dockview api: "flightData", "plan", or a user screen's id),
`T.screen(id)`, `T.q / T.click / T.rightClick(selector, text?, root?)`, `T.group(tabTitle)`,
`T.escape()`. Building a layout directly is often simplest:
`T.api("flightData").addPanel({ id, component: "quick", title: "Quick", position: { referencePanel: "hud", direction: "right" } })`.

### Pop-out windows

A popped-out panel is its own CDP target: `const p = await connect(page.popout)`. Its DOM is
still run by the main window's JS, so `p.ev("…click()")` on its buttons works. Give it a
viewport too (`Emulation.setDeviceMetricsOverride`). Hover-only UI
needs `await p.hover(selector)`. Close it with
`group.element.ownerDocument.defaultView.close()` from the main window (returns the panel).

## 3. Look at the images

Read every screenshot before using it. A blank or gray frame means the screen wasn't laid out
yet (workspaces lay out only when visible) or the map had no time to load tiles.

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
  on :1420. A launch beside a running one used to replace that server, and `--stop` then left
  the user's window blank (lazy screens fail to load). `scripts/dev.mjs` now refuses ("MCS is
  already running from this repository"): close that MCS first, with the user's leave.
- **Same module instance:** after a hot reload Vite imports a module as `…/Workspace.tsx?t=…`;
  a plain `import("/src/shell/Workspace.tsx")` then loads a *second, empty* copy (stores look
  empty). `T.load` imports the exact URL the app loaded. Reload the page after editing code.
- **React StrictMode (dev):** every component mounts, unmounts and mounts again. Code that
  registers in a callback that fires once (dockview's `onReady`) and unregisters on unmount
  must register again on the second mount (see `Workspace`).
- **Events go to the innermost element:** a `contextmenu` dispatched on dockview's `.dv-tab`
  never reaches MCS's tab component inside it. `T.rightClick` fires on the element under the
  target's center, as a real click does.
- **Menus** close on Escape (window keydown) or a mousedown elsewhere; close one before taking
  the next shot. Two-click buttons (RESET SCREENS, Reset all UI, Delete screen) need two
  `T.click`s within 3 s.
- **Drag and drop** (screen buttons): dispatch `dragstart` / `dragover` / `drop` / `dragend`
  `DragEvent`s sharing one `new DataTransfer()`.
- Only works with `npm run tauri dev` (the Vite dev server serves the modules `T` imports).

## 5. Stop

`node .agents/skills/drive-mcs/launch.mjs --stop "$S"`, and stop the `sim_vehicle` background
task. Closing the MCS window also ends `tauri dev`. The scratchpad `wv2` profile can be deleted
afterwards.
