//! The Log Map (src/logReview/ReviewMode.tsx): where the vehicle went, as each GPS recorded it and
//! as the EKF estimated it, with a dot on each track at the moment pointed at; the mission in the
//! log and a flag where each item started or was reached; the messages and the bookmarks where the
//! vehicle was. Pointing at any of them points at its moment everywhere, a click keeps it there.

use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Stroke, Ui, pos2, vec2};
use mcs_dataflash::log::{ReviewMissionEvent, ReviewPath};
use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use mcs_vehicle::modes::Firmware;

use crate::camera::{Camera, lat_lon, world_past};
use crate::dock::{Pane, Screen};
use crate::map_edit::Shown;
use crate::map_ui::controls::tool;
use crate::map_ui::layers::{self, Swatch, section};
use crate::map_ui::{MapCx, icons, seen};
use crate::map_view::MapView;
use crate::map_world::MapWorld;
use crate::maps::Maps;
use crate::mission::analysis::{Analysis, Rally};
use crate::mission::holds::Homes;
use crate::motion::Pose;
use crate::plan::Plan;
use crate::review::menu::{MenuAt, passes};
use crate::review::messages::SEVERITY_NAMES;
use crate::review::state::{Bookmark, Level, Review, event_text, fmt_time, item_label, level_of};
use crate::review::summary::{LogFormat, Summary};
use crate::review::{line_color, nearest_on};
use crate::settings::Key;
use crate::terrain::{Orbit, meters_per_world};
use crate::theme::{self, Theme};

/// How near the pointer must be to a track to pick its moment (points).
const PICK: f32 = 12.0;
/// Moments nearer than this are one pass (the EKF and each GPS fly it together), s.
const SAME_PASS_S: f64 = 5.0;
/// Most flags drawn (a long loiter mission can start the same items many times).
const MAX_FLAGS: usize = 500;
/// At most this many messages in the tooltip (then "and N more").
const MAX_TIP: usize = 6;
/// The layers hidden, by id.
const HIDDEN: Key<Vec<String>> = Key::new("omniMap.reviewHidden", Vec::new);
const MISSION: &str = "mission";
const MESSAGES: &str = "messages";
const LEVELS: [(Level, &str, Msg); 3] = [
    (Level::Error, "errors", msg!("Errors")),
    (Level::Warn, "warnings", msg!("Warnings")),
    (Level::Info, "info", msg!("message level" => "Info")),
];

/// Whether a Log Map shows this layer. `hidden`: its own setting.
pub fn shown(hidden: &[String], id: &str) -> bool {
    !hidden.iter().any(|h| h == id)
}

/// What the Layers panel and the tools offer for the log open.
pub struct LogLayers {
    /// This map's setting.
    pub hidden: Key<Vec<String>>,
    /// What Fit shows.
    pub extent: Vec<[f64; 2]>,
    tracks: Vec<TrackLayer>,
    reached: bool,
    open: bool,
    /// The Bookmark tool is down: a click on a track or a dot bookmarks its moment.
    marking: bool,
}

struct TrackLayer {
    id: String,
    label: String,
    color: Color32,
    points: usize,
}

impl LogLayers {
    pub fn new((screen, pane): (Screen, &Pane)) -> Self {
        let [_, copy] = crate::maps::copies_of(screen, pane);
        let hidden = HIDDEN.at(if screen == Screen::Review { &pane.copy } else { &copy });
        // Never seen: as REVIEW's.
        if pane.copy.is_empty() && !hidden.is_saved() {
            hidden.set(&HIDDEN.get());
        }
        Self {
            hidden,
            extent: Vec::new(),
            tracks: Vec::new(),
            reached: false,
            open: false,
            marking: false,
        }
    }

    pub fn tools(&mut self, ui: &mut Ui) {
        let hint = tr!(
            "Bookmark: click a track or a message dot to bookmark its moment (where the track passes more than once, pick the pass). Click again to put the tool down."
        );
        if self.open && tool(ui, icons::BOOKMARK, tr!("map tool" => "Bookmark"), self.marking, hint) {
            self.marking = !self.marking;
        }
    }

