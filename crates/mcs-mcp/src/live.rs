//! The mission open in MCS. MCS listens on this PC only (127.0.0.1, a free port) while the user
//! allows it, and says in a file of the user's own folder where, with a secret made anew each time.
//! `mcs-mcp` reads that file: whoever can't read it can't ask.
//!
//! A connection is one call: a line of JSON each way. MCS takes calls between two frames
//! ([`Server::serve`]); one whose asker stopped waiting is never done.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mcs_mission::missionfile::PlanFile;
use mcs_planner::plan::Plan;
use mcs_util::sync::lock;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::ops::{self, Call, Ground};

const VERSION: u32 = 1;
const MAX_LINE: u64 = 8 << 20;
const MAX_CONNECTIONS: usize = 8;
const TIMEOUT: Duration = Duration::from_secs(10);
/// For MCS to take a call, and then to finish it.
const TO_TAKE: Duration = Duration::from_secs(10);
const TO_FINISH: Duration = Duration::from_secs(60);
/// How long the check over the terrain is waited for.
const GROUND_WAIT: Duration = Duration::from_secs(20);
/// Not a tool: the whole mission, for a copy.
const DOCUMENT: &str = "document";

/// Where MCS says how to reach it. `MCS_MCP_FILE` names another file (trial runs, tests).
pub fn file() -> Option<PathBuf> {
    let own = std::env::var_os("MCS_MCP_FILE").map(PathBuf::from);
    own.or_else(|| Some(mcs_util::app_dir::app_dir()?.join("mcp.json")))
}

#[derive(Serialize, Deserialize)]
struct Door {
    version: u32,
    port: u16,
    secret: String,
}

#[derive(Serialize, Deserialize)]
struct Knock {
    secret: String,
    call: Call,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    Ok(Value),
    Error(String),
}

// ---------------------------------------------------------------- in MCS

const WAITING: u8 = 0;
const TAKEN: u8 = 1;
const GIVEN_UP: u8 = 2;

/// A call on its way to MCS, which owes it an answer.
struct Request {
    call: Call,
    state: Arc<AtomicU8>,
    to: SyncSender<Result<Value, String>>,
}

impl Request {
    fn answer(self, with: Result<Value, String>) {
        let _ = self.to.try_send(with);
    }
}

struct Shared {
    secret: String,
    calls: SyncSender<Request>,
    wake: Box<dyn Fn() + Send + Sync>,
    open: AtomicUsize,
    closed: AtomicBool,
}

/// MCS's end. Dropped, it closes and takes its file away.
pub struct Server {
    shared: Arc<Shared>,
    calls: Mutex<Receiver<Request>>,
    at: SocketAddr,
    file: PathBuf,
    /// In its revisions: one read from an MCS closed since never fits.
    tag: String,
}

#[cfg(not(target_arch = "wasm32"))]
fn secret() -> io::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Nothing listens in a browser.
#[cfg(target_arch = "wasm32")]
fn secret() -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Held while the file is written, or checked and removed: a server closing beside a new one that
/// starts must not take the new one's file away.
static DOOR: Mutex<()> = Mutex::new(());

/// Only the user may read it: on Windows the folder sees to that.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Made anew, so an old one's rights aren't kept.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(text.as_bytes())
    }
    #[cfg(not(unix))]
    std::fs::write(path, text)
}

impl Server {
    /// Writes a file: not on the UI thread. `wake`: a call is waiting for [`Server::serve`].
    pub fn start(file: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let own = secret()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let at = listener.local_addr()?;
        let (tx, rx) = sync_channel(MAX_CONNECTIONS);
        let shared = Arc::new(Shared {
            secret: own.clone(),
            calls: tx,
            wake: Box::new(wake),
            open: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
        });
        let s = shared.clone();
        thread::Builder::new().name("mcp".into()).spawn(move || accept(&listener, &s))?;
        let server = Self {
            shared,
            calls: Mutex::new(rx),
            at,
            file,
            tag: secret()?.chars().take(8).collect(),
        };
        let door = Door {
            version: VERSION,
            port: at.port(),
            secret: own,
        };
        let door = serde_json::to_string(&door)?;
        // Let go before `server` is dropped, if it can't be written.
        let written = {
            let _door = lock(&DOOR);
            write_private(&server.file, &door)
        };
        written.map(|()| server)
    }

    /// The next call that is still waited for; never waits.
    fn next(&self) -> Option<Request> {
        let calls = lock(&self.calls);
        while let Ok(r) = calls.try_recv() {
            if r.state.compare_exchange(WAITING, TAKEN, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                return Some(r);
            }
        }
        None
    }

    /// Do every call that waits, in the plan open in MCS. `ground`: what is known of the terrain under
    /// it. What was changed, by the undo steps' names.
    pub fn serve(&self, plan: &mut Plan, ground: impl Fn(&Plan) -> Ground) -> Vec<String> {
        let mut done = Vec::new();
        while let Some(r) = self.next() {
            let answer = self.run(plan, &r.call, &ground);
            if answer.as_ref().is_ok_and(|a| a.get("changed") == Some(&Value::Bool(true))) {
                let undone = answer.as_ref().ok().and_then(|a| a.get("undone")).and_then(Value::as_str);
                done.push(match undone {
                    Some(what) => format!("{what}: undone"),
                    None => plan.next_steps()[0].unwrap_or_default().to_string(),
                });
            }
            r.answer(answer);
        }
        done
    }

