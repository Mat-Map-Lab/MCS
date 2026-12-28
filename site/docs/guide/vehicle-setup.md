---
description: Set the outputs, failsafes, battery monitor and OSD of your vehicle, and test its motors.
---

# Vehicle setup

After [calibration](/guide/calibration), these VEHICLE pages set what each output drives, what the vehicle does when something goes wrong, how it measures its battery, and what your goggles show. **Motor Test** then checks the motors one by one.

![The failsafe flow: a lane for radio, GCS, EKF, battery and fence, each with what trips it and what the vehicle then does](./images/vehicle-setup/failsafes.webp)

These pages are for ArduPilot. Changes are written to the vehicle **straight away**: there is no save button. MCS asks first when the vehicle is armed, or when a value is outside its documented range. A change that needs a restart shows a **Reboot needed** banner.

::: tip
Before you change anything, save a copy: **VEHICLE > Full Parameter Tree > Save to file**. See [Parameters](/guide/parameters).
:::

## Servo Output

One row for each output of the autopilot: where it is now, what it drives, and its limits.

![Servo Output, with each output's live position, trim slider, Reverse, Function, Min, Trim and Max](./images/vehicle-setup/servo-output.webp)

::: warning
Take the propellers off before you change a **Function**, or the limits of a motor output. A wrong function can start a motor or move a surface at once.
:::

| Column           | What it is                                                                            |
| ---------------- | ------------------------------------------------------------------------------------- |
| **Position**     | The signal the vehicle sends now, in µs. The ticks are the minimum, trim and maximum. |
| **Drag trim**    | A slider for the trim. The value is written when you let go.                          |
| **Reverse**      | Turns the output's direction round.                                                   |
| **Function**     | What the output drives: a motor, an aileron, a camera shutter, or **Disabled**.       |
| **Min**, **Max** | The lowest and highest signal the output sends.                                       |
| **Trim**         | The signal at the center, or neutral, position.                                       |

To set a control surface:

1. Pick the **Function**. [ArduPilot's list](https://ardupilot.org/plane/docs/common-rcoutput-mapping.html) explains each one.
2. Move the stick, and check that the surface goes the right way. If it doesn't, tick **Reverse**.
3. Adjust **Trim** until the surface is neutral with the stick centered.
4. Set **Min** and **Max** so that the servo never pushes against a mechanical stop.

**Arrow step** sets how much ▲, ▼, the mouse wheel and the Up and Down keys change a value: 1, 5, 10 or 100 µs. **✎** changes those four amounts. With **Equidistant** on, dragging the trim also moves Min and Max, to keep them the same distance either side.

A box marked in red has a trim outside its limits, or a minimum that isn't below the maximum.

## Failsafes

A failsafe is what the vehicle does by itself when it loses the radio, the ground station, its position or its battery. Set these before the first flight, and know what each one will do.

The **Failsafe flow** draws them all. On the left of each lane is what trips it, and how the vehicle stands against that now. On the right is what the vehicle then does. An orange dashed lane is off: **Nothing happens**. Click a failsafe to go to its settings, lower on the page.

### Rehearse a lost link

**▶ Rehearse lost link** plays what the settings say would happen if the radio and the ground station link were both lost, at four times real speed. Drag the slider to look at any moment. **Live** goes back to the present. Nothing is sent to the vehicle.

![The rehearsal at 6 seconds after the loss: the radio and GCS lanes are lit at RTL](./images/vehicle-setup/failsafes-rehearsal.webp)

The rehearsal reads the settings; it doesn't test the vehicle. Test the real thing on the bench, as described below.

### What each one does

| Failsafe     | What trips it                                                                                   | Where ArduPilot explains it                                                                                                                                                                            |
| ------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Radio**    | The receiver loses the transmitter, or the throttle channel drops below **Throttle below**.     | [Copter](https://ardupilot.org/copter/docs/radio-failsafe.html), [Plane](https://ardupilot.org/plane/docs/apms-failsafe-function.html), [Rover](https://ardupilot.org/rover/docs/rover-failsafes.html) |
| **GCS**      | No heartbeat from the ground station for a time. It only counts once the vehicle has heard one. | [Copter](https://ardupilot.org/copter/docs/gcs-failsafe.html), and the Plane and Rover pages above                                                                                                     |
| **EKF**      | The sensors stop agreeing on where the vehicle is (Copter).                                     | [EKF failsafe](https://ardupilot.org/copter/docs/common-ekf-inav-failsafe.html)                                                                                                                        |
| **Battery**  | The voltage stays below a level, or too little capacity is left.                                | [Copter](https://ardupilot.org/copter/docs/failsafe-battery.html), and the Plane and Rover pages above                                                                                                 |
| **Geofence** | The vehicle crosses the fence. Draw it on [MISSION](/guide/fence-rally).                        | [Geofencing](https://ardupilot.org/copter/docs/common-geofencing-landing-page.html)                                                                                                                    |

- **Copter** acts once, by default 1 second after losing the radio, or 5 seconds after losing the ground station. If it is landed, or in Stabilize or Acro with the throttle at the bottom, it **disarms**.
- **Plane** acts in two steps after losing the radio: the **Short action**, then the **Long action**. By default it circles, then flies RTL. In Auto and Guided, though, the defaults let it **carry on** with what it was doing: to bring it home from there too, set **Long action** to RTL. A QuadPlane in a hovering mode, such as QLOITER, lands by default. A lost ground station uses only the long action.
- **Rover** uses one **Action** for both the radio and the ground station.

With the ground station's settings on this page is **This GCS ID**. Check that it says MCS's ID is the same as the vehicle's. If they differ, the page warns you that the GCS failsafe doesn't count MCS's heartbeats.

::: warning
On a multicopter or a rover, and on a plane after its long action, getting the link back does **not** give you back control by itself. The vehicle stays in the mode the failsafe chose. Move the flight mode switch to another position, and back, to take over.
:::

### Set the throttle failsafe value

This matters if your receiver reports a lost signal by sending a low throttle. For Copter, [ArduPilot asks](https://ardupilot.org/copter/docs/radio-failsafe.html) that **Throttle below** is:

- at least 10 below the throttle channel with the transmitter on and the stick at the bottom;
- at least 10 above the throttle channel with the transmitter off;
- above 910.

The channel's value now is in the **Radio lost** lane.

### Test on the bench

::: warning
Remove the propellers, and lift the wheels of a rover off the ground. This test arms the motors, and the failsafe can run them.
:::

1. Arm in a mode you fly by hand. On a copter, raise the throttle to about the middle: at the bottom, it disarms instead of changing mode.
2. Turn the transmitter off.
3. Check that the mode changes to the action you set. The HUD on [FLIGHT](/guide/flight) shows the mode.
4. Turn the transmitter on again, and practice taking control back with the mode switch.
5. Disarm.

### Fence options

If a red warning says **You will not have control of the aircraft after a fence breach**, read it. With that option set, a plane or copter refuses every mode change until it is back inside the fence. MCS strongly recommends the other setting.

## Battery Monitor

The monitor measures the battery's voltage and, with most power modules, its current. The percent left and the battery failsafe depend on it.

![A battery monitor with its live reading, sensor settings, calibration from a measured voltage, and failsafe levels on a gauge](./images/vehicle-setup/battery.webp)

### Set it up

1. In **Monitor**, pick the kind of monitor you have.
2. Reboot the autopilot when the banner asks, then click **Refresh Params**. The other settings appear only now.
3. Type the battery's **Capacity**.
4. Check **Cells**. MCS guesses the count from the voltage: pick the real one, so that the volts per cell are right.
5. Compare the voltage with a voltmeter, and calibrate if they differ.

**+ Another battery monitor…** sets up a second battery, and more.

### Calibrate it

Type what your meter says. A **Set …** button shows the corrected scale: click it to write it.

| Box                  | What to type                                                                                                                                                                                                                       |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Measured voltage** | The battery voltage on a voltmeter.                                                                                                                                                                                                |
| **Measured current** | The current on a power meter while the vehicle draws a load. [ArduPilot suggests](https://ardupilot.org/copter/docs/common-power-module-configuration-in-mission-planner.html) around 10 A: many sensors are inaccurate below 3 A. |
| **Charger put back** | After a flight, the mAh the charger put into this battery. MCS compares it with **…the vehicle counted**. Note the count before you unplug the battery after the flight.                                                           |

::: warning
Drawing 10 A means running the motors. Don't do that on the bench with propellers fitted. **Charger put back** calibrates the same setting without it.
:::

### Battery failsafe

The same settings are on **Battery Monitor** and on **Failsafes**. A battery has two levels, each with its own action:

- **Low voltage** or **Low remaining**, then **Low action**, for example RTL;
- **Critical voltage** or **Critical remaining**, then **Critical action**, for example Land.

0 turns a level off. The critical level must be below the low one. The voltage has to stay low for 10 seconds, by default, before the vehicle acts. ArduPilot suggests keeping about 20 % of the capacity as **Low remaining**. **Warn only** does just that: the vehicle flies on.

Leave enough to get home. The low level has to cover the flight back from the farthest point, against the wind, plus the landing. The bar at the bottom shows both levels and the voltage now.

## OSD

The OSD writes flight data over the video in your goggles. This page sets it up for an autopilot with an OSD chip, or for a digital video system that takes the text from the autopilot.

![The OSD editor: the screen drawn as a grid of characters with one item selected, and the list of items beside it](./images/vehicle-setup/osd.webp)

### Turn it on

1. In **Type**, pick your OSD: **MAX7456** for an analog OSD chip, **MSP_DISPLAYPORT** for a digital system that draws the autopilot's text.
2. Reboot the autopilot, then click **Refresh Params**.
3. A digital system on a serial port also needs that port's `SERIALn_PROTOCOL` set. [ArduPilot's OSD guide](https://ardupilot.org/copter/docs/common-osd-overview.html) says which value.

### Arrange a screen

- Tick **Show** beside an item to put it on the screen.
- Drag it into place, or click it and use the arrow keys. Shift moves it 5 at a time.
- Text in the list warns when an item is outside the screen, overlaps another, or isn't drawn with this type of OSD.
- To give another screen the same layout, pick it beside **Copy layout to** and click **Copy**. **Reset to defaults** puts this screen back. Both work only while disarmed.

The preview shows the right places, but the text is a sample. Check the result in your goggles.

### More than one screen

There are up to four. Open its tab, set **Use this screen** to **Enabled**, then **Refresh Params**. Under **Switching screens**, pick the transmitter channel that changes screens and how it does so. You can also choose which screen appears on arming, on disarming and in a failsafe.

## Motor Test

Motor Test spins one motor at a time, to check that each is on the right output and turns the right way. It is for multicopters and QuadPlanes.

::: danger REMOVE ALL PROPELLERS
A motor test spins the motors for real, and **skips the arming checks**. Take every propeller off before you connect the flight battery. Hold the vehicle down, and keep hands, hair and loose clothing clear.
:::

![Motor Test: the frame from above with motor A spinning, its letter, output and direction beside each motor, and the Spin and Stop buttons](./images/vehicle-setup/motor-test.webp)

1. **Take all the propellers off.**
2. Check that **Frame** names your frame. If it doesn't, stop, and [set the frame](/guide/calibration#set-the-frame) first.
3. Leave **Throttle** at 5 % and **Duration** at 2 s.
4. Connect the flight battery.
5. Click **Spin A**, then click again when it asks **Spin A? Props off?** The button also names the motor's output, such as **Motor 1**.
6. Check that the motor marked A in the diagram turned, and in the direction of its arrow.
7. Repeat for every letter. A is the motor at the front, or the first one clockwise from it, and the letters go on clockwise.
8. Disconnect the battery.

**■ Stop** ends a test early. If MCS says **Stop not confirmed**, press it again, and be ready to unplug the battery. **Spin all in sequence** runs every motor in turn.

| What happens           | What to do                                                                                                                                   |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Nothing turns          | Raise **Throttle** a little at a time. ArduPilot suggests [10 %, then 15 %](https://ardupilot.org/copter/docs/connect-escs-and-motors.html). |
| The wrong motor turns  | Swap the outputs, or correct their **Function** on Servo Output.                                                                             |
| It turns the wrong way | Disconnect the battery and swap any two of the motor's three wires, or reverse it in the ESC's settings.                                     |
| The buttons are off    | Hover over one to see why. The vehicle must be disarmed, with its parameters read.                                                           |

::: warning
On a QuadPlane with ArduPlane 4.5 or older, **Stop** can't end a running test. Keep the duration short. A QuadPlane allows at most 30 s for each motor.
:::

### Drive the motors by hand

**Manual throttle**, lower on the page, runs the motors for as long as you need. Use it to see that they all start together, or for an ESC that has its own calibration.

::: danger REMOVE ALL PROPELLERS
**All motors (together)** runs every motor at once, and they keep turning until you stop them.
:::

1. Take the propellers off and hold the vehicle down.
2. In **Motor**, pick **All motors (together)** or one motor.
3. Click **Start manual throttle**, then click again to confirm. It starts at the minimum.
4. Move the slider slowly. **Min** and **Max** jump straight to the ends, so take care with **Max**.
5. Click **■ Stop**.

The motors also stop when you leave the page, and 2 seconds after the vehicle stops hearing from MCS.

Fit the propellers only when the whole setup is done. Then check each one against the diagram.

## Next

Run the [Preflight check](/guide/calibration#preflight-check). Once the vehicle flies, see [Tuning](/guide/tuning).
