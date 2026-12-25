//! The pages of other crates, as SETTINGS shows them.

use eframe::egui;

use super::{Cx, Lent};
use crate::actions::editor::Editor;
use crate::confirm_editor;
use crate::services::{Env, Page};
use crate::setup_screen::Body;

/// The page of every button that asks.
pub struct Confirmations;

impl Body<Lent> for Page {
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

impl Body<Lent> for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let joystick = cx.services.as_ref().map(|s| s.joystick.handle());
        self.ui(ui, cx.vehicle, cx.commands, joystick.as_ref());
    }

    fn scrolls(&self) -> bool {
        false
    }
}

impl Body<Lent> for Confirmations {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        confirm_editor::page(ui);
    }

    fn scrolls(&self) -> bool {
        false
    }
}

impl Body<Lent> for crate::hud::editor::Editor {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let locked = cx.dock.is_some_and(|d| d.locked);
        self.ui(ui, &mut cx.plain(), locked);
    }

    fn scrolls(&self) -> bool {
        false
    }
}
