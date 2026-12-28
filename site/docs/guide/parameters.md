---
description: Read, search, change, compare and save a vehicle's parameters.
---

# Parameters

Parameters are the settings stored on the autopilot. VEHICLE > **Full Parameter Tree** shows all of
them, with ArduPilot's descriptions, and holds your changes until you choose to write them.

![The Full Parameter Tree searched for RTL, with two changed values highlighted and Write Params showing 2](./images/parameters/overview.webp)

For common jobs, the other VEHICLE pages are easier: see
[Outputs, failsafes and battery](/guide/vehicle-setup) and [Tuning](/guide/tuning). Those pages write
each change straight away; this one waits for **Write Params**.

## Read the parameters

With **Pull params on connect** ticked (top right, on by default), MCS reads every parameter when it
connects. Otherwise press **⟳ Refresh Params**.

The line under the toolbar tells you how many parameters were read, from which vehicle, and how. If
it says the values may be stale, the connection has changed since they were read: refresh before you
rely on them.

### Another device on the link

An ADS-B receiver, a gimbal or a MAVLink radio can have parameters of its own.

1. Pick it in the vehicle list at the top right.
2. Press **⟳ Refresh Params**. The list now shows that device's parameters, and changes go to it.
3. Pick the vehicle again when you are done, and refresh.

Flight commands always go to the vehicle's autopilot, whichever device is picked.

## Find a parameter

- Type in **Search name or description…**. It looks in the names and in the descriptions, so "return"
  or "battery" works even if you don't know the name.
- Click a prefix in the tree on the left, such as `BATT`, to see only those parameters. **All** shows
  everything again.
- Tick **Modified** for changes you haven't written yet.
- Tick **Non-default** for values that differ from the firmware's default. This needs a list read over
  MAVFTP, which MCS tries first.
- Click ☆ on a row to make it a favorite. Favorites come first in the list, and **★** shows only them.
- **★ Favorites** and your own [groups](#param-groups) are at the top of the tree. Click one to see only its parameters.

The search and the filters work inside the prefix you picked. If a parameter doesn't appear, click
**All** and clear the filters.

## Descriptions

Select a parameter to see its full description, units, range and default at the bottom of the page.
**Reboot required** there means the change takes effect after the autopilot restarts.

The descriptions come from ArduPilot's documentation for your firmware version. **Parameter dictionary**,
at the right of the status line, says which version is shown. If ArduPilot has none for your exact version, MCS uses
the closest one. They are downloaded when first needed; to have them in the field, get them in
advance in SETTINGS > **Online services** > **Parameter dictionaries**. PX4 parameters have no
descriptions in MCS.

## Change a value

1. Type a new number in **Value**, or pick from the list under **Options**. Press Enter to accept the
   number, or Esc to keep the old one.
2. For a parameter made of on / off choices, select it and tick the boxes at the bottom of the page.
3. Check the highlighted rows. These are pending changes: the vehicle doesn't have them yet.
4. Press **⇪ Write Params**. The number on the button is how many changes will be written.

![LOG_BITMASK selected, with a check box for each kind of data it turns on](./images/parameters/bitmask.webp)

**Undo** drops the change to the selected parameter. **Discard** drops all of them.

MCS asks before writing a value that is outside its documented range or read-only. Each value counts as
written only when the vehicle reports it back; any that failed are listed and stay highlighted. When a
change needs a reboot, MCS names the parameters.

Some features hide their parameters until you turn them on. After you write a parameter whose name
ends in `_ENABLE`, MCS reads the list again so the new ones appear.

::: warning
A wrong value can make the aircraft uncontrollable. Change a few parameters at a time, know what each
one does, and keep a saved copy of the last set that flew well.
:::

### Write or Commit?

**⇪ Write Params** is the one you need. It sends your pending changes, and ArduPilot stores each one
permanently as it arrives.

**Commit Params** sends no changes. It asks the autopilot to save the values it already has to
permanent storage. ArduPilot has already done that with every write, so you rarely need it.

## While the vehicle is armed

Reading or writing shares the telemetry link that carries your flight data, and a full read over a
weak radio can take minutes. So while the vehicle is armed:

- **⟳ Refresh Params** and **⇪ Write Params** ask first.
- If you connect to a vehicle that is already armed, MCS doesn't read the parameters until it disarms.
  Press **⟳ Refresh Params** if you need them sooner.

::: warning
A written value acts on the aircraft at once unless it needs a reboot. Avoid writing parameters in
flight unless you are ready for the change.
:::

## Save and load files

Parameter files are `.param` or `.parm`, the kind Mission Planner uses.

- **Save to file** saves every value shown, _including changes you haven't written_. For a true copy of
  the vehicle, write or discard your changes first.
- **Load from file** turns the values that differ into pending changes. Nothing is written until you
  press **⇪ Write Params**. MCS lists any names your vehicle doesn't have.
- **Compare Params** lists the differences first, **all of them ticked**. Clear the ones you don't want, or
  press **None** and tick only those you do. Then press **Take … values from file**; they become pending
  changes too.

![Compare Params with five differences between the vehicle and a file, each with a check box](./images/parameters/compare.webp)

With no vehicle connected and no list read, **Load from file** opens the file itself for viewing. Pick
the vehicle type at the right of the status line to see the descriptions.

::: warning
Don't write another aircraft's whole file to yours. It carries that aircraft's sensor calibration and
tuning. Use **Compare Params**, press **None**, and tick only what you mean to change.
:::

## Param Groups

Keep parameters you often change together in a group of your own, on VEHICLE > **Param Groups**.

1. Double-click a tab, or press **✎**, to name the group. **+ New group** adds another, up to 20.
2. In any parameter list, right-click a parameter and choose **Add to** your group.
3. Open **Param Groups** to edit them side by side.

![The right-click menu of a parameter, with Add to for each group](./images/parameters/add-to-group.webp)

![Param Groups with a group named Return home holding three RTL parameters](./images/parameters/groups.webp)

**⇪ Write Params** on this page writes _all_ pending changes, including those made outside the group.
**Discard group changes** drops only the group's. **Delete group** removes the list, not the
parameters or their values.

Groups belong to MCS, not to a vehicle, so the same group works on all your aircraft. Any parameter the
connected vehicle lacks is listed under the table.
