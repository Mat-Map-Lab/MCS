//! RealFlight's world turned to true north, between SITL and RealFlight Link (FlightAxis).
//!
//! SITL reads RealFlight's attitude, position, velocity and wind as they come and takes
//! RealFlight's +Y axis for north (ArduPilot `libraries/SITL/SIM_FlightAxis.cpp`, Plane-4.6.3 and
//! master: `FlightAxis::update`). RealFlight's flying sites aren't laid out to the real world's
//! north, so the vehicle's heading and track in MCS were turned by an angle that depends on the
//! site (Superstition Field: RealFlight's aircraft starts facing 254° true, MCS showed 41°). SITL's
//! own start heading (`-O`) has no effect: the first RealFlight state replaces it.
//!
//! So SITL talks to this relay instead (`--model flightaxis:<relay>`), which passes each request
//! on to RealFlight unchanged and turns RealFlight's world in each reply about the vertical so
//! the aircraft's heading at RealFlight's start is the heading asked for. The turn is set from the
//! first reply and again at every RealFlight reset (`m-resetButtonHasBeenPressed`), when the
//! aircraft is back at RealFlight's start, as SITL also takes its start position again then.
//!
//! The exchange, as SITL makes it (`soap_request_start` / `soap_request_end`): one TCP
//! connection per request; SITL sends one HTTP POST with a SOAP body (`content-length`), reads
//! one reply with `Content-Length: ` and closes. It finds each value by its tag with `strstr`, in
//! a fixed order, so the reply keeps its tags and their order and only numbers change.
//!
//! What is turned is what SITL reads in the earth frame (`FlightAxis::update`):
//! - `m-orientationQuaternion-W/X/Y/Z`: SITL's quaternion is (W, Y, X, −Z), body to earth (NED);
//! - `m-aircraftPositionX/Y-MTR`: north is Y, east is X;
//! - `m-velocityWorldU/V-MPS`: north is U, east is V;
//! - `m-windX/Y-MPS`: north is Y, east is X.
//!
//! Body-frame values (rates, body velocities and accelerations, airspeed) don't change with the
//! turn. `m-azimuth-DEG` and `m-accelerationWorldAX/AY-MPS2` are not read by SITL and are passed on
//! as they are.
//!
//! SITL runs in lockstep with RealFlight, so when either stands still the simulation stops and MCS
//! shows the link lost. The relay sees both sides and logs which one it was (`Watch`): RealFlight
//! slow to answer, not answering or not reachable, or SITL quiet; each kind at most once per
//! `LOG_EVERY`, with a count of each in a line when the relay stops.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// RealFlight Link's port; SITL always connects to it (`SIM_FlightAxis.h`: `controller_port`).
pub const PORT: u16 = 18083;

/// Loopback addresses the relay tries, in turn: RealFlight on this PC holds 0.0.0.0:18083, which
/// leaves 127.0.0.2… free for a listener of its own.
const RELAY_HOSTS: [Ipv4Addr; 8] = [
    Ipv4Addr::new(127, 0, 0, 2),
    Ipv4Addr::new(127, 0, 0, 3),
    Ipv4Addr::new(127, 0, 0, 4),
    Ipv4Addr::new(127, 0, 0, 5),
    Ipv4Addr::new(127, 0, 0, 6),
    Ipv4Addr::new(127, 0, 0, 7),
    Ipv4Addr::new(127, 0, 0, 8),
    Ipv4Addr::new(127, 0, 0, 9),
];

/// Longest HTTP header and body accepted (SITL's own reply buffer is 10 kB).
const MAX_MESSAGE: usize = 256 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(2);
/// RealFlight answers in a few milliseconds, and SITL, in lockstep with it, stands still until it
/// does (MCS shows the link lost when that lasts): a slower answer is logged.
const SLOW_ANSWER: Duration = Duration::from_millis(500);
/// SITL asks hundreds of times a second: a longer quiet means SITL stood still, not RealFlight.
const SITL_QUIET: Duration = Duration::from_secs(1);
/// SITL waits for MCS to connect after its first request: quiet before this many is startup.
const WARMED_UP: u64 = 100;
/// Each kind of trouble is logged at most once per period (`LogThrottle`).
const LOG_EVERY: Duration = Duration::from_secs(10);

/// The turn, in radians, to add to RealFlight's headings; set from RealFlight's start.
struct Turn {
    /// The heading the aircraft should have at RealFlight's start, degrees true.
    start_heading: f64,
    angle: Mutex<Option<f64>>,
}

