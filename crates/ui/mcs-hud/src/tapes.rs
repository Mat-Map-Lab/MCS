//! What the speed and altitude tapes show and how (src/panels/hud/tapeStyle.ts, speedParams.ts):
//! which airspeed and altitude, the airspeed color bands on the inside edge, the target markers on
//! the outside edges.

use egui::Color32;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::{VehicleClass, VehicleState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use mcs_pages::params::{Params, View};
use mcs_platform::settings::Key;

pub const BANDS: Key<SpeedBands> = Key::new("hud.speedBands.v1", SpeedBands::default);
pub const TARGETS: Key<Targets> = Key::new("hud.targets.v1", Targets::default);
pub const SPEED_SOURCE: Key<SpeedSource> = Key::new("hud.speedSource.v1", || SpeedSource::Autopilot);
pub const ALT_SOURCE: Key<AltSource> = Key::new("hud.altSource.v1", || AltSource::Relative);

/// In px at a HUD of the usual size: they grow with the tape.
pub const WIDTHS: (f64, f64) = (2.0, 16.0);
/// How far a target marker reaches into the tape: at most so far that it stays clear of a number
/// of 3 digits.
pub const MARKERS: (f64, f64) = (4.0, 15.0);

fn within(v: Option<&Value>, (least, most): (f64, f64), or: f64) -> f64 {
    v.and_then(Value::as_f64).map_or(or, |n| n.clamp(least, most))
}

/// All but an explicit no.
fn not_off(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(true)
}

// --- Airspeed color bands ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum From {
    Param,
    Value,
}

/// Where a limit's speed comes from: a parameter of the vehicle, or the user's own number (m/s).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LimitSource {
    pub from: From,
    pub param: String,
    pub value: f64,
}

/// One each for the stall, minimum and maximum speeds.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Limits<T> {
    pub stall: T,
    pub min: T,
    pub max: T,
}

/// Which bands show, from the bottom: red, yellow, green, yellow.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Shown {
    pub low: bool,
    pub caution: bool,
    pub normal: bool,
    pub high: bool,
}

