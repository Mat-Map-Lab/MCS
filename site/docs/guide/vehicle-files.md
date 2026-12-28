---
description: Browse the vehicle's files, see its sensors, manage DroneCAN devices, reach a radio or GPS through the autopilot, and load firmware.
---

# Files, CAN and firmware

The last section of the VEHICLE screen, **HARDWARE & FILES**, has five pages for looking inside the
autopilot: its files, its sensors, the devices on its CAN bus, the devices on its serial ports, and its
firmware.

![The MAVFTP page showing the system reports in the vehicle's @SYS folder](./images/vehicle-files/mavftp.webp)

## MAVFTP: files on the vehicle

**MAVFTP** browses the autopilot's files over the normal connection, so you don't have to take the SD
card out. Double-click a folder to open it, or jump to a usual place with **Go to…**:

| Place          | What is there                             |
| -------------- | ----------------------------------------- |
| `/APM/LOGS`    | Flight logs                               |
| `/APM/scripts` | Lua scripts                               |
| `/APM/terrain` | Terrain data                              |
| `@SYS`         | Reports the autopilot writes about itself |
| `@PARAM`       | The parameters, packed                    |
| `@ROMFS`       | Files built into the firmware             |

The `/APM` folders are on the SD card, so a vehicle without one doesn't have them.

- **⇩ Download…** copies the selected files or folders to your PC.
- **⇧ Upload…** copies files from your PC into the folder shown, and checks each one afterwards. MCS
  asks before it replaces a file.
- **View** shows a file of up to 256 KB as text.
- **CRC32** gives the file's checksum as the vehicle computes it, to compare with a copy.
- **+ New folder**, **Rename** and **Delete** do what they say. A folder can only be deleted when it is
  empty. There is no undo.

Hold Ctrl or Shift to select several. The same commands are in the right-click menu.

![The right-click menu of a file on the vehicle](./images/vehicle-files/mavftp-menu.webp)

Transfers show their speed and time left, and **Cancel** stops them. While the vehicle is armed, MCS
asks before a transfer, because it shares the telemetry link.

::: tip
For flight logs, use **Download via MAVLink…** instead, here or on REVIEW. It is several times faster. See
[Logs and playback](/guide/logs#get-the-onboard-log).
:::

## Hardware ID: which sensors were found

**Hardware ID** lists the compasses, accelerometers, gyros, barometers and airspeed sensors that the
autopilot found when it last started, with the chip and how each is wired. Use it to check that an
external compass was detected, or to tell two sensors apart. The page only reads; nothing here can be
changed.

![The Hardware ID table of a simulated plane, with the chip, protocol, bus and device ID of each sensor](./images/vehicle-files/hardware-id.webp)

Each compass shows its priority. **Copy table** copies the list for a forum post or a spreadsheet. The
page needs the [parameters](/guide/parameters#read-the-parameters) to have been read. It is for
ArduPilot only.

## DroneCAN / UAVCAN: devices on the CAN bus

**DroneCAN / UAVCAN** shows the GPS units, ESCs, airspeed sensors and other devices on the vehicle's CAN
bus. You can change their parameters, update their firmware and watch their messages.

![The DroneCAN / UAVCAN page before connecting, with the choice of connection and the empty list of nodes](./images/vehicle-files/dronecan.webp)

### Connect to the bus

The autopilot's CAN port must be turned on first. ArduPilot's
[CAN bus setup](https://ardupilot.org/copter/docs/common-canbus-setup-advanced.html) page explains the
parameters: for the first port, `CAN_P1_DRIVER` = 1 and `CAN_D1_PROTOCOL` = 1, then a reboot.

1. Connect MCS to the vehicle as usual.
2. Choose how to reach the bus:
   - **MAVLink CAN1** or **MAVLink CAN2**: through the autopilot, over your normal connection. Start
     with this.
   - **SLCAN (serial)**: through a USB CAN adapter, or through the autopilot's own USB port. On the
     autopilot's port, normal telemetry stops until you disconnect.
   - **Multicast CAN1 (SITL)** or **Multicast CAN2 (SITL)**: for a simulator.
3. Press **Connect** on this page. The devices appear as they are heard.

**Node id** is MCS's own number on the bus; choose one that no device uses. Leave **DNA server** off
when an autopilot is on the bus, since it already hands out the numbers.

### Work with a device

- **Nodes** lists each device's name, mode, health, uptime and versions. Double-click one for its
  parameters, or right-click for more.
- **Parameters** reads and edits one device's parameters. **⇪ Write** sends the highlighted changes and
  saves them on the device.
- **Inspector** shows every message on the bus and can graph a value from one.
- **Stats** and **Debug log** help to find wiring faults and see what the devices report.
- **Filter** appears with a MAVLink CAN connection. It limits which messages the autopilot forwards, to
  save bandwidth on a slow link.

Tick **Log** to record the bus to a `.can` file in the logs folder.

### Update a device's firmware

Select the device, then choose **Update from file…**, **Update** (the latest published version) or
**Update beta**. MCS shows what it found, and nothing is sent until you confirm. Tick **Check for
updates** to have MCS look for newer versions of every device on the bus.

::: warning
A device is out of action while it updates or restarts. Update only on the ground, disarmed, with the
propellers off and steady power.
:::

### Use u-center with a CAN GPS

A Here3+ or Here4 GPS can talk to u-center, u-blox's own program, while MCS stays connected.

1. Connect to the bus with **MAVLink CAN1** or **MAVLink CAN2**.
2. Under **Nodes**, right-click the GPS and choose **GPS: u-center tunnel**.
3. In u-center, add a network connection (TCP client) to `127.0.0.1:5792`.

To send RTCM corrections to a CAN GPS from another program, choose **GPS: inject RTCM** instead, and point that
program at `127.0.0.1:5791`.

## Passthrough: reach a radio or GPS through the autopilot

**Passthrough** lets a program on this PC talk to a device wired to one of the autopilot's serial ports,
such as a telemetry radio with the RFD900 tools or a GPS with u-center. You don't have to unplug the
device from the vehicle. It is for ArduPilot only.

::: warning
Work on the ground, disarmed, with the propellers off. MCS is disconnected from the vehicle while the
other program uses the port.
:::

1. Connect MCS to the vehicle with the USB cable, and wait until the parameters are read.
2. In **The device is on**, pick the serial port the device is wired to.
3. Set **Baud rate** to the device's own rate.
4. Leave **Ends after** at 60 s without data, or pick another time. The autopilot ends passthrough by
   itself when the program has been silent for that long.
5. Press **Start passthrough**, then press it again when it asks **Hand the port over?** MCS changes the
   settings it needs and lets the COM port go.
6. When MCS says **Ready**, open the COM port it names in the other program, at the device's own baud
   rate. Don't connect MCS to that port meanwhile.
7. When you are done, close the port in the program and press **Finish**. MCS waits for passthrough to
   end, connects again and puts the settings back.

Many boards have a second USB port. If yours does, you can tick **Use the board's second USB port**, and MCS
stays connected while you work.

| You see                                                        | What to do                                                                                 |
| -------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| The program gets no answer                                     | Passthrough may have ended. Press **Finish** and start again.                              |
| **the autopilot restarts** is set in **Ends after**            | Unplug USB and the battery before you press **Finish**.                                    |
| A note that your ArduPilot version stops reading its USB port  | Be ready to unplug USB and the battery afterwards. **Finish** then puts the settings back. |
| **An earlier passthrough's settings are still on the vehicle** | Press **Put the settings back**.                                                           |

ArduPilot's page on [serial passthrough](https://ardupilot.org/plane/docs/common-serial-passthrough.html)
explains the parameters behind it. For a GPS on the CAN bus, see
[Use u-center with a CAN GPS](#use-u-center-with-a-can-gps).

## Install Firmware

**Install Firmware** loads ArduPilot or PX4 onto a flight controller over its USB cable. MCS checks that
the firmware is made for your board and fits it before it erases anything.

![The Install Firmware page with a plane build for a CubeOrange chosen and nothing started](./images/vehicle-files/firmware.webp)

::: warning
Remove the propellers and work on the bench. Use the USB cable, not a telemetry radio. Keep the board
plugged in and powered until MCS says it is done.
:::

### Load firmware

1. Choose where the firmware comes from:
   - **Published by ArduPilot**: pick the **Vehicle**, **Release** and **Board**. The release can be
     stable, beta, development or one particular stable version. This needs the internet.
   - **From a file**: an ArduPilot `.apj` or a PX4 `.px4` file.
2. If the vehicle is connected, leave **Save the parameters to a file first** ticked. ArduPilot keeps
   its parameters through an update, but a new major version may change some of them.
3. Press **Load firmware**, then press it again to confirm. With no vehicle connected, MCS looks for
   the board: there is no port to choose, and you can plug it in before or after.
4. Wait while it erases, writes, verifies and starts. Then connect to the vehicle again.
5. Go through the [preflight and calibration](/guide/calibration) pages before you fly.

The vehicle must be disarmed. **Cancel** before the erase leaves the old firmware in place.

If loading stops after the erase, the board has no working firmware but isn't lost. It waits in its
bootloader; load the firmware again.

To load firmware without the MCS window, use the command-line tool
[mcs-flash](/guide/command-line#load-firmware-with-mcs-flash).

### Bootloader

The bootloader is the small program that accepts new firmware over USB. Most people never need to touch
it; ArduPilot's page on [updating the bootloader](https://ardupilot.org/copter/docs/common-bootloader-update.html)
says when it is worth it.

- **Update bootloader** makes the connected ArduPilot replace its own. The vehicle must be disarmed.
- **Install bootloader** is for a board with none, or a damaged one. Hold the board's BOOT button while
  you plug in the USB cable, choose the board, and press it. MCS reads the bootloader back to check it.
  Afterwards, unplug the board, plug it in without holding BOOT, and use **Load firmware**.

::: warning
Don't cut the power while the bootloader is being updated. A board that loses it no longer accepts
firmware until you install a bootloader the second way.
:::
