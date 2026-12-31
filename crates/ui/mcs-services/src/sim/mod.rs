//! SIMULATE: ArduPilot's simulator on this PC (src/panels/sim/). `Sim` draws its two panels:
//! the options with Start and Stop, and what the simulator's start reported.

mod field;
pub mod flag;
pub mod options;
mod runner;
#[cfg_attr(target_arch = "wasm32", path = "demo.rs")]
mod start;

use mcs_ui::bidi;
use mcs_ui::i18n::Msg;
use mcs_ui::shown::Shown;
use mcs_ui::{msg, tr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::{self, Align2, Color32, FontId, Id, Mesh, Pos2, Rect, RichText, Shape, Stroke, Ui, vec2};
use mcs_map::srtm::Terrain;
use mcs_sitl::{SITL_TCP_PORT, SitlFrame, SitlFrameInfo, SitlVehicle};
use mcs_vehicle::hub::Hub;

use field::{Number, Position};
use mcs_pages::messages::Inbox;
use mcs_platform::DESKTOP;
use mcs_ui::coords::{self, Format};
use mcs_ui::fit;
use mcs_ui::theme::{self, Theme};
use mcs_ui::units::{self, Quantity};
use options::{CHANNELS, SITES, SPEEDS, SimOptions, VEHICLES, realflight_host, valid_port, with_realflight};
pub use runner::bundled_commits;
use runner::{GroundAt, Runner};

const LAT_LON_STEP: f64 = 1e-5;
const NO_LOG: Msg = msg!(
    "The first start uses the simulator that came with MCS (the stable version of every vehicle except Heli) or downloads it (about 15 MB) from firmware.ardupilot.org. Later starts work offline."
);
const NO_LOG_IN_DEMO: Msg = msg!("Start puts the demo's plane on the ground at the start position, disarmed, with a full battery.");

#[derive(Clone, Copy)]
enum File {
    Program,
    Params,
}

/// RealFlight on `host`: what to set up there.
fn realflight_help(host: &str) -> String {
    let connect = tr!(
        "RealFlight at {realFlight}. RealFlight 8: version 8.00.055 or newer (the link is always on). RealFlight 9: turn on RealFlight Link in Settings > Physics; Evolution: Esc > Settings > Physics > Quality. Set both \"Pause Sim…\" options to No. After Start, reset the aircraft in RealFlight (spacebar).",
        realFlight = host
    );
    let fly = tr!(
        "Pick the model's .parm file as Parameter file above. The flight mode follows your controller's channel 8 switch in RealFlight: at the start and whenever it moves."
    );
    let field = tr!(
        "To see RealFlight's field on the map, open the same airport in RealFlight as Flying site here: the start position is where RealFlight puts the aircraft, the heading the way it faces there."
    );
    format!("{connect} {fly} {field}")
}

/// The ground at the start, looked up off the UI thread.
#[derive(Default)]
struct Ground {
    at: Option<(f64, f64)>,
    height: Option<f64>,
    job: Option<Receiver<Terrain>>,
    /// Its square is being downloaded: look again then.
    again: Option<Instant>,
}

pub struct Sim {
    runner: Runner,
    heights: GroundAt,
    frames: Vec<SitlFrameInfo>,
    /// "Re-download simulator": until a start with it worked, never saved.
    update: bool,
    updating: bool,
    ground: Ground,
    browsing: Option<(File, Receiver<Option<PathBuf>>)>,
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.runner.close();
    }
}

/// How wide the options are in a window of their own.
const FITS: f32 = 360.0;

impl Sim {
    pub fn new(hub: Arc<Hub>, inbox: Inbox, heights: GroundAt, shown: &Shown) -> Self {
        Self {
            runner: Runner::new(hub, inbox, heights.clone(), shown.clone()),
            heights,
            frames: mcs_sitl::frames(),
            update: false,
            updating: false,
            ground: Ground::default(),
            browsing: None,
        }
    }

    /// For automation, as in the app: `MCS_AUTOSITL=plane|quadplane|copter|heli|rover|boat` starts
    /// that simulator with the default options; `saved`: with the saved ones.
    pub fn autostart(&mut self, saved: &SimOptions) {
        let Ok(name) = std::env::var("MCS_AUTOSITL") else { return };
        if name == "saved" {
            self.start(saved);
        } else if let Some((vehicle, _)) = VEHICLES.iter().find(|v| v.1.english().eq_ignore_ascii_case(&name)) {
            self.start(&SimOptions {
                vehicle: *vehicle,
                ..Default::default()
            });
        }
    }

