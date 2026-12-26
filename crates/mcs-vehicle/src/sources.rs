//! Extra value sources for the HUD's user items (LAYOUT > AHRS / HUD): everything a vehicle
//! reports beyond the readouts ([`crate::readouts`]) (second GPS, IMUs, ESCs, each battery and
//! servo, PID tuning, engine, generator, transponder…), a few values worked out from them, and
//! the vehicle's own named values (NAMED_VALUE_FLOAT / INT, from scripts).
//!
//! There are hundreds, so a snapshot carries only the ones the UI said it shows
//! ([`Sources::watch`]). Most are one field of one message: a row in [`build`]. Values are SI or
//! the row's fixed unit; one that is unknown right now is absent, never a made-up number.
//! Times come from the vehicle's own clock (time since boot), so they are also right while a log
//! plays, at any speed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mavlink::{MavHeader, Message, MessageData};
use serde::Serialize;

use crate::mission::MissionItem;
use crate::modes::Firmware;
use crate::params::{decode_value, id_str};
use crate::readouts::{self, GPS_FIX, Quantity, ReadoutValue, distance_m, f};
use crate::texts::Joiner;
use crate::vehicle::{Flight, VehicleState};

/// A source as the UI lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDef {
    pub id: String,
    pub label: String,
    /// The heading it is listed under.
    pub group: String,
    /// Converted to the user's display units; else shown with `unit`.
    pub quantity: Option<Quantity>,
    pub unit: Option<&'static str>,
    /// Decimals shown (for SI; the UI adapts them to the display unit).
    pub decimals: u8,
    /// Words or a time (H:MM:SS), not a number.
    pub text: bool,
    /// Parameters it is worked out with: the UI reads them by name when it shows the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<&'static [&'static str]>,
}

/// Ids of the vehicle's named values: this, then the name it sends (`named:rangeL`).
pub const NAMED_PREFIX: &str = "named:";
/// Names kept per vehicle (caps memory: they come from the link).
const MAX_NAMED: usize = 256;
/// A longer gap between two positions isn't added to the flight time or distance.
const MAX_GAP_MS: u32 = 5_000;
const G: f64 = 9.80665;
/// One degree of latitude on the sphere [`distance_m`] uses, m.
const M_PER_DEG: f64 = 6_371_000.0 * std::f64::consts::PI / 180.0;
/// Roll closer to level than this is flying straight: no turn radius.
const LEVEL_DEG: f64 = 1.0;

type Calc = fn(&Vehicle, usize) -> Option<ReadoutValue>;

enum From {
    /// `path` in the latest message `msg` (of instance `inst`), times `scale`; `none`: the value
    /// that means "not known"; `strip`: the enum's prefix, for words.
    Field {
        msg: u32,
        inst: u8,
        path: String,
        scale: f64,
        none: Option<f64>,
        strip: &'static str,
    },
    /// Worked out; the number is which one of a family (RC channel, cell…).
    Calc(Calc, usize),
}

struct Source {
    def: SourceDef,
    from: From,
}

impl Source {
    fn quantity(mut self, q: Quantity) -> Self {
        self.def.quantity = Some(q);
        self
    }
    fn unit(mut self, u: &'static str) -> Self {
        self.def.unit = Some(u);
        self
    }
    fn decimals(mut self, n: u8) -> Self {
        self.def.decimals = n;
        self
    }
    fn scale(mut self, by: f64) -> Self {
        if let From::Field { scale, .. } = &mut self.from {
            *scale = by;
        }
        self
    }
    fn none(mut self, v: impl Into<f64>) -> Self {
        if let From::Field { none, .. } = &mut self.from {
            *none = Some(v.into());
        }
        self
    }
    fn inst(mut self, i: u8) -> Self {
        if let From::Field { inst, .. } = &mut self.from {
            *inst = i;
        }
        self
    }
    /// Words: an enum's or flags' names without `prefix`.
    fn words(mut self, prefix: &'static str) -> Self {
        self.def.text = true;
        if let From::Field { strip, .. } = &mut self.from {
            *strip = prefix;
        }
        self
    }
    fn params(mut self, names: &'static [&'static str]) -> Self {
        self.def.params = Some(names);
        self
    }
    fn text(mut self) -> Self {
        self.def.text = true;
        self
    }
}

#[derive(Default)]
struct Table {
    sources: Vec<Source>,
    by_id: HashMap<String, usize>,
    /// The messages they read: the ones worth keeping.
    messages: HashSet<u32>,
    group: String,
}

impl Table {
    fn group(&mut self, name: impl Into<String>) {
        self.group = name.into();
    }
    fn def(&self, id: impl Into<String>, label: impl Into<String>) -> SourceDef {
        SourceDef {
            id: id.into(),
            label: label.into(),
            group: self.group.clone(),
            quantity: None,
            unit: None,
            decimals: 0,
            text: false,
            params: None,
        }
    }
    /// One field (`NAME.field`, `NAME.field.2` for an array's third value) of a message.
    fn field(&self, id: impl Into<String>, label: impl Into<String>, at: &str) -> Source {
        let (msg, path) = at.split_once('.').unwrap_or((at, ""));
        // An unknown name never matches a message; `every_field_exists` catches it.
        let msg = MavMessage::message_id_from_name(msg).unwrap_or(u32::MAX);
        Source {
            def: self.def(id, label),
            from: From::Field {
                msg,
                inst: 0,
                path: path.into(),
                scale: 1.0,
                none: None,
                strip: "",
            },
        }
    }
    fn calc(&self, id: impl Into<String>, label: impl Into<String>, i: usize, c: Calc) -> Source {
        Source {
            def: self.def(id, label),
            from: From::Calc(c, i),
        }
    }
    fn add(&mut self, s: Source) {
        if let From::Field { msg, .. } = s.from {
            self.messages.insert(msg);
        }
        self.by_id.insert(s.def.id.clone(), self.sources.len());
        self.sources.push(s);
    }
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(build)
}

/// Every source, in the order the UI lists them.
pub fn defs() -> impl Iterator<Item = &'static SourceDef> {
    table().sources.iter().map(|s| &s.def)
}

/// RC3_REVERSED: ArduPilot; RC3_REV (-1 = reversed): PX4 and ArduPilot before 2018.
const CH3_PARAMS: &[&str] = &["RC3_MIN", "RC3_MAX", "RC3_REVERSED", "RC3_REV"];
/// ArduPilot's FENCE_*, PX4's GF_*.
const FENCE_PARAMS: &[&str] = &["FENCE_TYPE", "FENCE_RADIUS", "FENCE_OPTIONS", "GF_MAX_HOR_DIST"];
/// A gimbal closer to level than this (°) points at no ground worth naming.
const MIN_DEPRESSION_DEG: f64 = 2.0;

const U16_NONE: u16 = u16::MAX;
const I16_NONE: i16 = i16::MAX;

