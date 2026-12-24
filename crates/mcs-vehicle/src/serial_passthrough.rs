//! Serial passthrough: ArduPilot joins two of its serial ports, so a program on the PC talks to a
//! device wired to the autopilot (an RFD900, a GPS) through the autopilot's USB.
//! https://ardupilot.org/plane/docs/common-serial-passthrough.html
//!
//! What the autopilot does (docs, and Plane-4.6.3 GCS_Common.cpp `update_passthru` /
//! `passthru_timer`, AP_SerialManager.cpp):
//! - SERIAL_PASS2 >= 0 starts it; no reboot, the baud rates are read then. It says "Passthru
//!   enabled", answers the PARAM_SET, and takes both ports a second later.
//! - From then on nothing on those ports is MAVLink. Every byte that comes from SERIAL_PASS1 (the
//!   PC) starts the SERIAL_PASSTIMO seconds again, **MCS's own heartbeats included**: MCS leaves
//!   the port alone until that time has passed.
//! - Quiet for SERIAL_PASSTIMO seconds: SERIAL_PASS2 is -1 again and MAVLink is back. 0: only a
//!   restart ends it (SERIAL_PASS2 is always -1 after one).
//! - A USB port uses the baud rate the PC's program opens it at, for the device's port too.
//! - Ended, each port goes back to the baud rate its parameter has *then*. SERIALn_BAUD put back
//!   later is used only after a restart ([`Restored::reboot`]).
//!
//! [`start`] writes the parameters and makes sure passthrough runs; [`restore`] puts them back.
//! What was changed is handed to the caller before the first write, to be kept on disk: MCS may
//! close while the port is in the other program's hands.

use std::time::{Duration, Instant};

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::MavMessage;
use serde::{Deserialize, Serialize};

use crate::hub::{Hub, Subscription};
use crate::link::LinkConfig;
use crate::modes::Firmware;
use crate::params::{self, id_str};

const PASS1: &str = "SERIAL_PASS1";
const PASS2: &str = "SERIAL_PASS2";
const TIMEOUT: &str = "SERIAL_PASSTIMO";
/// SERIALn_PROTOCOL of a board's second USB port as ArduPilot sets it up (SLCAN).
const PROTOCOL_SLCAN: f64 = 22.0;

/// SERIAL_PASSTIMO's documented top, s.
pub const MAX_TIMEOUT_S: u8 = 120;
/// Less leaves no time to open the port in the other program, s.
pub const MIN_TIMEOUT_S: u8 = 10;

/// How long after SERIAL_PASS2 the ports are taken for sure (a second later in the firmware).
const TAKEN_AFTER: Duration = Duration::from_millis(1700);
/// Nothing heard for this long then: the link is no longer MAVLink (heartbeats come at 1 Hz).
const SILENCE: Duration = Duration::from_millis(1500);

/// What to join.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PassthroughOptions {
    pub sysid: u8,
    /// The autopilot's port the device is on: n of SERIALn.
    pub port: u8,
    /// SERIALn_BAUD's value (57 = 57600), as its parameter docs list them.
    pub baud: u32,
    /// Seconds without data from the PC after which the autopilot ends it (10-120); 0: only
    /// a restart does. ArduPilot's -1 isn't offered.
    pub timeout_s: u8,
    /// Use the board's second USB port (n of its SERIALn): MCS stays connected. None: the USB
    /// port MCS is connected on (SERIAL0), which MCS lets go.
    pub second_usb: Option<u8>,
}

/// A parameter changed for the passthrough.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct PassthroughChange {
    pub name: String,
    /// Its value before.
    pub was: f64,
    /// What MCS set it to.
    pub set: f64,
    /// MAV_PARAM_TYPE.
    pub ptype: u8,
}

/// What [`restore`] did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Restored {
    /// Not put back, and why the first of them wasn't.
    pub left: Vec<PassthroughChange>,
    pub error: Option<String>,
    /// The port's baud rate was put back after passthrough had ended: the port uses it only after
    /// the autopilot restarts.
    pub reboot: bool,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.5 // whole numbers, sent as floats
}

/// What to do when the autopilot is heard again but doesn't answer: ArduPilot before 4.7.4, after
/// passthrough on the port MCS uses, keeps sending there but reads nothing until it restarts
/// (ArduPilot issue 34935; fixed in 4.7.4-beta1: "Serial passthrough restores UART state").
pub const DEAF_AFTER_PASSTHROUGH: &str = "The autopilot sends again but doesn't take anything on its USB port: ArduPilot before 4.7.4 \
     does that after passthrough until it restarts. Unplug USB and the battery, plug them back in, then press Finish to put the \
     settings back.";

