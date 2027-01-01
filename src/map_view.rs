//! The map: vehicles and their tracks over tiles, in 2D or (on request) 3D. The 3D view exists only
//! while it is open.

use mcs_ui::tr;
use std::borrow::Cow;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align2, Color32, FontId, PointerButton, Pos2, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use crate::cache::TileCache;
use crate::camera::{Camera, Globe, MIN_ZOOM, clamp_past, lat_lon, world, world_past};
use crate::data_dir;
use crate::dock::{Pane, Panel, Screen};
use crate::globe::{self, CAP};
use crate::gpu::{TileInstance, Tiles, ViewGpu};
use crate::log_map::LogLayers;
use crate::map_edit::{Above, MissionLayer, Space, View};
use crate::map_ui::coverage::{self, Coverage};
use crate::map_ui::loops::Feed;
use crate::map_ui::overlays::{self, Choice, Loop, Overlay, What};
use crate::map_ui::relief::{self, Relief};
use crate::map_ui::sources::{self, MapType};
use crate::map_ui::view_3d::{self, Mover, Seat};
use crate::map_ui::{self, MapCx, MapUi, adsb, cursor, guided, jump, layers, notes, vehicles};
use crate::map_world::{MapWorld, Offer, Track};
use crate::mission::geo::LatLon;
use crate::mission::kept::last_home;
use crate::mission::layers::{self as lists, Role};
use crate::motion::Pose;
use crate::plan::Plan;
use crate::settings::Key;
use crate::sim::flag::StartFlag;
use crate::stars::ViewStars;
use crate::terrain::{Frame, Look, MAX_DIST, MAX_TILT, MIN_DIST, MIN_TILT, Orbit, Place, Terrain3d};
use crate::terrain_gpu::{GpuAltitudes, Ray, VehicleInstance};
use crate::tiles::{Part, Shown, TileKey};
use crate::units::{self, Quantity, Units};
use mcs_vehicle::vehicle::VehicleClass;

/// Levels above the shown one that are loaded first, to stand in for it.
const COARSE_BY: u8 = 3;

/// One map: where it looks and what it shows. What maps have in common is in [`MapWorld`].
pub struct MapView {
    pub camera: Camera,
    /// FLIGHT: keep the selected vehicle in the center.
    pub follow: bool,
    /// The map type chosen: kept while it isn't offered.
    map_type: String,
    pub(crate) look: Pictures,
    /// While the Terrain overlay shows.
    relief: Option<Relief>,
    /// Its tiles among `instances`.
    relief_tiles: std::ops::Range<usize>,
    /// While its Offline coverage layer shows (2D).
    coverage: Option<Coverage>,
    gpu: ViewGpu,
    stars: ViewStars,
    pub mission: MissionLayer,
    pub sim_start: StartFlag,
    instances: Vec<TileInstance>,
    wanted: Vec<TileKey>,
    pub three_d: Option<Terrain3d>,
    /// The 3D view to open when the map is seen (again): a hidden map holds none.
    closed_3d: Option<Orbit>,
    /// Physical size of the map last drawn.
    pub size_px: [f64; 2],
    /// What lies over it.
    pub over: MapUi,
    /// It shows a flight: a Flight Map, unless the plan is being edited on it (`planning`).
    pub(crate) flight: bool,
    /// A HUD's Synthetic Vision: out of the vehicle always, with no tools but Layers.
    pub(crate) synthetic: bool,
    /// A Flight Map on which "Edit plan" is on, until Done. Not remembered.
    planning: bool,
    ease: Option<Ease>,
    /// Of the vehicles whose first position was shown ([`MapWorld::epoch`]).
    fixed: Option<u64>,
    pub(crate) keys: Keys,
    /// Remember the view.
    keep: bool,
    /// The Log Map (REVIEW): what it shows of the log.
    pub log: Option<LogLayers>,
    /// Its tracks (2D and 3D).
    lines: Vec<Track>,
    /// Where the last 3D picture was taken from.
    frame: Option<Frame>,
    pub(crate) mover: Mover,
    /// How the 3D view was turned when it was left (bearing, tilt): it opens so again.
    turned: Option<[f64; 2]>,
    /// A trial's camera, whatever the setting is.
    pub seat: Option<Seat>,
    /// A trial's globe or flat map, whatever the setting is.
    pub globe: Option<bool>,
    /// In 3D on a map that is no Flight Map: it stays with the vehicle.
    with_vehicle: bool,
    /// The Log Map: the log's vehicle at the moment to look from, and at the one pointed at.
    pub log_pose: Option<[Pose; 2]>,
}

/// The pictures a map shows: its type and what is laid over that, as far as they are offered.
#[derive(Default)]
pub(crate) struct Pictures {
    pub map_type: Option<MapType>,
    pub overlay: Option<Overlay>,
    /// Bottom first.
    pub(crate) layers: Vec<Shown>,
    /// Where the overlay goes among them, and how much it covers.
    at: usize,
    opacity: f32,
    /// The loop's frames among them: which there are, the one shown, and whether all load.
    frames: (Vec<i64>, usize, bool),
    /// Of the frames laid out last (their times, s since 1970): whether all their tiles in view are
    /// there (or have nothing to show).
    loaded: Vec<(i64, bool)>,
    /// The offer, the type and the overlay chosen.
    of: Option<(u64, String, Choice)>,
}

impl Pictures {
    fn new(offer: &Offer, of: (u64, String, Choice)) -> Self {
        let map_type = sources::of(&of.1, &offer.types).cloned();
        let on_chart = map_type.as_ref().is_some_and(|t| t.id == sources::SECTIONAL);
        let overlay = overlays::of(&of.2, &offer.overlays, on_chart).cloned();
        let of_type = map_type.iter().flat_map(|t| &t.layers);
        let mut layers: Vec<_> = of_type.map(|l| Shown::new(l.clone(), 1.0)).collect();
        // Under Google's labels.
        let at = layers.iter().position(|l| l.layer.name == sources::LABELS).unwrap_or(layers.len());
        let opacity = overlay.as_ref().map_or(1.0, |o| of.2.opacity_of(o));
        let tiles = match overlay.as_ref().map(|o| &o.what) {
            Some(What::Tiles(l)) => Some(l.clone()),
            Some(What::Terrain) => Some(relief::TILES),
            _ => None,
        };
        if let Some(l) = tiles {
            layers.insert(at, Shown::new(l, opacity));
        }
        Self {
            at,
            opacity,
            frames: Default::default(),
            loaded: Vec::new(),
            map_type,
            overlay,
            layers,
            of: Some(of),
        }
    }

    /// A loop's frames as they are now, in place of the ones before.
    fn renew_frames(&mut self, feed: &Feed, l: &Loop) {
        let now = (&feed.frames, feed.shown(), feed.playing);
        if (&self.frames.0, self.frames.1, self.frames.2) == now {
            return;
        }
        self.frames = (feed.frames.clone(), now.1, now.2);
        self.layers.retain(|s| !s.layer.name.contains('@'));
        let frames: Vec<_> = feed.layers(l).collect();
        let of = frames.len();
        let shown = frames.into_iter().map(|(layer, on)| Shown {
            of,
            ..Shown::new(layer, if on { self.opacity } else { 0.0 })
        });
        self.layers.splice(self.at..self.at, shown);
    }

    pub(crate) fn terrain(&self) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.what == What::Terrain)
    }
}

/// Saved: a map in 3D, and how it looks.
const ORBITS: [Key<Option<SavedOrbit>>; 2] = [Key::new("omniMap.orbit", || None), Key::new("omniMap.planOrbit", || None)];

/// Every map opens in 2D from here on, whatever it was (the recovery page), and Synthetic Vision is off.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn all_in_2d() {
    let is_3d = |name: &str| {
        let name = name.split_once('@').map_or(name, |n| n.0);
        ORBITS.iter().any(|k| k.name == *name)
    };
    let saved = crate::settings::all();
    crate::settings::put_all(saved.into_keys().filter(|k| is_3d(k)).map(|k| (k, None)));
    crate::hud::background::no_synthetic();
}

/// Where one map keeps what it is, as the app saves it. A Mission Map's first copy has keys apart
/// from the Flight Map's, and so has a first copy on another screen than its own: a window popped
/// out of one screen shows along with the next.
pub(crate) struct Keys {
    follow: Key<bool>,
    view: Key<Option<SavedView>>,
    orbit: Key<Option<SavedOrbit>>,
    map_type: Key<String>,
    /// Zoomed out the 2D map is a globe.
    pub globe: Key<bool>,
    /// What is laid over it, in 2D and in 3D.
    overlay: Key<Choice>,
    overlay_3d: Key<Choice>,
    /// While it shows a flight, and while the plan is edited on it.
    pub hidden: [Key<Vec<String>>; 2],
    pub three_d: Keys3d,
}

/// The 3D view's settings.
pub(crate) struct Keys3d {
    pub hidden: Key<Vec<String>>,
    pub exaggeration: Key<f64>,
    pub ground: Key<String>,
    pub waypoints: Key<bool>,
    /// The expected path and Antenna LOS: in 2D too.
    pub expected: Key<bool>,
    pub los: Key<bool>,
    camera: Key<String>,
    pub hud: Key<bool>,
}

impl Keys3d {
    fn at(copy: &str) -> Self {
        Self {
            hidden: layers::HIDDEN_3D.at(copy),
            exaggeration: layers::EXAGGERATION.at(copy),
            ground: layers::GROUND.at(copy),
            waypoints: layers::WAYPOINTS.at(copy),
            expected: layers::EXPECTED.at(copy),
            los: layers::ANTENNA_LOS.at(copy),
            camera: view_3d::CAMERA.at(copy),
            hud: view_3d::HUD.at(copy),
        }
    }

    /// A HUD's Synthetic Vision.
    fn synthetic(copy: &str) -> Self {
        const HIDDEN: Key<Vec<String>> = Key::new("synthVision.hidden", || vec![layers::TRAIL.id.into()]);
        const EXAGGERATION: Key<f64> = Key::new("synthVision.exaggeration", || 1.0);
        const GROUND: Key<String> = Key::new("synthVision.ground", || "elevation".into());
        const WAYPOINTS: Key<bool> = Key::new("synthVision.waypoints", || true);
        Self {
            hidden: HIDDEN.at(copy),
            exaggeration: EXAGGERATION.at(copy),
            ground: GROUND.at(copy),
            waypoints: WAYPOINTS.at(copy),
            // Not offered there, nor drawn.
            expected: layers::EXPECTED.at(copy),
            los: layers::ANTENNA_LOS.at(copy),
            camera: view_3d::CAMERA.at(copy),
            hud: view_3d::HUD.at(copy),
        }
    }

