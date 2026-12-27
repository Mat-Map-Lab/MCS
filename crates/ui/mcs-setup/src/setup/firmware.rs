//! VEHICLE > Install Firmware (src/vehicle/InstallFirmware.tsx): ArduPilot's published firmware,
//! or an .apj / .px4 file, onto the flight controller through its USB bootloader; and the
//! bootloader itself. flash.rs does the work. Nothing looks at a port or a USB device before the
//! user confirmed.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::{self, Color32, ComboBox, Context, FontId, RichText, Sense, Stroke, TextFormat, Ui, text::LayoutJob, vec2};
use mcs_firmware::manifest::{FirmwareBuild, FirmwareRelease, FirmwareVehicle};
use mcs_vehicle::calibration::SetupCommand;
use mcs_vehicle::modes;
use mcs_vehicle::params::write_param_file;
use mcs_vehicle::vehicle::{VehicleClass, VehicleState};

use super::flash::{Bootloader, Choose, FileInfo, Firmware, FlashJob, FlashPhase, FlashState, Flasher, Outside, Real, file_name};
use super::kit::{self, Cx, Look, ask_as, button, no_aside, section};
use mcs_ui::job::Job;
use mcs_ui::theme::{self, Theme};
use mcs_ui::toast;

/// How often the progress shown is brought up to date.
const REFRESH: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Published,
    File,
}

const VEHICLES: [(FirmwareVehicle, Msg); 7] = [
    (FirmwareVehicle::Copter, msg!("vehicle type" => "Copter")),
    (FirmwareVehicle::Heli, msg!("vehicle type" => "Helicopter")),
    (FirmwareVehicle::Plane, msg!("vehicle type" => "Plane (and QuadPlane)")),
    (FirmwareVehicle::Rover, msg!("vehicle type" => "Rover / Boat")),
    (FirmwareVehicle::Sub, msg!("vehicle type" => "Sub")),
    (FirmwareVehicle::Blimp, msg!("vehicle type" => "Blimp")),
    (FirmwareVehicle::AntennaTracker, msg!("vehicle type" => "Antenna Tracker")),
];

const RELEASES: [(FirmwareRelease, Msg); 3] = [
    (FirmwareRelease::Stable, msg!("firmware release" => "Stable")),
    (FirmwareRelease::Beta, msg!("firmware release" => "Beta")),
    (FirmwareRelease::Dev, msg!("firmware release" => "Development (latest)")),
];

fn vehicle_label(v: FirmwareVehicle) -> &'static str {
    VEHICLES.iter().find(|(id, _)| *id == v).map_or("", |(_, l)| l.tr())
}

fn from_class(c: VehicleClass) -> Option<FirmwareVehicle> {
    Some(match c {
        VehicleClass::Plane | VehicleClass::Vtol => FirmwareVehicle::Plane,
        VehicleClass::Copter => FirmwareVehicle::Copter,
        VehicleClass::Heli => FirmwareVehicle::Heli,
        VehicleClass::Rover | VehicleClass::Boat => FirmwareVehicle::Rover,
        VehicleClass::Sub => FirmwareVehicle::Sub,
        VehicleClass::Other => return None,
    })
}

/// The board in the autopilot's banner ("CubeOrange 0035003B …"), if a build is for it.
fn board_from_banner(banner: Option<&str>, builds: &[FirmwareBuild]) -> Option<String> {
    let name = banner?.split_whitespace().next()?;
    builds.iter().find(|b| b.platform == name).map(|b| b.platform.clone())
}

fn no_builds_text(vehicle: FirmwareVehicle, release: &FirmwareRelease) -> String {
    let name = vehicle_label(vehicle);
    match release {
        FirmwareRelease::Version(v) => tr!(
            "ArduPilot publishes no {vehicleLabel} firmware for version {chosenVersion}: choose another release.",
            vehicleLabel = name,
            chosenVersion = v
        ),
        FirmwareRelease::Beta => tr!(
            "ArduPilot publishes no {vehicleLabel} firmware for the beta release: choose another release.",
            vehicleLabel = name
        ),
        FirmwareRelease::Dev => tr!(
            "ArduPilot publishes no {vehicleLabel} firmware for the development release: choose another release.",
            vehicleLabel = name
        ),
        FirmwareRelease::Stable => tr!(
            "ArduPilot publishes no {vehicleLabel} firmware for the stable release: choose another release.",
            vehicleLabel = name
        ),
    }
}

/// Something read once for `of`, and again when that changes.
struct Read<K, T> {
    of: Option<K>,
    job: Job<T>,
    got: Option<Result<T, String>>,
}

impl<K, T> Default for Read<K, T> {
    fn default() -> Self {
        Self {
            of: None,
            job: Job::default(),
            got: None,
        }
    }
}

impl<K: PartialEq, T: Send + 'static> Read<K, T> {
    /// `of`: None while it isn't wanted.
    fn want(&mut self, ctx: &Context, of: Option<K>, read: impl FnOnce() -> Result<T, String> + Send + 'static) {
        if self.of == of {
            return;
        }
        self.got = None;
        self.job.forget();
        if of.is_some() {
            self.job.start(ctx, "firmware list", read);
        }
        self.of = of;
    }

    /// Whether it just came.
    fn poll(&mut self) -> bool {
        let r = self.job.take();
        let came = r.is_some();
        self.got = r.or_else(|| self.got.take());
        came
    }

    fn list(&self) -> Option<&T> {
        self.got.as_ref()?.as_ref().ok()
    }

    fn error(&self) -> Option<&str> {
        self.got.as_ref()?.as_ref().err().map(String::as_str)
    }
}

