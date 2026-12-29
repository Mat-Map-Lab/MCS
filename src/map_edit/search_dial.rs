//! The dial round the center of the selected search (sector, expanding square): an arrow for where
//! and how fast what is searched for drifts, a grip on the ring for the first leg, and a dashed line
//! to where the drift has taken the center by the end.
//!
//! It is made for how search and rescue crews plan (sources and reasons: docs/search-patterns.md):
//! - The drift is what they work out first, so it is the arrow. The first leg goes down the drift:
//!   its grip follows the arrow until it is turned away, and does again once it is back beside it.
//! - The ring stands for the search speed, which a drift can't reach. The scale is by the
//!   cube root: real drifts are a few hundredths of the search speed and would be too short to set.
//! - It is large, and a value stays until the pointer is well on its way to the next step: with a
//!   small one the arrow was too sensitive, and pulling it longer turned it too.
//! - It keeps its size on the screen: the center can drift for kilometers, off the map.
//! - The search speed itself isn't here. The aircraft and its camera decide it, not the place.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use mcs_mission::missionfile::Survey;
use mcs_ui::tr;

use super::{Above, Hit, Space};
use crate::camera::world;
use crate::mission::geo::{LatLon, bearing_deg, destination, distance_m};
use crate::mission::survey::{SurveyPath, drift_end, drift_toward, first_leg, follow_drift, search_center, set_first_leg};
use crate::mission::survey_ui::duration;
use crate::plan::Sightings;
use crate::theme;
use crate::units::{self, Quantity};

/// Half the size a grip is caught in, points.
pub const REACH: f32 = 9.0;
/// The ring's radius, points.
const RING: f64 = 150.0;
/// The arrow's length without a drift: clear of the center's own handle, and long enough to turn.
const INNER: f64 = 36.0;
/// The first leg's grip is this far outside the ring, clear of a fast drift's arrow.
const LEG: f64 = 12.0;
/// A survey smaller than this on the screen has no dial.
const LEAST: f64 = 14.0;
/// The most that can be dragged, of the search speed: near it a search takes forever.
const MOST: f64 = 0.9;
/// The first leg follows the drift from this near, degrees.
const SNAP: f64 = 5.0;

pub struct Dial {
    id: u32,
    center: LatLon,
    alt: f64,
    /// m/s, and degrees true.
    speed: f64,
    drift: f64,
    toward: f64,
    leg: f64,
    follows: bool,
    /// Along a line, which gives the drift its direction.
    along: bool,
    /// To the area's farthest corner, and a circle's radius, m.
    size: f64,
    circle: Option<f64>,
    end: Option<End>,
    placed: Option<Placed>,
}

/// Where the center is when the search ends.
struct End {
    at: LatLon,
    alt: f64,
    m: f64,
    seconds: f64,
}

/// On the screen now.
struct Placed {
    center: Pos2,
    /// Meters for a point, and the ring's radius in points.
    scale: f64,
    ring: f64,
    circle: Vec<Pos2>,
    tail: Pos2,
    tip: Pos2,
    leg: Option<Pos2>,
}

/// Said where the arrow can't be used yet.
pub fn needs_speed() -> &'static str {
    tr!("Set the search speed first: where the drift takes the center depends on it")
}

