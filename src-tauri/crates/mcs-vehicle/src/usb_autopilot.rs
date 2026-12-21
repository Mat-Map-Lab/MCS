//! Restarting an autopilot that is plugged in over USB, but not connected, into its bootloader, so
//! VEHICLE > Install Firmware can find a board without being told its port.
//!
//! An ArduPilot board with good firmware leaves its bootloader at once on power-up (AP_Bootloader.cpp:
//! `try_boot = true` when the timeout is the default, before USB starts), so plugging it in shows
//! only the firmware's ports (MAVLink, SLCAN). The way in is the one a connected vehicle gets:
//! MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN with param1 = 3, "reboot autopilot and keep it in the
//! bootloader until upgraded" (https://mavlink.io/en/messages/common.html#MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN).
//!
//! The port is only listened to until a HEARTBEAT from an autopilot (component 1, autopilot not
//! MAV_AUTOPILOT_INVALID) is heard: nothing is sent to a port that does not show it is one. An armed
//! autopilot is left alone. Which ports may be tried at all (not a telemetry radio's) is the
//! caller's choice (`mcs_firmware::find::Port::behind_usb_serial_bridge`).

use std::cell::Cell;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mavlink::{MavHeader, MavlinkReader, MavlinkVersion};

use crate::link::{GCS_COMPID, gcs_sysid};

/// MAV_COMP_ID_AUTOPILOT1.
const AUTOPILOT_COMPID: u8 = 1;
/// How long the restart's answer is waited for: the autopilot may restart before it answers.
const ANSWER: Duration = Duration::from_millis(1500);

/// What listening on a port found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// No autopilot's heartbeat (nothing was sent).
    NoAutopilot,
    /// An armed autopilot: nothing was sent.
    Armed { sysid: u8 },
    /// Told to restart into its bootloader; `answer` is its COMMAND_ACK, None when it restarted
    /// without one.
    Restarted { sysid: u8, answer: Option<apm::MavResult> },
    /// It refused the restart.
    Refused { sysid: u8, answer: apm::MavResult },
}

/// A reader that stops at a deadline, or once `cancel` is set: every read after then is a timeout.
/// One `read_any_message` keeps reading while it looks for a frame, so a device that never stops
/// sending bytes that are not MAVLink (a GPS) would otherwise keep it past any deadline.
struct Until<'a, R> {
    inner: R,
    deadline: &'a Cell<Instant>,
    cancel: &'a AtomicBool,
}

impl<R: Read> Read for Until<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) || Instant::now() >= self.deadline.get() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.inner.read(buf)
    }
}

/// Opens serial port `name` and restarts the autopilot there into its bootloader, if one is heard
/// within `listen` ([`restart_if_autopilot`]).
pub fn restart_into_bootloader(name: &str, listen: Duration, cancel: &AtomicBool) -> Result<Found, String> {
    // Native USB ports ignore the baud rate; a short timeout keeps the deadline.
    let port = serialport::new(name, 115_200)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| format!("{name}: {e}"))?;
    let mut writer = port.try_clone().map_err(|e| format!("{name}: {e}"))?;
    restart_if_autopilot(port, &mut writer, listen, cancel)
}