/// The autopilot takes what MCS sends again: a parameter read is answered.
pub fn answers(hub: &Hub, sysid: u8) -> bool {
    params::read_one(hub, sysid, PASS2).is_ok()
}

/// "SERIAL_PASSTIMO = 60, SERIAL2_BAUD = 57": the values `changes` left on the vehicle.
pub fn describe(changes: &[PassthroughChange]) -> String {
    changes.iter().map(|c| format!("{} = {}", c.name, c.set)).collect::<Vec<_>>().join(", ")
}

/// Refused before anything is sent: no such vehicle, armed, a log playing, options that can't work.
pub fn check(hub: &Hub, o: &PassthroughOptions) -> Result<(), String> {
    if hub.playback().is_some() {
        return Err("A log is playing: passthrough needs a live vehicle.".into());
    }
    let (_, fw) = hub.vehicle_target(o.sysid)?;
    if fw == Firmware::Px4 {
        return Err("Serial passthrough by parameters is ArduPilot's: PX4 doesn't have it.".into());
    }
    if hub.is_armed(o.sysid) {
        return Err("The vehicle is armed: disarm it first.".into());
    }
    if o.port == 0 {
        return Err("SERIAL0 is the autopilot's USB port: pick the port the device is on.".into());
    }
    if o.second_usb == Some(0) || o.second_usb == Some(o.port) {
        return Err("The device's port and the second USB port must be two ports other than SERIAL0.".into());
    }
    if o.timeout_s != 0 && !(MIN_TIMEOUT_S..=MAX_TIMEOUT_S).contains(&o.timeout_s) {
        return Err(format!(
            "The timeout is {MIN_TIMEOUT_S} to {MAX_TIMEOUT_S} s, or 0 (until the autopilot restarts)."
        ));
    }
    if o.baud == 0 {
        return Err("Pick a baud rate.".into());
    }
    Ok(())
}

/// The PC's own part of the check, for passthrough on the port MCS is connected on: it must be
/// the autopilot's USB port. Returns its name (COM7).
pub fn autopilot_usb(link: Option<&LinkConfig>) -> Result<String, String> {
    let Some(LinkConfig::Serial { port, .. }) = link else {
        return Err("Connect MCS to the autopilot with its USB cable: the program on this PC reaches the device through that port.".into());
    };
    let found = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .find(|p| p.port_name.eq_ignore_ascii_case(port));
    match found.map(|p| p.port_type) {
        Some(serialport::SerialPortType::UsbPort(u)) if is_adapter(u.vid) => Err(format!(
            "{port} is a USB-serial adapter (a telemetry radio?), not the autopilot's own USB port: connect MCS with the autopilot's USB cable."
        )),
        Some(serialport::SerialPortType::BluetoothPort) => Err(format!("{port} is a Bluetooth port: connect MCS with the autopilot's USB cable.")),
        _ => Ok(port.clone()),
    }
}

/// Makers of USB-serial chips (telemetry radios, adapters): FTDI, Silicon Labs, WCH, Prolific.
fn is_adapter(vid: u16) -> bool {
    matches!(vid, 0x0403 | 0x10C4 | 0x1A86 | 0x067B)
}

/// The board's second USB serial port, when MCS is connected on the first: the one other port of
/// the same USB device (same maker, product and serial number), with a higher interface number.
pub fn second_usb_port(link: Option<&LinkConfig>) -> Option<String> {
    let LinkConfig::Serial { port, .. } = link? else { return None };
    let usb: Vec<(String, serialport::UsbPortInfo)> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => Some((p.port_name, u)),
            _ => None,
        })
        .collect();
    second_of(port, &usb)
}

fn second_of(port: &str, usb: &[(String, serialport::UsbPortInfo)]) -> Option<String> {
    let (_, mine) = usb.iter().find(|(n, _)| n.eq_ignore_ascii_case(port))?;
    mine.serial_number.as_ref()?;
    let mut others = usb
        .iter()
        .filter(|(n, u)| !n.eq_ignore_ascii_case(port) && (u.vid, u.pid, &u.serial_number) == (mine.vid, mine.pid, &mine.serial_number));
    let (name, other) = others.next()?;
    (others.next().is_none() && mine.interface? < other.interface?).then(|| name.clone())
}

