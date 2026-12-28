//! RTK / GPS Inject: corrections for the vehicle's GPS from a base GPS, an NTRIP caster, TCP or UDP
//! (src/system/RtkInject.tsx, src-tauri/src/rtk.rs). mcs-rtk reads the source on a thread of its
//! own and hands each frame to the Hub (GPS_RTCM_DATA), whether or not the window draws. Never
//! connected at start: opening a COM port or a caster isn't MCS's to do unasked.

mod page;
mod plot;
mod settings;
mod show;
mod track;

use mcs_ui::tr;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use mcs_rtk::ntrip::{self, Mountpoint};
use mcs_rtk::{BasePosition, RoverPosition, Rtk, RtkState, RtkStatus};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::{PortInfo, list_serial_ports};

use super::{Env, store};
use mcs_pages::Commands;
use mcs_ui::job::Job;
use mcs_ui::toast::{self, Severity as Toast};
use settings::{Account, RtkSettings, SavedBase};
use track::{BaseTrack, GpsSample, VehicleTrack};

/// How often the connection is looked at.
const POLL: Duration = Duration::from_secs(1);
/// How long closing the window waits for the source to close.
const STOP_WAIT: Duration = Duration::from_millis(800);

/// What failed, in words, and how it went.
type Done = (fn(String) -> String, Result<RtkStatus, String>);

pub struct RtkInject {
    rtk: Arc<Rtk>,
    settings: RtkSettings,
    positions: Vec<SavedBase>,
    status: RtkStatus,
    asked: Option<Instant>,
    /// Connecting, disconnecting, setting the base up.
    work: Job<Done>,
    ports: Vec<PortInfo>,
    listing: Job<Vec<PortInfo>>,
    mounts: Mounts,
    vehicle: VehicleTrack,
    base: BaseTrack,
    /// The scatter shows every position kept, not only this fix's.
    all: bool,
    /// The name for the next saved position.
    name: String,
    /// The page was drawn in this frame, and in the one before.
    drawn: bool,
    was_drawn: bool,
}

/// The caster's streams, for picking one.
#[derive(Default)]
struct Mounts {
    list: Vec<Mountpoint>,
    asking: Job<Vec<Mountpoint>>,
    /// Where (about) the vehicle was when `list` was sorted.
    sorted: Option<Option<(i32, i32)>>,
}

/// The first live vehicle with a current position: the rover the corrections are for. None while
/// a log plays or when no position is current (never the last one heard, sent as now).
fn rover_position(hub: &Hub) -> Option<RoverPosition> {
    if hub.playback().is_some() {
        return None;
    }
    let mut vehicles = hub.vehicle_ids().into_iter().filter_map(|id| hub.vehicle_snapshot(id));
    vehicles.find(|v| v.position_fresh).map(|v| RoverPosition {
        lat: v.lat,
        lon: v.lon,
        alt_msl: v.alt_msl as f64,
    })
}

impl RtkInject {
    pub fn start(c: &Commands, _ctx: &egui::Context) -> Self {
        let (sink, hub) = (c.hub.clone(), c.hub.clone());
        let rtk = Rtk::new(Arc::new(move |frame: &[u8]| sink.send_rtcm(frame)), Arc::new(move || rover_position(&hub)));
        Self {
            status: rtk.status(),
            rtk: Arc::new(rtk),
            settings: store::load(settings::KEY),
            positions: store::load(settings::POSITIONS_KEY),
            asked: None,
            work: Job::default(),
            ports: Vec::new(),
            listing: Job::default(),
            mounts: Mounts::default(),
            vehicle: VehicleTrack::default(),
            base: BaseTrack::default(),
            all: false,
            name: String::new(),
            drawn: false,
            was_drawn: false,
        }
    }

    /// A profile may bring other bases; the caster and its login never.
    pub fn reload(&mut self) {
        self.positions = store::load(settings::POSITIONS_KEY);
    }

    /// The earlier app's settings, unless there are some already.
    pub fn take_over(&mut self, v: serde_json::Value) {
        if store::is_saved(settings::KEY) {
            return;
        }
        // No more of the error: it could quote a password.
        match serde_json::from_value(v) {
            Ok(s) => {
                self.settings = s;
                store::save(settings::KEY, &self.settings);
            }
            Err(_) => log::warn!("the earlier app's RTK settings aren't readable"),
        }
    }

    /// Every frame, whichever screen shows.
    pub fn poll(&mut self, env: Env<'_>, ctx: &egui::Context) {
        self.was_drawn = std::mem::take(&mut self.drawn);
        self.sample(env);
        if let Some(Ok((failed, result))) = self.work.take() {
            match result {
                Ok(status) => self.set_status(status),
                Err(e) => toast::say(ctx, Toast::Bad, failed(e)),
            }
            self.asked = None;
        }
        if let Some(Ok(ports)) = self.listing.take() {
            self.ports = ports;
        }
        match self.mounts.asking.take() {
            Some(Ok(list)) => {
                if list.is_empty() {
                    toast::say(ctx, Toast::Warn, tr!("The caster listed no streams"));
                }
                self.mounts = Mounts { list, ..Mounts::default() };
            }
            Some(Err(e)) => toast::say(ctx, Toast::Bad, tr!("Couldn't get the mountpoints: {error}", error = e)),
            None => {}
        }
        if self.asked.is_none_or(|t| t.elapsed() >= POLL) {
            self.asked = Some(Instant::now());
            self.set_status(self.rtk.status());
        }
        if self.is_connected() {
            // The base's fixes are collected also while nothing else makes the window draw.
            ctx.request_repaint_after(POLL);
        }
    }

