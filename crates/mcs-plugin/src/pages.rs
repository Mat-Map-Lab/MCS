//! A plugin's pages for the user's own browser: a small web server on this PC only (127.0.0.1, a
//! free port), one per plugin, so that each has an origin of its own. A page talks to its plugin's
//! service and to nothing else of MCS: what it wants from a vehicle or a map, the service asks for,
//! within its permissions.
//!
//! What keeps other pages and programs out:
//! * every address starts with a random secret, made anew each time the server starts;
//! * `Host` must be this server (a name that leads here is refused: DNS rebinding);
//! * a message must come from this server's own pages (`Origin`);
//! * pages may load nothing from elsewhere (Content-Security-Policy), nor be put in a frame.
//!
//! Under `/<secret>/`: `page/…` (the folder of the plugin's page), `run/…` (that of the last run's
//! result), `mcs.js` (what a page connects with), `events` (server-sent events) and `send`.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::paths;
use crate::service::MAX_MESSAGE;

const MAX_CONNECTIONS: usize = 32;
/// Pages connected at once. A browser opens six connections to a server at most: some are left for
/// files and messages.
const MAX_PAGES: usize = 4;
/// Messages waiting for a page that isn't reading; more are dropped.
const QUEUE: usize = 64;
const MAX_HEAD: u64 = 16 * 1024;
const MAX_FILE: u64 = 64 << 20;
const TIMEOUT: Duration = Duration::from_secs(15);
/// A page that is gone is noticed by writing to it.
const PING: Duration = Duration::from_secs(10);

const CSP: &str = "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; \
    base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The folders served.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub page: Option<PathBuf>,
    pub run: Option<PathBuf>,
}

/// What pages say.
#[derive(Debug, PartialEq)]
pub enum FromPage {
    /// One connected: it knows nothing yet.
    Opened,
    Message(Value),
}

type Hear = Box<dyn Fn(FromPage) -> Result<(), String> + Send + Sync>;

struct Shared {
    folders: Folders,
    /// "127.0.0.1:port".
    host: String,
    secret: String,
    init: Mutex<String>,
    pages: Mutex<Vec<SyncSender<Arc<str>>>>,
    open: AtomicUsize,
    closed: AtomicBool,
    hear: Hear,
}

/// The server of one plugin's pages. Dropped, it closes and its pages are told nothing more.
pub struct Pages {
    shared: Arc<Shared>,
    at: SocketAddr,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(not(target_arch = "wasm32"))]
fn secret() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A browser build has no plugins.
#[cfg(target_arch = "wasm32")]
fn secret() -> io::Result<String> {
    Err(io::ErrorKind::Unsupported.into())
}

impl Pages {
    /// `init`: the first message each page gets. `hear` is called on a connection's own thread;
    /// what it answers with an error is told to the page.
    pub fn start(folders: Folders, init: &Value, hear: impl Fn(FromPage) -> Result<(), String> + Send + Sync + 'static) -> io::Result<Self> {
        let secret = secret()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let at = listener.local_addr()?;
        let shared = Arc::new(Shared {
            folders,
            host: at.to_string(),
            secret,
            init: Mutex::new(init.to_string()),
            pages: Mutex::default(),
            open: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            hear: Box::new(hear),
        });
        let s = shared.clone();
        thread::Builder::new().name("plugin-pages".into()).spawn(move || accept(&listener, &s))?;
        Ok(Self { shared, at })
    }

    pub fn folders(&self) -> &Folders {
        &self.shared.folders
    }

    /// The address of a file in the page's folder.
    pub fn page_url(&self, file: &str) -> String {
        self.url("page", file)
    }

    /// The address of a file in the run's folder.
    pub fn run_url(&self, file: &str) -> String {
        self.url("run", file)
    }

    fn url(&self, folder: &str, file: &str) -> String {
        format!("http://{}/{}/{folder}/{file}", self.shared.host, self.shared.secret)
    }

    /// To every page connected; never waits.
    pub fn send(&self, msg: &Value) {
        self.shared.tell(&msg.to_string());
    }

    /// What a page is told first; those connected are told too when it changed.
    pub fn set_init(&self, init: &Value) {
        let text = init.to_string();
        let mut now = lock(&self.shared.init);
        if *now != text {
            now.clone_from(&text);
            drop(now);
            self.shared.tell(&text);
        }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        lock(&self.shared.pages).clear();
        // It waits for a connection: here is one.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
    }
}