/// The sources. A new one: a row here.
fn build() -> Table {
    use Quantity::*;
    let mut b = Table::default();
    let t = &mut b;

    t.group("Flight");
    t.add(
        t.field("rollRate", "Roll rate", "ATTITUDE.rollspeed")
            .scale(180.0 / std::f64::consts::PI)
            .unit("°/s")
            .decimals(1),
    );
    t.add(
        t.field("pitchRate", "Pitch rate", "ATTITUDE.pitchspeed")
            .scale(180.0 / std::f64::consts::PI)
            .unit("°/s")
            .decimals(1),
    );
    t.add(
        t.field("yawRate", "Yaw rate", "ATTITUDE.yawspeed")
            .scale(180.0 / std::f64::consts::PI)
            .unit("°/s")
            .decimals(1),
    );
    t.add(t.calc("turnRate", "Turn rate (from bank)", 0, |c, _| num(c.turn()?.0)).unit("°/s").decimals(1));
    t.add(t.calc("turnRadius", "Turn radius", 0, |c, _| num(c.turn()?.1)).quantity(Short));
    t.add(
        t.calc("loadFactor", "Load factor in the turn", 0, |c, _| {
            let cos = f(c.v.roll).to_radians().cos();
            if cos > 0.05 { num(1.0 / cos) } else { None }
        })
        .unit("g")
        .decimals(2),
    );
    t.add(
        t.calc("glideRatio", "Glide ratio", 0, |c, _| {
            let sink = -f(c.v.climb);
            if sink > 0.1 { num(f(c.v.groundspeed) / sink) } else { None }
        })
        .decimals(1),
    );
    t.add(
        t.calc("targetAlt", "Target altitude", 0, |c, _| num(f(c.v.target_alt_rel?)))
            .quantity(Alt)
            .decimals(1),
    );
    t.add(
        t.calc("targetAirspeed", "Target airspeed", 0, |c, _| num(f(c.v.target_airspeed?)))
            .quantity(Speed)
            .decimals(1),
    );
    t.add(
        t.field("speedNorth", "Speed north", "GLOBAL_POSITION_INT.vx")
            .scale(0.01)
            .quantity(Speed)
            .decimals(1),
    );
    t.add(
        t.field("speedEast", "Speed east", "GLOBAL_POSITION_INT.vy")
            .scale(0.01)
            .quantity(Speed)
            .decimals(1),
    );
    t.add(
        t.field("speedDown", "Speed down", "GLOBAL_POSITION_INT.vz")
            .scale(0.01)
            .quantity(Vspeed)
            .decimals(1),
    );
    t.add(
        t.calc("speed3d", "Speed (3D)", 0, |c, _| {
            num(c.length("GLOBAL_POSITION_INT", ["vx", "vy", "vz"])? / 100.0)
        })
        .quantity(Speed)
        .decimals(1),
    );
    t.add(
        t.calc("windVertical", "Wind, vertical", 0, |c, _| num(f(c.v.wind?.speed_z)))
            .quantity(Vspeed)
            .decimals(1),
    );
    t.add(
        t.calc("horizonDist", "Distance to the horizon", 0, |c, _| {
            let h = f(c.v.alt_rel);
            if h > 0.0 { num((2.0 * 6_371_000.0 * h).sqrt()) } else { None }
        })
        .quantity(Dist),
    );
    t.add(
        t.calc("armed", "Armed / disarmed", 0, |c, _| word(if c.v.armed { "Armed" } else { "Disarmed" }))
            .text(),
    );
    t.add(t.field("vehicleState", "Vehicle state", "HEARTBEAT.system_status").words("MAV_STATE_"));
    t.add(
        t.calc("landedState", "Landed state", 0, |c, _| {
            word(match c.v.landed_state? {
                1 => "On ground",
                2 => "In air",
                3 => "Takeoff",
                4 => "Landing",
                _ => return None,
            })
        })
        .text(),
    );
    t.add(
        t.calc("vtolState", "VTOL state", 0, |c, _| {
            let Some(MavMessage::EXTENDED_SYS_STATE(e)) = c.message("EXTENDED_SYS_STATE", 0) else {
                return None;
            };
            word(match e.vtol_state {
                apm::MavVtolState::MAV_VTOL_STATE_TRANSITION_TO_FW => "To forward flight",
                apm::MavVtolState::MAV_VTOL_STATE_TRANSITION_TO_MC => "To hover",
                apm::MavVtolState::MAV_VTOL_STATE_MC => "Hover",
                apm::MavVtolState::MAV_VTOL_STATE_FW => "Forward flight",
                _ => return None,
            })
        })
        .text(),
    );
    t.add(
        t.calc("prearm", "Pre-arm checks", 0, |c, _| {
            word(if c.v.prearm_ok? { "Ready to arm" } else { "Not ready to arm" })
        })
        .text(),
    );
    t.add(
        t.calc("safetySwitch", "Safety switch", 0, |c, _| {
            word(if c.v.outputs_active? { "Off (outputs live)" } else { "Safe" })
        })
        .text(),
    );
    t.add(
        t.calc("lastMessage", "Last message", 0, |c, _| c.last_text.clone().map(ReadoutValue::Text))
            .text(),
    );
    t.add(
        t.calc("lastWarning", "Last warning or error", 0, |c, _| c.last_warning.clone().map(ReadoutValue::Text))
            .text(),
    );

    t.group("Time and distance");
    t.add(t.calc("flightTime", "Flight time (since arming)", 0, |c, _| time(c.track.air_ms)).text());
    t.add(
        t.calc("flightTimeTotal", "Flight time (since connecting)", 0, |c, _| time(c.track.air_total_ms))
            .text(),
    );
    t.add(
        t.calc("armedTime", "Time armed", 0, |c, _| {
            time(u64::from(c.track.boot_ms?.saturating_sub(c.track.armed_at?)))
        })
        .text(),
    );
    t.add(
        t.calc("distTraveled", "Distance flown (since arming)", 0, |c, _| num(c.track.distance))
            .quantity(Dist),
    );
    t.add(t.calc("timeToWp", "Time to waypoint", 0, |c, _| c.time_over(f(c.v.wp_dist))).text());
    t.add(t.calc("timeToHome", "Time to home", 0, |c, _| c.time_over(c.home_distance()?)).text());
    t.add(t.calc("bootTime", "Time since boot", 0, |c, _| time(u64::from(c.track.boot_ms?))).text());
    t.add(
        t.calc("utcTime", "Vehicle's clock (UTC)", 0, |c, _| {
            // 0 (or the time since boot) until it has the time from a GPS.
            let s = c.number("SYSTEM_TIME", 0, "time_unix_usec").filter(|&us| us > 1e15)? as u64 / 1_000_000;
            Some(ReadoutValue::Text(format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)))
        })
        .text(),
    );

    t.group("Navigation");
    t.add(t.field("navRoll", "Demanded roll", "NAV_CONTROLLER_OUTPUT.nav_roll").unit("°").decimals(1));
    t.add(t.field("navPitch", "Demanded pitch", "NAV_CONTROLLER_OUTPUT.nav_pitch").unit("°").decimals(1));
    t.add(t.calc("homeAlt", "Home altitude (MSL)", 0, |c, _| num(c.v.home?.alt)).quantity(Alt).decimals(1));
    t.add(
        t.calc("bearingToHome", "Bearing to home", 0, |c, _| {
            let h = c.v.home?;
            c.v.has_position.then(|| bearing(c.v.lat, c.v.lon, h.lat, h.lon)).and_then(num)
        })
        .unit("°"),
    );
    t.add(
        t.calc("azimuthFromHome", "Azimuth from home to vehicle", 0, |c, _| {
            let h = c.v.home?;
            c.v.has_position.then(|| bearing(h.lat, h.lon, c.v.lat, c.v.lon)).and_then(num)
        })
        .unit("°"),
    );
    t.add(
        t.calc("elevationFromHome", "Elevation from home to vehicle", 0, |c, _| {
            num(f(c.v.alt_rel).atan2(c.home_distance()?).to_degrees())
        })
        .unit("°")
        .decimals(1),
    );
    t.add(t.calc("lastWpReached", "Last waypoint reached", 0, |c, _| num(f64::from(c.v.last_wp_reached?))));
    t.add(
        t.calc("fenceState", "Geofence", 0, |c, _| {
            word(if c.v.fence_breached? { "Breached" } else { "Inside" })
        })
        .text(),
    );
    t.add(
        t.calc("fenceDist", "Geofence distance", 0, |c, _| num(c.fence_distance()?))
            .quantity(Dist)
            .params(FENCE_PARAMS),
    );
    t.add(t.field("fenceBreaches", "Geofence breaches", "FENCE_STATUS.breach_count"));
    t.add(t.field("fenceType", "Geofence, last breach", "FENCE_STATUS.breach_type").words("FENCE_BREACH_"));
    t.add(
        t.field("terrainSpacing", "Terrain grid spacing", "TERRAIN_REPORT.spacing")
            .quantity(Short)
            .none(0),
    );

    for (g, m, p) in [(1, "GPS_RAW_INT", "gps1"), (2, "GPS2_RAW", "gps2")] {
        t.group(format!("GPS {g}"));
        let id = |s: &str| format!("{p}{s}");
        let label = |s: &str| format!("GPS {g} {s}");
        let at = |s: &str| format!("{m}.{s}");
        t.add(
            t.calc(id("Fix"), label("fix"), g, |c, g| {
                let fix = match (c.message("GPS_RAW_INT", 0), c.message("GPS2_RAW", 0)) {
                    (Some(MavMessage::GPS_RAW_INT(x)), _) if g == 1 => x.fix_type as usize,
                    (_, Some(MavMessage::GPS2_RAW(x))) if g == 2 => x.fix_type as usize,
                    _ => return None,
                };
                word(GPS_FIX.get(fix)?)
            })
            .text(),
        );
        t.add(t.field(id("Sats"), label("satellites"), &at("satellites_visible")).none(255));
        t.add(t.field(id("Hdop"), label("HDOP"), &at("eph")).scale(0.01).none(U16_NONE).decimals(2));
        t.add(t.field(id("Vdop"), label("VDOP"), &at("epv")).scale(0.01).none(U16_NONE).decimals(2));
        t.add(t.calc(id("Lat"), label("latitude"), g, |c, g| num(c.gps_position(g)?.0)).decimals(7));
        t.add(t.calc(id("Lon"), label("longitude"), g, |c, g| num(c.gps_position(g)?.1)).decimals(7));
        t.add(t.field(id("Alt"), label("altitude (MSL)"), &at("alt")).scale(1e-3).quantity(Alt).decimals(1));
        t.add(
            t.field(id("Speed"), label("ground speed"), &at("vel"))
                .scale(0.01)
                .none(U16_NONE)
                .quantity(Speed)
                .decimals(1),
        );
        t.add(t.field(id("Course"), label("course"), &at("cog")).scale(0.01).none(U16_NONE).unit("°"));
        // 0: this GPS doesn't measure yaw; 65535: it does, but has none now.
        t.add(
            t.calc(id("Yaw"), label("yaw"), g, |c, g| {
                let yaw = c.number(if g == 1 { "GPS_RAW_INT" } else { "GPS2_RAW" }, 0, "yaw")?;
                if yaw == 0.0 || yaw == f64::from(U16_NONE) { None } else { num(yaw / 100.0) }
            })
            .unit("°"),
        );
        t.add(
            t.field(id("HAcc"), label("horizontal accuracy"), &at("h_acc"))
                .scale(1e-3)
                .none(0)
                .quantity(Short)
                .decimals(2),
        );
        t.add(
            t.field(id("VAcc"), label("vertical accuracy"), &at("v_acc"))
                .scale(1e-3)
                .none(0)
                .quantity(Short)
                .decimals(2),
        );
        t.add(
            t.field(id("SAcc"), label("speed accuracy"), &at("vel_acc"))
                .scale(1e-3)
                .none(0)
                .quantity(Speed)
                .decimals(2),
        );
        t.add(
            t.field(id("YawAcc"), label("yaw accuracy"), &at("hdg_acc"))
                .scale(1e-5)
                .none(0)
                .unit("°")
                .decimals(1),
        );
    }

    t.group("Attitude and position estimates");
    t.add(
        t.field("ahrs2Roll", "AHRS2 roll", "AHRS2.roll")
            .scale(180.0 / std::f64::consts::PI)
            .unit("°")
            .decimals(1),
    );
    t.add(
        t.field("ahrs2Pitch", "AHRS2 pitch", "AHRS2.pitch")
            .scale(180.0 / std::f64::consts::PI)
            .unit("°")
            .decimals(1),
    );
    t.add(
        t.calc("ahrs2Yaw", "AHRS2 yaw", 0, |c, _| {
            num(c.number("AHRS2", 0, "yaw")?.to_degrees().rem_euclid(360.0))
        })
        .unit("°"),
    );
    t.add(t.field("ahrs2Alt", "AHRS2 altitude (MSL)", "AHRS2.altitude").quantity(Alt).decimals(1));
    t.add(t.calc("ahrs2Lat", "AHRS2 latitude", 0, |c, _| num(c.ahrs2_position()?.0)).decimals(7));
    t.add(t.calc("ahrs2Lon", "AHRS2 longitude", 0, |c, _| num(c.ahrs2_position()?.1)).decimals(7));
    t.add(
        t.field("posNorth", "Position north of the origin", "LOCAL_POSITION_NED.x")
            .quantity(Short)
            .decimals(1),
    );
    t.add(
        t.field("posEast", "Position east of the origin", "LOCAL_POSITION_NED.y")
            .quantity(Short)
            .decimals(1),
    );
    t.add(
        t.field("posDown", "Position below the origin", "LOCAL_POSITION_NED.z")
            .quantity(Short)
            .decimals(1),
    );
    for (i, name) in ["velocity", "horizontal position", "vertical position", "compass", "terrain altitude"]
        .iter()
        .enumerate()
    {
        t.add(
            t.calc(format!("ekf{i}"), format!("EKF {name} variance"), i, |c, i| {
                let e = c.v.ekf?;
                num(f(*[e.velocity, e.pos_horiz, e.pos_vert, e.compass, e.terrain].get(i)?))
            })
            .decimals(2),
        );
    }
    t.add(
        t.field("ekfAirspeed", "EKF airspeed variance", "EKF_STATUS_REPORT.airspeed_variance")
            .decimals(2),
    );
    t.add(t.calc("ekfFlags", "EKF status flags", 0, |c, _| num(f64::from(c.v.ekf?.flags))));

    for (i, m) in ["RAW_IMU", "SCALED_IMU2", "SCALED_IMU3"].into_iter().enumerate() {
        let n = i + 1;
        t.group(format!("IMU {n}"));
        for axis in ["x", "y", "z"] {
            let up = axis.to_uppercase();
            t.add(
                t.field(format!("imu{n}Acc{up}"), format!("IMU {n} acceleration {up}"), &format!("{m}.{axis}acc"))
                    .scale(G / 1000.0)
                    .unit("m/s²")
                    .decimals(2),
            );
            t.add(
                t.field(format!("imu{n}Gyro{up}"), format!("IMU {n} gyro {up}"), &format!("{m}.{axis}gyro"))
                    .scale(0.18 / std::f64::consts::PI)
                    .unit("°/s")
                    .decimals(1),
            );
            t.add(
                t.field(format!("imu{n}Mag{up}"), format!("Compass {n} {up}"), &format!("{m}.{axis}mag"))
                    .unit("mG"),
            );
        }
        const IMU: [&str; 3] = ["RAW_IMU", "SCALED_IMU2", "SCALED_IMU3"];
        t.add(
            t.calc(format!("imu{n}Acc"), format!("IMU {n} acceleration, total"), i, |c, i| {
                num(c.length(IMU.get(i)?, ["xacc", "yacc", "zacc"])? * G / 1000.0)
            })
            .unit("m/s²")
            .decimals(2),
        );
        t.add(
            t.calc(format!("imu{n}Gyro"), format!("IMU {n} gyro, total"), i, |c, i| {
                num(c.length(IMU.get(i)?, ["xgyro", "ygyro", "zgyro"])? * 0.18 / std::f64::consts::PI)
            })
            .unit("°/s")
            .decimals(1),
        );
        t.add(
            t.calc(format!("imu{n}Mag"), format!("Compass {n} field strength"), i, |c, i| {
                num(c.length(IMU.get(i)?, ["xmag", "ymag", "zmag"])?)
            })
            .unit("mG"),
        );
        t.add(
            t.field(format!("imu{n}Temp"), format!("IMU {n} temperature"), &format!("{m}.temperature"))
                .scale(0.01)
                .none(0)
                .unit("°C")
                .decimals(1),
        );
    }

    t.group("Vibration");
    for (axis, up) in [("x", "X"), ("y", "Y"), ("z", "Z")] {
        t.add(
            t.field(format!("vibe{up}"), format!("Vibration {up}"), &format!("VIBRATION.vibration_{axis}"))
                .unit("m/s²")
                .decimals(1),
        );
    }
    for i in 0..3 {
        t.add(t.field(
            format!("clip{i}"),
            format!("Accelerometer {} clipping", i + 1),
            &format!("VIBRATION.clipping_{i}"),
        ));
    }

    for n in 1..=9u8 {
        t.group(format!("Battery {n}"));
        let i = usize::from(n - 1);
        let id = |s: &str| format!("batt{n}{s}");
        let label = |s: &str| format!("Battery {n} {s}");
        t.add(
            t.calc(id("Voltage"), label("voltage"), i, |c, i| num(f(c.battery(i)?.voltage)))
                .unit("V")
                .decimals(2),
        );
        t.add(
            t.calc(id("Current"), label("current"), i, |c, i| num(f(c.battery(i)?.current?)))
                .unit("A")
                .decimals(1),
        );
        t.add(
            t.calc(id("Power"), label("power"), i, |c, i| {
                let b = c.battery(i)?;
                num(f(b.voltage) * f(b.current?))
            })
            .unit("W"),
        );
        t.add(
            t.calc(id("Remaining"), label("left"), i, |c, i| num(f64::from(c.battery(i)?.remaining?)))
                .unit("%"),
        );
        t.add(t.calc(id("Used"), label("used"), i, |c, i| num(c.used_mah(i)?)).unit("mAh"));
        t.add(
            t.field(id("Energy"), label("energy used"), "BATTERY_STATUS.energy_consumed")
                .inst(n - 1)
                .scale(100.0 / 3600.0)
                .none(-1)
                .unit("Wh")
                .decimals(1),
        );
        t.add(
            t.calc(id("TimeLeft"), label("time left"), i, |c, i| {
                let s = c.number("BATTERY_STATUS", i as u8, "time_remaining").filter(|&s| s > 0.0)?;
                time(s as u64 * 1000)
            })
            .text(),
        );
        t.add(
            t.calc(id("Temp"), label("temperature"), i, |c, i| num(f(c.battery(i)?.temperature?) - 273.15))
                .unit("°C")
                .decimals(1),
        );
        for cell in 0..if n <= 2 { 14 } else { 0 } {
            t.add(
                t.calc(
                    format!("batt{n}Cell{}", cell + 1),
                    format!("Battery {n} cell {}", cell + 1),
                    i * 100 + cell,
                    |c, k| num(f(*c.battery(k / 100)?.cells.get(k % 100)?)),
                )
                .unit("V")
                .decimals(2),
            );
        }
    }
    t.group("Battery use");
    t.add(t.calc("mahPerKm", "Battery used per km", 0, |c, _| num(c.mah_per_km()?)).unit("mAh/km"));
    t.add(
        t.calc("distLeft", "Distance left on the battery", 0, |c, _| {
            let left = f64::from(c.battery(0)?.remaining.filter(|&p| p < 100)?);
            // What the used share was worth in mAh tells what the rest is worth.
            num(c.used_mah(0)? * left / (100.0 - left) / c.mah_per_km()? * 1000.0)
        })
        .quantity(Dist),
    );

    t.group("Power and board");
    t.add(
        t.field("boardVcc", "Board voltage", "POWER_STATUS.Vcc")
            .scale(1e-3)
            .none(0)
            .unit("V")
            .decimals(2),
    );
    t.add(
        t.field("servoVcc", "Servo rail voltage", "POWER_STATUS.Vservo")
            .scale(1e-3)
            .unit("V")
            .decimals(2),
    );
    t.add(t.field("powerFlags", "Power status", "POWER_STATUS.flags").words("MAV_POWER_STATUS_"));
    t.add(t.field("hwVcc", "Hardware voltage", "HWSTATUS.Vcc").scale(1e-3).unit("V").decimals(2));
    t.add(t.field("i2cErrors", "I2C errors", "HWSTATUS.I2Cerr"));
    t.add(
        t.field("mcuTemp", "Processor temperature", "MCU_STATUS.MCU_temperature")
            .scale(0.01)
            .unit("°C")
            .decimals(1),
    );
    t.add(
        t.field("mcuVolt", "Processor voltage", "MCU_STATUS.MCU_voltage")
            .scale(1e-3)
            .unit("V")
            .decimals(2),
    );
    t.add(
        t.field("mcuVoltMin", "Processor voltage, lowest", "MCU_STATUS.MCU_voltage_min")
            .scale(1e-3)
            .unit("V")
            .decimals(2),
    );
    t.add(
        t.field("mcuVoltMax", "Processor voltage, highest", "MCU_STATUS.MCU_voltage_max")
            .scale(1e-3)
            .unit("V")
            .decimals(2),
    );
    t.add(t.field("cpuLoad", "Processor load", "SYS_STATUS.load").scale(0.1).unit("%").decimals(1));
    t.add(
        t.calc("freeMemory", "Free memory", 0, |c, _| {
            // freemem stops at 65535: freemem32 has the rest (0 on firmware from before it).
            let big = c.number("MEMINFO", 0, "freemem32").filter(|&x| x > 0.0);
            num(big.or_else(|| c.number("MEMINFO", 0, "freemem"))? / 1000.0)
        })
        .unit("kB"),
    );
    for n in 1..=4 {
        t.add(t.field(
            format!("errors{n}"),
            format!("Autopilot error count {n}"),
            &format!("SYS_STATUS.errors_count{n}"),
        ));
    }
    t.add(
        t.calc("firmware", "Firmware version", 0, |c, _| {
            Some(ReadoutValue::Text(c.v.firmware_version.as_ref()?.number()))
        })
        .text(),
    );
    t.add(t.calc("board", "Board", 0, |c, _| c.v.board.clone().map(ReadoutValue::Text)).text());
    t.add(t.field("boardUid", "Board id", "AUTOPILOT_VERSION.uid").none(0));

    t.group("Telemetry link");
    for (i, (id, label)) in [
        ("rssi", "Radio signal, ground"),
        ("remRssi", "Radio signal, vehicle"),
        ("noise", "Radio noise, ground"),
        ("remNoise", "Radio noise, vehicle"),
        ("rxErrors", "Radio receive errors"),
        ("fixedPackets", "Radio packets corrected"),
    ]
    .into_iter()
    .enumerate()
    {
        t.add(t.calc(id, label, i, |c, i| {
            let r = c.v.radio?;
            num(f64::from(
                *[
                    u16::from(r.rssi),
                    u16::from(r.remrssi),
                    u16::from(r.noise),
                    u16::from(r.remnoise),
                    r.rxerrors,
                    r.fixed,
                ]
                .get(i)?,
            ))
        }));
    }
    t.add(
        t.calc("txBuffer", "Radio transmit buffer free", 0, |c, _| num(f64::from(c.v.radio?.txbuf)))
            .unit("%"),
    );
    t.add(
        t.calc("localSnr", "Radio signal to noise, ground", 0, |c, _| num(c.snr()?.0))
            .unit("dB")
            .decimals(1),
    );
    t.add(
        t.calc("remSnr", "Radio signal to noise, vehicle", 0, |c, _| num(c.snr()?.1))
            .unit("dB")
            .decimals(1),
    );
    t.add(
        t.calc("radioRangeLeft", "Radio range left (estimate)", 0, |c, _| {
            // In the open a signal loses 20 dB each time the distance grows tenfold.
            let (a, b) = c.snr()?;
            num(c.home_distance()? * (10f64.powf(a.min(b).max(0.0) / 20.0) - 1.0))
        })
        .quantity(Dist),
    );
    t.add(
        t.field("vehicleDrop", "Packets the vehicle lost", "SYS_STATUS.drop_rate_comm")
            .scale(0.01)
            .unit("%")
            .decimals(1),
    );
    t.add(t.field("vehicleCommErrors", "Vehicle link errors", "SYS_STATUS.errors_comm"));
    t.add(t.calc("packetsReceived", "Packets received", 0, |c, _| num(c.v.packets_received as f64)));

    t.group("RC inputs");
    t.add(
        t.field("rcRssi", "RC receiver signal", "RC_CHANNELS.rssi")
            .scale(100.0 / 254.0)
            .none(255)
            .unit("%"),
    );
    // RC input 3 (the stick, not the throttle output: issue #199), by its calibrated range. Named
    // after its RC3_* parameters; was Mission Planner's "ch3percent" (src/core/sourceRenames.ts).
    t.add(
        t.calc("rcin3Percent", "rcin3Percent", 0, |c, _| {
            let pwm = f64::from(*c.v.rc_channels.get(2).filter(|&&x| x > 0)?);
            let (min, max) = (c.param("RC3_MIN")?, c.param("RC3_MAX")?);
            (max > min).then_some(())?;
            let part = ((pwm - min) / (max - min)).clamp(0.0, 1.0);
            let reversed = c.param("RC3_REVERSED") == Some(1.0) || c.param("RC3_REV") == Some(-1.0);
            num(100.0 * if reversed { 1.0 - part } else { part })
        })
        .unit("%")
        .params(CH3_PARAMS),
    );
    for i in 0..18 {
        t.add(
            t.calc(format!("rcIn{}", i + 1), format!("RC input {}", i + 1), i, |c, i| pwm(&c.v.rc_channels, i))
                .unit("µs"),
        );
    }
    t.group("Servo outputs");
    for i in 0..32 {
        t.add(
            t.calc(format!("servo{}", i + 1), format!("Servo output {}", i + 1), i, |c, i| {
                pwm(&c.v.servo_outputs, i)
            })
            .unit("µs"),
        );
    }

    t.group("ESCs");
    for (k, m) in [
        "ESC_TELEMETRY_1_TO_4",
        "ESC_TELEMETRY_5_TO_8",
        "ESC_TELEMETRY_9_TO_12",
        "ESC_TELEMETRY_13_TO_16",
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..4 {
            let n = k * 4 + j + 1;
            t.add(t.field(format!("esc{n}Rpm"), format!("ESC {n} RPM"), &format!("{m}.rpm.{j}")).unit("rpm"));
            t.add(
                t.field(format!("esc{n}Volt"), format!("ESC {n} voltage"), &format!("{m}.voltage.{j}"))
                    .scale(0.01)
                    .unit("V")
                    .decimals(2),
            );
            t.add(
                t.field(format!("esc{n}Curr"), format!("ESC {n} current"), &format!("{m}.current.{j}"))
                    .scale(0.01)
                    .unit("A")
                    .decimals(1),
            );
            t.add(
                t.field(format!("esc{n}Used"), format!("ESC {n} used"), &format!("{m}.totalcurrent.{j}"))
                    .unit("mAh"),
            );
            t.add(
                t.field(format!("esc{n}Temp"), format!("ESC {n} temperature"), &format!("{m}.temperature.{j}"))
                    .unit("°C"),
            );
        }
    }

    t.group("Sensors");
    for n in 1..=2u8 {
        t.add(
            t.field(format!("airspeed{n}"), format!("Airspeed sensor {n}"), "AIRSPEED.airspeed")
                .inst(n - 1)
                .quantity(Speed)
                .decimals(1),
        );
        t.add(
            t.field(format!("airspeed{n}Temp"), format!("Airspeed sensor {n} temperature"), "AIRSPEED.temperature")
                .inst(n - 1)
                .scale(0.01)
                .none(I16_NONE)
                .unit("°C")
                .decimals(1),
        );
    }
    t.add(t.field("airspeedRatio", "Airspeed calibration ratio", "AIRSPEED_AUTOCAL.ratio").decimals(2));
    for (n, m) in [(1, "SCALED_PRESSURE"), (2, "SCALED_PRESSURE2"), (3, "SCALED_PRESSURE3")] {
        t.add(
            t.field(format!("baro{n}"), format!("Barometer {n} pressure"), &format!("{m}.press_abs"))
                .unit("hPa")
                .decimals(1),
        );
        t.add(
            t.field(format!("baro{n}Diff"), format!("Differential pressure {n}"), &format!("{m}.press_diff"))
                .unit("hPa")
                .decimals(2),
        );
        t.add(
            t.field(format!("baro{n}Temp"), format!("Barometer {n} temperature"), &format!("{m}.temperature"))
                .scale(0.01)
                .unit("°C")
                .decimals(1),
        );
    }
    t.add(
        t.calc("qnh", "Altimeter setting (QNH)", 0, |c, _| {
            // The standard atmosphere's pressure at sea level for what is measured up here.
            let p = c.number("SCALED_PRESSURE", 0, "press_abs").filter(|&p| p > 0.0)?;
            num(p / (1.0 - 2.25577e-5 * f(c.v.alt_msl)).powf(5.25588))
        })
        .unit("hPa")
        .decimals(1),
    );
    t.add(t.field("rangefinder", "Rangefinder", "RANGEFINDER.distance").quantity(Short).decimals(2));
    t.add(t.field("rangefinderVolt", "Rangefinder voltage", "RANGEFINDER.voltage").unit("V").decimals(2));
    for n in 1..=10u8 {
        t.add(
            t.field(format!("distance{n}"), format!("Distance sensor {n}"), "DISTANCE_SENSOR.current_distance")
                .inst(n - 1)
                .scale(0.01)
                .quantity(Short)
                .decimals(2),
        );
    }
    for n in 1..=2u8 {
        t.add(
            t.field(format!("hygro{n}Temp"), format!("Hygrometer {n} temperature"), "HYGROMETER_SENSOR.temperature")
                .inst(n - 1)
                .scale(0.01)
                .unit("°C")
                .decimals(1),
        );
        t.add(
            t.field(format!("hygro{n}Hum"), format!("Hygrometer {n} humidity"), "HYGROMETER_SENSOR.humidity")
                .inst(n - 1)
                .scale(0.01)
                .unit("%")
                .decimals(1),
        );
    }
    t.add(t.field("rpm1", "RPM sensor 1", "RPM.rpm1").unit("rpm"));
    t.add(t.field("rpm2", "RPM sensor 2", "RPM.rpm2").unit("rpm"));
    t.add(t.field("flowX", "Optical flow X", "OPTICAL_FLOW.flow_x"));
    t.add(t.field("flowY", "Optical flow Y", "OPTICAL_FLOW.flow_y"));
    t.add(
        t.field("flowCompX", "Optical flow speed X", "OPTICAL_FLOW.flow_comp_m_x")
            .quantity(Speed)
            .decimals(2),
    );
    t.add(
        t.field("flowCompY", "Optical flow speed Y", "OPTICAL_FLOW.flow_comp_m_y")
            .quantity(Speed)
            .decimals(2),
    );
    t.add(t.field("flowQuality", "Optical flow quality (0-255)", "OPTICAL_FLOW.quality"));

    t.group("Camera and gimbal");
    for (i, name) in ["Roll", "Pitch", "Yaw"].iter().enumerate() {
        t.add(
            t.calc(format!("gimbal{name}"), format!("Gimbal {}", name.to_lowercase()), i, |c, i| {
                num(*c.gimbal()?.get(i)?)
            })
            .unit("°")
            .decimals(1),
        );
    }
    t.add(
        t.calc("gimbalLat", "Gimbal ground point latitude", 0, |c, _| num(c.gimbal_point()?.0))
            .decimals(7),
    );
    t.add(
        t.calc("gimbalLon", "Gimbal ground point longitude", 0, |c, _| num(c.gimbal_point()?.1))
            .decimals(7),
    );
    t.add(t.field("photoCount", "Photos taken", "CAMERA_FEEDBACK.img_idx"));
    t.add(
        t.calc("photoAge", "Time since the last photo", 0, |c, _| {
            time(u64::from(c.track.boot_ms?.saturating_sub(c.track.photo_at?)))
        })
        .text(),
    );

    t.group("Engine (EFI)");
    for (id, label, field, unit, decimals) in [
        ("efiRpm", "Engine RPM", "rpm", "rpm", 0),
        ("efiLoad", "Engine load", "engine_load", "%", 0),
        ("efiThrottle", "Engine throttle position", "throttle_position", "%", 0),
        ("efiThrottleOut", "Engine throttle output", "throttle_out", "%", 0),
        ("efiFuelFlow", "Fuel flow", "fuel_flow", "cm³/min", 1),
        ("efiFuelUsed", "Fuel used", "fuel_consumed", "cm³", 0),
        ("efiFuelPressure", "Fuel pressure", "fuel_pressure", "kPa", 0),
        ("efiBaro", "Engine barometric pressure", "barometric_pressure", "kPa", 1),
        ("efiIntakePressure", "Intake manifold pressure", "intake_manifold_pressure", "kPa", 1),
        ("efiIntakeTemp", "Intake manifold temperature", "intake_manifold_temperature", "°C", 0),
        ("efiHeadTemp", "Cylinder head temperature", "cylinder_head_temperature", "°C", 0),
        ("efiExhaustTemp", "Exhaust gas temperature", "exhaust_gas_temperature", "°C", 0),
        ("efiIgnitionTiming", "Ignition timing", "ignition_timing", "°", 1),
        ("efiIgnitionVolt", "Ignition voltage", "ignition_voltage", "V", 1),
    ] {
        t.add(t.field(id, label, &format!("EFI_STATUS.{field}")).unit(unit).decimals(decimals));
    }
    t.add(t.field("efiHealth", "Engine health", "EFI_STATUS.health"));

    t.group("Generator");
    t.add(
        t.field("genStatus", "Generator status", "GENERATOR_STATUS.status")
            .words("MAV_GENERATOR_STATUS_FLAG_"),
    );
    t.add(
        t.field("genSpeed", "Generator speed", "GENERATOR_STATUS.generator_speed")
            .none(U16_NONE)
            .unit("rpm"),
    );
    t.add(
        t.field("genVolt", "Generator bus voltage", "GENERATOR_STATUS.bus_voltage")
            .unit("V")
            .decimals(1),
    );
    t.add(
        t.field("genCurrent", "Generator load current", "GENERATOR_STATUS.load_current")
            .unit("A")
            .decimals(1),
    );
    t.add(
        t.field("genBattCurrent", "Generator battery current", "GENERATOR_STATUS.battery_current")
            .unit("A")
            .decimals(1),
    );
    t.add(t.field("genPower", "Generator power", "GENERATOR_STATUS.power_generated").unit("W"));
    t.add(
        t.field("genTemp", "Generator temperature", "GENERATOR_STATUS.generator_temperature")
            .none(I16_NONE)
            .unit("°C"),
    );
    t.add(
        t.field("genRectTemp", "Generator rectifier temperature", "GENERATOR_STATUS.rectifier_temperature")
            .none(I16_NONE)
            .unit("°C"),
    );
    t.add(
        t.calc("genRuntime", "Generator run time", 0, |c, _| {
            let s = c.number("GENERATOR_STATUS", 0, "runtime").filter(|&s| s != f64::from(u32::MAX))?;
            time(s as u64 * 1000)
        })
        .text(),
    );
    t.add(
        t.calc("genMaintenance", "Generator hours to maintenance", 0, |c, _| {
            let s = c
                .number("GENERATOR_STATUS", 0, "time_until_maintenance")
                .filter(|&s| s != f64::from(i32::MAX))?;
            num(s / 3600.0)
        })
        .unit("h")
        .decimals(1),
    );

    t.group("Transponder");
    t.add(
        t.calc("xpdrSquawk", "Transponder squawk", 0, |c, _| {
            Some(ReadoutValue::Text(format!("{:04}", c.number("UAVIONIX_ADSB_OUT_STATUS", 0, "squawk")?)))
        })
        .text(),
    );
    t.add(t.field("xpdrFlight", "Transponder flight id", "UAVIONIX_ADSB_OUT_STATUS.flight_id").words(""));
    t.add(
        t.field("xpdrState", "Transponder state", "UAVIONIX_ADSB_OUT_STATUS.state")
            .words("UAVIONIX_ADSB_OUT_STATUS_STATE_"),
    );
    t.add(
        t.field("xpdrFault", "Transponder faults", "UAVIONIX_ADSB_OUT_STATUS.fault")
            .words("UAVIONIX_ADSB_OUT_STATUS_FAULT_"),
    );
    t.add(
        t.field("xpdrAccuracy", "Transponder position accuracy", "UAVIONIX_ADSB_OUT_STATUS.NIC_NACp")
            .words("UAVIONIX_ADSB_"),
    );
    t.add(t.field("xpdrTemp", "Transponder temperature", "UAVIONIX_ADSB_OUT_STATUS.boardTemp").unit("°C"));

    t.group("PID tuning");
    // MAVLink's PID_TUNING_AXIS, named for every firmware at once (this table is): Rover sends its
    // throttle (speed) loop as axis 4, Plane its quadplane rate PIDs as 1-3 in VTOL modes. The UI
    // names each loop for the firmware (src/vehicle/pidLoops.ts).
    for (axis, name) in [
        (1u8, "Roll"),
        (2, "Pitch"),
        (3, "Yaw"),
        (4, "Vertical accel / speed"),
        (5, "Steering"),
        (6, "Landing"),
        (7, "Left wheel"),
        (8, "Right wheel"),
        (9, "Sail heel"),
        (10, "Velocity north"),
        (11, "Velocity east"),
        (12, "Velocity down"),
        (13, "Position north"),
        (14, "Position east"),
        (15, "Position down"),
        (16, "Yaw angle"),
    ] {
        for (field, what) in [
            ("desired", "desired"),
            ("achieved", "achieved"),
            ("FF", "feed-forward"),
            ("P", "P"),
            ("I", "I"),
            ("D", "D"),
            ("SRate", "slew rate"),
            ("PDmod", "P/D modifier"),
        ] {
            t.add(
                t.field(format!("pid{axis}{field}"), format!("{name} PID {what}"), &format!("PID_TUNING.{field}"))
                    .inst(axis)
                    .decimals(2),
            );
        }
    }

    // Read by the `calc` rows (a `field` row keeps its own message).
    for m in [
        "EXTENDED_SYS_STATE",
        "SYSTEM_TIME",
        "GPS_RAW_INT",
        "GPS2_RAW",
        "AHRS2",
        "BATTERY_STATUS",
        "MEMINFO",
        "SCALED_PRESSURE",
        "GENERATOR_STATUS",
        "UAVIONIX_ADSB_OUT_STATUS",
        "GIMBAL_DEVICE_ATTITUDE_STATUS",
        "MOUNT_STATUS",
        "MOUNT_ORIENTATION",
    ] {
        if let Some(id) = MavMessage::message_id_from_name(m) {
            b.messages.insert(id);
        }
    }
    b
}

