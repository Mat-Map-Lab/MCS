//! The plan on a map, and changing it there with the mouse: what is under the pointer, and
//! dragging it. The tools that add to it are in `mission::tools`, the right-click menu in
//! `mission::map_menu`, the lines and areas in `mission::draw`. On FLIGHT nothing can be changed.
//! As the app's src/panels/plan/PlanMode.tsx.

use mcs_ui::tr;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Color32, CursorIcon, Painter, PointerButton, Pos2, Rect, Response, Stroke, Vec2, vec2};
use mcs_mission::MissionKind;
use mcs_vehicle::modes::Firmware;

use crate::camera::{Camera, clamp_past, lat_lon, repeats, world_past};
use crate::gpu::MapGpu;
use crate::heights::Heights;
use crate::map_world::Track;
use crate::markers::{Marker, MarkerSet};
use crate::mission::analysis::Analysis;
use crate::mission::draw::lists::Lists;
use crate::mission::draw::{EXCLUSION, INCLUSION, PLAN, PlanLayer, Sight, VEHICLE};
use crate::mission::geo::{LatLon, along_line, destination, distance_m};
use crate::mission::holds::Homes;
use crate::mission::jumps::leg_points;
use crate::mission::runway::{self, End};
use crate::mission::survey::survey_handles;
use crate::mission::survey_rows;
use crate::mission::tools::{selects, survey_at};
use crate::mission::{layers, table};
use crate::plan::drawn::{corners, is_raised, kind_of, rings};
use crate::plan::{self, Element, KINDS, Plan, Tool, Uid, is_circle, is_made};
use crate::platform;
use crate::theme;
use crate::units::{self, Quantity};

pub use crate::mission::home_ground::HomeGround;

/// The app's `.wp-marker` colors (styles.css): the same in every theme.
const MARKER: Color32 = Color32::from_rgb(0x1d, 0x1f, 0x22);
const HOME: Color32 = Color32::from_rgb(0xcc, 0, 0);
const RADIUS: f32 = 11.0;
/// A leg or edge shorter than this on the screen (points) has no `+`.
const PLUS_LEG: f32 = 48.0;
/// How near (points) the mouse must be to a `+` for it to show: a map full of them hides the path.
/// (A finger can't come near without touching: `Finger`.)
const REVEAL: f32 = 60.0;
/// How near (points) to a leg's line counts as on it.
const LEG_NEAR: f32 = 6.0;

/// The 2D map as shown now.
#[derive(Clone, Copy)]
pub struct View {
    pub camera: Camera,
    pub rect: Rect,
    pub ppp: f64,
}

impl View {
    /// None: on the far side of the globe.
    pub fn screen(&self, w: [f64; 2]) -> Option<Pos2> {
        let [x, y] = self.camera.to_px(w);
        let at = self.rect.center() + egui::vec2((x / self.ppp) as f32, (y / self.ppp) as f32);
        self.camera.sees(w).then_some(at)
    }

    /// The same, and which way north is there: degrees clockwise from up.
    pub fn screen_north(&self, w: [f64; 2]) -> Option<(Pos2, f32)> {
        Some((self.screen(w)?, self.camera.north(w) as f32))
    }

    pub fn from_center(&self, p: Pos2) -> [f64; 2] {
        let d = p - self.rect.center();
        [f64::from(d.x) * self.ppp, f64::from(d.y) * self.ppp]
    }

    /// None: beside the globe.
    pub fn ground(&self, p: Pos2) -> Option<LatLon> {
        let [x, y] = self.camera.ground(self.from_center(p))?;
        Some(lat_lon([x.rem_euclid(1.0), clamp_past(y)]))
    }
}

impl View {
    /// How wide the world is on the screen, points; None: a globe, where it doesn't repeat.
    pub fn turn(&self) -> Option<f32> {
        self.camera.round().is_none().then(|| (self.camera.scale() / self.ppp) as f32)
    }

    /// As [`Self::screen`], in the copy of the world nearest to `to`.
    pub fn screen_near(&self, w: [f64; 2], to: Option<Pos2>) -> Option<Pos2> {
        let p = self.screen(w)?;
        Some(to.map_or(p, |to| toward(self.turn(), p, to)))
    }

    /// The same place in the copy of the world that [`Self::screen`] places things in.
    pub fn middle_copy(&self, p: Pos2) -> Pos2 {
        toward(self.turn(), p, self.rect.center())
    }

    /// How many shapes were painted so far, for [`Self::repeat`].
    pub fn painted(painter: &Painter) -> usize {
        painter.ctx().graphics(|g| g.get(painter.layer_id()).map_or(0, |list| list.next_idx().0))
    }

    /// What was painted since then, again in the other copies of the world in view.
    pub fn repeat(&self, painter: &Painter, from: usize) {
        let copies: Vec<f64> = self.camera.copies(f64::from(self.rect.width()) * self.ppp).collect();
        if copies.is_empty() {
            return;
        }
        painter.ctx().graphics_mut(|g| {
            let list = g.entry(painter.layer_id());
            // (The GPU's lines and markers see to theirs.)
            let ours = list.all_entries().skip(from).filter(|s| !matches!(s.shape, egui::Shape::Callback(_)));
            let ours: Vec<_> = ours.cloned().collect();
            for dx in copies {
                for s in &ours {
                    let mut shape = s.shape.clone();
                    shape.translate(vec2((dx / self.ppp) as f32, 0.0));
                    list.add(s.clip_rect, shape);
                }
            }
        });
    }
}

/// `p` on a map that repeats every `turn` points, moved to its copy nearest to `to`.
pub fn toward(turn: Option<f32>, p: Pos2, to: Pos2) -> Pos2 {
    let turns = turn.map_or(0.0, |t| ((to.x - p.x) / t).round() * t);
    // Exactly itself where it is already.
    if turns == 0.0 { p } else { p + vec2(turns, 0.0) }
}

/// Between the ground and the screen, in 2D or 3D.
#[derive(Clone, Copy)]
pub struct Space<'a> {
    pub rect: Rect,
    /// Where a world point at an altitude (m MSL) is; None: behind the 3D camera, or the globe.
    pub screen: &'a dyn Fn([f64; 2], f64) -> Option<Pos2>,
    /// The ground at a place on the screen; None: the sky, or beside the globe.
    pub ground: &'a dyn Fn(Pos2) -> Option<LatLon>,
    /// In 3D, where what is dragged is drawn above the ground: the place at this height that is seen
    /// there. Shift+drag goes up and down.
    pub raised: Option<&'a dyn Fn(Pos2, Above) -> Option<LatLon>>,
    /// How wide the world is on a flat map, points: it repeats, and `screen` has the copy in the middle.
    pub turn: Option<f32>,
}

/// How high something is, m.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Above {
    Ground(f64),
    Sea(f64),
}

impl Space<'_> {
    /// Where something this high is when it is seen there.
    fn at(&self, p: Pos2, above: Above) -> Option<LatLon> {
        self.raised.map_or_else(|| (self.ground)(p), |f| f(p, above))
    }

    /// A place on the screen in each copy of the world in view.
    fn copies(&self, p: Pos2) -> impl Iterator<Item = Pos2> + use<> {
        let turn = self.turn.unwrap_or(0.0);
        let n = self.turn.map_or(0, |t| repeats(f64::from(t), f64::from(self.rect.width())));
        (-n..=n).map(move |k| p + vec2(k as f32 * turn, 0.0))
    }
}

/// What a map is shown with beside the plan.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// The lists as read from the selected vehicle, which of them were, and what follows from them.
    pub vehicle: &'a Plan,
    pub read: [bool; 3],
    pub of_vehicle: &'a Analysis,
    pub of_plan: &'a Analysis,
    /// The vehicle's: what it changes in a list it stores.
    pub firmware: Firmware,
    pub homes: &'a Homes,
    /// Pointed at in the Mission Graph.
    pub graph: Option<LatLon>,
}

impl<'a> Shown<'a> {
    /// The mission Antenna LOS checks: the plan being edited; watching a flight the vehicle's, and
    /// the plan while that isn't read.
    pub fn sighted(&self, editing: bool) -> &'a Analysis {
        if !editing && self.read[0] { self.of_vehicle } else { self.of_plan }
    }
}

/// What the mouse can take hold of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Home,
    /// By row of its list.
    Row(usize),
    Fence(usize),
    FenceRadius(usize),
    Rally(usize),
    /// A survey's corner (point, center, edge).
    Survey(u32, usize),
    Station(u32),
    /// A runway's end (0: the threshold).
    Runway(u32, End),
    /// A corner of the overlay's shape selected.
    Corner(plan::Corner),
    /// The `+` of the leg to this row.
    Plus(usize),
    /// The `+` after this corner, of a fence polygon or a survey.
    FencePlus(usize),
    SurveyPlus(u32, usize),
    CornerPlus(plan::Corner),
}

impl Hit {
    fn is_plus(self) -> bool {
        matches!(self, Self::Plus(_) | Self::FencePlus(_) | Self::SurveyPlus(..) | Self::CornerPlus(_))
    }

    /// The list it is of, and its row there.
    pub fn row(self) -> Option<(MissionKind, usize)> {
        match self {
            Self::Row(r) => Some((MissionKind::Mission, r)),
            Self::Fence(r) | Self::FenceRadius(r) => Some((MissionKind::Fence, r)),
            Self::Rally(r) => Some((MissionKind::Rally, r)),
            _ => None,
        }
    }

    /// The element it is (of).
    pub fn element(self) -> Option<Element> {
        match self {
            Self::Home => Some(Element::Home),
            Self::Survey(id, _) | Self::SurveyPlus(id, _) => Some(Element::Survey(id)),
            Self::Station(id) => Some(Element::Station(id)),
            Self::Runway(id, _) => Some(Element::Runway(id)),
            Self::Corner(c) | Self::CornerPlus(c) => Some(Element::Overlay(c.of.overlay)),
            _ => None,
        }
    }

    /// It is clicked, but not dragged.
    fn is_locked(self, plan: &Plan) -> bool {
        self.element().is_some_and(|e| plan.is_locked(e))
    }

    /// Half the size it is caught in.
    fn reach(self) -> f32 {
        match self {
            Self::Home | Self::Row(_) | Self::Rally(_) => RADIUS + 2.0,
            Self::Station(_) => 12.0,
            Self::Runway(..) => 12.0,
            Self::Plus(_) | Self::FencePlus(_) | Self::SurveyPlus(..) | Self::CornerPlus(_) => 11.0,
            Self::Fence(_) | Self::Survey(..) | Self::Corner(_) => 9.0,
            Self::FenceRadius(_) => 8.0,
        }
    }
}

