//! Transport layer: opens a serial / UDP / TCP MAVLink connection and runs it on its own threads.
//!
//! * The **reader thread** blocks on the transport and hands every decoded message to a callback.
//!   A panic inside the callback is caught, logged and the thread keeps going, so one bad message
//!   or bug can never take the link down.
//! * The **heartbeat thread** sends a GCS HEARTBEAT once a second (vehicles use it to detect
//!   GCS loss for failsafes).
//! * Sending is thread-safe and never waits on the reader (separate locks; serial: [`crate::serial`]).

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};
use mavlink::error::{MessageReadError, MessageWriteError};
use mavlink::{Connectable, Connection, MavConnection, MavHeader, TcpConfig, TcpMode, UdpConfig, UdpMode};
use serde::{Deserialize, Serialize};

use mcs_util::log_throttle::{LogThrottle, skipped_note};

#[cfg(any(test, target_arch = "wasm32"))]
use crate::demo;
use crate::open_log::{self, OpenLog};
use crate::playback::Player;
use crate::serial::SerialConnection;

/// Our system id on the MAVLink network unless the user picks another (SETTINGS > General >
/// Connection). 255/190 is what Mission Planner uses, so vehicle parameters such as SYSID_MYGCS
/// (ArduPilot only takes RC overrides and counts GCS-failsafe heartbeats from that id) work unchanged.
pub const DEFAULT_GCS_SYSID: u8 = 255;
/// Our component id: always 190 (MAV_COMP_ID_MISSIONPLANNER).
pub const GCS_COMPID: u8 = 190;

/// The system id MCS sends with, read on every send and heartbeat: a change applies to an open
/// link straight away. One per process (MCS is one ground station on every link it opens).
static GCS_SYSID: AtomicU8 = AtomicU8::new(DEFAULT_GCS_SYSID);

/// The system id MCS sends with now.
pub fn gcs_sysid() -> u8 {
    GCS_SYSID.load(Ordering::Relaxed)
}

/// Send with system id `id` from now on (1-255; 0 is MAVLink's "every system").
pub fn set_gcs_sysid(id: u8) -> Result<(), String> {
    if id == 0 {
        return Err("0 means \"every system\" in MAVLink: pick 1 to 255".into());
    }
    if GCS_SYSID.swap(id, Ordering::Relaxed) != id {
        log::info!("ground station system id is now {id}");
    }
    Ok(())
}

const READ_TIMEOUT: Duration = Duration::from_millis(100);

/// How long closing a link waits for its threads: they end within a fraction of it, unless the
/// driver holds one (a USB port whose board restarts can hold a write for many seconds).
pub(crate) const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// How to reach the vehicle. Serialized as `{"kind":"serial","port":"COM3","baud":57600}` etc.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LinkConfig {
    Serial {
        port: String,
        baud: u32,
    },
    /// Listen for UDP packets (e.g. SITL / telemetry bridge sending to 14550).
    UdpIn {
        port: u16,
        /// Bind to 127.0.0.1 only (no firewall prompt; only local programs such as SITL can reach it).
        #[serde(default, rename = "localOnly")]
        local_only: bool,
    },
    /// Send UDP to a host/port.
    UdpOut {
        host: String,
        port: u16,
    },
    /// Connect to a TCP server (e.g. SITL on 5760).
    TcpOut {
        host: String,
        port: u16,
    },
    /// Play back a telemetry log (`.tlog`) or an ArduPilot DataFlash log (`.bin`): its messages
    /// instead of a vehicle's, nothing sent (`crate::playback`).
    Tlog {
        path: String,
    },
    /// The web demo's vehicle, in the page itself ([`crate::demo`]).
    #[cfg(any(test, target_arch = "wasm32"))]
    Demo,
    /// A page's link to the MCS that serves it ([`crate::page_link`]).
    #[cfg(target_arch = "wasm32")]
    Page,
}

