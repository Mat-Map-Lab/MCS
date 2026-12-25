//! Logic functions (src/logic/, src/system/LogicFunctions.tsx): "when these are true, do these".
//! `mcs_logic` runs them on a thread beside the link, whether or not anything is drawn; its
//! messages, speech and sounds don't wait for the window either. This is the window's side: the
//! editors, the user's buttons and switches, and the questions.
//!
//! For other panels: [`of`] with [`button::ui`] draws one of the user's buttons, [`hud_texts`] is
//! what functions show on the HUD.

mod asks;
pub mod button;
pub(crate) mod common;
mod controls;
mod functions;
pub mod import;
mod link;
mod model;
mod panel;
mod parts;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};

use eframe::egui;
use mcs_logic::runner::{Logic, LogicEvent, LogicOptions};
use mcs_vehicle::modes::Firmware;

use self::link::Shared;
pub use self::link::{Link, hud_overlay, hud_texts, of};
use self::model::{Choice, screen_of};
use super::{Env, Planned, sound, speech, widgets};
use crate::actions::Commands;
use crate::dock::Screen;
use crate::messages::Inbox;
use crate::mission_ui::MissionPanel;
use crate::params::Params;
use crate::plan::Plan;
use crate::settings::Key;
use crate::toast;
use crate::units;

/// Logic functions pause while a log plays (Log Playback).
pub const PAUSE_IN_PLAYBACK: Key<bool> = Key::new("tlog.pauseLogic", || true);

pub struct LogicFunctions {
    logic: Arc<Logic>,
    link: Link,
    functions: functions::Functions,
    controls: controls::Controls,
    /// The modes on offer, of this vehicle's firmware first.
    modes: Option<(Option<Firmware>, Vec<Choice>)>,
}

fn store_path() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_LOGIC_FILE").map(PathBuf::from);
    own.or_else(|| Some(mcs_util::app_dir::app_dir()?.join("logic.json")))
}

/// On the engine's threads.
fn take(e: LogicEvent, shared: &Shared, inbox: &Inbox, planned: &Planned, logic: &OnceLock<Weak<Logic>>, params: &Params, ctx: &egui::Context) {
    match e {
        LogicEvent::State(s) => shared.state(s),
        LogicEvent::Message { text, severity, popup } => {
            if popup {
                let kind = match severity {
                    0..=3 => toast::Severity::Bad,
                    4 => toast::Severity::Warn,
                    _ => toast::Severity::Info,
                };
                toast::say(ctx, kind, text.clone());
            }
            inbox.say(severity, text);
        }
        LogicEvent::Say { text } => drop(speech::say(&text, speech::Source::Other)),
        LogicEvent::Sound { sound } => sound::play(&sound),
        LogicEvent::Screen { screen } => shared.go_to(screen),
        // Listed in the state; a chime, so that it isn't missed.
        LogicEvent::Ask(_) => sound::play("chime"),
        LogicEvent::AskClosed { .. } => {}
        LogicEvent::NeedPlan { request } => {
            if let Some(l) = logic.get().and_then(Weak::upgrade) {
                l.plan_reply(request, Some(planned.get()));
            }
        }
        LogicEvent::MissionRead { sysid, mission, plan } => shared.mission(sysid, mission, true, plan),
        LogicEvent::MissionWritten { sysid, mission, plan } => shared.mission(sysid, mission, false, plan),
        LogicEvent::ParamWritten { sysid, name, value } => params.note_written(sysid, &name, value),
    }
    ctx.request_repaint();
}

impl LogicFunctions {
    pub fn start(c: &Commands, params: &Params, planned: Planned, ctx: &egui::Context) -> Self {
        let shared: Arc<Shared> = Arc::default();
        let own: Arc<OnceLock<Weak<Logic>>> = Arc::default();
        let options = LogicOptions {
            store: store_path(),
            mission_busy: c.transfer.flag(),
        };
        let (s, inbox, handle, params, wake) = (shared.clone(), c.inbox.clone(), own.clone(), params.clone(), ctx.clone());
        let logic = Arc::new(Logic::start(c.hub.clone(), options, move |e| {
            take(e, &s, &inbox, &planned, &handle, &params, &wake);
        }));
        let _ = own.set(Arc::downgrade(&logic));
        logic.set_hold_in_playback(PAUSE_IN_PLAYBACK.get());
        Self {
            link: Link::start(logic.clone(), shared, c.inbox.clone(), ctx),
            logic,
            functions: functions::Functions::default(),
            controls: controls::Controls::default(),
            modes: None,
        }
    }

    /// For plugins, which ask through the same questions.
    pub fn handle(&self) -> Arc<Logic> {
        self.logic.clone()
    }

    pub fn poll(&mut self, env: Env<'_>, plan: &mut Plan, mission: &mut MissionPanel, screen: &mut Screen) {
        self.logic.select_vehicle(env.v.map(|v| v.sysid));
        self.logic.set_hold_in_playback(PAUSE_IN_PLAYBACK.get());
        if let Some(s) = self.link.take_screen().and_then(|s| screen_of(&s)) {
            *screen = s;
        }
        for (sysid, m, read, for_plan) in self.link.take_missions() {
            let n = m.items.len();
            if for_plan {
                if read {
                    plan.replace_mission(m.clone());
                }
                let how = if read { "read from" } else { "written to" };
                env.commands
                    .inbox
                    .say(6, format!("Mission {how} vehicle: {n} item{}", if n == 1 { "" } else { "s" }));
            }
            mission.keep(sysid, mcs_mission::MissionKind::Mission, m);
        }
    }

    pub fn asks(&mut self, ctx: &egui::Context) {
        if let Some((id, send)) = asks::ui(ctx, &self.link.state().asks) {
            self.logic.answer(id, send);
        }
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, env: Env<'_>) {
        panel::ui(ui, &self.link, env);
    }

    pub fn controls_page(&mut self, ui: &mut egui::Ui, env: Env<'_>) {
        self.edit(ui, env, |s, ui, around| s.controls.ui(ui, &s.link, around));
    }

    pub fn functions_page(&mut self, ui: &mut egui::Ui, env: Env<'_>) {
        self.edit(ui, env, |s, ui, around| s.functions.ui(ui, &s.link, around));
    }

    fn edit(&mut self, ui: &mut egui::Ui, env: Env<'_>, page: impl FnOnce(&mut Self, &mut egui::Ui, &parts::Around<'_>)) {
        if !self.link.is_loaded() {
            widgets::small(ui, "Reading the logic functions…");
            return;
        }
        let fw = env.v.map(|v| v.firmware);
        let modes = self.modes.take().filter(|m| m.0 == fw).unwrap_or_else(|| (fw, model::mode_choices(fw)));
        let (rules, controls, state) = (self.link.rules(), self.link.controls(), self.link.state());
        let vehicles: Vec<u8> = env.snapshot.iter().flat_map(|s| &s.vehicles).map(|v| v.sysid).collect();
        let around = parts::Around {
            rules: &rules,
            controls: &controls,
            state: &state,
            inputs: &model::all_inputs(&rules, &controls),
            modes: &modes.1,
            units: units::of(ui.ctx()),
            v: env.v,
            vehicles: &vehicles,
        };
        page(self, ui, &around);
        self.modes = Some(modes);
    }

    /// What was typed last is saved before the program ends.
    pub fn stop(&self) {
        self.link.flush();
    }
}
