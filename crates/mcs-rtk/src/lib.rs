//! MCS RTK: correction data (RTCM 3) for the vehicle's GPS, from a base GPS on a serial port
//! (a u-blox base can be set up and surveyed in from here), an NTRIP caster on the internet, or a
//! TCP or UDP stream on the network. No MAVLink: the app gives [`Rtk`] a sink that sends each
//! frame to the vehicle (`Hub::send_rtcm`, GPS_RTCM_DATA).
//!
//! Behavior follows Mission Planner's RTK / GPS Inject as ardupilot.org describes it ("RTK GPS
//! Correction (Fixed Baseline)", common-rtk-correction.html): connect the base GPS, survey in with
//! an accuracy (m) and a time (s) until the position is valid, save it, and later USE a saved
//! position so corrections start at once; or pick NTRIP and give the caster's address, account and
//! mountpoint. The protocol details are in each module.
//!
//! One connection at a time, on its own thread: it opens the source, splits what arrives into
//! packets, sends RTCM frames on (while "send to vehicle" is on), and opens the source again
//! when it fails. Nothing here blocks a caller for longer than a stop takes.

pub mod geo;
pub mod nmea;
pub mod ntrip;
pub mod packets;
pub mod rtcm;
pub mod ubx;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::ntrip::Caster;
use crate::packets::{Packet, Splitter};
use crate::rtcm::Constellation;

/// The longest RTCM frame that reaches the vehicle: GPS_RTCM_DATA carries 180 bytes, and a frame
/// may be split into at most 4 fragments (mavlink.io, common.xml, GPS_RTCM_DATA).
pub const MAX_SENT_FRAME: usize = 4 * 180;
/// How long a read waits before the thread looks at its stop flag and timers again.
const READ_WAIT: Duration = Duration::from_millis(500);
/// Pause before opening a failed source again.
const RETRY_AFTER: Duration = Duration::from_secs(3);
/// A caster silent this long has dropped the stream: connect again.
const NTRIP_SILENCE: Duration = Duration::from_secs(30);
/// How often a caster that wants the position gets it (BKG: the client "is allowed to send more
/// than one NMEA GGA string … at any time"; 10 s keeps a virtual station near a moving vehicle).
const GGA_EVERY: Duration = Duration::from_secs(10);
/// What the data rate is averaged over.
const RATE_WINDOW: Duration = Duration::from_secs(5);
/// A satellite system counts as present while its messages came this recently.
const CONSTELLATION_FRESH: Duration = Duration::from_secs(5);

/// Sends one RTCM frame to the vehicle; `Err` when it couldn't (no vehicle link).
pub type Sink = Arc<dyn Fn(&[u8]) -> Result<(), String> + Send + Sync>;
/// The vehicle's position for a caster that asks for it; `None` while there is none.
pub type PositionSource = Arc<dyn Fn() -> Option<RoverPosition> + Send + Sync>;

/// Where the vehicle is (degrees, meters above mean sea level).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoverPosition {
    pub lat: f64,
    pub lon: f64,
    pub alt_msl: f64,
}

/// Where corrections come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RtkSource {
    /// A base GPS on a serial port (USB).
    Serial { port: String, baud: u32 },
    /// A stream from an NTRIP caster on the internet.
    Ntrip {
        caster: Caster,
        mountpoint: String,
        /// Send the vehicle's position (NMEA GGA): what a virtual reference station or a
        /// nearest-base mountpoint needs. It tells the caster where the vehicle is.
        send_position: bool,
    },
    /// A TCP server that streams RTCM (a base on the network, another program).
    Tcp { host: String, port: u16 },
    /// RTCM arriving as UDP on a port of this PC.
    Udp {
        port: u16,
        /// Listen on 127.0.0.1 only (a program on this PC).
        local_only: bool,
    },
}

/// Survey-in: it ends when it has run `duration_s` and its position is within `accuracy_m`
/// (Mission Planner's "SurveyIn Acc(m)" and "Time(s)"; ardupilot.org: "Ublox recommends a SurveyIn
/// ACC of 5m or less. 2m is commonly used", time "usually 60 seconds").
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SurveyInSettings {
    pub accuracy_m: f64,
    pub duration_s: u32,
}

