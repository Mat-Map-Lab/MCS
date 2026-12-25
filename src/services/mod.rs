//! What runs beside flying, each with its page or panel: logic functions, the joystick, RTK
//! corrections, the relay to other ground stations, plugins. They work on threads of their own;
//! the window only shows and sets them.

pub mod job;
pub mod joystick;
pub mod logic;
pub mod plugins;
pub mod relay;
pub mod rtk;
pub mod sound;
pub mod speech;
pub mod store;
pub mod transfer;
pub mod widgets;

use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::mission::Mission;
use mcs_vehicle::vehicle::VehicleState;

use crate::actions::Commands;
use crate::dock::Screen;
use crate::mission_ui::MissionPanel;
use crate::params::Params;
use crate::plan::Plan;
use crate::setup_screen::{Body, Cx};

/// What the services see of the app in one frame.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub commands: &'a Commands,
    pub snapshot: Option<&'a Snapshot>,
    /// The vehicle selected.
    pub v: Option<&'a VehicleState>,
}

/// Their pages (src/shell/SystemView.tsx has the same ids).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Controls,
    Logic,
    Relay,
    Rtk,
    Plugins,
}

impl Page {
    pub fn id(self) -> &'static str {
        match self {
            Self::Controls => "controls",
            Self::Logic => "logic",
            Self::Relay => "relay",
            Self::Rtk => "rtk",
            Self::Plugins => "plugins",
        }
    }
}

impl Body for Page {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let env = Env {
            commands: cx.commands,
            snapshot: cx.snapshot,
            v: cx.vehicle,
        };
        if let Some(services) = &mut cx.services {
            services.page(ui, *self, env);
        }
    }

    /// Each lays itself out: a list beside an editor, plots beside settings.
    fn scrolls(&self) -> bool {
        false
    }
}

/// Ask for a page to be shown, from anywhere in the window.
pub fn open_page(ctx: &egui::Context, page: Page) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("open service page"), Some(page)));
}

/// The page asked for, once.
pub fn take_open_page(ctx: &egui::Context) -> Option<Page> {
    ctx.data_mut(|d| d.remove_temp::<Option<Page>>(egui::Id::unique("open service page"))).flatten()
}

/// No sounds and no speech (`MCS_QUIET`): trial runs on a PC somebody works at.
pub fn quiet() -> bool {
    std::env::var_os("MCS_QUIET").is_some()
}

/// PLAN's mission as services on other threads may ask for it.
#[derive(Clone, Default)]
pub struct Planned(Arc<Mutex<Mission>>);

impl Planned {
    pub fn get(&self) -> Mission {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set(&self, m: Mission) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = m;
    }
}

pub struct Services {
    pub logic: logic::LogicFunctions,
    pub joystick: joystick::Joystick,
    pub rtk: rtk::RtkInject,
    pub relay: relay::GcsRelay,
    pub plugins: plugins::Plugins,
    planned: Planned,
    planned_revision: Option<u64>,
}

impl Services {
    pub fn start(c: &Commands, params: &Params, ctx: &egui::Context) -> Self {
        let planned = Planned::default();
        let logic = logic::LogicFunctions::start(c, params, planned.clone(), ctx);
        Self {
            joystick: joystick::Joystick::start(c, &logic.handle(), ctx),
            rtk: rtk::RtkInject::start(c, ctx),
            relay: relay::GcsRelay::start(c, ctx),
            plugins: plugins::Plugins::start(c, logic.handle(), planned.clone(), ctx),
            logic,
            planned,
            planned_revision: None,
        }
    }

    /// Every frame, whichever screen shows.
    pub fn poll(&mut self, env: Env<'_>, plan: &mut Plan, mission: &mut MissionPanel, screen: &mut Screen, ctx: &egui::Context) {
        if self.planned_revision != Some(plan.revision) {
            self.planned_revision = Some(plan.revision);
            self.planned.set(plan.to_mission(mcs_mission::MissionKind::Mission));
        }
        self.logic.poll(env, plan, mission, screen);
        self.joystick.poll(env, ctx);
        self.rtk.poll(env, ctx);
        self.relay.poll(env, ctx);
        self.plugins.poll(env, ctx);
    }

    /// Over everything: questions waiting for an answer, and what was just said.
    pub fn overlay(&mut self, ctx: &egui::Context) {
        self.logic.asks(ctx);
    }

    pub fn page(&mut self, ui: &mut egui::Ui, page: Page, env: Env<'_>) {
        match page {
            Page::Controls => self.logic.controls_page(ui, env),
            Page::Logic => self.logic.functions_page(ui, env),
            Page::Relay => self.relay.ui(ui, env),
            Page::Rtk => self.rtk.ui(ui, env),
            Page::Plugins => self.plugins.ui(ui, env),
        }
    }

    /// Their saved settings changed (a profile).
    pub fn reload(&mut self) {
        self.joystick.reload();
        self.rtk.reload();
    }

    /// The earlier app's settings came in; `rtk`: these, which have their own file.
    pub fn take_over(&mut self, rtk: Option<serde_json::Value>) {
        self.reload();
        self.relay.reload();
        if let Some(v) = rtk {
            self.rtk.take_over(v);
        }
    }

    /// The window closes: let go of the vehicle.
    pub fn stop(&mut self) {
        self.joystick.stop();
        self.logic.stop();
        self.rtk.stop();
        self.plugins.stop();
    }
}
