//! What runs beside flying, each with its page or panel: logic functions, the joystick, RTK
//! corrections, the relay to other ground stations, plugins, AI assistants. They work on threads of their own;
//! the window only shows and sets them.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod actions;
pub mod confirm_editor;
pub mod joystick;
pub mod logic;
pub mod mcp;
pub mod plugins;
pub mod relay;
pub mod rtk;
pub mod sim;
pub mod sound;
pub mod speech;
pub mod spoken;
pub mod store;
pub mod widgets;

use std::sync::{Arc, Mutex, PoisonError};

use mcs_mission::{Mission, MissionKind};
use mcs_relay::Relay;
use mcs_vehicle::hub::{Hub, Snapshot};
use mcs_vehicle::vehicle::VehicleState;

use mcs_pages::Commands;
use mcs_pages::params::Params;
use mcs_pages::screen::Screen;
use mcs_planner::analysis::Analysis;
use mcs_planner::plan::Plan;
use mcs_ui::shown::Shown;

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
    Mcp,
}

impl Page {
    pub fn id(self) -> &'static str {
        match self {
            Self::Controls => "controls",
            Self::Logic => "logic",
            Self::Relay => "relay",
            Self::Rtk => "rtk",
            Self::Plugins => "plugins",
            Self::Mcp => "mcp",
        }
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

/// A mission just read from a vehicle, or written to it.
pub struct Passed {
    pub sysid: u8,
    pub mission: Mission,
    /// Read, not written.
    pub read: bool,
    /// The user's logic function did it, with the plan; false: a plugin, which leaves the plan alone.
    pub for_plan: bool,
}

/// Told of each, with the plan.
pub type Pass<'a> = &'a mut dyn FnMut(&mut Plan, Passed);

pub struct Services {
    pub logic: logic::LogicFunctions,
    pub joystick: joystick::Joystick,
    pub rtk: rtk::RtkInject,
    pub relay: relay::GcsRelay,
    pub plugins: plugins::Plugins,
    pub mcp: mcp::Mcp,
    planned: Planned,
    planned_revision: Option<u64>,
}

impl Services {
    pub fn start(c: &Commands, params: &Params, relay: Arc<Relay>, shown: &Shown) -> Self {
        let planned = Planned::default();
        let logic = logic::LogicFunctions::start(c, params, planned.clone(), shown);
        Self {
            joystick: joystick::Joystick::start(c, &logic.handle(), shown),
            rtk: rtk::RtkInject::start(c),
            relay: relay::GcsRelay::start(c, relay, shown),
            plugins: plugins::Plugins::start(c, logic.handle(), planned.clone(), shown),
            mcp: mcp::Mcp::default(),
            logic,
            planned,
            planned_revision: None,
        }
    }

    /// A window opened (the first, or one in place of one that failed): what its panels look up there.
    pub fn open_in(&mut self, ctx: &egui::Context) {
        self.logic.open_in(ctx);
        self.joystick.drop_question();
        self.plugins.open_in();
        // Told again: the plan is read anew.
        self.planned_revision = None;
    }

    /// The window failed: what it was asking isn't answered. What is asked from now on waits for the next.
    pub fn window_gone(&self) {
        self.logic.handle().drop_asks();
        self.joystick.drop_question();
    }

    /// The vehicle selected, for a window that shows none of them (the recovery page). The joystick
    /// lets go of any other.
    pub fn select(&self, hub: &Hub, v: Option<&VehicleState>) {
        self.logic.handle().select_vehicle(v.map(|v| v.sysid));
        self.joystick.select(hub, v);
    }

    /// Every frame, whichever screen shows. `of_plan`: what follows from the plan.
    pub fn poll(&mut self, env: Env<'_>, plan: &mut Plan, of_plan: &Analysis, pass: Pass<'_>, screen: &mut Screen, ctx: &egui::Context) {
        if self.planned_revision != Some(plan.revision) {
            self.planned_revision = Some(plan.revision);
            self.planned.set(plan.to_mission(MissionKind::Mission));
        }
        self.logic.poll(env, plan, pass, screen);
        self.joystick.poll(env, ctx);
        self.rtk.poll(env, ctx);
        self.relay.poll(env, ctx);
        self.plugins.poll(env, ctx);
        self.mcp.poll(env, plan, of_plan, ctx);
    }

    /// Over everything: questions waiting for an answer, and what was just said.
    pub fn overlay(&mut self, ctx: &egui::Context) {
        self.logic.asks(ctx);
    }

    pub fn page(&mut self, ui: &mut egui::Ui, page: Page, env: Env<'_>) {
        match page {
            Page::Controls => self.logic.controls_page(ui, env),
            Page::Logic => self.logic.functions_page(ui, env),
            Page::Relay => self.relay.ui(ui),
            Page::Rtk => self.rtk.ui(ui, env),
            Page::Plugins => self.plugins.ui(ui, env),
            Page::Mcp => self.mcp.ui(ui),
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
        self.mcp.stop();
    }
}
