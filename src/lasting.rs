//! What goes on when the window fails: the vehicle's link (the Hub, which `run` was given), and what
//! works beside it: logic functions, the joystick, RTK, the relay, plugins, the simulator, the
//! parameters and the messages. `run` (reopen.rs) owns it and lends it to one window after another.

use std::sync::Arc;

use eframe::egui::Context;
use mcs_relay::Relay;
use mcs_ui::shown::Shown;
use mcs_vehicle::hub::Hub;

use crate::messages::{Inbox, Messages};
use crate::params::Params;
use crate::plan::Plan;
use crate::services::{self, Services};
use crate::transfer::Transfer;
use crate::{Commands, Options, Sources, data_dir, guard, map_ui, net_ui, settings, settings_ui, sim, tlog};

pub(crate) struct Lasting {
    shown: Shown,
    pub commands: Commands,
    pub params: Params,
    pub services: Services,
    pub sim: sim::Sim,
    pub messages: Messages,
    /// The plan as the last window had it.
    pub plan: Option<Plan>,
    /// The vehicle the panels show, and commands go to.
    pub selected: Option<u8>,
    /// The plan is kept between runs: not a benchmark's or a made-up one.
    pub keeps_plan: bool,
    /// The settings' file is new.
    pub first_run: bool,
}

impl Lasting {
    /// Everything that is started once in a run, before the first window's first frame.
    pub fn start(o: &Options, trial: bool, hub: &Arc<Hub>, inbox: &Inbox, sources: &Sources, ctx: &Context) -> Self {
        // Before anything connects: it answers from what it heard.
        let relay = Relay::attach(hub);
        let first_run = settings::file().filter(|_| o.bench.is_none()).is_some_and(|f| settings::open(&f));
        // Before anything makes a text.
        mcs_ui::i18n::apply_saved();
        data_dir::start();
        map_ui::servers::start(&data_dir::stores().0);
        settings_ui::link::start(hub);
        tlog::start(hub, o.bench.is_some() || trial);
        #[cfg(not(target_arch = "wasm32"))]
        crate::web_page::start(hub, &relay);
        let shown = Shown::from(ctx);
        net_ui::start(&shown);
        let commands = Commands {
            hub: hub.clone(),
            inbox: inbox.clone(),
            transfer: Transfer::default(),
        };
        let heights = sources.heights.clone();
        let ground = Arc::new(move |lat, lon| heights.at_home(lat, lon));
        let mut sim = sim::Sim::new(hub.clone(), inbox.clone(), ground, &shown);
        sim.autostart(&sim::options::OPTIONS.get());
        let params = Params::new(hub.clone(), inbox.clone(), &shown);
        Self {
            services: Services::start(&commands, &params, relay, &shown),
            messages: Messages::new(inbox.clone(), &shown),
            commands,
            params,
            sim,
            shown,
            plan: None,
            selected: None,
            keeps_plan: o.bench.is_none() && o.fake_mission.is_none(),
            first_run,
        }
    }

    /// A window opened. What the last one was asking is not answered in this one.
    pub fn open_in(&mut self, ctx: &Context) {
        self.shown.set(ctx);
        self.params.drop_dialogs();
        self.services.open_in(ctx);
    }

    /// The window failed: nothing it was asking is answered.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn window_gone(&self) {
        self.params.drop_dialogs();
        self.services.window_gone();
    }

    /// MCS closes: let go of the vehicle.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn stop(&mut self) {
        stop(&mut self.services, &self.sim);
    }
}

/// The same for a window that has them in parts.
pub(crate) fn stop(services: &mut Services, sim: &sim::Sim) {
    let stopped = guard::catch(guard::Part::Services, || {
        services.stop();
        sim.close();
        services::store::flush();
    });
    if stopped.is_none() {
        log::error!("something could not be stopped on closing");
    }
}