    pub fn layers(&self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let own = |ui: &mut Ui, id: &str, label: &str, color: Option<Color32>, hint: &str| {
            let mut list = self.hidden.get();
            let mut on = shown(&list, id);
            if layers::switch(ui, &mut on, label, Swatch::of(color), hint).changed() {
                list.retain(|h| h != id);
                if !on {
                    list.push(id.into());
                }
                self.hidden.set(&list);
            }
            on
        };
        if !self.tracks.is_empty() {
            section(ui, tr!("Log tracks"));
            for l in &self.tracks {
                own(
                    ui,
                    &l.id,
                    &l.label,
                    Some(l.color),
                    &tr!("{points} points", points = crate::review::state::count(l.points as u64)),
                );
            }
        }
        section(ui, tr!("On this map"));
        let hint = tr!("The log's mission (as the vehicle stored it, or as last sent in a .tlog)");
        let mission = own(
            ui,
            MISSION,
            tr!("map layer: mission path" => "Mission"),
            Some(Color32::from_rgb(0xff, 0xe1, 0x4d)),
            hint,
        );
        ui.add_enabled_ui(mission, |ui| {
            own(ui, "waypoints", tr!("Waypoints"), None, tr!("Numbered markers at the mission's waypoints"));
            let (label, hint) = if self.reached {
                (
                    tr!("Waypoints reached"),
                    tr!("A numbered flag where the vehicle was as it reached each mission item"),
                )
            } else {
                (
                    tr!("Waypoints started"),
                    tr!("A numbered flag where the vehicle was as it started each mission item"),
                )
            };
            own(ui, "events", label, Some(t.accent), hint);
            let hint = tr!("The mission's ground check: a yellow ! where its path comes within the terrain caution distance of the ground (SETTINGS > General), a red ! where it goes into it. Point at one for why.");
            own(ui, "groundCheck", tr!("Terrain warnings"), None, hint);
        });
        let hint = tr!("A dot where the vehicle was at each message; point at one to read it");
        let messages = own(ui, MESSAGES, tr!("map layer: log messages" => "Messages"), None, hint);
        ui.add_enabled_ui(messages, |ui| {
            for (level, id, label) in LEVELS {
                own(
                    ui,
                    id,
                    label.tr(),
                    Some(level_color(&t, level)),
                    tr!("Whether the messages of this level have a dot"),
                );
            }
        });
        let hint = tr!("A numbered mark where the vehicle was at each of the log's bookmarks");
        own(ui, "bookmarks", tr!("Bookmarks"), Some(t.warn), hint);
        own(
            ui,
            "kml",
            tr!("Overlays"),
            None,
            tr!("The overlay files loaded on the MISSION screen (Overlay)"),
        );
    }
}

fn level_color(t: &Theme, l: Level) -> Color32 {
    match l {
        Level::Error => t.danger,
        Level::Warn => t.warn,
        Level::Info => t.text_muted,
    }
}

/// A track of the log, in the map's coordinates.
struct Flown {
    layer: String,
    color: Color32,
    time: Vec<f64>,
    at: Vec<([f64; 2], f64)>,
}

impl Flown {
    /// Where it was then; None before its first point.
    fn at(&self, t: f64) -> Option<([f64; 2], f64)> {
        let i = self.time.partition_point(|x| *x <= t).checked_sub(1)?;
        let (&(a, alt), from) = (self.at.get(i)?, self.time.get(i)?);
        let (Some((b, to)), Some(until)) = (self.at.get(i + 1), self.time.get(i + 1)) else {
            return Some((a, alt));
        };
        let f = ((t - from) / (until - from).max(1e-9)).clamp(0.0, 1.0);
        let dx = b[0] - a[0];
        Some(([a[0] + (dx - dx.round()) * f, a[1] + (b[1] - a[1]) * f], alt + (to - alt) * f))
    }
}

/// The vehicle's heading and climb are its track's over at least this far, m.
const HEADING_SPAN_M: f64 = 2.0;

impl Flown {
    /// The vehicle then: before the track's start or after its end, there. (Its roll isn't known.)
    fn pose(&self, t: f64) -> Option<Pose> {
        let last = self.at.len().checked_sub(1)?;
        let ([x, y], alt) = self.at(t).or_else(|| self.at.first().copied())?;
        let i = self.time.partition_point(|x| *x <= t).saturating_sub(1);
        let (mut a, mut b) = (i, (i + 1).min(last));
        let m = meters_per_world([x, y]);
        let along = |a: usize, b: usize| {
            let ((p, from), (q, to)) = (self.at.get(a)?, self.at.get(b)?);
            let dx = q[0] - p[0];
            Some([(dx - dx.round()) * m, (p[1] - q[1]) * m, to - from])
        };
        let near = |a, b| along(a, b).is_some_and(|[e, n, _]| e.hypot(n) < HEADING_SPAN_M);
        while near(a, b) && (a > 0 || b < last) {
            b = (b + 1).min(last);
            if near(a, b) {
                a = a.saturating_sub(1);
            }
        }
        let [e, n, up] = along(a, b)?;
        let flat = e.hypot(n);
        let (pitch, yaw) = if flat > 0.0 {
            (up.atan2(flat).to_degrees(), e.atan2(n).to_degrees().rem_euclid(360.0))
        } else {
            (0.0, 0.0)
        };
        let (lat, lon) = lat_lon([x, y]);
        Some(Pose {
            lat,
            lon,
            alt,
            angles: [0.0, pitch, yaw],
        })
    }
}