impl Shared {
    fn tell(&self, text: &str) {
        let text: Arc<str> = text.into();
        lock(&self.pages).retain(|p| !matches!(p.try_send(text.clone()), Err(std::sync::mpsc::TrySendError::Disconnected(_))));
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
        let spawned = thread::Builder::new().name("plugin-page".into()).spawn(move || {
            let last = stream.try_clone();
            let _ = catch_unwind(AssertUnwindSafe(|| handle(stream, &s)));
            if let Ok(last) = last {
                finish(&last);
            }
            s.open.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            shared.open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Say that was all, and wait for the page to hang up. Closed at once, Windows sometimes resets the
/// connection, and the answer is lost.
fn finish(stream: &TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = io::copy(&mut stream.take(MAX_HEAD), &mut io::sink());
}

#[derive(Default)]
struct Request {
    method: String,
    target: String,
    host: String,
    origin: String,
    json: bool,
    length: Option<usize>,
}

fn read_head(reader: &mut impl BufRead) -> Option<Request> {
    let mut head = reader.take(MAX_HEAD);
    let mut line = String::new();
    head.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let mut r = Request {
        method: parts.next()?.into(),
        target: parts.next()?.into(),
        ..Default::default()
    };
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    loop {
        line.clear();
        // Ended, or too long, before the blank line.
        if head.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let Some((name, value)) = line.trim_end().split_once(':') else {
            return line.trim_end().is_empty().then_some(r);
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => r.host = value.into(),
            "origin" => r.origin = value.into(),
            "content-type" => r.json = value.split(';').next().is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json")),
            "content-length" => r.length = Some(value.parse().ok()?),
            _ => {}
        }
    }
}

fn answer(out: &mut impl Write, status: &str, kind: &str, body: &[u8]) -> io::Result<()> {
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {CSP}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    out.write_all(body)?;
    out.flush()
}

fn say(out: &mut impl Write, status: &str, text: &str) -> io::Result<()> {
    answer(out, status, "text/plain; charset=utf-8", text.as_bytes())
}

fn handle(stream: TcpStream, s: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut out = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let Some(r) = read_head(&mut reader) else {
        return say(&mut out, "400 Bad Request", "Bad request");
    };
    let path = r.target.split(['?', '#']).next().unwrap_or_default();
    let within = path
        .strip_prefix('/')
        .and_then(|p| p.strip_prefix(s.secret.as_str()))
        .and_then(|p| p.strip_prefix('/'));
    let Some(within) = within.filter(|_| r.host == s.host) else {
        return say(&mut out, "404 Not Found", "Not found");
    };
    match (r.method.as_str(), within) {
        ("GET", "events") => events(&mut out, s),
        ("GET", "mcs.js") => answer(&mut out, "200 OK", "text/javascript; charset=utf-8", include_bytes!("mcs.js")),
        ("GET", _) => file(&mut out, &s.folders, within),
        ("POST", "send") => {
            if r.origin.strip_prefix("http://") != Some(s.host.as_str()) || !r.json {
                return say(&mut out, "403 Forbidden", "Only the plugin's own pages can send");
            }
            let Some(length) = r.length.filter(|n| *n <= MAX_MESSAGE) else {
                return say(&mut out, "413 Content Too Large", "Over 1 MiB");
            };
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let Ok(message) = serde_json::from_slice(&body) else {
                return say(&mut out, "400 Bad Request", "Not JSON");
            };
            match (s.hear)(FromPage::Message(message)) {
                Ok(()) => say(&mut out, "200 OK", ""),
                Err(why) => say(&mut out, "409 Conflict", &why),
            }
        }
        _ => say(&mut out, "405 Method Not Allowed", "Not allowed"),
    }
}

fn file(out: &mut impl Write, folders: &Folders, within: &str) -> io::Result<()> {
    let found = within.split_once('/').and_then(|(folder, rest)| {
        let root = match folder {
            "page" => folders.page.as_deref(),
            "run" => folders.run.as_deref(),
            _ => None,
        };
        read_file(&paths::resolve(root?, rest)?)
    });
    match found {
        Some((path, bytes)) => answer(out, "200 OK", paths::content_type(&path), &bytes),
        None => say(out, "404 Not Found", "Not found"),
    }
}

fn read_file(path: &Path) -> Option<(PathBuf, Vec<u8>)> {
    let f = std::fs::File::open(path).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.len() > MAX_FILE {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
    Some((path.into(), bytes))
}

fn events(out: &mut impl Write, s: &Shared) -> io::Result<()> {
    let from = {
        let mut pages = lock(&s.pages);
        if pages.len() >= MAX_PAGES {
            drop(pages);
            return say(out, "503 Service Unavailable", "This plugin's page is open too many times");
        }
        let (tx, rx) = sync_channel::<Arc<str>>(QUEUE);
        // Under the lock: a change to it is either in this or sent after it.
        let _ = tx.try_send(lock(&s.init).as_str().into());
        pages.push(tx);
        rx
    };
    // Dropping `from` takes the page off the list, at the next message.
    let done = stream_events(out, s, &from);
    drop(from);
    // One that left makes room now.
    s.tell("{\"type\":\"ping\"}");
    done
}

fn stream_events(out: &mut impl Write, s: &Shared, from: &Receiver<Arc<str>>) -> io::Result<()> {
    write!(
        out,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n"
    )?;
    let mut greeted = false;
    loop {
        match from.recv_timeout(PING) {
            // JSON has no line breaks of its own: one line, one event.
            Ok(text) => write!(out, "data: {text}\n\n")?,
            Err(RecvTimeoutError::Timeout) => write!(out, ":\n\n")?,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        out.flush()?;
        if !greeted {
            greeted = true;
            let _ = (s.hear)(FromPage::Opened);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc::channel;

    struct Bench {
        pages: Pages,
        heard: Receiver<FromPage>,
        root: PathBuf,
    }

    fn bench(name: &str) -> Bench {
        let root = std::env::temp_dir().join(format!("mcs-plugin-pages-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::write(root.join("web").join("page.html"), "<p>hello</p>").unwrap();
        std::fs::write(root.join("secret.txt"), "no").unwrap();
        let (tx, heard) = channel();
        let tx = Mutex::new(tx);
        let folders = Folders {
            page: Some(root.join("web")),
            run: None,
        };
        let pages = Pages::start(folders, &json!({ "type": "init" }), move |m| {
            if m == FromPage::Message(json!("refuse me")) {
                return Err("its service isn't running".into());
            }
            lock(&tx).send(m).map_err(|e| e.to_string())
        })
        .unwrap();
        Bench { pages, heard, root }
    }

    impl Bench {
        fn ask(&self, head: &str, body: &str) -> String {
            let mut c = TcpStream::connect(self.pages.at).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            c.write_all(format!("{head}\r\n\r\n{body}").as_bytes()).unwrap();
            let mut text = String::new();
            c.read_to_string(&mut text).unwrap();
            text
        }

        fn get(&self, path: &str, host: &str) -> String {
            self.ask(&format!("GET {path} HTTP/1.1\r\nHost: {host}"), "")
        }

        fn post(&self, origin: &str, body: &str) -> String {
            let (secret, host) = (&self.pages.shared.secret, &self.pages.shared.host);
            let head = format!(
                "POST /{secret}/send HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}",
                body.len()
            );
            self.ask(&head, body)
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn only_the_plugins_files_and_only_with_the_secret() {
        let b = bench("files");
        let (host, secret) = (b.pages.shared.host.clone(), b.pages.shared.secret.clone());
        assert!(host.starts_with("127.0.0.1:") && secret.len() == 32);
        let url = b.pages.page_url("page.html");
        let path = url.strip_prefix(&format!("http://{host}")).unwrap();
        let page = b.get(path, &host);
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("<p>hello</p>"), "{page}");
        assert!(page.contains("default-src 'none'") && page.contains("frame-ancestors 'none'"));
        assert!(b.get(&format!("/{secret}/mcs.js"), &host).starts_with("HTTP/1.1 200"));
        for (what, path, host) in [
            ("a name that leads here", path, "evil.example:80"),
            ("no secret", "/page/page.html", &host),
            ("nothing", "/", &host),
            ("out of the folder", &format!("/{secret}/page/../secret.txt"), &host),
            ("a folder it doesn't have", &format!("/{secret}/run/page.html"), &host),
            ("a list of the folder", &format!("/{secret}/page/"), &host),
        ] {
            assert!(b.get(path, host).starts_with("HTTP/1.1 404"), "{what}");
        }
    }

    #[test]
    fn a_page_and_its_service_talk_and_other_sites_cant() {
        let b = bench("talk");
        let own = format!("http://{}", b.pages.shared.host);
        assert!(b.post(&own, r#"{"action":"rtl"}"#).starts_with("HTTP/1.1 200"));
        assert_eq!(b.heard.recv().unwrap(), FromPage::Message(json!({ "action": "rtl" })));
        for origin in ["https://evil.example", "null", ""] {
            assert!(b.post(origin, "1").starts_with("HTTP/1.1 403"), "{origin}");
        }
        assert!(b.post(&own, "{").starts_with("HTTP/1.1 400"));
        let refused = b.post(&own, "\"refuse me\"");
        assert!(refused.starts_with("HTTP/1.1 409") && refused.ends_with("its service isn't running"));
        assert!(b.heard.try_recv().is_err());

        let mut c = TcpStream::connect(b.pages.at).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(c, "GET /{}/events HTTP/1.1\r\nHost: {}\r\n\r\n", b.pages.shared.secret, b.pages.shared.host).unwrap();
        assert_eq!(b.heard.recv_timeout(Duration::from_secs(10)).unwrap(), FromPage::Opened);
        b.pages.send(&json!({ "type": "service", "data": 1 }));
        b.pages.set_init(&json!({ "type": "init" })); // the same: not told
        b.pages.set_init(&json!({ "type": "init", "running": true }));
        let mut got = Vec::new();
        let mut lines = BufReader::new(c).lines();
        while got.len() < 3 {
            if let Some(m) = lines.next().unwrap().unwrap().strip_prefix("data: ") {
                got.push(serde_json::from_str::<Value>(m).unwrap());
            }
        }
        assert_eq!(
            got,
            [
                json!({ "type": "init" }),
                json!({ "type": "service", "data": 1 }),
                json!({ "type": "init", "running": true })
            ]
        );
        // Closed, the page's connection ends.
        let at = b.pages.at;
        drop(b);
        assert!(lines.map_while(Result::ok).all(|l| l.is_empty() || l == ":"));
        let gone = std::time::Instant::now();
        while TcpStream::connect(at).is_ok() {
            assert!(gone.elapsed() < Duration::from_secs(10), "still listening");
            thread::sleep(Duration::from_millis(20));
        }
    }
}