impl LinkConfig {
    pub fn describe(&self) -> String {
        match self {
            Self::Serial { port, baud } => format!("{port} @ {baud}"),
            Self::UdpIn { port, local_only } => {
                format!("UDP listen {}:{port}", if *local_only { "127.0.0.1" } else { "" })
            }
            Self::UdpOut { host, port } => format!("UDP {host}:{port}"),
            Self::TcpOut { host, port } => format!("TCP {host}:{port}"),
            // The file's name (either separator: a Windows path reads the same on Linux).
            Self::Tlog { path } => format!("log {}", path.rsplit(['/', '\\']).next().unwrap_or(path)),
            #[cfg(any(test, target_arch = "wasm32"))]
            Self::Demo => crate::demo::DESCRIPTION.into(),
            #[cfg(target_arch = "wasm32")]
            Self::Page => crate::page_link::DESCRIPTION.into(),
        }
    }

    pub fn is_playback(&self) -> bool {
        matches!(self, Self::Tlog { .. })
    }

    /// Parse a short connection string: `udp:14550`, `udpout:host:port`, `tcp:host:port`,
    /// `serial:COM3:57600`, `tlog:C:\path\to\flight.tlog`. Used for auto-connect on startup
    /// (`MCS_AUTOCONNECT`).
    pub fn parse(s: &str) -> Option<LinkConfig> {
        if let Some(path) = s.trim().strip_prefix("tlog:") {
            return (!path.is_empty()).then(|| Self::Tlog { path: path.to_string() });
        }
        let parts: Vec<&str> = s.trim().split(':').collect();
        match parts.as_slice() {
            ["udp", port] => Some(Self::UdpIn {
                port: port.parse().ok()?,
                local_only: false,
            }),
            ["udpout", host, port] => Some(Self::UdpOut {
                host: host.to_string(),
                port: port.parse().ok()?,
            }),
            ["tcp", host, port] => Some(Self::TcpOut {
                host: host.to_string(),
                port: port.parse().ok()?,
            }),
            ["serial", port, baud] => Some(Self::Serial {
                port: port.to_string(),
                baud: baud.parse().ok()?,
            }),
            _ => None,
        }
    }

    /// Open the transport alone, for [`Link::open`]: it can take seconds.
    pub(crate) fn open_transport(&self) -> io::Result<Opened> {
        self.open().map(Opened)
    }

    fn open(&self) -> io::Result<Conn> {
        let mut conn = match self {
            Self::Serial { port, baud } => return Ok(Conn::Serial(SerialConnection::open(port, *baud, READ_TIMEOUT)?)),
            Self::UdpIn { port, local_only } => {
                let ip = if *local_only { "127.0.0.1" } else { "0.0.0.0" };
                UdpConfig::new(format!("{ip}:{port}"), UdpMode::Udpin).read_timeout(READ_TIMEOUT).connect()
            }
            Self::UdpOut { host, port } => UdpConfig::new(format!("{host}:{port}"), UdpMode::Udpout).read_timeout(READ_TIMEOUT).connect(),
            Self::TcpOut { host, port } => TcpConfig::new(format!("{host}:{port}"), TcpMode::TcpOut).connect(),
            Self::Tlog { .. } => Err(io::Error::other("a telemetry log is played, not connected to")),
            #[cfg(any(test, target_arch = "wasm32"))]
            Self::Demo => return Ok(Conn::Demo(DemoConn::open())),
            #[cfg(target_arch = "wasm32")]
            Self::Page => return Ok(Conn::Page(crate::page_link::Conn)),
        }?;
        // Old radios / firmware may still talk MAVLink 1; accept both, send v2.
        conn.set_allow_recv_any_version(true);
        Ok(Conn::Net(conn))
    }
}

/// A transport opened ahead of its [`Link`].
pub(crate) struct Opened(Conn);

/// The open transport.
enum Conn {
    /// UDP or TCP.
    Net(Connection<MavMessage>),
    Serial(SerialConnection),
    #[cfg(any(test, target_arch = "wasm32"))]
    Demo(DemoConn),
    #[cfg(target_arch = "wasm32")]
    Page(crate::page_link::Conn),
}

#[cfg(any(test, target_arch = "wasm32"))]
struct DemoConn;