impl Shown {
    fn any(self) -> bool {
        self.low || self.caution || self.normal || self.high
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct SpeedBands {
    pub limits: Limits<LimitSource>,
    pub show: Shown,
    pub width: f64,
}

pub const RED: Color32 = Color32::from_rgb(0xe0, 0x28, 0x1e);
pub const YELLOW: Color32 = Color32::from_rgb(0xf0, 0xc0, 0x00);
pub const GREEN: Color32 = Color32::from_rgb(0x27, 0xa3, 0x3a);

impl Default for SpeedBands {
    fn default() -> Self {
        Value::Null.into()
    }
}

impl std::convert::From<Value> for SpeedBands {
    fn from(v: Value) -> Self {
        let limit = |key: &str, param: &str, value: f64| {
            let l = v.get("limits").and_then(|l| l.get(key));
            let of = |k: &str| l.and_then(|l| l.get(k));
            LimitSource {
                from: if of("from").and_then(Value::as_str) == Some("value") {
                    From::Value
                } else {
                    From::Param
                },
                param: of("param").and_then(Value::as_str).filter(|p| !p.is_empty()).unwrap_or(param).into(),
                value: of("value").and_then(Value::as_f64).filter(|n| *n > 0.0).unwrap_or(value),
            }
        };
        let show = v.get("show").unwrap_or(&Value::Null);
        Self {
            limits: Limits {
                stall: limit("stall", "AIRSPEED_STALL", 10.0),
                min: limit("min", "AIRSPEED_MIN", 14.0),
                max: limit("max", "AIRSPEED_MAX", 30.0),
            },
            show: Shown {
                low: not_off(show, "low"),
                caution: not_off(show, "caution"),
                normal: not_off(show, "normal"),
                high: not_off(show, "high"),
            },
            width: within(v.get("width"), WIDTHS, 5.0),
        }
    }
}

/// m/s; None: not known or not set.
pub type LimitSpeeds = Limits<Option<f64>>;

impl SpeedBands {
    /// The bands that show, from the bottom (m/s; the outer ones have no end). One whose limit
    /// isn't known is left out, except red: without a stall speed (AIRSPEED_STALL 0, or firmware
    /// without it) red goes up to the minimum, as ArduPilot then takes that as the stall speed.
    /// They never overlap, even when the limits are out of order.
    pub fn segments(&self, l: &LimitSpeeds) -> Vec<(Color32, f64, f64)> {
        const NONE: f64 = f64::NEG_INFINITY;
        let bottom = l.stall.unwrap_or(NONE).max(l.min.unwrap_or(NONE));
        let s = self.show;
        let all = [
            (s.low, RED, Some(NONE), l.stall.or(l.min)),
            (s.caution, YELLOW, l.stall, l.min),
            (s.normal, GREEN, l.min.map(|_| bottom), l.max),
            (s.high, YELLOW, l.max.map(|m| m.max(bottom)), l.max.map(|_| f64::INFINITY)),
        ];
        let shown = all.into_iter().filter(|b| b.0);
        shown.filter_map(|(_, c, from, to)| Some((c, from?, to?))).filter(|b| b.2 > b.1).collect()
    }
}

// --- The parameters behind them ---

/// An airspeed parameter under its names: the current one (what is saved), ArduPlane 4.4's and
/// before (4.5 renamed them, and the cruise speed went from cm/s to m/s), PX4's. AIRSPEED_STALL is
/// newer than that.
struct Family {
    name: &'static str,
    old: Option<(&'static str, f64)>,
    px4: &'static str,
}

const FAMILIES: [Family; 4] = [
    Family {
        name: "AIRSPEED_STALL",
        old: None,
        px4: "FW_AIRSPD_STALL",
    },
    Family {
        name: "AIRSPEED_MIN",
        old: Some(("ARSPD_FBW_MIN", 1.0)),
        px4: "FW_AIRSPD_MIN",
    },
    Family {
        name: "AIRSPEED_MAX",
        old: Some(("ARSPD_FBW_MAX", 1.0)),
        px4: "FW_AIRSPD_MAX",
    },
    Family {
        name: "AIRSPEED_CRUISE",
        old: Some(("TRIM_ARSPD_CM", 0.01)),
        px4: "FW_AIRSPD_TRIM",
    },
];

fn family(name: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.name == name || f.px4 == name || f.old.is_some_and(|o| o.0 == name))
}

/// "ARSPD_FBW_MIN" → "AIRSPEED_MIN": a choice made with one firmware holds on the others.
pub fn current_name(name: &str) -> &str {
    family(name).map_or(name, |f| f.name)
}

pub fn is_known_airspeed(name: &str) -> bool {
    family(name).is_some()
}

/// The names to look for on this firmware, in order, and what makes each m/s.
fn names_for(param: &str, firmware: Option<Firmware>) -> Vec<(&str, f64)> {
    let Some(f) = family(param) else { return vec![(param, 1.0)] };
    let (px4, unknown) = (firmware == Some(Firmware::Px4), firmware.is_none_or(|f| f == Firmware::Unknown));
    let ours = [Some((f.name, 1.0)), f.old].into_iter().flatten().filter(|_| !px4);
    ours.chain((px4 || unknown).then_some((f.px4, 1.0))).collect()
}

/// The name a limit's parameter has on the shown vehicle, and its speed in m/s.
pub fn speed_param<'a>(param: &'a str, p: &View) -> Option<(&'a str, f64)> {
    let mut names = names_for(param, p.firmware()).into_iter();
    names.find_map(|(name, scale)| Some((name, p.get(name)? * scale)))
}

/// `sample`: the editor's made-up plane, with an example speed for what isn't known.
pub fn limit_speeds(b: &SpeedBands, p: &View, sample: bool) -> LimitSpeeds {
    let of = |l: &LimitSource, example: f64| {
        let v = match l.from {
            From::Value => Some(l.value),
            From::Param => speed_param(&l.param, p).map(|v| v.1).or(sample.then_some(example)),
        };
        v.filter(|v| v.is_finite() && *v > 0.0)
    };
    Limits {
        stall: of(&b.limits.stall, 10.0),
        min: of(&b.limits.min, 14.0),
        max: of(&b.limits.max, 30.0),
    }
}

/// Read what the bands need from a plane, by name, unless known: one at a time, the older names
/// only when it doesn't have the newer. Every frame is fine.
pub fn read_limits(b: &SpeedBands, v: Option<&VehicleState>, params: &Params, p: &View) {
    if !v.is_some_and(|v| v.connected && is_plane(v)) || !b.show.any() || p.editable() {
        return;
    }
    let l = &b.limits;
    for l in [&l.stall, &l.min, &l.max].into_iter().filter(|l| l.from == From::Param) {
        for (name, _) in names_for(&l.param, p.firmware()) {
            if speed_param(&l.param, p).is_some() {
                break;
            }
            params.ask_for(&[name]);
            if params.is_asking() {
                return;
            }
        }
    }
}

// --- Target markers ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Tick,
    Chevron,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// At the target.
    pub show_marker: bool,
    /// From the value now to the target.
    pub show_bar: bool,
    pub shape: Shape,
    pub size: f64,
    /// The bar's.
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "Value")]
pub struct Targets {
    pub speed: Target,
    pub alt: Target,
}

impl Default for Targets {
    fn default() -> Self {
        Value::Null.into()
    }
}