/// Write the parameters and start passthrough. `keep` gets what is about to change before the first
/// write, and what is still changed (nothing, or what couldn't be put back) when it fails.
/// After Ok on the port MCS is connected on, close the link at once: it isn't MAVLink any more.
pub fn start(hub: &Hub, o: &PassthroughOptions, keep: &mut dyn FnMut(&[PassthroughChange]) -> Result<(), String>) -> Result<(), String> {
    check(hub, o)?;
    let link = hub.link_id();
    let (pass2, pass2_type) =
        params::read_one(hub, o.sysid, PASS2).map_err(|_| format!("This autopilot has no serial passthrough ({PASS2} didn't answer)."))?;
    if pass2 >= 0.0 {
        return Err(format!(
            "Passthrough is already on ({PASS2} = {pass2}): set it to -1, or restart the autopilot, first."
        ));
    }
    params::read_one(hub, o.sysid, &format!("SERIAL{}_PROTOCOL", o.port)).map_err(|_| format!("This autopilot has no SERIAL{} port.", o.port))?;
    if let Some(n) = o.second_usb {
        let (protocol, _) = params::read_one(hub, o.sysid, &format!("SERIAL{n}_PROTOCOL"))?;
        if !same(protocol, PROTOCOL_SLCAN) {
            return Err(format!(
                "SERIAL{n} isn't set to SLCAN (SERIAL{n}_PROTOCOL = {protocol}): MCS can't tell that it is the second USB port."
            ));
        }
    }
    let wanted = [
        (format!("SERIAL{}_BAUD", o.port), f64::from(o.baud)),
        (TIMEOUT.to_string(), f64::from(o.timeout_s)),
        (PASS1.to_string(), f64::from(o.second_usb.unwrap_or(0))),
    ];
    let mut changes = Vec::new();
    for (name, set) in wanted {
        let (was, ptype) = params::read_one(hub, o.sysid, &name)?;
        if !same(was, set) {
            changes.push(PassthroughChange { name, was, set, ptype });
        }
    }
    changes.push(PassthroughChange {
        name: PASS2.into(),
        was: -1.0,
        set: f64::from(o.port),
        ptype: pass2_type,
    });
    keep(&changes)?;

    let run = || -> Result<(), String> {
        for c in changes.iter().filter(|c| c.name != PASS2) {
            write(hub, link, o.sysid, c, c.set)?;
        }
        if hub.is_armed(o.sysid) {
            return Err("The vehicle was armed meanwhile.".into());
        }
        enable(hub, o, pass2_type)
    };
    run().map_err(|why| {
        let r = restore(hub, link, o.sysid, &changes);
        let kept = keep(&r.left);
        if r.left.is_empty() {
            format!("{why} Passthrough didn't start; every setting is as it was.")
        } else {
            let lost = kept.err().map(|e| format!(" (couldn't be noted for later: {e})")).unwrap_or_default();
            format!("{why} Passthrough didn't start, and these may still be changed: {}{lost}.", describe(&r.left))
        }
    })
}

/// Set one and make sure the vehicle has it.
fn write(hub: &Hub, link: u64, sysid: u8, c: &PassthroughChange, value: f64) -> Result<(), String> {
    let got = params::set(hub, link, sysid, None, &c.name, value, c.ptype)?;
    if !same(got, value) {
        return Err(format!("The autopilot kept {} at {got} instead of {value}.", c.name));
    }
    Ok(())
}

/// Set SERIAL_PASS2 and see passthrough start.
fn enable(hub: &Hub, o: &PassthroughOptions, ptype: u8) -> Result<(), String> {
    let sysid = u32::from(o.sysid);
    let echo =
        hub.subscribe(move |h: &MavHeader, m: &MavMessage| h.system_id == sysid && matches!(m, MavMessage::PARAM_VALUE(p) if id_str(&p.param_id) == PASS2));
    let said = hub.subscribe(move |h: &MavHeader, m: &MavMessage| {
        h.system_id == sysid && matches!(m, MavMessage::STATUSTEXT(s) if s.text.to_str().unwrap_or("").starts_with("Passthru enabled"))
    });
    let any = hub.subscribe(move |h: &MavHeader, _: &MavMessage| h.system_id == sysid);
    let sent = Instant::now();
    let port = f64::from(o.port);
    // Twice at most, both before the ports are taken: later it would go to the device.
    let mut answer = None;
    for _ in 0..2 {
        params::set_blind(hub, o.sysid, PASS2, port, ptype)?;
        answer = echo.recv_timeout(Duration::from_millis(400));
        if answer.is_some() {
            break;
        }
    }
    if let Some((_, MavMessage::PARAM_VALUE(p))) = &answer
        && !same(f64::from(p.param_value), port)
    {
        return Err(format!("The autopilot kept {PASS2} at {} instead of {port}.", p.param_value));
    }
    if o.second_usb.is_some() {
        return match said.recv_timeout(Duration::from_secs(3)) {
            Some(_) => Ok(()),
            None => Err("The autopilot didn't say that passthrough is on.".into()),
        };
    }
    // MCS's own port: it goes silent. Still MAVLink means MCS is connected on another one.
    std::thread::sleep(TAKEN_AFTER.saturating_sub(sent.elapsed()));
    while any.recv_timeout(Duration::ZERO).is_some() {}
    if heard_within(&any, SILENCE) {
        return Err("The connection still carries MAVLink, so MCS isn't connected on the autopilot's main USB port (SERIAL0).".into());
    }
    Ok(())
}