/// The track the vehicle is placed on: the EKF's, else the first.
fn main_of(flown: &[Flown]) -> Option<&Flown> {
    let ekf = |f: &&Flown| f.layer.strip_prefix("log:").is_some_and(is_ekf);
    flown.iter().find(ekf).or(flown.first())
}

/// The log's track of the EKF, by the message's name.
fn is_ekf(name: &str) -> bool {
    let plain = name.split('[').next().unwrap_or(name);
    ["POS", "vehicle_global_position", "GLOBAL_POSITION_INT"].contains(&plain)
}

/// The EKF's the first line color, each GPS the next ones.
fn flown(paths: &[ReviewPath], t: &Theme) -> Vec<Flown> {
    let mut gps = 0;
    let one = |p: &ReviewPath| {
        let color = if is_ekf(&p.name) {
            0
        } else {
            gps += 1;
            gps
        };
        Flown {
            layer: format!("log:{}", p.name),
            color: line_color(t, color),
            time: p.time.clone(),
            at: p
                .lat
                .iter()
                .zip(&p.lon)
                .zip(&p.alt)
                .map(|((lat, lon), alt)| (world_past(*lat, *lon), *alt))
                .collect(),
        }
    };
    paths.iter().map(one).collect()
}

/// Each time a track (points on the screen, with their times) comes within `PICK` of `p`: how
/// near, and when.
fn passes_of(track: impl Iterator<Item = (Option<Pos2>, f64)>, p: Pos2) -> Vec<(f32, f64)> {
    let mut found = Vec::new();
    let mut best: Option<(f32, f64)> = None;
    let mut last: Option<(Pos2, f64)> = None;
    for (at, t) in track {
        let near = match (last, at) {
            (Some((a, from)), Some(b)) => {
                let (d, f) = nearest_on(a, b, p);
                Some((d, from + (t - from) * f64::from(f)))
            }
            (None, Some(b)) => Some((b.distance(p), t)),
            _ => None,
        };
        match near.filter(|n| n.0 < PICK) {
            Some(n) => best = Some(best.filter(|b| b.0 <= n.0).unwrap_or(n)),
            None => found.extend(best.take()),
        }
        last = at.map(|a| (a, t));
    }
    found.extend(best);
    found
}

/// One moment for each pass, in time order.
fn one_each(mut times: Vec<f64>) -> Vec<f64> {
    times.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for t in times {
        if out.last().is_none_or(|l| t - l >= SAME_PASS_S) {
            out.push(t);
        }
    }
    out
}

/// What the pointer is on.
struct Pointed {
    /// Its moments; the first is shown.
    times: Vec<f64>,
    bookmark: Option<Bookmark>,
    tip: Option<String>,
}

impl Pointed {
    fn at(t: f64, tip: Option<String>) -> Self {
        Self {
            times: vec![t],
            bookmark: None,
            tip,
        }
    }
}

/// How the map was left while it isn't shown: it takes no memory then.
struct Left {
    camera: Camera,
    three_d: Option<Orbit>,
    map_type: String,
}

/// An overlay's id, whether it shows, its color and how many shapes it has.
type OverlayId = (u32, bool, String, usize);

#[derive(Default)]
pub struct LogMap {
    map: Option<MapView>,
    left: Option<Left>,
    plan: Plan,
    /// What follows from it; and the plan edited, which isn't on this map.
    analyses: Option<[Analysis; 2]>,
    none: Plan,
    /// Whose overlays are in it: the plan's revision, and which they were.
    overlays_of: Option<(u64, Vec<OverlayId>)>,
    /// What the lines and the mission were made of: the log, light colors, the layers.
    made: Option<(u64, bool, Vec<String>)>,
    flown: Vec<Flown>,
    /// The log the view was moved to.
    fitted: Option<u64>,
    menu: MenuAt,
    /// The Bookmark tool's click where the track passes more than once: which pass it meant.
    pick: Option<(Pos2, Vec<f64>)>,
    /// This frame.
    drawn: bool,
}