#[cfg(any(test, target_arch = "wasm32"))]
impl DemoConn {
    fn open() -> Self {
        demo::lock(demo::shared()).listen(true);
        Self
    }

    /// A timeout when there is nothing now.
    fn recv(&self) -> Result<(MavHeader, MavMessage), MessageReadError> {
        let next = {
            let mut d = demo::lock(demo::shared());
            d.go_on(Instant::now());
            d.next()
        };
        next.ok_or_else(|| {
            std::thread::sleep(Duration::from_millis(5));
            MessageReadError::Io(io::ErrorKind::TimedOut.into())
        })
    }

    fn send(&self, msg: &MavMessage) -> usize {
        demo::lock(demo::shared()).hear(msg);
        // Its size isn't known: nothing was written.
        1
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
impl Drop for DemoConn {
    fn drop(&mut self) {
        demo::lock(demo::shared()).listen(false);
    }
}

impl Conn {
    fn recv(&self) -> Result<(MavHeader, MavMessage), MessageReadError> {
        match self {
            Self::Net(c) => c.recv(),
            Self::Serial(c) => c.recv(),
            #[cfg(any(test, target_arch = "wasm32"))]
            Self::Demo(c) => c.recv(),
            #[cfg(target_arch = "wasm32")]
            Self::Page(c) => c.recv(),
        }
    }

    fn send(&self, header: &MavHeader, msg: &MavMessage) -> Result<usize, MessageWriteError> {
        match self {
            Self::Net(c) => c.send(header, msg),
            Self::Serial(c) => c.send(header, msg),
            #[cfg(any(test, target_arch = "wasm32"))]
            Self::Demo(c) => Ok(c.send(msg)),
            #[cfg(target_arch = "wasm32")]
            Self::Page(c) => c.send(header, msg),
        }
    }
}

/// Things the link reports besides messages.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    Message(MavHeader, MavMessage),
    /// A played log's message (in place of [`LinkEvent::Message`]), with what the log says of it.
    Played(MavHeader, MavMessage, Played),
    /// The transport failed permanently (e.g. USB cable pulled). The link has stopped.
    Failed(String),
    /// A log being played jumped to another moment: forget the vehicles' state (the messages
    /// that follow rebuild it).
    Restart,
    /// After a [`LinkEvent::Restart`]: a message from before the moment shown, for what adds up
    /// over the flight only (the state itself follows as messages).
    History(MavHeader, MavMessage),
}

/// What a played log says of a message it feeds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Played {
    /// When it was recorded, ms after the log's start.
    pub at_ms: f64,
    /// Sent by a ground station (this MCS or another), not a vehicle.
    pub from_gcs: bool,
    /// Fed after a seek to rebuild the vehicles' state at the new moment: from before it, not
    /// traffic of that moment.
    pub catch_up: bool,
}

/// Told about every message MCS sends (header, message); runs on the sending thread, so it must
/// be quick.
pub type SentHook = Arc<dyn Fn(&MavHeader, &MavMessage) + Send + Sync>;

/// Why nothing can be sent while a log plays (shown to the user when a command is refused).
pub const PLAYBACK_SENDS_NOTHING: &str = "a telemetry log is playing: nothing is sent to a vehicle";

/// An open connection. Dropping it (or calling [`Link::close`]) stops its threads.
pub struct Link {
    transport: Transport,
    pub config: LinkConfig,
}

enum Transport {
    Live {
        conn: Arc<Conn>,
        on_sent: SentHook,
        stop: Arc<AtomicBool>,
        threads: Mutex<Vec<JoinHandle<()>>>,
    },
    /// A telemetry log played back.
    Playback(Arc<Player>),
}

