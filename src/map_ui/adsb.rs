//! ADS-B traffic on the Flight Maps (src/panels/map/adsb.ts, adsbOverlay.ts): the user's choices
//! (SETTINGS > ADS-B traffic), which aircraft they let through, and how those are drawn. In SI.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};
use mcs_vehicle::adsb::{AdsbAircraft, AdsbAltitudeKind, AdsbCategory};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::readouts::Quantity;
use mcs_vehicle::vehicle::VehicleState;
use serde::{Deserialize, Serialize};

use super::{geo, icons, vehicles};
use crate::settings::Key;
use crate::theme;
use crate::units::{self, Units};

pub const DISPLAY: Key<Display> = Key::new("adsb.display.v1", Display::default);

/// Icon size (points) at size 1: a little smaller than the vehicle's.
const ICON: f32 = 30.0;
/// The most drawn at once, the nearest; more would only hide the map.
const MOST: usize = 300;
/// Drawn faded when not heard for this long, s.
const STALE_S: f32 = 10.0;
/// How often the traffic is looked at: receivers report about once a second.
const EVERY: Duration = Duration::from_millis(500);

/// Kinds of aircraft shown or hidden together.
pub struct Group {
    pub id: &'static str,
    pub label: Msg,
    pub hint: Msg,
}

const fn group(id: &'static str, label: Msg, hint: Msg) -> Group {
    Group { id, label, hint }
}

pub const GROUPS: [Group; 8] = [
    group("airliner", msg!("Airliners and heavy"), msg!("Large, high vortex large and heavy aircraft")),
    group("light", msg!("Light and small aircraft"), msg!("Light, small and highly maneuverable aircraft")),
    group("rotorcraft", msg!("Helicopters"), msg!("Rotorcraft")),
    group(
        "glider",
        msg!("Gliders, ultralights, parachutes"),
        msg!("Gliders, ultralights / hang gliders / paragliders, parachutists"),
    ),
    group("balloon", msg!("Balloons and airships"), msg!("Lighter than air")),
    group("uav", msg!("Drones (UAV)"), msg!("Unmanned aircraft")),
    group(
        "ground",
        msg!("Ground vehicles, obstacles, space"),
        msg!("Emergency and service surface vehicles, fixed obstacles, space vehicles"),
    ),
    group("unknown", msg!("Unknown type"), msg!("The transponder doesn't say what it is")),
];

/// The group's id, and the kind's name.
fn kind(c: AdsbCategory) -> (&'static str, &'static str) {
    use AdsbCategory as C;
    match c {
        C::Unknown => ("unknown", tr!("ADS-B aircraft type" => "Unknown")),
        C::Light => ("light", tr!("ADS-B aircraft type" => "Light")),
        C::Small => ("light", tr!("ADS-B aircraft type" => "Small")),
        C::Large => ("airliner", tr!("ADS-B aircraft type" => "Large")),
        C::HighVortexLarge => ("airliner", tr!("ADS-B aircraft type" => "High vortex large")),
        C::Heavy => ("airliner", tr!("ADS-B aircraft type" => "Heavy")),
        C::HighlyManeuverable => ("light", tr!("ADS-B aircraft type" => "Highly maneuverable")),
        C::Rotorcraft => ("rotorcraft", tr!("Helicopter")),
        C::Glider => ("glider", tr!("Glider")),
        C::LighterThanAir => ("balloon", tr!("ADS-B aircraft type" => "Balloon / airship")),
        C::Parachute => ("glider", tr!("ADS-B aircraft type" => "Parachute")),
        C::UltraLight => ("glider", tr!("ADS-B aircraft type" => "Ultralight")),
        C::Uav => ("uav", tr!("ADS-B aircraft type" => "Drone (UAV)")),
        C::Space => ("ground", tr!("ADS-B aircraft type" => "Space vehicle")),
        C::EmergencySurface => ("ground", tr!("ADS-B aircraft type" => "Emergency vehicle (ground)")),
        C::ServiceSurface => ("ground", tr!("ADS-B aircraft type" => "Service vehicle (ground)")),
        C::PointObstacle => ("ground", tr!("ADS-B aircraft type" => "Obstacle")),
    }
}