    fn run(&self, plan: &mut Plan, call: &Call, ground: impl Fn(&Plan) -> Ground) -> Result<Value, String> {
        if call.tool == DOCUMENT {
            return Ok(json!({ "plan": plan.file(), "family": plan.family }));
        }
        let ground = if call.tool == "check_mission" { ground(plan) } else { Ground::Unknown };
        let mut out = ops::run(plan, call, &self.revision(plan), true, &ground)?;
        crate::put(&mut out, "revision", json!(self.revision(plan)));
        Ok(out)
    }

    /// Of the three lists as they are now, in this run of MCS.
    fn revision(&self, plan: &Plan) -> String {
        let [mission, fence, rally] = plan.revisions();
        format!("{}-{mission}-{fence}-{rally}", self.tag)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        {
            let _door = lock(&DOOR);
            // Another MCS, or a newer server of this one, may have put its own there since.
            let ours = std::fs::read_to_string(&self.file).is_ok_and(|t| t.contains(&self.shared.secret));
            if ours && let Err(e) = std::fs::remove_file(&self.file) {
                log::warn!("{} is left: {e}", self.file.display());
            }
        }
        // It waits for a connection: here is one.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.closed.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if shared.open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.open.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let s = shared.clone();
        let spawned = thread::Builder::new().name("mcp-call".into()).spawn(move || {
            let _ = catch_unwind(AssertUnwindSafe(|| handle(&stream, &s)));
            s.open.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            shared.open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn read_line(stream: &TcpStream) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(MAX_LINE)).read_line(&mut line)?;
    if line.ends_with('\n') {
        Ok(line)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Alike however many of the first characters are right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn handle(mut stream: &TcpStream, s: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    // Anything else, such as a web page's request, gets no answer.
    let Ok(knock) = serde_json::from_str::<Knock>(&read_line(stream)?) else {
        return Ok(());
    };
    if !same(&knock.secret, &s.secret) || s.closed.load(Ordering::SeqCst) {
        return Ok(());
    }
    let answer = match pass_on(knock.call, s) {
        Ok(v) => Answer::Ok(v),
        Err(e) => Answer::Error(e),
    };
    writeln!(stream, "{}", serde_json::to_string(&answer)?)?;
    stream.flush()
}

fn pass_on(call: Call, s: &Shared) -> Result<Value, String> {
    let (to, answer) = sync_channel(1);
    let state = Arc::new(AtomicU8::new(WAITING));
    let request = Request {
        call,
        state: state.clone(),
        to,
    };
    s.calls.try_send(request).map_err(|_| "MCS is busy: try again.")?;
    (s.wake)();
    let stopped = || "MCS could not finish this call: read the mission to see how it is now.".to_string();
    match answer.recv_timeout(TO_TAKE) {
        Ok(a) => return a,
        Err(RecvTimeoutError::Disconnected) => return Err(stopped()),
        Err(RecvTimeoutError::Timeout) => {}
    }
    if state.compare_exchange(WAITING, GIVEN_UP, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        return Err("MCS didn't answer, and nothing was changed: try again.".into());
    }
    answer.recv_timeout(TO_FINISH).unwrap_or_else(|_| Err(stopped()))
}

// ---------------------------------------------------------------- in mcs-mcp

const NOT_THERE: &str = "MCS isn't reachable. Ask the user to start MCS and turn on SETTINGS > AI assistants, or work on a .mission file.";

/// Have MCS do it. Waits for the answer, and for a check for the terrain.
pub fn ask(call: &Call) -> Result<Value, String> {
    let file = file().ok_or(NOT_THERE)?;
    let end = Instant::now() + GROUND_WAIT;
    loop {
        let a = ask_at(&file, call)?;
        if a.get("terrain").and_then(Value::as_str) != Some("checking") || Instant::now() >= end {
            return Ok(a);
        }
        thread::sleep(Duration::from_millis(400));
    }
}

/// The whole mission as a file holds it, and the vehicle family it is for.
pub fn document() -> Result<(PlanFile, u8), String> {
    let v = ask(&Call {
        tool: DOCUMENT.into(),
        args: Map::new(),
        ..Default::default()
    })?;
    let bad = |e: serde_json::Error| format!("MCS answered something else: {e}. Is it another version?");
    let plan = PlanFile::deserialize(v.get("plan").unwrap_or(&json!(null))).map_err(bad)?;
    let family = u8::deserialize(v.get("family").unwrap_or(&json!(null))).map_err(bad)?;
    Ok((plan, family))
}

/// One call to the MCS that wrote `file`.
pub fn ask_at(file: &Path, call: &Call) -> Result<Value, String> {
    let door: Door = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or(NOT_THERE)?;
    if door.version != VERSION {
        return Err("The running MCS is another version than this mcs-mcp: use the one in its own bin folder.".into());
    }
    // Left by an MCS that was stopped: nobody is there, or somebody who doesn't answer.
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, door.port));
    let mut stream = TcpStream::connect_timeout(&at, Duration::from_secs(2)).map_err(|_| NOT_THERE)?;
    let knock = Knock {
        secret: door.secret,
        call: call.clone(),
    };
    let sent = serde_json::to_string(&knock).map_err(|e| e.to_string())?;
    let lost = |e: io::Error| format!("The connection to MCS broke ({e}): read the mission to see how it is now.");
    stream.set_write_timeout(Some(TIMEOUT)).map_err(lost)?;
    stream.set_read_timeout(Some(TO_TAKE + TO_FINISH + TIMEOUT)).map_err(lost)?;
    stream.write_all(format!("{sent}\n").as_bytes()).map_err(lost)?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(lost)?;
    if line.is_empty() {
        return Err(NOT_THERE.into());
    }
    match serde_json::from_str(&line).map_err(|e| format!("MCS answered something else: {e}"))? {
        Answer::Ok(v) => Ok(v),
        Answer::Error(e) => Err(e),
    }
}
