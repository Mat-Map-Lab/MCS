---
layout: home

hero:
  name: MCS
  text: Mission Control System
  tagline: A fast, crash-resistant ground control station for ArduPilot and PX4. Laid out the way ground station users expect, with a Rust core.
  image:
    src: /logo.svg
    alt: MCS
  actions:
    - theme: brand
      text: Download
      link: /download
    - theme: alt
      text: Plan in your browser
      link: /plan/
      target: _self
    - theme: alt
      text: Try the demo
      link: /demo/
      target: _self
    - theme: alt
      text: Get started
      link: /guide/getting-started
    - theme: alt
      text: GitHub
      link: https://github.com/Mat-Map-Lab/MCS

features:
  - title: DATA
    details: HUD, map with the vehicle's mission, Quick / Actions / Messages / Status tabs, multiple vehicles over serial, UDP or TCP.
  - title: PLAN
    details: Mission, fence and rally editor with read and write to the vehicle and .waypoints files. Open map sources by default. Also in your browser, no install.
    link: /guide/web-planner
  - title: VEHICLE
    details: The aircraft. A preflight check, calibrations, servo output, failsafes, battery monitor, the full parameter tree, parameter groups and the vehicle's files (MAVFTP).
  - title: SETTINGS
    details: The program. Your own buttons and switches, logic functions, HUD and Actions tab editors, plugins and settings.
  - title: SIMULATION
    details: Runs ArduPilot's simulator (SITL) and connects to it, bundled in the Windows installer.
  - title: Your own screens
    details: Build screens from any of the panels, and extend MCS with plugins.
  - title: Never crash, never block
    details: Vehicle links run in Rust, isolated from the UI. A panel that fails is contained; the rest keeps running.
---
