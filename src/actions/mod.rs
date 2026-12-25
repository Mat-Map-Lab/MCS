//! The Actions tab (src/panels/actions/): the grid of the vehicle type's preset. Every command goes
//! out on a thread of its own, so a slow link neither stops the window nor holds up the next one.

pub mod editor;
pub mod grid;
pub mod tiles;

use std::sync::Arc;

use eframe::egui::Ui;
use mcs_mission::Mission;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::vehicle::VehicleState;

use crate::messages::Inbox;
use crate::params::Params;
use crate::services::joystick::Handle;
use crate::services::transfer::Transfer;
use grid::ALT_FRAME;
pub(crate) use tiles::FRAMES;
use tiles::{Tiles, View};

/// Sends commands and says in Messages what was sent, or why not.
#[derive(Clone)]
pub struct Commands {
    pub hub: Arc<Hub>,
    pub inbox: Inbox,
    /// Held by whatever talks the mission protocol: one at a time.
    pub transfer: Transfer,
}

impl Commands {
    /// Send on a thread of its own, and say in Messages what came of it.
    pub(crate) fn run(&self, what: impl Into<String>, send: impl FnOnce(&Hub) -> Result<(), String> + Send + 'static) {
        let (me, what) = (self.clone(), what.into());
        let failed = (self.inbox.clone(), what.clone());
        let spawned = std::thread::Builder::new().name("command".into()).spawn(move || match send(&me.hub) {
            Ok(()) => me.inbox.say(6, format!("Sent: {what}")),
            Err(e) => me.inbox.say(3, format!("{what} failed: {e}")),
        });
        if let Err(e) = spawned {
            failed.0.say(3, format!("{} failed: {e}", failed.1));
        }
    }
}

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
        self.0.ui(ui, ui.max_rect(), &grid::for_tab(v.vehicle_class), &view, &mut frame);
        ALT_FRAME.set(&frame);
    }
}
