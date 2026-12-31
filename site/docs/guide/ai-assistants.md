---
description: Let an AI assistant plan missions with MCS, in a mission file or in the mission open on your screen.
---

# AI assistants

An AI assistant that supports MCP (Model Context Protocol) can plan missions with MCS's own tools. You
say what you want in words, such as "survey this field at 80 m, then land at home", and it adds the
waypoints, survey, fence or rally points.

::: danger Check every mission before you fly it
Assistants make mistakes, such as a wrong altitude or a wrong place. Look over the whole mission on
the **MISSION** screen and try it in the [simulator](/guide/simulator) first.
:::

An assistant can't send anything to a vehicle through these tools. A mission reaches the vehicle only when you write it.

## Set up an assistant

1. Open **SETTINGS › AI assistants**.
2. Under **Set up an assistant**, press **Copy**.
3. Paste the text into your assistant's MCP settings. Its own help says where they are.
4. Restart the assistant.

It can now work on mission files. MCS doesn't have to be running for that.

## Work on the open mission

1. In **SETTINGS › AI assistants**, tick **Let AI assistants read and change the open mission**. It is
   off until you do.
2. Ask the assistant to work on the mission open in MCS.
3. Watch the changes on the **MISSION** screen.

Each change is one undo step, named **MCP: …**, so **Undo** takes it back. Messages lists each change
too. The assistant can undo its own changes, never yours. Waypoints you locked stay locked, and so does
home if you locked it.

## Work on a mission file

Give the assistant the full path of a `.mission` file and the vehicle type. It saves each change in
the file at once, and there is no undo, so keep a copy of a mission you care about. It can also turn
`.waypoints` and `.plan` files into a `.mission` file, and back. The shapes in `.kml`, GeoJSON, `.gpx` and shapefiles
come in as an [overlay](/guide/overlays), and it can write a `.kml` or `.geojson` to look at in another program.

If that file is open in MCS, have the assistant work on the open mission instead. MCS doesn't notice
when another program changes its file.

## What it checks

The assistant can look for mistakes, such as a jump to a row that isn't there or a command your vehicle
doesn't have. For the open mission it also gets MCS's check over the terrain. It doesn't check
the fence, airspace, obstacles, battery or radio range.

## Privacy

What the assistant reads, home position included, goes to the company that runs it. MCS itself
sends nothing: only programs on this PC, run by you, can reach the open mission.