    fn start_as(&self, other: &Self) {
        self.hidden.set(&other.hidden.get());
        self.exaggeration.set(&other.exaggeration.get());
        self.ground.set(&other.ground.get());
        self.waypoints.set(&other.waypoints.get());
        self.expected.set(&other.expected.get());
        self.los.set(&other.los.get());
        self.camera.set(&other.camera.get());
        self.hud.set(&other.hud.get());
    }

    /// Colors by height in place of the map.
    pub fn elevation(&self) -> bool {
        self.ground.get() != "map"
    }

    fn look(&self, units: &Units) -> Look {
        let hidden = self.hidden.get();
        Look {
            exaggeration: self.exaggeration.get().clamp(1.0, 10.0),
            grid: layers::GRID.shown(&hidden),
            contours: layers::CONTOURS.shown(&hidden),
            elevation: self.elevation(),
            alt_unit: units.convert(Quantity::Alt, 1.0),
        }
    }
}

impl Keys {
    fn new(screen: Screen, pane: &Pane) -> Self {
        let [own, shared] = crate::maps::copies_of(screen, pane);
        let keys = Self::at(pane, &own, &shared);
        if !pane.copy.is_empty() {
            return keys;
        }
        // Never seen: as the one at home.
        let first = Self::at(pane, "", "");
        if !own.is_empty() && !keys.globe.is_saved() {
            keys.view.set(&first.view.get());
            keys.orbit.set(&first.orbit.get());
            keys.map_type.set(&first.map_type.get());
            keys.globe.set(&first.globe.get());
            keys.overlay.set(&first.overlay.get());
            keys.overlay_3d.set(&first.overlay_3d.get());
        }
        if !shared.is_empty() && !keys.follow.is_saved() {
            keys.follow.set(&first.follow.get());
            keys.hidden.iter().zip(&first.hidden).for_each(|(k, of)| k.set(&of.get()));
            keys.three_d.start_as(&first.three_d);
        }
        keys
    }

    /// `shared`: of the names that maps of all kinds use (`crate::maps::copies_of`).
    fn at(pane: &Pane, copy: &str, shared: &str) -> Self {
        const FOLLOW: Key<bool> = Key::new("omniMap.follow", || true);
        const VIEWS: [Key<Option<SavedView>>; 2] = [Key::new("omniMap.view", || None), Key::new("omniMap.planView", || None)];
        const TYPES: [Key<String>; 2] = [Key::new("omniMap.type", String::new), Key::new("omniMap.planType", String::new)];
        const GLOBES: [Key<bool>; 2] = [Key::new("omniMap.globe", || false), Key::new("omniMap.planGlobe", || false)];
        const OVERLAYS: [Key<Choice>; 2] = [
            Key::new("omniMap.overlay", || overlays::FLAT.get()),
            Key::new("omniMap.planOverlay", || overlays::FLAT.get()),
        ];
        const OVERLAYS_3D: [Key<Choice>; 2] = [Key::new("map3d.overlay", Choice::default), Key::new("map3d.planOverlay", Choice::default)];
        let map = pane.panel == Panel::Map;
        fn one<T>(map: bool, [of_map, of_plan]: [T; 2]) -> T {
            if map { of_map } else { of_plan }
        }
        Self {
            follow: FOLLOW.at(shared),
            view: one(map, VIEWS).at(copy),
            orbit: one(map, ORBITS).at(copy),
            map_type: one(map, TYPES).at(copy),
            globe: one(map, GLOBES).at(copy),
            overlay: one(map, OVERLAYS).at(copy),
            overlay_3d: one(map, OVERLAYS_3D).at(copy),
            hidden: [layers::HIDDEN[0].at(shared), layers::HIDDEN[1].at(shared)],
            three_d: Keys3d::at(shared),
        }
    }
}

/// MapLibre counts zoom in tiles of 512 px: one less than here.
const MAPLIBRE_ZOOM: f64 = 1.0;
/// At least this near when centering on a vehicle: at its first position, and on Center.
const FIRST_ZOOM: f64 = 16.0;
const CENTER_ZOOM: f64 = 17.0;

/// The 3D view as it was left.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct SavedOrbit {
    /// Longitude, latitude.
    center: [f64; 2],
    bearing: f64,
    tilt: f64,
    dist: f64,
}

impl SavedOrbit {
    fn of(o: &Orbit) -> Self {
        let (lat, lon) = lat_lon(o.pivot);
        Self {
            center: [lon, lat],
            bearing: o.bearing,
            tilt: o.tilt,
            dist: o.dist,
        }
    }

    fn orbit(&self) -> Option<Orbit> {
        let [lon, lat] = self.center;
        let ok = lat.abs() <= 90.0 && lon.abs() <= 180.0 && (self.bearing + self.tilt + self.dist).is_finite();
        ok.then(|| Orbit {
            pivot: world(lat, lon),
            alt: 0.0,
            bearing: self.bearing.rem_euclid(360.0),
            tilt: self.tilt.clamp(MIN_TILT, MAX_TILT),
            dist: self.dist.clamp(MIN_DIST, MAX_DIST),
        })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct SavedView {
    /// Longitude, latitude.
    center: [f64; 2],
    zoom: f64,
}

impl SavedView {
    fn camera(&self) -> Option<Camera> {
        let ([lon, lat], zoom) = (self.center, self.zoom + MAPLIBRE_ZOOM);
        let ok = lat.abs() <= 90.0 && lon.abs() <= 180.0 && zoom.is_finite();
        ok.then(|| {
            let mut c = Camera::at(lat, lon, MIN_ZOOM);
            // A globe's may be lower; `set_globe` sees to it for a flat map.
            c.set_globe(true);
            c.zoom_at(zoom - c.zoom, [0.0; 2]);
            c
        })
    }

    fn of(c: &Camera) -> Self {
        let (lat, lon) = lat_lon([c.x, c.y]);
        Self {
            center: [lon, lat],
            zoom: c.zoom - MAPLIBRE_ZOOM,
        }
    }
}

/// The view on its way somewhere.
struct Ease {
    from: Camera,
    to: Camera,
    start: Instant,
    s: f64,
}

impl MapView {
    /// `camera`: look there, and remember nothing (benchmarks, trials); else as it was left.
    pub fn new(w: &MapWorld, (screen, pane): (Screen, &Pane), camera: Option<Camera>, map_type: Option<String>) -> Self {
        let (keys, flight) = (Keys::new(screen, pane), pane.panel == Panel::Map);
        let keep = camera.is_none();
        let saved = || Some(keys.map_type.get()).filter(|t| !t.is_empty());
        let map_type = map_type.or_else(saved).unwrap_or_else(|| sources::SAVED.get());
        let left = || keys.view.get().and_then(|v| v.camera());
        // Never moved: at the last home, else Meigs Field, MCS's default location.
        let (lat, lon) = last_home().unwrap_or((41.859_374_7, -87.608_471_8));
        let mut camera = camera.or_else(left).unwrap_or_else(|| Camera::at(lat, lon, 15.0));
        camera.set_globe(keys.globe.get());
        Self {
            camera,
            follow: keep && keys.follow.get(),
            map_type,
            look: Pictures::default(),
            relief: None,
            coverage: None,
            relief_tiles: 0..0,
            gpu: ViewGpu::new(&w.gpu),
            stars: ViewStars::default(),
            mission: MissionLayer::default(),
            sim_start: StartFlag::default(),
            instances: Vec::new(),
            wanted: Vec::new(),
            three_d: None,
            closed_3d: keys.orbit.get().filter(|_| keep).and_then(|o| o.orbit()),
            size_px: [0.0; 2],
            over: MapUi::default(),
            flight,
            synthetic: false,
            planning: false,
            ease: None,
            fixed: (!keep).then_some(w.epoch),
            keys,
            keep,
            log: None,
            lines: Vec::new(),
            frame: None,
            mover: Mover::default(),
            turned: None,
            seat: None,
            globe: None,
            with_vehicle: false,
            log_pose: None,
        }
    }

    /// The Synthetic Vision of a HUD: this copy's.
    pub fn synthetic(w: &MapWorld, copy: &str) -> Self {
        const TYPE: Key<String> = Key::new("synthVision.type", String::new);
        const OVERLAY: Key<Choice> = Key::new("synthVision.overlay", Choice::default);
        let of = Pane {
            panel: Panel::Map,
            copy: copy.into(),
        };
        let (map_type, camera) = (TYPE.at(copy), Camera::at(0.0, 0.0, 15.0));
        let mut map = Self::new(w, (Screen::Flight, &of), Some(camera), Some(map_type.get()).filter(|t| !t.is_empty()));
        (map.synthetic, map.seat) = (true, Some(Seat::Cockpit));
        map.keys.three_d = Keys3d::synthetic(copy);
        (map.keys.map_type, map.keys.overlay_3d) = (map_type, OVERLAY.at(copy));
        map
    }

    /// A HUD over the terrain ahead. Without a position (none yet, or lost) there is none to show:
    /// then the HUD has its own horizon. What was clicked on the HUD.
    pub fn ui_synthetic(&mut self, w: &mut MapWorld, ui: &mut egui::Ui, copy: &str, plan: &mut Plan, cx: &MapCx<'_>) -> Option<Panel> {
        self.mission.show(false);
        self.set_three_d(true, w, ui.ctx());
        let known = cx.vehicle.is_some_and(|v| !crate::hud::draw::no_position(v));
        let pose = self.pose_3d(w, Instant::now()).filter(|_| known);
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let ppp = f64::from(ui.ctx().pixels_per_point());
        self.size_px = [f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp];
        if pose.is_some() {
            self.ui_3d(w, ui, &response, ppp, plan, cx);
        }
        let clicked = cx.hud.0.over_scene(ui, rect, copy, cx.vehicle, cx.hud.1, pose.map(|p| p.angles));
        ui.scope(|ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.layers_button(ui, rect, plan.active(), &w.offer);
        });
        // Folded: the HUD is full.
        let credit = if pose.is_some() { self.credits(&w.plugins) } else { Vec::new() };
        if !credit.is_empty() {
            map_ui::cursor::credit_fold(ui, rect, &credit);
        }
        if self.map_type != self.keys.map_type.get() && self.map_type != sources::SAVED.get() {
            self.keys.map_type.set(&self.map_type);
        }
        clicked
    }

    /// A map opened beside another starts with what that one shows.
    pub fn start_as(&mut self, other: &Self) {
        self.camera = other.camera;
        self.closed_3d = other.three_d.as_ref().map(|t| t.orbit).or(other.closed_3d);
        self.fixed = other.fixed;
        self.set_map_type(other.map_type.clone());
        self.keys.globe.set(&other.keys.globe.get());
        self.set_follow((other.flight || other.planning) && other.follow);
        self.keys.hidden.iter().zip(&other.keys.hidden).for_each(|(k, of)| k.set(&of.get()));
        self.keys.three_d.start_as(&other.keys.three_d);
        self.keys.overlay.set(&other.keys.overlay.get());
        self.keys.overlay_3d.set(&other.keys.overlay_3d.get());
        self.save();
    }

    /// Remember where it was left (at rest: not while it moves with the vehicle).
    pub fn save(&self) {
        if !self.keep {
            return;
        }
        let orbit = self.three_d.as_ref().map(|t| t.orbit).or(self.closed_3d);
        self.keys.view.set(&Some(SavedView::of(&self.shown_view())));
        self.keys.orbit.set(&orbit.as_ref().map(SavedOrbit::of));
        self.keys.map_type.set(&self.map_type);
    }

    /// Not seen now: it keeps no 3D view, only where that looked.
    pub fn hide(&mut self) {
        if let Some(t) = self.three_d.take() {
            self.closed_3d = Some(t.orbit);
        }
    }

    pub fn set_follow(&mut self, on: bool) {
        // While planning it doesn't follow: moving the map then says nothing about after Done.
        if self.follow != on && !self.planning {
            self.follow = on;
            if self.keep {
                self.keys.follow.set(&on);
            }
        }
    }

    pub fn role(&self) -> Role {
        match (&self.log, self.flight) {
            (Some(_), _) => Role::Log,
            (None, true) => Role::Flight,
            (None, false) => Role::Plan,
        }
    }

    fn shows_plugins(&self) -> bool {
        self.three_d.is_none() && lists::plugins(self.role(), &self.hidden().get())
    }

    /// The plan is edited on this Flight Map ("Edit plan").
    pub fn planning(&self) -> bool {
        self.planning
    }

    fn set_planning(&mut self, on: bool) {
        (self.planning, self.flight) = (on, !on);
    }

    /// The setting with the layers hidden now.
    pub(crate) fn hidden(&self) -> &Key<Vec<String>> {
        let [flight, planning] = &self.keys.hidden;
        if let Some(l) = &self.log {
            return &l.hidden;
        }
        if self.flight { flight } else { planning }
    }

    /// The vehicle kept in the center.
    fn following(&self, w: &MapWorld) -> Option<u8> {
        w.selected.filter(|_| self.flight && self.follow)
    }

    /// What it must say of its pictures: under its tools (`left`), and bottom right.
    pub(crate) fn notes(&self, w: &mut MapWorld, ui: &mut egui::Ui, rect: egui::Rect, left: Pos2) {
        let (map, over) = (self.look.map_type.as_ref(), self.look.overlay.as_ref());
        let at = egui::Rect::from_min_max(left, rect.max);
        let b = egui::UiBuilder::new().max_rect(at).layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(b, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            notes::ui(ui, &w.source, &mut w.facts, &mut w.loops, map, over);
        });
        let mut corner = rect.right_bottom() - egui::vec2(8.0, 8.0);
        if let Some(c) = self.coverage.as_ref().filter(|_| self.three_d.is_none()) {
            corner.y = c.legend(ui, corner).top() - 4.0;
        }
        if let Some(r) = &self.relief {
            corner.y = r.legend(ui, corner).top() - 4.0;
        }
        notes::cached_only(ui, &mut w.facts, map, over, corner, self.over.cursor.credit);
    }

