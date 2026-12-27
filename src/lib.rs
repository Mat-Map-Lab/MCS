//! The MCS app (egui + wgpu).
//!
//! It is handed the Hub and the tile store, so it can run on its own (main.rs) or, later, inside
//! the current app's process on the same vehicle link.

// In a browser std panics on the clock and has no files: this one has both (`platform`).
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

// Under the paths they had in the app.
pub use mcs_hud::{self as hud, link_stats, plots, readouts};
pub use mcs_pages::{messages, motion, params, registry, setup_screen, tlog, transfer};
pub use mcs_planner::plan;
pub use mcs_platform::{self as platform, settings};
pub use mcs_render::{cache, camera, globe, gpu, heights, line, markers, terrain, terrain_gpu, tiles, vehicle_models};
pub use mcs_review as review;
use mcs_services::confirm_editor;
pub use mcs_services::{self as services, actions, sim, speech, spoken};
pub use mcs_setup::{gcs_id, health, setup, vehicle};
pub use mcs_ui::{button_color, confirm, confirm_styles, coords, draw, job, theme, toast, units};
#[cfg(not(target_arch = "wasm32"))]
pub use mcs_video_ui as video;

mod about;
pub mod bench;
pub mod connection;
pub mod data_dir;
pub mod debug;
pub mod dock;
mod edit_menu;
pub mod guard;
pub mod keep_awake;
pub mod log_map;
pub mod map_edit;
pub mod map_ui;
pub mod map_view;
pub mod map_world;
pub mod maps;
mod menus;
pub mod mission;
pub mod mission_ui;
pub mod net_ui;
pub mod old_app;
pub mod on_screen;
pub mod popout;
mod popout_bar;
pub mod profile;
pub mod screens;
pub mod script;
pub mod settings_ui;
pub mod telemetry;
pub mod tile_drop;
pub mod tiling;
mod top_bar;
#[cfg(target_arch = "wasm32")]
#[path = "no_video.rs"]
pub mod video;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
mod web_page;
mod window;
mod window_drag;

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu};
use mcs_relay::Relay;
use mcs_vehicle::hub::{Hub, Snapshot};
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use actions::{Actions, Commands};
use bench::Bench;
use camera::{Camera, lat_lon};
use connection::Connection;
use dock::{Dock, Pane, Panel, Screen};
use guard::Part;
use heights::HeightSource;
use hud::Hud;
use map_edit::HomeGround;
use map_edit::Shown;
use map_ui::MapCx;
use map_ui::vehicles::Nav;
use map_world::{MapWorld, VehicleUpdate};
use maps::{Maps, Start};
use mcs_mission::MissionKind;
use mcs_pages::copies::Copies;
use mcs_ui::tries::{Tries, in_its_place, restarted};
use messages::{Inbox, Messages};
use mission::analysis::VehicleParams;
use mission::analysis::{Analysis, Rally};
use mission::elements_ui::{self, ElementsPanel};
use mission::fallbacks::fallback_params;
use mission::files::GENERATOR;
use mission::geo::LatLon;
use mission::graph_ui::GraphPanel;
use mission::holds::{self, Homes};
use mission::kept::{self, Kept};
use mission::los::Aircraft;
use mission::table::selected_legs;
use mission::{Known, lengths, waker};
use mission_ui::{FileAct, MissionPanel, Target};
use motion::{Attitude, Fix};
use params::Params;
use plan::{KINDS, Plan};
use services::{Env, Services};
use setup_screen::{Cx, SetupScreen};
use telemetry::Telemetry;
use tiles::TileSource;
use transfer::Transfer;

/// Where the map's pictures and heights come from.
#[derive(Clone)]
pub struct Sources {
    pub tiles: Arc<dyn TileSource>,
    pub heights: Arc<dyn HeightSource>,
}

pub struct Options {
    /// Where the map looks at first (else where it was left).
    pub camera: Option<Camera>,
    /// A map type's id (`map_ui::sources`).
    pub map_type: Option<String>,
    /// Connected at start (else from the top bar).
    pub connect: Option<LinkConfig>,
    /// UDP also from other computers, in a run by script too (else only from the top bar).
    pub lan: bool,
    /// The screen shown first (else the last one).
    pub screen: Option<Screen>,
    /// The page of VEHICLE or SETTINGS shown first (else the last one).
    pub page: Option<String>,
    /// Panels opened on it, if they aren't.
    pub panels: Vec<Panel>,
    pub bench: Option<bench::Kind>,
    /// Start in the 3D view, looking this way (bearing, tilt).
    pub three_d: Option<(f64, f64)>,
    /// A flight log opened at start.
    pub log: Option<PathBuf>,
    /// A mission file opened at start.
    pub plan: Option<PathBuf>,
    /// A made-up mission of this many waypoints (to measure with).
    pub fake_mission: Option<usize>,
    pub vsync: bool,
    /// Everything this many times larger, as on a screen with that scaling.
    pub scale: Option<f32>,
    /// Save a picture of the window a few seconds after start, and close.
    pub screenshot: Option<PathBuf>,
    /// And the texts in it to this file.
    pub texts: Option<PathBuf>,
    /// Clicks to do before that (`--do`).
    pub script: Option<script::Script>,
}

/// How finished frames reach the screen: at its refresh rate, or as fast as they are drawn.
fn surface_config(vsync: bool) -> eframe::SurfaceConfig {
    eframe::SurfaceConfig {
        present_mode: if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        },
        desired_maximum_frame_latency: Some(1),
    }
}

/// How the window's contents are drawn.
fn gpu_setup(vsync: bool) -> WgpuConfiguration {
    let mut wgpu_options = WgpuConfiguration::default().with_surface_config(surface_config(vsync));
    if let WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
            label: Some("mcs"),
            required_limits: gpu::device_limits(adapter),
            required_features: adapter.features() & terrain_gpu::STENCIL_TOO,
            ..Default::default()
        });
    }
    wgpu_options
}

#[cfg(target_arch = "wasm32")]
pub use web::run;

/// Open the window; returns when it closes. On Windows and Linux any thread may call it.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(options: Options, hub: Arc<Hub>, inbox: Inbox, sources: Sources) -> eframe::Result {
    let fixed = options.bench.is_some() || options.screenshot.is_some();
    let dock = if options.bench.is_some() {
        Dock::map_only()
    } else {
        Dock::new(settings::layout_file())
    };
    let window = if fixed { window::Window::fixed() } else { dock.window };
    window::prepare();
    let native = eframe::NativeOptions {
        viewport: window
            .builder()
            .with_app_id("mcs")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/128x128.png")).unwrap_or_default()),
        wgpu_options: gpu_setup(options.vsync),
        stencil_buffer: 8, // gpu::STENCIL
        #[cfg(windows)]
        event_loop_builder: Some(Box::new(|b| {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            b.with_any_thread(true);
        })),
        ..Default::default()
    };
    eframe::run_native(
        "MCS",
        native,
        Box::new(move |cc| {
            window.put(cc);
            Ok(Box::new(App::new(cc, options, hub, inbox, sources, dock)?))
        }),
    )
}

