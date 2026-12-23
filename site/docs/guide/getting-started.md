---
description: Install MCS, connect to your first vehicle by radio, USB, UDP or TCP, and make a first simulated flight.
---

# Getting started

This page takes you from the download to a connected vehicle, real or simulated. No aircraft at hand? Skip to [your first simulated flight](#your-first-simulated-flight).

![MCS connected to a plane on the ground: the HUD says DISARMED and Ready to Arm, and the map shows the aircraft](./images/getting-started/connected.webp)

## Install, or run it portable

Get MCS from the [Download page](/download). For Windows 10 and 11 there are two versions of the same program:

|             | Installer (`setup.exe`)          | Portable (`portable.zip`)                                    |
| ----------- | -------------------------------- | ------------------------------------------------------------ |
| To start it | Run the installer, then open MCS | Unzip the whole folder, then run `mcs.exe` in it             |
| Network     | Starts **Online**                | Starts **Offline**: maps show only what is already on the PC |
| Good for    | Your usual computer              | A field laptop, or a PC where you can't install programs     |

The installer asks for the folder that holds map tiles and terrain. If you have Mission Planner, it offers Mission Planner's folder, so areas you have already viewed there show up in MCS. You can change the folder later in **SETTINGS > General**.

The Linux and macOS versions, also on the Download page, are less tested and don't include the simulator.

With the portable version, click **Offline** in the top bar and choose **Online** to let MCS download maps and terrain. See [Online, offline and map data](/guide/online-offline).

::: tip The portable version doesn't open?
MCS needs Microsoft's [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). The installer adds it when it is missing; the portable version can't.
:::

## Connect to a vehicle

::: warning Before the first connection
Take the propellers off while you set up and learn. MCS is experimental software: read [Safety](/guide/safety), and keep a way to take control that doesn't depend on MCS.
:::

The connection controls are at the top right.

![The connection controls: no vehicle yet, TCP to 127.0.0.1 port 5760, Pull params on connect, and the CONNECT button](./images/getting-started/connect.webp)

1. Pick the kind of link in the first list.
2. Fill in the baud rate, or the address and port.
3. Press **CONNECT**.

| Your link                                                       | Pick               | Then set                                                                   |
| --------------------------------------------------------------- | ------------------ | -------------------------------------------------------------------------- |
| USB cable or telemetry radio                                    | The port, **COM…** | The baud rate. It starts at 57600; a radio needs the rate it is set up for |
| A vehicle, simulator or bridge that sends to this PC            | **UDP**            | The port to listen on, usually 14550                                       |
| A device that waits for you to send first                       | **UDPCl**          | Its address and port                                                       |
| ArduPilot's simulator (SITL), or a network bridge with a server | **TCP**            | Its address and port. For SITL on this PC: 127.0.0.1 and 5760              |

Plugged something in and don't see its port? Open the list again: MCS looks for ports each time.

**Pull params on connect** reads every parameter from the vehicle once it is connected. It is on to begin with. If the vehicle is armed, MCS waits until it disarms. On a slow radio you can turn it off and read them later with **Refresh Params** on the [VEHICLE screen](/guide/parameters).

### What a good connection looks like

Within a few seconds:

- The button changes to **DISCONNECT**, and the list beside it names the vehicle, such as `1-FIXED_WING`. The number is the vehicle's system ID.
- The HUD is no longer dimmed, and its horizon follows the vehicle when you tilt it.
- The link readout at the top right of the HUD is close to 100%.
- The **Messages** tab shows the firmware version, and MCS reads the mission, fence and rally points.
- With a GPS fix, the aircraft appears on the map.

**Not Ready to Arm** in red is normal at first: the autopilot is still waiting for GPS or finishing its checks. Click it to see the reasons. See [the FLIGHT screen](/guide/flight#why-won-t-it-arm).

### When it doesn't connect

| What you see                               | Try                                                                                                                                                |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| An error as soon as you press **CONNECT**  | Another program, such as Mission Planner, may be using the port. Close it there first                                                              |
| **DISCONNECT** shows, but still no vehicle | The link is open and nothing readable is arriving. Check the baud rate, that both radios are linked, or that the vehicle sends to this PC and port |
| **LINK LOST** on the HUD                   | Nothing has been heard from the vehicle for more than 3 seconds. Check power, range and antennas                                                   |
| **RECONNECTING**                           | A USB or serial link dropped, for example because the autopilot restarted. MCS waits up to a minute for the port to come back. Click it to stop    |

UDP and TCP links are not reconnected for you: press **CONNECT** again. More kinds of link, sharing one with other ground stations, and RTK are in [Connections, relay and RTK](/guide/connections).

## Your first simulated flight

MCS comes with ArduPilot's simulator. It is the same flight code as on the vehicle, so it is the place to learn and to try every change.

![The Simulator panel: vehicle types, physics model, release, start position, and the Start and Stop buttons](./images/getting-started/simulator.webp)

1. Open **SIMULATE**, pick **Plane**, and press **Start**. MCS connects to it by itself.
2. Wait until the HUD shows **Ready to Arm** in green. This can take a minute.
3. In the **Actions** tab, open the list next to **Set Mode**, choose **Takeoff**, and press **Set Mode**.
4. Click **Arm**, then click it again while it asks **Confirm Arm?** The plane takes off, climbs and circles.
5. Right-click the map, click **Fly To Here**, then click it again. The plane flies there and circles that point.
6. Click **RTL** twice to bring it back toward home. Press **Stop** when you are done.

Windows Firewall may ask about the simulator the first time. **Cancel** is fine: MCS and the simulator talk inside your PC. More vehicles and options are in [Simulator](/guide/simulator).

## Where to go next

- [A tour of MCS](/guide/tour): what each screen is for.
- [Preflight and calibration](/guide/calibration): set up a new vehicle.
- [Missions](/guide/missions): plan a flight and send it to the vehicle.
- [Actions and modes](/guide/actions): fly from the ground station.
- [Settings and profiles](/guide/settings): units, language and colors.
