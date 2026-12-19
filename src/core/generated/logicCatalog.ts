// Generated from src-tauri/crates/mcs-logic/src/catalog.rs by `npm run check:contract`. Do not edit.
import type { ActionDef } from "./ActionDef";
import type { InputDef } from "./InputDef";

/** What a condition can look at (besides other functions and the user's buttons / switches). */
export const INPUTS: InputDef[] = [
  {
    "id": "connected",
    "label": "Connected",
    "group": "Vehicle",
    "type": "bool",
    "hint": "A vehicle is connected and heard from"
  },
  {
    "id": "armed",
    "label": "Armed",
    "group": "Vehicle",
    "type": "bool"
  },
  {
    "id": "mode",
    "label": "Flight mode",
    "group": "Vehicle",
    "type": "choice",
    "choicesFrom": "modes"
  },
  {
    "id": "readyToArm",
    "label": "Ready to arm",
    "group": "Vehicle",
    "type": "bool",
    "hint": "Pre-arm checks pass"
  },
  {
    "id": "ekfOk",
    "label": "EKF healthy",
    "group": "Vehicle",
    "type": "bool",
    "hint": "Every EKF variance below 0.5"
  },
  {
    "id": "gpsFix",
    "label": "GPS fix",
    "group": "Vehicle",
    "type": "choice",
    "choices": [
      {
        "value": 1.0,
        "label": "No fix"
      },
      {
        "value": 2.0,
        "label": "2D fix"
      },
      {
        "value": 3.0,
        "label": "3D fix"
      },
      {
        "value": 4.0,
        "label": "DGPS"
      },
      {
        "value": 5.0,
        "label": "RTK float"
      },
      {
        "value": 6.0,
        "label": "RTK fixed"
      }
    ],
    "ordered": true
  },
  {
    "id": "hasHome",
    "label": "Home is set",
    "group": "Vehicle",
    "type": "bool"
  },
  {
    "id": "linkLost",
    "label": "Link lost",
    "group": "Vehicle",
    "type": "bool",
    "hint": "The vehicle stopped sending heartbeats"
  },
  {
    "id": "vehicleType",
    "label": "Vehicle type",
    "group": "Vehicle",
    "type": "choice",
    "choices": [
      {
        "value": "plane",
        "label": "Plane"
      },
      {
        "value": "vtol",
        "label": "VTOL / QuadPlane"
      },
      {
        "value": "copter",
        "label": "Multicopter"
      },
      {
        "value": "heli",
        "label": "Helicopter"
      },
      {
        "value": "rover",
        "label": "Rover"
      },
      {
        "value": "boat",
        "label": "Boat"
      },
      {
        "value": "sub",
        "label": "Sub"
      }
    ]
  },
  {
    "id": "airspeedSource",
    "label": "Airspeed source",
    "group": "Vehicle",
    "type": "choice",
    "hint": "What ArduPlane's speed / height controller (TECS) uses for airspeed, as the HUD's AIR / SYN / NO SRC flag; unknown for other vehicles",
    "choices": [
      {
        "value": "sensor",
        "label": "Airspeed sensor (AIR)"
      },
      {
        "value": "synthetic",
        "label": "Synthetic (SYN)"
      },
      {
        "value": "none",
        "label": "None (NO SRC)"
      }
    ]
  },
  {
    "id": "armedFor",
    "label": "Time since armed",
    "group": "Vehicle",
    "type": "number",
    "unit": "s",
    "decimals": 0
  },
  {
    "id": "flying",
    "label": "Flying",
    "group": "Vehicle",
    "type": "bool",
    "hint": "In the air (the autopilot's landed state when it sends one, else armed and active)"
  },
  {
    "id": "landedState",
    "label": "Landed state",
    "group": "Vehicle",
    "type": "choice",
    "hint": "Only vehicles that send EXTENDED_SYS_STATE (copters, VTOL, PX4)",
    "choices": [
      {
        "value": 1.0,
        "label": "On the ground"
      },
      {
        "value": 2.0,
        "label": "In the air"
      },
      {
        "value": 3.0,
        "label": "Taking off"
      },
      {
        "value": 4.0,
        "label": "Landing"
      }
    ]
  },
  {
    "id": "failsafe",
    "label": "Failsafe",
    "group": "Vehicle",
    "type": "bool",
    "hint": "The autopilot reports a critical / emergency state (a failsafe is active)"
  },
  {
    "id": "fenceBreached",
    "label": "Outside the fence",
    "group": "Vehicle",
    "type": "bool",
    "hint": "Fence breached (unknown while the vehicle doesn't report a fence)"
  },
  {
    "id": "message",
    "label": "Message from the vehicle",
    "group": "Vehicle",
    "type": "text",
    "hint": "A text message from the autopilot (as in the Messages tab) contains these words; true for 2 s after it arrives. Not case-sensitive."
  },
  {
    "id": "missionCommand",
    "label": "Mission command",
    "group": "Mission",
    "type": "choice",
    "hint": "The mission item the vehicle is executing now (from the mission read from the vehicle)",
    "choicesFrom": "commands"
  },
  {
    "id": "lastWpReached",
    "label": "Last waypoint reached",
    "group": "Mission",
    "type": "number",
    "decimals": 0
  },
  {
    "id": "distFromPoint",
    "label": "Distance from a point",
    "group": "Mission",
    "type": "number",
    "arg": "point",
    "hint": "Straight-line distance from the vehicle to a position you enter",
    "quantity": "dist",
    "decimals": 0
  },
  {
    "id": "rc1",
    "label": "RC channel 1",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc2",
    "label": "RC channel 2",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc3",
    "label": "RC channel 3",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc4",
    "label": "RC channel 4",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc5",
    "label": "RC channel 5",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc6",
    "label": "RC channel 6",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc7",
    "label": "RC channel 7",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc8",
    "label": "RC channel 8",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc9",
    "label": "RC channel 9",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc10",
    "label": "RC channel 10",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc11",
    "label": "RC channel 11",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc12",
    "label": "RC channel 12",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc13",
    "label": "RC channel 13",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc14",
    "label": "RC channel 14",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc15",
    "label": "RC channel 15",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "rc16",
    "label": "RC channel 16",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo1",
    "label": "Servo output 1",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo2",
    "label": "Servo output 2",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo3",
    "label": "Servo output 3",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo4",
    "label": "Servo output 4",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo5",
    "label": "Servo output 5",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo6",
    "label": "Servo output 6",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo7",
    "label": "Servo output 7",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo8",
    "label": "Servo output 8",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo9",
    "label": "Servo output 9",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo10",
    "label": "Servo output 10",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo11",
    "label": "Servo output 11",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo12",
    "label": "Servo output 12",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo13",
    "label": "Servo output 13",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo14",
    "label": "Servo output 14",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo15",
    "label": "Servo output 15",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "servo16",
    "label": "Servo output 16",
    "group": "RC & servos",
    "type": "number",
    "unit": "µs",
    "decimals": 0
  },
  {
    "id": "field:altRel",
    "label": "Altitude",
    "group": "Readouts",
    "type": "number",
    "quantity": "alt",
    "decimals": 1
  },
  {
    "id": "field:altMsl",
    "label": "Altitude (MSL)",
    "group": "Readouts",
    "type": "number",
    "quantity": "alt",
    "decimals": 1
  },
  {
    "id": "field:terrainHeight",
    "label": "Terrain Height",
    "group": "Readouts",
    "type": "number",
    "quantity": "alt",
    "decimals": 0
  },
  {
    "id": "field:heightAboveTerrain",
    "label": "Above Terrain",
    "group": "Readouts",
    "type": "number",
    "quantity": "alt",
    "decimals": 1
  },
  {
    "id": "field:groundspeed",
    "label": "Ground Speed",
    "group": "Readouts",
    "type": "number",
    "quantity": "speed",
    "decimals": 1
  },
  {
    "id": "field:airspeed",
    "label": "Air Speed",
    "group": "Readouts",
    "type": "number",
    "quantity": "speed",
    "decimals": 1
  },
  {
    "id": "field:syntheticAirspeed",
    "label": "Synthetic Airspeed",
    "group": "Readouts",
    "type": "number",
    "quantity": "speed",
    "decimals": 1
  },
  {
    "id": "field:climb",
    "label": "Vertical Speed",
    "group": "Readouts",
    "type": "number",
    "quantity": "vspeed",
    "decimals": 1
  },
  {
    "id": "field:windSpeed",
    "label": "Wind Speed",
    "group": "Readouts",
    "type": "number",
    "quantity": "speed",
    "decimals": 1
  },
  {
    "id": "field:windDir",
    "label": "Wind From",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 0
  },
  {
    "id": "field:wpDist",
    "label": "Dist to WP",
    "group": "Mission",
    "type": "number",
    "quantity": "dist",
    "decimals": 0
  },
  {
    "id": "field:distHome",
    "label": "Dist to Home",
    "group": "Readouts",
    "type": "number",
    "quantity": "dist",
    "decimals": 0
  },
  {
    "id": "field:timeInAir",
    "label": "Time in Air (sec)",
    "group": "Readouts",
    "type": "number",
    "unit": "s",
    "decimals": 0
  },
  {
    "id": "field:distFlown",
    "label": "Total Dist Flown",
    "group": "Readouts",
    "type": "number",
    "quantity": "dist",
    "decimals": 0
  },
  {
    "id": "field:yaw",
    "label": "Yaw",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 0
  },
  {
    "id": "field:heading",
    "label": "Heading",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 0
  },
  {
    "id": "field:roll",
    "label": "Roll",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 1
  },
  {
    "id": "field:aoa",
    "label": "Angle of Attack",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 1
  },
  {
    "id": "field:ssa",
    "label": "Sideslip",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 1
  },
  {
    "id": "field:pitch",
    "label": "Pitch",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 1
  },
  {
    "id": "field:throttle",
    "label": "Throttle",
    "group": "Readouts",
    "type": "number",
    "unit": "%",
    "decimals": 0
  },
  {
    "id": "field:currentWp",
    "label": "Current WP",
    "group": "Mission",
    "type": "number",
    "decimals": 0
  },
  {
    "id": "field:navBearing",
    "label": "Nav Bearing",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 0
  },
  {
    "id": "field:targetBearing",
    "label": "Target Bearing",
    "group": "Readouts",
    "type": "number",
    "unit": "°",
    "decimals": 0
  },
  {
    "id": "field:xtrackError",
    "label": "Crosstrack Err",
    "group": "Mission",
    "type": "number",
    "quantity": "short",
    "decimals": 1
  },
  {
    "id": "field:altError",
    "label": "Alt Error",
    "group": "Readouts",
    "type": "number",
    "quantity": "alt",
    "decimals": 1
  },
  {
    "id": "field:aspdError",
    "label": "Speed Error",
    "group": "Readouts",
    "type": "number",
    "quantity": "speed",
    "decimals": 1
  },
  {
    "id": "field:batteryVoltage",
    "label": "Battery",
    "group": "Readouts",
    "type": "number",
    "unit": "V",
    "decimals": 2
  },
  {
    "id": "field:batteryCurrent",
    "label": "Current",
    "group": "Readouts",
    "type": "number",
    "unit": "A",
    "decimals": 1
  },
  {
    "id": "field:batteryRemaining",
    "label": "Battery Left",
    "group": "Readouts",
    "type": "number",
    "unit": "%",
    "decimals": 0
  },
  {
    "id": "field:gpsSats",
    "label": "Satellites",
    "group": "Readouts",
    "type": "number",
    "decimals": 0
  },
  {
    "id": "field:gpsHdop",
    "label": "HDOP",
    "group": "Readouts",
    "type": "number",
    "decimals": 2
  },
  {
    "id": "field:linkQuality",
    "label": "Link Quality",
    "group": "Readouts",
    "type": "number",
    "unit": "%",
    "decimals": 0
  },
  {
    "id": "field:packetsLost",
    "label": "Packets Lost",
    "group": "Readouts",
    "type": "number",
    "decimals": 0
  },
  {
    "id": "field:terrainPending",
    "label": "Terrain Pending",
    "group": "Readouts",
    "type": "number",
    "decimals": 0
  },
  {
    "id": "field:terrainLoaded",
    "label": "Terrain Loaded",
    "group": "Readouts",
    "type": "number",
    "decimals": 0
  }
];

