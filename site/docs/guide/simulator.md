---
description: Fly a simulated plane, copter, helicopter, rover or boat from the SIMULATE screen.
---

# Simulator

The SIMULATE screen runs ArduPilot's own simulator (SITL) on your PC and connects MCS to it. The
autopilot code is the real one, with a simulated vehicle around it, so it is a safe place to learn
MCS, try a mission or see what a parameter does. Nothing you do here reaches a real vehicle.

![The SIMULATE screen with a simulated plane flying a mission: the HUD and Actions on the left, the map in the middle, the simulator's options and log on the right](./images/simulator/overview.webp)

The simulator is part of the Windows version of MCS. To try MCS without installing anything, see the
[web demo](/guide/web-demo).

## Start a simulated flight

1. Open **SIMULATE** and pick a vehicle: **Plane**, **QuadPlane**, **Copter**, **Heli**, **Rover** or
   **Boat**.
2. Press **Start**. MCS connects by itself, and the button changes to **Restart**.
3. Wait for the GPS fix and the attitude estimate to settle. This can take up to a minute. The HUD
   shows **Ready to Arm** when the vehicle will accept arming.
4. Fly it like a real one: arm and change modes in the **Actions** tab, write a mission from the
   **Mission** tab, or fly by hand with the **Joystick** tab
   (see [Joystick](/guide/joystick)). A copter needs a few more steps to
   [start a mission](/guide/missions#copter).

Everything else in MCS works with the simulated vehicle too: [FLIGHT](/guide/flight),
[missions](/guide/missions), [parameters](/guide/parameters), [tuning](/guide/tuning) and
[logs](/guide/logs).

::: warning
Pressing **Start** replaces the connection MCS has open. Don't start the simulator while you are
connected to a real vehicle.
:::

## Stop or restart

- **Stop** ends the simulation and disconnects MCS.
- **Restart** stops it and starts it again with the options now shown. Options changed while it runs
  take effect only then.

The simulator also ends when you close MCS.

## Options

![The Simulator panel with all its options](./images/simulator/options.webp)

| Option                       | What it does                                                                                                                                 |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **Physics model**            | The airframe: for example V-tail or glider for Plane, quad, hexa or octa for Copter, sailboat for Boat. Each model keeps its own parameters. |
| **Release**                  | **Stable (latest release)**, **Beta** or **Latest (development)**.                                                                           |
| **Flying site (RealFlight)** | Sets the start position, altitude and heading to a real field that RealFlight also has.                                                      |
| **Start position**           | Latitude and longitude where the vehicle starts. The default is the former Meigs Field in Chicago.                                           |
| **Ground altitude**          | Height of the ground there, above mean sea level. Leave it empty to use MCS's terrain data.                                                  |
| **Heading (°)**              | The direction the vehicle faces at the start.                                                                                                |
| **Speed-up**                 | Runs the simulation at 1×, 2×, 3×, 5× or 10×.                                                                                                |
| **TCP port**                 | The port the simulator listens on for MCS, normally 5760. Change it when another program uses that port.                                     |
| **Parameter file**           | Optional. A `.parm` or `.param` file to load at the start. See [below](#start-with-your-own-parameters).                                     |
| **Reset parameters**         | Starts with default parameters again.                                                                                                        |
| **Re-download simulator**    | Downloads the simulator again at the next start, even if it is already on this PC.                                                           |

### Move the start position

Right-click the map and choose **Set simulator start here**. A blue flag marks the spot. You can also
type the position in the **Simulator** panel. Moving the start clears the ground altitude, so it is
taken from the terrain at the new place. A simulator that is already running moves there when you
press **Restart**.

![The map's right-click menu, with Set simulator start here](./images/simulator/start-here.webp)

### Start again with default parameters

The simulated vehicle remembers its parameters between runs, as a real autopilot does. If you have
changed so much that it no longer flies well, tick **Reset parameters** and press **Start** or
**Restart**. Untick it afterwards: while it is ticked, every start resets them.

### Start with your own parameters

Pick a file under **Parameter file** to fly the simulated vehicle with its values. They are loaded after
the physics model's defaults, so the file's values win. Values already saved on the simulated vehicle
stay as they are: tick **Reset parameters** for one start to begin from the file.

## Use it without internet

The stable simulators for **Plane**, **QuadPlane**, **Copter**, **Rover** and **Boat** come with MCS,
so they work on a PC that has never been online. The first start copies them into place.

These need a download the first time, and work offline after that:

- **Heli**
- the **Beta** and **Latest (development)** releases

**Re-download simulator** always needs the internet, so leave it off when you are offline. See
[Online, offline and map data](/guide/online-offline).

## Fly RealFlight's physics

If you own the RealFlight simulator, ArduPilot can fly its aircraft. RealFlight supplies the physics
and MCS shows the flight.

1. In RealFlight, turn on **RealFlight Link**. In RealFlight 9 it is in Settings > Physics; in
   Evolution, Settings > Physics > Quality. RealFlight 8 needs version 8.00.055 or newer, where the
   link is always on.
2. In RealFlight, set both "Pause Sim…" options to No, then restart RealFlight.
3. In MCS, press **RealFlight** beside **Extra arguments**. If RealFlight runs on another PC, replace
   127.0.0.1 with that PC's IP address.
4. Pick the aircraft's `.parm` file under **Parameter file**, and tick **Reset parameters** for the first
   start.
5. Under **Flying site (RealFlight)**, pick the airport that is open in RealFlight. This makes MCS's map
   match: **Heading (°)** is the way the aircraft faces there.
6. Press **Start**, then reset the aircraft in RealFlight with the spacebar.

With RealFlight the speed-up is always 1×. The flight mode follows the channel 8 switch on your
RealFlight controller, at the start and whenever you move it. ArduPilot's page on
[SITL with RealFlight](https://ardupilot.org/dev/docs/sitl-with-realflight.html) has the full setup.

## Run your own simulator build

These two options are for people who build ArduPilot themselves.

- **Custom SITL program**: a Windows `.exe` or an ArduPilot `.elf` to run instead of the one MCS has.
  **Release** is then ignored. The vehicle and physics model you picked still choose the default
  parameters. Press **✕** to go back.
- **Extra arguments**: added to the end of the simulator's command line. Put double quotes around a
  value with spaces.

## If it doesn't start

Read the **Simulator Log** panel. It lists each step, the exact command MCS ran, and the
simulator's last lines if it stopped while starting.

- **TCP port 5760 is already used by another program.** Often this is another simulator, such as one
  started from Mission Planner. Close it, or set the **TCP port** the message suggests and press
  **Start** again. A simulator also uses the ports 2 and 3 after its own (5762 and 5763 for 5760), so
  leave 10 between two simulators: 5760 and 5770, for example.
- **A download failed.** Check that MCS is online, or use a stable vehicle that comes with MCS.
- **Windows Firewall asks about the simulator.** MCS talks to it inside your PC, so you can cancel.
