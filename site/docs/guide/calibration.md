---
description: Check that the vehicle is ready, and calibrate its accelerometers, compasses, radio and ESCs.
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
4. On a new vehicle, [set the frame](#set-the-frame).
5. Calibrate the accelerometers, then the compasses, then the radio. If your ESCs need it, calibrate them last.

Some results only take effect after a restart. A **Reboot needed** banner then appears on the setup pages: click **⟳ Reboot autopilot**, then click again to confirm. The link drops for a few seconds.

## Set the frame

The frame tells ArduPilot how many motors there are, where they sit and which way each one turns. MCS has no page for it:
set it in **VEHICLE > Full Parameter Tree**.

::: danger A wrong frame can flip the vehicle on takeoff
Take the propellers off before you change the frame. Keep them off until **Motor Test** shows that every motor is in the
right place and turns the right way.
:::

| Vehicle         | Parameters                                       | Values                                                                                                                                                                                                                        | Reboot after                 |
| --------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| **Multicopter** | `FRAME_CLASS`, `FRAME_TYPE`                      | [Class](https://ardupilot.org/copter/docs/parameters.html#frame-class): Quad, Hexa, Octa and so on. [Type](https://ardupilot.org/copter/docs/parameters.html#frame-type): Plus, X, H and so on. Tricopters don't use the type | Yes                          |
| **QuadPlane**   | `Q_ENABLE`, then `Q_FRAME_CLASS`, `Q_FRAME_TYPE` | [ArduPilot's list](https://ardupilot.org/plane/docs/quadplane-frame-setup.html). See the steps below                                                                                                                          | Yes, twice                   |
| **Rover, boat** | `FRAME_CLASS`                                    | [Rover, Boat or BalanceBot](https://ardupilot.org/rover/docs/parameters.html#frame-class)                                                                                                                                     | ArduPilot doesn't ask for it |
| **Omni rover**  | `FRAME_TYPE` too                                 | [Omni3, OmniX, OmniPlus or Omni3Mecanum](https://ardupilot.org/rover/docs/rover-motor-and-servo-configuration.html)                                                                                                           | Yes                          |
| **Sub**         | `FRAME_CONFIG`                                   | [The thruster layout](https://ardupilot.org/sub/docs/sub-frames.html)                                                                                                                                                         | Yes                          |

![The FRAME group in the Full Parameter Tree, with the list of frame classes open at 1: Quad](./images/calibration/frame.webp)

A traditional helicopter has its own firmware, with the class already set.
[Don't change it](https://ardupilot.org/copter/docs/frame-type-configuration.html).

For a multicopter:

1. Search for `FRAME_` and pick both values from the list under **Options**.
2. Press **⇪ Write Params**.
3. Reboot the autopilot, for example with **Reboot Vehicle** in the [Actions tab](/guide/actions#other-commands).
4. Connect again if MCS doesn't by itself, and press **⟳ Refresh Params**.
5. Open **VEHICLE > Motor Test**. **Frame** must name your frame, and the diagram, if there is one, must match your
   vehicle. Then [test each motor](/guide/vehicle-setup#motor-test), without propellers.

For a QuadPlane:

1. Set `Q_ENABLE` to 1 and press **⇪ Write Params**. MCS reads the list again, and the other `Q_` parameters appear.
2. Reboot the autopilot, and press **⟳ Refresh Params**. The lifting motors normally start at output 5.
3. Set `Q_FRAME_CLASS` and `Q_FRAME_TYPE`, and press **⇪ Write Params**.
4. Reboot once more: ArduPlane sets up its lifting motors
   [only when it starts](https://github.com/ArduPilot/ardupilot/blob/master/ArduPlane/quadplane.cpp).
5. Check the frame on **Motor Test**, as in step 5 above.

[Tailsitters](https://ardupilot.org/plane/docs/guide-tailsitter.html) and
[tilt rotors](https://ardupilot.org/plane/docs/guide-tilt-rotor.html) need more parameters than these.

## Preflight check

**VEHICLE > Preflight check** gathers what to look at before a flight. It changes nothing.

| Section          | What it shows                                                                                                                                                                                             |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ready to arm** | The autopilot's own pre-arm checks. Each failure is listed in the autopilot's words. **Fix ›** opens the page that deals with it, where there is one.                                                     |
| **Setup**        | Accelerometer, compass, radio, failsafes and battery monitor: ✓ in order, ⚠ needs a look, – switched off. **Open ›** goes to the page. **ESC Calibration** is listed only when a calibration was left on. |
| **Battery**      | Voltage, percent left and current of each battery.                                                                                                                                                        |
| **Vibration**    | Below 30 m/s² is good, above 60 is a problem. The clipping counts should stay at 0.                                                                                                                       |
| **EKF status**   | How well the sensors agree on the vehicle's attitude, speed and position.                                                                                                                                 |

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

## ESC Calibration

An ESC drives one motor. Calibrating teaches it which signal means stop and which means full throttle, so that all the motors start together and turn at the same speed.

Only ESCs driven by PWM need it: normal, OneShot and OneShot125. DShot and CAN ESCs don't, and the page says so when it finds them. Calibrate the radio first. The beeps differ between ESCs, so follow your ESC's manual where it says otherwise.

::: danger REMOVE ALL PROPELLERS
This sends **full throttle** to the motors. An ESC that doesn't enter calibration spins its motor at full speed. Take every propeller off before you connect the battery, and hold the vehicle down.
:::

**VEHICLE > ESC Calibration** shows only the methods that fit your vehicle. ArduPilot has none for helicopters: follow the ESC's manual.

### Copter: all ESCs at once

1. Take the propellers off and disconnect the battery. Power the autopilot from USB only.
2. Click **Calibrate at next start**, then click again when it asks **Props off? Set it?** Nothing moves yet.
3. Unplug the USB cable, so that the autopilot powers down.
4. Connect the battery, not USB. If there is a safety switch, press it until its light is solid.
5. Listen. A tone and two beeps mean that full throttle is learned. A few seconds later come beeps for the battery's cells, then one long beep: done.
6. Disconnect the battery. Power up normally, connect, and click **Refresh Params**.
7. Still without propellers, check on [Motor Test](/guide/vehicle-setup#motor-test) that every motor starts at the same throttle.

Changed your mind after step 2? Click **Cancel calibration** before you restart the autopilot.

::: warning
While the calibration is set, never restart the autopilot with the battery connected, except in step 4. The motors could run at full throttle.
:::

If the radio isn't calibrated, ArduCopter skips the ESC calibration. More in [ArduPilot's ESC calibration guide](https://ardupilot.org/copter/docs/esc-calibration.html).

### QuadPlane: the VTOL motors

1. Take the propellers off. Power the autopilot from USB, with the battery disconnected.
2. Click **Throttle stick**, then click again when it asks **Props off?**
3. Switch to QSTABILIZE, turn the safety switch off and arm.
4. Move the throttle stick to maximum.
5. Connect the battery, and wait for the beeps that say full throttle is learned.
6. Lower the stick to zero and disarm. The ESCs beep again.
7. Click **Turn calibration off**. Don't fly before you have.

**Full throttle** does the same without the stick: arming sends full throttle, and disarming sends zero. See [ArduPilot's QuadPlane guide](https://ardupilot.org/plane/docs/quadplane-esc-calibration.html).

### Plane and rover: by hand

**Throttle (forward motor): by hand**, or **Rover motors: by hand**, leads you through it with your throttle stick. The ESC must get its power apart from the autopilot: USB for the autopilot, the battery for the ESC. Follow the steps on the page. Each one ticks itself off when the vehicle shows that it is done, or when you click its button.

If the motor turns instead of beeping, the ESC didn't enter calibration. Lower the stick, disarm and disconnect the battery. **Start again** goes back to the first step.

Some ESCs can't be calibrated. For those, set the output's **Min** and **Max** to fit the ESC, at the bottom of the same section. [ArduPilot's guide](https://ardupilot.org/plane/docs/common-esc-calibration.html) covers both ways.

## Next

Set the failsafes and the battery monitor, and test the motors: [Vehicle setup](/guide/vehicle-setup).
