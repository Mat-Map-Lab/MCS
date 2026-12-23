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
  what you write. **Load** and **Save** plan files as in the
  [web planner](/guide/web-planner).
- **[VEHICLE](/guide/parameters):** read the plane's parameters (a few dozen, with descriptions), change them, and
  see the setup pages.
- **[SIMULATE](/guide/simulator):** the same screen as in the desktop app, running the demo plane instead of
  ArduPilot's simulator. Pick a start position on the map, a heading and a speed-up, and
  **Restart**: the plane is on the ground there, disarmed. Arm it in Auto and it takes off and
  flies its mission. **Reset parameters** also clears its mission, fence and rally points.
  Plane only: the other vehicles need the desktop app.
- **[SETTINGS](/guide/settings):** the HUD and Actions tab editors, profiles, units and theme.

The simulation is simple kinematics, not a flight model, so don't judge a mission's flying by
it: for that, use ArduPilot's own simulator (SITL) on the **SIMULATE** screen of the
[desktop app](/download), which also simulates copters, helicopters, rovers and boats.

Your layouts and settings stay in this browser. The map and terrain providers see which areas you look at.

## What needs the desktop app

A real vehicle (serial, UDP, TCP), ArduPilot's simulator (SITL), calibrations, motor test,
DroneCAN, MAVFTP, flight log review, telemetry logs, spoken alerts, a joystick, the GCS relay,
online services, video, buttons and switches, logic functions, plugins, Google and Bing maps, weather
radar and the terrain overlay. The demo still lists them, so you can see what the desktop app has:
**SETTINGS** shows Buttons & Switches, Logic Functions, GCS Relay, RTK / GPS Inject, Video streams, Online services and Plugins,
**VEHICLE** shows DroneCAN / UAVCAN, MAVFTP, Install Firmware, the calibration pages and Motor Test, **REVIEW**
is in the top menu, **SETTINGS › General** names the desktop app's other settings, the add-panel
menu lists the Log Playback, Log Graph, Log Parameters, Log Messages, Link Stats, Video, Logic Controls, Joystick and MAVLink Inspector panels, and the
map menus list Google and Bing (and Hybrid), IEM and NOAA radar and the Terrain overlay. Each is
marked **Not available in the web demo**, and the demo says so if you try one.
