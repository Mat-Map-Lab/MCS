---
description: Connect MCS to a vehicle by serial, UDP or TCP, share the link with other ground stations or a browser, and send RTK corrections.
---

# Connections, relay and RTK

How to connect to a vehicle, what happens when the link drops, how to let another ground station
share it, and how to send corrections to an RTK GPS.

## Connect

The connection controls are at the top right on every screen.

![The connection controls before connecting: TCP, 127.0.0.1 and port 5760, with the CONNECT button](./images/connections/not-connected.webp)

1. Pick the kind of link, or a serial port, in the first list.
2. Fill in the baud rate, or the address and port.
3. Press **CONNECT**.

| Pick      | Fill in                     | Use it for                                                      |
| --------- | --------------------------- | --------------------------------------------------------------- |
| **COMx**  | Baud rate (57600 at first)  | A telemetry radio, or an autopilot on USB                       |
| **UDP**   | Port to listen on (14550)   | A vehicle, radio bridge or program that sends to this PC        |
| **UDPCl** | Address and port to send to | A bridge or ground station that waits for you to speak first    |
| **TCP**   | Address and port (5760)     | ArduPilot's simulator, or a bridge that accepts TCP connections |

The list of serial ports is read again each time you open it, so plug the radio in first and then
open the list. A saved port that isn't plugged in is marked **(not found)**.

With **UDP**, MCS can't send anything until it has heard the vehicle: it learns the vehicle's
address from the first packet. If nothing arrives, check that the other end sends to this PC's
address and that Windows Firewall lets MCS receive.

::: tip "That port is already in use"
Only one program at a time can listen on a UDP port or open a COM port. Mission Planner also uses
UDP 14550. Close the other program, or use a different port.
:::

### Connected

![The connection controls while connected: the vehicle list shows 1-FIXED_WING and the button says DISCONNECT](./images/connections/connected.webp)

The link's settings are locked while it is open. **DISCONNECT** closes it. While the vehicle is
armed it asks for a second click; you can change that in **SETTINGS › Confirmations**.

### Pull params on connect

With **Pull params on connect** ticked (the default), MCS reads every parameter from the vehicle
after it connects. If the vehicle is armed, MCS waits until it disarms.

Untick it on a slow radio. Parameters are then read only when you press **Refresh Params** on
VEHICLE. A change to the box counts from the next connection. See [Parameters](/guide/parameters).

## Several vehicles on one link

One connection can carry several vehicles, for example a radio network. Each needs its own MAVLink
system id. The list beside the port shows what is heard on the link as _system id - type_: the vehicles, and other
devices such as an ADS-B receiver, a gimbal or a MAVLink radio.

- **Pick a vehicle** to show it on the HUD and the panels. Clicking a vehicle on the Flight Map does
  the same.