fn num(x: f64) -> Option<ReadoutValue> {
    x.is_finite().then_some(ReadoutValue::Number(x))
}
fn word(s: &str) -> Option<ReadoutValue> {
    Some(ReadoutValue::Text(s.into()))
}
/// H:MM:SS, or M:SS under an hour.
fn time(ms: u64) -> Option<ReadoutValue> {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    Some(ReadoutValue::Text(if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }))
}
/// An RC or servo pulse; 0 = no such channel.
fn pwm(all: &[u16], i: usize) -> Option<ReadoutValue> {
    all.get(i).copied().filter(|&x| x > 0).and_then(|x| num(f64::from(x)))
}
/// Initial great-circle bearing, 0-360°.
fn bearing(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (a, b, d) = (lat1.to_radians(), lat2.to_radians(), (lon2 - lon1).to_radians());
    (d.sin() * b.cos())
        .atan2(a.cos() * b.sin() - a.sin() * b.cos() * d.cos())
        .to_degrees()
        .rem_euclid(360.0)
}

/// Which of several senders of one message type this is (battery, distance sensor, PID axis…);
/// 0 for a message there is one of.
pub(crate) fn instance(m: &MavMessage) -> u8 {
    match m {
        MavMessage::BATTERY_STATUS(x) => x.id,
        MavMessage::DISTANCE_SENSOR(x) => x.id,
        MavMessage::HYGROMETER_SENSOR(x) => x.id,
        MavMessage::AIRSPEED(x) => x.id,
        MavMessage::SERVO_OUTPUT_RAW(x) => x.port,
        MavMessage::PID_TUNING(x) => x.axis as u8,
        _ => 0,
    }
}