/// What held an exchange up, and on whose side: logged so a lost link while flying RealFlight
/// says which of RealFlight and SITL stood still (SITL's own side is in its `sitl.log`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    /// RealFlight answered, but late.
    SlowAnswer,
    /// RealFlight didn't answer, or its answer broke off.
    NoAnswer,
    /// RealFlight Link refused the connection or didn't take it.
    NoConnect,
    /// SITL asked nothing for a while.
    SitlQuiet,
    /// SITL opened a connection and sent no request in time.
    NoRequest,
    /// SITL didn't take RealFlight's answer.
    SitlLeft,
}

const TROUBLES: usize = 6;

/// Watches the exchanges: logs trouble (each kind throttled on its own) and counts it for the
/// summary logged when the relay stops.
struct Watch {
    upstream: SocketAddr,
    throttles: [mcs_util::log_throttle::LogThrottle; TROUBLES],
    /// When the last exchange ended, answered or not.
    last_done: Mutex<Option<Instant>>,
    exchanges: AtomicU64,
    failed: AtomicU64,
    slow: AtomicU64,
    longest_ms: AtomicU64,
    stop: Arc<AtomicBool>,
}

impl Watch {
    fn new(upstream: SocketAddr, stop: Arc<AtomicBool>) -> Self {
        use mcs_util::log_throttle::LogThrottle;
        Self {
            upstream,
            throttles: std::array::from_fn(|_| LogThrottle::new(LOG_EVERY)),
            last_done: Mutex::new(None),
            exchanges: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            slow: AtomicU64::new(0),
            longest_ms: AtomicU64::new(0),
            stop,
        }
    }

    /// Log `text` for `trouble` unless that kind was logged within `LOG_EVERY` or the relay is
    /// stopping; the line logged, if any.
    fn report(&self, trouble: Trouble, text: String) -> Option<String> {
        if self.stop.load(Ordering::Relaxed) {
            return None;
        }
        let skipped = self.throttles.get(trouble as usize)?.allow()?;
        let line = format!("RealFlight relay: {text}{}", mcs_util::log_throttle::skipped_note(skipped));
        log::warn!("{line}");
        Some(line)
    }

    /// SITL's request arrived at `at`.
    fn asked(&self, at: Instant) -> Option<String> {
        let last = (*self.last_done.lock().unwrap_or_else(|e| e.into_inner()))?;
        let quiet = at.checked_duration_since(last)?;
        if quiet < SITL_QUIET || self.exchanges.load(Ordering::Relaxed) < WARMED_UP {
            return None;
        }
        self.report(
            Trouble::SitlQuiet,
            format!(
                "SITL asked RealFlight nothing for {:.1} s: SITL stood still, not RealFlight",
                quiet.as_secs_f64()
            ),
        )
    }

    /// RealFlight answered after `took`.
    fn answered(&self, took: Duration) -> Option<String> {
        self.exchanges.fetch_add(1, Ordering::Relaxed);
        self.longest_ms.fetch_max(took.as_millis() as u64, Ordering::Relaxed);
        if took < SLOW_ANSWER {
            return None;
        }
        self.slow.fetch_add(1, Ordering::Relaxed);
        self.report(
            Trouble::SlowAnswer,
            format!(
                "RealFlight took {:.1} s to answer SITL; the simulation stood still meanwhile",
                took.as_secs_f64()
            ),
        )
    }

    fn failed(&self, trouble: Trouble, e: &io::Error) -> Option<String> {
        let timed_out = matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock);
        // SITL closing its spare connection (it does when it stops) is not trouble.
        let sitl_closed = matches!(
            e.kind(),
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
        );
        let secs = IO_TIMEOUT.as_secs();
        let text = match trouble {
            Trouble::NoAnswer if timed_out => {
                format!("RealFlight didn't answer SITL within {secs} s; the simulation stood still meanwhile")
            }
            Trouble::NoAnswer => format!("RealFlight's answer to SITL broke off: {e}"),
            Trouble::NoConnect => format!("can't reach RealFlight Link at {}: {e}", self.upstream),
            Trouble::NoRequest if sitl_closed => return None,
            Trouble::NoRequest if timed_out => format!("SITL connected but sent no request within {secs} s"),
            Trouble::NoRequest => format!("SITL's request broke off: {e}"),
            Trouble::SitlLeft => format!("SITL didn't take RealFlight's answer: {e}"),
            Trouble::SlowAnswer | Trouble::SitlQuiet => return None,
        };
        self.failed.fetch_add(1, Ordering::Relaxed);
        self.report(trouble, text)
    }

    fn done(&self, at: Instant) {
        *self.last_done.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
    }

    /// The line logged when the relay stops, or `None` when nothing was relayed.
    fn summary(&self) -> Option<String> {
        let n = self.exchanges.load(Ordering::Relaxed);
        let (failed, slow) = (self.failed.load(Ordering::Relaxed), self.slow.load(Ordering::Relaxed));
        if n == 0 && failed == 0 {
            return None;
        }
        let longest = self.longest_ms.load(Ordering::Relaxed) as f64 / 1000.0;
        let exchanges = if n == 1 { "1 exchange".to_string() } else { format!("{n} exchanges") };
        Some(if failed == 0 && slow == 0 {
            format!("RealFlight relay stopped after {exchanges}, all answered in time (longest {longest:.2} s)")
        } else {
            format!("RealFlight relay stopped after {exchanges}: {failed} failed, {slow} slow (longest answer {longest:.1} s)")
        })
    }
}

