//! The VEHICLE pages that act on hardware: calibrations, motor test, files, firmware, buses.
//! Each keeps its state here while another page shows; what must stop when its page closes
//! (motors) stops by itself when it is no longer drawn.

pub mod accel;
#[cfg(test)]
pub(crate) mod bench;
pub mod compass;
pub mod dronecan;
mod dronecan_host;
mod dronecan_inspect;
mod dronecan_lists;
mod dronecan_look;
mod dronecan_params;
mod dronecan_text;
pub mod esc;
mod esc_cal;
#[cfg(test)]
#[path = "../../../../../examples/setup_vehicle.rs"]
mod fake_vehicle;
pub mod files;
#[cfg(test)]
mod files_fake;
pub mod files_save;
pub mod files_work;
pub mod firmware;
pub mod flash;
#[cfg(test)]
mod flash_fake;
pub mod kit;
pub mod logs;
mod motor_drive;
pub mod motor_layout;
pub mod motors;
pub mod osd;
mod osd_items;
pub mod passthrough;
mod passthrough_host;
pub mod radio;
mod radio_cal;
mod sensor_ids;

use mcs_ui::tr;
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::rc::Rc;

use egui::{Context, Ui};

use crate::vehicle::status;
use mcs_pages::params::Params;
use mcs_pages::setup_screen::{Body, Cx, Level};

/// The pages (src/shell/VehicleView.tsx).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Accel,
    Compass,
    Radio,
    Esc,
    Osd,
    Motors,
    DroneCan,
    Passthrough,
    Firmware,
    Files,
}

#[derive(Default)]
pub struct Setup {
    accel: accel::Accel,
    compass: compass::Compass,
    radio: radio::Radio,
    esc: esc::EscCalibration,
    osd: osd::Osd,
    motors: motors::MotorTest,
    dronecan: dronecan::DroneCan,
    passthrough: passthrough::Passthrough,
    firmware: firmware::InstallFirmware,
    files: files::Files,
    /// Its polling panicked: the pages rest until the program restarts, all but the link's own
    /// work is over.
    broken: bool,
}

impl Setup {
    /// Every frame, whichever page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx<'_>) {
        if self.broken {
            return;
        }
        let polled = catch_unwind(AssertUnwindSafe(|| {
            // First: what drives motors.
            self.motors.poll(ctx, cx);
            self.accel.poll(ctx, cx);
            self.compass.poll(ctx, cx);
            self.radio.poll(ctx, cx);
            self.esc.poll(ctx, cx);
            self.osd.poll(ctx, cx);
            self.passthrough.poll(ctx, cx);
            let old = kit::Cx::of(cx);
            self.dronecan.poll(ctx, &old);
            self.firmware.poll(ctx, &old);
            self.files.poll(ctx, &old);
        }));
        if polled.is_err() {
            log::error!("the VEHICLE pages' work panicked");
            self.broken = true;
        }
    }

    /// A log downloaded from the vehicle, to open on REVIEW.
    pub fn take_log(&mut self) -> Option<PathBuf> {
        self.files.logs.take_open()
    }

    fn ui(&mut self, ui: &mut Ui, page: Page, cx: &mut Cx<'_>) {
        if self.broken {
            ui.centered_and_justified(|ui| ui.label(tr!("This page stopped working. Restart MCS to use it again.")));
            return;
        }
        // These two lead to other pages.
        match page {
            Page::Esc => return self.esc.ui(ui, cx),
            Page::Passthrough => return self.passthrough.ui(ui, cx),
            _ => {}
        }
        let old = kit::Cx::of(cx);
        match page {
            Page::Accel => self.accel.ui(ui, cx),
            Page::Compass => self.compass.ui(ui, cx),
            Page::Radio => self.radio.ui(ui, cx),
            Page::Esc | Page::Passthrough => {}
            Page::Osd => self.osd.ui(ui, cx),
            Page::Motors => self.motors.ui(ui, cx),
            Page::DroneCan => self.dronecan.ui(ui, &old),
            Page::Firmware => self.firmware.ui(ui, &old),
            Page::Files => self.files.ui(ui, &old),
        }
    }
}

/// A page in VEHICLE's list.
pub struct Entry(pub Rc<RefCell<Setup>>, pub Page);

impl Body for Entry {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        self.0.borrow_mut().ui(ui, self.1, cx);
    }

    fn status(&self, cx: &Cx<'_>) -> Option<(Level, String)> {
        let get = |n: &str| cx.p.param(n).map(|p| p.value);
        match self.1 {
            Page::Accel => status::accel(&get),
            Page::Compass => status::compass(&get),
            Page::Radio => status::radio(&get),
            Page::Esc => status::esc(&get),
            _ => None,
        }
    }

    fn scrolls(&self) -> bool {
        !matches!(self.1, Page::DroneCan | Page::Firmware | Page::Files | Page::Osd | Page::Passthrough)
    }
}

/// Write these one after the other, off the UI thread, to the vehicle whose list is shown now;
/// `each` is told how many were tried. How many weren't written (each said in a toast): with
/// `all`, the rest is tried all the same. For values the pages work out themselves, which the
/// vehicle can take.
fn write_all(params: &Params, writes: &[(String, f64)], of: u64, all: bool, each: impl Fn(usize)) -> usize {
    let mut failed = 0;
    for (i, (name, value)) in writes.iter().enumerate() {
        each(i);
        let view = params.view();
        let result = if view.list.generation != of {
            Err(tr!("other parameters were read meanwhile").into())
        } else if view.get(name) == Some(*value) {
            continue;
        } else {
            params.write_now(name, *value)
        };
        if let Err(e) = result {
            params.problem(format!("{name}: {e}"));
            failed += 1;
            if !all {
                break;
            }
        }
    }
    failed
}

/// "Set A to 1 and B to 2? The vehicle is ARMED."
fn armed_question(set: Vec<String>) -> String {
    let list = set.into_iter().reduce(|list, last| tr!("{list} and {last}", list, last)).unwrap_or_default();
    format!("{}\n\n{}", tr!("Set {list}?", list), tr!("The vehicle is ARMED."))
}

/// [`write_all`] up to the first that fails, asking first while armed.
fn write_in_turn(cx: &Cx<'_>, writes: Vec<(String, f64)>) {
    let of = cx.p.list.generation;
    let set: Vec<_> = writes.iter().map(|(n, v)| tr!("{name} to {value}", name = n, value = v)).collect();
    let write = move |params: &Params| _ = write_all(params, &writes, of, false, |_| {});
    if cx.p.armed() {
        return cx.params.ask(tr!("Write Params"), armed_question(set), move |p| p.away("write params", write));
    }
    cx.params.away("write params", write);
}
