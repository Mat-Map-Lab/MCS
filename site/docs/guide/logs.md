---
description: Open a flight log on REVIEW to graph it, see it on a map and play it back.
---

# Logs and playback

The REVIEW screen opens a recorded flight: graph any value, follow the track on a map, read the
vehicle's messages, and play the flight back as if it were live. Nothing is sent to any vehicle.

![REVIEW with a log open: altitude and speed graphed, the flight path on the map, and the log's messages](./images/logs/overview.webp)

## The two kinds of log

|                | Telemetry log (`.tlog`)                    | Onboard log (`.bin` or `.ulg`)              |
| -------------- | ------------------------------------------ | ------------------------------------------- |
| Recorded by    | MCS, on your PC                            | The autopilot, on its SD card or memory     |
| Holds          | What came over the radio link              | Everything the autopilot logs, at full rate |
| Best for       | A quick look, or when the aircraft is lost | Tuning and finding out what went wrong      |
| How you get it | It is already on your PC                   | Download it from the vehicle                |

ArduPilot writes its onboard logs as `.bin` files, PX4 as `.ulg` files. MCS opens both, and `.tlog` files
that Mission Planner recorded.

## Where telemetry logs are kept

MCS records every connection by itself, in `Documents\MCS\logs`. Each connection gets its own file, named
by the date and time it started. When you disconnect, the file moves to a folder for the vehicle's type
and system ID, such as `FIXED_WING\1`. If no vehicle was heard, no file is kept. If you close MCS while connected, the
file stays in the `logs` folder itself.

To change the folder or turn recording off, open SETTINGS > **General** > **Telemetry logs**. A change
applies from the next connection. **Logs folder** on REVIEW opens the folder.

The log of what MCS itself did is something else: see [MCS's own log](/guide/troubleshooting#mcs-s-own-log).

## Get the onboard log

ArduPilot normally starts an onboard log when you first arm. ArduPilot's page on
[onboard logs](https://ardupilot.org/copter/docs/common-downloading-and-analyzing-data-logs-in-mission-planner.html)
explains the parameters that control what is logged and when. For PX4, see its page on
[logging](https://docs.px4.io/main/en/dev_log/logging.html).

1. Connect to the vehicle and disarm it. It sends logs only while disarmed. USB is much faster than a
   telemetry radio.
2. On REVIEW, press **Download via MAVLink…**. The newest log is at the top. The same button is under
   **LOG** in the top bar and on VEHICLE > **MAVFTP**.
3. Tick the logs you want and press **Download**. You can close the window while it works.
4. Press **Review** beside a finished log to open it, or **Show file** to find it on your PC.

![The window for downloading logs from the vehicle, with one log saved](./images/logs/download.webp)

Downloaded logs go into the same folder as the vehicle's telemetry logs. You can also copy the
`.bin` or `.ulg` from the SD card yourself.

## Open a log

Press **Open log…** on REVIEW, or use **LOG** in the top bar on any screen. **LOG** also lists recent
logs, shows the open log's details and closes it. One log is open at a time, and every log panel shows
the same one.

You can open a log to graph it while a vehicle is connected. To play it back, disconnect first.

## Graph a flight

1. In **Log Graph**, search the field list. Names, units and descriptions all work: try `altitude` or
   `GPS.Spd`. **Fields** shows or hides the list. A PX4 log has PX4's own names, such as
   `vehicle_local_position`, without units; PX4's [message list](https://docs.px4.io/main/en/msg_docs/)
   explains them.
2. Click a field to plot it on the left axis. Right-click it for the right axis, which suits values of a
   different size, such as speed beside altitude.
3. Point at the graph to read the values at that moment. The map and the messages follow.

The shaded background shows the flight mode. **Waypoints** and **Messages** turn their marks on the graph
on or off, and **▾** picks which levels of messages it marks. In the legend, click **L** or **R** to move a line to the other axis, or **✕** to
remove it.

| To                 | Do this                                     |
| ------------------ | ------------------------------------------- |
| Zoom               | Turn the mouse wheel, or press **Zoom out** |
| Move along the log | Hold Shift and drag                         |
| Select a stretch   | Drag                                        |
| See the whole log  | Double-click, or press **All**              |

With a stretch selected, **Zoom to selection** shows only that part. **Fit line** gives each value's
minimum, maximum, mean and slope over it: a quick way to measure a climb rate or how fast the battery
went down.

![A selected stretch of the graph with a line fitted, and a table with the minimum, maximum, mean and slope](./images/logs/fit.webp)

## See it on the map

**Log Map** draws the track from each GPS and the position the autopilot itself estimated, along with
the mission. A PX4 log doesn't hold the mission, only when each of its waypoints was reached. Point at a track to see that moment on the graph, or click it to stay there.

Turn single tracks off under **Layers** > **Log tracks**. Below them, **On this map** has a switch each for
the mission, its waypoints, terrain warnings, messages and their levels, bookmarks and your overlay files.

You can open several Log Maps and Log Graphs, for example to look at two sets of fields. Each has its own
switches, fields and stretch of time. They all show the same log, and pointing at a moment on one shows it
on the others.

![The Log Map: the flown track in blue beside the yellow mission line, a circle flown round waypoint 4, and a numbered bookmark](./images/logs/map.webp)

## Read the messages

**Log Messages** lists what the vehicle reported. Filter by words or by level, and click a message to go
to its moment.

A `.bin` log doesn't record how serious each text message was (a `.ulg` does). If MCS finds the telemetry log of the
same flight, it offers a **Link** button: press it, and the messages get their levels. **Link a .tlog…**
or **Other .tlog…** lets you choose the file yourself.

## Check the parameters

**Log Parameters** shows the values the vehicle flew with. It isn't on REVIEW at first; add it from a
panel group's **▾** menu (see [Screens, panels and windows](/guide/layout)). Tick **Not default or
changed in flight** to see only what was set up differently, and what was changed during the flight.

## Play a flight back

**Log Playback** replays the log to the whole of MCS. The HUD, maps and other panels show the flight as
it was, so you can switch to FLIGHT and watch it there. A log opened on REVIEW is loaded paused; press
**▶ Play**.

While a log plays, the button at the top right says **DISCONNECT**, as it would with a vehicle. A log that is
only open leaves it at **CONNECT**: you can connect to a vehicle, and the log stays open to review.

![Log Playback while a flight plays, with its buttons, position slider and bookmarks](./images/logs/playback.webp)

- **Speed** goes from 0.25× to 50×.
- Drag the slider, or click the graph, to jump to another moment. **⟲ 10 s** goes back ten seconds.
- **Pause logic functions** is on by default, so your [logic functions](/guide/logic) don't react to the
  recording. No commands are sent to a vehicle even if you turn it off.
- **Smooth playback** makes the HUD glide between the recorded values. Untick it to see each value as it was
  logged.
- **■ Stop** ends playback, as **DISCONNECT** does.

Playback uses MCS's connection, so it can't run while a vehicle is connected.

## Bookmark a moment

Right-click the graph or a track on the map and choose **Add bookmark here**, or press **+ Bookmark**
during playback. On the map you can also use the **Bookmark** tool: click it, then click the track. Bookmarks appear as numbers on the graph, the map and the slider; click one in
**Log Playback** to play from there. **Play from here**, in the same right-click menu, does it without a
bookmark.

Bookmarks last only while the log is open or playing. Write down the times you want to keep.