/// `path` in a message's serde form (the mavlink crate's `serde` feature): enums are
/// `{"type": NAME}`, flags `"A | B"`, char arrays strings.
fn field(m: &MavMessage, path: &str) -> Option<serde_json::Value> {
    // Through a string, so an f32 keeps its shortest form (as the MAVLink Inspector does).
    let text = serde_json::to_string(m).ok()?;
    let mut v = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    for step in path.split('.') {
        v = match step.parse::<usize>() {
            Ok(i) => v.get_mut(i)?.take(),
            Err(_) => v.get_mut(step)?.take(),
        };
    }
    Some(v)
}

/// What is counted up over the flight, by the vehicle's clock.
#[derive(Default)]
struct Track {
    /// The vehicle's time since boot, ms.
    boot_ms: Option<u32>,
    armed_at: Option<u32>,
    photo_at: Option<u32>,
    air_ms: u64,
    air_total_ms: u64,
    /// Meters over the ground while flying.
    distance: f64,
    /// Battery 1 over the same flight: the mAh it had used and `distance` when both were first
    /// known, and the mAh used since (not counted on after landing).
    used_from: Option<(f64, f64)>,
    used: f64,
    /// The last position counted: when, and where if it had one.
    last: Option<(u32, Option<(f64, f64)>)>,
}

impl Track {
    fn armed(&mut self, v: &VehicleState) {
        if !v.armed {
            self.armed_at = None; // the flight's time and distance stay readable after landing
        } else if self.armed_at.is_none() {
            if let Some(now) = self.boot_ms {
                (self.armed_at, self.air_ms, self.distance) = (Some(now), 0, 0.0);
                (self.used_from, self.used) = (None, 0.0);
            }
        }
        if let (Some(_), Some(used)) = (self.armed_at, used_mah(v, 0)) {
            self.used = used - self.used_from.get_or_insert((used, self.distance)).0;
        }
    }

    fn position(&mut self, v: &VehicleState, at: u32) {
        self.boot_ms = Some(at);
        self.armed(v);
        let here = v.has_position.then_some((v.lat, v.lon));
        if let Some((t, from)) = self.last {
            let dt = at.wrapping_sub(t);
            if dt <= MAX_GAP_MS && flying(v) {
                self.air_ms += u64::from(dt);
                self.air_total_ms += u64::from(dt);
                if let (Some(a), Some(b)) = (from, here) {
                    self.distance += distance_m(a.0, a.1, b.0, b.1);
                }
            }
        }
        self.last = Some((at, here));
    }

    /// The flight so far, for the readouts; None until a position was heard.
    fn flight(&self) -> Option<Flight> {
        self.last.map(|_| Flight {
            air_s: (self.air_ms / 1000) as f64,
            distance: self.distance,
        })
    }
}

/// The charge battery `i` (from 0) has given since the vehicle booted.
fn used_mah(v: &VehicleState, i: usize) -> Option<f64> {
    Some(f(v.batteries.iter().find(|b| usize::from(b.id) == i)?.consumed?) / 3.6)
}

/// In the air: the vehicle says so, or (when it doesn't say) armed and off the ground or moving.
fn flying(v: &VehicleState) -> bool {
    match v.landed_state {
        Some(s) => v.armed && s != 1,
        None => v.armed && (v.alt_rel > 2.0 || v.groundspeed > 3.0),
    }
}

/// What the sources need of one vehicle besides its state.
#[derive(Default)]
struct Heard {
    latest: HashMap<(u32, u8), MavMessage>,
    named: BTreeMap<String, f64>,
    /// The parameters the sources use, as last reported.
    params: HashMap<String, f64>,
    /// The fence on the vehicle, as last read from / written to it.
    fence: Vec<Zone>,
    last_text: Option<String>,
    last_warning: Option<String>,
    track: Track,
}

/// One area of a geofence.
struct Zone {
    /// The vehicle must stay inside it; else out of it.
    inclusion: bool,
    shape: Shape,
}
enum Shape {
    /// Corners (lat, lon).
    Polygon(Vec<(f64, f64)>),
    Circle {
        lat: f64,
        lon: f64,
        radius: f64,
    },
}

/// The areas of a fence list: a polygon is a run of corners, each with their number in P1.
fn zones(items: &[MissionItem]) -> Vec<Zone> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(it) = items.get(i) {
        let (count, shape) = match it.command {
            5001 | 5002 => {
                let n = (it.param1.max(1.0) as usize).min(items.len() - i);
                let corners: Vec<_> = items.iter().skip(i).take(n).filter(|c| c.command == it.command).map(|c| (c.x, c.y)).collect();
                (n, (corners.len() >= 3).then_some(Shape::Polygon(corners)))
            }
            5003 | 5004 => (
                1,
                (it.param1 > 0.0).then_some(Shape::Circle {
                    lat: it.x,
                    lon: it.y,
                    radius: it.param1,
                }),
            ),
            _ => (1, None), // the return point
        };
        out.extend(shape.map(|shape| Zone {
            inclusion: matches!(it.command, 5001 | 5003),
            shape,
        }));
        i += count;
    }
    out
}

impl Zone {
    /// Meters from `at` to the area's edge; negative on the side it must not be on.
    fn margin(&self, at: (f64, f64)) -> f64 {
        // Positive inside.
        let inside = match &self.shape {
            Shape::Circle { lat, lon, radius } => radius - distance_m(at.0, at.1, *lat, *lon),
            Shape::Polygon(corners) => {
                let corners = plane::polygon(corners, at);
                let nearest = plane::edges(&corners).map(|(a, b)| plane::distance_to(a, b)).fold(f64::INFINITY, f64::min);
                if plane::Area::Polygon(corners).contains((0.0, 0.0)) {
                    nearest
                } else {
                    -nearest
                }
            }
        };
        if self.inclusion { inside } else { -inside }
    }
}

/// Meters from `at` to the edge of the inclusion areas taken together (being in any one of them is
/// enough); negative outside them all. An edge inside another of the areas is no edge.
fn union_margin(areas: &[&Zone], at: (f64, f64)) -> Option<f64> {
    let nearest = areas.iter().map(|z| z.margin(at)).reduce(f64::max)?;
    if nearest < 0.0 || areas.len() < 2 {
        return Some(nearest);
    }
    let flat: Vec<plane::Area> = areas
        .iter()
        .map(|z| match &z.shape {
            Shape::Polygon(corners) => Some(plane::Area::Polygon(plane::polygon(corners, at))),
            Shape::Circle { lat, lon, radius } => Some(plane::Area::Circle(*plane::polygon(&[(*lat, *lon)], at).first()?, *radius)),
        })
        .collect::<Option<_>>()?;
    Some(plane::union_edge(&flat).unwrap_or(nearest))
}

/// Areas on a flat map around the vehicle, which is at 0, 0: meters east and north of it.
mod plane {
    use super::M_PER_DEG;
    use std::f64::consts::{PI, TAU};

    pub type Point = (f64, f64);
    /// How far to each side of an edge to look for what is there, m.
    const SIDE: f64 = 0.01;

    pub enum Area {
        Polygon(Vec<Point>),
        Circle(Point, f64),
    }

    /// Corners (lat, lon) seen from `at`. Each follows on from the one before, the short way, so
    /// an area across the 180° meridian stays in one piece.
    pub fn polygon(corners: &[Point], at: Point) -> Vec<Point> {
        let short = |d: f64| {
            if d > 180.0 {
                d - 360.0
            } else if d < -180.0 {
                d + 360.0
            } else {
                d
            }
        };
        let (mut before, mut east) = (at.1, 0.0);
        let per_lon = at.0.to_radians().cos() * M_PER_DEG;
        corners
            .iter()
            .map(|&(lat, lon)| {
                east += short(lon - before);
                before = lon;
                (east * per_lon, (lat - at.0) * M_PER_DEG)
            })
            .collect()
    }

    pub fn edges(corners: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
        // Each corner with the one before it, the first with the last.
        corners.last().into_iter().chain(corners).copied().zip(corners.iter().copied())
    }

