// The web demo's pretend vehicle: an ArduPlane over Meigs Field, Chicago, that flies the mission
// it holds (waypoints, loiters, DO_JUMP, RTL, land), answers arm, mode changes, Fly To Here and
// altitude changes, and sends telemetry, status text and ADS-B traffic as the Rust hub would
// (the same events, the same payloads). Simple kinematics: a coordinated turn toward the target,
// a limited climb rate, a steady wind; good enough to look at, not a flight model (that is SITL,
// in the desktop app).
import { bearingDeg, FRAME_ABS } from "../mission/geo";
import { distanceM } from "../core/fields";
import { referenceReadouts } from "../test/readoutReference";
import type { AdsbAircraft, Mission, MissionItem, StatusText, VehicleState } from "../core/types";
import { MODE, modeName, paramValue } from "./data";

export const SYSID = 1;
const COMPID = 1;

/** Where the plane starts: home on Meigs Field's old runway (as in samples/). SIMULATE's Start
 *  moves it ({@link DemoPlane.restart}). */
export const HOME = { lat: 41.8594298, lon: -87.6086869, alt: 181.1 };
const WIND = { direction: 250, speed: 4, speedZ: 0 };
const G = 9.81;
const MAX_BANK = 45;

// Mission commands the plane flies (MAV_CMD).
const WAYPOINT = 16,
  LOITER_UNLIM = 17,
  LOITER_TURNS = 18,
  LOITER_TIME = 19,
  RTL_CMD = 20,
  LAND = 21,
  TAKEOFF = 22;
const LOITER_TO_ALT = 31,
  DO_JUMP = 177;

/** Status text from the "autopilot": the hub sends each one to the UI. */
type Say = (text: string, severity?: number) => void;

interface Orbit {
  lat: number;
  lon: number;
  radius: number;
  /** 1 clockwise, -1 counter-clockwise. */
  dir: number;
}

const rad = (d: number) => (d * Math.PI) / 180;
const deg = (r: number) => (r * 180) / Math.PI;
const wrap180 = (a: number) => ((((a + 180) % 360) + 360) % 360) - 180;
const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));
/** A point `m` meters along `bearing` (flat earth: the demo stays within a few km). */
function move(lat: number, lon: number, bearing: number, m: number) {
  const n = m * Math.cos(rad(bearing));
  const e = m * Math.sin(rad(bearing));
  return { lat: lat + n / 111_320, lon: lon + e / (111_320 * Math.cos(rad(lat))) };
}

export class DemoPlane {
  // Where and how it flies.
  /** Home, MSL; also the ground's altitude everywhere (the demo's world is flat). */
  home = { ...HOME };
  lat = HOME.lat;
  lon = HOME.lon;
  alt = HOME.alt; // MSL
  heading = 0;
  airspeed = 0;
  climb = 0;
  roll = 0;
  pitch = 0;
  throttle = 0;
  onGround = true;
  armed = false;
  mode: number = MODE.MANUAL;

  // What it holds: its mission, fence and rally points (the vehicle's lists, home first).
  lists: Record<"mission" | "fence" | "rally", Mission> = {
    mission: { home: null, items: [] },
    fence: { home: null, items: [] },
    rally: { home: null, items: [] },
  };
  /** The mission item flown, in vehicle numbering (1 = the first item after home). */
  current = 1;
  lastReached: number | null = null;
  private jumps = new Map<number, number>();
  private loiterSince: number | null = null;
  private guided: { lat: number; lon: number; alt: number } | null = null;
  private loiterAt: { lat: number; lon: number; alt: number } | null = null;
  /** Altitude set by "Change altitude", until the next waypoint. */
  private altOverride: number | null = null;

  // Navigation readouts the UI shows.
  wpDist = 0;
  navBearing = 0;
  targetBearing = 0;
  xtrackError = 0;
  altError = 0;
  /** The altitude (MSL) and airspeed guidance asks for; null while disarmed. */
  commanded: { alt: number; speed: number } | null = null;
  aspdError = 0;
  /** The attitude it is steering to (degrees). */
  demanded = { roll: 0, pitch: 0 };

  private lowBatterySaid = false;

  // Battery: a 4S pack drained by the throttle.
  private usedAh = 0;
  private readonly capacityAh = 5;
  private packets = 0;
  private time = 0;

  constructor(private say: Say) {}