/// Degrees between two directions.
fn apart(a: f64, b: f64) -> f64 {
    ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

/// In steps, staying at `old` until most of the way to the next one.
fn held(old: f64, to: f64, step: f64) -> f64 {
    if (to - old).abs() < 0.8 * step { old } else { stepped(to, step) }
}

fn stepped(v: f64, step: f64) -> f64 {
    // Not 0.30000000000000004.
    ((v / step).round() * step * 1e6).round() / 1e6
}

impl Dial {
    /// None: not a search.
    pub fn new(v: &Survey, path: &SurveyPath, ground: &dyn Fn(LatLon) -> f64) -> Option<Self> {
        let s = &v.settings;
        let [lat, lon] = search_center(v)?;
        let center = (lat, lon);
        let end = drift_end(v, path).map(|(p, seconds)| End {
            at: (p[0], p[1]),
            alt: ground((p[0], p[1])),
            m: s.drift_speed * seconds,
            seconds,
        });
        Some(Self {
            id: v.id,
            center,
            alt: ground(center),
            speed: s.speed,
            drift: s.drift_speed,
            toward: drift_toward(v),
            leg: first_leg(v),
            follows: s.angle_follows_drift && s.drift_speed > 0.0,
            along: v.line.is_some(),
            size: v.area.iter().map(|p| distance_m(center, (p[0], p[1]))).fold(0.0, f64::max),
            circle: v.circle.filter(|_| v.line.is_none()).map(|c| c.radius),
            end,
            placed: None,
        })
    }

    /// The height it lies at, for what is dragged on it.
    pub fn above(&self) -> Above {
        Above::Sea(self.alt)
    }

    pub fn has_speed(&self) -> bool {
        self.speed > 0.0
    }

    pub fn place(&mut self, space: &Space<'_>) {
        self.placed = self.placed_in(space);
    }

    fn placed_in(&self, space: &Space<'_>) -> Option<Placed> {
        let seen = |bearing: f64, m: f64| {
            let p = destination(self.center, bearing, m);
            (space.screen)(world(p.0, p.1), self.alt)
        };
        let center = (space.screen)(world(self.center.0, self.center.1), self.alt)?;
        // How many meters the ring is: from a first guess to what is seen (in perspective, the widest).
        let mut m = 1000.0;
        for _ in 0..5 {
            let far = [0.0, 90.0, 180.0, 270.0].map(|b| seen(b, m).map(|p| f64::from(p.distance(center))));
            m = match far.into_iter().collect::<Option<Vec<f64>>>() {
                Some(all) => m * RING / all.into_iter().fold(0.1, f64::max),
                // Behind the eye.
                None => m / 8.0,
            };
        }
        let scale = m / RING;
        if !scale.is_finite() || scale <= 0.0 || self.size / scale < LEAST {
            return None;
        }
        // Not where a circle's own handle is.
        let circle = self.circle.map(|r| r / scale).filter(|r| (r - RING - LEG / 2.0).abs() < 26.0);
        let ring = circle.map_or(RING, |r| r + 20.0);
        let at = |bearing: f64, points: f64| seen(bearing, points * scale);
        Some(Placed {
            center,
            scale,
            ring,
            circle: (0..=48).filter_map(|k| at(f64::from(k) * 7.5, ring)).collect(),
            tail: at(self.toward, INNER / 2.0)?,
            tip: at(self.toward, INNER + self.share() * (ring - INNER))?,
            leg: at(self.leg, ring + LEG),
        })
    }

    /// How far out the arrow goes, 0 to 1.
    fn share(&self) -> f64 {
        if self.has_speed() {
            (self.drift / self.speed).clamp(0.0, 1.0).cbrt()
        } else {
            0.0
        }
    }

    /// What can be taken hold of, and where.
    pub fn grips(&self) -> impl Iterator<Item = (Hit, Pos2)> + '_ {
        let p = self.placed.as_ref();
        let leg = p.and_then(|p| Some((Hit::FirstLeg(self.id), p.leg?)));
        p.map(|p| (Hit::Drift(self.id), p.tip)).into_iter().chain(leg)
    }

    pub fn hint(&self, hit: Hit) -> Option<&'static str> {
        match hit {
            Hit::Drift(_) if !self.has_speed() => Some(needs_speed()),
            Hit::Drift(_) if self.along => Some(tr!(
                "Drift along the line: the farther you drag it from the center, the faster (Ctrl: finer steps)"
            )),
            Hit::Drift(_) => Some(tr!(
                "Drift: drag it to where it goes; the farther from the center, the faster (Ctrl: finer steps)"
            )),
            Hit::FirstLeg(_) if self.drift > 0.0 => Some(tr!(
                "First leg: drag it round to turn the pattern (Ctrl: finer steps). Beside the drift arrow it follows the drift"
            )),
            Hit::FirstLeg(_) => Some(tr!("First leg: drag it round to turn the pattern (Ctrl: finer steps)")),
            _ => None,
        }
    }

    /// The arrow's tip dragged to a place. `fine`: in finer steps.
    pub fn pull_drift(&self, v: &mut Survey, to: LatLon, fine: bool) {
        let Some(p) = self.placed.as_ref().filter(|_| self.has_speed()) else { return };
        let (bearing, mut points) = (bearing_deg(self.center, to), distance_m(self.center, to) / p.scale);
        if self.along {
            points *= (bearing - self.toward).to_radians().cos();
        }
        let share = ((points - INNER) / (p.ring - INNER)).clamp(0.0, 1.0);
        let u = units::saved();
        let step = if fine { 0.01 } else { 0.1 };
        let most = MOST * self.speed;
        let shown = |si: f64| u.convert(Quantity::Speed, si);
        let to = held(shown(v.settings.drift_speed), shown((share.powi(3) * self.speed).min(most)), step);
        v.settings.drift_speed = if share > 0.0 { u.to_si(Quantity::Speed, to).min(most) } else { 0.0 };
        // Pulled into the center it stops, and keeps its direction.
        if share > 0.0 && !self.along {
            let old = v.settings.drift_dir;
            // The short way round, past north too.
            let to = old + (bearing - old + 540.0).rem_euclid(360.0) - 180.0;
            v.settings.drift_dir = held(old, to, if fine { 1.0 } else { 5.0 }).rem_euclid(360.0);
        }
    }

    /// The first leg's grip dragged to a place.
    pub fn turn_first_leg(&self, v: &mut Survey, to: LatLon, fine: bool) {
        if distance_m(self.center, to) < 1e-3 {
            return;
        }
        let bearing = bearing_deg(self.center, to);
        let beside = v.settings.drift_speed > 0.0 && apart(bearing, self.toward) <= SNAP;
        if beside && !fine {
            follow_drift(v, true);
        } else {
            set_first_leg(v, stepped(bearing, if fine { 0.1 } else { 1.0 }));
        }
    }

    /// `held`: what is dragged now.
    pub fn paint(&self, painter: &Painter, space: &Space<'_>, held: Option<Hit>) {
        let t = theme::of(painter.ctx());
        let units = units::of(painter.ctx());
        let dark = Color32::from_black_alpha(170);
        if let Some(e) = &self.end
            && let Some((a, b)) = (space.screen)(world(self.center.0, self.center.1), self.alt).zip((space.screen)(world(e.at.0, e.at.1), e.alt))
        {
            // Only what is on the screen: zoomed in, it is long.
            if let Some(line) = within([a, b], painter.clip_rect().expand(20.0)) {
                painter.extend(Shape::dashed_line(&line, Stroke::new(3.5, dark), 6.0, 5.0));
                painter.extend(Shape::dashed_line(&line, Stroke::new(1.5, t.survey), 6.0, 5.0));
            }
            painter.circle(b, 5.0, dark, Stroke::new(2.0, t.survey));
            // Near the center it would hide the arrow; the survey's settings show the same.
            if self.placed.as_ref().is_none_or(|p| f64::from(p.center.distance(b)) > p.ring + 2.0 * LEG) {
                let text = format!("{} · {}", units.format(Quantity::Dist, e.m, 0), duration(e.seconds));
                label(painter, b + vec2(0.0, 18.0), text);
            }
        }
        let Some(p) = &self.placed else { return };
        let ring = t.survey.gamma_multiply(if held.is_some() { 0.9 } else { 0.5 });
        painter.add(Shape::line(p.circle.clone(), Stroke::new(1.0, ring)));
        if let Some(leg) = p.leg {
            let out = (leg - p.center).normalized();
            painter.line_segment([p.center + out * INNER as f32, leg], Stroke::new(1.0, ring));
            // Filled while it follows the drift.
            let fill = if self.follows { t.survey } else { Color32::from_black_alpha(220) };
            painter.circle(leg, 6.0, fill, Stroke::new(2.0, if self.follows { Color32::WHITE } else { t.survey }));
            if held == Some(Hit::FirstLeg(self.id)) {
                label(painter, leg + out * 24.0, format!("{:.0}°", self.leg.rem_euclid(360.0)));
            }
        }
        let color = if self.has_speed() { t.survey } else { t.survey.gamma_multiply(0.45) };
        let way = (p.tip - p.tail).normalized();
        let side = way.rot90();
        let neck = p.tip - way * 9.0;
        let head = |grow: f32| {
            vec![
                p.tip + way * grow,
                neck - way * grow + side * (7.0 + grow),
                neck - way * grow - side * (7.0 + grow),
            ]
        };
        painter.line_segment([p.tail, neck], Stroke::new(6.5, dark));
        painter.add(Shape::convex_polygon(head(2.0), dark, Stroke::NONE));
        painter.line_segment([p.tail, neck], Stroke::new(3.5, color));
        painter.add(Shape::convex_polygon(head(0.0), color, Stroke::NONE));
        if self.drift > 0.0 {
            let base = if (self.drift * 10.0).fract().abs() < 1e-6 { 1 } else { 2 };
            let mut text = units.format(Quantity::Speed, self.drift, base);
            if !self.along {
                text = format!("{text} → {:03.0}°", self.toward.rem_euclid(360.0));
            }
            label(painter, p.tip + beside(way), text);
        }
    }
}

