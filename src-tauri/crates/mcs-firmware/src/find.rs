//! Finding the bootloader's serial port. A board stays in its bootloader after
//! MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN with param1 = 3, after an update that did not finish, or with
//! no firmware; with good firmware it leaves it at once on power-up (ArduPilot's AP_Bootloader.cpp),
//! so plugging in a working board shows only the firmware's ports. Its bootloader's USB port often
//! has a different name (and USB id) than the running firmware's.
//!
//! Probed (sent a GET_SYNC, two bytes): the port the user named; a port that appears after the wait
//! begins (including one that goes away and comes back, as the autopilot's own port does when it
//! restarts into its bootloader); and a port whose USB device names itself a bootloader (ArduPilot's
//! USB product string ends in "-BL", e.g. `USB_STRING_PRODUCT "CubeOrange+-BL"` in
//! libraries/AP_HAL_ChibiOS/hwdef/CubeOrangePlus/hwdef-bl.dat). A port that does not answer is
//! probed at most [`PROBES`] times until it goes away and comes back.
//!
//! Every other port that was already there (a telemetry radio, a GPS, a running autopilot) is never
//! probed. The caller may listen on each once (`restart`, which the app uses to restart a running
//! autopilot into its bootloader), and on a new port once its probes went unanswered (a running
//! autopilot plugged in after the wait began); at most one is restarted per wait.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::bootloader::{self, Bootloader};

/// How often the port list is read.
const POLL: Duration = Duration::from_millis(100);
/// A probe's wait for the answer: short, the bootloader answers at once.
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
/// Probes of one port per appearance. A port that just appeared may not open or answer at once.
pub const PROBES: u32 = 3;
/// After an autopilot was restarted on a port, the port is left alone this long (it is still the
/// firmware's until the board drops off USB), unless it goes away first.
const RESTARTING: Duration = Duration::from_secs(3);

/// USB vendor ids of USB-serial bridge chips (FTDI, Silicon Labs, Prolific, WCH): telemetry radios
/// and other adapters use them; flight controllers' own USB ports do not.
const USB_SERIAL_BRIDGES: [u16; 4] = [0x0403, 0x10C4, 0x067B, 0x1A86];

/// A serial port present now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    /// The USB vendor id, for a USB port.
    pub vid: Option<u16>,
    /// The USB device's own product name (on Windows the bus-reported one, not the driver's name).
    pub usb_product: Option<String>,
}

impl Port {
    /// Its USB device names itself an ArduPilot bootloader ("<board>-BL").
    pub fn names_a_bootloader(&self) -> bool {
        self.usb_product.as_deref().is_some_and(|p| p.trim_end().ends_with("-BL"))
    }

    /// A USB-serial adapter (a telemetry radio's, most likely), not a flight controller's own port.
    pub fn behind_usb_serial_bridge(&self) -> bool {
        self.vid.is_some_and(|v| USB_SERIAL_BRIDGES.contains(&v))
    }
}

/// Serial ports present now. An error is not "no ports": taken as that, every port already there
/// would look like one that just appeared, and be probed.
pub fn ports() -> Result<Vec<Port>, String> {
    let list = serialport::available_ports().map_err(|e| format!("could not list the serial ports: {e}"))?;
    #[cfg(windows)]
    let products = windows::usb_products();
    Ok(list
        .into_iter()
        .map(|p| {
            let (vid, product) = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => (Some(u.vid), u.product),
                _ => (None, None),
            };
            // Windows: serialport's product is the driver's friendly name ("Cube Orange
            // Bootloader (COM5)"); the device's own name is read here.
            #[cfg(windows)]
            let product = {
                drop(product);
                products.get(&p.port_name).cloned()
            };
            Port {
                name: p.port_name,
                vid,
                usb_product: product,
            }
        })
        .collect())
}

/// The names of the serial ports present now ([`ports`]).
pub fn port_names() -> Result<Vec<String>, String> {
    Ok(ports()?.into_iter().map(|p| p.name).collect())
}

/// Where to look.
#[derive(Debug, Clone)]
pub enum Where {
    /// This port only (a board already in its bootloader, e.g. after an update that failed).
    Port(String),
    /// The first port that appears, or names itself a bootloader, and answers as one. `ignore`:
    /// the ports present before the wait began (leave out the autopilot's own port when restarting
    /// it into its bootloader: it comes back as the bootloader).
    NewPort { ignore: HashSet<String> },
}