impl LogMap {
    /// After a frame. Not in view: it lets go of its map.
    pub fn rest(&mut self) {
        if !std::mem::take(&mut self.drawn)
            && let Some(m) = self.map.take()
        {
            self.left = Some(Left {
                camera: m.camera,
                three_d: m.three_d.as_ref().map(|t| t.orbit),
                map_type: m.map_type().into(),
            });
            (self.made, self.pick) = (None, None);
        }
    }

    /// The overlay files of `plan`, the one edited, are on this map too.
    pub fn take_overlays(&mut self, plan: &Plan) {
        let of = |p: &Plan| -> Vec<_> { p.overlays().iter().map(|o| (o.id, o.visible, o.color.clone(), o.shapes.len())).collect() };
        let now = (plan.revision, of(plan));
        if self.overlays_of.as_ref() != Some(&now) {
            self.none.show_overlays(plan.overlays());
            self.overlays_of = Some(now);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, at: (Screen, &Pane), r: &mut Review, maps: &mut Maps, cx: &MapCx<'_>) {
        self.drawn = true;
        let rect = ui.available_rect_before_wrap();
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let left = &mut self.left;
        let map = self.map.get_or_insert_with(|| {
            let mut map = MapView::for_log(&maps.world, at, maps.look());
            if let Some(l) = left.take() {
                (map.camera, map.size_px) = (l.camera, [f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp]);
                map.set_map_type(l.map_type);
                if let Some(o) = l.three_d {
                    map.set_three_d(true, &maps.world, ui.ctx());
                    if let Some(t) = &mut map.three_d {
                        t.orbit = o;
                    }
                }
            }
            map
        });
        map.size_px = [f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp];
        let t = theme::of(ui.ctx());
        self.take(r, t, &maps.world);
        let world = &mut maps.world;
        let Some(map) = &mut self.map else { return };
        // Looked at from the moment playing, else the one kept, else the start: the view stays put
        // while the pointer runs along the track.
        let at = r.playhead().or(r.kept_moment()).unwrap_or(0.0);
        let main = main_of(&self.flown);
        let pose = |t| main.and_then(|m| m.pose(t));
        map.log_pose = pose(at).zip(pose(r.cursor.unwrap_or(at))).map(|(a, b)| [a, b]);
        // The item the vehicle was on is lit.
        let on = r.cursor.and_then(|at| {
            let events = r.summary()?.mission_events.iter().filter(|e| e.time <= at);
            events.max_by(|a, b| a.time.total_cmp(&b.time))
        });
        let row = on.and_then(|e| (e.seq as usize).checked_sub(1)).filter(|i| *i < self.plan.rows().len());
        let uid = row.map(|i| self.plan.uid(i));
        self.plan.show_current(uid);
        let heights = &world.height_source;
        let analyses = self
            .analyses
            .get_or_insert_with(|| [0, 1].map(|_| Analysis::new(heights.clone(), &crate::mission::waker(ui.ctx()))));
        let (shown, wake) = (crate::mission::lengths(ui.ctx()), crate::mission::waker(ui.ctx()));
        // The log's vehicle isn't the one connected: no parameters.
        analyses[0].update(&self.plan, None, Rally::Vehicle { read: false }, &shown, &wake);
        analyses[1].update(&self.none, None, Rally::Plan, &shown, &wake);
        let cx = &MapCx {
            shown: Shown {
                vehicle: &self.plan,
                read: [true, false, false],
                of_vehicle: &analyses[0],
                of_plan: &analyses[1],
                firmware: Firmware::Unknown,
                homes: &Homes::default(),
                graph: None,
            },
            ..*cx
        };
        let on = on.map(|e| (e.seq, e.time));

        ui.scope(|ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            let response = map.ui_log(world, ui, rect, &mut self.none, cx);
            let place = |(w, alt): ([f64; 2], f64)| map.place(rect, ppp, w, alt);
            let layer = Layer {
                r,
                t,
                rect,
                plan: &self.plan,
                flown: &self.flown,
                hidden: self.made.as_ref().map_or(&[], |m| &m.2),
                marking: map.log.as_ref().is_some_and(|l| l.marking),
                three_d: map.three_d.is_some(),
                on,
                place: &place,
            };
            let pointer = response.hover_pos().filter(|_| !response.dragged());
            let pointed = layer.draw(ui, pointer);
            if let Some(p) = &pointed {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if let Some(t) = p.times.first() {
                    r.point_at(*t);
                }
                if let (Some(tip), Some(at)) = (&p.tip, pointer) {
                    tooltip(ui, t, rect, at, tip);
                }
            }
            let marking = map.log.as_ref().is_some_and(|l| l.marking);
            if let Some(p) = pointed.as_ref().filter(|_| response.clicked()) {
                if let Some(t) = p.times.first() {
                    r.show_moment(*t);
                }
                if marking && p.bookmark.is_none() {
                    match (one_each(p.times.clone()).as_slice(), pointer) {
                        ([t], _) => r.bookmark_here(*t),
                        (all, Some(at)) => self.pick = Some((at, all.to_vec())),
                        _ => {}
                    }
                }
            }
            if response.secondary_clicked() {
                self.menu = pointed.map_or_else(MenuAt::default, |p| MenuAt {
                    passes: one_each(p.times),
                    bookmark: p.bookmark,
                });
            }
            response.context_menu(|ui| self.menu.ui(ui, r));
            map.controls(world, ui, rect, &mut self.none, cx);
        });
        self.which_pass(ui, r);
        let status = match r.summary() {
            None => tr!("No log open: LOG in the top bar opens one"),
            Some(s) if s.paths.is_empty() => tr!("No positions in this log"),
            _ => return,
        };
        let text = ui.painter().layout_no_wrap(status.into(), FontId::proportional(t.font_size), t.text);
        let back = Rect::from_center_size(pos2(rect.center().x, rect.top() + 22.0), text.size() + vec2(16.0, 6.0));
        let edge = Stroke::new(1.0, t.border);
        ui.painter().rect(back, 4.0, t.bg_panel, edge, egui::StrokeKind::Inside);
        ui.painter().galley(back.center() - text.size() / 2.0, text, t.text);
    }