struct Grip {
    hit: Hit,
    at: LatLon,
    world: [f64; 2],
    /// m MSL, in 3D.
    alt: f64,
    screen: Option<Pos2>,
    /// A waypoint made from a survey's settings, or a loiter's entry point: on the path, and in a
    /// box round it, but with no marker to take hold of.
    made: bool,
}

/// A `+`, and the ends of the line it is on.
struct Plus {
    hit: Hit,
    /// Of a fence polygon to stay out of.
    keep_out: bool,
    world: [f64; 2],
    alt: f64,
    ends: [([f64; 2], f64); 2],
}

/// A drag in progress. `off`: from what it holds to the pointer, on the screen.
#[derive(Clone)]
enum Drag {
    /// The mission's selected waypoints, held by this one, which was last put there.
    Rows(Uid, Vec2, LatLon),
    /// One waypoint (None: home), as its locks let it.
    Point(Option<Uid>, Vec2),
    Item(MissionKind, Uid, Vec2),
    Radius(Uid),
    Survey {
        id: u32,
        corner: usize,
        off: Vec2,
        /// The mission's revision the corner's number is of: undone or loaded meanwhile, the drag ends.
        of: u64,
    },
    /// `of`: the plan's revision the corner's number is of.
    Corner {
        c: plan::Corner,
        off: Vec2,
        of: u64,
    },
    Station(u32, Vec2),
    Runway(u32, End, Vec2),
    /// Of the screen: a box's two corners, or a lasso's points.
    Box(Pos2, Pos2),
    Lasso(Vec<Pos2>),
}

/// A drag with Shift in 3D: what is held goes up and down, or a fence circle grows and shrinks.
struct Lift {
    /// Where the pointer was as it began, and the value then, m.
    from: Pos2,
    base: f64,
    way: Way,
    /// Changed in steps of this, m: tenths where a meter is wide on the screen.
    step: f64,
    /// Meters changed so far.
    by: f64,
    /// It was said that it can't be.
    refused: bool,
    /// Where the pointer is, and the value now.
    tip: (Pos2, String),
}

/// The line on the screen along which a thing goes up. In perspective it leans, and low in a view from
/// above it even points down.
struct Way {
    dir: Vec2,
    /// Meters for a point along it, where the thing was.
    per_point: f64,
    /// How that changes along it: less towards the eye, more away from it.
    bend: f64,
}

impl Way {
    /// Of a thing at a world point, m MSL. `up`: it goes up; else it only grows (a circle).
    fn new(space: &Space<'_>, at: LatLon, alt: f64, up: bool) -> Self {
        const STEP: f64 = 10.0;
        let start = (space.screen)(world_past(at.0, at.1), alt);
        // Points on the screen for a meter that way.
        let scale = |p: Option<Pos2>| start.zip(p).map_or(0.0, |(a, b)| f64::from(a.distance(b)) / STEP);
        let high = scale((space.screen)(world_past(at.0, at.1), alt + STEP));
        let beside = [0.0, 90.0].map(|bearing| {
            let p = destination(at, bearing, STEP);
            scale((space.screen)(world_past(p.0, p.1), alt))
        });
        let wide = beside[0].max(beside[1]).max(high);
        // Seen from right above, up is no way on the screen: there the mouse's own up is.
        let flat = Self {
            dir: vec2(0.0, -1.0),
            per_point: if wide > 1e-6 { 1.0 / wide } else { 1.0 },
            bend: 0.0,
        };
        if !up || high < 0.15 * wide || high < 1e-6 {
            return flat;
        }
        Self::along(space, world_past(at.0, at.1), alt, 40.0 / high).unwrap_or(flat)
    }

    /// From where it is seen `h` meters higher and lower. After m meters it is
    /// `k m / (1 + c m)` points along: `per_point` is 1 / k, `bend` c / k.
    fn along(space: &Space<'_>, world: [f64; 2], alt: f64, mut h: f64) -> Option<Self> {
        let seen = |m: f64| (space.screen)(world, alt + m);
        let start = seen(0.0)?;
        // Not behind the eye.
        for _ in 0..12 {
            if let Some((a, b)) = seen(h).zip(seen(-h)) {
                let dir = (a - b).normalized();
                let [up, down] = [a, b].map(|p| f64::from((p - start).dot(dir)));
                if up > 0.0 && down < 0.0 {
                    return Some(Self {
                        dir,
                        per_point: (1.0 / up - 1.0 / down) * h / 2.0,
                        bend: (1.0 / up + 1.0 / down) / 2.0,
                    });
                }
            }
            h /= 2.0;
        }
        None
    }

    /// Meters up to the place on the line nearest to the pointer, moved by this.
    fn meters(&self, moved: Vec2) -> f64 {
        // Far from the eye the line ends on the screen, however long it is: from here on evenly.
        const LEAST: f64 = 0.3;
        let s = f64::from(moved.dot(self.dir));
        s * self.per_point / (1.0 - self.bend * s).max(LEAST)
    }
}

/// Whether the map is worked with a finger or a pen, which shows every `+`, until a mouse is used on it.
struct Finger {
    on: bool,
    /// When it last touched the map.
    at: f64,
}

impl Default for Finger {
    fn default() -> Self {
        Self {
            // Nothing used yet: on a device with a touch screen there may never be a mouse.
            on: platform::touch_screen(),
            at: f64::NEG_INFINITY,
        }
    }
}

impl Finger {
    /// `over`: the pointer is over the map, which is at `rect`.
    fn follow(&mut self, events: &[egui::Event], now: f64, rect: Rect, over: bool) {
        /// What a finger did can come once more as a mouse's.
        const ECHO: f64 = 0.5;
        use egui::Event::{PointerButton, PointerMoved, Touch};
        if events.iter().any(|e| matches!(e, Touch { pos, .. } if rect.contains(*pos))) {
            (self.on, self.at) = (true, now);
        } else if over && now - self.at > ECHO && events.iter().any(|e| matches!(e, PointerMoved(_) | PointerButton { .. })) {
            self.on = false;
        }
    }
}

#[derive(Default)]
pub struct MissionLayer {
    /// On MISSION: the plan can be changed.
    pub editing: bool,
    /// Which map it is, for the tool in hand.
    pub id: u64,
    pub lists: Lists,
    /// The vehicle's lists, and the plan's.
    layers: [PlanLayer; 2],
    grips: Vec<Grip>,
    plusses: Vec<Plus>,
    grips_of: Option<u64>,
    /// The vehicle's waypoints and home, and where they are on the screen.
    theirs: Vec<Grip>,
    theirs_of: Option<u64>,
    drag: Option<Drag>,
    lift: Option<Lift>,
    drags: u64,
    /// It lit the leg pointed at.
    lit: bool,
    pub(crate) menu: Option<crate::mission::map_menu::At>,
    /// A menu of the tools is open: the click on the map that closes it does nothing else.
    pub(crate) tools_open: bool,
    /// The tool each of those menus had in hand last: a click on its button picks that one up.
    pub(crate) tools_last: [Option<Tool>; 4],
    set: MarkerSet,
    /// What `set` was made for.
    drawn: Option<u64>,
    finger: Finger,
    /// The `+` shown (near the mouse, or all), each with `Plus::keep_out`.
    near: Vec<(Hit, Pos2, bool)>,
    /// The one of them right under it.
    pointed: Option<Hit>,
    /// [`Space::turn`] of the map as it was drawn last.
    turn: Option<f32>,
}