pub fn group_of(c: AdsbCategory) -> &'static str {
    kind(c).0
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Icon {
    Type,
    Plane,
    Arrow,
    Dot,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Label {
    None,
    Callsign,
    CallsignAlt,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AltFilter {
    Any,
    /// Between two altitudes above sea level.
    Band,
    /// Within ± of the selected vehicle's.
    Relative,
}

/// The user's choices, saved as the earlier app did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Display {
    pub show: bool,
    pub icon: Icon,
    /// 1: about the vehicle icon's.
    pub size: f32,
    pub color: String,
    /// Of aircraft within both distances, or squawking an emergency code.
    pub alert_color: String,
    pub alert_dist: f64,
    pub alert_height: f64,
    pub label: Label,
    /// Only within this of the selected vehicle.
    pub max_range: Option<f64>,
    pub alt_filter: AltFilter,
    pub alt_min: f64,
    pub alt_max: f64,
    pub alt_rel: f64,
    /// A group missing here is shown.
    pub groups: BTreeMap<String, bool>,
    /// Not heard for this many seconds: gone.
    pub hide_after: f32,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            show: true,
            icon: Icon::Type,
            size: 1.0,
            color: "#ff8c00".into(),
            alert_color: "#ff2020".into(),
            alert_dist: 3704.0,  // 2 nm
            alert_height: 304.8, // 1000 ft
            label: Label::Callsign,
            max_range: None,
            alt_filter: AltFilter::Any,
            alt_min: 0.0,
            alt_max: 6096.0, // 20 000 ft
            alt_rel: 609.6,  // 2000 ft
            groups: BTreeMap::new(),
            hide_after: 30.0,
        }
    }
}

pub const SIZES: std::ops::RangeInclusive<f32> = 0.5..=2.0;

impl Display {
    pub fn colors(&self) -> [Color32; 2] {
        let d = Self::default();
        let of = |saved: &str, default: &str| theme::from_hex(saved).or_else(|| theme::from_hex(default)).unwrap_or(Color32::RED);
        [of(&self.color, &d.color), of(&self.alert_color, &d.alert_color)]
    }

    pub fn shows(&self, group: &str) -> bool {
        self.groups.get(group) != Some(&false)
    }
}

fn emergency(squawk: Option<u16>) -> Option<&'static str> {
    match squawk? {
        7500 => Some(tr!("ADS-B emergency squawk 7500" => "hijack")),
        7600 => Some(tr!("ADS-B emergency squawk 7600" => "radio failure")),
        7700 => Some(tr!("ADS-B emergency squawk 7700" => "emergency")),
        _ => None,
    }
}

/// The aircraft heard, for all maps.
#[derive(Default)]
pub struct Traffic {
    pub list: Vec<AdsbAircraft>,
    looked: Option<Instant>,
}

impl Traffic {
    pub fn poll(&mut self, hub: &Hub, ctx: &egui::Context) {
        if !DISPLAY.get().show {
            *self = Self::default();
            return;
        }
        if self.looked.is_none_or(|t| t.elapsed() >= EVERY) {
            self.looked = Some(Instant::now());
            self.list = hub.traffic();
        }
        // Its ages go on when nothing more is heard.
        if !self.list.is_empty() {
            ctx.request_repaint_after(EVERY);
        }
    }
}

pub struct Shown<'a> {
    pub a: &'a AdsbAircraft,
    /// From the selected vehicle, m, and above it.
    pub dist: Option<f64>,
    pub rel_alt: Option<f64>,
    pub alert: bool,
}

/// Those the choices let through, nearest first. What needs the vehicle's position lets everything
/// through while there is none.
pub fn filter<'a>(list: &'a [AdsbAircraft], vehicle: Option<&VehicleState>, d: &Display) -> Vec<Shown<'a>> {
    let here = vehicle.filter(|v| v.has_position).map(|v| (v.lat, v.lon, f64::from(v.alt_msl)));
    let mut out: Vec<Shown<'a>> = list
        .iter()
        .filter(|a| a.age <= d.hide_after && d.shows(group_of(a.category)))
        .filter_map(|a| {
            let dist = here.map(|h| geo::distance_m((h.0, h.1), (a.lat, a.lon)));
            let rel_alt = here.zip(a.altitude).map(|(h, alt)| alt - h.2);
            let in_range = d.max_range.zip(dist).is_none_or(|(most, m)| m <= most);
            let in_band = match d.alt_filter {
                AltFilter::Any => true,
                AltFilter::Band => a.altitude.is_none_or(|v| v >= d.alt_min && v <= d.alt_max),
                AltFilter::Relative => rel_alt.is_none_or(|v| v.abs() <= d.alt_rel),
            };
            let near = dist.is_some_and(|m| m <= d.alert_dist) && rel_alt.is_none_or(|v| v.abs() <= d.alert_height);
            (in_range && in_band).then_some(Shown {
                a,
                dist,
                rel_alt,
                alert: near || emergency(a.squawk).is_some(),
            })
        })
        .collect();
    out.sort_by(|x, y| x.dist.unwrap_or(0.0).total_cmp(&y.dist.unwrap_or(0.0)));
    out
}

