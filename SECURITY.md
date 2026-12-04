# Security

MCS talks to vehicles over MAVLink and downloads map tiles, terrain and parameter
documentation from the internet, so security problems matter.

## Reporting a vulnerability

Please report it privately, through GitHub's "Report a vulnerability" button on this
repository's **Security** tab, not in a public issue. Include what you found, how to reproduce
it, and what an attacker could do with it.

## Scope

In scope: MCS's own code (this repository), its installer, and the way it downloads and caches
files.

Out of scope: MAVLink itself, which has no authentication unless MAVLink 2 message signing is
used; anyone who can reach the vehicle's link can command it. Problems in ArduPilot, PX4 or the
bundled ArduPilot simulators belong to those projects.