/// Opens `name` and checks a bootloader answers there.
pub fn probe(name: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    let mut port = bootloader::open(name)?;
    Bootloader::new(&mut port).sync_within(PROBE_TIMEOUT).map_err(|e| format!("{name}: {e}"))?;
    Ok(port)
}

/// Waits up to `timeout` for a bootloader. `on_probe` is told each port name as it is probed.
/// `restart` (with [`Where::NewPort`]): called once per appearance for each port that was already
/// there and is not probed, and for each new port after its [`PROBES`] went unanswered; true when
/// it restarted an autopilot there into its bootloader, after which no other port is offered to it.
pub fn wait_for_bootloader(
    place: &Where,
    timeout: Duration,
    cancel: &AtomicBool,
    on_probe: &mut dyn FnMut(&str),
    restart: &mut dyn FnMut(&Port) -> bool,
) -> Result<(String, Box<dyn serialport::SerialPort>), String> {
    wait_with(
        place,
        timeout,
        cancel,
        &mut ports,
        &mut |name| {
            on_probe(name);
            probe(name)
        },
        restart,
    )
}

/// [`wait_for_bootloader`] with the port list and the probe given (tests). A list that can't be
/// read is tried again: what was there before stays known.
pub fn wait_with<P>(
    place: &Where,
    timeout: Duration,
    cancel: &AtomicBool,
    list: &mut dyn FnMut() -> Result<Vec<Port>, String>,
    probe: &mut dyn FnMut(&str) -> Result<P, String>,
    restart: &mut dyn FnMut(&Port) -> bool,
) -> Result<(String, P), String> {
    // Compared with the time elapsed: a deadline could overflow (mcs-flash --wait takes any number).
    let start = Instant::now();
    let mut ignore = match place {
        Where::NewPort { ignore } => ignore.clone(),
        Where::Port(_) => HashSet::new(),
    };
    let mut tries: HashMap<String, u32> = HashMap::new();
    // Ports listened to (once per appearance), and the one restarted, with when.
    let mut listened: HashSet<String> = HashSet::new();
    let mut restarted: Option<(String, Instant)> = None;
    let mut last_error = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let present: HashMap<String, Port> = match list() {
            Ok(ports) => ports.into_iter().map(|p| (p.name.clone(), p)).collect(),
            Err(e) if start.elapsed() >= timeout => return Err(e),
            Err(_) => {
                std::thread::sleep(POLL);
                continue;
            }
        };
        // A port that went away counts as new when it comes back.
        ignore.retain(|p| present.contains_key(p));
        tries.retain(|p, _| present.contains_key(p));
        listened.retain(|p| present.contains_key(p));
        // The restarted port, while it is still the firmware's.
        let settling = restarted
            .as_ref()
            .filter(|(p, at)| present.contains_key(p) && at.elapsed() < RESTARTING)
            .map(|(p, _)| p.clone());
        let candidates: Vec<String> = match place {
            Where::Port(name) => present.contains_key(name).then(|| name.clone()).into_iter().collect(),
            Where::NewPort { .. } => {
                let mut c: Vec<String> = present
                    .values()
                    .filter(|p| (!ignore.contains(&p.name) || p.names_a_bootloader()) && settling.as_ref() != Some(&p.name))
                    .map(|p| p.name.clone())
                    .collect();
                c.sort();
                c
            }
        };
        for name in candidates {
            let n = tries.entry(name.clone()).or_insert(0);
            // The named port is retried until the deadline; a new one a few times.
            if matches!(place, Where::NewPort { .. }) && *n >= PROBES {
                continue;
            }
            *n += 1;
            match probe(&name) {
                Ok(p) => return Ok((name, p)),
                Err(e) => last_error = Some(e),
            }
        }
        if matches!(place, Where::NewPort { .. }) && restarted.is_none() {
            let mut old: Vec<&Port> = present
                .values()
                // Already there, or new and not a bootloader (its probes are used up): a running
                // autopilot plugged in after the wait began.
                .filter(|p| {
                    let unanswered = tries.get(&p.name).is_some_and(|n| *n >= PROBES);
                    (ignore.contains(&p.name) || unanswered) && !p.names_a_bootloader() && !listened.contains(&p.name)
                })
                .collect();
            old.sort_by(|a, b| a.name.cmp(&b.name));
            for p in old {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                listened.insert(p.name.clone());
                if restart(p) {
                    // Its bootloader may come back under the same name: then it is probed.
                    ignore.remove(&p.name);
                    tries.remove(&p.name);
                    restarted = Some((p.name.clone(), Instant::now()));
                    break;
                }
            }
        }
        if start.elapsed() >= timeout {
            let what = match (place, &restarted) {
                (Where::Port(name), _) if !present.contains_key(name) => format!("{name} is not there"),
                (Where::Port(name), _) => format!("no bootloader answered on {name}"),
                (Where::NewPort { .. }, Some((name, _))) => {
                    format!("the autopilot on {name} was told to restart into its bootloader, but no bootloader appeared")
                }
                (Where::NewPort { .. }, None) => "no board's bootloader appeared".into(),
            };
            return Err(match last_error {
                Some(e) => format!("{what} (last try: {e})"),
                None => what,
            });
        }
        std::thread::sleep(POLL);
    }
}

