//! What is on the HUD, where and how large (src/panels/hud/hudWidgets.ts). An element's place is
//! its center as a share of the HUD's width and height, with a size factor, so a layout fits a HUD
//! of any size.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::borrow::Cow;
use std::collections::BTreeMap;

use egui::{Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::items::{self, UserItem};
use mcs_platform::settings::Key;

/// Where the user put the elements; one not in it is at its default place.
pub const LAYOUT: Key<Layout> = Key::new("hud.layout.v1", Layout::default);

pub const MIN_SCALE: f64 = 0.4;
pub const MAX_SCALE: f64 = 3.0;
/// Of an element with a width of its own (the climb rate bar is thin: more room to widen it).
pub const MAX_WIDTH_SCALE: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    /// Of an element whose width is set apart from its height (`scale` is then its height's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_scale: Option<f64>,
    pub visible: bool,
}

impl Placement {
    pub fn width(&self) -> f64 {
        self.width_scale.unwrap_or(self.scale)
    }

    /// As saved; what is missing or unusable is `self`'s.
    fn read(self, v: &Value) -> Self {
        let number = |key: &str| v.get(key).and_then(Value::as_f64);
        let scale = |key: &str| number(key).map(|n| n.clamp(0.1, 10.0));
        Self {
            x: number("x").map_or(self.x, |n| n.clamp(0.0, 1.0)),
            y: number("y").map_or(self.y, |n| n.clamp(0.0, 1.0)),
            scale: scale("scale").unwrap_or(self.scale),
            width_scale: scale("widthScale"),
            visible: v.get("visible").and_then(Value::as_bool).unwrap_or(self.visible),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, Value>")]
pub struct Layout(BTreeMap<String, Placement>);

impl From<BTreeMap<String, Value>> for Layout {
    fn from(saved: BTreeMap<String, Value>) -> Self {
        Self(saved.iter().map(|(id, v)| (id.clone(), default_place(id).read(v))).collect())
    }
}

impl Layout {
    pub fn place(&self, id: &str) -> Placement {
        self.0.get(id).copied().unwrap_or_else(|| default_place(id))
    }

    pub fn put(&mut self, id: &str, p: Placement) {
        self.0.insert(id.into(), p);
    }

    pub fn reset(&mut self, id: &str) {
        self.0.remove(id);
    }

    /// With the place of every element there is now, as presets keep it.
    pub fn whole(&self) -> Self {
        Self(widgets().iter().map(|w| (w.id.to_string(), self.place(&w.id))).collect())
    }

    /// The same on screen: tiny differences don't count.
    pub fn looks_like(&self, other: &Self) -> bool {
        let near = |a: f64, b: f64, by: f64| (a - b).abs() < by;
        widgets().iter().all(|w| {
            let (a, b) = (self.place(&w.id), other.place(&w.id));
            let placed = near(a.x, b.x, 1e-4) && near(a.y, b.y, 1e-4);
            placed && near(a.scale, b.scale, 1e-3) && near(a.width(), b.width(), 1e-3) && a.visible == b.visible
        })
    }
}

/// Change one element's saved place.
pub fn change(id: &str, by: impl FnOnce(&mut Placement)) {
    let mut l = LAYOUT.get();
    let mut p = l.place(id);
    by(&mut p);
    l.put(id, p);
    LAYOUT.set(&l);
}

fn default_place(id: &str) -> Placement {
    let own = ELEMENTS.iter().find(|e| e.id == id);
    // A user item not placed is hidden: a preset from before it doesn't show it.
    let (x, y) = own.map_or((0.5, 0.7), |e| e.at);
    Placement {
        x,
        y,
        scale: 1.0,
        width_scale: None,
        visible: own.is_some(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    FlightPath,
    Roll,
    Heading,
    Speed,
    Alt,
    Climb,
    Aoa,
    Armed,
    Message,
    LogicText,
    Speeds,
    Mode,
    Waypoint,
    Link,
    Clock,
    Battery,
    Ekf,
    Vibe,
    Prearm,
    Gps,
    AirspeedSource,
}

struct Def {
    element: Element,
    /// Saved in layouts: never changes.
    id: &'static str,
    label: Msg,
    hint: Msg,
    at: (f64, f64),
}

const fn def(element: Element, id: &'static str, at: (f64, f64), label: Msg, hint: Msg) -> Def {
    Def { element, id, label, hint, at }
}

/// MCS's own, in the order they are drawn (later ones on top).
const ELEMENTS: [Def; 21] = [
    def(
        Element::FlightPath,
        "flightPath",
        (0.5, 0.5),
        msg!("Flight path marker"),
        msg!(
            "Red circle with wings where the vehicle is actually going (drift and climb angle), lined up with the horizon; keep it at the center. Hidden below 1 m/s"
        ),
    ),
    def(
        Element::Roll,
        "roll",
        (0.5, 0.25),
        msg!("Roll indicator"),
        msg!("Bank angle arc with a fixed pointer"),
    ),
    def(
        Element::Heading,
        "heading",
        (0.5, 0.04),
        msg!("Heading tape"),
        msg!("Compass heading along the top"),
    ),
    def(
        Element::Speed,
        "speed",
        (0.055, 0.5),
        msg!("Speed tape"),
        msg!(
            "Airspeed (planes) or ground speed. Which airspeed (the autopilot's, as reported, or synthetic), the airspeed colors on the inside edge and the target marker on the outside edge are set under \"Speed tape\". A dimmed number is one the autopilot isn't flying on"
        ),
    ),
    def(
        Element::Alt,
        "alt",
        (0.945, 0.5),
        msg!("Altitude tape"),
        msg!(
            "Altitude above home, above sea level (MSL) or above terrain (AGL), as chosen under \"Altitude tape\"; green bar on the outside edge = the altitude the autopilot is flying to (style under \"Altitude tape\")"
        ),
    ),
    def(
        Element::Climb,
        "vsi",
        (0.876, 0.5),
        msg!("Climb rate bar"),
        msg!("Vertical speed, ±5 m/s full scale"),
    ),
    def(
        Element::Aoa,
        "aoa",
        (0.83, 0.66),
        msg!("Angle of attack"),
        msg!("AOA gauge: blue / green / yellow / red zones (angles set under \"Angle of attack gauge\" below); shown when the vehicle sends AOA"),
    ),
    def(
        Element::Armed,
        "armed",
        (0.5, 0.355),
        msg!("Armed state"),
        msg!("Big DISARMED text while disarmed; ARMED for 5 s after arming"),
    ),
    def(
        Element::Message,
        "message",
        (0.5, 0.8),
        msg!("Status message"),
        msg!("Latest message from the vehicle, for a few seconds"),
    ),
    def(
        Element::LogicText,
        "logicText",
        (0.5, 0.64),
        msg!("Logic function text"),
        msg!("Text from active logic functions (SETTINGS > Logic Functions), stacked from the top of the box"),
    ),
    def(
        Element::Speeds,
        "speeds",
        (0.105, 0.865),
        msg!("Air / ground speed"),
        msg!("AS and GS readouts"),
    ),
    def(Element::Mode, "mode", (0.885, 0.855), msg!("Flight mode"), msg!("Current mode name")),
    def(
        Element::Waypoint,
        "waypoint",
        (0.9, 0.9),
        msg!("Waypoint"),
        msg!("Distance to the current waypoint > its number"),
    ),
    def(
        Element::Link,
        "link",
        (0.9, 0.11),
        msg!("Telemetry link"),
        msg!("Link quality %, plus radio RSSI (local/remote) when a telemetry radio reports it"),
    ),
    def(
        Element::Clock,
        "clock",
        (0.925, 0.165),
        msg!("Clock"),
        msg!("Local time; while a log plays, the time in the log"),
    ),
    def(
        Element::Battery,
        "battery",
        (0.2, 0.955),
        msg!("Battery"),
        msg!("Battery icon, voltage, current and remaining %"),
    ),
    def(
        Element::Ekf,
        "ekf",
        (0.44, 0.962),
        msg!("EKF"),
        msg!("Estimator health (worst variance); click for details"),
    ),
    def(
        Element::Vibe,
        "vibe",
        (0.56, 0.962),
        msg!("VIBE"),
        msg!("Vibration level (30 / 60 m/s² thresholds); click for details"),
    ),
    def(
        Element::Prearm,
        "prearm",
        (0.5, 0.905),
        msg!("Ready / Not Ready to Arm"),
        msg!("While disarmed: red Not Ready to Arm while pre-arm checks fail, green Ready to Arm once they pass; hidden when armed. Click for the reasons"),
    ),
    def(
        Element::Gps,
        "gps",
        (0.93, 0.962),
        msg!("GPS status"),
        msg!("Red box without a 3D fix, otherwise fix type and satellites"),
    ),
    def(
        Element::AirspeedSource,
        "airspeedSource",
        (0.055, 0.155),
        msg!("Airspeed source"),
        msg!(
            "What ArduPlane's speed / height controller (TECS) uses for airspeed: AIR = the airspeed sensor, SYN = synthetic (ground speed minus wind, TECS_SYNAIRSPEED; amber when a fitted sensor isn't being used), NO SRC = none (throttle from THR_CRUISE). Which airspeed the speed tape shows is set under \"Speed tape\". Hidden for other vehicles"
        ),
    ),
];

pub enum Kind {
    Own(Element),
    Item(UserItem),
}

/// Something on the HUD: one of MCS's elements, or an item of the user's.
pub struct Widget {
    pub id: Cow<'static, str>,
    pub label: Cow<'static, str>,
    pub hint: &'static str,
    pub kind: Kind,
}

/// All there are now, in the order they are drawn.
pub fn widgets() -> Vec<Widget> {
    let own = ELEMENTS.iter().map(|e| Widget {
        id: e.id.into(),
        label: e.label.tr().into(),
        hint: e.hint.tr(),
        kind: Kind::Own(e.element),
    });
    let items = items::ITEMS.get().0.into_iter().map(|i| Widget {
        id: i.id.clone().into(),
        label: i.label().into(),
        hint: tr!("Your own text and value"),
        kind: Kind::Item(i),
    });
    own.chain(items).collect()
}

impl Widget {
    /// Its width can be set apart from its height.
    pub fn own_width(&self) -> bool {
        matches!(self.kind, Kind::Own(Element::Climb))
    }

    pub fn is_item(&self) -> bool {
        matches!(self.kind, Kind::Item(_))
    }

    /// Its box; `u`: the HUD's unit.
    fn size(&self, hud: Vec2, u: f32, p: &Placement) -> Vec2 {
        let scale = p.scale as f32;
        let k = u * scale;
        let (w, h) = match &self.kind {
            Kind::Item(i) => return vec2(i.typical_chars() as f32 * 7.6 * k, 20.0 * k),
            Kind::Own(e) => match e {
                Element::FlightPath => (60.0, 36.0),
                Element::Roll => {
                    let (r, half) = (hud.min_elem() * 0.42 * scale, 60f32.to_radians());
                    return vec2(2.0 * r * half.sin() + 36.0 * k, r * (1.0 - half.cos()) + 34.0 * k);
                }
                Element::Heading => return vec2(hud.x * 0.7 * scale, 32.0 * k),
                Element::Speed | Element::Alt => return vec2(62.0 * k, hud.y * 0.62 * scale),
                Element::Climb => return vec2(8.0 * u * p.width() as f32, hud.y * 0.5 * scale),
                Element::Aoa => (48.0, 120.0),
                Element::Armed => (230.0, 70.0),
                Element::Message => return vec2(hud.x * 0.6 * scale, 22.0 * k),
                Element::LogicText => return vec2(hud.x * 0.7 * scale, 96.0 * k),
                Element::Speeds => (116.0, 36.0),
                Element::Mode => (130.0, 24.0),
                Element::Waypoint => (110.0, 18.0),
                Element::Link => (112.0, 36.0),
                Element::Clock => (70.0, 18.0),
                Element::Battery => (200.0, 30.0),
                Element::Ekf | Element::Vibe => (64.0, 20.0),
                Element::Prearm => (134.0, 22.0),
                Element::Gps => (76.0, 22.0),
                Element::AirspeedSource => (58.0, 18.0),
            },
        };
        vec2(w, h) * k
    }

    /// Where it is on a HUD: all of it on the HUD, not just its center, so an element near an edge
    /// is never cut off.
    pub fn rect(&self, hud: Rect, u: f32, p: &Placement) -> Rect {
        let size = self.size(hud.size(), u, p);
        let inside = |center: f32, own: f32, whole: f32| {
            if own >= whole {
                (whole - own) / 2.0
            } else {
                (center - own / 2.0).clamp(0.0, whole - own)
            }
        };
        let x = inside(p.x as f32 * hud.width(), size.x, hud.width());
        let y = inside(p.y as f32 * hud.height(), size.y, hud.height());
        Rect::from_min_size(hud.min + vec2(x, y), size)
    }
}

/// 1 at a HUD of about 560 × 420, so everything grows with the panel.
pub fn unit(hud: Vec2) -> f32 {
    (hud.x / 560.0).min(hud.y / 420.0).clamp(0.6, 2.2)
}

/// MCS's own elements, not the user's.
pub fn element_ids() -> Vec<&'static str> {
    ELEMENTS.iter().map(|e| e.id).collect()
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    fn widget(id: &str) -> Widget {
        widgets().into_iter().find(|w| w.id == id).unwrap()
    }

    #[test]
    fn widgets_stay_on_the_hud() {
        let hud = Rect::from_min_size(pos2(10.0, 20.0), vec2(500.0, 400.0));
        let mut p = default_place("gps");
        (p.x, p.y) = (0.99, 0.01);
        assert!(hud.contains_rect(widget("gps").rect(hud, 1.0, &p)));
        // Larger than the HUD: in its middle.
        p.scale = 10.0;
        assert_eq!(widget("gps").rect(hud, 1.0, &p).center().x, hud.center().x);
    }

    /// As the React app saves it, and what an edited file may hold.
    #[test]
    fn a_saved_layout_is_read_over_the_defaults() {
        let text = r#"{"vsi":{"x":0.8,"y":0.5,"scale":1.5,"widthScale":3,"visible":true},
            "gps":{"visible":false},"clock":{"x":"left","scale":-4},"user:abc":{"x":0.1},"future":{"x":0.2,"y":0.2,"scale":1,"visible":true}}"#;
        let l: Layout = serde_json::from_str(text).unwrap();
        assert_eq!((l.place("vsi").width(), l.place("vsi").scale), (3.0, 1.5));
        assert_eq!((l.place("gps").visible, l.place("gps").x), (false, 0.93));
        assert_eq!((l.place("clock").x, l.place("clock").scale), (0.925, 0.1));
        assert!(!l.place("user:abc").visible, "hidden until it is placed");
        assert!(l.place("battery").visible);
        let again = serde_json::to_string(&l).unwrap();
        assert!(again.contains("\"future\"") && again.contains("\"widthScale\":3.0"));
        assert_eq!(serde_json::from_str::<Layout>(&again).unwrap(), l);
        assert!(l.looks_like(&l.whole()) && !l.looks_like(&Layout::default()));
        assert!(serde_json::from_str::<Layout>("[1]").is_err(), "the default is used");
    }
}
