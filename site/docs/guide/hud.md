---
description: Move, resize and hide HUD elements, add your own values, and set the tapes, the horizon and the angle of attack gauge.
---

# HUD

You decide what the HUD shows and where. Open **SETTINGS › AHRS / HUD** to change it. Changes are
saved at once and show on every HUD in MCS, except one set to a [preset](#presets). What the HUD tells
you in flight is described in [FLIGHT screen](/guide/flight).

![The HUD editor: the HUD in the middle, the elements of its left, center and right thirds listed around it](./images/hud/overview.webp)

## Choose what is behind it

Right-click a **HUD** tab. Under **Background**, pick:

- **Horizon**: sky and ground.
- **Synthetic Vision**: the [3D terrain ahead](/guide/maps#synthetic-vision).
- One of your [video streams](/guide/video#watch-behind-the-hud), by name. **Add a video stream…** opens the page where
  you set them up. After the first one it says **Edit video streams…**.

Each HUD has its own background. **Add another HUD** in the same menu gives you a second one.

## Set up the preview

- **Preview**: **Sample data** shows every element with example values. **Live vehicle** shows the
  connected vehicle.
- **Shape**: **Match FLIGHT HUD** uses the shape of your HUD panel now. The others are **4:3**,
  **16:9**, **Square** and **Tall**. Check the shapes you use, because elements keep their place as a
  percentage of the HUD.

## Move and resize

1. Drag an element to move it. Guide lines show when it lines up with the center, an edge or another
   element.
2. Scroll the mouse wheel over it to resize it.
3. Use the arrow keys for small steps of 1 pixel, or **Shift** and an arrow for 10.
4. Press **Esc** when you are done with it.

![Dragging the flight mode, with guide lines where it lines up with other elements](./images/hud/snap.webp)

Hold **Alt** while you drag to stop the snapping, or untick **Snap**. **Grid** divides the HUD
into equal parts, from 4 to 24 each way, and elements snap to its lines too.

For exact values, click an element's name in the list. You can type its size (40–300%) and its
position. The **Climb rate bar** has a **Height** and a **Width** instead of a size. **Center ↔** and
**Center ↕** put an element in the middle, and **Reset element** puts it back.

## Show or hide an element

Tick or untick the box beside its name. The lists follow the left, center and right thirds of the
HUD, so an element changes list when you move it across.

| Element                                                    | Shows                                                                           |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Heading tape**                                           | Heading                                                                         |
| **Roll indicator**                                         | Bank angle                                                                      |
| **Speed tape**, **Altitude tape**                          | Speed and altitude, with the target the autopilot is flying to                  |
| **Climb rate bar**                                         | Climb or descent, full scale at 5 m/s                                           |
| **Angle of attack**                                        | The [AOA gauge](#angle-of-attack-gauge), when the vehicle reports it            |
| **Flight path marker**                                     | Where the vehicle is really going. Hidden below 1 m/s                           |
| **Air / ground speed**                                     | Both speeds as numbers                                                          |
| **Airspeed source**                                        | **AIR** (sensor), **SYN** (estimate) or **NO SRC**                              |
| **Flight mode**, **Waypoint**                              | The mode, and the distance to the waypoint and its number                       |
| **Battery**, **GPS status**, **Telemetry link**, **Clock** | State of each                                                                   |
| **Ready / Not Ready to Arm**                               | The vehicle's pre-arm checks. Click it on FLIGHT for the reasons                |
| **EKF**, **VIBE**                                          | Health of the position estimate, and vibration. Click on FLIGHT for the details |
| **Armed state**                                            | **DISARMED**, or **ARMED** for 5 seconds after arming                           |
| **Status message**                                         | The vehicle's latest message, for 8 seconds                                     |
| **Logic function text**                                    | Text from your [logic functions](/guide/logic)                                  |

::: warning
Hiding **Status message**, **Armed state** or **Battery** hides warnings too. Leave the **Flight path
marker** centered: it is read against the horizon behind it.
:::

## Add your own value or text

1. Press **Add user item**.
2. In **Source**, search for a value, for example the distance to home. Choose **None (text only)** for
   a plain label. **Named value…** shows a value that a script on the vehicle sends by name.
3. Type the **Text** around it. Put `{value}` where the number should go: `HOME {value}`.
4. Set the decimals, alignment, color, and whether the unit shows.
5. Drag it into place.

![An own item on the HUD that shows the distance to home, with its settings beside it](./images/hud/user-item.webp)

**Hide** keeps an item for later. **Delete item** removes it, and asks first.

## Speed tape

Under **Speed tape**, choose which airspeed the tape shows:

| Choice                             | What it shows                                                                                                                             |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **Autopilot's airspeed (default)** | The airspeed the autopilot flies on. It changes by itself between the sensor and the estimate, and is dimmed when the autopilot uses none |
| **Reported airspeed**              | The airspeed the vehicle sends, even from a sensor the autopilot has stopped using                                                        |
| **Synthetic estimate**             | Ground speed minus the wind estimate, worked out by MCS                                                                                   |

### Airspeed colors

For planes and VTOLs, a colored strip shows the speed range.

![The airspeed colors settings, with the maximum, minimum and stall speeds](./images/hud/speed-colors.webp)

| Color  | Speed                               |
| ------ | ----------------------------------- |
| Yellow | Above the maximum                   |
| Green  | Between the minimum and the maximum |
| Yellow | Between stall and the minimum       |
| Red    | Below stall                         |

The speeds come from the vehicle's `AIRSPEED_MAX`, `AIRSPEED_MIN` and `AIRSPEED_STALL`
[parameters](https://ardupilot.org/plane/docs/parameters.html). You can pick another speed parameter
or enter a speed yourself. With a stall speed of 0, everything below the minimum is red.

::: warning
The colors are only as good as those numbers. Entering a speed here doesn't change the vehicle's own
limits.
:::

## Altitude tape

| Choice                              | Height                                                                                                                                                                             |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Relative (above home) (default)** | Above the home position                                                                                                                                                            |
| **Absolute (MSL)**                  | Above mean sea level                                                                                                                                                               |
| **Above terrain (AGL)**             | Above the ground below the vehicle, from the vehicle's own terrain data (`TERRAIN_ENABLE`). It shows `---` when there is none, and turns yellow when it is more than 3 seconds old |

Both tapes mark the autopilot's target with a tick or a chevron and a bar. You can change their size
or turn either off under **Target marker**.

## Angle of attack gauge

The gauge shows on the HUD when the vehicle reports its angle of attack. Set the angle where each
color starts.

![The angle of attack settings, with the angles where green, yellow and red start](./images/hud/aoa.webp)

| Zone   | Starts at (default) |
| ------ | ------------------- |
| Red    | 25°                 |
| Yellow | 15.6°               |
| Green  | 0°                  |
| Blue   | Below green         |

The angles must go up from green to red. An angle that doesn't fit isn't saved, and MCS shows the one
it uses.

::: warning
The defaults know nothing about your wing. Find the angle where your aircraft stalls, and set red
below it.
:::

To hear a warning as well, start from the **High angle of attack** example in
[Logic Functions](/guide/logic).

## Horizon

Set the colors of the sky, the ground and the horizon line, or upload a picture as the background.
The middle of the picture is the horizon. **Default colors** and **Remove image** undo it.

![The horizon settings: colors for the sky, ground and horizon line, and a background image](./images/hud/horizon.webp)

## Presets

A preset holds the place, size and visibility of the elements. The tapes' settings, colors and
angles aren't in it.

- **Save as** **Preset 1**, **2** or **3** saves the layout as it is now. MCS asks before it replaces
  one.
- Pick a preset in the list to load it.
- **Default (system)** or **Reset HUD** brings back the standard layout. Your own items are hidden,
  not deleted.
- To give one HUD a layout of its own, right-click its tab and pick a preset under **Layout**.
  **Layout in use** is the one you edit here.

To take the HUD to another PC, use a [profile](/guide/settings#profiles).