/// The USB devices' own product names (DEVPKEY_Device_BusReportedDeviceDesc) of the serial ports
/// present, by port name. Ports with none are left out.
#[cfg(windows)]
mod windows {
    use std::collections::HashMap;

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        DICS_FLAG_GLOBAL, DIGCF_PRESENT, DIREG_DEV, GUID_DEVCLASS_PORTS, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiGetClassDevsW, SetupDiGetDevicePropertyW, SetupDiOpenDevRegKey,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPROP_TYPE_STRING, DEVPROPTYPE};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Registry::{KEY_READ, REG_SZ, RegCloseKey, RegQueryValueExW};

    fn text(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    }

    pub fn usb_products() -> HashMap<String, String> {
        let mut out = HashMap::new();
        // SAFETY: SetupAPI and registry calls with buffers whose sizes are passed alongside them;
        // the device list is destroyed and each key closed before returning.
        unsafe {
            let set = SetupDiGetClassDevsW(&GUID_DEVCLASS_PORTS, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT);
            if set as isize == INVALID_HANDLE_VALUE as isize {
                return out;
            }
            for i in 0.. {
                let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(set, i, &mut info) == 0 {
                    break;
                }
                let key = SetupDiOpenDevRegKey(set, &info, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_READ);
                if key as isize == INVALID_HANDLE_VALUE as isize {
                    continue;
                }
                let mut name = [0u16; 64];
                let mut len = (name.len() * 2) as u32;
                let mut kind = 0u32;
                let value: Vec<u16> = "PortName\0".encode_utf16().collect();
                let r = RegQueryValueExW(key, value.as_ptr(), std::ptr::null(), &mut kind, name.as_mut_ptr().cast(), &mut len);
                RegCloseKey(key);
                if r != 0 || kind != REG_SZ {
                    continue;
                }
                let mut desc = [0u16; 256];
                let mut prop: DEVPROPTYPE = 0;
                let ok = SetupDiGetDevicePropertyW(
                    set,
                    &info,
                    &DEVPKEY_Device_BusReportedDeviceDesc,
                    &mut prop,
                    desc.as_mut_ptr().cast(),
                    (desc.len() * 2) as u32,
                    std::ptr::null_mut(),
                    0,
                );
                if ok != 0 && prop == DEVPROP_TYPE_STRING {
                    out.insert(text(&name), text(&desc));
                }
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    fn port(name: &str) -> Port {
        Port {
            name: name.into(),
            ..Port::default()
        }
    }

    fn ports(names: &[&str]) -> Vec<Port> {
        names.iter().map(|n| port(n)).collect()
    }

    fn no_restart(_: &Port) -> bool {
        false
    }

    #[test]
    fn never_probes_ports_that_were_already_there() {
        // COM3 (a radio) was there; COM5 (the autopilot) restarts as its bootloader.
        let timeline = [vec!["COM3", "COM5"], vec!["COM3"], vec!["COM3", "COM5"]];
        let tick = RefCell::new(0usize);
        let probed = RefCell::new(Vec::new());
        let place = Where::NewPort {
            ignore: set(&["COM3", "COM5"]),
        };
        let r = wait_with(
            &place,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            &mut || {
                let t = (*tick.borrow()).min(timeline.len() - 1);
                *tick.borrow_mut() += 1;
                Ok(ports(&timeline[t]))
            },
            &mut |name| {
                probed.borrow_mut().push(name.to_string());
                Ok::<_, String>(())
            },
            &mut no_restart,
        );
        assert_eq!(r.unwrap().0, "COM5");
        assert_eq!(*probed.borrow(), vec!["COM5"], "COM3 is never touched; COM5 only after it came back");
    }

    #[test]
    fn a_port_that_names_itself_a_bootloader_is_probed_though_it_was_there() {
        let bl = Port {
            name: "COM7".into(),
            vid: Some(0x2DAE),
            usb_product: Some("CubeOrange+-BL".into()),
        };
        let probed = RefCell::new(Vec::new());
        let r = wait_with(
            &Where::NewPort {
                ignore: set(&["COM3", "COM7"]),
            },
            Duration::from_secs(5),
            &AtomicBool::new(false),
            &mut || Ok(vec![port("COM3"), bl.clone()]),
            &mut |name| {
                probed.borrow_mut().push(name.to_string());
                Ok::<_, String>(())
            },
            &mut no_restart,
        );
        assert_eq!(r.unwrap().0, "COM7");
        assert_eq!(*probed.borrow(), ["COM7"]);
        assert!(!port("COM3").names_a_bootloader());
        assert!(
            !Port {
                usb_product: Some("CubeOrange+".into()),
                ..port("COM11")
            }
            .names_a_bootloader()
        );
    }

    #[test]
    fn a_running_autopilot_is_restarted_once_and_its_bootloader_found() {
        // COM3 (pedals), COM11 (the autopilot's MAVLink), COM12 (its SLCAN) were there. After the
        // restart COM11 and COM12 go away and the bootloader comes as COM20.
        let tick = RefCell::new(0usize);
        let restarted_at = RefCell::new(None::<usize>);
        let offered = RefCell::new(Vec::new());
        let probed = RefCell::new(Vec::new());
        let r = wait_with(
            &Where::NewPort {
                ignore: set(&["COM3", "COM11", "COM12"]),
            },
            Duration::from_secs(10),
            &AtomicBool::new(false),
            &mut || {
                *tick.borrow_mut() += 1;
                let t = *tick.borrow();
                Ok(match *restarted_at.borrow() {
                    Some(at) if t > at + 2 => ports(&["COM3", "COM20"]),
                    Some(at) if t > at => ports(&["COM3"]),
                    _ => ports(&["COM3", "COM11", "COM12"]),
                })
            },
            &mut |name| {
                probed.borrow_mut().push(name.to_string());
                Ok::<_, String>(())
            },
            &mut |p| {
                offered.borrow_mut().push(p.name.clone());
                let hit = p.name == "COM11";
                if hit {
                    *restarted_at.borrow_mut() = Some(*tick.borrow());
                }
                hit
            },
        );
        assert_eq!(r.unwrap().0, "COM20");
        assert_eq!(*offered.borrow(), ["COM11"], "by name (COM11 first); none listened to after the restart");
        assert_eq!(*probed.borrow(), ["COM20"], "the pedals and the firmware's ports are never probed");
    }

    #[test]
    fn each_old_port_is_listened_to_once_per_appearance() {
        let offered = RefCell::new(Vec::new());
        let r = wait_with(
            &Where::NewPort {
                ignore: set(&["COM3", "COM4"]),
            },
            Duration::from_millis(500),
            &AtomicBool::new(false),
            &mut || Ok(ports(&["COM3", "COM4"])),
            &mut |name| -> Result<(), String> { panic!("{name} was there before: never probed") },
            &mut |p| {
                offered.borrow_mut().push(p.name.clone());
                false
            },
        );
        assert!(r.unwrap_err().contains("no board's bootloader appeared"));
        assert_eq!(*offered.borrow(), ["COM3", "COM4"]);
    }

    #[test]
    fn a_restart_with_no_bootloader_says_so() {
        let r = wait_with(
            &Where::NewPort { ignore: set(&["COM14"]) },
            Duration::from_millis(300),
            &AtomicBool::new(false),
            &mut || Ok(ports(&["COM14"])),
            &mut |_| Err::<(), _>("no answer".to_string()),
            &mut |_| true,
        );
        assert!(r.unwrap_err().contains("the autopilot on COM14 was told to restart"));
    }

    #[test]
    fn radios_are_behind_usb_serial_bridges() {
        let with = |vid| Port {
            vid: Some(vid),
            ..port("COM1")
        };
        assert!(with(0x0403).behind_usb_serial_bridge(), "FTDI (SiK, RFD900)");
        assert!(with(0x10C4).behind_usb_serial_bridge(), "Silicon Labs");
        assert!(!with(0x2DAE).behind_usb_serial_bridge(), "CubePilot");
        assert!(!with(0x1209).behind_usb_serial_bridge(), "ArduPilot's pid.codes id");
        assert!(!port("COM1").behind_usb_serial_bridge());
    }

    #[test]
    fn a_new_port_that_is_not_a_bootloader_is_left_alone() {
        let probes = RefCell::new(0);
        let r = wait_with(
            &Where::NewPort { ignore: HashSet::new() },
            Duration::from_millis(600),
            &AtomicBool::new(false),
            &mut || Ok(ports(&["COM7"])),
            &mut |_| {
                *probes.borrow_mut() += 1;
                Err::<(), _>("no answer".to_string())
            },
            &mut no_restart,
        );
        assert!(r.unwrap_err().contains("no board's bootloader appeared"));
        assert_eq!(*probes.borrow(), PROBES);
    }

    #[test]
    fn a_running_autopilot_plugged_in_after_the_wait_began_is_restarted() {
        // COM3 was there. COM11 (a running autopilot) appears; it does not answer a probe, so it
        // is listened to, restarted, and its bootloader comes back as COM20.
        let tick = RefCell::new(0usize);
        let restarted_at = RefCell::new(None::<usize>);
        let offered = RefCell::new(Vec::new());
        let probed = RefCell::new(Vec::new());
        let r = wait_with(
            &Where::NewPort { ignore: set(&["COM3"]) },
            Duration::from_secs(10),
            &AtomicBool::new(false),
            &mut || {
                *tick.borrow_mut() += 1;
                let t = *tick.borrow();
                Ok(match *restarted_at.borrow() {
                    Some(at) if t > at + 2 => ports(&["COM3", "COM20"]),
                    Some(at) if t > at => ports(&["COM3"]),
                    _ if t > 2 => ports(&["COM3", "COM11"]),
                    _ => ports(&["COM3"]),
                })
            },
            &mut |name| {
                probed.borrow_mut().push(name.to_string());
                if name == "COM20" { Ok(()) } else { Err("no answer".to_string()) }
            },
            &mut |p| {
                offered.borrow_mut().push(p.name.clone());
                let hit = p.name == "COM11";
                if hit {
                    *restarted_at.borrow_mut() = Some(*tick.borrow());
                }
                hit
            },
        );
        assert_eq!(r.unwrap().0, "COM20");
        // COM3 is offered first (it was there); COM11 once its probes went unanswered.
        assert_eq!(*offered.borrow(), ["COM3", "COM11"]);
        let com11 = probed.borrow().iter().filter(|n| *n == "COM11").count();
        assert_eq!(com11 as u32, PROBES);
    }

    #[test]
    fn named_port_and_cancel() {
        let r = wait_with(
            &Where::Port("COM9".into()),
            Duration::ZERO,
            &AtomicBool::new(false),
            &mut || Ok(Vec::new()),
            &mut |_| Ok::<_, String>(()),
            &mut no_restart,
        );
        assert!(r.unwrap_err().contains("COM9 is not there"));
        let r = wait_with(
            &Where::Port("COM9".into()),
            Duration::from_secs(5),
            &AtomicBool::new(true),
            &mut || Ok(ports(&["COM9"])),
            &mut |_| Ok::<_, String>(()),
            &mut no_restart,
        );
        assert_eq!(r.unwrap_err(), "Cancelled");
        // The longest wait there is: no overflow.
        let r = wait_with(
            &Where::Port("COM9".into()),
            Duration::MAX,
            &AtomicBool::new(false),
            &mut || Ok(ports(&["COM9"])),
            &mut |_| Ok::<_, String>(()),
            &mut |_| panic!("a named port: nothing else is listened to"),
        );
        assert_eq!(r.unwrap().0, "COM9");
    }

    #[test]
    fn a_list_that_fails_once_does_not_make_old_ports_new() {
        let tick = RefCell::new(0);
        let place = Where::NewPort { ignore: set(&["COM3"]) };
        let r = wait_with(
            &place,
            Duration::from_millis(400),
            &AtomicBool::new(false),
            &mut || {
                *tick.borrow_mut() += 1;
                if *tick.borrow() == 1 { Err("no list".into()) } else { Ok(ports(&["COM3"])) }
            },
            &mut |name| -> Result<(), String> { panic!("{name} was there before: never probed") },
            &mut no_restart,
        );
        assert!(r.unwrap_err().contains("no board's bootloader appeared"));
        // Never readable: says so, not that no board came.
        let r = wait_with(
            &place,
            Duration::ZERO,
            &AtomicBool::new(false),
            &mut || Err("no list".into()),
            &mut |_| Ok::<_, String>(()),
            &mut no_restart,
        );
        assert_eq!(r.unwrap_err(), "no list");
    }
}