fn hash(of: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

impl MissionLayer {
    /// Whether the plan is edited on it. True: a drag was cut off.
    pub fn show(&mut self, editing: bool) -> bool {
        let dragged = self.editing != editing && self.drag.is_some();
        if self.editing != editing {
            self.editing = editing;
            (self.drag, self.menu) = (None, None);
            self.tools_open = false;
            self.lift = None;
            self.renew();
        }
        dragged
    }

    /// Other lists are shown, or in another role: nothing made for the ones before counts.
    pub fn renew(&mut self) {
        (self.grips_of, self.theirs_of, self.drawn) = (None, None, None);
    }

    pub fn tracks(&self) -> impl Iterator<Item = &Track> {
        self.layers.iter().flat_map(PlanLayer::tracks)
    }

    /// What Antenna LOS finds blocked: over every other line.
    pub fn blocked(&self) -> impl Iterator<Item = &Track> {
        self.layers.iter().flat_map(PlanLayer::blocked)
    }

    pub fn tracks_mut(&mut self) -> impl Iterator<Item = &mut Track> {
        self.layers.iter_mut().flat_map(PlanLayer::tracks_mut)
    }

    /// Whether a list of the plan's is drawn.
    fn draws(&self, k: MissionKind) -> bool {
        let show = self.layers[1].show;
        match k {
            MissionKind::Mission => show.mission,
            MissionKind::Fence => show.fence,
            MissionKind::Rally => show.rally,
        }
    }

    /// Take what changed. `heights`: in 3D. True: to be called again soon.
    pub fn sync(&mut self, gpu: &MapGpu, plan: &Plan, s: &Shown<'_>, shown: &layers::Drawn, zoom: [f64; 2], heights: Option<&Heights>) -> bool {
        let a = s.of_plan;
        self.lists
            .update(self.editing, shown.lists, s.vehicle, s.read, plan, s.firmware, a.revision, &|n| a.param(n));
        self.lists.home = s.homes.note();
        let mut more = false;
        for ((p, a, theirs), l) in [(s.vehicle, s.of_vehicle, true), (plan, s.of_plan, false)].into_iter().zip(&mut self.layers) {
            let lists = self.lists.of(theirs);
            l.emphasis = lists.map(|x| x.1);
            [l.show.mission, l.show.fence, l.show.rally] = lists.map(|x| x.0);
            (l.show.surveys, l.show.gcs, l.show.overlays) = (!theirs && shown.surveys, !theirs && shown.gcs, !theirs && shown.overlays);
            l.show.runways = !theirs && self.editing && shown.runways;
            (l.show.marks, l.show.waypoints) = (shown.marks, shown.waypoints);
            // Of the vehicle's mission, or of the plan being edited.
            l.show.expected = shown.expected && theirs != self.editing;
            l.show.leg_lines = shown.leg_lines && theirs != self.editing;
            l.show.los = shown.los && theirs == (!self.editing && s.read[0]);
            // Changed since in this frame: with the next one, when what follows from it is known.
            if a.is_of(p) {
                more |= l.sync(gpu, p, a, theirs, zoom, heights);
            }
        }
        self.take_grips(plan, s, heights);
        more
    }

    fn take_grips(&mut self, plan: &Plan, s: &Shown<'_>, heights: Option<&Heights>) {
        let ground = |lat: f64, lon: f64| heights?.ground_at(lat, lon).map(f64::from);
        let v = self.layers[0].show.mission;
        let of = hash((s.vehicle.revision, v, heights.is_some()));
        // In 3D the ground loads bit by bit.
        if self.theirs_of != Some(of) || heights.is_some() {
            self.theirs_of = Some(of);
            self.theirs = if v { waypoints(s.vehicle, heights.is_some(), &ground) } else { Vec::new() };
        }
        let show = self.layers[1].show;
        let of = hash((
            plan.revision,
            (plan.survey(), plan.shape()),
            plan.draft_revision(),
            show,
            self.editing,
            s.of_plan.revision,
            heights.is_some(),
        ));
        if self.grips_of == Some(of) && heights.is_none() {
            return;
        }
        self.grips_of = Some(of);
        self.grips.clear();
        self.plusses.clear();
        if show.mission {
            self.grips = waypoints(plan, heights.is_some(), &ground);
            if self.editing {
                self.leg_plusses(plan, s.of_plan);
            }
        }
        if !self.editing {
            return;
        }
        // In the order drawn, the top last.
        let on_ground = |p: LatLon| ground(p.0, p.1).unwrap_or(0.0);
        let mut grip = |hit, at: LatLon, alt: f64| {
            self.grips.push(Grip {
                hit,
                at,
                world: world_past(at.0, at.1),
                alt,
                screen: None,
                made: false,
            });
        };
        if show.fence {
            let rows = plan.doc(MissionKind::Fence).rows();
            for (i, r) in rows.iter().enumerate().filter(|(_, r)| plan::has_position(&r.item)) {
                grip(Hit::Fence(i), r.at(), on_ground(r.at()));
                if is_circle(r.item.command) {
                    let edge = destination(r.at(), 90.0, r.item.param1);
                    grip(Hit::FenceRadius(i), edge, on_ground(edge));
                }
            }
        }
        if show.rally {
            for (i, r) in plan.doc(MissionKind::Rally).rows().iter().enumerate() {
                let alt = plan.alt_drawn(&r.item, ground).unwrap_or_else(|| on_ground(r.at()));
                grip(Hit::Rally(i), r.at(), alt);
            }
        }
        if show.gcs {
            for p in plan.gcs().points.iter().filter(|p| !p.hidden) {
                let at = (p.lat, p.lon);
                grip(Hit::Station(p.id), at, on_ground(at) + p.height.max(0.0));
            }
        }
        if show.runways {
            for r in plan.runways().iter().filter(|r| !r.hidden) {
                for (end, at) in runway::ends(r).into_iter().enumerate() {
                    grip(Hit::Runway(r.id, end), at, on_ground(at));
                }
            }
        }
        let survey = shown_survey(plan).filter(|v| show.surveys && !v.locked);
        if let Some(v) = survey {
            for (i, p) in survey_handles(v).iter().enumerate() {
                let at = (p[0], p[1]);
                grip(Hit::Survey(v.id, i), at, on_ground(at));
            }
        }
        if let Some((k, s)) = shown_shape(plan, heights.is_some()).filter(|_| show.overlays) {
            for (ring, points) in rings(s).iter().enumerate() {
                for (i, p) in points.iter().enumerate() {
                    let at = (p[0], p[1]);
                    grip(Hit::Corner(plan::Corner { of: k, ring, i }), at, on_ground(at));
                }
            }
        }
        self.edge_plusses(plan, &on_ground);
        self.edge_plusses_of_shape(plan, heights.is_some(), &on_ground);
    }

    /// Those of the overlay's shape selected.
    fn edge_plusses_of_shape(&mut self, plan: &Plan, three_d: bool, ground: &dyn Fn(LatLon) -> f64) {
        let Some((k, s)) = shown_shape(plan, three_d).filter(|_| self.layers[1].show.overlays) else {
            return;
        };
        for (ring, p) in rings(s).iter().enumerate() {
            let closed = kind_of(s) == plan::ShapeKind::Polygon && p.len() >= 3;
            for (i, (a, b)) in p.iter().zip(p.iter().cycle().skip(1)).enumerate() {
                if i + 1 < p.len() || closed {
                    let hit = Hit::CornerPlus(plan::Corner { of: k, ring, i });
                    self.plusses.push(plus(hit, false, (a[0], a[1]), (b[0], b[1]), ground));
                }
            }
        }
    }

    /// Each leg's `+`, halfway along it: not inside a survey, whose rows come from its settings.
    fn leg_plusses(&mut self, plan: &Plan, a: &Analysis) {
        let survey = |h: Hit| match h {
            Hit::Row(r) => plan.rows().get(r).and_then(|r| r.survey),
            _ => None,
        };
        for [from, to] in self.grips.array_windows() {
            let Hit::Row(row) = to.hit else { continue };
            if survey(from.hit).is_some() && survey(from.hit) == survey(to.hit) {
                continue;
            }
            let line = leg_points(from.at, to.at, a.curves.get(&row).map(Vec::as_slice), a.leg_path);
            let Some((middle, _)) = along_line(&line, 0.5) else { continue };
            self.plusses.push(Plus {
                hit: Hit::Plus(row),
                keep_out: false,
                world: world_past(middle.0, middle.1),
                alt: (from.alt + to.alt) / 2.0,
                ends: [(from.world, from.alt), (to.world, to.alt)],
            });
        }
    }

    /// The `+` of the fence polygons' and the selected survey's edges.
    fn edge_plusses(&mut self, plan: &Plan, ground: &dyn Fn(LatLon) -> f64) {
        let mut edge = |hit: Hit, keep_out: bool, a: LatLon, b: LatLon| self.plusses.push(plus(hit, keep_out, a, b, ground));
        let show = self.layers[1].show;
        if show.fence {
            let mut start = 0;
            for part in plan.doc(MissionKind::Fence).rows().chunk_by(|a, b| a.poly == b.poly) {
                let next = part.iter().cycle().skip(1);
                for (k, (a, b)) in part.iter().zip(next).enumerate().filter(|(_, (a, _))| a.poly.is_some()) {
                    // Closed only once it is an area.
                    if k + 1 < part.len() || k >= 2 {
                        edge(Hit::FencePlus(start + k), !plan::is_inclusion(a.item.command), a.at(), b.at());
                    }
                }
                start += part.len();
            }
        }
        let survey = shown_survey(plan);
        if let Some(v) = survey.filter(|v| show.surveys && !v.locked && v.circle.is_none()) {
            let p: Vec<LatLon> = survey_handles(v).iter().map(|p| (p[0], p[1])).collect();
            let closed = v.line.is_none() && p.len() >= 3;
            for (i, (a, b)) in p.iter().zip(p.iter().cycle().skip(1)).enumerate() {
                if i + 1 < p.len() || closed {
                    edge(Hit::SurveyPlus(v.id, i), false, *a, *b);
                }
            }
        }
    }

    /// Place what can be taken hold of on the screen.
    pub fn place(&mut self, space: &Space<'_>) {
        self.turn = space.turn;
        let waypoints = self.layers[1].show.waypoints;
        for g in self.grips.iter_mut().chain(&mut self.theirs) {
            // Not drawn: nothing to take hold of either.
            let hidden = !waypoints && matches!(g.hit, Hit::Home | Hit::Row(_));
            g.screen = (space.screen)(g.world, g.alt).filter(|_| !hidden);
        }
        // A shape's corners that crowd would hide its line, and couldn't be told apart: closer, there are more.
        let mut last: Option<Pos2> = None;
        for g in self.grips.iter_mut().filter(|g| matches!(g.hit, Hit::Corner(_))) {
            let Some(p) = g.screen else { continue };
            if last.is_some_and(|l| l.distance(p) < CORNERS_APART) {
                g.screen = None;
            } else {
                last = Some(p);
            }
        }
    }

    fn plusses_near(&mut self, plan: &Plan, at: Option<Pos2>, space: &Space<'_>) {
        self.near.clear();
        let all = self.finger.on;
        if !self.editing || selects(self.tool(plan)) || (at.is_none() && !all) {
            return;
        }
        let shows = |m: &Pos2| at.is_some_and(|at| toward(space.turn, *m, at).distance(at) <= REVEAL) || (all && space.rect.contains(*m));
        for p in &self.plusses {
            let Some(m) = (space.screen)(p.world, p.alt).filter(shows) else {
                continue;
            };
            let [a, b] = p.ends.map(|(w, z)| (space.screen)(w, z));
            if a.zip(b).is_some_and(|(a, b)| a.distance(b) >= PLUS_LEG) {
                self.near.push((p.hit, m, p.keep_out));
            }
        }
    }

    pub fn hit(&self, at: Pos2) -> Option<Hit> {
        let near = |hit: Hit, p: Pos2| {
            let d = toward(self.turn, p, at) - at;
            // Tags are boxes, markers round.
            let far = if matches!(hit, Hit::Home | Hit::Row(_)) {
                d.length()
            } else {
                d.x.abs().max(d.y.abs())
            };
            far <= hit.reach()
        };
        if !self.editing {
            return None;
        }
        let grip = self.grips.iter().rev().find(|g| !g.made && g.screen.is_some_and(|p| near(g.hit, p)));
        grip.map(|g| g.hit)
            .or_else(|| self.near.iter().find(|(h, p, _)| near(*h, *p)).map(|(h, ..)| *h))
    }

    /// The pointer is on something of the plan that can be dragged.
    pub fn grabs(&self, map: &Response, plan: &Plan) -> bool {
        let hit = map.hover_pos().filter(|_| self.editing).and_then(|p| self.hit(p));
        hit.is_some_and(|h| !h.is_locked(plan))
    }

    /// The leg under the pointer, by the row it goes to.
    pub fn leg_at(&self, at: Pos2, space: &Space<'_>) -> Option<usize> {
        let l = &self.layers[1];
        l.show.mission.then(|| l.leg_at(at, LEG_NEAR, space.screen, space.turn)).flatten()
    }

    /// The element there that nothing smaller is drawn on: a survey's area, a runway's or an
    /// overlay's lines.
    pub fn element_at(&self, plan: &Plan, at: Pos2, space: &Space<'_>) -> Option<Element> {
        let l = &self.layers[1];
        let line = l.element_at(at, LEG_NEAR, space.screen, space.turn).filter(|e| plan.has_element(*e));
        line.or_else(|| {
            let ground = (space.ground)(at).filter(|_| l.show.surveys)?;
            survey_at(plan, ground).map(Element::Survey)
        })
    }

    /// With the tool in hand a click on a leg is for the leg.
    fn takes_legs(&self, plan: &Plan) -> bool {
        matches!(self.tool(plan), None | Some(Tool::Waypoint)) && self.drawing(plan).is_none()
    }

    /// The mouse on the map, and its keys. True while it drags something of the plan, not the map.
    pub fn edit(&mut self, ui: &egui::Ui, response: &Response, plan: &mut Plan, space: &Space<'_>) -> bool {
        if !self.editing {
            return false;
        }
        self.keys(ui.ctx(), plan);
        let (pointer, m) = (response.hover_pos(), ui.input(|i| i.modifiers));
        let over = response.contains_pointer();
        ui.input(|i| self.finger.follow(&i.events, i.time, response.rect, over));
        self.plusses_near(plan, pointer.or(response.interact_pointer_pos()), space);
        let hovered = pointer.filter(|_| self.drag.is_none());
        let hit = hovered.and_then(|p| self.hit(p));
        self.pointed = hit.filter(|h| h.is_plus());
        let tool = self.tool(plan);
        let picking = matches!(tool, Some(Tool::Center(_) | Tool::Place(_)));
        let mark = hovered.and_then(|p| self.layers[1].mark_at(p, space.turn));
        // With another tool a leg is only in its way.
        let legs = self.takes_legs(plan);
        let leg = hovered.filter(|_| hit.is_none() && mark.is_none() && legs).and_then(|p| self.leg_at(p, space));
        if leg.is_some() || self.lit {
            self.lit = leg.is_some();
            let lit: BTreeSet<usize> = leg.into_iter().collect();
            if plan.lit_legs.1 != lit {
                plan.lit_legs.1 = lit;
                ui.ctx().request_repaint();
            }
        }
        if let Some(text) = hovered.and_then(|p| self.layers.iter().rev().find_map(|l| l.label_at(p, space.turn))) {
            response.clone().on_hover_text_at_pointer(text);
        }
        if picking || selects(tool) {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        } else if hit.is_some() || mark.is_some() || leg.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }

        if let Some(p) = response.interact_pointer_pos().filter(|_| response.clicked() && !self.tools_open) {
            let before = plan.revision;
            self.clicked(plan, p, mark, m, space);
            if plan.revision != before {
                ui.ctx().request_repaint();
            }
        }
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            self.start_drag(m, plan, space, from);
        }
        // Ended by a frame that didn't see it stop (the window lost the mouse).
        if !response.dragged() && !response.drag_stopped() && self.drag.take().is_some() {
            plan.end_live();
        }
        if self.drag.is_none() {
            self.lift = None;
            return false;
        }
        if let Some(p) = response.interact_pointer_pos() {
            self.dragged(plan, space, p, response.drag_stopped(), m);
        }
        if response.drag_stopped() {
            (self.drag, self.lift) = (None, None);
            plan.end_live();
        }
        ui.ctx().request_repaint();
        true
    }

    fn clicked(&mut self, plan: &mut Plan, p: Pos2, mark: Option<Uid>, m: egui::Modifiers, space: &Space<'_>) {
        let tool = self.tool(plan);
        if matches!(tool, Some(Tool::Center(_) | Tool::Place(_))) {
            if let Some(at) = (space.ground)(p) {
                self.click_ground(plan, at, None);
            }
            return;
        }
        if selects(tool) {
            if !m.command {
                plan.unselect_all();
            }
            return;
        }
        if let Some(uid) = mark {
            plan.click(MissionKind::Mission, uid, m.command, m.shift);
            return plan.show_list(MissionKind::Mission);
        }
        match self.hit(p) {
            Some(Hit::Home) => return plan.show_list(MissionKind::Mission),
            Some(Hit::Survey(id, _)) => return plan.select_element(Some(Element::Survey(id))),
            Some(Hit::Corner(c)) => return plan.select_shape(c.of),
            Some(Hit::Station(id)) => return plan.select_element(Some(Element::Station(id))),
            Some(Hit::Runway(id, _)) => return plan.select_element(Some(Element::Runway(id))),
            Some(h) if h.is_plus() => {
                self.insert(plan, h, None);
                return;
            }
            Some(h) => {
                if let Some((k, uid)) = h.row().and_then(|(k, r)| Some((k, plan.doc(k).rows().get(r)?.uid))) {
                    plan.click(k, uid, m.command, m.shift);
                    plan.show_list(k);
                }
                return;
            }
            None => {}
        }
        let legs = self.takes_legs(plan);
        if let Some(row) = self.leg_at(p, space).filter(|_| legs) {
            return select_leg(plan, row, m.command);
        }
        if let Some(at) = (space.ground)(p) {
            let under = self.element_at(plan, p, space);
            self.click_ground(plan, at, under);
        }
    }

    /// A `+` clicked, or dragged to `at`: a new point there, which can be dragged on.
    fn insert(&mut self, plan: &mut Plan, h: Hit, live: Option<(LatLon, u64)>) -> Option<Drag> {
        let middle = self.plusses.iter().find(|p| p.hit == h).map(|p| lat_lon(p.world))?;
        let (at, live) = live.map_or((middle, None), |(at, l)| (at, Some(l)));
        let none = Vec2::ZERO;
        match h {
            Hit::Plus(row) => {
                let uid = plan.split_leg(row, at.0, at.1, live);
                Some(Drag::Point(Some(uid), none))
            }
            Hit::FencePlus(row) => {
                let r = plan.doc(MissionKind::Fence).rows().get(row).cloned()?;
                let uid = plan.add_vertex(at.0, at.1, r.poly?, plan::is_inclusion(r.item.command), Some(r.uid), live);
                Some(Drag::Item(MissionKind::Fence, uid, none))
            }
            Hit::SurveyPlus(id, after) => {
                plan.edit_survey(id, live, |v| {
                    survey_rows::add_corner(v, [at.0, at.1], Some(after));
                });
                Some(Drag::Survey {
                    id,
                    corner: after + 1,
                    off: none,
                    of: plan.doc(MissionKind::Mission).revision,
                })
            }
            Hit::CornerPlus(c) => {
                plan.add_shape_corner(c.of, Some(c), at, live);
                Some(Drag::Corner {
                    c: plan::Corner { i: c.i + 1, ..c },
                    off: none,
                    of: plan.revision,
                })
            }
            _ => None,
        }
    }

    fn live(&self) -> u64 {
        u64::MAX - self.drags
    }

    fn start_drag(&mut self, m: egui::Modifiers, plan: &mut Plan, space: &Space<'_>, from: Pos2) {
        self.drags += 1;
        self.lift = None;
        plan.end_live();
        self.drag = match self.tool(plan) {
            Some(Tool::Lasso) => Some(Drag::Lasso(vec![from])),
            Some(Tool::Box) => Some(Drag::Box(from, from)),
            _ => self.hold(m, plan, space, from).or(m.shift.then_some(Drag::Box(from, from))),
        };
        if space.raised.is_some() && m.shift {
            self.begin_lift(plan, space, from);
        }
    }

    fn hold(&mut self, m: egui::Modifiers, plan: &mut Plan, space: &Space<'_>, from: Pos2) -> Option<Drag> {
        let hit = self.hit(from).filter(|h| !h.is_locked(plan))?;
        if hit.is_plus() {
            let above = match hit {
                Hit::Plus(_) => Above::Sea(self.plusses.iter().find(|p| p.hit == hit)?.alt),
                _ => Above::Ground(0.0),
            };
            return self.insert(plan, hit, Some((space.at(from, above)?, self.live())));
        }
        let grip = self.grips.iter().find(|g| g.hit == hit)?;
        let (at, off) = (grip.at, from - grip.screen?);
        if let Some((k, row)) = hit.row() {
            let r = plan.doc(k).rows().get(row)?;
            let uid = r.uid;
            // Made from its survey's settings, or its loiter's.
            if is_made(r) {
                return None;
            }
            if !plan.doc(k).selected().contains(&uid) {
                plan.click(k, uid, m.command, false);
            }
            plan.show_list(k);
            return Some(match (hit, k) {
                (Hit::FenceRadius(_), _) => Drag::Radius(uid),
                (_, MissionKind::Mission) if plan.selected().len() > 1 => Drag::Rows(uid, off, at),
                (_, MissionKind::Mission) => Drag::Point(Some(uid), off),
                _ => Drag::Item(k, uid, off),
            });
        }
        match hit {
            Hit::Home => {
                plan.show_list(MissionKind::Mission);
                Some(Drag::Point(None, off))
            }
            Hit::Survey(id, corner) => {
                plan.select_element(Some(Element::Survey(id)));
                let of = plan.doc(MissionKind::Mission).revision;
                Some(Drag::Survey { id, corner, off, of })
            }
            Hit::Corner(c) => Some(Drag::Corner { c, off, of: plan.revision }),
            Hit::Station(id) => {
                plan.select_element(Some(Element::Station(id)));
                Some(Drag::Station(id, off))
            }
            Hit::Runway(id, end) => {
                plan.select_element(Some(Element::Runway(id)));
                Some(Drag::Runway(id, end, off))
            }
            _ => None,
        }
    }

    /// How high what is held is drawn: over the ground as that is, or at an altitude.
    fn held_above(&self, plan: &Plan) -> Above {
        let row = |k: MissionKind, uid: Uid| {
            let doc = plan.doc(k);
            let i = doc.row_of(uid)?;
            let it = &doc.rows().get(i)?.item;
            let hit = if k == MissionKind::Rally { Hit::Rally(i) } else { Hit::Row(i) };
            Some(if it.frame == plan::TERRAIN {
                Above::Ground(it.z)
            } else {
                Above::Sea(self.grips.iter().find(|g| g.hit == hit)?.alt)
            })
        };
        let above = match self.drag.as_ref() {
            Some(Drag::Point(Some(uid), _) | Drag::Rows(uid, ..)) => row(MissionKind::Mission, *uid),
            Some(Drag::Item(MissionKind::Rally, uid, _)) => row(MissionKind::Rally, *uid),
            Some(Drag::Point(None, _)) => self.grips.iter().find(|g| g.hit == Hit::Home).map(|g| Above::Sea(g.alt)),
            Some(Drag::Station(id, _)) => {
                let s = plan.station(*id);
                s.map(|s| Above::Ground(s.height.max(0.0)))
            }
            _ => None,
        };
        above.unwrap_or(Above::Ground(0.0))
    }

    /// What Shift+drag changes of the thing held: its value now, m, and which grip it is.
    fn liftable(&self, plan: &Plan) -> Option<(f64, Hit)> {
        let item = |k: MissionKind, uid: Uid| {
            let i = plan.doc(k).row_of(uid)?;
            Some((i, &plan.doc(k).rows().get(i)?.item))
        };
        match self.drag.as_ref()? {
            Drag::Point(Some(uid), _) | Drag::Rows(uid, ..) => {
                let (i, it) = item(MissionKind::Mission, *uid)?;
                plan::has_altitude(it).then_some((it.z, Hit::Row(i)))
            }
            Drag::Item(MissionKind::Rally, uid, _) => item(MissionKind::Rally, *uid).map(|(i, it)| (it.z, Hit::Rally(i))),
            Drag::Item(MissionKind::Fence, uid, _) => {
                let (i, it) = item(MissionKind::Fence, *uid)?;
                is_circle(it.command).then_some((it.param1, Hit::Fence(i)))
            }
            Drag::Station(id, _) => {
                let s = plan.station(*id)?;
                Some((s.height, Hit::Station(*id)))
            }
            // Home stays on the ground.
            _ => None,
        }
    }

    fn begin_lift(&mut self, plan: &Plan, space: &Space<'_>, from: Pos2) {
        let Some((base, hit)) = self.liftable(plan) else { return };
        let Some(grip) = self.grips.iter().find(|g| g.hit == hit) else { return };
        let way = Way::new(space, grip.at, grip.alt, !matches!(hit, Hit::Fence(_)));
        let step = if way.per_point < 0.25 { 0.1 } else { 1.0 };
        self.lift = Some(Lift {
            from,
            base,
            way,
            step,
            by: 0.0,
            refused: false,
            tip: (from, self.lift_text(plan, step)),
        });
    }

    fn lift_text(&self, plan: &Plan, step: f64) -> String {
        let Some((value, hit)) = self.liftable(plan) else { return String::new() };
        let u = units::saved();
        let digits = if step < 1.0 { 1 } else { 0 };
        let alt = u.format(Quantity::Alt, value, digits);
        match hit {
            Hit::Fence(_) => tr!("Radius {radius}", radius = u.format(Quantity::Dist, value, digits)),
            Hit::Station(_) => tr!("Antenna {height} above the ground", height = alt),
            _ => {
                let frame = hit.row().and_then(|(k, r)| plan.doc(k).rows().get(r)).map_or(0, |r| r.item.frame);
                let name = table::FRAMES.iter().find(|f| f.0 == frame).map(|f| f.2.tr());
                format!("{alt} ({})", name.map_or_else(|| tr!("Frame {frameId}", frameId = frame), Into::into))
            }
        }
    }

    /// What is held goes up or down to the pointer, in its own frame.
    fn lifted(&mut self, plan: &mut Plan, p: Pos2) {
        let live = self.live();
        let Some((drag, l)) = self.drag.as_ref().zip(self.lift.as_mut()) else {
            return;
        };
        let by = (l.way.meters(p - l.from) / l.step).round() * l.step;
        let to = l.base + by;
        if by != l.by {
            match drag {
                Drag::Rows(..) => {
                    plan.raise_selected(by - l.by, live);
                    l.by = by;
                }
                Drag::Point(uid, _) => {
                    let said = plan.said.len();
                    let refused = !plan.edit_point(*uid, None, None, Some(to), Some(live));
                    // Said once, not at every step.
                    if refused && l.refused {
                        plan.said.truncate(said);
                    }
                    l.refused |= refused;
                }
                Drag::Item(MissionKind::Rally, uid, _) => plan.update(MissionKind::Rally, *uid, Some(live), |it| it.z = to),
                Drag::Item(MissionKind::Fence, uid, _) if to > 0.0 => {
                    plan.update(MissionKind::Fence, *uid, Some(live), |it| it.param1 = to);
                }
                Drag::Station(id, _) => {
                    plan.edit_station(*id, Some(live), |s| s.height = to.max(0.0));
                }
                _ => {}
            }
            l.by = by;
        }
        let step = l.step;
        let text = self.lift_text(plan, step);
        if let Some(l) = &mut self.lift {
            l.tip = (p, text);
        }
    }

    /// Shift let go: from here it moves sideways again, without a jump.
    fn end_lift(&mut self, plan: &Plan, p: Pos2) {
        self.lift = None;
        let hit = self.liftable(plan).map(|l| l.1);
        let on_screen = hit.and_then(|h| self.grips.iter().find(|g| g.hit == h)?.screen);
        if let (Some(at), Some(Drag::Rows(_, off, _) | Drag::Point(_, off) | Drag::Item(_, _, off) | Drag::Station(_, off))) = (on_screen, &mut self.drag) {
            *off = p - at;
        }
    }

    fn dragged(&mut self, plan: &mut Plan, space: &Space<'_>, p: Pos2, stopped: bool, m: egui::Modifiers) {
        // Locked meanwhile (its unlocking undone). A survey's and an overlay's end with any change.
        let held = match &self.drag {
            Some(Drag::Point(None, _)) => Some(Element::Home),
            Some(Drag::Station(id, _)) => Some(Element::Station(*id)),
            Some(Drag::Runway(id, ..)) => Some(Element::Runway(*id)),
            _ => None,
        };
        if held.is_some_and(|e| plan.is_locked(e)) {
            (self.drag, self.lift) = (None, None);
            return;
        }
        // Shift pressed or let go on the way: each goes on from where the thing is then.
        if space.raised.is_some() && m.shift && self.lift.is_none() {
            self.begin_lift(plan, space, p);
        }
        if self.lift.is_some() {
            if m.shift {
                return self.lifted(plan, p);
            }
            self.end_lift(plan, p);
        }
        let add = m.command;
        let live = self.live();
        let above = self.held_above(plan);
        let Some(drag) = &mut self.drag else { return };
        // Where the thing itself is then, not the ground behind it.
        let to = |off: &Vec2| space.at(p - *off, above);
        match drag {
            Drag::Rows(_, off, last) => {
                if let Some(now) = to(off).filter(|g| g != last) {
                    plan.shift_selected(now.0 - last.0, now.1 - last.1, live);
                    *last = now;
                }
            }
            Drag::Point(key, off) => {
                if let Some(at) = to(off) {
                    plan.drag_point(*key, at.0, at.1, live);
                }
            }
            Drag::Item(k, uid, off) => {
                if let Some(at) = to(off) {
                    plan.update(*k, *uid, Some(live), |it| (it.x, it.y) = at);
                }
            }
            Drag::Radius(uid) => {
                let doc = plan.doc(MissionKind::Fence);
                let center = doc.row_of(*uid).and_then(|i| doc.rows().get(i)).map(|r| r.at());
                if let Some((c, at)) = center.zip((space.ground)(p)) {
                    // Whole meters, tenths for a small one.
                    let r = distance_m(c, at).max(1.0);
                    let r = if r < 10.0 { (r * 10.0).round() / 10.0 } else { r.round() };
                    plan.update(MissionKind::Fence, *uid, Some(live), |it| it.param1 = r);
                }
            }
            Drag::Survey { id, corner, off, of } => {
                if plan.doc(MissionKind::Mission).revision != *of {
                    self.drag = None;
                    return;
                }
                if let Some(at) = to(off) {
                    plan.drag_survey(*id, *corner, [at.0, at.1], live);
                    *of = plan.doc(MissionKind::Mission).revision;
                }
            }
            Drag::Corner { c, off, of } => {
                if plan.revision != *of {
                    self.drag = None;
                    return;
                }
                if let Some(at) = to(off) {
                    plan.move_shape_corner(*c, at, Some(live));
                    *of = plan.revision;
                }
            }
            Drag::Station(id, off) => {
                if let Some(at) = to(off) {
                    plan.edit_station(*id, Some(live), |s| (s.lat, s.lon) = at);
                }
            }
            Drag::Runway(id, end, off) => {
                if let Some(at) = to(off) {
                    plan.move_runway_end(*id, *end, at, Some(live));
                }
            }
            Drag::Box(from, to) => {
                *to = p;
                if stopped {
                    let r = Rect::from_two_pos(*from, p);
                    self.select_inside(plan, add, |s| space.copies(s).any(|s| r.contains(s)));
                }
            }
            Drag::Lasso(line) => {
                if line.last().is_none_or(|l| l.distance(p) > 3.0) {
                    line.push(p);
                }
                if stopped {
                    let line = std::mem::take(line);
                    self.select_inside(plan, add, |s| space.copies(s).any(|s| inside(&line, s)));
                }
            }
        }
    }

    /// The points inside a box or lasso, of every list drawn; the table then shows the list with
    /// the most of them. Not a locked survey's: Delete would take it with them.
    fn select_inside(&self, plan: &mut Plan, add: bool, inside: impl Fn(Pos2) -> bool) {
        if !add {
            plan.unselect_all();
        }
        for k in KINDS.into_iter().filter(|k| self.draws(*k)) {
            let of = |g: &Grip| {
                let row = g.hit.row().filter(|(of, _)| *of == k && !matches!(g.hit, Hit::FenceRadius(_)))?.1;
                g.screen.filter(|p| inside(*p)).and_then(|_| plan.doc(k).rows().get(row)).map(|r| r.uid)
            };
            let locked = |uid: &Uid| {
                let row = plan.doc(k).row_of(*uid).and_then(|i| plan.doc(k).rows().get(i));
                row.and_then(|r| r.survey).is_some_and(|id| plan.is_locked(Element::Survey(id)))
            };
            let uids: Vec<Uid> = self.grips.iter().filter_map(of).filter(|u| !locked(u)).collect();
            if !uids.is_empty() {
                plan.select_many(k, uids, true);
            }
        }
        let most = KINDS.into_iter().zip(plan.selected_counts()).rev().max_by_key(|(_, n)| *n);
        if let Some((k, _)) = most.filter(|(_, n)| *n > 0) {
            plan.show_list(k);
        }
    }

    /// The numbered markers, for `MarkerSet::paint`. On a flat map they are set again only when what they
    /// show or the zoom changes (which decides what is a dot).
    pub fn markers(&mut self, plan: &Plan, s: &Shown<'_>, view: &View, flat: bool) -> &mut MarkerSet {
        let of = (
            (plan.revision, s.vehicle.revision, self.grips_of, self.theirs_of),
            (plan.selected(), s.vehicle.selected()),
            (view.camera.zoom.to_bits(), view.ppp.to_bits()),
            self.lists.draws[0].both,
            self.layers[1].show.waypoints,
        );
        let of = hash(of);
        if flat && self.drawn == Some(of) {
            return &mut self.set;
        }
        self.drawn = flat.then_some(of);
        let mut set = std::mem::take(&mut self.set);
        set.clear(flat);
        let both = self.lists.draws[0].both;
        // Beside the plan's the vehicle's are dots: only the plan's numbers are the table's.
        markers(&mut set, &self.theirs, s.vehicle, VEHICLE, both, false, view, flat);
        markers(&mut set, &self.grips, plan, PLAN, false, self.editing, view, flat);
        self.set = set;
        &mut self.set
    }

    /// The areas: under the lines. `flat`: neither in 3D nor on a globe.
    pub fn under(&self, painter: &Painter, space: &Space<'_>, flat: bool) {
        self.layers.iter().for_each(|l| l.under(painter, space.screen, flat));
    }

    /// Antenna LOS's lines from the ground stations. `flat`: in 2D; `aircraft`: where the vehicle is drawn.
    pub fn sight(&self, s: &Shown<'_>, space: &Space<'_>, flat: bool, aircraft: Option<([f64; 2], f64)>, pointer: Option<Pos2>) -> Sight {
        // What is over the path has a hover text of its own.
        let free = |p: &Pos2| self.hit(*p).is_none() && self.layers.iter().all(|l| l.label_at(*p, self.turn).is_none());
        let pointer = pointer.filter(|p| self.drag.is_none() && free(p));
        Sight::new(&s.sighted(self.editing).los, space.screen, flat, aircraft, pointer)
    }

    pub fn sight_labels(&self, painter: &Painter, response: &Response, s: &Shown<'_>, space: &Space<'_>, sight: Sight) {
        // The plan's stations have their own tags where they can be moved.
        let tags = !self.layers[1].show.gcs;
        sight.labels(painter, response, &s.sighted(self.editing).los, space.screen, tags);
    }

    /// Tags, labels and marks: over the markers.
    pub fn over(&self, painter: &Painter, s: &Shown<'_>, space: &Space<'_>, ground: impl Fn(LatLon) -> f64) {
        self.layers.iter().for_each(|l| l.over(painter, space.screen));
        // The overlay's own color is of its lines; these are to take hold of.
        let corners = self.grips.iter().filter(|g| matches!(g.hit, Hit::Corner(_)));
        for p in corners.filter_map(|g| g.screen) {
            painter.circle(p, 5.0, MARKER, Stroke::new(2.0, Color32::WHITE));
        }
        if self.drag.is_none() {
            for (hit, p, keep_out) in &self.near {
                let color = match hit {
                    Hit::SurveyPlus(..) => theme::of(painter.ctx()).survey,
                    Hit::CornerPlus(_) => Color32::WHITE,
                    Hit::FencePlus(_) if *keep_out => EXCLUSION,
                    Hit::FencePlus(_) => INCLUSION,
                    _ => PLAN,
                };
                let pointed = self.pointed == Some(*hit);
                let (fill, sign) = if pointed {
                    (color, Color32::BLACK)
                } else {
                    (MARKER.gamma_multiply(0.75), color)
                };
                painter.circle(*p, 9.0, fill, Stroke::new(1.5, color));
                let bar = Stroke::new(1.5, sign);
                painter.line_segment([*p - vec2(4.0, 0.0), *p + vec2(4.0, 0.0)], bar);
                painter.line_segment([*p - vec2(0.0, 4.0), *p + vec2(0.0, 4.0)], bar);
            }
        }
        if let Some(p) = s.graph.and_then(|at| (space.screen)(world_past(at.0, at.1), ground(at))) {
            painter.circle_filled(p, 8.0, Color32::from_black_alpha(153));
            painter.circle(p, 6.0, theme::of(painter.ctx()).accent, Stroke::new(2.0, Color32::WHITE));
        }
    }

    /// What the mouse does just now, on the screen and not on the ground: over all else.
    pub fn gesture(&self, painter: &Painter) {
        // Here, not where the mouse is read: the map is painted after that, over it.
        match &self.drag {
            Some(Drag::Box(from, to)) => {
                let r = Rect::from_two_pos(*from, *to);
                painter.rect_filled(r, 0.0, theme::of(painter.ctx()).accent.gamma_multiply(0.15));
                outline(painter, vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]);
            }
            Some(Drag::Lasso(line)) => outline(painter, line.clone()),
            _ => {}
        }
        if let Some(Lift { tip: (at, text), .. }) = &self.lift {
            let t = theme::of(painter.ctx());
            let text = painter.layout_no_wrap(text.clone(), theme::bold(13.0), t.text);
            let r = Rect::from_min_size(*at + vec2(16.0, -12.0), text.size() + vec2(12.0, 8.0));
            painter.rect(r, 4.0, t.bg_panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            painter.galley(r.min + vec2(6.0, 4.0), text, t.text);
        }
    }
}