  /** Start in the air, flying the mission (the demo opens on something to watch). */
  startFlying(mission: Mission) {
    this.lists.mission = mission;
    const first = mission.items.findIndex((i) => i.command === WAYPOINT);
    this.current = first >= 0 ? first + 1 : 1;
    const wp = mission.items[this.current - 1];
    this.alt = this.home.alt + 100;
    this.airspeed = this.cruise();
    this.onGround = false;
    this.armed = true;
    this.mode = MODE.AUTO;
    this.throttle = 45;
    if (wp) this.heading = bearingDeg(this.lat, this.lon, wp.x, wp.y);
    this.usedAh = 0.6;
  }

  private cruise = () => paramValue("AIRSPEED_CRUISE") ?? 18;
  private loiterRadius = () => Math.abs(paramValue("WP_LOITER_RAD") ?? 60) || 60;
  private wpRadius = () => paramValue("WP_RADIUS") ?? 40;
  private rtlAlt = () => this.home.alt + (paramValue("RTL_ALTITUDE") ?? 100);

  /** An item's altitude, MSL (Terrain altitudes are taken as above home: the demo has no terrain
   *  database). */
  private itemAlt(i: MissionItem) {
    return i.frame === FRAME_ABS ? i.z : this.home.alt + i.z;
  }

  // ---- commands ------------------------------------------------------------------------------

  arm(arm: boolean, force: boolean): string | null {
    if (arm === this.armed) return null;
    if (!arm && !this.onGround && !force) return "Disarming refused: the plane is flying (hold to force)";
    this.armed = arm;
    this.say(arm ? "Throttle armed" : "Throttle disarmed");
    return null;
  }

  setMode(mode: number) {
    if (mode === this.mode) return;
    this.mode = mode;
    this.loiterSince = null;
    this.altOverride = null;
    if (mode === MODE.LOITER || mode === MODE.CIRCLE) this.loiterAt = { lat: this.lat, lon: this.lon, alt: this.alt };
    if (mode === MODE.GUIDED && !this.guided) this.guided = { lat: this.lat, lon: this.lon, alt: this.alt };
    if (mode === MODE.AUTO && this.current < 1) this.current = 1;
  }

  flyTo(lat: number, lon: number, altMsl: number) {
    this.guided = { lat, lon, alt: altMsl };
    this.setMode(MODE.GUIDED);
  }

  changeAltitude(altMsl: number) {
    if (this.mode === MODE.GUIDED && this.guided) this.guided.alt = altMsl;
    else if ((this.mode === MODE.LOITER || this.mode === MODE.CIRCLE) && this.loiterAt) this.loiterAt.alt = altMsl;
    else this.altOverride = altMsl;
  }

  setCurrent(seq: number) {
    const n = this.lists.mission.items.length;
    if (seq < 1 || seq > n) throw `mission item ${seq} is not on the vehicle (it has ${n})`;
    this.current = seq;
    this.loiterSince = null;
    this.jumps.clear();
    this.say(`Mission: ${seq} ${commandName(this.lists.mission.items[seq - 1].command)}`);
  }

  setMission(kind: "mission" | "fence" | "rally", m: Mission) {
    this.lists[kind] = m;
    if (kind === "mission") {
      this.jumps.clear();
      this.loiterSince = null;
      if (this.current > m.items.length) this.current = 1;
    }
  }

  /** SIMULATE's Start: on the ground at `home` facing `heading`, disarmed in Manual, a full
   *  battery. `wipe` also clears what it holds (SITL's -w wipes the whole EEPROM). */
  restart(home: { lat: number; lon: number; alt: number }, heading: number, wipe: boolean) {
    this.home = { ...home };
    Object.assign(this, { lat: home.lat, lon: home.lon, alt: home.alt, heading: ((heading % 360) + 360) % 360 });
    Object.assign(this, { airspeed: 0, climb: 0, roll: 0, pitch: 0, throttle: 0, onGround: true, armed: false });
    this.mode = MODE.MANUAL;
    this.current = 1;
    this.lastReached = null;
    this.jumps.clear();
    this.loiterSince = null;
    this.guided = null;
    this.loiterAt = null;
    this.altOverride = null;
    this.usedAh = 0;
    this.lowBatterySaid = false;
    if (wipe) for (const k of ["mission", "fence", "rally"] as const) this.lists[k] = { home: null, items: [] };
  }

  // ---- the simulation ------------------------------------------------------------------------

