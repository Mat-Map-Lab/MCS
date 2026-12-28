---
description: Change your vehicle's PID gains and limits safely, watch the response live, and go back if it gets worse.
---

# Tuning

Tuning sets how firmly and how smoothly the vehicle follows what it is asked to do. **VEHICLE > Tuning** gathers those settings on one page, with a live graph of the loop you are working on. It is for ArduPilot vehicles.

![The Tuning page: the live response of the roll rate loop during a flight at the top, and the rate controller gains below](./images/tuning/page.webp)

::: warning
A bad gain can make a vehicle oscillate and crash, in seconds. Change one thing at a time, by a small amount, **on the ground and disarmed**. Fly the first check high enough to recover, away from people, in a mode you can fly by hand. Practice the steps in the [simulator](/guide/simulator) first. Its gains don't suit your vehicle: never copy them over.
:::

## Before you tune

- Finish [calibration](/guide/calibration) and [vehicle setup](/guide/vehicle-setup), including the failsafes.
- Fix mechanical problems first: loose arms, bent propellers, a wrong center of gravity, slop in the linkages. Gains can't cure them.
- Choose a calm day and a large open area.
- Prefer ArduPilot's automatic tuning where there is one: AUTOTUNE for [Copter](https://ardupilot.org/copter/docs/autotune.html) and [Plane](https://ardupilot.org/plane/docs/automatic-tuning-with-autotune.html). A copter must already fly acceptably before you start it.

## Save the way back first

1. Open **VEHICLE > Full Parameter Tree** and click **Refresh Params**.
2. Click **Save to file**, and give it a name with the date.
3. Keep that file. It holds every value as it was.

Do this again each time you reach a tune that you like.

## Change a gain safely

1. Land and disarm.
2. Open **VEHICLE > Tuning** and find the section. The buttons under the graph jump to each one.
3. Write down the present value.
4. Type the new one and press Enter. It is written to the vehicle **straight away**; there is nothing else to save.
5. Fly a short, gentle test in a mode you know well.
6. If it is worse in any way, land and put the old value back.

MCS asks before it writes when the vehicle is armed, or when a value is outside its documented range. Take that as a reason to stop, not a box to click through.

