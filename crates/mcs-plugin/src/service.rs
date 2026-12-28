//! A plugin's service: its program kept running beside MCS, talking to it in JSON, one object per
//! line (UTF-8), on its standard input and output. Same supervision as a run (no window,
//! below-normal priority, kill-on-close job), no time limit.
//!
//! MCS never waits on a service:
//! * Everything for it goes through an outbox written by its own thread: a slot per topic where the
//!   newest value replaces the one not sent yet (telemetry, the mission), and a short queue for the
//!   rest (oldest dropped when full). A service that stops reading blocks only that thread.
//! * Its output is read on its own threads; a message line is capped at [`MAX_MESSAGE`] bytes.
//!
//! # Protocol 2
//!
//! MCS → service (stdin):
//!
//! | `type` | |
//! |---|---|
//! | `hello` | first: `protocol`, `plugin` (id), `granted` (permissions), `params` (SI) |
//! | `telemetry` | `vehicles`: every vehicle's state, at the rate it subscribed (≤ [`MAX_HZ`]), newest only |
//! | `mission` | `mission`: the PLAN mission when it changes (`null`: none) |
//! | `uiAction` | `id`, `revision`, `value`: what the user did in its panel (`crate::view`); no `value`: a button |
//! | `show` | the user asked for its own window: open it, or bring it to the front |
//! | `pageOpened` | a page of its connected and knows nothing yet |
//! | `page` | `data`: what a page of its sent (`crate::pages`) |
//! | `markerMoved` | `id`, `lat`, `lon`: the user dragged one of its markers |
//! | `refused` | `what`, `why`: a message it sent was refused (e.g. a permission not granted) |
//! | `commandResult` | `id` (its own), `what`, `ok`, `detail`, `mission` (`readMission`): what became of a `command` |
//! | `stop` | exit now; killed after [`STOP_GRACE`] |
//!
//! Service → MCS (stdout), see [`FromPlugin`]. Any other line is logged as its output.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::process::{Child, ChildStdin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::manifest::PluginPermission;
use crate::run::{self, MAX_LINE, RunSpec, Stream, Supervisor};

/// Longest message line a service may send (bytes): room for a map overlay.
pub const MAX_MESSAGE: usize = 1 << 20;
/// Messages waiting for a service that isn't reading (beyond the newest per topic).
const QUEUE: usize = 64;
/// After `stop`, how long a service has to exit before it is killed.
pub const STOP_GRACE: Duration = Duration::from_secs(2);
/// Telemetry rates a service can ask for (per second).
pub const MAX_HZ: f64 = 10.0;
pub const MIN_HZ: f64 = 0.2;
const DEFAULT_HZ: f64 = 2.0;

/// What a service can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    Telemetry,
    Mission,
}

