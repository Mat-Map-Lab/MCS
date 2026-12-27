//! The PID loops a vehicle can stream (src/vehicle/pidLoops.ts, PidStream.tsx): each GCS_PID_MASK
//! bit, the PID_TUNING axis it arrives as and the tuning section with its gains, and the check
//! boxes that choose which are sent.
//!
//! Bits: ArduPilot's parameter dictionaries. Axis per bit and when it is sent: each vehicle's
//! `send_pid_tuning()`. Rover sends its throttle (speed) loop as axis 4; Plane sends nothing in
//! MANUAL, its quadplane rate PIDs as axes 1-3 in VTOL modes, AccZ only in VTOL modes and Landing
//! only while landing.
//!
//! Units of desired / achieved only where established (else shown as sent, without one), measured
//! on 4.7.3 SITL against the vehicle's own body rates and speed: Copter rate loops rad/s, Plane
//! fixed-wing rate loops and Rover steering deg/s, Rover speed and velocity m/s, Rover pitch deg.

use mcs_ui::tr;
use std::collections::HashMap;

use egui::{Button, Id, TextWrapMode, Ui};
use mcs_vehicle::modes::Firmware;

use mcs_pages::params::{Params, View, number, same_value};
use mcs_ui::theme;

pub const MASK: &str = "GCS_PID_MASK";

/// What desired and achieved are shown in: the name and what the values are multiplied with. The
/// P / I / D / FF terms are outputs, never converted.
type Unit = Option<(&'static str, f64)>;
const DEG_S: Unit = Some(("°/s", 1.0));
const RAD_S: Unit = Some(("°/s", 180.0 / std::f64::consts::PI));
const M_S: Unit = Some(("m/s", 1.0));

#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    /// Saved: never change one. Unique per firmware.
    pub id: &'static str,
    pub label: &'static str,
    /// Of GCS_PID_MASK.
    pub bit: u32,
    /// PID_TUNING's axis: its values are the sources `pid<axis>desired`, ….
    pub axis: u8,
    /// The tuning section with its gains, and the one on a QuadPlane in VTOL modes.
    pub section: &'static str,
    pub vtol: &'static str,
    /// When the vehicle sends it, where that isn't always.
    pub when: String,
    pub unit: Unit,
}

fn new(id: &'static str, label: &'static str, (bit, axis): (u32, u8), section: &'static str, unit: Unit) -> Loop {
    Loop {
        id,
        label,
        bit,
        axis,
        section,
        vtol: "",
        when: String::new(),
        unit,
    }
}

impl Loop {
    fn when(mut self, when: &str) -> Self {
        self.when = when.into();
        self
    }

    fn vtol(mut self, section: &'static str) -> Self {
        self.vtol = section;
        self
    }

    /// The gains of the loop are in this section.
    pub fn is_in(&self, section: &str) -> bool {
        !section.is_empty() && (self.section == section || self.vtol == section)
    }

    /// Desired, achieved, P, I, D, FF.
    pub fn sources(&self) -> [String; 6] {
        ["desired", "achieved", "P", "I", "D", "FF"].map(|v| format!("pid{}{v}", self.axis))
    }
}

fn multirotor(unit: Unit) -> Vec<Loop> {
    vec![
        new("roll", tr!("Roll rate"), (0, 1), "ATC_rate", unit),
        new("pitch", tr!("Pitch rate"), (1, 2), "ATC_rate", unit),
        new("yaw", tr!("Yaw rate"), (2, 3), "ATC_rate", unit),
        new("accz", tr!("Vertical acceleration"), (3, 4), "PSC_pos", None),
    ]
}