fn heard_within(sub: &Subscription, time: Duration) -> bool {
    sub.recv_timeout(time).is_some()
}

/// The changes the vehicle still has: those whose parameter is at the value MCS set. One it doesn't
/// answer for counts. Changed since by the user, or another vehicle's: not among them.
pub fn still_changed(hub: &Hub, sysid: u8, changes: &[PassthroughChange]) -> Vec<PassthroughChange> {
    changes
        .iter()
        .filter(|c| params::read_one(hub, sysid, &c.name).map_or(true, |(v, _)| same(v, c.set)))
        .cloned()
        .collect()
}

/// Put back what the vehicle still has of `changes`, on link `link`. The port's baud rate first:
/// passthrough still running (second USB port), SERIAL_PASS2 = -1 then ends it and the autopilot
/// sets the port back to that rate itself.
pub fn restore(hub: &Hub, link: u64, sysid: u8, changes: &[PassthroughChange]) -> Restored {
    if hub.is_armed(sysid) {
        return Restored {
            left: changes.to_vec(),
            error: Some("The vehicle is armed: disarm it first.".into()),
            reboot: false,
        };
    }
    let mut todo = still_changed(hub, sysid, changes);
    let order = |c: &PassthroughChange| match c.name.as_str() {
        PASS2 => 1,
        PASS1 | TIMEOUT => 2,
        _ => 0, // SERIALn_BAUD
    };
    todo.sort_by_key(order);
    let running = todo.iter().any(|c| c.name == PASS2);
    let mut r = Restored::default();
    for c in todo {
        // The link gone: don't wait for each of the others to time out.
        let done = if hub.link_id() == link {
            write(hub, link, sysid, &c, c.was)
        } else {
            Err("the connection closed".into())
        };
        match done {
            Ok(()) => r.reboot |= c.name.ends_with("_BAUD") && !running,
            Err(e) => {
                r.error.get_or_insert(e);
                r.left.push(c);
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb(name: &str, serial: Option<&str>, interface: Option<u8>) -> (String, serialport::UsbPortInfo) {
        let info = serialport::UsbPortInfo {
            vid: 0x1209,
            pid: 0x5740,
            serial_number: serial.map(Into::into),
            manufacturer: None,
            product: None,
            interface,
        };
        (name.into(), info)
    }

    #[test]
    fn the_second_usb_port_is_the_same_boards_other_one() {
        let ports = [
            usb("COM7", Some("A1"), Some(0)),
            usb("COM8", Some("A1"), Some(2)),
            usb("COM9", Some("B2"), Some(2)),
        ];
        assert_eq!(second_of("com7", &ports).as_deref(), Some("COM8"));
        assert_eq!(second_of("COM8", &ports), None, "MCS on the second one: the first isn't it");
        assert_eq!(second_of("COM9", &ports), None);
        assert_eq!(second_of("COM1", &ports), None);
        // Nothing to tell boards of one kind apart by.
        assert_eq!(second_of("COM7", &[usb("COM7", None, Some(0)), usb("COM8", None, Some(2))]), None);
    }

    #[test]
    fn only_a_serial_link_reaches_the_autopilots_usb() {
        assert!(autopilot_usb(None).is_err());
        assert!(
            autopilot_usb(Some(&LinkConfig::TcpOut {
                host: "127.0.0.1".into(),
                port: 5760
            }))
            .is_err()
        );
        assert!(is_adapter(0x0403) && is_adapter(0x10C4) && !is_adapter(0x1209));
    }
}