impl std::convert::From<Value> for Targets {
    fn from(v: Value) -> Self {
        let of = |key: &str| {
            let t = v.get(key).unwrap_or(&Value::Null);
            Target {
                show_marker: not_off(t, "showMarker"),
                show_bar: not_off(t, "showBar"),
                shape: if t.get("shape").and_then(Value::as_str) == Some("chevron") {
                    Shape::Chevron
                } else {
                    Shape::Tick
                },
                size: within(t.get("size"), MARKERS, 12.0),
                width: within(t.get("width"), WIDTHS, 5.0),
            }
        };
        Self {
            speed: of("speed"),
            alt: of("alt"),
        }
    }
}

// --- Which speed, which altitude ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeedSource {
    /// The one the autopilot flies on, switching with it.
    Autopilot,
    /// As the autopilot sends it (VFR_HUD).
    Reported,
    /// MCS's ground speed minus wind.
    Synthetic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AltSource {
    /// Above home.
    Relative,
    Msl,
    /// Above the ground under the vehicle, from its own terrain database.
    Terrain,
}

impl AltSource {
    /// After the unit; none above home, the usual one.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Relative => "",
            Self::Msl => " MSL",
            Self::Terrain => " AGL",
        }
    }
}

/// What a tape shows now, SI.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reading {
    /// None: not known, "---".
    pub value: Option<f32>,
    /// Where the scale stands while it isn't.
    pub near: f32,
    /// What the autopilot flies to.
    pub target: Option<f32>,
    /// The autopilot isn't flying on this number.
    pub dim: bool,
    /// The last one received, some time ago.
    pub stale: bool,
}

/// Flies on airspeed.
pub fn is_plane(v: &VehicleState) -> bool {
    matches!(v.vehicle_class, VehicleClass::Plane | VehicleClass::Vtol)
}

pub fn speed(v: Option<&VehicleState>, source: SpeedSource) -> Reading {
    let Some(v) = v else {
        return Reading {
            value: Some(0.0),
            ..Default::default()
        };
    };
    if !is_plane(v) {
        return Reading {
            value: Some(v.groundspeed),
            ..Default::default()
        };
    }
    // `tecs_airspeed` is a copy of the one used, so it being equal tells which that is.
    let used = v.tecs_airspeed;
    let (value, dim) = match source {
        // Not known what it flies on (PX4 and others, or not yet): there is nothing better.
        _ if v.airspeed_source.is_none() => (Some(v.airspeed), false),
        SpeedSource::Autopilot => (Some(used.unwrap_or(v.airspeed)), used.is_none()),
        SpeedSource::Reported => (Some(v.airspeed), used != Some(v.airspeed)),
        SpeedSource::Synthetic => (v.synthetic_airspeed, v.synthetic_airspeed.is_none() || used != v.synthetic_airspeed),
    };
    Reading {
        value,
        near: v.airspeed,
        target: v.target_airspeed,
        dim,
        stale: false,
    }
}

/// The target is sent above home; it keeps its distance from the vehicle whatever the reference,
/// so the climb still to go is the same.
pub fn altitude(v: Option<&VehicleState>, source: AltSource) -> Reading {
    let Some(v) = v else {
        return Reading {
            value: (source != AltSource::Terrain).then_some(0.0),
            ..Default::default()
        };
    };
    let value = match source {
        AltSource::Relative => Some(v.alt_rel),
        AltSource::Msl => Some(v.alt_msl),
        AltSource::Terrain => v.terrain.as_ref().and_then(|t| t.current_height),
    };
    Reading {
        value,
        near: 0.0,
        target: value.zip(v.target_alt_rel).map(|(now, t)| now + (t - v.alt_rel)),
        dim: false,
        stale: source == AltSource::Terrain && value.is_some() && v.terrain.as_ref().is_some_and(|t| t.stale),
    }
}

#[cfg(test)]
mod tests {
    use mcs_vehicle::vehicle::AirspeedSource;

    use super::*;

    fn limits(stall: f64, min: f64, max: f64) -> LimitSpeeds {
        let of = |v: f64| (v > 0.0).then_some(v);
        Limits {
            stall: of(stall),
            min: of(min),
            max: of(max),
        }
    }

