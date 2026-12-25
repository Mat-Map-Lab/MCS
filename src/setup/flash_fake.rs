//! Boards, a server and a user in memory, for the tests of Install Firmware: no port, no USB
//! device and no network is ever touched. The bootloader and the chip are mcs-firmware's fakes.
//! And a vehicle on this PC (127.0.0.1) that notes the commands it is sent.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcs_firmware::apj::Apj;
use mcs_firmware::bootloader;
use mcs_firmware::dfu::{FLASH_BASE, Target, Usb};
use mcs_firmware::dfu_usb::DfuDevice;
use mcs_firmware::fake::FakeBootloader;
use mcs_firmware::fake_dfu::FakeDfu;
use mcs_firmware::find::{self, Port, Where};
use mcs_firmware::manifest::{self, FirmwareBuild, FirmwareRelease, FirmwareVehicle};
use mcs_vehicle::hub::Hub;
use mcs_vehicle::link::LinkConfig;
use mcs_vehicle::mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mcs_vehicle::mavlink::{MavHeader, MavlinkReader, MavlinkVersion, write_versioned_msg};
use mcs_vehicle::usb_autopilot::Found;

use super::flash::{Choose, Outside};

pub const BOARD: u32 = 140;

/// Made up, in the real one's form.
const MANIFEST: &str = r#"{"format-version": "1.0.0", "firmware": [
    {"vehicletype": "Copter", "platform": "CubeOrange", "mav-type": "Copter", "mav-firmware-version-type": "OFFICIAL", "format": "apj", "board_id": 140, "url": "https://firmware.ardupilot.org/Copter/stable/CubeOrange/arducopter.apj", "mav-firmware-version": "4.6.2", "brand_name": "CubePilot Cube Orange"},
    {"vehicletype": "Copter", "platform": "MatekH743", "mav-type": "Copter", "mav-firmware-version-type": "OFFICIAL", "format": "apj", "board_id": 1013, "url": "https://firmware.ardupilot.org/Copter/stable/MatekH743/arducopter.apj", "mav-firmware-version": "4.6.2"},
    {"vehicletype": "Copter", "platform": "CubeOrange", "mav-type": "Copter", "mav-firmware-version-type": "STABLE-4.5.7", "format": "apj", "board_id": 140, "url": "https://firmware.ardupilot.org/Copter/stable-4.5.7/CubeOrange/arducopter.apj", "mav-firmware-version": "4.5.7"}
]}"#;

/// Hands out what the test keeps too.
pub struct Shared<T>(pub Arc<Mutex<T>>);

impl<T: Read> Read for Shared<T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.lock().unwrap().read(buf)
    }
}
impl<T: Write> Write for Shared<T> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().flush()
    }
}
impl<T: bootloader::Port> bootloader::Port for Shared<T> {
    fn set_timeout(&mut self, t: Duration) -> io::Result<()> {
        self.0.lock().unwrap().set_timeout(t)
    }
    fn clear_input(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().clear_input()
    }
}
impl<T: Usb> Usb for Shared<T> {
    fn control_in(&mut self, request: u8, value: u16, length: u16) -> Result<Vec<u8>, String> {
        self.0.lock().unwrap().control_in(request, value, length)
    }
    fn control_out(&mut self, request: u8, value: u16, data: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().control_out(request, value, data)
    }
}