/// Load firmware as confirmed: what, onto which vehicle on which link, and the parameters to save
/// first.
struct Load {
    from: Firmware,
    vehicle: Option<(u8, u64)>,
    params: Vec<(String, f64)>,
    /// Which reading of them.
    generation: u64,
}

pub struct InstallFirmware {
    flasher: Flasher,
    source: Source,
    /// None: the connected vehicle's.
    vehicle: Option<FirmwareVehicle>,
    release: FirmwareRelease,
    /// None: as `source`.
    bl_source: Option<Source>,
    builds: Read<(FirmwareVehicle, FirmwareRelease), Vec<FirmwareBuild>>,
    versions: Read<FirmwareVehicle, Vec<String>>,
    platform: Option<String>,
    /// The autopilot's banner `platform` was last chosen by.
    banner: Option<String>,
    file: Option<(PathBuf, FileInfo)>,
    pick_file: Job<Option<(PathBuf, FileInfo)>>,
    bl_file: Option<PathBuf>,
    pick_bl: Job<Option<PathBuf>>,
    backup: bool,
    /// Waiting for where to save the parameters.
    saving: Option<Load>,
    save_to: Job<Option<PathBuf>>,
    /// The parameters are being saved, the file and the board's port checked.
    starting: Job<()>,
    starting_what: &'static str,
    /// The autopilot's own bootloader update.
    bl_update: Job<String>,
    bl_answer: Option<(bool, String)>,
    /// Drawn since the last [`InstallFirmware::poll`]; the page is open.
    drawn: bool,
    open: bool,
}

impl Default for InstallFirmware {
    fn default() -> Self {
        Self::new(Arc::new(Real::default()))
    }
}

/// What the buttons depend on, as shown this frame.
struct Now<'a> {
    t: Theme,
    state: FlashState,
    vehicle: Option<&'a VehicleState>,
    connected: bool,
    armed: bool,
    /// The link open now.
    link: u64,
    /// The choices can't be changed: they are in use.
    locked: bool,
    /// Nothing else may start.
    busy: bool,
    kind: FirmwareVehicle,
    params_read: bool,
}

impl Now<'_> {
    /// Another link opened and its vehicles aren't here yet, or it is armed.
    fn vehicle_blocked(&self, cx: &Cx) -> Option<&'static str> {
        if self.connected && cx.link() != Some(self.link) {
            Some(tr!("The connection changed: waiting for the vehicle"))
        } else {
            self.armed.then_some(tr!("Disarm the vehicle first"))
        }
    }
}

impl InstallFirmware {
    pub fn new(outside: Arc<dyn Outside>) -> Self {
        Self {
            flasher: Flasher::new(outside),
            source: Source::Published,
            vehicle: None,
            release: FirmwareRelease::Stable,
            bl_source: None,
            builds: Read::default(),
            versions: Read::default(),
            platform: None,
            banner: None,
            file: None,
            pick_file: Job::default(),
            bl_file: None,
            pick_bl: Job::default(),
            backup: true,
            saving: None,
            save_to: Job::default(),
            starting: Job::default(),
            starting_what: "",
            bl_update: Job::default(),
            bl_answer: None,
            drawn: false,
            open: false,
        }
    }

    /// Confirmed, and not yet running.
    fn is_starting(&self) -> bool {
        self.saving.is_some() || self.starting.busy()
    }

    /// Something is starting or running: asked when an action runs, not when the page was drawn.
    fn busy(&self) -> bool {
        self.is_starting() || self.bl_update.busy() || self.flasher.state().phase.running()
    }

    fn bl_source(&self) -> Source {
        self.bl_source.unwrap_or(self.source)
    }

