//! An autopilot's side of serial passthrough (no I/O), as Plane-4.6.3 does it, for
//! tests/passthrough_loopback.rs and ipc_tests: the parameters, "Passthru enabled", the ports
//! taken a second later, and passthrough ending once nothing came in for SERIAL_PASSTIMO.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage, MavModeFlag, MavParamType};

pub struct FakePassthrough {
    pub params: BTreeMap<String, f32>,
    pub armed: bool,
    /// MCS is on a port that passthrough doesn't take (a telemetry radio).
    pub elsewhere: bool,
    /// Answers a write of this parameter with its old value.
    pub refuse: Option<&'static str>,
    /// ArduPilot before 4.7.4: once passthrough timed out, it still sends on the port but reads
    /// nothing there until it restarts (ArduPilot issue 34935).
    pub deaf_after_timeout: bool,
    /// Reading nothing now (see `deaf_after_timeout`).
    deaf: bool,
    /// Bytes that came in while passthrough ran (they go to the device), as message count.
    pub to_device: usize,
    /// One second of the firmware's (shorter in tests: passthrough's timeout only).
    second: Duration,
    on_since: Option<Instant>,
    last_data: Instant,
    last_heartbeat: Option<Instant>,
}

impl FakePassthrough {
    pub fn new(second: Duration) -> Self {
        let params = [
            ("SERIAL1_PROTOCOL", 2.0),
            ("SERIAL1_BAUD", 57.0),
            ("SERIAL2_PROTOCOL", 2.0),
            ("SERIAL2_BAUD", 921.0),
            ("SERIAL7_PROTOCOL", 22.0),
            ("SERIAL_PASS1", 0.0),
            ("SERIAL_PASS2", -1.0),
            ("SERIAL_PASSTIMO", 15.0),
        ];
        Self {
            params: params.into_iter().map(|(n, v)| (n.to_string(), v)).collect(),
            armed: false,
            elsewhere: false,
            refuse: None,
            deaf_after_timeout: false,
            deaf: false,
            to_device: 0,
            second,
            on_since: None,
            last_data: Instant::now(),
            last_heartbeat: None,
        }
    }

    pub fn get(&self, name: &str) -> f32 {
        self.params.get(name).copied().unwrap_or(f32::NAN)
    }

    /// The port MCS is on carries passthrough, not MAVLink.
    pub fn taken(&self) -> bool {
        !self.elsewhere && self.get("SERIAL_PASS1") == 0.0 && self.on_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
    }

    /// The autopilot restarted.
    pub fn restart(&mut self) {
        self.params.insert("SERIAL_PASS2".into(), -1.0);
        self.on_since = None;
        self.deaf = false;
    }

    /// A message from MCS: the answers.
    pub fn handle(&mut self, m: &MavMessage) -> Vec<MavMessage> {
        if self.deaf {
            return vec![];
        }
        if self.taken() {
            self.to_device += 1;
            self.last_data = Instant::now();
            return vec![];
        }
        match m {
            MavMessage::PARAM_REQUEST_READ(r) => self.value(r.param_id.to_str().unwrap_or("")),
            MavMessage::PARAM_SET(s) => {
                let name = s.param_id.to_str().unwrap_or("").to_string();
                if self.params.contains_key(&name) && self.refuse != Some(name.as_str()) {
                    self.params.insert(name.clone(), s.param_value);
                }
                let mut out = self.value(&name);
                if name == "SERIAL_PASS2" {
                    let on = self.get("SERIAL_PASS2") >= 0.0;
                    if on && self.on_since.is_none() {
                        self.on_since = Some(Instant::now());
                        self.last_data = Instant::now();
                        out.push(text("Passthru enabled"));
                    } else if !on && self.on_since.take().is_some() {
                        out.push(text("Passthru disabled"));
                    }
                }
                out
            }
            _ => vec![],
        }
    }

    /// What it sends by itself: a heartbeat every 0.2 s. Call often.
    pub fn tick(&mut self) -> Vec<MavMessage> {
        let timeout = self.get("SERIAL_PASSTIMO");
        if self.on_since.is_some() && timeout > 0.0 && self.last_data.elapsed() > self.second.mul_f32(timeout) {
            self.params.insert("SERIAL_PASS2".into(), -1.0);
            self.on_since = None;
            self.deaf = self.deaf_after_timeout && !self.elsewhere;
        }
        if self.taken() || self.last_heartbeat.is_some_and(|t| t.elapsed() < Duration::from_millis(200)) {
            return vec![];
        }
        self.last_heartbeat = Some(Instant::now());
        let armed = if self.armed {
            MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
        } else {
            MavModeFlag::empty()
        };
        vec![MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            custom_mode: 0,
            mavtype: apm::MavType::MAV_TYPE_FIXED_WING,
            autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
            base_mode: MavModeFlag::MAV_MODE_FLAG_CUSTOM_MODE_ENABLED | armed,
            system_status: apm::MavState::MAV_STATE_STANDBY,
            mavlink_version: 3,
        })]
    }

    fn value(&self, name: &str) -> Vec<MavMessage> {
        let Some(&param_value) = self.params.get(name) else { return vec![] };
        vec![MavMessage::PARAM_VALUE(apm::PARAM_VALUE_DATA {
            param_id: name.into(),
            param_value,
            param_type: MavParamType::MAV_PARAM_TYPE_INT32,
            param_count: self.params.len() as u16,
            param_index: 0,
        })]
    }
}

fn text(s: &str) -> MavMessage {
    MavMessage::STATUSTEXT(apm::STATUSTEXT_DATA {
        severity: apm::MavSeverity::MAV_SEVERITY_INFO,
        text: s.into(),
        ..Default::default()
    })
}