/** What a function can do, in the editor's order. */
export const ACTIONS: ActionDef[] = [
  {
    "kind": "hudText",
    "label": "Show text on the HUD",
    "group": "Show",
    "whileActive": true,
    "params": [
      {
        "key": "text",
        "label": "Text",
        "type": "text",
        "placeholder": "Text",
        "width": 180
      },
      {
        "key": "color",
        "label": "Color",
        "type": "select",
        "options": [
          {
            "value": "green",
            "label": "Green"
          },
          {
            "value": "white",
            "label": "White"
          },
          {
            "value": "yellow",
            "label": "Yellow"
          },
          {
            "value": "red",
            "label": "Red"
          },
          {
            "value": "cyan",
            "label": "Cyan"
          }
        ]
      },
      {
        "key": "size",
        "label": "Size",
        "type": "select",
        "options": [
          {
            "value": "normal",
            "label": "Normal"
          },
          {
            "value": "large",
            "label": "Large"
          }
        ]
      }
    ],
    "defaults": {
      "color": "green",
      "size": "normal",
      "text": ""
    }
  },
  {
    "kind": "message",
    "label": "Show a message",
    "group": "Show",
    "params": [
      {
        "key": "text",
        "label": "Text",
        "type": "text",
        "placeholder": "Message",
        "width": 200
      },
      {
        "key": "level",
        "label": "Level",
        "type": "select",
        "options": [
          {
            "value": "info",
            "label": "Info"
          },
          {
            "value": "warning",
            "label": "Warning"
          },
          {
            "value": "alert",
            "label": "Alert"
          }
        ]
      },
      {
        "key": "popup",
        "label": "Pop up",
        "type": "bool"
      }
    ],
    "defaults": {
      "level": "info",
      "popup": false,
      "text": ""
    }
  },
  {
    "kind": "say",
    "label": "Speak",
    "group": "Sound",
    "params": [
      {
        "key": "text",
        "label": "Words",
        "type": "text",
        "placeholder": "What to say",
        "width": 200
      }
    ],
    "defaults": {
      "text": ""
    }
  },
  {
    "kind": "sound",
    "label": "Play a sound",
    "group": "Sound",
    "params": [
      {
        "key": "sound",
        "label": "Sound",
        "type": "select",
        "options": [
          {
            "value": "chime",
            "label": "Chime"
          },
          {
            "value": "alert",
            "label": "Alert (3 beeps)"
          },
          {
            "value": "alarm",
            "label": "Alarm"
          }
        ]
      }
    ],
    "defaults": {
      "sound": "chime"
    }
  },
  {
    "kind": "setMode",
    "label": "Change flight mode",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "mode",
        "label": "Mode",
        "type": "mode"
      }
    ],
    "defaults": {
      "mode": ""
    }
  },
  {
    "kind": "rtl",
    "label": "Return to launch (RTL)",
    "group": "Vehicle",
    "vehicle": true,
    "params": [],
    "defaults": {}
  },
  {
    "kind": "gotoWp",
    "label": "Go to waypoint",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "seq",
        "label": "Waypoint",
        "type": "number",
        "width": 60
      }
    ],
    "defaults": {
      "seq": 1.0
    }
  },
  {
    "kind": "setServo",
    "label": "Set a servo",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "servo",
        "label": "Servo output",
        "type": "number",
        "width": 44
      },
      {
        "key": "pwm",
        "label": "PWM (µs)",
        "type": "number",
        "width": 60
      }
    ],
    "defaults": {
      "pwm": 1500.0,
      "servo": 9.0
    }
  },
  {
    "kind": "setRelay",
    "label": "Set a relay",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "relay",
        "label": "Relay (first = 0)",
        "type": "number",
        "width": 44
      },
      {
        "key": "state",
        "label": "State",
        "type": "select",
        "options": [
          {
            "value": "on",
            "label": "On"
          },
          {
            "value": "off",
            "label": "Off"
          }
        ]
      }
    ],
    "defaults": {
      "relay": 0.0,
      "state": "on"
    }
  },
  {
    "kind": "setParam",
    "label": "Change a parameter",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "name",
        "label": "Parameter",
        "type": "text",
        "placeholder": "PARAM_NAME",
        "width": 150
      },
      {
        "key": "value",
        "label": "Value",
        "type": "number",
        "width": 70
      }
    ],
    "defaults": {
      "name": "",
      "value": 0.0
    }
  },
  {
    "kind": "arm",
    "label": "Arm",
    "group": "Vehicle",
    "vehicle": true,
    "alwaysAsk": true,
    "params": [],
    "defaults": {}
  },
  {
    "kind": "disarm",
    "label": "Disarm",
    "group": "Vehicle",
    "vehicle": true,
    "alwaysAsk": true,
    "params": [],
    "defaults": {}
  },
  {
    "kind": "readMission",
    "label": "Read the mission from the vehicle",
    "group": "Vehicle",
    "vehicle": true,
    "neverAsk": true,
    "params": [],
    "defaults": {}
  },
  {
    "kind": "writeMission",
    "label": "Write the mission to the vehicle",
    "group": "Vehicle",
    "vehicle": true,
    "params": [],
    "defaults": {}
  },
  {
    "kind": "command",
    "label": "Send a MAVLink command",
    "group": "Vehicle",
    "vehicle": true,
    "params": [
      {
        "key": "command",
        "label": "MAV_CMD",
        "type": "number",
        "width": 64
      },
      {
        "key": "p1",
        "label": "P1",
        "type": "number",
        "width": 52
      },
      {
        "key": "p2",
        "label": "P2",
        "type": "number",
        "width": 52
      },
      {
        "key": "p3",
        "label": "P3",
        "type": "number",
        "width": 52
      },
      {
        "key": "p4",
        "label": "P4",
        "type": "number",
        "width": 52
      },
      {
        "key": "p5",
        "label": "P5",
        "type": "number",
        "width": 52
      },
      {
        "key": "p6",
        "label": "P6",
        "type": "number",
        "width": 52
      },
      {
        "key": "p7",
        "label": "P7",
        "type": "number",
        "width": 52
      }
    ],
    "defaults": {
      "command": 0.0,
      "p1": 0.0,
      "p2": 0.0,
      "p3": 0.0,
      "p4": 0.0,
      "p5": 0.0,
      "p6": 0.0,
      "p7": 0.0
    }
  },
  {
    "kind": "setSwitch",
    "label": "Set a switch",
    "group": "MCS",
    "params": [
      {
        "key": "control",
        "label": "Switch",
        "type": "switch"
      },
      {
        "key": "state",
        "label": "To",
        "type": "select",
        "options": [
          {
            "value": "on",
            "label": "On"
          },
          {
            "value": "off",
            "label": "Off"
          },
          {
            "value": "toggle",
            "label": "Toggle"
          }
        ]
      }
    ],
    "defaults": {
      "control": "",
      "state": "on"
    }
  },
  {
    "kind": "screen",
    "label": "Switch screen",
    "group": "MCS",
    "params": [
      {
        "key": "screen",
        "label": "Screen",
        "type": "screen"
      }
    ],
    "defaults": {
      "screen": "data"
    }
  }
];

/** A vehicle message counts for this long after it arrives (ms). */
export const MESSAGE_WINDOW_MS = 2000;