    fn build(&self) -> Option<&FirmwareBuild> {
        let platform = self.platform.as_ref()?;
        self.builds.list()?.iter().find(|b| b.platform == *platform)
    }

    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx) {
        self.open = std::mem::take(&mut self.drawn);
        let banner = cx.vehicle.and_then(|v| v.board.clone());
        let new_banner = banner != self.banner;
        self.versions.poll();
        if (self.builds.poll() || new_banner)
            && let Some(list) = self.builds.list()
            && !self.platform.as_ref().is_some_and(|p| list.iter().any(|b| b.platform == *p))
        {
            self.platform = board_from_banner(banner.as_deref(), list);
        }
        self.banner = banner;
        match self.pick_file.take() {
            Some(Ok(Some(f))) => self.file = Some(f),
            Some(Err(e)) => {
                self.file = None;
                toast::bad(ctx, tr!("Firmware file: {error}", error = e));
            }
            _ => {}
        }
        match self.pick_bl.take() {
            Some(Ok(Some(f))) => self.bl_file = Some(f),
            Some(Err(e)) => toast::bad(ctx, tr!("Bootloader file: {error}", error = e)),
            _ => {}
        }
        if let Some(chosen) = self.save_to.take()
            && let Some(load) = self.saving.take()
        {
            match chosen {
                Ok(Some(path)) if same_vehicle(cx, &load) => self.start(ctx, cx, load, Some(path)),
                Ok(Some(_)) => toast::bad(
                    ctx,
                    tr!("Load firmware: the connection or the parameter list changed while the file was chosen. Nothing was saved or loaded: start again."),
                ),
                // Closed: no update without the copy they asked for.
                Ok(None) => {}
                Err(e) => toast::bad(ctx, tr!("Load firmware: {error}", error = e)),
            }
        }
        if let Some(Err(e)) = self.starting.take() {
            toast::bad(ctx, format!("{}: {e}", self.starting_what));
        }
        if let Some(r) = self.bl_update.take() {
            self.bl_answer = Some(match r {
                Ok(_) => (true, tr!("The autopilot's bootloader is up to date (written now, or it already was).").into()),
                Err(e) => (
                    false,
                    tr!("The autopilot did not update its bootloader: {error}. Its messages say why.", error = e),
                ),
            });
        }
    }

    /// Load firmware was confirmed.
    fn load(&mut self, ctx: &Context, cx: &Cx, now: &Now) {
        let from = match self.source {
            Source::File => self.file.as_ref().map(|(p, _)| Firmware::File(p.clone())),
            Source::Published => self.build().cloned().map(Firmware::Published),
        };
        let Some(from) = from.filter(|_| !self.busy()) else {
            return;
        };
        // The vehicle and the link it is on, both as shown when the button was pressed: the restart
        // is refused once another link is open.
        let vehicle = now.vehicle.filter(|_| now.connected).map(|v| (v.sysid, now.link));
        let mut load = Load {
            from,
            vehicle,
            params: Vec::new(),
            generation: cx.params.generation(),
        };
        if now.connected && now.params_read && self.backup {
            // Taken before the dialog: the list may be replaced while it is open.
            load.params = cx.params.all();
            self.saving = Some(load);
            let outside = self.flasher.outside.clone();
            self.save_to.start(ctx, "save dialog", move || Ok(outside.choose(Choose::Params)));
        } else {
            self.start(ctx, cx, load, None);
        }
    }

    fn start(&mut self, ctx: &Context, cx: &Cx, load: Load, save_to: Option<PathBuf>) {
        let (flasher, hub) = (self.flasher.clone(), cx.commands.hub.clone());
        self.starting_what = tr!("Load firmware");
        self.starting.start(ctx, "load firmware", move || {
            if let Some(path) = save_to {
                std::fs::write(&path, write_param_file(&load.params)).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            flasher.load(&hub, load.from, load.vehicle)
        });
    }

    fn install_bootloader(&mut self, ctx: &Context) {
        let from = match self.bl_source() {
            Source::File => self.bl_file.clone().map(Bootloader::File),
            Source::Published => self.platform.clone().map(Bootloader::Published),
        };
        let Some(from) = from.filter(|_| !self.busy()) else {
            return;
        };
        let flasher = self.flasher.clone();
        self.starting_what = tr!("Install bootloader");
        self.starting.start(ctx, "install bootloader", move || flasher.install_bootloader(from));
    }

    fn update_bootloader(&mut self, ctx: &Context, cx: &Cx) {
        let Some(v) = cx.vehicle.filter(|_| !self.busy()) else {
            return;
        };
        self.bl_answer = None;
        let (hub, sysid) = (cx.commands.hub.clone(), v.sysid);
        self.bl_update
            .start(ctx, "bootloader update", move || hub.setup_command(sysid, SetupCommand::FlashBootloader));
    }

    fn now<'a>(&self, ctx: &Context, cx: &Cx<'a>) -> Now<'a> {
        let state = self.flasher.state();
        let locked = state.phase.running() || self.is_starting();
        let connected = cx.live().is_some();
        Now {
            t: theme::of(ctx),
            vehicle: cx.vehicle,
            connected,
            armed: cx.vehicle.is_some_and(|v| v.armed),
            link: cx.commands.hub.link_id(),
            locked,
            busy: locked || self.bl_update.busy(),
            kind: self
                .vehicle
                .or_else(|| from_class(cx.vehicle?.vehicle_class))
                .unwrap_or(FirmwareVehicle::Copter),
            params_read: connected && cx.params.editable() && !cx.params.all().is_empty(),
            state,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx) {
        let ctx = ui.ctx().clone();
        if !self.open {
            // Asked again each time the page opens, as after going online.
            (self.builds, self.versions) = Default::default();
        }
        (self.drawn, self.open) = (true, true);
        let now = self.now(&ctx, cx);
        if now.locked {
            ctx.request_repaint_after(REFRESH);
        }
        // ArduPilot's list, only while "Published" is chosen (the manifest is kept a day).
        let published = self.source == Source::Published;
        let of = (published || self.bl_source() == Source::Published).then(|| (now.kind, self.release.clone()));
        let (outside, release) = (self.flasher.outside.clone(), self.release.clone());
        self.builds.want(&ctx, of, move || outside.builds(now.kind, &release));
        let outside = self.flasher.outside.clone();
        self.versions.want(&ctx, published.then_some(now.kind), move || outside.versions(now.kind));

        kit::scroll(ui, |ui| {
            section(ui, tr!("Firmware"), no_aside, |ui| self.firmware_section(ui, &now));
            section(ui, tr!("flight controller board" => "Board"), no_aside, |ui| board_section(ui, &now));
            if now.connected {
                section(ui, tr!("Parameters"), no_aside, |ui| self.params_section(ui, &now));
            }
            section(ui, tr!("load firmware section" => "Load"), no_aside, |ui| self.load_section(ui, cx, &now));
            section(ui, tr!("Bootloader"), no_aside, |ui| {
                self.update_section(ui, cx, &now);
                self.dfu_section(ui, &now);
            });
        });
    }

    fn firmware_section(&mut self, ui: &mut Ui, now: &Now) {
        let t = now.t;
        ui.add_enabled_ui(!now.locked, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.source, Source::Published, tr!("Published by ArduPilot"));
                ui.radio_value(&mut self.source, Source::File, tr!("From a file"));
            });
            match self.source {
                Source::Published => _ = ui.horizontal_wrapped(|ui| self.choices(ui, now)),
                Source::File => self.file_choice(ui, now),
            }
        });
        if self.source == Source::File {
            return;
        }
        if let Some(e) = self.builds.error() {
            para(ui, &[(e, t.danger_text)]);
        }
        if self.builds.list().is_some_and(Vec::is_empty) {
            para(ui, &[(&no_builds_text(now.kind, &self.release), t.warn)]);
        }
        if let Some(b) = self.build() {
            let version = if b.version.is_empty() {
                tr!("firmware version" => "unknown")
            } else {
                &b.version
            };
            let line = tr!(
                "{platform}, version {version}, board id {boardId}:",
                platform = b.platform,
                version,
                boardId = b.board_id
            ) + " ";
            para(ui, &[(&line, t.text), (&b.url, t.text_muted)]);
        }
        kit::help(
            ui,
            tr!(
                "The list is ArduPilot's (firmware.ardupilot.org, read at most once a day). The file is downloaded before the board is touched, and nothing is written unless the board reports the same board id."
            ),
        );
    }

    /// Vehicle, release, board.
    fn choices(&mut self, ui: &mut Ui, now: &Now) {
        ui.label(tr!("Vehicle"));
        combo("firmware vehicle", vehicle_label(now.kind), 168.0).show_ui(ui, |ui| {
            for (v, label) in VEHICLES {
                if ui.selectable_label(now.kind == v, label.tr()).clicked() {
                    self.vehicle = Some(v);
                }
            }
        });
        ui.label(tr!("Release"));
        let shown = match &self.release {
            FirmwareRelease::Version(v) => v.as_str(),
            r => RELEASES.iter().find(|(id, _)| id == r).map_or("", |(_, l)| l.tr()),
        };
        let shown = shown.to_owned();
        combo("firmware release", &shown, 158.0).show_ui(ui, |ui| {
            for (r, label) in RELEASES {
                ui.selectable_value(&mut self.release, r, label.tr());
            }
            let versions = self.versions.got.as_ref().map(|r| r.as_deref().unwrap_or_default());
            let head = if versions.is_none() {
                tr!("Stable versions (reading…)")
            } else {
                tr!("Stable versions")
            };
            ui.label(RichText::new(head).font(theme::bold(now.t.font_size)).color(now.t.text_muted));
            // The one chosen stays listed when this vehicle has no such version.
            let versions = versions.unwrap_or_default();
            let chosen = match &self.release {
                FirmwareRelease::Version(v) if !versions.contains(v) => Some(v.clone()),
                _ => None,
            };
            for v in chosen.iter().chain(versions) {
                ui.selectable_value(&mut self.release, FirmwareRelease::Version(v.clone()), v);
            }
        });
        // The label goes with it.
        kit::wrap(ui, 440.0);
        ui.label(tr!("flight controller board" => "Board"));
        self.board_select(ui, "firmware board", 386.0, tr!("Firmware list not available"), true);
    }

    fn board_select(&mut self, ui: &mut Ui, id: &str, width: f32, no_list: &str, brands: bool) {
        let list = self.builds.list();
        let none = match list {
            Some(_) => tr!("Choose the board…"),
            None if self.builds.error().is_some() => no_list,
            None => tr!("Reading ArduPilot's firmware list…"),
        };
        let name = |b: &FirmwareBuild| match &b.brand_name {
            Some(brand) if brands && !brand.is_empty() && *brand != b.platform => format!("{} ({brand})", b.platform),
            _ => b.platform.clone(),
        };
        let chosen = self.platform.as_ref().and_then(|p| list?.iter().find(|b| b.platform == *p));
        let shown = chosen.map_or_else(|| none.to_owned(), name);
        // A row of its own can still be too short for it.
        let width = width.min(ui.available_size_before_wrap().x.max(120.0));
        ui.add_enabled_ui(list.is_some(), |ui| {
            combo(id, &shown, width).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.platform, None, none);
                for b in list.into_iter().flatten() {
                    ui.selectable_value(&mut self.platform, Some(b.platform.clone()), name(b));
                }
            });
        });
    }

    fn file_choice(&mut self, ui: &mut Ui, now: &Now) {
        let t = now.t;
        kit::help(
            ui,
            tr!(
                "An ArduPilot .apj or PX4 .px4 file built for this board. MCS checks the file is for the connected board and fits its flash before anything is erased."
            ),
        );
        ui.horizontal_wrapped(|ui| {
            if button(ui, tr!("Choose file…"), Look::Plain, self.pick_file.busy().then_some(""), "") {
                let outside = self.flasher.outside.clone();
                self.pick_file.start(ui.ctx(), "firmware file", move || {
                    let Some(path) = outside.choose(Choose::Firmware) else {
                        return Ok(None);
                    };
                    let info = FileInfo::load(&path)?;
                    Ok(Some((path, info)))
                });
            }
            let Some((path, info)) = &self.file else {
                ui.weak(tr!("No file chosen"));
                return;
            };
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(6.0);
            ui.label(RichText::new(file_name(path)).font(theme::bold(t.font_size)));
            ui.label(format!(": {}", info.describe()));
            if info.external_flash {
                ui.colored_label(t.danger_text, format!(" {}", tr!("(has an external flash image: MCS cannot load those yet)")));
            }
        });
    }

    fn params_section(&mut self, ui: &mut Ui, now: &Now) {
        if now.params_read {
            ui.add_enabled_ui(!now.locked, |ui| ui.checkbox(&mut self.backup, tr!("Save the parameters to a file first")));
        } else {
            kit::help(
                ui,
                tr!("The parameters have not been read. To keep a copy, read them (Full Parameter Tree) and save them before loading firmware."),
            );
        }
        kit::help(
            ui,
            tr!("ArduPilot keeps its parameters through a firmware update, but a new major version may change some."),
        );
    }

    /// Why firmware can't be loaded now.
    fn load_blocked(&self, cx: &Cx, now: &Now) -> Option<&'static str> {
        let choice = match (self.source, &self.file) {
            (Source::File, None) => Some(tr!("Choose a firmware file first")),
            (Source::File, Some((_, f))) if f.external_flash => Some(tr!("This file has an external flash image: not supported yet")),
            (Source::Published, _) if self.build().is_none() => Some(tr!("Choose the board")),
            _ => None,
        };
        choice.or_else(|| now.vehicle_blocked(cx))
    }

    fn load_section(&mut self, ui: &mut Ui, cx: &Cx, now: &Now) {
        ui.horizontal(|ui| {
            let hint = tr!("Erase the board's firmware and write this file's: the board is out of action until it ends");
            let why_not = self.load_blocked(cx, now).or(now.busy.then_some(hint));
            // Another link or vehicle: a confirmation half given ends.
            let id = ("firmwareFlash", now.link, now.vehicle.filter(|_| now.connected).map(|v| v.sysid));
            if ask_as(ui, "firmwareFlash", id, tr!("Load firmware"), tr!("Load it?"), Look::Danger, why_not, hint) {
                self.load(ui.ctx(), cx, now);
            }
            self.cancel_button(
                ui,
                now,
                FlashJob::Firmware,
                tr!("Stop. Before the erase, the board keeps its firmware; after it, the board waits in its bootloader until it is flashed."),
            );
        });
        status(ui, now, FlashJob::Firmware);
    }

    fn cancel_button(&self, ui: &mut Ui, now: &Now, job: FlashJob, hint: &str) {
        if now.state.phase.running() && now.state.job == job && button(ui, tr!("Cancel"), Look::Plain, None, hint) {
            self.flasher.cancel();
        }
    }

    /// Why the autopilot can't update its bootloader now.
    fn update_blocked(&self, cx: &Cx, now: &Now) -> Option<&'static str> {
        match cx.live() {
            None => Some(tr!("Connect to the vehicle first")),
            Some(v) if matches!(v.firmware, modes::Firmware::Px4 | modes::Firmware::Unknown) => Some(tr!("Only ArduPilot updates its own bootloader")),
            _ => now.vehicle_blocked(cx),
        }
    }

    fn update_section(&mut self, ui: &mut Ui, cx: &Cx, now: &Now) {
        kit::help(
            ui,
            tr!(
                "The bootloader is what loads firmware over USB. ArduPilot's firmware carries a copy of its own; updating it is rarely needed (new board features, or a fix ArduPilot's release notes ask for)."
            ),
        );
        heading(ui, &tr!("Update the autopilot's bootloader").to_uppercase());
        ui.horizontal(|ui| {
            let hint = tr!("The connected ArduPilot writes the bootloader built into its firmware; keep it powered until it answers");
            let why_not = self.update_blocked(cx, now).or(now.busy.then_some(hint));
            let id = ("firmwareUpdateBootloader", now.link, now.vehicle.map(|v| v.sysid));
            if ask_as(
                ui,
                "firmwareUpdateBootloader",
                id,
                tr!("Update bootloader"),
                tr!("Update it?"),
                Look::Danger,
                why_not,
                hint,
            ) {
                self.update_bootloader(ui.ctx(), cx);
            }
            if self.bl_update.busy() {
                ui.label(tr!("Writing… keep the board powered."));
            }
        });
        if let Some((ok, text)) = &self.bl_answer {
            para(ui, &[(text, if *ok { now.t.accent } else { now.t.danger_text })]);
        }
        kit::help(
            ui,
            tr!(
                "The connected ArduPilot rewrites its bootloader from its firmware (a few seconds). Losing power while it writes leaves a board that needs DFU mode, below."
            ),
        );
    }

    /// Why a bootloader can't be installed now.
    fn install_blocked(&self) -> Option<&'static str> {
        match self.bl_source() {
            Source::File if self.bl_file.is_none() => Some(tr!("Choose a bootloader file first")),
            Source::Published if self.platform.is_none() => Some(tr!("Choose the board")),
            _ => None,
        }
    }

    fn dfu_section(&mut self, ui: &mut Ui, now: &Now) {
        heading(ui, &tr!("Install a bootloader through DFU mode").to_uppercase());
        kit::help(
            ui,
            tr!(
                "For a board with no bootloader or a damaged one. Hold the board's BOOT button (or bridge its BOOT0 pads) while plugging in its USB cable: the chip starts its own DFU mode (\"STM32 BOOTLOADER\", built into the chip, so this can always be done again). MCS writes the bootloader at the start of flash, reads it back and compares it before the board starts."
            ),
        );
        ui.add_enabled_ui(!now.locked, |ui| {
            let mut source = self.bl_source();
            ui.horizontal(|ui| {
                let a = ui.radio_value(&mut source, Source::Published, tr!("ArduPilot's for the board"));
                let b = ui.radio_value(&mut source, Source::File, tr!("From a .bin file"));
                if a.clicked() || b.clicked() {
                    self.bl_source = Some(source);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if source == Source::Published {
                    ui.label(tr!("Bootloader for"));
                    self.board_select(ui, "bootloader board", 194.0, tr!("Board list not available"), false);
                    if let Some(p) = &self.platform {
                        ui.weak(format!("firmware.ardupilot.org/Tools/Bootloaders/{p}_bl.bin"));
                    }
                    return;
                }
                if button(ui, tr!("Choose bootloader file…"), Look::Plain, self.pick_bl.busy().then_some(""), "") {
                    let outside = self.flasher.outside.clone();
                    self.pick_bl.start(ui.ctx(), "bootloader file", move || Ok(outside.choose(Choose::Bootloader)));
                }
                match &self.bl_file {
                    Some(f) => ui.label(RichText::new(file_name(f)).font(theme::bold(now.t.font_size))),
                    None => ui.weak(tr!("No file chosen (the board's _bl.bin)")),
                };
            });
        });
        // The app also says here which boards are in DFU mode now: this page looks at USB devices
        // only once the install is confirmed.
        kit::help(ui, tr!("MCS looks for a board in DFU mode after you press Install bootloader."));
        ui.horizontal(|ui| {
            let hint = tr!("Erase the start of the chip's flash and write this bootloader, read back and compared");
            let why_not = self.install_blocked().or(now.busy.then_some(hint));
            if ask_as(
                ui,
                "firmwareInstallBootloader",
                "firmwareInstallBootloader",
                tr!("Install bootloader"),
                tr!("Install it?"),
                Look::Danger,
                why_not,
                hint,
            ) {
                self.install_bootloader(ui.ctx());
            }
            self.cancel_button(
                ui,
                now,
                FlashJob::Bootloader,
                tr!("Stop. The chip's DFU mode is built in: the install can be done again."),
            );
        });
        status(ui, now, FlashJob::Bootloader);
    }
}

