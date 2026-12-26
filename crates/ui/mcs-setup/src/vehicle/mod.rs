//! The VEHICLE screen: everything set on the aircraft itself (src/shell/VehicleView.tsx).
//!
//! To add a page: write its body in a file here (a struct with what it keeps while the program
//! runs, or a closure) implementing `setup_screen::Body`, and add one `page(..)` line to its group
//! in [`groups`], with the id, name and description the app has. Add it only once it does
//! something. The page gets a `Cx`: the vehicle, `cx.params` and `cx.p` (its parameters; see
//! `mcs_pages::params`), `cx.commands`, and `cx.open` to go to another page. What
//! setup pages are made of (toolbar, sections, a parameter's field, sending a calibration command)
//! is in [`kit`]; what the parameters say about compasses, accelerometers and the like, and each
//! page's mark in the list, in [`status`].

mod battery;
mod failsafe_flow;
mod failsafes;
mod grid;
pub mod hardware_id;
pub mod kit;
mod names;
mod param_groups;
pub mod pid_loops;
mod preflight;
pub mod servo;
pub mod status;
mod tree;
pub mod tuning;
mod tuning_layout;
mod value;
mod warnings;

use std::cell::RefCell;
use std::rc::Rc;

use egui::Ui;
use mcs_vehicle::vehicle::VehicleState;

use crate::setup::{Entry, Page as Hardware, Setup};
use mcs_pages::params::{Params, View};
use mcs_pages::setup_screen::{Body, Cx, Group, SetupScreen, page};
use mcs_platform::settings::Key;
use mcs_platform::{Edition, edition};

const PAGE: Key<String> = Key::new("vehicle.page", || "preflight".into());

/// What is both a page and a panel.
#[derive(Default)]
pub struct Shared {
    pub tree: Rc<RefCell<tree::ParamTree>>,
    pub groups: Rc<RefCell<param_groups::ParamGroups>>,
    pub pid_graph: Rc<RefCell<tuning::PidGraph>>,
    /// The pages that act on hardware.
    pub setup: Rc<RefCell<Setup>>,
}

/// A page that lays itself out, of something shared.
struct Whole<T>(Rc<RefCell<T>>, fn(&mut T, &mut Ui, &Params, &View));

impl<T> Body for Whole<T> {
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        (self.1)(&mut self.0.borrow_mut(), ui, cx.params, cx.p);
    }

    fn scrolls(&self) -> bool {
        false
    }
}