- **Pick another device** to [read and write its parameters](/guide/parameters#another-device-on-the-link). Commands still
  go to the vehicle's autopilot.
- On the map, the selected vehicle is red, the others are yellow, and one that is no longer heard is gray.

::: warning Check which vehicle is selected
Actions go to the selected vehicle. Look at the list before you arm, change the mode or write a mission.
:::

MCS has one connection open at a time.

## When the link drops

- **USB and serial:** when an autopilot reboots or its cable is pulled, the button changes to
  **RECONNECTING**. MCS waits up to a minute for the same COM port to come back and opens it again.
  Click the button to stop waiting. After a minute, press **CONNECT** yourself.
- **UDP and TCP** links aren't reopened. If a TCP link closes, press **CONNECT** again.

To turn this off, untick **SETTINGS › General › Connection › Reconnect automatically after a USB /
serial link drops**.

What the vehicle does when it loses its ground station is set on the vehicle, not in MCS. See
[Outputs, failsafes and battery](/guide/vehicle-setup) and ArduPilot's
[GCS failsafe](https://ardupilot.org/copter/docs/gcs-failsafe.html) page. Closing MCS ends the link too: see
[If MCS closes in flight](/guide/troubleshooting#if-mcs-closes-in-flight).

## This ground station's id

MCS sends with MAVLink system id 255, as Mission Planner does. Change it in **SETTINGS › General ›
This GCS ID** when several ground stations talk to the same vehicle: each needs its own.

ArduPilot takes joystick and RC overrides only from the id in its `SYSID_MYGCS` parameter
([`MAV_GCS_SYSID`](https://ardupilot.org/plane/docs/common-param-name-changes.html) from 4.7).
Once the parameters have been read, the setting tells you whether the two match.

::: warning Don't change the id in flight
A change applies to the open link at once. If the vehicle's parameter doesn't match, it stops
counting MCS's heartbeats and its GCS failsafe can trigger.
:::

## Share the link: GCS Relay

**SETTINGS › GCS Relay** lets another ground station (Mission Planner, QGroundControl, MAVProxy)
connect to MCS instead of the vehicle. It sees everything the vehicle sends. You can also
[open MCS in a browser](#open-mcs-in-a-browser) on another device.

![The GCS Relay page: a TCP server on port 14552 for this PC only, set to Monitor only, with one ground station connected](./images/connections/relay.webp)

1. Add an endpoint with one of the buttons at the bottom.
2. Check its port, **Access** and **Allowed** addresses. **UDP to an address** and **Serial port** start
   off: fill in where they connect, then tick the endpoint's box.
3. Tick **Share the vehicle link with other ground stations**. The endpoint says **Open**.
4. Connect from the other program. The line under the port says how.

| Endpoint              | The other ground station                               |
| --------------------- | ------------------------------------------------------ |
| **UDP server**        | Connects by UDP to this PC (in Mission Planner: UDPCl) |
| **UDP to an address** | Listens on UDP; MCS sends to it                        |
| **TCP server**        | Connects by TCP to this PC                             |
| **Serial port**       | Is on the other end of a serial cable or a radio pair  |
| **Web browser**       | Is MCS itself, in a browser: see below                 |

New servers start at port 14552, clear of Mission Planner's own 14550.

### Open MCS in a browser

A **Web browser** endpoint shows MCS in a browser, on this PC or on a tablet or another computer on your
network. Nothing is installed there.

1. Press **+ Web browser**. It starts with **This PC only (127.0.0.1)** ticked and **Monitor only**.
2. To open it on another device, untick **This PC only (127.0.0.1)**.
3. Tick **Share the vehicle link with other ground stations**.
4. In the browser, open the address in the line under the port. It starts with `https://` on another device
   and with `http://` on this PC.
5. On another device, the browser warns the first time that it doesn't know this PC's certificate. Compare
   the certificate's SHA-256 fingerprint with the **Fingerprint** in MCS. Go on only if they are the same.
6. Type the **Code** shown in MCS.

A browser needs the code once, until the endpoint is opened again. After five wrong codes in a row, MCS makes
a new code and takes none for 30 seconds.

The browser is one more ground station, with its own settings, screens and mission. It has:

- **FLIGHT**, and **MISSION** with **Read** and **Write**;
- the pages of **VEHICLE** that are made of parameters, such as failsafes and tuning. Press **Refresh Params**
  to read them;
- a few pages of **SETTINGS**.

It can't calibrate, test motors, install firmware, or use the joystick, logs or plugins, and it doesn't show
the plan or the logic functions of MCS on the PC. After one side writes a mission or parameters, read them
again on the other. The browser gets its map tiles from the internet itself. The page isn't laid out for phones.

::: warning Don't fly by the browser alone
The page stops when its tab is hidden or the network drops. Keep MCS running on the PC, where you can take over.
:::

### Who may control the vehicle

Each endpoint has its own **Access**:

- **Monitor only** (the default): nothing they send reaches the vehicle. Their commands are refused at once.
- **Full control**: everything they send goes to the vehicle, including arming, modes, missions and parameters.
  MCS asks before it allows this.

MCS keeps its own control either way.

**Answer their parameter and mission reads from MCS** (on by default) gives them what MCS has already
read, without loading the radio again. Read the parameters on VEHICLE first: on a **Monitor only**
endpoint, what MCS hasn't read can't be answered.

The table lists who is connected. **To vehicle** counts messages passed on, **Kept back** those
refused. **Disconnect** also keeps that address out until the endpoint is turned off and on. If the
table warns **same as MCS**, give the other ground station a different system id.

### What it opens on your network

::: warning The relay has no password
A server endpoint listens on all of this PC's network connections. Anyone who can reach the port sees
the vehicle's position and telemetry, and with **Full control** can command it. The traffic isn't
encrypted. Only **Web browser** differs: it asks for its code, and is encrypted when it is open to the
network.

- Tick **This PC only (127.0.0.1)** when the other program or the browser runs on this PC.
- Otherwise type the other PCs' addresses in **Allowed**. Left empty, any address may connect.
- Don't open the port to the internet. Use a VPN.
- Turn sharing off when you no longer need it. The setting is kept: endpoints that were on open again
  the next time MCS starts.
  :::

## RTK / GPS Inject

**SETTINGS › RTK / GPS Inject** sends corrections to an RTK GPS on the vehicle, over the vehicle link.
The vehicle needs an RTK-capable GPS and a 3D fix first. ArduPilot's
[RTK GPS correction](https://ardupilot.org/copter/docs/common-rtk-correction.html) page covers the
vehicle's side.

Corrections go to every vehicle on the link. Untick **Send corrections to the vehicle** to look at a
source without sending anything.

MCS never connects to a source by itself when it starts: press **Connect** each session. If a source
drops, MCS keeps trying to reach it.

### From your own base GPS

![The Base GPS (serial) source: port, baud rate and the option to set up a u-blox base](./images/connections/rtk-base.webp)

1. Put the base antenna where it has a clear view of the sky and won't move.
2. Plug the base into this PC. Under **Source**, pick **Base GPS (serial)**, then its port and baud rate.
3. For a u-blox M8P or F9P, leave **Set up a u-blox base** ticked. MCS then tells it which corrections
   to send and starts a survey-in.
4. Under **Survey-in**, set the **Accuracy** and **Time** to reach: 2 m and 60 s to begin with. Then press **Connect**.
5. Wait for **Position is valid**. Corrections start then.

Survey-in averages the base's position. An error in it moves every position the vehicle reports by
the same amount, so use a tighter accuracy and a longer time when real-world position matters.

To skip the wait next time, type a name and press **Save position**. Back at the same spot, press
**Use** beside it under **Saved base positions**.

::: warning A saved position is for one exact spot
Use it only with the antenna exactly where it was. A base that is moved, but told it hasn't, shifts
the vehicle's position by that distance.
:::

### From an NTRIP caster

An NTRIP caster sends corrections from reference stations over the internet. It works
**Online** and in **Mirrors only**, but not while MCS is **Offline**: see [Online, offline and map data](/guide/online-offline).

![The NTRIP caster source, with a caster's address, port and list of mountpoints](./images/connections/rtk-ntrip.webp)

1. Under **Source**, pick **NTRIP caster**.
2. Type the caster's address, port (usually 2101), user and password. Or put the whole address in
   **Paste** and press Enter.
3. Press **List mountpoints** and **Use** the one you want. Once the vehicle has a position, the
   nearest are first.
4. Press **Connect**.

Streams marked **(network)** need the vehicle's position. Picking one ticks **Send the vehicle's
position to the caster**: the caster then knows where you fly.

::: tip The password isn't protected
MCS talks to casters without encryption. Don't reuse a password that matters.
:::

### From another program: TCP or UDP

- **TCP** connects to a server that streams RTCM 3, such as a base on your network.
- **UDP** listens on a port for RTCM 3 (2102 at first). Tick **This PC only (127.0.0.1)** when the
  sender runs on this PC, so nothing else on the network can feed it corrections.

### Check that it works

**Received** shows the satellite systems, the data rate and each kind of message, and how many were
sent to the vehicle.

![The Received section: GPS, GLONASS, Galileo and BeiDou messages arriving and being sent to the vehicle](./images/connections/rtk-received.webp)

**Vehicle GPS** shows what the vehicle makes of them. The fix should go from **3D** to **RTK Float**,
then **RTK Fixed**. The plot shows how far the reported positions spread.

![The Vehicle GPS section with an RTK Fixed fix, the spread of positions and the fix over the last 5 minutes](./images/connections/rtk-vehicle-gps.webp)