    fn which_pass(&mut self, ui: &Ui, r: &mut Review) {
        let Some((at, all)) = &self.pick else { return };
        let mut open = true;
        let mut chosen = None;
        egui::Popup::new(ui.scope_id().with("which pass"), ui.ctx().clone(), *at, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .open_bool(&mut open)
            .show(|ui| {
                ui.weak(tr!("Bookmark which pass?"));
                chosen = passes(ui, r, all);
            });
        if let Some(t) = chosen {
            r.bookmark_here(t);
        }
        if chosen.is_some() || !open {
            self.pick = None;
        }
    }

    /// Take the log open: its tracks and mission; the view moves there when it is another one.
    fn take(&mut self, r: &Review, t: Theme, world: &MapWorld) {
        let Some(map) = &mut self.map else { return };
        let of = (r.doc_id, t.light, map.hidden().get());
        if self.made.as_ref() == Some(&of) {
            return;
        }
        let new = self.made.as_ref().is_none_or(|m| m.0 != of.0);
        let s = r.summary();
        self.flown = s.map_or(Vec::new(), |s| flown(&s.paths, &t));
        let on = self.flown.iter().filter(|f| shown(&of.2, &f.layer));
        map.set_lines(world, on.map(|f| (f.color, f.at.iter().map(|(w, alt)| (*w, *alt as f32)).collect())));
        self.plan = Plan::default();
        if let Some(m) = s.and_then(|s| s.mission_plan.clone()).filter(|_| shown(&of.2, MISSION)) {
            self.plan.replace_mission(m);
        }
        map.mission.renew();
        let Some(log) = &mut map.log else { return };
        let labels = s.map_or(&[][..], |s| &s.paths);
        log.tracks = (self.flown.iter().zip(labels))
            .map(|(f, p)| TrackLayer {
                id: f.layer.clone(),
                label: p.label.clone(),
                color: f.color,
                points: f.at.len(),
            })
            .collect();
        log.extent = self.flown.iter().flat_map(|f| f.at.iter().map(|a| a.0)).collect();
        log.reached = s.is_some_and(|s| s.format != LogFormat::Bin);
        log.open = s.is_some();
        log.marking &= log.open;
        self.made = Some(of);
        if new && self.fitted != Some(r.doc_id) && !log.extent.is_empty() {
            self.fitted = Some(r.doc_id);
            let extent = log.extent.clone();
            map.show_points(&extent, 0.0);
        }
    }
}

/// One frame of what is drawn over the map.
struct Layer<'a> {
    r: &'a Review,
    t: Theme,
    rect: Rect,
    plan: &'a Plan,
    flown: &'a [Flown],
    hidden: &'a [String],
    marking: bool,
    three_d: bool,
    /// The mission item started or reached last: its number, and when.
    on: Option<(u32, f64)>,
    place: &'a dyn Fn(([f64; 2], f64)) -> Option<Pos2>,
}