pub struct Fake {
    pub ports: Mutex<Vec<Port>>,
    /// Ports where a bootloader answers.
    pub bootloaders: Mutex<HashSet<String>>,
    /// What listening on a port finds (else nothing). Restarted: COM20 appears, its bootloader.
    pub autopilots: Mutex<HashMap<String, Found>>,
    pub board: Arc<Mutex<FakeBootloader>>,
    pub dfu: Mutex<Vec<DfuDevice>>,
    pub chip: Arc<Mutex<FakeDfu>>,
    /// What the user picks.
    pub choice: Mutex<Option<PathBuf>>,
    /// The server can't be reached.
    pub offline: AtomicBool,
    /// Listing the ports panics from the second time on.
    pub breaks: AtomicBool,
    pub patience: Duration,
    /// What was done, in order.
    pub log: Mutex<Vec<String>>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            ports: Mutex::default(),
            bootloaders: Mutex::default(),
            autopilots: Mutex::default(),
            board: Arc::new(Mutex::new(FakeBootloader::new(BOARD, 64 * 1024))),
            dfu: Mutex::default(),
            chip: Arc::default(),
            choice: Mutex::default(),
            offline: AtomicBool::new(false),
            breaks: AtomicBool::new(false),
            patience: Duration::from_millis(700),
            log: Mutex::default(),
        }
    }
}

pub fn port(name: &str, vid: Option<u16>) -> Port {
    Port {
        name: name.into(),
        vid,
        usb_product: None,
    }
}

pub fn image() -> Vec<u8> {
    (0..10_001).map(|i| (i * 31 + 1) as u8).collect()
}

/// Accepted as a bootloader: a stack pointer in RAM, a reset handler inside it.
pub fn bootloader_image() -> Vec<u8> {
    let mut v = image();
    v[..4].copy_from_slice(&0x2002_0000u32.to_le_bytes());
    v[4..8].copy_from_slice(&(FLASH_BASE + 0x201).to_le_bytes());
    v
}

impl Fake {
    pub fn note(&self, what: String) {
        self.log.lock().unwrap().push(what);
    }

    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    /// A port with a bootloader.
    pub fn plug_in(&self, name: &str) {
        self.bootloaders.lock().unwrap().insert(name.into());
        self.ports.lock().unwrap().push(port(name, Some(0x2DAE)));
    }

    fn scan(keep: &mut dyn FnMut(manifest::Entry)) -> Result<(), String> {
        manifest::scan(MANIFEST.as_bytes(), keep)
    }

    fn online(&self) -> Result<(), String> {
        if self.offline.load(Ordering::Relaxed) {
            return Err("ArduPilot firmware manifest: MCS is offline".into());
        }
        Ok(())
    }
}

impl Outside for Fake {
    fn choose(&self, what: Choose) -> Option<PathBuf> {
        self.note(format!("choose {what:?}"));
        self.choice.lock().unwrap().clone()
    }
    fn builds(&self, vehicle: FirmwareVehicle, release: &FirmwareRelease) -> Result<Vec<FirmwareBuild>, String> {
        self.note(format!("builds {vehicle:?} {release:?}"));
        self.online()?;
        manifest::autopilot_builds(Self::scan, vehicle, release)
    }
    fn versions(&self, vehicle: FirmwareVehicle) -> Result<Vec<String>, String> {
        self.online()?;
        Ok(manifest::stable_versions(Self::scan)?.remove(&vehicle).unwrap_or_default())
    }
    fn download(&self, build: &FirmwareBuild) -> Result<Apj, String> {
        self.note(format!("download {}", build.url));
        self.online()?;
        Ok(Apj {
            board_id: build.board_id,
            board_revision: None,
            image: image(),
            extf_image: None,
            summary: None,
            git_identity: None,
            usb_ids: Vec::new(),
        })
    }
    fn download_bootloader(&self, platform: &str) -> Result<Vec<u8>, String> {
        self.note(format!("download {platform}_bl.bin"));
        self.online()?;
        Ok(bootloader_image())
    }
    fn patience(&self) -> Duration {
        self.patience
    }
    fn ports(&self) -> Result<Vec<Port>, String> {
        self.note("ports".into());
        Ok(self.ports.lock().unwrap().clone())
    }
    fn bootloader(&self, place: &Where, cancel: &AtomicBool, restart: &mut dyn FnMut(&Port) -> bool) -> Result<(String, Box<dyn bootloader::Port>), String> {
        assert!(!self.breaks.load(Ordering::Relaxed), "on purpose");
        let mut list = || Ok(self.ports.lock().unwrap().clone());
        let mut probe = |name: &str| {
            self.note(format!("probe {name}"));
            let there = self.bootloaders.lock().unwrap().contains(name);
            there.then(|| Shared(self.board.clone())).ok_or_else(|| format!("{name}: no answer"))
        };
        let (name, port) = find::wait_with(place, self.patience, cancel, &mut list, &mut probe, restart)?;
        Ok((name, Box::new(port)))
    }
    fn restart(&self, name: &str, _: &AtomicBool) -> Result<Found, String> {
        self.note(format!("listen {name}"));
        let found = self.autopilots.lock().unwrap().get(name).cloned().unwrap_or(Found::NoAutopilot);
        if matches!(found, Found::Restarted { .. }) {
            self.ports.lock().unwrap().retain(|p| p.name != name);
            self.plug_in("COM20");
        }
        Ok(found)
    }
    fn dfu_devices(&self) -> Result<Vec<DfuDevice>, String> {
        self.note("dfu devices".into());
        Ok(self.dfu.lock().unwrap().clone())
    }
    fn open_dfu(&self) -> Result<(Box<dyn Usb>, Target), String> {
        let target = self.chip.lock().unwrap().target.clone();
        Ok((Box::new(Shared(self.chip.clone())), target))
    }
}

