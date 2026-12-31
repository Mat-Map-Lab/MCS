---
description: Convert mission files and load firmware from a terminal, and start MCS with a file, a connection or a screen.
---

# Command line

You don't need any of this to fly. It helps when you have many files to convert, want to load firmware without
opening MCS, or want a shortcut that connects at once.

## Open a terminal in the right folder

MCS comes with its command-line tools, in the `bin` folder inside the program's folder.

1. Open MCS's folder. For an installed MCS, right-click its desktop shortcut and choose **Open file location**. For the
   portable version, it is the folder you unzipped.
2. Open the `bin` folder in it.
3. Type `powershell` in File Explorer's address bar and press Enter.

On Linux, the tools are in `/usr/lib/MCS/bin`. Leave out the `.\` in the examples and give the whole path, such as
`/usr/lib/MCS/bin/mcs-convert`.

Each tool lists everything it can do with `--help`.

## Convert missions with mcs-convert

Name the file you have, then the file you want. The endings say which formats they are:

```powershell
.\mcs-convert C:\Plans\field.plan C:\Plans\field.mission
```

| Format                                             | Read            | Written                                                                                    |
| -------------------------------------------------- | --------------- | ------------------------------------------------------------------------------------------ |
| `.mission` (MCS)                                   | Yes             | Yes, with everything in it                                                                 |
| `.plan` (QGroundControl)                           | Yes             | Yes. Add `--vehicle copter`, `rover` or `sub` if it isn't for a plane, and `--px4` for PX4 |
| `.waypoints`, `.fence`, `.rally` (Mission Planner) | Yes             | Yes, one list in each file. Add `--split` to write all three                               |
| `.kml` (Google Earth)                              | Yes, `.kmz` too | Yes                                                                                        |
| `.geojson` (GIS programs)                          | Yes             | Yes                                                                                        |
| `.shp`, `.zip` (GIS programs)                      | Yes             | No                                                                                         |
| `.gpx` (GPS receivers)                             | Yes             | No                                                                                         |
| `.bin`, `.log`, `.tlog` (flight logs)              | Yes             | No                                                                                         |

So you can also get the mission out of a flight log:

```powershell
.\mcs-convert C:\Logs\00000042.BIN C:\Plans\flown.mission
```

- From an onboard log, you get the mission as the vehicle stored it. A telemetry log only has one if a mission was read
  or written while it was recorded.
- A KML, GPX, GeoJSON or shapefile comes in as an [overlay](/guide/overlays), not as a mission. Add `--kml-as inclusion` or
  `--kml-as exclusion` to make its areas a fence. GeoJSON and shapefiles must be in WGS 84, and a `.shp` needs its `.prj`
  beside it: see [Areas from a GIS program](/guide/surveys#areas-from-a-gis-program).
- `mcs-convert` warns you when the new format can't hold something. With `--strict`, it stops instead and writes nothing.
- It doesn't replace a file that is there, unless you add `--force`.
- `.\mcs-convert info <file>` says what is in a file.

To convert every `.plan` file in a folder:

```powershell
Get-ChildItem C:\Plans\*.plan | ForEach-Object { .\mcs-convert $_.FullName ([IO.Path]::ChangeExtension($_.FullName, "mission")) }
```

Open the result in MCS and [check it](/guide/missions#check-the-mission-before-you-fly) before you fly it.

## Load firmware with mcs-flash

**Install Firmware** on the VEHICLE screen is [easier](/guide/vehicle-files#install-firmware): it finds the firmware, saves
your parameters and restarts the board for you. `mcs-flash` does none of that, but it needs no MCS window and never goes
online.

::: warning
Remove the propellers and unplug the flight battery. Use the USB cable, not a telemetry radio. Keep the board plugged in
until `mcs-flash` says **Done**.
:::

1. Get the firmware file for your board: an ArduPilot `.apj` or a PX4 `.px4` file.
2. If the board has working firmware, save its parameters to a [file](/guide/parameters#save-and-load-files). Then press
   **DISCONNECT** in MCS, so it doesn't take the port back, and unplug the board.
3. Start the tool with the file:

   ```powershell
   .\mcs-flash C:\Firmware\arducopter.apj
   ```

4. When it says **Plug in the board now**, plug in the USB cable. You have 60 seconds.
5. Wait for **Done**. Then connect to the vehicle in MCS, and go through the
   [preflight and calibration](/guide/calibration) pages before you fly.

It writes nothing if the file is for another board or doesn't fit. If it stops after the erase, the board waits in its
bootloader: run the same command again.

## Start MCS with a file or a connection

Add these after `mcs.exe`, or after `mcs-gcs` on Linux:

| Add                                   | MCS starts with                                                                                                  |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `C:\Plans\field.mission`              | This mission open. It must come first. Add `--screen mission` to see it. `.waypoints` and `.plan` files work too |
| `C:\Logs\00000042.BIN`                | This log open. Add `--screen review` to see it. `.ulg` and `.tlog` files work too                                |
| `--connect serial:COM5:57600`         | A connection to a serial port, with its baud rate                                                                |
| `--connect udp:14550`                 | A connection that listens on this UDP port, for programs on this PC only                                         |
| `--connect udp:14550 --lan`           | The same, also for vehicles on your network                                                                      |
| `--connect udpout:192.168.1.10:14550` | A connection that sends first, to this address                                                                   |
| `--connect tcp:127.0.0.1:5760`        | A connection to a TCP server, such as a simulator                                                                |
| `--screen flight`                     | This screen. Or `mission`, `review`, `vehicle`, `simulate`, `settings`                                           |

The mission you name takes the place of the one MCS kept from the last run. If that one has unsaved changes, MCS asks
first; **Cancel** keeps it. Double-clicking a `.mission` file does the same.

### Make a shortcut that connects

1. Copy MCS's desktop shortcut, and give the copy a name.
2. Right-click it, and choose **Properties**.
3. At the end of **Target**, after the closing quotation mark if there is one, type a space and what to add:

   ```text
   --connect serial:COM5:57600 --screen flight
   ```

4. Press **OK**.

MCS connects as soon as it starts. If the radio gets another COM port, change the shortcut.