/// Where what is searched for was seen, and seen again.
pub fn paint_sightings(painter: &Painter, s: &Sightings, screen: impl Fn(LatLon) -> Option<Pos2>) {
    let color = theme::of(painter.ctx()).survey;
    let places = s.places.map(|p| p.and_then(&screen));
    if let [Some(a), Some(b)] = places
        && let Some(line) = within([a, b], painter.clip_rect().expand(20.0))
    {
        painter.line_segment(line, Stroke::new(4.0, Color32::from_black_alpha(170)));
        painter.line_segment(line, Stroke::new(2.0, color));
    }
    for (n, p) in places.into_iter().enumerate().filter_map(|(i, p)| Some((i + 1, p?))) {
        painter.circle(p, 9.0, Color32::from_black_alpha(220), Stroke::new(2.0, color));
        painter.text(p, Align2::CENTER_CENTER, n.to_string(), theme::bold(12.0), color);
    }
}

/// Where what is searched for was last seen, and a dashed line to where it will be when the search starts.
pub fn paint_last_seen(painter: &Painter, seen: LatLon, datum: Option<LatLon>, screen: impl Fn(LatLon) -> Option<Pos2>) {
    let color = theme::of(painter.ctx()).survey;
    let dark = Color32::from_black_alpha(220);
    let (from, to) = (screen(seen), datum.and_then(&screen));
    if let Some((a, b)) = from.zip(to)
        && let Some(line) = within([a, b], painter.clip_rect().expand(20.0))
    {
        painter.extend(Shape::dashed_line(&line, Stroke::new(4.0, dark), 8.0, 5.0));
        painter.extend(Shape::dashed_line(&line, Stroke::new(2.0, color), 8.0, 5.0));
    }
    if let Some(p) = from {
        painter.circle(p, 7.0, dark, Stroke::new(2.0, color));
        painter.circle_filled(p, 2.5, color);
    }
    if let Some(p) = to {
        // Where the center goes: a cross in a ring.
        painter.circle(p, 11.0, dark, Stroke::new(2.0, color));
        for d in [vec2(16.0, 0.0), vec2(0.0, 16.0)] {
            painter.line_segment([p - d, p + d], Stroke::new(2.0, color));
        }
    }
}