    fn along((a, b): (Point, Point), t: f64) -> Point {
        (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
    }

    /// From the vehicle to the nearest point between `a` and `b`.
    pub fn distance_to(a: Point, b: Point) -> f64 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 { (-(a.0 * dx + a.1 * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
        let p = along((a, b), t);
        p.0.hypot(p.1)
    }

    /// Where between `a` (0) and `b` (1) the edge crosses the circle.
    fn line_circle((a, b): (Point, Point), c: Point, r: f64) -> Vec<f64> {
        let (dx, dy, fx, fy) = (b.0 - a.0, b.1 - a.1, a.0 - c.0, a.1 - c.1);
        let (qa, qb, qc) = (dx * dx + dy * dy, 2.0 * (fx * dx + fy * dy), fx * fx + fy * fy - r * r);
        let root = qb * qb - 4.0 * qa * qc;
        if qa == 0.0 || root < 0.0 {
            return Vec::new();
        }
        [-1.0, 1.0]
            .map(|s| (-qb + s * root.sqrt()) / (2.0 * qa))
            .into_iter()
            .filter(|t| (0.0..=1.0).contains(t))
            .collect()
    }

    impl Area {
        pub fn contains(&self, p: Point) -> bool {
            match self {
                Area::Circle(c, r) => (p.0 - c.0).hypot(p.1 - c.1) < *r,
                Area::Polygon(corners) => edges(corners).fold(false, |within, (a, b)| {
                    let crosses = (a.1 > p.1) != (b.1 > p.1) && a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1) > p.0;
                    within != crosses
                }),
            }
        }

        /// Where the edge `e` crosses this area's: 0 to 1 along it.
        fn cuts(&self, e: (Point, Point)) -> Vec<f64> {
            match self {
                Area::Circle(c, r) => line_circle(e, *c, *r),
                Area::Polygon(corners) => edges(corners)
                    .filter_map(|(c, d)| {
                        let (r, s, q) = ((e.1.0 - e.0.0, e.1.1 - e.0.1), (d.0 - c.0, d.1 - c.1), (c.0 - e.0.0, c.1 - e.0.1));
                        let cross = r.0 * s.1 - r.1 * s.0;
                        let (t, u) = ((q.0 * s.1 - q.1 * s.0) / cross, (q.0 * r.1 - q.1 * r.0) / cross);
                        (cross != 0.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
                    })
                    .collect(),
            }
        }

        /// Where on the circle (`c`, `r`) this area's edge crosses it: angles, 0 to 2π.
        fn cuts_circle(&self, c: Point, r: f64) -> Vec<f64> {
            match self {
                Area::Polygon(corners) => edges(corners)
                    .flat_map(|e| line_circle(e, c, r).into_iter().map(move |t| along(e, t)))
                    .map(|p| (p.1 - c.1).atan2(p.0 - c.0).rem_euclid(TAU))
                    .collect(),
                Area::Circle(o, or) => {
                    let (dx, dy) = (o.0 - c.0, o.1 - c.1);
                    let d = dx.hypot(dy);
                    let half = (d * d + r * r - or * or) / (2.0 * d * r);
                    if d == 0.0 || half.abs() > 1.0 {
                        return Vec::new();
                    }
                    [-1.0, 1.0].map(|s| (dy.atan2(dx) + s * half.acos()).rem_euclid(TAU)).to_vec()
                }
            }
        }
    }

    /// From the vehicle to the nearest edge of all the areas taken together.
    pub fn union_edge(areas: &[Area]) -> Option<f64> {
        let inside = |p: Point| areas.iter().any(|a| a.contains(p));
        // An edge between two of the areas, or inside one, has an area on both sides.
        let outer = |p: Point, side: Point| !(inside((p.0 + side.0, p.1 + side.1)) && inside((p.0 - side.0, p.1 - side.1)));
        let mut nearest = f64::INFINITY;
        for (i, area) in areas.iter().enumerate() {
            let others = || areas.iter().enumerate().filter(move |(j, _)| *j != i).map(|(_, a)| a);
            match area {
                Area::Polygon(corners) => {
                    for e in edges(corners) {
                        let (dx, dy) = (e.1.0 - e.0.0, e.1.1 - e.0.1);
                        let len = dx.hypot(dy);
                        let side = (-dy / len * SIDE, dx / len * SIDE);
                        let mut at: Vec<f64> = others().flat_map(|o| o.cuts(e)).chain([0.0, 1.0]).collect();
                        at.sort_by(f64::total_cmp);
                        for &[a, b] in at.array_windows().filter(|[a, b]| (b - a) * len > SIDE) {
                            if outer(along(e, (a + b) / 2.0), side) {
                                nearest = nearest.min(distance_to(along(e, a), along(e, b)));
                            }
                        }
                    }
                }
                Area::Circle(c, r) => {
                    let on = |a: f64| (c.0 + r * a.cos(), c.1 + r * a.sin());
                    let mut at: Vec<f64> = others().flat_map(|o| o.cuts_circle(*c, *r)).collect();
                    at.sort_by(f64::total_cmp);
                    // The last arc goes round to the first cut; no cuts: the whole circle.
                    let first = at.first().copied().unwrap_or(0.0);
                    at.push(first + TAU);
                    if at.len() == 1 {
                        at.insert(0, 0.0);
                    }
                    // The point of the circle nearest to the vehicle.
                    let facing = if *c == (0.0, 0.0) { 0.0 } else { (-c.1).atan2(-c.0) };
                    for &[a, b] in at.array_windows().filter(|[a, b]| (b - a) * r > SIDE) {
                        let (mid, half) = ((a + b) / 2.0, (b - a) / 2.0);
                        if !outer(on(mid), (mid.cos() * SIDE, mid.sin() * SIDE)) {
                            continue;
                        }
                        let off = ((facing - mid + PI).rem_euclid(TAU) - PI).abs();
                        let d = if off <= half {
                            (c.0.hypot(c.1) - r).abs()
                        } else {
                            [a, b].map(|a| on(a).0.hypot(on(a).1)).into_iter().fold(f64::INFINITY, f64::min)
                        };
                        nearest = nearest.min(d);
                    }
                }
            }
        }
        nearest.is_finite().then_some(nearest)
    }
}

/// One vehicle, as the rows of [`build`] see it.
struct Vehicle<'a> {
    v: &'a VehicleState,
    heard: &'a Heard,
}

impl std::ops::Deref for Vehicle<'_> {
    type Target = Heard;
    fn deref(&self) -> &Heard {
        self.heard
    }
}

impl Vehicle<'_> {
    fn message(&self, name: &str, inst: u8) -> Option<&MavMessage> {
        self.latest.get(&(MavMessage::message_id_from_name(name)?, inst))
    }
    fn number(&self, name: &str, inst: u8, path: &str) -> Option<f64> {
        field(self.message(name, inst)?, path)?.as_f64()
    }
    /// A gimbal message: the autopilot's own, else one from a gimbal on the same vehicle.
    fn gimbal_message(&self, name: &str) -> Option<&MavMessage> {
        let id = MavMessage::message_id_from_name(name)?;
        self.latest
            .iter()
            .filter(|((m, _), _)| *m == id)
            .min_by_key(|((_, from), _)| *from)
            .map(|(_, m)| m)
    }
    /// The length of a vector of three fields.
    fn length(&self, name: &str, axes: [&str; 3]) -> Option<f64> {
        let mut sum = 0.0;
        for a in axes {
            sum += self.number(name, 0, a)?.powi(2);
        }
        Some(sum.sqrt())
    }
    /// Where GPS 1 or 2 says it is, while it has a fix. Only 0, 0 together means "nowhere": on the
    /// equator or the Greenwich meridian one of them is rightly 0.
    fn gps_position(&self, gps: usize) -> Option<(f64, f64)> {
        let (fix, lat, lon) = match (gps, self.message("GPS_RAW_INT", 0), self.message("GPS2_RAW", 0)) {
            (1, Some(MavMessage::GPS_RAW_INT(x)), _) => (x.fix_type as u8, x.lat, x.lon),
            (2, _, Some(MavMessage::GPS2_RAW(x))) => (x.fix_type as u8, x.lat, x.lon),
            _ => return None,
        };
        (fix >= 2 && (lat, lon) != (0, 0)).then(|| (f64::from(lat) * 1e-7, f64::from(lon) * 1e-7))
    }
    fn ahrs2_position(&self) -> Option<(f64, f64)> {
        let Some(MavMessage::AHRS2(x)) = self.message("AHRS2", 0) else { return None };
        ((x.lat, x.lng) != (0, 0)).then(|| (f64::from(x.lat) * 1e-7, f64::from(x.lng) * 1e-7))
    }
    fn battery(&self, i: usize) -> Option<&crate::calibration::Battery> {
        self.v.batteries.iter().find(|b| usize::from(b.id) == i)
    }
    fn used_mah(&self, i: usize) -> Option<f64> {
        used_mah(self.v, i)
    }
    /// Charge and distance of this flight (since arming, or since MCS heard both).
    fn mah_per_km(&self) -> Option<f64> {
        let flown = self.track.distance - self.track.used_from?.1;
        // Not from the first meters: the climb-out would count for the whole flight.
        (flown > 100.0 && self.track.used > 0.0).then(|| self.track.used / (flown / 1000.0))
    }
    fn home_distance(&self) -> Option<f64> {
        let h = self.v.home?;
        self.v.has_position.then(|| distance_m(self.v.lat, self.v.lon, h.lat, h.lon))
    }
    fn param(&self, name: &str) -> Option<f64> {
        self.params.get(name).copied()
    }
    /// Meters over the ground to the nearest edge of the geofence (areas and the circle around
    /// home; not its altitude limits); negative outside it.
    fn fence_distance(&self) -> Option<f64> {
        let at = self.v.has_position.then_some((self.v.lat, self.v.lon))?;
        // FENCE_TYPE: 2 the circle around home, 4 the areas (PX4 has no such choice).
        let kinds = self.param("FENCE_TYPE").map_or(4, |t| t as u32);
        let areas = if kinds & 4 != 0 { &self.fence[..] } else { &[] };
        // In any one of the inclusion areas (PX4, or ArduPilot's option), or in all of them.
        let any = self.v.firmware == Firmware::Px4 || self.param("FENCE_OPTIONS").is_some_and(|o| o as u32 & 2 != 0);
        let inclusion: Vec<&Zone> = areas.iter().filter(|z| z.inclusion).collect();
        let inclusion = if any {
            union_margin(&inclusion, at)
        } else {
            inclusion.iter().map(|z| z.margin(at)).reduce(f64::min)
        };
        let exclusion = areas.iter().filter(|z| !z.inclusion).map(|z| z.margin(at));
        let radius = if kinds & 2 != 0 {
            self.param("FENCE_RADIUS")
        } else {
            self.param("GF_MAX_HOR_DIST")
        };
        let circle = radius.filter(|&r| r > 0.0).and_then(|r| Some(r - self.home_distance()?));
        inclusion.into_iter().chain(exclusion).chain(circle).reduce(f64::min)
    }
    /// How long `meters` take at the ground speed now.
    fn time_over(&self, meters: f64) -> Option<ReadoutValue> {
        let speed = f(self.v.groundspeed);
        if speed > 0.5 && meters.is_finite() {
            time((meters / speed * 1000.0) as u64)
        } else {
            None
        }
    }
    /// Rate (°/s) and radius (m) of a level turn at this bank and speed.
    fn turn(&self) -> Option<(f64, f64)> {
        let (bank, speed) = (f(self.v.roll), f(self.v.groundspeed));
        if speed < 1.0 || !(LEVEL_DEG..85.0).contains(&bank.abs()) {
            return None;
        }
        let side = G * bank.to_radians().tan();
        Some(((side / speed).to_degrees(), speed * speed / side.abs()))
    }
    /// Signal over noise at the ground and the vehicle, dB: SiK radios report both in steps of
    /// about 1/1.9 dB.
    fn snr(&self) -> Option<(f64, f64)> {
        let r = self.v.radio?;
        let db = |s: u8, n: u8| (f64::from(s) - f64::from(n)) / 1.9;
        Some((db(r.rssi, r.noise), db(r.remrssi, r.remnoise)))
    }
    /// Which way the gimbal looks: north, east and down parts of a unit vector.
    #[allow(deprecated)] // MOUNT_ORIENTATION: what older gimbals still send
    fn gimbal_direction(&self) -> Option<[f64; 3]> {
        let level = |pitch: f64, yaw: f64| {
            let (p, y) = (pitch.to_radians(), yaw.to_radians());
            [p.cos() * y.cos(), p.cos() * y.sin(), -p.sin()]
        };
        let ([x, y, z], from_nose) = if let Some(MavMessage::GIMBAL_DEVICE_ATTITUDE_STATUS(g)) = self.gimbal_message("GIMBAL_DEVICE_ATTITUDE_STATUS") {
            use apm::GimbalDeviceFlags as F;
            let [w, x, y, z] = g.q.map(f64::from);
            // The flags say what the yaw is from; gimbals from before those two: north when locked.
            let north = g.flags.contains(F::GIMBAL_DEVICE_FLAGS_YAW_IN_EARTH_FRAME)
                || (!g.flags.contains(F::GIMBAL_DEVICE_FLAGS_YAW_IN_VEHICLE_FRAME) && g.flags.contains(F::GIMBAL_DEVICE_FLAGS_YAW_LOCK));
            // The quaternion turning "forward": no angles, so straight down is no special case.
            ([1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + w * z), 2.0 * (x * z - w * y)], !north)
        } else {
            let [_, pitch, yaw] = self.gimbal()?;
            (level(pitch, yaw), true)
        };
        let nose = if from_nose { f(self.v.yaw).to_radians() } else { 0.0 };
        Some([x * nose.cos() - y * nose.sin(), x * nose.sin() + y * nose.cos(), z])
    }
    /// Where the gimbal's line of sight meets the ground (lat, lon), taken as level at the height
    /// under the vehicle: from its terrain database while it reports, else home's.
    fn gimbal_point(&self) -> Option<(f64, f64)> {
        let [north, east, down] = self.gimbal_direction()?;
        let height = f(self.v.terrain.filter(|t| !t.stale).and_then(|t| t.current_height).unwrap_or(self.v.alt_rel));
        if !self.v.has_position || height <= 0.0 || down < MIN_DEPRESSION_DEG.to_radians().sin() {
            return None;
        }
        let per = height / down / M_PER_DEG;
        Some((self.v.lat + north * per, self.v.lon + east * per / self.v.lat.to_radians().cos()))
    }
    /// The gimbal's roll, pitch, yaw in degrees, from whichever message the autopilot sends.
    #[allow(deprecated)] // MOUNT_ORIENTATION: what older gimbals still send
    fn gimbal(&self) -> Option<[f64; 3]> {
        if let Some(MavMessage::GIMBAL_DEVICE_ATTITUDE_STATUS(g)) = self.gimbal_message("GIMBAL_DEVICE_ATTITUDE_STATUS") {
            let [w, x, y, z] = g.q.map(f64::from);
            return Some([
                (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y)).to_degrees(),
                (2.0 * (w * y - z * x)).clamp(-1.0, 1.0).asin().to_degrees(),
                (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z)).to_degrees(),
            ]);
        }
        if let Some(MavMessage::MOUNT_STATUS(m)) = self.gimbal_message("MOUNT_STATUS") {
            return Some([m.pointing_b, m.pointing_a, m.pointing_c].map(|x| f64::from(x) / 100.0));
        }
        match self.gimbal_message("MOUNT_ORIENTATION") {
            Some(MavMessage::MOUNT_ORIENTATION(m)) => Some([m.roll, m.pitch, m.yaw].map(f)),
            _ => None,
        }
    }
}

/// A source's value now; None when unknown.
fn value(id: &str, v: &Vehicle) -> Option<ReadoutValue> {
    if let Some(name) = id.strip_prefix(NAMED_PREFIX) {
        return num(*v.named.get(name)?);
    }
    let t = table();
    let s = t.sources.get(*t.by_id.get(id)?)?;
    match &s.from {
        From::Calc(c, i) => c(v, *i),
        From::Field {
            msg,
            inst,
            path,
            scale,
            none,
            strip,
        } => {
            let x = field(v.latest.get(&(*msg, *inst))?, path)?;
            if s.def.text {
                let words = x.get("type").unwrap_or(&x).as_str()?;
                let words = if strip.is_empty() {
                    words.trim().to_string()
                } else {
                    words.replace(strip, "").replace('_', " ")
                };
                return (!words.is_empty()).then_some(ReadoutValue::Text(words));
            }
            let x = x.as_f64()?;
            if *none == Some(x) { None } else { num(x * scale) }
        }
    }
}