fn name(a: &AdsbAircraft) -> String {
    a.callsign.clone().unwrap_or_else(|| format!("{:06X}", a.icao))
}

fn label(a: &AdsbAircraft, d: &Display, u: &Units) -> String {
    match (d.label, a.altitude) {
        (Label::None, _) => String::new(),
        (Label::CallsignAlt, Some(alt)) => format!("{}\n{}", name(a), u.format(Quantity::Alt, alt, 0)),
        _ => name(a),
    }
}

/// What the box beside an aircraft pointed at says.
fn details(s: &Shown<'_>, u: &Units) -> String {
    let a = s.a;
    let or = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    let alt = a.altitude.map(|v| {
        let kind = if a.altitude_kind == AdsbAltitudeKind::Geometric { "GNSS" } else { "baro" };
        format!("{} {kind}", u.format(Quantity::Alt, v, 0))
    });
    let squawk = a.squawk.map(|q| match emergency(a.squawk) {
        Some(e) => format!("{q:04} ({e})"),
        None => format!("{q:04}"),
    });
    let mut rows = vec![
        format!("ICAO: {:06X}", a.icao),
        tr!("Callsign: {callsign}", callsign = or(a.callsign.clone())),
        tr!("ADS-B aircraft" => "Type: {kind}", kind = kind(a.category).1),
        tr!("ADS-B transponder code" => "Squawk: {squawk}", squawk = or(squawk)),
        tr!("ADS-B: altitude, short" => "Alt: {alt}", alt = or(alt)),
        tr!("Speed: {speed}", speed = or(a.speed.map(|v| u.format(Quantity::Speed, v, 0)))),
        tr!("ADS-B: vertical speed, short" => "VSpeed: {speed}", speed = or(a.vspeed.map(|v| u.format(Quantity::Vspeed, v, 1)))),
        tr!("Heading: {heading}", heading = or(a.heading.map(|v| format!("{v:.0}°")))),
    ];
    rows.extend(s.dist.map(|m| tr!("Distance: {distance}", distance = u.format(Quantity::Dist, m, 0))));
    rows.extend(s.rel_alt.map(|m| {
        let sign = if m >= 0.0 { '+' } else { '−' };
        let alt = format!("{sign}{}", u.format(Quantity::Alt, m.abs(), 0));
        tr!("ADS-B: altitude relative to the vehicle, short" => "Rel. alt: {alt}", alt)
    }));
    if a.age >= 2.0 {
        rows.push(tr!("Last heard: {seconds} s ago", seconds = format!("{:.0}", a.age)));
    }
    if a.simulated {
        rows.push(tr!("ADS-B: a simulated aircraft" => "Simulated").into());
    }
    rows.join("\n")
}

const HELI: &str =
    "M16 6 C19 6 20.5 9 20.5 13 C20.5 17 18.5 19.5 17 20 L17 28 L20 29 L20 30.5 L12 30.5 L12 29 L15 28 L15 20 C13.5 19.5 11.5 17 11.5 13 C11.5 9 13 6 16 6 Z";
const PLANE: &str = "M16 1.5 L18 11 L30 17.5 L30 20 L18 16.5 L17.5 25 L21.5 28 L21.5 30 L16 28.5 L10.5 30 L10.5 28 L14.5 25 L14 16.5 L2 20 L2 17.5 L14 11 Z";
const GLIDER: &str = "M16 3 L17.2 13 L31 15 L31 16.8 L17 16.5 L16.8 26 L20 27.5 L20 29 L16 28.5 L12 29 L12 27.5 L15.2 26 L15 16.5 L1 16.8 L1 15 L14.8 13 Z";
const BALLOON: &str = "M16 2 C22.5 2 26 6.5 26 12 C26 17.5 20 22 17.5 24 L14.5 24 C12 22 6 17.5 6 12 C6 6.5 9.5 2 16 2 Z M13 26 L19 26 L19 30.5 L13 30.5 Z";
const DRONE: &str = "M16 9 L21 16 L16 23 L11 16 Z";