    /// What it shows, in 2D.
    pub fn shown_view(&self) -> Camera {
        let orbit = self.three_d.as_ref().map(|t| t.orbit).or(self.closed_3d);
        orbit.map_or(self.camera, |o| o.to_2d(self.size_px[1].max(100.0)))
    }

    /// The vehicles it draws: a Flight Map all of them, a Mission Map the selected one, the Log Map
    /// (a flight of the past) none.
    fn drawn(&self, w: &MapWorld) -> impl Fn(u8) -> bool + use<> {
        let (live, flight, selected) = (self.log.is_none(), self.flight, w.selected);
        move |id| live && (flight || selected == Some(id))
    }

    /// Where the view is, or will be.
    pub fn going_to(&self) -> Camera {
        self.ease.as_ref().map_or(self.camera, |e| e.to)
    }

    pub fn ease_to(&mut self, mut to: Camera, s: f64) {
        to.set_globe(self.camera.globe);
        self.ease = Some(Ease {
            from: self.camera,
            to,
            start: Instant::now(),
            s,
        });
    }

    /// Show this place, as near as now or nearer.
    fn go(&mut self, lat: f64, lon: f64, least: f64) {
        match &mut self.three_d {
            Some(t) => {
                /// From at most this far, m.
                const DIST: f64 = 1500.0;
                let to = world(lat, lon);
                let near = meters_between(t.orbit.pivot, to) < t.radius_m;
                let dist = t.orbit.dist.min(DIST);
                self.mover.go(&mut t.orbit, to, Some(dist), near);
                self.with_vehicle = false;
                self.set_seat(Seat::Orbit);
            }
            None => self.ease_to(Camera::at(lat, lon, self.camera.zoom.max(least)), 0.6),
        }
    }

    /// The vehicle the 3D view can be with: the selected one, the Log Map the log's.
    pub(crate) fn pose_3d(&self, w: &MapWorld, now: Instant) -> Option<Pose> {
        if self.log.is_some() {
            return self.log_pose.map(|p| p[0]);
        }
        w.vehicles.get(&w.selected?)?.motion.shown(now)
    }

    /// Where the 3D view is looked from.
    pub(crate) fn seat(&self, w: &MapWorld) -> Seat {
        if self.pose_3d(w, Instant::now()).is_none() {
            return Seat::Orbit;
        }
        self.seat.unwrap_or_else(|| Seat::of(&self.keys.three_d.camera.get()))
    }

    pub(crate) fn set_seat(&mut self, seat: Seat) {
        if self.seat.is_some() {
            self.seat = Some(seat);
        } else {
            self.keys.three_d.camera.set(&seat.id().into());
        }
    }

    /// Whether the view around a point stays with the vehicle.
    pub(crate) fn with_vehicle(&self) -> bool {
        if self.flight { self.follow } else { self.with_vehicle }
    }

    /// Back to the vehicle; with none: to home.
    pub(crate) fn orbit_vehicle(&mut self, w: &MapWorld, plan: &Plan) {
        let pose = self.pose_3d(w, Instant::now());
        let Some(t) = &mut self.three_d else { return };
        if let Some(p) = pose {
            let at = world(p.lat, p.lon);
            let near = meters_between(t.orbit.pivot, at) < t.radius_m;
            self.mover.go_to_vehicle(&t.orbit, at, p.alt, near);
        } else if let Some((lat, lon)) = plan.home().map(|h| (h.x, h.y)).filter(|h| *h != (0.0, 0.0)).or_else(last_home) {
            let to = world(lat, lon);
            let near = meters_between(t.orbit.pivot, to) < t.radius_m;
            self.mover.go(&mut t.orbit, to, None, near);
        }
        self.with_vehicle = true;
        self.set_follow(true);
    }

    pub fn center_on_vehicle(&mut self, w: &MapWorld) {
        let shown = w.selected.and_then(|id| w.vehicles.get(&id)?.motion.shown(Instant::now()));
        if let Some(p) = shown {
            self.go(p.lat, p.lon, CENTER_ZOOM);
        }
    }

    /// The Log Map (REVIEW): the log's tracks and mission, no vehicles, and nothing remembered.
    /// `look`: where it starts.
    pub fn for_log(w: &MapWorld, at: (Screen, &Pane), look: Option<(Camera, String)>) -> Self {
        let (camera, map_type) = look.unzip();
        let mut map = Self::new(w, at, camera, map_type);
        map.keep = false;
        map.log = Some(LogLayers::new(at));
        map
    }

    /// The Log Map, with the log's mission as `plan`; what else is on it is drawn over it.
    pub fn ui_log(&mut self, w: &mut MapWorld, ui: &mut egui::Ui, rect: egui::Rect, plan: &mut Plan, cx: &MapCx<'_>) -> egui::Response {
        self.mission.show(false);
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        map_ui::quick_click::on(&response, self.mission.grabs(&response, plan));
        let ppp = f64::from(ui.ctx().pixels_per_point());
        if self.three_d.is_some() {
            self.ui_3d(w, ui, &response, ppp, plan, cx);
        } else {
            self.ui_2d(w, ui, &response, ppp, plan, cx);
        }
        let scale = self.three_d.is_none().then(|| cursor::meters_per_point(&self.camera, ppp));
        let credit = self.credits(&w.plugins);
        self.over.cursor.ui(ui, rect, &w.height_source, &credit, scale);
        response
    }

    /// The Log Map's tracks, on no other map.
    pub fn set_lines(&mut self, w: &MapWorld, lines: impl Iterator<Item = (Color32, Vec<([f64; 2], f32)>)>) {
        self.lines = lines
            .map(|(color, points)| {
                let mut l = Track::new(color, 2.5);
                l.append(&w.gpu, &points);
                l
            })
            .collect();
    }

    /// Where a point (altitude: m MSL) is in the picture last drawn in `rect`.
    pub fn place(&self, rect: egui::Rect, ppp: f64, w: [f64; 2], alt: f64) -> Option<Pos2> {
        let Some(f) = self.frame.filter(|_| self.three_d.is_some()) else {
            let camera = self.camera;
            return View { camera, rect, ppp }.screen(w);
        };
        let (p, _) = f.project(f.local(w, alt))?;
        Some(rect.center() + egui::vec2((p[0] / ppp) as f32, (p[1] / ppp) as f32))
    }

    pub fn map_type(&self) -> &str {
        &self.map_type
    }

    pub fn set_map_type(&mut self, id: String) {
        self.map_type = id;
    }

    /// The setting of what is laid over it: a 3D view has its own.
    pub(crate) fn overlay_key(&self) -> Key<Choice> {
        let flat = self.three_d.is_none();
        if flat { &self.keys.overlay } else { &self.keys.overlay_3d }.at("")
    }