    /// End the simulator with MCS.
    pub fn close(&self) {
        self.runner.close();
    }

    fn start(&mut self, o: &SimOptions) {
        let name = VEHICLES.iter().find(|v| v.0 == o.vehicle).map_or("", |v| v.1.tr());
        let port = self.runner.forced_port().unwrap_or(o.port);
        self.runner.start(name, o.sitl(self.update, port), port);
        self.updating = self.update;
    }

    fn poll(&mut self, o: &mut SimOptions, ctx: &egui::Context) {
        if self.updating && self.runner.state().ready {
            (self.update, self.updating) = (false, false);
        }
        if let Some((file, rx)) = &self.browsing {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                r => {
                    if let Ok(Some(path)) = r {
                        let path = path.display().to_string();
                        match file {
                            File::Program => o.custom_binary = path,
                            File::Params => o.params_file = path,
                        }
                    }
                    self.browsing = None;
                }
            }
        }
        let g = &mut self.ground;
        match g.job.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => {}
            Some(r) => {
                g.job = None;
                g.height = match r {
                    Ok(Terrain::Height(h)) => Some(h),
                    Ok(Terrain::Ocean) => Some(0.0),
                    _ => None,
                };
                g.again = matches!(r, Ok(Terrain::Downloading)).then(|| Instant::now() + Duration::from_secs(2));
            }
            None => {}
        }
        let at = (o.home_lat, o.home_lon);
        if g.job.is_none() && (g.at != Some(at) || g.again.is_some_and(|a| a <= Instant::now())) {
            (g.at, g.again) = (Some(at), None);
            let heights = self.heights.clone();
            g.job = Some(away(ctx, move || heights(at.0, at.1)));
        }
        if let Some(a) = g.again {
            ctx.request_repaint_after(a.saturating_duration_since(Instant::now()));
        }
    }

    fn browse(&mut self, file: File, now: &str, ctx: &egui::Context) {
        let (name, extensions): (_, &[&str]) = match file {
            File::Program => (tr!("SITL program"), &["exe", "elf"]),
            File::Params => (tr!("Parameter files"), &["parm", "param"]),
        };
        let mut dialog = mcs_platform::FileDialog::new()
            .add_filter(bidi::unmarked(name), extensions)
            .add_filter(bidi::unmarked(tr!("All files")), &["*"]);
        if let Some(dir) = std::path::Path::new(now.trim()).parent().filter(|d| !d.as_os_str().is_empty()) {
            dialog = dialog.set_directory(dir);
        }
        self.browsing = Some((file, away(ctx, move || dialog.pick_file())));
    }

    /// The "Simulator" panel.
    pub fn setup(&mut self, ui: &mut Ui, o: &mut SimOptions) {
        let t = theme::of(ui.ctx());
        self.poll(o, ui.ctx());
        let (running, busy, progress) = {
            let s = self.runner.state();
            let p = s.progress.filter(|_| s.starting).map(|p| (p, s.message.clone()));
            (s.running, s.starting, p)
        };
        egui::Frame::new().inner_margin(6.0).show(ui, |ui| {
            // Start and Stop stay in view while the options above them scroll.
            let footer = if progress.is_some() { 82.0 } else { 50.0 };
            let room = (ui.available_height() - footer).max(40.0);
            let shown = egui::ScrollArea::vertical().auto_shrink([false, true]).max_height(room).show(ui, |ui| {
                ui.add_enabled_ui(!busy, |ui| self.options(ui, t, o));
            });
            fit::tell(ui, vec2(FITS, shown.content_size.y) - vec2(shown.inner_rect.width(), room), 0);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let button = |ui: &mut Ui, on: bool, text: &str, fill: Color32, border: Color32| {
                    let text = RichText::new(text).font(theme::bold(14.0));
                    let b = egui::Button::new(text).fill(fill).stroke(Stroke::new(1.0, border));
                    // One size for Start and Restart.
                    ui.add_enabled_ui(on, |ui| ui.add_sized([96.0, 37.0], b).clicked()).inner
                };
                let start = if running {
                    tr!("restart the simulator" => "Restart")
                } else {
                    tr!("start the simulator" => "Start")
                };
                if button(ui, !busy, start, t.accent_dim, t.accent) {
                    self.start(o);
                }
                if button(ui, running || busy, tr!("stop the simulator" => "Stop"), t.danger_dim, t.danger) {
                    self.runner.stop();
                }
            });
            if let Some((p, message)) = progress {
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), egui::Sense::hover());
                let painter = ui.painter().with_clip_rect(r);
                painter.rect_filled(r, 3.0, t.bg_input);
                painter.rect_filled(r.with_max_x(r.left() + r.width() * p.clamp(0.0, 1.0)), 3.0, t.accent_dim);
                painter.rect_stroke(r, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                let text = format!("{message} {:.0}%", p * 100.0);
                painter.text(r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(11.0), t.text);
            }
        });
    }

    fn options(&mut self, ui: &mut Ui, t: Theme, o: &mut SimOptions) {
        let realflight = realflight_host(&o.extra_args);
        ui.spacing_mut().item_spacing.y = 3.0;
        if DESKTOP {
            self.model(ui, t, o, realflight.is_some());
        } else {
            note(
                ui,
                t,
                tr!("The web demo simulates a plane. MCS for the desktop runs ArduPilot's own simulator, with all its vehicles."),
            );
        }

        label(ui, t, tr!("Start position"), tr!("(or right-click the map)"));
        if let Some((lat, lon)) = position(ui, (o.home_lat, o.home_lon)) {
            o.set_start(lat, lon);
        }

        let u = units::of(ui.ctx());
        let unit = u.label(Quantity::Alt);
        label(ui, t, &tr!("Ground altitude ({altUnit} MSL)", altUnit = unit), "");
        ui.horizontal(|ui| {
            let terrain = self.ground.height.map(|h| u.number(Quantity::Alt, h, 0));
            let empty = terrain.map_or("0".into(), |h| tr!("{height} (terrain)", height = h));
            let alt = Number {
                id: Id::unique(("sim", "alt")),
                width: 110.0,
                value: o.home_alt.map(|v| u.convert(Quantity::Alt, v)),
                decimals: 2,
                empty: Some(&empty),
                valid: |_| true,
                wheel: None,
            };
            if let Some(v) = alt.ui(ui, "") {
                o.home_alt = v.map(|v| u.to_si(Quantity::Alt, v));
            }
            let from = match (o.home_alt, self.ground.height) {
                (Some(_), _) => tr!("ground altitude typed by the user" => "manual").into(),
                (None, Some(_)) => tr!("from terrain cache").into(),
                (None, None) => tr!("no terrain data here: 0 {altUnit}", altUnit = unit),
            };
            ui.label(RichText::new(from).color(t.text_muted));
        });

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.vertical(|ui| {
                ui.set_width(72.0);
                let hint = tr!("With RealFlight: the way RealFlight's aircraft faces where it starts. MCS turns RealFlight's world to match, so the heading and track on the map are true.");
                let r = label(ui, t, tr!("Heading (°)"), "");
                if realflight.is_some() {
                    r.on_hover_text(hint);
                }
                let heading = Number {
                    id: Id::unique(("sim", "heading")),
                    width: 70.0,
                    value: Some(o.heading),
                    decimals: 2,
                    empty: Some("0"),
                    valid: |_| true,
                    wheel: None,
                };
                if let Some(v) = heading.ui(ui, "") {
                    o.heading = v.unwrap_or(0.0);
                }
            });
            ui.vertical(|ui| {
                label(ui, t, tr!("Speed-up"), "");
                ui.add_enabled_ui(realflight.is_none(), |ui| {
                    let now = if realflight.is_some() { 1 } else { o.speedup };
                    let r = select(ui, "speed", format!("{now}×"), 62.0, |ui| {
                        for s in SPEEDS {
                            ui.selectable_value(&mut o.speedup, s, format!("{s}×"));
                        }
                    });
                    r.on_disabled_hover_text(tr!("RealFlight runs in real time"));
                });
            });
            if DESKTOP {
                ui.vertical(|ui| {
                    let hint = tr!("The port the simulator listens on for MCS. Change it when another program, such as a second simulator, uses it. The simulator also uses the ports 2 and 3 after it, so leave 10 between two simulators (5760, 5770). Empty: 5760.");
                    label(ui, t, tr!("TCP port"), "").on_hover_text(hint);
                    let default = SITL_TCP_PORT.to_string();
                    let port = Number {
                        id: Id::unique(("sim", "port")),
                        width: 70.0,
                        value: Some(o.port.into()),
                        decimals: 0,
                        empty: Some(&default),
                        valid: valid_port,
                        wheel: None,
                    };
                    if let Some(v) = port.ui(ui, hint) {
                        o.port = v.map_or(SITL_TCP_PORT, |v| v as u16);
                    }
                });
            }
        });

        ui.add_space(6.0);
        ui.checkbox(&mut o.wipe, tr!("Reset parameters"))
            .on_hover_text(tr!("Reset the simulated vehicle's parameters to defaults"));
        if DESKTOP {
            ui.checkbox(&mut self.update, tr!("Re-download simulator"))
                .on_hover_text(tr!("Download the simulator again even if it is already cached"));
            self.own_files(ui, t, o, realflight);
        }
    }

    /// What it is started with beyond that: the user's own program, parameters and arguments.
    fn own_files(&mut self, ui: &mut Ui, t: Theme, o: &mut SimOptions, realflight: Option<String>) {
        ui.add_space(6.0);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, t.border));

        let hint = tr!(
            "Run your own SITL build (a Windows .exe, or an ArduPilot .elf) instead of the downloaded one. The vehicle buttons still choose the model and default parameters."
        );
        label(ui, t, tr!("Custom SITL program"), tr!("(optional)")).on_hover_text(hint);
        self.file(ui, &mut o.custom_binary, File::Program);
        if !o.custom_binary.trim().is_empty() {
            note(ui, t, tr!("Release is ignored; runtime files still come from the stable release."));
        }

        let hint = tr!(
            "Loaded when the simulator starts, after the physics model's default parameters, so its values win. With RealFlight: the .parm file that comes with ArduPilot's RealFlight model."
        );
        label(ui, t, tr!("Parameter file"), tr!("(optional)")).on_hover_text(hint);
        self.file(ui, &mut o.params_file, File::Params);
        if !o.params_file.trim().is_empty() && !o.wipe {
            note(
                ui,
                t,
                tr!("Values already saved on the simulated vehicle stay. Tick Reset parameters to start from this file."),
            );
        }

        let hint =
            tr!("Added to the end of the simulator's command line, as Mission Planner's 'Extra command line'. Use double quotes around values with spaces.");
        label(ui, t, tr!("Extra arguments"), tr!("(optional)")).on_hover_text(hint);
        ui.horizontal(|ui| {
            path(ui, &mut o.extra_args, tr!("e.g. --serial1 udpclient:127.0.0.1:14560"), 85.0);
            let mut b = egui::Button::new("RealFlight");
            if realflight.is_some() {
                b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
            }
            let hint = tr!("Fly RealFlight's physics (RealFlight 8.00.055 or newer, 9 or Evolution, with its RealFlight Link on): adds --model flightaxis:127.0.0.1. For RealFlight on another PC, change 127.0.0.1 to its IP address.");
            if ui.add_sized([76.0, 24.0], b).on_hover_text(hint).clicked() {
                o.extra_args = with_realflight(&o.extra_args);
                o.speedup = 1;
            }
        });
        if let Some(host) = realflight {
            note(ui, t, &realflight_help(&host));
        }
    }

    /// Which vehicle, physics and release, and RealFlight's fields.
    fn model(&mut self, ui: &mut Ui, t: Theme, o: &mut SimOptions, realflight: bool) {
        vehicles(ui, t, o);

        label(ui, t, tr!("Physics model"), "").on_hover_text(if realflight {
            tr!("With RealFlight, RealFlight's aircraft gives the physics; this still picks the default parameters.")
        } else {
            tr!("SITL's built-in physics model for this vehicle (ArduPilot's frame name in brackets). Each model keeps its own parameters.")
        });
        let frames = || self.frames.iter().filter(|f| f.vehicle == o.vehicle);
        let frame = o.frame.or_else(|| frames().find(|f| f.default).map(|f| f.frame));
        let name = |f: &SitlFrameInfo| format!("{} ({})", f.label, frame_name(f.frame));
        let shown = frames().find(|f| Some(f.frame) == frame).map(name).unwrap_or_default();
        let mut picked = None;
        select(ui, "frame", shown, 248.0, |ui| {
            for f in frames() {
                if ui.selectable_label(Some(f.frame) == frame, name(f)).clicked() {
                    picked = Some(f.frame);
                }
            }
        });
        o.frame = picked.or(o.frame);

        label(ui, t, tr!("ArduPilot release channel" => "Release"), "");
        ui.add_enabled_ui(o.custom_binary.trim().is_empty(), |ui| {
            let shown = CHANNELS.iter().find(|c| c.0 == o.channel).map_or("", |c| c.1.tr());
            select(ui, "channel", shown.into(), 160.0, |ui| {
                for (c, name) in CHANNELS {
                    ui.selectable_value(&mut o.channel, c, name.tr());
                }
            });
        });

        label(ui, t, tr!("Flying site (RealFlight)"), "").on_hover_text(tr!(
            "Places of RealFlight's airports in the real world: sets the start position, ground altitude and heading below."
        ));
        let site = o.site();
        select(
            ui,
            "site",
            site.map_or(tr!("simulator start position: not one of the listed flying sites" => "Custom"), |s| s.name)
                .into(),
            282.0,
            |ui| {
                for s in &SITES {
                    if ui.selectable_label(site == Some(s), s.name).clicked() {
                        o.set_site(s);
                    }
                }
            },
        );
    }

    /// A file's path, with Browse… and ✕ (none).
    fn file(&mut self, ui: &mut Ui, value: &mut String, file: File) {
        let (hint, none) = match file {
            File::Program => (tr!("Use the downloaded simulator"), tr!("Use the downloaded simulator again")),
            File::Params => (tr!("The physics model's defaults only"), tr!("Use the physics model's defaults only")),
        };
        ui.horizontal(|ui| {
            let set = !value.trim().is_empty();
            path(ui, value, hint, if set { 115.0 } else { 82.0 });
            ui.add_enabled_ui(self.browsing.is_none(), |ui| {
                if ui.add_sized([76.0, 24.0], egui::Button::new(tr!("Browse…"))).clicked() {
                    self.browse(file, value, ui.ctx());
                }
            });
            if set && ui.add_sized([24.0, 24.0], egui::Button::new("✕")).on_hover_text(none).clicked() {
                value.clear();
            }
        });
    }

    /// The "Simulator Log" panel.
    pub fn log(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let frame = egui::Frame::new().fill(t.bg_input).stroke(Stroke::new(1.0, t.border)).inner_margin(6.0);
        frame.show(ui, |ui| {
            let s = self.runner.state();
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let line = |text: &str| RichText::new(text).font(FontId::monospace(11.0));
                if s.log.is_empty() {
                    ui.add(egui::Label::new(line(if DESKTOP { NO_LOG } else { NO_LOG_IN_DEMO }.tr()).color(t.text_muted)).wrap());
                }
                for l in &s.log {
                    ui.add(egui::Label::new(line(l)).wrap());
                }
            });
        });
    }
}

