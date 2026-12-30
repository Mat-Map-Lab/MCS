//! The plan on the map, all but its numbered markers and their editing (`crate::map_edit`): the
//! path and what goes along it, the geofence, rally points, survey areas, map overlays, ground
//! stations and the marks where the path comes near the ground. As the app's src/panels/map/
//! missionOverlay.ts, fenceOverlay.ts, surveyOverlay.ts, overlayLayer.ts, gcsOverlay.ts and
//! groundMarks.ts. Lines go to the GPU, made again only when what they show changes; the rest is
//! painted by egui.

pub mod lists;
mod paint;
mod shapes;
mod sight;

use mcs_ui::tr;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{Color32, Rect};
use mcs_mission::MissionKind;
use mcs_mission::kml::{AltitudeMode, Shape};
use mcs_mission::missionfile::{LockAttr, Survey};

use self::lists::Emphasis;
use self::paint::{Dot, Fill, Hit, Label, Loiter, Mark, Pin, PinKind, Tight};
use self::shapes::{At, Dash, GAP, Pen, at, dashed, dashed_circle, fence_shapes, finer, finite, per_meter, placed, ring, simpler};
pub use self::shapes::{on_globe, triangles};
pub use self::sight::Sight;
use crate::camera::{TILE_PX, world, world_past};
use crate::gpu::MapGpu;
use crate::heights::Heights;
use crate::map_edit::toward;
use crate::map_ui::measure::distance_text;
use crate::map_world::Track;
use crate::mission::analysis::Analysis;
use crate::mission::expected_path::{ExpectedPath, TightLoiter};
use crate::mission::flown_path::flown_path;
use crate::mission::geo::{LatLon, along_line, bearing_deg, distance_m, great_circle_path};
use crate::mission::ground_check::{GroundCheckResult, Level};
use crate::mission::jumps::leg_points;
use crate::mission::leg_lines::leg_lines;
use crate::mission::leg_path::Autopilot;
use crate::mission::los::Found;
use crate::mission::radii::{LoiterDirection, RadiusKind, circle_ring};
use crate::mission::runway;
use crate::mission::runway_ui::DIMS;
use crate::mission::spline::continuous;
use crate::mission::survey::survey_handles;
use crate::mission::survey_rows::{block_start, path_of};
use crate::mission::terrain_legs::{LegEnd, Sample, flown_profile};
use crate::plan::{ABSOLUTE, Element, PathPoint, Plan, TERRAIN, Uid};
use crate::theme::{self, Theme};
use crate::units::{self, Quantity, Units};

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The two missions' colors, the same in every theme: a plan being changed never passes for what
/// the vehicle flies.
pub const VEHICLE: Color32 = rgb(0xffe14d);
pub const PLAN: Color32 = rgb(0x36e2e2);
/// DO_JUMPs, loiter exits, the return.
const JUMP: Color32 = rgb(0xff9f43);
const ACCEPT: Color32 = rgb(0x7fd0ff);
/// Waypoints' lines down to the ground: the markers' yellow.
const STALK: Color32 = rgb(0xffe14d);
/// 3D: points of the path closer (m) to it than this are left out.
const FLOWN_OFF_M: f64 = 0.2;
/// The expected path: map data, the same in every theme.
pub const EXPECTED: Color32 = rgb(0xd933bf);
/// The leg comparison's lines: map data as well.
pub const LINE_PLANE: Color32 = rgb(0x7ddc3c);
pub const LINE_COPTER: Color32 = rgb(0xff7a3c);
pub const LINE_RHUMB: Color32 = Color32::WHITE;
pub const LINE_SHORTEST: Color32 = rgb(0x3c8cff);
const LOCK: Color32 = rgb(0xc084fc);
pub(crate) const INCLUSION: Color32 = rgb(0x3ddc84);
pub(crate) const EXCLUSION: Color32 = rgb(0xff453a);
/// How much wider a line's dark outline is than the line.
const CASING: f32 = 3.0;

/// The dark outline that keeps a line seen on light and dark imagery alike.
fn casing(opacity: f32) -> Color32 {
    Color32::BLACK.gamma_multiply(0.85 * opacity)
}

/// 3D: lines on the ground run this much (m) over it, or its coarser pieces would cover them.
const LIFT: f32 = 3.0;
/// 3D: a line on the ground has a point this often (m), but at most so many between two corners.
const DRAPE_M: f64 = 40.0;
const DRAPE_MOST: f64 = 200.0;
/// Corners of a circle: within a tenth of a pixel of round while it is 10,000 of them wide.
const ROUND: usize = 720;
/// Those of its filled area, painted anew in every frame: its edge lies under the line. In 3D
/// they are cut finer over the ground.
const ROUND_AREA: usize = 144;
const ROUND_ON_GROUND: usize = 72;
/// Dashes all the radius circles together may have.
const CIRCLE_DASHES: usize = 100_000;

/// What to draw of the plan (the layer switches).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Show {
    pub mission: bool,
    pub fence: bool,
    pub rally: bool,
    pub surveys: bool,
    pub overlays: bool,
    pub gcs: bool,
    pub runways: bool,
    /// Where the mission comes near the ground.
    pub marks: bool,
    /// The waypoints' markers, with their lines to the ground in 3D.
    pub waypoints: bool,
    /// What the aircraft is expected to fly of the mission, whether that is shown or not.
    pub expected: bool,
    /// The path in the colors of Antenna LOS.
    pub los: bool,
    /// Long legs as ArduPilot flies them.
    pub leg_lines: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self {
            mission: true,
            fence: true,
            rally: true,
            surveys: true,
            overlays: true,
            gcs: true,
            runways: true,
            marks: true,
            waypoints: true,
            expected: false,
            los: false,
            leg_lines: false,
        }
    }
}

/// What is made again together. In the order drawn.
#[derive(Clone, Copy)]
enum P {
    Overlays,
    Fence,
    Survey,
    Radii,
    Lit,
    Locked,
    /// The leg comparison: under the mission's line.
    LegLines,
    Path,
    Extra,
    Expected,
    Runways,
    /// What Antenna LOS finds blocked of the path: over all other lines (`PlanLayer::blocked`).
    Blocked,
    /// No lines of their own: the path's points; tags and marks.
    Geometry,
    Pins,
    Marks,
}
const PARTS: usize = P::Marks as usize + 1;

#[derive(Default)]
struct Part {
    of: Option<u64>,
    tracks: Vec<Track>,
    /// 3D: the ground it was made over (world point, height; NaN: not known then).
    ground: Vec<([f64; 2], f32)>,
    /// That has changed; made again, but not before `rest`.
    stale: bool,
    rest: Option<Instant>,
}

/// The ground under a part being made; remembers what it said. None in 2D.
struct Floor<'a> {
    heights: Option<&'a Heights>,
    seen: RefCell<Vec<([f64; 2], f32)>>,
}

impl Floor<'_> {
    fn at(&self, lat: f64, lon: f64) -> Option<f64> {
        let w = world(lat, lon);
        if !w[0].is_finite() || !w[1].is_finite() {
            return None;
        }
        let h = self.heights?.ground(w);
        self.seen.borrow_mut().push((w, h.unwrap_or(f32::NAN)));
        h.map(f64::from)
    }

    /// Just over the ground.
    fn over(&self, p: LatLon) -> f32 {
        self.at(p.0, p.1).map_or(0.0, |h| h as f32 + LIFT)
    }

    /// A line on the ground: in 3D with points close enough to follow it.
    fn drape(&self, line: &[LatLon]) -> Vec<At> {
        if self.heights.is_none() {
            return line.iter().map(|p| at(*p, 0.0)).collect();
        }
        denser(line).into_iter().map(|p| at(p, self.over(p))).collect()
    }
}

/// `line` with points between, for following the ground.
fn denser(line: &[LatLon]) -> Vec<LatLon> {
    let mut out: Vec<LatLon> = line.first().copied().into_iter().collect();
    for &[a, b] in line.array_windows() {
        let n = (distance_m(a, b) / DRAPE_M).ceil().clamp(1.0, DRAPE_MOST) as usize;
        out.extend((1..n).map(|k| {
            let t = k as f64 / n as f64;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        }));
        out.push(b);
    }
    out
}