/// The pages, in the app's order (VehicleView.tsx).
fn groups(shared: &Shared) -> Vec<Group> {
    let tree = Whole(shared.tree.clone(), tree::ParamTree::ui);
    let own = Whole(shared.groups.clone(), param_groups::ParamGroups::ui);
    let failsafes = "Radio, GCS, EKF, battery and geofence: what trips each, what happens";
    let battery = "Monitor type, sensor scaling and calibration, failsafes";
    let hardware = |p| Entry(shared.setup.clone(), p);
    vec![
        Group {
            label: "Preflight",
            pages: vec![
                page(
                    "preflight",
                    "Preflight check",
                    "What stops it arming and what to look at before a flight, with the page that fixes it",
                    preflight::Preflight::default(),
                )
                .find("pre-arm prearm ready arming ekf vibration battery checklist"),
            ],
        },
        Group {
            label: "Calibrate",
            pages: vec![
                page(
                    "accel",
                    "Accelerometer",
                    "Six-position calibration, level, gyros, barometer",
                    hardware(Hardware::Accel),
                )
                .find("imu"),
                page(
                    "compass",
                    "Compass",
                    "Priorities, orientation, onboard and large-vehicle calibration",
                    hardware(Hardware::Compass),
                )
                .find("magnetometer"),
                page(
                    "radio",
                    "Radio Calibration",
                    "Stick and switch ranges, reverse, mode switch, channel options",
                    hardware(Hardware::Radio),
                )
                .find("rc transmitter receiver spektrum bind"),
                page(
                    "esc",
                    "ESC Calibration",
                    "Teach PWM ESCs the throttle range: Copter, QuadPlane, a plane's motor",
                    hardware(Hardware::Esc),
                )
                .find("motor speed controller throttle pwm range endpoints"),
            ],
        },
        Group {
            label: "Configure",
            pages: vec![
                page(
                    "servo",
                    "Servo Output",
                    "Each output's function, reverse, min / trim / max, live position",
                    servo::ServoPage::default(),
                )
                .find("pwm"),
                page("failsafes", "Failsafes", failsafes, failsafes::Failsafes::default()).find("lost link rtl"),
                page("battery", "Battery Monitor", battery, battery::BatteryPage::default()).find("voltage current power"),
                page(
                    "osd",
                    "OSD",
                    "On-screen display over the FPV video: what each screen shows and where",
                    hardware(Hardware::Osd),
                )
                .find("goggles overlay msp displayport dji walksnail hdzero max7456"),
            ],
        },
        Group {
            label: "Tune",
            pages: vec![
                page(
                    "tuning",
                    "Tuning",
                    "PID loops, attitude, navigation (L1), speed and height (TECS), position control, pilot feel",
                    tuning::TuningPage::new(shared.pid_graph.clone()),
                )
                .find("pid gains rate attitude navl1 l1 tecs psc wpnav loiter autotune filter input shaping"),
            ],
        },
        Group {
            label: "Test",
            pages: vec![
                page(
                    "motors",
                    "Motor Test",
                    "Spin each motor: order and direction, with the frame's diagram",
                    hardware(Hardware::Motors),
                )
                .find("propeller esc"),
            ],
        },
        Group {
            label: "Parameters",
            pages: vec![
                page("params", "Full Parameter Tree", "Every parameter, grouped by prefix", tree).find("settings tuning"),
                page("paramGroups", "Param Groups", "Your own parameter groups, to tune together", own).find("favorites"),
            ],
        },
        Group {
            label: "Hardware & files",
            pages: vec![
                page(
                    "hwid",
                    "Hardware ID",
                    "Sensors found: chip, protocol, bus, address, device id",
                    hardware_id::HardwareId,
                ),
                page(
                    "dronecan",
                    "DroneCAN / UAVCAN",
                    "CAN devices: node list, parameters, firmware updates, inspector",
                    hardware(Hardware::DroneCan),
                ),
                page(
                    "passthrough",
                    "Passthrough",
                    "Reach a telemetry radio or GPS wired to the autopilot from a program on this PC",
                    hardware(Hardware::Passthrough),
                )
                .find("serial com port rfd900 sik radio u-center ublox gps here3 bridge"),
                page(
                    "ftp",
                    "MAVFTP",
                    "Files on the vehicle: logs, scripts, system reports",
                    hardware(Hardware::Files),
                )
                .find("download sd card"),
                // Last: rarely needed, and the one page that erases the board.
                page(
                    "firmware",
                    "Install Firmware",
                    "ArduPilot's published firmware, or an .apj / .px4 file, onto the flight controller over USB",
                    hardware(Hardware::Firmware),
                )
                .find("flash bootloader dfu update apj px4"),
            ],
        },
    ]
}

pub fn screen(shared: &Shared) -> SetupScreen {
    let mut groups = groups(shared);
    // The demo's plane has no sensors to calibrate, no motors, files, CAN bus or USB port.
    let hardware = ["accel", "compass", "radio", "esc", "motors", "dronecan", "passthrough", "ftp", "firmware"];
    let gone: &[&str] = match edition() {
        Edition::Desktop | Edition::Planner => &[],
        Edition::Demo => &hardware,
        // A page may stop at any moment (its tab is hidden, the network goes): nothing that moves
        // motors or takes many steps. Their work waits on threads, too, as the OSD page's does.
        Edition::Remote => &[
            "osd",
            "accel",
            "compass",
            "radio",
            "esc",
            "motors",
            "dronecan",
            "passthrough",
            "ftp",
            "firmware",
        ],
    };
    groups.iter_mut().for_each(|g| g.pages.retain(|p| !gone.contains(&p.id)));
    groups.retain(|g| !g.pages.is_empty());
    SetupScreen::new("Vehicle", "", |t| t.accent, PAGE, groups)
}

/// Which aircraft this is about: "ArduPlane 4.7.1 · ID 1".
pub fn subject(v: Option<&VehicleState>) -> String {
    let Some(v) = v.filter(|v| v.connected) else {
        return "No vehicle connected".into();
    };
    let name = match v.firmware {
        mcs_vehicle::modes::Firmware::Px4 => "PX4".into(),
        mcs_vehicle::modes::Firmware::Unknown => "Vehicle".into(),
        other => format!("{other:?}"),
    };
    let version = v.firmware_version.as_ref().map_or(String::new(), |f| format!(" {}", f.label()));
    format!("{name}{version} · ID {}", v.sysid)
}