    /// Before a frame: what the choices come to now.
    fn renew_look(&mut self, w: &mut MapWorld, ctx: &egui::Context) {
        if self.three_d.is_some() && self.keys.three_d.elevation() {
            // Colored by height instead: no map, nor what lies over it, is loaded.
            self.look = Pictures::default();
            return;
        }
        let choice = self.overlay_key().get();
        let of = (w.offer.changes, &self.map_type, &choice);
        if self.look.of.as_ref().is_none_or(|o| (o.0, &o.1, &o.2) != of) {
            let of = (w.offer.changes, self.map_type.clone(), choice);
            self.look = Pictures::new(&w.offer, of);
        }
        if let Some(o) = &self.look.overlay
            && let What::Loop(l) = &o.what
        {
            let l = l.clone();
            let feed = w.loops.show(ctx, &w.source, o, &l);
            feed.report(&self.look.loaded);
            self.look.renew_frames(feed, &l);
        }
    }

    /// The Terrain overlay's colors follow what is in view.
    fn renew_relief(&mut self, w: &mut MapWorld, ui: &egui::Ui) {
        if !self.look.terrain() {
            self.relief = None;
            return;
        }
        let c = self.shown_view();
        let area = (c.bounds(self.size_px), c.zoom.floor() as u8);
        self.relief.get_or_insert_default().update(ui, &w.source, &mut w.cache, area);
    }

    /// Heights still to be loaded for it.
    pub fn heights_pending(&self) -> usize {
        self.three_d.as_ref().map_or(0, Terrain3d::tiles_pending)
    }

    /// Tiles (3D: pieces of ground) in the last frame.
    pub fn tiles_drawn(&self) -> usize {
        self.three_d.as_ref().map_or(self.instances.len(), |t| t.chunks.len())
    }

    /// Move the view so that all these show.
    pub fn show_all(&mut self, points: &[LatLon]) {
        let points: Vec<_> = points.iter().map(|p| world(p.0, p.1)).collect();
        self.show_points(&points, 0.4);
    }

    /// What Fit shows: the plan and, where the vehicle's lists are drawn, those.
    pub(crate) fn to_fit(&self, plan: &Plan, cx: &MapCx<'_>) -> Vec<LatLon> {
        let shown = lists::shown(self.role(), plan.active(), &self.hidden().get());
        let mut out = if self.flight && !shown.lists.iter().any(|l| l[1]) {
            Vec::new()
        } else {
            plan.extent()
        };
        if self.flight && shown.lists.iter().any(|l| l[0]) {
            out.extend(cx.shown.vehicle.extent());
        }
        out
    }

    /// Move the view so that these show; `s`: in this time.
    pub fn show_points(&mut self, points: &[[f64; 2]], s: f64) {
        if points.is_empty() {
            return;
        }
        self.set_follow(false);
        let mut c = self.camera;
        c.fit(points.iter().copied(), self.size_px);
        match &mut self.three_d {
            Some(t) => {
                let (to, dist) = t.orbit.to_fit(points, self.size_px);
                let near = s > 0.0 && meters_between(t.orbit.pivot, to) < t.radius_m;
                self.mover.go(&mut t.orbit, to, Some(dist), near);
                self.with_vehicle = false;
                self.set_seat(Seat::Orbit);
            }
            None => self.ease_to(c, s),
        }
    }

    /// The 3D button: both look at the same place. Following, that is the vehicle's: then the 3D
    /// view is with it as it was last, else around that point.
    pub(crate) fn switch_three_d(&mut self, on: bool, w: &MapWorld, ctx: &egui::Context) {
        let seat = self.seat(w);
        if !on {
            if seat == Seat::Orbit {
                // Moved off the vehicle it looks past that point: the ground seen in the middle.
                if let (true, Some(t), Some(f)) = (self.mover.off_ground(), &mut self.three_d, self.frame) {
                    let height = |w| f64::from(t.heights.ground(w).unwrap_or(0.0));
                    if let Some(at) = f.ground_at([0.0; 2], height) {
                        t.orbit.pivot = [at[0].rem_euclid(1.0), at[1].clamp(0.0, 1.0)];
                    }
                }
            } else {
                self.set_follow(true);
            }
            return self.set_three_d(false, w, ctx);
        }
        let pose = self.pose_3d(w, Instant::now());
        let at = pose.filter(|_| self.flight && self.follow);
        self.set_three_d(true, w, ctx);
        self.with_vehicle = false;
        let Some(t) = &mut self.three_d else { return };
        // From above, or from behind the vehicle.
        [t.orbit.bearing, t.orbit.tilt] = self.turned.unwrap_or([at.map_or(0.0, |p| p.angles[2]), 30.0]);
        match at {
            Some(p) => t.orbit.pivot = world(p.lat, p.lon),
            None if pose.is_some() => self.set_seat(Seat::Orbit),
            None => {}
        }
    }

    /// Open the 3D view on what the 2D map shows, or go back.
    pub fn set_three_d(&mut self, on: bool, w: &MapWorld, ctx: &egui::Context) {
        let height = self.size_px[1].max(100.0);
        self.closed_3d = None;
        self.mover = Mover::default();
        if !on {
            if let Some(t) = self.three_d.take() {
                self.turned = Some([t.orbit.bearing, t.orbit.tilt]);
                self.camera = t.orbit.to_2d(height);
            }
            for t in self.mission.tracks_mut().chain(&mut self.lines) {
                t.gpu_alts = GpuAltitudes::default();
            }
        } else if self.three_d.is_none() {
            let wake = ctx.clone();
            let orbit = Orbit::from_2d(&self.camera, height);
            let heights = w.height_source.clone().another();
            self.three_d = Some(Terrain3d::new(&w.render, &w.cache.atlas, heights, orbit, move || wake.request_repaint()));
        }
    }

