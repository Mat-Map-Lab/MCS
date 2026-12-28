---
description: Try MCS in your browser with a simulated plane.
---

# Web demo

<!-- prettier-ignore -->
Try MCS in your browser, with nothing to install and no vehicle:
**[open the web demo](../demo/){target="_self"}**.

It is MCS's own UI, the same code as the latest release of the desktop app, connected to a
simulated plane instead of a real vehicle. The plane is already flying a mission over Meigs
Field in Chicago when the page opens. Everything it reports is made up.

## What you can try

- **[FLIGHT](/guide/flight):** the HUD, the map with the plane's mission, geofence and track, the Quick, Actions,
  Messages and Status tabs, live graphs (Data Graph, Gyro / Accel), and other aircraft (simulated ADS-B traffic).
- **Flying the plane:** change its mode (Auto, RTL, Loiter, Guided…), right-click the map for
  **Fly To Here**, change its altitude, or jump to another mission item. Disarming in the air
  needs force, as on a real plane; a disarmed plane glides down.
- **[MISSION](/guide/missions):** edit the mission, **Read** it from the plane and **Write** it back; the plane flies
  what you write. Open and save mission files with the **File** menu, as in the
  [web planner](/guide/web-planner).
- **[VEHICLE](/guide/parameters):** read the plane's parameters (about 190, half of them with descriptions), change them, and
  see the setup pages that work without real hardware.
- **[SIMULATE](/guide/simulator):** the same screen as in the desktop app, running the demo plane instead of
  ArduPilot's simulator. Pick a start position on the map, a heading and a speed-up, and
  **Restart**: the plane is on the ground there, disarmed. Arm it in Auto and it takes off and
  flies its mission. **Reset parameters** also clears its mission, fence and rally points.
  Plane only: the other vehicles need the desktop app.
- **[SETTINGS](/guide/settings):** the HUD and Actions tab editors, confirmations, ADS-B traffic, profiles,
  units and theme.

The simulation is simple kinematics, not a flight model, so don't judge a mission's flying by
it: for that, use ArduPilot's own simulator (SITL) on the **SIMULATE** screen of the
[desktop app](/download), which also simulates copters, helicopters, rovers and boats.

Your layouts and settings stay in this browser. The map and terrain providers see which areas you look at.

## What needs the desktop app

A real vehicle (serial, UDP, TCP), ArduPilot's simulator (SITL), calibrations, motor test,
DroneCAN, MAVFTP, firmware, flight log review, telemetry logs, spoken alerts, a joystick, the GCS relay, RTK
corrections, online services, video, buttons and switches, logic functions, plugins, panels in their own
window, Google and Bing maps, and weather radar. The demo leaves these out: it has no **REVIEW** screen, and
**VEHICLE** and **SETTINGS** show only the pages that work in a browser.

The demo isn't laid out for phones. On one it says so first, and you can go on anyway.
