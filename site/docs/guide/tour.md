---
description: The six MCS screens and the top bar, what each is for, and where to read more.
---

# A tour of MCS

MCS has six screens, chosen at the top left, and a top bar that stays the same on all of them. The vehicle stays connected and its data keeps arriving while you move between screens.

![The FLIGHT screen: HUD at the top left, tabs below it, the map on the right, and the top bar above](./images/overview/flight.webp)

| Screen                | What it is for                                                    |
| --------------------- | ----------------------------------------------------------------- |
| [FLIGHT](#flight)     | Watch and command the vehicle in flight                           |
| [MISSION](#mission)   | Plan missions, fences, rally points and surveys                   |
| [REVIEW](#review)     | Look at a flight afterward from its log                           |
| [SIMULATE](#simulate) | Fly ArduPilot's simulator                                         |
| [VEHICLE](#vehicle)   | Set up the aircraft: calibration, failsafes, parameters, firmware |
| [SETTINGS](#settings) | Set up MCS itself: units, buttons, HUD, online services           |

VEHICLE is for what is stored on the aircraft. SETTINGS is for this program on this PC.

## The top bar

![The top bar: six screens, the add and reset buttons, network state, log, settings menu, layout lock, vehicle list and connection controls](./images/overview/top-bar.webp)

From left to right:

- **The screens.** Click one to show it. Right-click FLIGHT, MISSION, REVIEW or SIMULATE to rename, copy or reset it.
- **+** adds a screen of your own, made from any of the panels.
- **RESET SCREENS** puts the built-in screens and their panels back as they came. Click it twice. Screens you made are not changed. Use it when a panel has gone missing.
- **The network state**: **Online**, **Mirrors only** or **Offline**. See [below](#the-network-state).
- **LOG** names the flight log that is open, or says **No log**.
- **⚙** opens a small menu: units, resetting the layout, the **Debug bar**, **Report an issue…** ([how to report a bug](/guide/troubleshooting#report-a-bug)) and **About MCS…**
- **The padlock** locks screens and panels, so nothing can be moved or closed by accident in the field.
- **The vehicle list** picks which vehicle MCS shows, or which other device on the link to read parameters from.
- **The connection controls** and **CONNECT** / **DISCONNECT**. See [Getting started](/guide/getting-started#connect-to-a-vehicle).

**DISCONNECT** asks for a second click while the vehicle is armed.

### The network state

This button says whether MCS may use the internet for maps, terrain and other downloads. It never affects the link to your vehicle.

![The Network menu: Online, Mirrors only and Offline, with a button to Online services](./images/overview/network.webp)

| State            | Meaning                                                                  |
| ---------------- | ------------------------------------------------------------------------ |
| **Online**       | Outside services are used, each by its own setting                       |
| **Mirrors only** | Only the mirrors and tile servers that you or your organization set      |
| **Offline**      | Nothing leaves this PC. Maps and terrain come from what is already on it |

**No connection** means that MCS tried and the network seems to be down. See [Online, offline and map data](/guide/online-offline).

### The log menu

The **LOG** button works from any screen. It opens a log file, downloads one from the vehicle (**Download via MAVLink…**), or closes the one that is open. See [Logs and playback](/guide/logs).

## FLIGHT

The screen to have open while flying: the HUD, a row of tabs under it, and the map. The tabs hold large readouts, commands, messages, every telemetry value, the mission, log playback and live graphs.

Read [FLIGHT screen](/guide/flight), [Actions and modes](/guide/actions), [Maps and layers](/guide/maps) and [Graphs and link quality](/guide/graphs).

## MISSION

Plan on the map and in the table below it, check the height above the ground in the graph, then press **Write** to send the mission to the vehicle. You can plan with no vehicle connected.

![The MISSION screen: four waypoints on the map, their table, and a graph of height above terrain](./images/overview/mission.webp)

Read [Missions](/guide/missions), [Fence and rally points](/guide/fence-rally), [Surveys](/guide/surveys), [Runways](/guide/runways), [Ground stations](/guide/ground-stations), [Overlays](/guide/overlays) and [3D view](/guide/view-3d).

## REVIEW

Open an onboard log (`.bin`, or `.ulg` from PX4) or a telemetry log (`.tlog`) to graph it, see its path on the map, read its messages and play it back. MCS records a telemetry log of every connection.

![The REVIEW screen with a log open: its altitude graphed, the flight path on the map, its messages, and the playback controls](./images/overview/review.webp)

Read [Logs and playback](/guide/logs).

## SIMULATE

Runs ArduPilot's simulator on this PC and connects to it. The HUD, the map and the Actions tab are here too, so you can fly without changing screens.

![The SIMULATE screen: HUD and Actions on the left, the map, and the Simulator panel on the right](./images/overview/simulate.webp)

Read [Simulator](/guide/simulator).

## VEHICLE

Everything about the aircraft, as a list of pages. A check mark or a warning sign beside a page says whether it needs attention. **Preflight check** is the page to start from. **Find a page…** searches the list.

![The VEHICLE screen on its Preflight check page, with the other pages listed on the left](./images/overview/vehicle.webp)

Read [Preflight and calibration](/guide/calibration), [Outputs, failsafes and battery](/guide/vehicle-setup), [Parameters](/guide/parameters), [Tuning](/guide/tuning) and [Files, CAN and firmware](/guide/vehicle-files).

## SETTINGS

How MCS itself looks and works.

![The SETTINGS screen: its pages under Controls, Display, Connections and Program](./images/overview/settings.webp)

| Group       | Pages                                                           | Read                                                                                                                           |
| ----------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Controls    | Buttons & Switches, Logic Functions, Actions tab, Confirmations | [Buttons and logic functions](/guide/logic), [Actions and modes](/guide/actions)                                               |
| Display     | AHRS / HUD, ADS-B traffic                                       | [HUD](/guide/hud), [Maps and layers](/guide/maps)                                                                              |
| Connections | GCS Relay, RTK / GPS Inject, Video streams, Online services     | [Connections, relay and RTK](/guide/connections), [Video](/guide/video), [Online, offline and map data](/guide/online-offline) |
| Program     | General, Profiles, Plugins, AI assistants                       | [Settings and profiles](/guide/settings), [Plugins](/guide/plugins), [AI assistants](/guide/ai-assistants)                     |

## Moving things around

On FLIGHT, MISSION, REVIEW and SIMULATE you can drag any tab to another place, or press **⇱** to put a panel in a window of its own, on a second monitor for example. MCS remembers the layout. See [Screens, panels and windows](/guide/layout).
