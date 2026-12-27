---
description: Move, split and tab panels, open them in their own windows, make your own screens, and lock or reset the layout.
---

# Screens, panels and windows

Every screen in MCS is made of panels that you can move, resize, tab together or put on another
monitor. MCS saves the layout by itself as you change it.

![The FLIGHT screen with the Actions panel moved to its own column at the right of the map](./images/layout/overview.webp)

FLIGHT, MISSION, REVIEW and SIMULATE, and any screen you make, can be rearranged. **VEHICLE** and
**SETTINGS** show a small lock: they are fixed pages.

## Move a panel

Drag a panel by its tab. The shaded area shows where it will land.

![The Actions tab held over the right edge of the map, with the right side of the map shaded](./images/layout/drag.webp)

| Drop it                                 | Result                                     |
| --------------------------------------- | ------------------------------------------ |
| In the middle of another panel          | It becomes a tab there                     |
| Toward a panel's left or right side     | It gets its own space on that side         |
| Toward the top or bottom, in the middle | It gets its own space above or below       |
| On a tab bar                            | It goes between the tabs, where you let go |
| On the line between two panels          | It gets its own space between them         |

- To move a whole group of tabs, drag the empty part of its tab bar.
- To resize, drag the line between two panels.
- When the MCS window changes size, the map takes the change and the HUD keeps its shape.

Panels never float over each other. A panel is either in the screen or in a window of its own.

## Add a panel

1. Press **▾** at the right end of a tab bar, or right-click the empty part of the bar.
2. Pick a panel. It opens as a tab in that group.

![The window menu, with panels listed in columns: Flight, Mission, Review, Vehicle, Settings, Simulate and Debug](./images/layout/add-panel.webp)

The menu marks what is already open. Any panel can go on any of these screens, so you can keep
**Parameters** beside the map, for example.

When a group has more tabs than fit, use the arrows on its tab bar to reach the rest.

### More than one copy

Almost every panel can be open several times, each copy with its own settings. A second copy is titled
**Quick 2**, and so on. For another copy with the settings of one you already have, right-click the tab
of that second or later copy and choose **Add another**.

Only **Simulator** and **Joystick** are limited to one per screen. If you pick one that is already on
the screen, it moves to the group you picked it from.

### Change a map to another kind

Right-click a map's tab and choose **Map type** to turn it into a **Flight Map**, **Mission Map** or
**Log Map** in the same place.

## Close a panel

Right-click its tab and choose **Close**, or click the tab with the middle mouse button. You can add
the panel again at any time from the **▾** menu.

![A tab's right-click menu: Close, Close other tabs, Pop out this tab, Add another Flight Map, and Tab settings](./images/layout/tab-menu.webp)

The same menu has **Close other tabs**, **Pop out this tab** and, for panels that allow it, **Add
another**. A **HUD** tab also has its [**Background**](/guide/hud#choose-what-is-behind-it) there.

## Put a panel in its own window

Press **⇱** on a tab bar to open that group in its own window. You can put the window on another
monitor, resize it, minimize it or maximize it (double-click its title bar). To pop out a single tab,
right-click it and choose **Pop out this tab**.

![The Quick group in its own window, with the pin and return buttons in its title bar](./images/layout/pop-out.webp)

- **📌** keeps the window on top of MCS. It is on when the window opens.
- **⇲** puts the panels back into MCS. Closing the window does the same.

With several windows on top, the one you popped out last is in front.

You can also drag panels between windows: drag a tab from one MCS window into another and let go where
the shaded area shows it will land. A window with a single panel has no tabs: drag its **⇲** instead.

To add a panel to a window, right-click its title bar, or its tab bar if it has one.

Windows are not opened again the next time MCS starts. Their panels are then back in the screen.

## Make your own screen

Make a screen for each job: one for surveys, one for tuning, one for a second monitor.

1. Press **+** after the last screen button.
2. Choose what to start from: a copy of the screen you are on, the layout of a built-in screen, or
   **Empty**.
3. Type a name (up to 24 characters) and pick an icon.
4. Add panels. An empty screen has an **Add panel…** button in the middle.

![The menu of the plus button, with the choices for a new screen](./images/layout/new-screen.webp)

Right-click a screen's button to change it later:

| Choice             | Built-in screens | Your own screens     |
| ------------------ | ---------------- | -------------------- |
| Name and icon      | Yes              | Yes                  |
| **Duplicate**      | Yes              | Yes                  |
| **Reset … layout** | Yes              | No                   |
| **Hide …**         | Yes              | No                   |
| **Delete screen**  | No               | Yes (click it twice) |

Drag the buttons to change their order. A hidden screen comes back from the **+** menu, under
**Hidden screens**. VEHICLE and SETTINGS can be hidden too, but not renamed.

When there are too many buttons to fit, use the mouse wheel or the arrows, or press **▾** for a list
of all screens.

## Lock the layout

Press the lock button below **⚙**, at the top right, so that nothing moves by accident in flight.
It turns green. Press it again to unlock.

![The top bar with the layout lock on](./images/layout/locked.webp)

| While locked, you can't                        | You still can                    |
| ---------------------------------------------- | -------------------------------- |
| Move, add, close or pop out panels             | Switch screens and tabs          |
| Add, rename, hide, delete or reset screens     | Resize panels                    |
| Add or delete your own items in the HUD editor | Use everything inside the panels |

Windows that are already open stay open.

::: warning
The lock protects only the layout. Buttons that command the vehicle still work. How those ask first
is set in [Confirmations](/guide/logic#confirmations).
:::

## Reset

| Reset                                              | Where                                                     | What it does                                                                                                                             |
| -------------------------------------------------- | --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| **Reset FLIGHT layout** (or the screen you are on) | The **▾** menu, **⚙**, or right-click the screen's button | Puts back that one screen's panels                                                                                                       |
| **RESET SCREENS**                                  | The top bar; click it twice                               | Shows all built-in screens again, with their first order, names and layouts, and closes panel windows. Your own screens stay as they are |
| **Reset all UI…**                                  | **⚙**                                                     | Also **deletes your own screens**, so it asks again. Units, the HUD, logic functions and parameter groups are kept                       |

To keep a layout you like before you experiment, save it as a [profile](/guide/settings#profiles).
