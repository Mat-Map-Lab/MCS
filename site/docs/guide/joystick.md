---
description: "Fly with a gamepad or joystick: set up its axes, throttle and buttons, keep several profiles, and turn it on and off safely."
---

# Joystick

Fly with a gamepad or joystick on this PC. It is set up in the **Joystick** panel. On **SIMULATE**, the
panel is a tab under the HUD. On another screen, add it from a tab bar's **▾** menu, in the **Settings**
column.

![The Joystick panel with no device plugged in: four axes with their channels, and a button that turns the joystick off](./images/settings/joystick.webp)

::: warning
Joystick control depends on the telemetry link and this PC. Keep an RC transmitter bound and ready as a
backup, as [ArduPilot advises](https://ardupilot.org/copter/docs/common-joystick.html). Test every axis
in the [simulator](/guide/simulator), then on the bench with propellers off.
:::

It works with ArduPilot planes, copters, rovers, boats and subs, but not with PX4. Any Xbox-style gamepad
works, and so does any joystick, throttle or pedals that Windows lists as a game controller. On Linux, MCS
[finds none](/guide/getting-started#on-linux). Each kind of vehicle has its own setup.

## Set up the axes

1. Connect to the vehicle and plug in the device.
2. On an axis, press **Detect** and move the stick you want. **Esc** cancels.
3. Pick the channel it **Drives**.
4. Move the stick and watch **Preview**. If it goes the wrong way, tick **Reverse**.
5. Tick **Lever** for a throttle that stays where you put it, or a trigger. Leave it off for a stick that
   springs back to the center.

**Expo** softens the middle of the travel. **Deadzone %** ignores small movements around the center.

Don't put the flight mode channel on an axis: MCS won't turn the joystick on. Give your modes to buttons
instead.

## Check what a released throttle does

::: danger Letting go of a gamepad's throttle can mean minimum throttle
On a plane or copter, MCS starts with a gamepad's throttle on the left stick. That stick springs back to
the center, but the center doesn't mean half throttle. It sends the channel's trim, and a normal radio
calibration saves the throttle's trim at the bottom.

In [AltHold](https://ardupilot.org/copter/docs/altholdmode.html), a copter then descends as fast as that mode allows. In
[Stabilize](https://ardupilot.org/copter/docs/stabilize-mode.html), its motors go to their minimum, and it
can tumble.

On the ground, holding the same stick to the right for a few seconds can
[arm the motors](https://ardupilot.org/copter/docs/arming_the_motors.html), as on a transmitter.
:::

| The axis             | At rest it sends      | At the ends it sends    |
| -------------------- | --------------------- | ----------------------- |
| **Lever** not ticked | The channel's trim    | Its minimum and maximum |
| **Lever** ticked     | The channel's minimum | Its maximum             |

1. Connect to the vehicle you will fly. The channel's minimum, trim and maximum show beside **Drives**.
2. Let go of every stick.
3. Read the throttle's **Preview**. The vehicle gets that value whenever you let go.

Do this with the real vehicle too, not only in the simulator. The simulated copter has its throttle trim
[in the middle](https://github.com/ArduPilot/ardupilot/blob/master/Tools/autotest/default_params/copter.parm), so in
AltHold it holds its height when you let go. Yours may not.

A throttle that stays where you put it, with **Lever** ticked, doesn't drop when you let go.

On a rover or boat, the center means stop if the throttle's trim is
[at neutral](https://ardupilot.org/copter/docs/common-radio-control-calibration.html). On a sub, a centered
stick sends no movement.

## Set up the buttons

1. Press **+ Add button**, then the button on the device.
2. Pick its job: a flight mode, a button of the Actions tab, one of your own
   [buttons and switches](/guide/logic#buttons-and-switches), or **Joystick off**.

Keep one button for **Joystick off**. On a gamepad, Back has that job from the start. The buttons work only
while the joystick is on.

::: warning Most flight modes change on a single press
Put them on buttons you can't bump by accident.
:::

| Job                                                                               | How it asks                                                                   |
| --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Flight modes other than RTL, **Execute Previous WP**, **Execute Next WP**         | It doesn't: one press does it                                                 |
| RTL, **Arm / Disarm**, **Safety switch**, **Restart Mission**, **Reboot Vehicle** | As set in [**SETTINGS › Confirmations**](/guide/logic#confirmations)          |
| Your own buttons and switches                                                     | As set in their **Ask first**, and only if they send something to the vehicle |
| **Joystick off**                                                                  | Never                                                                         |

**Click twice** means press the button twice within 3 seconds. **Click, then hold** means keep it pressed for
the set time; letting go cancels. **Confirm window** needs an answer on the screen.

On a sub, a button can also be one of the vehicle's own. The vehicle's
[`BTNn_FUNCTION`](https://ardupilot.org/sub/docs/parameters.html#btn0-function) parameter says what it does,
and MCS doesn't ask.

## Turn it on and off

1. Center the sticks and put the throttle at idle.
2. Press **Turn joystick on** and confirm. If it can't turn on, the panel says why.
3. To stop, press the same button, or your **Joystick off** button. Turning off never asks.

::: warning Changing over in flight
Turn the joystick on before you arm. It turns on only with every stick at rest, so the vehicle gets the
resting throttle at once. When it turns off, the RC transmitter's sticks count again: set its throttle and
flight mode first.
:::

The joystick is always off when MCS starts. It keeps working while another window is in front. You can't
change its setup while it is on.

### From the Actions tab

1. Open **SETTINGS › Actions tab** and find **Joystick On / Off** in the **Button bank**.
2. Double-click it, or drag it to a free place.

On the Actions tab, the button reads **Joystick On** and asks first. While the joystick is on, it reads
**Joystick Off** and acts at once. If you have several profiles, point at **Joystick On** to see which one it
will use.

### When it turns off by itself

If the device is unplugged, or the link closes or is lost, the joystick turns off, and MCS hands the channels back to
the RC transmitter when it still can. Otherwise ArduPilot does so after `RC_OVERRIDE_TIME`,
[3 seconds by default](https://ardupilot.org/copter/docs/common-joystick.html). At -1 it never does. With no
transmitter to go back to, the vehicle does what its
[radio failsafe](https://ardupilot.org/copter/docs/common-joystick.html#testing-the-failsafes) says. A sub
instead does what [`FS_PILOT_INPUT`](https://ardupilot.org/sub/docs/parameters.html#fs-pilot-input) says.

It also turns off when you pick another vehicle in the top bar or on the map. Picking another device of the same
vehicle, such as its gimbal, doesn't turn it off.

## Keep several profiles

A profile is a setup with a name: its axes, buttons and send rate. Make one for each controller, or a
gentle one for a new pilot.

1. Press **+ New profile**. It starts as a copy of the one you see.
2. Type its name in the field beside the list, and press **Enter**.
3. Change its axes and buttons.

Pick a profile from the **Profile** list before you turn the joystick on. MCS keeps your choice for each
kind of vehicle. **Delete** removes the profile you see. **Reset to MCS's default** puts its axes, buttons
and send rate back.

To take your joystick profiles to another PC, tick **Joystick** when you
[export your setup](/guide/settings#save-or-share-your-setup).

## Change the send rate

**Send rate** is how many times a second MCS sends the sticks, from 5 to 50 Hz. The default, 25 Hz, suits
most links. Lower it if a slow telemetry radio lags. If the rate is too slow for the vehicle's own timeouts,
the panel warns you, or doesn't let you turn the joystick on.