impl Default for SurveyInSettings {
    fn default() -> Self {
        SurveyInSettings {
            accuracy_m: 2.0,
            duration_s: 60,
        }
    }
}

/// What to connect to, and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct RtkConnect {
    pub source: RtkSource,
    /// A u-blox base on a serial port: set it to send corrections and its survey-in progress, and
    /// start a survey-in, as soon as it opens.
    pub ublox_setup: bool,
    pub survey_in: SurveyInSettings,
}

/// A base station position: one surveyed in, or typed (degrees, meters above the WGS84
/// ellipsoid, as a u-blox base reports it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct BasePosition {
    pub lat: f64,
    pub lon: f64,
    pub height_m: f64,
    /// How well it is known (m): the survey-in's accuracy.
    pub accuracy_m: f64,
}

impl BasePosition {
    /// None for a point that isn't a position: Earth's center (a survey-in's mean before its first
    /// observation) converts to NaN, which would reach the page as null.
    fn from_ecef(ecef: [f64; 3], accuracy_m: f64) -> Option<Self> {
        let (lat, lon, height_m) = geo::ecef_to_llh(ecef);
        [lat, lon, height_m, accuracy_m].iter().all(|v| v.is_finite()).then_some(BasePosition {
            lat,
            lon,
            height_m,
            accuracy_m,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum RtkState {
    /// Not connected.
    Off,
    Connecting,
    Connected,
    /// The source failed or dropped: opening it again shortly (`error` says why).
    Retrying,
}

/// The survey-in as the base last reported it (UBX-NAV-SVIN).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SurveyInStatus {
    pub duration_s: u32,
    /// The mean position so far, and its accuracy; none before the first observation.
    pub position: Option<BasePosition>,
    pub observations: u32,
    /// Finished: the position is good enough.
    pub valid: bool,
    /// Running.
    pub active: bool,
}

/// One RTCM message number seen on this connection.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct RtcmMessageStatus {
    pub number: u16,
    pub name: String,
    pub count: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Since the last one (ms).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub ms_ago: u64,
}

/// The connection now, for SETTINGS > RTK / GPS Inject.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct RtkStatus {
    pub state: RtkState,
    /// What it is connected to, in words.
    pub source: Option<String>,
    pub error: Option<String>,
    /// Frames go to the vehicle.
    pub inject: bool,
    /// Bytes received on this connection.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    /// Received over the last few seconds (bytes / s).
    pub bytes_per_s: f64,
    /// Whole RTCM frames received, and ones that failed their check.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub frames: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bad_frames: u64,
    /// Frames sent to the vehicle; ones that couldn't be (no vehicle link) and ones too long.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub sent: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub not_sent: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub too_long: u64,
    /// Why the last frame wasn't sent.
    pub send_error: Option<String>,
    /// Since the last frame (ms).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub last_frame_ms_ago: Option<u64>,
    pub messages: Vec<RtcmMessageStatus>,
    /// The satellite systems in the stream now.
    pub constellations: Vec<Constellation>,
    pub survey_in: Option<SurveyInStatus>,
    /// The base position in use: a finished survey-in or a saved position MCS set.
    pub base: Option<BasePosition>,
    /// The caster wants the vehicle's position and there is none yet.
    pub waiting_for_position: bool,
    /// The base answered settings with ACK / NAK.
    pub acks: u32,
    pub naks: u32,
    /// The source can be set up from here (a serial base): survey-in and saved positions work.
    pub can_configure: bool,
}

#[derive(Default)]
struct MessageStats {
    count: u32,
    bytes: u64,
    last: Option<Instant>,
}

/// What a connection has seen (reset on each connect).
struct Live {
    state: RtkState,
    source: Option<String>,
    error: Option<String>,
    bytes: u64,
    recent: VecDeque<(Instant, usize)>,
    frames: u64,
    bad_frames: u64,
    sent: u64,
    not_sent: u64,
    too_long: u64,
    send_error: Option<String>,
    last_frame: Option<Instant>,
    messages: BTreeMap<u16, MessageStats>,
    systems: BTreeMap<Constellation, Instant>,
    survey_in: Option<SurveyInStatus>,
    base: Option<BasePosition>,
    waiting_for_position: bool,
    acks: u32,
    naks: u32,
    can_configure: bool,
}

impl Live {
    fn new(state: RtkState, source: Option<String>) -> Self {
        Live {
            state,
            source,
            error: None,
            bytes: 0,
            recent: VecDeque::new(),
            frames: 0,
            bad_frames: 0,
            sent: 0,
            not_sent: 0,
            too_long: 0,
            send_error: None,
            last_frame: None,
            messages: BTreeMap::new(),
            systems: BTreeMap::new(),
            survey_in: None,
            base: None,
            waiting_for_position: false,
            acks: 0,
            naks: 0,
            can_configure: false,
        }
    }