**If the vehicle starts to oscillate in flight:** don't make large or sudden stick movements. Lower the throttle smoothly, keep the stick inputs small and slow, and land. Then lower the gain. That is [ArduPilot's advice](https://ardupilot.org/copter/docs/ac_rollpitchtuning.html) for multicopters.

## Go back

- **One value:** type the old number and press Enter.
- **Everything:** land and disarm. In **VEHICLE > Full Parameter Tree**, click **Load from file** and pick the file you saved. Its values become highlighted changes. Look through them, then click **Write Params**.
- **Only some values:** **Compare Params** lists the differences between the vehicle and the file. All are ticked at first: clear the ones you don't want, then take the rest and click **Write Params**.
- **After AUTOTUNE on a copter:** leave AUTOTUNE **before** you disarm to throw the new gains away. Disarming while still in AUTOTUNE keeps them.
- **After AUTOTUNE on a plane:** an axis that has finished may already be saved. Use the file.

More on files in [Parameters](/guide/parameters).

## Watch the response

The graph at the top shows one PID loop as the vehicle runs it.

1. Before you arm, tick the loop beside **Stream**, for example **Roll rate**. The vehicle then sends it.
2. Pick the same loop in the first list. The section with its gains is marked **● on the graph**.
3. Fly, and move that axis. **⏸ Pause** holds the picture still; **▶ Resume** goes on.
4. When you are done, click **Restore** to put back the setting that was there before.

The upper graph shows **Desired**, what the autopilot asks for, and **Achieved**, what the vehicle does. The lower one shows how much each of **P**, **I**, **D** and **FF** contributes.

| What you see                          | What it often means                    |
| ------------------------------------- | -------------------------------------- |
| Achieved follows Desired closely      | The loop is doing its job.             |
| Achieved lags, or never gets there    | The gains are too low.                 |
| Achieved overshoots, then settles     | The gains are a little high.           |
| Achieved keeps swinging, and may grow | Oscillation. Land and lower the gains. |

You can choose how much time is shown and how often the vehicle sends the values. 25 or 50 Hz shows more over USB or Wi-Fi; a telemetry radio may not keep up. For fast oscillations, look at the flight log too, in [Logs](/guide/logs).

Don't stare at the graph while you fly. Let somebody else watch it, or pause it and look after you land.

## The sections

The page shows only what your vehicle has. **ArduPilot docs ↗** on each section opens the guide it follows.

### Copter

| Section                                 | What it sets                                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------------------ |
| **Motors and thrust**                   | Thrust curve, hover thrust, spin levels, battery voltage range. Set these before you tune. |
| **Rate controllers (roll, pitch, yaw)** | The inner loops. Most tuning happens here.                                                 |
| **Attitude and input shaping**          | Angle gains, acceleration and rate limits, and how soft the sticks feel.                   |
| **Position controller**                 | Holding position and height. It needs little once roll and pitch are right.                |
| **Waypoint navigation**                 | Speeds and accelerations in Auto, Guided and RTL.                                          |
| **Loiter**                              | Speed, lean and braking in Loiter.                                                         |
| **Pilot feel**                          | Yaw, climb and Acro rates.                                                                 |

ArduPilot's [order for a copter](https://ardupilot.org/copter/docs/tuning-process-instructions.html): set the first-flight parameters, make a careful first hover, set the notch filters, [tune roll and pitch by hand](https://ardupilot.org/copter/docs/ac_rollpitchtuning.html), run AUTOTUNE, then set the feel.

### Plane

| Section                              | What it sets                                               |
| ------------------------------------ | ---------------------------------------------------------- |
| **Roll, pitch and yaw rate**         | The inner loops. Feed-forward (FF) does most of the work.  |
| **Attitude and limits**              | How quickly the plane banks and pitches, and how far.      |
| **Yaw damper and turn coordination** | Tail wag, and rudder in turns.                             |
| **Navigation (L1)**                  | How tightly it follows a course, and its turn radii.       |
| **Airspeed and throttle**            | Cruise, minimum and maximum airspeed, and throttle limits. |
| **Speed and height (TECS)**          | How it trades throttle and pitch to hold speed and height. |
| **TECS landing**                     | The approach and flare of an automatic landing.            |
| **Ground steering**                  | Steering on the takeoff and landing roll.                  |

ArduPilot recommends AUTOTUNE first, and [tuning by hand](https://ardupilot.org/plane/docs/new-roll-and-pitch-tuning.html) only for a plane that still doesn't fly well. Tune roll and pitch before [navigation](https://ardupilot.org/plane/docs/navigation-tuning.html) and [TECS](https://ardupilot.org/plane/docs/tecs-total-energy-control-system-for-speed-height-tuning-guide.html).

::: warning
**Airspeed min** protects the plane from a stall. Set it with a margin, and never lower it to cure a tuning problem.
:::

A **QuadPlane** also has the copter's sections, named **VTOL …**, for hovering flight. They are separate gains: see [ArduPilot's QuadPlane guide](https://ardupilot.org/plane/docs/quadplane-vtol-tuning-process.html).

### Rover and boat

| Section                               | What it sets                                                       |
| ------------------------------------- | ------------------------------------------------------------------ |
| **Speed and steering rate**           | The two inner loops.                                               |
| **Speed, turn rate and acceleration** | Cruise speed and throttle, and what the vehicle can physically do. |
| **Navigation**                        | How it follows a course and takes corners.                         |
| **Sailboat**                          | Sail angles, heel and tacking, on a sailboat.                      |

[ArduPilot's order](https://ardupilot.org/rover/docs/rover-tuning-process.html): check that it drives in Manual, then tune speed, then turn rate, then navigation.

### Every vehicle

**Autotune** sets what AUTOTUNE works on and how hard it tunes, if your firmware has it. **Sensor filters** sets the gyro and accelerometer filters. They affect every loop, so change them before the gains, not after.

### Options at the top

| Option                           | What it does                                                                                                   |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **More PID terms**               | Shows the rarely used columns too.                                                                             |
| **Roll and pitch together**      | Writes each roll gain to pitch as well, and each pitch gain to roll. Use it only on a symmetrical multicopter. |
| **Collapse all**, **Expand all** | Folds or opens every section.                                                                                  |

## Tuning panels on other screens

**PID Tuning** and **PID Graph** are the same tools as panels, so that you can keep them beside the HUD or the map.

![The FLIGHT screen with the PID Graph panel beside the PID Tuning panel](./images/tuning/panels.webp)

1. On the screen you want, click **▾** at the top right of a group of tabs.
2. Under **ADD PANEL HERE**, pick **PID Graph** or **PID Tuning**.
3. In **PID Tuning**, choose the section to show. Add the panel twice to see two sections.

The graph is shared: change its loop here, and it changes on VEHICLE > Tuning too. A gain typed in the panel is written straight away, just as on the page. To arrange panels, see [Layout](/guide/layout).