impl Layer<'_> {
    fn main(&self) -> Option<&Flown> {
        main_of(self.flown)
    }

    fn shows(&self, id: &str) -> bool {
        shown(self.hidden, id)
    }

    fn seen(&self, at: ([f64; 2], f64)) -> Option<Pos2> {
        (self.place)(at).filter(|p| seen(self.rect, *p, 20.0))
    }

    /// Draws it all; what the pointer is on.
    fn draw(&self, ui: &Ui, pointer: Option<Pos2>) -> Option<Pointed> {
        let s = self.r.summary()?;
        let painter = ui.painter_at(self.rect);
        let dot = self.messages(&painter, s, pointer);
        // (In 3D the vehicle is there.)
        if !self.three_d {
            self.cursor(&painter);
        }
        let flag = self.flags(&painter, s, pointer);
        let mark = self.marks(&painter, pointer);
        // The one on top.
        let on = mark.or(flag).or_else(|| self.waypoint(s, pointer?)).or(dot);
        on.or_else(|| self.track(pointer?))
    }

    /// The messages where the vehicle was, by level; the latest one at the moment shown is ringed.
    fn messages(&self, painter: &egui::Painter, s: &Summary, pointer: Option<Pos2>) -> Option<Pointed> {
        let main = self.main().filter(|_| self.shows(MESSAGES))?;
        let levels = LEVELS.map(|(l, id, _)| (l, self.shows(id)));
        let has = |l: Level| levels.contains(&(l, true));
        let (mut under, mut now) = (Vec::new(), None);
        for m in s.texts.iter().filter(|m| has(level_of(m.severity))) {
            let Some(at) = main.at(m.time) else { continue };
            let color = level_color(&self.t, level_of(m.severity));
            if self.r.cursor.is_some_and(|c| m.time <= c) {
                now = Some((at, color));
            }
            let Some(p) = self.seen(at) else { continue };
            painter.circle(p, 4.0, color, Stroke::new(1.0, self.t.bg));
            if pointer.is_some_and(|q| q.distance(p) <= 5.0) {
                under.push(m);
            }
        }
        if let Some((at, color)) = now
            && let Some(p) = self.seen(at)
        {
            painter.circle_stroke(p, 9.0, Stroke::new(2.0, color));
        }
        let mut lines: Vec<(f64, String)> = Vec::new();
        for m in under {
            let severity = m.severity.map_or(String::new(), |s| match SEVERITY_NAMES.get(usize::from(s)) {
                Some(n) => format!("{n} "),
                None => format!("{s} "),
            });
            let line = (m.time, format!("{}  {severity}{}", fmt_time(m.time, 1), m.text));
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        let first = lines.first()?.0;
        let more = lines.len().saturating_sub(MAX_TIP);
        let mut tip: Vec<String> = lines.into_iter().take(MAX_TIP).map(|l| l.1).collect();
        if more > 0 {
            tip.push(tr!("and {more} more", more));
        }
        Some(Pointed::at(first, Some(tip.join("\n"))))
    }

    /// A dot on each track at the moment pointed at.
    fn cursor(&self, painter: &egui::Painter) {
        let Some(t) = self.r.cursor else { return };
        for f in self.flown.iter().filter(|f| self.shows(&f.layer)) {
            if let Some(p) = f.at(t).and_then(|at| self.seen(at)) {
                painter.circle(p, 7.0, f.color, Stroke::new(2.0, self.t.text));
            }
        }
    }

    /// Where each mission item started or was reached: a small flag off that point, clear of the
    /// mission's own marker.
    fn flags(&self, painter: &egui::Painter, s: &Summary, pointer: Option<Pos2>) -> Option<Pointed> {
        if !self.shows(MISSION) || !self.shows("events") {
            return None;
        }
        let main = self.main();
        let place = |e: &ReviewMissionEvent| {
            let alt = main.and_then(|m| m.at(e.time)).map_or(0.0, |a| a.1);
            self.seen((world_past(e.lat?, e.lon?), alt))
        };
        let mut found = None;
        let (mut lit, mut rest) = (Vec::new(), Vec::new());
        for e in s.mission_events.iter().filter(|e| e.lat.is_some()).take(MAX_FLAGS) {
            let to = if self.on == Some((e.seq, e.time)) { &mut lit } else { &mut rest };
            to.extend(place(e).map(|p| (e, p)));
        }
        // The one lit on top.
        let lit_from = rest.len();
        for (i, (e, p)) in rest.into_iter().chain(lit).enumerate() {
            let on = i >= lit_from;
            let (back, text) = if on { (self.t.accent, self.t.bg) } else { (self.t.bg_panel, self.t.accent) };
            let foot = p + vec2(6.0, -6.0);
            let flag = self.tag(painter, foot, Align2::LEFT_BOTTOM, &e.seq.to_string(), back, text, self.t.accent, on);
            if pointer.is_some_and(|q| flag.contains(q)) {
                let tip = tr!("{event} at {time}", event = event_text(e), time = fmt_time(e.time, 1));
                found = Some(Pointed::at(e.time, Some(tip)));
            }
        }
        found
    }

    /// The bookmarks (shown with the tool down whatever the layer says: what it adds is seen).
    fn marks(&self, painter: &egui::Painter, pointer: Option<Pos2>) -> Option<Pointed> {
        let main = self.main().filter(|_| self.marking || self.shows("bookmarks"))?;
        let mut found = None;
        for b in self.r.bookmarks() {
            let Some(p) = main.at(b.time).and_then(|at| self.seen(at)) else { continue };
            let t = self.t;
            let mark = self.tag(
                painter,
                p - vec2(0.0, 6.0),
                Align2::CENTER_BOTTOM,
                &b.n.to_string(),
                t.warn,
                t.bg_panel,
                t.bg,
                false,
            );
            if pointer.is_some_and(|q| mark.contains(q)) {
                let tip = tr!(
                    "Bookmark {n} ({time}): click to show it; right-click to play from it or remove it",
                    n = b.n,
                    time = fmt_time(b.time, 1)
                );
                found = Some(Pointed {
                    bookmark: Some(*b),
                    ..Pointed::at(b.time, Some(tip))
                });
            }
        }
        found
    }

    #[expect(clippy::too_many_arguments)]
    fn tag(&self, painter: &egui::Painter, foot: Pos2, anchor: Align2, text: &str, back: Color32, color: Color32, edge: Color32, halo: bool) -> Rect {
        let text = painter.layout_no_wrap(text.into(), theme::bold(10.0), color);
        let rect = anchor.anchor_size(foot, vec2((text.size().x + 8.0).max(16.0), 16.0));
        if halo {
            painter.rect_filled(rect.expand(3.0), 4.0, self.t.bg_panel);
        }
        painter.rect(rect, 3.0, back, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        painter.galley(rect.center() - text.size() / 2.0, text, color);
        rect
    }

    /// The mission's own marker there: the next time it started after the moment kept, so each
    /// click goes on to the next.
    fn waypoint(&self, s: &Summary, p: Pos2) -> Option<Pointed> {
        let path = self.plan.path();
        let alt = |lat, lon| s.mission_plan.as_ref().map_or(0.0, |_| self.near_alt(lat, lon));
        let hit = path.iter().rev().find(|q| {
            let at = (self.place)((world_past(q.lat, q.lon), alt(q.lat, q.lon)));
            at.is_some_and(|a| a.distance(p) <= 13.0)
        })?;
        let row = hit.row?;
        let seq = row as u32 + 1;
        let item = s.mission.iter().find(|i| i.seq == seq);
        let name = item.map_or_else(|| tr!("WP {seq}", seq), |i| item_label(seq, &i.name));
        let events: Vec<_> = s.mission_events.iter().filter(|e| e.seq == seq).collect();
        let first = events.first()?;

        let mut times = events.iter().take(8).map(|e| fmt_time(e.time, 1)).collect::<Vec<_>>().join(", ");
        if events.len() > 8 {
            times += ", …";
        }
        let mut tip = if first.reached {
            tr!("{name} (the mission as stored), reached at {timeList}", name, timeList = times)
        } else {
            tr!("{name} (the mission as stored), started at {timeList}", name, timeList = times)
        };
        if events.len() > 1 {
            tip = format!("{tip}\n{}", tr!("Click: each time in turn"));
        }
        let kept = self.r.kept_moment().unwrap_or(f64::MIN);
        let next = events.iter().find(|e| e.time > kept).unwrap_or(first);
        Some(Pointed::at(next.time, Some(tip)))
    }

    /// The altitude the vehicle had nearest a place: about where a waypoint there is drawn in 3D.
    fn near_alt(&self, lat: f64, lon: f64) -> f64 {
        let w = world_past(lat, lon);
        let away = |a: &&([f64; 2], f64)| (a.0[0] - w[0]).powi(2) + (a.0[1] - w[1]).powi(2);
        let near = self.main().and_then(|m| m.at.iter().min_by(|a, b| away(a).total_cmp(&away(b))));
        near.map_or(0.0, |a| a.1)
    }

    /// Each pass of the tracks shown near the pointer, the nearest first.
    fn track(&self, p: Pos2) -> Option<Pointed> {
        let mut near: Vec<(f32, f64)> = Vec::new();
        for f in self.flown.iter().filter(|f| self.shows(&f.layer)) {
            near.extend(passes_of(f.at.iter().zip(&f.time).map(|(at, t)| ((self.place)(*at), *t)), p));
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        (!near.is_empty()).then(|| Pointed {
            times: near.into_iter().map(|n| n.1).collect(),
            bookmark: None,
            tip: None,
        })
    }
}

/// Beside the pointer, toward the side with more room.
fn tooltip(ui: &Ui, t: Theme, rect: Rect, at: Pos2, text: &str) {
    let mut job = egui::text::LayoutJob::simple(text.into(), FontId::proportional(12.0), t.text, 420.0);
    job.break_on_newline = true;
    let galley = ui.painter().layout_job(job);
    let size = galley.size() + vec2(16.0, 8.0);
    let x = if at.x < rect.center().x { at.x + 14.0 } else { at.x - 14.0 - size.x };
    let y = if at.y < rect.center().y { at.y + 14.0 } else { at.y - 14.0 - size.y };
    let back = Rect::from_min_size(pos2(x, y), size);
    let edge = Stroke::new(1.0, t.border);
    ui.painter().rect(back, 4.0, t.bg_panel, edge, egui::StrokeKind::Inside);
    ui.painter().galley(back.min + vec2(8.0, 4.0), galley, t.text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_log_map_has_its_own_switches() {
        let map = |screen, copy: &str| {
            let pane = Pane {
                panel: crate::dock::Panel::LogMap,
                copy: copy.into(),
            };
            LogLayers::new((screen, &pane)).hidden
        };
        let (one, two) = (map(Screen::User(71), ""), map(Screen::User(71), "log map 2"));
        one.set(&vec![MISSION.into(), "info".into()]);
        assert!(!shown(&one.get(), MISSION) && shown(&one.get(), MESSAGES));
        assert!(shown(&two.get(), MISSION) && shown(&map(Screen::Review, "").get(), "info"));
    }

    #[test]
    fn a_circle_flown_twice_passes_twice() {
        // Once round every 60 s, a point every second.
        let round = |t: f64| {
            pos2(
                100.0 * (t / 60.0 * std::f64::consts::TAU).cos() as f32,
                100.0 * (t / 60.0 * std::f64::consts::TAU).sin() as f32,
            )
        };
        let track = || (0..=115).map(|i| (Some(round(f64::from(i) + 5.0)), f64::from(i) + 5.0));
        let near = passes_of(track(), pos2(0.0, 103.0));
        let times = one_each(near.iter().map(|n| n.1).collect());
        assert_eq!(times.len(), 2);
        assert!((times[0] - 15.0).abs() < 0.1 && (times[1] - 75.0).abs() < 0.1, "{times:?}");
        assert!(passes_of(track(), pos2(0.0, 0.0)).is_empty());
        assert_eq!(one_each(vec![20.0, 1.0, 3.0, 5.9]), [1.0, 20.0]);
    }

    #[test]
    fn between_two_points_of_a_track() {
        let f = Flown {
            layer: String::new(),
            color: Color32::RED,
            time: vec![1.0, 3.0],
            at: vec![([0.1, 0.2], 10.0), ([0.3, 0.2], 20.0)],
        };
        assert!(f.at(0.5).is_none());
        let (w, alt) = f.at(2.0).unwrap();
        assert!((w[0] - 0.2).abs() < 1e-12 && alt == 15.0);
        assert_eq!(f.at(9.0).unwrap().1, 20.0);
        assert!(is_ekf("POS[0]") && !is_ekf("GPS[0]"));
    }
}
