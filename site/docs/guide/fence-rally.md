---
description: Draw geofences and rally points on the map, import them from KML, write them to the vehicle and turn the fence on.
---

# Fence and rally points

A fence keeps the vehicle inside an area, or out of one. Rally points are places to return to that may be
closer or safer than home. You draw both on the **MISSION** screen, and each is its own list with its own
**Read** and **Write**.

![A green inclusion polygon over the lake beside the airfield, a red polygon and a red circle to stay out of, a yellow return point and two purple rally points](./images/fence-rally/overview.webp)

## Draw a fence

1. Open **MISSION**.
2. Pick a shape from the tools on the left of the map (the arrow on **Fence** shows them all, see the table below) and draw it.
3. Open the **Fence** tab and check the summary under the table, such as
   _1 inclusion polygon, 1 exclusion polygon_.
4. Press **⇧ Write**.
5. Turn the fence on in the vehicle. See [Turn the fence on](#turn-the-fence-on).

| Tool             | What it makes                   | How to draw it                                                          |
| ---------------- | ------------------------------- | ----------------------------------------------------------------------- |
| **Inclusion**    | An area to stay inside (green)  | Click each corner, at least three. Then click **Finish** or press Enter |
| **Exclusion**    | An area to stay out of (red)    | The same                                                                |
| **Incl. circle** | A circle to stay inside         | Click the center                                                        |
| **Excl. circle** | A circle to stay out of         | Click the center                                                        |
| **Return**       | The fence return point (yellow) | Click the place. There's only one; click again to move it               |

New circles get the **Circle radius** set above the table, 100 m to begin with. You can also right-click
the map and start any of these from the menu. To make a fence from a shape in an overlay, see
[Change a shape](/guide/overlays#change-a-shape).

::: warning
If you draw more than one inclusion area, ArduPilot normally keeps the vehicle where **all** of them
overlap, not in any one of them. Two areas that don't touch leave nowhere to fly. See
[Inclusion and exclusion fences](https://ardupilot.org/copter/docs/common-polygon_fence.html).
:::

Fence shapes have no height. For a ceiling or a floor, use the altitude limits in the vehicle's
settings.

## Change a fence

- Drag a corner, or a circle's center, to move it.
- Drag the dot on a circle's edge to change its radius, or type it in the table.
- Click **⊕** on an edge to add a corner there.
- Right-click a corner or a circle's center for the rest.

![The menu on a fence corner: delete this corner, delete polygon, make it an exclusion polygon, add corners to this polygon](./images/fence-rally/corner-menu.webp)

Fences and rally points can't be locked on the maps, unlike surveys and overlays.

In the table, every corner of a polygon is one row. Rows with the same number under **Polygon** belong
together, and MCS keeps the corner count right. If a polygon has fewer than three corners, the line under
the table says so.

## Turn the fence on

Writing a fence only stores it. The vehicle ignores it until its parameters turn it on. They are together
on **VEHICLE** > **Failsafes**, under **Geofence**:

![The Geofence settings: Fence, Auto enable, which fences to use, action on breach, altitude limits, margin, return point and options, with a red warning under Options](./images/fence-rally/geofence-settings.webp)

| Setting                            | Parameter                        | What it does                                                                                        |
| ---------------------------------- | -------------------------------- | --------------------------------------------------------------------------------------------------- |
| **Fence**                          | `FENCE_ENABLE`                   | Turns the fence on                                                                                  |
| **Auto enable**                    | `FENCE_AUTOENABLE`               | Can turn it on by itself, for example at takeoff                                                    |
| **Fences**                         | `FENCE_TYPE`                     | Which limits count. Tick **Inclusion/Exclusion Circles+Polygons** for the shapes you drew           |
| **Action on breach**               | `FENCE_ACTION`                   | What the vehicle does when it crosses. The choices differ between planes, copters and rovers        |
| **Max altitude**, **Min altitude** | `FENCE_ALT_MAX`, `FENCE_ALT_MIN` | The ceiling and floor. Tick them under **Fences** too                                               |
| **Circle radius**                  | `FENCE_RADIUS`                   | The simple circle around home, if ticked                                                            |
| **Margin**                         | `FENCE_MARGIN`                   | How far from the fence the vehicle tries to stay                                                    |
| **Return altitude**                | `FENCE_RET_ALT`                  | Planes: the height to fly at to the fence return point. 0 is midway between the altitude limits     |
| **Return to**                      | `FENCE_RET_RALLY`                | Planes: go to the fence return point, or to a rally point                                           |
| **Options**                        | `FENCE_OPTIONS`                  | **Allow union of inclusion areas** lets the vehicle be in any inclusion area instead of all of them |

::: warning
Look at **Disable mode change following fence action until fence breach is cleared** under **Options**.
ArduPilot has it on by default for planes. With it on, the plane refuses every mode change until it's back
inside, so you can't take over by changing mode. MCS warns you in red and recommends turning it off.
:::

ArduPilot lists every value in its
[parameter reference](https://ardupilot.org/plane/docs/parameters.html). With the fence on, the vehicle
needs a GPS position before it arms.

### Where a plane goes after a breach

The yellow return point is used only when **Action on breach** is one of the two **Guided** choices. The
plane then flies to that point, or to a rally point if **Return to** says so. If you drew no return point,
it flies to the center of your inclusion polygon, or home if there is none. With **RTL**, it returns
as it does for any other RTL, and the return point does nothing. Copters and rovers don't use it.

::: tip
Try a new fence in the [simulator](/guide/simulator) first. Fly across the line and see that the vehicle
does what you expect.
:::

## Add rally points

When a vehicle returns to launch, ArduPilot can send it to the nearest rally point instead of home.

1. Pick the **Rally point** tool (under **Places**) and click the map, or right-click and choose **Add rally point here**.
2. Open the **Rally** tab and set **Alt** for each one. New points get the **Default Alt**.
3. Press **⇧ Write**.

![The Rally tab with two rally points, each with a position, an altitude and a frame](./images/fence-rally/rally-table.webp)

Drag a point to move it. Right-click it to delete it.

ArduPilot decides which one to use:

| Parameter         | What it does                                                                                                                       |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `RALLY_LIMIT_KM`  | If the nearest rally point is farther than this, and home is closer, the vehicle goes home. 0 always picks the nearest rally point |
| `RALLY_INCL_HOME` | Counts home as one of the rally points                                                                                             |

The defaults differ between vehicles: see ArduPilot's
[Rally Points](https://ardupilot.org/copter/docs/common-rally-points.html). You can change both on
[Parameters](/guide/parameters).

::: warning
The vehicle flies straight to the rally point and holds or lands there, depending on its settings. Pick
places inside your fence, with clear air on the way in, and set a height that clears everything around.
:::

## Import a KML file

MCS reads `.kml` and `.kmz` files, such as an area drawn in Google Earth, and
[files from a GIS program or GPS receiver](/guide/surveys#areas-from-a-gis-program): GeoJSON, shapefiles and `.gpx`.

1. Choose **File** > **Import into mission…** and pick the file.
2. For its polygons, lines and points, choose what becomes of them, then press **Import**.

| Choice              | Result                                                                            |
| ------------------- | --------------------------------------------------------------------------------- |
| **Inclusion zones** | Each polygon becomes an inclusion area. Holes in it become exclusion areas        |
| **Exclusion zones** | Each polygon becomes an exclusion area                                            |
| **Surveys**         | Each polygon and each line becomes a [survey](/guide/surveys)                     |
| **Overlay**         | The shapes are drawn on the maps for reference. They're never sent to the vehicle |
| **Leave out**       | Nothing                                                                           |

Lines can become surveys or an overlay, points only an overlay. A fence you import is added to the list like one you
drew, so press **⇧ Write** on the **Fence** tab to send it.

To change, hide or remove an overlay, see [Overlays](/guide/overlays).

## Read, write and save

**⇩ Read** and **⇧ Write** act on the list whose tab is open, so write the fence from **Fence** and the
rally points from **Rally**. Writing replaces that list on the vehicle, and writing an empty list clears
it. If the vehicle is armed, the button asks you to confirm. **⇧ Write Fast** is for a
[slow or poor radio link](/guide/missions#read-from-and-write-to-the-vehicle). When the vehicle already
holds the same list, Read says it is identical and changes nothing.

**File** > **Save mission** keeps the fence, rally points and overlays in the same `.mission` file as the
commands. See [Missions](/guide/missions#save-open-and-import-files).
