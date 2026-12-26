# Where the Rust app differs from the React app

Every entry of [parity-features.md](parity-features.md) was checked against the Rust code at `045e8959` on 2026-12-26: 1234 entries,
999 there as before, 90 with nothing to check. This is the rest: 112 open, 14 fixed since, 18 decided.
Code was read, nothing was run: how something looks or behaves on screen or with a real vehicle isn't covered. Line numbers are of that commit.
Whoever closes one moves it to "Fixed" in the same commit; whoever decides against one moves it to "Decided", with the reason.

## Shell and layout

| Id | | Gap | Where |
|---|---|---|---|
| SHELL-2 | missing | A saved list keeps its order, but nothing moves SIMULATE from its old default place just before REVIEW to after it. React did this at each load, so it only bites lists saved by a version older than #224 that the last React version never loaded, and older profiles. | `src/screens.rs:48`; `src/profile/mod.rs:748` |
| SHELL-3 | partial | LAYOUT is read as SETTINGS without a warning, but the first of the two entries wins: with SYSTEM hidden and listed before a shown LAYOUT, SETTINGS stays hidden (it can be brought back from the + menu). React showed it. Old lists and profiles only. | `src/profile/mod.rs:171`; `src/screens.rs:51` |
| SHELL-9 | different | In a narrow window RESET SCREENS moves into the ▾ menu. React kept it visible beside + and ▾. Scrolling, ‹ ›, wheel, ▾ and + are there. | `src/top_bar.rs:85`; `src/top_bar.rs:90` |
| SHELL-13 | partial | No "+" after MCS's commit for a build with uncommitted changes (searched dirty, MCS_COMMIT); a plain cargo build shows no commit at all. New: a release that isn't official is named after the version ("-beta"). | `src/top_bar.rs:473`; `src/top_bar.rs:488` |
| SHELL-21 | partial | Panels and the start flag are right, but not "always opening in 2D": the first time SIMULATE's map is seen it copies FLIGHT's saved 3D view, so it opens in 3D if FLIGHT was left in 3D. React set 2D for it. The right column's widths are shares of the window, not a fixed 360 px / 220 px. | `src/dock.rs:102`; `src/map_view.rs:253,262,400` |
| SHELL-25 | partial | A saved "sim" map becomes a Flight Map, but the start flag isn't switched on for it: only SIMULATE has it on by default, so on another screen it is off. The flag is now kept per screen, not per map tab; a saved "+simstart" isn't read either. | `src/profile/parts.rs:389`; `crates/ui/mcs-services/src/sim/options.rs:61,94` |
| SHELL-27 | partial | Only one Log Map per screen. In React it was a mode of the Map panel, which could be open several times. All the others named can have several copies. | `crates/ui/mcs-pages/src/registry.rs:57`; `crates/ui/mcs-pages/src/registry.rs:227` |
| SHELL-31 | partial | No "Map type" in a map tab's menu: a Flight Map can't be turned into a Mission Map or Log Map; the user closes it and adds the other. Background on the HUD tab is there. | `src/tiling.rs:389`; `src/tiling.rs:392` |
| SHELL-35 | different | A panel that leaves gives its room to all the tiles in its row or column in proportion (egui_tiles' shares), not just to its neighbor. React added code of its own to keep the other sizes (#5). | `src/tiling.rs:698`; `src/tiling.rs:100` |
| SHELL-43 | different | Windows' own title bar, with 📌 and ⇲ on the tab bar in the window. Moving, snapping, double-click and resizing are Windows'. When the layout is locked 📌 is gone (React kept it), so a window can't be let behind or pinned while locked. Not recorded as decided. | `src/popout.rs:231`; `src/tiling.rs:276` |
| SHELL-45 | missing | Each pinned window is only "always on top"; a click brings any of them above the newest one, and nothing puts the order back. | `src/popout.rs:229` |
| SHELL-46 | partial | A pop-out with a single tab still has its tab bar (📌 ⇲ ▾ sit there). ⇲ on each group is there. | `src/tiling.rs:477`; `src/tiling.rs:276` |
| SHELL-47 | different | Pop-outs have the ▾ window menu, with "Return to MCS" and the panels to add. React had taken it out (#217). | `src/tiling.rs:276`; `src/tiling.rs:176` |
| SHELL-49 | missing | Link Stats and Simulator open at 75 % like the rest, not fitted to their content, and Link Stats isn't refitted on Full / Compact. Nothing keeps the window on its monitor either. | `src/popout.rs:115` |
| SHELL-56 | different | The menu opens right under ⚙, over the lock button. | `src/top_bar.rs:67`; `src/top_bar.rs:416` |
| SHELL-58 | missing | About MCS has no links to the bundled simulator's ArduPilot commit or to the release with the Cygwin source, nor the pointer to sitl\NOTICE.txt. It was how MCS pointed to the source of the GPL programs it ships. | `src/about.rs:30` |
| SHELL-61 | partial | The menus don't close when the window loses focus (Alt+Tab); only the text fields' Cut / Copy / Paste menu does. egui's popups close on Escape, a press outside or when not drawn. | `src/edit_menu.rs:137`; `src/map_ui/mod.rs:87` |
| SHELL-62 | partial | ↓ / ↑ and Enter work (egui's own), Home / End don't. With the focus on some other control than the menu's owner, ↓ / ↑ don't enter the menu. | `src/tiling.rs:389` |
| SHELL-63 | partial | Escape isn't kept to the menu (egui only looks at the key), so the page's own Escape action can run too, and nothing puts the focus back where it was. | `src/tiling.rs:389` |
| SHELL-64 | partial | Hover, →, Enter and ← work and the flyout stays on screen, but Escape closes the whole menu, not only the submenu. | `src/map_ui/mod.rs:87` |
| SHELL-67 | partial | Every text field has the menu. The table's Lat / Lon / position cells' menu lacks Cut / Copy / Paste / Select all (it has Copy as… first, then Enter as…); a cell being typed in has the text menu. In a password field Copy isn't grayed out. | `src/edit_menu.rs:95`; `src/mission/table/draw.rs:630` |
| SHELL-71 | different | One list, drawn in every MCS window at the same time, not only in the one the user works in. | `crates/ui/mcs-ui/src/toast.rs:47`; `src/popout.rs:255` |
| SHELL-77 | partial | Every word must stand literally in the name, group, description or keywords: a typo ("airsped") or a synonym that isn't in a page's keywords finds nothing. React used REVIEW's fuzzy search with its synonyms. | `crates/ui/mcs-pages/src/setup_screen.rs:173` |

## Connection and links

| Id | | Gap | Where |
|---|---|---|---|
| LINK-9 | different | MCS_AUTOCONNECT is not read any more (only a comment names it). `--connect tlog:<path>` does the same | `src/main.rs:72`; `src/lib.rs:1075-1083` |
| LINK-16 | partial | Always shown at a fixed width, named 1-QUADROTOR, starts on the first vehicle. But it lists vehicles only: React listed every component on the link but ground stations (1-ADSB, a radio, a gimbal). The snapshot still has them, nothing shows them | `src/top_bar.rs:377-394`; `src/lib.rs:498-501` |
| LINK-17 | partial | Clicking a vehicle on the map picks it, and commands go to its autopilot. A component cannot be picked at all, so VEHICLE cannot read or write the parameters of an ADS-B receiver, radio or gimbal; Params::pick exists but no code calls it | `src/top_bar.rs:385-391`; `src/map_view.rs:1037-1045` |
| LINK-20 | partial | Vehicle, home and track: done. A saved map view near 0,0 is not dropped in Rust, as React did (isRealPlace) | `crates/mcs-vehicle/src/vehicle.rs:988-995`; `crates/mcs-vehicle/src/vehicle.rs:758` |

## HUD

| Id | | Gap | Where |
|---|---|---|---|
| HUD-34 | partial | HUD items with the old id load. A saved Data Graph line `ch3percent` is not renamed in Rust (React did it with currentSourceId), so it stays as an unknown line without data | `crates/ui/mcs-hud/src/items.rs:76`; `crates/ui/mcs-hud/src/items.rs:95-98` |
| HUD-44 | different | Colors and picture are there. Rust shrinks a picture to at most 2048 px / 3 MB so that it can be kept; React warned that it was too large to keep. A failed settings write is only logged | `crates/ui/mcs-hud/src/editor/fields.rs:411-490`; `crates/ui/mcs-hud/src/style.rs:143-175` |

## Maps 2D

| Id | | Gap | Where |
|---|---|---|---|
| M2D-2 | different | Starts at the last plan home (plan.lastHome), else Meigs Field; React: the saved simulator start (sim.options), else Meigs. Also a saved view at 0,0 counts as valid (src/map_view.rs:346-356); React refused it. | `src/map_view.rs:383-385`; `crates/mcs-planner/src/kept.rs:37-41` |
| M2D-3 | different | Edit plan, Done, not saved and "ARMED: write?" are there. The frame is the accent color (green), React orange; the armed banner is a panel-colored box with amber text and thin edge, React a pulsing red one. | `src/map_ui/controls.rs:131-135`; `src/map_ui/mod.rs:100` |
| M2D-10 | different | Box beside the column, level with its group, gone on Finish / Enter / Esc, and the column doesn't move. But the box is as wide as its text ("2 corners (needs 3+)"), so Finish moves as the count changes; React had a fixed 124 px box to prevent that. | `src/mission/tools.rs:425-452,495-514` |
| M2D-18 | partial | Value and "zoom in for terrain" are there. The hover text is always "Ground elevation under the mouse (above mean sea level).": missing the offline, zoom-in and sea explanations, the dataset's name and the note that a gap was filled from the other source. | `src/map_ui/cursor.rs:172-201` |
| M2D-19 | partial | Length above a bar with end ticks; no middle tick. | `src/map_ui/cursor.rs:239-252` |
| M2D-23 | partial | The Flight Map has no "Overlays" and no "Plugin drawings" switch: KML overlays and plugin drawings are always drawn there and can't be hidden. The other switches are there, plus a new "Fly To Here point". | `src/map_ui/controls.rs:371-384`; `src/mission/layers.rs:275,317-332` |
| M2D-31 | partial | Lengths, default, menu and profiles are there. A shorter length trims only when the vehicle's next track point comes (a vehicle standing still keeps the long track); a hand-edited value over 20,000 is used as it is. | `src/map_ui/layers.rs:14-15,243-264`; `src/map_world.rs:314-318` |
| M2D-33 | partial | Pin, dashed circle with chevrons and lifetime are there. Nothing shows on hover: missing point, altitude, frame and loiter radius. | `src/map_ui/guided.rs:69-137`; `src/map_view.rs:1154,1445-1450` |
| M2D-37 | partial | Wider vehicle line, dashed plan line, dots for the vehicle's: there. The plan's waypoint markers have no dashed outline (fence and rally tags do). | `src/mission/draw.rs:659-666`; `src/map_edit.rs:826-829,922-972` |
| M2D-49 | missing | No "i" badge or hover text on the map marker; only the mission table says the copter stops there. |  |
| M2D-59 | partial | Menu and Fly To Here messages use the chosen format. The guided target pin shows no position at all (M2D-33). | `src/map_ui/mod.rs:130`; `src/map_ui/fly_to.rs` |
| M2D-65 | partial | A leg's locks show as a band. A waypoint's own locks (position, altitude) show nowhere on the map: no badge, no "Locked: …" hover text. | `src/mission/draw.rs:780-785`; `src/map_edit.rs:922-972` |
| M2D-67 | partial | Hidden until the mouse is within 60 px: there. Hovering doesn't fill them, and nothing shows them always on touch screens. | `src/map_edit.rs:39,449-463,856-867` |

## Maps 3D

| Id | | Gap | Where |
|---|---|---|---|
| M3D-2 | partial | Clear track tool only while a Flight Map shows the flight; React's 3D view had it while editing too | `src/map_ui/controls.rs:136`; `src/map_ui/controls.rs:279` |
| M3D-4 | partial | On a Mission Map in 3D, Track, Heading, Target bearing and Fly To Here are not offered or drawn (flight only); React's 3D view offered them there | `src/mission/layers.rs:131`; `src/map_view.rs:1363` |
| M3D-8 | different | Rust draws every connected vehicle in a Flight Map's 3D view; React only the selected. ADS-B and plugin drawings are still 2D only, one switch for both groups | `src/map_view.rs:565`; `src/map_view.rs:1457` |
| M3D-9 | partial | One radius (map3d.terrainRadius) for the 3D map and Synthetic Vision, React had one each (synthVision.terrainRadius is not read); no "No terrain for X% of ..." note | `src/map_view.rs:1317`; `src/settings_ui/map_data.rs:206` |
| M3D-10 | partial | No status box in 3D: no "no terrain" note, nor React's "Terrain downloading..." and "Waiting for the vehicle's position" | `crates/mcs-map/src/terrain_heatmap.rs:250`; `crates/ui/mcs-render/src/terrain.rs:478` |
| M3D-13 | different | Imagery stops at level 17 for every source (MAX_CHUNK_Z); React went to each source's own deepest (19, 16, 21), so close views are coarser | `crates/ui/mcs-render/src/terrain.rs:26` |
| M3D-16 | different | Tilt 3-90 deg, 30 m to 80 km, 5 m above the ground (React 5-88, 40 m to 60 km, 25 m); keys work with the pointer over the map, not on focus; the rest is there | `crates/ui/mcs-render/src/terrain.rs:31`; `crates/ui/mcs-render/src/terrain.rs:37` |
| M3D-19 | partial | Buttons and going to the vehicle are right; on disconnect the 3D view stays where it was instead of going back to the plan | `src/map_ui/controls.rs:279` |
| M3D-20 | partial | Models, attitude, fixed size are right; the lines are drawn after the vehicle, so a nearer line covers it and a farther one shows faintly through it. React drew the vehicle last | `crates/ui/mcs-render/src/vehicle_models.rs:19`; `src/map_view.rs:1789` |
| M3D-25 | different | Lines for every vehicle drawn on the Flight Map; React 3D only the selected one | `src/map_view.rs:1386` |
| M3D-27 | partial | While editing the plan is dashed beside the vehicle's where React drew both solid | `src/mission/draw/lists.rs:187`; `src/mission/tools.rs:477` |
| M3D-30 | different | The current item is filled yellow like a selected one, also while disarmed; React made it green, only while armed. H, numbers, stalks and surveys are right | `src/lib.rs:520`; `src/map_edit.rs:967` |
| M3D-34 | different | Over 120,000 dashes the line is drawn solid; React made the dashes longer. No crash or freeze; zero period is solid too | `src/mission/draw/shapes.rs:80`; `src/mission/draw/shapes.rs:85` |
| M3D-35 | partial | Plan shown, last home kept and not in profiles; setting home does not move the 3D view (Orbit home does) | `src/map_view.rs:377`; `crates/mcs-planner/src/kept.rs:27` |
| M3D-36 | different | Drawn on the ground; React drew it on the plan's line at its altitude | `src/map_edit.rs:869`; `src/map_view.rs:1438` |
| M3D-37 | partial | Marks, badges and switch are right; the hover text shows only while editing the plan, not on a Flight Map's 3D view or Synthetic Vision | `src/mission/draw.rs:787`; `src/map_edit.rs:519` |
| M3D-49 | partial | No Clear track in the menu while editing the plan; the other entries are there | `src/mission/map_menu.rs:115`; `src/map_view.rs:970` |
| M3D-53 | different | Rust's 3D works as its 2D: Shift+drag on the map box-selects (though the Orbit tooltip says it moves the view), the Waypoint tool adds at the end, and the + insert handles are shown | `src/map_edit.rs:649`; `src/mission/tools.rs:86` |

## Map sources and data

| Id | | Gap | Where |
|---|---|---|---|
| MSRC-23 | partial | 5 minutes' pause, note, one list a minute and hidden frames only while playing: there. Hidden frames are not held back while the map moves, only queued after everything shown. | `crates/mcs-net/src/backoff.rs:13`; `src/map_ui/loops.rs:134-149,171-178` |
| MSRC-28 | missing | Nothing calls it when a mirror is saved or removed, so tiles the old address answered "not there" for stay missing until MCS restarts; only failed ones are tried again (src/net_ui.rs:99-101). |  |

## Mission editing

| Id | | Gap | Where |
|---|---|---|---|
| MIS-2 | different | Rust keeps every tool the same size, but shrinks a long name to fit one line; React wrapped it to two lines | `src/mission/tools.rs:41-65`; `src/map_ui/controls.rs:35-67` |
| MIS-3 | different | Rust adds at the end in 2D and 3D; React added after the selected item in 3D (the guide still says so) | `src/mission/tools.rs:368-370` |
| MIS-8 | partial | All there except for touch and pen: Rust shows a + only within 60 px of the pointer; React showed all of them on a touch device or after a touch / pen press | `src/map_edit.rs:36-39`; `src/map_edit.rs:449-463` |
| MIS-17 | partial | The view holds still while home is dragged, but doesn't glide to the new home after it: only the Home key goes there | `src/map_view.rs:632-646` |
| MIS-51 | different | Hidden values are marked by a yellow dot without a number (hover lists them); React showed "+n" | `crates/mcs-planner/src/plan.rs:390-403`; `src/mission/table/draw.rs:384-388` |
| MIS-53 | different | Same functions, other names: "Fit this column" / "Fit all columns" for React's "Fit to content" / "Reset column widths" | `src/mission/table/draw.rs:752-786`; `src/mission/table/draw.rs:810-831` |
| MIS-59 | different | The value is faint but not italic; the rest as in React | `src/mission/table/draw.rs:391`; `crates/mcs-planner/src/fallbacks.rs:36-140` |
| MIS-61 | partial | Only the Frame cell's hover text says it: no "i" badge in the cell, nor on the waypoint's marker on the map | `src/mission/table.rs:936-939`; `src/mission/table.rs:961-963` |
| MIS-67 | partial | What is typed shows only in the cell typed in, the other marked cells change on Enter or leaving; React showed it live in all | `src/mission/table/draw.rs:345-348`; `src/mission/table/draw.rs:535-565` |
| MIS-74 | different | Dragging a selected marker moves the whole selection; React moved only that point. The guide (same text in React's) says all move | `src/map_edit.rs:674`; `src/map_edit.rs:714-719` |
| MIS-81 | partial | Everything but the color: a lit padlock is yellow and the locked value keeps its normal color; React had both in the accent green | `src/mission/table/draw.rs:357-410` |
| MIS-85 | partial | Only the purple band on locked legs: no badge, no double border and no "Locked: ..." hover on waypoints with a locked position or altitude | `src/mission/draw.rs:780-785`; `src/map_edit.rs:922-985 (no lock is read there)` |

## Surveys and patterns

| Id | | Gap | Where |
|---|---|---|---|
| SURV-8 | partial | Past 150 waypoints nothing moves until the drag is let go: Rust only remembers the last point and draws no draft. React drew the outline and path as it moved (react/src/mission/surveyStore.ts:245-274, react/src/panels/plan/PlanMode.tsx:407-415). The comment at LIVE_POINTS says a draft is drawn | `src/map_edit.rs:746`; `crates/mcs-planner/src/survey_rows.rs:509` |
| SURV-21 | partial | Kept in the plan and old files get the defaults. Missing: surveys that MCS kept in its settings before there were .mission files (plan.surveys.v1), which React moved into the plan, skipping invalid ones (react/src/mission/planAutosave.ts:51,79). Searched "surveys.v1" in src and crates: nothing. The skipping only ever was for those: one bad survey in a .mission file fails the whole file in both apps | `crates/mcs-mission/src/missionfile.rs:492`; `crates/mcs-planner/src/kept.rs:264` |

## Terrain and path checks

| Id | | Gap | Where |
|---|---|---|---|
| TERR-5 | partial | All but the italic: the text is drawn like any other leg cell (React: react/src/styles.css:4018) | `src/mission/table.rs:593`; `src/mission/table/draw.rs:376` |
| TERR-13 | partial | The faint text while terrain loads is missing: terrain_angle() works out "faint" but nothing draws it, so the Angle cell looks the same and only its tooltip says "looking up the terrain…" (React: react/src/panels/plan/WaypointTablePanel.tsx:1149, react/src/styles.css:4022). The no-data and partly known cases are there | `src/mission/table.rs:593`; `src/mission/table.rs:606` |
| TERR-14 | missing | Ground::retry_missing() is called only by its own unit test (map_world.rs:198 is the map tiles' own). Back online, the check doesn't run again until the plan changes or other heights arrive, so "MCS has no terrain data" stays. React: react/src/mission/terrainLegs.ts:997,1056 | `crates/mcs-planner/src/ground_check.rs:198`; `crates/mcs-planner/src/ground_check.rs:70` |
| TERR-43 | partial | The hint in the tab no longer does, but the GCS tab's own tooltip and the theme color's description still say "a map in 3D" | `src/mission/gcs_ui.rs:371`; `src/mission_ui.rs:950` |

## Fence, rally, ground stations

| Id | | Gap | Where |
|---|---|---|---|
| FENCE-5 | partial | The ⊕ is green on exclusion polygons too, and there is no filled hover. React: red on exclusion ones, filled when pointed at (react/src/panels/map/fenceOverlay.ts:206, react/src/styles.css:2356-2367) | `src/map_edit.rs:860` |
| FENCE-13 | missing | Not in Rust: searched "antennaLos.v1" and "antennaLos" in src and crates (only the layer switch map3d.antennaLos). React moved the old setting into the plan once (react/src/mission/gcs.ts, react/src/mission/planAutosave.ts:89). Matters only to who comes from an MCS older than #221 without having run a later React one; the old data stays where it was | `src/old_app/mod.rs:38` |

## Vehicle setup

| Id | | Gap | Where |
|---|---|---|---|
| VEH-4 | partial | PX4 note, tree and MAVFTP for any vehicle are there. Missing: other components. The vehicle list shows vehicles only and nothing calls Params::pick; MAVFTP always works on the autopilot. React: src/shell/ConnectionControls.tsx:84-90, src/vehicle/VehicleFiles.tsx:100 | `crates/ui/mcs-setup/src/vehicle/kit.rs:619`; `crates/ui/mcs-setup/src/setup/files.rs:295` |
| VEH-5 | partial | Banner, its asking button and the accelerometer case are there, and it goes when a reboot from the VEHICLE pages is accepted. A reboot from the Actions tab or a joystick button leaves the banner up; React cleared it for all three (src/vehicle/setupParams.ts:90-95, used by actionTiles.tsx:132 and padActions.ts:96) | `crates/ui/mcs-setup/src/vehicle/kit.rs:520`; `crates/ui/mcs-setup/src/setup/accel.rs:132` |
| VEH-24 | partial | Min / Trim / Max / Reverse for the throttle outputs are there, but in a plain grid. Missing: Servo Output's own table (live bar, drag-trim slider, arrow steps, Equidistant, red outline on bad order). React used ServoStepTools and ServoTable (src/vehicle/EscCalibration.tsx:383,388) | `crates/ui/mcs-setup/src/setup/esc.rs:413`; `crates/ui/mcs-setup/src/vehicle/servo.rs:3` |
| VEH-34 | partial | Missing: moving the slider with the arrow keys, written 0.5 s after the last (React: a range input, src/vehicle/ServoOutput.tsx:646-700). The slider here takes only the mouse. The rest is there | `crates/ui/mcs-setup/src/vehicle/servo.rs:384` |
| VEH-45 | missing | The lane always says "Sticks come from the GCS's joystick", whether or not MCS sends them. React: "MCS joystick on: sticks sent" / "MCS joystick off: no sticks from MCS" (src/vehicle/failsafeFlow.ts:380-384) | `crates/ui/mcs-setup/src/vehicle/failsafe_flow.rs:364` |
| VEH-57 | different | Wording only, same condition. Rust: "Not drawn: only an MSP OSD shows it (not DisplayPort)"; React: "Not drawn: needs OSD type MSP (not MSP_DISPLAYPORT)" (src/vehicle/OsdSetup.tsx:144) | `crates/ui/mcs-setup/src/setup/osd.rs:510` |

## Parameters

| Id | | Gap | Where |
|---|---|---|---|
| PAR-11 | missing | The store and the tree can show and write another component's list, but none can be picked: nothing in src/ or crates/ calls Params::pick, and the vehicle list in the top bar holds vehicles only. The Refresh tooltip still says "picked in the vehicle list, top right". React: src/shell/ConnectionControls.tsx:80-90, src/core/telemetry.ts:38 | `crates/ui/mcs-pages/src/params/mod.rs:389`; `crates/ui/mcs-pages/src/params/read.rs:54` |

## Firmware, CAN, files

| Id | | Gap | Where |
|---|---|---|---|
| FW-1 | partial | The file browser works, but only on the shown vehicle's autopilot: the connection bar lists vehicles, no components. React had the component list (src/shell/ConnectionControls.tsx:81) and MAVFTP used it (src/vehicle/VehicleFiles.tsx:101) | `crates/ui/mcs-setup/src/setup/files.rs:297`; `src/top_bar.rs:378` |
| FW-13 | different | Node id, DNA server and .can log are there, but nothing on the page is remembered: connection kind, bus, baud, port, node id, DNA, Log, tab and Check for updates start over at each run (no code reads or writes the keys; src/profile/parts.rs:171 and :234 only list them). React saved them (src/vehicle/DroneCan.tsx:96) | `crates/ui/mcs-setup/src/setup/dronecan.rs:90`; `crates/ui/mcs-setup/src/setup/dronecan.rs:470` |
| FW-22 | different | All the choices are there, but source, vehicle, release and bootloader source aren't remembered between runs; React saved them (src/vehicle/InstallFirmware.tsx:260-270). Searched firmware.source / firmware.release in src and crates: none | `crates/ui/mcs-setup/src/setup/firmware.rs:32`; `crates/ui/mcs-setup/src/setup/firmware.rs:206` |

## Logs and review

| Id | | Gap | Where |
|---|---|---|---|
| LOG-47 | partial | All the switches are there, the same in 2D and 3D and carried in profiles, but there is one Log Map with one setting. In React a map tab in Log Map mode could be opened several times, each with its own switches (src/logReview/logLayers.tsx:33, src/panels/registry.ts:190) | `src/log_map.rs:38`; `src/log_map.rs:72` |
| LOG-52 | different | 500 flags at most, and 3D as flown, as before; in 2D a leg after a loiter starts at its tangent and splines are curved, React joined the waypoints with straight lines (src/logReview/ReviewMode.tsx:305) | `src/log_map.rs:34`; `src/mission/draw.rs:530` |

## Logic, buttons, joystick

| Id | | Gap | Where |
|---|---|---|---|
| LOGIC-4 | partial | Rust offers only FLIGHT, MISSION, SIMULATE, SETTINGS; React offered REVIEW and the user's own screens too (react src/logic/model.ts:239). Functions that switch to those do nothing in Rust. LAYOUT -> SETTINGS works | `crates/ui/mcs-services/src/logic/model.rs:349`; `crates/ui/mcs-services/src/logic/parts.rs:337` |

## Settings, units, confirmations

| Id | | Gap | Where |
|---|---|---|---|
| SET-7 | partial | Missing: Synthetic Vision's own radius. There is one row, 3D Flight Map, and both views use it; a saved synthVision.terrainRadius is kept in profiles but nothing reads it. The slider also has no 1 km steps (it rounds to 100 m). React: src/system/TerrainRadiusSetting.tsx:14-33 | `src/settings_ui/map_data.rs:206`; `src/data_dir.rs:57` |
| SET-14 | partial | Only the Actions tab's tiles and the user's own buttons look at their vehicle. Fly To Here, mission Write, joystick on, and the VEHICLE pages' buttons look at every vehicle on the link, so with "Allow while armed" unticked another armed vehicle greys them out. Stricter, not looser. React gave each its vehicle (e.g. src/panels/map/FlyTo.tsx:72, src/panels/plan/MissionButtons.tsx:210, src/vehicle/MotorTest.tsx:336) | `crates/ui/mcs-ui/src/confirm.rs:177`; `crates/ui/mcs-ui/src/confirm_styles.rs:581` |

## Network and offline

| Id | | Gap | Where |
|---|---|---|---|
| NET-3 | missing | Links open in the browser in every state, also Offline or under a policy that locks the network; React copied the address with a note. The user guide still says so | `src/about.rs:24`; `src/debug/report.rs:205` |
| NET-11 | partial | Off is red in text only; React's border was red too | `src/settings_ui/online.rs:152` |

## Web planner and demo

| Id | | Gap | Where |
|---|---|---|---|
| WEB-2 | different | The Terrain overlay is offered in the planner (React left it out); what needs the program is left out rather than saying so. The rest is as listed | `src/map_ui/overlays.rs:187`; `crates/ui/mcs-pages/src/registry.rs:191` |
| WEB-3 | different | Load also takes flight logs (.bin, .log, .tlog); React's planner did not. The rest is there | `crates/mcs-planner/src/kept.rs:161`; `src/mission_ui.rs:269` |
| WEB-6 | partial | The leg warning is right; the Ground readout's tooltip does not name the source (the map's credit does) | `crates/mcs-planner/src/ground_check.rs:394`; `src/map_ui/cursor.rs:199` |
| WEB-7 | different | Terrain has the 3D radius setting (30 km at first) and there are contours; React's web 3D had no radius limit and no contours | `crates/ui/mcs-render/src/terrain.rs:335`; `src/settings_ui/map_data.rs:55` |
| WEB-8 | missing | edit_menu.rs leaves text fields to the browser's own menu, but eframe blocks that menu on the canvas, so a right-click in a field gives none (keys still work) | `src/edit_menu.rs:186` |
| WEB-13 | partial | A progress bar, and an error with Reload on a load failure or crash; no Reload button after 8 s of loading | `packaging/web/index.html:26`; `packaging/web/index.html:34` |
| WEB-14 | partial | Long-press opens the right-click menus (egui). Markers are caught within about 9 to 13 points, not 44 px across, controls are no larger, and the + insert markers show only near the pointer, so hardly on touch. parity.md defers phones only, not tablets | `src/map_edit.rs:143`; `src/map_edit.rs:449` |

## Packaging and release

| Id | | Gap | Where |
|---|---|---|---|
| PKG-15 | partial | Nightlies are built as described, but About has no source link: the "Bundled simulators" row (ArduPilot commits, Cygwin source on this version's or the nightly release, where the licenses are) is missing in Rust. React: ../react/src/shell/AboutDialog.tsx. The commit's date and "+ local changes" are gone too. The comment in nightly.yml still names src/about.rs for it; sitl\NOTICE.txt still has the links | `src/about.rs:35` |

## Look, speed, robustness

| Id | | Gap | Where |
|---|---|---|---|
| LOOK-5 | unclear | Nothing measures it now (AGENTS.md says so too). Timing the installed release build's first frame would settle it. | `src/lib.rs:186` |
| LOOK-7 | partial | A radar loop's hidden frames load last, but the overlay shown shares one queue of 16 workers with the base map and at the same distance its tile goes first, so a slow overlay server can hold base tiles up. Panning itself never waits. A trial with a slow overlay would show how much. | `src/map_view.rs:1562,1610`; `crates/ui/mcs-render/src/tiles.rs:334,472` |
| LOOK-8 | unclear | egui gives one pointer position a frame, so at most one solve a frame; how long it takes with 120 waypoints and many locks wasn't measured. A timing of Plan's move on such a plan would settle it. | `src/map_edit.rs:216,495`; `crates/mcs-planner/src/plan/runways.rs:138` |
| LOOK-15 | unclear | Nothing in MCS handles a lost graphics device, and parity.md says it ends MCS (#311), but what the libraries do then was only read, not seen. Resetting the graphics driver while MCS runs would settle it. | `src/lib.rs:168,209`; `docs/parity.md:113` |
| LOOK-16 | unclear | A rule for the whole code base (#370); only the places in my areas were seen to follow it. The others' areas settle the rest. | `src/mission/table.rs:592`; `crates/ui/mcs-setup/src/health.rs:155` |

## Fixed

- ACT-10: Fixed: the tile, and Do Action's reboot, restart as the VEHICLE pages do.
- VEH-28: Fixed with ACT-10.
- TUNE-17: Fixed: linked gains are checked against their documented ranges.
- HUD-2: Fixed: the user's own texts stay when a vehicle connects or another is selected.
- M2D-36: Fixed: the lists are compared as Read compares them, allowing for what ArduPilot changes when it stores a list.
- M2D-38: Fixed: the status box is on the Flight Map too, in 2D and 3D, with how the two homes compare, live.
- M3D-32: Fixed: a vehicle's mission without a home takes the one the vehicle reports, else the plan's, and the status box says so (in 2D as well).
- M3D-51: Fixed: Shift+drag in 3D changes the altitude, with the tip. With several waypoints selected, all of them.
- M3D-59: Fixed: Synthetic Vision draws only what is on the vehicle.
- MIS-14: Fixed: with M3D-51: antenna height and fence circle radius too; Shift can be pressed or let go on the way.
- MIS-33: Fixed: a logic function's read goes the same way as the Read button.
- LOGIC-3: Fixed: with MIS-33; after its write the plan counts as saved, unless it was changed since it was sent.
- TERR-4: Fixed: the pitch limits are read by name on connect, and mark a leg.
- TERR-24: Fixed: with TERR-4.

## Decided

| Id | Difference |
|---|---|
| SHELL-33 | #327 (SHELL-89): the nearest place of a tab, a side of a group, or between two tiles is taken, not the outer 10 % / 30 %. No target where a drop does nothing. |
| HUD-12 | (.agents/skills/mcs-hud-layout/SKILL.md:16) live too, roll and pitch are carried on between messages by the body rates (at most 1 s, corrections faded over 300 ms) while Motion smoothing is on (the default). React never smoothed attitude live, so as not to lag the vehicle |
| M3D-3 | docs/parity.md and #376 (M3D-66): no Fog switch; ground, exaggeration (default 3), grid, contours and base map are there |
| M3D-5 | #376 (M3D-66): no fog setting; the rest is kept per copy |
| M3D-31 | docs/parity.md (M3D-70): over unknown ground drawn as if at home's height; React broke the path there |
| M3D-40 | #329 (M3D-68): the approach climbs at the Approach angle; the runway itself is on the ground |
| LOG-4 | docs/parity.md (Report an issue): the end of the last run's log, if it crashed, in place of crash.log; paths, names, addresses and logins are left out of what MCS adds, so the warning now says that |
| PLUG-12 | docs/parity.md:109 (Plugins' own panels) and docs/plugins.md:436: one "Plugin" entry under Mission instead of one per plugin; the plugin is picked in the panel, each copy its own, and the tab takes its name |
| PLUG-13 | docs/parity.md:109 (Plugins' own panels) and docs/plugins.md:436: pages open in the user's browser, held to their own files by a Content-Security-Policy; no 256 kB kept in MCS (the service keeps files of its own) |
| PLUG-14 | docs/parity.md:109 (Plugins' own panels) and docs/plugins.md:436: a page gets the theme only as it was when opened, no live change; no pop-out, saved data or map drags for a page (its service gets the drags). Panels MCS draws do follow the theme |
| WEB-4 | docs/parity.md (Browser), #309 (WEB-25): Save is always a download, no save picker |
| WEB-10 | docs/parity.md (Browser), #309 (WEB-30): built and tested, published only once PUBLISH_PLANNER_IMAGE is true. Size not checked |
| WEB-11 | docs/parity.md (Browser): phones left for a later release; no phone layout |
| WEB-12 | docs/parity.md (Browser): phones left for a later release; no phone toolbars |
| WEB-15 | docs/parity.md (Browser): phones left for a later release; a coarse pointer on a small screen gets only a note |
| WEB-20 | docs/parity.md (Browser), #309 (WEB-26): left out instead of grayed, with a hint at the top. The Terrain overlay works in the demo now |
| WEB-21 | docs/parity.md (Browser): calibrations left out of the demo; a panel it can't run is dropped from the layout without a word |
| WEB-22 | docs/parity.md (Browser): the top bar's line is there, Settings has no "In the desktop app" section |