    fn received(&mut self, n: usize, now: Instant) {
        self.bytes += n as u64;
        self.recent.push_back((now, n));
        while self.recent.front().is_some_and(|(t, _)| now.duration_since(*t) > RATE_WINDOW) {
            self.recent.pop_front();
        }
    }
}

struct Shared {
    sink: Sink,
    position: PositionSource,
    inject: AtomicBool,
    live: Mutex<Live>,
    /// Writes to the base (a serial source): survey-in, a saved position.
    base_writer: Mutex<Option<Box<dyn Write + Send>>>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// The RTK connection.
pub struct Rtk {
    shared: Arc<Shared>,
    worker: Mutex<Option<Worker>>,
}

impl Rtk {
    pub fn new(sink: Sink, position: PositionSource) -> Self {
        Rtk {
            shared: Arc::new(Shared {
                sink,
                position,
                inject: AtomicBool::new(true),
                live: Mutex::new(Live::new(RtkState::Off, None)),
                base_writer: Mutex::new(None),
            }),
            worker: Mutex::new(None),
        }
    }

    /// Connect to `config.source`, closing what was open. Checks what can be checked at once; the
    /// source itself opens on the connection's thread (its failures show in the status).
    pub fn connect(&self, config: RtkConnect) -> Result<RtkStatus, String> {
        check(&config.source)?;
        let mut worker = self.worker.lock().unwrap();
        stop(worker.take());
        let description = describe(&config.source);
        log::info!("RTK: connecting to {description}");
        *self.shared.live.lock().unwrap() = Live::new(RtkState::Connecting, Some(description));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let shared = self.shared.clone();
        let flag = stop_flag.clone();
        let thread = std::thread::Builder::new()
            .name("rtk".into())
            .spawn(move || run(&shared, &config, &flag))
            .map_err(|e| format!("couldn't start the connection: {e}"))?;
        *worker = Some(Worker { stop: stop_flag, thread });
        drop(worker);
        Ok(self.status())
    }

    pub fn disconnect(&self) -> RtkStatus {
        // Held until the old worker has stopped and the state is reset: a connect meanwhile
        // waits, so this never clears what it opened.
        let mut worker = self.worker.lock().unwrap();
        let had = worker.take();
        if had.is_some() {
            log::info!("RTK: disconnected");
        }
        stop(had);
        *self.shared.base_writer.lock().unwrap() = None;
        *self.shared.live.lock().unwrap() = Live::new(RtkState::Off, None);
        drop(worker);
        self.status()
    }

    /// Send what arrives to the vehicle, or only show it.
    pub fn set_inject(&self, on: bool) {
        if self.shared.inject.swap(on, Ordering::SeqCst) != on {
            log::info!("RTK: sending corrections to the vehicle {}", if on { "on" } else { "off" });
        }
    }

    /// Start the base's survey-in again (a serial base).
    pub fn restart_survey_in(&self, settings: SurveyInSettings) -> Result<RtkStatus, String> {
        // Off first: a receiver already surveying in starts over with the new limits.
        self.write_base(&[ubx::disabled(), ubx::survey_in(settings.duration_s, settings.accuracy_m)])?;
        let mut live = self.shared.live.lock().unwrap();
        live.survey_in = None;
        live.base = None;
        drop(live);
        log::info!("RTK: survey-in started ({} m, {} s)", settings.accuracy_m, settings.duration_s);
        Ok(self.status())
    }

