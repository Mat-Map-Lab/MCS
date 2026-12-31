---
description: Plan a mission on the map and in a table, check it against the terrain, and write it to the vehicle.
---

# Missions

The MISSION screen is where you plan what the vehicle flies in Auto: takeoff, waypoints, loiters, jumps
and landing. You can plan with no vehicle connected, save the mission to a file, and write it later.

![The MISSION screen: the map with a numbered route from takeoff to landing, the mission table below it, and a graph of height above the terrain](./images/missions/overview.webp)

- **Mission Map** (top): the mission drawn over the map, with the tools on the left.
- **Elements** (right of the map): the mission's surveys, runways, ground stations and overlays. See
  [Elements](#elements).
- **Mission** (bottom left): the same mission as a table. Its tabs are **Command**, **Fence** and
  **Rally**. A dot on a tab means that list has changes you haven't written or saved.
- **Mission Graph** (bottom right): the mission from the side, against the ground.

The **File** and **Edit** menus at the top left of the window act on the whole mission: see
[Save, open and import files](#save-open-and-import-files).

This page covers the **Command** tab. For the others, see [Fence and rally points](/guide/fence-rally),
[Surveys](/guide/surveys) and [3D view](/guide/view-3d).

## Elements

The **Elements** panel lists the surveys, runways, ground stations and overlays in one place. Click one, in
the list or on the map, and its settings show below. Drag the bar between the two to give the list more or
less room; double-click it to go back.

| To do this         | Do this                                                                                     |
| ------------------ | ------------------------------------------------------------------------------------------- |
| Add one            | **+ Add**, or the tools on the map                                                          |
| Hide it on the map | Click the eye on its row. What it does in the mission stays: a hidden survey is still flown |
| Lock it on the map | Click the padlock on its row, or right-click it in the list or on the map and choose **Lock**. See below |
| Delete it          | **✕** on its row, or right-click it in the list or on the map. Undo brings it back          |

A locked element can't be moved, changed or deleted on the maps, so a stray click or drag does nothing to it. You
can still click it to select it, and change or delete it in **Elements**. The lock is saved in the `.mission` file.

The Delete key still works: with a locked survey's waypoints selected, it deletes the whole survey. Box and lasso
select leave those waypoints out.

**Home** is always there, as the first ground station. Its padlock keeps the home position where it is on the maps;
you can still type it in the **Mission** panel, or press **Use vehicle home** there.

Each kind has its own page: [Surveys](/guide/surveys), [Runways](/guide/runways),
[Ground stations](/guide/ground-stations) and [Overlays](/guide/overlays).

## A mission from takeoff to landing

This example is for a plane at Meigs Field, Chicago, where the MCS simulator starts. Start a simulated
plane first (see [Simulator](/guide/simulator)); nothing here needs a real aircraft.

1. Open **MISSION**. If a mission is already there and you don't need it, choose **File** > **New mission**.
2. Press **Use vehicle home**. Row **H** in the table takes the vehicle's home position and altitude.
3. Pick the **Waypoint** tool on the map. Click the map once for each item: once near the runway, then around the
   lake and back to the runway. You need 8 items.
4. In the table, set each row's **Command** and values:

   | #   | Command      | Where                                 | Alt (m) | Other values                                                |
   | --- | ------------ | ------------------------------------- | ------- | ----------------------------------------------------------- |
   | 1   | TAKEOFF      | No position                           | 60      | Takeoff pitch 12                                            |
   | 2   | WAYPOINT     | 700 m north of the field              | 100     |                                                             |
   | 3   | WAYPOINT     | 750 m farther east, over the lake     | 120     |                                                             |
   | 4   | LOITER_TURNS | 1 km south of waypoint 3              | 120     | Turns 2, Radius 120, Exit tangent 1                         |
   | 5   | DO_JUMP      | No position                           |         | Jump to # 2, Repeat 1: flies waypoints 2 to 4 one more time |
   | 6   | WAYPOINT     | 1.4 km south of the field             | 80      |                                                             |
   | 7   | WAYPOINT     | 1.1 km south, in line with the runway | 60      | The start of the approach                                   |
   | 8   | LAND         | On the runway                         | 0       |                                                             |

5. Leave **Frame** at **Rel**, so every altitude is above home.
6. Press Esc to put the tool down. Drag any marker that isn't where you want it.
7. Look at the **Angle** column for leg 7 → 8. This is the approach slope: here, about −3°. If it's
   steep, move waypoint 7 farther out or lower it.
8. Look at the **Mission Graph**. The route should stay above the **Clearance** line everywhere except
   takeoff and landing.
9. Press **⇧ Write**. The button fills as items are sent, and the dot on **Command** goes away.
10. Press **⇩ Read** to check that the vehicle holds the same mission and the same home. See
    [Check the mission before you fly](#check-the-mission-before-you-fly).

To fly it, see [Fly the mission](#fly-the-mission).

ArduPilot's own advice on approaches and touchdown is in
[Automatic Landing](https://ardupilot.org/plane/docs/automatic-landing.html). It suggests starting with a
slope no steeper than 10%.

## Set home

Home is row **H**. Altitudes in the **Rel** frame are measured from it, so set it first. Use any of these:

- Press **Use vehicle home**.
- Pick the **Home** tool and click the map.
- Right-click the map and choose **Set home here**.
- Drag the home marker, or type in row **H**.

When you move home on the map, its altitude becomes the ground height there, if MCS has terrain for the
place. Home's altitude is always above sea level.

::: warning
ArduPilot sets the real home where the vehicle is when it arms, and measures relative altitudes from there
(see [Planning a mission](https://ardupilot.org/copter/docs/common-planning-a-mission-with-waypoints-and-events.html)).
Put the mission's home where you will arm. If the two differ in height, the terrain check is wrong by the same
amount.
:::

## Add, move and insert waypoints

| To do this                   | Do this                                                                                |
| ---------------------------- | -------------------------------------------------------------------------------------- |
| Add at the end               | With the **Waypoint** tool on, click the map                                           |
| Insert between two waypoints | Click **⊕** in the middle of the leg. It shows when the mouse comes near; with a finger or a pen, all of them show. The new altitude is the average of its neighbors |
| Insert after a certain item  | Select it, right-click the map, **Insert waypoint after selected**                     |
| Move                         | Drag the marker, or type **Lat** and **Lon**                                           |
| Change the order             | Drag the row by its number, or use **↑** and **↓**                                     |
| Delete                       | **✕** on the row, the Delete key for everything selected, or right-click the marker    |
| Reverse part of a route      | Select three or more rows, right-click them, **Reverse selected**                      |
| Swap two items               | Select exactly two, right-click them, **Swap selected**                                |
| Shorten a route              | Select three or more waypoints in a row, right-click them, **Shortest route**          |
| Undo, redo                   | Ctrl+Z and Ctrl+Y, or the **Edit** menu, which names the step                          |

The **Edit** menu has the same actions for what is selected. There is one undo history for the whole
mission: commands, fence, rally points, elements and imports, with the last 200 steps. The **Undo History**
panel lists them, and a click on a step goes back to it.

### Pick up and put down a tool

No tool is on until you pick one. It stays on while you click, drag and zoom that map. Press Esc, or click
anywhere outside the map, to put it down. While you draw an area, Esc or a click outside the map finishes it
first.

A button with a small arrow stands for a group of tools. Click the button to use the tool in its picture, the
one you used last. While you use it, the button shows its name. Click the arrow, or right-click the button,
for the whole group:

| Group       | Its tools                                                                    |
| ----------- | ---------------------------------------------------------------------------- |
| **Places**  | **Rally point**, **GCS** (ground station), **RWY** (runway)                  |
| **Survey**  | **Survey polygon**, **Survey circle**, **Survey line**                       |
| **Fence**   | **Inclusion**, **Exclusion**, **Incl. circle**, **Excl. circle**, **Return** |
| **Overlay** | **Overlay area**, **Overlay line**, **Overlay point**                        |

New waypoints get the **Default Alt** and the frame next to it. A jump keeps pointing at the same item
when you insert, delete or reorder rows.

Right-click the map for everything you can add there. Right-click a leg to lock it.

![The map's right-click menu over a leg, with entries for waypoints, geofences, rally points, surveys, runways, overlays and leg locks](./images/missions/leg-menu.webp)

### Select several items

- Click a marker or row. Ctrl+click adds or removes one; Shift+click takes a range; Ctrl+A takes all.
- Click a leg to select the waypoints at both ends.
- Use the **Box** or **Lasso** tool to select by area. Hold Ctrl to add to the selection.
  Shift+drag draws a box without picking the tool.

Drag one of the selected markers to move them all.

## Read the table

Each column has one meaning and never changes it. **Radius** is always a radius, whichever command the
row holds. A column shows only while some item uses it, and **–** means the command has no such value.

![The mission table: one column each for radius, turns, jump target, repeat, accept radius and so on, with dashes where a command does not use a column](./images/missions/columns.webp)

| Column               | Meaning                                                                                                               |
| -------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Hold (s)             | How long to stay at the point                                                                                         |
| Radius (m)           | Loiter radius. Negative flies counterclockwise                                                                        |
| Turns                | Number of loiter turns                                                                                                |
| Jump to #, Repeat    | The item to jump to, and how many times. −1 repeats forever                                                           |
| Accept radius (m)    | How close counts as reaching the waypoint                                                                             |
| Pass radius (m)      | Fly past the point by this much                                                                                       |
| Exit tangent         | 1 leaves the loiter where the circle points at the next waypoint, so the leg starts straight                          |
| Entry tangent        | Flies into the loiter along its circle. See [Fly into a loiter along its circle](#fly-into-a-loiter-along-its-circle) |
| Takeoff pitch (°)    | Climb angle during takeoff: the lowest with an airspeed sensor, the highest without one                               |
| Abort alt (m)        | Height to climb to if a landing is aborted                                                                            |
| Lat, Lon, Alt, Frame | The position, the altitude and what the altitude is measured from                                                     |
| Dist, Bearing, Angle | The leg that ends at this waypoint: length, true bearing and climb angle                                              |

- **A faint number** means the item holds 0 and the autopilot chooses. MCS shows the value it
  will use. In the picture, 50 is the plane's own waypoint radius.
- **A small yellow dot** beside a row's number means the item holds values that no column shows. Hold the
  pointer over the number to see them. MCS keeps them and writes them back unchanged.
- **Raw P1–P4** swaps the named columns for the four raw MAVLink parameters, so you can read or set
  anything.

![A mission table where item 3 has a yellow dot left of its number, and the hint over it lists the value that no column shows: P4 = 90](./images/missions/badge.webp)

Changing a row's command clears its values. To fit a column to its content, double-click the edge of its
header. To see positions as DMS, UTM or MGRS, change **Position** in **SETTINGS** > **General**, or
right-click a position to copy or enter it in another format.

### Change values

Type in a cell, or click in it and turn the mouse wheel. Shift makes the step ten times bigger, Ctrl ten
times smaller.

To change one column in several rows at once:

1. Click the cell in the first row.
2. Ctrl+click the same column in the other rows, or Shift+click for a range.
3. Click one of the marked cells again, type the value and press Enter. Every marked cell gets it. The wheel instead moves each one by the same amount.

![Three altitude cells in different rows, outlined together and all showing 110](./images/missions/multi-edit.webp)

It undoes as one step. This works for **Command**, the parameters, **Alt** and **Frame**.

## Choose what altitudes are measured from

| Frame   | Altitude is                                                                 |
| ------- | --------------------------------------------------------------------------- |
| **Rel** | Above home. The usual choice                                                |
| **Abs** | Above mean sea level                                                        |
| **Ter** | Above the ground under the vehicle. It climbs and descends with the terrain |

::: warning
Changing the frame keeps the number. An altitude of 100 stays 100, but now means a different height. The
**Frame** list in the header changes every item at once.
:::

**Ter** needs terrain data for the area, and `TERRAIN_ENABLE` set to 1 in the vehicle (a copter can use a
rangefinder instead). MCS warns you if the vehicle's parameters say it's off. See ArduPilot's
[Terrain Following](https://ardupilot.org/plane/docs/common-terrain-following.html).

## Set legs exactly, and lock them

You can type into **Dist**, **Bearing** and **Angle**. MCS moves the waypoint at the far end of the leg to
match.

Click a padlock to keep a value while you edit the rest. You can lock a position, an altitude, or a leg's
distance, bearing or climb angle. The padlock in a header locks the whole column.

![The right side of the mission table: altitude 120 locked on waypoint 3, and the bearing of leg 3 to 4 locked at 174 degrees](./images/missions/legs.webp)

When a change can't be made without breaking a lock, MCS leaves the mission alone and tells you to unlock
something. **Unlock selected** clears the locks on the selected rows. Locks help you plan: they're saved in the
`.mission` file but never sent to the vehicle.

### Line up on a runway

Draw the runway with the map's **RWY** tool (under **Places**), then hold the approach's waypoints on it. They stay on its centerline,
and on its glide path if you set one. See [Runways](/guide/runways).

## Common commands

| Command                 | What it does                                                                                                         |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------- |
| TAKEOFF                 | Climbs to its altitude. Make it the first item. It has no position                                                   |
| WAYPOINT                | Flies to a point                                                                                                     |
| LOITER_TURNS            | Circles a number of times, then goes on. On a plane, under one turn, the map draws only the part of the circle flown |
| LOITER_TIME             | Circles or holds for a time. Planes use only the sign of **Radius** here, so MCS shows the number in yellow          |
| LOITER_UNLIM            | Circles or holds until you take over. Items after it aren't flown                                                    |
| DO_JUMP                 | Goes to another item a set number of times, then carries on with the next one                                        |
| DO_CHANGE_SPEED         | Changes the target speed                                                                                             |
| RETURN_TO_LAUNCH        | Goes to home, or to a rally point if one is set                                                                      |
| LAND                    | Lands at its position                                                                                                |
| VTOL_TAKEOFF, VTOL_LAND | Takeoff and landing for a QuadPlane                                                                                  |

ArduPilot explains each one in
[Mission commands](https://ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html).

### Choose the vehicle type

The commands on offer depend on the vehicle type. A connected ArduPilot vehicle sets it by itself. With nothing
connected, or with PX4, pick **Plane / QuadPlane**, **Copter**, **Rover** or **Sub** in the list at the top of the
**Mission** panel before you start. The line under the table shows the type after **Planned for**.

The type also decides [the line a long leg follows](#the-line-a-long-leg-follows).

### The line a long leg follows

On a map of the round Earth, the shortest way between two waypoints is a great circle. ArduPilot vehicles don't fly
exactly along it, and Plane's line isn't quite Copter's. MCS uses the line of the vehicle type the mission is planned
for: on the maps, for **Dist** and **Bearing**, in the **Mission Graph** and when it checks the terrain.

On short legs you see no difference. On a leg of 100 km due east at 45° north, the line is about 200 m from the great
circle; on one of 1,000 km, about 20 km. To see how far apart the lines are, turn on
[**Leg comparison**](/guide/maps#compare-the-lines-of-long-legs) in **Layers**.

- **Copter, Rover and Sub** measure from where the vehicle first knew its position. MCS takes the mission's home for it, so
  [set home](#set-home) where you will start. Without a home, MCS uses the great circle.
- **PX4**: while a PX4 vehicle is connected, MCS uses the great circle.
- Connecting a vehicle of another type can change the line, the distances and the terrain check. It moves no waypoint.

The lines come from ArduPilot's source, for example
[Plane's](https://github.com/ArduPilot/ardupilot/blob/master/libraries/AP_L1_Control/AP_L1_Control.cpp). They don't
include wind or the turns at waypoints.

## Fly into a loiter along its circle

A plane flies straight at a loiter's center and starts circling where it meets the circle, so it arrives
across the circle and swings wide before it settles. A waypoint on the circle's edge, where the leg in just
touches the circle, makes it arrive already on the circle and heading along it. **Entry tangent** places that
waypoint for you. It's for ArduPlane, on LOITER_TURNS, LOITER_TIME and LOITER_UNLIM.

![A LOITER_TURNS with Entry tangent ticked: its row is numbered 3–4, and on the map the leg from waypoint 2 meets the circle's edge](./images/missions/entry-tangent.webp)

1. Tick **Entry tangent** on the loiter's row. The column is next to **Exit tangent**.
2. MCS adds a waypoint before the loiter, on its circle, where the leg from the point before touches it.
3. Set the loiter's **Radius** as usual. A negative radius flies counterclockwise, and the waypoint moves to
   the other side of the circle to match.

How it behaves:

- The loiter and its entry waypoint are one row in the table, numbered with both items (for example **3–4**).
  The vehicle gets two items: the waypoint, then the loiter.
- The waypoint has no marker on the map. It moves by itself when you move the loiter, change its radius or
  direction, or change what is flown before it. Moving or deleting the loiter takes the waypoint with it.
- If the item before is a loiter with **Exit tangent** 1, the waypoint goes on the line that touches both
  circles, so the plane flies from one circle straight onto the next.
- The waypoint is at the loiter's altitude. Its **Accept radius** is half the loiter's radius (255 m at
  most), and its **Pass radius** is 0, so the plane hands over to the loiter just before the circle.
- A radius of 0 or ±1, and every LOITER_TIME, flies the vehicle's WP_LOITER_RAD. MCS places the waypoint on
  that circle: 60 m until the vehicle's own value has been read.
- If the point before is inside the circle, there is no waypoint until it's outside again.
- Untick **Entry tangent** to take the waypoint away.

ArduPilot's
[mission commands page](https://ardupilot.org/plane/docs/common-mavlink-mission-command-messages-mav_cmd.html)
describes how a plane leaves a loiter (**Exit tangent**) but not how it enters one. Check the first flight
of a new mission in the [simulator](/guide/simulator).

### LOITER_TO_ALT: place the waypoint yourself

LOITER_TO_ALT has no **Entry tangent**. The plane climbs or descends toward a loiter's altitude on the way
in, as its own climb and sink settings allow (TECS). An entry waypoint has to be at some altitude, and
whichever one MCS picked would change where and how steeply the plane climbs. That's your decision, so MCS
leaves it to you.

To enter a LOITER_TO_ALT along its circle:

![A LOITER_TO_ALT with a waypoint placed by hand on the edge of its circle, where the leg from the waypoint before touches it](./images/missions/loiter-to-alt-entry.webp)

1. Add a **WAYPOINT** just before the LOITER_TO_ALT.
2. Drag it onto the edge of the loiter's circle, at the point where the line from the waypoint before just
   touches the circle. With a positive **Radius** (clockwise) the circle is on your right as you fly in; with
   a negative one (counterclockwise), on your left.
3. Give it the altitude you want the plane to reach the circle at. At the altitude before, the plane flies
   in level and climbs on the circle. At the loiter's altitude, it climbs on the way in as far as its
   settings let it, then finishes on the circle.
4. Optionally set its **Accept radius** to about half the loiter's radius, as **Entry tangent** does.

If you move the loiter or change its radius later, move this waypoint too: MCS doesn't keep it on the
circle.

## Check the mission against the terrain

MCS compares the route with ground heights and marks where it gets too low: **yellow** within the caution
distance, **red** where it goes into the ground. The marks show in the **Alt** column, as **!** on the
map, and on the graph. Click a mark on the map to select the waypoint.

![Waypoint 3 moved over downtown at 30 m: red marks on the map, red altitude cells in the table, and red marks on the graph where the route meets the ground](./images/missions/terrain-check.webp)

The caution distance is 30 m until you change **Terrain caution distance** in **SETTINGS** >
**General**.

The way home after a RETURN_TO_LAUNCH is checked too. For a plane that returns to home, MCS uses the vehicle's own
return altitude, [`RTL_ALTITUDE`](https://ardupilot.org/plane/docs/rtl-mode.html) (`ALT_HOLD_RTL` before ArduPlane
4.5). Until it has read that from the vehicle, it assumes 100 m above home, ArduPilot's default. If yours is
different, connect the vehicle before you rely on this part of the check.

::: warning
The ground heights are stored elevation data, from the source chosen under **Terrain heights** in
**SETTINGS** > **General**. Towers, wires, cranes and new buildings aren't checked, and the heights
themselves have errors. Look at the site, and keep a margin.
:::

The **Mission Graph** follows the whole route as flown, with each jump taken once. Pick what it shows from
its list: **Height above terrain**, **Altitude and terrain**, **Climb / descent angle**,
**Distance from home**, **Elevation angle from home** or **Turn at each waypoint**. Move the pointer along
it to see that place on the map; click to select the nearest waypoint.

## Read from and write to the vehicle

**⇩ Read** and **⇧ Write** work on the list whose tab is open: the commands, the fence or the rally
points. To do several at once, choose **File** > **Write to vehicle…** or **Read from vehicle…** and tick the
lists. For Write, the ones you changed are ticked already, except an empty one; for Read, all three are.

- Write replaces the vehicle's whole list. Writing an empty list clears it.
- Read replaces the list on the screen. Undo brings back what was there.
- If the vehicle already holds the same list, Read changes nothing and says so. Your surveys and locks stay.
- When MCS connects, it reads the vehicle's lists. They go into the mission only where it is empty, so
  your work isn't replaced.

On a slow or poor radio link, press **⇧ Write Fast** instead. It sends several items at a time and doesn't
wait for the vehicle to ask for each one. Like Write, it replaces the whole list, and it is done only when
the vehicle confirms.

If the vehicle is armed, the button you press turns into **ARMED: write?**. Press it again to
send, or leave it alone to cancel.

::: warning
Writing while the vehicle flies in Auto changes the route under it. Know which item it's flying, and be
ready to take over.
:::

### Check the mission before you fly

Do this at the takeoff spot, once the vehicle has a GPS fix.

1. Press **⇧ Write** and wait for the button to finish filling.
2. Press **⇩ Read**. A message at the bottom of the window says what MCS found:

   ![The message after a Read: the mission is identical, but the vehicle's home is away from the mission's](./images/missions/read-check.webp)

| Message                                                                | What it means                                                                                                         |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **The mission on the vehicle is identical: no changes. Home matches.** | The vehicle holds your mission, and its home is within 10 m of yours, and 5 m in height                          |
| **…but the vehicle's home is 220 m from this mission's and 15 m higher**   | The mission is right, but the vehicle's home isn't where you planned it                                               |
| **…The vehicle has no home yet**                                       | The mission is right. Wait for a GPS fix, then read again                                                             |
| **Commands read: 12 items**                                            | The vehicle's mission was different, and has replaced yours. Undo brings yours back, so you can write it    |
| **The vehicle has no home yet: the mission keeps its own.**               | The vehicle's mission was different, and has replaced yours, except its home. Wait for a GPS fix, then read again |

3. If home is off, press **Use vehicle home**. Then look at the **Mission Graph** again: altitudes in the
   **Rel** frame are measured from home, so the whole route has moved up or down with it. If that changed
   the mission, as it can for a survey, write it again.

Read can't check the home you wrote. ArduPilot doesn't keep it: it answers with the home it has now, and
sets home again when it arms. The box on the map [follows it](/guide/maps#compare-the-mission-with-the-vehicle), so look
there again after you arm.

### If a write fails

A message such as **Write commands failed: …** gives the reason. It's in the **Messages** tab too.

::: warning
After a failed write, the vehicle may hold a mix of the old list and the new one. Don't fly it: if the vehicle is
in Auto, switch to another mode. Write again until MCS says the list is written, such as **Commands written**.
:::

| The message has                     | What to do                                                                                                                   |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `did not respond`, `upload stalled` | The link is too weak or was lost. Check it, move closer, then write again or try **⇧ Write Fast**                            |
| `NO_SPACE`                          | The vehicle is still starting, or the list is too long. Wait a few seconds and write again. If that doesn't help, shorten it |
| `its confirmation lost on the way`  | The vehicle may have the whole list. Press **⇩ Read** to check. If it isn't identical, undo and write again                  |

If you wrote several lists at once, the ones after the failed one weren't sent.

ArduPilot holds about 650 mission items. With an SD card, the `BRD_SD_MISSION` parameter makes room for more: see
[Planning a mission](https://ardupilot.org/copter/docs/common-planning-a-mission-with-waypoints-and-events.html).
To shorten a survey, use a wider **Spacing**, or split it into two missions.

### Edit from FLIGHT

1. Press **Edit mission** on the map, or in its right-click menu. The map gets a frame and the planning tools. The
   frame is amber, with a warning, while the vehicle is armed.
2. Make your changes. They are only in MCS so far: the vehicle still has its old mission.
3. Open the **Mission** tab and press **⇧ Write**, or choose **File** > **Write to vehicle…**. With several
   vehicles, it goes to the one named after **For** in the **Mission** panel.
4. Press **Done** to put the map back.

::: warning Done doesn't send anything
**Done** only closes the tools. Until you write, the vehicle flies its old mission, and the box on the map says
[**Mission differs from vehicle**](/guide/maps#compare-the-mission-with-the-vehicle).
:::

## Fly the mission

These steps are for ArduPilot. Try the mission in the [simulator](/guide/simulator) first. How to arm and change
modes is in [Actions](/guide/actions).

Before each flight:

1. [Check the mission](#check-the-mission-before-you-fly) at the takeoff spot.
2. Keep people away from the vehicle and its path. Have your transmitter in hand, and know which mode you will
   switch to if something goes wrong.
3. On **FLIGHT**, look at the current item, in the **Mission** heading on the **Actions** tab. If it isn't the first
   one, click **Restart Mission** twice.
4. Wait for **Ready to Arm** on the HUD.

### Plane

1. Make TAKEOFF the first item. For a QuadPlane that takes off straight up, use
   [VTOL_TAKEOFF](https://ardupilot.org/plane/docs/quadplane-auto-mode.html).
2. Point the plane in the takeoff direction, into the wind if you can.
3. Press **Auto**.
4. Click **Arm** twice.

::: danger The motor can start as soon as you arm
With ArduPilot's default settings, the takeoff doesn't wait for a throw. For a hand launch, set up the `TKOFF_THR_`
parameters first: see [Automatic takeoff](https://ardupilot.org/plane/docs/automatic-takeoff.html).
:::

### Copter

By default, a copter [can't be armed in Auto](https://ardupilot.org/copter/docs/auto-mode.html). It also waits on
the ground in Auto until you tell it to start.

1. Make TAKEOFF the first item. Without it, an armed copter on the ground refuses Auto and says
   [`Auto: Missing Takeoff Cmd`](https://github.com/ArduPilot/ardupilot/blob/master/ArduCopter/mode_auto.cpp).
2. Hold the throttle stick all the way down.
3. Press **Loiter**, wait until the HUD still says **Ready to Arm** in that mode, then click **Arm** twice. The
   propellers start to turn. Stabilize doesn't need a GPS position, so the copter can be ready there and still
   refuse to arm in Loiter with `Need Position Estimate`.
4. Press **Auto**.
5. Start the mission in one of two ways:
   - Raise the throttle.
   - With no throttle stick, as in the simulator: in the **Actions** tab, pick **Start mission** in the list beside
     **Do Action**, then click **Do Action** twice.

![A copter just after takeoff: Start mission is picked beside Do Action, the mode is Auto, and it is flying to waypoint 2](./images/missions/start-mission-copter.webp)

The copter takes off at once. Don't wait long between the steps: a copter left on the ground with the throttle down
disarms itself after a few seconds
([`DISARM_DELAY`](https://ardupilot.org/copter/docs/parameters.html#disarm-delay)). If it does, start again at step 3.

::: danger It can take off when you press Auto
This happens if the throttle isn't all the way down, or if you
[raised it at any time after arming](https://github.com/ArduPilot/ardupilot/blob/master/ArduCopter/system.cpp) in Loiter or AltHold, even if it is down
again. **Start mission** also switches to Auto by itself, so in another mode it starts the takeoff too.
:::

The [`AUTO_OPTIONS`](https://ardupilot.org/copter/docs/parameters.html#auto-options) parameter can allow arming in
Auto, and a takeoff without raising the throttle. With both on, a copter takes off as soon as you arm it in Auto.

### Rover and boat

1. Press **Hold** or **Manual**, then click **Arm** twice.
2. Press **Auto**. The vehicle [drives off at once](https://ardupilot.org/rover/docs/auto-mode.html). A rover needs no
   TAKEOFF.

### Stop it, and go on

To stop the mission, change the mode: for example **Loiter** or **RTL** for a plane or a copter, **Hold** for a rover.
**Auto** goes on with the item it was at. If the mission had already ended, Auto
[starts it again](https://github.com/ArduPilot/ardupilot/blob/master/libraries/AP_Mission/AP_Mission.cpp) from the first item, also in the
air. To begin with the first item each time you enter Auto, set
[`MIS_RESTART`](https://ardupilot.org/copter/docs/parameters.html#mis-restart) to 1.

::: warning A copter in Loiter obeys the throttle stick
Put the stick in the middle before you switch: below the middle, the copter
[descends](https://ardupilot.org/copter/docs/altholdmode.html). With no throttle stick, as in the simulator, use
**RTL**.
:::

### When the mission ends

| Vehicle | After the last item                                                                                                                                        |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Plane   | [Switches to RTL](https://ardupilot.org/plane/docs/auto-mode.html), unless the last item goes on forever, such as LOITER_UNLIM                             |
| Copter  | [Stops at the last waypoint](https://ardupilot.org/copter/docs/auto-mode.html) and stays in the air until you take over. End with RETURN_TO_LAUNCH or LAND |
| Rover   | Stops and holds. [`MIS_DONE_BEHAVE`](https://ardupilot.org/rover/docs/parameters.html#mis-done-behave) can change that                                     |

## Save, open and import files

The **File** menu acts on the whole mission, whichever tab or screen is open. Its first line names the file and
says when it has unsaved changes.

| Menu item                             | What it does                                                                                                                     |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| **New mission**                       | Starts an empty one                                                                                                              |
| **Open mission…** (Ctrl+O)            | Opens a `.mission` file in place of what is there                                                                                |
| **Save mission** (Ctrl+S)             | Saves everything in one `.mission` file: commands, fence, rally points, surveys, runways, ground stations, overlays and locks     |
| **Save mission as…** (Ctrl+Shift+S)   | The same, in another file                                                                                                        |
| **Import into mission…** (Ctrl+I)     | Adds parts of another file to this mission                                                                                       |
| **Export**                            | Saves for another program: one list as `.waypoints`, a Mission Planner set, a QGroundControl `.plan`, `.kml` for Google Earth, or `.geojson` for GIS programs |

New and Open ask first if there are unsaved changes.

The title bar names the mission's file too, with a `*` when it has unsaved changes.

**Which file Save writes to.** MCS opens your last mission again when it starts, and **Save mission** still writes to
that mission's file. The first time you save after a start, MCS asks **Save over** that file**?** and shows where it
is: **Save** replaces it, **Save as…** picks another file. It also asks after you clear a list or read a different
one from a vehicle, because the mission may no longer be the one in the file.

**Get back a version you saved over.** Before **Save mission** or **Save mission as…** replaces a file, MCS copies the
old one to `%LOCALAPPDATA%\MCS\mission-versions`, with the date and time in its name. It keeps the last 20 for each
file name. Open one with **Open mission…**, then use **Save mission as…** to put it where you want it.

**Files from a newer MCS.** If a `.mission` file has parts your version doesn't know, MCS opens the rest and
shows what it left out. A survey it doesn't know becomes plain waypoints, so the path stays the same. Check the
mission before you fly it. **Save mission** then asks for another name, so the original file stays whole. To use
all of it, update MCS and open the file again.

**Import** reads `.mission` files, QGroundControl `.plan` files, Mission Planner `.waypoints`, `.fence` and
`.rally` files, `.kml` and `.kmz`, [GeoJSON, shapefiles and `.gpx`](/guide/surveys#areas-from-a-gis-program), and the
mission inside a flight log. A window shows what is in the file. For
each part, choose to add it, to replace yours with it, or to leave it out. An import is one step to undo.

To convert files without opening MCS, see
[Convert missions with mcs-convert](/guide/command-line#convert-missions-with-mcs-convert).

An export holds only what the other format can. Surveys become plain waypoints, and locks are left out. Overlays are
only in the `.kml` and `.geojson` files. Keep a `.mission` file as your original.

MCS also keeps the mission between restarts, saved or not. That copy is MCS's own: your file changes only when you
save.