    /// `plan` is the user's; the vehicle's lists are in `cx`. A Flight Map shows both, edits none.
    pub fn ui(&mut self, w: &mut MapWorld, ui: &mut egui::Ui, plan: &mut Plan, cx: &MapCx<'_>) {
        let flight = self.flight;
        if self.mission.show(!flight) {
            plan.end_live();
        }
        // Nothing is added out of sight.
        if let Some(tool) = self.mission.tool(plan) {
            let three_d = self.three_d.is_some();
            let key = if three_d { &self.keys.three_d.hidden } else { self.hidden() };
            let was = key.get();
            let mut hidden = was.clone();
            crate::mission::layers::show_for(tool, three_d, &mut hidden);
            if hidden != was {
                key.set(&hidden);
            }
        }
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let pin = self.shows_plugins() && {
            let camera = self.camera;
            let seen = View { camera, rect, ppp };
            w.plugins
                .grabs(&response, |lat, lon| seen.screen_near(world_past(lat, lon), response.hover_pos()))
        };
        map_ui::quick_click::on(&response, pin || self.mission.grabs(&response, plan));
        self.size_px = [f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp];
        if let Some(o) = self.closed_3d {
            self.set_three_d(true, w, ui.ctx());
            if let Some(t) = &mut self.three_d {
                t.orbit = o;
            }
        }
        if self.three_d.is_some() {
            self.ui_3d(w, ui, &response, ppp, plan, cx);
        } else {
            self.ui_2d(w, ui, &response, ppp, plan, cx);
        }
        let scale = self.three_d.is_none().then(|| cursor::meters_per_point(&self.camera, ppp));
        let credit = self.credits(&w.plugins);
        ui.scope(|ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            self.over.cursor.ui(ui, rect, &w.height_source, &credit, scale);
            if flight {
                let bearing = self.three_d.as_ref().map_or(0.0, |t| t.bearing() as f32);
                self.over.wind.ui(ui, rect.right_top() + egui::vec2(-47.0, 10.0), cx.vehicle, bearing);
            }
            self.controls(w, ui, rect, plan, cx);
            self.banner(ui, rect, cx.vehicle.is_some_and(|v| v.armed));
        });
        if std::mem::take(&mut self.over.edit_plan) {
            self.set_planning(true);
            ui.ctx().request_repaint();
        }
        if let Some((lat, lon)) = self.over.dialogs(ui.ctx(), cx, &w.targets) {
            self.fixed = Some(w.epoch);
            self.set_follow(false);
            self.go(lat, lon, jump::ZOOM);
        }
    }

    /// The HUD over the view out of the vehicle: its horizon is the terrain's.
    /// A log's vehicle has only its attitude.
    pub(crate) fn hud(&self, w: &MapWorld, ui: &egui::Ui, rect: egui::Rect, cx: &MapCx<'_>) {
        if self.three_d.is_none() || self.seat(w) != Seat::Cockpit || !self.keys.three_d.hud.get() {
            return;
        }
        let Some(pose) = self.pose_3d(w, Instant::now()) else { return };
        let v = cx.vehicle.filter(|_| self.log.is_none());
        if let Some(p) = cx.hud.0.over(ui, rect, v, cx.hud.1.filter(|_| v.is_some()), pose.angles) {
            crate::hud::open(ui.ctx(), p);
        }
    }

    /// A Flight Map with the plan on it is framed, so it is never taken for a flying one. While the
    /// vehicle is armed any map that edits the plan says so.
    fn banner(&mut self, ui: &mut egui::Ui, rect: egui::Rect, armed: bool) {
        if self.flight || self.log.is_some() || !(self.planning || armed) {
            return;
        }
        let t = crate::theme::of(ui.ctx());
        let color = if armed { t.warn } else { t.accent };
        if self.planning {
            ui.painter().rect_stroke(rect, 0.0, Stroke::new(3.0, color), egui::StrokeKind::Inside);
        }
        let text = if armed {
            tr!("⚠ Vehicle armed: you are editing the mission. Write sends it to the vehicle.")
        } else {
            tr!("Editing the mission")
        };
        let mut done = false;
        let at = rect.center_top() + egui::vec2(0.0, 10.0);
        egui::Area::new(ui.scope_id().with("planning"))
            .order(egui::Order::Middle)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at)
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                let frame = egui::Frame::new().fill(t.bg_panel).stroke(Stroke::new(1.0, color)).corner_radius(4.0);
                frame.inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(text).color(if armed { t.warn } else { t.text }));
                        done = self.planning && ui.button(tr!("Done")).on_hover_text(tr!("Back to Flight mode")).clicked();
                    });
                });
            });
        if done {
            self.set_planning(false);
            ui.ctx().request_repaint();
        }
    }

    /// The map's own menu (FLIGHT), or its items in the mission's.
    fn menus(&mut self, w: &mut MapWorld, response: &egui::Response, plan: &mut Plan, space: &Space<'_>, cx: &MapCx<'_>, in_3d: bool) {
        // (The Log Map has its own.)
        if self.log.is_some() || self.synthetic {
            return;
        }
        if let Some(p) = response.interact_pointer_pos().filter(|_| response.secondary_clicked()) {
            self.over.menu_at = (space.ground)(p);
        }
        let over = &mut self.over;
        let sim = &mut self.sim_start;
        self.mission.menu(response, plan, cx.shown.of_plan, space, |ui, at| {
            over.map_items(ui, at);
            sim.menu_item(ui, at.0, at.1);
            // The track is drawn there while the plan is edited too.
            if in_3d && map_ui::controls::has_vehicles() && ui.button(tr!("Clear track")).on_hover_text(map_ui::CLEAR_TRACK.tr()).clicked() {
                w.clear_tracks();
                ui.close();
            }
        });
        if self.flight && self.over.flight_menu(response, cx, &w.targets, |ui, (lat, lon)| sim.menu_item(ui, lat, lon)) {
            w.clear_tracks();
        }
    }

    /// Smoothly on to where it was sent. True while on the way.
    fn easing(&mut self, now: Instant) -> bool {
        let Some(e) = &self.ease else { return false };
        let x = (now.saturating_duration_since(e.start).as_secs_f64() / e.s).min(1.0);
        let x = x * x * (3.0 - 2.0 * x);
        // On a globe too as the way is on the flat map.
        let far = Camera { globe: false, ..e.from }.to_px([e.to.x, e.to.y]);
        // Too far to see the way: there at once.
        if x >= 1.0 || far[0].hypot(far[1]) > 4.0 * self.size_px[0].max(500.0) {
            self.camera = e.to;
            self.ease = None;
            return true;
        }
        let mut c = e.from;
        c.zoom += (e.to.zoom - e.from.zoom) * x;
        // As much of the way as looks even while zooming.
        let k = if (e.to.zoom - e.from.zoom).abs() < 1e-6 {
            x
        } else {
            (1.0 - (e.from.zoom - c.zoom).exp2()) / (1.0 - (e.from.zoom - e.to.zoom).exp2())
        };
        let dx = e.to.x - e.from.x;
        c.x = (e.from.x + (dx - dx.round()) * k).rem_euclid(1.0);
        c.y = e.from.y + (e.to.y - e.from.y) * k;
        self.camera = c;
        true
    }

    /// The vehicle whose icon is there.
    fn vehicle_at(w: &MapWorld, view: &View, p: Pos2, now: Instant) -> Option<u8> {
        w.vehicles.iter().rev().find_map(|(id, v)| {
            let pose = v.motion.shown(now)?;
            (view.screen_near(world_past(pose.lat, pose.lon), Some(p))?.distance(p) <= vehicles::SIZE * 0.45).then_some(*id)
        })
    }

    fn ui_2d(&mut self, w: &mut MapWorld, ui: &egui::Ui, response: &egui::Response, ppp: f64, plan: &mut Plan, cx: &MapCx<'_>) {
        let now = Instant::now();
        let rect = response.rect;
        let globe = self.globe.unwrap_or_else(|| self.keys.globe.get());
        self.camera.set_globe(globe);
        // On the markers as they were drawn last: what the user aimed at.
        let seen = View {
            camera: self.camera,
            rect,
            ppp,
        };
        let (screen, ground) = (|w, _| seen.screen(w), |p| seen.ground(p));
        let space = Space {
            rect,
            screen: &screen,
            ground: &ground,
            raised: None,
            turn: seen.turn(),
        };
        self.menus(w, response, plan, &space, cx, false);
        // The measuring tool first, then the vehicles, then the mission.
        let measuring = self.over.measure.input(ui, response, |p| seen.ground(p));
        let plugins = self.shows_plugins();
        let holding = plugins && !measuring && {
            let pointer = response.interact_pointer_pos().or(response.hover_pos());
            let place = |lat, lon| seen.screen_near(world_past(lat, lon), pointer);
            w.plugins.input(ui, response, &mut self.over.held, place, |p| seen.ground(p))
        };
        let measuring = measuring || holding;
        let pointed = response
            .hover_pos()
            .filter(|_| !measuring && self.flight)
            .and_then(|p| Self::vehicle_at(w, &seen, p, now));
        if let Some(id) = pointed {
            response.clone().on_hover_text_at_pointer(tr!("System {sysid}", sysid = id));
        }
        let picked = pointed.filter(|_| response.clicked());
        w.selected = picked.or(w.selected);
        let dragging = !measuring && picked.is_none() && self.mission.edit(ui, response, plan, &space);
        if response.dragged() && !dragging && !holding {
            map_ui::edge_wrap::on(response);
            let d = response.drag_delta();
            if d != Vec2::ZERO {
                self.set_follow(false);
                self.fixed = Some(w.epoch);
                self.ease = None;
                let to = response.interact_pointer_pos().unwrap_or(rect.center());
                self.camera.drag(seen.from_center(to - d), seen.from_center(to));
            }
        }
        if let Some(p) = response.hover_pos() {
            let levels = zoom_levels(ui);
            match seen.ground(p) {
                Some(at) => self.over.cursor.moved(at, self.camera.zoom),
                None => self.over.cursor.off(),
            }
            if levels != 0.0 {
                self.ease = None;
                // Following: zoom about the vehicle, which stays in the center.
                let at = if self.following(w).is_some() { [0.0; 2] } else { seen.from_center(p) };
                self.camera.zoom_at(levels, at);
            }
        }
        if self.easing(now) {
            ui.ctx().request_repaint();
        }
        let first = w.selected.filter(|_| self.fixed != Some(w.epoch) && self.flight);
        if let Some(p) = first.and_then(|id| w.vehicles.get(&id)?.motion.shown(now)) {
            self.fixed = Some(w.epoch);
            self.ease = None;
            self.camera = Camera::at(p.lat, p.lon, self.camera.zoom.max(FIRST_ZOOM));
        }
        if let Some(p) = self.followed(w, now) {
            [self.camera.x, self.camera.y] = world(p.lat, p.lon);
        }
        // What was put in its place is a view of a flat map.
        self.camera.set_globe(globe);

        self.renew_look(w, ui.ctx());
        self.renew_relief(w, ui);
        self.lay_out(&mut w.cache);
        let view = View {
            camera: self.camera,
            rect,
            ppp,
        };
        let mut shown = lists::shown(self.role(), plan.active(), &self.hidden().get());
        shown.expected = self.log.is_none() && self.keys.three_d.expected.get();
        shown.los = self.log.is_none() && self.keys.three_d.los.get();
        if self
            .mission
            .sync(&w.gpu, plan, &cx.shown, &shown, [self.camera.zoom, self.camera.most_zoom()], None)
        {
            ui.ctx().request_repaint();
        }
        let (screen, ground) = (|w, _| view.screen(w), |p| view.ground(p));
        let space = Space {
            rect,
            screen: &screen,
            ground: &ground,
            raised: None,
            turn: view.turn(),
        };
        self.mission.place(&space);
        let start = world(self.sim_start.at.0, self.sim_start.at.1);
        // A map watching a flight never jumps.
        if self.sim_start.take_moved() && w.vehicles.is_empty() && !view.screen(start).is_some_and(|p| rect.contains(p)) {
            [self.camera.x, self.camera.y] = start;
            ui.ctx().request_repaint();
        }

        let painter = ui.painter_at(rect);
        let flat = self.camera.round().is_none();
        let stars = self.stars.paint(&w.gpu, rect, ppp as f32, &self.camera, SystemTime::now());
        if stars.is_some() {
            // They turn with the clock: about a pixel in 20 s.
            ui.ctx().request_repaint_after(Duration::from_secs(10));
        }
        map_ui::globe::under(&painter, rect, &self.camera, ppp, stars);
        let hidden = self.hidden().get();
        let on = |l: &layers::Layer| !self.flight || l.shown(&hidden);
        let tracks = self.flight && on(&layers::TRACK);
        // The Log Map shows a flight of the past: nothing of the vehicles there are now.
        let live = self.log.is_none();
        let of_vehicles = w.vehicles.values().filter(|_| tracks).map(|v| &v.track);
        let shared = w.lines.iter().filter(|_| live);
        let of_plugins = w.plugins.lines.iter().filter(|_| plugins);
        let lines = shared
            .chain(&self.lines)
            .chain(self.mission.tracks())
            .chain(of_vehicles)
            // Over MCS's own track: a plugin that draws the flight its own way is seen.
            .chain(of_plugins)
            .chain(self.mission.blocked())
            .map(|t| &t.line);
        // The areas of the plan lie between the tiles and the lines.
        let tiles = Tiles {
            all: &self.instances,
            relief: self.relief_tiles.clone(),
            scale: self.relief.as_ref().map_or([0.0, 1.0], |r| r.scale),
            opacity: self.look.opacity,
        };
        painter.add(self.gpu.paint(&w.gpu, rect, ppp as f32, &self.camera, tiles, std::iter::empty()));
        map_ui::globe::edge(&painter, rect, &self.camera, ppp);
        let below = View::painted(&painter);
        if live && coverage::LAYER.shown(&hidden) && crate::platform::DESKTOP {
            let base = self.look.map_type.as_ref().map_or(&[][..], |m| &m.layers);
            self.coverage.get_or_insert_default().paint(ui, &painter, &view, base);
        } else {
            self.coverage = None;
        }
        if plugins {
            w.plugins.under(&painter, flat, |at| view.screen(at));
        }
        self.mission.under(&painter, &space, flat);
        view.repeat(&painter, below);
        painter.add(self.gpu.paint(&w.gpu, rect, ppp as f32, &self.camera, Tiles::default(), lines));
        let below = View::painted(&painter);
        if plugins {
            w.plugins.over(&painter, rect, self.over.held.as_ref(), |at| view.screen(at));
        }
        let place = |lat, lon| view.screen(world_past(lat, lon));
        if self.flight && on(&layers::GUIDED) {
            for (id, t) in w.targets.list() {
                let radius = cx.params.view();
                let circle = Some(id).filter(|id| cx.vehicle.is_some_and(|v| v.sysid == *id));
                guided::paint(&painter, &t, circle.and_then(|_| guided::loiter(&radius)), place);
            }
        }
        view.repeat(&painter, below);
        let markers = self.mission.markers(plan, &cx.shown, &view, flat);
        painter.extend(markers.paint(&mut w.marker_gpu, &w.render, ui.ctx(), rect, &self.camera));
        let above = View::painted(&painter);
        self.mission.over(&painter, &cx.shown, &space, |_| 0.0);

        let pointer = response.hover_pos().filter(|_| pointed.is_none() && !measuring);
        let pointer = pointer.map(|p| view.middle_copy(p));
        let traffic = if self.flight { &*w.traffic.list } else { &[] };
        let at = |lat, lon| view.screen_north(world_past(lat, lon));
        let aircraft = adsb::paint(&painter, rect, traffic, cx.vehicle, pointer, at);

        let mut moving = false;
        let drawn = self.drawn(w);
        let sight = shown.los.then(|| {
            let pose = w.selected.filter(|id| drawn(*id)).and_then(|id| w.vehicles.get(&id)?.motion.shown(now));
            let pointer = pointer.filter(|_| aircraft.is_none() && !ui.input(|i| i.pointer.any_down()));
            self.mission
                .sight(&cx.shown, &space, true, pose.map(|p| (world_past(p.lat, p.lon), p.alt)), pointer)
        });
        if let Some(sight) = &sight {
            sight.paint_rays(&painter, space.screen);
        }
        let (heading, bearing) = (self.flight && on(&layers::HEADING), self.flight && on(&layers::BEARING));
        for (id, v) in w.vehicles.iter().filter(|(id, _)| drawn(**id)) {
            if self.flight
                && let Some(h) = v.home.and_then(|(lat, lon)| place(lat, lon)).filter(|h| map_ui::seen(rect, *h, 12.0))
            {
                vehicles::home(&painter, h);
            }
            let Some(pose) = v.motion.shown(now) else { continue };
            moving |= v.motion.moving(now);
            let Some((p, north)) = view.screen_north(world_past(pose.lat, pose.lon)) else {
                continue;
            };
            // From the last message's position to where smoothing draws the vehicle.
            if let Some(last) = v.last_point.filter(|_| tracks).and_then(|l| view.screen(l.0)) {
                painter.line_segment([last, p], Stroke::new(v.track.line.width, v.track.line.color));
            }
            if !map_ui::seen(rect, p, 220.0) {
                continue;
            }
            if heading {
                vehicles::nav_line(&painter, p, pose.angles[2] as f32 + north, vehicles::HEADING);
            }
            if bearing
                && v.nav.is_some()
                && let Some(to) = v.bearing.at(&pose, now)
            {
                vehicles::nav_line(&painter, p, to as f32 + north, vehicles::BEARING);
            }
            let color = vehicles::color(v.connected, Some(*id) == w.selected);
            vehicles::icon(&painter, p, pose.angles[2] as f32 + north, v.class, color);
        }
        if let Some(p) = view.screen(start) {
            self.sim_start.paint(&painter, p);
        }
        if let Some(sight) = sight {
            self.mission.sight_labels(&painter, response, &cx.shown, &space, sight);
        }
        self.over.measure.paint(&painter, view.turn(), place);
        if let Some(a) = &aircraft {
            adsb::tip(&painter, rect, a);
        } else if let Some(tip) = self.coverage.as_ref().zip(pointer).and_then(|(c, p)| c.tip(&view, p)) {
            response.clone().on_hover_text_at_pointer(tip);
        }
        view.repeat(&painter, above);
        self.mission.gesture(&painter);
        if moving {
            crate::motion::draw_on(ui.ctx());
        }
    }

    fn followed(&self, w: &MapWorld, now: Instant) -> Option<Pose> {
        w.vehicles.get(&self.following(w)?)?.motion.shown(now)
    }

    /// Drag: move over the ground, as in 2D. Right-drag: turn. Wheel: nearer to what is
    /// under the mouse, or further; with the vehicle, to it.
    fn ui_3d(&mut self, w: &mut MapWorld, ui: &egui::Ui, response: &egui::Response, ppp: f64, plan: &mut Plan, cx: &MapCx<'_>) {
        self.renew_look(w, ui.ctx());
        self.renew_relief(w, ui);
        let now = Instant::now();
        let rect = response.rect;
        let (seat, pose) = (self.seat(w), self.pose_3d(w, now));
        if self.flight && self.fixed != Some(w.epoch) && pose.is_some() {
            // The vehicle's first position: there, once.
            self.fixed = Some(w.epoch);
            if let (false, Some(t), Some(p)) = (self.follow, &mut self.three_d, &pose) {
                self.mover.go(&mut t.orbit, world(p.lat, p.lon), None, false);
            }
        }
        let orbits = seat == Seat::Orbit;
        let mut followed = pose.filter(|_| !orbits || self.with_vehicle());
        let Some(mut view_3d) = self.three_d.take() else { return };
        let t = &mut view_3d;
        t.look = self.keys.three_d.look(&units::of(ui.ctx()));
        let (mut editing, mut measuring, mut back) = (false, false, false);
        // On the markers as they were drawn last: what the user aimed at.
        if let Some(frame) = self.frame {
            let heights = &t.heights;
            let screen = project_3d(frame, rect, ppp);
            let ground = |p: Pos2| {
                let d = (p - rect.center()) * ppp as f32;
                let at = frame.ground_at([f64::from(d.x), f64::from(d.y)], |w| f64::from(heights.ground(w).unwrap_or(0.0)))?;
                Some(lat_lon([at[0].rem_euclid(1.0), clamp_past(at[1])]))
            };
            let raised = |p: Pos2, above: Above| {
                let d = (p - rect.center()) * ppp as f32;
                let px = [f64::from(d.x), f64::from(d.y)];
                let at = match above {
                    Above::Sea(alt) => frame.level_at(px, alt),
                    Above::Ground(h) => frame.ground_at(px, |w| f64::from(heights.ground(w).unwrap_or(0.0)) + h),
                }?;
                Some(lat_lon([at[0].rem_euclid(1.0), clamp_past(at[1])]))
            };
            let space = Space {
                rect,
                screen: &screen,
                ground: &ground,
                raised: Some(&raised),
                turn: None,
            };
            self.menus(w, response, plan, &space, cx, true);
            measuring = self.over.measure.input(ui, response, ground);
            editing = !measuring && self.mission.edit(ui, response, plan, &space);
            let zoom = t.orbit.to_2d(self.size_px[1].max(100.0)).zoom;
            match response.hover_pos().map(ground) {
                Some(Some(at)) => self.over.cursor.moved(at, zoom),
                Some(None) => self.over.cursor.off(),
                None => {}
            }
            if orbits && !measuring && !editing && response.double_clicked() {
                match response.interact_pointer_pos().and_then(ground) {
                    Some((lat, lon)) => {
                        followed = None;
                        self.mover.go(&mut t.orbit, world(lat, lon), None, true);
                    }
                    // The sky.
                    None => back = true,
                }
            }
        }
        let selected = w.selected;
        let drawn = self.drawn(w);
        let dt = f64::from(ui.input(|i| i.stable_dt)).min(0.1);
        let turning = response.dragged_by(PointerButton::Secondary);
        if orbits && response.dragged() && !editing {
            map_ui::edge_wrap::on(response);
            let d = response.drag_delta();
            if turning {
                self.mover.turn(&t.orbit, [d.x, d.y].map(f64::from), dt);
            } else if d != Vec2::ZERO {
                let d = [d.x, d.y].map(|v| f64::from(v) * ppp);
                self.mover.pan(&mut t.orbit, d, self.size_px[1], followed.is_some());
                followed = None;
            }
        }
        if !turning {
            self.mover.release();
        }
        if orbits && response.hovered() {
            let levels = zoom_levels(ui);
            if levels != 0.0 {
                /// So many times as far as the point turned around, at most: near the horizon a
                /// little zoom would go a long way.
                const FURTHEST: f64 = 4.0;
                let heights = &t.heights;
                let at = response.hover_pos().zip(self.frame).filter(|_| followed.is_none()).and_then(|(p, f)| {
                    let d = (p - rect.center()) * ppp as f32;
                    let px = [f64::from(d.x), f64::from(d.y)];
                    let away = f.ground_away(px, |w| f64::from(heights.ground(w).unwrap_or(0.0)))?;
                    Some(f.point_at(px, away.min(t.orbit.dist * FURTHEST)))
                });
                match at {
                    Some(at) => self.mover.zoom_about(&t.orbit, levels, at),
                    // The vehicle, or the sky.
                    None => self.mover.zoom(&t.orbit, levels),
                }
            }
            back |= self.keys_3d(ui, &t.orbit);
        }
        if orbits && self.with_vehicle() && pose.is_some() && followed.is_none() {
            // Moved off it.
            self.with_vehicle = false;
            self.set_follow(false);
        }
        t.place = match (seat, &pose) {
            (Seat::Chase, Some(p)) => Place::Chase { yaw: p.angles[2] },
            (Seat::Cockpit, Some(p)) => Place::Cockpit(p.angles),
            _ => Place::Orbit,
        };
        let vehicle = followed.map(|p| (world(p.lat, p.lon), p.alt));
        let (alt, moving) = self.mover.step(&mut t.orbit, vehicle, dt);
        let (frame, mut more) = t.lay_out(&mut w.cache, &self.look.layers, self.size_px, alt, data_dir::radius_3d(), dt);
        more |= moving;
        self.frame = Some(frame);
        if self.mover.landing() {
            let heights = &t.heights;
            let away = frame.ground_away([0.0; 2], |w| f64::from(heights.ground(w).unwrap_or(0.0)));
            let middle = away.map(|s| (frame.point_at([0.0; 2], s), s));
            // Lifted over the ground, the eye isn't where the orbit has it.
            let lifted = frame.eye[2] > t.orbit.eye()[2] + 0.01;
            // While the ground there isn't known yet it waits.
            if middle.is_none_or(|((at, _), _)| heights.ground(at).is_some()) {
                more |= self.mover.land(&mut t.orbit, middle.map(|((at, alt), s)| (at, alt, s)), lifted);
            }
        }

        let screen = project_3d(frame, rect, ppp);
        let space = Space {
            rect,
            screen: &screen,
            ground: &|_| None,
            raised: None,
            turn: None,
        };
        let zoom = t.orbit.to_2d(self.size_px[1].max(100.0)).zoom;
        let mut hidden = self.log.as_ref().map_or(&self.keys.three_d.hidden, |l| &l.hidden).get();
        if self.synthetic {
            // Not offered there: other vehicles are drawn without their lines.
            hidden.extend([&layers::HEADING, &layers::BEARING, &layers::GUIDED].map(|l| l.id.into()));
        }
        let waypoints = self.keys.three_d.waypoints.get();
        let mut shown = lists::shown_3d(self.role(), plan.active(), &hidden, waypoints);
        if self.synthetic {
            // What the aircraft flies: never the plan on this PC.
            shown = shown.of_vehicle();
        }
        let offered = self.log.is_none() && !self.synthetic;
        shown.expected = offered && self.keys.three_d.expected.get();
        shown.los = offered && self.keys.three_d.los.get();
        more |= self.mission.sync(&w.gpu, plan, &cx.shown, &shown, [zoom; 2], Some(&t.heights));
        self.mission.place(&space);
        let start = world(self.sim_start.at.0, self.sim_start.at.1);
        let ground = f64::from(t.heights.ground(start).unwrap_or(0.0));
        let start_at = screen(start, ground);
        if self.sim_start.take_moved() && w.vehicles.is_empty() && !start_at.is_some_and(|p| rect.contains(p)) {
            t.orbit.pivot = start;
            more = true;
        }

        let mut instances = Vec::new();
        let mut labels = Vec::new();
        let mut rays = Vec::new();
        let mut aircraft = None;
        let live = self.log.is_none();
        let drop = |at: [f64; 2], alt: f64| {
            let ground = f64::from(t.heights.ground(at)?);
            Some(Ray::new(frame.local(at, alt), frame.local(at, ground), 1.5 * ppp, DROP))
        };
        if let Some([_, pose]) = self.log_pose
            && seat != Seat::Cockpit
        {
            instances.push((VehicleClass::Plane, vehicle_instance(&frame, &pose, Color32::TRANSPARENT, ppp)));
            rays.extend(drop(world_past(pose.lat, pose.lon), pose.alt));
        }
        // Of the vehicles drawn, while the plan is edited too.
        let tracked = |id: u8| drawn(id) && layers::TRAIL.shown(&hidden);
        for (id, v) in w.vehicles.iter().filter(|(id, _)| drawn(**id)) {
            let Some(pose) = v.motion.shown(now) else { continue };
            if v.motion.moving(now) {
                crate::motion::draw_on(ui.ctx());
            }
            if seat == Seat::Cockpit && Some(*id) == selected {
                continue;
            }
            let color = vehicles::color(v.connected, Some(*id) == selected);
            let at = world_past(pose.lat, pose.lon);
            let lost = if v.connected { Color32::TRANSPARENT } else { color };
            if Some(*id) == selected {
                aircraft = Some((at, pose.alt));
            }
            instances.push((v.class, vehicle_instance(&frame, &pose, lost, ppp)));
            labels.extend(screen(at, pose.alt).map(|p| (p, *id, color)));
            rays.extend(drop(at, pose.alt));
            // As long as on the 2D map: about 200 points at the vehicle.
            let mut ray = |to: f64, color| {
                let from = frame.local(at, pose.alt);
                let (s, c) = to.to_radians().sin_cos();
                let long = m_per_px(&frame, from) * 200.0 * ppp;
                rays.push(Ray::new(from, [from[0] + s * long, from[1] + c * long, from[2]], 3.0 * ppp, color));
            };
            if layers::HEADING.shown(&hidden) {
                ray(pose.angles[2], vehicles::HEADING);
            }
            if layers::BEARING.shown(&hidden)
                && v.nav.is_some()
                && let Some(to) = v.bearing.at(&pose, now)
            {
                ray(to, vehicles::BEARING);
            }
        }
        let pointer = response.hover_pos().filter(|_| !measuring && !ui.input(|i| i.pointer.any_down()));
        let sight = shown.los.then(|| self.mission.sight(&cx.shown, &space, false, aircraft, pointer));
        for (from, to, color) in sight.iter().flat_map(|s| &s.rays) {
            rays.push(Ray::new(frame.local(from.0, from.1), frame.local(to.0, to.1), 2.0 * ppp, *color));
        }
        for track in w
            .vehicles
            .iter_mut()
            .filter(|(id, _)| tracked(**id))
            .map(|(_, v)| &mut v.track)
            .chain(w.lines.iter_mut().filter(|_| live))
            .chain(&mut self.lines)
            .chain(self.mission.tracks_mut())
        {
            track.gpu_alts.sync(&t.gpu, &track.alts);
        }
        let lines = w
            .lines
            .iter()
            .filter(|_| live)
            .chain(w.vehicles.iter().filter(|(id, _)| tracked(**id)).map(|(_, v)| &v.track))
            .chain(&self.lines)
            .chain(self.mission.tracks())
            .chain(self.mission.blocked())
            .map(|t| (&t.line, &t.gpu_alts));
        let edge = t.edge();
        let relief = self.relief.as_ref().map_or([0.0; 3], |r| [r.scale[0], r.scale[1], self.look.opacity]);
        let painter = ui.painter_at(rect);
        painter.add(
            t.gpu
                .paint(rect, ppp as f32, &frame, edge, t.looks(), relief, &t.chunks, &mut instances, lines, &rays),
        );
        let view = View {
            camera: self.camera,
            rect,
            ppp,
        };
        self.mission.under(&painter, &space, false);
        let markers = self.mission.markers(plan, &cx.shown, &view, false);
        painter.extend(markers.paint(&mut w.marker_gpu, &w.render, ui.ctx(), rect, &self.camera));
        self.mission
            .over(&painter, &cx.shown, &space, |p| f64::from(t.heights.ground(world(p.0, p.1)).unwrap_or(0.0)));
        if let Some(p) = start_at {
            self.sim_start.paint(&painter, p);
        }
        if self.flight && layers::GUIDED.shown(&hidden) {
            let radius = cx.params.view();
            for (id, target) in w.targets.list() {
                let circle = cx.vehicle.filter(|v| v.sysid == id).and_then(|_| guided::loiter(&radius));
                let place = |lat, lon| {
                    let at = world_past(lat, lon);
                    screen(at, f64::from(t.heights.ground(at)?))
                };
                guided::paint(&painter, &target, circle, place);
            }
        }
        let on_ground = |lat, lon| {
            let at = world_past(lat, lon);
            screen(at, f64::from(t.heights.ground(at)?))
        };
        for v in w.vehicles.values().filter(|_| self.flight) {
            if let Some(h) = v.home.and_then(|(lat, lon)| on_ground(lat, lon)).filter(|h| map_ui::seen(rect, *h, 12.0)) {
                vehicles::home(&painter, h);
            }
        }
        if let Some(sight) = sight {
            self.mission.sight_labels(&painter, response, &cx.shown, &space, sight);
        }
        // Which is which, where there are several.
        for (p, id, color) in labels.iter().filter(|_| labels.len() > 1) {
            painter.text(*p + egui::vec2(26.0, -14.0), Align2::LEFT_BOTTOM, id, FontId::proportional(13.0), *color);
        }
        self.over.measure.paint(&painter, None, on_ground);
        self.mission.gesture(&painter);
        self.three_d = Some(view_3d);
        if back && !measuring {
            self.orbit_vehicle(w, plan);
            more = true;
        }
        if more {
            ui.ctx().request_repaint();
        }
    }

    /// The arrows turn the view, + and - zoom. True: Home, back to the vehicle.
    fn keys_3d(&mut self, ui: &egui::Ui, o: &Orbit) -> bool {
        use egui::Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Equals, Home, Minus, Plus};
        if ui.ctx().egui_wants_keyboard_input() {
            return false;
        }
        let pressed = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.any());
        for (key, bearing, tilt) in [(ArrowLeft, -30.0, 0.0), (ArrowRight, 30.0, 0.0), (ArrowUp, 0.0, 20.0), (ArrowDown, 0.0, -20.0)] {
            if pressed(key) {
                self.mover.nudge(o, bearing, tilt);
            }
        }
        for (key, levels) in [(Plus, 0.36), (Equals, 0.36), (Minus, -0.36)] {
            if pressed(key) {
                self.mover.zoom(o, levels);
            }
        }
        pressed(Home)
    }

    /// Whose pictures and heights are shown.
    fn credits(&self, plugins: &map_ui::plugins::Layer) -> Vec<Part> {
        let mut all: Vec<&[Part]> = self.look.layers.iter().map(|l| &*l.layer.attribution).collect();
        if self.three_d.is_some() || self.look.terrain() {
            for c in data_dir::terrain_credit() {
                all.push(c);
            }
        }
        if self.shows_plugins() {
            all.extend(plugins.credits.iter().map(Vec::as_slice));
        }
        let mut each: Vec<&[Part]> = Vec::new();
        for c in all {
            if !c.is_empty() && !each.contains(&c) {
                each.push(c);
            }
        }
        each.join(&[(Cow::Borrowed(" | "), "")][..])
    }

    /// This frame's tiles: what to draw (`instances`) and what to load.
    fn lay_out(&mut self, cache: &mut TileCache) {
        self.instances.clear();
        self.relief_tiles = 0..0;
        self.wanted.clear();
        if let Some(g) = self.camera.round() {
            return self.lay_out_globe(cache, &g);
        }
        let (cam, scale) = (self.camera, self.camera.scale());
        let half = [self.size_px[0] / 2.0, self.size_px[1] / 2.0];
        let mut ring = Vec::new();
        let mut shown = Vec::new();
        let mut coarse = Vec::new();
        let mut ahead = Vec::new();
        let mut loaded = Vec::new();

        for (li, l) in self.look.layers.iter().enumerate() {
            let (number, mut opacity) = (l.number, l.opacity);
            let frame = frame_time(&l.layer.name);
            let mut all_here = true;
            let level = cam.zoom.round() as u8;
            let tile_px = scale / f64::from(1u32 << level);
            let Some(z) = l.level_for(level, (self.size_px[0] / tile_px + 1.0) * (self.size_px[1] / tile_px + 1.0)) else {
                continue;
            };
            let from = self.instances.len();
            let relief = l.layer.name == relief::TILES.name;
            if relief {
                opacity = texel_m(cam.y, z);
            }
            let n = f64::from(1u32 << z);
            let range = |c: f64, half: f64| (((c - half / scale) * n).floor() as i64, ((c + half / scale) * n).floor() as i64);
            let ((x0, x1), (y0, y1)) = (range(cam.x, half[0]), range(cam.y, half[1]));
            let key = |x: i64, y: i64| TileKey {
                layer: number,
                z,
                x: x.rem_euclid(n as i64) as u32,
                y: y as u32,
            };
            let center = [cam.x * n - 0.5, cam.y * n - 0.5];
            for y in (y0 - 1).max(0)..=(y1 + 1).min(n as i64 - 1) {
                for x in x0 - 1..=x1 + 1 {
                    let k = key(x, y);
                    let load = cache.should_load(&k);
                    let in_view = x >= x0 && x <= x1 && y >= y0 && y <= y1;
                    if opacity == 0.0 {
                        // Kept for the loop, and loaded after all that shows.
                        if load && in_view {
                            ahead.push((li, (x as f64 - center[0]).hypot(y as f64 - center[1]), k));
                        }
                        let held = cache.show(k).is_some();
                        all_here &= !in_view || held || cache.is_missing(&k);
                        continue;
                    }
                    if x < x0 || x > x1 || y < y0 || y > y1 {
                        if load {
                            ring.push((0.0, k));
                        }
                        continue;
                    }
                    if load {
                        shown.push(((x as f64 - center[0]).hypot(y as f64 - center[1]), k));
                        if z >= l.layer.min_zoom + COARSE_BY {
                            let up = k.parent(COARSE_BY);
                            if cache.should_load(&up) && !coarse.contains(&up) {
                                coarse.push(up);
                            }
                        }
                    }
                    // The same sum for the edges two neighbors share, so no gap shows between them.
                    let rect = [
                        ((x as f64 / n - cam.x) * scale) as f32,
                        ((y as f64 / n - cam.y) * scale) as f32,
                        (((x + 1) as f64 / n - cam.x) * scale) as f32,
                        (((y + 1) as f64 / n - cam.y) * scale) as f32,
                    ];
                    if let Some(slot) = cache.show(k) {
                        self.instances.push(TileInstance {
                            rect,
                            uv: [0.0, 0.0, 1.0, 1.0],
                            slot,
                            opacity,
                        });
                    } else {
                        let missing = cache.is_missing(&k);
                        all_here &= missing;
                        if li == 0 || !missing {
                            // An upper layer has no tile where its service covers nothing: the one
                            // below shows there, not a blurred parent.
                            stand_in(&mut self.instances, cache, k, rect, opacity, relief);
                        }
                    }
                }
            }
            if relief {
                self.relief_tiles = from..self.instances.len();
            }
            if let Some(t) = frame {
                loaded.push((t, all_here));
            }
        }
        self.look.loaded = loaded;
        // Most wanted last: a loop's frames not shown, the newest last (it plays back from there),
        // then around the view, then the view from its edges in, then the coarse ones.
        shown.sort_by(|a, b| b.0.total_cmp(&a.0));
        ahead.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        self.wanted.extend(ahead.into_iter().map(|(_, _, k)| k));
        self.wanted.extend(ring.into_iter().chain(shown).map(|(_, k)| k));
        self.wanted.extend(coarse);
        cache.want(&mut self.wanted);
    }

    /// As [`Self::lay_out`], for a globe: places are in world units, and a tile's level is by how
    /// large it shows.
    fn lay_out_globe(&mut self, cache: &mut TileCache, g: &Globe) {
        /// A loop's frames on the GPU beside the rest, as [`Shown::level_for`].
        const MOST: usize = 450;
        let cam = self.camera;
        let (mut shown, mut ahead, mut coarse, mut loaded) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (li, l) in self.look.layers.iter().enumerate() {
            let Some(least) = l.level(cam.zoom.round() as u8).map(|_| l.layer.min_zoom) else {
                continue;
            };
            let from = self.instances.len();
            let relief = l.layer.name == relief::TILES.name;
            let frame = frame_time(&l.layer.name);
            let mut all_here = true;
            let mut tiles = globe::tiles(&cam, g, self.size_px, least, l.layer.max_zoom);
            while l.of > 1
                && tiles.len() * l.of > MOST
                && let Some(z) = tiles.iter().map(|t| t.z).max().filter(|z| *z > least)
            {
                tiles = globe::tiles(&cam, g, self.size_px, least, z - 1);
            }
            for t in tiles {
                let k = TileKey {
                    layer: l.number,
                    z: t.z,
                    x: t.x,
                    y: t.y,
                };
                let load = cache.should_load(&k);
                if l.opacity == 0.0 {
                    if load {
                        ahead.push((li, t.away, k));
                    }
                    let held = cache.show(k).is_some();
                    all_here &= held || cache.is_missing(&k);
                    continue;
                }
                if load {
                    shown.push((t.away, k));
                    if t.z >= least + COARSE_BY {
                        let up = k.parent(COARSE_BY);
                        if cache.should_load(&up) && !coarse.contains(&up) {
                            coarse.push(up);
                        }
                    }
                }
                let opacity = if relief {
                    texel_m(cam.y + (t.rect[1] + t.rect[3]) / 2.0, t.z)
                } else {
                    l.opacity
                };
                let rect = t.rect.map(|v| v as f32);
                let first = self.instances.len();
                if let Some(slot) = cache.show(k) {
                    self.instances.push(TileInstance {
                        rect,
                        uv: [0.0, 0.0, 1.0, 1.0],
                        slot,
                        opacity,
                    });
                } else {
                    let missing = cache.is_missing(&k);
                    all_here &= missing;
                    if li == 0 || !missing {
                        stand_in(&mut self.instances, cache, k, rect, opacity, relief);
                    }
                }
                to_poles(&mut self.instances, first, &cam, rect, [t.y == 0, t.y + 1 == 1 << t.z]);
            }
            if relief {
                self.relief_tiles = from..self.instances.len();
            }
            if let Some(t) = frame {
                loaded.push((t, all_here));
            }
        }
        self.look.loaded = loaded;
        // As in 2D: the newest of a loop's frames not shown last among them.
        ahead.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        shown.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.wanted
            .extend(ahead.into_iter().map(|(_, _, k)| k).chain(shown.into_iter().map(|(_, k)| k)));
        self.wanted.extend(coarse);
        cache.want(&mut self.wanted);
    }
}