/// The start position, in the format positions are shown in: a new one, when entered. Its menu
/// (right-click) has the other formats.
fn position(ui: &mut Ui, at: (f64, f64)) -> Option<(f64, f64)> {
    let set = units::of(ui.ctx()).format;
    // Picked in the menu, for one entry.
    let entering = Id::unique(("sim", "enter as"));
    let once: Option<Format> = ui.data(|d| d.get_temp(entering));
    let format = once.unwrap_or(set);
    let mut new = None;
    let hint = |what: &str| {
        let all = coords::in_all_formats(at.0, at.1, 7);
        format!("{what}\n{all}\n{}", tr!("Right-click to enter or copy it in another format."))
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let room = ui.available_width();
        if once.is_some() || format != Format::Dd {
            let one = Position {
                id: position_id(format),
                width: room.min(260.0),
                at,
                format,
                hint: &hint(tr!("Start position")),
            };
            let (r, entered) = one.ui(ui);
            new = entered;
            if once.is_some() && r.lost_focus() {
                ui.data_mut(|d| d.remove::<Format>(entering));
            }
            r.context_menu(position_menu(at, entering));
            return;
        }
        let cell = |id: &str, value, valid| Number {
            id: Id::unique(("sim", id)),
            width: ((room - 8.0) / 2.0).min(260.0),
            value: Some(value),
            decimals: 7,
            empty: None,
            valid,
            wheel: Some(LAT_LON_STEP),
        };
        let (r, lat) = cell("lat", at.0, |v| v.abs() <= 90.0).show(ui, &hint(tr!("Start latitude")));
        r.context_menu(position_menu(at, entering));
        let (r, lon) = cell("lon", at.1, |v| v.abs() <= 180.0).show(ui, &hint(tr!("Start longitude")));
        r.context_menu(position_menu(at, entering));
        if let Some(Some(lat)) = lat {
            new = Some((lat, at.1));
        }
        if let Some(Some(lon)) = lon {
            new = Some((new.map_or(at.0, |p| p.0), lon));
        }
    });
    new
}