struct App {
    /// A view was given on the command line.
    view_given: bool,
    commands: Commands,
    params: Params,
    connection: Connection,
    messages: Messages,
    message_lists: Copies<messages::Shows>,
    live: plots::Panels,
    video: video::Videos,
    prearm: health::Prearm,
    vibe: health::Vibe,
    hud: Hud,
    actions: Copies<Actions>,
    services: Services,
    about: about::About,
    debug: debug::Debug,
    review: review::LogPanels,
    log_maps: Copies<log_map::LogMap>,
    sim: sim::Sim,
    /// The vehicle the panels show, and commands go to.
    selected: Option<u8>,
    /// The mission on it, for the map; as of this vehicle and revision.
    on_vehicle: Plan,
    on_vehicle_of: (Option<u8>, u64),
    homes: Homes,
    /// What follows from the plan, and from the vehicle's lists.
    of_plan: Analysis,
    of_vehicle: Analysis,
    telemetry: Telemetry,
    maps: Maps,
    heights: Arc<dyn HeightSource>,
    plan: Plan,
    mission: MissionPanel,
    elements: Copies<ElementsPanel>,
    /// Of the File menu, by its keys: in the next frame.
    file_later: Option<FileAct>,
    home_ground: HomeGround,
    kept: Kept,
    /// The Mission Graphs, by screen and copy, and where one is pointed at (for the maps).
    graphs: BTreeMap<(Screen, String), GraphPanel>,
    graph_at: Option<LatLon>,
    dock: Dock,
    settings: SetupScreen<settings_ui::Lent>,
    vehicle: SetupScreen,
    /// Of `vehicle`.
    vehicle_pages: Vec<&'static str>,
    /// Shown both on VEHICLE and in panels.
    shared: vehicle::Shared,
    /// Panels that broke: they show that until opened again, the rest goes on.
    failed: Tries<Pane>,
    /// The parts of a frame outside the panels, and which of them broke.
    guards: guard::Guards,
    /// Asked before closing with unsaved changes; `close`: answered.
    ask_close: bool,
    close: bool,
    snapshot: Option<Snapshot>,
    bench: Option<Bench>,
    vsync: bool,
    adapter: String,
    screenshot: Option<PathBuf>,
    texts: Option<PathBuf>,
    /// Followed for `texts` and `script`.
    on_screen: on_screen::OnScreen,
    script: Option<script::Script>,
    started: std::time::Instant,
    /// Mean time between frames, ms; 0 at rest.
    frame_ms: f32,
    /// Counted for the next mean.
    frames: (u32, Duration),
    last_frame: std::time::Instant,
    draw_always: bool,
    /// The earlier app's settings, being read.
    old_app: Option<old_app::Pending>,
    window_title: String,
}

