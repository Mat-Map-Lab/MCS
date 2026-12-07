# Getting started

## Install

Download the Windows installer from the [Download page](/download) and run it. Prefer not to
install? Unzip the portable zip and run `mcs.exe`.

## Connect to a vehicle

Pick a port at the top right and press **CONNECT**:

| Link | What to pick |
|---|---|
| Telemetry radio or USB | **COMx** and the baud rate |
| Vehicle, SITL or telemetry bridge sending to you | **UDP** and the port to listen on (usually 14550) |
| SITL | **TCP**, host and port (usually 127.0.0.1:5760) |

::: tip No vehicle yet?
Open the **SIMULATION** screen to start ArduPilot's simulator and connect to it in one step.
:::

## Plan a mission

Open **PLAN**, click the map to add waypoints, then **Write** to send the mission to the vehicle.