  /** Advance `dt` seconds. */
  step(dt: number) {
    this.time += dt;
    this.packets += Math.round(dt * 60);
    const target = this.armed ? this.guidance() : null;
    let wantRoll = 0;
    let wantClimb = 0;
    let wantSpeed = 0;

    if (target && this.onGround) {
      // Takeoff run: full throttle down the runway, rotate at 12 m/s.
      wantSpeed = this.cruise();
      if (this.airspeed > 12) {
        this.onGround = false;
        this.climb = 1; // rotate
      }
    } else if (target) {
      wantRoll = clamp(wrap180(target.course - this.heading) * 1.5, -MAX_BANK, MAX_BANK);
      wantClimb = clamp((target.alt - this.alt) * 0.25, -4, 5);
      wantSpeed = this.cruise();
    }

    // Speed.
    const accel = this.onGround && wantSpeed < this.airspeed ? 3 : 2;
    this.airspeed += clamp(wantSpeed - this.airspeed, -accel * dt, accel * dt);
    if (!this.onGround && this.airspeed < 10 && this.armed) this.airspeed = 10;
    // What guidance commands (takeoff included: its altitude, and cruise speed down the
    // runway), for NAV_CONTROLLER_OUTPUT's errors and the HUD targets.
    this.commanded = target ? { alt: target.alt, speed: wantSpeed } : null;

    // Turn: bank, coordinated turn rate.
    this.roll += clamp((this.onGround ? 0 : wantRoll) - this.roll, -40 * dt, 40 * dt);
    if (!this.onGround && this.airspeed > 1) {
      this.heading = (this.heading + deg((G * Math.tan(rad(this.roll))) / this.airspeed) * dt + 360) % 360;
    }

    // Climb.
    if (!this.onGround) {
      if (!this.armed) wantClimb = -2; // engine off: glide down
      this.demanded = { roll: wantRoll, pitch: deg(Math.atan2(wantClimb, Math.max(this.airspeed, 1))) + 2 };
      this.climb += clamp(clamp(wantClimb, -6, 5) - this.climb, -2 * dt, 2 * dt);
      this.alt += this.climb * dt;
      if (this.alt <= this.home.alt && this.climb < 0) this.touchdown();
      else this.alt = Math.max(this.alt, this.home.alt);
      this.pitch = deg(Math.atan2(this.climb, Math.max(this.airspeed, 1))) + 2;
    } else {
      this.climb = 0;
      this.pitch = 0;
      this.demanded = { roll: 0, pitch: 0 };
    }
    if (!this.armed) this.throttle = 0;
    else if (this.onGround) this.throttle = target ? 100 : 0;
    else this.throttle = clamp(40 + this.climb * 8 + (wantSpeed - this.airspeed) * 5, 0, 100);

    // Move over the ground: air velocity plus the wind (blowing from WIND.direction).
    const w = this.onGround ? 0 : WIND.speed;
    const n = this.airspeed * Math.cos(rad(this.heading)) - w * Math.cos(rad(WIND.direction));
    const e = this.airspeed * Math.sin(rad(this.heading)) - w * Math.sin(rad(WIND.direction));
    const gs = Math.hypot(n, e);
    if (gs > 0.01) Object.assign(this, move(this.lat, this.lon, deg(Math.atan2(e, n)), gs * dt));

    this.usedAh = Math.min(this.capacityAh, this.usedAh + (this.current_A() * dt) / 3600);
    this.checkBattery();
  }

  /** ArduPilot's low battery failsafe (BATT_FS_LOW_ACT): said once, and home unless "None". */
  private checkBattery() {
    const left = 100 * (1 - this.usedAh / this.capacityAh);
    if (left > 25) this.lowBatterySaid = false;
    if (left >= 20 || this.lowBatterySaid) return;
    this.lowBatterySaid = true;
    this.say(`Battery 1 is low ${(this.cellVolts() * 4).toFixed(2)}V used ${Math.round(this.usedAh * 1000)} mAh`, 2);
    if (this.armed && !this.onGround && (paramValue("BATT_FS_LOW_ACT") ?? 0) !== 0 && this.mode !== MODE.RTL) {
      this.setMode(MODE.RTL);
      this.say("Battery failsafe: changing mode to RTL", 2);
    }
  }

  private touchdown() {
    this.alt = this.home.alt;
    this.onGround = true;
    this.climb = 0;
    this.airspeed = Math.min(this.airspeed, 8);
    if (this.armed) {
      this.say("Landed");
      this.armed = false;
      this.say("Throttle disarmed");
    }
    // Armed again in Auto, it flies the mission from the start.
    this.current = 1;
    this.jumps.clear();
  }