fn scrolled(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, draw);
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, o: Options, hub: Arc<Hub>, inbox: Inbox, sources: Sources, mut dock: Dock) -> Result<Self, String> {
        let rs = cc.wgpu_render_state.as_ref().ok_or("no GPU to draw the map with")?;
        let info = rs.adapter.get_info();
        // Before anything connects: it answers from what it heard.
        let relay = Relay::attach(&hub);
        map_ui::edge_wrap::OFF.store(o.script.is_some(), std::sync::atomic::Ordering::Relaxed);
        let wake = cc.egui_ctx.clone();
        let first = settings::file().filter(|_| o.bench.is_none()).is_some_and(|f| settings::open(&f));
        // Benchmarks and made-up missions keep nothing.
        let real = o.bench.is_none() && o.fake_mission.is_none();
        let old_app = real.then(|| old_app::look(first, &dock, &cc.egui_ctx)).flatten();
        #[cfg(target_arch = "wasm32")]
        old_app::storage::take_plan();
        let kept_plan = Kept::start(kept::file().filter(|_| real), GENERATOR, &waker(&cc.egui_ctx));
        // Runs by script stay on this PC.
        let by_script = o.bench.is_some() || o.screenshot.is_some() || o.script.is_some();
        let mut connection = Connection::new(o.lan || !by_script);
        data_dir::start();
        map_ui::servers::start(&data_dir::stores().0);
        settings_ui::link::start(&hub);
        tlog::start(&hub, o.bench.is_some() || o.screenshot.is_some());
        if let Some(c) = o.connect {
            connection.connect(&hub, c, &cc.egui_ctx);
        }
        #[cfg(target_arch = "wasm32")]
        if platform::edition() == platform::Edition::Demo {
            web::start_demo(&hub);
        }
        #[cfg(target_arch = "wasm32")]
        if platform::edition() == platform::Edition::Remote {
            web::start_remote(&hub, &cc.egui_ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        web_page::start(&hub, &relay);
        let start = Start {
            camera: o.camera,
            map_type: o.map_type,
            three_d: o.three_d,
        };
        let mut maps = Maps::new(MapWorld::new(rs, &cc.egui_ctx, sources.tiles, sources.heights.clone()), start);
        dock.screen = o.screen.unwrap_or(dock.screen);
        // A picture has all windows in it.
        cc.egui_ctx.set_embed_viewports(o.screenshot.is_some());
        if let Some(s) = o.scale.filter(|s| (0.5..=4.0).contains(s)) {
            cc.egui_ctx.set_zoom_factor(s);
        }
        for p in o.panels {
            if !dock.is_open(p) {
                dock.toggle(p);
            }
        }
        theme::set_fonts(&cc.egui_ctx);
        theme::apply_saved(&cc.egui_ctx);
        units::apply(&cc.egui_ctx);
        net_ui::start(&cc.egui_ctx);
        let mut plan = Plan::as_left();
        let (kept, problem) = kept_plan.restore(&mut plan);
        if let Some(p) = problem {
            toast::warn(&cc.egui_ctx, p);
        }
        if let Some(n) = o.fake_mission {
            plan.replace_mission(bench::mission(n));
        }
        let mut mission = MissionPanel::default();
        let had_plan = o.plan.is_some();
        if let Some(p) = o.plan {
            mission.open_path(p, &cc.egui_ctx);
        }
        let [of_plan, of_vehicle] = [0, 1].map(|_| Analysis::new(sources.heights.clone(), &waker(&cc.egui_ctx)));
        let commands = Commands {
            hub: hub.clone(),
            inbox: inbox.clone(),
            transfer: Transfer::default(),
        };
        let shared = vehicle::Shared::default();
        let (mut settings, mut vehicle) = (settings_ui::screen(), vehicle::screen(&shared));
        if let Some(page) = o.page {
            if dock.screen == Screen::Vehicle {
                vehicle.open(&page);
            } else {
                settings.open(&page);
            }
        }
        let heights = sources.heights.clone();
        let ground = Arc::new(move |lat, lon| heights.at_home(lat, lon));
        let mut sim = sim::Sim::new(hub.clone(), inbox.clone(), ground, &cc.egui_ctx);
        let mut review = review::LogPanels::new(hub.clone(), inbox.clone(), &cc.egui_ctx);
        if let Some(log) = o.log {
            review.review.open_for_both(&log);
        }
        sim.autostart(&sim::options::OPTIONS.get());
        let params = Params::new(hub.clone(), inbox.clone(), &cc.egui_ctx);
        let services = Services::start(&commands, &params, relay, &cc.egui_ctx);
        maps.world.plugins.drawings = Some(services.plugins.drawings());
        Ok(Self {
            services,
            dock,
            settings,
            vehicle_pages: vehicle.ids(),
            vehicle,
            shared,
            heights: sources.heights,
            plan,
            mission,
            elements: Copies::default(),
            file_later: None,
            home_ground: HomeGround::default(),
            kept,
            graphs: BTreeMap::new(),
            graph_at: None,
            failed: Tries::default(),
            guards: guard::Guards::default(),
            ask_close: false,
            close: o.bench.is_some() || o.screenshot.is_some(),
            telemetry: Telemetry::start(hub, move || wake.request_repaint()),
            maps,
            messages: Messages::new(inbox.clone(), &cc.egui_ctx),
            message_lists: Copies::default(),
            params,
            commands,
            connection,
            live: plots::Panels::default(),
            video: video::Videos::new(cc.wgpu_render_state.clone(), o.script.is_some() || o.screenshot.is_some()),
            prearm: health::Prearm::default(),
            vibe: health::Vibe::default(),
            hud: Hud::new(services::logic::hud_texts),
            actions: Copies::default(),
            about: about::About::default(),
            debug: debug::Debug::default(),
            review,
            log_maps: Copies::default(),
            sim,
            selected: None,
            on_vehicle: Plan::default(),
            on_vehicle_of: (None, 0),
            homes: Homes::default(),
            of_plan,
            of_vehicle,
            snapshot: None,
            bench: o.bench.map(Bench::new),
            vsync: o.vsync,
            adapter: format!("{} ({:?})", info.name, info.backend),
            view_given: o.camera.is_some() && had_plan,
            screenshot: o.screenshot,
            on_screen: if o.texts.is_some() || o.script.is_some() {
                on_screen::OnScreen::follow(&cc.egui_ctx)
            } else {
                on_screen::OnScreen::default()
            },
            texts: o.texts,
            script: o.script,
            started: std::time::Instant::now(),
            frame_ms: 0.0,
            frames: (0, Duration::ZERO),
            last_frame: std::time::Instant::now(),
            draw_always: false,
            old_app,
            window_title: String::new(),
        })
    }

    /// Keep what changed in the last moment; the page may never be seen again, or be back.
    #[cfg(target_arch = "wasm32")]
    fn put_away(&mut self) {
        self.kept.keep_now(&self.plan);
        self.maps.save();
        self.dock.save();
        settings::flush();
    }

    fn take_telemetry(&mut self) {
        let Some(u) = self.telemetry.take() else { return };
        let maps = &mut self.maps.world;
        if u.new_link {
            maps.clear_vehicles();
        } else if let Some(ms) = u.jump {
            maps.jump(ms);
        }
        for v in u.snapshot.vehicles.iter().filter(|v| v.has_position) {
            let deg = |a: [f32; 3]| a.map(f64::from);
            let update = VehicleUpdate {
                sysid: v.sysid,
                fix: Fix {
                    lat: v.lat,
                    lon: v.lon,
                    alt: f64::from(v.alt_msl),
                    velocity: v.velocity_ned.unwrap_or_default().map(f64::from),
                },
                attitude: Attitude {
                    angles: deg([v.roll, v.pitch, v.yaw]),
                    rates: deg([v.roll_rate, v.pitch_rate, v.yaw_rate]),
                },
                at: u.at,
                connected: v.connected,
                class: v.vehicle_class,
                home: v.home.map(|h| (h.lat, h.lon)),
                nav: (v.armed && v.wp_dist > 0.0).then(|| Nav {
                    target_bearing: f64::from(v.target_bearing),
                    wp_dist: f64::from(v.wp_dist),
                    current_wp: v.current_wp,
                    groundspeed: f64::from(v.groundspeed),
                }),
            };
            maps.update_vehicle(&update);
        }
        for (id, points) in &u.points {
            maps.append_track(*id, points);
        }
        // The first one, until the user chooses.
        if !u.snapshot.vehicles.iter().any(|v| Some(v.sysid) == self.selected) {
            self.selected = u.snapshot.vehicles.first().map(|v| v.sysid);
        }
        maps.selected = self.selected;
        maps.has(&u.snapshot);
        self.snapshot = Some(u.snapshot);
        let v = selected(self.snapshot.as_ref(), self.selected);
        self.hud.update(v, u.at);
    }

    /// What the maps show of the vehicle's lists: as last read, the mission's current item selected.
    fn take_vehicle_mission(&mut self) {
        let of = (self.selected, self.mission.vehicles_revision);
        if self.on_vehicle_of != of {
            self.on_vehicle_of = of;
            for k in KINDS {
                let list = self.selected.and_then(|id| self.mission.on_vehicle(id, k));
                self.on_vehicle.replace(k, list.cloned().unwrap_or_default());
            }
        }
        let read = self.selected.and_then(|id| self.mission.on_vehicle(id, MissionKind::Mission));
        let reported = self.selected.and_then(|id| mission_ui::reported_home(self.snapshot.as_ref(), id));
        let plans = self.plan.home().map(mission_ui::place);
        let (home, of_plan) = mission_ui::shown_home(read, reported, plans);
        self.on_vehicle.show_home(home);
        // As it is now: the vehicle sets it again as it arms.
        let now = reported.or(read.and_then(|m| m.home.as_ref()).map(mission_ui::place));
        self.homes = Homes {
            differ: holds::match_home(plans, now, &units::saved()),
            of_plan,
        };
        let v = selected(self.snapshot.as_ref(), self.selected);
        let row = v.and_then(|v| actions::current_row(v, self.on_vehicle.rows().len()));
        let uid = row.map(|r| self.on_vehicle.uid(r));
        self.on_vehicle.show_current(uid);
    }

    /// The plan for the vehicle connected, and what follows from it and from the vehicle's lists.
    fn work_out(&mut self, ctx: &egui::Context) {
        let target = self.target();
        let family = target.family();
        for p in [&mut self.plan, &mut self.on_vehicle] {
            if p.family != family {
                p.family = family;
                p.revision += 1;
            }
        }
        let v = selected(self.snapshot.as_ref(), self.selected).filter(|v| v.connected);
        if let Some(h) = v.and_then(|v| v.home.as_ref()) {
            self.plan.adopt_home(h.lat, h.lon, h.alt);
        }
        if v.is_some() {
            // A few by name, once each; never the whole list.
            self.params.ask_for(fallback_params(family));
        }
        let view = self.params.view();
        let known = Known(&view);
        let params = v.map(|_| &known as &dyn VehicleParams);
        let (shown, wake) = (lengths(ctx), waker(ctx));
        self.plan.follow_vehicle(target.own_family(), params.and_then(|v| v.get("WP_LOITER_RAD")));
        if let Some(warning) = self.of_plan.update(&self.plan, params, Rally::Plan, &shown, &wake) {
            toast::warn(ctx, warning);
        }
        let read = self.has_read()[2];
        self.of_vehicle.update(&self.on_vehicle, params, Rally::Vehicle { read }, &shown, &wake);
        let home = v.and_then(|v| v.home.as_ref()).map(|h| (h.lat, h.lon));
        let now = v.filter(|v| v.has_position && v.position_fresh).map(|v| Aircraft {
            sysid: v.sysid,
            at: (v.lat, v.lon),
            alt: f64::from(v.alt_msl),
        });
        // Not at every step of a drag.
        self.of_plan
            .check_los(&self.plan, self.plan.gcs(), home, now, Duration::from_millis(400), &wake);
        self.of_vehicle.check_los(&self.on_vehicle, self.plan.gcs(), home, now, Duration::ZERO, &wake);
        self.plan.lit_legs.0 = selected_legs(&self.plan, &self.of_plan.legs);
        // Started with a view to look at: the plan it was started with doesn't move it.
        if self.plan.fit.is_some() && std::mem::take(&mut self.view_given) {
            self.plan.fit = None;
        }
        if let Some(points) = &self.plan.fit {
            let all = if points.is_empty() { self.plan.extent() } else { points.clone() };
            // Kept until a map with the plan is seen.
            if self.maps.fit_plan(&all) {
                self.plan.fit = None;
            }
        }
    }

    /// Which of the selected vehicle's lists were read.
    fn has_read(&self) -> [bool; 3] {
        KINDS.map(|k| self.selected.is_some_and(|id| self.mission.on_vehicle(id, k).is_some()))
    }

    fn count_frame(&mut self, ctx: &egui::Context) {
        const REST: Duration = Duration::from_millis(400);
        let now = std::time::Instant::now();
        let since = now - std::mem::replace(&mut self.last_frame, now);
        if since >= REST {
            self.frame_ms = 0.0;
            self.frames = (0, Duration::ZERO);
        } else {
            self.frames.0 += 1;
            self.frames.1 += since;
            // A mean over half a second: steady enough to read.
            if self.frames.1 > Duration::from_millis(500) || self.frame_ms == 0.0 {
                self.frame_ms = self.frames.1.as_secs_f32() * 1000.0 / self.frames.0 as f32;
                if self.frames.1 > Duration::from_millis(500) {
                    self.frames = (0, Duration::ZERO);
                }
            }
            // One more when it comes to rest, to say so.
            ctx.request_repaint_after(REST);
        }
        if self.draw_always {
            ctx.request_repaint();
        }
    }

    fn target(&self) -> Target {
        let v = selected(self.snapshot.as_ref(), self.selected).filter(|v| v.connected);
        Target {
            sysid: v.map(|v| v.sysid),
            armed: v.is_some_and(|v| v.armed),
            firmware: v.map_or(Firmware::Unknown, |v| v.firmware),
        }
    }

    /// What goes on in each frame before anything is drawn.
    fn work(&mut self, ctx: &egui::Context) {
        self.part(ctx, Part::Messages, |s| s.messages.poll());
        self.part(ctx, Part::Review, |s| {
            s.review.review.poll();
            motion::follow(s.review.review.playback.as_ref(), std::time::Instant::now());
        });
        self.part(ctx, Part::Link, |s| {
            if let Some(e) = s.connection.poll() {
                toast::bad(ctx, &e);
                s.commands.inbox.say(3, e);
            }
        });
        self.part(ctx, Part::Mission, |s| {
            s.mission.poll(&mut s.plan, &s.commands, s.snapshot.as_ref());
            let target = s.target();
            s.mission.go_on(&s.plan, &s.commands, target, ctx);
            if let Some(now) = &s.snapshot {
                s.mission.follow(now, s.commands.hub.is_connected(), &s.commands, ctx);
            }
        });
        self.part(ctx, Part::Params, |s| {
            if let Some(now) = &s.snapshot {
                s.params.follow(
                    now,
                    s.selected,
                    params::PULL_ON_CONNECT.get() && platform::edition() != platform::Edition::Remote,
                );
            }
        });
        self.part(ctx, Part::Hud, |s| {
            let v = selected(s.snapshot.as_ref(), s.selected);
            s.hud.follow(ctx, v, &s.params, &s.commands.hub, s.review.review.playback.as_ref());
            s.maps.world.traffic.poll(&s.commands.hub, ctx);
        });
        self.part(ctx, Part::VehicleLists, Self::take_vehicle_mission);
        self.part(ctx, Part::VehiclePages, |s| s.poll_setup(ctx));
        self.part(ctx, Part::PlanChecks, |s| {
            s.home_ground.poll(&mut s.plan, &s.heights, &waker(ctx));
            s.work_out(ctx);
        });
        self.part(ctx, Part::PlanKept, |s| {
            if let Some(problem) = s.kept.poll(&s.plan, &waker(ctx)) {
                toast::warn(ctx, problem);
            }
        });
        self.part(ctx, Part::Services, |s| {
            let env = Env {
                commands: &s.commands,
                snapshot: s.snapshot.as_ref(),
                v: selected(s.snapshot.as_ref(), s.selected),
            };
            if let Some(p) = services::take_open_page(ctx) {
                s.dock.screen = Screen::Settings;
                s.settings.open(p.id());
            }
            if hud::background::take_streams(ctx) {
                s.dock.screen = Screen::Settings;
                s.settings.open("video");
            }
            let pass = &mut |plan: &mut Plan, p| s.mission.take_passed(p, plan, &s.commands, s.snapshot.as_ref());
            s.services.poll(env, &mut s.plan, pass, &mut s.dock.screen, ctx);
        });
        self.part(ctx, Part::Keys, |s| s.mission_keys(ctx));
    }

    /// The VEHICLE pages' work goes on whichever screen shows.
    fn poll_setup(&mut self, ctx: &egui::Context) {
        let cx = Cx {
            commands: &self.commands,
            snapshot: self.snapshot.as_ref(),
            vehicle: selected(self.snapshot.as_ref(), self.selected),
            services: None,
            dock: None,
            messages: &self.messages,
            params: &self.params,
            p: &self.params.view(),
            pages: &self.vehicle_pages,
            open: None,
        };
        let mut setup = self.shared.setup.borrow_mut();
        setup.poll(ctx, &cx);
        if let Some(log) = setup.take_log() {
            self.dock.hide(Screen::Review, false);
            self.dock.screen = Screen::Review;
            self.review.review.open_for_both(&log);
        }
    }

    fn panels(&mut self, ui: &mut egui::Ui) {
        let target = self.target();
        let read = self.has_read();
        let Self {
            dock,
            maps,
            plan,
            mission,
            elements,
            file_later,
            commands,
            snapshot,
            failed,
            messages,
            message_lists,
            live,
            video,
            prearm,
            vibe,
            vehicle_pages,
            hud,
            actions,
            debug,
            review,
            log_maps,
            sim,
            on_vehicle,
            homes,
            of_plan,
            of_vehicle,
            services,
            params,
            shared,
            graphs,
            graph_at,
            ..
        } = self;
        let v = selected(snapshot.as_ref(), self.selected);
        let los = of_plan.los.report().or_else(|| of_vehicle.los.report());
        let mut pointed = None;
        let message = v.and_then(|v| messages.latest_of(v.sysid, hud::MESSAGE)).cloned();
        let cx = MapCx {
            snapshot: snapshot.as_ref(),
            vehicle: v,
            commands,
            params,
            shown: Shown {
                vehicle: on_vehicle,
                read,
                of_vehicle,
                of_plan,
                firmware: target.firmware,
                homes,
                graph: *graph_at,
            },
            hud: (hud, message.as_ref()),
        };
        // Closed and opened again, it gets another chance.
        failed.retain(|p| dock.holds(p));
        let is_open = |panel, screen, copy: &str| dock.holds_on(screen, &Pane { panel, copy: copy.into() });
        live.keep(is_open);
        review.keep(is_open);
        shared.keep(is_open);
        debug.keep(is_open);
        elements.keep(|s, copy| is_open(Panel::Elements, s, copy));
        actions.keep(|s, copy| is_open(Panel::Actions, s, copy));
        message_lists.keep(|s, copy| is_open(Panel::Messages, s, copy));
        log_maps.keep(|s, copy| is_open(Panel::LogMap, s, copy));
        graphs.retain(|(s, copy), _| is_open(Panel::MissionGraph, *s, copy));
        video.keep(|copy| {
            dock.holds(&Pane {
                panel: Panel::Video,
                copy: copy.into(),
            })
        });
        maps.begin(ui.ctx(), dock);
        let before = plan.revision;
        let main = ui.ctx().viewport_id();
        let mut fix = None;
        let mut detail = None;
        let mut wish = None;
        let mut file_key = None;
        // Where the mouse went down: a map that edits, or another panel.
        let mut pressed = None;
        dock.ui(ui, |ui, at| {
            let p = at.panel;
            let pane = Pane {
                panel: p,
                copy: at.copy.clone(),
            };
            // A window has its own keys.
            if matches!(
                p,
                Panel::PlanMap | Panel::Waypoints | Panel::MissionGraph | Panel::Elements | Panel::UndoHistory
            ) && ui.ctx().viewport_id() != main
            {
                mission_ui::shortcuts(ui.ctx(), plan);
            }
            if ui.ctx().viewport_id() != main {
                file_key = file_key.or_else(|| menus::file_keys(ui.ctx()));
            }
            let map_id = egui::Id::unique(("tool map", at.screen, &pane.copy, p)).value();
            if let Some(on) = press(ui) {
                let edits = matches!(p, Panel::Map | Panel::PlanMap) && {
                    let (_, map) = maps.get(at.screen, &pane, ui.ctx());
                    map.role() == mission::layers::Role::Plan
                };
                if ui.max_rect().contains(on) {
                    pressed = Some(edits.then_some(map_id));
                }
            }
            let frame = ui.ctx().cumulative_frame_nr();
            if !failed.may_run(&pane, std::time::Instant::now(), frame) {
                if in_its_place(ui, &format!("The {} panel", p.title()), failed.is_off(&pane)) {
                    failed.forget(&pane);
                    ui.ctx().request_repaint();
                }
                return;
            }
            // One broken panel doesn't take the window along.
            let drawn = catch_unwind(AssertUnwindSafe(|| match p {
                Panel::Parameters | Panel::PidGraph | Panel::ParamGroups => shared.panel(ui, at, params, &params.view()),
                Panel::PidTuning => vehicle::tuning::panel(ui, params, &params.view(), &at.copy),
                Panel::Map | Panel::PlanMap => {
                    if ui.rect_contains_pointer(ui.max_rect()) {
                        maps.used(at.screen, &pane);
                    }
                    let (world, map) = maps.get(at.screen, &pane, ui.ctx());
                    let mut o = sim::options::OPTIONS.get();
                    map.sim_start.take(&o, at.screen);
                    map.mission.id = map_id;
                    map.ui(world, ui, plan, &cx);
                    if map.planning() && ui.ctx().viewport_id() != main {
                        mission_ui::shortcuts(ui.ctx(), plan);
                    }
                    map.sim_start.keep(&mut o, at.screen);
                    sim::options::OPTIONS.set(&o);
                }
                Panel::MissionGraph => {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, theme::of(ui.ctx()).bg_panel);
                    let g = graphs.entry((at.screen, at.copy.clone())).or_insert_with(|| GraphPanel::new(at.copy.clone()));
                    g.ui(ui, plan, of_plan);
                    pointed = pointed.or(g.hover);
                }
                Panel::Video => video.ui(ui, &at.copy),
                Panel::LogMap => {
                    let log_map = log_maps.of(at);
                    log_map.take_overlays(plan);
                    log_map.ui(ui, (at.screen, &pane), &mut review.review, maps, &cx);
                }
                Panel::LogGraph | Panel::LogParams | Panel::LogMessages | Panel::LogPlayback => review.ui(ui, at),
                Panel::Hud if hud::background::is_synthetic(&at.copy) => {
                    hud.at(ui, at, ui.max_rect());
                    let (world, map) = maps.get(at.screen, &pane, ui.ctx());
                    if let Some(p) = map.ui_synthetic(world, ui, &at.copy, plan, &cx) {
                        hud::open(ui.ctx(), p);
                    }
                }
                Panel::Hud => {
                    #[cfg(not(target_arch = "wasm32"))]
                    let over = hud::background::over_video(hud, &mut video.players, ui, at, v, message.as_ref());
                    #[cfg(target_arch = "wasm32")]
                    let over = None;
                    if let Some(p) = over.unwrap_or_else(|| hud.ui(ui, at, v, message.as_ref())) {
                        hud::open(ui.ctx(), p);
                    }
                }
                _ => {
                    let t = theme::of(ui.ctx());
                    ui.painter().rect_filled(ui.max_rect(), 0.0, t.bg_panel);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    egui::Frame::new().inner_margin(6.0).show(ui, |ui| match p {
                        Panel::Quick => readouts::quick(ui, v, &at.copy),
                        Panel::Status => readouts::status(ui, v),
                        Panel::Messages => messages.ui(ui, message_lists.of(at)),
                        Panel::DataGraph => live.data.of(at).ui(ui, params, snapshot.as_ref(), v, &at.copy),
                        Panel::LinkStats => live.links.of(at).ui(ui, &commands.hub, &at.copy),
                        Panel::Prearm => scrolled(ui, |ui| fix = prearm.ui(ui, v, messages, &commands.hub, vehicle_pages)),
                        Panel::Ekf => scrolled(ui, |ui| health::ekf(ui, v)),
                        Panel::Vibe => scrolled(ui, |ui| vibe.ui(ui, v)),
                        Panel::Imu => {
                            let view = params.view();
                            let param = |name: &str| view.first(&[name]).map(|p| p.value);
                            live.imu.of(at).ui(ui, &commands.hub, v.map(|v| v.sysid), &param, &at.copy);
                        }
                        Panel::Actions => {
                            let cx = actions::Cx {
                                v,
                                mission: v.and_then(|v| mission.on_vehicle(v.sysid, MissionKind::Mission)),
                                commands,
                                params,
                                joystick: &services.joystick.handle(),
                            };
                            actions.of(at).ui(ui, &cx, &at.copy);
                        }
                        Panel::Waypoints => mission.ui(ui, (at.screen, &at.copy), plan, commands, snapshot.as_ref(), target, of_plan),
                        Panel::Elements => {
                            let home = target.sysid.and_then(|id| mission_ui::reported_home(snapshot.as_ref(), id));
                            let cx = elements_ui::Cx {
                                copy: &pane.copy,
                                vehicle_home: home.map(|h| (h.0, h.1)),
                                los,
                            };
                            wish = wish.or(elements.of(at).ui(ui, plan, &cx));
                        }
                        Panel::UndoHistory => menus::undo_history(ui, plan),
                        Panel::Joystick => {
                            let snapshot = snapshot.as_ref();
                            services.joystick.ui(ui, Env { commands, snapshot, v });
                        }
                        Panel::LogicControls => {
                            let snapshot = snapshot.as_ref();
                            services.logic.panel(ui, Env { commands, snapshot, v }, &at.copy);
                        }
                        Panel::Plugin => services.plugins.panel(ui, &at.copy),
                        Panel::SimSetup => {
                            let mut o = sim::options::OPTIONS.get();
                            sim.setup(ui, &mut o);
                            sim::options::OPTIONS.set(&o);
                        }
                        Panel::SimLog => sim.log(ui),
                        Panel::Inspector => debug.inspector(ui, at, commands),
                        Panel::SystemLog => debug.system_log(ui, at),
                        // Drawn above, up to the edges.
                        Panel::Map
                        | Panel::PlanMap
                        | Panel::MissionGraph
                        | Panel::Hud
                        | Panel::Video
                        | Panel::Parameters
                        | Panel::ParamGroups
                        | Panel::PidTuning
                        | Panel::PidGraph => {}
                        Panel::LogMap | Panel::LogGraph | Panel::LogParams | Panel::LogMessages | Panel::LogPlayback => {}
                    });
                }
            }));
            if drawn.is_err() {
                log::error!("the {} panel panicked", p.title());
                maps.forget(at.screen, &pane);
                match p {
                    Panel::MissionGraph => drop(graphs.remove(&(at.screen, at.copy.clone()))),
                    Panel::LogMap => log_maps.forget(at),
                    _ => {}
                }
                egui::Popup::close_all(ui.ctx());
                if let Some(wait) = failed.failed(pane, std::time::Instant::now(), frame) {
                    toast::bad(ui.ctx(), restarted(&format!("The {} panel", p.title()), false, wait));
                    ui.ctx().request_repaint_after(wait);
                } else {
                    ui.ctx().request_repaint();
                }
            }
            if let Some(p) = hud::take_open(ui.ctx()) {
                detail = Some((at.screen, p, at.panel));
            }
        });
        // In the main window also beside the panels: its bars and tabs.
        let beside = || press(ui).map(|_| None);
        if let Some(map) = pressed.or_else(beside) {
            plan.pressed_on(map);
        }
        if file_key.is_some() {
            *file_later = file_key;
            ui.ctx().request_repaint();
        }
        if wish == Some(elements_ui::Wish::OverlayFile) {
            mission.act(FileAct::ImportKml, plan, target, ui.ctx());
        }
        if let Some((screen, p, host)) = detail {
            dock.show_on(screen, p, &hud::DETAILS_BESIDE, host);
        }
        if std::mem::replace(graph_at, pointed) != pointed {
            ui.ctx().request_repaint();
        }
        self.log_maps.values_mut().for_each(log_map::LogMap::rest);
        self.maps.end();
        if let Some(id) = fix {
            self.vehicle.open(id);
            self.dock.screen = Screen::Vehicle;
        }
        // A click on a vehicle.
        self.selected = self.maps.world.selected;
        // What follows from the plan (its lines, legs, checks) was worked out before this change, and
        // some panels were drawn before it: draw the frame again rather than show the two apart.
        if self.plan.revision != before {
            ui.ctx().request_discard("the mission was changed");
            ui.ctx().request_repaint();
        } else if ui.input(|i| i.pointer.any_released()) {
            ui.ctx().request_repaint();
        }
    }

    /// The screen shown: its panels, or its page.
    fn screen(&mut self, ui: &mut egui::Ui) {
        let (ctx, screen) = (ui.ctx().clone(), self.dock.screen);
        if matches!(screen, Screen::Vehicle | Screen::Settings) {
            let part = Part::Pages(screen);
            if self.part(&ctx, part, |s| s.pages(ui)).is_none() && self.guards.off().any(|p| p == part) {
                ui.centered_and_justified(|ui| ui.label("This screen stopped working. The other screens still work."));
            }
        }
        let (now, frame) = (std::time::Instant::now(), ctx.cumulative_frame_nr());
        let part = Part::Layout(self.dock.screen);
        self.dock.rests = (!self.guards.may_run(part, now, frame)).then_some(self.dock.screen);
        // Always: the windows of every screen are drawn too.
        self.part(&ctx, Part::Panels, |s| s.panels(ui));
        if let Some(broke) = self.dock.broke.take() {
            self.guards.failed(Part::Layout(broke), &ctx);
        }
        if std::mem::take(&mut self.dock.window_broke) {
            toast::bad(&ctx, "A window of its own stopped working: its panels are back in MCS.");
        }
    }

    fn pages(&mut self, ui: &mut egui::Ui) {
        let vehicle = selected(self.snapshot.as_ref(), self.selected);
        let mut cx = Cx {
            commands: &self.commands,
            snapshot: self.snapshot.as_ref(),
            vehicle,
            services: None,
            dock: None,
            messages: &self.messages,
            params: &self.params,
            p: &self.params.view(),
            pages: &self.vehicle_pages,
            open: None,
        };
        let open = if self.dock.screen == Screen::Vehicle {
            self.vehicle.subject = vehicle::subject(vehicle);
            self.vehicle.ui(ui, &mut cx);
            cx.open
        } else {
            let mut cx = cx.lend(&mut self.services, &self.dock);
            self.settings.ui(ui, &mut cx);
            cx.open
        };
        if let Some(id) = open {
            self.vehicle.open(id);
            self.dock.screen = Screen::Vehicle;
        }
    }

    /// Report an issue (⚙ menu).
    fn report(&mut self, ctx: &egui::Context) {
        let v = selected(self.snapshot.as_ref(), self.selected);
        let link = self.commands.hub.link_status();
        let now = debug::report::Now {
            adapter: &self.adapter,
            vehicle: v.map(|v| format!("{:?} (sysid {})", v.firmware, v.sysid)),
            link: link
                .connected
                .then(|| if link.playback { "a log played back".into() } else { link.description }),
        };
        self.debug.report.ui(ctx, &now);
    }

    /// Changes that won't be there at the next start: ask before the window closes.
    fn closing(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.close && self.plan.is_unsaved() && !self.plan.is_empty() && !self.kept.works() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ask_close = true;
        }
        if !self.ask_close {
            return;
        }
        let answer = egui::Modal::new(egui::Id::unique("close")).show(ctx, |ui| {
            ui.label("The mission has unsaved changes.");
            ui.horizontal(|ui| (ui.button("Close without saving").clicked(), ui.button("Cancel").clicked()))
                .inner
        });
        if answer.inner.0 {
            self.close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if answer.inner.0 || answer.inner.1 || answer.should_close() {
            self.ask_close = false;
        }
    }

    /// The bottom bar: how fast it draws, and what the map holds.
    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            self.fps(ui);
            let place = self.maps.shown().map(|m| {
                let c = m.camera;
                let (lat, lon) = lat_lon([c.x, c.y]);
                let at = units::of(ui.ctx()).position(lat, lon, 5);
                let loading = self.maps.tiles_pending();
                format!("{at}  zoom {:.1}  |  tiles {} drawn, {loading} loading  |  ", c.zoom, m.tiles_drawn())
            });
            let points = self.maps.world.track_points();
            ui.weak(format!("{}{points} track points  |  {}", place.unwrap_or_default(), self.adapter));
        });
    }

    /// Frames per second while the window is being drawn. It is drawn only when something changes,
    /// so at rest there is no rate to show, unless it is told to draw all the time.
    fn fps(&mut self, ui: &mut egui::Ui) {
        let t = theme::of(ui.ctx());
        let text = if self.frame_ms > 0.0 {
            format!("{:.0} FPS", 1000.0 / self.frame_ms)
        } else {
            "Idle".into()
        };
        // One width, so nothing beside it moves.
        let (r, response) = ui.allocate_exact_size(egui::vec2(60.0, ui.available_height()), egui::Sense::click());
        let color = if self.draw_always || response.hovered() { t.accent } else { t.text };
        ui.painter()
            .text(r.left_center(), egui::Align2::LEFT_CENTER, text, theme::bold(t.font_size - 1.0), color);
        let hint = format!("{:.2} ms per frame. Click: draw all the time, to measure.", self.frame_ms);
        if response.on_hover_text(hint).clicked() {
            self.draw_always = !self.draw_always;
        }
    }
}