/// The vehicle, its link and its parameter list are still those `load` was confirmed with.
fn same_vehicle(cx: &Cx, load: &Load) -> bool {
    let Some((sysid, link)) = load.vehicle else {
        return false;
    };
    cx.vehicle.is_some_and(|v| v.sysid == sysid)
        && cx.link() == Some(link)
        && cx.commands.hub.link_id() == link
        && cx.params.editable()
        && cx.params.generation() == load.generation
}

fn board_section(ui: &mut Ui, now: &Now) {
    let t = now.t;
    if now.connected {
        let what = tr!("MCS restarts the connected autopilot into its bootloader, disconnects, and loads the firmware over the same USB cable.");
        let armed = if now.armed {
            format!(" {}", tr!("The vehicle is armed: disarm it first."))
        } else {
            String::new()
        };
        return para(ui, &[(what, t.text), (&armed, t.danger_text)]);
    }
    para(
        ui,
        &[(
            tr!(
                "MCS looks for the board when you press Load firmware: no port to choose. Plug its USB cable in before or after. A board running ArduPilot or PX4 is restarted into its bootloader (only when disarmed); a board already in its bootloader is used as it is."
            ),
            t.text,
        )],
    );
    kit::help(
        ui,
        tr!(
            "Other devices (a telemetry radio, a joystick, a GPS) are only listened to, never sent anything, and a port on a USB-serial adapter (a telemetry radio's) is never restarted: the vehicle at its other end may be far away."
        ),
    );
}

