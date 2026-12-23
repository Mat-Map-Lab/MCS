---
description: Browse the vehicle's files, see its sensors, manage DroneCAN devices and load firmware.
---

# Files, CAN and firmware

The last section of the VEHICLE screen, **HARDWARE & FILES**, has four pages for looking inside the
autopilot: its files, its sensors, the devices on its CAN bus, and its firmware.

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
For flight logs, use **Download via MAVLink…** on REVIEW instead. It is several times faster. See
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

### Update a device's firmware

Select the device, then choose **Update from file…**, **Update** (the latest published version) or
**Update beta**. MCS shows what it found, and nothing is sent until you confirm. Tick **Check for
updates** to have MCS look for newer versions of every device on the bus.

::: warning
A device is out of action while it updates or restarts. Update only on the ground, disarmed, with the
propellers off and steady power.
:::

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