impl Link {
    /// Open the transport and start the reader + heartbeat threads. `on_event` runs on the
    /// reader thread, so it must be quick (update state, don't do I/O). `on_sent` sees every
    /// message sent (the MAVLink Inspector's GCS traffic). A [`LinkConfig::Tlog`] reads the log
    /// and plays it instead (`on_event` on the player's thread; nothing is sent): `log` if it was
    /// read already. `opened`: the transport, if it is open already.
    pub(crate) fn open<F>(config: LinkConfig, log: Option<Arc<OpenLog>>, opened: Option<Opened>, on_event: F, on_sent: SentHook) -> io::Result<Link>
    where
        F: FnMut(LinkEvent) + Send + 'static,
    {
        if let LinkConfig::Tlog { path } = &config {
            let log = match log {
                Some(log) => log,
                None => open_log::open(std::path::Path::new(path)).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
            };
            let player = Player::play(log, on_event)?;
            return Ok(Link {
                transport: Transport::Playback(player),
                config,
            });
        }
        let conn = Arc::new(match opened {
            Some(Opened(conn)) => conn,
            None => config.open()?,
        });
        let stop = Arc::new(AtomicBool::new(false));

        let udp = matches!(config, LinkConfig::UdpIn { .. } | LinkConfig::UdpOut { .. });
        let threads = Mutex::new(run(&conn, &stop, udp, on_event, &on_sent)?);
        Ok(Link {
            transport: Transport::Live { conn, on_sent, stop, threads },
            config,
        })
    }

    /// Send one message from the GCS identity (refused while a log plays).
    pub fn send(&self, msg: &MavMessage) -> io::Result<()> {
        match &self.transport {
            Transport::Live { conn, on_sent, stop, .. } => {
                let header = gcs_header();
                // 0 bytes: nothing went out (a UDP listener with no peer yet), so not noted as sent.
                send_open(conn, stop, on_sent, &header, msg)?;
                Ok(())
            }
            Transport::Playback(_) => Err(io::Error::other(PLAYBACK_SENDS_NOTHING)),
        }
    }

    /// Send one message from the GCS identity, failing when nothing went out (a UDP listener with
    /// no peer yet), as [`Link::send_as`] does: for a sender that counts what it sent.
    pub fn send_checked(&self, msg: &MavMessage) -> io::Result<()> {
        self.send_as(&gcs_header(), msg)
    }

    /// Send a message under another sender's ids (a ground station the GCS relay forwards; refused
    /// while a log plays). The inspector and the telemetry log see it with those ids.
    pub fn send_as(&self, header: &MavHeader, msg: &MavMessage) -> io::Result<()> {
        match &self.transport {
            Transport::Live { conn, on_sent, stop, .. } => {
                // 0 bytes: nothing went out (a UDP listener that has not heard the vehicle yet);
                // not recorded as sent, so the relay can tell the secondary.
                match send_open(conn, stop, on_sent, header, msg)? {
                    0 => Err(io::Error::new(io::ErrorKind::NotConnected, "the vehicle link has no peer yet")),
                    _ => Ok(()),
                }
            }
            Transport::Playback(_) => Err(io::Error::other(PLAYBACK_SENDS_NOTHING)),
        }
    }

    /// The log being played, when this link is one.
    pub fn player(&self) -> Option<&Arc<Player>> {
        match &self.transport {
            Transport::Playback(p) => Some(p),
            Transport::Live { .. } => None,
        }
    }