/// The time a loop's frame shows (s since 1970), from its layer's name (`IemRadar@1796442000`).
fn frame_time(layer: &str) -> Option<i64> {
    mcs_map::frame_loop::split_frame(layer).map(|(_, t)| t)
}

/// How wide a texel of heights counts (map.wgsl) at a height on the map: slopes drawn from coarse
/// heights come out flat.
fn texel_m(y: f64, z: u8) -> f32 {
    let m = crate::terrain::meters_per_world([0.5, y]) / f64::from(1u32 << z) / 256.0;
    (m / f64::exp2(0.3 * (15.0 - f64::from(z)))) as f32
}

/// Past the map's end a globe goes on to its poles in the colors at that end. `rect`: the tile the
/// instances from `first` on are of; `ends`: whether it is at the top and at the bottom of the map.
fn to_poles(instances: &mut Vec<TileInstance>, first: usize, cam: &Camera, rect: [f32; 4], ends: [bool; 2]) {
    let (top, bottom) = ((-CAP - cam.y) as f32, (1.0 + CAP - cam.y) as f32);
    for i in first..instances.len() {
        let Some(t) = instances.get(i).copied() else { return };
        let ([left, _, right, _], [u0, v0, u1, v1]) = (t.rect, t.uv);
        if ends[0] && t.rect[1] == rect[1] {
            instances.push(TileInstance {
                rect: [left, top, right, t.rect[1]],
                uv: [u0, v0, u1, v0],
                ..t
            });
        }
        if ends[1] && t.rect[3] == rect[3] {
            instances.push(TileInstance {
                rect: [left, t.rect[3], right, bottom],
                uv: [u0, v1, u1, v1],
                ..t
            });
        }
    }
}

