---
description: Add a plugin to MCS, decide what it may do, and run it.
---

# Plugins

A plugin adds a tool to MCS: a check of your mission, something drawn on the maps, a panel with
values and buttons. It is a separate program that MCS starts and talks to. If it crashes, MCS keeps running.

![The Plugins page with the Breadcrumbs example: its folder and program, settings, permissions, service and last run](./images/plugins/settings.webp)

::: warning Add only plugins you trust
A plugin runs with your rights on this PC, like any program you install. The permissions below limit
what it gets from MCS and what it may do through MCS. They don't stop it from reading your files or using the
network.
:::

## Add a plugin

1. Put the plugin's folder where it can stay. It holds a file named `mcs-plugin.json`.
2. In **SETTINGS › Plugins**, press **Add plugin folder…** and pick the folder.
3. Read what the page says about it: its **Program**, what it **Gets** from MCS, and where it is **Shown in**.
4. Tick the permissions you agree to.

A plugin you add this way is turned on. Folders in `%LOCALAPPDATA%\MCS\plugins` are listed by
themselves, turned off until you tick **Turned on**.

If the list says **Problem**, open the plugin to see why. A script needs its language on this PC, such
as Python or Node.js. Press **Refresh** after you fix something.

**Remove from list** forgets a plugin and leaves its folder alone.

## Permissions

A plugin lists what it wants. It gets nothing until you tick it, and you can take it back at any time.
A change stops its service, so start it again.

![The permissions of a plugin: vehicle telemetry, draw on the maps, send vehicle commands and send without asking](./images/plugins/permissions.webp)

| Permission                   | Lets it                                                                       |
| ---------------------------- | ----------------------------------------------------------------------------- |
| **Vehicle telemetry**        | Get every vehicle's position, attitude, speeds and state                      |
| **Mission (MISSION screen)** | Get the mission as you edit it, unsaved changes included                      |
| **Draw on the maps**         | Draw shapes and markers on the MISSION and FLIGHT maps                        |
| **Send vehicle commands**    | Change the mode, move servos, write parameters or the mission, arm and disarm |

### Commands ask you first

Each command a plugin sends shows this question. With no answer in 20 seconds, it isn't sent.

![The question before a plugin's command is sent: Return to launch, with Send and Don't send](./images/plugins/ask.webp)

You can turn the question off per plugin with **Send without asking**, which counts only while the
vehicle is disarmed. **…also while armed** extends it to flight. Arming and disarming always ask.

::: warning Leave "…also while armed" off
With it on, a mistake in the plugin reaches a flying aircraft with nobody in between. Test the plugin
in the [simulator](/guide/simulator) first.
:::

## Run it

A plugin works in one or both of these ways:

- **Run now** runs it once, for example to check the mission on the MISSION screen. Its output is shown
  below the button. **Cancel** stops it, and so does its time limit.
- **Service** keeps it running beside MCS until you press **Stop** or close MCS. The text beside the
  buttons is what it last reported. Tick **Start with MCS** to have it start every time.

Some plugins have **Settings** of their own on the same page. Press **Save settings** after a change.

## The Plugin panel

Most plugins have something to see. Add a panel for it to any screen:

1. Right-click a tab bar, or press its **▾**. Under **Mission**, pick **Plugin**.
2. Pick the plugin in the list at the top of the panel. It lists the ones that are turned on.
3. Press **Start** or **Run now**, whichever the plugin has.

What you see then is up to the plugin:

- **In the panel**: its values, buttons, tables and graphs.
- **In a window of its own**, outside MCS: press **Open window**.
- **In your browser**, from this PC only: press **Open page**, or **Open result** after a run.

The panel can move, be tabbed and pop out like any other, and you can add one for each plugin:
see [Screens, panels and windows](/guide/layout). **Open window**, **Open page** and **Open result** are
in **SETTINGS › Plugins** too.

## Try it: Breadcrumbs

Breadcrumbs is an example that comes with MCS's source code. It draws the vehicle's track, and a **Base** marker you can
drag. Its panel shows the distance between the two and has a **Return to launch** button.

![The Flight Map with the orange track and the green Base marker drawn by Breadcrumbs](./images/plugins/map.webp)

You need [Node.js](https://nodejs.org/) 18 or newer, or Python 3.8 or newer.

1. Download the source code from [GitHub](https://github.com/Mat-Map-Lab/MCS) (**Code › Download ZIP**)
   and unzip it.
2. Start a vehicle on [SIMULATE](/guide/simulator) and take off.
3. In **SETTINGS › Plugins**, press **Add plugin folder…** and pick
   `examples\plugins\node\breadcrumbs`, or `examples\plugins\python\breadcrumbs`.
4. Tick its three permissions, then press **Start** under **Service**.
5. Open FLIGHT. The orange track grows behind the vehicle. Drag **Base** somewhere else.
6. Add a **Plugin** panel, pick Breadcrumbs in it, and watch the distance change.

The map's attribution names the plugin while it draws. Press **Stop** and its drawings go away.

## Write your own

A plugin can be written in any language. The
[plugin authors' guide](https://github.com/Mat-Map-Lab/MCS/blob/main/docs/plugins.md) describes the
manifest and every message. Breadcrumbs is a good start to copy from.