impl Topic {
    /// The permission it needs.
    pub fn permission(self) -> PluginPermission {
        match self {
            Topic::Telemetry => PluginPermission::Telemetry,
            Topic::Mission => PluginPermission::Mission,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    #[default]
    Info,
    Warn,
}

/// A message from a service (its stdout).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromPlugin {
    /// Send these from now on (replaces an earlier subscribe); `hz` for telemetry (default 2).
    Subscribe {
        topics: Vec<Topic>,
        #[serde(default)]
        hz: Option<f64>,
    },
    /// One line about what it is doing, shown in SETTINGS > Plugins and its panels.
    Status {
        text: String,
    },
    /// A line for MCS's system log.
    Log {
        #[serde(default)]
        level: LogLevel,
        text: String,
    },
    /// Its panel from now on (`crate::view`; `null` empties it), checked by the app.
    View {
        view: serde_json::Value,
    },
    /// To its pages in the browser, as `{ type: "service", data }`.
    Page {
        data: serde_json::Value,
    },
    /// Shapes on the maps (a GeoJSON FeatureCollection, Feature or geometry; `null` removes it).
    /// Styled by simplestyle properties: `stroke`, `stroke-width`, `stroke-opacity`, `fill`,
    /// `fill-opacity`, `marker-color`, `title`. Needs `map`.
    Overlay {
        id: String,
        geojson: Option<serde_json::Value>,
    },
    /// A point on the maps, draggable if asked (`markerMoved` comes back). Needs `map`.
    Marker {
        id: String,
        lat: f64,
        lon: f64,
        #[serde(default)]
        label: String,
        #[serde(default)]
        draggable: bool,
    },
    RemoveMarker {
        id: String,
    },
    /// A vehicle command: `kind`, `params`, optional `id` (echoed in `commandResult`), `sysid`
    /// (default: the vehicle selected in MCS) and `mission` (for `writeMission`). Checked by the
    /// app, which knows the commands. Needs `command`.
    Command {
        #[serde(flatten)]
        command: serde_json::Map<String, serde_json::Value>,
    },
}

/// What a line from a service is.
#[derive(Debug, PartialEq)]
pub enum Line {
    Message(FromPlugin),
    /// Not JSON: log it as its output.
    Text(String),
    /// JSON that isn't a message this MCS knows (why).
    Bad(String),
}

pub fn parse(line: &str) -> Line {
    let t = line.trim();
    if !t.starts_with('{') {
        return Line::Text(line.to_string());
    }
    match serde_json::from_str::<FromPlugin>(t) {
        Ok(m) => Line::Message(m),
        Err(e) => {
            let start: String = t.chars().take(80).collect();
            Line::Bad(format!("{e} in {start}"))
        }
    }
}

/// A telemetry rate asked for, kept within [`MIN_HZ`]..=[`MAX_HZ`].
pub fn clamp_hz(hz: Option<f64>) -> f64 {
    hz.filter(|h| h.is_finite()).unwrap_or(DEFAULT_HZ).clamp(MIN_HZ, MAX_HZ)
}

#[derive(Default)]
struct Outbox {
    /// Newest per topic, not sent yet.
    latest: BTreeMap<Topic, String>,
    queue: VecDeque<String>,
    dropped: u64,
    closed: bool,
}

struct Inner {
    child: Mutex<Child>,
    out: Mutex<Outbox>,
    wake: Condvar,
    exited: AtomicBool,
}

/// A running service. Dropping it stops the service.
pub struct Service {
    inner: Arc<Inner>,
}

impl Supervisor {
    /// Start a service (`spec.timeout` is not used). `on_line` gets each line it prints, on a
    /// thread of its own; `on_exit` its exit code once it has exited (whoever ended it).
    pub fn start_service(
        &self,
        spec: &RunSpec,
        mut on_line: impl FnMut(Stream, String) + Send + 'static,
        on_exit: impl FnOnce(Option<i32>) + Send + 'static,
    ) -> Result<Service, String> {
        let mut child = self.spawn(spec, true)?;
        let Some(stdin) = child.stdin.take() else {
            run::kill(&mut child);
            return Err("the plugin's input could not be opened".into());
        };
        let (tx, rx) = mpsc::sync_channel::<(Stream, String)>(256);
        if let Some(p) = child.stdout.take() {
            run::spawn_reader(p, Stream::Stdout, MAX_MESSAGE, tx.clone());
        }
        if let Some(p) = child.stderr.take() {
            run::spawn_reader(p, Stream::Stderr, MAX_LINE, tx.clone());
        }
        drop(tx);
        let inner = Arc::new(Inner {
            child: Mutex::new(child),
            out: Mutex::new(Outbox::default()),
            wake: Condvar::new(),
            exited: AtomicBool::new(false),
        });

        let w = inner.clone();
        thread::Builder::new()
            .name("plugin-service-in".into())
            .spawn(move || write_loop(&w, stdin))
            .map_err(|e| e.to_string())?;

        let d = inner.clone();
        thread::Builder::new()
            .name("plugin-service".into())
            .spawn(move || {
                let code = loop {
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok((stream, line)) => on_line(stream, line),
                        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                            let exited = d.child.lock().unwrap_or_else(PoisonError::into_inner).try_wait();
                            match exited {
                                Ok(Some(status)) => break status.code(),
                                Ok(None) => {}
                                Err(_) => break None,
                            }
                        }
                    }
                };
                // What it printed just before exiting (not waiting on pipes a leftover child holds).
                let until = Instant::now() + Duration::from_secs(1);
                while let Ok((stream, line)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    on_line(stream, line);
                }
                d.exited.store(true, Ordering::SeqCst);
                close(&d);
                on_exit(code);
            })
            .map_err(|e| e.to_string())?;
        Ok(Service { inner })
    }
}

