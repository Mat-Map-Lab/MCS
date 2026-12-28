---
description: Arm, change modes, fly to a point, change altitude and speed, jump in the mission, and how MCS asks before risky commands.
---

# Actions and modes

The **Actions** tab on the FLIGHT and SIMULATE screens sends commands to the selected vehicle: arming, flight modes, mission steps, speed and altitude. The map's right-click menu sends it to a point.

![The Actions tab in flight, in Auto: Arming, Mission, Flight mode, and Speed, altitude and loiter radius](./images/actions/tab.webp)

::: warning Real commands
Every button here acts on a real aircraft when one is connected. Practice in the [simulator](/guide/simulator) first, and keep your RC transmitter in hand when you fly.
:::

## How buttons ask

A risky button doesn't act on the first click. It turns red and asks, and it goes back to normal if you do nothing.

![The Arm button after the first click, red and asking Confirm Arm?](./images/actions/confirm-arm.webp)

| Button                                                                                              | How it asks at first                                         |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| **Arm**, **Disarm**, **RTL**, **Restart Mission**, **Do Action**, **Servos Safed**, **Fly To Here** | Click, then click again within 3 seconds                     |
| **Servos Active** (makes the servos safe)                                                           | Click, then press and hold for 3 seconds. Letting go cancels |
| **Reboot Vehicle**                                                                                  | A window with **Confirm** and **Cancel**                     |

::: warning These act on the first click
Mode buttons other than **RTL**, **Set Mode**, **Execute**, **Execute Previous WP**, **Execute Next WP**, **Change Speed**, **Change Altitude** and **Set Loiter Radius** don't ask.
:::

Closing MCS asks too, in a window, while a vehicle is armed.

To change this, open **SETTINGS > Confirmations**. Each button can use **Click twice**, **Click, then hold**, **Confirm window** or **No confirmation**. Untick **Allow while armed** to make a button work only on the ground; **Arm**, **Disarm** and **DISCONNECT** don't have that box. **Try it** lets you test the choice without sending anything.

![The Confirmations page in SETTINGS: one row for each risky button, with its way of asking](./images/actions/confirmations.webp)

## Did the vehicle obey?

MCS sends the command, and the vehicle decides. Watch the result, not the button:

