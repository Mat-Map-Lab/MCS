---
description: Read the HUD, choose the Quick values, follow messages, and see why the vehicle won't arm.
---

# FLIGHT screen

FLIGHT is the screen to have open while the vehicle flies. It answers three questions: what is the vehicle doing, is it healthy, and what did it just say?

![A plane circling in Loiter: the HUD banked, Quick readouts below it, and the aircraft and its track on the map](./images/flight/overview.webp)

The HUD is at the top left. Under it are tabs, the first four being **Quick**, **Actions**, **Messages** and **Status**. When they don't all fit, use the arrows on the tab bar to reach the rest. The map fills the right side, with a **Parameters** tab behind it. To send commands, see [Actions and modes](/guide/actions). For the map, see [Maps and layers](/guide/maps).

To fly with a gamepad or joystick on this PC, see [Joystick](/guide/joystick).

## Read the HUD

![The HUD in a right bank: heading at the top, speed on the left, altitude on the right, status boxes at the bottom](./images/flight/hud.webp)

| Where                 | What it shows                                                                                                                     |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Top                   | Heading, on a compass strip                                                                                                       |
| Center                | Horizon, pitch and bank angle. The small red circle with wings is where the vehicle is really going, with wind and climb included |
| Left tape             | Airspeed on planes, ground speed on other vehicles. Colors along its edge mark a plane's airspeed limits                          |
| Right tape            | Altitude above home, unless you chose another. The thin bar beside it is climb or descent, up to 5 m/s                            |
| Green marks on a tape | The speed or altitude the autopilot is flying to                                                                                  |
| **AS** / **GS**       | Airspeed and ground speed                                                                                                         |
| Bottom left           | Battery voltage, current and percent left. Turns red under 20%                                                                    |
| Bottom right          | Flight mode; distance to the current waypoint and its number (`92m>1`); GPS fix and satellites                                    |
| Top right             | Link quality, the radio's signal strength if it reports it, and the time                                                          |
| **AOA** gauge         | Angle of attack, when the vehicle sends it                                                                                        |

The unit is always written under each tape's number. Change units from **⚙ > Units…** To move, hide or add HUD items, see [HUD](/guide/hud).

### Colors and warnings

| On the HUD                                        | Meaning                                                                                                                    |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| **NO VEHICLE**                                    | Not connected                                                                                                              |
| **LINK LOST**, with a count of seconds            | Nothing heard from the vehicle for more than 3 seconds. All numbers on the screen are old                                  |
| **DISARMED**                                      | The motors can't run. **ARMED** shows for 5 seconds after arming                                                           |
| **Ready to Arm** / **Not Ready to Arm**           | The autopilot's pre-arm checks pass or fail. Hidden while armed                                                            |
| **EKF**, **VIBE** green, yellow or red            | Health of the position estimate, and vibration. Gray: nothing received yet                                                 |
| **AIR**, **SYN**, **NO SRC** (ArduPlane)          | The airspeed the autopilot uses: its sensor, an estimate, or none. Yellow **SYN**: a sensor is fitted but isn't being used |
| **NO GPS**, **NO FIX** or **2D FIX** in a red box | No usable position                                                                                                         |
| Text above the status boxes                       | The vehicle's latest message, for 8 seconds. Yellow is a warning, red an error                                             |

::: warning LINK LOST is not a landing
The vehicle keeps flying when the link drops. What it does next depends on the failsafes you set on it, so set and test them before you fly. See [Outputs, failsafes and battery](/guide/vehicle-setup). The same goes for when [MCS closes in flight](/guide/troubleshooting#if-mcs-closes-in-flight).
:::

## Why won't it arm?

Click **Not Ready to Arm** on the HUD. The **Pre-arm checks** panel opens as a tab and lists what the autopilot reports.

![Not Ready to Arm on the HUD, and the Pre-arm checks panel below it naming the hardware safety switch](./images/flight/prearm.webp)

1. Read the reasons. While the panel is open, MCS asks the autopilot to check again every 5 seconds. **Re-check** asks at once.
2. If a line has a **Fix ›** button, it opens the VEHICLE page where that is set up.
3. Some reasons clear by themselves, such as waiting for GPS. A line disappears about 15 seconds after the autopilot stops reporting it.

When everything passes, the panel says **All pre-arm checks pass.** ArduPilot explains each message in [Pre-arm safety checks](https://ardupilot.org/copter/docs/common-prearm-safety-checks.html).

::: warning
Fix the cause instead of turning the checks off or using **Force**. ArduPilot's advice is to disable checks for bench tests only.
:::

## EKF and vibration

Click **EKF** or **VIBE** on the HUD to see the numbers behind the color.

![The EKF status panel: five bars, all low, and a list of what the estimator provides](./images/flight/ekf.webp)

**EKF status** shows how well each sensor agrees with the autopilot's estimate of its own movement. Low is good. The HUD box takes the color of the worst bar: green below 0.5, yellow up to 0.8, red above. Under the bars, check marks show what the estimate provides now, such as horizontal position.

![The Vibration panel: X, Y and Z bars and the clipping count of each IMU](./images/flight/vibration.webp)

**Vibration (m/s²)** is green below 30, yellow up to 60 and red above. **Clipping** counts how often an accelerometer went past its range since the vehicle started. It should stay at 0. **+N in 10 s** beside a count means it is happening now. ArduPilot's page on [measuring vibration](https://ardupilot.org/copter/docs/common-measuring-vibration.html) explains the limits.

## Choose the Quick values

**Quick** shows a few values in large numbers, readable from a distance.

![The Quick tab being edited: each box has a list to choose its value](./images/flight/quick-edit.webp)

1. Click the pencil at the top left of the tab.
2. Pick a value in each box's list.
3. Click the pencil again.

**Reset readouts** brings back the usual choices. Right-click the tab for more:

- **Set view count…** sets the number of columns (up to 6) and rows (up to 12).
- **Text size…** goes from 50% to 200%.
- **Change color…** is there when you right-click one of the boxes.

## Messages

**Messages** lists what the vehicle says and what MCS did, newest first.

![The Messages tab after a takeoff: commands sent, the vehicle's answers, and its own messages](./images/flight/messages.webp)

- **SYS1** marks a message from vehicle 1. **GCS** marks one from MCS.
- **Sent: …** means the command left MCS, not that the vehicle obeyed. Look for its answer, such as `DO_SET_MODE: ACCEPTED` or `FAILED`.
- **Show** hides the less important ones, down to **Errors only**.
- **Clear** empties the list on the screen.
- Right-click a message for **Copy message** or **Copy all messages**.

MCS can also read alerts out loud, such as a mode change or a low battery. This is off to begin with: turn it on under **Spoken alerts** in **SETTINGS > General**.

## Status

**Status** lists every value MCS has from the vehicle, with its unit. Scroll down for the rest. `--` means that the vehicle hasn't sent it.

![The Status tab: two columns of telemetry values with their units](./images/flight/status.webp)

To see how a value changes over time, use **Data Graph**. See [Graphs and link quality](/guide/graphs).

## More than one vehicle

MCS shows every vehicle on the link on the map. The HUD, the tabs and the commands follow the one you selected.

- Select a vehicle in the list in the top bar, or click its icon on the map.
- The selected vehicle is red. The others are yellow. One that MCS no longer hears is gray.
- Each needs its own system ID, the number at the start of its name in the list.

::: warning Check which vehicle is selected
**Arm**, mode buttons and every other command go to the selected vehicle. Look at the list before you click.
:::