/// [`restart_into_bootloader`] on any stream (tests). Reads until an autopilot's heartbeat or
/// `listen` has passed, writing nothing until then. Cancelled before a heartbeat: [`Found::NoAutopilot`];
/// after the restart was sent, the answer is no longer waited for.
pub fn restart_if_autopilot(reader: impl Read, writer: &mut impl Write, listen: Duration, cancel: &AtomicBool) -> Result<Found, String> {
    let start = Instant::now();
    let deadline = Cell::new(start + listen);
    let mut reader = MavlinkReader::new(Until {
        inner: reader,
        deadline: &deadline,
        cancel,
    });
    let (header, armed) = loop {
        if cancel.load(Ordering::Relaxed) || start.elapsed() >= listen {
            return Ok(Found::NoAutopilot);
        }
        match reader.read_any_message::<MavMessage>() {
            Ok((h, MavMessage::HEARTBEAT(hb))) if h.component_id == AUTOPILOT_COMPID && hb.autopilot != apm::MavAutopilot::MAV_AUTOPILOT_INVALID => {
                let armed = hb.base_mode.contains(apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED);
                break (h, armed);
            }
            Ok(_) | Err(mavlink::error::MessageReadError::Parse(_)) => {}
            Err(mavlink::error::MessageReadError::Io(e)) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {}
            Err(mavlink::error::MessageReadError::Io(e)) => return Err(e.to_string()),
        }
    };
    let sysid = header.system_id as u8;
    if armed {
        return Ok(Found::Armed { sysid });
    }
    let command = MavMessage::COMMAND_LONG(apm::COMMAND_LONG_DATA {
        target_system: sysid,
        target_component: AUTOPILOT_COMPID,
        command: apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
        confirmation: 0,
        param1: 3.0,
        ..Default::default()
    });
    let ours = MavHeader {
        system_id: gcs_sysid() as u32,
        component_id: GCS_COMPID,
        sequence: 0,
    };
    // MAVLink 2: ArduPilot and PX4 read both on every port.
    mavlink::write_versioned_msg(writer, MavlinkVersion::V2, ours, &command).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    let sent = Instant::now();
    deadline.set(sent + ANSWER);
    while sent.elapsed() < ANSWER && !cancel.load(Ordering::Relaxed) {
        match reader.read_any_message::<MavMessage>() {
            Ok((h, MavMessage::COMMAND_ACK(ack))) if h.system_id as u8 == sysid && ack.command == apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN => {
                log::info!("vehicle {sysid}: COMMAND_ACK MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN {:?}", ack.result);
                return Ok(match ack.result {
                    apm::MavResult::MAV_RESULT_ACCEPTED | apm::MavResult::MAV_RESULT_IN_PROGRESS => Found::Restarted {
                        sysid,
                        answer: Some(ack.result),
                    },
                    answer => Found::Refused { sysid, answer },
                });
            }
            Ok(_) | Err(mavlink::error::MessageReadError::Parse(_)) => {}
            // Timeouts, and the port going away as the board restarts.
            Err(mavlink::error::MessageReadError::Io(_)) => {
                if sent.elapsed() < ANSWER {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
    Ok(Found::Restarted { sysid, answer: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(sysid: u8, compid: u8, msg: &MavMessage) -> Vec<u8> {
        let mut out = Vec::new();
        let h = MavHeader {
            system_id: sysid.into(),
            component_id: compid,
            sequence: 1,
        };
        mavlink::write_versioned_msg(&mut out, MavlinkVersion::V2, h, msg).unwrap();
        out
    }

    fn heartbeat(autopilot: apm::MavAutopilot, armed: bool) -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: 0,
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            autopilot,
            base_mode: if armed {
                apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
            } else {
                apm::MavModeFlag::empty()
            },
            system_status: apm::MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
        })
    }

    fn ack(result: apm::MavResult) -> MavMessage {
        MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
            command: apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN,
            result,
            ..Default::default()
        })
    }

    fn sent(written: &[u8]) -> Vec<MavMessage> {
        let mut r = MavlinkReader::new(written);
        std::iter::from_fn(|| r.read_any_message::<MavMessage>().ok().map(|(_, m)| m)).collect()
    }

    #[test]
    fn a_disarmed_autopilot_is_told_to_stay_in_its_bootloader() {
        let mut input = b"noise".to_vec();
        input.extend(frame(7, AUTOPILOT_COMPID, &heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, false)));
        input.extend(frame(7, AUTOPILOT_COMPID, &ack(apm::MavResult::MAV_RESULT_ACCEPTED)));
        let mut out = Vec::new();
        let found = restart_if_autopilot(&input[..], &mut out, Duration::from_secs(5), &AtomicBool::new(false)).unwrap();
        assert_eq!(
            found,
            Found::Restarted {
                sysid: 7,
                answer: Some(apm::MavResult::MAV_RESULT_ACCEPTED)
            }
        );
        let [MavMessage::COMMAND_LONG(c)] = &sent(&out)[..] else {
            panic!("one command: {out:?}")
        };
        assert_eq!(
            (c.target_system, c.target_component, c.command, c.param1),
            (7, 1, apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN, 3.0)
        );
    }

    #[test]
    fn nothing_is_sent_without_a_disarmed_autopilots_heartbeat() {
        let gcs = frame(255, GCS_COMPID, &heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_INVALID, false));
        let camera = frame(1, 100, &heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, false));
        let armed = frame(1, AUTOPILOT_COMPID, &heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA, true));
        for (input, want) in [
            (Vec::new(), Found::NoAutopilot),
            (b"\x00\x01 not mavlink".to_vec(), Found::NoAutopilot),
            ([gcs.clone(), camera].concat(), Found::NoAutopilot),
            (armed, Found::Armed { sysid: 1 }),
        ] {
            let mut out = Vec::new();
            // An empty stream reads as the end: it stops at the deadline.
            let r = restart_if_autopilot(&input[..], &mut out, Duration::from_millis(200), &AtomicBool::new(false));
            assert_eq!(r.unwrap_or(Found::NoAutopilot), want);
            assert!(out.is_empty(), "nothing written for {want:?}");
        }
    }

    #[test]
    fn a_refusal_is_reported() {
        let mut input = frame(1, AUTOPILOT_COMPID, &heartbeat(apm::MavAutopilot::MAV_AUTOPILOT_PX4, false));
        input.extend(frame(1, AUTOPILOT_COMPID, &ack(apm::MavResult::MAV_RESULT_DENIED)));
        let found = restart_if_autopilot(&input[..], &mut Vec::new(), Duration::from_secs(5), &AtomicBool::new(false)).unwrap();
        assert_eq!(
            found,
            Found::Refused {
                sysid: 1,
                answer: apm::MavResult::MAV_RESULT_DENIED
            }
        );
    }

    /// A device that never stops sending bytes that are not MAVLink (a GPS).
    struct Chatter;
    impl Read for Chatter {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(b'$');
            Ok(buf.len())
        }
    }

    #[test]
    fn endless_bytes_that_are_not_mavlink_stop_at_the_deadline_and_on_cancel() {
        let start = Instant::now();
        let r = restart_if_autopilot(Chatter, &mut Vec::new(), Duration::from_millis(200), &AtomicBool::new(false));
        assert_eq!(r.unwrap(), Found::NoAutopilot);
        assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());

        let start = Instant::now();
        let r = restart_if_autopilot(Chatter, &mut Vec::new(), Duration::from_secs(60), &AtomicBool::new(true));
        assert_eq!(r.unwrap(), Found::NoAutopilot);
        assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());
    }
}