/// What brings a new value of a readout or source: when a graph samples it, and what makes it come
/// more often (crate::graphs).
enum Carrier<'a> {
    /// Any of these messages (PX4 and ArduPilot differ), from this sender when there are several.
    Messages(&'static [u32], Option<u8>),
    /// One message's field.
    Field(u32, u8),
    /// A value sent by name.
    Named(&'a str),
    /// Worked out from several messages, or seldom sent.
    Various,
}

const IMU: [&[u32]; 3] = [
    &[apm::RAW_IMU_DATA::ID, apm::SCALED_IMU_DATA::ID],
    &[apm::SCALED_IMU2_DATA::ID],
    &[apm::SCALED_IMU3_DATA::ID],
];
/// Messages only PX4 sends, and the ones ArduPilot sends in their place.
const PX4_ONLY: &[u32] = &[apm::SCALED_IMU_DATA::ID, apm::WIND_COV_DATA::ID, apm::ESTIMATOR_STATUS_DATA::ID];
const NOT_PX4: &[u32] = &[apm::RAW_IMU_DATA::ID, apm::WIND_DATA::ID, apm::EKF_STATUS_REPORT_DATA::ID];

/// The messages that bring a value. A source not read straight from a message field belongs here
/// too, or graphs sample it only when it changes and can't ask for it faster.
fn carrier(id: &str) -> Carrier<'_> {
    if let Some(name) = id.strip_prefix(NAMED_PREFIX) {
        return Carrier::Named(name);
    }
    let t = table();
    if let Some(From::Field { msg, inst, .. }) = t.by_id.get(id).and_then(|&i| t.sources.get(i)).map(|s| &s.from) {
        // IMU 1 comes in another message from PX4.
        return if *msg == apm::RAW_IMU_DATA::ID {
            Carrier::Messages(IMU[0], None)
        } else {
            Carrier::Field(*msg, *inst)
        };
    }
    /// The number after `prefix`, from 1 ("batt2Voltage": 2).
    fn nth(id: &str, prefix: &str) -> Option<usize> {
        let rest = id.strip_prefix(prefix)?;
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        rest.get(..end)?.parse().ok().filter(|&n| n > 0)
    }
    let one = |messages| Carrier::Messages(messages, None);
    match id {
        "roll" | "pitch" | "yaw" | "turnRate" | "turnRadius" | "loadFactor" => one(&[apm::ATTITUDE_DATA::ID]),
        "altRel" | "altMsl" | "lat" | "lon" | "speed3d" => one(&[apm::GLOBAL_POSITION_INT_DATA::ID]),
        "groundspeed" | "airspeed" | "climb" | "throttle" | "heading" | "glideRatio" => one(&[apm::VFR_HUD_DATA::ID]),
        "wpDist" | "navBearing" | "targetBearing" | "xtrackError" | "altError" | "aspdError" | "targetAlt" | "targetAirspeed" => {
            one(&[apm::NAV_CONTROLLER_OUTPUT_DATA::ID])
        }
        "batteryVoltage" | "batteryCurrent" | "batteryRemaining" => one(&[apm::SYS_STATUS_DATA::ID]),
        "windSpeed" | "windDir" | "windVertical" => one(&[apm::WIND_DATA::ID, apm::WIND_COV_DATA::ID]),
        "aoa" | "ssa" => one(&[apm::AOA_SSA_DATA::ID]),
        "gpsSats" | "gpsHdop" | "gps1Lat" | "gps1Lon" | "gps1Yaw" => one(&[apm::GPS_RAW_INT_DATA::ID]),
        "gps2Lat" | "gps2Lon" | "gps2Yaw" => one(&[apm::GPS2_RAW_DATA::ID]),
        "ahrs2Yaw" | "ahrs2Lat" | "ahrs2Lon" => one(&[apm::AHRS2_DATA::ID]),
        "ekf0" | "ekf1" | "ekf2" | "ekf3" | "ekf4" | "ekfFlags" => one(&[apm::EKF_STATUS_REPORT_DATA::ID, apm::ESTIMATOR_STATUS_DATA::ID]),
        "rcin3Percent" => one(&[apm::RC_CHANNELS_DATA::ID]),
        _ => {
            if let Some(n) = nth(id, "batt") {
                Carrier::Messages(&[apm::BATTERY_STATUS_DATA::ID], Some((n - 1) as u8))
            } else if let Some(n) = nth(id, "servo") {
                Carrier::Messages(&[apm::SERVO_OUTPUT_RAW_DATA::ID], Some(((n - 1) / 16) as u8))
            } else if let Some(messages) = nth(id, "imu").and_then(|n| IMU.get(n - 1)) {
                one(messages)
            } else if nth(id, "rcIn").is_some() {
                one(&[apm::RC_CHANNELS_DATA::ID])
            } else {
                Carrier::Various
            }
        }
    }
}

/// A number that can be graphed (known, and not words).
pub(crate) fn is_graphed(id: &str) -> bool {
    let t = table();
    id.starts_with(NAMED_PREFIX)
        || t.by_id.get(id).and_then(|&i| t.sources.get(i)).is_some_and(|s| !s.def.text)
        || readouts::READOUTS.iter().any(|r| r.id == id && !r.text)
}

/// Whether `m` brings a new value of `id`; None: it is worked out from several messages.
pub(crate) fn carries(m: &MavMessage, id: &str) -> Option<bool> {
    match carrier(id) {
        Carrier::Messages(all, inst) => Some(all.contains(&m.message_id()) && inst.is_none_or(|i| i == instance(m))),
        Carrier::Field(msg, inst) => Some(msg == m.message_id() && inst == instance(m)),
        Carrier::Named(name) => Some(match m {
            MavMessage::NAMED_VALUE_FLOAT(n) => chars(&n.name[..]) == name,
            MavMessage::NAMED_VALUE_INT(n) => chars(&n.name[..]) == name,
            _ => false,
        }),
        Carrier::Various => None,
    }
}

/// The messages to ask `firmware` for to get `id` more often (none when no single one has it).
pub(crate) fn messages_of(id: &str, firmware: Firmware) -> Vec<u32> {
    let other = if firmware == Firmware::Px4 { NOT_PX4 } else { PX4_ONLY };
    match carrier(id) {
        Carrier::Messages(all, _) => all.iter().copied().filter(|m| !other.contains(m)).collect(),
        Carrier::Field(msg, _) => vec![msg],
        Carrier::Named(_) | Carrier::Various => Vec::new(),
    }
}