/// A click on a leg selects its two waypoints (home isn't a row), as in the table.
pub fn select_leg(plan: &mut Plan, row: usize, add: bool) {
    let path = plan.path();
    let Some(k) = path.iter().position(|p| p.row == Some(row)) else { return };
    let ends = path.get(k.saturating_sub(1)..=k).into_iter().flatten().filter_map(|p| p.row);
    let uids: Vec<Uid> = ends.map(|r| plan.uid(r)).collect();
    let only = uids.first().copied().filter(|_| uids.len() == 1 && !add);
    plan.select_many(MissionKind::Mission, uids, add);
    plan.only_leg = only;
    plan.show_list(MissionKind::Mission);
}

/// The selected survey, as dragged; not one that is hidden.
fn shown_survey(plan: &Plan) -> Option<&mcs_mission::missionfile::Survey> {
    plan.survey().and_then(|id| plan.shown_survey(id)).filter(|v| !v.hidden)
}

/// Nearest two corners of a shape can be on the screen, to be taken hold of.
const CORNERS_APART: f32 = 14.0;

/// Most corners of a shape that can be moved on a map: past it they are more than can be told apart, and each
/// is drawn and looked for every frame.
pub const MOST_HANDLES: usize = 500;

/// The overlay's shape selected, if its corners can be moved: in 3D not one that is off the ground, which
/// would be dragged somewhere else than it is drawn.
fn shown_shape(plan: &Plan, three_d: bool) -> Option<(plan::ShapeKey, &mcs_mission::kml::Shape)> {
    let k = plan.shape().filter(|k| plan.overlay(k.overlay).is_some_and(|o| o.visible && !o.locked))?;
    let s = plan.shape_of(k)?;
    (corners(s) <= MOST_HANDLES && !(three_d && is_raised(s))).then_some((k, s))
}