fn position_id(f: Format) -> Id {
    Id::unique(("sim", "position", f.short()))
}

fn position_menu(at: (f64, f64), entering: Id) -> impl FnOnce(&mut Ui) {
    move |ui| {
        ui.weak(tr!("Start position"));
        for f in Format::ALL {
            let example = field::example(f);
            let hint = match f {
                Format::Dd => tr!("Type the position as latitude, longitude in degrees (e.g. {example})", example),
                Format::Dms => tr!("Type the position as degrees, minutes, seconds (e.g. {example})", example),
                _ => tr!("Type the position as {format} (e.g. {example})", format = f.short(), example),
            };
            let b = ui.button(tr!("Enter as {format}…", format = format_name(f)));
            if b.on_hover_text(hint).clicked() {
                ui.data_mut(|d| d.insert_temp(entering, f));
                ui.memory_mut(|m| m.request_focus(position_id(f)));
            }
        }
        ui.separator();
        for f in Format::ALL {
            let text = coords::format(at.0, at.1, 7, f);
            let b = ui.button(tr!("Copy as {format}", format = format_name(f))).on_hover_text(&text);
            if b.clicked() {
                ui.ctx().copy_text(text);
            }
        }
    }
}

fn format_name(f: Format) -> &'static str {
    if f == Format::Dd {
        tr!("position format: latitude, longitude" => "Lat, Lon")
    } else {
        f.short()
    }
}