    #[test]
    fn bands_never_overlap() {
        let b = SpeedBands::default();
        let ends = |l| b.segments(&l).iter().map(|s| (s.1, s.2)).collect::<Vec<_>>();
        const LOW: f64 = f64::NEG_INFINITY;
        const HIGH: f64 = f64::INFINITY;
        assert_eq!(ends(limits(10.0, 14.0, 30.0)), [(LOW, 10.0), (10.0, 14.0), (14.0, 30.0), (30.0, HIGH)]);
        assert_eq!(
            ends(limits(0.0, 14.0, 30.0)),
            [(LOW, 14.0), (14.0, 30.0), (30.0, HIGH)],
            "red up to the minimum"
        );
        assert_eq!(ends(limits(0.0, 0.0, 0.0)), []);
        assert_eq!(ends(limits(0.0, 0.0, 30.0)), [(30.0, HIGH)]);
        assert_eq!(ends(limits(20.0, 14.0, 30.0)), [(LOW, 20.0), (20.0, 30.0), (30.0, HIGH)], "out of order");
        let mut b = b;
        (b.show.low, b.show.high) = (false, false);
        assert_eq!(b.segments(&limits(10.0, 14.0, 30.0)).len(), 2);
    }

    #[test]
    fn saved_styles_are_read_over_the_defaults() {
        let text = r#"{"limits":{"min":{"from":"value","value":12},"max":{"param":"","value":-3}},"show":{"high":false},"width":99}"#;
        let b: SpeedBands = serde_json::from_str(text).unwrap();
        assert_eq!((b.limits.min.from, b.limits.min.value, b.width), (From::Value, 12.0, 16.0));
        assert_eq!((b.limits.max.param.as_str(), b.limits.max.value), ("AIRSPEED_MAX", 30.0));
        assert!(!b.show.high && b.show.low);
        assert_eq!(serde_json::from_str::<SpeedBands>(&serde_json::to_string(&b).unwrap()).unwrap(), b);
        let t: Targets = serde_json::from_str(r#"{"alt":{"shape":"chevron","size":1,"showBar":false}}"#).unwrap();
        assert_eq!((t.alt.shape, t.alt.size, t.alt.show_bar, t.alt.show_marker), (Shape::Chevron, 4.0, false, true));
        assert_eq!(t.speed, Targets::default().speed);
        assert_eq!(serde_json::from_str::<Targets>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
    }

    #[test]
    fn a_parameter_is_found_under_its_names() {
        let names = |p, f| names_for(p, f).iter().map(|n| n.0).collect::<Vec<_>>();
        assert_eq!(names("AIRSPEED_MIN", Some(Firmware::ArduPlane)), ["AIRSPEED_MIN", "ARSPD_FBW_MIN"]);
        assert_eq!(names("ARSPD_FBW_MIN", Some(Firmware::Px4)), ["FW_AIRSPD_MIN"]);
        assert_eq!(names("AIRSPEED_STALL", None), ["AIRSPEED_STALL", "FW_AIRSPD_STALL"]);
        assert_eq!(names("MY_SPEED", Some(Firmware::Px4)), ["MY_SPEED"]);
        assert_eq!((current_name("TRIM_ARSPD_CM"), current_name("X")), ("AIRSPEED_CRUISE", "X"));
    }

    #[test]
    fn the_speed_shown_is_dimmed_when_not_flown_on() {
        let mut v = VehicleState::new(1, 1);
        (v.vehicle_class, v.airspeed, v.groundspeed) = (VehicleClass::Plane, 20.0, 25.0);
        let read = |v: &VehicleState, s| {
            let r = speed(Some(v), s);
            (r.value, r.dim)
        };
        use SpeedSource::*;
        assert_eq!(read(&v, Synthetic), (Some(20.0), false), "not known what it uses");
        v.airspeed_source = Some(AirspeedSource::Synthetic);
        (v.synthetic_airspeed, v.tecs_airspeed) = (Some(19.0), Some(19.0));
        assert_eq!(
            [read(&v, Autopilot), read(&v, Reported), read(&v, Synthetic)],
            [(Some(19.0), false), (Some(20.0), true), (Some(19.0), false)]
        );
        (v.airspeed_source, v.synthetic_airspeed, v.tecs_airspeed) = (Some(AirspeedSource::None), None, None);
        assert_eq!(
            [read(&v, Autopilot), read(&v, Reported), read(&v, Synthetic)],
            [(Some(20.0), true), (Some(20.0), true), (None, true)]
        );
        v.vehicle_class = VehicleClass::Copter;
        assert_eq!(read(&v, Synthetic), (Some(25.0), false));
    }

    #[test]
    fn the_target_keeps_its_distance_in_every_reference() {
        let mut v = VehicleState::new(1, 1);
        (v.alt_rel, v.alt_msl, v.target_alt_rel) = (100.0, 280.0, Some(130.0));
        let msl = altitude(Some(&v), AltSource::Msl);
        assert_eq!((msl.value, msl.target), (Some(280.0), Some(310.0)));
        let agl = altitude(Some(&v), AltSource::Terrain);
        assert_eq!((agl.value, agl.target, agl.stale), (None, None, false));
        assert_eq!(altitude(None, AltSource::Terrain).value, None);
        assert_eq!(altitude(None, AltSource::Relative).value, Some(0.0));
    }
}
