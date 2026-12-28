---
description: Language, units, theme, spoken alerts, logs, ADS-B traffic, profiles, and where MCS keeps your files.
---

# Settings and profiles

**SETTINGS** holds everything about MCS on this PC. Settings of the vehicle itself are on **VEHICLE**.
Type in **Find a page…** to search. Changes are saved as you make them.

![SETTINGS, General: the list of pages on the left, with Language and Units at the top of the page](./images/settings/overview.webp)

| Page                                                                            | Described in                                          |
| ------------------------------------------------------------------------------- | ----------------------------------------------------- |
| **Buttons & Switches**, **Logic Functions**, **Actions tab**, **Confirmations** | [Buttons and logic functions](/guide/logic)           |
| **AHRS / HUD**                                                                  | [HUD](/guide/hud)                                     |
| **ADS-B traffic**                                                               | [Below](#ads-b-traffic)                               |
| **GCS Relay**, **RTK / GPS Inject**                                             | [Connections, relay and RTK](/guide/connections)      |
| **Video streams**                                                               | [Video](/guide/video)                                 |
| **Online services**                                                             | [Online, offline and map data](/guide/online-offline) |
| **General**, **Profiles**                                                       | This page                                             |
| **Plugins**                                                                     | [Plugins](/guide/plugins)                             |
| **AI assistants**                                                               | [AI assistants](/guide/ai-assistants)                 |

## General

### Language

MCS starts in English. It also comes in German, Spanish, Hebrew, Japanese, Brazilian Portuguese, Ukrainian and
Simplified Chinese. Pick one, or **Same as Windows** (**Same as the system** on Linux). It changes at once.

- Texts without a translation, the log and MCS's own messages stay in English. So does what the vehicle sends:
  parameter names, flight modes and its messages.
- [Spoken alerts](#spoken-alerts) use the language too, if the voice speaks it. Otherwise they are in English.
- The language isn't part of a profile, so a profile from someone else doesn't change yours.

### Units

| Value                       | Choices                                             |
| --------------------------- | --------------------------------------------------- |
| **Speed**                   | m/s, kph, mph, knots                                |
| **Altitude**                | Meters, feet                                        |
| **Distance**                | Meters, feet, miles, nautical miles                 |
| **Radius / short distance** | Meters, feet                                        |
| **Vertical speed**          | m/s, ft/min, ft/s                                   |
| **Position**                | Decimal degrees, degrees-minutes-seconds, UTM, MGRS |

**Reset to metric** puts them all back.

::: warning
Units change what MCS shows and what you type. **Parameters are never converted**: they are always in
the unit the vehicle uses.
:::

### Mission planning

**Terrain caution distance** (30 m by default) marks a mission leg yellow when it comes closer to the
ground than this, and red when it goes into the ground. See [Missions](/guide/missions).

### Motion smoothing

On by default. Vehicles on the maps, and the HUD's roll, pitch and flight path marker, glide between telemetry messages.
MCS estimates the position in between from the last speed and turn rate. Turn it off to see each value as
the vehicle reported it, in steps.

While a log plays, **Smooth playback** in **Log Playback** sets this for the HUD instead. See
[Logs and playback](/guide/logs).

### Frame rate

**Limit the frame rate to the display's refresh rate** is on by default. Without it, MCS draws as fast as the
PC can while something moves. That shows things a little sooner, but uses more battery and makes more heat, and the
picture may tear.

### Connection

**Reconnect automatically after a USB / serial link drops** opens the link again. MCS tries for up to a
minute. It doesn't apply to UDP or TCP, or after you press **DISCONNECT**.

### This GCS ID

This ground station's MAVLink system id, 255 by default. Change it only if you know why: type the new id and
press **Apply**. ArduPilot compares it with its own `MAV_GCS_SYSID` parameter (`SYSID_MYGCS` on older firmware)
before it accepts [joystick control](https://ardupilot.org/copter/docs/common-joystick.html), and to decide
[whose heartbeats count](https://ardupilot.org/copter/docs/parameters.html#mav-gcs-sysid) for its GCS failsafe.
Keep the two the same: if the id changes in flight, that failsafe can trip although the link is fine, and if they
never matched, it [stays inactive](https://ardupilot.org/copter/docs/gcs-failsafe.html).

### Sleep and screen lock

While this is on (the default), MCS keeps the PC awake and the screen on as long as a vehicle is connected.
Leave it on when you fly. [On Linux](/guide/getting-started#on-linux) it does nothing.

### Spoken alerts

Tick **Read out vehicle alerts** to hear about the vehicle without looking at the screen. It is off by default, and
MCS doesn't speak [on Linux](/guide/getting-started#on-linux).

![The spoken alerts settings, with a check box for each kind of alert](./images/settings/spoken-alerts.webp)

- On from the start: arming, mode changes, failsafes, low battery, the link, the joystick, and
  messages that are critical or worse.
- Off until you tick them: waypoints, and altitude and distance callouts.
- The low battery alert starts at 20%. You can set a voltage too.
- Choose the **Voice** and its speed, then press **Test voice**. For alerts in another
  [language](#language), Windows needs a voice that speaks it.

[Logic functions](/guide/logic) that speak do so even when spoken alerts are off.

### Telemetry logs

MCS records each connection in a `.tlog` file, sorted by vehicle type and system id. You can turn
this off or choose another folder. A change applies from the next connection. To play one back, see
[Logs and playback](/guide/logs).

### Map and terrain data

Where MCS keeps downloaded maps and terrain, where ground heights come from, and how far the 3D terrain
reaches. See [Online, offline and map data](/guide/online-offline) and [Maps and layers](/guide/maps).

### Theme

Choose **MCS Default**, or **High Contrast (Sunlight)** for a laptop outdoors.

![The FLIGHT screen in the High Contrast (Sunlight) theme, with dark text on light panels](./images/settings/sunlight.webp)

You can also change the text size (12–16) and each color, and save the result as a preset.
**Export…** and **Import…** share a theme as a file. The HUD and the maps keep their own colors.

## ADS-B traffic

**SETTINGS › ADS-B traffic** sets how other aircraft show on the Flight Map. The vehicle needs an ADS-B
receiver, set up to send traffic to the ground station: see
[ArduPilot's ADS-B page](https://ardupilot.org/copter/docs/common-ads-b-receiver.html).

![The ADS-B traffic page: icon, label, colors and filters](./images/settings/adsb.webp)

- **Icon**, **Size**, **Color** and **Label** set how an aircraft looks. The label is its callsign,
  with its altitude if you choose.
- The alert color marks an aircraft within 2 nautical miles **and** 1000 ft of altitude of your vehicle, or one
  that sends an emergency code (7500, 7600 or 7700). You can change both distances.
- The filters hide aircraft by distance, altitude or type. One that doesn't report its altitude
  always shows.
- An aircraft that isn't heard for 10 seconds fades. It goes away after 30 seconds, or the time you set.

::: warning
Many aircraft don't send ADS-B, and a filter can hide some that do. An empty map doesn't mean an empty
sky. Keep looking and listening.
:::

## Profiles

A profile is one file with your screens, HUD, buttons, functions and other settings. Use it to set up a
second PC the same way, or to go back to a setup that worked.

### Save or share your setup

1. Open **SETTINGS › Profiles**.
2. Press **Save current setup as preset…** to keep it in MCS (up to 10), or **Export current setup…** to
   save a file.
3. Tick the parts to include.

![The export window, with check boxes for the parts of the setup](./images/settings/profile-parts.webp)

The parts under **This computer** are off by default, because they rarely suit another PC.

### Load a setup

1. Press **Import from file…**, or **Load…** beside a preset.
2. Tick the parts you want.
3. Press **Apply**. The setup changes at once, and the vehicle stays connected.

MCS lists anything it couldn't use. Your own screens are never deleted. **Load…** beside **MCS
defaults** puts the parts you tick back to how MCS comes. Your own screens, logic functions, presets, tile
servers, parameter groups and **This computer** settings stay as they are.

::: warning
Loading logic functions **replaces** the ones you have, and they can command the vehicle. Save your
own setup first, and read the new functions before you fly.
:::

## Where MCS keeps your files

| What                                                                                                     | Where                                                  |
| -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Settings, screens, presets, the open mission, logic functions, simulators, plugins, parameter descriptions, the system log | `%LOCALAPPDATA%\MCS`. On Linux, `~/.local/share/MCS`   |
| Telemetry logs                                                                                           | `Documents\MCS\logs`, or the folder set in **General** |
| Maps and terrain                                                                                         | The folder shown in **General**                        |

To open the first folder on Windows, paste `%LOCALAPPDATA%\MCS` into File Explorer's address bar.

**The portable version uses the same places**, not its own folder. On a USB stick, it doesn't bring your setup
along, and it leaves files on each PC you use it on.

### Move to another PC

Export a [profile](#save-or-share-your-setup) and load it there. A profile doesn't hold:

- video streams and GCS Relay endpoints
- **RTK / GPS Inject** settings, such as the caster and its login. Only saved base positions can go in
- plugins, and your choices in **Online services**
- the language and the frame rate limit
- presets of your whole setup: export each one you want
- your mission: save it as a [file](/guide/missions)

### Make a full backup

1. Close MCS.
2. Copy the whole `MCS` folder from the first row of the table.
3. Copy your telemetry logs too, if you want them.

::: warning The folder can hold passwords
It holds the password of your RTK caster and those of your cameras, if you typed any. Keep the copy private. On
a borrowed PC, close MCS and delete the folder when you are done. Your telemetry logs are in the other folder.
:::

## Joystick

Flying with a gamepad or joystick has its own page: [Joystick](/guide/joystick).