/// The `+` halfway along an edge.
fn plus(hit: Hit, keep_out: bool, a: LatLon, b: LatLon, ground: &dyn Fn(LatLon) -> f64) -> Plus {
    let b = (b.0, crate::mission::geo::unwrap_lon(a.1, b.1));
    let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let end = |p: LatLon| (world_past(p.0, p.1), ground(p));
    Plus {
        hit,
        keep_out,
        world: world_past(middle.0, middle.1),
        alt: ground(middle),
        ends: [end(a), end(b)],
    }
}

/// Home and the waypoints, in order.
fn waypoints(plan: &Plan, three_d: bool, ground: &dyn Fn(f64, f64) -> Option<f64>) -> Vec<Grip> {
    let alt = |row: Option<usize>, at: LatLon| {
        if !three_d {
            return 0.0;
        }
        let own = match row {
            Some(r) => plan.rows().get(r).and_then(|r| plan.alt_drawn(&r.item, ground)),
            None => plan.home().map(|h| h.z).filter(|z| *z != 0.0),
        };
        own.or_else(|| ground(at.0, at.1)).unwrap_or(0.0)
    };
    let grip = |p: plan::PathPoint| Grip {
        hit: p.row.map_or(Hit::Home, Hit::Row),
        at: p.at(),
        world: world_past(p.lat, p.lon),
        alt: alt(p.row, p.at()),
        screen: None,
        made: p.row.and_then(|r| plan.rows().get(r)).is_some_and(|r| r.survey.is_some() || r.entry_point),
    };
    plan.path().into_iter().map(grip).collect()
}