/// Run `work` off the UI thread and wake the UI for its result.
fn away<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let spawned = mcs_platform::spawn("sim-panel", move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
    if let Err(e) = spawned {
        log::error!("the simulator panel's thread could not start: {e}");
    }
    rx
}

/// ArduPilot's own name for it (`sim_vehicle.py -f`), as it is serialized.
fn frame_name(f: SitlFrame) -> String {
    serde_json::to_value(f).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// A field's name above it, `more` in brackets after it.
fn label(ui: &mut Ui, t: Theme, text: &str, more: &str) -> egui::Response {
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{text} {more}").trim_end()).color(t.text_muted))
}

fn note(ui: &mut Ui, t: Theme, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(t.text_muted)).wrap());
}

fn select(ui: &mut Ui, id: &str, shown: String, width: f32, list: impl FnOnce(&mut Ui)) -> egui::Response {
    egui::ComboBox::from_id_salt(("sim", id))
        .selected_text(shown)
        .width(width)
        .height(360.0)
        .show_ui(ui, list)
        .response
}

/// A text field filling the row but for `rest`.
fn path(ui: &mut Ui, value: &mut String, hint: &str, rest: f32) {
    let width = (ui.available_width() - rest).max(60.0);
    let font = FontId::monospace(12.0);
    let hint = RichText::new(hint).font(font.clone());
    let r = ui.add_sized(
        [width, 24.0],
        egui::TextEdit::singleline(value).font(font).hint_text(hint).align(egui::Align2::LEFT_CENTER),
    );
    if !value.trim().is_empty() {
        r.on_hover_text(value.trim());
    }
}

