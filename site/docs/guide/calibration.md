---
description: Check that the vehicle is ready, and calibrate its accelerometers, compasses and radio.
---

# Calibration

Before a first flight, the autopilot has to learn its sensors and your transmitter. VEHICLE has a page for each calibration, and a **Preflight check** that says what still needs attention.

These pages are for ArduPilot. On PX4, use QGroundControl for calibration.

![The VEHICLE screen on Preflight check: the page list on the left with a mark beside each page, and the pre-arm result, setup statuses, battery, vibration and EKF status on the right](./images/calibration/preflight.webp)

::: warning
Take the propellers off before you calibrate anything on the bench, and keep them off until the last setup step is done.
:::

## Before you start

1. Connect to the vehicle ([Connections](/guide/connections)) and leave it disarmed. The calibration buttons are off while it is armed.
2. Wait until the parameters are read. If a page says they weren't read, click **Refresh Params**.
3. If the autopilot is not mounted with its arrow pointing forward, set `AHRS_ORIENTATION` first, in **VEHICLE > Full Parameter Tree** ([Parameters](/guide/parameters)).
4. Calibrate the accelerometers, then the compasses, then the radio.

Some results only take effect after a restart. A **Reboot needed** banner then appears on the setup pages: click **⟳ Reboot autopilot**, then click again to confirm. The link drops for a few seconds.

## Preflight check

**VEHICLE > Preflight check** gathers what to look at before a flight. It changes nothing.

| Section          | What it shows                                                                                                                                         |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ready to arm** | The autopilot's own pre-arm checks. Each failure is listed in the autopilot's words. **Fix ›** opens the page that deals with it, where there is one. |
| **Setup**        | Accelerometer, compass, radio, failsafes and battery monitor: ✓ in order, ⚠ needs a look, – switched off. **Open ›** goes to the page.                |
| **Battery**      | Voltage, percent left and current of each battery.                                                                                                    |
| **Vibration**    | Below 30 m/s² is good, above 60 is a problem. The clipping counts should stay at 0.                                                                   |
| **EKF status**   | How well the sensors agree on the vehicle's attitude, speed and position.                                                                             |

While the vehicle is disarmed, the page runs the checks again every 5 seconds. **Re-check** runs them now. The same marks appear beside the pages in the list on the left.

"Calibrated" means that the vehicle has stored calibration values. It does not mean that they are good, or that they were made with the vehicle as it is today.