/// What a frame's drawing is for.
struct Now<'a> {
    gpu: &'a MapGpu,
    plan: &'a Plan,
    a: &'a Analysis,
    on_vehicle: bool,
    heights: Option<&'a Heights>,
    /// World units per screen point, at the zoom level lines' dashes are cut for.
    px: f64,
    /// The same where the map is drawn largest: a globe seen from near a pole is far larger elsewhere.
    least_px: f64,
    theme: Theme,
    units: Units,
}

pub struct PlanLayer {
    pub show: Show,
    /// How strongly the mission, the fence and the rally points are drawn (`lists::Lists::of`).
    pub emphasis: [Emphasis; 3],
    /// Draw the fence's and surveys' corners, the return point and the rally points here.
    pub handles: bool,
    parts: [Part; PARTS],
    three_d: bool,
    on_vehicle: bool,
    /// The path's points; the part of them that is the leg to each row.
    path: Vec<At>,
    legs: HashMap<usize, Range<usize>>,
    /// Jumps, tangents and the return, by the row they belong to.
    extra: Vec<(usize, Vec<At>)>,
    /// 3D: the altitude of each of the analysis's circles; NaN: part of the path.
    circle_alts: Vec<f32>,
    /// Goes up when the path is made again.
    geometry: u64,
    curved: bool,
    /// A survey not in the mission, or being dragged, is shown by its path, in dashes.
    preview: bool,
    labels: Vec<Label>,
    loiters: Vec<Loiter>,
    fence_fills: Vec<Fill>,
    survey_fills: Vec<Fill>,
    dots: Vec<Dot>,
    fence_pins: Vec<Pin>,
    survey_pins: Vec<Pin>,
    pins: Vec<Pin>,
    runway_pins: Vec<Pin>,
    /// The lines a click finds an element by: the overlays', the runways'.
    element_lines: [Vec<(Element, Vec<At>)>; 2],
    /// Where a held waypoint's distance to its runway is written: its number, m.
    distances: Vec<(At, usize, f64)>,
    /// The loiters too tight for the aircraft.
    tight: Vec<Tight>,
    /// How far long legs get from the mission's line.
    gaps: Vec<Tight>,
    expected_of: Option<Arc<ExpectedPath>>,
    los_of: Option<Arc<Found>>,
    marks: Vec<Mark>,
    marks_of: Option<Arc<GroundCheckResult>>,
    /// The next piece of ground to look at again.
    look: usize,
    /// Pixels per point, the theme and the units, as last painted with.
    seen: Cell<(f32, Theme, Units)>,
    /// What the last frame drew that has a hover text.
    hits: RefCell<Vec<(Rect, Hit)>>,
    scratch: RefCell<paint::Scratch>,
}

impl Default for PlanLayer {
    fn default() -> Self {
        Self {
            show: Show::default(),
            emphasis: [Emphasis::Normal; 3],
            handles: true,
            parts: Default::default(),
            three_d: false,
            on_vehicle: false,
            path: Vec::new(),
            legs: HashMap::new(),
            extra: Vec::new(),
            circle_alts: Vec::new(),
            geometry: 0,
            curved: false,
            preview: false,
            labels: Vec::new(),
            loiters: Vec::new(),
            fence_fills: Vec::new(),
            survey_fills: Vec::new(),
            dots: Vec::new(),
            fence_pins: Vec::new(),
            survey_pins: Vec::new(),
            pins: Vec::new(),
            runway_pins: Vec::new(),
            element_lines: Default::default(),
            distances: Vec::new(),
            tight: Vec::new(),
            gaps: Vec::new(),
            expected_of: None,
            los_of: None,
            marks: Vec::new(),
            marks_of: None,
            look: 0,
            seen: Cell::new((1.0, theme::DEFAULT, units::METRIC)),
            hits: RefCell::default(),
            scratch: RefCell::default(),
        }
    }
}