#[allow(clippy::too_many_arguments)]
fn markers(set: &mut MarkerSet, grips: &[Grip], plan: &Plan, color: Color32, dots: bool, editing: bool, view: &View, flat: bool) {
    let mark = Marker {
        at: [0.0; 2],
        text: "",
        radius: RADIUS,
        ring_width: 2.0,
        halo: 0.0,
        fill: MARKER,
        ring: color,
        text_color: color,
    };
    let halo = if editing { RADIUS + 3.5 } else { 0.0 };
    let mut numbered: Option<Pos2> = None;
    for g in grips.iter().filter(|g| !g.made && matches!(g.hit, Hit::Home | Hit::Row(_))) {
        let Some(p) = g.screen else { continue };
        let row = g.hit.row().map(|r| r.1);
        let selected = row.is_some_and(|r| plan.rows().get(r).is_some_and(|r| plan.selected().contains(&r.uid)));
        let here = Marker {
            at: if flat { g.world } else { view.from_center(p) },
            ..mark
        };
        // Where they crowd, some are only dots: a number nobody could read isn't worth drawing.
        if row.is_some() && !selected && (dots || numbered.is_some_and(|n| n.distance(p) < 1.5 * RADIUS)) {
            set.push(Marker {
                radius: if dots { 5.0 } else { 3.5 },
                ring_width: 1.0,
                fill: color,
                ring: Color32::BLACK,
                ..here
            });
            continue;
        }
        numbered = Some(p);
        match row {
            None => set.push(Marker {
                text: "H",
                halo,
                fill: Color32::WHITE,
                ring: HOME,
                text_color: HOME,
                ..here
            }),
            Some(r) => set.push(Marker {
                text: &(r + 1).to_string(),
                halo,
                fill: if selected { color } else { MARKER },
                text_color: if selected { Color32::BLACK } else { color },
                ..here
            }),
        }
    }
}

/// What a box or lasso goes round.
fn outline(painter: &Painter, points: Vec<Pos2>) {
    let accent = theme::of(painter.ctx()).accent;
    painter.add(egui::Shape::closed_line(points.clone(), Stroke::new(3.5, Color32::from_black_alpha(140))));
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.5, accent)));
}