::: warning
Don't switch the arming checks off to get into the air. [ArduPilot's advice](https://ardupilot.org/copter/docs/common-prearm-safety-checks.html) is to fix the cause of every failure before flying. If the page says that the vehicle isn't running pre-arm checks, nothing on it tells you that the vehicle is ready.
:::

## Accelerometer

The accelerometers tell the autopilot which way is down. ArduPilot requires this calibration. Do it with the autopilot mounted in the vehicle.

![The six-position calibration waiting for the first position, Level, with a picture of it, the vehicle's roll and pitch now, and the Done button](./images/calibration/accel.webp)

1. Open **VEHICLE > Accelerometer** and click **Calibrate Accel**.
2. Put the vehicle in the position shown. The order is **Level**, **Left side**, **Right side**, **Nose down**, **Nose up**, **Upside down**.
3. Wait for the green ✓ and **In position and still**, then click the **Done** button. Don't touch the vehicle until the next position is shown.
4. Repeat for all six positions.
5. When the calibration has succeeded, reboot the autopilot.

Keeping still matters more than the exact angle, so rest the vehicle on the ground or against something solid rather than holding it. **Level** is the position to take most care with: it sets what the autopilot calls level. See [ArduPilot's accelerometer guide](https://ardupilot.org/copter/docs/common-accelerometer-calibration.html).

With **Continue by itself when in position and still** ticked, you don't have to click: MCS moves on once the vehicle has been in position and still for 2 seconds.

| You see                                     | What it means                                                                                                                       |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Not in this position yet**                | The vehicle's attitude doesn't match the picture. This is a guide only: before a first calibration the attitude can be wrong.       |
| **✓ Accelerometer calibration successful.** | Done. Reboot the autopilot.                                                                                                         |
| **✗ Calibration failed**                    | Read **Messages from the vehicle** at the bottom of the page, then click **Calibrate again**. The usual cure is to hold it stiller. |

A calibration that has started can't be canceled. To give up, click **⟳ Reboot autopilot**.

### Level and the other sensors

| Button               | Use it                                                                                                                                                                                                                        |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Calibrate Level**  | After the calibration above, if the vehicle's level attitude is a little off. Put it as it flies level: a multicopter flat, a plane at its cruise angle of attack. It corrects small errors only (up to 10°, says ArduPilot). |
| **Simple Accel Cal** | For a vehicle too large to turn over. It uses the level position only, and is less accurate.                                                                                                                                  |
| **Calibrate Gyros**  | To measure the gyro offsets again. Keep the vehicle perfectly still. By default ArduPilot also does this at every start.                                                                                                      |
| **Calibrate Baro**   | To make the present height altitude 0. Shade the autopilot from wind and sun.                                                                                                                                                 |

## Compass

A poor compass calibration can make a vehicle circle, drift or fly off in the wrong direction in the modes that hold position. Calibrate outdoors, with a good GPS fix, away from cars, steel, power lines and anything magnetic. Leave your phone and keys elsewhere.

### Check the list

![Three compasses in priority order, with Use and External check boxes, orientation, the field strength now and the offsets](./images/calibration/compass-list.webp)

- The first compass is the one ArduPilot prefers. An external compass, in the GPS module, is usually farther from the vehicle's wiring than one inside the autopilot. **▲** and **▼** change the order, which takes effect after a reboot.
- **Field now** should be about 250 to 650 mG. MCS colors it when it is below 200 or above 800: something nearby is disturbing the compass, or the compass has a fault.
- **Offsets** are colored above 600. That suggests metal, magnets or power wires close to the compass. See [ArduPilot on magnetic interference](https://ardupilot.org/copter/docs/common-magnetic-interference.html).
- Clear **Use** to leave out a compass that can't be made to work, as long as another one can be trusted.

### Calibrate

![Onboard calibration under way for three compasses, each with a progress bar and a grid of the directions covered so far](./images/calibration/compass-running.webp)

1. Click **Start**.
2. Pick the vehicle up and turn it slowly, so that each side points at the ground in turn: bottom, top, left, right, nose and tail. In each, turn it all the way round.
3. Watch the bars. Each small square is one direction around the vehicle, and lights when it has been measured. Turn toward what is still missing until every bar is full.
4. When each compass shows **Done** and **Saved**, reboot the autopilot. ArduPilot won't arm until you do.

If **Save automatically when done** is not ticked, click **Accept** to keep the result. **Cancel** stops the calibration and keeps the old one.

**Fitness** measures how well the result matches the readings: lower is better. Green is at most half the autopilot's limit.

| Result                                            | What to try                                                                                  |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| **Failed: orientation**                           | Check the **Orientation** and **External** settings of that compass, and `AHRS_ORIENTATION`. |
| **Failed: field strength far from expected here** | Move away from metal and electronics, and wait for a good GPS fix.                           |
| **Failed: offsets too large**                     | Look for magnets, steel screws or power wires near the compass. Move the compass if you can. |
| **Failed: fit too poor**                          | Try again in another place, and turn the vehicle through more directions.                    |

The autopilot tries again by itself after a failure, so keep turning. As a last resort, a more relaxed **Fitness** accepts a poorer result. Finding the interference is better. More in [ArduPilot's compass guide](https://ardupilot.org/copter/docs/common-compass-calibration-in-mission-planner.html).

### Large vehicles

If the vehicle can't be turned over, use **Large vehicle calibration (from a known heading)**. It needs a 3D GPS fix.

1. Point the vehicle in a direction you know, for example along a road or runway you can measure on the map.
2. Type the **True heading**. It must be true, not magnetic: a phone's compass may show either.
3. Click **Calibrate from heading**, then reboot the autopilot.

::: warning
This method doesn't check the compass orientation. If that is set wrong, the calibration can appear to succeed and leave the compass badly wrong. Afterward, turn the vehicle to several headings and compare each with the map before you fly.
:::

## Radio Calibration

This teaches the autopilot the range of every stick and switch on your transmitter.

::: warning
Propellers off, and the flight battery disconnected if the autopilot and receiver can run from USB. You will be moving the throttle, and the vehicle [can be armed by accident](https://ardupilot.org/copter/docs/common-radio-control-calibration.html) while you do.
:::

![Radio Calibration at its second step: the two sticks as you hold them, the flight mode switch, and each channel's recorded range with the values that would be written](./images/calibration/radio.webp)

### Check the directions first

1. Turn the transmitter on, center its trims, and open **VEHICLE > Radio Calibration**.
2. Under **Sticks**, choose **Mode 2** (throttle on the left stick) or **Mode 1** (throttle on the right).
3. Move one stick at a time and watch **Input now** in the table:

| Stick                        | The number should |
| ---------------------------- | ----------------- |
| Roll to the right            | go up             |
| Pitch forward, away from you | go **down**       |
| Throttle up                  | go up             |
| Yaw to the right             | go up             |

4. If one goes the wrong way, reverse that channel in the transmitter, which ArduPilot prefers, or tick **Rev**. Do one or the other, not both.

### Calibrate

1. Click **Calibrate Radio**.
2. Move both sticks all the way round their edges, and every switch and knob to each end, a few times. The ranges fill in as you go.
3. Click **Next: center the sticks**.
4. Center roll, pitch and yaw. Put the throttle **all the way down** and the switches in their normal positions.
5. Read any warnings. The **Calibrate** column shows the new minimum, trim and maximum of each channel. Clear a box to leave that channel as it is. Channels that didn't move are left alone.
6. Click **Save calibration**. **Calibrated … channels** means that the vehicle has taken every value.

Ends near 1100 and 1900 are typical.

| Warning                                               | What to do                                                                                                                                                                       |
| ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **No RC input**                                       | Turn the transmitter on. Check that the receiver is bound and wired.                                                                                                             |
| **… didn't move**                                     | Click **Cancel** and start again, moving that stick to both ends.                                                                                                                |
| **only … µs of travel**                               | Set the transmitter's end points and rates to 100 %, then start again.                                                                                                           |
| **trim … is far from the center**                     | Center the stick. The warning goes away.                                                                                                                                         |
| **Throttle trim … isn't at the bottom**               | Pull the throttle all the way down.                                                                                                                                              |
| **Throttle low … is not above the throttle failsafe** | Don't fly like this: the radio failsafe could trigger at idle. Raise the transmitter's low throttle, or lower **Throttle below** on [Failsafes](/guide/vehicle-setup#failsafes). |

### Flight modes and switches

**Flight modes** shows the channel of your mode switch and the six modes it can select. The position it is in now is highlighted. Flip the switch through every position and check that each one gives the mode you expect. The modes are written as soon as you pick them.

For the other channels, **Option** sets what the switch does. For the sticks it sets which one the channel is: picking another swaps the two channels, after a reboot.

### Bind a Spektrum receiver

**Bind DSM2**, **Bind DSMX** and **Bind DSM8** put a Spektrum satellite receiver on the autopilot's SPKT / DSM port into bind mode. Click twice, then bind the transmitter with the same protocol. See [ArduPilot on Spektrum receivers](https://ardupilot.org/copter/docs/common-spektrum-rc.html).

## Next

Set the failsafes and the battery monitor, and test the motors: [Vehicle setup](/guide/vehicle-setup).