/// The text of a MAVLink char array (ended by a NUL when shorter).
fn chars(bytes: &[u8]) -> String {
    let text = bytes.split(|&b| b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_string()
}

/// Every vehicle's sources, and which of them the UI shows.
#[derive(Default)]
pub struct Sources {
    watched: BTreeSet<String>,
    vehicles: BTreeMap<u8, Heard>,
    /// The vehicles as [`Sources::history`] goes through a log's past.
    past: BTreeMap<u8, VehicleState>,
    past_texts: Joiner,
    /// Counts [`Sources::clear`]s.
    epoch: u64,
}

impl Sources {
    /// The sources the UI shows from now on; unknown ids are ignored.
    pub fn watch(&mut self, ids: Vec<String>) {
        self.watched = ids
            .into_iter()
            .filter(|id| id.starts_with(NAMED_PREFIX) || table().by_id.contains_key(id))
            .collect();
    }

    /// Note a message the vehicle's autopilot sent, after `v` was updated with it.
    pub fn record(&mut self, v: &VehicleState, m: &MavMessage) {
        if let MavMessage::PARAM_VALUE(p) = m {
            return self.param(v.sysid, &id_str(&p.param_id), decode_value(v.firmware, p.param_value, p.param_type));
        }
        let h = self.vehicles.entry(v.sysid).or_default();
        let mut named = |name: &[u8], x: f64| {
            let name = chars(name);
            if !name.is_empty() && (h.named.len() < MAX_NAMED || h.named.contains_key(&name)) {
                h.named.insert(name, x);
            }
        };
        match m {
            MavMessage::NAMED_VALUE_FLOAT(n) => named(&n.name[..], f(n.value)),
            MavMessage::NAMED_VALUE_INT(n) => named(&n.name[..], f64::from(n.value)),
            MavMessage::HEARTBEAT(_) => h.track.armed(v),
            MavMessage::GLOBAL_POSITION_INT(p) => h.track.position(v, p.time_boot_ms),
            // Not the one already heard again (a played log repeats the last one after a jump).
            MavMessage::CAMERA_FEEDBACK(_) if h.latest.get(&(m.message_id(), 0)) != Some(m) => h.track.photo_at = h.track.boot_ms,
            _ => {}
        }
        // PX4 sends its first IMU as SCALED_IMU (the same fields and units), never RAW_IMU.
        if let (MavMessage::SCALED_IMU(x), Firmware::Px4) = (m, v.firmware) {
            let raw = apm::RAW_IMU_DATA {
                time_usec: u64::from(x.time_boot_ms) * 1000,
                xacc: x.xacc,
                yacc: x.yacc,
                zacc: x.zacc,
                xgyro: x.xgyro,
                ygyro: x.ygyro,
                zgyro: x.zgyro,
                xmag: x.xmag,
                ymag: x.ymag,
                zmag: x.zmag,
                temperature: x.temperature,
                ..Default::default()
            };
            h.latest.insert((apm::RAW_IMU_DATA::ID, 0), MavMessage::RAW_IMU(raw));
        }
        let id = m.message_id();
        if table().messages.contains(&id) {
            h.latest.insert((id, instance(m)), m.clone());
        }
    }

    /// Note a text of `sysid`'s autopilot, whole (`texts.rs`).
    pub(crate) fn text(&mut self, sysid: u8, severity: u8, text: &str) {
        let h = self.vehicles.entry(sysid).or_default();
        let text = text.trim().to_string();
        if severity <= 4 {
            h.last_warning = Some(text.clone());
        }
        h.last_text = Some(text);
    }

    /// Note what a gimbal that is a component of its own says (the autopilot's other messages
    /// must come from the autopilot). True when it was one.
    #[allow(deprecated)] // MOUNT_ORIENTATION: what older gimbals still send
    pub fn record_gimbal(&mut self, sysid: u8, compid: u8, m: &MavMessage) -> bool {
        let gimbal = matches!(
            m,
            MavMessage::GIMBAL_DEVICE_ATTITUDE_STATUS(_) | MavMessage::MOUNT_STATUS(_) | MavMessage::MOUNT_ORIENTATION(_)
        );
        if gimbal {
            self.vehicles.entry(sysid).or_default().latest.insert((m.message_id(), compid), m.clone());
        }
        gimbal
    }

    /// Note a message from a played log's past, after a jump: what adds up over the flight can't
    /// be had from the last messages alone.
    pub fn history(&mut self, h: &MavHeader, m: &MavMessage) {
        let Ok(sysid) = u8::try_from(h.system_id) else { return };
        if !self.past.contains_key(&sysid) && matches!(m, MavMessage::HEARTBEAT(hb) if crate::vehicle::is_vehicle_heartbeat(hb)) {
            self.past.insert(sysid, VehicleState::new(sysid, h.component_id));
        }
        let Some(mut v) = self.past.remove(&sysid) else { return };
        if v.compid == h.component_id {
            v.update(h, m);
            self.record(&v, m);
            if let MavMessage::STATUSTEXT(st) = m {
                let from = (sysid, h.component_id);
                let mut texts = self.past_texts.add(from, st, 0.0);
                // The pieces after the moment shown may never come.
                texts.extend(self.past_texts.so_far(from));
                texts.iter().for_each(|t| self.text(sysid, t.severity, &t.text));
            }
        }
        self.past.insert(sysid, v);
    }

    /// Changes when the vehicles are forgotten: what was read before then is not for now.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Note a parameter of `sysid`'s autopilot, if a source uses it.
    pub fn param(&mut self, sysid: u8, name: &str, value: f64) {
        if CH3_PARAMS.contains(&name) || FENCE_PARAMS.contains(&name) {
            self.vehicles.entry(sysid).or_default().params.insert(name.into(), value);
        }
    }

    /// Note the fence now on `sysid` (after reading or writing it).
    pub fn fence(&mut self, sysid: u8, items: &[MissionItem]) {
        self.vehicles.entry(sysid).or_default().fence = zones(items);
    }

    /// Put the flight so far (and its readouts) and the watched sources' values in a snapshot.
    pub fn fill(&self, v: &mut VehicleState) {
        let Some(heard) = self.vehicles.get(&v.sysid) else { return };
        v.flight = heard.track.flight();
        for id in readouts::FLIGHT_READOUTS {
            match readouts::value(id, v) {
                Some(x) => v.readouts.insert(id.into(), x),
                None => v.readouts.remove(id),
            };
        }
        if self.watched.is_empty() {
            return;
        }
        let vehicle = Vehicle { v, heard };
        let values = self.watched.iter().filter_map(|id| value(id, &vehicle).map(|x| (id.clone(), x))).collect();
        v.sources = values;
    }

    /// A readout's or source's value now, when it is a known number (crate::graphs). `v` is the
    /// live state, not a snapshot; `snapshot` takes one of it (in the log's time while one plays).
    pub fn number(&self, id: &str, v: &VehicleState, snapshot: impl FnOnce() -> VehicleState) -> Option<f64> {
        // Only a snapshot has the targets, the synthetic airspeed and whether the terrain report
        // is stale (worked out, with their freshness, when it is taken).
        let fresh_only = matches!(
            id,
            "targetAlt" | "targetAirspeed" | "syntheticAirspeed" | "terrainHeight" | "heightAboveTerrain" | "gimbalLat" | "gimbalLon"
        );
        let snapshot = fresh_only.then(snapshot);
        let v = snapshot.as_ref().unwrap_or(v);
        let x = if readouts::FLIGHT_READOUTS.contains(&id) {
            readouts::flight_value(id, self.vehicles.get(&v.sysid)?.track.flight())
        } else if readouts::READOUTS.iter().any(|r| r.id == id) {
            readouts::value(id, v)
        } else {
            let heard = self.vehicles.get(&v.sysid)?;
            value(id, &Vehicle { v, heard })
        };
        match x? {
            ReadoutValue::Number(x) => Some(x),
            ReadoutValue::Text(_) => None,
        }
    }

    /// Names of the values `sysid` sent by name (NAMED_VALUE_FLOAT / INT).
    pub fn named(&self, sysid: u8) -> Vec<String> {
        self.vehicles.get(&sysid).map(|h| h.named.keys().cloned().collect()).unwrap_or_default()
    }

    /// Forget the vehicles (the link closed); what the UI shows stays.
    pub fn clear(&mut self) {
        self.vehicles.clear();
        self.past.clear();
        self.past_texts.clear();
        self.epoch += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::{Home, RadioStatus};
    use mavlink::MavHeader;

    struct Rig {
        s: Sources,
        v: VehicleState,
    }
    impl Rig {
        fn new() -> Self {
            Self {
                s: Sources::default(),
                v: VehicleState::new(1, 1),
            }
        }
        fn hear(&mut self, m: MavMessage) {
            self.v.update(&MavHeader::default(), &m);
            self.s.record(&self.v, &m);
        }
        fn get(&mut self, id: &str) -> Option<ReadoutValue> {
            self.s.watch(vec![id.into()]);
            let mut v = self.v.clone();
            self.s.fill(&mut v);
            v.sources.remove(id)
        }
        fn number(&mut self, id: &str) -> f64 {
            match self.get(id) {
                Some(ReadoutValue::Number(x)) => x,
                other => panic!("{id}: {other:?}"),
            }
        }
        fn text(&mut self, id: &str) -> String {
            match self.get(id) {
                Some(ReadoutValue::Text(x)) => x,
                other => panic!("{id}: {other:?}"),
            }
        }
        fn at(&mut self, ms: u32, lat: i32, relative_alt: i32) {
            self.hear(MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                time_boot_ms: ms,
                lat,
                lon: -876_000_000,
                relative_alt,
                ..Default::default()
            }));
        }
        fn arm(&mut self, armed: bool) {
            let mode = if armed {
                apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
            } else {
                apm::MavModeFlag::empty()
            };
            self.hear(MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                base_mode: mode,
                ..Default::default()
            }));
        }
    }

    /// After a jump in a played log, the last text is a long one's pieces together, also when the
    /// moment shown is between them.
    #[test]
    fn a_long_text_of_the_past_is_whole() {
        let mut s = Sources::default();
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let piece = |chunk_seq, text: &str| {
            MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
                severity: apm::MavSeverity::MAV_SEVERITY_WARNING,
                text: text.into(),
                id: 3,
                chunk_seq,
            })
        };
        let heartbeat = apm::HEARTBEAT_DATA {
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        };
        s.history(&h, &MavMessage::HEARTBEAT(heartbeat));
        let a = "a".repeat(50);
        for (m, says) in [(piece(0, &a), a.clone()), (piece(1, &a), a.repeat(2)), (piece(2, "end"), a.repeat(2) + "end")] {
            s.history(&h, &m);
            let heard = &s.vehicles[&1];
            assert_eq!((heard.last_text.as_ref(), heard.last_warning.as_ref()), (Some(&says), Some(&says)));
        }
    }

    #[test]
    fn graphs_leave_out_a_stale_terrain_report() {
        let mut r = Rig::new();
        let report = apm::TERRAIN_REPORT_DATA {
            lat: 1,
            lon: 1,
            spacing: 100,
            terrain_height: 180.0,
            current_height: 42.0,
            ..Default::default()
        };
        r.hear(MavMessage::TERRAIN_REPORT(report));
        let number = |id, v: &VehicleState| r.s.number(id, v, || v.snapshot());
        assert_eq!(number("heightAboveTerrain", &r.v), Some(42.0));
        assert_eq!(number("terrainHeight", &r.v), Some(180.0));
        // The same numbers, never reported (so as old as reports that paused): none.
        let mut old = VehicleState::new(1, 1);
        old.terrain = r.v.terrain;
        assert_eq!(number("heightAboveTerrain", &old), None);
        assert_eq!(number("terrainHeight", &old), None);
        // While a log plays, the snapshot given (log time) decides.
        let mut fresh = old.snapshot();
        fresh.mark_terrain(true);
        assert_eq!(r.s.number("heightAboveTerrain", &old, || fresh.clone()), Some(42.0));
    }

    #[test]
    fn ids_are_unique_and_not_readouts() {
        let mut ids: HashSet<&str> = crate::readouts::READOUTS.iter().map(|r| r.id).collect();
        for d in defs() {
            assert!(ids.insert(&d.id), "{} twice", d.id);
            assert!(!d.id.starts_with(NAMED_PREFIX) && !d.label.is_empty() && !d.group.is_empty(), "{d:?}");
            assert!(d.quantity.is_none() || d.unit.is_none(), "{}: a converted value has no fixed unit", d.id);
        }
    }

    #[test]
    fn every_field_exists() {
        for s in &table().sources {
            let From::Field { msg, path, .. } = &s.from else { continue };
            let m = MavMessage::default_message_from_id(*msg).unwrap_or_else(|| panic!("{}: no such message", s.def.id));
            let x = field(&m, path).unwrap_or_else(|| panic!("{}: no field {path}", s.def.id));
            if s.def.text {
                assert!(x.get("type").unwrap_or(&x).is_string(), "{}: {x} isn't words", s.def.id);
            } else {
                assert!(x.is_number(), "{}: {x} isn't a number", s.def.id);
            }
        }
    }

    /// Every message a formula names is kept, and no formula panics on an empty vehicle.
    #[test]
    fn formulas_read_messages_that_are_kept() {
        let src = include_str!("sources.rs");
        let src = &src[..src.find("#[cfg(test)]").unwrap()];
        for call in ["c.number(\"", "c.length(\"", "c.message(\"", "self.message(\"", "self.gimbal_message(\""] {
            for rest in src.split(call).skip(1) {
                let name = rest.split('"').next().unwrap();
                let id = MavMessage::message_id_from_name(name).unwrap_or_else(|| panic!("no message {name}"));
                assert!(table().messages.contains(&id), "{name} isn't kept");
            }
        }
        let mut r = Rig::new();
        r.at(1000, 0, 0);
        for d in defs() {
            let _ = r.get(&d.id);
        }
    }

    /// Graphs sample a value when its message arrives: the messages named for it exist.
    #[test]
    fn graphed_values_know_their_messages() {
        for id in readouts::READOUTS.iter().map(|r| r.id).chain(defs().map(|d| d.id.as_str())) {
            for fw in [Firmware::ArduPlane, Firmware::Px4] {
                for m in messages_of(id, fw) {
                    let m = MavMessage::default_message_from_id(m).unwrap_or_else(|| panic!("{id}: no message {m}"));
                    assert!(carries(&m, id).is_some(), "{id}");
                }
            }
        }
        let names = |id: &str, fw| {
            messages_of(id, fw)
                .iter()
                .map(|&m| MavMessage::default_message_from_id(m).unwrap().message_name())
                .collect::<Vec<_>>()
        };
        let plane = Firmware::ArduPlane;
        for (id, message) in [
            ("pitch", "ATTITUDE"),
            ("navPitch", "NAV_CONTROLLER_OUTPUT"),
            ("throttle", "VFR_HUD"),
            ("servo3", "SERVO_OUTPUT_RAW"),
            ("servoVcc", "POWER_STATUS"),
            ("rcIn3", "RC_CHANNELS"),
            ("batteryVoltage", "SYS_STATUS"),
            ("batt2Voltage", "BATTERY_STATUS"),
            ("imu1GyroX", "RAW_IMU"),
            ("imu1Gyro", "RAW_IMU"),
            ("imu3AccZ", "SCALED_IMU3"),
            ("pid2desired", "PID_TUNING"),
            ("windSpeed", "WIND"),
        ] {
            assert_eq!(names(id, plane), [message], "{id}");
        }
        assert_eq!(names("imu1AccX", Firmware::Px4), ["SCALED_IMU"]);
        assert_eq!(names("ekf0", Firmware::Px4), ["ESTIMATOR_STATUS"]);
        assert!(names("distHome", plane).is_empty());
        assert!(is_graphed("distHome") && is_graphed("named:x") && !is_graphed("modeName") && !is_graphed("gps1Fix"));
        // Several senders of one message.
        let batt = |id| MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA { id, ..Default::default() });
        assert_eq!(
            [carries(&batt(0), "batt2Voltage"), carries(&batt(1), "batt2Voltage")],
            [Some(false), Some(true)]
        );
        let servo = |port| MavMessage::SERVO_OUTPUT_RAW(apm::SERVO_OUTPUT_RAW_DATA { port, ..Default::default() });
        assert_eq!([carries(&servo(0), "servo17"), carries(&servo(1), "servo17")], [Some(false), Some(true)]);
        let named = MavMessage::NAMED_VALUE_FLOAT(apm::NAMED_VALUE_FLOAT_DATA {
            name: "tank".into(),
            ..Default::default()
        });
        assert_eq!([carries(&named, "named:tank"), carries(&named, "named:other")], [Some(true), Some(false)]);
    }

    #[test]
    fn px4_sends_its_first_imu_as_scaled_imu() {
        let mut r = Rig::new();
        r.v.firmware = Firmware::Px4;
        r.hear(MavMessage::SCALED_IMU(apm::SCALED_IMU_DATA {
            zacc: -1000,
            xgyro: 1000,
            ..Default::default()
        }));
        assert!((r.number("imu1AccZ") + G).abs() < 1e-9);
        assert!((r.number("imu1GyroX") - 57.29578).abs() < 1e-4);
    }

    /// A graph reads the live state, not a snapshot: the targets too.
    #[test]
    fn graphed_numbers_from_the_live_state() {
        let mut r = Rig::new();
        r.hear(MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            base_mode: apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED,
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            ..Default::default()
        }));
        r.hear(MavMessage::NAV_CONTROLLER_OUTPUT(apm::NAV_CONTROLLER_OUTPUT_DATA {
            nav_pitch: 4.5,
            alt_error: 20.0,
            ..Default::default()
        }));
        let number = |id| r.s.number(id, &r.v, || r.v.snapshot());
        for (id, x) in [("navPitch", 4.5), ("targetAlt", 20.0), ("altError", 20.0)] {
            assert_eq!(number(id), Some(x), "{id}");
        }
        assert_eq!((number("modeName"), number("imu2AccX")), (None, None));
    }

    #[test]
    fn fields_are_scaled_and_unknown_ones_absent() {
        let mut r = Rig::new();
        assert_eq!(r.get("gps2Sats"), None, "nothing heard");
        let gps = apm::GPS2_RAW_DATA {
            satellites_visible: 17,
            eph: 85,
            epv: U16_NONE,
            vel: 1250,
            yaw: 0,
            fix_type: apm::GpsFixType::GPS_FIX_TYPE_RTK_FIXED,
            ..Default::default()
        };
        r.hear(MavMessage::GPS2_RAW(gps));
        assert_eq!(r.number("gps2Sats"), 17.0);
        assert!((r.number("gps2Hdop") - 0.85).abs() < 1e-9);
        assert_eq!(r.number("gps2Speed"), 12.5);
        assert_eq!(r.text("gps2Fix"), "RTK Fixed");
        assert_eq!((r.get("gps2Vdop"), r.get("gps2Yaw"), r.get("gps1Fix")), (None, None, None));
    }

    #[test]
    fn senders_of_one_message_stay_apart() {
        let mut r = Rig::new();
        for (id, cm) in [(0, 250), (3, 900)] {
            r.hear(MavMessage::DISTANCE_SENSOR(apm::DISTANCE_SENSOR_DATA {
                id,
                current_distance: cm,
                ..Default::default()
            }));
        }
        assert_eq!((r.number("distance1"), r.number("distance4")), (2.5, 9.0));
        assert_eq!(r.get("distance2"), None);
        for (axis, p) in [
            (apm::PidTuningAxis::PID_TUNING_ROLL, 0.5),
            (apm::PidTuningAxis::PID_TUNING_PITCH, 0.25),
            // Rover's wheels and velocity loops (axes 7-11) are decoded too.
            (apm::PidTuningAxis::PID_TUNING_WHEEL_LEFT, 0.125),
            (apm::PidTuningAxis::PID_TUNING_VEL_EAST, 2.0),
        ] {
            r.hear(MavMessage::PID_TUNING(apm::PID_TUNING_DATA {
                axis,
                P: p,
                ..Default::default()
            }));
        }
        assert_eq!((r.number("pid1P"), r.number("pid2P")), (0.5, 0.25));
        assert_eq!((r.number("pid7P"), r.number("pid11P")), (0.125, 2.0));
        assert_eq!(r.get("pid10P"), None);
    }

    #[test]
    fn named_values() {
        let mut r = Rig::new();
        let named = |name: &str, value: f32| {
            let mut n = apm::NAMED_VALUE_FLOAT_DATA { value, ..Default::default() };
            n.name = name.into();
            MavMessage::NAMED_VALUE_FLOAT(n)
        };
        r.hear(named("rangeL", 3.7));
        r.hear(named("tank", 12.0));
        r.hear(named("rangeL", 3.6));
        assert_eq!(r.s.named(1), ["rangeL", "tank"]);
        assert_eq!(r.number("named:rangeL"), 3.6);
        assert_eq!(r.get("named:other"), None);
        for i in 0..1000 {
            r.hear(named(&format!("n{i}"), 0.0));
        }
        assert_eq!(r.s.named(1).len(), MAX_NAMED);
    }

    #[test]
    fn flight_time_and_distance_follow_the_vehicles_clock() {
        let mut r = Rig::new();
        r.at(10_000, 418_500_000, 0);
        r.at(11_000, 418_500_000, 0);
        assert_eq!(r.text("flightTime"), "0:00", "on the ground");
        r.arm(true);
        // 1e-4° of latitude (11.1 m) a second, for 100 s.
        for i in 1..=100 {
            r.at(11_000 + i * 1000, 418_500_000 + i as i32 * 1000, 50_000);
        }
        assert_eq!((r.text("flightTime"), r.text("armedTime")), ("1:40".into(), "1:40".into()));
        assert!((r.number("distTraveled") - 1112.0).abs() < 15.0);
        // A long gap isn't flight time.
        r.at(500_000, 419_500_000, 50_000);
        assert_eq!(r.text("flightTime"), "1:40");
        r.arm(false);
        assert_eq!(r.text("flightTime"), "1:40", "still readable after landing");
        r.arm(true);
        assert_eq!((r.text("flightTime"), r.text("flightTimeTotal")), ("0:00".into(), "1:40".into()));
    }

    #[test]
    fn the_flights_readouts_are_in_every_snapshot_and_graph() {
        let mut r = Rig::new();
        let snapshot = |r: &Rig| {
            let mut v = r.v.snapshot();
            r.s.fill(&mut v); // nothing watched
            v.readouts
        };
        assert_eq!(snapshot(&r).get("timeInAir"), None, "nothing heard");
        r.at(10_000, 418_500_000, 0);
        assert_eq!(snapshot(&r).get("timeInAirHms"), Some(&ReadoutValue::Text("0:0:00".into())));
        r.arm(true);
        for i in 1..=100 {
            r.at(10_000 + i * 1000, 418_500_000 + i as i32 * 1000, 50_000);
        }
        let got = snapshot(&r);
        assert_eq!(got.get("timeInAir"), Some(&ReadoutValue::Number(100.0)));
        assert_eq!(got.get("timeInAirHms"), Some(&ReadoutValue::Text("0:1:40".into())));
        let Some(&ReadoutValue::Number(d)) = got.get("distFlown") else {
            panic!("{got:?}")
        };
        assert!((d - 1112.0).abs() < 15.0, "{d}");
        assert_eq!(r.s.number("timeInAir", &r.v, || r.v.snapshot()), Some(100.0));
        r.arm(false);
        r.arm(true);
        assert_eq!(snapshot(&r).get("timeInAir"), Some(&ReadoutValue::Number(0.0)), "counted from arming");
    }

    #[test]
    fn charge_per_km_counts_one_flight() {
        let mut r = Rig::new();
        // `mah` used since boot, `percent` left.
        fn battery(r: &mut Rig, mah: i32, percent: i8) {
            r.hear(MavMessage::BATTERY_STATUS(apm::BATTERY_STATUS_DATA {
                current_consumed: mah,
                battery_remaining: percent,
                ..Default::default()
            }));
        }
        r.at(1000, 418_500_000, 0);
        battery(&mut r, 100, 98);
        let mut t = 1000;
        let mut lat = 418_500_000;
        // Arm, fly 1112 m north using 10 mAh a second for 100 s, land.
        for (before, per_km) in [(100, 899.0), (2100, 899.0)] {
            battery(&mut r, before, 80);
            r.arm(true);
            assert_eq!(r.get("mahPerKm"), None, "nothing flown yet");
            for i in 1..=100 {
                (t, lat) = (t + 1000, lat + 1000);
                battery(&mut r, before + i * 10, 50);
                r.at(t, lat, 50_000);
            }
            assert!((r.number("mahPerKm") - per_km).abs() < 10.0, "{}", r.number("mahPerKm"));
            // As much left as used since boot (50 %).
            let left = f64::from(before + 1000) / r.number("mahPerKm") * 1000.0;
            assert!((r.number("distLeft") - left).abs() < 1.0);
            r.arm(false);
            battery(&mut r, before + 1500, 45); // on the ground
            r.at(t + 1, lat, 0);
            assert!((r.number("mahPerKm") - per_km).abs() < 10.0, "as it was at landing");
        }
    }

    #[test]
    fn turn_home_and_radio() {
        let mut r = Rig::new();
        r.at(1000, 418_600_000, 100_000);
        (r.v.roll, r.v.groundspeed, r.v.climb) = (-45.0, 20.0, -2.0);
        assert!((r.number("turnRate") + 28.1).abs() < 0.1);
        assert!((r.number("turnRadius") - 40.8).abs() < 0.1);
        assert!((r.number("loadFactor") - 1.414).abs() < 0.001);
        assert_eq!(r.number("glideRatio"), 10.0);
        r.v.home = Some(Home {
            lat: 41.85,
            lon: -87.6,
            alt: 180.0,
        });
        assert!((r.number("bearingToHome") - 180.0).abs() < 0.01);
        assert!(r.number("azimuthFromHome").abs() < 0.01);
        assert_eq!(r.text("timeToHome"), "0:55"); // 1112 m at 20 m/s
        r.v.radio = Some(RadioStatus {
            rssi: 88,
            remrssi: 88,
            noise: 50,
            remnoise: 50,
            rxerrors: 0,
            fixed: 0,
            txbuf: 100,
        });
        assert_eq!(r.number("localSnr"), 20.0);
        assert!((r.number("radioRangeLeft") - 10_008.0).abs() < 20.0, "20 dB: ten times as far");
        r.v.roll = 0.2;
        assert_eq!(r.get("turnRadius"), None, "flying straight");
    }

    #[test]
    fn rcin3_percent_is_the_stick_in_its_calibrated_range() {
        let mut r = Rig::new();
        r.v.rc_channels = vec![1500, 1500, 1400];
        assert_eq!(r.get("rcin3Percent"), None, "range not read yet");
        r.s.param(1, "RC3_MIN", 1200.0);
        let max = apm::PARAM_VALUE_DATA {
            param_id: "RC3_MAX".into(),
            param_value: 2000.0,
            param_type: apm::MavParamType::MAV_PARAM_TYPE_REAL32,
            ..Default::default()
        };
        r.hear(MavMessage::PARAM_VALUE(max));
        assert_eq!(r.number("rcin3Percent"), 25.0);
        r.s.param(1, "RC3_REVERSED", 1.0);
        assert_eq!(r.number("rcin3Percent"), 75.0);
        r.v.rc_channels[2] = 950;
        assert_eq!(r.number("rcin3Percent"), 100.0, "past its end");
        r.s.param(1, "ARMING_CHECK", 1.0);
        assert!(!r.s.vehicles[&1].params.contains_key("ARMING_CHECK"), "only the ones used");
    }

    #[test]
    fn distance_to_the_geofence() {
        let mut r = Rig::new();
        r.at(1000, 418_500_000, 50_000); // 41.85, -87.6
        assert_eq!(r.get("fenceDist"), None, "no fence");
        let item = |command, n: f64, lat, lon| MissionItem {
            command,
            param1: n,
            ..MissionItem::home(lat, lon, 0.0)
        };
        // 0.02° (2224 m) high, 0.04° (3314 m) wide, the vehicle in the middle; a circle to avoid 890 m north.
        let square = |cmd| [(41.84, -87.62), (41.86, -87.62), (41.86, -87.58), (41.84, -87.58)].map(|(a, b)| item(cmd, 4.0, a, b));
        let mut fence = square(5001).to_vec();
        r.s.fence(1, &fence);
        assert!((r.number("fenceDist") - 1112.0).abs() < 1.0);
        fence.push(item(5004, 100.0, 41.858, -87.6));
        fence.push(item(5000, 0.0, 41.85, -87.6)); // the return point is no edge
        r.s.fence(1, &fence);
        assert!((r.number("fenceDist") - 789.6).abs() < 1.0);
        r.at(2000, 418_700_000, 50_000);
        assert!((r.number("fenceDist") + 1112.0).abs() < 1.0, "outside: negative");
        r.at(3000, 418_500_000, 50_000);
        // In a small circle far away as well: in all of them (ArduPilot), or in any (PX4).
        fence.push(item(5003, 50.0, 41.9, -87.6));
        r.s.fence(1, &fence);
        assert!(r.number("fenceDist") < -5000.0);
        r.s.param(1, "FENCE_OPTIONS", 3.0);
        assert!((r.number("fenceDist") - 789.6).abs() < 1.0);
        // The circle around home only.
        (r.v.home, r.v.has_position) = (
            Some(Home {
                lat: 41.85,
                lon: -87.6,
                alt: 0.0,
            }),
            true,
        );
        r.s.param(1, "FENCE_TYPE", 2.0);
        r.s.param(1, "FENCE_RADIUS", 300.0);
        assert!((r.number("fenceDist") - 300.0).abs() < 1.0);
        // An exclusion polygon, from inside; a damaged list doesn't panic.
        r.s.param(1, "FENCE_TYPE", 4.0);
        r.s.fence(1, &square(5002));
        assert!((r.number("fenceDist") + 1112.0).abs() < 1.0);
        r.s.fence(1, &[item(5001, 900.0, 41.0, -87.0), item(5001, f64::NAN, 41.0, -87.0)]);
        assert_eq!(r.get("fenceDist"), None);
    }

    #[test]
    fn a_geofence_across_the_180_meridian() {
        let mut r = Rig::new();
        (r.v.lat, r.v.lon, r.v.has_position) = (10.0, 180.0, true);
        let item = |lat, lon| MissionItem {
            command: 5001,
            param1: 4.0,
            ..MissionItem::home(lat, lon, 0.0)
        };
        r.s.fence(1, &[item(9.99, 179.99), item(10.01, 179.99), item(10.01, -179.99), item(9.99, -179.99)]);
        let east = 0.01 * M_PER_DEG * 10f64.to_radians().cos();
        assert!((r.number("fenceDist") - east).abs() < 1.0);
        r.v.lon = -179.98;
        assert!((r.number("fenceDist") + east).abs() < 1.0);
    }

    /// In any of the areas is enough: an edge inside another one is no edge.
    #[test]
    fn areas_taken_together() {
        use plane::{Area, union_edge};
        let near = |areas: &[Area], d: f64| {
            let got = union_edge(areas).unwrap();
            assert!((got - d).abs() < 0.02, "{got}, not {d}");
        };
        let square = |x: f64, y: f64, half: f64| Area::Polygon(vec![(x - half, y - half), (x - half, y + half), (x + half, y + half), (x + half, y - half)]);
        // Between the centers, 150 m apart: the edge is where the circles meet.
        near(
            &[Area::Circle((-75.0, 0.0), 100.0), Area::Circle((75.0, 0.0), 100.0)],
            (100f64.powi(2) - 75f64.powi(2)).sqrt(),
        );
        near(&[Area::Circle((0.0, 0.0), 10.0), Area::Circle((0.0, 0.0), 100.0)], 100.0);
        // Two squares side by side: not the edge they share. The same one twice: one.
        near(&[square(-40.0, 0.0, 50.0), square(60.0, 0.0, 50.0)], 50.0);
        near(&[square(20.0, 0.0, 50.0), square(20.0, 0.0, 50.0)], 30.0);
        // Overlapping squares; a circle over an edge.
        near(&[square(-40.0, 0.0, 50.0), square(40.0, 10.0, 50.0)], 10f64.hypot(40.0));
        near(&[square(-40.0, 0.0, 50.0), Area::Circle((10.0, 0.0), 30.0)], 10f64.hypot(30.0));
        // The whole way: PX4, two circles 150 m apart.
        let mut r = Rig::new();
        r.at(1000, 418_500_000, 50_000);
        let off = 75.0 / M_PER_DEG;
        let circle = |lat| MissionItem {
            command: 5003,
            param1: 100.0,
            ..MissionItem::home(lat, -87.6, 0.0)
        };
        r.s.fence(1, &[circle(41.85 - off), circle(41.85 + off)]);
        r.s.param(1, "FENCE_OPTIONS", 2.0);
        assert!((r.number("fenceDist") - 66.1).abs() < 0.5);
    }

    #[test]
    fn positions_on_the_equator_and_the_greenwich_meridian() {
        let mut r = Rig::new();
        let gps = |fix_type, lat, lon| {
            MavMessage::GPS_RAW_INT(apm::GPS_RAW_INT_DATA {
                fix_type,
                lat,
                lon,
                ..Default::default()
            })
        };
        r.hear(gps(apm::GpsFixType::GPS_FIX_TYPE_3D_FIX, 0, 300_000_000));
        assert_eq!((r.number("gps1Lat"), r.number("gps1Lon")), (0.0, 30.0));
        r.hear(gps(apm::GpsFixType::GPS_FIX_TYPE_3D_FIX, 0, 0));
        assert_eq!((r.get("gps1Lat"), r.get("gps1Lon")), (None, None));
        r.hear(gps(apm::GpsFixType::GPS_FIX_TYPE_NO_FIX, 10, 300_000_000));
        assert_eq!(r.get("gps1Lon"), None);
        r.hear(MavMessage::AHRS2(apm::AHRS2_DATA {
            lat: 515_000_000,
            lng: 0,
            ..Default::default()
        }));
        assert_eq!((r.number("ahrs2Lat"), r.number("ahrs2Lon")), (51.5, 0.0));
    }

    /// After a jump in a played log, going through its past gives the totals playing it gives.
    #[test]
    fn history_rebuilds_the_flights_totals() {
        let heartbeat = |armed| {
            MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
                autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode: if armed {
                    apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                } else {
                    apm::MavModeFlag::empty()
                },
                ..Default::default()
            })
        };
        let position = |s: u32| {
            MavMessage::GLOBAL_POSITION_INT(apm::GLOBAL_POSITION_INT_DATA {
                time_boot_ms: s * 1000,
                lat: 418_500_000 + s as i32 * 1000,
                lon: -876_000_000,
                relative_alt: 50_000,
                ..Default::default()
            })
        };
        let h = MavHeader {
            system_id: 1,
            component_id: 1,
            sequence: 0,
        };
        let mut r = Rig::new();
        r.s.history(&h, &heartbeat(false));
        r.s.history(&h, &position(1));
        r.s.history(&h, &heartbeat(true));
        let photo = MavMessage::CAMERA_FEEDBACK(apm::CAMERA_FEEDBACK_DATA {
            img_idx: 4,
            ..Default::default()
        });
        for s in 2..=101 {
            r.s.history(&h, &position(s));
            if s == 91 {
                r.s.history(&h, &photo);
            }
        }
        // Then the last message of each kind, as the state is caught up.
        for m in [heartbeat(true), photo, position(101)] {
            r.hear(m);
        }
        assert_eq!((r.text("flightTime"), r.text("photoAge")), ("1:40".into(), "0:10".into()));
        assert!((r.number("distTraveled") - 1112.0).abs() < 15.0);
        let epoch = r.s.epoch();
        r.s.clear();
        assert!(r.s.epoch() != epoch && r.get("flightTime").is_none());
    }

    #[test]
    fn gimbal_ground_point() {
        let mut r = Rig::new();
        r.at(1000, 418_500_000, 100_000);
        let mount = |pitch: f32, yaw: f32| {
            MavMessage::MOUNT_STATUS(apm::MOUNT_STATUS_DATA {
                pointing_a: (pitch * 100.0) as i32,
                pointing_c: (yaw * 100.0) as i32,
                ..Default::default()
            })
        };
        let offset = |r: &mut Rig| {
            (
                (r.number("gimbalLat") - 41.85) * M_PER_DEG,
                (r.number("gimbalLon") + 87.6) * M_PER_DEG * 41.85f64.to_radians().cos(),
            )
        };
        let near = |(a, b): (f64, f64), (c, d): (f64, f64)| assert!((a - c).abs() < 0.5 && (b - d).abs() < 0.5, "{a}, {b}");
        r.hear(mount(-90.0, 0.0));
        near(offset(&mut r), (0.0, 0.0));
        // 45° down from 100 m: 100 m away, to the right of a nose pointing east = south.
        r.v.yaw = 90.0;
        r.hear(mount(-45.0, 90.0));
        near(offset(&mut r), (-100.0, 0.0));
        r.hear(mount(10.0, 0.0));
        assert_eq!(r.get("gimbalLat"), None, "looking up");
        // The gimbal device message: 45° down, yaw 0 from the nose, then from north.
        let (s, c) = (-22.5f32.to_radians()).sin_cos();
        let device = |flags| {
            MavMessage::GIMBAL_DEVICE_ATTITUDE_STATUS(apm::GIMBAL_DEVICE_ATTITUDE_STATUS_DATA {
                q: [c, 0.0, s, 0.0],
                flags,
                ..Default::default()
            })
        };
        r.hear(device(apm::GimbalDeviceFlags::GIMBAL_DEVICE_FLAGS_YAW_IN_VEHICLE_FRAME));
        near(offset(&mut r), (0.0, 100.0));
        r.hear(device(apm::GimbalDeviceFlags::GIMBAL_DEVICE_FLAGS_YAW_LOCK));
        near(offset(&mut r), (100.0, 0.0));
        assert!((r.number("gimbalPitch") + 45.0).abs() < 0.01);
        // From a gimbal that is a component of its own: used until the autopilot says it itself.
        let mut r = Rig::new();
        assert!(r.s.record_gimbal(1, 154, &mount(-30.0, 0.0)));
        assert!(!r.s.record_gimbal(1, 154, &MavMessage::HEARTBEAT(Default::default())));
        assert_eq!(r.number("gimbalPitch"), -30.0);
        r.hear(mount(-60.0, 0.0));
        assert_eq!(r.number("gimbalPitch"), -60.0);
    }

    #[test]
    fn words_and_times() {
        let mut r = Rig::new();
        r.hear(MavMessage::POWER_STATUS(apm::POWER_STATUS_DATA {
            flags: apm::MavPowerStatus::MAV_POWER_STATUS_BRICK_VALID | apm::MavPowerStatus::MAV_POWER_STATUS_USB_CONNECTED,
            ..Default::default()
        }));
        assert_eq!(r.text("powerFlags"), "BRICK VALID | USB CONNECTED");
        r.hear(MavMessage::SYSTEM_TIME(apm::SYSTEM_TIME_DATA {
            time_unix_usec: 0,
            time_boot_ms: 5,
        }));
        assert_eq!(r.get("utcTime"), None, "no GPS time yet");
        r.hear(MavMessage::SYSTEM_TIME(apm::SYSTEM_TIME_DATA {
            time_unix_usec: 1_700_000_000_000_000,
            time_boot_ms: 5,
        }));
        assert_eq!(r.text("utcTime"), "22:13:20");
        assert_eq!(time(3_725_000), word("1:02:05"));
    }

    #[test]
    fn only_watched_sources_are_filled() {
        let mut r = Rig::new();
        r.at(1000, 418_600_000, 0);
        let mut v = r.v.clone();
        r.s.fill(&mut v);
        assert!(v.sources.is_empty());
        r.s.watch(vec!["bootTime".into(), "noSuchSource".into(), "speedNorth".into()]);
        r.s.fill(&mut v);
        assert_eq!(v.sources.keys().collect::<Vec<_>>(), ["bootTime", "speedNorth"]);
        r.s.clear();
        let mut v = r.v.clone();
        r.s.fill(&mut v);
        assert!(v.sources.is_empty());
    }
}