/// A running relay; stopped when dropped.
pub struct Relay {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    watch: Arc<Watch>,
    thread: Option<JoinHandle<()>>,
}

impl Relay {
    /// Listen on a free loopback address and pass what SITL sends on to RealFlight at `upstream`,
    /// turning RealFlight's world so the aircraft starts facing `start_heading` (degrees true).
    pub fn start(upstream: SocketAddr, start_heading: f64) -> Result<Self, String> {
        Self::start_on(&RELAY_HOSTS, PORT, upstream, start_heading)
    }

    fn start_on(hosts: &[Ipv4Addr], port: u16, upstream: SocketAddr, start_heading: f64) -> Result<Self, String> {
        let listener = hosts
            .iter()
            .filter(|h| SocketAddr::new(IpAddr::V4(**h), port) != upstream)
            .find_map(|h| TcpListener::bind((*h, port)).ok())
            .ok_or_else(|| format!("no free loopback address for the RealFlight relay (port {port})"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        // Non-blocking, so the accept loop sees `stop`.
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let watch = Arc::new(Watch::new(upstream, stop.clone()));
        let turn = Arc::new(Turn {
            start_heading,
            angle: Mutex::new(None),
        });
        let thread = {
            let (stop, watch) = (stop.clone(), watch.clone());
            std::thread::Builder::new()
                .name("realflight-relay".into())
                .spawn(move || accept_loop(listener, upstream, turn, watch, stop))
                .map_err(|e| e.to_string())?
        };
        log::info!("RealFlight relay on {addr}, turning RealFlight's world to start at {start_heading:.0}°");
        Ok(Self {
            addr,
            stop,
            watch,
            thread: Some(thread),
        })
    }

    /// Where SITL connects (`--model flightaxis:<ip>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(line) = self.watch.summary() {
            log::info!("{line}");
        }
    }
}