  private cellVolts = () => 3.5 + 0.7 * (1 - this.usedAh / this.capacityAh) - this.current_A() * 0.004;
  private current_A = () => 0.6 + (this.armed ? this.throttle * 0.35 : 0);

  /** Where to fly now: the course over the ground and the altitude (MSL); null = nothing (the
   *  manual modes just hold heading and altitude). */
  private guidance(): { course: number; alt: number } | null {
    const hold = { course: this.heading, alt: this.altOverride ?? this.alt };
    switch (this.mode) {
      case MODE.AUTO:
        return this.auto();
      case MODE.RTL:
        return this.orbit({ lat: this.home.lat, lon: this.home.lon, radius: this.loiterRadius(), dir: 1 }, this.rtlAlt());
      case MODE.GUIDED:
        return this.guided ? this.orbit({ ...this.guided, radius: this.loiterRadius(), dir: 1 }, this.guided.alt) : hold;
      case MODE.LOITER:
      case MODE.CIRCLE:
        return this.loiterAt ? this.orbit({ ...this.loiterAt, radius: this.loiterRadius(), dir: 1 }, this.loiterAt.alt) : hold;
      case MODE.TAKEOFF: {
        const alt = this.home.alt + (paramValue("TKOFF_ALT") ?? 50);
        if (this.alt >= alt - 2) this.setMode(MODE.LOITER);
        return { course: this.heading, alt };
      }
      default:
        this.wpDist = 0;
        return this.onGround ? null : hold;
    }
  }

  /** Fly the mission item `current`, moving on when it is done. */
  private auto(): { course: number; alt: number } | null {
    const items = this.lists.mission.items;
    for (let guard = 0; guard < items.length + 1; guard++) {
      const item = items[this.current - 1];
      if (!item) {
        // Past the end: ArduPlane returns home.
        this.say("Mission complete, changing mode to RTL");
        this.setMode(MODE.RTL);
        return this.guidance();
      }
      const done = () => this.reached(item);
      switch (item.command) {
        case TAKEOFF: {
          const alt = this.itemAlt(item);
          if (this.alt >= alt - 2) {
            done();
            continue;
          }
          return { course: this.heading, alt };
        }
        case WAYPOINT: {
          const d = distanceM(this.lat, this.lon, item.x, item.y);
          if (d < this.wpRadius()) {
            this.wpDist = d;
            done();
            continue;
          }
          return this.toward(item.x, item.y, this.altOverride ?? this.itemAlt(item), d);
        }
        case LOITER_UNLIM:
        case LOITER_TURNS:
        case LOITER_TIME:
        case LOITER_TO_ALT: {
          const r = item.command === LOITER_TIME ? item.param3 : item.command === LOITER_TO_ALT ? item.param2 : item.param3;
          const orbit = { lat: item.x, lon: item.y, radius: Math.abs(r) || this.loiterRadius(), dir: r < 0 ? -1 : 1 };
          const alt = this.altOverride ?? this.itemAlt(item);
          const d = distanceM(this.lat, this.lon, item.x, item.y);
          if (this.loiterSince === null && d < orbit.radius + 25) this.loiterSince = this.time;
          const since = this.loiterSince === null ? 0 : this.time - this.loiterSince;
          const lap = (2 * Math.PI * orbit.radius) / this.cruise();
          const finished =
            (item.command === LOITER_TIME && since >= item.param1) ||
            (item.command === LOITER_TURNS && since >= item.param1 * lap) ||
            (item.command === LOITER_TO_ALT && this.loiterSince !== null && Math.abs(this.alt - alt) < 5);
          if (finished) {
            done();
            continue;
          }
          return this.orbit(orbit, alt);
        }
        case DO_JUMP: {
          const left = this.jumps.get(this.current) ?? item.param2;
          if (left !== 0 && item.param1 >= 1 && item.param1 <= items.length) {
            if (left > 0) this.jumps.set(this.current, left - 1);
            this.current = item.param1;
            this.say(`Jump to ${item.param1}${left > 0 ? `, ${left - 1} left` : ""}`);
          } else {
            this.current++;
          }
          continue;
        }
        case RTL_CMD:
          this.setMode(MODE.RTL);
          return this.guidance();
        case LAND: {
          const d = distanceM(this.lat, this.lon, item.x, item.y);
          // Glide in at 3°, from wherever it is.
          const alt = this.itemAlt(item) + Math.max(0, d) * Math.tan(rad(3)) - 1;
          return this.toward(item.x, item.y, Math.min(alt, this.alt), d);
        }
        default: {
          // A DO / CONDITION command (no position): done at once. A position command the demo
          // doesn't model: flown as a waypoint.
          if (item.x === 0 && item.y === 0) {
            this.current++;
            continue;
          }
          const d = distanceM(this.lat, this.lon, item.x, item.y);
          if (d < this.wpRadius()) {
            done();
            continue;
          }
          return this.toward(item.x, item.y, this.itemAlt(item), d);
        }
      }
    }
    return null;
  }