pub fn wait_for(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// A copter (system ID 1) sending heartbeats to a Hub on `port` of this PC, accepting commands.
pub struct Vehicle {
    pub commands: Arc<Mutex<Vec<(apm::MavCmd, f32)>>>,
    pub armed: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Vehicle {
    pub fn connected(port: u16) -> (Arc<Hub>, Self) {
        let hub = Arc::new(Hub::new(|_| {}));
        hub.connect(LinkConfig::UdpIn { port, local_only: true }).unwrap();
        let me = Self {
            commands: Arc::default(),
            armed: Arc::default(),
            stop: Arc::default(),
        };
        let (commands, armed, stop) = (me.commands.clone(), me.armed.clone(), me.stop.clone());
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(("127.0.0.1", port)).unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        std::thread::spawn(move || {
            let send = |m: MavMessage| {
                let header = MavHeader {
                    system_id: 1,
                    component_id: 1,
                    sequence: 0,
                };
                let mut frame = Vec::new();
                write_versioned_msg(&mut frame, MavlinkVersion::V2, header, &m).unwrap();
                let _ = socket.send(&frame);
            };
            let mut buf = [0; 2048];
            while !stop.load(Ordering::Relaxed) {
                send(MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
                    custom_mode: 0,
                    mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
                    autopilot: apm::MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                    base_mode: if armed.load(Ordering::Relaxed) {
                        apm::MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
                    } else {
                        apm::MavModeFlag::empty()
                    },
                    system_status: apm::MavState::MAV_STATE_STANDBY,
                    mavlink_version: 3,
                }));
                let Ok(n) = socket.recv(&mut buf) else { continue };
                if let Ok((_, MavMessage::COMMAND_LONG(c))) = MavlinkReader::new(&buf[..n]).read_any_message::<MavMessage>() {
                    commands.lock().unwrap().push((c.command, c.param1));
                    send(MavMessage::COMMAND_ACK(apm::COMMAND_ACK_DATA {
                        command: c.command,
                        result: apm::MavResult::MAV_RESULT_ACCEPTED,
                        ..Default::default()
                    }));
                }
            }
        });
        assert!(wait_for(|| hub.vehicle_snapshot(1).is_some_and(|v| v.connected)));
        (hub, me)
    }

    /// Restarts (param1 = 3: into the bootloader) it was told to make.
    pub fn restarts(&self) -> Vec<f32> {
        let all = self.commands.lock().unwrap();
        let reboot = apm::MavCmd::MAV_CMD_PREFLIGHT_REBOOT_SHUTDOWN;
        all.iter().filter(|(c, _)| *c == reboot).map(|(_, p)| *p).collect()
    }
}

impl Drop for Vehicle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