- The state on the tab and the HUD: **ARMED**, the mode name, the altitude.
- The [Messages tab](/guide/flight#messages): **Sent: …**, then the vehicle's answer, `ACCEPTED` or `FAILED`, often with a reason.

## Arm and disarm

1. Check that people are clear of the propellers.
2. Check that the HUD says **Ready to Arm**. If not, see [Why won't it arm?](/guide/flight#why-won-t-it-arm)
3. Choose the mode to start in.
4. Click **Arm** twice. The box beside it turns to **ARMED**, and the button becomes **Disarm**.

The motors may start to turn as soon as the vehicle is armed. In a mode such as Takeoff or Auto, it may take off at once. What each vehicle needs is in ArduPilot's guide to [arming the motors](https://ardupilot.org/copter/docs/arming_the_motors.html).

**Force** applies to the next **Arm** or **Disarm** only, and then unticks itself. With it, **Arm** skips the pre-arm checks, and **Disarm** works in flight.

::: danger Force can drop the aircraft
**Disarm** with **Force** stops the motors even in the air. A copter falls. Use it only when that is better than letting it go on flying.
:::

## The safety switch

The last button on the arming row shows the autopilot's safety switch and changes it, like the button on the vehicle itself.

| Button                   | State                                                          |
| ------------------------ | -------------------------------------------------------------- |
| **Servos Safed**, red    | Safety is on. The motors are blocked and the vehicle won't arm |
| **Servos Active**, green | Safety is off. Servos and motors are live                      |
| **No safety switch**     | The vehicle doesn't report one                                 |

Parameters on the vehicle can keep some control surfaces working while safety is on. See ArduPilot's [safety switch](https://ardupilot.org/copter/docs/common-safety-switch-pixhawk.html) page.

::: danger Never make the servos safe in flight
It stops the motors and servos. That is why this button must be held.
:::

## Change the flight mode

- **A mode button** switches at once. The buttons follow the vehicle type: a plane has **Auto**, **Loiter**, **RTL**, **FBWA**, **Manual**, **QLoiter** and **QLand**; a copter has **Auto**, **Loiter**, **RTL**, **AltHold**, **Stabilize**, **Land** and **Brake**. The mode in use is highlighted.
- **Any other mode**: pick it in the list, then press **Set Mode**. The list shows the vehicle's mode until you pick another, and again as soon as the vehicle changes mode.

**QLoiter** and **QLand** are for QuadPlanes. ArduPilot describes every mode for [Plane](https://ardupilot.org/plane/docs/flight-modes.html), [Copter](https://ardupilot.org/copter/docs/flight-modes.html) and [Rover](https://ardupilot.org/rover/docs/rover-control-modes.html).

::: tip Taking off a plane
Choose **Takeoff** in the list, press **Set Mode**, then arm. The plane climbs to the altitude in `TKOFF_ALT` and circles until you change the mode. See ArduPilot's [Takeoff mode](https://ardupilot.org/plane/docs/takeoff-mode.html).

To take off and fly a mission with a plane or a copter, see [Fly the mission](/guide/missions#fly-the-mission).
:::

To fly by hand with a gamepad or joystick, see [Joystick](/guide/joystick).

::: warning RTL doesn't always land
By default, a plane returns home and [circles there](https://ardupilot.org/plane/docs/rtl-mode.html) until you act. What yours does depends on its parameters: try it before you need it.
:::

## Fly To Here

Sends the vehicle to a point on the map. It works with ArduPilot vehicles, not with PX4.

![The map's right-click menu, with Fly To Here and Fly To Here Alt…](./images/actions/map-menu.webp)

1. Right-click the point on the map.
2. Choose one:
   - **Fly To Here** keeps the present altitude. Click it again to confirm.
   - **Fly To Here Alt…** asks for the altitude. Type it, check whether it is **Relative** (above home), **MSL** (above sea level) or **Terrain** (above the ground), and press **Fly**. This button acts on the first click.

![The Fly To Here window: the position, an altitude of 80 m, Relative, and the Fly button](./images/actions/fly-to-alt.webp)

MCS switches the vehicle to **Guided** and sends the point. If the vehicle doesn't report Guided within 3 seconds, no point is sent, and **Messages** says so. A green pin marks the point. A plane circles it and a copter hovers over it. For a plane, a dashed green circle shows the loiter radius.

![A plane circling the green pin in Guided, with its mission in yellow](./images/actions/guided.webp)

The vehicle stays there until you change the mode. **Auto** takes it back to its mission.

::: warning Look at the path, not only the point
MCS doesn't check for buildings, hills or fences on the way. Choose an altitude that clears everything between the vehicle and the point.
:::

## Change altitude, speed or loiter radius

Type the value, then click the button. It stays gray until the box holds a value.

| Row                       | What it does                                                                                                                                         |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Airspeed** or **Speed** | Sets the target speed: airspeed on planes, ground speed on other vehicles. ArduPlane takes it only in Auto and Guided; in other modes a ⚠ shows here |
| **Altitude**              | Sets a new target altitude and leaves the destination alone. **Relative** is above home, **MSL** above sea level, **Terrain** above the ground       |
| **Loiter radius**         | Writes the vehicle's loiter radius parameter, so it is still there on the next flight. Needs the parameters to have been read                        |

The gray number in the speed and altitude boxes is the present value. **Terrain** needs terrain data on the vehicle.

**Change Altitude** works only with ArduPlane, QuadPlanes included. For other vehicles it's disabled, because they would accept it and keep their altitude. For a copter, use [**Fly To Here Alt…**](#fly-to-here) instead.

## Jump to a mission item

These need a mission on the vehicle. The heading shows the current item.

- Pick an item in the list and press **Execute** to make it the current one.
- **Execute Previous WP** and **Execute Next WP** move one item back or ahead.
- **Restart Mission** goes back to item 1 and starts the counts of the DO_JUMP items over. The flight mode stays.

In **Auto**, the vehicle heads for the new item at once. In any other mode nothing moves until you switch to **Auto**. Items count every command, not only waypoints, as in the [mission table](/guide/missions).

## Other commands

**Reboot Vehicle** restarts the autopilot. It refuses while armed, and the link drops for a few seconds.

**Do Action** sends one ready-made command from a list: calibrate the gyros, start the mission, set home, turn the geofence on or off, use a gripper, reset the battery level, and more. Pick it in the list, then click **Do Action** twice.

::: danger Read the choice before you confirm
The list includes **Flight termination**, **Engine stop**, **Parachute: release** and **Format the SD card**. Each does what it says. Flight termination stops the motors in flight. **Start mission** switches to Auto, and an armed vehicle can [take off or drive off at once](/guide/missions#fly-the-mission).
:::

## Arrange the tab

**SETTINGS > Actions tab** changes which buttons are there, their places and their colors, with a different set for each vehicle type if you like. Right-click the **Actions** tab and open **Buttons shown** to pick one set for that tab. You can add buttons of your own from [Buttons and logic functions](/guide/logic).
