// Generated from src-tauri/crates/mcs-vehicle/src/readouts.rs (READOUTS) by `npm run check:contract`. Do not edit.
import type { ReadoutDef } from "./ReadoutDef";

/** Every readout, in the order the UI lists them. Values arrive in VehicleState.readouts. */
export const READOUTS: ReadoutDef[] = [
  {
    "id": "altRel",
    "label": "Altitude",
    "quantity": "alt",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "altMsl",
    "label": "Altitude (MSL)",
    "quantity": "alt",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "terrainHeight",
    "label": "Terrain Height",
    "quantity": "alt",
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "heightAboveTerrain",
    "label": "Above Terrain",
    "quantity": "alt",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "groundspeed",
    "label": "Ground Speed",
    "quantity": "speed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "airspeed",
    "label": "Air Speed",
    "quantity": "speed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "airspeedSource",
    "label": "Airspeed Source",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": true
  },
  {
    "id": "syntheticAirspeed",
    "label": "Synthetic Airspeed",
    "quantity": "speed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "climb",
    "label": "Vertical Speed",
    "quantity": "vspeed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "windSpeed",
    "label": "Wind Speed",
    "quantity": "speed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "windDir",
    "label": "Wind From",
    "quantity": null,
    "unit": "°",
    "decimals": 0,
    "text": false
  },
  {
    "id": "wpDist",
    "label": "Dist to WP",
    "quantity": "dist",
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "distHome",
    "label": "Dist to Home",
    "quantity": "dist",
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "timeInAir",
    "label": "Time in Air (sec)",
    "quantity": null,
    "unit": "s",
    "decimals": 0,
    "text": false
  },
  {
    "id": "timeInAirHms",
    "label": "Time in Air (H:M:SS)",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": true
  },
  {
    "id": "distFlown",
    "label": "Total Dist Flown",
    "quantity": "dist",
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "yaw",
    "label": "Yaw",
    "quantity": null,
    "unit": "°",
    "decimals": 0,
    "text": false
  },
  {
    "id": "heading",
    "label": "Heading",
    "quantity": null,
    "unit": "°",
    "decimals": 0,
    "text": false
  },
  {
    "id": "roll",
    "label": "Roll",
    "quantity": null,
    "unit": "°",
    "decimals": 1,
    "text": false
  },
  {
    "id": "aoa",
    "label": "Angle of Attack",
    "quantity": null,
    "unit": "°",
    "decimals": 1,
    "text": false
  },
  {
    "id": "ssa",
    "label": "Sideslip",
    "quantity": null,
    "unit": "°",
    "decimals": 1,
    "text": false
  },
  {
    "id": "pitch",
    "label": "Pitch",
    "quantity": null,
    "unit": "°",
    "decimals": 1,
    "text": false
  },
  {
    "id": "throttle",
    "label": "Throttle",
    "quantity": null,
    "unit": "%",
    "decimals": 0,
    "text": false
  },
  {
    "id": "currentWp",
    "label": "Current WP",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "navBearing",
    "label": "Nav Bearing",
    "quantity": null,
    "unit": "°",
    "decimals": 0,
    "text": false
  },
  {
    "id": "targetBearing",
    "label": "Target Bearing",
    "quantity": null,
    "unit": "°",
    "decimals": 0,
    "text": false
  },
  {
    "id": "xtrackError",
    "label": "Crosstrack Err",
    "quantity": "short",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "altError",
    "label": "Alt Error",
    "quantity": "alt",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "aspdError",
    "label": "Speed Error",
    "quantity": "speed",
    "unit": null,
    "decimals": 1,
    "text": false
  },
  {
    "id": "batteryVoltage",
    "label": "Battery",
    "quantity": null,
    "unit": "V",
    "decimals": 2,
    "text": false
  },
  {
    "id": "batteryCurrent",
    "label": "Current",
    "quantity": null,
    "unit": "A",
    "decimals": 1,
    "text": false
  },
  {
    "id": "batteryRemaining",
    "label": "Battery Left",
    "quantity": null,
    "unit": "%",
    "decimals": 0,
    "text": false
  },
  {
    "id": "gpsFix",
    "label": "GPS Fix",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": true
  },
  {
    "id": "gpsSats",
    "label": "Satellites",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "gpsHdop",
    "label": "HDOP",
    "quantity": null,
    "unit": null,
    "decimals": 2,
    "text": false
  },
  {
    "id": "lat",
    "label": "Latitude",
    "quantity": null,
    "unit": null,
    "decimals": 7,
    "text": false
  },
  {
    "id": "lon",
    "label": "Longitude",
    "quantity": null,
    "unit": null,
    "decimals": 7,
    "text": false
  },
  {
    "id": "modeName",
    "label": "Mode",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": true
  },
  {
    "id": "linkQuality",
    "label": "Link Quality",
    "quantity": null,
    "unit": "%",
    "decimals": 0,
    "text": false
  },
  {
    "id": "packetsLost",
    "label": "Packets Lost",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "sysid",
    "label": "System ID",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "terrainPending",
    "label": "Terrain Pending",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  },
  {
    "id": "terrainLoaded",
    "label": "Terrain Loaded",
    "quantity": null,
    "unit": null,
    "decimals": 0,
    "text": false
  }
];