fn plane(quadplane: bool) -> Vec<Loop> {
    let flying = tr!("Sent in every mode but MANUAL.");
    // new-roll-and-pitch-tuning.html: the yaw rate controller is ACRO's.
    let yaw = tr!("The yaw rate controller runs only with YAW_RATE_ENABLE on, in ACRO.");
    let mut all = vec![
        new("roll", tr!("Roll rate"), (0, 1), "fw-rate", DEG_S).vtol("Q_A_rate").when(flying),
        new("pitch", tr!("Pitch rate"), (1, 2), "fw-rate", DEG_S).vtol("Q_A_rate").when(flying),
        new("yaw", tr!("Yaw rate"), (2, 3), "fw-rate", DEG_S).vtol("Q_A_rate").when(yaw),
        new("steer", tr!("Ground steering"), (3, 5), "fw-steer", None).when(flying),
        new("landing", tr!("PID loop: Plane landing" => "Landing"), (4, 6), "tecs-land", None)
            .when(tr!("Sent only during the landing stage of an automatic landing.")),
    ];
    if quadplane {
        // Its rate loops are the fixed-wing or the quadplane's PIDs, by mode: no one unit.
        for l in all.iter_mut().take(3) {
            l.unit = None;
            l.when.push(' ');
            l.when += tr!("In VTOL modes these are the quadplane's rate PIDs (Q_A_RAT_*), shown as sent.");
        }
        all.push(new("accz", tr!("VTOL vertical acceleration"), (5, 4), "Q_P_pos", None).when(tr!("Sent only in VTOL modes.")));
    }
    all
}

/// The parameters of every loop are on every Rover: their values tell which it has.
fn rover(get: &dyn Fn(&str) -> Option<f64>) -> Vec<Loop> {
    let on = |n: &str| get(n).is_some_and(|v| v >= 1.0);
    let auto = tr!("Its controller runs in the autonomous modes (Auto, Guided, RTL, SmartRTL).");
    let balances = get("FRAME_CLASS") == Some(3.0);
    let all = [
        (true, new("steer", tr!("Steering rate"), (0, 5), "rover-rate", DEG_S)),
        (true, new("speed", tr!("Throttle (speed)"), (1, 4), "rover-rate", M_S)),
        (balances, new("pitch", tr!("Pitch (balance bot)"), (2, 2), "rover-rate", Some(("°", 1.0)))),
        (on("WRC_ENABLE"), new("wheelL", tr!("Left wheel rate"), (3, 7), "", None)),
        (on("WRC_ENABLE"), new("wheelR", tr!("Right wheel rate"), (4, 8), "", None)),
        (on("SAIL_ENABLE"), new("heel", tr!("Sail heel"), (5, 9), "sail", None)),
        (true, new("velN", tr!("Velocity north"), (6, 10), "rover-nav", M_S).when(auto)),
        (true, new("velE", tr!("Velocity east"), (7, 11), "rover-nav", M_S).when(auto)),
    ];
    all.into_iter().filter(|l| l.0).map(|l| l.1).collect()
}

/// `documented`: the bits its GCS_PID_MASK has (a release without Plane's AccZ, or Rover's
/// velocity loops); empty: not known.
fn loops(firmware: Option<Firmware>, get: &dyn Fn(&str) -> Option<f64>, documented: &[u32]) -> Vec<Loop> {
    if get(MASK).is_none() {
        return Vec::new();
    }
    let all = match firmware {
        Some(Firmware::ArduPlane) => plane(get("Q_A_RAT_RLL_P").is_some()),
        Some(Firmware::ArduRover) => rover(get),
        Some(Firmware::ArduCopter) => multirotor(RAD_S),
        Some(Firmware::ArduSub) => multirotor(None),
        _ => Vec::new(),
    };
    let known = |l: &Loop| documented.is_empty() || documented.contains(&l.bit);
    all.into_iter().filter(known).collect()
}

/// The loops this vehicle can stream.
pub fn of(p: &View) -> Vec<Loop> {
    let bits: Vec<u32> = p.meta(MASK).map_or(Vec::new(), |m| m.bitmask.iter().map(|b| b.0).collect());
    loops(p.firmware(), &|n| p.param(n).map(|p| p.value), &bits)
}

