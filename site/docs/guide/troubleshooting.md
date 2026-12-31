---
description: Find help by what you see, know what to do when part of MCS stops in flight, find MCS's log and report a bug.
---

# Troubleshooting

::: warning In the air? Fly first
If you doubt what the screen shows, or fly with MCS's joystick, take over with the RC transmitter. Another ground
station works too. Look for the cause after you land.
:::

## Find it by what you see

### Connection

| What you see                                         | Where to look                                                                                                                                            |
| ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| An error, or no vehicle, after you press **CONNECT** | [When it doesn't connect](/guide/getting-started#when-it-doesn-t-connect)                                                                                |
| No vehicle over USB, and the board has two COM ports | [Try the other port](#a-board-with-two-com-ports)                                                                                                        |
| No vehicle over a telemetry radio                    | [Check that the radios are linked](#a-telemetry-radio-that-stays-silent)                                                                                 |
| **LINK LOST** or **RECONNECTING**                    | [When the link drops](/guide/connections#when-the-link-drops)                                                                                            |
| A command does nothing                               | Check [which vehicle is selected](/guide/connections#several-vehicles-on-one-link), then read the vehicle's answer in [Messages](/guide/flight#messages) |

### Vehicle and mission

| What you see                      | Where to look                                                                                                              |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| **Not Ready to Arm**              | [Why won't it arm?](/guide/flight#why-won-t-it-arm)                                                                        |
| **EKF** or **VIBE** yellow or red | [EKF and vibration](/guide/flight#ekf-and-vibration)                                                                       |
| A calibration fails               | [Calibration](/guide/calibration)                                                                                          |
| **Write commands failed: …**      | Don't fly the mission. See [If a write fails](/guide/missions#if-a-write-fails)                                            |

### MCS

| What you see                                 | Where to look                                                                                                       |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| A message that something **stopped working** | [When part of MCS stops working](#when-part-of-mcs-stops-working)                                                   |
| The window closed and opened again           | [When the window fails](#when-the-window-fails)                                                                     |
| **MCS recovery page**                        | [The MCS recovery page](#the-mcs-recovery-page)                                                                     |
| MCS closed by itself                         | [If MCS closes in flight](#if-mcs-closes-in-flight)                                                                 |
| The map is empty or blurry                   | [Map data without a connection](/guide/maps#map-data-without-a-connection). The portable version starts **Offline** |
| No video                                     | [If there is no picture](/guide/video#if-there-is-no-picture)                                                       |
| The simulator doesn't start                  | [If it doesn't start](/guide/simulator#if-it-doesn-t-start)                                                         |
| A panel or screen is gone                    | [Reset](/guide/layout#reset) the layout                                                                             |
| Something else                               | [Look in MCS's log](#mcs-s-own-log), or [report a bug](#report-a-bug)                                               |

### A board with two COM ports

Some autopilots show two COM ports on one USB cable: one for MAVLink, one for the CAN bus (SLCAN). If MCS hears
nothing on one, press **DISCONNECT**, pick the other and press **CONNECT**. ArduPilot explains it under
[Troubleshooting Composite Connections](https://ardupilot.org/copter/docs/common-connect-mission-planner-autopilot.html#troubleshooting-composite-connections).

### A telemetry radio that stays silent

The two radios must find each other before MCS can hear the vehicle. On a
[SiK radio](https://ardupilot.org/copter/docs/common-sik-telemetry-radio.html), a green light that blinks means it is
still searching. Solid green means the two are linked.

- **Not linked:** check that both have power, and that [their settings match](https://ardupilot.org/copter/docs/common-3dr-radio-advanced-configuration-and-technical-information.html),
  such as the Net ID. MCS has no page for a radio's own settings. Use the maker's program, or
  [Mission Planner](https://ardupilot.org/copter/docs/common-configuring-a-telemetry-radio-using-mission-planner.html)
  for a SiK radio.
- **Linked, but still no vehicle:** check the baud rate in MCS, and the wiring between the radio and the autopilot.

To see whether anything arrives, open the [MAVLink Inspector](#see-what-arrives-from-the-vehicle).

## When part of MCS stops working

When one part of MCS fails, MCS catches it. The rest keeps running, and so does the link to the vehicle. MCS starts
the part again at once, then after 2 and 5 seconds. If it still fails, MCS leaves it off.

| Message                                                     | What to do                                                                                                   |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **… stopped working and was started again.**                | If you had just clicked something there, check on the vehicle whether it was done. MCS doesn't do it again   |
| **… keeps failing and is off.**, in a panel or page         | Press **Start again**, or use another panel                                                                  |
| **… stopped working and is off.**, in a red line at the top | Read what the line says still works. The part comes back when you restart MCS. **Hide** closes only the line |
| **The layout of the … screen stopped working …**            | Use another screen. **RESET SCREENS** may bring it back                                                      |
| **The top bar stopped working …**                           | A plain bar takes its place, with the screens, the connection, and a button to the Actions panel             |

::: danger "What the panels show of the vehicle is OLD"
With this line, the HUD, the map and the other panels no longer follow the vehicle. Don't fly by them, and don't send
commands from them. Take over with the RC transmitter or another ground station. Then restart MCS.
:::

Before you restart MCS in flight, read [If MCS closes in flight](#if-mcs-closes-in-flight). Afterward, please
[report it](#report-a-bug).

## When the window fails

Sometimes the whole window fails, for example when the graphics driver stops. MCS then closes the window and opens a
new one, at once the first time, then after 2 and 5 seconds. Everything else goes on without the window:

- the link to the vehicle, and the telemetry log
- the [joystick](/guide/joystick) and [logic functions](/guide/logic)
- RTK, the [GCS relay](/guide/connections#share-the-link-gcs-relay), [plugins](/guide/plugins) and the simulator

::: warning The joystick keeps flying
If you fly with MCS's joystick, it still controls the vehicle while there is no window. You just can't see what MCS
shows. Be ready to take over with the RC transmitter.
:::

The new window has your layout, your settings and your plan, with the same vehicle selected. What you were typing and
any question that was open are gone. MCS never sends a command a second time: if you had just clicked something, check
on the vehicle whether it was done.

### The MCS recovery page

If the window fails four times in a row, a simple page opens instead. It has no maps, because they are among the
likeliest causes.

![The MCS recovery page: a HUD with RTL and Disarm below it, Quick readouts, the vehicle's track around home, and Messages](./images/troubleshooting/recovery.webp)

The page has what you need to bring the vehicle home: a HUD, **Quick**, **Messages**, and under **Position** the vehicle
and its track around home (**H**), with north up. With several vehicles, choose one at the top.

- **RTL** asks first, then switches the vehicle to RTL.
- **Disarm** asks first too. In the air the autopilot can refuse it, and this page never forces it. **You can't arm
  again from this page.**

To get back to MCS, press one of the buttons at the top right. The link stays up.

| Button                        | What it does                                                                                                                                                                                                       |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Open MCS again**            | Opens the normal window as it was                                                                                                                                                                                  |
| **Open with default layouts** | Use it if MCS fails again right away. It also puts the built-in screens' panels back in their default places and every map in 2D, and turns Synthetic Vision off. Your own screens and all other settings are kept |

If MCS fails again within 5 minutes, this page comes straight back. Once you have landed, update
your graphics driver and please [report it](#report-a-bug).

## If MCS closes in flight

This applies when MCS ends, whether it crashed or you closed it. If only [its window failed](#when-the-window-fails), the
link is still up. The autopilot goes on with its mode or mission. But:

- **Its GCS failsafe can act.** The vehicle no longer hears a ground station. What it does then is
  [set on the vehicle](/guide/vehicle-setup#failsafes), such as RTL after a few seconds. ArduPilot explains it for
  [Copter](https://ardupilot.org/copter/docs/gcs-failsafe.html) and
  [Plane](https://ardupilot.org/plane/docs/apms-failsafe-function.html), and PX4 under
  [Data Link Loss](https://docs.px4.io/main/en/config/safety.html#data-link-loss-failsafe).
- If you were flying with the [joystick](/guide/joystick), it stops: take over with the RC transmitter at once.
- [Logic functions](/guide/logic) and [plugins](/guide/plugins) stop.
- Ground stations and browsers connected through the [GCS relay](/guide/connections#share-the-link-gcs-relay) lose the
  vehicle too.

To get back:

1. Be ready to take over with the RC transmitter.
2. Start MCS, check the link beside the button, and press **CONNECT**. MCS doesn't connect by itself.
3. Check the flight mode on the HUD. If the failsafe changed it, the vehicle may stay in the new mode after the link is
   back. Set the mode you want.
4. The joystick is always off when MCS starts. Turning it on in flight sends its resting throttle at once: read
   [Changing over in flight](/guide/joystick#turn-it-on-and-off) first.

While the vehicle is armed, MCS doesn't read its parameters by itself. It waits until the vehicle disarms.

::: tip Closing MCS while armed
MCS asks before it closes while a vehicle is armed, unless you turned that off in **SETTINGS › Confirmations**. Closing
it a second time closes it. It can't ask when Windows shuts down.
:::

## MCS's own log

MCS writes down what it does and what went wrong. This isn't a [flight log](/guide/logs): those hold the vehicle's data.

1. Press **▾** at the right end of a tab bar, and pick **System Log** under **Debug**.
2. In the first list, pick the least serious level to show. **Filter…** finds words.
3. **Copy** takes the lines shown. **Show file** opens the folder with the whole log.

If MCS doesn't start, open the file yourself:

- **Windows:** `%LOCALAPPDATA%\MCS\mcs.log`. Paste `%LOCALAPPDATA%\MCS` into File Explorer's address bar.
- **Linux:** `~/.local/share/MCS/mcs.log`

When the file gets large, MCS renames it to `mcs.previous.log` and starts a new one.

The file can hold folder names, your user name and network addresses. Read it before you give it to anyone.

## See what arrives from the vehicle

The **MAVLink Inspector**, also under **Debug** in the **▾** menu, lists every kind of message on the link and how often
it comes. Click a message to see its values. Tick **GCS traffic** to include what MCS and other ground stations send.

If the list stays empty while MCS is connected, nothing readable arrives: check the cable, the radio and the baud rate.

## Report a bug

You need a GitHub account. MCS sends nothing by itself: you submit the report on GitHub.

1. If MCS crashed, start it again and report before you restart it once more. It can add only the log of the run just before.
2. Open **⚙ › Report an issue…**
3. Fill in **Summary**, **What happened** and **Steps to reproduce**.
4. Leave **Last 100 system log lines** ticked. After a crash, also leave **End of the last run's log, which crashed** ticked.
5. Read the report on the right. MCS leaves paths, user names, addresses and logins out of what it adds, but not out of
   what you write.
6. Press **Open on GitHub**. Your browser shows the report, ready to submit. If MCS says that the full report is on the
   clipboard, paste it into the description.
7. Check it once more and submit it. Everyone can read it there.

No internet? Press **Copy report**, save the text in a file, and send it later.

::: tip Before you attach a flight log
A `.tlog`, `.bin` or `.ulg` file shows where you flew.
:::

Found a security problem? Don't open a public issue. Use **Report a vulnerability** on the repository's
[Security tab](https://github.com/Mat-Map-Lab/MCS/security).