    /// Make the base a fixed station at `position`: corrections start without a survey-in
    /// (Mission Planner's USE on a saved position).
    pub fn use_position(&self, position: BasePosition) -> Result<RtkStatus, String> {
        if !(-90.0..=90.0).contains(&position.lat) || !(-180.0..=180.0).contains(&position.lon) || !position.height_m.is_finite() {
            return Err("that isn't a position".into());
        }
        let ecef = geo::llh_to_ecef(position.lat, position.lon, position.height_m);
        self.write_base(&[ubx::fixed(ecef, position.accuracy_m)])?;
        let mut live = self.shared.live.lock().unwrap();
        live.survey_in = None;
        live.base = Some(position.clone());
        drop(live);
        log::info!(
            "RTK: base set to a fixed position ({:.7}, {:.7}, {:.3} m)",
            position.lat,
            position.lon,
            position.height_m
        );
        Ok(self.status())
    }

    fn write_base(&self, frames: &[Vec<u8>]) -> Result<(), String> {
        let mut w = self.shared.base_writer.lock().unwrap();
        let Some(w) = w.as_mut() else {
            return Err("connect a base GPS on a serial port first".into());
        };
        for f in frames {
            w.write_all(f).map_err(|e| format!("couldn't write to the base: {e}"))?;
        }
        w.flush().map_err(|e| format!("couldn't write to the base: {e}"))
    }