fn close(inner: &Inner) {
    inner.out.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
    inner.wake.notify_all();
}

fn write_loop(inner: &Inner, mut stdin: ChildStdin) {
    loop {
        let line = {
            let mut out = inner.out.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(l) = out.queue.pop_front() {
                    break Some(l);
                }
                if let Some(topic) = out.latest.keys().next().copied() {
                    break out.latest.remove(&topic);
                }
                if out.closed {
                    break None;
                }
                out = inner.wake.wait(out).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Some(line) = line else { break };
        if stdin
            .write_all(line.as_bytes())
            .and_then(|_| stdin.write_all(b"\n"))
            .and_then(|_| stdin.flush())
            .is_err()
        {
            break;
        }
    }
    // Dropping stdin closes it: the service sees the end of its input.
}

impl Service {
    /// Queue a message for it (never waits; the oldest is dropped when it isn't reading).
    pub fn send(&self, msg: &serde_json::Value) {
        let mut out = self.inner.out.lock().unwrap_or_else(PoisonError::into_inner);
        if out.closed {
            return;
        }
        if out.queue.len() >= QUEUE {
            out.queue.pop_front();
            out.dropped += 1;
        }
        out.queue.push_back(msg.to_string());
        drop(out);
        self.inner.wake.notify_all();
    }

    /// The newest message on `topic`, replacing one not sent yet.
    pub fn set_latest(&self, topic: Topic, msg: &serde_json::Value) {
        let mut out = self.inner.out.lock().unwrap_or_else(PoisonError::into_inner);
        if out.closed {
            return;
        }
        out.latest.insert(topic, msg.to_string());
        drop(out);
        self.inner.wake.notify_all();
    }

    /// Messages dropped because it wasn't reading.
    pub fn dropped(&self) -> u64 {
        self.inner.out.lock().unwrap_or_else(PoisonError::into_inner).dropped
    }

    pub fn running(&self) -> bool {
        !self.inner.exited.load(Ordering::SeqCst)
    }

    /// Ask it to exit (`stop`), killed after [`STOP_GRACE`]; returns at once.
    pub fn stop(&self) {
        if !self.running() {
            return;
        }
        self.send(&serde_json::json!({ "type": "stop" }));
        close(&self.inner);
        let inner = self.inner.clone();
        let _ = thread::Builder::new().name("plugin-service-stop".into()).spawn(move || {
            let until = Instant::now() + STOP_GRACE;
            while Instant::now() < until && !inner.exited.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
            }
            if !inner.exited.load(Ordering::SeqCst) {
                run::kill(&mut inner.child.lock().unwrap_or_else(PoisonError::into_inner));
            }
        });
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_messages_text_or_bad() {
        assert_eq!(
            parse(r#"{"type":"subscribe","topics":["telemetry"],"hz":50}"#),
            Line::Message(FromPlugin::Subscribe {
                topics: vec![Topic::Telemetry],
                hz: Some(50.0)
            })
        );
        assert_eq!(
            parse(r#" {"type":"log","text":"hi"}"#),
            Line::Message(FromPlugin::Log {
                level: LogLevel::Info,
                text: "hi".into()
            })
        );
        assert_eq!(parse("Loading terrain"), Line::Text("Loading terrain".into()));
        assert!(matches!(parse(r#"{"type":"launch","what":"missiles"}"#), Line::Bad(_)));
        assert_eq!(clamp_hz(Some(50.0)), MAX_HZ);
        assert_eq!(clamp_hz(Some(0.0)), MIN_HZ);
        assert_eq!(clamp_hz(None), DEFAULT_HZ);
    }

    #[test]
    fn a_command_keeps_its_fields_for_the_app() {
        let Line::Message(FromPlugin::Command { command }) = parse(r#"{"type":"command","id":"a1","kind":"setMode","params":{"mode":"RTL"}}"#) else {
            panic!("a command")
        };
        assert_eq!(command.get("id"), Some(&serde_json::json!("a1")));
        assert_eq!(command.get("params"), Some(&serde_json::json!({ "mode": "RTL" })));
        assert!(!command.contains_key("type"));
    }
}