/// From an arrow's tip to its label: under it, or over it where it points down.
fn beside(way: Vec2) -> Vec2 {
    vec2(0.0, if way.y > 0.5 { 20.0 } else { -20.0 })
}

fn label(painter: &Painter, center: Pos2, text: String) {
    let t = theme::of(painter.ctx());
    let text = painter.layout_no_wrap(text, theme::bold(12.0), t.text);
    let r = Rect::from_center_size(center, text.size() + vec2(10.0, 4.0));
    painter.rect(r, 3.0, t.bg_panel, Stroke::new(1.0, t.border), StrokeKind::Inside);
    painter.galley(r.min + vec2(5.0, 2.0), text, t.text);
}

/// The part of a line inside a box.
fn within([a, b]: [Pos2; 2], r: Rect) -> Option<[Pos2; 2]> {
    let d = b - a;
    let (mut from, mut to) = (0.0_f32, 1.0_f32);
    for (at, step, least, most) in [(a.x, d.x, r.left(), r.right()), (a.y, d.y, r.top(), r.bottom())] {
        if step.abs() < 1e-6 {
            if at < least || at > most {
                return None;
            }
            continue;
        }
        let (s, e) = ((least - at) / step, (most - at) / step);
        (from, to) = (from.max(s.min(e)), to.min(s.max(e)));
    }
    let on = |k: f32| pos2(a.x + d.x * k, a.y + d.y * k);
    (from < to).then(|| [on(from), on(to)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::survey::path_for;
    use crate::mission::survey_rows::new_circle_survey;

    const CENTER: LatLon = (41.8586, -87.6075);

    /// A point for a meter, the center at 0, 0.
    fn on_map(p: LatLon) -> Pos2 {
        let (m, b) = (distance_m(CENTER, p), bearing_deg(CENTER, p).to_radians());
        pos2((m * b.sin()) as f32, (-m * b.cos()) as f32)
    }

    fn dial(v: &Survey) -> Dial {
        let mut d = Dial::new(v, &path_for(v, None), &|_| 0.0).unwrap();
        let screen = |w: [f64; 2], _: f64| Some(on_map(crate::camera::lat_lon(w)));
        d.place(&Space {
            rect: Rect::EVERYTHING,
            screen: &screen,
            ground: &|_| None,
            raised: None,
        });
        d
    }

    fn search() -> Survey {
        let mut v = new_circle_survey(&[], [CENTER.0, CENTER.1], 100.0, 3);
        v.settings.speed = 10.0;
        v
    }

    fn tip(d: &Dial) -> Pos2 {
        d.grips().next().unwrap().1
    }

    #[test]
    fn the_arrow_sets_the_drift_and_the_first_leg_follows() {
        let mut v = search();
        dial(&v).pull_drift(&mut v, destination(CENTER, 92.0, 89.0), false);
        assert_eq!((v.settings.drift_dir, first_leg(&v)), (90.0, 90.0));
        // Not half of the way out: about a tenth of the search speed.
        assert!((0.8..=1.2).contains(&v.settings.drift_speed), "{}", v.settings.drift_speed);
        // The tip is drawn where it was let go.
        assert!(tip(&dial(&v)).distance(pos2(89.0, 0.0)) < 4.0);
        // Never as fast as the search, however far it is pulled.
        dial(&v).pull_drift(&mut v, destination(CENTER, 180.0, 5000.0), false);
        assert_eq!((v.settings.drift_speed, v.settings.drift_dir), (9.0, 180.0));
        assert!(path_for(&v, None).problem.is_none());
        // In the center it stops.
        dial(&v).pull_drift(&mut v, destination(CENTER, 10.0, 5.0), false);
        assert_eq!((v.settings.drift_speed, v.settings.drift_dir), (0.0, 180.0));
        assert!(dial(&v).end.is_none());
    }

    #[test]
    fn a_slow_drift_can_be_set() {
        let mut v = search();
        for (m, least, most) in [(61.0, 0.05, 0.15), (72.0, 0.25, 0.4)] {
            dial(&v).pull_drift(&mut v, destination(CENTER, 0.0, m), false);
            assert!((least..=most).contains(&v.settings.drift_speed), "{m}: {}", v.settings.drift_speed);
        }
    }

    /// Pulled longer by a hand that isn't quite steady, the arrow doesn't turn, and the other way round.
    #[test]
    fn one_value_stays_while_the_other_is_dragged() {
        let mut v = search();
        (v.settings.drift_speed, v.settings.drift_dir) = (0.5, 358.0);
        let at = f64::from(tip(&dial(&v)).distance(Pos2::ZERO));
        dial(&v).pull_drift(&mut v, destination(CENTER, 1.0, at + 30.0), false);
        assert!(v.settings.drift_dir == 358.0 && v.settings.drift_speed > 1.0);
        v.settings.drift_speed = 0.5;
        dial(&v).pull_drift(&mut v, destination(CENTER, 40.0, at + 1.5), false);
        assert_eq!((v.settings.drift_speed, v.settings.drift_dir), (0.5, 40.0));
    }

    #[test]
    fn the_first_leg_is_turned_away_and_back() {
        let mut v = search();
        (v.settings.drift_speed, v.settings.drift_dir) = (0.5, 90.0);
        dial(&v).turn_first_leg(&mut v, destination(CENTER, 117.8, 100.0), false);
        assert_eq!((first_leg(&v), v.settings.angle_follows_drift), (118.0, false));
        dial(&v).turn_first_leg(&mut v, destination(CENTER, 93.0, 100.0), true);
        assert!(!v.settings.angle_follows_drift, "in fine steps it can be close by");
        dial(&v).turn_first_leg(&mut v, destination(CENTER, 87.0, 100.0), false);
        assert_eq!((first_leg(&v), v.settings.angle_follows_drift), (90.0, true));
    }

    #[test]
    fn nothing_moves_without_a_search_speed() {
        let mut v = search();
        v.settings.speed = 0.0;
        let before = v.clone();
        let d = dial(&v);
        d.pull_drift(&mut v, destination(CENTER, 90.0, 80.0), false);
        assert_eq!(v, before);
        assert_eq!(d.hint(Hit::Drift(v.id)), Some(needs_speed()));
    }

    #[test]
    fn a_line_is_cut_to_the_screen() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        assert_eq!(within([pos2(50.0, 50.0), pos2(1e6, 50.0)], r), Some([pos2(50.0, 50.0), pos2(100.0, 50.0)]));
        assert_eq!(within([pos2(-50.0, -10.0), pos2(500.0, -10.0)], r), None);
    }
}