    /// Nothing is sent or reported from now on. Waits for the threads to end, at most `wait`: one
    /// the driver holds longer is left to end by itself, and the port is free only then.
    pub fn close(&self, wait: Duration) {
        match &self.transport {
            Transport::Live { stop, threads, .. } => {
                stop.store(true, Ordering::SeqCst);
                let deadline = Instant::now() + wait;
                let threads = std::mem::take(&mut *threads.lock().unwrap_or_else(PoisonError::into_inner));
                // Not the thread this runs on (the reader held the link last).
                for t in threads.into_iter().filter(|t| t.thread().id() != std::thread::current().id()) {
                    while !t.is_finished() && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if t.is_finished() {
                        let _ = t.join();
                    } else {
                        let thread = t.thread();
                        let name = thread.name().unwrap_or_default();
                        log::warn!("{}: closed, but its driver still holds {name}", self.config.describe());
                    }
                }
            }
            Transport::Playback(p) => p.stop(),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.close(CLOSE_WAIT);
    }
}

/// Send unless the link is closed. One that closes while the driver holds the message isn't told
/// about it: its log and counters are done, or already the next link's.
fn send_open(conn: &Conn, stop: &AtomicBool, on_sent: &SentHook, header: &MavHeader, msg: &MavMessage) -> io::Result<usize> {
    if stop.load(Ordering::SeqCst) {
        return Err(io::Error::new(io::ErrorKind::NotConnected, "the link is closed"));
    }
    let n = conn.send(header, msg).map_err(|e| io::Error::other(e.to_string()))?;
    if n > 0 && !stop.load(Ordering::SeqCst) {
        notify_sent(on_sent, header, msg);
    }
    Ok(n)
}

/// The reader and the heartbeat, each on its thread.
#[cfg(not(target_arch = "wasm32"))]
fn run<F>(conn: &Arc<Conn>, stop: &Arc<AtomicBool>, udp: bool, mut on_event: F, on_sent: &SentHook) -> io::Result<Vec<JoinHandle<()>>>
where
    F: FnMut(LinkEvent) + Send + 'static,
{
    let reader = {
        let (conn, stop) = (conn.clone(), stop.clone());
        let mut errors = 0;
        std::thread::Builder::new()
            .name("mav-reader".into())
            .spawn(move || while !stop.load(Ordering::Relaxed) && read_one(&conn, &stop, udp, &mut errors, &mut on_event) != Read::Over {})?
    };
    let heartbeat = {
        let (conn, stop, on_sent) = (conn.clone(), stop.clone(), on_sent.clone());
        let mut next = Instant::now();
        std::thread::Builder::new().name("mav-heartbeat".into()).spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                beat(&conn, &stop, &mut next, &on_sent);
                std::thread::sleep(Duration::from_millis(100));
            }
        })?
    };
    Ok(vec![reader, heartbeat])
}

/// A page has no threads: both go on in [`crate::demo::pump`].
#[cfg(target_arch = "wasm32")]
fn run<F>(conn: &Arc<Conn>, stop: &Arc<AtomicBool>, udp: bool, mut on_event: F, on_sent: &SentHook) -> io::Result<Vec<JoinHandle<()>>>
where
    F: FnMut(LinkEvent) + Send + 'static,
{
    let (conn, stop, on_sent) = (Arc::downgrade(conn), stop.clone(), on_sent.clone());
    let (mut errors, mut next) = (0, Instant::now());
    demo::drive(move || {
        let Some(conn) = conn.upgrade() else { return false };
        beat(&conn, &stop, &mut next, &on_sent);
        let mut heard = false;
        while !stop.load(Ordering::Relaxed) && read_one(&conn, &stop, udp, &mut errors, &mut on_event) == Read::Heard {
            heard = true;
        }
        heard
    });
    Ok(Vec::new())
}

#[derive(PartialEq, Eq)]
enum Read {
    Heard,
    Nothing,
    Over,
}

