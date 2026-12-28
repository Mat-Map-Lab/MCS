---
description: Language, units, theme, spoken alerts, logs, ADS-B traffic, profiles and the joystick.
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

English by default. Pick another language, or **Same as Windows**. Texts without a translation, the log and
MCS's own messages stay in English.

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
Leave it on when you fly.

### Spoken alerts

Tick **Read out vehicle alerts** to hear about the vehicle without looking at the screen. It is off by default.

![The spoken alerts settings, with a check box for each kind of alert](./images/settings/spoken-alerts.webp)

- On from the start: arming, mode changes, failsafes, low battery, the link, the joystick, and
  messages that are critical or worse.
- Off until you tick them: waypoints, and altitude and distance callouts.
- The low battery alert starts at 20%. You can set a voltage too.
- Choose the **Voice** and its speed, then press **Test voice**.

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

## Joystick

Fly with a gamepad or joystick on this PC. Add the **Joystick** panel to a screen from a tab bar's
**▾** menu, in the **Settings** column.

![The Joystick panel with no device plugged in: four axes with their channels, and a button that turns the joystick off](./images/settings/joystick.webp)

::: warning
Joystick control depends on the telemetry link and this PC. Keep an RC transmitter bound and ready as a
backup, as [ArduPilot advises](https://ardupilot.org/copter/docs/common-joystick.html). Test every axis
in the [simulator](/guide/simulator), then on the bench with propellers off.
:::

It works with ArduPilot planes, copters, rovers, boats and subs, but not with PX4. Any Xbox-style gamepad
works, and so does any joystick, throttle or pedals that Windows lists as a game controller. Each kind of
vehicle has its own setup.

### Keep several profiles

A profile is a setup with a name: its axes, buttons and send rate. Make one for each controller, or a
gentle one for a new pilot.

1. Press **+ New profile**. It starts as a copy of the one you see.
2. Type its name in the field beside the list, and press **Enter**.
3. Change its axes and buttons.

Pick a profile from the **Profile** list before you turn the joystick on. MCS keeps your choice for each
kind of vehicle.

### Change the send rate

**Send rate** is how many times a second MCS sends the sticks, from 5 to 50 Hz. The default, 25 Hz, suits
most links. Lower it if a slow telemetry radio lags. If the rate is too slow for the vehicle's own timeouts,
the panel warns you, or doesn't let you turn the joystick on.

### Set up the axes

1. Connect to the vehicle and plug in the device.
2. On an axis, press **Detect** and move the stick you want. **Esc** cancels.
3. Pick the channel it **Drives**.
4. Move the stick and watch **Preview**. If it goes the wrong way, tick **Reverse**.
5. Tick **Lever** for a throttle that stays where you put it.

**Expo** softens the middle of the travel. **Deadzone %** ignores small movements around the center.

### Set up the buttons

Press **+ Add button** to give a device button a job: a flight mode, a button of the Actions tab, or
**Joystick off**. Keep one button for **Joystick off**.

### Turn it on and off

1. Center the sticks and put the throttle at idle.
2. Press **Turn joystick on** and confirm. If it can't turn on, the panel says why.
3. To stop, press the same button, or your **Joystick off** button. Turning off never asks.

The joystick is always off when MCS starts. It keeps working while another window is in front. You can't
change its setup while it is on.

If the device is unplugged or the link closes, the joystick turns off, and MCS hands the channels back to
the RC transmitter when it still can. Otherwise ArduPilot does so after `RC_OVERRIDE_TIME`,
[3 seconds by default](https://ardupilot.org/copter/docs/common-joystick.html). At -1 it never does. A sub
instead does what [`FS_PILOT_INPUT`](https://ardupilot.org/sub/docs/parameters.html#fs-pilot-input) says.
