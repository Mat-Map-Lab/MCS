---
description: Make your own buttons, switches and logic functions, arrange the Actions tab, and choose which buttons ask first.
---

# Buttons and logic functions

Make a button that does what you need, or a logic function that watches the vehicle and warns you or
acts by itself. You also choose here what is on the Actions tab and which buttons ask first.

![A logic function wants to change the mode to Loiter in flight, and asks at the bottom right: Send or Don't send](./images/logic/ask.webp)

::: warning Logic functions can command the vehicle
A logic function or a button of yours can change the flight mode, move servos, change parameters,
arm and disarm. Test each one in the [simulator](/guide/simulator) first. Leave **Prompt for
confirmation** on unless you are sure.

Logic functions run on this PC. They stop when MCS closes or the PC sleeps, and can't command the
vehicle while the link is lost. They do not replace the [failsafes](/guide/vehicle-setup) on the vehicle.
:::

## Try it: an example from start to end

This example shows a text above 40 m, then offers to change the mode. Do it with the simulator, not
with a real vehicle.

### 1. Start the simulator

On **SIMULATE**, pick **Plane** and press **Start**. Wait until the HUD shows **Ready to Arm**.

### 2. Make a logic function

1. Open **SETTINGS › Logic Functions** and press **+ New**.
2. Name it `Above 40 m`.
3. Under **When**, add the condition **Armed** and leave it at **Yes**.
4. Add the condition **Altitude**, choose **is above (>)** and type `40`.
5. Under **Then**, add **Show text on the HUD** and type `ABOVE 40 M`.
6. Add **Play a sound** and leave it at **Chime**.

![The finished function: Armed is Yes and Altitude is above 40 m, then a text on the HUD and a chime](./images/logic/function.webp)

The sentence above the conditions says in words what the function does. Beside each condition, **now:**
shows the value at this moment. So far, this function only informs you.

7. Add one more action, **Change flight mode**, and pick **Loiter**. It shows **asks first**.

### 3. Make a button

1. Open **SETTINGS › Buttons & Switches** and press **+ Button**.
2. Name it `Loiter here`.
3. Under **When pressed**, add **Change flight mode** and pick **Loiter**.

![The button's settings: how it asks, its color, what it does when pressed, and the button itself](./images/logic/button.webp)

::: warning
The button under **Use it** is the real one. It sends to the connected vehicle.
:::

4. Open **SETTINGS › Actions tab** and find **Loiter here** at the end of the **Button bank**.
   Double-click it, or drag it to a free place.

### 4. Fly it

1. On **FLIGHT**, open the **Actions** tab.
2. Pick **Takeoff** in the mode list and press **Set Mode**. In ArduPilot's
   [TAKEOFF mode](https://ardupilot.org/plane/docs/takeoff-mode.html), a plane climbs by itself and
   then circles.
3. Click **Arm** twice. The plane takes off.
4. Above 40 m, the text shows on the HUD, the chime plays, and MCS asks whether to change the mode to
   Loiter.
5. Press **Send**. The mode changes to Loiter. If you don't answer within 20 seconds, nothing is sent.

Your **Loiter here** button does the same whenever you press it. Click it twice, because it sends
something to the vehicle.

When you are done, delete the function or untick **On**, so that it doesn't ask on a real flight.

## Logic functions

A function becomes **active** when its conditions are true. Then its actions run.

### Conditions

- Choose whether **all** or **any** of the conditions must be true.
- Conditions can use the vehicle's state, the mission, any readout, RC and servo channels, your
  buttons and switches, or another logic function.
- **Wait … seconds** makes the conditions stay true that long first. Use it for values that jump, such
  as battery voltage.
- **Vehicle** picks the vehicle to watch: the selected one, or always the same one.
- **For** limits it to fixed wing (VTOLs included) or to multirotors and helicopters.

### Actions

| Action                                                           | Notes                                    |
| ---------------------------------------------------------------- | ---------------------------------------- |
| Text on the HUD                                                  | Shows while the function is active       |
| A message, speech or a sound                                     | Speech works even with spoken alerts off |
| Set a switch, switch screen                                      | Changes only MCS                         |
| Change flight mode, return to launch, go to a waypoint           | Commands the vehicle                     |
| Set a servo or relay, change a parameter, send a MAVLink command | Commands the vehicle                     |
| Arm, disarm                                                      | Commands the vehicle. Always asks        |
| Read the mission                                                 | Never asks. Replaces the plan in MCS     |
| Write the mission                                                | Replaces the mission on the vehicle      |

Other than HUD text, an action runs **when it becomes active** or **when it stops**.

### When it asks

**Prompt for confirmation** is on for a new function. Before a vehicle command, a question shows at
the bottom right with **Send** and **Don't send**. No answer within 20 seconds means don't send.

::: warning
With **Prompt for confirmation** off, commands go to the vehicle at once, without you. Only arming and
disarming still ask.
:::

If a condition keeps going on and off, the same vehicle command isn't repeated within 30 seconds, nor
another action within 5 seconds.

### Examples, copies and sharing

**Examples…** has ready functions, such as low battery, failsafe, fence breach, weak link and high
angle of attack. Pick one and change its values to suit your vehicle.

**Export all…** and **Export this…** save functions to a file, with the buttons they use.
**Import…** adds functions from a file. Read each imported function before you fly with it.

## Buttons and switches

A **button** runs its actions each time you press it. A **switch** stays on or off, with actions for
turning on and for turning off. A logic function can also watch either one.

- **Ask first** is how the button asks. It asks only if it sends something to the vehicle.
  With **No confirmation**, the first click sends everything, arming and disarming included.
- Untick **Allow while armed** for something that belongs on the ground only.
- Several actions run in order. MCS waits up to 1.5 seconds for the vehicle's answer to each.
- For a switch, **Go back if the vehicle refuses** returns the switch when a command fails.
- **Examples…** has ready ones, such as a flight mode button, a camera trigger and a relay switch.

::: warning
All switches show off when MCS starts, whatever the vehicle is doing. After a restart, check the
relay or servo itself.
:::

### Logic Controls panel

**Logic Controls** shows all your buttons and switches, and a light for each logic function that is on.
A green light means the function is active. Add it from a tab bar's **▾** menu, in the **Settings**
column.

![The Logic Controls panel with the Loiter here button and a green light for Above 40 m](./images/logic/controls-panel.webp)

## Arrange the Actions tab

Open **SETTINGS › Actions tab**. The grid is the tab as it shows on FLIGHT.

![The Actions tab editor: the button bank on the left and the grid, with Loiter here in the top row](./images/logic/actions-tab.webp)

- **Add**: double-click a button in the **Button bank**, or drag it to a free place.
- **Move**: drag it. **Resize**: drag its corner.
- **Remove**: drag it back to the bank.
- **Change**: click it, then set its color or other choices below the grid.
- **Columns** and **Rows** set the size of the grid. **Lock grid** prevents accidental changes.
  **Default grid** starts over.

The quick mode buttons follow the vehicle type: a plane gets FBWA where a copter gets AltHold. To
keep one mode on a button, choose **Always this mode**.

### A different tab for each vehicle type

1. Press **+ New preset**. It starts as a copy of the one you see.
2. Name it, and tick the vehicle types it is for.
3. Change its grid.

MCS shows the right preset for the connected vehicle. **Main** is used for every type you didn't tick
elsewhere. What each button does is described in [Actions and modes](/guide/actions).

## Confirmations

**SETTINGS › Confirmations** lists every risky button and how it asks.

![The Confirmations page: a row per button with how it asks, whether it works while armed, and a button to try it](./images/logic/confirmations.webp)

| Choice               | How it works                                                               |
| -------------------- | -------------------------------------------------------------------------- |
| **Click twice**      | Click, then click again within 3 seconds. The default for most buttons     |
| **Click, then hold** | Click, then press and hold for the set time (0.5–10 s). Letting go cancels |
| **Confirm window**   | A window asks                                                              |
| **No confirmation**  | It acts on the first click                                                 |

- **Allow while armed**: untick it to block a button while the vehicle is armed. Arm, Disarm and
  DISCONNECT can't be blocked.
- **Ask only while armed** is for DISCONNECT: when disarmed, it acts on the first click.
- **Try it** shows how it feels and does nothing.
- **All to defaults** puts back every row except your own buttons and switches.

A [joystick button](/guide/joystick#set-up-the-buttons) for one of these asks the same way: **Click twice** means press it
twice. Most flight modes have no row, on the joystick or the screen, and change on one press.

::: warning
Think twice before you choose **No confirmation** for anything that stops the motors or servos. One
wrong click in flight can lose the aircraft.
:::