/// An aircraft's icon around `at`; `turn`: degrees clockwise from the top of the screen.
pub fn icon(p: &Painter, at: Pos2, d: &Display, c: AdsbCategory, turn: f32, color: Color32) {
    let k = ICON * d.size.clamp(*SIZES.start(), *SIZES.end()) / 32.0;
    let edge = Stroke::new(1.2 * k, Color32::BLACK.gamma_multiply(f32::from(color.a()) / 255.0));
    let shape = |path: &'static str, turn: f32| {
        let turn = egui::emath::Rot2::from_angle(turn.to_radians());
        let place = |q: Pos2| at + turn * ((q - pos2(16.0, 16.0)) * k);
        for o in icons::path(path).iter() {
            p.add(icons::filled(o, place, color));
            p.add(egui::Shape::closed_line(o.points.iter().map(|q| place(*q)).collect(), edge));
        }
    };
    let around = |x: f32, y: f32| at + egui::emath::Rot2::from_angle(turn.to_radians()) * (vec2(x, y) * k);
    let dot = |r: f32, at: Pos2| {
        p.circle(at, r * k, color, edge);
    };
    match (d.icon, group_of(c)) {
        (Icon::Arrow, _) => shape(vehicles::ARROW, turn),
        (Icon::Dot, _) | (Icon::Type, "ground") => dot(8.0, at),
        (Icon::Type, "rotorcraft") => {
            for (a, b) in [((-12.0, -12.0), (12.0, 6.0)), ((12.0, -12.0), (-12.0, 6.0))] {
                p.line_segment([around(a.0, a.1), around(b.0, b.1)], Stroke::new(2.4 * k, color));
            }
            shape(HELI, turn);
        }
        (Icon::Type, "glider") => shape(GLIDER, turn),
        (Icon::Type, "balloon") => shape(BALLOON, 0.0),
        (Icon::Type, "uav") => {
            for (x, y) in [(-8.0, -8.0), (8.0, -8.0), (-8.0, 8.0), (8.0, 8.0)] {
                dot(5.0, around(x, y));
            }
            shape(DRONE, turn);
        }
        (Icon::Plane | Icon::Type, _) => shape(PLANE, turn),
    }
}

/// Draw the traffic; what is to be said of the one at `pointer`, and where it is.
pub fn paint(
    p: &Painter,
    rect: Rect,
    list: &[AdsbAircraft],
    vehicle: Option<&VehicleState>,
    pointer: Option<Pos2>,
    place: impl Fn(f64, f64) -> Option<(Pos2, f32)>,
) -> Option<(Pos2, String)> {
    if list.is_empty() {
        return None;
    }
    let d = DISPLAY.get();
    let u = units::of(p.ctx());
    let colors = d.colors();
    let half = ICON * d.size.clamp(*SIZES.start(), *SIZES.end()) / 2.0;
    let mut shown: Vec<(Shown<'_>, Pos2, f32)> = filter(list, vehicle, &d)
        .into_iter()
        .take(MOST)
        .filter_map(|s| {
            let (at, north) = place(s.a.lat, s.a.lon)?;
            Some((s, at, north))
        })
        .filter(|s| super::seen(rect, s.1, half + 40.0))
        .collect();
    let distance = |at: Pos2| pointer.map_or(f32::INFINITY, |m| m.distance(at));
    let near = shown.iter().enumerate().map(|(i, s)| (i, distance(s.1)));
    let hovered = near.filter(|n| n.1 <= half).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0);
    // The nearest over the others, the one pointed at over all.
    let hovered = hovered.map(|i| shown.remove(i));
    for (s, at, north) in shown.iter().rev().chain(&hovered) {
        let fade = if s.a.age > STALE_S { 0.45 } else { 1.0 };
        let color = if s.alert { colors[1] } else { colors[0] };
        icon(p, *at, &d, s.a.category, s.a.heading.unwrap_or(0.0) + *north, color.gamma_multiply(fade));
        let mut top = at.y + half + 1.0;
        for line in label(s.a, &d, &u).lines() {
            vehicles::label(p, pos2(at.x, top), line, 11.0);
            top += 14.0;
        }
    }
    hovered.map(|(s, at, _)| (at, details(&s, &u)))
}

