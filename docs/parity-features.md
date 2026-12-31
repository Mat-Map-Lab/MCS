# Every feature, from every pull request

What MCS could do, condensed from all 300 pull requests (#1 to #381) and the 24 early commits that had none.
It is the checklist for `docs/parity.md`: each feature as it stood in the last React version (tag `react-reference`),
with the pull requests it comes from. What the Rust app lacks or does differently is in `docs/parity-gaps.md`.

Each area ends with what was replaced or removed on purpose, what the Rust app changed on purpose, and what is new in it.
Marks: `[web]` web planner or demo; `[as built?]` / `[unsure]` the sources don't settle it; `[never on real hardware]`.

| Area | Id | Features | Replaced, changed, new or nothing to check |
|---|---|---|---|
| Shell and layout | `SHELL` | 86 | 21 |
| Connection and links | `LINK` | 38 | 7 |
| HUD | `HUD` | 51 | 2 |
| Flight panels | `FLT` | 31 | 1 |
| Actions | `ACT` | 25 | 8 |
| Maps 2D | `M2D` | 76 | 13 |
| Maps 3D | `M3D` | 59 | 11 |
| Map sources and data | `MSRC` | 30 | 4 |
| Mission editing | `MIS` | 107 | 9 |
| Surveys and patterns | `SURV` | 44 | 5 |
| Terrain and path checks | `TERR` | 38 | 6 |
| Fence, rally, ground stations | `FENCE` | 13 | 0 |
| Vehicle setup | `VEH` | 72 | 3 |
| Parameters | `PAR` | 24 | 8 |
| Tuning and graphs | `TUNE` | 26 | 1 |
| Firmware, CAN, files | `FW` | 42 | 2 |
| Logs and review | `LOG` | 57 | 11 |
| Simulator | `SIM` | 20 | 10 |
| Logic, buttons, joystick | `LOGIC` | 36 | 7 |
| RTK | `RTK` | 20 | 1 |
| Relay and web browser endpoint | `RELAY` | 8 | 11 |
| Plugins | `PLUG` | 16 | 7 |
| Video | `VID` | 12 | 4 |
| Settings, units, confirmations | `SET` | 20 | 10 |
| Network and offline | `NET` | 25 | 2 |
| Web planner and demo | `WEB` | 22 | 10 |
| Packaging and release | `PKG` | 18 | 12 |
| Look, speed, robustness | `LOOK` | 14 | 20 |

## Shell and layout

### Screens and the top bar
- **SHELL-1** Screens FLIGHT, MISSION, REVIEW, SIMULATE, VEHICLE, SETTINGS, in that default order; a saved label that was the old default is renamed, a custom name is kept (#201, #224, #309)
- **SHELL-2** A saved screen list keeps its order; SIMULATE moves after REVIEW only if it was still in its old default place just before it (#224)
- **SHELL-3** Saved screen lists and profiles naming LAYOUT load without a warning and drop it; if LAYOUT was shown and SYSTEM hidden, SETTINGS is shown, so no page becomes unreachable (#201)
- **SHELL-4** FLIGHT, MISSION, REVIEW and SIMULATE are normal panel screens (rename, icon, duplicate, hide, reset layout); VEHICLE and SETTINGS are locked built-in pages (🔒), which can only be hidden (#6, #9, #138, #224)
- **SHELL-5** "+" adds a screen: a copy of the current one, one from the FLIGHT, MISSION, SIMULATE or REVIEW layout, or an empty one; hidden built-in screens come back from here (#6, #9)
- **SHELL-6** A new screen opens with its name box ready; an empty screen offers "Add panel…" (#6)
- **SHELL-7** Right-click a screen: rename, icon, Duplicate; Delete for your own; Reset layout / Hide for built-ins, which can't be deleted (#6)
- **SHELL-8** Drag screen buttons to reorder: the dragged one dims, a green bar shows where it lands (#6)
- **SHELL-9** Too many screens: buttons scroll sideways with ‹ › arrows or the mouse wheel, ▾ lists all; +, ▾ and RESET SCREENS stay visible; names up to about 18 characters show in full (#6)
- **SHELL-10** RESET SCREENS asks once, shows all built-in screens in default order and names ahead of your own, resets the FLIGHT, MISSION, REVIEW and SIMULATE layouts, closes their pop-outs; your own screens are never touched (#6, #143, #201)
- **SHELL-11** Top right corner is a 2 × 2 grid: network status, ⚙, layout lock, one cell left free (#152)
- **SHELL-12** LOG item in the top bar, under the network status, on every screen: the open log's name, and a menu with its details, Open log…, Download via MAVLink…, recent logs, Close log (#224, #309)
- **SHELL-13** Window title like Mission Planner's, with MCS's version and commit: "MCS - Mission Control System V0.3.0 (669ebe4) - ArduPlane V4.7.3 (7881f752) on CubeOrange <board id>"; the vehicle part goes on disconnect (#93, #122). In front of it, the mission's file, with a * for unsaved changes
  - PX4 shows only firmware ("PX4 v1.14.0"), SITL only firmware (no board) (#93); "+" after MCS's commit = built with uncommitted changes (#122)
- **SHELL-14** Small minimum window size and compact top bar, so Windows Snap works on high-DPI monitors (commit c9a00820)
- **SHELL-15** The window starts maximized (#8, #309)
- **SHELL-16** `mcs <file>` opens that plan or log; a second `mcs` is a second window; the taskbar id matches the installer's shortcuts (#309)
- **SHELL-17** Keyboard shortcuts, including arrows at the screen strip (#309)

### Default layouts
- **SHELL-18** FLIGHT, like Mission Planner: HUD top left; under it tabs Quick, Actions, Messages, Status, Mission, Log Playback (was Telemetry Logs), Data Graph (was Tuning), Gyro / Accel; map at the right with a Parameters tab (Full Parameter Tree) beside it (commit f9ee7cb8, commit 32578b4e, commit 2cb4b470, #101, #122, #224, #309) [unsure: #309 says Link Stats is a default tab "as before", but the last React FLIGHT layout doesn't have it]
- **SHELL-19** MISSION: Mission Map on top, Mission panel below, Mission Graph beside that; no Messages (#224)
- **SHELL-20** REVIEW: Log Graph over Log Map; Log Messages with Log Playback under it at the right; Log Parameters not open at first (#224)
- **SHELL-21** SIMULATE: left (27 % of the width) HUD with tabs Actions (in front), Mission, Joystick, Messages under it; middle Flight Map with the start flag, always opening in 2D; right (360 px) Simulator over its log (220 px) (#9, #275, #309)
- **SHELL-22** Layouts are saved by themselves (commit f9ee7cb8)
- **SHELL-23** New default panels in a later version are added once to existing saved layouts (commit 32578b4e); SIMULATE layouts from before its new default start again from it (#275)
- **SHELL-24** A saved layout or older UI profile with an unknown panel (e.g. the old Synthetic Vision panel) drops only that panel (#6, #296)
- **SHELL-25** Saved "Simulator Start" map tabs become Flight Maps showing the start flag; layouts are not reset for that (#272)

### Panels, tabs and tiling
- **SHELL-26** Any screen can hold any panel, REVIEW's included (Log Map, Log Graph, Log Parameters, Log Messages, Log Playback) (#6, #224)
- **SHELL-27** Several copies, each with its own settings: Quick, maps (own view, follow, map type), Status, Messages, Mission (the waypoint table) (#6), Link Stats (#178), HUD, Video (each its own stream) (#296)
- **SHELL-28** Window menu (tab-bar ▾ or right-click on the tab bar) adds panels into that group; multi-copy panels show how many are open, one-per-screen panels show "open" / "here" and move to the clicked group (#6)
- **SHELL-29** Add-panel menu in four columns: Flight | Mission + Review | Vehicle + Settings | Simulate + Debug; short categories stacked; each map under its own screen's column (commit c9a00820, #9, #16, #224); Video is under Flight (#296)
- **SHELL-30** Tab right-click menu: Close, Close other tabs, Pop out this tab, Add another …; middle-click closes a tab (#6, #319)
- **SHELL-31** A tab's right-click menu has "Tab settings": Map type (Flight Map, Mission Map, Simulator Start, Log Map) on map tabs (#224) [Simulator Start: now a Flight Map with the start flag, #272]; Background on the HUD tab (#296)
- **SHELL-32** No ✕ on FLIGHT's tabs (closed from the menu or by middle click) (#2, #6, #319)
- **SHELL-33** Tiling like VS Code: a drop on the middle of a panel adds a tab, the outer 10 % splits it (30 % left / right when dragging a whole group); no drop target where a drop would do nothing (#5)
- **SHELL-34** Dropping a tab between tabs shows a green bar where it will land (commit 12474939)
- **SHELL-35** When a panel leaves, only its neighbor grows; other sizes stay (#5)
- **SHELL-36** Resizing the window gives the space to the map; the HUD column keeps its aspect ratio (commit c9a00820, #309)
- **SHELL-37** Files dropped on a window are refused (#5)
- **SHELL-38** Pre-arm, EKF and VIBE details are panels of their own (commit 65b8238b); opened from the HUD, they come as a tab beside Quick, Actions etc., not floating (#5)
- **SHELL-39** A panel that crashes shows its own error, the rest of MCS keeps running (commit f9ee7cb8); the VEHICLE page too (#131)

### Pop-out windows
- **SHELL-40** Any panel can be popped out into a real OS window (⇱ on the tab bar) and put back with ⇲ or by closing the window (commit 65b8238b, #4, #217, #309)
- **SHELL-41** Closing the main window closes all pop-outs (#4); one that was open at exit comes back as a tile where it came from, pop-outs aren't reopened at start (#5, #309)
- **SHELL-42** Title: the panels showing in it and the screen's name, "HUD, Quick (FLIGHT) - MCS"; never a URL bar (#4, #6)
- **SHELL-43** MCS's own title bar: title, 📌, ⇲ (return to the main window), minimize, maximize, close; dragging moves it (Windows Snap works), double-click maximizes, edges resize (#217)
- **SHELL-44** Stays on top of the main window (and of other programs) by default; 📌 lets it go behind (#217)
- **SHELL-45** With several pinned pop-outs the most recently popped out is on top; the order comes back when one is pinned or clicked (#217)
- **SHELL-46** No separate tab bar with a single tab; it returns when a tab or split is added; split into several groups, each keeps ⇲ on its tab bar (#4, #217)
- **SHELL-47** No ▾ window menu in pop-outs (#217)
- **SHELL-48** Opens at 75 % of its size on the main screen; maximized, it stays clear of the taskbar (#217)
- **SHELL-49** Link Stats and Simulator pop out in a window just big enough for their content, no scroll bars, kept on its monitor; Link Stats refits when switched Full / Compact; a window the user resized is otherwise not refitted (#217)
- **SHELL-50** Use the MCS theme colors (#121)

### Layout lock
- **SHELL-51** 🔒 button under the ⚙: click to lock, again to unlock; remembered; grey open padlock / closed padlock with green outline (#10)
- **SHELL-52** Locked blocks: dragging, closing (menu, middle click), popping out, tab and window right-click menus, "Add panel…", screen reorder, screen right-click menu, + and RESET SCREENS (hidden) (#10); adding and deleting HUD user items (#120)
- **SHELL-53** Locked ⚙ menu hides "Reset <SCREEN> layout" and "Reset all UI…", with a note why (#10)
- **SHELL-54** Still allowed while locked: resizing panels, switching screens (▾ list too) and tabs, everything inside a panel, closing a pop-out from Windows (returns its panel) (#10)

### ⚙ menu and About
- **SHELL-55** "Reset <screen> layout", and "Reset all UI…" (two clicks), which also deletes your screens but keeps units, HUD layout, logic functions, parameter groups and data folder (#6); REVIEW is included in both (#143)
- **SHELL-56** Opens below the lock button, not over it (#10)
- **SHELL-57** About MCS…: version, build commit (links to it), GitHub link, authors; closes with Close, Escape or a click outside; links open in the system browser (commit 723e3502, commit f83be0c9)
- **SHELL-58** About MCS links to the bundled simulator's ArduPilot source commit and to the release holding the Cygwin source (#30)

### Menus and shortcuts
- **SHELL-59** Every right-click menu looks and behaves the same: Flight and Mission maps, waypoint table (position and column menus), window and tab menus, the three screen menus, Full Parameter Tree, DroneCAN, MAVFTP (#232)
- **SHELL-60** Menus open in the right place (commit c9a00820); one opened near a window edge moves itself fully onto the screen (#232)
- **SHELL-61** A menu closes on Escape, on a press outside it, when the window loses focus, or when its panel is hidden; a press in a text field's Cut / Copy / Paste menu counts as inside (commit c9a00820, #232)
- **SHELL-62** Menu keys: ↓ / ↑ enter an open menu from wherever the focus is (not the map or a text field); ↓ / ↑ / Home / End move and skip disabled entries; Enter picks (#232)
- **SHELL-63** With the focus inside a menu, Escape closes only that menu; with it outside, the page's own Escape action also runs. On closing, the focus returns to where it was (#232)
- **SHELL-64** Submenus (▸): open by hover, → or Enter; ← or Escape closes only the submenu; the flyout flips left near the right edge and moves up near the bottom (#232)
- **SHELL-65** Risky entries still ask for confirmation; lock entries show a check mark, screen icons show the chosen one (#232)
- **SHELL-66** Right-click only ever shows MCS's own menus, never a browser menu, in pop-outs too (#132)
- **SHELL-67** Every text field has a right-click menu, pop-outs too: Cut, Copy, Paste, Select all (#132, #309)
  - Cut / Copy need selected text; a read-only field can't be cut or pasted into; a password field can't be copied; a paste can be undone with Ctrl+Z (#132)
  - Paste is dropped if the field lost focus or its text or selection changed while the clipboard was being read (#132)
  - A field's or panel's own right-click menu wins; the waypoint table's Lat / Lon / position cells show Cut / Copy / Paste / Select all first, then Enter as… / Copy as… (#132)
- **SHELL-68** Planning keys Ctrl+Z / Ctrl+Y / Ctrl+A and Delete work on any screen with a Mission Map or Mission table, pop-outs included (#6); they do nothing while a dialog is open over the app (#99)

### Toasts
- **SHELL-69** Results of what the user just did (done, refused, failed) show as toasts over the bottom of the window; nothing in the layout moves (#69)
- **SHELL-70** Info blue, warn amber, bad red; fade after 4 / 6 / 8 s; hovering keeps one up; a click closes it; at most 4 at once, the oldest goes first; the same toast again restarts its time (#69)
- **SHELL-71** A toast shows in the window the user is working in, pop-outs included (#69)
- **SHELL-72** Used for: lock and Shortest notes; mission Read / Write / Load failures; connection errors; logic function pop-up messages; export / import results (logic functions, theme, parameter docs, profiles); dictionary download / remove errors; Google / Bing setting errors; Actions tab "No free cell" / "is in the way" / "cells are taken"; parameter write and Refresh Params failures; System Log "Copied N lines" / "Could not open the folder" (#69)
- **SHELL-73** Kept inline: validation next to its field, lasting states (offline, locked by policy, Profiles "applied" banner, calibration results), notes in the Report an issue dialog, Keep awake and data folder status lines (#69)

### VEHICLE and SETTINGS pages
- **SHELL-74** One page frame for both: pages in groups named for the task, one line each with a ✓ / ⚠ mark (#201)
- **SHELL-75** The page list scrolls by itself: mouse wheel and keyboard focus reach the last page in a small window, the top bar never scrolls away (#201)
- **SHELL-76** Each says what it changes (the aircraft or the program) and has its own color (theme color `mcs-accent` for SETTINGS) (#201)
- **SHELL-77** "Find a page" search: fuzzy, by what is on the page, typo tolerant, with synonyms; the same search as REVIEW's log fields (#201)
- **SHELL-78** SETTINGS holds the HUD editor (AHRS / HUD), Actions tab, Confirmations, ADS-B traffic and Profiles, moved whole from LAYOUT (#201)

### SETTINGS > Profiles
- **SHELL-79** Export the current setup to a `.mcsprofile` file, import one, and up to 10 presets on this computer (Load…, Save over…, Export…, Rename, Delete); full storage gives a message, not a silent failure (#14)
- **SHELL-80** Every save, export and load opens one window of checkboxes (#14):
  - each screen (panels, layout, Quick fields, table columns); the screen list
  - HUD layout, with bands, target styles, climb bar size and user items (#120), speed tape source (#142), altitude tape source (#169), HUD tab backgrounds (#296)
  - Actions tab, with its presets (#46) and button and tile colors (#128); Confirmations, with "Allow while armed" (#54); Theme
  - map settings: map type, source per map kind, Online, overlay, KML overlays, your own tile servers (#14), terrain source (#166); "ADS-B traffic" (#44)
  - logic functions, with your buttons and switches (#46); "Joystick" setups (#155); surveys under Mission planning (#153)
  - units, parameter groups and favorites, simulator options (#14), servo arrow steps (#17), Link Stats view (#178), Gyro / Accel's ArduPilot check box (#180), Quick's text size (#209)
  - other system settings (#14): keep-awake (#28), spoken alerts and voice (#144)
  - optionally the parameter dictionary (#25)
  - This computer (connection fields, data folder), unticked by default (#14)
- **SHELL-81** Never included: the Google / Bing opt-in, planning defaults (altitude, frame, waypoint radius, fence circle radius, manual vehicle type) (#14), the GCS Relay setup, as it holds this PC's ports and addresses (#137)
- **SHELL-82** Loading lists beforehand what this version can't take in (part, setting, panel, HUD element, Actions tile, button, unit, logic action); the rest loads (#14)
- **SHELL-83** Older profile into newer MCS: things that MCS didn't have keep your value, things at default there go to default; HUD layout, confirmations and units merge item by item (#14)
- **SHELL-84** Loading never deletes a screen: a screen in the profile replaces yours or is added; its logic functions replace yours as a set (#14)
- **SHELL-85** After loading you land back on Profiles with a banner listing what loaded and what didn't; a connected vehicle stays connected (#14)
- **SHELL-86** Built-in "MCS defaults" row: Load… opens the same dialog to choose which parts go back to how MCS comes; it keeps your screens, logic functions, presets, tile servers, parameter groups (#146) and saved surveys (#153)

### Changed on purpose in the Rust app
- **SHELL-87** No ✕ on tabs on any screen: close by right-click menu or middle click, layout unlocked (#319) [the last React version hid it only on FLIGHT, or when locked]
- **SHELL-88** Tabs keep the normal mouse arrow; the move cursor shows only while dragging a tab and over the empty part of an unlocked tab bar (#319) [the PR calls this restored]
- **SHELL-89** A dragged tab lands in a group of tabs, beside a group, row or column, or between two tiles; only the place it will land in is shaded; the same in pop-outs (#327)
- **SHELL-90** Tab bar too narrow for its tabs: ◀ / ▶ arrows scroll to the very end without bouncing back, the last tab fully visible, locked and unlocked (#324)
- **SHELL-91** CONNECT, Connecting…, RECONNECTING, DISCONNECT and a log playback's DISCONNECT shrink their text to fit at large theme text sizes (down to 7 points); the buttons don't change size (#361)
- **SHELL-92** Mission toolbar in a narrow panel: Export, Clear and the vehicle type list go to the next row whole, never one letter per line (#325); so do Update rate (Data Graph, Gyro / Accel), Board (Install Firmware, bootloader list) and Cells (Battery Monitor), the last two with their label (#326)
- **SHELL-93** Current screen names everywhere: SETTINGS > General > Position says "SIMULATE start", a plugin's missing-mission error says "(MISSION)" (#336)

### New in the Rust app
- **SHELL-94** After the first start the window opens where it was left (Windows; elsewhere only its size), or where the system chooses if that monitor is gone (#309)
- **SHELL-95** Closing MCS asks only if the plan can't be kept (#309)
- **SHELL-96** Panels, rows and columns never become tabs ("Horizontal" / "Vertical"); a group dropped on another joins its tabs, not nested; saved layouts that already have such a tab are repaired when read (#327)

### Replaced or removed on purpose
- **SHELL-97** Floating panels, Tile menu, window snapping (commit 65b8238b): removed by #5
- **SHELL-98** "Reset layout" button in the top bar, for DATA and PLAN, hidden screens too, HUD positions untouched (#5): the ⚙ and screen menus and RESET SCREENS (#6)
- **SHELL-99** Tab bar menu of checkboxes with Reset layout (#2): the window menu (#6)
- **SHELL-100** HELP page (commit f83be0c9): About MCS (commit 723e3502)
- **SHELL-101** SIMULATION and HELP as locked pages (#6): a normal screen (#9); removed (commit 723e3502)
- **SHELL-102** SIMULATION's first layout (Simulator left, its log under it, Start Position map right) (#9): the new default (#275)
- **SHELL-103** LAYOUT screen, and the order DATA, PLAN, SIMULATION, REVIEW, VEHICLE, SETTINGS: #201, #224
- **SHELL-104** REVIEW's panels only on REVIEW, a single "Log Review" column (#143): any screen (#224)
- **SHELL-105** PLAN's Mission side panel, only as wide as its Mission / Fence / Rally / Overlay switch (260 px before drawn), not lined up with the port dropdown as in #2 (#24): folded into the Mission table below the map (#224)
- **SHELL-106** Window menu in pop-outs with "Return to MCS", ⇲ ▾ on hover in the corner of single-panel pop-outs (#6): the title bar (#217)

### React only, nothing to check
- **SHELL-107** Applying a profile reloads the window (#14); panels loaded on first use with a "loading" placeholder and retry (#131); ⚙ > Inspect and F12, dev builds only (#132)

## Connection and links

### Connecting
- **LINK-1** Connect top right, Mission Planner style, on one line: port, baud, CONNECT / DISCONNECT; the ports list refreshes when opened; a saved port that is gone shows "(not found)" (commit f9ee7cb8, #6)
- **LINK-2** Links: serial (bauds 9600 to 1500000, default 57600), UDP listen (default, port 14550), UDP client, TCP (default 127.0.0.1:5760); fields greyed out while connected and remembered (commit f9ee7cb8, #309)
- **LINK-3** UDP listen hears every network, so vehicles on Wi-Fi are heard (#309)
- **LINK-4** CONNECT is red, DISCONNECT green, borders to match, in both built-in themes; DISCONNECT asking to confirm is solid red; saved themes keep their own colors (#139)
- **LINK-5** A failed connect shows a toast and a line in Messages (commit f9ee7cb8, #69)
- **LINK-6** DISCONNECT asks first while armed (default: double click, "DISCONNECT?"), and is always allowed; disarmed it runs on the first click; CONNECT and ending a log's playback never ask (#120)
- **LINK-7** "Pull params" checkbox beside the vehicle, under the connection fields (default on); if armed at connect, the read waits until disarmed (commit f83be0c9)
- **LINK-8** A log that can't be read leaves the open vehicle link open (#170)
- **LINK-9** MCS_AUTOCONNECT=tlog:<path>.bin plays that log at start (developer variable) (#170)

### Reconnecting and link handling
- **LINK-10** A dropped USB / serial link (autopilot reboot, unplugged cable or USB radio) is closed; MCS waits up to 60 s for the same COM port and reconnects with the same settings; on by default (#120)
  - The connect button shows RECONNECTING; a click stops the wait; port, baud and host can't be changed meanwhile (#120)
  - A bootloader's own COM port (Cube Orange) is never opened; UDP / TCP not included; pressing DISCONNECT never reconnects (#120)
- **LINK-11** UDP links tolerate connection resets (#120)
- **LINK-12** Serial sends go out at once, not after a waiting read (under 1 ms instead of up to 3.8 s): vehicle links, GCS relay serial endpoints, SLCAN adapters; the RTK base's port was left as it was (#308)
- **LINK-13** Windows kept awake (no screen off, lock or sleep) while a vehicle, real or simulated, is connected: SETTINGS > General > Sleep and screen lock, "Prevent Windows from sleeping/locking while a vehicle is connected", on by default; a status line shows whether it is in force; released on last disconnect, untick or close (#28)

### Vehicles on the link
- **LINK-14** ArduPilot and PX4, each with its own mode table; several vehicles on one link (commit f9ee7cb8)
- **LINK-15** PX4 modes MCS doesn't offer to select (Orbit, Descend, Follow Target and others) show their name, not "Mode N" (#298)
- **LINK-16** Vehicle list always shown at a fixed width: every system / component heard except ground stations, named `<sysid>-<type>` (1-QUADROTOR, 1-ADSB); starts on the first vehicle's autopilot, even if another device is heard first (#45)
- **LINK-17** Picking a component shows its vehicle on HUD and panels; clicking a vehicle on the map picks its autopilot; if the picked component leaves, the list goes back to the autopilot; flight commands always go to the autopilot (#45)
- **LINK-18** Radios, GCS, cameras, gimbals, ADS-B receivers, companion computers and antenna trackers are never treated as vehicles (#12)
- **LINK-19** A radio's own link figures (RSSI) apply to all vehicles on that link (commit ccf36de0)
- **LINK-20** Positions within 0.001° of 0,0 are ignored (vehicle, home, track, saved map views) (commit bc897ee6)
- **LINK-21** On connect MCS asks for the firmware version (#25) and asks an ArduPilot vehicle once for its banner (firmware, board and ID), whose lines also appear in Messages (#93); without a version answer it uses the banner's "ArduPlane V4.5.7" (#25)
- **LINK-22** A second setup command of the same kind to the same vehicle is refused while the first waits for its answer; Motor Test Stop always gets through (#187)

### Terrain for the vehicle
- **LINK-23** MCS answers ArduPilot's TERRAIN_REQUEST from its SRTM data, so a vehicle with no terrain on its SD card can load it (#92)
- **LINK-24** Missing squares are downloaded only while the map's Online box is on; paced at 30 blocks/s so a 57600 radio keeps room for telemetry; unavailable blocks are skipped until asked again (#92)

### This GCS ID
- **LINK-25** MCS's MAVLink system id can be set, default 255; the same editor on SETTINGS > General and VEHICLE > Failsafes (there only beside the connected vehicle's parameters) (#146, #151)
- **LINK-26** Compared with the vehicle's SYSID_MYGCS / MAV_GCS_SYSID, since ArduPilot takes RC overrides and GCS failsafe heartbeats only from that id (#146)
- **LINK-27** Applies to an open link at once, and to the relay, MAVLink Inspector and playback (#146)
- **LINK-28** Changes only through Apply or Default, which ask first while a link is open; leaving the field or pressing Enter changes nothing (#151)
- **LINK-29** With GCS id enforcement on, the editor warns that the vehicle may ignore this GCS, parameter writes included (#151)

### Link Stats panel
- **LINK-30** How well the telemetry link does, updated each second; under Flight in the add-panel menu; several copies (#178)
- **LINK-31** Health: a ring with recent quality and words ("Good link", "Losing some packets", "Losing many packets", "No packets for 4.2 s", "Link closed"), plus the total since counting began; Reset starts every count over (#178)
- **LINK-32** Download / Upload: bytes, bytes/s, packets, packets/s, lost, quality, max time between packets, time since last packet, bytes sent (#178)
- **LINK-33** Quality: good against missed packets (MAVLink sequence numbers), averaged over the last 3 s (#178)
- **LINK-34** Radio, only when a radio sends RADIO_STATUS: signal and noise at the ground and the vehicle, fade margin in dB, TX buffer, RX errors, corrected packets; bad values turn amber (#178)
- **LINK-35** Trends over 1 / 5 / 10 min: Quality (lost packets as red bars), Throughput, Gaps (longest wait each second), Signal (signal over noise at each end); hover reads that second; each copy keeps its own graph (#178)
- **LINK-36** Senders: packets, losses and quality per system / component; losses counted per sender, or per system when its components share one counter (#178)
- **LINK-37** Full / Compact switch beside Reset, kept per copy; Compact: download bytes/s, packets/s, lost, quality, max gap, last packet, upload bytes/s and packets/s, the radio's fade margin and TX buffer; two or more to a row when wide, one when narrow (#178)
- **LINK-38** During playback it uses the log's time; a seek clears it, catch-up messages aren't counted; ground station frames in the log count as Upload (#178)

### Changed on purpose in the Rust app
- **LINK-39** A run by script, or `--connect` without `--lan`, listens for UDP on this PC only (#309)
- **LINK-40** DISCONNECT closes a link within about 1 s, also with a stuck serial driver; the window never waits for a serial write (#343) [never on real hardware]
- **LINK-41** A closed link refuses to send, so nothing meant for it reaches the next vehicle; the joystick is released before the link closes (as in React), with half a second for it when the driver takes nothing (#343)
- **LINK-42** Disconnecting while a reconnect opens the port ends the wait at once and closes the port; CONNECT to that port waits until the reconnect let it go; connecting to a port the driver still holds can fail, with the reason shown (#343)
- **LINK-43** COMMAND_ACK answers for another ground station are ignored; answers to MCS's id or to 0 count; two ground stations with the same id can't be told apart, and the relay warns about it (#372)
- **LINK-44** Long STATUSTEXT texts sent in pieces are one message everywhere: Messages, HUD, spoken alerts, "message contains" conditions, readouts, banner, board and version lines (#359)
  - With a lost piece the text comes out as far as heard: 2 s after its last piece (log time in playback), or sooner when the sender starts another long text or the link fails; one still waiting is dropped on Disconnect (known limit) (#359)

### Replaced or removed on purpose
- **LINK-45** Vehicle selector only with two or more vehicles (commit f9ee7cb8): always shown (#45)

## HUD

### Elements
- **HUD-1** Artificial horizon with pitch ladder, labelled roll arc with a fixed pointer, "no data" overlay, latest status message (commit f9ee7cb8, commit ccf36de0)
- **HUD-2** Every element except the horizon can be moved, resized and hidden: heading tape, roll indicator, speed tape (left), altitude tape (right), climb rate bar, air / ground speed, flight mode, waypoint, battery icon, Not Ready to Arm, EKF, VIBE, GPS status, telemetry link bars + radio RSSI, clock, armed state, status message (commit f9ee7cb8, commit ccf36de0, #309), "Logic function text" (commit 268d2de8, #309), flight path marker (#140), airspeed source flag (#142), angle of attack gauge (commit 5bb68cdf), user items (#120)
- **HUD-3** DISARMED / ARMED text; ARMED shows for 5 s after arming, 3 times larger (commit f9ee7cb8, commit 268d2de8)
- **HUD-4** Green "Ready to Arm" indicator (commit c9a00820)
- **HUD-5** Not Ready to Arm: click opens the list of PreArm messages, checks are run again while it is open (commit ccf36de0); messages that differ only in measured values show once, the newest (commit 65b8238b)
- **HUD-6** EKF and VIBE in green / yellow / red, each with a details panel; clicks on these and Not Ready to Arm work on the Cockpit camera's HUD too (commit ccf36de0, #309)
- **HUD-7** Angle of attack gauge (blue / green / yellow / red bar + pointer), shown once the vehicle sends AOA; settings for where green / yellow / red start (0 / 15.6 / 25°); values out of order are flagged and not saved (commit 5bb68cdf, #309)
- **HUD-8** Climb rate bar: height and width set separately, width up to 600 % (#120)
- **HUD-9** Banners in this order: NO VEHICLE, LINK LOST, NO POSITION; NO POSITION avoids covering the armed state where it can (#212)
- **HUD-10** NO POSITION, whatever the source: none reported yet, or the estimator says its absolute horizontal position isn't good or it is in constant position mode; with no estimator report (.bin log) a reported position counts (#212)
- **HUD-11** The clock shows the log's time, in local time, while a log plays (.tlog recording time, .bin GPS time), following seeks and speed (#210, #309)
- **HUD-12** Attitude (roll, pitch, heading) is smoothed only while a log plays, never live (#210)
- **HUD-13** The HUD can be open more than once (#296)
- **HUD-14** No black flash when the HUD tile is resized (#53)

### Flight path marker
- **HUD-15** Red circle with wings and a fin where the vehicle is really going: left / right is drift (heading against course), up / down is flight path angle against pitch; rolls with the horizon (#140)
- **HUD-16** Held within ±20° so it stays on the HUD; hidden under 1 m/s over the ground, when disconnected, or when the position is over 3 s old (log time in playback) (#140)
- **HUD-17** On by default at the HUD center; can be hidden or resized, with a hint to keep it centered (#140)
- **HUD-18** Smoothed over about 300 ms and locked to the horizon; live it glides between messages, or steps with Motion smoothing off; in playback it follows Log Playback's "Smooth playback" switch (#210, #304)

### Speed and altitude tapes
- **HUD-19** Tapes always label their unit (commit 3cf17682); value boxes show whole numbers, at most 3 / 5 characters, fixed font and box size, in front of the color bands (commit ab595412, #120)
- **HUD-20** Autopilot's target on both tapes: a green bar from the current value to the target and a notch over the value box; off the scale, the notch stays at the tape's end and the bar points toward it (#109)
- **HUD-21** Targets hidden while disarmed, when no NAV_CONTROLLER_OUTPUT came for 3 s (e.g. MANUAL); airspeed target only on planes / VTOLs (#109)
- **HUD-22** Speed and altitude targets each have a marker shape (tick default, or chevron), marker size (4-15, default 12) and bar width (2-16, default 5); marker and bar hidden separately (#120)
- **HUD-23** Airspeed color bands: red below stall, yellow stall to minimum, green minimum to maximum, yellow above maximum; each can be hidden; width 2-16 px, default 5 (#120)
  - Each limit comes from a vehicle parameter (defaults AIRSPEED_STALL / AIRSPEED_MIN / AIRSPEED_MAX) or a typed speed; pre-4.5 ArduPlane names (ARSPD_FBW_MIN / MAX) and PX4's (FW_AIRSPD_*) work; read one by one by name, never the full list (#120)
  - Stall 0 or missing: red goes up to the minimum; a band whose limit isn't known is left out (#120)
- **HUD-24** "Default airspeed colors" and "Default target markers" buttons (#120)
- **HUD-25** Airspeed shown: Autopilot's airspeed (default, follows TECS), Reported airspeed, Synthetic estimate ("---" until there is a wind estimate); dimmed when the autopilot isn't flying on the speed shown (#142)
- **HUD-26** The speed target bar measures from the autopilot's own airspeed estimate, not the raw sensor (#142)
- **HUD-27** Airspeed source flag above the speed tape (ArduPlane only): AIR green = sensor in use; SYN green = no sensor set up and TECS_SYNAIRSPEED=1; SYN amber = a sensor is set up but not used; NO SRC amber = neither (#142)
- **HUD-28** MCS reads TECS_SYNAIRSPEED alone on connect (up to 5 tries), never the full list; again after the vehicle restarts; from the log in playback (#142)
- **HUD-29** PX4 and others, or source not known: no source flag, and every speed tape mode shows the reported airspeed (#142)
- **HUD-30** Altitude shown: Relative (above home, default), Absolute (MSL), Above terrain (AGL); applies to every HUD copy and pop-out (#169)
  - "m MSL" / "ft MSL" or "m AGL" / "ft AGL" under the value; Relative shows the unit only, described as "Shown with its unit alone." (#169, #300)
  - AGL comes from the vehicle's TERRAIN_REPORT; "---" without a report, without a vehicle, or over 100 km; relative and MSL show 0 with no vehicle (#169)
  - AGL turns yellow, keeping the last height, after 3 s without a terrain report (log time in playback) (#169)
  - The altitude target bar shifts with the chosen reference, so it always shows the climb or descent still to go (#169)

### User items
- **HUD-31** "Add user item": a line of your own text (up to 80 characters) with a live value after it or where {value} is written; "None (text only)" possible (#120)
- **HUD-32** Sources: the main readouts (with Time in Air, Time in Air (H:M:SS), Total Dist Flown (#211)), about 480 more (second GPS, IMUs, ESCs, batteries, RC inputs, geofence distance, gimbal ground point…), or any NAMED_VALUE the vehicle sends (heard ones listed, or typed) (#120)
- **HUD-33** Source picker with a search box ("Find a source…", words in any order) and group headings (#120)
- **HUD-34** Source `rcin3Percent`, once `ch3percent`: RC input 3 within RC3_MIN..RC3_MAX, not throttle output; saved HUD items and graph lines with the old id still load (#120, #211)
- **HUD-35** Options: decimals (Automatic or 0-7), align left / center / right, color, Show the unit; an unknown value shows "--"; the first source picked fills an empty text (#120)
- **HUD-36** A new item appears mid-HUD under the horizon; Hide keeps it, "Delete item" asks first; Reset HUD hides user items without deleting them (#120)

### SETTINGS > AHRS / HUD (editor)
- **HUD-37** Drag, mouse wheel resizes (both sides of the climb bar), arrow keys nudge, show / hide list, size slider, Reset HUD; sample data or the vehicle's (commit ccf36de0, #120, #309)
- **HUD-38** Snapping, guides, grid and saved HUD presets (commit c9a00820, #309)
- **HUD-39** Default shape "Match DATA HUD" previews 1:1 with FLIGHT's HUD size; other shapes for checking; elements always stay fully inside the HUD (commit 7649ccd5)
- **HUD-40** Per element: size, X / Y position in %, Center left-right / up-down, Hide / Show, Reset element (#120)
- **HUD-41** Arranged by side: left column has presets, Reset HUD, the elements in the HUD's left third and the Speed tape settings; right column the right third's elements, Altitude tape, Angle of attack gauge and Horizon settings; under the HUD the middle third's elements as chips and Add user item (#142)
- **HUD-42** Selecting an element opens its settings in the column on its side; elements change lists when dragged across; under 1000 px wide the HUD is on top at full width, the two columns under it (#142)
- **HUD-43** The HUD elements list collapses; the selected row scrolls into view; sections alternate in shade (#120)
- **HUD-44** Horizon (AHI): sky, ground and horizon-line colors, or a .png / .jpg background image that rolls and pitches (middle = horizon); warning if the image can't be saved (commit 2cb4b470, #309)
- **HUD-45** The sample vehicle is at Meigs Field (#21), with a course (#140) and a terrain report, so the marker and AGL show something (#169)

### Background: video and Synthetic Vision
- **HUD-46** HUD tab's Tab settings > Background: Horizon, Synthetic Vision, or any of your video streams; "Add a video stream…" / "Edit video streams…" lead to the settings page (#296, #309); WebRTC streams too (#320)
- **HUD-47** Each HUD tab has its own background; where a profile's stream doesn't exist the HUD shows its horizon (#296)
- **HUD-48** Without a picture the HUD draws its own horizon and says "No video" (#296)
- **HUD-49** "Crop to fill" button at the top left of a HUD showing video, on by default: on, the video fills the HUD with its edges cut off; off, the whole picture shows (#296, #309)
- **HUD-50** Synthetic Vision has its own Layers; without a position it says NO POSITION over the HUD's own horizon (#309)
- **HUD-51** Synthetic Vision's map credits are behind an "i" in the bottom left corner: a click shows them, another folds them; open, they cover the battery readout; the other maps keep their full credit line (#319)
  - Not checked by the author: whether Google / Bing terms allow the folded credit when their imagery is chosen (#319)

### New in the Rust app
- **HUD-52** HUD elements that would be under the "i" (by default the battery) move just right of it, only over Synthetic Vision (#319)

### Replaced or removed on purpose
- **HUD-53** Synthetic Vision as a panel of its own: a HUD background (#296)

## Flight panels

### Quick
- **FLT-1** Big readouts; default Altitude, Ground Speed, Dist to WP, Yaw, Vertical Speed, Dist to Home in 2 columns; pick what each box shows (commit f9ee7cb8, #309)
- **FLT-2** Right-click: "Set view count…" (columns × rows, up to 6 × 12); boxes stretch to fill; readouts in hidden boxes are kept (#2)
- **FLT-3** Right-click on a box: "Change color…" with swatches, a custom color and Default, saved per box (#2)
- **FLT-4** Right-click: Text size…, 50–200 % in 10 % steps, saved per panel copy and in profiles (#209)
- **FLT-5** Label and number grow to fill their box (number about 56 % of the height, label about 14 %), never past its width; all labels are the same size (sized for the longest), in the main text color (#209)
- **FLT-6** Values are sized as if at least 4 characters long, so the text does not jump between 9.5 and 10.5 (#209)
- **FLT-7** Rows are at least 44 px tall, past that the grid scrolls (#209)

### Readouts and Status
- **FLT-8** Status: every telemetry value in a compact table (commit f9ee7cb8, #309)
- **FLT-9** Readouts for Quick, Status and logic: Altitude, Altitude (MSL), Ground Speed, Air Speed, Vertical Speed, Dist to WP, Dist to Home, Yaw, Heading, Roll, Pitch, Throttle, Current WP, Nav Bearing, Target Bearing, Crosstrack Err, Alt Error, Speed Error, Battery, Current, Battery Left, GPS Fix, Satellites, HDOP, Latitude, Longitude, Mode, Link Quality, Packets Lost, System ID (commit f9ee7cb8); Wind Speed, Wind From (commit 3cf17682); Angle of Attack, Sideslip (commit 5bb68cdf); Terrain Height, Above Terrain, Terrain Pending, Terrain Loaded (#92); "Airspeed Source" (also a logic input), "Synthetic Airspeed" (#142)
- **FLT-10** Speed Error is target minus current in m/s on every firmware (ArduPilot's cm/s and PX4's sign corrected) (#109)
- **FLT-11** Time in Air (whole seconds, unit sec), Time in Air (H:M:SS) (no leading zero, `0:5:07`) and Total Dist Flown (user's distance unit): counted from arming, reset at each arm, readable after landing, absent until a position has been heard (#211)
- **FLT-12** terrainHeight and heightAboveTerrain have no value once the terrain report is stale, also in graphs and logic; the gimbal ground point then uses height above home (#169)

### Messages
- **FLT-13** Vehicle messages and GCS events, newest first, with time, source and severity as the vehicle sends it (autotune lines stay ERROR); filter Everything / Info and above / Warnings and errors / Errors only; Clear (commit f9ee7cb8, #109, #309)
- **FLT-14** Every command sent is written as "Sent: …" or with the reason it failed (commit f9ee7cb8, #21)
- **FLT-15** Terrain areas MCS can't send (downloading / offline / no data) are named, one line per area (#92)

### Pre-arm, EKF and vibration panels
- **FLT-16** Opened from the panel menu or by a click on the HUD (#309)
- **FLT-17** Pre-arm checks: a failure drops out 15 s after the vehicle last reported it, on time even with no new message (list re-checked every second); while open and disarmed, MCS asks for the checks again every 5 s (#182)
- **FLT-18** "Fix ›" on a failure opens the VEHICLE page that fixes it; failures no setting fixes (wait for GPS, reboot) have no button (#201)
- **FLT-19** Explains "waiting for terrain data": which areas are missing, or that every block is loaded but the autopilot has no position or home (#92)
- **FLT-20** Vibration: each IMU's clipping shows "+N in 10 s" while its count is rising, cleared 10 s after it stops; the total since boot stays beside it (#202)
  - In the first 10 s the label says how long it has watched ("+3 in 4 s"); a count that goes down (reboot) or another vehicle starts over; hover gives both numbers (#202)

### Mission, Data Graph, Gyro / Accel
- **FLT-21** FLIGHT's Mission tab: the same table marks as MISSION (firmware fallbacks, Loiter Time warning, terrain and steep marks) (#70, #82) and the same Read, Write and Write Fast (one shared toolbar) (#307, #308)
- **FLT-22** Data Graph with PID "Stream" check boxes (#309)
- **FLT-23** Gyro / Accel: "ArduPilot check" checkbox in the toolbar, on by default, kept per panel copy (#180, #309)
  - On: a line above the graphs says what the pre-arm check would ("✓ Gyros consistent" / "⚠ Accels inconsistent"), each IMU's largest difference from the primary in the last 10 s against its limit, and how long until it would pass (#180)
  - Limits: gyros 5 °/s; accels ARMING_ACCTHRESH if parameters were read, else 0.75 (said in the hover), ×3 for IMU 3, Z half; a failure holds until 10 s of agreement; never starts a parameter read (#180)
  - On, Differences graphs each sample's difference from the primary, not smoothed, and hides the per-axis spread badges; off, the averaged view (5 s, 1 s on Differences) with spreads (#180)
  - Tooltip explains both methods, the 10 s hold, and that MCS sees only the samples the vehicle sends; primary is the first IMU that sends (#180)

### Spoken alerts (SETTINGS > General)
- **FLT-24** Master checkbox off by default, options under it greyed out until on; voice choice, speaking rate (0.5 to 2), Test voice; logic functions' Say uses the same voice (#144)
- **FLT-25** "Armed" / "Disarmed"; mode changes ("Mode Loiter"); waypoint reached (off by default); link lost / regained (#144); joystick stopped by itself, its own option (#155)
- **FLT-26** Low battery: at a percent and / or a voltage (default 20 %), repeated each minute while armed, also said if already low when the vehicle is first heard (#144)
- **FLT-27** Failsafes: critical or emergency state, fence breach, any vehicle message about a failsafe whatever its severity (#144)
- **FLT-28** Vehicle messages of a chosen severity or worse (default Critical), the same one at most once a minute (#144)
- **FLT-29** Altitude and distance-from-home callouts while armed, every N in display units ("Altitude 400 feet"); off by default (#144)
- **FLT-30** Only changes are said, nothing about the state when first heard except a low battery; silent during log playback; with several vehicles each line starts "Vehicle 2, …" (#144)
- **FLT-31** The same line within 3 s is skipped, new lines past 4 waiting are dropped; turning alerts off or starting playback also drops the alerts waiting, but a logic Say goes on (#144)

### Changed on purpose in the Rust app
- **FLT-32** Gyro / Accel leaves out an IMU that isn't there (nothing but zeros, and a sensor id `INS_ACC3_ID` / `INS_GYR3_ID` of 0): neither drawn nor compared, so no false "Accels inconsistent" (#357)
  - With parameters not read, an accelerometer that reads only zeros counts as missing, and its gyro too if it also reads only zeros; a gyro's zeros alone don't count (#357)
  - A broken IMU (has an id, reads only zeros) still shows and still fails the check (#357)

## Actions

### Default tiles
- **ACT-1** Arm / Disarm with Force ("Bypass pre-arm checks / disarm in flight"), armed indicator, mode list + Set Mode, quick mode buttons (current mode highlighted), RTL; arm, disarm and RTL ask with a second click within 3 s (commit f9ee7cb8)
- **ACT-2** Quick modes: Plane Auto, Loiter, RTL, FBWA, Manual, QLoiter, QLand; Copter Auto, Loiter, RTL, AltHold, Stabilize, Land, Brake; Rover Auto, Hold, RTL, Manual, Loiter; Sub Manual, Stabilize, AltHold, Surface; PX4 Auto, Loiter, RTL, Position Control, Auto: Landing (commit f9ee7cb8)
- **ACT-3** Colors show the vehicle's state: armed = green (button says "Disarm"), disarmed = red ("Arm"); servos active = green, safed = red; the confirm prompt is red in both (commit a69b5979)
- **ACT-4** Force is for one command: sending Arm / Disarm unticks it, whatever the vehicle answers (#128)
- **ACT-5** Force Arm sends 2989 to ArduPlane, ArduCopter, ArduRover and ArduSub, so it works on ArduPilot 4.5 and older; PX4 and unrecognized firmware get 21196; Force Disarm sends 21196 on every firmware (#256)
- **ACT-6** Hardware safety switch button "Servos Safed" / "Servos Active" beside the armed indicator; hidden when the vehicle doesn't report it; safing = click then hold 3 s, making live = click twice (commit d0550463)
- **ACT-7** Mission item drop-down with Execute; "Execute Previous WP" / "Execute Next WP" (commit c9a00820, commit 3cf17682)
- **ACT-8** Restart Mission beside Execute: goes to item 1 on ArduPilot, item 0 on PX4; flight mode not changed; "Restart from 1?" then second click; greyed out with a tooltip until a mission has been read; layouts of your own add it from the Mission group (#15)
- **ACT-9** Change Speed (notes that ArduPlane needs Auto / Guided), Change Altitude with Relative / MSL / Terrain frame, Set Loiter Radius (keeps the counter-clockwise sign); in display units (commit 268d2de8)
- **ACT-10** Reboot Vehicle, above Force on the default grid; purple; asks in a confirm window by default; sent while armed too (the autopilot refuses and Messages says so) (#128); refused while a Copter's ESC_CALIBRATION is 3 (#259)
- **ACT-11** Do Action: a list of ready-made commands and a button that sends the picked one, with confirmation; picking another while it is asking starts over (#128)
  - The list is the one Buttons & Switches and Logic Functions offer, with return to launch, loiter, ADS-B ident, scripting stop / restart, high latency on / off, format the SD card; Auxiliary function is left out of Do Action (#128)
- **ACT-12** Default grid: Mission item + Execute and Mode list + Set Mode 2 columns wide; changed or locked grids stay as they are, new tiles wait in the button bank (#128)

### Arranging the tab (SETTINGS > Actions tab)
- **ACT-13** A grid of tiles arranged only here: columns × rows, live preview, drag to move, drag the corner to span cells, only onto free cells, add / remove tiles, headings with text and info, "Lock grid" (commit b740cdad, #309) [never on real hardware]
- **ACT-14** Button bank beside the grid: drag a tile onto free cells to add, back onto the bank to remove, "Hide used", double-click or Enter adds at the first free spot (#46)
- **ACT-15** Presets: Main plus up to 8, each ticked for vehicle types (one preset per type, Main covers the rest); the tab shows the connected vehicle's preset (#46, #309)
- **ACT-16** "Always this mode" tile lists every firmware's modes (#46)
- **ACT-17** Your own buttons and switches are tiles too, one bank entry each; deleting one removes its tiles from every preset (#46, #309)
- **ACT-18** Joystick on / off tile (#155, #309)
- **ACT-19** Button colors for tiles and your own buttons and switches (the same editor on SETTINGS > Buttons & Switches): quick picks from MCS's own buttons, a custom color, or Default (#128)
  - Text is black or white, whichever reads better; asking to confirm stays red; an active mode or a switch that is on shows as a ring (#128)
  - Arm / Disarm and the safety switch can't be recolored (#128)
  - Your buttons' colors also show on FLIGHT's Logic Controls and go with logic export / import (#128)
- **ACT-20** On the tab, rows are normal button size; if the panel is too short, rows and text shrink to fit, no scrolling (commit b740cdad)
- **ACT-21** Holding a button works where that is its confirmation style (#309)

### Fly To Here
- **ACT-22** Flight Map right-click "Fly To Here": the point at the current altitude relative to home, in Guided; asks "Fly here? Click again" by default (#21)
- **ACT-23** "Fly To Here Alt…": popup with the point, altitude (in your units, prefilled with the current one and selected) and frame Relative / Absolute / Terrain (starts as the Mission table's); Enter flies, Esc cancels; Fly needs no confirmation by default (#21)
- **ACT-24** Switches to Guided first and waits up to 3 s; if the vehicle doesn't switch, nothing is sent and the message says which mode it is still in (#21)
- **ACT-25** On PX4 both entries are greyed out with a note why (#21)

### Changed on purpose in the Rust app
- **ACT-26** The list beside Set Mode: a pick lasts until the vehicle's mode changes, for whatever reason, then it shows the vehicle's mode again; a refused mode stays picked to try again (#342)
- **ACT-27** Change Speed and Change Altitude use the box as typed, no Enter needed first (#336)
- **ACT-28** Fly To Here and Change Altitude ignore the vehicle's answers to another ground station (#372)

### New in the Rust app
- **ACT-29** Text takes the largest size that fits its tile, up to 40 pt: buttons, ARMED badge, own buttons, Joystick On / Off, lists, numbers, units, labels, headings; SETTINGS > Actions tab draws the same tiles (#354)
- **ACT-30** Buttons beside a list or field (Execute, Set Mode, Change Speed…) widen for larger text, normally to 40 % of the tile at most (#354)
- **ACT-31** A field keeps one text size while typing; row heights are unchanged; buttons don't resize when clicked, a question shrinks to fit (#354)
- **ACT-32** Open lists have larger lines and use the room above or below, not a fixed 400 pt (#354)

### Replaced or removed on purpose
- **ACT-33** Sections reordered with ▲ ▼ on the tab (commit 268d2de8): the grid (commit b740cdad)

## Maps 2D

### Map panel and modes
- **M2D-1** One Map panel for every map, in 2D or 3D; each tab opens as a Flight Map, Mission Map or Log Map (#224); each tab remembers its own view, type and layers (commit f9ee7cb8, #193); a new copy starts where the first one looks
- **M2D-2** A map with no valid saved view starts at the last simulator start location, else Meigs Field (commit bc897ee6)
- **M2D-3** "Edit plan" on a Flight Map (Tools and right-click menu) switches it to Plan mode until Done; not saved, a restart opens in Flight; Flight mode never edits the plan (#224)
  - Orange frame and "Editing the plan" banner while switched (#224)
  - While armed, any map in Plan mode shows the red banner "Vehicle armed: you are editing the plan. Write sends it to the vehicle."; Write still asks for confirmation (#224)
  - Switching back to Flight does not re-center on the vehicle (#224)
- **M2D-4** Switching 2D / 3D never moves you: 3D opens on the 2D map's center at the same scale, 2D comes back to the ground in the middle of the 3D view; if nothing moved in 3D, 2D is exactly as it was (#272)
- **M2D-5** Several 2D maps at once (#309)

### Controls and layout
- **M2D-6** Controls in the same three places on every map: Tools (narrow icon column with short names, top left, only where there are tools), View (top right, under zoom and compass), Layers (last button of the View column); zoom and compass buttons follow the theme (#193)
- **M2D-7** Flight Map: Clear track and Edit plan in Tools; 3D, Follow and Center in View (commit f9ee7cb8, #193, #224); Center zooms to at least 16
- **M2D-8** Mission Map: Fit in View (#193); all the add tools at once, then Box and Lasso (#193, #224)
  - Changed since: Home, Waypoint, Box and Lasso in the column, the others in four groups (places, survey, fence, overlay): a click takes the one used last (its picture under the group's name, its own name while in hand), its arrow or a right-click shows the rest
- **M2D-9** Survey polygon, circle and line are a group of their own in Tools, in the survey color, the same in 2D and 3D (#274)
- **M2D-10** Drawing an area or fence polygon: point / corner count and Finish in a small fixed-width box beside the tool column, level with the tool's group; the column never moves or resizes, Finish stays put (#303)
  - Gone on Finish, Enter or Esc; the same on the Mission Map, its 3D view and Edit plan, for Survey polygon, Survey line, Inclusion and Exclusion (#303)
- **M2D-11** Follow keeps the smoothed vehicle centered: on by default, dragging the map or Jump to turns it off (commit f9ee7cb8, #99, #194); one setting for the 2D and 3D views (#272)
- **M2D-12** The first position of a vehicle centers the map on it once (zoom 15 or closer) (commit f9ee7cb8)
- **M2D-13** Endless panning: a drag that reaches the map's edge moves the cursor to the opposite edge and goes on; all maps and pop-outs; not for marker drags (#11, #309)
- **M2D-14** Zoom level under the +/- buttons, in tile levels as Mission Planner numbers them (commit ab595412)
- **M2D-15** No black flash when a map tile is resized (#53)

### Readouts
- **M2D-16** Bottom-left stack, bottom up: attribution (always open), cursor coordinates, ground elevation, scale; dashes until the mouse reaches the map, so nothing moves; same on every 2D map (#18)
- **M2D-17** Cursor coordinates in the chosen position format; hovering shows all formats (#61, #64)
- **M2D-18** "Ground": terrain elevation (MSL) under the mouse in the altitude unit; "zoom in for terrain" below level 9 (commit ab595412); its tooltip explains offline, zoom in and sea cases (#98), names the terrain dataset and says when it fills a gap (#166)
- **M2D-19** Scale drawn as a ruler: length above a bar with end and middle ticks (#18)
- **M2D-20** Wind compass on the Flight Map from the vehicle's estimate (ArduPilot and PX4), just left of the View column; hidden until wind is reported (commit 3cf17682, #193)
- **M2D-21** Chart edition and the radar loop's age and player stay in view under the tools, not in the Layers panel (#193)

### Layers
- **M2D-22** Layers panel: base map (type, source, overlay, opacity), then a switch with its legend color for each thing drawn (#193)
- **M2D-23** Flight Map layers: On vehicle (mission, fence, rally), Plan (mission, fence, rally), and On this map: track, heading, target bearing, overlays, plugin drawings, simulator start, expected path, ADS-B traffic (the same setting as "Display on Flight Map" on the ADS-B page) (#193, #224)
- **M2D-24** The Flight Map shows both On vehicle and Plan by default; the Mission Map shows Plan and can turn On vehicle on; the list being edited there cannot be hidden (#193, #224)
- **M2D-25** Hidden layers are remembered per map copy and carried in UI profiles (#193)

### Vehicles and track
- **M2D-26** Vehicle icon per type, turned to heading: selected red, others yellow, lost link gray; home "H"; a click selects the vehicle (commit f9ee7cb8)
- **M2D-27** Icons, heading line and target-bearing line move smoothly between messages on the Flight and Mission Maps: carried on at most 1 s (a stalled link stops the icon), corrections faded over 300 ms, jumps over 500 m not faded; they turn with the attitude yaw (true north) (#194)
  - Motion smoothing (on by default) off: they step with each message instead (#304)
- **M2D-28** Heading line, and target-bearing line while armed: 200 px, fixed to the icon, theme colors (commit f9ee7cb8, #194)
- **M2D-29** Target-bearing line points at the target point itself and turns smoothly; a new waypoint or moved Guided target shows at once; within 10 m or 1 s of the point the reported bearing is drawn (#194)
- **M2D-30** One track per vehicle, shared by 2D and 3D, time-stamped, purple; a point at least every 1 m; position jumps of several kilometers are ignored (commit f9ee7cb8, #1, #203, #224)
- **M2D-31** Track length: 50, 200, 500, 1,000, 2,000, 5,000, 10,000 or 20,000 points, default 500, oldest go first; a menu beside the Track switch in Layers; one setting for 2D and 3D, carried in profiles (#190)
  - A shorter length trims at once; an invalid saved value is the default, none goes above 20,000 (#190)
- **M2D-32** Clear track on any map, 2D or 3D (Tools or right-click menu), clears it on all (commit f9ee7cb8, #190, #272)
- **M2D-33** Guided target: green pin after Fly To Here is accepted, dashed green circle of the loiter radius (`WP_LOITER_RAD` on Plane, `LOIT_RADIUS` on Rover; Copter pin only); hover shows point, altitude, frame and radius; stays until the mode changes, disconnect or a new point (#21)

### Mission and plan drawing
- **M2D-34** The vehicle's mission, fence and rally points are read on connect and drawn on the Flight Map (#1)
- **M2D-35** Vehicle's mission yellow, plan cyan on every map, 2D and 3D, each line with a dark outline (#224)
- **M2D-36** When the two are the same they are drawn once; a mission with an RTL counts as the same only if the rally points are too (#224)
- **M2D-37** When they differ the vehicle's line is wider and the plan's dashed; the plan's waypoints keep their numbers (dashed outline), the vehicle's become dots (#224)
- **M2D-38** Status box (legend): names each line drawn and says "Plan matches vehicle" / "Plan differs from vehicle", with a warning outline while they differ; compares only when both are shown (#224, #307); top left under the tools
  - Allows for what ArduPilot changes when it stores a list, so an unchanged list counts as the same (#307)
  - Second line, live: "Home matches", "Vehicle home 220 m away, 15 m higher" (or lower; amber), or "No vehicle home yet" (amber); FLIGHT map, MISSION map and 3D (#307)
- **M2D-39** Legs are great circles and take the short way across ±180°; Fit frames the curved route (#3)
  - Changed since: a mission's legs are the lines ArduPilot's vehicle type flies, great circles only for PX4 or where a Copter, Rover or Sub has no home; near a pole Copter's, Rover's and Sub's can go the long way round. So too in MIS-8, MIS-9 and TERR-12 (#425)
- **M2D-40** Longitudes stay within ±180° when clicking or dragging on a repeated copy of the world: waypoints, home, simulator start, cursor readout (#3)
- **M2D-41** Dashed loiter / acceptance radius circles (commit c9a00820)
- **M2D-42** Chevrons on loiter circles show the direction flown: clockwise, or counter-clockwise for a negative radius; none on acceptance circles or for rovers; Flight and Mission Maps and the guided target circle (#56)
- **M2D-43** Plane loiter circles as flown: a radius of 1 m or less uses `WP_LOITER_RAD` (60 m if that is 1 or less); a negative item radius is counter-clockwise, else `WP_LOITER_RAD`'s sign sets the direction (#56, #70)
  - Loiter Time circles are drawn at `WP_LOITER_RAD` whatever radius was typed (#70)
  - Circles from firmware fallback radii are drawn faint; copter / rover radius 0 stays 0 (#56, #70)
  - Unknown `WP_LOITER_RAD`: circle drawn faint at an assumed 60 m, "assumed" in its mark, never saved into the mission (#124)
- **M2D-44** A plane's LOITER_TURNS of less than one turn is drawn only where it is flown (2D and 3D; the Mission Graph follows the same arc) (#302)
- **M2D-45** Loiter with Exit tangent 1 (Plane): the leg to the next waypoint is a solid line from where the plane leaves the circle, with no line from the center; it is part of the path (#56, #302, #309)
- **M2D-46** Dashed mission lines mean conditional ones only: DO_JUMP and the return after RETURN_TO_LAUNCH (#302), orange dashes alternating with their mission's color, with labels (commit c9a00820, #224)
- **M2D-47** Leg back after RETURN_TO_LAUNCH: arrowhead and label ("11 ↪ H", "↪ R2") to home or the rally point it picks, on Flight and Mission Maps, lit with its row (#124)
- **M2D-48** Copter SPLINE_WAYPOINT legs are drawn as the curve flown, a plane's straight (#124)
- **M2D-49** "i" badge on a waypoint's marker (both maps) where a copter stops at a spline because the frame changes between Terrain and not; hover says why (#124)
- **M2D-50** Hovering the Mission Graph puts a marker on the Mission Map and lights the leg (#104)

### Expected path
- **M2D-51** "Expected path" in Layers > "On this map", off by default: an estimate of what an ArduPlane will fly (turns, loiters, climbs; still air); the Flight Map draws the selected vehicle's mission, the Mission Map the plan as you edit (#305)
- **M2D-52** Drawn over the mission and under the flown track (#305)
- **M2D-53** A loiter tighter than the plane can turn gets a red "Too tight: min ~…" label, as in 3D; its tooltip says the plane may keep circling and never go on (#305)
- **M2D-54** ArduPlane only, needs the vehicle's parameters; otherwise the switch is gray and its tooltip says why (#305)
- **M2D-55** One switch per Map tab, shared by 2D, 3D, Flight and Plan, carried in profiles; not on the Log Map or Synthetic Vision (#305)

### Right-click menu, measuring, simulator start
- **M2D-56** Flight Map menu, the same in 2D and 3D: position, Fly To Here, Fly To Here Alt…, measure distance, Jump to…, Set simulator start here, Edit plan, Clear track (#272)
- **M2D-57** Menus stay open until a click outside, Esc, choosing an item or leaving the app (#23); Follow re-centering doesn't close them, only your own drag or zoom (#21)
- **M2D-58** A right-button drag that turns the map does not open the menu when it ends; a plain right-click does (#224)
- **M2D-59** Menu, Fly To Here messages, guided target pin and simulator start show positions in the chosen format (#61, #64)
- **M2D-60** Measure distance on Flight and Mission Maps (commit c9a00820): several legs, a label per leg halfway along it and a total; follows the great circle, short way across the date line (#23)
  - In meters: from 1 km shows km, 2 significant figures below 10 km (9.2 km), whole km above; ft, mi, nm unchanged (#23)
- **M2D-61** "Jump to…" after Measure distance: decimal degrees, DMS, UTM or MGRS; works offline (#99)
  - Centers at zoom 15 or keeps a closer zoom; bad text shows "Not a position MCS reads."; the last text is kept (#99)
- **M2D-62** "Set simulator start here" and a "Simulator start" layer (off by default) with a flag, not a home "H", on Flight and Mission Maps in 2D and 3D (#224, #272, #275)
  - The flag can't be dragged; it is moved from the menu or the Simulator panel (#275)

### Editing the plan on the map
- **M2D-63** A leg shows the pointer cursor; a click selects its two waypoints (Ctrl adds them) and doesn't add a waypoint (#65)
- **M2D-64** Right-click a waypoint to lock its position or altitude, a leg to lock distance, bearing or climb angle; on a selected row it applies to the whole selection; one undo step each (#65)
- **M2D-65** Marker badge and hover text show only that waypoint's own locks; a leg's locks show as a band on the leg (#65)
- **M2D-66** Shift+click on a marker selects the run from the last clicked one, Ctrl+Shift+click adds the run; mission, fence and rally points; Shift+drag on empty map draws a selection box (#96)
- **M2D-67** ⊕ insert markers (mission legs, fence edges) are hidden until the mouse is within 60 px, then at full opacity, also when the map moves under a still mouse; hovering fills them yellow; always shown on touch screens (#150)
- **M2D-68** Loading a .waypoints file zooms the Mission Map to fit what was loaded, as Fit does; a fence / rally file fits that list; the Flight Map doesn't move (#77)
- **M2D-69** The Mission Map menu has no Clear item; clearing is the Mission panel's Clear button, which asks first (#62)

### ADS-B and plugin drawings
- **M2D-70** ADS-B traffic on the Flight Map: icon turned to heading, by type (airplane, helicopter, glider, balloon, drone), callsign under it (#44, #309 [made-up data only])
- **M2D-71** Alert color for traffic within 2 nm and ±1000 ft of the selected vehicle (defaults), or squawking 7500, 7600 or 7700 (#44)
- **M2D-72** Hover: ICAO, callsign, type, squawk, altitude (GNSS or baro), speed, vertical speed, heading, distance, relative altitude, in your units (#44)
- **M2D-73** Faded after 10 s unheard, forgotten after 60 s, at most 500, cleared on disconnect (#44)
- **M2D-74** SETTINGS > ADS-B traffic: display on / off, icon style, size, color, label; alert color and distances; filter by distance, altitude band or ± the vehicle, type groups with live counts; hide after N s unheard (#44, #309)
- **M2D-75** Plugin drawings (GeoJSON shapes, draggable markers) on Flight and Mission Maps with "Plugin: <name>" in the attribution (#49, #309)
- **M2D-76** Ground stations and KML overlays on the maps (#309)

### Replaced or removed on purpose
- **M2D-77** Separate Flight Map, Planner Map, Start Position, 3D Flight Map and Log Review map panels: one Map panel (#224)
- **M2D-78** The maps' Online box (commit f9ee7cb8): the network status is the one switch (#152)
- **M2D-79** Track of 5000 points (commit f9ee7cb8): the track length setting (#190); magenta track and heading / bearing legend: purple and theme colors, in Layers (#194, #224)
- **M2D-80** One add tool at a time by list (#193): all at once (#224)
- **M2D-81** Dashed orange line from the circle for Exit tangent (#56), and counting it among the orange dashes (#224): solid leg (#302)
- **M2D-82** "Sim start" tool on the Flight Map, with a draggable flag and Esc to cancel (#272): removed by #275
- **M2D-83** Mission legend in the bottom-right corner (#18): the status box at the top left (#224)
- **M2D-84** Wind compass moving below the VFR chart date (commit 7dc54208): beside the View column (#193)

### Changed on purpose in the Rust app
- **M2D-85** **+** and **−** zoom also while the map follows the vehicle (#336)
- **M2D-86** Curved lines and circles are smooth at every zoom; dashes run along the whole path (#309)
  - Loiter circles are the mission line in dashes, at full strength wherever the radius comes from (M2D-43 drew some faint), with larger chevrons; acceptance circles are stronger too, but stay quieter than loiters

### New in the Rust app
- **M2D-87** A very quick click places a point where it was pressed and never drags the map (#309)
- **M2D-88** Antenna LOS also on 2D maps (Mission Map, Flight Map): the path in its colors, labels, a line from each ground station to the vehicle, each station's status under the mouse (#344)
  - One setting for 2D and 3D (`map3d.antennaLos`), at the bottom of Layers; not on the Log Map or Synthetic Vision (#344)
  - Blocked stretches are drawn over every other line; unknown (gray) over clear (green); the hover text is of the line on top (#344)
  - Labels that would cover each other are one, lengths added up: "Blocked 21715 m (3×)"; one that would cover a worse one's is left out until zoomed in (#344)
- **M2D-89** Globe switch in Layers of every 2D map (Flight, Mission, Log), off by default: zoomed out, the map is the Earth from far away, north up; flat again from about zoom 14 (#375)
  - Per map; a map opened beside another starts with that one's; carried in profiles (`omniMap.globe`, `omniMap.planGlobe`); not in 3D or Synthetic Vision (#375)
  - Missions, overlays, markers, measuring and tools work on it; the map's tiles end at 85° latitude, with streaks from there to the pole (#375); lines go on toward it, and waypoints can be placed and dragged up to 89.99° (#425)
  - A drag or zoom keeps the ground under the mouse but never spins or jumps near a pole or the edge: close to a pole the ground slips a little; zooming in and back out returns to the same view, except very close to a pole (#380)
  - Behind it the real stars to magnitude 6.0, in their colors: those behind the Earth now, by the computer's clock, seen from above the middle of the map; the Log Map shows today's too; no Sun, Moon, planets or Milky Way

## Maps 3D

### Panel and controls
- **M3D-1** 3D button, first of the top-right View buttons, switches a tab between 2D and 3D in Flight, Plan and Review; the tab keeps it, and its 3D settings (#165, #224); on the Log Map it shows the log's tracks and vehicle (#309)
- **M3D-2** View buttons: Orbit, Chase, Cockpit, back to the vehicle, HUD; Fit while editing; Clear track in Tools (#190, #193, #272)
- **M3D-3** Layers > Terrain: ground, exaggeration 1–5× (default 3×), fog (default off), grid, contours; base map choices when Ground = Map (#165, #193, #213, #309)
- **M3D-4** Layers > On this map: mission, Waypoints (default on), terrain warnings, fence, track, heading, target bearing, simulator start, overlays, expected path, Antenna LOS (#165, #190, #213, #219, #223, #272)
- **M3D-5** Settings kept per panel copy: camera, exaggeration, fog, Waypoints, HUD (default on) (#165)
- **M3D-6** Wind dial in the same place as on the 2D map; it turns with the camera (#219)
- **M3D-7** Position and ground height under the mouse, as in 2D (#272)
- **M3D-8** Not in 3D (2D only): other vehicles, ADS-B traffic, plugin drawings, separate vehicle / plan layer switches (#165, #272)

### Terrain and ground
- **M3D-9** Terrain within a set radius, 5 to 100 km, default 30 km, separate for the 3D map and Synthetic Vision (SETTINGS > General) (#165, #239)
  - A change applies at once to open views: terrain, contours, grid, color range and the "No terrain for X% of …" note; one radius covers every Map tab copy (#239)
  - The edge eases into a flat plane and fades over 5 km, or a third of the radius when that is less (#165, #239)
- **M3D-10** Squares with no data or only water take the plane's height (no walls or holes); works across the antimeridian (#165); a "no terrain" note when there is little or none (#165)
- **M3D-11** The terrain follows the vehicle (re-centers after 3 km) (#165) and the view, so Jump to reaches anywhere (#272)
- **M3D-12** Ground: elevation colors with hill shading, or any 2D map type draped on it, with the same type picker, sources and overlays (#165, #309); elevation colors scale to the lowest and highest ground in the radius and hide the Terrain and radar overlays (#165)
- **M3D-13** Imagery loads down to each source's own deepest level close to the camera, as in 2D (OpenStreetMap 19, USGS 16, most others 21), added tile servers included (#237)
- **M3D-14** Grid (on by default; 3D map and Synthetic Vision): lines draped every 200 m, every 1 km bolder, out to 30 km, 200 m lines only close by; no jump when the view re-centers (#213)
- **M3D-15** Contours (on by default; both 3D views): every 5th bolder; a round interval in the user's altitude unit, picked from the ground range around the vehicle (about 25 levels, never below 10 m) and named in the switch "Contours (every N ft / m)" (#213)
  - One width on any slope; fade out where too crowded and near the terrain's edge (#213)

### Cameras
- **M3D-16** Orbit: around the vehicle, which it follows, or a double-clicked ground point (glides there); drag turns and tilts (5–88°), right-drag or Shift-drag moves, wheel zooms (40 m to 60 km), arrow keys and +/− once focused; inertia; at least 25 m above the ground; drags wrap at the map's edges (#165, #309)
  - Center button, Home key or double-clicking the sky goes back to the vehicle; the Orbit button's tooltip lists the controls (#165)
- **M3D-17** Chase: 150 m behind and 45 m above the vehicle, following its heading (#165, #309)
- **M3D-18** Cockpit: at the vehicle with its attitude, the HUD see-through over it (no sky or ground), lined up with the terrain; no vehicle model or trail stub in view (#165, #309)
- **M3D-19** With no vehicle only Orbit works; Chase, Cockpit and HUD are disabled until a vehicle has a position; the map then goes to the vehicle, and back to the plan on disconnect (#219)

### Vehicle and track
- **M3D-20** Model per class (plane, VTOL, copter, heli, rover, boat, sub), turned by attitude, a fixed size on screen (#165, #309), always drawn over the lines (#219)
- **M3D-21** Motion is smoothed: carried forward at most 1 s between messages, corrections fade over 300 ms (#165); it steps with Motion smoothing off (#304)
- **M3D-22** In playback the model and camera keep up at 25× and 50×, and hold still when paused (#203)
- **M3D-23** After a disconnect or another link the old vehicle and track are no longer drawn (#165)
- **M3D-24** Track on / off as in 2D (#190); a line of fixed width on screen (#165)
- **M3D-25** Heading and target-bearing lines, for the selected vehicle only (2D: all vehicles) (#272, #309)

### Mission in 3D
- **M3D-26** Mission path in the 2D colors, a fixed width on screen from any angle, antialiased; parts behind terrain drawn fainter, not hidden (#165, #224, #309)
- **M3D-27** Plan and vehicle mission both drawn when they differ: the plan dashed over the vehicle's while flying, both solid side by side while editing; same markers, orange lines (labels and arrowheads) and legend as 2D (#224)
- **M3D-28** Drawn as flown, with the 2D map's and Mission Graph's route model: DO_JUMP loops once, loiter circles once at their altitude, LOITER_TO_ALT as a spiral (turns from `TECS_CLMB_MAX` and cruise speed, else one turn per 500 ft) (#218, #309)
- **M3D-29** Plane loiters are entered radially; exit follows XTrack Tangent (0: from the center to the next waypoint, 1: on the tangent), with a fallback exit when no tangent exists (#218)
- **M3D-30** Numbered waypoint markers as in 2D (H, table numbers, current item green while armed), each with a stalk to the ground (#165, #309); a survey's waypoints have none, as in 2D, but Box and Lasso select them (#274)
- **M3D-31** Terrain-frame waypoints are placed once terrain is known; the path breaks where a height is unknown and fills in when terrain arrives (#165)
- **M3D-32** Waypoint heights use the vehicle's home when the mission's home is unset (#219); with no vehicle home, the plan's, so none vanish, and the status box says "No vehicle home yet: heights from the plan's home" (#307)
- **M3D-33** Lines on the same path don't stripe: mission, line of sight, expected path and track cover each other in that order (last on top) (#219)
- **M3D-34** Dashes on legs thousands of km long get longer instead of crashing or freezing the view; a pattern of zero length draws a solid line (#268)
- **M3D-35** With no vehicle: the plan (mission, fence, rally) around its home, else the last home used, else where the 2D maps start; setting home moves it (#219)
  - The last home used is remembered on this PC and not carried in profiles (#219)
- **M3D-36** The Mission Graph's crosshair shows at the plan's altitude there (#224)
- **M3D-37** Terrain warnings, also on Synthetic Vision: red "!" on the terrain where a leg or loiter goes into the ground, yellow "!" on the path at its lowest point within the caution distance, with the 2D hover text; at a waypoint, a badge on that marker's corner (#223, #309)
  - Layers > Terrain warnings turns the 3D marks off (on by default), separately from the mission (#223)
- **M3D-38** Fence (on by default, both 3D views): the selected vehicle's, draped on the ground, inclusion green, exclusion red (#213)
- **M3D-39** Rally points (the vehicle's or the plan's) are marked in 3D too (#219, #272, #309; the Rust notes call them and Fly To Here in 3D new, but React's code had both)
- **M3D-40** Runway and its approach drawn on the ground, not as a sloped path (#306)
- **M3D-41** KML keeps altitudes and altitudeMode (clampToGround, relativeToGround, absolute; sea-floor modes as ground); ground shapes drape on the terrain, others at their altitudes (#165)
- **M3D-42** Antenna LOS: path colored by the best line of sight, lines to the vehicle, labels, hover (#309)

### Expected path in 3D
- **M3D-43** Layer above Antenna LOS, off by default, not on Synthetic Vision: an estimate from an ArduPlane's parameters (speeds, L1 turns with the bank limit, TECS climb and sink rates, climb behavior) (#219), in magenta (#224)
- **M3D-44** Grayed out with the reason until an ArduPlane's parameters are loaded; MCS does not read them by itself for it (#219)
- **M3D-45** Tooltip: hypothetical performance in still air, not for judging terrain or obstacle clearance (#219)
- **M3D-46** "Too tight: min ~X" label on a loiter tighter than the aircraft can turn (#219)

### Editing and menus in 3D
- **M3D-47** Mission Map 3D has the 2D tools: Home, Waypoint, Rally, Survey, GCS, fence tools, Box, Lasso, Fit, and the selection chips for a selection across lists; the picked tool is the same in both views (#272)
- **M3D-48** Box / Lasso select the markers seen inside the outline; right-drag still moves the view; Fit frames the whole plan with the Orbit camera (#272)
- **M3D-49** Right-click menu: add, insert, set home, fence, rally and survey entries, locks on a leg or waypoint, delete, measure distance (draped on the terrain), Jump to, Clear track, simulator start (#272, #309)
- **M3D-50** Clicking a leg selects its two waypoints; clicking a survey area selects it (#272)
- **M3D-51** Shift+drag on a waypoint or rally point sets its altitude; a tip shows it in the point's own frame, named as in the table: Relative, Absolute (MSL), Terrain, otherwise "Frame N" (not the drawn MSL height) (#243)
- **M3D-52** Home can't be Shift+dragged in height: its altitude follows the ground (#243)
- **M3D-53** Differences from 2D kept on purpose: Shift+drag on the map moves the view (2D: box-selects); the Waypoint tool adds after the selected one (2D: at the end); no insert handles on legs and fence edges (use the menu's insert entry) (#272)
- **M3D-54** Flight Map 3D has the 2D right-click menu, and draws Fly To Here's pin and loiter circle on the terrain (#272)

### Synthetic Vision
- **M3D-55** Its own panel: always the cockpit view with the HUD over it, no camera buttons, one small Layers button top left (#212)
- **M3D-56** Track off by default, exaggeration starts at 1×; its own settings, map overlay included, never change the 3D map; carried in profiles (#212, #218)
- **M3D-57** Map attribution folded behind an "i" in the bottom-left corner; a click opens it, a second folds it (#212)
- **M3D-58** Position lost: a plain HUD with its own sky and ground and an undimmed NO POSITION banner; terrain returns with the position (#212)
- **M3D-59** No vehicle: the HUD with NO VEHICLE, not the plan (#212, #219)

### Replaced or removed on purpose
- **M3D-60** Separate 3D Flight Map panel from the window menu (#165): the 3D button (#224)
- **M3D-61** Yellow trail, "Trail" (#165): "Track" (#190), purple (#224); yellow mission as the only color (#165): yellow and cyan (#224)
- **M3D-62** Imagery only up to level 15 (#165): each source's deepest (#237)
- **M3D-63** Fixed 30 km radius (#165): a setting (#239)
- **M3D-64** Read-only 3D waypoints (#165): the Mission Map's 3D view edits (#243, #272)
- **M3D-65** Simulator Start always in 2D (#224): the flag shows in 3D too (#272)

### Changed on purpose in the Rust app
- **M3D-16** changed: drag moves, as on the 2D map, and right-drag turns and tilts (they were the other way round); a drag let go turns on only a very little; the wheel zooms about what is under the mouse, or about the vehicle while with it
- **M3D-66** No Fog switch or haze, on 3D maps and Synthetic Vision; only the last quarter of the terrain radius blends into the sky, the same at any zoom, and nothing is drawn past it (#376)
  - A saved fog setting is ignored; importing an older profile with one says the setting isn't in this version and was left out (#376)
- **M3D-67** Antenna LOS: a leg whose altitude hangs on unknown ground is drawn gray, not left out, and Layers says how much isn't known (#309)
- **M3D-68** A runway's dashed approach line climbs at its end's Approach angle from the aim point, at the elevation set there; each end uses its own angle (#329)
  - With no angle, or while the height at the aim point isn't known, it stays on the ground; the 2D map and Show distances lines are unchanged (#329)
- **M3D-69** On the Log Map the Cockpit HUD has only the attitude: the track has no speeds (#309) [unsure: what else React's HUD showed there]

### New in the Rust app
- **M3D-70** Over terrain not loaded yet, Terrain waypoints and their legs are drawn as if the ground were at home's height (#309)

## Map sources and data

### Data folder
- **MSRC-1** Mission Planner's map cache folder and layout; anywhere already viewed there works offline (commit f9ee7cb8)
- **MSRC-2** SETTINGS > General > Map and terrain data: default folder or a custom one with the same layout (maps + terrain); maps reload live; status shows the layers and tiles found (commit 268d2de8)
- **MSRC-3** Default folder: the installer's choice, else Mission Planner's, else `%ProgramData%\MCS` (commit f83be0c9)

### Base maps
- **MSRC-4** "Base map" (#224): two menus, the kind (Satellite, Hybrid, Street map, Topographic, FAA VFR Sectional, Other), then its source (Open, Google, Bing, your own); each kind remembers its source; the source menu is always shown at a fixed width, grayed out with one source (#13, #309 [made-up data only])
- **MSRC-5** Open sources by default: Sentinel-2 cloudless 2016 by EOX with USGS imagery in the US; OpenStreetMap; USGS topo; FAA charts (#13)
- **MSRC-6** Google / Bing downloads off by default; turned on in SETTINGS > Online services after a notice about their terms (#13, #152, #309); an administrator can lock them off with registry `HKLM\Software\MCS\CommercialTileDownloads` = 0 (#13)
- **MSRC-7** Google / Bing are in the menus only when the cache has their tiles or downloads are on; cached tiles always show; a saved choice not offered shows the default map and is kept (#13)
- **MSRC-8** Every layer shows its provider's own attribution wording (#13)
- **MSRC-9** Requests identify as MCS with its version and link, not as a browser (#13)
- **MSRC-10** Bottom-right note "<source>: cached only" for every source on the map that can't download now (base map layers, sectional, radar, Terrain overlay data, own servers), on every map (#13, #198, #309)
  - Covers offline, no connection, group Off, Mirrors only with no mirror for the group; the tooltip gives the reason for each source; "Ask first" counts as downloading (#198)

### Own tile servers
- **MSRC-11** Edited on SETTINGS > Online services (#152): listed under a chosen kind, own cache folder, attribution shown as plain text, address checked (#13, #309); may use `{bbox}` (WMS style) (#31)
- **MSRC-12** Kinds "Overlay (static)" and "Overlay (loop)": loop addresses hold `{time}` as ISO 8601, YYYYMMDDHHmm, Unix seconds or ms (UTC), with step, number of frames and publishing delay (#31)
- **MSRC-13** A server that is down fills the log with only a few lines (#16)
- **MSRC-14** They still download in Mirrors only (#198)

### Overlays
- **MSRC-15** Overlay menu: No overlay, Sectional, Terrain, IEM Radar, NOAA Radar, then your own overlay servers; one at a time, shared by all maps (the 3D views have their own), each keeps its own opacity (#31, #39, #218, #309 [made-up data only])
  - Sectional grayed out on the FAA VFR Sectional map type; a removed server's overlay shows nothing, setting kept (#31)
- **MSRC-16** FAA VFR Sectional as a map type (chart over imagery) and as an overlay; levels 8 to 12, US only, cached for offline (commit 5bb68cdf)
- **MSRC-17** Chart cycle of 56 days: older cached chart tiles are fetched again when online; a note shows edition and valid-to date, or "Caution: VFR chart is N days out of date" (commit 5bb68cdf)
- **MSRC-18** Terrain overlay: ground colored from lowest to highest in view, with a legend (#39, #309); credits every dataset it may draw ("Terrain: NASA SRTM", "Terrain: Terrain Tiles (Mapzen; sources)", or both, with links) and reloads when the source changes (#166)
- **MSRC-19** Radar, "For situational awareness only, not a weather briefing." in the tooltips: IEM Radar (continental US, a frame every 5 minutes) and NOAA Radar (continental US, Alaska, Hawaii, Caribbean, Guam, every 6 to 8 minutes), last hour each (IEM: 13 frames) (#31)
- **MSRC-20** Radar loop: play / pause and a frame slider, only for loop overlays; shared by all maps; follows the newest frame until you pick one; stops when no map shows it (#31)
- **MSRC-21** "Latest radar frame is N minutes old", by the time the radar shows; a caution from 15 minutes (#31)
- **MSRC-22** Radar tiles are kept in memory only, never in the data folder (2000 at most) (#31)
- **MSRC-23** A radar service that refuses requests is left alone for 5 minutes: "⚠ NOAA Radar: the service is refusing requests, trying again in N min"; loaded frames still show; frame lists asked at most once a minute; hidden frames load only while playing and never while the map moves (#31)

### Terrain heights
- **MSRC-24** SETTINGS > General > Map and terrain data > Terrain heights, Source: SRTM (ArduPilot), the default, or Terrain Tiles (AWS) (#166)
- **MSRC-25** Fill gaps from the other source, a box per use: Maps, Mission checks, Vehicle terrain data, Simulator home; all off by default (#166)
  - A gap is never filled while the chosen source is still downloading, except for the simulator's one-time home read (#166)
- **MSRC-26** The source is used for the Ground readout, Terrain overlay, mission clearance and home altitude, terrain sent to the vehicle, and the simulator's home; plugins always get the SRTM folder (#166)
- **MSRC-27** AWS Terrain Tiles is its own service in Online services (offline mode, mirrors, policy apply); tiles are kept in `terrarium` in the data folder; heights below -500 m count as sea (#166)
- **MSRC-28** Changing or removing a terrain mirror asks again for tiles the old address didn't have (#166)
- **MSRC-29** Terrain requests in a played back log are not answered and download nothing (#166)
- **MSRC-30** The terrain caution distance can be set (SETTINGS > General) (#309)

### Replaced or removed on purpose
- **MSRC-31** "Sectional" checkbox with opacity slider (commit 5bb68cdf): the Overlay menu (#31)
- **MSRC-32** Google / Bing and tile server settings in CONFIG > System (#13): SETTINGS > Online services (#152)
- **MSRC-33** "Cached tiles only" note for Google / Bing alone (#13): a note for every source (#198)

### Changed on purpose in the Rust app
- **MSRC-34** In 3D the terrain colors end where the 3D terrain does (#309)

## Mission editing

### Tools on the MISSION map (2D and 3D)
- **MIS-1** All tools at once: Home, Waypoint, Rally point, Survey polygon / circle / line, GCS, the fence shapes, Return, RWY, then Box / Lasso; the tool, or the item clicked or dragged, picks the list the Mission panel shows (#224, #272, #274, #306, #309)
  - Changed since: most of them are in groups, see M2D-8 (#420)
- **MIS-2** Tool columns keep equal widths and long names wrap to two lines, so Rally and GCS always stay visible; picking a tool never changes the toolbox's size (#262)
- **MIS-3** Waypoint tool: in 2D a click adds at the end; in 3D after the selected one (#1, #224)
- **MIS-4** Home tool: a click puts the plan's home there, on the ground (#272)
- **MIS-5** Fit (was "Fit mission") zooms to the whole plan, runways included; the live vehicle's position is shown (#1, #306)
- **MIS-6** 2D right-click menu: add / insert waypoint, set home, delete, clear mission, lock items, start a survey, start a runway (#1, #274, #306)
- **MIS-7** Every plan item can be dragged whatever list is shown, home included (#1, #224)
- **MIS-8** ⊕ in the middle of each leg, on the great-circle curve: click inserts a waypoint, dragging drops one where released; it takes the next waypoint's frame and the leg's average altitude (#3)
  - ⊕ on legs and fence edges shows only near the mouse (60 px), all of them for touch or pen; never on short legs (commit e48c2150, #192)
- **MIS-9** Legs are drawn as great circles (#3, #309)
- **MIS-10** Expected path: an estimate of what the plane really flies, a switch in Layers, 2D and 3D (#309)
- **MIS-11** Planning shortcuts work whenever a Plan-mode map is visible (#224)

### Editing in 3D
- **MIS-12** Same tools as 2D: a click on the terrain adds; polygons and survey areas corner by corner until Finish, Esc or Enter (#224)
- **MIS-13** A drag moves a point over the ground at its altitude; locked legs pull their neighbors; one undo step per drag (#224)
- **MIS-14** Shift+drag changes a waypoint's or rally point's altitude, a ground station's antenna height or a fence circle's radius, the value shown beside the pointer; Shift can be pressed or let go mid-drag (#224)
- **MIS-15** Click selects, Ctrl+click adds to the selection, Delete and undo as in 2D (#224)
- **MIS-16** While editing: the plan's fence is draped whatever the vehicle, survey areas in the theme's color, ground stations on masts, handles on fence corners, circles, return point and survey corners; rally points are always drawn (#224)
- **MIS-17** With no vehicle the view holds still while home is dragged, then glides to the new home (#224)
- **MIS-18** Same right-click menu as in 2D (#274, #306)
- **MIS-19** Still not in 3D in the last version: ⊕ insert handles, dashed path of a survey not yet in the mission, Shift+click range selection of markers (#224, #274)

### Mission panel: list, files, vehicle
- **MIS-20** Modes Command / Fence / Rally / Survey / GCS / RWY / Overlay; the selected Command button is yellow (`#ffe14d`), a theme color of its own; the planned path on the map stays cyan (#153, #221, #239, #306, #319)
- **MIS-21** The panel and table are the same on MISSION, FLIGHT's Mission tab and the web planner [web]; Read / Write and Load / Save are in its toolbar, which wraps by group when narrow; several Mission panels can be open (commit 2cb4b470, commit 3cf17682, #189, #309)
- **MIS-22** Vehicle type to plan for when none is connected; home, with "Use vehicle home"; summary of items, distance and vehicle type (#1)
- **MIS-23** WP Radius, Circle radius and Default Alt (+ frame) for new points or when a row's command is chosen, never for existing items; not in Undo (commit 32578b4e, #124)
- **MIS-24** Undo / Redo buttons and Ctrl+Z / Ctrl+Y, one step per drag; undo is per list, so after a mixed delete Ctrl+Z restores the list the table shows (#1, #224)
- **MIS-25** "Unsaved changes" mark; a list edited while its file or the vehicle is being written stays marked; exporting a list or the Mission Planner set marks those lists saved (#1, #168, #309)
- **MIS-26** Clear asks first (#1)
- **MIS-27** Empty mission hint names the "Load" button (#300)

### Home
- **MIS-28** "Set home here", the Home tool, dragging home or typing its position sets its altitude to the ground there, in the same undo step; a typed altitude stays until home is moved again (#106, #272)
- **MIS-29** Homes from a file or the vehicle keep their altitude (#106)
- **MIS-30** A home placed while terrain is offline keeps its altitude; moving it again puts it on the ground (#127)
- **MIS-31** Home as reported by the vehicle is set without an undo step or an unsaved mark (#153)

### Read, Write, Write Fast
- **MIS-32** Read / Write with progress; writing while armed asks ("ARMED: write?", was "Vehicle is ARMED - write?") (#1, #308, #309)
- **MIS-33** Read keeps the plan when the vehicle holds the same list: surveys, locks, selection and undo stay, a toast says so, the list is marked saved; if anything differs Read replaces the plan, and Undo brings it back (#307)
  - For mission, fence and rally ("The fence / rally points on the vehicle are identical: no changes"), on MISSION and FLIGHT's Mission tab, and for the logic action that reads the mission (#307)
  - "Identical" allows only for ArduPilot's own changes: altitudes cut to centimeters (rally points to meters), unused parameters dropped, some filled in (LAND's yaw direction), the frame reset on commands without a position; PX4 gets no allowances (#307)
- **MIS-34** An identical mission's home is compared too, and the plan's home is never moved ("Use vehicle home" does that) (#307)
  - Within 10 m and 5 m in height: "The mission on the vehicle is identical: no changes. Home matches." (#307)
  - Farther, amber: "The mission on the vehicle is identical, but the vehicle's home is 240 m from the plan's and 15 m higher." (or lower) (#307)
  - No vehicle home, amber: "The mission on the vehicle is identical. The vehicle has no home yet." (#307)
- **MIS-35** Read and the automatic read on connect keep the plan's home when the vehicle has none; if the mission was different, amber: "The vehicle has no home yet: the plan keeps its own." (#307)
- **MIS-36** The automatic read on connect only fills lists that are empty (#307)
- **MIS-37** "Write Fast" beside Read and Write, for slow or poor radio links; mission, fence and rally: up to 10 items go out ahead of the vehicle's requests; after a loss it goes back to the item the vehicle wants, with fewer ahead for a while (#308)
  - Done only when the vehicle confirms; an empty list clears the vehicle's; shares Write's "while armed" confirmation; the button that runs shows the progress (#308)
  - Logic functions and plugins that write a mission use the normal write (#308)
- **MIS-38** INVALID_SEQUENCE from the vehicle doesn't end an upload: MCS goes on with the item asked for, and stops after 9 s without progress (#308)
- **MIS-39** If the vehicle answers ERROR after the last item had to be sent again, the message says its confirmation may have been lost and to read the list back (#308)

### Plan files
- **MIS-40** The whole plan (mission, fence, rally, surveys, map overlays, home, name, notes, locks, runways, ground stations) is autosaved to `%LOCALAPPDATA%\MCS\plan.mission`, at most once a second, and restored at startup (#168, #221, #306, #309)
- **MIS-41** A kept plan that can't be read is moved to `plan.unreadable.mission`, never overwritten; if it can't be moved, autosave leaves it alone (#168)
- **MIS-42** `.mission`: one JSON file for the whole plan, with a version; a reader says clearly when it can't read one (#168)
- **MIS-43** Same Load, Save, Save as and Export menu in the Mission panel on MISSION and FLIGHT; Save writes `.mission`, Export writes `.waypoints` and the others (#168, #309, #336) [as built?: #336 is a README correction]
  - Save asks once before it writes over a file reopened from the last run, or after a list was cleared or read from a vehicle; the version replaced is kept in `%LOCALAPPDATA%\MCS\mission-versions`, the last 20 of each file name
- **MIS-44** Load reads `.mission`, QGroundControl `.plan`, Mission Planner `.waypoints` / `.txt` / `.fence` / `.rally`, `.bin` logs (last complete mission), `.tlog` (last complete mission, fence and rally); a toast lists what couldn't come across (#1, #168)
- **MIS-45** Export: this list as `.waypoints` (byte-identical to Mission Planner's), a Mission Planner set (`.waypoints`, `.fence`, `.rally`), QGroundControl `.plan`, Google Earth `.kml`; it warns about what a format can't hold and asks before replacing the set's other files (#1, #168)
- **MIS-46** Opening a plan file is one undo step, with overlays, name and notes (#168)
- **MIS-47** Save and export write the whole file beside the target, then replace it, so a failed write leaves the old one (#168)
- **MIS-48** The installer opens `.mission` files with MCS: the kept plan is restored, then the file opens over it on MISSION; undo brings the kept plan back (#168)
- **MIS-49** Load KML (`.kml` / `.kmz`) as map overlay: fixed reference lines on both maps, with show / hide, color, zoom to and remove (commit c9a00820)

### Table: columns
- **MIS-50** Column meanings are fixed and never change with the row's command: Hold (s), Radius (m), Turns, Speed, Jump to #, Repeat, Option and more; cells that don't apply show "–" (#1, #309)
- **MIS-51** Changing a row's command clears P1 to P4; values in hidden or unmapped columns are kept and flagged with a "+n" badge; "Raw P1–P4" shows exactly what is sent; unknown commands show raw parameters (#1)
- **MIS-52** A parameter column shows only while some item uses it on this vehicle type; Dist / Bearing only with a leg; Angle only when a climb angle can be worked out; #, Command, Alt and Frame are always shown; there is no column chooser (commit 32578b4e, #65)
- **MIS-53** Columns fit their content; drag a header edge to fix a width, double-click to fit again; right-click a header: "Fit to content", "Reset column widths" (commit 32578b4e, #65)
- **MIS-54** Frame header drop-down sets every altitude item to Rel / Abs / Ter in one undo step (shows Mixed); altitude numbers are not converted (commit 32578b4e)
- **MIS-55** Lengths and speeds show and take your units; speed -1 "no change" is kept; untouched fields are never saved rounded (commit 3cf17682)
- **MIS-56** With UTM, MGRS or DMS chosen, one editable position column replaces Lat and Lon for home, waypoints, fence and rally points, position lock kept (#61, #64)
- **MIS-57** Right-click a position cell: "Enter as Lat, Lon / UTM / MGRS / DMS…" (one input, filled in and read in that format) and "Copy as Lat, Lon / UTM / MGRS / DMS" (#61, #64)
- **MIS-58** DMS input: with or without symbols, N/S/E/W before or after in either order, decimal minutes, or signed without letters (latitude first); ambiguous input is refused (two N/S, 60 or more minutes / seconds, sign plus letter) (#64)
- **MIS-59** A field left at 0 shows in faint italics what the plane's firmware will use, hover says where from: loiter radius → WP_LOITER_RAD, acceptance radius → WP_RADIUS, takeoff pitch → 4°, land abort altitude → the preceding TAKEOFF's altitude or 30 m (#70)
  - None for copter and rover (0 is really 0); the parameters are read one by one by name on connect, never the full list (#70)
- **MIS-60** Loiter Time radius turns yellow when it isn't ±WP_LOITER_RAD, or is positive while WP_LOITER_RAD is negative (#70)
- **MIS-61** Frame cell shows an "i" badge where a copter stops at a spline waypoint (#124)
- **MIS-62** DO_JUMP targets are row numbers (first row 1) on every vehicle and in every file, converted only for PX4; they keep pointing at the same item on insert, delete and move; a deleted target falls to the item that took its place (commit e48c2150, #168)

### Table: typing, wheel, several cells
- **MIS-63** Entering a number cell selects the whole value, so typing replaces it (#309)
- **MIS-64** Mouse wheel steps every number while its cell has the focus: position, altitudes, home altitude, parameters, Raw P1–P4, legs, and the WP Radius / Circle radius / Default Alt defaults; cells not clicked into ignore the wheel (#60, #124, #309)
  - Steps: altitudes about 1% of the mission's altitude range in that frame (1, 2 or 5 × a power of ten, at least 1); lengths and PWM by their third significant figure; positions 0.00001°; Bearing 1°; Angle 0.1°; Shift ×10, Ctrl ×0.1 (#60, #124)
  - A burst is one undo step; it ends on typing, refocus, undo, redo or load (#60, #124)
- **MIS-65** Cells accept a decimal comma (#124)
- **MIS-66** Escape in number and position cells, and in the survey settings' number cells, drops what was typed (#275)
- **MIS-67** Shift+click or Ctrl+click on an editable cell selects rows and marks that column's cells in them (Command, parameter columns, Raw P1–P4, Alt, Frame); rows that don't use the column and survey rows are left out (#189)
  - Typing in a marked cell shows in all of them live; Enter or leaving the cell sets them all as one undo step, Escape puts the values back; picking in a drop-down sets them all (#189)
  - The wheel steps each marked cell by the same amount, keeping their differences (#189)
  - A plain click on a marked cell keeps the marks; a click elsewhere, or a selection change from the map, undo or a mode switch, removes them (#189)
  - Position and leg columns can't be edited for several rows; a row whose locks don't allow the altitude stays put (#189)
- **MIS-68** Changing fence types down a column is one undo step (#189)

### Table: rows and selection
- **MIS-69** Click, Ctrl+click, Shift+click range, Ctrl+A; each list has its own selection, shared by table and map (#60)
- **MIS-70** Drag a row by its # to move it, or the whole selection as one block; a green line shows the place; the table scrolls near its edges; ↑ ↓ ✕ buttons sit before the leg columns (#60)
- **MIS-71** Reverse (2 or more rows, in the places they hold), Swap (exactly 2), Delete (all selected): each one undo step; jumps and fence polygons stay right (#60)
- **MIS-72** Shortest: 3 or more selected rows in a row, all with a position, are reordered into the shortest path between the waypoints before (or home) and after them; a note says how much shorter, or that it already was; greyed out otherwise; one undo step (#60)
- **MIS-73** Map selection: Ctrl+click markers, ▭ Box and ➰ Lasso, Shift+drag for a box without a tool (2D), Ctrl adds; they select across lists, with a chip per list, and delete works across them (#60, #224)
  - With a select tool picked, a click clears the selection instead of adding; Esc puts the tool down; right-click "Delete the N selected" (#60)
  - Box and Lasso show their outline while drawing, in 2D and 3D; the shaded fill only for boxes (#330) [as built?: whether React showed it isn't said]
- **MIS-74** Dragging one marker moves only that point, not the whole selection (#60)
- **MIS-75** While a waypoint is dragged the table follows about 4 times a second and is exact at release; column widths are fitted once the drag ends (#192)

### Legs: distance, bearing, climb angle
- **MIS-76** Dist, Bearing and Angle belong to the leg from the previous waypoint and are drawn half a row up, between the two waypoints; never sent (commit 32578b4e, #60)
- **MIS-77** A row hovered or selected lights its two legs; a leg hovered or edited outlines its two rows; the map lights the same legs; clicking a leg box selects no row (#60)
- **MIS-78** Lines in the table's gap column join each lit leg box to its waypoint rows: green for selection, gray for hover; they run past DO_ rows a leg skips; clicking the H → 2 leg lights only that leg (#73)
- **MIS-79** Typed Dist moves the waypoint along its leg; Bearing turns the leg round the previous waypoint; Angle changes the waypoint's altitude; locks are kept, others move as little as possible; an impossible value is refused with a note and nothing changes (#60)
- **MIS-80** Angle can't be typed or locked on a leg with a Terrain end: "A leg with a Terrain end follows the ground, so its climb angle can't be set or locked."; the map's "Lock climb angle" is disabled with the reason (#82)

### Locks (mission only)
- **MIS-81** Padlock on each position (lat and lon together), Alt, Dist, Bearing and Angle cell, shown on hover, lit and value green when locked; on a selected row it applies to all selected rows; "Unlock" clears the selection's locks; one undo step (#60)
- **MIS-82** Column headers have a padlock too: open / faint / lit for none / some / all; a click locks the rest or unlocks all; one undo step (#65)
- **MIS-83** Typed Lat / Lon / Alt are set exactly, even over their own lock; other waypoints follow their locks; the solver never moves home (#60)
- **MIS-84** Dragging a waypoint pulls those joined by locked legs like a rope, follows the cursor smoothly in long chains, slides along a lock's limit and stops where the locks can't follow (#60, #66)
  - A locked waypoint stays put and doesn't pan the map; a drag that moved nothing leaves no undo step (#60)
  - A drag that would squash a leg with a locked bearing or angle to nothing keeps the leg's length instead of dropping the lock (#66)
- **MIS-85** On the map: purple band on locked legs, small badge on locked waypoints, double border for a locked position (#60)
- **MIS-86** Locks go with undo and reordering; never uploaded or put in `.waypoints` files; kept in the plan and `.mission` (#60, #168)
- **MIS-87** An angle lock is removed when its leg gets a Terrain end, with an info toast naming the rows; Undo brings it back (#82)

### Entry tangent
- **MIS-88** "Entry tangent" checkbox column beside Exit tangent, planes only, for LOITER_TURNS, LOITER_TIME and LOITER_UNLIM: MCS keeps a waypoint where the leg from the point before touches the circle, so the plane joins along it (#302, #309)
  - LOITER_TO_ALT doesn't offer it on purpose; the guide shows how to place the waypoint by hand (#302)
- **MIS-89** The entry waypoint and its loiter are one row, numbered like "3–4"; selected, moved, copied and deleted together; the waypoint has no marker on the 2D or 3D map (#302)
- **MIS-90** It follows the loiter's position, radius and direction (a negative radius moves it to the other side) and what is flown before it; after a loiter with Exit tangent it sits on the line that touches both circles (#302)
- **MIS-91** It has the loiter's altitude and frame, accept radius half the loiter radius (255 m at most), pass radius 0; uploaded as a plain WAYPOINT, saved in `.mission` (#302)
- **MIS-92** None while the point before is inside the circle; radius 0 or ±1 and every LOITER_TIME use WP_LOITER_RAD, 60 m until it is read from the vehicle (#302)
- **MIS-93** A loiter right before a DO_JUMP that still has repeats leaves toward the jump's target, so the jump's line stays attached to it (#302)
- **MIS-94** Loiters of less than a turn (#309)

### Runways (RWY)
- **MIS-95** RWY tool, 2D and 3D: click the landing threshold, then the far end; hint "Click the runway's far end", Esc drops it, the tool puts itself down when done; also "Start a runway here" in the right-click menu (2D and 3D) (#306, #309)
- **MIS-96** Runways belong to the plan: undo covers them, `.mission` and the autosaved plan keep them; never sent to the vehicle, not shown on the Flight Map; exports that can't hold them (`.waypoints`, `.plan`) say they are left out (#306)
- **MIS-97** RWY tab: list of runways, name, threshold and far end (any position format), heading (true; turns it about the threshold), length (moves the far end), Reverse, delete (asks "Remove?"; held waypoints stay where they are, unlocked) (#306, #309)
- **MIS-98** A runway names itself from its two magnetic headings (RWY 09/27), and the name follows when it is turned unless the user typed one; each end shows its number on the map (guide) (#306)
- **MIS-99** Hold a waypoint on an approach from its right-click menu ("Hold on RWY 09/27's approach") or the table's Runway column, shown only when the plan has a runway; it moves onto the extended centerline and slides along it when dragged; Unlock releases it (#306, #309)
- **MIS-100** Moving, turning, resizing or reversing the runway takes the held waypoints along, each as far from the threshold as before; its ends can be dragged on both maps (#306)
- **MIS-101** Approach angle (optional), per landing direction (above 0°, below 89°): held waypoints get their altitude from it; dragging one changes its altitude, typing an altitude slides it to where the path is that high; empty leaves altitudes free (#306)
  - Aim point per direction: Runway start (default), 1/4 down, 1/3 down, Midpoint, Runway end (code, guide) (#306)
  - Elevation at the aim point, in the frame Terrain (default), Rel or Abs; changing the frame converts the number so the path stays where it is (#306)
  - Past the threshold / aim point the approach path is level (#306)
- **MIS-102** A LAND or VTOL_LAND held on the runway snaps to the aim point of the direction it is flown from, until dragged elsewhere (guide) (#306)
- **MIS-103** "Show distances", off by default: both maps draw how far each held waypoint is from the nearer runway end, like "WP 7 [600 m]" (guide, code) (#306, #309)
- **MIS-104** Two held waypoints in a row: the runway sets the Bearing between them, and with an approach angle the Angle; those cells show an outlined padlock, can't be typed over, and clicking the padlock says why; a refused edit names the runway (#306)
- **MIS-105** A yellow Angle cell marks a climb or descent steeper than the plane's own limits, once its parameters are read (guide, code) (#306)
- **MIS-106** Toasts: waypoints with altitudes above terrain don't follow the approach angle; home must be set when only one side is relative to home; ground height at the aim point unknown (choose Abs or Rel) (#306)
- **MIS-107** On the Survey and RWY tabs Ctrl+Z / Ctrl+Y work, but select all and Delete of rows don't (code) (#306)

### Replaced or removed on purpose
- **MIS-108** "Click adds WP" checkbox (#1): the Waypoint tool (#224)
- **MIS-109** Column menu on the header with always-shown columns (commit 32578b4e): columns show by use (#65)
- **MIS-110** "AoC" is now Angle; Dist was the leg in, Bearing / AoC the leg out (commit 32578b4e): all belong to the leg in (#60)
- **MIS-111** Wheel only in Alt and leg cells, Alt / Dist by about 1% of the value (#60): every number, new steps (#124)
- **MIS-112** 3D had no right-click menu at first (#224): added (#274, #306)
- **MIS-113** The mode button "Mission": now "Command" (#239)
- **MIS-114** Escape used to save what was typed in number cells (#275)

### New in the Rust app
- **MIS-115** Editing the table never breaks the panel, also when an edit leaves fewer rows (#370)
- **MIS-116** Mission, fence and rally transfers count only answers to MCS's own id or to 0: another station's "accepted" no longer reports a write as done, nor its refusal as failed; for MISSION, logic functions, Fly To Here, Change Altitude (#372)

## Surveys and patterns

### Survey tab and areas
- **SURV-1** Survey mode in the Mission panel, on MISSION and FLIGHT; every setting is in one shared editor, the same on every page (#153, #274, #302, #309)
- **SURV-2** Tools Survey polygon, Survey circle, Survey line: on the map, as buttons on the Survey tab (then click either map), and in the right-click menu ("Start a survey area here", "Survey circle here", "Start a survey line here") (#274)
- **SURV-3** Survey polygon: click once per corner; drag corners, ⊕ on an edge inserts one, right-click a corner deletes it (#153)
- **SURV-4** Survey circle: click the center, drag the edge or type the radius; starts as a Sector search with a 250 m radius; its center can be typed or picked on the map (#274)
- **SURV-5** Survey line (road, river, shore): drawn on either map or started from a KML line, with a strip width, 100 m at first (guide) (#274)
- **SURV-6** "New from a shape…": copies a fence polygon, or a KML overlay's polygon or line (#153, #274)
- **SURV-7** On both maps: drag a corner, a line's point or a circle's center, set the radius by dragging; the right-click menu deletes a point or adds more; clicking an edge inserts a point (2D only) (#274)
- **SURV-8** Dragging a survey of more than 150 waypoints moves only its outline and path; rows, ground check and graph follow when it is let go (#274)
- **SURV-9** Works across the antimeridian; colors come from the theme (#153)
- **SURV-10** At most 2,000 waypoints; past that the Survey tab says so (guide, code) (#274)

### A survey in the mission
- **SURV-11** It goes into the mission by itself once it has a path (3 corners, or 2 points of a line), after the selected row, else at the end; there is no Add to mission button (#195)
- **SURV-12** One row in the table: item range (`3–26`), name, pattern and counts, Edit and Decompose; its Alt and Frame cells change the whole survey, with the ground and terrain-off warnings of all its legs (#153, #195)
- **SURV-13** Its rows follow its settings at once, in one undo step; nothing goes inside a survey (a row dropped inside goes after it); it is selected, moved (↑ / ↓, drag), swapped, reversed and deleted as one (#153)
- **SURV-14** On the map in Command mode it is its path only: no marker per waypoint, ⊕ only on the legs into and out of it; clicking the path selects it; on the Mission Graph it is one named band (#153)
- **SURV-15** A moved survey with a "nearest" start picks its corner again (#153)
- **SURV-16** Its legs take no locks and show no padlocks; the constraint solver treats its waypoints as fixed (#153)
- **SURV-17** "Decompose" on its table row makes plain waypoints and removes the survey; undo brings it back; the Survey tab has no such button (#153, #195)
- **SURV-18** Deleting its row, or Clear, deletes the survey; loading another mission (vehicle or file) drops the old mission's surveys; Undo brings them back (#195)
- **SURV-19** ✕ on a survey in the Survey tab's list deletes it with its waypoints, unconfirmed, undoable (#195)
- **SURV-20** "Shortest" takes selected surveys as stops, choosing order and entry corner together (exact up to 12 stops, a fast heuristic past that), applied only if shorter (#153)
- **SURV-21** Kept in the `.mission` plan, circle, line and all settings included; files without the newer settings open with the defaults; invalid saved surveys are skipped (#153, #168, #274)
- **SURV-22** `.waypoints` files and uploads hold plain waypoints, so a mission loaded back has no survey (#153)

### Patterns and settings
- **SURV-23** Polygons and circles offer Lines, Crosshatch, Zigzag, Concentric, Spiral, Sector, Expanding square; lines offer Lines, Zigzag, Loops, Sector, Expanding square, Racetrack, Figure 8 (#274, #302, #309)
- **SURV-24** Every pattern: altitude and frame (Relative / Absolute / Terrain) and camera trigger distance (DO_SET_CAM_TRIGG_DIST after the first waypoint, 0 after the last) (#153)
- **SURV-25** Lines: spacing, angle (with "Along longest edge"), overshoot at each end, edge margin, start at the corner nearest the waypoint before it or at one of four corners named by compass direction (#153)
- **SURV-26** Crosshatch: the lines, then a second set at 90° starting where the first ended (#153)
- **SURV-27** Skip lines (Lines, Crosshatch): passes over some lines and comes back for them, for wider turns (#274)
- **SURV-28** Zigzag: one line back and forth across the area, turning at its edges (#274)
- **SURV-29** Concentric: rings inset by the spacing, outside to inside or the reverse, clockwise or counterclockwise; stops where a ring would split or touch itself (#153)
- **SURV-30** Spiral: one continuous line; over a circle the radius shrinks evenly by one spacing per lap, over a polygon it runs parallel to the sides (#274)
- **SURV-31** Sector: 3 to 15 passes through the center (#274)
- **SURV-32** Expanding square: legs of 1, 1, 2, 2, 3, 3… spacings outward from the center (#274)
- **SURV-33** Loops: circles one after another along a line (#274)
- **SURV-34** Search speed (Sector, Expanding square): a DO_CHANGE_SPEED at the first waypoint, kept after the search; 0 leaves the speed as it is (#274)
- **SURV-35** Drift (Sector, Expanding square; needs a search speed): each waypoint is put where its place in the pattern will be by then; drifts in one direction, or along the survey's line, where the search repeats to the line's end (#274)
- **SURV-36** The survey's Length doesn't count the turns between lines (#302)

### Loiter turns, Racetrack, Figure 8
- **SURV-37** "Loiter turns" checkbox, off by default, planes only, saved per survey: curves flown as LOITER_TURNS instead of waypoints (#302, #309)
  - Loops: one loiter per loop, entered and left on its tangent (#302)
  - Concentric and Spiral, over a survey circle only: one loiter per ring joined by straight tangent legs; the spiral is half circles joined end to end; over a polygon they stay waypoints (#302)
  - Lines and Crosshatch: turns outside the area, back on the next line before it begins: a half circle where lines are far enough apart, a teardrop where closer, a waypoint at each corner when more than four turn radii apart (guide) (#302)
- **SURV-38** Min turn radius (with Loiter turns; 0 = the plane's WP_LOITER_RAD): tighter rings stay waypoints; not offered for Loops; the tooltip warns that a radius tighter than the plane can turn may leave it circling for good (#302)
- **SURV-39** Racetrack: a half-turn loiter at each end, joined by legs that follow the line on either side with a waypoint at each bend; the Survey tab says when a bend is too sharp for the radius (#302, #309)
- **SURV-40** Figure 8: the second loiter turns the other way and the legs cross in the middle; bends are not followed; the ends must be more than twice the turn radius apart, else the Survey tab says so (#302, #309)
- **SURV-41** Racetrack and Figure 8 settings: turn radius, direction, start, Entry tangent, Laps (1 by default); -1 is forever, 0 or 1 adds no DO_JUMP (once round) (#302)
- **SURV-42** Entry tangent for Racetrack and Figure 8, and for Loops, Concentric and Spiral with Loiter turns; if it would join too close to its exit, the first lap skips that turn and starts on the leg (#302)
- **SURV-43** A pattern's own DO_JUMP keeps pointing at its block when rows move (#302)
- **SURV-44** Turn radius over 255 m is rounded down to a multiple of 10 m, 2550 m at most (guide) (#302)

### Replaced or removed on purpose
- **SURV-45** Add to mission button, "Convert to waypoints" (editor and row) (#153): automatic, and Decompose on the row (#195)
- **SURV-46** Deleting a survey's row kept the survey; deleting the survey asked first (#153): the row and the survey go together, unconfirmed, with Undo (#195)
- **SURV-47** "Survey area" tool and "New from a polygon…" (#153): Survey polygon and "New from a shape…" (#274)

### Changed on purpose in the Rust app
- **SURV-48** With Entry tangent on, a racetrack or figure 8 ends where it was entered: a first loiter skipped on the way in is flown after the last leg, then a waypoint at the entry (#341)
  - Joined partway round a loiter: the rest of the turn is flown at the end, then a waypoint a little past the joining point (a third of the radius, 200 m at most) (#341)
  - Same after the last of several laps; Laps -1 adds nothing after its DO_JUMP; Entry tangent off: no change (#341)
  - Existing surveys with Entry tangent on can gain one or two rows when next rebuilt (#341)
- **SURV-49** A waypoint within 1% of a loiter's radius counts as on the circle, so its exit is drawn, not the whole circle; ground check and Mission Graph use the same exit (#341)

## Terrain and path checks

### Terrain data and overlay
- **TERR-1** Terrain heights from the SRTM folder, shared with Mission Planner, used on MISSION (#1)
- **TERR-2** Missing 1° squares download by themselves from terrain.ardupilot.org (SRTM1, then SRTM3), one at a time, at most one per second, into the terrain folder; follows the maps' Online box; pauses 30 s after a failure; only from zoom level 9 (commit ab595412)
- **TERR-3** Terrain overlay: ground colored purple (low) to red (high) with hillshade and a legend in your altitude unit; the scale fits the area in view and updates after the map stops moving; levels 9 to 14, "zoom in to level 9" below; its title says it is not for terrain clearance (#39)

### Steep legs
- **TERR-4** Planes: Angle turns yellow when steeper than the plane can fly; hover names the limit, e.g. "a 26.5° climb, limit 13.1° (TECS_CLMB_MAX at AIRSPEED_CRUISE)" (#67)
  - Limit: the tightest of PTCH_LIM_MAX_DEG / MIN_DEG (or LIM_PITCH_MAX / MIN), TECS_PITCH_MAX / MIN, and TECS_CLMB_MAX / TECS_SINK_MAX at cruise airspeed (AIRSPEED_CRUISE or TRIM_ARSPD_CM) (#67)
  - Nothing marked until the parameters are read; legs to TAKEOFF, VTOL_TAKEOFF, VTOL_LAND, LOITER_TO_ALT not checked (#67)
- **TERR-5** Angle of a leg with a Terrain end is worked out from the ground along it, read-only, italic; the tooltip gives the steepest climb and descent over 200 m, which the steep-leg check uses (#82)
- **TERR-6** A Terrain start to a Relative / Absolute waypoint is shown as flown straight, and the tooltip says so (#82)

### Ground check
- **TERR-7** Plane and copter, not Rover or Sub: Alt of the waypoint a leg goes to turns red below the surface, yellow within the caution distance; the tooltip gives the depth and how far along the leg (#82, #309)
- **TERR-8** The text names what it checked against (SRTM surface, Terrain Tiles' bare ground, or both), says SRTM may include buildings and trees, and that towers and wires aren't checked (#82, #166)
- **TERR-9** Terrain caution distance (SETTINGS > General > Mission planning): default 30 m, 0 to 1000 m, in your altitude units, Default button; used by table, maps and graph; saved in UI profiles under "Mission planning" (#106)
- **TERR-10** Marks on the MISSION map, Flight Map, 3D map, Synthetic Vision and Mission Graph: yellow "!" at the lowest point of a leg or circle too close, red "!" at the first point of impact of each stretch into the ground ("first", "then again, 2 of 3"); hover says why and how deep, click selects the waypoint (#124, #223)
- **TERR-11** Table, maps and graph always show the same marks and texts (#124, #223)
- **TERR-12** Ground under a leg is sampled along the great circle the map draws, at most 200 samples a leg, so graph, clearance, red markers, hover dot and slopes match the drawn path (#133)
- **TERR-13** Terrain still downloading: the cell is faint; no data anywhere along the leg: Alt yellow with "MCS has no terrain data along the leg to this waypoint…", and a Terrain leg's Angle shows "–"; ground only partly known is marked over what is known (#82, #124)
- **TERR-14** Coming back online runs again the checks found missing while offline (#127)
- **TERR-15** Plane descents smaller than ALT_SLOPE_MIN (default 15 m) are checked at the lower altitude for the whole leg (#82)
- **TERR-16** DO_JUMP legs (repeat not 0) are checked; the mark is on the row's "Jump to" cell (#106)
- **TERR-17** Loiter circles are checked all the way round at the radius flown; LOITER_TO_ALT at the lower of arrival altitude and target; circles never reached aren't checked (#124)
- **TERR-18** With "Exit tangent" set, the leg after a loiter is checked from where it leaves the circle (#124)
- **TERR-19** The leg after a TAKEOFF is only marked red (into the ground), never yellow; a leg to VTOL_LAND is checked at its start altitude; legs from home and to LAND aren't checked (#82, #124)
- **TERR-20** Copter spline legs are checked along the curve flown (#124)
- **TERR-21** The leg back after RETURN_TO_LAUNCH is checked to the nearest rally point or home, by RALLY_LIMIT_KM and RALLY_INCL_HOME; the mark (on the RTL row's Alt) names where it goes; nothing after the RTL is checked (#124)
  - Plane uses the rally point's altitude or ALT_HOLD_RTL (-1 = current altitude); copter climbs first by RTL_ALT_M / RTL_ALT, RTL_CLIMB_MIN_M and RTL_CONE_SLOPE; parameters from the vehicle, else defaults (#124)
  - Rally points used: the plan's on MISSION and the Mission Graph, the vehicle's on the Flight Map (#124)
- **TERR-22** Vehicle's terrain system off with a Terrain waypoint in the mission: those Frame cells turn yellow with the reason, plus one caution toast; cleared on disconnect (#82)
  - Plane: TERRAIN_ENABLE = 0 (legs then worked out above home and ground-checked); copter: TERRAIN_ENABLE = 0 and WPNAV_RFND_USE = 0 (text says it will trigger the terrain failsafe); nothing for PX4 (#82)

### Mission Graph
- **TERR-23** Panel in the add-panel menu's Plan column, not in the default layout; several copies, each keeps its own graph (#104, #309)
- **TERR-24** Graphs: Height above terrain (default, dashed clearance line, below 0 shaded), Altitude and terrain (clearance line too), Climb / descent angle (200 m windows, plane's pitch limits), Distance from home, Elevation angle from home, Turn at each waypoint (bars, + right, − left) (#104, #124)
- **TERR-25** X axis is distance along the route in display units; hover shows the values and lights the leg on the map; click selects the nearest waypoint (#104)
- **TERR-26** Each DO_JUMP is drawn once as flown, with an orange band and bracket "Jump (item N) to M"; hovering lights the dashed jump line on the map (#106)
- **TERR-27** Each loiter is drawn once round as its own stretch with a band, bracket and label (#124)
- **TERR-28** Waypoint labels are placed by width, the selected ones first, so they don't overlap (#153)
- **TERR-29** Theme colors "Mission jumps" and "Mission loiters"; older saved themes get the built-in value (#106, #124)

### Antenna LOS
- **TERR-30** Switch in the 3D map's Layers, "On this map"; everything else is set in MISSION > GCS (#218, #221)
- **TERR-31** Colors the mission path by what terrain stands between the ground stations' antennas and the aircraft, by the best line of any station; it replaces the mission line while on (#218, #221)
- **TERR-32** Colors: green clear, yellow Fresnel zone obstructed, red blocked, gray terrain not known; stretches two or more stations see in purple, theme color "Antenna LOS overlap" (#221, #224)
- **TERR-33** Criterion: geometric, 2.4 GHz or 900 MHz presets, or custom Fresnel; Earth curvature k; antenna height (#218)
- **TERR-34** Cruise speed prefilled from AIRSPEED_CRUISE (TRIM_ARSPD_CM on older firmware) once parameters are read (#218)
- **TERR-35** Obstructed stretches are labeled with their time at cruise speed ("Blocked ~3m56s"), only where no station has a clear line; stretches under 5 s apart are joined; a takeoff stretch under 2 s is left out; a total is given ("2 stretches, ~4m10s in all") (#218)
- **TERR-36** Overlap stretches are labeled "Overlap ~XmYs" (under 2 s hidden), with their number and the shortest one shown, for planning a handover; the row doesn't say "Nowhere" while a second station's link is unknown (#218, #221)
- **TERR-37** A live line from each antenna to the vehicle, and its status; starts over when the vehicle or link changes (#218)
- **TERR-38** Hovering the path shows each station's status there, with a line from each antenna to that point (#221)

### Replaced or removed on purpose
- **TERR-39** Legs to and from takeoff and land items weren't checked at all (#82): now after a takeoff and to VTOL_LAND (#124)
- **TERR-40** Orange for an obstructed Fresnel zone, and one optional second GCS with green / blue / purple / orange-red path colors (#218): yellow, and any number of stations by the best line of any (#221)
- **TERR-41** Antenna LOS settings in the 3D Layers menu (#218): MISSION > GCS (#221)

### Changed on purpose in the Rust app
- **TERR-42** The Antenna LOS report in MISSION > GCS checks the mission's own line, not the expected path; on the Flight Map the vehicle's mission, or the plan while that isn't read (#309)
- **TERR-43** The MISSION > GCS hint no longer asks for 3D (#344)
- **TERR-44** Where terrain isn't known, line of sight is "unknown", never a made-up value (#370)

## Fence, rally, ground stations

### Fence and rally
- **FENCE-1** Fence and rally are lists in the Mission panel on MISSION and FLIGHT, read from and written to the vehicle, with the same Write Fast and "identical: no changes" Read as the mission, and files (commit c9a00820, #307, #308, #309)
- **FENCE-2** Fence: inclusion / exclusion polygons and circles, return point, drawn with the map's tools; vertex counts are kept by themselves (commit c9a00820)
- **FENCE-3** Load KML / KMZ as inclusion or exclusion zone (commit c9a00820)
- **FENCE-4** A click while drawing a polygon adds a corner and keeps the polygon's kind; the Inclusion / Exclusion tool only sets the kind of a new one ("Start exclusion polygon here", "Add corners to this polygon", "Add corner here") (#62, #63)
- **FENCE-5** The edge ⊕ markers are red on exclusion polygons, green on inclusion ones, hover included (#62, #63)
- **FENCE-6** Return tool tooltip, 2D and 3D: "Fence return point: click to place or move it. ArduPlane flies here after a breach only if FENCE_ACTION is 6 or 7 (Guided) and FENCE_RET_RALLY is 0" (#300)

### Ground stations (GCS tab)
- **FENCE-7** GCS mode in the Mission panel (MISSION and FLIGHT): Home first (Use on/off, antenna height), then any number of stations with name, color, height, on/off (#221, #309)
- **FENCE-8** Added by a click on the plan map (GCS tool) or Add on map; moved with Pick or by dragging, or typed in any coordinate format; Add on map and Pick also work on a 3D map's terrain (#221)
- **FENCE-9** Below the table: criterion, curvature, cruise speed, and what a 3D map with Antenna LOS on found (obstructed stretches, overlaps, each station's line to the vehicle now) (#221)
- **FENCE-10** Saved in the `.mission` file, never sent to the vehicle, not on the undo history; older files open with home as the only station (#221)
- **FENCE-11** Exports to `.waypoints`, QGC `.plan` and `.kml` warn that placed stations are left out (no warning for home-only settings) (#221)
- **FENCE-12** Home's station has no tag of its own on the map (#221)
- **FENCE-13** The older per-PC Antenna LOS setting is carried once into the plan, or into a file of its own if the plan already has stations (#221)

## Vehicle setup

### VEHICLE screen and page list
- **VEH-1** VEHICLE has a page list in groups: Preflight, Calibrate, Configure, Tune, Test, Parameters, Hardware & files; Preflight check is the first page shown, afterwards the last page is remembered (#17, #103, #201)
- **VEH-2** The page list shows status: calibration done or not (accelerometer, compass, radio), "✓ N on" for Failsafes or a warning when the radio or battery failsafe is off, battery, and an ESC calibration left on (#55, #146, #259)
- **VEH-3** Setup pages never read parameters on their own: they say so and offer Refresh Params; parameters read on an earlier connection are shown but not written (#17, #55, #120)
- **VEH-4** PX4 vehicles get a note instead of the ArduPilot pages; Full Parameter Tree and MAVFTP work for any vehicle and for other components (#17, #55, #103)
- **VEH-5** "Reboot needed" banner after changes that need one, with a Reboot button that asks first; after a six-position accelerometer calibration too, shown once per calibration and gone when the vehicle accepts the reboot (#55, #128)
- **VEH-6** Calibration commands are refused while armed and never sent twice (#55)

### Preflight check
- **VEH-7** Pre-arm failures with Fix ›, each setup page's status, battery, vibration, EKF; shows only, sets nothing (#201, #309)

### Accelerometer
- **VEH-8** Six-position calibration with a picture of each position, a live check that the vehicle is in position and still, optional auto-continue after 2 s still (#55, #309) [never on real hardware]
- **VEH-9** Also level, one-position (large vehicle), gyro and baro calibration; calibrated / not and chip per IMU (#55, #309)
- **VEH-10** While a calibration runs the page offers a reboot, the only way to abandon it (#55)

### Compass
- **VEH-11** Compasses in priority order with ▲▼, Use / External / Orientation each; chip, bus and address (named with the same tables as Hardware ID); live field strength in mG; offsets with warnings (#55, #136, #309) [never on real hardware]
- **VEH-12** Onboard calibration: progress per compass, sphere coverage, result judged against `COMPASS_CAL_FIT` with orientation fixes, Accept / Cancel, autosave option (#55)
- **VEH-13** Large-vehicle calibration from a known true heading (#55)

### Radio Calibration
- **VEH-14** Live sticks (Mode 1 / 2); records ranges, then centers; channels that didn't move are left alone, any can be unticked (#55, #309) [never on real hardware]
- **VEH-15** Warns of narrow travel, uncentered trims, and throttle low too close to the failsafe value (#55)
- **VEH-16** Option column with `RCn_OPTION` and the stick axes (choosing an axis swaps two channels); flight mode switch with live position and the six modes on the same page (#55)
- **VEH-17** The six flight mode drop-downs and the Option column show the number beside the name ("Loiter - 5"); the stick axis picker and other setup pages' drop-downs do not (#208)
- **VEH-18** Spektrum bind box: Bind DSM2, DSMX, DSM8, each asking first (click twice; listed in Confirmations); off with no vehicle, no heartbeat, while armed or while a bind is being sent (#187)
- **VEH-19** Bind answer shows as a toast: "in bind mode" only when the vehicle accepted; on "in progress" it warns it isn't confirmed and to check the receiver first (#187)

### ESC Calibration
- **VEH-20** Shows only what applies to the connected vehicle, from its parameters; can't be started while armed or without this vehicle's own parameters (#259, #309) [never on real hardware]
- **VEH-21** Copter: a confirmed click sets ESC_CALIBRATION to 3, the steps are listed, red text says it is waiting for the next power-up, and it can be cancelled (back to 0) (#259)
- **VEH-22** QuadPlane: turns Q_ESC_CAL on (1 throttle stick, 2 full throttle) with the QSTABILIZE steps and live mode, safety switch and armed state; a value left on is red, with a button to turn it off that also works while armed (#259)
- **VEH-23** Plane's throttle and Rover: by-hand steps that tick themselves off from telemetry; nothing is written (#259)
  - Ticked by the user: propeller off and battery in, beeps heard
  - From telemetry: MANUAL, safety switch off, armed, stick at maximum on the RC input and every throttle output, stick at zero, disarm
  - Buttons for MANUAL, servos live, arm and disarm
- **VEH-24** Plane and Rover alternative: fit the output's Min / Max to the ESC in Servo Output's own table, limited to the throttle outputs (#259)
- **VEH-25** Plane warns when the stick is full but an output stays short of its Max (THR_MAX, output Max), and when the vehicle disarms before the stick reaches zero (#259)
- **VEH-26** DShot, brushed and PWMRange / PWMAngle outputs say why there is nothing to calibrate, buttons off; CAN ESCs say none is needed; helicopters say ArduPilot has none; PX4 gets the usual note (#259)
- **VEH-27** A calibration left on also shows in the VEHICLE page list and on Preflight check (#259)
- **VEH-28** While ESC_CALIBRATION is 3, MCS's own reboots are refused: VEHICLE pages, Actions tab, joystick button; reboots from logic functions, plugins or another ground station are not blocked (#259)

### Servo Output
- **VEH-29** A row per output the vehicle has (up to 32): live PWM bar with Min / Trim / Max marks, Reverse, Function, Min / Trim / Max; bad order outlined red; Disabled outputs dimmed (#17, #309)
- **VEH-30** Function options are ArduPilot's names with their number ("Motor1 - 33") (#17, #208)
- **VEH-31** Writes straight away; asks first while armed or outside the documented range; drops an unwritten edit of the same parameter in the tree (#17)
- **VEH-32** Stepping: ▲ ▼ (hold to repeat), wheel only in a clicked-into box, Up / Down keys; written once, half a second after the last step, amber outline while waiting; arrows stop at the documented range (#17)
- **VEH-33** Arrow step 1× / 5× / 10× / 100×, no rounding; ✎ edits the four amounts (1 to 10000), ✓ / Enter, Cancel / Esc, Defaults (#17)
- **VEH-34** Drag trim slider on every output, 800–2200 µs, lined up with the Position bar; Trim box and marks preview while dragging; written on release, or 0.5 s after the last arrow key; dimmed when the function is Disabled (#216)
- **VEH-35** Equidistant toggle in the toolbar (off by default, saved, in profiles): dragging the trim also sets Min and Max the same distance either side, half the current span, shrunk evenly to stay in the documented range (#216)
  - Writes the widening side first; while armed the three writes share one confirmation

### Failsafes
- **VEH-36** Radio, GCS, EKF, battery and geofence settings on one page, built from the parameters the vehicle has (Copter, Plane, Rover, Sub names); written straight away (#146, #309)
- **VEH-37** FENCE_TYPE, FENCE_OPTIONS and FS_OPTIONS as check boxes (#146)
- **VEH-38** Flow: a lane per failsafe, trigger → stages → action, action names from the parameter docs; an off failsafe is dashed and ends in "Nothing happens"; clicking a trigger scrolls to its settings (#146)
- **VEH-39** Flow live: each lane shows where the vehicle stands (throttle µs, EKF variance, voltage, in / out of the fence); a tripped lane turns red; unknown where it can't be measured (#146)
- **VEH-40** Rehearse a lost link: play at 4× or drag the slider; radio and GCS lanes light the action at each second on a time line; can go back to live (#146)
- **VEH-41** Stages and timings follow ArduPilot's docs per firmware (e.g. Plane's GCS loss uses only the long stage; Plane trips above THR_FS_VALUE when throttle is reversed) (#146)
- **VEH-42** GCS lost lane also trips when the vehicle's GCS id isn't MCS's (no verdict from the id when MAV_GCS_SYSID_HI exists) or its latest GCS failsafe message on this link says it is on; clears on its "cleared" message (#151)
- **VEH-43** GCS section shows the vehicle's GCS id, SYSID_ENFORCE or the MAV_OPTIONS bits, and the This GCS ID editor (same as SETTINGS > General) (#151, #201)
- **VEH-44** Battery failsafe is the same editor as on Battery Monitor, cell count shared (#146)
- **VEH-45** Sub: the pilot input lane says whether MCS sends joystick input (#155)
- **VEH-46** Geofence: Options (FENCE_OPTIONS) is red with the reason under it while bit 0 is set (mode changes refused after a breach); same warning on the parameter pages, see Parameters (#257)

### Battery Monitor
- **VEH-47** Every monitor (BATT_ to BATTG_) with live reading and cell voltages; calibrate from measured voltage or current, or from the mAh a charger put back; failsafes per cell on a gauge with the voltage now (#55, #309)

### OSD
- **VEH-48** VEHICLE > Configure > OSD lays out the text ArduPilot overlays on the FPV video (#258, #309) [never on real hardware]
- **VEH-49** Screens 1 to 4 as tabs, each on its character grid: 30×16, or 50×18, 60×22 or 53×20 when a DisplayPort OSD uses OSDn_TXT_RES; a line marks where an analog NTSC picture ends (13 rows) (#258)
- **VEH-50** Move an item by dragging, or click it and use the arrow keys (Shift: 5 at a time; Esc takes the move back); the position is written once, on release (#258)
- **VEH-51** List of every item with show / hide, X and Y, built from the parameters the vehicle has, so items unknown to MCS work too (#258)
- **VEH-52** "Copy layout to" another enabled screen writes only what differs, asks first (style in SETTINGS > Confirmations), off while armed (#258)
- **VEH-53** "Reset to defaults" puts the screen's items back to the vehicle's default layout; asks first, off while armed; needs defaults read over MAVFTP (#258; found in the React code)
- **VEH-54** Shared settings on the page: type and second OSD, units, font, offsets, options, screen switching, screens on arm / disarm / failsafe, warning levels (#258)
- **VEH-55** OSD off (OSD_TYPE 0) or a screen off (OSDn_ENABLE 0): the page says what to do (reboot, Refresh Params); a new type shows the reboot banner; MCS never re-reads the full list by itself (#258)
- **VEH-56** Firmware built without OSD support says so (#258)
- **VEH-57** An item that isn't drawn says why: "Not drawn: needs OSD type MSP (not MSP_DISPLAYPORT)" (#300)
- **VEH-58** The page says the preview is approximate: positions are the vehicle's, the text is samples; horizon and compass are centered on their position, other items start at it (#258)
- **VEH-59** OSD5 and OSD6 (ArduPilot's on-screen parameter menus) are left out on purpose; they stay in the Full Parameter Tree (#258)

### Motor Test
- **VEH-60** ArduCopter and QuadPlane: frame diagram from FRAME_CLASS / FRAME_TYPE (Q_FRAME_*), taken only from the connected vehicle's own parameters; each motor with test letter, output (`M3`) and prop direction (#145, #309) [never on real hardware]
- **VEH-61** Frames: quad, hexa, octa, octaquad, Y6, tri, dodecahexa, deca; frames without a diagram can be tested by letter (#145)
- **VEH-62** Spin one ("Spin A (Motor 3)"), Spin all in sequence, Stop; throttle % and duration s, default 5 % and 2 s; limits 0–100 % and 600 s, QuadPlane 30 s a motor and 8 motors a sequence (#145)
- **VEH-63** Spin buttons ask first (click twice by default; listed in Confirmations) (#145)
- **VEH-64** Always shows a remove-the-props warning; a refusal shows as a toast; the vehicle's messages show in the page; the running motor is highlighted (#145)
- **VEH-65** Starts only when disarmed with no start or stop pending; armed with no test of MCS's own, it says a test may be running and offers Stop (#145)
- **VEH-66** Stop works while armed and counts only once the vehicle disarms; still armed after 4 s says so; says up front that ArduPlane 4.5 refuses Stop during a test; "no answer" to a start says the test may have started (#145)
- **VEH-67** Manual throttle slider in µs for "All motors (together)" (default) or one motor; range MOT_PWM_MIN / MAX, or RC3's range where those are 0; clamped to 800 to 2200 µs (#259)
- **VEH-68** Manual throttle always starts at the bottom of the range; Stop, closing the page or switching vehicles stops the motors; sent every 0.5 s with a 2 s timeout, so motors stop within 2 s if MCS or the link is lost (#259)
- **VEH-69** Manual throttle: a new start is refused while armed; if the vehicle ends the test, the slider turns off and never restarts by itself (#259)

### Hardware ID
- **VEH-70** ArduPilot only (note on PX4), read-only: a row per compass, accelerometer, gyro, barometer and airspeed sensor with chip, protocol, bus, address or node id, id in decimal and hex, and its parameter (#136, #309)
- **VEH-71** Compass rows show their priority slot; a priority compass not found at the last boot has its own row with a warning; an unknown chip shows its type number (#136)
- **VEH-72** Copy table copies tab-separated text; says when parameters haven't been read or no device is known (#136)

### Changed on purpose in the Rust app
- **VEH-73** Accelerometer "In position and still": only a new ATTITUDE message counts; after 2.5 s without one it says "hold it still" again and nothing continues by itself (#348)
- **VEH-74** "Still" means tilted less than 3° over a full 2 s, measured from first message to last; one attitude message a second is enough; works upside down and nose up or down; starts over when another vehicle is selected (#348)
- **VEH-75** OSD preview: item widths and centering are guesses (#309)

## Parameters

### Full Parameter Tree (VEHICLE page, and the Parameters panel)
- **PAR-1** Prefix tree, resizable and fitting its text, and a grid with Name, Value, Default, Units, Options, Description, Fav; detail pane with drop-down and bitmask check boxes (commit 2ed3bc30, commit c9a00820, #103, #309)
- **PAR-2** Search, Modified, Non-default and favorites filters; search and selection are kept when leaving and returning (commit 2ed3bc30, #103)
- **PAR-3** Edits are highlighted until Write Params (green, with a count); `_ENABLE` parameters go last and the list is read again; Refresh Params is red; Discard drops edits (commit 2ed3bc30, commit 2cb4b470)
- **PAR-4** Range and read-only warnings, reboot-required notice (commit 2ed3bc30)
- **PAR-5** Load / Save .param (Mission Planner and QGC formats), Compare Params, Commit Params; view a .param file with no vehicle (commit 2ed3bc30, #309)
- **PAR-6** Drop-downs match rounded values to their documented options (0.800000011920929 shows as the 0.8 option) (#146)
- **PAR-7** A staged edit is dropped once the vehicle confirms a new value written from a setup page, or the parameter is written from the Tuning page (#146, #215)

### Reading
- **PAR-8** Fast read by MAVFTP with defaults, else the normal list with gaps asked again; also falls back to the list when a file transfer is running (commit 2ed3bc30, #103)
- **PAR-9** The full list is never read on its own except by "Pull params" (on by default; an armed vehicle is read once it disarms) and the re-read after an `_ENABLE` write, which asks first while armed (commit f83be0c9, #346)
- **PAR-10** The list belongs to the connection it was read on: after a reconnect it is marked "read on an earlier connection: Refresh Params" and writes are refused until read again (#120)
- **PAR-11** The parameter pages work on the component picked in the connection bar (ADS-B receiver, mLRS radio): Refresh / Write / Commit, plain list, no descriptions; picking never starts a read: "1-ADSB is picked: Refresh Params reads its parameters" (#45)
- **PAR-12** Setup pages, Actions, map and logic use only the autopilot's parameters, whatever is picked (#45)
- **PAR-13** During log playback parameters come from the log; the source shows "telemetry log" (#101)

### Writes from setup pages
- **PAR-14** A write is bound to its vehicle, link and loaded list, checked again after "are you sure?"; a reply is never applied to another vehicle's list (#146)
- **PAR-15** Writes share one queue that survives leaving the page; two quick bitmask clicks keep each other's bits (#146)
- **PAR-16** Fields and drop-downs shrink to their column; the tooltip shows the full selected label (#146)

### FENCE_OPTIONS warning
- **PAR-17** With bit 0 set the row is red in Full Parameter Tree and Param Groups (pages and panels), with the warning in the details once the row is selected (#257)
- **PAR-18** Text: "You will not have control of the aircraft after a fence breach: with this set to 1, every mode change is refused until the aircraft is back inside the fence. Setting it to 0 is strongly recommended."; with 3 it recommends 2, which keeps the other option (#257)
- **PAR-19** Stays until the vehicle has taken a safe value (an unwritten edit doesn't hide it); on Plane and Copter, not Rover; MCS never changes the value itself (#257)

### Param Groups (VEHICLE page and panel)
- **PAR-20** Right-click a parameter to add it to a group; rename, new, delete (commit c9a00820, #103, #309)

### Parameter dictionary (SETTINGS > Online services)
- **PAR-21** Descriptions match the vehicle's firmware release: exact, else closest of the same series, else latest, else Mission Planner's copy; the status line names it, e.g. "ArduPilot 4.7.1 (closest to the vehicle's 4.7.3)", in the warning color when it doesn't fit (#25)
- **PAR-22** Parameters not in it show "Not in the ArduPilot 4.7.1 dictionary"; helicopters use the Copter one (#25)
- **PAR-23** Download releases for offline use (says why while blocked), remove with ✕ (asks), Export… / Import… a chosen set as `.mcsdict`; import also takes a UI profile and never replaces anything newer (#25, #152)
- **PAR-24** UI profile part "Parameter dictionary (for offline use)": files only, unticked by default (#25)

### Replaced or removed on purpose
- **PAR-25** Full Parameter Tree on the CONFIG screen: moved to the vehicle's own screen (#103)
- **PAR-26** Parameter dictionary on CONFIG > System: moved to Online services (#152)

### Changed on purpose in the Rust app
- **PAR-27** A vehicle selected during another's read is read after it, if still selected and disarmed; once it disarms if armed; not at all if no longer shown; Refresh Params meanwhile counts as its read (#346)
- **PAR-28** A read ends with its link (within about 0.1 s; a MAVFTP read when the transfer gives up); the next vehicle is read at once, without a warning about the one that is gone (#345)
- **PAR-29** While a log plays, parameters are read again when playback passes a change or jumps; a change passed during a read, the first one too, is followed by one more read (#351)
- **PAR-30** Another component's list (e.g. an ADS-B receiver) keeps its name when read again (#351)
- **PAR-31** A damaged `param.pck` from the vehicle is refused (#370)
- **PAR-32** Write Params shows its hint also while it is disabled (#371)

## Tuning and graphs

### Data Graph (FLIGHT)
- **TUNE-1** Live graphs of up to 8 values from any readout, extra source or named value; starts with pitch and demanded pitch; several copies, each with its own values (#122, #215)
- **TUNE-2** Values of one unit share a graph; other units get their own on the same time axis (no dual axes) (#122)
- **TUNE-3** "Sets…": demanded pitch / roll, body rates, altitude and target, airspeed with target and throttle, servo outputs 1-4, battery sag, vibration, PID desired / achieved and PID terms for roll, pitch, yaw (#122)
- **TUNE-4** Can also graph the wheel, sail and velocity PID loops, Time in Air and Total Dist Flown (#211, #215)
- **TUNE-5** Time shown 10 s, 30 s (default), 60 s, 2, 5 or 10 min; the last 10 minutes are kept (#122)
- **TUNE-6** Pause / Resume (recording goes on), Clear, ✕ to remove one value; pointing at a moment reads every value then (#122)
- **TUNE-7** Message rate: "Vehicle's rate" (default), 5, 10, 25, 50 Hz; asked only when picked; if denied, half is asked; the vehicle's own rate returns when the graph is hidden, closed or disconnected; disabled during playback (#122)
- **TUNE-8** Notes under the graph: not connected, values not received yet, PID values need GCS_PID_MASK; the Stream editor shows when a PID value is graphed (#122, #215)
- **TUNE-9** Live graphs work during log playback too (#122)

### Gyro / Accel (FLIGHT)
- **TUNE-10** Every onboard IMU (up to 3), one graph per axis for gyro and accelerometer, as "Readings" or "Differences" from the middle sensor (#122)
- **TUNE-11** Numbers are 5 s averages with the spread; ⚠ above 5 °/s or 0.75 m/s²; with three IMUs names the odd one out; with two says it can't be told (#122)

### VEHICLE > Tuning
- **TUNE-12** Every PID loop, navigation, speed / height and position setting on one page, in the order of ArduPilot's tuning guides (#215, #309) [made-up data only]
- **TUNE-13** PID loops as grids, a row per axis and a column per term (P, I, D, FF, IMAX, FLTT, FLTE, FLTD, SMAX); only rows and terms the vehicle has; More PID terms adds D_FF, PDMX, NTF, NEF, ILMI (#215)
- **TUNE-14** Sections come from the parameters present, with old and new names of renamed parameters (Copter 4.7, Plane 4.1 and others) (#215)
  - Plane: rate PIDs, attitude and limits, yaw damper, Navigation (L1), airspeed and throttle, TECS, TECS landing, ground steering; QuadPlane adds VTOL motors, rate, attitude, position, waypoint, loiter
  - Copter / Heli / Sub: motors and thrust, rate PIDs, attitude and input shaping, position controller, waypoint navigation, loiter, pilot feel
  - Rover / Boat: speed and steering-rate PIDs (balance and sail rows), turn and acceleration limits, navigation, sailboat
  - All vehicles: Autotune and gyro / accel filters
- **TUNE-15** Each section has a short note and an ArduPilot docs ↗ button; each field shows its parameter name (#215)
- **TUNE-16** Values are written straight away, asking while armed or out of range; tuned values with a documented range or fractional list get a number box, real choices a drop-down (#215)
- **TUNE-17** Roll and pitch together (multirotor grids only, off by default): a roll gain also writes the same pitch gain, never yaw; while armed each write asks (#215)
- **TUNE-18** Sections fold by a click on the title; Collapse all / Expand all; jumping to a section opens it; folds are saved (#215)

### PID live response graph
- **TUNE-19** On the Tuning page (foldable): desired vs achieved, and P / I / D / FF; pick loop, time window, rate, pause (#215)
- **TUNE-20** Picking a loop opens its section (and the VTOL one on a QuadPlane) and marks it "● on the graph" (#215)
- **TUNE-21** PID_TUNING is asked for only while a graph is shown (#215)
- **TUNE-22** MCS never changes GCS_PID_MASK by itself: Stream has a check box per loop, each written on a tick (asks while armed); Restore (n) writes back the value from before the first tick (kept until MCS closes) (#215)
- **TUNE-23** Only loops in the vehicle's own parameter docs are offered; Rover balance, wheel and sail loops only when enabled; no loops on PX4; hovering a loop says when the vehicle sends it (#215)
- **TUNE-24** Units per firmware: °/s for Copter and Plane rates and Rover steering, m/s Rover speed, ° Rover pitch; no unit for Sub, vertical accel and QuadPlane rate loops (#215)

### PID Tuning and PID Graph panels
- **TUNE-25** PID Tuning panel (any screen, several copies): one Tuning section at a time from a drop-down, the graphed one marked ●, same options as the page (#215, #309) [made-up data only]
- **TUNE-26** PID Graph panel (one per screen): mirrors the page's graph, sharing its loop, window, rate and Stream editor (#215, #309) [made-up data only]

### Replaced or removed on purpose
- **TUNE-27** The name "Tuning" for FLIGHT's live graph: now "Data Graph" (#122, by #215)

## Firmware, CAN, files

### MAVFTP
- **FW-1** File browser for the component picked in the connection bar (default the autopilot) (#103, #309) [never on real hardware]
- **FW-2** Navigation: path links, Up, Refresh, typed path, "Go to…" (/APM/LOGS, /APM/scripts, @SYS, @PARAM, @ROMFS); sorts by name (numbers in order) or size, folders first; filter box (#103)
- **FW-3** Download files or whole folders with subfolders; missing local folders are created (#103)
- **FW-4** Upload several files, asks once before replacing; each checked by the vehicle's CRC32; a cancelled or failed upload removes its partial file (#103)
- **FW-5** View a text file (up to 256 KB) with Copy, new folder, rename, CRC32, copy path (#103)
- **FW-6** Delete asks first (listed in Confirmations); items that can't be deleted are reported, e.g. a folder that isn't empty (#103)
- **FW-7** Ctrl / Shift click and Ctrl+A select; right-click menus for a file, a folder, several items and empty space (#103)
- **FW-8** Keys: F2 rename, F5 refresh, Enter open, Backspace up, Esc clear the selection (#103)
- **FW-9** Progress shows speed, time left and "file 2 of 5"; Cancel stops the whole batch (#103)
- **FW-10** Asks before a transfer while the vehicle is armed (it shares the telemetry link) (#103)
- **FW-11** Works over lossy links and on vehicles without burst mode or file sizes (#103)

### DroneCAN / UAVCAN
- **FW-12** Connects by SLCAN (USB CAN adapter, or the autopilot's USB port switched to SLCAN on CAN1 / CAN2; MAVLink closes there and reopens after Disconnect), MAVLink CAN1 / CAN2, or multicast CAN1 / CAN2 for SITL (#135, #309) [never on real hardware]
- **FW-13** MCS's own node id, optional DNA server (gives ids to devices that ask), .can log of every frame (#135)
- **FW-14** Nodes tab: ID, name, mode, health, uptime, HW / SW version, SW CRC, vendor code, unique id, and an available update when "Check for updates" is on; right-click for parameters, restart, update, GPS passthroughs (#135)
- **FW-15** Node parameters: Refresh, edits highlighted until Write, Discard, search, Modified / Non-default filters, Commit to flash, Reset to defaults (#135)
  - Write sends ENABLE parameters last, saves to flash, and reads again after an ENABLE change
  - .param Load / Save / Compare, with the Full Parameter Tree's compare dialog
- **FW-16** Node firmware update from a .bin / .apj file or the latest stable or beta (ArduPilot, CubePilot), with progress and Cancel; an `.apj` whose image size doesn't match is refused, raw `.bin` is accepted (#135, #181)
- **FW-17** Passthroughs: RTCM injection on TCP 127.0.0.1:5791, u-center tunnel on TCP 127.0.0.1:5792 (Here3+ / Here4) (#135)
- **FW-18** Inspector tab: each message type per node with rate, decoded fields, graph of any numeric field, last 20 messages (#135)
- **FW-19** Stats tab, Debug log tab (last 100), Filter tab (MAVLink CAN only) (#135)
- **FW-20** Restart, Update, Reset to defaults and switching the autopilot to SLCAN ask first (listed in Confirmations) (#135)

### Install Firmware
- **FW-21** Last page of the VEHICLE list: flashes flight controllers over USB, with progress, status and Cancel (#181, #309) [never on real hardware]
- **FW-22** Published firmware from ArduPilot's manifest (cached a day): vehicle (copter, heli, plane, rover, sub, blimp, antenna tracker) and release (stable, beta, dev), board preselected from the connected vehicle; or any `.apj` / `.px4` file (#181)
- **FW-23** Refused before anything is erased: bootloader revision outside 3–5, board id mismatch, image too large, external-flash image, damaged file (#181)
- **FW-24** The written flash is checked (CRC) before the board is started; on a mismatch it is not started. A cut-short update leaves the board in its bootloader; the message says so and to flash again (#181)
- **FW-25** Refused while armed, over a non-USB link, or for a vehicle not connected; only probes the port the user named or one that appears while waiting (#181)
- **FW-26** A USB-connected vehicle is restarted into its bootloader and the link let go, so auto-reconnect doesn't take the port; the joystick stops only once the restart is allowed, a refused restart leaves joystick and link as they were (#181)
- **FW-27** Optional parameter backup first; the flash goes on only if the vehicle and its parameters are unchanged after the dialog (#181)
- **FW-28** Update the autopilot's bootloader: ArduPilot only, disarmed only, confirmed, waits up to 60 s; no clear answer is an error that says to keep the board powered (#181)
- **FW-29** Install a bootloader through DFU mode, from ArduPilot's published bootloader or a file: file checked first (not .hex / .apj, at most 128 KiB), only the pages needed are erased, all read back before leaving DFU; never mass erase, Read Unprotect or option bytes (#181)
- **FW-30** On Windows the page shows which driver the DFU board has and names Zadig if WinUSB is missing (#181)

### `mcs-flash` command line
- **FW-31** `<file> [--port] [--wait]`, `info`, `identify`, `ports` (also lists DFU boards), `bootloader <file>`; never goes online; exit codes 0 done, 1 failed with nothing written, 2 bad arguments, 3 failed after the erase (#181)

### Passthrough (Hardware & files)
- **FW-32** Joins a serial device on one of the autopilot's ports (such as an RFD900 radio) to the autopilot's USB port (#260, #309) [never on real hardware]
- **FW-33** Pick the autopilot port (listed with protocol and baud rate), the device's baud rate, and when it ends: 30, 60 or 120 s without data, or until the autopilot restarts (#260)
- **FW-34** Start writes the serial parameters in the right order, checks the port has gone quiet, closes it and says "Ready: open COM7 in your program" (the real port name) (#260)
- **FW-35** Finish waits until the autopilot has ended passthrough, connects again and puts the parameters back; it offers a reboot because the restored baud rate is used only after a restart (#260)
- **FW-36** Refused while armed, on PX4, during log playback, over UDP / TCP, and on a USB-serial adapter or Bluetooth port (#260)
- **FW-37** If a step fails, what was changed is put back, and anything that couldn't be is named (#260)
- **FW-38** What it changed is saved on disk (`passthrough.json`) before the first write; if MCS closed meanwhile, the next connection to that vehicle shows a message and the page offers to put the values back or leave them; a value changed since by someone else is left alone (#260, #309)
- **FW-39** Second USB port: offered when Windows shows exactly one other port of the same board and a port is set to SLCAN; MCS then stays connected (#260)
- **FW-40** ArduPilot before 4.7.4: warns before Start that the board must be power-cycled after passthrough on the USB port MCS uses, and points to the second USB port; Finish asks for the power cycle if a parameter read isn't answered, then puts the settings back afterwards (#260)
- **FW-41** Links to the DroneCAN page's u-center tunnel and RTCM passthroughs, with the steps, for CAN GPS units (Here3, Here4) (#260)
- **FW-42** Starting ("Hand the port over?") and leaving the changed values ("Forget the old values?") ask first; styles in SETTINGS > Confirmations (#260)

### Changed on purpose in the Rust app
- **FW-43** Garbled bytes from a USB CAN adapter don't end the DroneCAN connection (#370)
- **FW-44** `passthrough.json` is shared with the React app: either one can put the values back (#309)

## Logs and review

### System log and Report an issue
- **LOG-1** System log: last 2000 lines in memory and `mcs.log` (moved to `mcs.previous.log` past 4 MB); `MCS_LOG` sets the level (default info); crashes go in too; repeated lines are limited ("(and N more like it)") (#16)
- **LOG-2** System Log panel (Debug column): level filter, text filter, Copy, Clear (hides only; the file keeps it), Show file (#16)
- **LOG-3** Terrain downloads: one info line per batch ("terrain: 3 squares downloaded, 4 ocean (no tile on the server)"); single squares only at debug level (#42)
- **LOG-4** ⚙ > Report an issue…: summary, what happened, steps; adds version, commit, platform, vehicle, last 100 log lines, end of the crash log; the whole report is shown first, with a warning that logs can hold paths and connection details; nothing is sent by itself (#16)
  - Copy report, or Open on GitHub with a prefilled issue; if too long for a link, logs are left out and the full report goes on the clipboard; typed text is kept until MCS closes (#16)

### MAVLink Inspector (Debug column)
- **LOG-5** Every message type grouped by component, with ID, Hz and bandwidth; component headers stay on top and fold; click a message for its latest fields, enums and flags by name; no graphing (#43)
- **LOG-6** Messages unheard for 3 s are dimmed and show their age; filter by name or ID; "GCS traffic" checkbox (off by default) shows what MCS and other GCSs send (#43)

### Telemetry recording
- **LOG-7** Every live link is recorded to a `.tlog` in Mission Planner's format (messages received and sent), on by default (#101, #309)
- **LOG-8** Logs go to `Documents\MCS\logs\<TYPE>\<sysid>\`, named by local start time; a session that heard no vehicle leaves no file; disconnecting files the log by vehicle, closing MCS while connected leaves it in the folder's top level (#101, #309)
- **LOG-9** SETTINGS > General > Telemetry logs: record on / off (from the next connection), folder with Browse / Default / Show, and the file being recorded (#101, #309)
- **LOG-10** MCS's own Messages lines (e.g. terrain it couldn't send) are written to telemetry logs too (#92) [as built?]

### Opening logs
- **LOG-11** `.bin`, `.tlog` and PX4 `.ulg` open in REVIEW and Log Playback, also with Windows' Open with MCS; the kind is told by contents, not name; `.log` is read as DataFlash; a file changed on disk is read again; Mission Planner's `.tlog` files work too (#101, #138, #170, #222, #298, #309) [Rust app: made-up data only]
- **LOG-12** Log Graph and Log Playback show the same start screen with no log open: Open log…, Download via MAVLink…, Logs folder, what is being recorded, and the logs opened last (#101, #138, #239)
- **LOG-13** A log opened by double-click, Open log… or on REVIEW is open in both REVIEW and Log Playback; Open log… in Log Playback starts playing, from Log Graph or REVIEW it loads paused (#203, #239, #266)
- **LOG-14** While a vehicle is connected a log only opens on REVIEW: it never replaces the vehicle link (#203, #239)
- **LOG-15** Open log… remembers the last folder, one setting for both pages (#203)
- **LOG-16** PX4 `.ulg`: graph any field, flight path, messages, parameters, flight modes, and play back on every panel; offered in file pickers, start screen, recent logs, LOG menu (naming the PX4 log and its version), and "Review" after a download (#298)
  - Shows when mission items were reached but no mission line, and MISSION can't load a mission from it; no units or field / parameter descriptions; PX4's number-only events aren't turned into text (#298)
  - Older and newer PX4 field names are both read (v1.6 to v1.15 tried); damaged or cut-off logs still open (#298)

### Download via MAVLink…
- **LOG-17** On Log Playback, REVIEW, Log Graph's start screen and the LOG menu: lists the vehicle's onboard logs, several can be ticked; progress, speed and time left in the button; continues with the window closed; Cancel (#220, #309)
- **LOG-18** Downloaded logs have Review and Show file buttons (#220)
- **LOG-19** Off with no vehicle, while a log plays and while armed; stops on Cancel, link change, arming or 20 s with nothing new, and the vehicle is told to stop (#220)
- **LOG-20** Saved as `<date> log <n>.bin` in the vehicle's folder in the logs folder (PX4: `.ulg`, which opens since #298); existing files are never replaced, partial ones never left (#220, #298)

### Log Playback
- **LOG-21** Plays `.tlog`, `.bin` and `.ulg`: HUD, map, status, messages and every other panel show the flight like a live vehicle; mission, fence, rally and parameters are rebuilt as of the play position (#101, #170, #298, #309)
- **LOG-22** Controls: back to start, back 10 s, play / pause, speed 0.25× to 50×, seek slider, Stop, pause logic, smoothing; shows start time, message count, position / length; Play at the end starts over (#101, #170, #203, #222)
- **LOG-23** Sends nothing to any vehicle and isn't recorded; a paused log stays "connected" (#101)
- **LOG-24** Back 10 s and jumping back cut the 2D and 3D track there; a jump draws no line across, and back 10 s starts from the moment on screen (#203, #309)
- **LOG-25** "Smooth playback", on by default, carried in profiles; smoothing is faster at higher speeds (#210)
- **LOG-26** "Pause logic functions", on by default (#203, #309)
- **LOG-27** `.bin` feeds attitude, position, GPS, speeds, throttle, batteries, modes, arming, messages, RC and servo channels, home, vibration, terrain, power, at most 10 Hz (#170)
  - And the whole HUD: angle of attack and sideslip, EKF pill, wind (synthetic airspeed), EKF velocity, Plane waypoint distance / bearings / errors / tape targets, RSSI, airspeed source flag (#210)
  - Limits: messages at Info severity, no Rover throttle, no parameter defaults (#170)
- **LOG-28** Playback and REVIEW use the same time axis, the log's own time zero (#222)
- **LOG-29** "Play from here" on REVIEW and Log Graph plays from the moment clicked, from the start if none; never replaces a vehicle link and says why (#222)

### Bookmarks (this session only)
- **LOG-30** + Bookmark marks the moment shown; on the slider, the graphs and in a list; a click plays from it; can be removed (#203)
- **LOG-31** They belong to the log: can be made on REVIEW or Log Graph without playing it, kept while the log is open or playing, gone when neither (#222)
- **LOG-32** Numbered marks on the Log Map (at altitude in 3D): pointing shows the moment, a click keeps it, right-click offers Play from here and Remove bookmark; the same on a bookmark's line on the graph (#224)
- **LOG-33** Bookmark tool in the Log Map's Tools column (2D and 3D): a click on a track or message dot bookmarks its moment, asking which pass if several; bookmarks are always drawn while the tool is in use (#224, #276)

### Log panels and linked moment
- **LOG-34** Log Graph (with its fields), Log Map, Log Parameters and Log Messages are dock panels to tab, split and pop out, on any screen (#143, #203, #224, #309)
- **LOG-35** REVIEW's default layout: Log Graph above Log Map, Log Messages at the right with Log Playback under it; Log Parameters is added from the window menu (#143, #224)
- **LOG-36** Pointing at the graph, a message, a track, a dot, a waypoint mark or a mission marker moves every log view to that moment; a click keeps it; moving off goes back to the kept one (#143, #224)
- **LOG-37** Right-click on the Log Graph or Log Map (2D and 3D): Play from here, Add bookmark here, whether playing or not; where the track passes a spot more than once, a submenu lists the passes, and pointing at one shows it on map and graph (#224)

### Log Graph
- **LOG-38** One graph on REVIEW and on any screen; a playback timeline while its log plays: a playhead that pages along, and a click seeks (#203, #224, #309)
- **LOG-39** Log Fields is folded in, with a Fields button that shows or hides the list (#224)
- **LOG-40** Click a field for the left axis, right-click for the right axis; shows flight modes, waypoints and messages (#138)
- **LOG-41** Drag selects a stretch, to zoom to or fit a line to (slope, value at the start, R²); Shift+drag pans, wheel zooms; hint says "Click: go there" (#138, #300)
- **LOG-42** The selection is a light band with edges that can be dragged; its bar and fit table float over the graph (#143)
- **LOG-43** Hover readout: time, mode, each field's value with unit, waypoint or message there; in a selection also each field's min, max, mean over every sample; same look as the Mission Graph's (#143)
- **LOG-44** Field search is fuzzy over name, id (gpsalt, gps.alt), unit and ArduPilot's log docs, with typos and synonyms (airspeed / As, climb / CRt); every word must match, best first; the docs show under a field found by them and in tooltips (#138, #309)
- **LOG-45** ArduPilot's log docs download at most weekly and work offline from the copy; a failed download is tried again after an hour (#138)

### Log Map
- **LOG-46** GPS and EKF paths, mission, message dots; keeps its view when a `.tlog` is linked, refits only for another log (#138)
- **LOG-47** Same layer switches in 2D and 3D, one saved setting per Log Map tab, carried in UI profiles: each log track (GPS, EKF), Mission, Waypoints, Waypoints reached (`.tlog`, `.ulg`) / started (`.bin`), Terrain warnings, Messages, Bookmarks, Overlays (KML) (#193, #224, #276, #309)
  - Mission and Messages are the Log Graph's own settings, switched in both places (#224, #276)
  - With Mission off, its waypoints, flags and terrain warnings are hidden and their switches grayed ("Switch Mission on to show it"); the choices come back with it (#276)
  - 3D's Fog, Grid and Contours stay with the terrain settings; the Log Map in 3D doesn't pick up layers hidden on the tab's 3D Flight Map (#276)
- **LOG-48** 3D: tracks at their logged altitudes, the log's vehicle at the moment pointed at, the mission at its altitudes with markers and loiters; the camera follows the moment playing, else the one clicked, not the pointer (#224)
- **LOG-49** Message dots where the vehicle was, colored by level; pointing lists the messages there, a click keeps the moment (#138, #224)
- **LOG-50** The map rings the current message's dot and lights the waypoint flown then (#143)
- **LOG-51** Hovering a mission marker previews the next time that item started; each click steps to the next one; item starts / arrivals are small flags above the markers; right-clicking a flag offers the moment's menu, in both views (#143, #276)
- **LOG-52** At most 500 flags are drawn; 2D draws the mission as straight legs, 3D as flown (#276)
- **LOG-53** The live vehicle's track, mission and fence, the plan, Expected path and Antenna LOS are not shown (#224)
- **LOG-54** Map and graph follow the theme at once; the mission route stays yellow (#143)

### Log Parameters and Log Messages
- **LOG-55** Parameters: the Full Parameter Tree's groups and docs, with a "Not default or changed in flight" filter; one changed and changed back still counts (#138)
- **LOG-56** Messages: filter by Error / Warning / Info; a `.bin`'s errors (ERR) and events (EV) shown with ArduPilot's names and a severity; lights and scrolls to the latest message at the moment shown (#138, #143)
- **LOG-57** REVIEW finds the `.tlog` of the same flight by time in the telemetry log folder and offers a one-click Link, for the messages' severities; Unlink undoes it; few matches are flagged (#138)

### Replaced or removed on purpose
- **LOG-58** Fixed field list and a drawer under REVIEW's graph (#138): dock panels (#143)
- **LOG-59** Default REVIEW layout with a separate Fields panel at the left and Messages at full height (#143): Fields inside Log Graph, Log Playback under Messages (#224)
- **LOG-60** "Telemetry Logs" tab (#101): Log Playback (#203)
- **LOG-61** "Load Log…", off while a live link is open (#101): Open log…, which then opens on REVIEW only (#239)
- **LOG-62** A seek cleared the map track (#101): only the part after the moment goes (#203)
- **LOG-63** `.bin` playback showed NO SRC as airspeed flag and no navigation targets (#170): both filled in (#210)
- **LOG-64** Log Graph greyed out in the module menu until a log is loaded (#203) [as built?]: it has a start screen instead (#224, #239)
- **LOG-65** Playback controls on REVIEW's graph and Log Graph (#222): only Log Playback has them (#224)

### React only, nothing to check
- **LOG-66** A Report an issue window that fails to load shows an error with Try again / Close (Esc), not a blank app (#26)

### New in the Rust app
- **LOG-67** "Download via MAVLink…" sits beside MAVFTP, all with one list; from a pop-out it opens in the main window (#309)
- **LOG-68** After a jump in a played log, the last message is whole, also if it was sent in pieces (#359)

## Simulator

### Panels and start
- **SIM-1** ArduPilot SITL: Plane, QuadPlane, Copter, Heli, Rover, Boat; Stable (latest release) / Beta / Latest (development); downloaded on first use, starts hidden, connects by itself over TCP; always ends with MCS (#1, #309)
- **SIM-2** Stable simulators for every vehicle except Heli come with the installer and start offline; the first-start text says so (commit f83be0c9, #300)
- **SIM-3** Simulator and Simulator Log are panels usable on any screen; copies share their options (#9, #309)
- **SIM-4** SIMULATE has a Flight Map, so the simulated vehicle is watched where it was started (#272)
- **SIM-5** Start / Restart, Stop and download progress stay at the bottom of the panel while its options scroll (#1, #275)

### Start position
- **SIM-6** Set on a map: drag the start flag, or right-click any Flight or Mission Map; only the saved setting changes, a running simulator uses it at its next start (#1, #224, #272, #309)
- **SIM-7** Typed in the panel with the mission table's cells, in the chosen position format: Lat and Lon with mouse-wheel steps, or one field in DMS / UTM / MGRS, and a right-click "Enter as…" / "Copy as…" menu (#61, #275)
- **SIM-8** Default start is Meigs Field, Chicago (181 m) (commit 2cb4b470)
- **SIM-9** A new start takes its ground altitude from terrain, typed or set on a map; it can still be edited; altitude and preview follow the terrain source, with their own gap filling box (commit 2cb4b470, #166, #275)
- **SIM-10** "Flying site (RealFlight)" list, always shown, also with SITL's built-in physics; a site sets the start position, ground altitude and heading; moving the flag or changing altitude or heading makes it read Custom (worked out from the values) (#261)
  - Eli Field 40.059376, -88.551344, 206.1 m, 43° (#261)
  - Superstition Field 33.4430217, -111.5888472, 520.7 m, 254° (#261, #270)
  - Santa Clara County Model Aircraft Skypark 37.173023, -121.681603, 102.6 m, 136° (#261)
  - Triple Tree Main Flight Line 34.675012, -81.995592, 187.7 m, 27° (#261)
  - USAF Museum 39.773793, -84.108337, 243.1 m, 274° (#261)
  - Headings are runway bearings (#270)
- **SIM-11** The map jumps to the new start when it is out of view; the flag on the Flight and Mission maps follows (#261)

### Options
- **SIM-12** Heading, ground altitude, speed-up 1 / 2 / 3 / 5 / 10×, Reset parameters, Re-download simulator; progress and log (#1, #309)
- **SIM-13** "Custom SITL program" (own .exe / .elf) and "Extra arguments" (commit f83be0c9); a -M / --model typed there replaces MCS's own (#105)
- **SIM-14** Physics model: ArduPilot's built-in SITL models for the chosen vehicle, 56 in all (plane-jet, quadplane-tilt, hexax, heli-dual, rover-skid, sailboat…), each with ArduPilot's default parameters (#105)
  - A non-default model has its own working folder (`run\<model>`), so saved parameters don't mix; the default model keeps `run\<vehicle>` (#105)
- **SIM-15** Parameter file (optional, with Browse…): loaded after the physics model's defaults, so its values win; `NAME value` and `NAME,value` lines both load (#270)
  - While set, the panel says values already saved on the simulated vehicle stay unless Reset parameters is ticked (#270)
  - A missing file, or a path with a comma, stops the start with a clear message (#270)

### RealFlight
- **SIM-16** Button puts "--model flightaxis:127.0.0.1" in Extra arguments (replacing any other model, keeping the rest) and holds speed-up at 1×; doesn't overwrite an address the user typed (#105)
- **SIM-17** Setup notes for 8, 9 and Evolution under the field; a note says to open the same airport in RealFlight (#105, #261)
- **SIM-18** Start checks RealFlight's port (TCP 18083) and fails in about 2 s saying what to change (#105)
- **SIM-19** Heading works: MCS turns RealFlight's world so the aircraft starts facing it, also after each RealFlight reset; heading, track, velocity and wind on the map are true; tooltip and note explain it, and that the flight mode follows the controller's channel 8 switch (#270)
- **SIM-20** The log says which side stood still (RealFlight late by 0.5 s or more, not answering or not reachable; SITL silent for 1 s or more), each kind at most once per 10 s, with a summary at the end (#270)

### Replaced or removed on purpose
- **SIM-21** Start Position panel (#9), later the Simulator Start map (#224, #261): SIMULATE's Flight Map (#272)
- **SIM-22** A click on the start map set the start (#1): right-click menu or the flag (#224, #272)
- **SIM-23** Bundled Plane, Copter and Rover only (commit f83be0c9): every vehicle except Heli (#300)
- **SIM-24** Heading "has no effect" with RealFlight (#261): it works (#270)
- **SIM-25** Superstition Field at 33.443111, -111.588766, 74° (#261): moved and turned (#270)
- **SIM-26** "Switch to FLIGHT to fly." at the end of the log: gone (#275)

### New in the Rust app
- **SIM-27** TCP port field: default 5760, 1024 to 65526, empty means 5760; saved with the other options; hidden in the web demo (#328) [web]
  - React always used TCP 5760 (#1)
- **SIM-28** Start checks SITL's port and the ports 2 and 3 above it; a taken one is named in the message with a free one suggested; ports that `--serial1` / `--serial2` in the extra arguments send elsewhere aren't checked (#328)
- **SIM-29** Stop closes the link of the port the simulator was started on, even if the field changed; Restart closes the old link first (#328)
- **SIM-30** Known limit: two copies of MCS simulating the same vehicle and model share one folder for saved parameters and logs (#328)

## Logic, buttons, joystick

### Logic Functions (SETTINGS)
- **LOGIC-1** "When all / any of these are true, do this" rules with a one-line summary; each condition shows its live value and ✓ / ✗ (commit 268d2de8, #309)
- **LOGIC-2** Conditions, with "or" lists and a hold time (commit 268d2de8, #211):
  - armed, connected, flight mode, ready to arm, EKF, GPS fix, home set, link lost, vehicle type, time since armed, flying, landed state, failsafe, outside fence
  - mission command being flown, last WP reached, distance from a point, vehicle message contains "…", RC and servo channels 1 to 16
  - every numeric readout, Time in Air and Total Dist Flown too (the H:M:SS one cannot); other functions, buttons and switches
- **LOGIC-3** Actions: HUD text while active, message / pop-up, "Speak", sounds, change mode, RTL, go to WP, servo / relay, change parameter, arm / disarm, read / write mission, any MAVLink command, set switch, switch screen (commit 268d2de8, #300)
- **LOGIC-4** "Switch screen" lists the current screens, your own included; an old one that switched to LAYOUT opens SETTINGS (#6, #201)
- **LOGIC-5** "Change a parameter" works without the parameters having been read (#12)
- **LOGIC-6** Vehicle commands run once per activation, only when connected; per-function "Prompt for confirmation" (Send / Don't send, 20 s without an answer = not sent); arm / disarm always ask; writing an empty mission is refused; all logged to Messages (commit 268d2de8)
- **LOGIC-7** Repeat guards: 30 s for vehicle commands, 5 s for other one-off actions; button presses skip them (#12)
- **LOGIC-8** Each function has Vehicle (Selected vehicle, default, or Vehicle N) and For (Any vehicle, default; Fixed wing incl. VTOL; Multirotor / heli) (#12)
  - Selected vehicle + a kind: watches the selected vehicle if of that kind, else the first of that kind
  - A function for a kind that isn't connected stays off without running its "when it stops" actions; the editor says "Doesn't apply now" and why
- **LOGIC-9** Selecting another vehicle never fires actions; turning off or deleting a function never runs its "when it stops" actions (#12)
- **LOGIC-10** Checked 20 times a second and keep running if the UI fails; chains settle in one step; loops can't spin; open questions survive a UI reload (#12)
- **LOGIC-11** Pause while a log plays: "Pause logic functions" on FLIGHT's Log Playback panel (on by default); unticked they run on the log, but commands are still never sent (#101)
- **LOGIC-12** 13 examples (Auto Takeoff HUD text, low battery, fence, failsafe, payload button, Loiter hold switch, …); airspeed sensor failure and "High angle of attack" (yellow "High AOA" at 9° or more) are for fixed wing (commit 268d2de8, commit 5bb68cdf, #12)
- **LOGIC-13** Comparison drop-downs show symbols (≥ > ≤ < = ≠); new number conditions start with "is at least (≥)" (commit 5bb68cdf)
- **LOGIC-14** Export / import `.mcslogic`, imported as copies; a function using something this version lacks comes in switched off (commit 268d2de8, #14)

### Buttons & Switches (SETTINGS)
- **LOGIC-15** A button runs a list of actions; a switch has a list for on and one for off: mode, waypoint, servo, relay, parameter, any MAV_CMD with P1 to P7 (#46, #309)
- **LOGIC-16** Picker of about 20 common commands: reboot, calibrations, start mission, pause / continue, set home, VTOL transitions, fence, camera, gripper, parachute, engine, battery reset (#46)
- **LOGIC-17** The vehicle's answer shows on the button for 4 s without resizing it, and in Messages (#46)
- **LOGIC-18** Each has its own confirmation style and hold time, asks only before something that goes to the vehicle; also set on SETTINGS > Confirmations and the Actions tab page (#46)
- **LOGIC-19** Reboot while armed is sent after asking; the refusal says "(the autopilot refuses to reboot while armed)" (#46)
- **LOGIC-20** Switch option "Go back if the vehicle refuses" (also when it doesn't answer) (#46)
- **LOGIC-21** A profile import warns when the Actions tab brings tiles for buttons that won't be here ("Deleted button") (#46)

### Logic Controls panel
- **LOGIC-22** Your buttons and switches, and a light per active function; compact two-line tiles, largest font that fits, full name as tooltip (commit 268d2de8, commit 5b0b0288, #309)
- **LOGIC-23** Logic Controls and Logic Functions link to the Buttons & Switches page (#46)

### Joystick panel
- **LOGIC-24** Under Settings in the add-panel menu, movable: several devices at once, Xbox-style gamepads and any other game controller Windows lists (sticks, throttles, pedals); works while MCS isn't the focused window (#155, #309) [never on real hardware]
- **LOGIC-25** Sends at 25 Hz: RC overrides for Plane, Copter, Rover; MANUAL_CONTROL for Sub (#155)
- **LOGIC-26** One setup per kind of vehicle (Plane, Copter, Rover / Boat, Sub); until edited, a default for the devices plugged in, with yaw on pedals and throttle on a throttle unit if found (#155)
- **LOGIC-27** Axes: each row picks device and axis; Detect waits for a move and assigns it; live value, channel or Sub axis, lever, reverse, expo, deadzone, value sent (#155)
- **LOGIC-28** Buttons: + Add button takes the next button pressed on any device; ✕ removes; runs an Actions tab button, any flight mode, Joystick off, or on Sub the vehicle's BTNn_FUNCTION button (#155)
- **LOGIC-29** A joystick button for an Actions button asks as SETTINGS > Confirmations says for that button (Click twice = press twice; Click, then hold = hold) (#155, #309)
- **LOGIC-30** Off at start; turning it on asks first (listed in Confirmations), from the panel or the Actions tile (#155)
- **LOGIC-31** Turns on only with all of these (#155):
  - a valid setup, every device used plugged in and heard, sticks centered and levers at idle
  - RC1-8 MIN / TRIM / MAX and the mode channel read by name, and the mode channel not on a stick
  - overrides allowed, MCS's GCS id accepted
- **LOGIC-32** Turns off by itself when a device, the link or the vehicle goes, a send fails, the setup changes, or a "Joystick off" button is pressed; the panel shows why it last stopped (#155)
- **LOGIC-33** On every stop, disconnect, new link, SLCAN takeover or closing MCS it sends the release 3 times (RC 0 on channels 1-8; Sub neutral), never the last stick position (#155)
- **LOGIC-34** Buttons act only while it is on and only on the vehicle it drives; turning off cancels holds and open confirmations; a refused switch to another vehicle leaves the first one on (#155)
- **LOGIC-35** Its reboot button is refused while ESC_CALIBRATION is 3 (#259)
- **LOGIC-36** Messages ("isn't plugged in", "was unplugged or stopped answering") name an Xbox-style pad "Xbox-style gamepad 1", not "xinput:0"; other joysticks show their id while unplugged (#300)

### Changed on purpose in the Rust app
- **LOGIC-37** Controllers that send several HID reports: buttons held in one report stay held when another arrives (#353)
- **LOGIC-38** Can't be turned on until every axis of its setup was read: "MCS hasn't heard from Hotas Z axis yet: move it"; an unused axis may stay unread (#353)
- **LOGIC-39** A controller unplugged and back while the joystick is on turns it off and sends the release (#353)
- **LOGIC-40** Start check: what the axis would send after deadzone and expo must also be within 10% of rest (levers, reversed ones too); when only the expo is in the way: "Left stick ↕ is a little off its rest, and its expo makes much of that: let go of it, or give it more deadzone" (#355)
- **LOGIC-41** Importing a logic functions file with a malformed condition or action leaves out those entries and lists them (#370)
- **LOGIC-42** Joystick profiles: several named setups per kind of vehicle (new as a copy, rename, delete, select while off); setups saved before are the profile "Default"; the Joystick On tile's tooltip names the profile
- **LOGIC-43** The joystick's send rate is set per profile, 5 to 50 Hz (25 by default); the panel warns, or refuses to turn on, when it is too slow for RC_OVERRIDE_TIME, RC_FS_TIMEOUT or Sub's FS_PILOT_TIMEOUT

## RTK

### Source and sending (SETTINGS > Connections > RTK / GPS Inject)
- **RTK-1** Sends RTCM 3 corrections to the vehicle's GPS over the vehicle link (#242, #309) [never on real hardware]
- **RTK-2** Sources: Base GPS (serial; port and baud), NTRIP caster, TCP, UDP (this PC only, or every interface) (#242)
- **RTK-3** Defaults: serial 115200 baud, u-blox setup on, survey-in 2 m and 60 s, NTRIP port 2101, TCP 2101, UDP 2102, sending on; each source kind's fields are kept when switching kinds (#242)
- **RTK-4** Never connects at startup; retries every 3 s when a source drops; source and fields are locked while connected ("Disconnect to change the source") (#242)
- **RTK-5** "Send corrections to the vehicle" can be turned off while the source stays connected (#242)
- **RTK-6** Shows messages received, constellations, rates, frames sent / not sent / too long, and send errors (#242)
- **RTK-7** Connection settings, NTRIP password included, are left out of UI profiles; saved base positions are an opt-in profile category (#242)

### NTRIP
- **RTK-8** Paste an http://user:pass@host:port/MOUNT address to fill the fields (#242, #309)
- **RTK-9** List mountpoints shows the caster's table sorted by distance from the vehicle (#242)
- **RTK-10** Can send the vehicle's position (GGA) every 10 s for network streams that need it (#242)

### Base GPS and survey-in
- **RTK-11** u-blox base setup is optional; it turns on RTCM 1005, MSM4 1074 / 1084 / 1094 / 1124 and 1230 (#242)
- **RTK-12** Survey-in with accuracy and time limits, live progress and Restart survey-in; the accuracy label shows its unit: "Accuracy (m)" / "Accuracy (ft)" (#242, #295)
- **RTK-13** Save position after a survey-in; saved base positions with Use (fixed mode) and Remove (asks first) (#242, #309)
- **RTK-14** A survey-in that has just started shows "Surveying in…", the seconds and observation count, and no position until the base reports a valid one; an invalid position never becomes the base (#251)
- **RTK-15** Restart, and connecting with a base that kept an old survey-in, really start a new one: sent only after the base confirms "off" and 1 s has passed, or after 3 s with no answer; meanwhile "Starting the survey-in…" and the old position hidden (#295)
- **RTK-16** If the base still reports its finished survey-in 3 s later, the page says "The survey-in didn't start: …" instead of showing it as valid (#295)
- **RTK-17** Plot of the base's position fixes, the same scatter as the vehicle GPS plot, with satellites and horizontal accuracy; cleared by a restart or reconnect; invalid, time-only and time-mode fixes left out (#295)
- **RTK-18** The page explains why the ± stops improving once valid and how to do better (a lower accuracy or a longer time) (#295)

### Vehicle GPS card
- **RTK-19** Recent positions scattered around their average, colored by fix type, with rings at round distances and a CEP circle; "This fix" (default) zooms to positions since the fix type last changed, "All" shows the last 5 minutes (#242)
- **RTK-20** Fix type and satellite count over 5 minutes with hover tooltips; each color has a text label; HDOP too (#242)

### Changed on purpose in the Rust app
- **RTK-21** If reading an NTRIP caster's list crashes, the page says so instead of just stopping (#334)

## Relay and web browser endpoint

### GCS Relay (SETTINGS)
- **RELAY-1** Other ground stations connect to MCS instead of the vehicle; saved endpoints start with MCS (#137, #309, #374)
- **RELAY-2** Endpoints: UDP server, UDP to an address, TCP server, serial port; servers limited to this PC (127.0.0.1) or to a list of allowed IPs, checked before saving; a new list disconnects who it leaves out (#137)
- **RELAY-3** Lists the ground stations per endpoint: system id, last heard, messages sent on, kept back, answered by MCS; a server's stations can be disconnected (#137)
- **RELAY-4** Monitor only (default): nothing reaches the vehicle; commands, missions and parameter changes are refused at once, with the text "MCS: monitor only, not sent to the vehicle" at most every 10 s (#137)
- **RELAY-5** Full control: asks first (listed in Confirmations); messages go under the station's own ids; its commands are logged and go in the .tlog (#137)
- **RELAY-6** "Answer reads from MCS" (on by default): parameters, mission / fence / rally and single messages answered from what MCS has heard; the relay never asks the vehicle itself; MAVFTP refused in Monitor mode so stations fall back to the parameter list (#137)
- **RELAY-7** A station using MCS's system id is flagged "⚠ same as MCS"; with control, also a warning in Messages (#137)
- **RELAY-8** Log playback isn't relayed; a slow endpoint drops telemetry rather than hold up the link (#137)

### New in the Rust app
- **RELAY-9** Endpoint type Web browser: a tablet or PC opens MCS in its browser, nothing to install; in place of #184, not in the last React version (#184, #371) [web]
- **RELAY-10** The browser is one more ground station with its own settings, layout and plan, not a view of the PC's window; it doesn't see the PC's plan, logic functions, plugins or logs (#371) [web]
- **RELAY-11** Endpoints start as "This PC only" and Monitor only; Monitor only / Full control is enforced on the PC for each message (#371) [web]
- **RELAY-12** Pairing with a 6-digit code shown on SETTINGS > GCS Relay; five wrong codes in a row make a new code, with a 30 s pause (#371) [web]
- **RELAY-13** The PC gives each browser its system id; browsers' heartbeats never reach the vehicle; at most 32 connections per endpoint; an allowed-addresses list; turning the endpoint off disconnects its browsers at once (#371) [web]
- **RELAY-14** In the browser (#371) [web]:
  - FLIGHT, SETTINGS, and MISSION with Read, Write, Write Fast, fence, rally; Fly To Here, Change Altitude, Set Loiter Radius, Reboot
  - VEHICLE: preflight, servo output, failsafes, battery, tuning, parameter tree, groups, hardware id
  - Left out on purpose: motor test, ESC calibration, firmware flashing, simulator, plugins, joysticks
  - Not yet: OSD, other calibrations, DroneCAN, MAVFTP; no phone layout
- **RELAY-15** Browser parameters are read with Refresh Params only, over the list protocol, so firmware defaults aren't known (#371) [web]
- **RELAY-16** Known limit: after one side writes a mission or parameters, the other shows the old ones until Read / Refresh Params (#371) [web]
- **RELAY-17** Open to the network: HTTPS only (TLS 1.3), `http://` is sent on to `https://`; "This PC only" stays plain HTTP (#377) [web]
- **RELAY-18** MCS makes its own certificate, offline, kept about two years; its SHA-256 fingerprint shows under the pairing code to compare with the browser's warning; if none can be made the endpoint shows an error and never opens unencrypted (#377) [web]
- **RELAY-19** A plain `cargo build` has no page in it, and the endpoint says so (#371) [web]

## Plugins

### Running plugins
- **PLUG-1** A plugin is its own program (any language), run without a window at low priority, with a time limit and Cancel; it ends with MCS and can't slow or crash it (#47, #309)
- **PLUG-2** Can be a script run by a program on PATH (Python, Node, PowerShell); a program in the plugin's folder wins; the Microsoft Store's Python shortcut is recognized: "python isn't installed: only the Microsoft Store shortcut to install it was found" (#51)
- **PLUG-3** Manifest `mcs-plugin.json`: unknown fields refused, every problem named (#48)
- **PLUG-4** A run gets the MISSION plan with unsaved edits and the terrain around it (terrain fetched only when Online); refused without a mission or when turned off (#48)
- **PLUG-5** Service plugins stay running: telemetry (0.2 to 10 Hz), plan as edited, map drawings and markers, messages with their page; dragging a plugin's marker tells the plugin the new position (#49)

### SETTINGS > Plugins
- **PLUG-6** List with "Add plugin folder…"; per plugin its facts, settings in your units (range checked), Run now / Cancel, run log, on / off, Refresh; plugins in the `plugins\` folder are listed turned off (#48)
- **PLUG-7** Services: Start / Stop / status, "Start with MCS", "running" in the list (#49)

### Permissions and commands
- **PLUG-8** Telemetry, mission, map: asked in the manifest, ticked by the user; changing them stops the service; taking map back removes its drawings at once (#49, #309)
- **PLUG-9** "Send vehicle commands": mode, RTL, go to waypoint, servo / relay, parameter, arm / disarm, read mission, any command, write a mission it supplies (never an empty one); the MISSION plan is left alone (#50)
- **PLUG-10** Commands ask: Plugin "<name>" wants to: Send / Don't send, 20 s; arm / disarm always ask; at most 4 waiting (#50, #331)
- **PLUG-11** "Send without asking" only while disarmed; "…also while armed" is a second box, off by default and cleared with the first (#50)

### Plugin pages and panel
- **PLUG-12** Each plugin's page is listed by its own name under Mission in the add-panel menu; several copies ("Antenna LOS 2") (#48)
- **PLUG-13** Pages run sandboxed: no network, no storage, no access to MCS; they can keep up to 256 kB of data in MCS (#47, #48)
- **PLUG-14** Pages follow MCS's theme live and work in pop-out windows: theme, saved data and map drags (#48, #84)
- **PLUG-15** Pages can play video and audio carried inside the page (sound only after a click in it), nothing from the network (#52)

### For authors
- **PLUG-16** Author guide `docs/plugins.md` and the Breadcrumbs example in Node and Python (track, draggable Base marker, distance, RTL button) (#51)

### Replaced or removed on purpose
- **PLUG-17** Hand-wired "Antenna LOS" panel (line of sight from the ground antenna along the mission, 3D page): an ordinary plugin (#47, by #48)

### Changed on purpose in the Rust app
- **PLUG-18** No web page inside a panel: a plugin's `ui` chooses `panel` (MCS draws text, values, buttons, inputs, tables, charts), `window` (its own, with an Open window button) or `browser` (its page in the user's browser, with Open page) (#331)
- **PLUG-19** One Plugin panel in the add-panel menu under Mission; Start / Stop, Run / Cancel and the Open buttons on it and on SETTINGS > Plugins; permissions, settings and autostart only on SETTINGS; old React layouts keep their plugin panel (#331)
- **PLUG-20** Plugin protocol 2; protocol 1 plugins are refused with a message that says why (#331)
- **PLUG-21** Browser pages: only on 127.0.0.1, with a secret in the address, opened only on a click (#331)

### New in the Rust app
- **PLUG-22** A run can write a result: a read-only view in the panel, or a page for the browser (#331)
- **PLUG-23** Numbers with a `quantity` show in the user's units; a new view doesn't overwrite a field being typed in; a click isn't taken for a button that changed while pressed (#331)

## Video

### Streams (SETTINGS > Video streams)
- **VID-1** Streams are set up once, by name (else listed by address): add, edit, delete (asks first); the Video panel has the same form (#296, #309) [made-up data only]
- **VID-2** Kinds (#296, #309, #320):
  - RTSP: H.264, H.265, MJPEG over TCP or UDP (Transport choice), with user name and password
  - Web stream: HLS, MJPEG, WebRTC (WHEP), MP4 / WebM; Kind of stream defaults to "Find out from the address"
  - UDP: H.264 or H.265 as RTP sent to a port of this PC; the codec is found out; stays with the first sender until it is silent for 1 s
  - Capture device: webcams and USB receivers, picked from a list that updates when one is plugged in; "Allow the camera to list devices" button when needed
- **VID-3** WebRTC takes H.264, H.265, VP8, VP9, AV1; HLS encrypted with AES-128 plays; copy-protected HLS (SAMPLE-AES, DRM) is refused (#320)
- **VID-4** No sound, recording, `rtsps://`, MPEG-TS, multicast or custom pipelines, on purpose (#296)
- **VID-5** Camera logins are stored on this PC, unencrypted, and never exported in a profile; a profile carries only which stream a panel or HUD shows (#296)

### Watching (Video panel and HUD background)
- **VID-6** Both show RTSP cameras, web streams, UDP streams and capture devices (#296, #309)
- **VID-7** Video panel: stream list at the top, Stop / Watch, Edit; always shows the whole picture (#296)
- **VID-8** One RTSP, UDP or MJPEG stream shown in several places is received once; HLS, WebRTC and files are fetched by each view (#296)
- **VID-9** Late frames are dropped and it goes on from the next key frame (#296)
- **VID-10** A lost stream is retried after 1, 2, 5, then every 10 s; a refused login or unsupported format waits for the user ("Try again now") (#296)
- **VID-11** A view hidden for 10 s stops its stream and starts again when shown (#296)
- **VID-12** Clear reasons when there is no picture: no answer, login refused, codec can't be decoded ("Set the camera to H.264…"), a web page instead of a stream, nothing arriving on the UDP port, no key frame, device in use, camera not allowed by the PC's privacy settings (#296)

### Changed on purpose in the Rust app
- **VID-13** Panels with the same WebRTC stream share one connection, ended when the last closes; no STUN / TURN server is asked; an outside server can't point MCS at this PC; Offline counts (#320)
- **VID-14** Low-latency HLS skips `#EXT-X-GAP` pieces; HLS in MP4 pieces and WebM (10-bit too) play every frame (#320)
- **VID-15** H.265, VP9 and AV1 need Windows' own extensions; Linux and macOS play only MJPEG (left for after 0.11.0) (#320)

### React only, nothing to check
- **VID-16** WebView2's camera prompt skipped for MCS's own page (#296)

## Settings, units, confirmations

### SETTINGS > General
- **SET-1** Holds units, position format, theme, connection, This GCS ID, spoken alerts, keep awake, telemetry logs, map and terrain data; map sources and the parameter dictionary are on Online services (commit 268d2de8, #13, #25, #28, #309)
- **SET-2** Units per quantity: speed (m/s, kph, mph, kts), altitude (m, ft), distance (m, ft, mi, nm), radius / short distance (m, ft), vertical speed; "Reset to metric"; everything sent, saved and in files stays SI; parameters and Raw P1–P4 are never converted (commit 3cf17682)
- **SET-3** Position: Decimal degrees (default), Degrees, minutes, seconds, UTM or MGRS; saved with Units in UI profiles; only what is shown and typed changes, plans, files and the vehicle stay in decimal degrees (#61, #64)
  - UTM / MGRS beyond 84°N or 80°S are shown in degrees; Norway / Svalbard zone exceptions handled; MGRS truncates to the meter (#61)
  - DMS seconds follow the precision of the place shown (0.001" in the table, fewer on the cursor when zoomed out); 60" never shows (#64)
- **SET-4** This GCS ID has the same editor as VEHICLE > Failsafes; changing it asks first (#151, #201)
- **SET-5** "Reconnect automatically after a USB / serial link drops", on by default, in UI profiles (#120)
- **SET-6** Motion smoothing, on by default: vehicles glide between messages at an estimated position; off shows each value as last reported, in steps; applies at once to 2D and 3D maps, live and in log playback; in UI profiles under "Other system settings" (#304)
- **SET-7** 3D terrain radius, for the 3D Flight Map and for Synthetic Vision each: slider (1 km steps), a box to type in and a Default (30 km) button; 5 to 100 km; shown in km, or mi / nm when those distance units are chosen; in profiles' Map settings (#239)
- **SET-8** Terrain memory: 100, 200 (default), 400, 800 or 1600 MB for loaded SRTM squares; applies at once; the hint says to raise it when lookups keep re-reading files; not in UI profiles, as it depends on the PC (#265)
- **SET-9** ADS-B setting text: sent at the MAVn_ADSB rate, or SRn_ADSB in firmware 4.6 and earlier (#300)

### Confirmations (SETTINGS > Confirmations)
- **SET-10** Each risky button can be click twice, click then hold (0.5 to 10 s, fills, letting go cancels), a Confirm / Cancel window or none; "Try it" sample, Default per row, All to defaults (commit d0550463, #309)
- **SET-11** Confirm window: Cancel has the focus, Confirm works after 0.4 s; closes unanswered if the button stops being allowed or needed (e.g. disarmed or link dropped) (commit d0550463, #120)
- **SET-12** Rows; click twice unless noted (commit d0550463, #15, #21, #46, #55, #103, #120, #128, #135, #137, #145, #151, #155, #181, #187, #242, #258, #259, #260):
  - Actions tab: Arm, Disarm, safe the servos (hold 3 s), make servos live, RTL, Restart Mission, Reboot Vehicle (window), Do Action, joystick on
  - Flight map: Fly To Here; Fly in the altitude popup (none)
  - Planning: Write while armed, Clear the plan
  - Connection: DISCONNECT, GCS id change, relay full control, RTK base restart / saved position
  - Vehicle setup: Reboot autopilot, motor test one and all, ESC calibration, OSD copy layout and reset layout, Spektrum bind, DroneCAN Restart / Update / Reset to defaults / switch to SLCAN, load firmware, update and install bootloader, passthrough start and leave
  - Screens, editing, files: RESET SCREENS, Reset all UI, Delete screen, editor deletes, HUD preset overwrite, MAVFTP Delete
  - Your own buttons and switches
- **SET-13** "Allow while armed" on every row except Arm, Disarm and DISCONNECT, ticked by default; unticked = greyed out while armed with a tooltip why; checked again just before it runs, logged to Messages (#54, #120)
- **SET-14** One-vehicle buttons check that vehicle; others (Delete, Reset screens, Clear the plan) check every vehicle on the link; your own buttons have it here and on Buttons & Switches (#54)
- **SET-15** DISCONNECT has "Ask only while armed", ticked by default (#120)
- **SET-16** Buttons never change size when clicked: room is kept for the confirm text and counts; Read / Write progress fills the button (commit f83be0c9)

### Profiles
- **SET-17** Export, import, presets, MCS defaults (#309)
- **SET-18** They also carry: track length (#190), hidden layers per map (#193), Quick text size (#209), Smooth playback (#210), Synthetic Vision settings (#212), Tuning page and PID graph settings (#215), Equidistant (#216)
- **SET-19** Older themes get new colors from their built-in theme: Danger text (#185), SETTINGS accent (#201), Antenna LOS overlap (#224)

### Report an issue
- **SET-20** Report an issue, with the end of the last run's log if it crashed (#309)

### Replaced or removed on purpose
- **SET-21** One units choice, metric / aviation / imperial (commit f9ee7cb8): replaced by a unit per quantity (commit 3cf17682)
- **SET-22** Old map panels' settings are not carried over to the one Map panel (#224)

### Changed on purpose in the Rust app
- **SET-23** The UI in seven languages besides English, as in the React app (#241, #244, #262), done anew:
  - SETTINGS > General > Language: English (default), Spanish, Hebrew, Simplified Chinese, Brazilian Portuguese, Ukrainian, Japanese, German, each under its own name, or same as Windows (any Portuguese Windows read as Brazilian); not saved in profiles (#241, #262)
  - Changing it changes the whole UI at once; pop-out windows stay where they are. Hebrew reads right to left; the page itself isn't mirrored (the React app's was)
  - Never translated: vehicle and ArduPilot text (parameter names, flight modes, STATUSTEXT), units, names, stored values, log lines; unlike the React app also not MCS's own lines in Messages, nor texts from the crates without UI (ground check, command names, readouts, the logic catalog); a text without a translation shows in English, never as an id
- **SET-24** Profiles keep the same file format; React files come in and what can't is named; a profile applies without a restart; a screen exported now has its layout in the Rust app's own form, which the React app can't read (#309)
- **SET-25** Importing a profile with a malformed condition or action leaves out those entries and lists them (#370)
- **SET-26** Not carried over from the React app: layouts older than 0.10.0's, popped-out windows, last page or tab, plan file name; nothing on Linux and macOS (#309)
- **SET-27** Report an issue leaves file paths, names, addresses, logins and plugin texts out of what MCS adds (#309)
- **SET-28** Every button that asks first shrinks its label and question to fit, down to 7 points (#361)

### New in the Rust app
- **SET-29** First start on Windows: the React app's settings, screens, layouts and presets come over once, its files unchanged; logic functions, buttons, plugins, online services and the plan are shared files (#309)
- **SET-30** SETTINGS > General > Frame rate: "Limit the frame rate to the display's refresh rate" (vsync), on by default; applies at once, pop-outs too; not in the browser, not part of profiles (#350)

## Network and offline

### Offline use
- **NET-1** MCS works offline with cached maps, terrain, parameter descriptions and simulators (commit f9ee7cb8, commit f83be0c9, #25)
- **NET-2** No place-name search in "Jump to…", on purpose (Nominatim's request limit); only typed coordinates (#99)
- **NET-3** Offline, outside links (About, Report an issue) copy their address with a note instead of opening (#152)
- **NET-4** Charts reload when MCS comes back online (#152)
- **NET-5** The portable zip starts Offline (#152)

### The network switch
- **NET-6** One switch for every request outside the PC: Online, Mirrors only, Offline; vehicle links (serial, UDP, TCP, relay) never depend on it (#152)
- **NET-7** Network status at the top right: Online, Mirrors only, Offline or No connection, with "metered" or 🔒 (policy); a click opens the choice (unless locked) and a link to SETTINGS > Online services (#152)
- **NET-8** Mirrors only: only mirrors and the user's or organization's tile servers are used (#152)

### SETTINGS > Online services
- **NET-9** The state; services grouped by who runs them, each group On / Ask first / Off, with hosts, an optional mirror, and counts sent, failed and held back since start; the proxy in use and where it came from (#152)
- **NET-10** Google and Bing groups are Off by default; ArduPilot's terrain is a group apart from its downloads (#152)
- **NET-11** A group set to Off shows red (border and text), On and Ask first look normal; same size (#185)
- **NET-12** Theme color Danger text beside Danger and Danger background (`#ff8080` by default, `#c00000` in High Contrast) (#185)
- **NET-13** Ask first shows Allow / Just this once / Not now; a large download on a metered connection asks Download / Not now (#152)
- **NET-14** NTRIP casters are their own service and group, labeled as revealing location; online state and policy apply; serial, TCP and UDP correction sources count as links, so these settings don't block them (#242)
- **NET-15** "Video streams" is a service of its own; turning it off stops RTSP cameras and web streams (#296)
  - A camera at a local address (private, link-local, `.local`) plays while Offline, internet streams don't; a policy that locks the state, or Video streams off, blocks local ones too (#296)
  - UDP streams play in every mode: MCS only listens (#296)
  - Every video address a WebRTC server names goes through the network gate; Offline counts (#320)

### Policy, proxy and certificates
- **NET-16** Administrator policy from `HKLM\Software\MCS` or `mcs-policy.json` beside mcs.exe; one that can't be read locks MCS offline (#152)
- **NET-17** Proxy: from the policy, then HTTPS_PROXY, then Windows (WinHTTP / PAC); a policy proxy that can't be used refuses requests; its address is never logged or shown (#152)
- **NET-18** Under a policy proxy, NTRIP is refused with a clear message and never connects directly (#242)
- **NET-19** HTTPS certificates are checked against the system's store, so sites work behind antivirus HTTPS scanning or a company proxy; no fallback to a built-in list (#175)
- **NET-20** An untrusted certificate gets a plain message with the usual cause and what to do, also in the system log and Report an issue (#175)

### Limits, failures and logs
- **NET-21** Waits after a server says to slow down (429, radar 403), and 30 s per address after a network failure (#152)
- **NET-22** Redirects only to addresses the request may use, at most 5 (#152)
- **NET-23** An unreadable network.json starts MCS offline and is kept aside; a setting that can't be saved says so but is in force until MCS closes (#152)
- **NET-24** The log never names an address; refusals are logged once per group and kind, by service name (#152)
- **NET-25** Report an issue has a Network section: state, counts per service, the proxy's source (#152)

### Replaced or removed on purpose
- **NET-26** The maps' Online box deciding terrain downloads and a plugin run's terrain (commit ab595412, #47): the network switch; old settings carried over once (maps offline becomes Offline, Google / Bing on turns their groups On) (#152)

### React only, nothing to check
- **NET-27** WebView2 SmartScreen off, page limited to MCS's own content (#152)

## Web planner and demo

### Web planner
- **WEB-1** At /MCS/plan/: the MISSION screen in the browser (map, waypoint table, locks, undo, fence / rally, KML, .waypoints) (#88), with multi-row table editing (#189), surveys (#153), Mission Graph, Antenna LOS and settings (#309) [web]
- **WEB-2** No vehicle Read / Write, FLIGHT / VEHICLE / SIMULATE, Google / Bing, radar, Terrain overlay, data folder or network page (#88, #152); other commands say "… needs the MCS desktop app" (#88); no Spoken alerts (#144), Joystick panel (#155), Link Stats (#178) or Motion smoothing (#304) [web]
- **WEB-3** Plan kept in browser storage; Load (no flight logs), Save, Save as and Export (#168, #309) [web]
- **WEB-4** Files open and save through the browser: save picker in Chromium browsers, download elsewhere (#88); Save writes back only to a file picked in the save dialog, else asks (#168) [web]
- **WEB-5** Ground heights always from AWS Terrain Tiles, with attribution on the map; always looked up (#88, #152, #166) [web]
- **WEB-6** Ground readout and leg ground warning name Mapzen Terrain Tiles instead of SRTM; the warning says buildings and trees may not be in it (#98) [web]
- **WEB-7** 3D map in planner and demo, terrain straight from AWS Terrain Tiles with no radius limit (#165, #239, #309); no contours (#213) [web]
- **WEB-8** The browser's own right-click menu is kept; no Cut / Copy items in the waypoint position menu (#132) [web]
- **WEB-9** Browser tab shows the MCS icon (#91) [web]
- **WEB-10** Self-hosted container image, ghcr.io/mat-map-lab/mcs-planner:<version> and :latest, about 6 MB, non-root (#88) [web]

### Phones and touch screens
- **WEB-11** Phone layout: map full screen, bottom drawer with Mission and Graph tabs at three heights (closed, half, nearly full) by drag or tap, ⚙ Settings full width with ‹ back (#119) [web]
- **WEB-12** Phone toolbars: everyday buttons in one row, the rest under More (map: type, source, overlay, Box, Lasso; mission: vehicle type, Raw P1-P4, Reverse / Swap / Shortest / Unlock, defaults) (#119); fence tools fold behind More too, the drawing box adjusted to it (#303); # and Command stay pinned while the table scrolls (#119) [web]
- **WEB-13** "Loading…" with a Reload button after 8 s; a load failure or crash shows an error with Reload (#119) [web]
- **WEB-14** Touch screens, tablets too: finger-sized controls, about 44 px press area on markers, long-press opens the right-click menus on map, markers, position cells and column headers without adding a waypoint (#119); ⊕ insert markers always shown (#150) [web]
- **WEB-15** Phone layout only with a coarse pointer: a mouse-driven window, however narrow, keeps the desktop layout (#119) [web]

### Web demo
- **WEB-16** At /MCS/demo/: the whole UI with a simulated ArduPlane flying a sample mission and fence at Meigs Field; arm, modes, RTL, Fly To Here, altitude, mission read / write, parameters, ADS-B (#107, #309); live graphs and HUD targets (#109, #122) [web]
- **WEB-17** SIMULATE: Start / Restart at a start position, heading and speed-up, Reset parameters (also clears mission, fence, rally), Stop; Plane only; Release, Re-download, Custom SITL and Extra arguments hidden (#108, #309) [web]
- **WEB-18** The plane: low battery triggers "Battery 1 is low", then RTL (#108); a small OSD of two screens, so VEHICLE > OSD works (#258); accepts the 2989 force arm value (#256) [web]
- **WEB-19** Motion smoothing is offered (#304) [web]
- **WEB-20** What it can't run is listed grayed out with one mark, "Not available in the web demo" (#134, #201): Buttons & Switches, Logic Functions, Plugins, MAVFTP, Telemetry Logs, Logic Controls, MAVLink Inspector, Google / Bing, Hybrid, radar, Terrain overlay (#107, #134), Link Stats (#178), Video panel and Video streams page (#296) [web]
- **WEB-21** Accelerometer, Compass and Radio Calibration open, tagged as not available (#107, #134, #201); a layout holding a panel it can't run shows a panel saying so (#134) [web]
- **WEB-22** Settings has an "In the desktop app" section; the top bar says "Simulated plane, made-up data · not every feature" (#134) [web]

### Replaced or removed on purpose
- **WEB-23** Web planner Terrain checkbox (#127): removed by #152 [web]
- **WEB-24** "Calibration not available in web demo" and "Not available in web demo" (#134): one mark (#201) [web]

### Changed on purpose in the Rust app
- **WEB-25** Saving is always a download, no picking a place in Chrome / Edge; a save the browser refuses isn't called saved (#309) [web]
- **WEB-26** Demo leaves out what it can't do, with a hint on "Web demo" at the top, instead of graying it out (#309) [web]
- **WEB-27** Demo has every page, panel and setting of the earlier demo but pop-outs and connecting; SIMULATE's Start / Stop connect the plane, which flies from the start; ADS-B traffic, Profiles and GCS ID settings are there (#309) [web]
- **WEB-28** No phone layout for planner or demo in this release; a small touch screen gets a note and can go on anyway (#309) [web]
- **WEB-29** Web planner has no links, firmware, plugins, joystick, video, logs, folders, pop-outs, radar loops, Google / Bing or UI profiles (#309) [web]
- **WEB-30** The website keeps 0.10.0's planner and demo until `WEB_RELEASE` is set; the planner's container is published only with `PUBLISH_PLANNER_IMAGE` (#309) [web]

### New in the Rust app
- **WEB-31** The earlier web planner's plan and settings come over on the first visit in the same browser (#309) [web]

### React only, nothing to check
- **WEB-32** Changing the language in the web planner stays on the current screen instead of going back to MISSION (#253) [web]

## Packaging and release

### Installer and packages
- **PKG-1** Windows installer: just me (no admin) or all users; a page to choose the map and terrain data folder (Mission Planner's, else `C:\ProgramData\MCS`); no map data bundled; registers .mission files (commit f83be0c9, #168)
- **PKG-2** Portable Windows zip: mcs.exe with license, notices and sitl\ beside it (#72)
- **PKG-3** Linux .deb and .rpm, without simulators; no AppImage (#71)
- **PKG-4** macOS .dmg for Apple Silicon and Intel, no simulators, ad hoc signed and not notarized (the user allows the app once); builds, tests and downloads are paused (#125, #179)
- **PKG-5** License GPL-3.0-or-later; the installer puts `LICENSE.txt` and `THIRD-PARTY-NOTICES.txt` next to `mcs.exe`, and the simulators' notice and licenses in `sitl\` (#13)
- **PKG-6** Installer stays binary-only; the simulator notice links the exact ArduPilot commit and the Cygwin source on the GitHub release; 32-bit Cygwin DLLs not shipped (#30)
- **PKG-7** App icon: compass ring with a green heading arc, green route and yellow vehicle arrow (#7)
- **PKG-8** About, Report an issue and the installer all show the one release version; links point at Mat-Map-Lab/MCS (About, notices, tile request identity) (#40, #72)
- **PKG-9** Sample files for Meigs Field (KML / KMZ fences, `.waypoints`) in `samples/` (commit 46e01b0f)
- **PKG-10** Environment variables MCS_DATA_DIR and MCS_TLOG_DIR choose other places for the data folder and telemetry logs; unset, the paths are the usual ones (#253)

### Command-line tools
- **PKG-11** `mcs-convert` and `mcs-flash` install together in `<install>\bin`, so one folder can go on PATH; in the portable zip too (#168, #181)
- **PKG-12** `mcs-convert <in> <out>` between plan formats, `info`, `validate`; --only, --split, --kml-as, --vehicle / --px4, --strict (exit 2 instead of a lossy write), --force; reads .kmz but won't write it (#168)

### Releases and website
- **PKG-13** A release is one workflow run on main (bump or exact version, highlights, dry run): builds, then tags, merges and publishes without a draft (#163)
- **PKG-14** Releases also carry `mcs-web-planner-*.zip` and `mcs-web-demo-*.zip` (#88, #107, #309) [web]
- **PKG-15** Nightly builds of main at 08:00 UTC (3 a.m. Eastern Standard Time) as one rolling "nightly" prerelease, version <next patch>-nightly.<YYYYMMDD>; the About dialog's source link then points to the nightly release (#78, #172)
- **PKG-16** Website with home, guide (Getting started, Safety) and Downloads page: files from GitHub Releases with SHA-256 (click to copy), nightly section marked untested and for the simulator only, SmartScreen note, which Mac takes which file, fallback link if GitHub can't be reached (#79, #125)
- **PKG-17** The Downloads page shows the nightly's real build date (newest app file), not the day the prerelease was first made (#233)
- **PKG-18** Build attestations for downloads (gh attestation verify) (#79)

### Replaced or removed on purpose
- **PKG-19** Release built from a tag as a draft (#71): one workflow run (#163)
- **PKG-20** `convert\mcs-convert.exe` (#168): moved to `bin` (#181)

### Changed on purpose in the Rust app
- **PKG-21** One Rust program, no WebView; Windows installer and portable zip, Linux `.deb` / `.rpm`, macOS (its builds are still switched off) (#309, #340)
- **PKG-22** Updating an installed 0.10.0 keeps folder, one entry and user files (#309)
- **PKG-23** Linux: the command is `mcs-gcs`, because Mono has an `mcs`; settings, layouts and logs in `~/.local/share/MCS`; prereleases have `~` in the version, so the release sorts after them (#309)

### New in the Rust app
- **PKG-24** Command line: `--texts file.txt` beside `--screenshot`; `--do` steps `see:TEXT` and `press:TEXT`; a step not understood is an error in the log; scripted clicks count however slowly frames are drawn (#340, #369)
- **PKG-25** Packages are checked by the texts each screen shows, for missing symbols, stopped panels and log errors (#340)
- **PKG-26** `node scripts/dev.mjs` rebuilds and reopens on every change; ends when MCS is closed; after a crash it waits for the next change (#309, #378)
- **PKG-27** The browser page in the program is brotli-compressed; a browser that doesn't take brotli gets it unpacked (#377) [web]
- **PKG-28** `cargo run -p mcs-size` reports what makes up `mcs.exe` (Windows) and the browser version, as a searchable page; in place of `npm run analyze:exe` (#381)

### React only, nothing to check
- **PKG-29** README on offline PCs: WebView2 standalone installer, update policies, fixed runtime (#152)
- **PKG-30** Release smoke tests on the portable zip, the installed setup exe and the web zips (#253); a release stops when a translation is missing, other builds only list it (#262)

## Look, speed, robustness

### Theme and wording
- **LOOK-1** SETTINGS > General > Theme: pick a theme, applied live everywhere, pop-outs too; edit 26 colors (picker + hex; 20 at first), light / dark native controls, base text size; "edited" tag with Undo changes; save / delete presets; export / import `.mcstheme`; a theme missing a newer color takes it from its built-in (commit 7dc54208)
- **LOOK-2** Built-in themes "MCS Default" and "High Contrast (Sunlight)": black on white, strong borders, 14 px text (commit 7dc54208)
- **LOOK-3** Our own text is American English; names that aren't ours or are stored (parameters, MAVLink, `Initialising` mode) are never respelled; stored names are frozen by tests (#59)

### Startup and speed
- **LOOK-4** No white flash at startup: the window appears dark and maximized once ready, with a 5 s fallback so it can't stay hidden; pop-outs dark too (#8)
- **LOOK-5** Fast startup: window about 0.5 s, first frame under about 1 s (budgets 700 / 1000 ms warm) (#12)
- **LOOK-6** Mission Graph, Data Graph and Gyro / Accel load on first show, so they don't slow startup (#104, #122)
- **LOOK-7** Panning stays smooth with overlays on: base tiles don't wait behind radar or terrain (#31, #39)
- **LOOK-8** Dragging and table edits stay fast on long missions (120 waypoints) with many locks: a few ms per move; the map solves at most once per frame, with the latest cursor position (#66, #192)
- **LOOK-9** Panels never wait on the disk or link for logs, terrain or files (#92, #101, #103)
- **LOOK-10** 3D maps and Synthetic Vision that are hidden stop drawing (#219)
- **LOOK-11** Overlays removed before a map finished loading are not drawn (#224)
- **LOOK-12** Memory used by loaded SRTM squares is limited: the least recently used are dropped and read from disk again when needed; the newest always stays (#265)

### Robustness
- **LOOK-13** An absurd terrain height can't hang the altitude tape (#169)
- **LOOK-14** The System Log says where a UI error or panel crash was thrown; the same repeating error is logged at most every 10 s (#269)

### Changed on purpose in the Rust app
- **LOOK-15** After a graphics failure MCS closes (React reloaded the window and kept the link, see below); keeping the link with a new window is left to #311 (0.12.0, if at all) (#309)
- **LOOK-16** A missing value gives an error, "unknown" or the cautious answer: an edit is refused, a file isn't written (#370)
- **LOOK-17** Buttons pointed at have a solid background; map buttons stay readable when off (#309)
- **LOOK-18** At rest MCS draws only when something changes (#350)

### New in the Rust app
- **LOOK-19** A panic in one part of the window is caught and tried again at once, after 2 s and after 5 s, then left off with a line naming it; nothing is sent twice, layouts aren't lost, a pop-out's panels go back (#309)
- **LOOK-20** In place of a broken top bar: a plain one with screens, CONNECT / DISCONNECT, armed state, mode and the way to the Actions (#309)
- **LOOK-21** Panels and the pages of VEHICLE and SETTINGS are tried again the same way, saying so meanwhile, then show a Start again button (#370)
- **LOOK-22** A bad message or a panic in one thread doesn't take the link down (#370)

### After a crash of the page [React only]
The trigger was a WebView2 crash, but the behavior below was made on purpose.
- **LOOK-23** The window reloads by itself while the vehicle link and tlog keep running; pop-outs are closed; a toast says why the window stopped, how many times in a row, and that the link kept running (#269)
- **LOOK-24** Repeated crashes: reload at once, then after 2 s, then 5 s; the fourth in a row opens a recovery page that stays until the user leaves it; Windows only (#293)
- **LOOK-25** Recovery page: simple HUD, the six Quick readouts, a north-up plot of the vehicle around home with track and range rings (no real map), and new messages (#293)
- **LOOK-26** It says when the vehicle has gone quiet ("No data from the vehicle for … s. These are the last values received.") or when a log is being played (#293)
- **LOOK-27** RTL and Disarm with the same confirmation settings as the Actions tab, naming the vehicle when several are on the link ("RTL vehicle 2"); both off while a log plays (#293)
- **LOOK-28** Disarm warns "You cannot re-arm from this page.", is never forced, and is gray once disarmed (#293)
- **LOOK-29** "Reload MCS": another crash returns to the recovery page unless MCS ran for 5 minutes first (#293)
- **LOOK-30** "Reload with default layouts" (asks first, works with the layout locked): built-in screens reset and every map back in 2D; your own screens and other settings kept (#293)

### Replaced or removed on purpose
- **LOOK-31** Waits of 2 s, 10 s, 30 s, then 60 s before each repeated reload, starting over after 5 minutes without a crash (#269): the recovery page (#293)

### React only, nothing to check
- **LOOK-32** "Loading…" on first opening CONFIG or LAYOUT (#58); startup CSS 290 to 173 kB (#121); startup budgets, first frame about 575 ms, map about 1 s (#131)
- **LOOK-33** Unresponsive page logged once a minute, not reloaded; dead browser process logged as needing a restart (#269)
- **LOOK-34** WebView2 before 111: fallback colors and sizes, a warning toast with its version and how to update; its version in Report an issue (#231)

## No user-visible feature

- #19 Let CI run the checks: development process, CI steps
- #20 Clear a leftover Vite dev server: development tooling [React only]
- #22 drive-mcs launcher that fails fast: test tooling
- #27 drive-mcs launcher, only its own dev build: test tooling
- #29 Dev environment stress test: development tooling [React only]
- #34 Attach PR screenshots with gh: contributor process
- #35 Logic stress test timing: test only
- #36 Split mcs-core into crates: refactoring, no behavior change
- #38 Test launches that stay in the background: opt-in test mode (`MCS_BACKGROUND=1`, window 1600 × 900 behind others)
- #26 (mostly) dev server no longer taken from a running MCS: development tooling; its one visible part is under Logs and review
- #58 (mostly) CI fixes; its one visible part is under Look, speed, robustness
- #68 Agent docs, same settings on each page: working rule only (every page that edits a feature offers the same settings); notes the Actions tab editor gap as a follow-up
- #74 Dependabot weekly updates: repository automation
- #75 Bump the actions group: CI dependencies
- #76 Bump typescript to 7.0.2: build tool
- #85 Skills skill: agent instructions
- #86 Site vite override: site build dependency
- #87 CodeRabbit config: review tool
- #89 Version 0.2.0: version number only
- #90 Pages publishes through a run on main: CI
- #94 Version 0.2.1: version number only
- #95 build-wasm shows cargo's progress: build script
- #110 Fix main, WEB import: compile fix after #98 and #107
- #111 Version 0.3.0: version number only
- #123 Version 0.3.1: version number only
- #129 Version 0.4.0: version number only
- #147 Rule: new features take ArduPilot / Mission Planner behavior from the docs: contributor rules only
- #158 Bump the minor-and-patch group in /src-tauri with 2 updates: serde_json and ureq
- #160 Bump the minor-and-patch group with 4 updates: npm packages (dockview, maplibre and others) [React only]
- #161 Version 0.5.0: version number only
- #167 Dependabot: leave windows-core to be updated with webview2-com: dependency setting only, takes over from #159
- #186 Add acknowledgements section to README: README only (credits the first person to fly with MCS)
- #191 Enforce formatting: developer tooling (pre-commit hook, CI job, skill)
- #225 increase startup budget: startup JS limit of the build check raised to 1,200,000 B [React only]
Developer-only parts of other PRs: #218 opens the WebView2 debug port 9333 in debug builds [React only].
- #226 Bump tauri from 2.13.0 to 2.13.1: dependency update
- #227 Bump the minor-and-patch group in /src-tauri with 4 updates: dependency update
- #229 Enforce LF line endings; add the .claude/skills link: repository formatting and agent files
- #252 Logic loopback tests: tests only, the fake vehicle lost commands on Windows
- #254 Cargo workspace at the repository root: files moved, no behavior change
- #255 Bump the minor-and-patch group across 1 directory with 7 updates: npm dependency update (maplibre-gl 6.22.0, vite and others)
- #264 e2e: package tests on GitHub's elevated runners: tests only
- #267 Translations: one catalog per panel folder: files split, no text changed
- #291 Site: a user guide with pictures: website only, 24 pages and the scripts that take the pictures (`site/shots/`)
- #292 CI: check the UI / Rust contract on Linux: CI only
- #294 Bundle and exe size reports: developer tools `npm run analyze` and `analyze:exe` [React only]
- #299 Translate the missing messages in all seven languages: translations only (de, es, he, ja, pt-BR, uk, zh-Hans) [React only]
- #317 CI: pull requests no longer build the release: CI and Dependabot rules only
- #318 Update base64 to 0.23.1 and tokio to 1.54.2: dependencies
- #321 Agent instructions: CI runs the tests: docs for agents
- #332 Checks cover the crates too: CI, lint, pinned Rust version
- #335 Bump getrandom from 0.4.3 to 0.4.4: dependency
- #347 mcs-platform and mcs-ui: code moved
- #349 Plugin example tests: longer test timeout
- #352 mcs-planner: code moved
- #356 mcs-render: code moved
- #358 mcs-video-ui: code moved
- #360 mcs-pages: code moved
- #362 Two tests that sometimes failed: tests; also the server for plugins' browser pages no longer cuts off its answer
- #363 mcs-setup: code moved
- #364 mcs-services: code moved
- #365 mcs-hud: code moved
- #366 mcs-review: code moved
- #367 SITL, parameter docs and DroneCAN crates: code moved
- #368 Telemetry looks for something new before copying: tiny CPU saving
- #369 Scripted clicks count on a slow PC: for scripts and tests (line above)
- #374 mcs-relay: code moved
- #379 CI: say what changed and why: CI report only

## Closed, not merged

- #57 Waypoint table multi-select, reorder, reverse, swap, box and lasso select, waypoint constraints: closed when its branch was renamed; taken over whole by #60, which also moved Bearing and AoC to the leg from the previous waypoint and added Shortest
- None in this range (numbers missing from the PR list, such as 80, 81, 83, 97, 100, 102 and 112-118, are not PRs)
- #159 Bump windows-core from 0.62.2 to 0.101.0: broke the Windows build; closed for #167, which ignores that update
- #184 MCS's screens in a web browser: a "Web browser" GCS Relay endpoint. Taken over by #371 (merged later, out of this range), rebuilt for the Rust app as one more ground station with its own settings and plan. #184 proposed:
  - endpoint type Web browser on SYSTEM > GCS Relay, with Monitor only / Full control, allowed addresses, "This PC only" (default for new ones; warns that it is plain HTTP when opened to the network), a table of connected browsers, Disconnect;
  - pairing with a 6-digit code shown on the PC, entered once per browser; five wrong codes in a row change it and tell the user;
  - the same screens as the desktop, with a bar showing the access level and Sign out;
  - Monitor: vehicle commands refused, parameter and mission reads answered from what MCS has heard, graphs don't change message rates;
  - PC-only pages marked "On the MCS PC": relay, online services, plugins, logic setup, data folder, joystick, auto-reconnect, GCS system id, keep awake, tlog recording, LOG REVIEW; no custom SITL build or arguments from a browser;
  - file dialogs as uploads and downloads, each browser confined to its own folder of at most 4 GiB;
  - a log played back on the PC is not shared; the PC's joystick buttons are not forwarded; logic functions take the plan from the PC only;
  - mission transfers wait up to 60 s for another one instead of being refused (Fly To Here and Change Altitude refuse at once).
- #228 Bump the minor-and-patch group with 6 updates (npm: maplibre-gl 6.22.0, Tauri CLI, jsdom, postcss, vite, Node types): Dependabot closed it as updatable another way; #255 later brought the same updates
- #271 Mission Map: the 2D tools in the 3D view, and a Home tool: 3D Box / Lasso / Fit / right-click menu / leg click, Home tool, Flight Map menu in 3D with Edit plan and Clear track; taken over by #272, which includes its commits. Its limit on Jump to in 3D (near terrain only) did not carry over
- #301 Tangent entry for plane loiters, and a Racetrack line survey: Entry tangent column, Racetrack, Figure 8, Laps; taken over by #302, which includes its commits. Early "0 laps = forever" became -1 = forever before the hand-over
- #312 Bump tokio from 1.54.1 to 1.54.2: taken over by #318
- #313 Bump windows-core from 0.62.2 to 0.101.0: waits for eframe, not taken over (#318 says why)
- #314 Bump windows from 0.62.2 to 0.101.0: waits for eframe, not taken over (#318 says why)
- #315 Bump wgpu from 30.0.2 to 31.0.1: waits for eframe, not taken over (#318 says why)
- #316 Bump base64 from 0.22.1 to 0.23.1: taken over by #318