    pub fn status(&self) -> RtkStatus {
        let now = Instant::now();
        let live = self.shared.live.lock().unwrap();
        let ago = |t: Instant| now.duration_since(t).as_millis() as u64;
        let span = live
            .recent
            .front()
            .map_or(RATE_WINDOW, |(t, _)| now.duration_since(*t).max(Duration::from_secs(1)).min(RATE_WINDOW));
        let recent: usize = live.recent.iter().filter(|(t, _)| now.duration_since(*t) <= RATE_WINDOW).map(|(_, n)| n).sum();
        RtkStatus {
            state: live.state,
            source: live.source.clone(),
            error: live.error.clone(),
            inject: self.shared.inject.load(Ordering::SeqCst),
            bytes: live.bytes,
            bytes_per_s: recent as f64 / span.as_secs_f64(),
            frames: live.frames,
            bad_frames: live.bad_frames,
            sent: live.sent,
            not_sent: live.not_sent,
            too_long: live.too_long,
            send_error: live.send_error.clone(),
            last_frame_ms_ago: live.last_frame.map(ago),
            messages: live
                .messages
                .iter()
                .map(|(&number, m)| RtcmMessageStatus {
                    number,
                    name: rtcm::describe(number),
                    count: m.count,
                    bytes: m.bytes,
                    ms_ago: m.last.map_or(0, ago),
                })
                .collect(),
            constellations: live
                .systems
                .iter()
                .filter(|(_, t)| now.duration_since(**t) <= CONSTELLATION_FRESH)
                .map(|(c, _)| *c)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            survey_in: live.survey_in.clone(),
            base: live.base.clone(),
            waiting_for_position: live.waiting_for_position,
            acks: live.acks,
            naks: live.naks,
            can_configure: live.can_configure,
        }
    }
}

impl Drop for Rtk {
    fn drop(&mut self) {
        stop(self.worker.get_mut().unwrap().take());
    }
}

fn stop(worker: Option<Worker>) {
    if let Some(w) = worker {
        w.stop.store(true, Ordering::SeqCst);
        let _ = w.thread.join();
    }
}

/// What can be refused before trying.
fn check(source: &RtkSource) -> Result<(), String> {
    match source {
        RtkSource::Serial { port, baud } => {
            if port.trim().is_empty() {
                return Err("pick the base GPS's serial port".into());
            }
            if *baud == 0 {
                return Err("pick a baud rate".into());
            }
        }
        RtkSource::Ntrip { caster, mountpoint, .. } => {
            if caster.host.trim().is_empty() {
                return Err("give the caster's address".into());
            }
            if caster.port == 0 {
                return Err("give the caster's port (usually 2101)".into());
            }
            if mountpoint.trim().is_empty() {
                return Err("pick a mountpoint".into());
            }
        }
        RtkSource::Tcp { host, port } => {
            if host.trim().is_empty() || *port == 0 {
                return Err("give the address and port to connect to".into());
            }
        }
        RtkSource::Udp { port, .. } => {
            if *port == 0 {
                return Err("give the port to listen on".into());
            }
        }
    }
    Ok(())
}

/// A source in words (never the password).
pub fn describe(source: &RtkSource) -> String {
    match source {
        RtkSource::Serial { port, baud } => format!("base GPS on {port} at {baud}"),
        RtkSource::Ntrip { caster, mountpoint, .. } => format!("NTRIP {}:{}/{mountpoint}", caster.host, caster.port),
        RtkSource::Tcp { host, port } => format!("TCP {host}:{port}"),
        RtkSource::Udp { port, local_only } => format!("UDP port {port}{}", if *local_only { " (this PC only)" } else { "" }),
    }
}

/// An open source.
enum Conn {
    Serial(Box<dyn serialport::SerialPort>),
    Tcp(TcpStream),
    Udp(UdpSocket),
    Ntrip { stream: ntrip::Stream, send_position: bool },
}

enum Got {
    Data(usize),
    /// Nothing within READ_WAIT.
    Nothing,
    Closed,
}

impl Conn {
    fn read(&mut self, buf: &mut [u8]) -> Result<Got, String> {
        let r = match self {
            Conn::Serial(p) => p.read(buf),
            Conn::Tcp(s) => s.read(buf),
            Conn::Ntrip { stream, .. } => stream.socket.read(buf),
            Conn::Udp(s) => s.recv(buf),
        };
        match r {
            Ok(0) if !matches!(self, Conn::Udp(_)) => Ok(Got::Closed),
            Ok(n) => Ok(Got::Data(n)),
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => Ok(Got::Nothing),
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted) => Ok(Got::Nothing),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn open(config: &RtkConnect, stop: &AtomicBool) -> Result<Conn, String> {
    match &config.source {
        RtkSource::Serial { port, baud } => {
            let p = serialport::new(port, *baud)
                .timeout(READ_WAIT)
                .open()
                .map_err(|e| format!("couldn't open {port}: {e}"))?;
            Ok(Conn::Serial(p))
        }
        RtkSource::Tcp { host, port } => {
            let addrs: Vec<SocketAddr> = (host.trim(), *port)
                .to_socket_addrs()
                .map_err(|e| format!("couldn't find {host}: {e}"))?
                .collect();
            let mut last = format!("couldn't find {host}");
            for a in addrs {
                match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
                    Ok(s) => {
                        let _ = s.set_read_timeout(Some(READ_WAIT));
                        return Ok(Conn::Tcp(s));
                    }
                    Err(e) => last = format!("couldn't connect to {host}:{port}: {e}"),
                }
            }
            Err(last)
        }
        RtkSource::Udp { port, local_only } => {
            let ip = if *local_only { "127.0.0.1" } else { "0.0.0.0" };
            let s = UdpSocket::bind((ip, *port)).map_err(|e| format!("couldn't listen on UDP port {port}: {e}"))?;
            let _ = s.set_read_timeout(Some(READ_WAIT));
            Ok(Conn::Udp(s))
        }
        RtkSource::Ntrip {
            caster,
            mountpoint,
            send_position,
        } => {
            let stream = ntrip::open(caster, mountpoint.trim(), stop)?;
            let _ = stream.socket.set_read_timeout(Some(READ_WAIT));
            Ok(Conn::Ntrip {
                stream,
                send_position: *send_position,
            })
        }
    }
}

/// The connection's thread: open, serve, open again, until stopped.
fn run(shared: &Shared, config: &RtkConnect, stop: &AtomicBool) {
    let mut last_error: Option<String> = None;
    while !stop.load(Ordering::SeqCst) {
        set(shared, |l| l.state = RtkState::Connecting);
        let result = catch_unwind(AssertUnwindSafe(|| match open(config, stop) {
            Ok(conn) => {
                set(shared, |l| {
                    l.state = RtkState::Connected;
                    l.error = None;
                });
                last_error = None;
                log::info!("RTK: connected to {}", describe(&config.source));
                serve(shared, config, conn, stop)
            }
            Err(e) => Err(e),
        }));
        *shared.base_writer.lock().unwrap() = None;
        let error = match result {
            Ok(Ok(())) => return, // stopped
            Ok(Err(e)) => e,
            Err(_) => "the connection stopped on an internal error (see the system log)".to_string(),
        };
        if last_error.as_deref() != Some(&error) {
            log::warn!("RTK: {}: {error}", describe(&config.source));
            last_error = Some(error.clone());
        }
        set(shared, |l| {
            l.state = RtkState::Retrying;
            l.error = Some(error);
            l.can_configure = false;
        });
        let until = Instant::now() + RETRY_AFTER;
        while Instant::now() < until && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn set(shared: &Shared, f: impl FnOnce(&mut Live)) {
    f(&mut shared.live.lock().unwrap());
}

/// Read and pass on until stopped (`Ok`) or the source fails (`Err`: why).
fn serve(shared: &Shared, config: &RtkConnect, mut conn: Conn, stop: &AtomicBool) -> Result<(), String> {
    let mut splitter = Splitter::default();
    let mut buf = vec![0u8; 4096];
    let mut last_data = Instant::now();
    let mut last_gga: Option<Instant> = None;

    if let Conn::Serial(p) = &mut conn {
        if config.ublox_setup {
            let mut frames = ubx::base_output();
            frames.push(ubx::survey_in(config.survey_in.duration_s, config.survey_in.accuracy_m));
            for f in frames {
                p.write_all(&f).map_err(|e| format!("couldn't set up the base: {e}"))?;
            }
            log::info!(
                "RTK: base set up (RTCM output, survey-in {} m, {} s)",
                config.survey_in.accuracy_m,
                config.survey_in.duration_s
            );
        }
        // Only now: a Use or Restart survey-in sent before the setup would be undone by it.
        if let Ok(w) = p.try_clone() {
            *shared.base_writer.lock().unwrap() = Some(Box::new(w));
            set(shared, |l| l.can_configure = true);
        }
    }
    if let Conn::Ntrip { stream, .. } = &mut conn {
        let first = std::mem::take(&mut stream.first);
        // The raw bytes, as later reads count them (chunk framing included).
        let raw = stream.first_raw;
        if raw > 0 {
            set(shared, |l| l.received(raw, last_data));
        }
        handle(shared, &mut splitter, &first);
    }

    while !stop.load(Ordering::SeqCst) {
        // A caster that wants the position: now, then every GGA_EVERY.
        if let Conn::Ntrip { stream, send_position: true } = &mut conn
            && last_gga.is_none_or(|t| t.elapsed() >= GGA_EVERY)
        {
            match (shared.position)() {
                Some(p) => {
                    let line = nmea::gga(p.lat, p.lon, p.alt_msl, secs_of_day());
                    stream
                        .socket
                        .write_all(line.as_bytes())
                        .map_err(|e| format!("the caster closed the connection: {e}"))?;
                    last_gga = Some(Instant::now());
                    set(shared, |l| l.waiting_for_position = false);
                }
                None => set(shared, |l| l.waiting_for_position = true),
            }
        }
        match conn.read(&mut buf)? {
            Got::Data(n) => {
                last_data = Instant::now();
                set(shared, |l| l.received(n, last_data));
                let data = match &mut conn {
                    Conn::Ntrip { stream, .. } => {
                        let d = stream.body.push(&buf[..n]);
                        if stream.body.ended() {
                            handle(shared, &mut splitter, &d);
                            return Err("the caster ended the stream".into());
                        }
                        d
                    }
                    _ => buf[..n].to_vec(),
                };
                handle(shared, &mut splitter, &data);
            }
            Got::Nothing => {}
            Got::Closed => return Err("the source closed the connection".into()),
        }
        if matches!(conn, Conn::Ntrip { .. }) && last_data.elapsed() > NTRIP_SILENCE {
            return Err(format!("nothing from the caster for {} s", NTRIP_SILENCE.as_secs()));
        }
    }
    Ok(())
}

/// UTC seconds since midnight.
fn secs_of_day() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() % 86_400.0)
}

/// Packets out of `data`: RTCM to the vehicle and the counts, UBX into the survey-in status.
/// A UBX-NAV-SVIN from the base.
fn survey_in_report(l: &mut Live, s: &ubx::SurveyIn) {
    // Before the first observation the mean is all zeros (Earth's center), not a position.
    let position = if s.observations > 0 {
        BasePosition::from_ecef(s.mean, s.accuracy_m)
    } else {
        None
    };
    if s.valid {
        if let Some(p) = &position {
            l.base = Some(p.clone());
        }
    }
    // A receiver in fixed mode reports an idle survey-in: keep the position MCS set.
    if s.active || s.valid || l.survey_in.is_some() {
        l.survey_in = Some(SurveyInStatus {
            duration_s: s.duration_s,
            position,
            observations: s.observations,
            valid: s.valid,
            active: s.active,
        });
    }
}

fn handle(shared: &Shared, splitter: &mut Splitter, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let before = splitter.bad_rtcm;
    let packets = splitter.push(data);
    let bad = splitter.bad_rtcm - before;
    let now = Instant::now();
    let inject = shared.inject.load(Ordering::SeqCst);
    for p in packets {
        match p {
            Packet::Rtcm(frame) => {
                let number = packets::message_number(&frame).unwrap_or(0);
                // Sent outside the status lock: the sink writes to the vehicle link.
                let sent = if !inject {
                    None
                } else if frame.len() > MAX_SENT_FRAME {
                    Some(Err(None))
                } else {
                    Some((shared.sink)(&frame).map_err(Some))
                };
                let mut l = shared.live.lock().unwrap();
                l.frames += 1;
                l.last_frame = Some(now);
                let m = l.messages.entry(number).or_default();
                m.count += 1;
                m.bytes += frame.len() as u64;
                m.last = Some(now);
                if let Some(c) = rtcm::constellation(number) {
                    l.systems.insert(c, now);
                }
                match sent {
                    None => {}
                    Some(Ok(())) => {
                        l.sent += 1;
                        l.send_error = None;
                    }
                    Some(Err(None)) => {
                        l.too_long += 1;
                        l.send_error = Some(format!(
                            "message {number} is {} bytes: longer than the vehicle can take ({MAX_SENT_FRAME})",
                            frame.len()
                        ));
                    }
                    Some(Err(Some(e))) => {
                        l.not_sent += 1;
                        l.send_error = Some(e);
                    }
                }
            }
            Packet::Ubx { class, id, payload } => {
                if class == ubx::CLASS_NAV && id == ubx::NAV_SVIN {
                    if let Some(s) = ubx::parse_survey_in(&payload) {
                        survey_in_report(&mut shared.live.lock().unwrap(), &s);
                    }
                } else if class == ubx::CLASS_ACK {
                    let mut l = shared.live.lock().unwrap();
                    if id == ubx::ACK_ACK {
                        l.acks += 1;
                    } else if id == ubx::ACK_NAK {
                        l.naks += 1;
                    }
                }
            }
        }
    }
    if bad > 0 {
        shared.live.lock().unwrap().bad_frames += bad;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(observations: u32, mean: [f64; 3], valid: bool) -> ubx::SurveyIn {
        ubx::SurveyIn {
            duration_s: 1,
            mean,
            accuracy_m: 0.0,
            observations,
            valid,
            active: !valid,
        }
    }

    /// Issue #250: the first NAV-SVIN after a survey-in starts has no observations and a mean at
    /// Earth's center; it became NaN, sent to the page as null, and the page crashed on it.
    #[test]
    fn a_survey_in_without_observations_has_no_position() {
        let mut l = Live::new(RtkState::Connected, None);
        survey_in_report(&mut l, &report(0, [0.0; 3], false));
        let sv = l.survey_in.clone().expect("an active survey-in is shown");
        assert_eq!(sv.position, None);
        let json = serde_json::to_value(&sv).unwrap();
        assert!(json["position"].is_null());
        assert!(l.base.is_none());
    }

    #[test]
    fn a_survey_in_with_observations_has_its_position() {
        let mut l = Live::new(RtkState::Connected, None);
        let mean = geo::llh_to_ecef(41.8586, -87.6081, 180.0);
        survey_in_report(&mut l, &report(75, mean, true));
        let p = l.survey_in.as_ref().unwrap().position.clone().unwrap();
        assert!((p.lat - 41.8586).abs() < 1e-9 && (p.height_m - 180.0).abs() < 1e-4);
        assert_eq!(l.base, Some(p));
    }

    #[test]
    fn earths_center_is_not_a_position() {
        assert_eq!(BasePosition::from_ecef([0.0; 3], 1.0), None);
    }
}