/// Until a tile is there: the nearest parent held, and the children held over it.
fn stand_in(instances: &mut Vec<TileInstance>, cache: &mut TileCache, k: TileKey, rect: [f32; 4], opacity: f32, relief: bool) {
    if let Some(p) = cache.nearest(k, k.z.saturating_sub(8)) {
        instances.push(TileInstance {
            rect,
            uv: [p.u, p.v, p.u + p.size, p.v + p.size],
            slot: p.slot,
            // Of heights: a texel is wider, too.
            opacity: if relief { opacity / p.size } else { opacity },
        });
        // Two see-through ones would show darker.
        if relief || opacity < 1.0 {
            return;
        }
    }
    let mid = [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0];
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let child = TileKey {
            z: k.z + 1,
            x: k.x * 2 + dx,
            y: k.y * 2 + dy,
            ..k
        };
        if let Some(slot) = cache.show(child) {
            let (l, r) = if dx == 0 { (rect[0], mid[0]) } else { (mid[0], rect[2]) };
            let (t, b) = if dy == 0 { (rect[1], mid[1]) } else { (mid[1], rect[3]) };
            instances.push(TileInstance {
                rect: [l, t, r, b],
                uv: [0.0, 0.0, 1.0, 1.0],
                slot,
                opacity,
            });
        }
    }
}