/// Whether a point is inside a loop drawn on the screen.
fn inside(line: &[Pos2], p: Pos2) -> bool {
    let mut odd = false;
    for (a, b) in line.iter().zip(line.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::world;

    /// A finger or a pen shows every + on the map; the mouse, once it is used there, those near it.
    #[test]
    fn a_finger_shows_every_plus() {
        let mut plan = Plan::default();
        for lon in [-87.0, -86.0, -85.0, -84.0] {
            plan.add_waypoint(41.0, lon, true);
        }
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0));
        // 200 points for a degree: the last leg's middle is off the map.
        let screen = |w: [f64; 2], _: f64| Some(Pos2::new(((lat_lon(w).1 + 87.0) * 200.0) as f32, 50.0));
        let space = Space {
            rect,
            screen: &screen,
            ground: &|_| None,
            raised: None,
            turn: None,
        };
        let mut layer = MissionLayer {
            editing: true,
            finger: Finger { on: false, at: 0.0 },
            grips: waypoints(&plan, false, &|_, _| None),
            ..Default::default()
        };
        let analysis = Analysis::new(
            std::sync::Arc::new(crate::heights::FakeHeights),
            &crate::mission::waker(&egui::Context::default()),
        );
        layer.leg_plusses(&plan, &analysis);
        assert_eq!(layer.plusses.len(), 3);
        let mut shown = |events: &[egui::Event], now: f64, at: Option<Pos2>| {
            layer.finger.follow(events, now, rect, at.is_some());
            layer.plusses_near(&plan, at, &space);
            layer.near.len()
        };
        let middle = Pos2::new(100.0, 50.0);
        let mouse = [egui::Event::PointerMoved(middle)];
        let touch = |pos| {
            [egui::Event::Touch {
                device_id: egui::TouchDeviceId(1),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Start,
                pos,
                force: None,
            }]
        };
        assert_eq!(shown(&mouse, 1.0, Some(middle)), 1);
        assert_eq!(shown(&[], 2.0, None), 0);
        assert_eq!(shown(&touch(Pos2::new(0.0, 500.0)), 3.0, None), 0, "beside the map");
        assert_eq!(shown(&touch(Pos2::new(300.0, 90.0)), 4.0, None), 2, "all that are on the map");
        assert_eq!(shown(&mouse, 4.1, Some(middle)), 2, "the finger's own echo");
        assert_eq!(shown(&[], 9.0, None), 2, "they stay when it is lifted");
        assert_eq!(shown(&mouse, 10.0, None), 2, "a mouse beside the map");
        assert_eq!(shown(&mouse, 11.0, Some(middle)), 1);
    }

    /// A map wider than the world shows it more than once: what is on it can be taken hold of in each copy.
    #[test]
    fn found_in_every_copy_of_the_world() {
        let mut plan = Plan::default();
        plan.add_waypoint(10.0, 0.0, true);
        plan.add_waypoint(10.0, 90.0, true);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(1970.0, 800.0));
        let view = View {
            camera: Camera::at(10.0, 0.0, 2.0),
            rect,
            ppp: 1.0,
        };
        let space = Space {
            rect,
            screen: &|w, _| view.screen(w),
            ground: &|p| view.ground(p),
            raised: None,
            turn: view.turn(),
        };
        let mut layer = MissionLayer {
            editing: true,
            grips: waypoints(&plan, false, &|_, _| None),
            ..Default::default()
        };
        layer.layers[1].show.waypoints = true;
        layer.place(&space);
        // The first is in the middle (985), the second 256 to its right, and both 1024 further on either side.
        for (x, row) in [(985.0, 0), (1241.0, 1), (217.0, 1)] {
            assert_eq!(layer.hit(Pos2::new(x, 400.0)), Some(Hit::Row(row)), "{x}");
        }
        assert_eq!(layer.hit(Pos2::new(600.0, 400.0)), None);
        assert_eq!(space.copies(Pos2::new(1241.0, 400.0)).map(|p| p.x).collect::<Vec<_>>(), [217.0, 1241.0, 2265.0]);
    }

    /// The + on a fence polygon's edges are red where the polygon is one to stay out of.
    #[test]
    fn the_plusses_know_which_fence_they_are_of() {
        let mut plan = Plan::default();
        for (poly, inclusion) in [(1, true), (2, false)] {
            for (lat, lon) in [(41.0, -87.0), (41.0, -87.1), (41.1, -87.1)] {
                plan.add_vertex(lat, lon, poly, inclusion, None, None);
            }
        }
        let mut layer = MissionLayer::default();
        layer.edge_plusses(&plan, &|_| 0.0);
        let keep_out: Vec<bool> = layer.plusses.iter().map(|p| p.keep_out).collect();
        assert_eq!(keep_out, [false, false, false, true, true, true]);
    }

    /// The corner a drag put in is undone while it is held: the drag ends, and moves no other one.
    #[test]
    fn a_corners_drag_ends_when_the_plan_changes_meanwhile() {
        let mut plan = Plan::default();
        let area = vec![[41.1, -87.0], [41.1, -87.002], [41.102, -87.002], [41.102, -87.0]];
        let v = survey_rows::new_survey(plan.surveys(), area.clone(), 100.0, 3);
        let id = v.id;
        plan.edit_surveys(None, |all| all.push(v));
        let drag = Drag::Survey {
            id,
            corner: 1,
            off: Vec2::ZERO,
            of: plan.doc(MissionKind::Mission).revision,
        };
        let mut layer = MissionLayer {
            drag: Some(drag),
            ..Default::default()
        };
        let mut to = |plan: &mut Plan, lat: f64| {
            let space = Space {
                rect: Rect::EVERYTHING,
                screen: &|_, _| None,
                ground: &|_| Some((lat, -87.003)),
                raised: None,
                turn: None,
            };
            layer.dragged(plan, &space, Pos2::ZERO, false, egui::Modifiers::NONE);
        };
        to(&mut plan, 41.099);
        to(&mut plan, 41.098);
        assert_eq!(plan.surveys()[0].area[1], [41.098, -87.003], "its own changes don't end it");
        plan.undo();
        to(&mut plan, 41.097);
        assert_eq!(plan.surveys()[0].area, area);
    }

    /// Two points on the screen for a meter up; the ground runs 0.001° a point sideways.
    /// Clicks and drags with the drawing tools, on a map where a point is a thousandth of a degree.
    #[test]
    fn shapes_are_drawn_and_their_corners_dragged() {
        let mut plan = Plan::default();
        plan.set_home(41.5, -87.0, None, None);
        let mut layer = MissionLayer {
            editing: true,
            id: 1,
            ..Default::default()
        };
        let ground = |p: Pos2| Some((41.0 - 0.001 * f64::from(p.y), -87.0 + 0.001 * f64::from(p.x)));
        let space = Space {
            rect: Rect::EVERYTHING,
            screen: &|w, _| {
                let at = lat_lon(w);
                Some(Pos2::new(((at.1 + 87.0) * 1000.0) as f32, ((41.0 - at.0) * 1000.0) as f32))
            },
            ground: &ground,
            raised: None,
            turn: None,
        };
        let none = egui::Modifiers::NONE;
        plan.pick_up(Tool::ShapeLine, 1);
        for x in [0.0, 100.0, 200.0] {
            layer.clicked(&mut plan, Pos2::new(x, 50.0), None, none, &space);
        }
        assert!(plan.escape() && plan.escape());
        let of = plan.shape().unwrap();
        let s = plan.shape_of(of).unwrap().clone();
        assert_eq!((kind_of(&s), corners(&s)), (plan::ShapeKind::Line, 3));

        // Its handles, as `take_grips` makes them.
        let c = plan::Corner { of, ring: 0, i: 1 };
        let p = rings(&s)[0][1];
        layer.grips = vec![Grip {
            hit: Hit::Corner(c),
            at: (p[0], p[1]),
            world: world(p[0], p[1]),
            alt: 0.0,
            screen: Some(Pos2::new(100.0, 50.0)),
            made: false,
        }];
        layer.plusses = vec![plus(Hit::CornerPlus(c), false, (p[0], p[1]), (p[0], p[1] + 0.1), &|_| 0.0)];
        let steps = plan.steps().1;
        layer.start_drag(none, &mut plan, &space, Pos2::new(101.0, 50.0));
        for y in [60.0, 70.0, 80.0] {
            layer.dragged(&mut plan, &space, Pos2::new(101.0, y), false, none);
        }
        plan.end_live();
        let at = rings(plan.shape_of(of).unwrap())[0][1];
        assert!((at[0] - 40.92).abs() < 1e-6 && (at[1] + 86.9).abs() < 1e-6, "{at:?}");
        assert_eq!(plan.steps().1, steps + 1, "one step");
        plan.undo();
        assert_eq!(plan.shape_of(of), Some(&s));
        // Undone while dragged: the drag ends.
        layer.dragged(&mut plan, &space, Pos2::new(101.0, 90.0), false, none);
        assert_eq!(plan.shape_of(of), Some(&s));
        // The `+` makes a corner after this one, dragged on in the same step.
        assert!(layer.insert(&mut plan, Hit::CornerPlus(c), None).is_some());
        assert_eq!(corners(plan.shape_of(of).unwrap()), 4);
    }

    fn in_3d(three_d: bool, plan: &mut Plan, hit: Hit, steps: &[(f32, f32, bool)]) {
        let space = Space {
            rect: Rect::EVERYTHING,
            screen: &|_, alt| Some(Pos2::new(0.0, -2.0 * alt as f32)),
            ground: &|p| Some((41.0, -87.0 + 0.001 * f64::from(p.x))),
            raised: three_d.then_some(&|p, _| Some((41.0, -87.0 + 0.001 * f64::from(p.x)))),
            turn: None,
        };
        let grip = Grip {
            hit,
            at: (41.0, -87.0),
            world: world(41.0, -87.0),
            alt: 0.0,
            screen: Some(Pos2::ZERO),
            made: false,
        };
        let mut layer = MissionLayer {
            editing: true,
            grips: vec![grip],
            ..Default::default()
        };
        let keys = |shift| egui::Modifiers { shift, ..Default::default() };
        layer.start_drag(keys(steps[0].2), plan, &space, Pos2::ZERO);
        for (x, y, shift) in steps {
            layer.dragged(plan, &space, Pos2::new(*x, *y), false, keys(*shift));
        }
        plan.end_live();
    }

    #[test]
    fn what_is_locked_is_not_dragged() {
        let aside = [(5.0, 0.0, false), (9.0, 0.0, false)];
        let mut plan = Plan::default();
        plan.set_home(41.0, -87.0, Some(180.0), None);
        let id = plan.add_station(41.0, -87.0);
        plan.runway_click((41.0, -87.0));
        plan.runway_click((41.0, -86.99));
        for hit in [Hit::Home, Hit::Station(id), Hit::Runway(1, 1)] {
            let e = hit.element().unwrap();
            plan.set_locked(e, true);
            let was = plan.file();
            in_3d(false, &mut plan, hit, &aside);
            in_3d(true, &mut plan, hit, &[(5.0, -20.0, true)]);
            assert_eq!(plan.file(), was, "{hit:?}");
            // Locked again while it is held.
            for shift in [false, true] {
                let drag = match hit {
                    Hit::Station(id) => Drag::Station(id, Vec2::ZERO),
                    Hit::Runway(id, end) => Drag::Runway(id, end, Vec2::ZERO),
                    _ => Drag::Point(None, Vec2::ZERO),
                };
                let mut layer = MissionLayer {
                    drag: Some(drag),
                    ..Default::default()
                };
                let space = Space {
                    rect: Rect::EVERYTHING,
                    screen: &|_, _| None,
                    ground: &|_| Some((41.5, -87.5)),
                    raised: Some(&|_, _| Some((41.5, -87.5))),
                    turn: None,
                };
                layer.dragged(&mut plan, &space, Pos2::ZERO, false, egui::Modifiers { shift, ..Default::default() });
                assert!(layer.drag.is_none() && plan.file() == was, "{hit:?}");
            }
            plan.set_locked(e, false);
            let was = plan.file();
            in_3d(false, &mut plan, hit, &aside);
            assert_ne!(plan.file(), was, "{hit:?}");
        }
    }

    #[test]
    fn shift_and_drag_changes_the_altitude_in_3d() {
        let mut plan = Plan::default();
        plan.add_waypoint(41.0, -87.0, true);
        let was = plan.rows()[0].item.clone();
        let now = |p: &Plan| (p.rows()[0].item.z - was.z, ((p.rows()[0].item.y + 87.0) * 1e6).round());
        in_3d(true, &mut plan, Hit::Row(0), &[(5.0, -20.0, true), (5.0, -40.0, true)]);
        assert_eq!(now(&plan), (20.0, 0.0), "up, not sideways");
        plan.undo();
        assert_eq!(now(&plan), (0.0, 0.0), "one step");
        // Let go of on the way: it moves on from where it is, at its new altitude; and back.
        in_3d(
            true,
            &mut plan,
            Hit::Row(0),
            &[
                (5.0, -20.0, true),
                (5.0, -20.0, false),
                (7.0, -20.0, false),
                (7.0, -10.0, true),
                (9.0, 10.0, true),
            ],
        );
        assert_eq!(now(&plan), (0.0, 2000.0));
        plan.undo();
        in_3d(false, &mut plan, Hit::Row(0), &[(5.0, -20.0, true)]);
        assert_eq!(now(&plan), (0.0, 5000.0), "in 2D as without Shift");
    }

    /// Seen from an eye 500 m up that looks north, level: what is dragged stays under the pointer.
    #[test]
    fn what_is_dragged_in_3d_stays_under_the_pointer() {
        const M: f64 = 111_000.0;

        let screen = |w: [f64; 2], alt: f64| {
            let (lat, lon) = lat_lon(w);
            let (north, east) = ((lat - 41.0) * M, (lon + 87.0) * M);
            (north > 1.0).then(|| Pos2::new((1000.0 * east / north) as f32, (1000.0 * (500.0 - alt) / north) as f32))
        };
        let raised = |p: Pos2, above: Above| {
            let (Above::Sea(alt) | Above::Ground(alt)) = above;
            let north = 1000.0 * (500.0 - alt) / f64::from(p.y);
            (north > 0.0).then(|| (41.0 + north / M, -87.0 + north * f64::from(p.x) / 1000.0 / M))
        };
        let ground = |p: Pos2| raised(p, Above::Ground(0.0));
        let space = Space {
            rect: Rect::EVERYTHING,
            screen: &screen,
            ground: &ground,
            raised: Some(&raised),
            turn: None,
        };

        let mut plan = Plan::default();
        plan.add_waypoint(41.0 + 2000.0 / M, -87.0, true);
        plan.update(MissionKind::Mission, plan.uid(0), None, |it| (it.frame, it.z) = (plan::ABSOLUTE, 200.0));
        let seen = |plan: &Plan| {
            let it = &plan.rows()[0].item;
            screen(world(it.x, it.y), it.z).unwrap()
        };
        let mut layer = MissionLayer {
            editing: true,
            ..Default::default()
        };
        // Taken hold of beside its middle, and kept there.
        let beside = vec2(4.0, 3.0);
        let mut drag = |plan: &mut Plan, to: Pos2, shift: bool| {
            let it = plan.rows()[0].item.clone();
            let at = (it.x, it.y);
            layer.grips = vec![Grip {
                hit: Hit::Row(0),
                at,
                world: world_past(at.0, at.1),
                alt: it.z,
                screen: Some(seen(plan)),
                made: false,
            }];
            let keys = egui::Modifiers { shift, ..Default::default() };
            let start = seen(plan) + beside;
            layer.start_drag(keys, plan, &space, start);
            layer.dragged(plan, &space, start.lerp(to, 0.5), false, keys);
            layer.dragged(plan, &space, to, true, keys);
            plan.end_live();
        };
        let to = Pos2::new(120.0, 250.0);
        drag(&mut plan, to, false);
        assert!(seen(&plan).distance(to - beside) < 0.1, "{:?}", seen(&plan));
        assert_eq!(plan.rows()[0].item.z, 200.0);
        for y in [100.0, 400.0] {
            let (x, was) = (seen(&plan).x, plan.rows()[0].item.clone());
            drag(&mut plan, Pos2::new(x, y), true);
            // To the whole meter, about half a point here.
            assert!((seen(&plan).y - (y - beside.y)).abs() < 0.6, "{:?}", seen(&plan));
            assert_eq!((plan.rows()[0].item.x, plan.rows()[0].item.y), (was.x, was.y));
        }
    }

    /// From an eye 1000 m up that looks north and down: up leans, and points down the screen below
    /// the place right under the eye. The thing goes along it, to the place nearest to the pointer.
    #[test]
    fn up_is_the_way_it_is_on_the_screen() {
        const M: f64 = 111_000.0;
        let (sin, cos) = 60f64.to_radians().sin_cos();
        let screen = |w: [f64; 2], alt: f64| {
            let (lat, lon) = lat_lon(w);
            let (north, east, down) = ((lat - 41.0) * M, (lon + 87.0) * M, 1000.0 - alt);
            let depth = north * cos + down * sin;
            (depth > 1.0).then(|| Pos2::new((1000.0 * east / depth) as f32, (1000.0 * (down * cos - north * sin) / depth) as f32))
        };
        let space = Space {
            rect: Rect::EVERYTHING,
            screen: &screen,
            ground: &|_| None,
            raised: None,
            turn: None,
        };
        let place = |north: f64, east: f64| (41.0 + north / M, -87.0 + east / M);
        for (north, east) in [(900.0, 0.0), (900.0, 700.0), (300.0, -600.0), (-400.0, 200.0)] {
            let at = place(north, east);
            let seen = |alt: f64| screen(world(at.0, at.1), alt).unwrap();
            let way = Way::new(&space, at, 100.0, true);
            for up in [-80.0, 50.0, 400.0] {
                let moved = seen(100.0 + up) - seen(100.0);
                // Beside the line it makes no difference.
                for beside in [0.0, 60.0, -60.0] {
                    let by = way.meters(moved + way.dir.rot90() * beside);
                    assert!((by - up).abs() < 0.5, "{north} {east}: {by} for {up}");
                }
            }
            // No jumps, however far.
            let mut last = way.meters(way.dir * -2000.0);
            for s in -1999..2000 {
                let now = way.meters(way.dir * s as f32);
                assert!(now > last && now - last < 20.0 * way.per_point, "{north} {east}: {last} to {now} at {s}");
                last = now;
            }
        }
        // Right under the eye: up with the mouse, as far as the same way over the ground.
        let way = Way::new(&space, place(0.0, 0.0), 0.0, true);
        assert_eq!(way.dir, vec2(0.0, -1.0));
        // 0.866 east, 0.65 north: away from the middle of the view things are drawn wider.
        assert!((0.6..0.9).contains(&way.per_point), "{}", way.per_point);
    }

    #[test]
    fn shift_and_drag_on_the_others_in_3d() {
        let up = [(5.0, -20.0, true)];
        let mut plan = Plan::default();
        (0..3).for_each(|_| _ = plan.add_waypoint(41.0, -87.0, true));
        let z = |p: &Plan| p.rows().iter().map(|r| r.item.z).collect::<Vec<_>>();
        let was = z(&plan);
        plan.select_many(MissionKind::Mission, [plan.uid(0), plan.uid(1)], false);
        in_3d(true, &mut plan, Hit::Row(0), &up);
        assert_eq!(z(&plan), [was[0] + 10.0, was[1] + 10.0, was[2]], "all selected");

        plan.add_rally(41.0, -87.0);
        let was = plan.doc(MissionKind::Rally).rows()[0].item.clone();
        in_3d(true, &mut plan, Hit::Rally(0), &up);
        let it = &plan.doc(MissionKind::Rally).rows()[0].item;
        assert_eq!((it.z, it.y), (was.z + 10.0, was.y));

        plan.add_circle(41.0, -87.0, false);
        let radius = |p: &Plan| p.doc(MissionKind::Fence).rows()[0].item.param1;
        let was = radius(&plan);
        in_3d(true, &mut plan, Hit::Fence(0), &up);
        assert_eq!(radius(&plan), was + 10.0);
        in_3d(true, &mut plan, Hit::Fence(0), &[(0.0, 1e6, true)]);
        assert_eq!(radius(&plan), was + 10.0, "never below 0");

        let id = plan.add_station(41.0, -87.0);
        let height = |p: &Plan| p.gcs().points[0].height;
        let was = height(&plan);
        in_3d(true, &mut plan, Hit::Station(id), &up);
        assert_eq!(height(&plan), was + 10.0);
        in_3d(true, &mut plan, Hit::Station(id), &[(0.0, 1e6, true)]);
        assert_eq!(height(&plan), 0.0);
    }
}