    fn set_status(&mut self, status: RtkStatus) {
        self.base.record(&status, track::now());
        self.status = status;
    }

    /// The selected vehicle's position, for its plots.
    fn sample(&mut self, env: Env<'_>) {
        let (Some(snapshot), Some(v)) = (env.snapshot, env.v) else { return };
        let now = track::now();
        // Only a current position: the last one heard, repeated, would look like a perfect fix.
        if v.connected && v.position_fresh && self.vehicle.due(now) {
            let sample = GpsSample {
                t: now,
                lat: v.lat,
                lon: v.lon,
                fix: v.gps_fix,
                sats: v.gps_sats,
                hdop: v.gps_hdop,
            };
            self.vehicle.add((snapshot.link, v.sysid), sample);
        }
        self.vehicle.prune(now);
    }

    /// As last looked at.
    pub fn status(&self) -> &RtkStatus {
        &self.status
    }

    pub fn is_connected(&self) -> bool {
        self.status.state != RtkState::Off
    }

    /// The source can't be changed now.
    fn locked(&self) -> bool {
        self.is_connected() || self.work.busy()
    }

    fn save(&self) {
        store::save(settings::KEY, &self.settings);
    }

    /// Change the settings and keep them.
    fn update(&mut self, change: impl FnOnce(&mut RtkSettings)) {
        change(&mut self.settings);
        self.save();
    }

    /// Another caster or account: its list is another one, also an answer still on its way.
    fn set_caster(&mut self, change: impl FnOnce(&mut Account)) {
        let before = self.settings.ntrip.caster.clone();
        self.update(|s| change(&mut s.ntrip.caster));
        if self.settings.ntrip.caster != before {
            self.mounts = Mounts::default();
        }
    }

    /// Off the UI thread: closing the old source waits for its thread.
    fn run(&mut self, ctx: &egui::Context, failed: fn(String) -> String, work: impl FnOnce(&Rtk) -> Result<RtkStatus, String> + Send + 'static) {
        if !self.work.busy() {
            let rtk = self.rtk.clone();
            self.work.start(ctx, "RTK", move || Ok((failed, work(&rtk))));
        }
    }

    pub fn connect(&mut self, ctx: &egui::Context) {
        let (config, inject) = (self.settings.connect(), self.settings.inject);
        self.run(
            ctx,
            |error| tr!("Couldn't connect: {error}", error),
            move |rtk| {
                rtk.set_inject(inject);
                rtk.connect(config)
            },
        );
    }

    fn disconnect(&mut self, ctx: &egui::Context) {
        self.run(ctx, |error| tr!("Couldn't disconnect: {error}", error), |rtk| Ok(rtk.disconnect()));
    }

    /// Send corrections to the vehicle, or only show them.
    pub fn set_inject(&mut self, on: bool) {
        self.update(|s| s.inject = on);
        self.rtk.set_inject(on);
        self.status.inject = on;
    }

    fn restart_survey_in(&mut self, ctx: &egui::Context) {
        let limits = self.settings.survey_in.limits();
        self.run(
            ctx,
            |error| tr!("Couldn't start the survey-in: {error}", error),
            move |rtk| rtk.restart_survey_in(limits),
        );
    }

    fn use_position(&mut self, ctx: &egui::Context, p: BasePosition) {
        self.run(ctx, |error| tr!("Couldn't set the base: {error}", error), move |rtk| rtk.use_position(p));
    }

    fn save_position(&mut self, position: BasePosition) {
        let name = std::mem::take(&mut self.name);
        let name = match name.trim() {
            "" => {
                let d = mcs_util::local_time::now();
                format!("Base {}/{}/{}", d.month, d.day, d.year)
            }
            n => n.into(),
        };
        let id = settings::new_id(&self.positions);
        self.positions.push(SavedBase { id, name, position });
        store::save(settings::POSITIONS_KEY, &self.positions);
    }

    fn remove_position(&mut self, id: &str) {
        self.positions.retain(|p| p.id != id);
        store::save(settings::POSITIONS_KEY, &self.positions);
    }

    fn list_ports(&mut self, ctx: &egui::Context) {
        if !self.listing.busy() {
            self.listing.start(ctx, "RTK ports", || Ok(list_serial_ports()));
        }
    }

    /// Ask the caster for its source table.
    fn list_mounts(&mut self, ctx: &egui::Context) {
        let caster = self.settings.ntrip.caster.caster();
        self.mounts.asking.start(ctx, "NTRIP streams", move || ntrip::mountpoints(&caster));
    }

    /// The window closes. A source that is just being opened can take seconds to give up: that
    /// isn't waited for, and ends with the program.
    pub fn stop(&mut self) {
        // Dropping the last `Rtk` waits for its thread, however long that takes.
        std::mem::forget(self.rtk.clone());
        let (tx, rx) = channel();
        let rtk = self.rtk.clone();
        let spawned = std::thread::Builder::new().name("rtk stop".into()).spawn(move || {
            rtk.disconnect();
            let _ = tx.send(());
        });
        if spawned.is_ok() {
            let _ = rx.recv_timeout(STOP_WAIT);
        }
    }
}

#[cfg(test)]
mod tests;