pub fn is_streamed(p: &View, l: &Loop) -> bool {
    p.param(MASK).is_some_and(|m| m.value as u32 >> l.bit & 1 == 1)
}

/// The mask before the first tick, by link and vehicle: on a new connection the same id may be
/// another vehicle. One for every panel that shows the check boxes.
type Before = HashMap<(u64, u8), f64>;

/// Which loops the vehicle streams, one check box each, and Restore. MCS never changes the mask by
/// itself: it is kept on the autopilot, and costs some telemetry.
pub fn stream(ui: &mut Ui, params: &Params, p: &View, loops: &[Loop]) {
    let (Some(value), Some(v)) = (p.value(MASK), p.shown.as_ref()) else { return };
    if loops.is_empty() {
        return;
    }
    let key = (p.link, v.sysid);
    let shared = Id::unique("GCS_PID_MASK before");
    let t = theme::of(ui.ctx());
    // Not in a ui of their own: in a narrow panel that would be a narrow column.
    ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
    if !p.editable() {
        ui.disable();
    }
    let hint = if p.editable() {
        tr!("GCS_PID_MASK: the loops the vehicle sends PID_TUNING for")
    } else {
        tr!("Shown only: these parameters weren't read from the connected vehicle")
    };
    ui.weak(tr!("PID loops the vehicle streams (check boxes follow)" => "Stream"))
        .on_hover_text(hint)
        .on_disabled_hover_text(hint);
    if p.being_written(MASK).is_some() {
        ui.visuals_mut().override_text_color = Some(t.warn);
    }
    for l in loops {
        let mut on = value as u32 >> l.bit & 1 == 1;
        let r = ui.checkbox(&mut on, l.label);
        if r.changed() {
            ui.data_mut(|d| {
                d.get_temp_mut_or_default::<Before>(shared).entry(key).or_insert(value);
            });
            params.write_bit(MASK, l.bit, on);
        }
        if !l.when.is_empty() {
            r.on_hover_text(&l.when);
        }
    }
    let before = ui.data(|d| d.get_temp::<Before>(shared)).and_then(|b| b.get(&key).copied());
    let Some(old) = before.filter(|old| !same_value(*old, value)) else { return };
    let text = number(old, true);
    let hint = tr!(
        "Put {param} back to {value}, the value it had before you changed it here",
        param = MASK,
        value = text
    );
    if ui.add(Button::new(tr!("Restore ({old})", old = text))).on_hover_text(hint).clicked() {
        params.write(MASK, old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(f: Firmware, has: &[(&str, f64)], bits: &[u32]) -> Vec<&'static str> {
        let get = |n: &str| has.iter().find(|h| h.0 == n).map(|h| h.1);
        loops(Some(f), &get, bits).iter().map(|l| l.id).collect()
    }

    #[test]
    fn the_loops_a_vehicle_has() {
        let mask = (MASK, 0.0);
        assert!(ids(Firmware::ArduCopter, &[], &[]).is_empty(), "no mask, nothing sent");
        assert_eq!(ids(Firmware::ArduPlane, &[mask], &[]), ["roll", "pitch", "yaw", "steer", "landing"]);
        let quad = [mask, ("Q_A_RAT_RLL_P", 0.1)];
        assert_eq!(ids(Firmware::ArduPlane, &quad, &[0, 5]), ["roll", "accz"], "only the documented bits");
        let boat = [mask, ("SAIL_ENABLE", 1.0), ("WRC_ENABLE", 0.0), ("FRAME_CLASS", 2.0)];
        assert_eq!(ids(Firmware::ArduRover, &boat, &[]), ["steer", "speed", "heel", "velN", "velE"]);
    }

    #[test]
    fn a_quadplanes_rates_have_no_one_unit() {
        assert!(plane(true)[..3].iter().all(|l| l.unit.is_none() && l.when.contains("VTOL")));
        assert_eq!(plane(false)[0].unit, DEG_S);
    }
}