fn vehicles(ui: &mut Ui, t: Theme, o: &mut SimOptions) {
    const GAP: f32 = 6.0;
    let width = (ui.available_width() - 2.0 * GAP) / 3.0;
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    for three in VEHICLES.chunks(3) {
        ui.horizontal(|ui| {
            for &(v, name) in three {
                let on = o.vehicle == v;
                let mut b = egui::Button::new("");
                if on {
                    b = b.fill(t.accent_dim).stroke(Stroke::new(1.0, t.accent));
                }
                let r = ui.add_sized([width, 71.0], b);
                let color = if on { theme::DEFAULT.accent } else { Color32::from_rgb(0xd0, 0xd0, 0xd0) };
                let at = Rect::from_center_size(r.rect.center() - vec2(0.0, 11.0), vec2(34.0, 34.0));
                icon(ui.painter(), at, v, color);
                let below = r.rect.center() + vec2(0.0, 21.0);
                ui.painter().text(below, Align2::CENTER_CENTER, name.tr(), theme::semibold(t.font_size), t.text);
                if r.clicked() && !on {
                    // Another vehicle's physics models are others.
                    (o.vehicle, o.frame) = (v, None);
                }
            }
        });
    }
    ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
    ui.add_space(6.0);
}

/// The app's map icons (src/panels/map/vehicleIcon.ts), drawn 32 wide.
fn icon(p: &egui::Painter, r: Rect, v: SitlVehicle, color: Color32) {
    let scale = r.width() / 32.0;
    let at = |(x, y): (f32, f32)| r.min + vec2(x, y) * scale;
    let line = Stroke::new(1.2 * scale, Color32::BLACK);
    let mut mesh = Mesh::default();
    // Fans of convex pieces: egui fills no other shapes.
    let mut piece = |points: &[(f32, f32)]| {
        let first = mesh.vertices.len() as u32;
        points.iter().for_each(|&q| mesh.colored_vertex(at(q), color));
        (1..points.len() as u32 - 1).for_each(|i| mesh.add_triangle(first, first + i, first + i + 1));
    };
    let outline = |points: &[(f32, f32)]| Shape::closed_line(points.iter().map(|&q| at(q)).collect::<Vec<Pos2>>(), line);
    match v {
        SitlVehicle::Plane | SitlVehicle::QuadPlane => {
            piece(&[
                (16.0, 2.0),
                (18.0, 12.0),
                (18.0, 17.0),
                (17.5, 25.0),
                (16.0, 28.5),
                (14.5, 25.0),
                (14.0, 17.0),
                (14.0, 12.0),
            ]);
            piece(&[(18.0, 12.0), (30.0, 18.0), (30.0, 20.0), (18.0, 17.0)]);
            piece(&[(14.0, 12.0), (2.0, 18.0), (2.0, 20.0), (14.0, 17.0)]);
            piece(&[(17.5, 25.0), (21.0, 28.0), (21.0, 30.0), (16.0, 28.5)]);
            piece(&[(14.5, 25.0), (11.0, 28.0), (11.0, 30.0), (16.0, 28.5)]);
            p.add(mesh);
            #[rustfmt::skip]
            p.add(outline(&[
                (16.0, 2.0), (18.0, 12.0), (30.0, 18.0), (30.0, 20.0), (18.0, 17.0), (17.5, 25.0), (21.0, 28.0), (21.0, 30.0),
                (16.0, 28.5), (11.0, 30.0), (11.0, 28.0), (14.5, 25.0), (14.0, 17.0), (2.0, 20.0), (2.0, 18.0), (14.0, 12.0),
            ]));
        }
        SitlVehicle::Copter | SitlVehicle::Heli => {
            for (a, b) in [((8.0, 8.0), (24.0, 24.0)), ((24.0, 8.0), (8.0, 24.0))] {
                p.line_segment([at(a), at(b)], Stroke::new(3.0 * scale, color));
            }
            for c in [(7.0, 7.0), (25.0, 7.0), (7.0, 25.0), (25.0, 25.0)] {
                p.circle(at(c), 5.0 * scale, color, line);
            }
            let nose = [(16.0, 5.0), (21.0, 15.0), (11.0, 15.0)].map(at).to_vec();
            p.add(Shape::convex_polygon(nose, Color32::from_rgb(0xff, 0x30, 0x30), line));
        }
        SitlVehicle::Rover | SitlVehicle::Boat => {
            piece(&[(16.0, 2.0), (27.0, 29.0), (16.0, 23.0)]);
            piece(&[(16.0, 2.0), (5.0, 29.0), (16.0, 23.0)]);
            p.add(mesh);
            p.add(outline(&[(16.0, 2.0), (27.0, 29.0), (16.0, 23.0), (5.0, 29.0)]));
        }
    }
}