/// Where the update is, or how it ended.
fn status(ui: &mut Ui, now: &Now, job: FlashJob) {
    let (s, t) = (&now.state, now.t);
    if s.job != job || s.phase == FlashPhase::Idle {
        return;
    }
    let color = match s.phase {
        FlashPhase::Failed => t.danger_text,
        FlashPhase::Done => t.accent,
        FlashPhase::Cancelled => t.warn,
        _ => t.text,
    };
    para(ui, &[(&s.text(), color)]);
    if s.phase == FlashPhase::Program || (job == FlashJob::Bootloader && s.phase == FlashPhase::Verify) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(400.0), 8.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(r, 4.0, t.bg_input);
        p.rect_filled(r.with_max_x(r.left() + r.width() * s.fraction().min(1.0)), 4.0, t.accent);
        p.rect_stroke(r, 4.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    }
}

fn combo(id: &str, shown: &str, width: f32) -> ComboBox<'static> {
    ComboBox::from_id_salt(id).selected_text(shown.to_owned()).width(width).truncate().height(400.0)
}

/// Text in several colors, as wide as the app's help texts.
fn para(ui: &mut Ui, parts: &[(&str, Color32)]) {
    let mut job = LayoutJob::default();
    let font = FontId::proportional(theme::of(ui.ctx()).font_size);
    for (text, color) in parts {
        job.append(text, 0.0, TextFormat::simple(font.clone(), *color));
    }
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(900.0));
        ui.add(egui::Label::new(job).wrap());
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(theme::bold(theme::of(ui.ctx()).font_size)));
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;

    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
    use mcs_vehicle::hub::{Hub, Snapshot};

    use super::super::flash_fake::{Fake, Vehicle, port, wait_for};
    use super::*;
    use mcs_pages::Commands;
    use mcs_pages::messages::{Inbox, Messages};

    /// A parameter list as read; `None`: not read.
    #[derive(Default)]
    struct List(Mutex<Vec<(String, f64)>>, Mutex<u64>);

    impl kit::Params for List {
        fn editable(&self) -> bool {
            !self.0.lock().unwrap().is_empty()
        }
        fn all(&self) -> Vec<(String, f64)> {
            self.0.lock().unwrap().clone()
        }
        fn generation(&self) -> u64 {
            *self.1.lock().unwrap()
        }
    }

    /// The page with fake boards, and a user who clicks.
    struct App {
        ctx: Context,
        page: InstallFirmware,
        fake: Arc<Fake>,
        commands: Commands,
        messages: Messages,
        params: List,
        snapshot: Option<Snapshot>,
        texts: Vec<(String, Rect)>,
    }

    impl App {
        fn new(hub: Arc<Hub>) -> Self {
            let ctx = Context::default();
            theme::set_fonts(&ctx);
            theme::apply(&ctx, theme::DEFAULT);
            let (fake, inbox) = (Arc::new(Fake::default()), Inbox::default());
            Self {
                page: InstallFirmware::new(fake.clone()),
                fake,
                messages: Messages::new(inbox.clone(), &ctx),
                commands: Commands {
                    hub,
                    inbox,
                    transfer: mcs_pages::transfer::Transfer::default(),
                },
                ctx,
                params: List::default(),
                snapshot: None,
                texts: Vec::new(),
            }
        }

        fn offline() -> Self {
            Self::new(Arc::new(Hub::new(|_| {})))
        }

        /// The vehicle shown, on the link open now.
        fn vehicle(&mut self, edit: impl FnOnce(&mut VehicleState)) {
            let mut v = VehicleState::new(1, 1);
            (v.firmware, v.vehicle_class) = (modes::Firmware::ArduCopter, VehicleClass::Copter);
            edit(&mut v);
            self.snapshot = Some(Snapshot {
                version: 1,
                link: self.commands.hub.link_id(),
                vehicles: vec![v],
                components: Vec::new(),
                playback_ms: None,
            });
        }

        fn frame(&mut self, events: Vec<Event>) {
            let cx = Cx {
                vehicle: self.snapshot.as_ref().map(|s| &s.vehicles[0]),
                snapshot: self.snapshot.as_ref(),
                commands: &self.commands,
                messages: &self.messages,
                params: &self.params,
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 1400.0))),
                events,
                ..Default::default()
            };
            let page = &mut self.page;
            let mut out = self.ctx.run_ui(input, |ui| {
                page.poll(ui.ctx(), &cx);
                page.ui(ui, &cx);
            });
            out.textures_delta.clear();
            self.texts.clear();
            for s in out.shapes {
                collect(&s.shape, &mut self.texts);
            }
        }

        /// Frames until `f`.
        fn until(&mut self, f: impl Fn(&Self) -> bool) {
            assert!(
                wait_for(|| {
                    self.frame(Vec::new());
                    f(self)
                }),
                "{:#?}\n{:?}",
                self.texts,
                toast::texts(&self.ctx)
            );
        }

        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|(t, _)| t.contains(text))
        }

        fn click(&mut self, text: &str) {
            self.frame(Vec::new());
            let at = self.texts.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("no {text}")).1.center();
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            // What it changed shows a frame later.
            self.frame(Vec::new());
        }

        fn load_twice(&mut self) {
            self.click("Load firmware");
            self.click("Load it?");
        }

        fn said(&self, text: &str) -> bool {
            toast::texts(&self.ctx).iter().any(|t| t.contains(text))
        }

        /// Asked of the outside, but for the lists.
        fn did(&self) -> Vec<String> {
            self.fake.log().into_iter().filter(|l| !l.starts_with("builds")).collect()
        }

        fn choose_board(&mut self) {
            self.until(|a| a.page.builds.list().is_some());
            self.page.platform = Some("CubeOrange".into());
            self.frame(Vec::new());
        }
    }

    fn collect(s: &Shape, to: &mut Vec<(String, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| collect(s, to)),
            Shape::Text(t) => to.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => {}
        }
    }

    #[test]
    fn a_published_build_is_loaded_after_two_clicks() {
        let mut a = App::offline();
        a.until(|a| a.page.builds.list().is_some());
        assert!(a.shows("Choose the board…"));
        a.click("Load firmware");
        assert!(!a.shows("Load it?"), "no board yet");
        a.choose_board();
        assert!(a.shows("CubeOrange, version 4.6.2, board id 140: "));
        a.click("Load firmware");
        assert!(a.did().is_empty(), "no port looked at before the confirmation: {:?}", a.did());
        a.click("Load it?");
        a.until(|a| a.shows("Looking for the board"));
        assert!(a.shows("Cancel"));
        a.click("Cancel");
        a.until(|a| a.shows("Cancelled. Nothing was written."));
        assert!(!a.texts.iter().any(|(t, _)| t == "Cancel"));
    }

    #[test]
    fn the_connected_board_and_vehicle_are_chosen() {
        let mut a = App::offline();
        a.vehicle(|v| v.board = Some("CubeOrange 0035003B 34395106 35333839".into()));
        a.until(|a| a.page.platform.as_deref() == Some("CubeOrange"));
        assert_eq!(a.fake.log(), ["builds Copter Stable"], "read once");
        // Sub has no such version: it stays chosen.
        a.page.vehicle = Some(FirmwareVehicle::Sub);
        a.page.release = FirmwareRelease::Version("4.5.7".into());
        a.until(|a| a.shows("ArduPilot publishes no Sub firmware for version 4.5.7: choose another release."));
    }

    #[test]
    fn offline_it_says_why_and_a_file_needs_no_list() {
        let mut a = App::offline();
        a.fake.offline.store(true, Ordering::Relaxed);
        a.until(|a| a.shows("MCS is offline"));
        a.click("Load firmware");
        assert!(!a.shows("Load it?"));

        let mut a = App::offline();
        a.page.source = Source::File;
        a.frame(Vec::new());
        a.click("Load firmware");
        assert!(!a.shows("Load it?"), "no file yet");
        assert!(a.fake.log().is_empty());
        let info = FileInfo {
            board_id: 140,
            summary: Some("CubeOrange".into()),
            git_identity: Some("d9c5097c".into()),
            size: 1_500_000,
            external_flash: true,
        };
        assert_eq!(info.describe(), "CubeOrange (board id 140), git d9c5097c, 1465 KiB");
        a.page.file = Some(("C:/fw/arducopter.apj".into(), info));
        a.click("Load firmware");
        assert!(!a.shows("Load it?") && a.shows("MCS cannot load those yet"));
    }

    #[test]
    fn armed_or_another_link_blocks_it() {
        let mut a = App::offline();
        a.choose_board();
        a.vehicle(|v| v.armed = true);
        for b in ["Load firmware", "Update bootloader"] {
            a.click(b);
            assert!(!a.shows("Load it?") && !a.shows("Update it?"));
        }
        // Asked, then another link opened: its vehicle isn't here yet.
        a.vehicle(|_| {});
        a.click("Load firmware");
        assert!(a.shows("Load it?"));
        a.snapshot.as_mut().unwrap().link += 1;
        a.frame(Vec::new());
        assert!(!a.shows("Load it?"));
        a.vehicle(|v| v.firmware = modes::Firmware::Px4);
        a.click("Update bootloader");
        assert!(!a.shows("Update it?"), "only ArduPilot's");
        assert!(a.did().is_empty());
    }

    fn param_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("mcs-native-{name}-{}.param", std::process::id()))
    }

    #[test]
    fn the_parameters_are_saved_first() {
        let (hub, vehicle) = Vehicle::connected(14787);
        let mut a = App::new(hub.clone());
        let path = param_file("saved");
        a.vehicle(|_| {});
        *a.params.0.lock().unwrap() = vec![("ARSPD_USE".into(), 1.0)];
        *a.fake.choice.lock().unwrap() = Some(path.clone());
        a.choose_board();
        a.load_twice();
        // This vehicle is on UDP: refused, after the copy was made.
        a.until(|a| a.said("Load firmware: Firmware is loaded over the board's USB cable"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ARSPD_USE,1\n");
        assert_eq!(a.did(), ["choose Params"]);
        assert!(vehicle.restarts().is_empty() && hub.is_connected());
        let _ = std::fs::remove_file(path);
        hub.disconnect();
    }

    #[test]
    fn nothing_is_loaded_without_the_copy_asked_for() {
        let mut a = App::offline();
        a.vehicle(|_| {});
        *a.params.0.lock().unwrap() = vec![("ARSPD_USE".into(), 1.0)];
        a.choose_board();
        let dialog = a.fake.clone();
        let open = dialog.choice.lock().unwrap();
        a.load_twice();
        assert!(a.page.busy(), "nothing else can start while the dialog is open");
        drop(open);
        a.until(|a| !a.page.busy());
        // Another list came while the dialog was open.
        let path = param_file("replaced");
        let mut open = dialog.choice.lock().unwrap();
        a.load_twice();
        *open = Some(path.clone());
        *a.params.1.lock().unwrap() += 1;
        drop(open);
        a.until(|a| a.said("Nothing was saved or loaded: start again."));
        assert!(!path.exists());
        assert_eq!(a.did(), ["choose Params", "choose Params"]);
        assert_eq!(a.page.flasher.state().phase, FlashPhase::Idle);
    }

    #[test]
    fn the_autopilot_updates_its_bootloader() {
        let (hub, vehicle) = Vehicle::connected(14788);
        let mut a = App::new(hub.clone());
        a.vehicle(|_| {});
        a.choose_board();
        a.click("Update bootloader");
        a.click("Update it?");
        a.until(|a| a.shows("The autopilot's bootloader is up to date"));
        assert!(!vehicle.commands.lock().unwrap().is_empty());
        hub.disconnect();
    }

    #[test]
    fn usb_devices_are_looked_at_only_after_the_confirmation() {
        let mut a = App::offline();
        a.fake.ports.lock().unwrap().push(port("COM3", None));
        a.choose_board();
        a.click("Install bootloader");
        assert!(a.did().is_empty());
        a.click("Install it?");
        a.until(|a| a.shows("No board in DFU mode appeared."));
        assert!(a.did().contains(&"dfu devices".to_owned()));
    }
}