/// Where things are on the screen in the 3D view.
fn project_3d(frame: Frame, rect: egui::Rect, ppp: f64) -> impl Fn([f64; 2], f64) -> Option<Pos2> {
    move |w, alt| {
        let (p, _) = frame.project(frame.local(w, alt))?;
        Some(rect.center() + egui::vec2((p[0] / ppp) as f32, (p[1] / ppp) as f32))
    }
}

/// Meters on the ground between two world points.
fn meters_between(a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = a[0] - b[0];
    (dx - dx.round()).hypot(a[1] - b[1]) * crate::terrain::meters_per_world(b)
}

fn zoom_levels(ui: &egui::Ui) -> f64 {
    let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
    f64::from(scroll) / 120.0 + f64::from(pinch).log2()
}

/// From a vehicle down to the ground.
const DROP: Color32 = Color32::from_rgba_premultiplied(0x99, 0x82, 0x0f, 0x99);

/// Meters in a physical pixel at a drawn point.
fn m_per_px(frame: &Frame, at: [f64; 3]) -> f64 {
    let away = at.iter().zip(&frame.eye).map(|(a, e)| (a - e).powi(2)).sum::<f64>().sqrt();
    away / f64::from(frame.view_proj_focal()) / (frame.size_px[1] / 2.0)
}

/// Turned as it flies, and as large from everywhere. `color`: over the model's own.
fn vehicle_instance(frame: &Frame, pose: &Pose, color: Color32, ppp: f64) -> VehicleInstance {
    /// Its length, points.
    const LONG: f64 = 44.0;
    let at = frame.local(world_past(pose.lat, pose.lon), pose.alt);
    let [(sr, cr), (sp, cp), (sy, cy)] = pose.angles.map(|a| a.to_radians().sin_cos());
    let ahead = [sy * cp, cy * cp, sp];
    let level = [cy, -sy, 0.0];
    let up = [-sy * sp, -cy * sp, cp];
    // Rolling right lowers the right wing.
    let right = [level[0] * cr - up[0] * sr, level[1] * cr - up[1] * sr, level[2] * cr - up[2] * sr];
    let four = |v: [f64; 3], w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
    VehicleInstance {
        at: four(at, LONG * ppp * m_per_px(frame, at)),
        right: four(right, 0.0),
        ahead: four(ahead, 0.0),
        color: color.to_array().map(|c| f32::from(c) / 255.0),
    }
}
