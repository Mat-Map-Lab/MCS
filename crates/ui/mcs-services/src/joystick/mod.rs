//! Joystick / gamepad control (`mcs-joystick`): the Joystick panel, and what an Actions tile needs
//! of it. Off at every start; sending and releasing never wait for the window (engine.rs).

mod buttons;
mod checks;
mod engine;
mod panel;
mod setups;

use mcs_ui::shown::Shown;
use mcs_ui::tr;
use std::sync::Arc;

use mcs_joystick::pad::SystemPads;
use mcs_logic::runner::Logic;
use mcs_vehicle::hub::{Hub, Subscription};
use mcs_vehicle::vehicle::VehicleState;

pub use engine::{Handle, Parts};
pub use setups::Setups;

use super::Env;
use mcs_pages::Commands;
use mcs_ui::theme;

pub struct Joystick {
    js: Handle,
    panel: panel::Panel,
    /// Hears the vehicle's parameters while it is kept.
    _params: Subscription,
}

impl Joystick {
    pub fn start(c: &Commands, logic: &Arc<Logic>, shown: &Shown) -> Self {
        let parts = Parts {
            pads: Box::<SystemPads>::default(),
            setups: Setups::load(),
            save: Setups::save,
            speak: crate::spoken::joystick,
        };
        Self::start_with(c, logic, parts, shown)
    }

    pub fn start_with(c: &Commands, logic: &Arc<Logic>, parts: Parts, shown: impl Into<Shown>) -> Self {
        let (js, params) = Handle::start(c, logic, parts, shown.into());
        Self {
            js,
            panel: panel::Panel::default(),
            _params: params,
        }
    }

    /// To see and switch it from elsewhere.
    pub fn handle(&self) -> Handle {
        self.js.clone()
    }

    pub fn reload(&self) {
        self.js.reload(Setups::load());
    }

    /// Every frame, whichever screen shows.
    pub fn poll(&mut self, env: Env<'_>, ctx: &egui::Context) {
        self.select(&env.commands.hub, env.v);
        self.question(ctx);
    }

    pub(crate) fn select(&self, hub: &Hub, v: Option<&VehicleState>) {
        self.js.select(v.map(|v| engine::Selected {
            link: hub.link_id(),
            sysid: v.sysid,
            compid: v.compid,
            firmware: v.firmware,
            connected: v.connected,
        }));
    }

    /// What it asked was in a window that is gone: not answered in the next one.
    pub(crate) fn drop_question(&self) {
        if self.js.ask().is_some() {
            self.js.answer(false);
        }
    }

    /// What a device button asks in a window (Reboot).
    fn question(&self, ctx: &egui::Context) {
        let Some(ask) = self.js.ask() else { return };
        let answer = egui::Modal::new(egui::Id::unique("joystick question")).show(ctx, |ui| {
            let t = theme::of(ui.ctx());
            ui.set_min_width(260.0);
            ui.label(&ask.action.question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let yes = ui.add(theme::colored(&ask.action.label.shown, t.danger_dim, t.danger)).clicked();
                (yes, ui.button(tr!("Cancel")).clicked())
            })
            .inner
        });
        if answer.inner.0 {
            self.js.answer(true);
        } else if answer.inner.1 || answer.should_close() {
            self.js.answer(false);
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, env: Env<'_>) {
        self.panel.ui(ui, &self.js, env.v);
    }

    /// The window closes: the sticks are released before this returns.
    pub fn stop(&mut self) {
        self.js.stop();
    }
}

impl Drop for Joystick {
    fn drop(&mut self) {
        self.js.stop();
    }
}

impl Handle {
    /// The Actions tab's "Joystick On / Off" tile: on asks, off never does.
    pub fn tile(&self, ui: &mut egui::Ui, v: &VehicleState, size: egui::Vec2) {
        let t = theme::of(ui.ctx());
        if self.is_on() {
            let b = theme::colored(tr!("Joystick Off"), t.danger_dim, t.danger).truncate();
            if ui.add_sized(size, b).on_hover_text(tr!("Hand the sticks back to the RC radio")).clicked() {
                self.turn_off();
            }
            return;
        }
        let ok = Self::can_drive(v);
        let profile = setups::preset_of(v.firmware).and_then(|p| self.profile_shown(p));
        let hint = if let Some(profile) = profile.filter(|_| ok) {
            tr!(
                "The joystick drives the vehicle, with profile \"{profile}\" (set it up in the Joystick panel)",
                profile
            )
        } else if ok {
            tr!("The joystick drives the vehicle (set it up in the Joystick panel)").into()
        } else {
            tr!("No joystick for {firmware}", firmware = format!("{:?}", v.firmware))
        };
        let r = ui.add_enabled_ui(ok, |ui| {
            if panel::turn_on_button(ui, v.sysid, tr!("Joystick On"), &hint, (t.bg_raised, t.border), size) {
                self.turn_on(v.sysid);
            }
        });
        r.response.on_disabled_hover_text(hint);
    }
}
