//! Finding the bootloader's serial port. A board starts its bootloader for a few seconds when it
//! is plugged in or reset, and stays in it after an update that did not finish or after
//! MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN with param1 = 3. Its USB port often has a different name
//! (and USB id) than the running firmware's.
//!
//! Only two kinds of port are ever probed: the one the user named, or one that appears after the
//! wait begins (including one that goes away and comes back, as the autopilot's own port does when
//! it restarts into its bootloader). Ports that were already there, such as a telemetry radio or a
//! GPS, are never sent a byte. A probe is a GET_SYNC (two bytes); a port that does not answer it
//! is probed at most [`PROBES`] times until it goes away and comes back.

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

/// Serial ports present now, by name.
pub fn port_names() -> Vec<String> {
    serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name).collect()
}

/// Where to look.
#[derive(Debug, Clone)]
pub enum Where {
    /// This port only (a board already in its bootloader, e.g. after an update that failed).
    Port(String),
    /// The first port that appears and answers as a bootloader. `ignore`: the ports present
    /// before the wait began (leave out the autopilot's own port when restarting it into its
    /// bootloader: it comes back as the bootloader).
    NewPort { ignore: HashSet<String> },
}

/// Opens `name` and checks a bootloader answers there.
pub fn probe(name: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    let mut port = bootloader::open(name)?;
    Bootloader::new(&mut port).sync_within(PROBE_TIMEOUT).map_err(|e| format!("{name}: {e}"))?;
    Ok(port)
}

/// Waits up to `timeout` for a bootloader. `on_probe` is told each port name as it is probed.
pub fn wait_for_bootloader(
    place: &Where,
    timeout: Duration,
    cancel: &AtomicBool,
    on_probe: &mut dyn FnMut(&str),
) -> Result<(String, Box<dyn serialport::SerialPort>), String> {
    wait_with(place, timeout, cancel, &mut port_names, &mut |name| {
        on_probe(name);
        probe(name)
    })
}

/// [`wait_for_bootloader`] with the port list and the probe given (tests).
pub fn wait_with<P>(
    place: &Where,
    timeout: Duration,
    cancel: &AtomicBool,
    list: &mut dyn FnMut() -> Vec<String>,
    probe: &mut dyn FnMut(&str) -> Result<P, String>,
) -> Result<(String, P), String> {
    let deadline = Instant::now() + timeout;
    let mut ignore = match place {
        Where::NewPort { ignore } => ignore.clone(),
        Where::Port(_) => HashSet::new(),
    };
    let mut tries: HashMap<String, u32> = HashMap::new();
    let mut last_error = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let present: HashSet<String> = list().into_iter().collect();
        // A port that went away counts as new when it comes back.
        ignore.retain(|p| present.contains(p));
        tries.retain(|p, _| present.contains(p));
        let candidates: Vec<String> = match place {
            Where::Port(name) => present.contains(name).then(|| name.clone()).into_iter().collect(),
            Where::NewPort { .. } => {
                let mut c: Vec<String> = present.iter().filter(|p| !ignore.contains(*p)).cloned().collect();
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
        if Instant::now() >= deadline {
            let what = match place {
                Where::Port(name) if !present.contains(name) => format!("{name} is not there"),
                Where::Port(name) => format!("no bootloader answered on {name}"),
                Where::NewPort { .. } => "no board's bootloader appeared".into(),
            };
            return Err(match last_error {
                Some(e) => format!("{what} (last try: {e})"),
                None => what,
            });
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_string()).collect()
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
                timeline[t].iter().map(|s| s.to_string()).collect()
            },
            &mut |name| {
                probed.borrow_mut().push(name.to_string());
                Ok::<_, String>(())
            },
        );
        assert_eq!(r.unwrap().0, "COM5");
        assert_eq!(*probed.borrow(), vec!["COM5"], "COM3 is never touched; COM5 only after it came back");
    }

    #[test]
    fn a_new_port_that_is_not_a_bootloader_is_left_alone() {
        let probes = RefCell::new(0);
        let r = wait_with(
            &Where::NewPort { ignore: HashSet::new() },
            Duration::from_millis(600),
            &AtomicBool::new(false),
            &mut || vec!["COM7".to_string()],
            &mut |_| {
                *probes.borrow_mut() += 1;
                Err::<(), _>("no answer".to_string())
            },
        );
        assert!(r.unwrap_err().contains("no board's bootloader appeared"));
        assert_eq!(*probes.borrow(), PROBES);
    }

    #[test]
    fn named_port_and_cancel() {
        let r = wait_with(&Where::Port("COM9".into()), Duration::ZERO, &AtomicBool::new(false), &mut Vec::new, &mut |_| {
            Ok::<_, String>(())
        });
        assert!(r.unwrap_err().contains("COM9 is not there"));
        let r = wait_with(
            &Where::Port("COM9".into()),
            Duration::from_secs(5),
            &AtomicBool::new(true),
            &mut || vec!["COM9".into()],
            &mut |_| Ok::<_, String>(()),
        );
        assert_eq!(r.unwrap_err(), "Cancelled");
    }
}
