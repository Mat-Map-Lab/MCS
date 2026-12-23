---
description: Graph any telemetry value live, compare gyros and accelerometers, check vibration, the mission's height above ground, and link quality.
---

# Graphs and link quality

MCS can graph almost anything the vehicle sends while you fly, and show how well the telemetry link is
doing. For graphs of a recorded flight, see [Logs and playback](/guide/logs).

![Data Graph with airspeed and target airspeed on one graph and throttle on another below it](./images/graphs/data-graph.webp)

| Panel                | Use it to see                                                                   |
| -------------------- | ------------------------------------------------------------------------------- |
| **Data Graph**       | Any values you pick, live                                                       |
| **Gyro / Accel**     | Whether the vehicle's inertial sensors (IMUs) agree                             |
| **Vibration (m/s²)** | Vibration levels and clipping                                                   |
| **Mission Graph**    | The mission's height above the ground, climb angles and more, before you fly it |
| **Link Stats**       | Lost packets, dropouts and radio signal                                         |

## Open a graph panel

FLIGHT already has **Data Graph** and **Gyro / Accel** tabs, and MISSION has a **Mission Graph**. If a tab
doesn't fit, it is in the list at the end of the tab bar. To add a panel to any screen:

1. Press **▾** at the right end of a window's tab bar.
2. Click the panel under **Add panel here**.

![The add-panel menu, with every panel listed by the screen it comes from](./images/graphs/add-panel.webp)

You can have several copies of **Data Graph**, **Mission Graph** and **Link Stats**, each with its own settings.
Graphs are easier to read in a large window: drag the tab somewhere roomier, or use **Pop out** to put it on
another monitor. If you can't add or move panels, the screens are locked. See
[Screens, panels and windows](/guide/layout).

## Data Graph

### Pick what to graph

The quickest way is **Sets…**, which replaces the graph with a ready-made group such as **Roll and demanded
roll**, **Altitude and target** or **Battery sag: voltage, current, throttle**.

To pick values yourself:

1. Press **＋ Values**.
2. Type part of a name in **Find a source…**.
3. Click a value to add it, and click it again to remove it.
4. Press **Done**.

![The value picker with "roll" typed, and Roll and Demanded roll chosen](./images/graphs/values.webp)

One panel holds up to 8 values. Those with the same unit share a graph; other units get their own graph on
the same time scale. The **✕** beside a name removes it, and **Clear** removes them all.

If a Lua script sends a value by name, type that name exactly in **Named value…** and press **Use**.

### Read it

- Time runs from left to right, with now at the right edge. The numbers above each graph are the latest values.
- Point at a graph to read every value at that moment.
- **Pause** holds the graph still. Recording goes on behind it.
- The time menu goes from 10 seconds to 10 minutes. The last 10 minutes are kept.
- The vertical scale fits itself to the data. A line that looks wild may be moving very little, so read the
  numbers at the side.

If a value has no line, the note under the graph says why, for example that the vehicle hasn't sent it.

### Get more detail

The menu that reads **Vehicle's rate** sets how often the vehicle sends the values on the graph, from 5 to
50 times a second. Its own rate is slow, which is fine for altitude or battery but hides fast movement.