/// Where a mouse button just went down in this window; not on a menu, which is part of what opened it.
fn press(ui: &egui::Ui) -> Option<egui::Pos2> {
    let at = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())?;
    let menu = egui::Popup::is_any_open(ui.ctx()) && ui.ctx().layer_id_at(at).is_some_and(|l| l.order >= egui::Order::Foreground);
    (!menu).then_some(at)
}

/// No more frames than the display shows (vsync); SETTINGS > General. A benchmark has `--vsync` instead.
pub const LIMIT_FRAME_RATE: settings::Key<bool> = settings::Key::new("native.limitFrameRate.v1", || true);
/// The bottom bar with the frame rate and the map's numbers (⚙ menu).
const DEBUG_BAR: settings::Key<bool> = settings::Key::new("native.debugBar.v1", || false);

fn selected(s: Option<&Snapshot>, sysid: Option<u8>) -> Option<&VehicleState> {
    s?.vehicles.iter().find(|v| Some(v.sysid) == sysid)
}

/// A connection string; UDP listens on this PC only unless `lan` (no firewall prompt).
pub fn parse_link(s: &str, lan: bool) -> Option<LinkConfig> {
    let mut c = LinkConfig::parse(s)?;
    if let LinkConfig::UdpIn { local_only, .. } = &mut c {
        *local_only = !lan;
    }
    Some(c)
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.script.is_some() || self.screenshot.is_some() {
            // Behind other windows too: a hidden one isn't drawn, and the script would wait forever.
            // It holds for one frame.
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::RequestPaintWhileHidden);
        }
        if let Some(s) = self.script.as_mut().filter(|_| input.viewport_id == egui::ViewportId::ROOT) {
            s.feed(ctx, input, &self.on_screen);
        }
        if self.guards.may_run(Part::EditMenu, std::time::Instant::now(), ctx.cumulative_frame_nr())
            && guard::catch(Part::EditMenu, || edit_menu::feed(ctx, input)).is_none()
        {
            self.guards.failed(Part::EditMenu, ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(s) = &mut self.script {
            s.was_read();
        }
        self.part(&ctx, Part::Look, |_| {
            theme::apply_saved(&ctx);
            units::apply(&ctx);
        });
        self.part(&ctx, Part::Saved, |s| {
            s.load_profile(&ctx);
            s.bring_over(&ctx);
        });
        let told = self.part(&ctx, Part::Telemetry, Self::take_telemetry).is_some();
        // Not told how the vehicles are: the buttons ask as if one were armed.
        let armed = !told || self.snapshot.as_ref().is_some_and(|s| s.vehicles.iter().any(|v| v.armed));
        confirm_styles::share(&ctx, armed);
        // Not again for a frame drawn a second time.
        if ctx.current_pass_index() == 0 {
            self.count_frame(&ctx);
        }
        if self.bench.is_none() {
            // Of every window; costs nothing while it stays the same.
            frame.set_wgpu_surface_config(surface_config(LIMIT_FRAME_RATE.get()));
        }
        if let Some(b) = &mut self.bench {
            ctx.request_repaint();
            let (world, map) = self.maps.get(Screen::Flight, &Panel::Map.into(), &ctx);
            if !b.frame(world, map, &ctx, frame.info().cpu_usage.map(|s| s * 1000.0)) {
                b.print(map.size_px, &self.adapter, self.vsync);
                self.bench = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.work(&ctx);

        ui.spacing_mut().item_spacing.y = 0.0;
        let window = ui.max_rect();
        if self.bench.is_none() {
            let top = ui.available_rect_before_wrap();
            let top = top.with_max_y(top.top() + popout_bar::HEIGHT);
            if self.part(&ctx, Part::TitleBar, |s| s.title_bar(ui, top)).is_none() && popout_bar::main(ui, top, "MCS", |_, at| at.left()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.advance_cursor_after_rect(top);
            let top = ui.available_rect_before_wrap();
            let top = top.with_max_y(top.top() + top_bar::HEIGHT);
            let bar = || egui::UiBuilder::new().max_rect(top);
            if self.part(&ctx, Part::TopBar, |s| ui.scope_builder(bar(), |ui| s.top_bar(ui))).is_none() {
                ui.scope_builder(bar(), |ui| self.plain_bar(ui));
            }
            ui.advance_cursor_after_rect(top);
            self.guards.lines(ui);
        }
        let mut below = ui.available_rect_before_wrap();
        let mut bar = None;
        if DEBUG_BAR.get() {
            let (above, under) = below.split_top_bottom_at_y(below.bottom() - 20.0);
            (below, bar) = (above, Some(under));
        } else {
            // Nothing on screen would say so.
            self.draw_always = false;
        }
        ui.painter().rect_filled(below, 0.0, egui::Color32::BLACK);
        ui.scope_builder(egui::UiBuilder::new().max_rect(below), |ui| self.screen(ui));
        if let Some(bar) = bar {
            self.part(&ctx, Part::DebugBar, |s| {
                ui.painter().rect_filled(bar, 0.0, theme::of(&ctx).bg_bar);
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(egui::vec2(6.0, 2.0))), |ui| s.status(ui));
            });
        }
        if platform::DESKTOP {
            popout_bar::edges(ui, window);
        }
        self.part(&ctx, Part::MissionQuestions, |s| {
            let target = s.target();
            s.mission.ask(&ctx, &mut s.plan, &s.commands, target);
        });
        self.part(&ctx, Part::ParamQuestions, |s| s.params.dialogs(&ctx));
        self.part(&ctx, Part::ServiceQuestions, |s| s.services.overlay(&ctx));
        self.part(&ctx, Part::Toasts, |s| {
            s.mission.toast(&ctx);
            toast::ui(&ctx);
        });
        self.part(&ctx, Part::About, |s| s.about.ui(&ctx));
        self.part(&ctx, Part::Report, |s| s.report(&ctx));
        self.part(&ctx, Part::EditMenu, |_| edit_menu::ui(&ctx));
        self.part(&ctx, Part::NetQuestion, |_| net_ui::ask(&ctx));
        if self.script.is_some() {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
        self.part(&ctx, Part::Closing, |s| s.closing(&ctx));
        self.part(&ctx, Part::WindowPlace, |s| {
            s.review.review.settle();
            if s.bench.is_none() && s.screenshot.is_none() {
                s.dock.window.note(&ctx);
            }
            if ctx.input(|i| i.pointer.any_released()) {
                s.dock.save();
                s.maps.save();
            }
        });

        if self.screenshot.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
            let ready = self
                .script
                .as_ref()
                .map_or(self.started.elapsed() > Duration::from_secs(8), script::Script::is_done);
            if ready {
                let path = self.screenshot.take().unwrap_or_default();
                let (texts, on_screen) = (self.texts.take(), self.on_screen.clone());
                let close = ctx.clone();
                ctx.request_screenshot(move |shot| {
                    save_png(&path, &shot);
                    if let Some(file) = &texts
                        && let Err(e) = on_screen.save(file)
                    {
                        log::error!("the texts on screen were not saved in {}: {e}", file.display());
                    }
                    close.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        }
    }

    fn on_exit(&mut self) {
        // Each by itself: the plan is kept and the vehicle let go whatever else broke.
        let done = [
            guard::catch(Part::PlanKept, || self.kept.stop(&self.plan)),
            guard::catch(Part::Services, || self.services.stop()),
            guard::catch(Part::WindowPlace, || {
                self.maps.save();
                self.dock.save();
            }),
        ];
        if done.contains(&None) {
            log::error!("something could not be kept or stopped on closing");
        }
        services::store::flush();
        settings::flush();
    }
}

fn save_png(path: &std::path::Path, shot: &egui::ColorImage) {
    let [w, h] = shot.resolution();
    let bytes: Vec<u8> = shot.pixels().iter().flat_map(|c| c.to_array()).collect();
    if let Err(e) = image::save_buffer(path, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
        eprintln!("screenshot not saved in {}: {e}", path.display());
    }
}
