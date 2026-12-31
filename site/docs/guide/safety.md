---
description: What to do before you trust MCS with a real vehicle.
---

# Safety

MCS is experimental software under active development. It is not certified or approved for any
use, and it comes with no warranty.

It commands real aircraft and vehicles:

- Test every change in the [simulator](/guide/simulator) first.
- Keep a way to take control that doesn't depend on MCS: an RC transmitter, or another ground station.
- Set up the vehicle's own [failsafes](/guide/vehicle-setup). They have to work when MCS or the link doesn't.
- With several vehicles on the link, check [which one is selected](/guide/connections#several-vehicles-on-one-link)
  before you send a command.
- Give other ground stations and [plugins](/guide/plugins) control only when they need it. The
  [GCS relay](/guide/connections#what-it-opens-on-your-network) has no password, except for its **Web browser** endpoint.
- Know what to do [when part of MCS stops working](/guide/troubleshooting#when-part-of-mcs-stops-working),
  [its window fails](/guide/troubleshooting#when-the-window-fails) or [MCS closes in flight](/guide/troubleshooting#if-mcs-closes-in-flight).
- Follow the rules where you operate.

**You are responsible for the safe operation of your vehicle.**
