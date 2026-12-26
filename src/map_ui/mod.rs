//! What lies over the map's pictures: vehicles and their lines, where they were sent, measuring,
//! the right-click menu, the buttons and readouts at its edges (src/panels/map/).

pub mod adsb;
pub mod controls;
pub mod cursor;
pub mod edge_wrap;
pub mod fly_to;
pub mod geo;
pub mod guided;
pub use mcs_ui::icons;
pub mod jump;
pub mod layers;
pub mod loops;
pub mod measure;
pub mod notes;
pub mod overlays;
pub mod plugins;
pub mod quick_click;
pub mod relief;
pub mod servers;
pub mod sources;
pub mod type_menu;
pub mod vehicles;
pub mod view_3d;
pub mod wind;

use eframe::egui::{self, Pos2, Rect, Response, Ui};
use mcs_vehicle::hub::Snapshot;
use mcs_vehicle::vehicle::VehicleState;

use crate::actions::Commands;
use crate::hud::Hud;
use crate::messages::Message;
use crate::params::Params;

/// What the map is shown with.
pub struct MapCx<'a> {
    pub snapshot: Option<&'a Snapshot>,
    /// The vehicle selected.
    pub vehicle: Option<&'a VehicleState>,
    pub commands: &'a Commands,
    pub params: &'a Params,
    /// The vehicle's lists, and what follows from them and from the plan.
    pub shown: crate::map_edit::Shown<'a>,
    /// The HUD, for the 3D view out of the vehicle, and its last message.
    pub hud: (&'a Hud, Option<&'a Message>),
}

/// The state of all this.
#[derive(Default)]
pub struct MapUi {
    pub measure: measure::Measure,
    pub cursor: cursor::Cursor,
    pub wind: wind::Dial,
    pub ask_alt: Option<fly_to::AskAlt>,
    pub jump: Option<jump::Jump>,
    pub layers_open: bool,
    /// The point right-clicked, which the open menu is for.
    pub menu_at: Option<(f64, f64)>,
    /// The plugin's marker being dragged.
    pub held: Option<plugins::Held>,
    /// Asked for: change the plan on this map.
    pub edit_plan: bool,
}

impl MapUi {
    /// The menu's items for the map itself, on both screens.
    pub fn map_items(&mut self, ui: &mut Ui, at: (f64, f64)) {
        self.measure.menu(ui, at);
        if ui
            .button("Jump to…")
            .on_hover_text("Move the map to coordinates (decimal degrees, degrees-minutes-seconds, UTM or MGRS)")
            .clicked()
        {
            self.jump = Some(jump::Jump::default());
            ui.close();
        }
    }

    /// The FLIGHT map's right-click menu. True: clear the tracks.
    /// `more`: further items of the map's.
    pub fn flight_menu(&mut self, response: &Response, cx: &MapCx<'_>, targets: &guided::Targets, more: impl FnOnce(&mut Ui, (f64, f64))) -> bool {
        let mut clear = false;
        // Not closed by any click: Fly To Here asks for a second one.
        egui::Popup::context_menu(response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                let Some(at) = self.menu_at else { return };
                ui.set_min_width(190.0);
                position(ui, at);
                ui.separator();
                if crate::platform::can_wait() {
                    self.fly_items(ui, cx, targets, at);
                    ui.separator();
                }
                self.map_items(ui, at);
                more(ui, at);
                ui.separator();
                let hint = "Edit plan: switch this map to Plan mode to change the mission, geofence and rally points (Done switches back)";
                if crate::platform::can_wait() && ui.button("Edit plan").on_hover_text(hint).clicked() {
                    self.edit_plan = true;
                    ui.close();
                }
                if ui.button("Clear track").on_hover_text(CLEAR_TRACK).clicked() {
                    clear = true;
                    ui.close();
                }
            });
        clear
    }

    /// The windows this opens, over the app. A place to jump to, when one was given.
    pub fn dialogs(&mut self, ctx: &egui::Context, cx: &MapCx<'_>, targets: &guided::Targets) -> Option<(f64, f64)> {
        if let Some(a) = &mut self.ask_alt
            && !a.ui(ctx, cx, targets)
        {
            self.ask_alt = None;
        }
        let (open, to) = self.jump.as_mut()?.ui(ctx);
        if !open {
            self.jump = None;
        }
        to
    }
}

pub const CLEAR_TRACK: &str = "Clear the line behind the vehicle";

/// A menu's first line: the point it is for.
pub fn position(ui: &mut Ui, (lat, lon): (f64, f64)) {
    let text = crate::units::of(ui.ctx()).position(lat, lon, 7);
    ui.weak(text).on_hover_text(crate::coords::in_all_formats(lat, lon, 7));
}

/// Swallow what the mouse does over a panel on the map, so the map under it doesn't.
pub fn cover(ui: &Ui, rect: Rect, id: &str) -> Response {
    ui.interact(rect, ui.scope_id().with(id), egui::Sense::click_and_drag())
}

/// Whether a marker this large (points) at `p` can be seen.
pub fn seen(rect: Rect, p: Pos2, size: f32) -> bool {
    rect.expand(size).contains(p)
}
