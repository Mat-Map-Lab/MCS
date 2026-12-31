---
layout: home

hero:
  name: MCS
  text: Mission Control System
  tagline: A fast, crash-resistant ground control station for ArduPilot and PX4. Laid out the way ground station users expect, written in Rust.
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
  - title: FLIGHT
    details: HUD, map with the vehicle's mission, Quick / Actions / Messages / Status tabs, multiple vehicles over serial, UDP or TCP.
    link: /guide/flight
  - title: MISSION
    details: Mission, fence and rally editor with read and write to the vehicle. Imports Mission Planner and QGroundControl plans, and areas from KML, GeoJSON, shapefiles and GPX. Also in your browser, no install.
    link: /guide/missions
  - title: REVIEW
    details: Flight logs (.bin, .ulg and .tlog) with graphs, the flight path, parameters and messages.
    link: /guide/logs
  - title: VEHICLE
    details: The aircraft. A preflight check, calibrations, servo output, failsafes, battery monitor, the full parameter tree, parameter groups, firmware and the vehicle's files (MAVFTP). Most setup pages are for ArduPilot.
    link: /guide/calibration
  - title: SETTINGS
    details: The program. Your own buttons and switches, logic functions, HUD and Actions tab editors, plugins, profiles and online services.
    link: /guide/settings
  - title: SIMULATE
    details: Runs ArduPilot's simulator (SITL) and connects to it, bundled in the Windows installer.
    link: /guide/simulator
  - title: Your own screens
    details: Build screens from any of the panels, and extend MCS with plugins.
    link: /guide/layout
  - title: Never crash, never block
    details: Vehicle links run apart from the UI. A panel that fails is contained; the rest keeps running.
---