Use 25 or 50 Hz over USB or Wi-Fi. A telemetry radio may not keep up: if
[Link Stats](#link-stats) starts to show losses, go back to **Vehicle's rate**. The vehicle's own rate returns
when you hide or close the graph.

PID values need one more step, because ArduPilot sends them only for loops you turn on. When you graph one,
tick its loop under **Stream**. That changes the parameter `GCS_PID_MASK` on the vehicle, and **Restore** puts
the old value back. See [Tuning](/guide/tuning).

## Gyro / Accel

Many autopilots carry two or three IMUs. This panel draws each one's gyro and accelerometer on the same
graphs, so one that drifts or reads wrong stands out.

![Gyro / Accel: six graphs, one per axis, with the readings of three IMUs on top of each other](./images/graphs/gyro-accel.webp)

Healthy sensors lie almost on top of each other. Look for a line that sits apart from the others, wanders away
or is much noisier.

| Control             | What it does                                                                                                                                                        |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Readings**        | What each sensor measures.                                                                                                                                          |
| **Differences**     | How far apart they are. A slow drift shows best here.                                                                                                               |
| **ArduPilot check** | Ticked: compares them as ArduPilot's pre-arm check does, and shows each difference beside its limit. Unticked: compares 5-second averages, which hide short spikes. |

With **ArduPilot check** ticked, the line at the top says **Gyros consistent** or **Gyros inconsistent**, and the
same for **Accels**. The limits are 5 °/s for gyros, and the parameter `ARMING_ACCTHRESH` for accelerometers
(three times that for IMU 3). After a disagreement, the sensors must agree for 10 seconds before the check passes.

::: tip A line at exactly 0.00
On a board with two IMUs and three compasses, IMU 3 can show 0.00 on every axis, and **Accels inconsistent** with
it. That is a sensor that isn't there, not a fault. Compare 1 and 2, and trust the vehicle's own
[pre-arm messages](/guide/safety).
:::

If the vehicle itself reports inconsistent sensors, let the autopilot warm up, then reboot it and keep it still.
For accelerometers, also calibrate again: see [Preflight and calibration](/guide/calibration). ArduPilot's page on
[pre-arm checks](https://ardupilot.org/copter/docs/common-prearm-safety-checks.html) says what to do if the message
stays.

## Vibration

Click **VIBE** on the HUD, or add the **Vibration (m/s²)** panel.

![Vibration panel: bars for X, Y and Z with marks at 30 and 60, and clipping counts for each IMU](./images/graphs/vibration.webp)

| Reading      | Meaning                                                                                                                                         |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Below 30     | Good.                                                                                                                                           |
| 30 to 60     | May cause trouble. Look for the source.                                                                                                         |
| Above 60     | A problem: position and altitude hold are likely to suffer.                                                                                     |
| **Clipping** | How often each accelerometer hit the end of its range since the vehicle started. It should stay at 0. **+N in 10 s** means it is happening now. |

Vibration only means something with the motors running, so check it in a hover or in cruise. To watch it over a
flight, choose the **Vibration** set in a Data Graph. ArduPilot's page on
[measuring vibration](https://ardupilot.org/copter/docs/common-measuring-vibration.html) explains the numbers.

::: warning
If vibration is above 60 or clipping keeps rising in flight, land. The autopilot can misjudge its climb rate,
and a copter can climb away at full throttle ([ArduPilot's explanation](https://ardupilot.org/copter/docs/vibration-failsafe.html)). Check the propellers, motors and the autopilot's mounting before you fly again.
:::

## Mission Graph

This one graphs the plan, not the flight. Use it before you press **Write**.

![Mission Graph showing the planned altitude above the terrain, with a dashed clearance line](./images/graphs/mission-graph.webp)

| Graph                         | What to look for                                                          |
| ----------------------------- | ------------------------------------------------------------------------- |
| **Height above terrain**      | Anything near or below the dashed **Clearance** line.                     |
| **Altitude and terrain**      | The same, as a side view: the flight path over the ground.                |
| **Climb / descent angle**     | Legs steeper than the plane's limits, shown once its parameters are read. |
| **Distance from home**        | Legs beyond your radio or visual range.                                   |
| **Elevation angle from home** | Where a ground antenna has to point.                                      |
| **Turn at each waypoint**     | Sharp turns, which a plane flies wide.                                    |

The numbers along the top are waypoints. Point at the graph to read it and light up that leg on the Mission Map,
or click to select the nearest waypoint. The clearance distance is 30 m unless you change it in SETTINGS >
**General**.

::: warning
The graph uses stored terrain data and draws the planned path. Trees, buildings, towers and wires can be missing
from it, and the vehicle won't follow the line exactly. Leave a margin.
:::

## Link Stats

**Link Stats** tells you whether you can trust the telemetry link.

![Link Stats: a good link at 100 percent, download and upload figures, the quality graph and the list of senders](./images/graphs/link-stats.webp)

The top line sums it up:

| It says                 | Meaning                                                   |
| ----------------------- | --------------------------------------------------------- |
| **Good link**           | 95% or more of the packets arrived in the last 3 seconds. |
| **Losing some packets** | 80 to 95%.                                                |
| **Losing many packets** | Below 80%.                                                |
| **No packets for … s**  | Nothing for 3 seconds or more.                            |

Below it are the totals. **Max gap** is the longest wait for a packet, and shows a short dropout that the
percentage hides. **Reset** starts the count again: press it just before a range check.

Pick a graph, over 1, 5 or 10 minutes:

- **Quality**: the percentage received each second, with lost packets in red.
- **Throughput**: bytes received and sent each second.
- **Gaps**: the longest wait each second. Dropouts show as spikes.
- **Signal**: how far the signal is above the noise, at the ground and at the vehicle.

**Signal** and the **Radio** figures appear only with a telemetry radio that reports them. **Fade margin** turns
to a warning below 10 dB. **TX buffer** turns to a warning below 50%: the radio is being asked to send more than
it can, so lower the message rates.

**Compact** keeps only the main numbers, for a small window. To set up the link itself, see
[Connections, relay and RTK](/guide/connections).