fn key(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

fn track(gpu: &MapGpu, color: Color32, width: f32, points: &[At]) -> Option<Track> {
    if points.iter().filter(|p| finite(p)).count() < 2 {
        return None;
    }
    let mut t = Track::new(color, width);
    t.append(gpu, points);
    Some(t)
}

/// The dash of a line `width` wide whose pattern runs `on` to `off` of `period` widths of `unit`:
/// the GPU rounds a line's ends outward by half its width.
fn dash(px: f64, unit: f32, [on, off, period]: [f32; 3], width: f32) -> Dash {
    let round = width / 2.0;
    let from = on * unit + round;
    Dash {
        from: f64::from(from) * px,
        to: f64::from((off * unit - round).max(from + 0.1)) * px,
        period: f64::from(period * unit) * px,
        cap: f64::from(round) * px,
    }
}

/// "#rrggbb" of the file; white if it is something else.
fn css(color: &str) -> Color32 {
    theme::from_hex(color).unwrap_or(Color32::WHITE)
}

impl PlanLayer {
    /// Take what changed. `a`: worked out from this `plan`. `zoom`: the camera's, and where it
    /// draws the map largest (3D: about the same view's in 2D). `heights`: in 3D. True: the ground is still settling, call again soon.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(&mut self, gpu: &MapGpu, plan: &Plan, a: &Analysis, on_vehicle: bool, [zoom, most_zoom]: [f64; 2], heights: Option<&Heights>) -> bool {
        self.three_d = heights.is_some();
        self.on_vehicle = on_vehicle;
        let (ppp, theme, units) = self.seen.get();
        // Dashes are cut again every half zoom level, not in every frame of zooming.
        let [level, finest] = [zoom, most_zoom].map(|z| (z * 2.0).round());
        let px = |level: f64| f64::from(ppp) / (TILE_PX * (level / 2.0).exp2());
        let now = Now {
            gpu,
            plan,
            a,
            on_vehicle,
            heights,
            px: px(level),
            least_px: px(finest),
            theme,
            units,
        };
        if let Some(h) = heights {
            self.look_at_ground(h);
        }
        let zoomed = (level as i64, finest as i64, ppp.to_bits());
        let all = (on_vehicle, self.three_d, self.show, self.handles);
        let [mission, fence, rally] = plan.revisions();
        let of = |on: bool, z: (i64, i64, u32)| if on { z } else { (0, 0, 0) };
        let picked = |k: MissionKind| if self.handles { key(plan.doc(k).selected()) } else { 0 };
        let quiet = self.emphasis.map(|e| e == Emphasis::Quiet);

        let overlays = plan
            .overlays()
            .iter()
            .map(|o| (o.id, o.visible, &o.color, o.shapes.as_ptr() as usize, o.shapes.len()));
        let overlays = key(overlays.collect::<Vec<_>>());
        let fence_key = key((all, fence, self.emphasis[1], picked(MissionKind::Fence), of(quiet[1], zoomed)));
        let pins = key((all, rally, plan.revision, picked(MissionKind::Rally)));
        self.part(P::Overlays, key((all, overlays, plan.overlays_revision())), &now, Self::overlays);
        self.part(P::Fence, fence_key, &now, Self::fence);
        self.part(P::Pins, pins, &now, Self::rally_and_stations);
        self.part(P::Geometry, key((all, a.revision, mission, rally)), &now, Self::geometry);

        let anchor = plan.doc(MissionKind::Mission).anchor;
        let z = of(self.preview, zoomed);
        let survey = key((all, mission, plan.survey(), plan.draft_revision(), anchor, theme.survey, z, self.preview));
        self.part(P::Survey, survey, &now, Self::surveys);

        let g = (all, self.geometry);
        self.part(P::Radii, key((g, self.emphasis[0], zoomed)), &now, Self::radii);
        let z = of(self.curved, zoomed);
        self.part(P::Lit, key((g, &plan.lit_legs, theme.accent, theme.text_muted, z)), &now, Self::lit);
        self.part(P::Locked, key((g, z)), &now, Self::locked);
        let dist = units.format(Quantity::Dist, 1000.0, 1);
        self.part(P::LegLines, key((g, plan.family, plan.autopilot, dist)), &now, Self::leg_lines);
        let mut asked = self.show.los && a.los.want();
        let found = a.los.found().filter(|_| self.show.los);
        if self.los_of.as_ref().map(Arc::as_ptr) != found.map(Arc::as_ptr) {
            self.los_of = found.cloned();
            self.make_again(P::Path);
            self.make_again(P::Blocked);
        }
        let path = key((g, self.emphasis[0], of(quiet[0], zoomed), theme.los_overlap));
        self.part(P::Path, path, &now, Self::path);
        self.part(P::Blocked, key(g), &now, Self::blocked_path);
        self.part(P::Extra, key((g, of(!a.extra.is_empty(), zoomed))), &now, Self::extra);

        // Not worked out before a map asks for it.
        asked |= self.show.expected && a.expected.want();
        let expected = a.expected.latest().filter(|_| self.show.expected);
        if self.expected_of.as_ref().map(Arc::as_ptr) != expected.as_ref().map(Arc::as_ptr) {
            self.expected_of = expected;
            self.make_again(P::Expected);
        }
        let in_units = [Quantity::Dist, Quantity::Speed].map(|q| units.format(q, 1000.0, 1));
        self.part(P::Expected, key((self.three_d, in_units)), &now, Self::expected);

        let drawing = plan.runway_drawing().map(|p| (p.0.to_bits(), p.1.to_bits()));
        let z = of(!plan.runways().is_empty(), zoomed);
        self.part(P::Runways, key((all, mission, drawing, DIMS.get(), z)), &now, Self::runways);

        let ground = a.ground();
        if !self.marks_of.as_ref().is_some_and(|m| Arc::ptr_eq(m, &ground)) {
            self.marks_of = Some(ground);
            self.make_again(P::Marks);
        }
        self.part(P::Marks, key((all, mission)), &now, Self::marks);
        asked || self.parts.iter().any(|p| p.stale)
    }

    fn make_again(&mut self, p: P) {
        if let Some(part) = self.parts.get_mut(p as usize) {
            part.of = None;
        }
    }

    /// Make a part again if it isn't `of` this.
    fn part(&mut self, p: P, of: u64, now: &Now, make: fn(&mut Self, &Now, &Floor) -> Vec<Track>) {
        let Some(part) = self.parts.get(p as usize) else { return };
        let start = Instant::now();
        if part.of == Some(of) && !(part.stale && part.rest.is_none_or(|t| t <= start)) {
            return;
        }
        let floor = Floor {
            heights: now.heights,
            seen: RefCell::default(),
        };
        let tracks = make(self, now, &floor);
        // While the ground loads it changes in every frame: no more than a tenth of the time.
        let rest = (start.elapsed() * 10).max(Duration::from_millis(250));
        if let Some(part) = self.parts.get_mut(p as usize) {
            *part = Part {
                of: Some(of),
                tracks,
                ground: floor.seen.into_inner(),
                stale: false,
                rest: now.heights.is_some().then(|| start + rest),
            };
        }
    }

    /// Whether the ground is still as the parts were made over it: a few points in each frame.
    fn look_at_ground(&mut self, heights: &Heights) {
        const EACH: usize = 400;
        let all: usize = self.parts.iter().map(|p| p.ground.len()).sum();
        if self.look >= all {
            self.look = 0;
        }
        let (mut skip, mut left) = (self.look, EACH);
        self.look += EACH;
        for p in &mut self.parts {
            let n = p.ground.len();
            let from = skip.min(n);
            skip -= from;
            let count = left.min(n - from);
            left -= count;
            p.stale |= p.ground.iter().skip(from).take(count).any(|(w, was)| {
                let h = heights.ground(*w).unwrap_or(f32::NAN);
                h.is_nan() != was.is_nan() || (h - was).abs() > 1.0
            });
        }
    }

    /// The lines, in the order to draw them; all but `blocked`.
    pub fn tracks(&self) -> impl Iterator<Item = &Track> {
        let parts = self.parts.iter().enumerate().filter(|(i, _)| *i != P::Blocked as usize);
        parts.flat_map(|(_, p)| &p.tracks)
    }

    /// What Antenna LOS finds blocked: to be drawn after every other line of the map.
    pub fn blocked(&self) -> impl Iterator<Item = &Track> {
        self.parts.get(P::Blocked as usize).into_iter().flat_map(|p| &p.tracks)
    }

    pub fn tracks_mut(&mut self) -> impl Iterator<Item = &mut Track> {
        self.parts.iter_mut().flat_map(|p| &mut p.tracks)
    }

    fn color(&self) -> Color32 {
        if self.on_vehicle { VEHICLE } else { PLAN }
    }

    // ------------------------------------------------------------ the mission

    /// The path, the lines along it, and the altitudes of its circles.
    fn geometry(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        self.geometry += 1;
        self.path.clear();
        self.legs.clear();
        self.extra.clear();
        self.labels.clear();
        self.loiters.clear();
        self.circle_alts.clear();
        self.curved = !now.a.curves.is_empty();
        if !self.show.mission {
            return Vec::new();
        }
        let (plan, a) = (now.plan, now.a);
        let ground = |lat, lon| floor.at(lat, lon);
        let item = |p: &PathPoint| p.row.map_or_else(|| plan.home(), |r| plan.rows().get(r).map(|r| &r.item));
        let alt = |p: &PathPoint| -> f64 {
            if !self.three_d {
                return 0.0;
            }
            let own = match p.row {
                Some(_) => item(p).and_then(|it| plan.alt_drawn(it, ground)),
                None => plan.home().map(|h| h.z).filter(|z| *z != 0.0),
            };
            own.or_else(|| ground(p.lat, p.lon)).unwrap_or(0.0)
        };
        let alts: Vec<f64> = a.path.iter().map(alt).collect();

        // In 3D as flown: a loiter's circles at their altitudes, joined and left where the plane does.
        let rally = plan.doc(MissionKind::Rally).rows();
        let flown = (self.three_d).then(|| flown_path(plan.home(), plan.rows(), rally, plan.family, a, &|p| ground(p.0, p.1)));
        let flown = flown.flatten();
        let as_flown = flown.is_some();
        let mut pen = Pen::default();
        for piece in flown.into_iter().flatten() {
            let line: Vec<At> = piece.points.iter().map(|(p, z)| at(*p, *z as f32)).collect();
            let within = piece.points.first().map_or(0.0, |(p, _)| FLOWN_OFF_M * per_meter(p.0));
            let joined = piece.joined && pen.points.last().is_some_and(finite);
            if !joined {
                pen.lift();
            }
            let from = pen.points.len() - usize::from(joined);
            simpler(&line, within).into_iter().skip(usize::from(joined)).for_each(|p| pen.to(p));
            if let Some(row) = piece.leg {
                self.legs.entry(row).or_insert(from..pen.points.len());
            }
        }
        self.curved |= as_flown;
        for ([start, end], &[low, high]) in a.path.array_windows().zip(alts.array_windows()).filter(|_| !as_flown) {
            let Some(row) = end.row else { continue };
            // A loiter left on its tangent: the leg starts there, not at the center.
            let exit = start.row.and_then(|r| a.loiters.get(&r)?.tangent(end.at()));
            let line = leg_points(exit.unwrap_or(start.at()), end.at(), a.curves.get(&row).map(Vec::as_slice), a.leg_path);
            // Lines along it are cut to fewer points for the zoom level.
            self.curved |= line.len() > 2;
            let follows = self.three_d && item(end).is_some_and(|it| it.frame == TERRAIN);
            let leg = if follows {
                let z = item(end).map_or(0.0, |it| it.z);
                over_ground(&line, low, z, high, floor)
            } else {
                rising(&line, low, high)
            };
            // Each leg starts where the one before it ended.
            if exit.is_some() {
                pen.lift();
            }
            let joined = pen.points.last().is_some_and(finite);
            let from = pen.points.len() - usize::from(joined);
            leg.into_iter().skip(usize::from(joined)).for_each(|p| pen.to(p));
            self.legs.insert(row, from..pen.points.len());
        }
        self.path = pen.points;

        // In 3D the lines along the path start and end at its altitudes: at the point they meet,
        // else at the row they belong to.
        let mut heights: HashMap<[u64; 2], f64> = HashMap::new();
        if self.three_d {
            let bits = |p: LatLon| [p.0.to_bits(), p.1.to_bits()];
            let rally = plan.doc(MissionKind::Rally).rows().iter();
            heights.extend(rally.filter_map(|r| Some((bits(r.at()), plan.alt_drawn(&r.item, ground)?))));
            heights.extend(a.path.iter().zip(&alts).map(|(p, z)| (bits(p.at()), *z)));
        }
        let of_row = |row: usize| {
            let k = a.path.partition_point(|p| p.row.is_none_or(|r| r <= row));
            k.checked_sub(1).and_then(|k| alts.get(k)).copied().unwrap_or(0.0)
        };
        for l in &a.extra {
            let (Some(&first), Some(&last)) = (l.points.first(), l.points.last()) else {
                continue;
            };
            let end = |p: LatLon| heights.get(&[p.0.to_bits(), p.1.to_bits()]).copied().unwrap_or_else(|| of_row(l.index));
            let (za, zb) = (end(first), end(last));
            self.extra.push((l.index, rising(&l.points, za, zb)));
            let point = |f: f64| along_line(&l.points, f).map(|(p, _)| at(p, (za + (zb - za) * f) as f32));
            let middle = point(0.5);
            self.labels.push(Label {
                at: middle.unwrap_or_else(|| at(first, za as f32)),
                arrow: middle.and_then(|m| Some([m, point(0.8)?, point(0.85)?])),
                text: l.label.text.clone(),
                title: l.label.title.clone(),
            });
        }
        for c in &a.circles {
            let z = of_row(c.index) as f32;
            if as_flown && a.loiters.contains_key(&c.index) {
                self.circle_alts.push(f32::NAN);
                continue;
            }
            self.circle_alts.push(z);
            if let Some(way) = c.direction {
                let arc = a.arcs.get(&c.index).filter(|_| c.kind == RadiusKind::Loiter);
                let turned = |&[p, q]: &[LatLon; 2]| mcs_geo::wrap180(bearing_deg(c.at, q) - bearing_deg(c.at, p));
                let whole = if way == LoiterDirection::Ccw { -360.0 } else { 360.0 };
                let flown = arc.and_then(|p| Some((bearing_deg(c.at, *p.first()?), p.array_windows().map(turned).sum())));
                let (from, sweep) = flown.unwrap_or((0.0, whole));
                self.loiters.push(Loiter {
                    at: at(c.at, z),
                    radius: c.radius * per_meter(c.at.0),
                    from: from.to_radians(),
                    sweep: sweep.to_radians(),
                });
            }
        }
        if !self.three_d || !self.show.waypoints {
            return Vec::new();
        }
        // Down to the ground from each marker.
        let mut pen = Pen::default();
        let marked = |p: &PathPoint| p.row.and_then(|r| plan.rows().get(r)).is_none_or(|r| r.survey.is_none() && !r.entry_point);
        for (p, z) in a.path.iter().zip(&alts).filter(|(p, _)| marked(p)) {
            if let Some(g) = ground(p.lat, p.lon) {
                pen.piece([at(p.at(), *z as f32), at(p.at(), g as f32)]);
            }
        }
        track(now.gpu, STALK.gamma_multiply(0.45), 1.5, &pen.points).into_iter().collect()
    }

    fn path(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        // In place of the mission's line: over it the two would fight for the same pixels.
        let sight = self.los_of.as_ref().filter(|f| !f.lines.is_empty());
        if let Some(f) = sight {
            let under = if f.checked.gaps { self.plain_path(now) } else { Vec::new() };
            return under.into_iter().chain(sight::tracks(f, now).0).collect();
        }
        self.plain_path(now)
    }

    fn blocked_path(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        self.los_of.as_ref().map_or_else(Vec::new, |f| sight::tracks(f, now).1)
    }

    /// How wide the mission's lines are.
    fn line_width(&self) -> f32 {
        if self.emphasis[0] == Emphasis::Loud { 3.5 } else { 2.5 }
    }

    fn plain_path(&self, now: &Now) -> Vec<Track> {
        let width = self.line_width();
        let line = |color: Color32, w: f32| {
            if self.emphasis[0] != Emphasis::Quiet {
                return track(now.gpu, color, w, &self.path);
            }
            // Measured along the whole path: a curve of many short legs is dashed evenly.
            track(now.gpu, color, w, &dashed(&self.path, dash(now.px, width, [0.0, 3.0, 6.0], w)))
        };
        [line(casing(1.0), width + CASING), line(self.color().gamma_multiply(0.9), width)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// In turns the mission's color, orange and a gap, all on the dark outline.
    fn extra(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        const WIDTH: f32 = 2.0;
        let mut pen = Pen::default();
        for (_, line) in &self.extra {
            pen.piece(line.iter().copied());
        }
        let line = |color, width, part: [f32; 2]| {
            let d = dash(now.px, WIDTH, [part[0], part[1], 8.0], width);
            track(now.gpu, color, width, &dashed(&pen.points, d))
        };
        let all = [
            line(casing(1.0), WIDTH + CASING, [0.0, 6.0]),
            line(self.color().gamma_multiply(0.95), WIDTH, [0.0, 3.0]),
            line(JUMP.gamma_multiply(0.95), WIDTH, [3.0, 6.0]),
        ];
        all.into_iter().flatten().collect()
    }

    /// What the aircraft is expected to fly, over the mission's line.
    fn expected(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        const WIDTH: f32 = 2.5;
        self.tight.clear();
        let Some(path) = &self.expected_of else { return Vec::new() };
        let z = |z: f64| if self.three_d { z as f32 } else { 0.0 };
        let mut pen = Pen::default();
        for line in &path.lines {
            let places: Vec<LatLon> = line.iter().map(|p| p.0).collect();
            pen.piece(continuous(&places).into_iter().zip(line).map(|(p, (_, alt))| at(p, z(*alt))));
        }
        for l in &path.tight {
            let (text, title) = tight_label(l, &now.units);
            self.tight.push(Tight {
                at: at(l.at.0, z(l.at.1)),
                text,
                title,
            });
        }
        let line = |color, width| track(now.gpu, color, width, &pen.points);
        [line(casing(1.0), WIDTH + CASING), line(EXPECTED.gamma_multiply(0.95), WIDTH)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// Long legs as ArduPilot flies them, as rhumb lines and as great circles, over each other where
    /// they are the same. The mission's own line goes on top, narrower than the one it is
    /// of: the great circle, or that of the type planned for.
    fn leg_lines(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        /// Less apart than this isn't worth a number.
        const TOLD_M: f64 = 1.0;
        self.gaps.clear();
        if !self.show.leg_lines || !self.show.mission || self.three_d {
            return Vec::new();
        }
        let (plan, a) = (now.plan, now.a);
        let is_plane = plan.family == mcs_mission::mission_commands::PLANE;
        let home = crate::mission::geo::home_set(plan.home()).map(|h| (h.x, h.y));
        let mut pens: [Pen; 4] = Default::default();
        for [start, end] in a.path.array_windows() {
            // A spline is no leg of these.
            let Some(row) = end.row.filter(|r| !a.curves.contains_key(r)) else { continue };
            let from = start.row.and_then(|r| a.loiters.get(&r)?.tangent(end.at())).unwrap_or(start.at());
            let Some(l) = leg_lines(home.unwrap_or(from), from, end.at()) else { continue };
            let shortest = great_circle_path(&[from, end.at()]);
            for (pen, line) in pens.iter_mut().zip([&shortest, &l.rhumb.points, &l.plane.points, &l.copter.points]) {
                pen.piece(continuous(line).into_iter().map(|p| at(p, 0.0)));
            }
            let flown = if is_plane { &l.plane } else { &l.copter };
            // How PX4 flies it isn't known here, nor how the others but Plane without a home.
            let known = plan.autopilot != Some(Autopilot::Px4) && (is_plane || home.is_some());
            if flown.apart_m < TOLD_M || !known {
                continue;
            }
            let [plane, copter, rhumb] = [&l.plane, &l.copter, &l.rhumb].map(|x| distance_text(x.apart_m, &now.units));
            self.gaps.push(Tight {
                at: at(flown.at, 0.0),
                text: distance_text(flown.apart_m, &now.units),
                title: tr!(
                    "Leg to item {item}, farthest from the great circle: Plane {plane}, Copter and Rover {copter}, rhumb line {rhumb}",
                    item = row + 1,
                    plane,
                    copter,
                    rhumb
                ),
            });
        }
        let [shortest, rhumb, plane, copter] = &pens;
        let [wide, thin] = {
            let (plane, copter) = ((plane, LINE_PLANE), (copter, LINE_COPTER));
            if is_plane { [plane, copter] } else { [copter, plane] }
        };
        [
            (shortest, casing(1.0), 8.0),
            (shortest, LINE_SHORTEST, 6.5),
            (rhumb, casing(1.0), 10.5),
            (rhumb, LINE_RHUMB, 9.0),
            (wide.0, casing(1.0), 8.0),
            (wide.0, wide.1, 6.5),
            (thin.0, casing(1.0), 2.5),
            (thin.0, thin.1, 1.5),
        ]
        .into_iter()
        .filter_map(|(pen, color, width)| track(now.gpu, color, width, &pen.points))
        .collect()
    }

    /// Loiter circles: the path's line in dashes, on its dark outline. Acceptance circles:
    /// quieter, thinner on a lighter outline.
    fn radii(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        const ACCEPT_WIDTH: f32 = 2.0;
        const ACCEPT_CASING: f32 = CASING / 2.0;
        let width = self.line_width();
        let loiter_dash = |w: f32| dash(now.px, width, [0.0, 4.0, 6.0], w);
        let (mut outline, mut line) = (Pen::default(), Pen::default());
        let circles = &now.a.circles;
        let most = CIRCLE_DASHES / circles.len().max(1);
        // Acceptance circles by opacity: fainter when the radius is the vehicle's parameter, fainter
        // still when that is a guess.
        let mut accept: BTreeMap<u8, [Pen; 2]> = BTreeMap::new();
        for (c, z) in circles.iter().zip(&self.circle_alts).filter(|(_, z)| z.is_finite()) {
            let r = c.radius * per_meter(c.at.0);
            if r / now.px < 1.5 {
                continue; // a dot under its marker
            }
            let loiter = c.kind == RadiusKind::Loiter;
            let ring: Option<Vec<At>> = if let Some(arc) = now.a.arcs.get(&c.index).filter(|_| loiter) {
                Some(continuous(arc).into_iter().map(|p| at(p, *z)).collect())
            } else if c.radius <= 5000.0 {
                None
            } else {
                let ring = circle_ring(c.at, c.radius, LoiterDirection::Cw, ROUND);
                Some(ring.into_iter().map(|p| at(p, *z)).collect())
            };
            let draw = |pen: &mut Pen, d: Dash| match &ring {
                Some(ring) => pen.piece(dashed(ring, d)),
                None => dashed_circle(pen, at(c.at, *z), r, now.px, d, most),
            };
            if loiter {
                draw(&mut outline, loiter_dash(width + CASING));
                draw(&mut line, loiter_dash(width));
            } else {
                let opacity = if c.assumed {
                    155
                } else if c.from_param {
                    180
                } else {
                    230
                };
                let d = |w: f32| dash(now.px, ACCEPT_WIDTH, [0.0, 3.5, 5.5], w);
                let [outline, line] = accept.entry(opacity).or_default();
                draw(outline, d(ACCEPT_WIDTH + ACCEPT_CASING));
                draw(line, d(ACCEPT_WIDTH));
            }
        }
        let accept = accept.into_iter().flat_map(|(opacity, [outline, line])| {
            let under = casing(0.5).gamma_multiply_u8(opacity);
            [
                track(now.gpu, under, ACCEPT_WIDTH + ACCEPT_CASING, &outline.points),
                track(now.gpu, ACCEPT.gamma_multiply_u8(opacity), ACCEPT_WIDTH, &line.points),
            ]
        });
        let loiters = [
            track(now.gpu, casing(1.0), width + CASING, &outline.points),
            track(now.gpu, self.color().gamma_multiply(0.9), width, &line.points),
        ];
        accept.chain(loiters).flatten().collect()
    }

    /// These rows' legs in one see-through band.
    fn band(&self, now: &Now, color: Color32, width: f32, rows: impl Iterator<Item = usize>) -> Option<Track> {
        let mut pen = Pen::default();
        for row in rows {
            let leg = self.legs.get(&row).and_then(|r| self.path.get(r.clone()));
            let lines = self.extra.iter().filter(|(r, l)| *r == row && l.len() > 1);
            // A jump's or the return's row has no leg of its own.
            let own = leg.into_iter().chain(lines.map(|(_, l)| l.as_slice()).filter(|_| leg.is_none()));
            own.for_each(|l| pen.piece(simpler(l, now.least_px * 0.75)));
        }
        track(now.gpu, color.gamma_multiply(0.6), width, &pen.points)
    }

    fn lit(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        let (selected, hovered): &(BTreeSet<usize>, BTreeSet<usize>) = &now.plan.lit_legs;
        let hovered = hovered.difference(selected).copied();
        let all = [
            self.band(now, now.theme.text_muted, 10.0, hovered),
            self.band(now, now.theme.accent, 10.0, selected.iter().copied()),
        ];
        all.into_iter().flatten().collect()
    }

    fn locked(&mut self, now: &Now, _: &Floor) -> Vec<Track> {
        let holds = |l: &LockAttr| matches!(l, LockAttr::Dist | LockAttr::Bearing | LockAttr::Aoc);
        let rows = now.plan.rows().iter().enumerate();
        let rows = rows.filter(|(i, r)| r.locks.iter().any(holds) && self.legs.contains_key(i)).map(|(i, _)| i);
        self.band(now, LOCK.gamma_multiply(0.92), 8.0, rows).into_iter().collect()
    }

    fn marks(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        /// A mark this close (m) to a waypoint is at it: a badge on its corner.
        const AT_WAYPOINT: f64 = 25.0;
        self.marks.clear();
        let Some(result) = self.marks_of.clone().filter(|_| self.show.mission && self.show.marks) else {
            return Vec::new();
        };
        let rows = now.plan.rows();
        let mut points: Vec<LatLon> = rows.iter().map(|r| r.at()).filter(|p| placed(*p)).collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let near = |p: LatLon| {
            let by = AT_WAYPOINT / mcs_geo::EQUATOR_M_PER_DEG;
            let from = points.partition_point(|q| q.0 < p.0 - by);
            points
                .get(from..)
                .into_iter()
                .flatten()
                .take_while(|q| q.0 <= p.0 + by)
                .any(|q| distance_m(*q, p) <= AT_WAYPOINT)
        };
        let now_at: HashMap<Uid, usize> = rows.iter().enumerate().map(|(i, r)| (r.uid, i)).collect();
        for (row, marks) in &result.marks {
            // The check may still be of the plan before the last edit: its rows may be elsewhere, or gone.
            let Some((uid, row)) = result.of.get(*row).and_then(|u| Some((*u, *now_at.get(u)?))) else {
                continue;
            };
            for m in marks {
                let Some(p) = m.at.filter(|p| p.0.is_finite() && p.1.is_finite()) else {
                    continue;
                };
                self.marks.push(Mark {
                    at: at(p, floor.at(p.0, p.1).map_or(0.0, |h| (h + m.above) as f32)),
                    danger: m.level == Level::Danger,
                    badge: near(p),
                    uid,
                    title: tr!("Item {item}: {text}", item = row + 1, text = m.text),
                });
            }
        }
        // The worst first: where marks crowd, they are the ones shown.
        self.marks.sort_by_key(|m| !m.danger);
        Vec::new()
    }

    // ------------------------------------------------------------ fence, rally points, stations

    fn fence(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        self.fence_fills.clear();
        self.fence_pins.clear();
        if !self.show.fence {
            return Vec::new();
        }
        let doc = now.plan.doc(MissionKind::Fence);
        let shapes = fence_shapes(doc.rows());
        let quiet = self.emphasis[1] == Emphasis::Quiet;
        let [mut included, mut excluded] = [Pen::default(), Pen::default()];
        let mut area = |inclusion: bool, outline: Outline| {
            let pen = if inclusion { &mut included } else { &mut excluded };
            pen.piece(floor.drape(&outline.line()));
            if outline.is_area() {
                let (color, opacity) = match (inclusion, quiet) {
                    (true, false) => (INCLUSION, 0.07),
                    (true, true) => (INCLUSION, 0.03),
                    (false, false) => (EXCLUSION, 0.22),
                    (false, true) => (EXCLUSION, 0.08),
                };
                self.fence_fills.push(filled(&outline, color.gamma_multiply(opacity), floor));
            }
        };
        for p in &shapes.polygons {
            let corners = ring(p.corners.iter().map(|c| c.1));
            // Two corners: refused by the vehicle, but shown.
            area(p.inclusion, Outline::Corners(corners));
        }
        for (_, inclusion, at, radius) in &shapes.circles {
            if *radius > 0.0 && radius.is_finite() {
                area(*inclusion, Outline::Circle(*at, *radius));
            }
        }
        self.fence_handles(now, &shapes, floor);

        let width = match self.emphasis[1] {
            Emphasis::Normal => 2.2,
            Emphasis::Loud => 3.2,
            Emphasis::Quiet => 1.6,
        };
        let opacity = if self.on_vehicle { 0.6 } else { 0.95 };
        let line = |(pen, color): (Pen, Color32)| {
            let points = if quiet {
                dashed(&pen.points, dash(now.px, width, [0.0, 2.0, 3.5], width))
            } else {
                pen.points
            };
            track(now.gpu, color.gamma_multiply(opacity), width, &points)
        };
        [(included, INCLUSION), (excluded, EXCLUSION)].into_iter().filter_map(line).collect()
    }

    fn fence_handles(&mut self, now: &Now, shapes: &shapes::FenceShapes, floor: &Floor) {
        if !self.handles {
            return;
        }
        let doc = now.plan.doc(MissionKind::Fence);
        let selected = |row: usize| doc.rows().get(row).is_some_and(|r| doc.selected().contains(&r.uid));
        let mut pin = |row: usize, p: LatLon, kind: PinKind, title: String| {
            self.fence_pins.push(Pin {
                at: at(p, floor.over(p)),
                kind,
                selected: selected(row),
                text: String::new(),
                title,
            });
        };
        let corner = |inclusion: bool, polygon: usize, corner: usize| {
            if inclusion {
                tr!("Inclusion polygon {polygon}, corner {corner}", polygon, corner)
            } else {
                tr!("Exclusion polygon {polygon}, corner {corner}", polygon, corner)
            }
        };
        for (n, p) in shapes.polygons.iter().enumerate() {
            for (k, (row, c)) in p.corners.iter().enumerate() {
                let title = corner(p.inclusion, n + 1, k + 1);
                pin(*row, *c, PinKind::Corner(p.inclusion), title);
            }
        }
        for (row, inclusion, c, radius) in &shapes.circles {
            let title = if *inclusion {
                tr!("Inclusion circle (drag to move)")
            } else {
                tr!("Exclusion circle (drag to move)")
            };
            pin(*row, *c, PinKind::Center(*inclusion), title.into());
            if !now.on_vehicle && radius.is_finite() {
                let edge = crate::mission::geo::destination(*c, 90.0, *radius);
                pin(*row, edge, PinKind::Radius(*inclusion), tr!("Drag to change the radius").into());
            }
        }
        if let Some((row, p)) = shapes.return_point {
            pin(row, p, PinKind::Return, tr!("Fence return point").into());
        }
    }

    fn rally_and_stations(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        self.pins.clear();
        let doc = now.plan.doc(MissionKind::Rally);
        if self.show.rally && self.handles {
            for (i, r) in doc.rows().iter().enumerate().filter(|(_, r)| placed(r.at())) {
                let z = now.plan.alt_drawn(&r.item, |lat, lon| floor.at(lat, lon));
                self.pins.push(Pin {
                    at: at(r.at(), z.map_or_else(|| floor.over(r.at()), |z| z as f32)),
                    kind: PinKind::Rally,
                    selected: doc.selected().contains(&r.uid),
                    text: format!("R{}", i + 1),
                    title: tr!("Rally point {n}", n = i + 1),
                });
            }
        }
        if self.show.gcs && !now.on_vehicle {
            for p in now.plan.gcs().points.iter().filter(|p| !p.hidden && p.lat.is_finite() && p.lon.is_finite()) {
                let title = if p.locked {
                    tr!("{name}: a ground station, locked; right-click for the menu", name = p.name)
                } else if p.enabled {
                    tr!(
                        "{name}: a ground station (Antenna LOS); drag to move it, right-click for the menu",
                        name = p.name
                    )
                } else {
                    tr!(
                        "{name}: a ground station (Antenna LOS, not checked); drag to move it, right-click for the menu",
                        name = p.name
                    )
                };
                self.pins.push(Pin {
                    at: at((p.lat, p.lon), floor.at(p.lat, p.lon).map_or(0.0, |h| (h + p.height.max(0.0)) as f32)),
                    kind: PinKind::Station(css(&p.color), p.enabled),
                    selected: false,
                    text: p.name.clone(),
                    title,
                });
            }
        }
        Vec::new()
    }

    // ------------------------------------------------------------ surveys, overlays

    fn surveys(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        self.survey_fills.clear();
        self.survey_pins.clear();
        self.preview = false;
        if !self.show.surveys {
            return Vec::new();
        }
        let (plan, color) = (now.plan, now.theme.survey);
        let [mut others, mut chosen] = [Pen::default(), Pen::default()];
        let mut paths = Pen::default();
        let points = |p: &[[f64; 2]]| -> Vec<LatLon> { p.iter().map(|p| (p[0], p[1])).collect() };
        for v in plan.surveys().iter().filter_map(|v| plan.shown_survey(v.id)).filter(|v| !v.hidden) {
            let selected = plan.survey() == Some(v.id);
            let pen = if selected { &mut chosen } else { &mut others };
            let area = match &v.circle {
                Some(c) => Outline::Circle((c.lat, c.lon), c.radius),
                None => Outline::Corners(ring(points(&v.area))),
            };
            pen.piece(floor.drape(&area.line()));
            if area.is_area() {
                let opacity = if selected { 0.16 } else { 0.07 };
                self.survey_fills.push(filled(&area, color.gamma_multiply(opacity), floor));
            }
            // The line it goes along, down the middle of its strip.
            if let Some(l) = v.line.as_ref().filter(|l| l.points.len() >= 2) {
                pen.piece(floor.drape(&crate::mission::spline::continuous(&points(&l.points))));
            }
            // Not in the mission, or dragged ahead of it: its path is shown here. Else its waypoints are
            // the mission's.
            let dragged = plan.draft().is_some_and(|d| d.id == v.id);
            if dragged || block_start(plan.rows(), v.id).is_none() {
                let anchor = plan.doc(MissionKind::Mission).anchor;
                let path = path_of(v, plan.home(), plan.rows(), anchor);
                if path.points.len() >= 2 {
                    self.preview = true;
                    paths.piece(floor.drape(&crate::mission::spline::continuous(&points(&path.points))));
                }
            }
            if selected && self.handles && !v.locked && !now.on_vehicle {
                self.survey_handles(v, floor);
            }
        }
        let path = dashed(&paths.points, dash(now.px, 1.6, [0.0, 2.0, 4.0], 1.6));
        let color = color.gamma_multiply(0.9);
        let all = [
            track(now.gpu, color, 1.4, &others.points),
            track(now.gpu, color, 2.4, &chosen.points),
            track(now.gpu, color, 1.6, &path),
        ];
        all.into_iter().flatten().collect()
    }

    fn survey_handles(&mut self, v: &Survey, floor: &Floor) {
        for (i, p) in survey_handles(v).iter().enumerate() {
            let p = (p[0], p[1]);
            let (kind, title) = match (v.circle.is_some(), i) {
                (true, 0) => (PinKind::SurveyCenter, tr!("Survey center: drag to move").into()),
                (true, _) => (PinKind::SurveyRadius, tr!("Drag to change the radius").into()),
                (false, _) => {
                    let title = if v.line.is_some() {
                        tr!("Survey line point {corner}: drag to move, right-click for the menu", corner = i + 1)
                    } else {
                        tr!("Survey corner {corner}: drag to move, right-click for the menu", corner = i + 1)
                    };
                    (PinKind::SurveyCorner, title)
                }
            };
            self.survey_pins.push(Pin {
                at: at(p, floor.over(p)),
                kind,
                selected: false,
                text: String::new(),
                title,
            });
        }
    }

    /// Each runway's line and the approach to each of its ends (dashed, out past the last waypoint
    /// held there; in 3D on its glide path, down to the aim point, else on the ground), the threshold
    /// of one being drawn, and the held waypoints' distances.
    fn runways(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        const APPROACH: f32 = 1.6;
        self.runway_pins.clear();
        self.element_lines[1].clear();
        self.distances.clear();
        if !self.show.runways || now.on_vehicle {
            return Vec::new();
        }
        let line = |points: &[LatLon]| floor.drape(&great_circle_path(points));
        let [mut approach, mut dims, mut strip] = [Pen::default(), Pen::default(), Pen::default()];
        for r in now.plan.runways().iter().filter(|r| !r.hidden) {
            let (held, ends, labels) = (now.plan.held_on(r), runway::ends(r), runway::end_labels(r));
            for (end, (at_end, label)) in ends.into_iter().zip(labels).enumerate() {
                let start = runway::approach_start(r, end, &held);
                match now.plan.glide_path(r, end).filter(|_| self.three_d) {
                    Some(g) => approach.piece(on_glide(runway::aim_point(r, end), start, g.alt, g.tan)),
                    None => approach.piece(line(&[at_end, start])),
                }
                let title = match (end == 0, r.locked) {
                    (true, false) => tr!("{name}, landing threshold: drag to move, right-click for the menu", name = r.name),
                    (false, false) => tr!("{name}, far end: drag to move, right-click for the menu", name = r.name),
                    (true, true) => tr!("{name}, landing threshold: locked, right-click for the menu", name = r.name),
                    (false, true) => tr!("{name}, far end: locked, right-click for the menu", name = r.name),
                };
                self.runway_pins.push(Pin {
                    at: at(at_end, floor.over(at_end)),
                    kind: PinKind::RunwayEnd,
                    selected: false,
                    text: label,
                    title,
                });
            }
            let on = line(&ends);
            self.element_lines[1].push((Element::Runway(r.id), on.clone()));
            strip.piece(on);
            if DIMS.get() {
                let d = runway::dims(r, &held);
                d.lines.iter().for_each(|l| dims.piece(line(l)));
                self.distances.extend(d.labels.into_iter().map(|(p, n, m)| (at(p, floor.over(p)), n, m)));
            }
        }
        if let Some(p) = now.plan.runway_drawing() {
            self.runway_pins.push(Pin {
                at: at(p, floor.over(p)),
                kind: PinKind::RunwayStart,
                selected: false,
                text: String::new(),
                title: String::new(),
            });
        }
        let approach = dashed(&approach.points, dash(now.px, APPROACH, [0.0, 5.0, 9.0], APPROACH));
        let white = Color32::WHITE;
        let all = [
            track(now.gpu, white.gamma_multiply(0.85), APPROACH, &approach),
            track(now.gpu, white, 1.2, &dims.points),
            track(now.gpu, Color32::BLACK.gamma_multiply(0.8), 9.0, &strip.points),
            track(now.gpu, white, 5.0, &strip.points),
        ];
        all.into_iter().flatten().collect()
    }

    /// KML files: lines and dots only, never in the way of the plan. In 3D at the altitudes they
    /// give, else on the ground.
    fn overlays(&mut self, now: &Now, floor: &Floor) -> Vec<Track> {
        self.dots.clear();
        self.element_lines[0].clear();
        if !self.show.overlays || now.on_vehicle {
            return Vec::new();
        }
        let mut pens: BTreeMap<[u8; 4], Pen> = BTreeMap::new();
        for o in now.plan.overlays().iter().filter(|o| o.visible) {
            let color = css(&o.color);
            let pen = pens.entry(color.to_array()).or_default();
            // A line at its altitudes; None where the ground isn't known yet.
            let place = |points: &[[f64; 2]], alts: &[f64], mode: AltitudeMode, close: bool| -> Vec<At> {
                let good = |p: &[f64; 2]| p[0].abs() <= 90.0 && p[1].abs() <= 180.0;
                let ends = points.iter().enumerate().filter(|(_, p)| good(p));
                let ends: Vec<(usize, LatLon)> = ends.map(|(i, p)| (i, (p[0], p[1]))).collect();
                let again = ends.first().copied().filter(|_| close && ends.len() > 2);
                let ends: Vec<(usize, LatLon)> = ends.into_iter().chain(again).collect();
                if floor.heights.is_none() || mode == AltitudeMode::ClampToGround {
                    let line: Vec<LatLon> = ends.iter().map(|e| e.1).collect();
                    return floor.drape(&crate::mission::spline::continuous(&line));
                }
                let lifted = ends.iter().map(|(i, p)| {
                    let z = alts.get(*i).copied().unwrap_or(0.0);
                    let base = if mode == AltitudeMode::Absolute { Some(0.0) } else { floor.at(p.0, p.1) };
                    base.map_or(GAP, |b| at(*p, (b + z) as f32))
                });
                lifted.collect()
            };
            let mut lines = Vec::new();
            for s in &o.shapes {
                match s {
                    Shape::Polygon {
                        outer,
                        holes,
                        outer_alts,
                        hole_alts,
                        altitude_mode,
                        ..
                    } => {
                        lines.push(place(outer, outer_alts, *altitude_mode, true));
                        for (i, h) in holes.iter().enumerate() {
                            let alts = hole_alts.get(i).map_or(&[][..], Vec::as_slice);
                            lines.push(place(h, alts, *altitude_mode, true));
                        }
                    }
                    Shape::Line {
                        points, alts, altitude_mode, ..
                    } => lines.push(place(points, alts, *altitude_mode, false)),
                    Shape::Point {
                        lat,
                        lon,
                        alt,
                        altitude_mode,
                        name,
                    } => {
                        let Some(top) = place(&[[*lat, *lon]], &[*alt], *altitude_mode, false).pop().filter(finite) else {
                            continue;
                        };
                        if floor.heights.is_some() && *altitude_mode != AltitudeMode::ClampToGround {
                            // On a stalk from the ground.
                            pen.piece([at((*lat, *lon), floor.over((*lat, *lon))), top]);
                        }
                        self.dots.push(Dot {
                            at: top,
                            color,
                            title: name.clone(),
                        });
                        // A line of no length: found as its dot is.
                        self.element_lines[0].push((Element::Overlay(o.id), vec![top, top]));
                    }
                }
            }
            for line in lines {
                pen.piece(line.iter().copied());
                self.element_lines[0].push((Element::Overlay(o.id), line));
            }
        }
        let line = |([r, g, b, _], pen): ([u8; 4], Pen)| track(now.gpu, Color32::from_rgb(r, g, b).gamma_multiply(0.9), 2.0, &pen.points);
        pens.into_iter().filter_map(line).collect()
    }

    /// The hover text of what is drawn at `pos`: a leg's label, a mark, a corner.
    /// `turn`: how wide the world is on a flat map, where it repeats.
    pub fn label_at(&self, pos: eframe::egui::Pos2, turn: Option<f32>) -> Option<&str> {
        match self.hit(pos, turn)? {
            Hit::Label(i) => self.labels.get(i).map(|l| l.title.as_str()),
            Hit::Mark(i) => self.marks.get(i).map(|m| m.title.as_str()),
            Hit::Tight(i) => self.tight.get(i).map(|l| l.title.as_str()),
            Hit::Gap(i) => self.gaps.get(i).map(|l| l.title.as_str()),
            Hit::Fence(i) => self.fence_pins.get(i).map(|p| p.title.as_str()),
            Hit::Survey(i) => self.survey_pins.get(i).map(|p| p.title.as_str()),
            Hit::Runway(i) => self.runway_pins.get(i).map(|p| p.title.as_str()),
            Hit::Pin(i) => self.pins.get(i).map(|p| p.title.as_str()),
            Hit::Dot(i) => self.dots.get(i).map(|d| d.title.as_str()),
        }
        .filter(|s| !s.is_empty())
    }

    /// The waypoint whose ground mark is at `pos`: a click there selects it.
    pub fn mark_at(&self, pos: eframe::egui::Pos2, turn: Option<f32>) -> Option<Uid> {
        match self.hit(pos, turn)? {
            Hit::Mark(i) => self.marks.get(i).map(|m| m.uid),
            _ => None,
        }
    }

    /// The leg whose line passes within `near` points of `pos`, by the row it goes to: the nearest.
    pub fn leg_at(&self, pos: eframe::egui::Pos2, near: f32, project: paint::Project, turn: Option<f32>) -> Option<usize> {
        let mut best = (near, None);
        for (row, range) in &self.legs {
            let far = distance(self.path.get(range.clone()).unwrap_or_default(), pos, project, turn);
            if far < best.0 {
                best = (far, Some(*row));
            }
        }
        best.1
    }

    /// The element one of whose lines passes within `near` points of `pos`: the nearest.
    pub fn element_at(&self, pos: eframe::egui::Pos2, near: f32, project: paint::Project, turn: Option<f32>) -> Option<Element> {
        let mut best = (near, None);
        for (e, line) in self.element_lines.iter().flatten() {
            let far = distance(line, pos, project, turn);
            if far < best.0 {
                best = (far, Some(*e));
            }
        }
        best.1
    }

    fn hit(&self, pos: eframe::egui::Pos2, turn: Option<f32>) -> Option<Hit> {
        let on = |r: &eframe::egui::Rect| r.contains(toward(turn, pos, r.center()));
        self.hits.borrow().iter().rev().find(|(r, _)| on(r)).map(|(_, h)| *h)
    }
}

/// From a point on the screen to a line, in points: to the nearest of its copies where the world repeats.
fn distance(line: &[At], pos: eframe::egui::Pos2, project: paint::Project, turn: Option<f32>) -> f32 {
    let mut least = f32::INFINITY;
    let mut before: Option<eframe::egui::Pos2> = None;
    for p in line {
        let now = finite(p).then(|| project(p.0, f64::from(p.1))).flatten();
        if let (Some(a), Some(b)) = (before, now) {
            // Over the edge of the world, not back across all of it.
            let b = toward(turn, b, a);
            let ab = b - a;
            for pos in [toward(turn, pos, a), toward(turn, pos, b)] {
                let t = ((pos - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
                least = least.min((a + ab * t).distance(pos));
            }
        }
        before = now;
    }
    least
}

/// A leg whose altitude changes evenly from one end to the other.
fn rising(line: &[LatLon], from: f64, to: f64) -> Vec<At> {
    let d = |&[a, b]: &[LatLon; 2]| distance_m(a, b);
    let total: f64 = if from == to { 0.0 } else { line.array_windows().map(d).sum() };
    let (mut s, mut before) = (0.0, None);
    let point = |p: &LatLon| {
        if let Some(b) = before.replace(*p)
            && total > 0.0
        {
            s += distance_m(b, *p);
        }
        at(*p, (if total > 0.0 { from + (to - from) * s / total } else { from }) as f32)
    };
    line.iter().map(point).collect()
}

/// A glide path from its aim point, `alt` high, out to `start`, climbing by `tan` per meter.
fn on_glide(aim: LatLon, start: LatLon, alt: f64, tan: f64) -> Vec<At> {
    rising(&great_circle_path(&[aim, start]), alt, alt + tan * distance_m(aim, start))
}

/// A leg to a waypoint `above` the ground: the vehicle follows the ground along it. `to`: the
/// waypoint's altitude, for while the ground isn't known.
fn over_ground(line: &[LatLon], from: f64, above: f64, to: f64, floor: &Floor) -> Vec<At> {
    let line = denser(line);
    let (mut s, mut before) = (0.0, None);
    let samples: Vec<Sample> = line
        .iter()
        .map(|p| {
            if let Some(b) = before.replace(*p) {
                s += distance_m(b, *p);
            }
            Sample { at: *p, s }
        })
        .collect();
    let ground: Vec<Option<f64>> = line.iter().map(|p| floor.at(p.0, p.1)).collect();
    let known: Option<Vec<f64>> = ground.into_iter().collect();
    let (Some(ground), Some(a), Some(b)) = (known, line.first(), line.last()) else {
        return rising(&line, from, to);
    };
    let ends = (LegEnd::new(*a, from, ABSOLUTE), LegEnd::new(*b, above, TERRAIN));
    match flown_profile(&ends.0, &ends.1, &samples, &ground, None) {
        Some(z) => line.iter().zip(z).map(|(p, z)| at(*p, z as f32)).collect(),
        None => rising(&line, from, to),
    }
}

/// Round an area.
enum Outline {
    /// A closed ring.
    Corners(Vec<LatLon>),
    /// Its center and radius (m).
    Circle(LatLon, f64),
}

impl Outline {
    fn line(&self) -> Vec<LatLon> {
        match self {
            Self::Corners(ring) => ring.clone(),
            Self::Circle(at, radius) => circle_ring(*at, *radius, LoiterDirection::Cw, ROUND),
        }
    }

    /// Whether anything is inside.
    fn is_area(&self) -> bool {
        match self {
            Self::Corners(ring) => ring.len() > 3,
            Self::Circle(_, radius) => *radius > 0.0,
        }
    }

    fn triangles(&self, on_ground: bool) -> Vec<[[f64; 2]; 3]> {
        let of = |ring: &[LatLon]| -> Vec<[f64; 2]> { ring.iter().map(|p| world_past(p.0, p.1)).collect() };
        match self {
            Self::Corners(ring) => triangles(&of(ring)),
            Self::Circle(at, radius) if on_ground => triangles(&of(&circle_ring(*at, *radius, LoiterDirection::Cw, ROUND_ON_GROUND))),
            Self::Circle(at, radius) => {
                let center = world_past(at.0, at.1);
                let edge = of(&circle_ring(*at, *radius, LoiterDirection::Cw, ROUND_AREA));
                edge.array_windows().map(|&[a, b]| [center, a, b]).collect()
            }
        }
    }
}

/// The area inside. In 3D in pieces small enough to lie on the ground.
fn filled(outline: &Outline, color: Color32, floor: &Floor) -> Fill {
    let mut t = outline.triangles(floor.heights.is_some());
    if floor.heights.is_some() {
        let size = |of: fn(&[f64; 2]) -> f64| {
            let (lo, hi) = t.iter().flatten().map(of).fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p), h.max(p)));
            hi - lo
        };
        let side = size(|p| p[0]).max(size(|p| p[1])) / 16.0;
        t = finer(t, side, 1500);
    }
    let corner = |w: [f64; 2]| {
        let (lat, lon) = crate::camera::lat_lon(w);
        (w, if floor.heights.is_some() { floor.over((lat, lon)) } else { 0.0 })
    };
    let mut corners = Vec::new();
    let mut known = HashMap::new();
    let mut number = |w: [f64; 2]| {
        *known.entry(w.map(f64::to_bits)).or_insert_with(|| {
            corners.push(corner(w));
            corners.len() as u32 - 1
        })
    };
    let triangles = t.into_iter().map(|t| t.map(&mut number)).collect();
    Fill { corners, triangles, color }
}

/// The label on a loiter too tight to fly, and its hover text.
pub fn tight_label(l: &TightLoiter, units: &Units) -> (String, String) {
    let [radius, least] = [l.radius, l.least].map(|m| units.format(Quantity::Dist, m, 0));
    let speed = units.format(Quantity::Speed, l.speed, 0);
    let title = tr!(
        "Item {item}: a {radius} circle is tighter than this aircraft turns: about {least} at {speed} and its {bank}° bank limit, in still air. It may keep circling beside it and never go on with the mission, whatever the expected path shows after it.",
        item = l.index + 1,
        radius,
        least,
        speed,
        bank = format!("{:.0}", l.bank)
    );
    (tr!("Too tight: min ~{least}", least), title)
}

#[cfg(test)]
mod tests;
