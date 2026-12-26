//! The Actions tab (src/panels/actions/): the grid of the vehicle type's preset. Every command goes
//! out on a thread of its own, so a slow link neither stops the window nor holds up the next one.

pub mod editor;
pub mod grid;
pub mod tiles;

use egui::Ui;
use mcs_mission::Mission;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use crate::joystick::Handle;
use grid::ALT_FRAME;
pub use mcs_pages::Commands;
use mcs_pages::params::Params;
pub use tiles::FRAMES;
use tiles::{Tiles, View};

/// Why a page can't command the vehicle.
pub const WATCHES: &str = "Monitor only: MCS on the PC lets this browser watch, not command.";

/// The current mission item as a row of the mission; None at home or past the end.
pub fn current_row(v: &VehicleState, items: usize) -> Option<usize> {
    usize::from(v.current_wp).checked_sub(first_item(v.firmware)).filter(|i| *i < items)
}

/// Where a mission starts on the vehicle: ArduPilot's item 0 is home.
fn first_item(fw: Firmware) -> usize {
    usize::from(fw != Firmware::Px4)
}

/// The panel.
#[derive(Default)]
pub struct Actions(Tiles);

/// What the panel is about.
pub struct Cx<'a> {
    pub v: Option<&'a VehicleState>,
    /// The vehicle's, as last read.
    pub mission: Option<&'a Mission>,
    pub commands: &'a Commands,
    pub params: &'a Params,
    pub joystick: &'a Handle,
}

impl Actions {
    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let Some(v) = cx.v else {
            ui.centered_and_justified(|ui| ui.weak("No vehicle connected."));
            return;
        };
        let area = if mcs_vehicle::page_link::only_watches() {
            let r = ui.label(egui::RichText::new(WATCHES).weak());
            ui.disable();
            ui.max_rect().with_min_y(r.rect.bottom() + 4.0)
        } else {
            ui.max_rect()
        };
        let view = View {
            v,
            items: cx.mission.map_or(&[], |m| &m.items),
            commands: cx.commands,
            params: Some(cx.params),
            joystick: Some(cx.joystick),
            link: cx.commands.hub.link_id(),
            live: true,
        };
        let mut frame = ALT_FRAME.get();
        self.0.ui(ui, area, &grid::for_tab(v.vehicle_class), &view, &mut frame);
        ALT_FRAME.set(&frame);
    }
}