  private reached(item: MissionItem) {
    this.lastReached = this.current;
    if (item.command < 80) this.say(`Reached waypoint #${this.current} dist ${Math.round(this.wpDist)}m`);
    this.current++;
    this.loiterSince = null;
    this.altOverride = null;
    const next = this.lists.mission.items[this.current - 1];
    if (next) this.say(`Mission: ${this.current} ${commandName(next.command)}`);
  }

  private toward(lat: number, lon: number, alt: number, d: number) {
    const b = bearingDeg(this.lat, this.lon, lat, lon);
    this.wpDist = d;
    this.navBearing = b;
    this.targetBearing = b;
    this.altError = alt - this.alt;
    this.xtrackError = d * Math.sin(rad(wrap180(this.heading - b))) * 0.1;
    return { course: b, alt };
  }

  /** Circle a point: steer to the tangent, pulled in or out to the radius. */
  private orbit(o: Orbit, alt: number) {
    const d = distanceM(this.lat, this.lon, o.lat, o.lon);
    const fromCenter = bearingDeg(o.lat, o.lon, this.lat, this.lon);
    const pull = clamp(((d - o.radius) / o.radius) * 90, -60, 80);
    this.wpDist = d;
    this.navBearing = bearingDeg(this.lat, this.lon, o.lat, o.lon);
    this.targetBearing = this.navBearing;
    this.altError = alt - this.alt;
    this.xtrackError = d - o.radius;
    if (d > o.radius * 3) return { course: this.navBearing, alt };
    return { course: (fromCenter + o.dir * (90 + pull) + 360) % 360, alt };
  }

  // ---- what the UI is sent -------------------------------------------------------------------