/// `io_errors_since_ok`: counts on from call to call.
fn read_one(conn: &Conn, stop: &AtomicBool, udp: bool, io_errors_since_ok: &mut u32, on_event: &mut impl FnMut(LinkEvent)) -> Read {
    let read = conn.recv();
    // Closed meanwhile: the next link may be open by now.
    if stop.load(Ordering::SeqCst) {
        return Read::Over;
    }
    match read {
        Ok((header, msg)) => {
            *io_errors_since_ok = 0;
            let outcome = catch_unwind(AssertUnwindSafe(|| on_event(LinkEvent::Message(header, msg))));
            if outcome.is_err() {
                // A handler that panics on one message type panics on every one of them.
                static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(10));
                if let Some(skipped) = THROTTLE.allow() {
                    log::error!("panic while handling a MAVLink message; continuing{}", skipped_note(skipped));
                }
            }
            return Read::Heard;
        }
        Err(MessageReadError::Io(e)) if is_timeout(&e) => {}
        Err(MessageReadError::Io(e)) => {
            // UDP on Windows reports ConnectionReset when a previous send hit a closed port;
            // that's harmless. On TCP it is the end (the vehicle's side closed with our data
            // unread). Other serial/TCP errors that persist mean the link is gone.
            *io_errors_since_ok += 1;
            let fatal = match e.kind() {
                io::ErrorKind::ConnectionReset => !udp,
                io::ErrorKind::UnexpectedEof => true,
                _ => *io_errors_since_ok > 20,
            };
            if fatal {
                let _ = catch_unwind(AssertUnwindSafe(|| on_event(LinkEvent::Failed(e.to_string()))));
                stop.store(true, Ordering::Relaxed);
                return Read::Over;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // Corrupt / unknown frames are normal on noisy radio links: skip them.
        Err(MessageReadError::Parse(_)) => {}
    }
    Read::Nothing
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}

fn gcs_header() -> MavHeader {
    MavHeader {
        system_id: gcs_sysid() as u32,
        component_id: GCS_COMPID,
        sequence: 0,
    }
}

/// Tell the hook about a sent message; a panic in it never fails the send.
fn notify_sent(on_sent: &SentHook, header: &MavHeader, msg: &MavMessage) {
    if catch_unwind(AssertUnwindSafe(|| on_sent(header, msg))).is_err() {
        static THROTTLE: LogThrottle = LogThrottle::new(Duration::from_secs(10));
        if let Some(skipped) = THROTTLE.allow() {
            log::error!("panic while noting a sent MAVLink message; continuing{}", skipped_note(skipped));
        }
    }
}

/// The heartbeat, when it is time for one.
fn beat(conn: &Conn, stop: &AtomicBool, next: &mut Instant, on_sent: &SentHook) {
    if Instant::now() < *next {
        return;
    }
    *next += Duration::from_secs(1);
    let msg = MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
        custom_mode: 0,
        mavtype: apm::MavType::MAV_TYPE_GCS,
        autopilot: apm::MavAutopilot::MAV_AUTOPILOT_INVALID,
        base_mode: apm::MavModeFlag::empty(),
        system_status: apm::MavState::MAV_STATE_ACTIVE,
        mavlink_version: 3,
    });
    let header = gcs_header(); // each beat: the system id may have changed
    let _ = send_open(conn, stop, on_sent, &header, &msg);
}

/// Serial ports present on this machine, for the connect dropdown.
#[derive(Debug, Clone, Serialize)]
pub struct PortInfo {
    pub name: String,
    pub description: String,
}

pub fn list_serial_ports() -> Vec<PortInfo> {
    let mut ports: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let description = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => u.product.or(u.manufacturer).unwrap_or_else(|| "USB serial".into()),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                _ => String::new(),
            };
            PortInfo {
                name: p.port_name,
                description,
            }
        })
        .collect();
    // COM3 before COM10.
    ports.sort_by_key(|p| {
        let n: u32 = p.name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(0);
        (p.name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string(), n)
    });
    ports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_connection_strings() {
        assert!(matches!(
            LinkConfig::parse("udp:14550"),
            Some(LinkConfig::UdpIn {
                port: 14550,
                local_only: false
            })
        ));
        assert!(matches!(LinkConfig::parse("tcp:127.0.0.1:5760"),
            Some(LinkConfig::TcpOut { ref host, port: 5760 }) if host == "127.0.0.1"));
        assert!(matches!(LinkConfig::parse("serial:COM3:57600"),
            Some(LinkConfig::Serial { ref port, baud: 57600 }) if port == "COM3"));
        assert!(matches!(LinkConfig::parse(r"tlog:C:\logs\flight 1.tlog"),
            Some(LinkConfig::Tlog { ref path }) if path == r"C:\logs\flight 1.tlog"));
        assert_eq!(
            LinkConfig::Tlog {
                path: r"C:\logs\flight 1.tlog".into()
            }
            .describe(),
            "log flight 1.tlog"
        );
        assert!(LinkConfig::parse("udp:notaport").is_none());
        assert!(LinkConfig::parse("bogus").is_none());
    }
}