/// The box beside an aircraft: at its left near the map's right edge.
pub fn tip(p: &Painter, rect: Rect, (at, text): &(Pos2, String)) {
    let t = theme::of(p.ctx());
    let mut job = egui::text::LayoutJob::simple(text.clone(), theme::semibold(t.font_size), t.text, f32::INFINITY);
    job.halign = egui::Align::Center;
    let g = p.layout_job(job);
    let size = g.size() + vec2(20.0, 8.0);
    let gap = ICON * DISPLAY.get().size / 2.0 + 8.0;
    let mut x = at.x + gap;
    if x + size.x > rect.right() {
        x = at.x - gap - size.x;
    }
    let y = (at.y - size.y / 2.0).min(rect.bottom() - size.y - 4.0).max(rect.top() + 4.0);
    let r = Rect::from_min_size(pos2(x.max(rect.left() + 4.0), y), size);
    p.rect(r, 8.0, t.bg_panel, Stroke::new(2.0, t.accent_dim), egui::StrokeKind::Inside);
    p.galley(pos2(r.center().x, r.top() + 4.0), g, t.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aircraft(icao: u32, lat: f64, altitude: Option<f64>) -> AdsbAircraft {
        AdsbAircraft {
            icao,
            callsign: None,
            squawk: None,
            lat,
            lon: 8.0,
            altitude,
            altitude_kind: AdsbAltitudeKind::Pressure,
            heading: Some(90.0),
            speed: None,
            vspeed: None,
            category: AdsbCategory::Light,
            simulated: false,
            age: 1.0,
            reporter: 1,
        }
    }

    #[test]
    fn choices_saved_by_the_earlier_app_are_read() {
        let saved = r##"{"show":true,"icon":"plane","size":1.5,"color":"#00ff00","label":"callsignAlt","maxRange":18520,"altFilter":"band","altMin":100,"groups":{"uav":false},"hideAfter":10}"##;
        let d: Display = serde_json::from_str(saved).unwrap();
        assert_eq!((d.icon, d.label, d.alt_filter), (Icon::Plane, Label::CallsignAlt, AltFilter::Band));
        assert_eq!((d.max_range, d.alt_min, d.alt_max, d.hide_after), (Some(18520.0), 100.0, 6096.0, 10.0));
        assert_eq!(d.colors(), [Color32::from_rgb(0, 255, 0), Color32::from_rgb(0xff, 0x20, 0x20)]);
        assert!(!d.shows("uav") && d.shows("light"));
    }

    #[test]
    fn every_kind_is_in_a_group_there_is() {
        use AdsbCategory as C;
        for c in [C::Unknown, C::Light, C::Heavy, C::Rotorcraft, C::Parachute, C::LighterThanAir, C::Uav, C::Space] {
            assert!(GROUPS.iter().any(|g| g.id == group_of(c)));
        }
    }

    #[test]
    fn filters_by_the_vehicle_and_alerts_near_it() {
        let mut v = VehicleState::new(1, 1);
        v.has_position = true;
        (v.lat, v.lon, v.alt_msl) = (47.0, 8.0, 500.0);
        let mut far = aircraft(3, 47.2, Some(5000.0));
        far.squawk = Some(7700);
        let list = [far, aircraft(1, 47.01, Some(600.0)), aircraft(2, 47.02, None), aircraft(4, 47.02, Some(3000.0))];
        let mut d = Display::default();
        let ids = |d: &Display, v| filter(&list, v, d).iter().map(|s| (s.a.icao, s.alert)).collect::<Vec<_>>();
        assert_eq!(ids(&d, Some(&v)), [(1, true), (2, true), (4, false), (3, true)]);
        d.max_range = Some(5000.0);
        d.alt_filter = AltFilter::Relative;
        assert_eq!(ids(&d, Some(&v)), [(1, true), (2, true)]);
        assert_eq!(ids(&d, None).len(), 4, "without a position nothing is left out");
        d.groups.insert("light".into(), false);
        assert!(ids(&d, Some(&v)).is_empty());
    }
}