  /** The VehicleState the Rust pump would send now. */
  snapshot(): VehicleState {
    const remaining = clamp(Math.round(100 * (1 - this.usedAh / this.capacityAh)), 0, 100);
    const cell = this.cellVolts();
    // Velocity over the ground: air velocity plus the wind, as in `step`.
    const w = this.onGround ? 0 : WIND.speed;
    const vn = this.airspeed * Math.cos(rad(this.heading)) - w * Math.cos(rad(WIND.direction));
    const ve = this.airspeed * Math.sin(rad(this.heading)) - w * Math.sin(rad(WIND.direction));
    const groundspeed = Math.hypot(vn, ve);
    // As Rust: none below 1 m/s over the ground.
    const flightPath = groundspeed < 1 ? null : { course: (deg(Math.atan2(ve, vn)) + 360) % 360, angle: deg(Math.atan2(this.climb, groundspeed)) };
    const pwm = (x: number) => Math.round(1500 + clamp(x, -1, 1) * 400);
    const thr = Math.round(1100 + this.throttle * 8);
    const jitter = () => (Math.random() - 0.5) * 0.4;
    const c = this.commanded;
    const altError = c ? c.alt - this.alt : this.altError;
    const aspdError = c ? c.speed - this.airspeed : 0;
    // As Rust: targets only while armed and not in MANUAL (ArduPlane sends no NAV_CONTROLLER_OUTPUT there).
    const flyingTo = this.armed && this.mode !== MODE.MANUAL && c !== null;
    const v = {
      sysid: SYSID,
      compid: COMPID,
      firmware: "ArduPlane",
      mavType: 1,
      vehicleClass: "plane",
      firmwareVersion: { major: 4, minor: 6, patch: 2, release: "official", git: null },
      board: null,
      armed: this.armed,
      modeNum: this.mode,
      modeName: modeName(this.mode),
      systemStatus: this.armed ? 4 : 3,
      connected: true,
      msSinceHeartbeat: Math.round((this.time * 1000) % 1000),
      roll: this.roll,
      pitch: this.pitch,
      yaw: this.heading,
      rollRate: 0,
      pitchRate: 0,
      yawRate: 0,
      lat: this.lat,
      lon: this.lon,
      hasPosition: true,
      positionFresh: true,
      altMsl: this.alt,
      altRel: this.alt - this.home.alt,
      heading: this.heading,
      groundspeed,
      velocityNed: [vn, ve, -this.climb],
      airspeed: this.airspeed,
      airspeedSource: "sensor",
      airspeedSensorFitted: true,
      syntheticAirspeed: this.airspeed,
      tecsAirspeed: this.airspeed,
      climb: this.climb,
      flightPath,
      throttle: Math.round(this.throttle),
      wpDist: this.wpDist,
      navBearing: this.navBearing,
      targetBearing: this.targetBearing,
      xtrackError: this.xtrackError,
      altError,
      aspdError,
      targetAltRel: flyingTo ? c.alt - this.home.alt : null,
      targetAirspeed: flyingTo ? Math.max(0, c.speed) : null,
      currentWp: this.mode === MODE.AUTO ? this.current : 0,
      home: { ...this.home },
      gpsFix: 3,
      gpsSats: 16,
      gpsHdop: 0.7,
      batteryVoltage: cell * 4,
      batteryCurrent: this.current_A(),
      batteryRemaining: remaining,
      packetsReceived: this.packets,
      packetsLost: 0,
      linkQuality: 100,
      prearmOk: true,
      prearmEnabled: true,
      outputsActive: true,
      ekf: { velocity: 0.05, posHoriz: 0.04, posVert: 0.06, compass: 0.03, terrain: 0, flags: 0x33f },
      vibration: { x: 4 + jitter(), y: 4 + jitter(), z: 9 + jitter(), clip0: 0, clip1: 0, clip2: 0 },
      radio: null,
      wind: { ...WIND },
      aoa: this.onGround ? 0 : 3 + this.pitch * 0.1,
      ssa: 0,
      rcChannels: [1500, 1500, 1100, 1500, 1800, 1500, 1500, 1500],
      servoOutputs: [pwm(this.roll / MAX_BANK), pwm(-this.pitch / 20), this.armed ? thr : 1000, 1500, 0, 0, 0, 0],
      fenceBreached: null,
      lastWpReached: this.lastReached,
      landedState: this.onGround ? 1 : 2,
      terrain: null,
      terrainSupply: null,
      flight: null,
      batteries: [
        { id: 0, voltage: cell * 4, cells: [cell, cell, cell, cell], current: this.current_A(), consumed: this.usedAh * 3600, remaining, temperature: 303 },
      ],
      magField: [5.2e-5],
      accelCal: null,
      magCal: [],
      sources: {},
    } as Omit<VehicleState, "readouts">;
    return { ...v, readouts: referenceReadouts(v as VehicleState) } as VehicleState;
  }
}

/** "WAYPOINT", as ArduPilot's "Mission: 3 WP" line names them (short). */
function commandName(cmd: number): string {
  return (
    (
      { 16: "WP", 17: "LoitUnlim", 18: "LoitTurns", 19: "LoitTime", 20: "RTL", 21: "Land", 22: "Takeoff", 31: "LoitAltitude", 177: "Jump" } as Record<
        number,
        string
      >
    )[cmd] ?? `Cmd ${cmd}`
  );
}

/** Other aircraft near Meigs Field (from the plane's ADS-B receiver), flying circuits. */
export class DemoTraffic {
  private t = 0;
  step(dt: number) {
    this.t += dt;
  }
  list(): AdsbAircraft[] {
    const circle = (
      icao: number,
      callsign: string,
      cLat: number,
      cLon: number,
      r: number,
      speed: number,
      altitude: number,
      category: AdsbAircraft["category"],
      dir = 1,
    ) => {
      const a = (dir * this.t * speed) / r;
      const p = move(cLat, cLon, deg(a), r);
      return {
        icao,
        callsign,
        squawk: 1200,
        lat: p.lat,
        lon: p.lon,
        altitude,
        altitudeKind: "geometric",
        heading: (deg(a) + dir * 90 + 360) % 360,
        speed,
        vspeed: 0,
        category,
        simulated: true,
        age: 0.5,
        reporter: SYSID,
      } as AdsbAircraft;
    };
    return [circle(0xa1b2c3, "N43RM", 41.88, -87.58, 2500, 50, 600, "light"), circle(0xa4d5e6, "N44HC", 41.845, -87.625, 900, 30, 300, "rotorcraft", -1)];
  }
}

/** A status text the hub would forward (`time` in ms since the epoch). */
export const statusText = (text: string, severity = 6): StatusText => ({ sysid: SYSID, severity, text, time: Date.now() });