fn accept_loop(listener: TcpListener, upstream: SocketAddr, turn: Arc<Turn>, watch: Arc<Watch>, stop: Arc<AtomicBool>) {
    let failures = mcs_util::log_throttle::LogThrottle::new(LOG_EVERY);
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((client, _)) => {
                let (turn, watch) = (turn.clone(), watch.clone());
                let spawned = std::thread::Builder::new()
                    .name("realflight-exchange".into())
                    .spawn(move || exchange(client, upstream, &turn, &watch));
                if let Err(e) = spawned
                    && let Some(skipped) = failures.allow()
                {
                    log::warn!(
                        "RealFlight relay: no thread for an exchange: {e}{}",
                        mcs_util::log_throttle::skipped_note(skipped)
                    );
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(1)),
            Err(e) => {
                if let Some(skipped) = failures.allow() {
                    log::warn!("RealFlight relay: accept failed: {e}{}", mcs_util::log_throttle::skipped_note(skipped));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// One request from SITL to RealFlight and its reply back, turned; what held it up goes to
/// `watch`. Every connection to SITL ends with a reset, never a plain close (`close_after_sitl`).
fn exchange(client: TcpStream, upstream: SocketAddr, turn: &Turn, watch: &Watch) {
    match relay_one(&client, upstream, turn, watch) {
        Ok(Some(rf)) => {
            close_after_sitl(&client);
            close_after_realflight(rf);
        }
        // SITL gave up on a late answer: RealFlight's slowness, logged as such.
        Ok(None) => reset(&client),
        Err((trouble, e)) => {
            reset(&client);
            if watch.failed(trouble, &e).is_none() {
                log::debug!("RealFlight relay exchange ({trouble:?}): {e}");
            }
        }
    }
    watch.done(Instant::now());
}

/// The exchange itself: RealFlight's connection when SITL got the answer, `None` when SITL had
/// gone after a late one.
fn relay_one(mut client: &TcpStream, upstream: SocketAddr, turn: &Turn, watch: &Watch) -> Result<Option<TcpStream>, (Trouble, io::Error)> {
    let sitl = |e| (Trouble::NoRequest, e);
    client.set_nonblocking(false).map_err(sitl)?;
    client.set_nodelay(true).map_err(sitl)?;
    client.set_read_timeout(Some(IO_TIMEOUT)).map_err(sitl)?;
    // RealFlight is connected only once the request is here, so it gets each connection with its
    // request at once. SITL keeps a connection ready ahead of the one in use; connected to
    // RealFlight on accept, that spare could reach RealFlight first, and RealFlight (one request
    // at a time) would wait on it while SITL waits for the reply on the other: stalls of seconds.
    let request = read_message(&mut client).map_err(sitl)?;
    let asked = Instant::now();
    watch.asked(asked);
    let mut rf = TcpStream::connect_timeout(&upstream, IO_TIMEOUT).map_err(|e| (Trouble::NoConnect, e))?;
    let rf_err = |e| (Trouble::NoAnswer, e);
    rf.set_nodelay(true).map_err(rf_err)?;
    rf.set_read_timeout(Some(IO_TIMEOUT)).map_err(rf_err)?;
    rf.write_all(&request).map_err(rf_err)?;
    let reply = read_message(&mut rf).map_err(rf_err)?;
    let took = asked.elapsed();
    watch.answered(took);
    let reply = turn_reply(&reply, turn).unwrap_or(reply);
    match client.write_all(&reply) {
        Ok(()) => Ok(Some(rf)),
        Err(_) if took >= SLOW_ANSWER => Ok(None),
        Err(e) => Err((Trouble::SitlLeft, e)),
    }
}

/// Close SITL's connection without leaving it in TIME_WAIT. Whoever closes first keeps the
/// connection in TIME_WAIT (two minutes on Windows). SITL makes a new connection for each
/// exchange, hundreds a second, so its ephemeral ports (16,384) come round again well within
/// that: a port SITL picks while either side still holds it in TIME_WAIT costs SITL its
/// connection, or Windows retries it half a second later and the simulation stands still. So
/// wait for SITL to close (it does once it has read the reply), then reset the connection:
/// nothing is left waiting on either side, and the reply has already been read.
fn close_after_sitl(mut client: &TcpStream) {
    let _ = client.set_read_timeout(Some(Duration::from_millis(500)));
    let mut sink = [0u8; 256];
    while matches!(client.read(&mut sink), Ok(n) if n > 0) {}
    reset(client);
}

/// End a connection with a reset (SO_LINGER 0) when it is dropped: no TIME_WAIT on either side.
fn reset(s: &TcpStream) {
    #[cfg(target_arch = "wasm32")]
    let _ = s;
    #[cfg(not(target_arch = "wasm32"))]
    let _ = socket2::SockRef::from(s).set_linger(Some(Duration::ZERO));
}

/// Let RealFlight close first, as it does with SITL connected directly: RealFlight then keeps the
/// TIME_WAIT on its own port, not the relay on one of the ephemeral ports SITL draws from too.
fn close_after_realflight(mut rf: TcpStream) {
    let _ = rf.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 256];
    while matches!(rf.read(&mut sink), Ok(n) if n > 0) {}
}

/// Where an HTTP message's header ends and its body starts. SITL ends its request's lines with a
/// bare `\n` (its request is a C string written over several lines); RealFlight with `\r\n`.
fn header_end(buf: &[u8]) -> Option<(usize, usize)> {
    let crlf = find(buf, b"\r\n\r\n").map(|i| (i, i + 4));
    let lf = find(buf, b"\n\n").map(|i| (i, i + 2));
    match (crlf, lf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// One HTTP message: its header and as much body as its content length says.
fn read_message(s: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(8 * 1024);
    let mut chunk = [0u8; 8 * 1024];
    loop {
        if let Some((head, body_at)) = header_end(&buf) {
            let len = buf.get(..head).and_then(content_length).unwrap_or(0);
            if body_at + len > MAX_MESSAGE {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
            }
            if buf.len() >= body_at + len {
                return Ok(buf);
            }
        } else if buf.len() > MAX_MESSAGE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "header too large"));
        }
        let n = s.read(&mut chunk)?;
        // Closed before the whole message (a whole one returned above): an empty request would
        // leave RealFlight waiting for one.
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed before the whole message"));
        }
        buf.extend(chunk.iter().take(n));
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The `Content-Length` header's value (any case).
fn content_length(head: &[u8]) -> Option<usize> {
    std::str::from_utf8(head).ok()?.lines().find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.trim().eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
    })
}

/// The reply with RealFlight's world turned, its `Content-Length` set to the new body's; `None`
/// for a reply that carries no state (the other SOAP calls), passed on as it is.
fn turn_reply(reply: &[u8], turn: &Turn) -> Option<Vec<u8>> {
    let head_end = find(reply, b"\r\n\r\n")?;
    let head = std::str::from_utf8(reply.get(..head_end)?).ok()?;
    let body = std::str::from_utf8(reply.get(head_end + 4..)?).ok()?;
    let state = State::read(body)?;
    let angle = {
        let mut a = turn.angle.lock().unwrap_or_else(|e| e.into_inner());
        if a.is_none() || state.reset {
            let rf = state.heading_deg();
            let next = (turn.start_heading - rf).to_radians();
            if a.is_none() {
                log::info!(
                    "RealFlight's aircraft starts facing {rf:.0}° in RealFlight's world: turned by {:.0}°",
                    next.to_degrees().rem_euclid(360.0)
                );
            }
            *a = Some(next);
        }
        a.unwrap_or(0.0)
    };
    let body = state.turned(body, angle)?;
    let head: Vec<String> = head
        .split("\r\n")
        .map(|l| match l.split_once(':') {
            Some((name, _)) if name.trim().eq_ignore_ascii_case("content-length") => format!("{name}: {}", body.len()),
            _ => l.to_string(),
        })
        .collect();
    Some(format!("{}\r\n\r\n{body}", head.join("\r\n")).into_bytes())
}

/// Where a tag's value is in the body: `<tag>value<`.
fn value_at(body: &str, tag: &str) -> Option<(usize, usize, f64)> {
    let open = format!("<{tag}>");
    let start = body.find(&open)? + open.len();
    let end = start + body.get(start..)?.find('<')?;
    let v = body.get(start..end)?.trim().parse().ok()?;
    Some((start, end, v))
}

const QW: &str = "m-orientationQuaternion-W";
const QX: &str = "m-orientationQuaternion-X";
const QY: &str = "m-orientationQuaternion-Y";
const QZ: &str = "m-orientationQuaternion-Z";
const POS_X: &str = "m-aircraftPositionX-MTR";
const POS_Y: &str = "m-aircraftPositionY-MTR";
const VEL_U: &str = "m-velocityWorldU-MPS";
const VEL_V: &str = "m-velocityWorldV-MPS";
const WIND_X: &str = "m-windX-MPS";
const WIND_Y: &str = "m-windY-MPS";
const RESET: &str = "m-resetButtonHasBeenPressed";

/// The values of a reply that turn.
struct State {
    /// SITL's quaternion, body to NED: (W, Y, X, −Z) of RealFlight's.
    q: [f64; 4],
    reset: bool,
}

impl State {
    fn read(body: &str) -> Option<Self> {
        let v = |t| value_at(body, t).map(|x| x.2);
        let q = [v(QW)?, v(QY)?, v(QX)?, -v(QZ)?];
        // "true" / "false" (SITL reads both as 1 / 0).
        let reset = body
            .split_once(&format!("<{RESET}>"))
            .is_some_and(|(_, value)| value.trim_start().starts_with("true"));
        Some(Self { q, reset })
    }

    /// The aircraft's heading in RealFlight's world, degrees from its +Y axis.
    fn heading_deg(&self) -> f64 {
        let [w, x, y, z] = self.q;
        (2.0 * (w * z + x * y)).atan2(1.0 - 2.0 * (y * y + z * z)).to_degrees()
    }

    /// `body` with its world turned by `angle` (radians, clockwise seen from above). None: a value
    /// inside another one, which no whole reply has.
    fn turned(&self, body: &str, angle: f64) -> Option<String> {
        let (s2, c2) = (angle / 2.0).sin_cos();
        let [w, x, y, z] = self.q;
        // The turn about down, before the body's attitude: (c, 0, 0, s) ⊗ q.
        let q = [c2 * w - s2 * z, c2 * x - s2 * y, c2 * y + s2 * x, c2 * z + s2 * w];
        let (s, c) = angle.sin_cos();
        // (north, east) turned.
        let ne = |n: f64, e: f64| (n * c - e * s, n * s + e * c);
        let mut edits: Vec<(usize, usize, f64)> = vec![];
        let mut set = |tag: &str, v: f64| {
            if let Some((a, b, _)) = value_at(body, tag) {
                edits.push((a, b, v));
            }
        };
        set(QW, q[0]);
        set(QY, q[1]);
        set(QX, q[2]);
        set(QZ, -q[3]);
        let mut pair = |n_tag: &str, e_tag: &str| {
            if let (Some((_, _, n)), Some((_, _, e))) = (value_at(body, n_tag), value_at(body, e_tag)) {
                let (n, e) = ne(n, e);
                set(n_tag, n);
                set(e_tag, e);
            }
        };
        pair(POS_Y, POS_X);
        pair(VEL_U, VEL_V);
        pair(WIND_Y, WIND_X);
        edits.sort_by_key(|e| e.0);
        let mut out = String::with_capacity(body.len() + 64);
        let mut at = 0;
        for (a, b, v) in edits {
            out.push_str(body.get(at..a)?);
            out.push_str(&v.to_string());
            at = b;
        }
        out.push_str(body.get(at..)?);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reply as RealFlight sends it (the tags SITL reads, in its order; values trimmed).
    fn reply(q: [f64; 4], pos: (f64, f64), vel: (f64, f64), wind: (f64, f64), reset: bool) -> Vec<u8> {
        let [qx, qy, qz, qw] = q;
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><SOAP-ENV:Envelope><SOAP-ENV:Body><ReturnData><m-previousInputsState>\
             <m-selectedChannels>-1</m-selectedChannels><m-channelValues-0to1><item>0.5</item></m-channelValues-0to1>\
             </m-previousInputsState><m-aircraftState><m-airspeed-MPS>12.5</m-airspeed-MPS><m-azimuth-DEG>12</m-azimuth-DEG>\
             <m-aircraftPositionX-MTR>{}</m-aircraftPositionX-MTR><m-aircraftPositionY-MTR>{}</m-aircraftPositionY-MTR>\
             <m-velocityWorldU-MPS>{}</m-velocityWorldU-MPS><m-velocityWorldV-MPS>{}</m-velocityWorldV-MPS>\
             <m-velocityWorldW-MPS>-1</m-velocityWorldW-MPS><m-windX-MPS>{}</m-windX-MPS><m-windY-MPS>{}</m-windY-MPS>\
             <m-orientationQuaternion-X>{qx}</m-orientationQuaternion-X><m-orientationQuaternion-Y>{qy}</m-orientationQuaternion-Y>\
             <m-orientationQuaternion-Z>{qz}</m-orientationQuaternion-Z><m-orientationQuaternion-W>{qw}</m-orientationQuaternion-W>\
             <m-flightAxisControllerIsActive>true</m-flightAxisControllerIsActive>\
             <m-resetButtonHasBeenPressed>{reset}</m-resetButtonHasBeenPressed></m-aircraftState></ReturnData></SOAP-ENV:Body></SOAP-ENV:Envelope>",
            pos.0, pos.1, vel.0, vel.1, wind.0, wind.1
        );
        format!(
            "HTTP/1.1 200 OK\r\nServer: gSOAP/2.7\r\nContent-Type: text/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    /// RealFlight's quaternion (X, Y, Z, W) for a level aircraft heading `deg` in RealFlight's
    /// world: SITL's (W, Y, X, −Z) is a turn about down by `deg`.
    fn level(deg: f64) -> [f64; 4] {
        let (s, c) = (deg.to_radians() / 2.0).sin_cos();
        // SITL's q = (c, 0, 0, s) → RealFlight's W = c, Y = 0, X = 0, Z = −s.
        [0.0, 0.0, -s, c]
    }

    fn body_of(reply: &[u8]) -> String {
        let s = String::from_utf8(reply.to_vec()).unwrap();
        let (head, body) = s.split_once("\r\n\r\n").unwrap();
        assert_eq!(content_length(head.as_bytes()), Some(body.len()), "Content-Length follows the body");
        body.to_string()
    }

    fn val(body: &str, tag: &str) -> f64 {
        value_at(body, tag).unwrap().2
    }

    fn heading_of(body: &str) -> f64 {
        State::read(body).unwrap().heading_deg().rem_euclid(360.0)
    }

    fn turn(deg: f64) -> Turn {
        Turn {
            start_heading: deg,
            angle: Mutex::new(None),
        }
    }

    /// Superstition Field: RealFlight's aircraft starts facing 254° true, RealFlight's world says 41°.
    #[test]
    fn the_start_heading_becomes_the_one_asked_for() {
        let t = turn(254.0);
        let out = turn_reply(&reply(level(41.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), false), &t).unwrap();
        assert!((heading_of(&body_of(&out)) - 254.0).abs() < 1e-6);
        // Later replies keep the same turn: the aircraft turned 90° in RealFlight shows 344°.
        let out = turn_reply(&reply(level(131.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), false), &t).unwrap();
        assert!((heading_of(&body_of(&out)) - 344.0).abs() < 1e-6);
    }

    #[test]
    fn position_velocity_and_wind_turn_with_it() {
        // RealFlight's world turned 90° clockwise: its north (Y, U) becomes east.
        let t = turn(90.0);
        let out = turn_reply(&reply(level(0.0), (3.0, 10.0), (20.0, 5.0), (-1.0, 4.0), false), &t).unwrap();
        let b = body_of(&out);
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // Position: north = Y, east = X. (N 10, E 3) → (N −3, E 10).
        assert!(near(val(&b, POS_Y), -3.0) && near(val(&b, POS_X), 10.0));
        // Velocity: north = U, east = V. (N 20, E 5) → (N −5, E 20).
        assert!(near(val(&b, VEL_U), -5.0) && near(val(&b, VEL_V), 20.0));
        // Wind: north = Y, east = X. (N 4, E −1) → (N 1, E 4).
        assert!(near(val(&b, WIND_Y), 1.0) && near(val(&b, WIND_X), 4.0));
        // Unchanged: down speed, airspeed, what SITL doesn't read, the tags' order.
        assert_eq!(val(&b, "m-velocityWorldW-MPS"), -1.0);
        assert_eq!(val(&b, "m-airspeed-MPS"), 12.5);
        assert_eq!(val(&b, "m-azimuth-DEG"), 12.0);
        let order = |s: &str| [POS_X, POS_Y, VEL_U, WIND_X, QX, QW, RESET].map(|t| s.find(t).unwrap());
        assert!(order(&b).windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn roll_and_pitch_are_kept() {
        // Banked 30° right heading 41°: SITL's q = yaw ⊗ roll.
        let (sy, cy) = (41f64.to_radians() / 2.0).sin_cos();
        let (sr, cr) = (30f64.to_radians() / 2.0).sin_cos();
        let sitl = [cy * cr, cy * sr, sy * sr, sy * cr]; // (w, x, y, z)
        let rf = [sitl[2], sitl[1], -sitl[3], sitl[0]]; // X = y, Y = x, Z = −z, W = w
        let out = turn_reply(&reply(rf, (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), false), &turn(254.0)).unwrap();
        let b = body_of(&out);
        let s = State::read(&b).unwrap();
        let [w, x, y, z] = s.q;
        let roll = (2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y)).to_degrees();
        let pitch = (2.0 * (w * y - z * x)).asin().to_degrees();
        assert!((roll - 30.0).abs() < 1e-6, "{roll}");
        assert!(pitch.abs() < 1e-6, "{pitch}");
        assert!((s.heading_deg().rem_euclid(360.0) - 254.0).abs() < 1e-6);
    }

    #[test]
    fn a_reset_takes_the_turn_again() {
        let t = turn(254.0);
        turn_reply(&reply(level(41.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), false), &t).unwrap();
        // Another site picked in RealFlight, then reset: its start faces 100° in RealFlight's world.
        let out = turn_reply(&reply(level(100.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), true), &t).unwrap();
        assert!((heading_of(&body_of(&out)) - 254.0).abs() < 1e-6);
    }

    #[test]
    fn other_replies_pass_unchanged() {
        let r = b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n<ok>done</ok>".to_vec();
        assert!(turn_reply(&r, &turn(254.0)).is_none());
    }

    fn watch() -> Watch {
        Watch::new("127.0.0.1:18083".parse().unwrap(), Arc::new(AtomicBool::new(false)))
    }

    #[test]
    fn a_late_or_missing_answer_is_put_on_realflight() {
        let w = watch();
        assert_eq!(w.answered(Duration::from_millis(3)), None);
        let line = w.answered(Duration::from_millis(1800)).unwrap();
        assert!(line.contains("RealFlight took 1.8 s to answer SITL"), "{line}");
        // The next within 10 s is counted, not logged.
        assert_eq!(w.answered(Duration::from_millis(900)), None);
        let line = w.failed(Trouble::NoAnswer, &io::Error::from(io::ErrorKind::TimedOut)).unwrap();
        assert!(line.contains("RealFlight didn't answer SITL within 2 s"), "{line}");
        let line = w.failed(Trouble::NoConnect, &io::Error::from(io::ErrorKind::ConnectionRefused)).unwrap();
        assert!(line.contains("can't reach RealFlight Link at 127.0.0.1:18083"), "{line}");
        assert_eq!(
            w.summary().unwrap(),
            "RealFlight relay stopped after 3 exchanges: 2 failed, 2 slow (longest answer 1.8 s)"
        );
    }

    #[test]
    fn a_quiet_sitl_is_put_on_sitl() {
        let w = watch();
        let t0 = Instant::now();
        // At startup SITL waits for MCS after its first request: not trouble.
        w.done(t0);
        assert_eq!(w.asked(t0 + Duration::from_secs(3)), None);
        for _ in 0..WARMED_UP {
            w.answered(Duration::from_millis(2));
        }
        assert_eq!(w.asked(t0 + Duration::from_millis(5)), None);
        let line = w.asked(t0 + Duration::from_millis(2500)).unwrap();
        assert!(
            line.contains("SITL asked RealFlight nothing for 2.5 s: SITL stood still, not RealFlight"),
            "{line}"
        );
        let line = w.failed(Trouble::NoRequest, &io::Error::from(io::ErrorKind::TimedOut)).unwrap();
        assert!(line.contains("SITL connected but sent no request within 2 s"), "{line}");
    }

    #[test]
    fn sitl_closing_or_the_relay_stopping_is_not_trouble() {
        let w = watch();
        for kind in [io::ErrorKind::UnexpectedEof, io::ErrorKind::ConnectionReset, io::ErrorKind::ConnectionAborted] {
            assert_eq!(w.failed(Trouble::NoRequest, &io::Error::from(kind)), None);
        }
        assert_eq!(w.summary(), None, "nothing relayed, nothing failed");
        w.answered(Duration::from_millis(4));
        assert_eq!(
            w.summary().unwrap(),
            "RealFlight relay stopped after 1 exchange, all answered in time (longest 0.00 s)"
        );
        w.stop.store(true, Ordering::Relaxed);
        assert_eq!(w.answered(Duration::from_secs(1)), None);
        assert_eq!(w.failed(Trouble::NoAnswer, &io::Error::from(io::ErrorKind::TimedOut)), None);
    }

    /// One exchange between a fake SITL and a fake RealFlight that answers after `delay`, through
    /// the relay, on 127.0.0.1 ports of their own: (what RealFlight got, what SITL got, the relay,
    /// the request sent).
    fn relay_once(delay: Duration) -> (Vec<u8>, Vec<u8>, Relay, String) {
        let rf = TcpListener::bind("127.0.0.1:0").unwrap();
        let rf_addr = rf.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = rf.accept().unwrap();
            s.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
            let req = read_message(&mut s).unwrap();
            std::thread::sleep(delay);
            s.write_all(&reply(level(41.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), false)).unwrap();
            req
        });
        // A port of its own, so the test never meets a RealFlight on this PC.
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let relay = Relay::start_on(&[Ipv4Addr::LOCALHOST], free, rf_addr, 254.0).unwrap();
        let mut sitl = TcpStream::connect(relay.addr()).unwrap();
        sitl.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        let body = "<soap:Envelope><ExchangeData/></soap:Envelope>";
        // As SITL writes it: lines ended with a bare \n.
        let request = format!(
            "POST / HTTP/1.1\nsoapaction: 'ExchangeData'\ncontent-length: {}\ncontent-type: text/xml;charset='UTF-8'\nConnection: Keep-Alive\n\n{body}",
            body.len()
        );
        sitl.write_all(request.as_bytes()).unwrap();
        let got = read_message(&mut sitl).unwrap();
        drop(sitl);
        (server.join().unwrap(), got, relay, request)
    }

    #[test]
    fn relays_a_request_and_its_turned_reply() {
        let (at_rf, got, _relay, request) = relay_once(Duration::ZERO);
        assert_eq!(at_rf, request.as_bytes(), "the request reaches RealFlight unchanged");
        assert!((heading_of(&body_of(&got)) - 254.0).abs() < 1e-6);
    }

    #[test]
    fn a_late_answer_still_reaches_sitl_and_is_counted() {
        let (_, got, relay, _) = relay_once(Duration::from_millis(700));
        assert!((heading_of(&body_of(&got)) - 254.0).abs() < 1e-6);
        let w = &relay.watch;
        assert_eq!((w.exchanges.load(Ordering::Relaxed), w.slow.load(Ordering::Relaxed)), (1, 1));
        assert!(w.longest_ms.load(Ordering::Relaxed) >= 700);
    }
}
