//! The web endpoint's HTTP side (hyper, on Tauri's Tokio runtime): the page, pairing, commands,
//! the event stream, the browser's files, map tiles and plugin pages.
//!
//! A request that changes anything (pairing, commands, uploads) must come from the page itself:
//! it carries `X-MCS-Remote`, which another site's page can't send here without a CORS
//! preflight this server never answers, and its Origin (when sent) is this server's. Everything
//! but the page's own files also needs the session cookie (SameSite=Strict, HttpOnly), which is
//! good only from the address that paired.

use std::convert::Infallible;
use std::future::Future;
use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Frame, Incoming};
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore, watch};

use mcs_vehicle::relay::RelayAccess;

use super::policy::{self, Need};
use super::{EpShared, MAX_SESSION_FILES, Session, Subscriber, watcher};

type Out = Response<BoxBody<Bytes, Infallible>>;

/// Connections open at once per endpoint (a page and its pop-outs, tiles in parallel).
const MAX_CONNECTIONS: usize = 128;
/// A client that sends no request head in this long is dropped.
const HEAD_TIMEOUT: Duration = Duration::from_secs(15);
/// A command's or pairing's body arriving (one that never does would hold a connection slot).
const BODY_TIMEOUT: Duration = Duration::from_secs(15);
/// An upload with nothing more arriving for this long is given up.
const UPLOAD_IDLE: Duration = Duration::from_secs(30);
/// A command's arguments (a whole plan, a parameter list) at most.
const MAX_COMMAND: usize = 32 * 1024 * 1024;
/// A file a browser sends (a flight log for LOG REVIEW) at most.
const MAX_UPLOAD: u64 = 2 * 1024 * 1024 * 1024;
/// A comment written now and then on an idle event stream, so a dead connection shows.
const PING: Duration = Duration::from_secs(15);
/// What a wrong pairing code waits before its answer.
const WRONG_CODE_WAIT: Duration = Duration::from_secs(1);

/// The page's rules: everything from this server, nothing from outside (as the WebView's CSP).
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data: blob:; \
    worker-src 'self' blob:; font-src 'self' data:; media-src 'self' data: blob:; frame-src 'self'; object-src 'none'; base-uri 'self'; \
    form-action 'none'; frame-ancestors 'self'";

/// Accept connections until the endpoint stops. An address not allowed (or disconnected by the
/// user) is closed at once; each connection runs on its own task.
pub(super) async fn accept_loop(ep: Arc<EpShared>, listener: std::net::TcpListener, mut stopped: watch::Receiver<bool>) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            *ep.error.lock().unwrap() = Some(e.to_string());
            return;
        }
    };
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, peer) = tokio::select! {
            r = listener.accept() => match r {
                Ok(c) => c,
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
            _ = stopped.changed() => return,
        };
        if *stopped.borrow() {
            return;
        }
        if !ep.allowed(peer.ip()) {
            continue; // dropped: closed
        }
        let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
        let (ep, mut stopped) = (ep.clone(), stopped.clone());
        tokio::spawn(async move {
            let _slot = slot;
            // Ends this connection when its event stream is closed (kicked, or not reading).
            let cancel = Arc::new(Notify::new());
            let for_service = cancel.clone();
            let service = hyper::service::service_fn(move |req| {
                let (ep, cancel) = (ep.clone(), for_service.clone());
                async move { Ok::<_, Infallible>(handle(&ep, req, peer, cancel).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEAD_TIMEOUT)
                .serve_connection(TokioIo::new(stream), service);
            tokio::select! {
                _ = conn => {}
                _ = stopped.changed() => {}
                _ = cancel.notified() => {}
            }
        });
    }
}

async fn handle(ep: &Arc<EpShared>, req: Request<Incoming>, peer: SocketAddr, cancel: Arc<Notify>) -> Out {
    let ip = peer.ip();
    if !ep.allowed(ip) {
        return text(403, "Forbidden");
    }
    let path = req.uri().path().to_string();
    let get = req.method() == Method::GET;
    let post = req.method() == Method::POST;
    match path.as_str() {
        "/" if get => match session(ep, &req, ip) {
            Some(_) => app_page(ep),
            None => html(PAIR_PAGE.into()),
        },
        // The desktop page as built has no bridge to MCS: only "/" serves it, with one.
        "/index.html" if get => redirect("/"),
        "/mcs/pair" if post => pair(ep, req, peer).await,
        "/mcs/session" if get => match session(ep, &req, ip) {
            Some(s) => json(
                200,
                json!({ "access": ep.access(), "dir": s.dir, "sep": std::path::MAIN_SEPARATOR_STR, "pc": pc_name() }),
            ),
            None => json(401, json!({ "err": "not paired" })),
        },
        "/mcs/invoke" if post => invoke(ep, req, ip).await,
        "/mcs/events" if get => events(ep, &req, ip, cancel),
        "/mcs/upload" if post => upload(ep, req, ip).await,
        "/mcs/download" if get => download(ep, &req, ip).await,
        "/mcs/leave" if post => {
            if let Some(s) = session(ep, &req, ip).filter(|_| same_origin(&req))
                && let Some(s) = ep.remove_session(s.id)
            {
                ep.end(&s);
            }
            json(200, json!({ "ok": null }))
        }
        p if get && p.starts_with("/mcstile/") => match session(ep, &req, ip) {
            Some(_) => protocol(ep, p["/mcstile".len()..].to_string(), false).await,
            None => text(401, "Unauthorized"),
        },
        p if get && p.starts_with("/mcsplugin/") => match session(ep, &req, ip) {
            Some(_) => protocol(ep, p["/mcsplugin".len()..].to_string(), true).await,
            None => text(401, "Unauthorized"),
        },
        p if get && !p.starts_with("/mcs/") => asset(ep, p),
        _ if get || post => text(404, "Not Found"),
        _ => text(405, "Method Not Allowed"),
    }
}

// ------------------------------------------------------------------ pairing and sessions

fn cookie_name(ep: &EpShared) -> String {
    // Cookies don't keep ports apart: each endpoint has its own name.
    format!("mcs_session_{}", ep.local_port.unwrap_or(0))
}

fn cookie<'a>(req: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    req.headers()
        .get_all(hyper::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| {
            let (k, v) = c.trim().split_once('=')?;
            (k == name).then_some(v)
        })
}

fn session(ep: &EpShared, req: &Request<Incoming>, ip: IpAddr) -> Option<Arc<Session>> {
    ep.session(cookie(req, &cookie_name(ep))?, ip)
}

/// A request the page itself made (see the module's doc).
fn same_origin(req: &Request<Incoming>) -> bool {
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    let from_page = header("x-mcs-remote") == Some("1");
    let origin_ok = match (header("origin"), header("host")) {
        (None, _) => true,
        (Some(origin), Some(host)) => origin == format!("http://{host}"),
        (Some(_), None) => false,
    };
    let site_ok = matches!(header("sec-fetch-site"), None | Some("same-origin") | Some("none"));
    from_page && origin_ok && site_ok
}

async fn pair(ep: &EpShared, req: Request<Incoming>, peer: SocketAddr) -> Out {
    if !same_origin(&req) {
        return text(403, "Forbidden");
    }
    let Some(body) = body_json(req, 4096).await else {
        return json(400, json!({ "err": "send the code as {\"code\": \"123456\"}" }));
    };
    let code = body.get("code").and_then(Value::as_str).unwrap_or("");
    match ep.pair(code, peer.ip(), peer.to_string()) {
        Ok(s) => {
            json(200, json!({ "access": ep.access() })).with_header("Set-Cookie", format!("{}={}; Path=/; HttpOnly; SameSite=Strict", cookie_name(ep), s.token))
        }
        Err(e) => {
            tokio::time::sleep(WRONG_CODE_WAIT).await;
            json(403, json!({ "err": e }))
        }
    }
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default()
}

// ------------------------------------------------------------------ commands

async fn invoke(ep: &EpShared, req: Request<Incoming>, ip: IpAddr) -> Out {
    let Some(s) = session(ep, &req, ip) else {
        return json(401, json!({ "err": "not paired" }));
    };
    if !same_origin(&req) {
        return text(403, "Forbidden");
    }
    let Some(body) = body_json(req, MAX_COMMAND).await else {
        return json(400, json!({ "err": "not a command" }));
    };
    // Disconnected while the body was arriving: nothing runs.
    if !s.live() {
        return json(401, json!({ "err": "not paired" }));
    }
    let (Some(cmd), args) = (
        body.get("cmd").and_then(Value::as_str).map(str::to_string),
        body.get("args").cloned().unwrap_or(json!({})),
    ) else {
        return json(400, json!({ "err": "not a command" }));
    };
    let refused = policy::refusal(&cmd, ep.access())
        .or_else(|| policy::refused_args(&cmd, &args))
        .or_else(|| foreign_path(&cmd, &args, &s.dir));
    if let Some(why) = refused {
        s.refused.fetch_add(1, Ordering::Relaxed);
        return json(403, json!({ "err": why }));
    }
    let need = policy::need(&cmd);
    if need == Some(Need::Skip) {
        return json(200, json!({ "ok": null }));
    }
    // A telemetry log playing back isn't shared: only what doesn't come from the link runs.
    if ep.playback() && !policy::without_the_link(&cmd) {
        if cmd == "link_status" {
            return json(200, json!({ "ok": super::playback_link(&json!({})) }));
        }
        return json(200, json!({ "err": super::PLAYBACK_TEXT }));
    }
    if cmd == "watch_sources" {
        let ids = args
            .get("ids")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        return match s.while_live(|| ep.host.watch_sources(&watcher(s.id), ids)) {
            Some(()) => json(200, json!({ "ok": null })),
            None => json(401, json!({ "err": "not paired" })),
        };
    }
    // A file written in its folder: one write at a time, only while it has room, and undone when
    // the file took it over the limit (its size is known only once written).
    let written = policy::written_file(&cmd)
        .and_then(|a| args.get(a))
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|p| p.parent() == Some(s.dir.as_path()));
    let _writing = match &written {
        Some(_) => Some(s.files.lock().await),
        None => None,
    };
    if written.is_some() && !s.room_for(1) {
        s.refused.fetch_add(1, Ordering::Relaxed);
        return json(200, json!({ "err": FULL }));
    }
    let mut args = args;
    if need == Some(Need::Read) && ep.access() == RelayAccess::Monitor {
        match read(ep, &cmd, &mut args) {
            Some(Ok(v)) => return json(200, json!({ "ok": v })),
            Some(Err(e)) => return json(200, json!({ "err": e })),
            None => {}
        }
    }
    if matches!(need, Some(Need::Control | Need::Read)) {
        s.commands.fetch_add(1, Ordering::Relaxed);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    if s.while_live(|| ep.host.invoke(cmd, args, Box::new(move |r| drop(tx.send(r))))).is_none() {
        return json(401, json!({ "err": "not paired" }));
    }
    let answer = rx.await;
    if let Some(path) = &written
        && !s.room_for(0)
    {
        let _ = std::fs::remove_file(path);
        s.refused.fetch_add(1, Ordering::Relaxed);
        return json(200, json!({ "err": FULL }));
    }
    match answer {
        Ok(Ok(v)) => json(200, json!({ "ok": v })),
        Ok(Err(e)) => json(200, json!({ "err": e })),
        Err(_) => json(500, json!({ "err": "MCS dropped the command" })),
    }
}

/// A browser's folder on the PC at its limit.
const FULL: &str = "this browser's files on the MCS PC are full: download or remove some, or sign out and pair again";

/// A watch-only browser's read, as a Monitor relay endpoint's is answered: from what MCS already
/// heard (never asking the vehicle), and a live graph without the rate it asks for. None: run
/// as it is (it asks the vehicle nothing).
fn read(ep: &EpShared, cmd: &str, args: &mut Value) -> Option<Result<Value, String>> {
    if cmd == "graph_samples" {
        if let Some(r) = args.get_mut("request").and_then(Value::as_object_mut) {
            r.insert("hz".into(), Value::Null);
        }
        return None;
    }
    let what = if cmd == "param_read" { "parameter" } else { "list" };
    Some(
        ep.host
            .known(cmd, args)
            .ok_or_else(|| format!("that {what} hasn't been read on the MCS PC yet (this browser may only watch)")),
    )
}

/// Why a command's file argument is refused: it isn't in the browser's own folder.
fn foreign_path(cmd: &str, args: &Value, dir: &Path) -> Option<String> {
    let mut paths = Vec::new();
    // A telemetry log to play back: one the browser sent.
    if cmd == "connect" && args.pointer("/config/kind").and_then(Value::as_str) == Some("tlog") {
        paths.push(args.pointer("/config/path").and_then(Value::as_str).unwrap_or("\0"));
    }
    for name in policy::path_args(cmd) {
        match args.get(name) {
            None | Some(Value::Null) => {}
            Some(Value::String(p)) => paths.push(p.as_str()),
            Some(Value::Array(a)) => paths.extend(a.iter().map(|v| v.as_str().unwrap_or("\0"))),
            Some(_) => paths.push("\0"),
        }
    }
    paths
        .into_iter()
        .any(|p| !in_dir(p, dir))
        .then(|| "a web browser can only use the files it sent to MCS".to_string())
}

/// `p` is `dir` itself or a file directly in it (no `..`, no hidden name).
fn in_dir(p: &str, dir: &Path) -> bool {
    let p = Path::new(p);
    if p == dir {
        return true;
    }
    let name_ok = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == clean_name(n));
    p.parent() == Some(dir) && name_ok
}

// ------------------------------------------------------------------ events

fn events(ep: &EpShared, req: &Request<Incoming>, ip: IpAddr, cancel: Arc<Notify>) -> Out {
    let Some(s) = session(ep, req, ip) else { return text(401, "Unauthorized") };
    let sub = Arc::new(Subscriber::new(cancel));
    s.streams.lock().unwrap().push(sub.clone());
    if !s.live() {
        sub.close();
    }
    ep.events.add(sub.clone());
    let body = EventBody {
        sub,
        session: s,
        ping: Box::pin(tokio::time::sleep(PING)),
        hello: Some(Bytes::from_static(b"retry: 2000\n\n")),
    };
    Response::builder()
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(BoxBody::new(body))
        .unwrap()
}

/// One browser's event stream: frames as they are queued, a ping when idle, ended when closed.
struct EventBody {
    sub: Arc<Subscriber>,
    /// Its browser's session: the stream leaves its list when it ends (a browser that reconnects
    /// often never piles up old ones).
    session: Arc<Session>,
    ping: Pin<Box<tokio::time::Sleep>>,
    hello: Option<Bytes>,
}

impl Body for EventBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        let this = &mut *self;
        if let Some(hello) = this.hello.take() {
            return Poll::Ready(Some(Ok(Frame::data(hello))));
        }
        if this.sub.closed.load(Ordering::SeqCst) {
            return Poll::Ready(None);
        }
        {
            let mut q = this.sub.queue.lock().unwrap();
            if let Some((_, frame)) = q.items.pop_front() {
                return Poll::Ready(Some(Ok(Frame::data(frame))));
            }
            q.waker = Some(cx.waker().clone());
        }
        if this.ping.as_mut().poll(cx).is_ready() {
            this.ping.as_mut().reset(tokio::time::Instant::now() + PING);
            return Poll::Ready(Some(Ok(Frame::data(Bytes::from_static(b": ping\n\n")))));
        }
        Poll::Pending
    }
}

impl Drop for EventBody {
    fn drop(&mut self) {
        self.sub.closed.store(true, Ordering::SeqCst);
        self.sub.queue.lock().unwrap().items.clear();
        self.session.streams.lock().unwrap().retain(|s| !Arc::ptr_eq(s, &self.sub));
    }
}

// ------------------------------------------------------------------ the browser's files

/// A file the browser picked: written to its folder under its own name (made safe, and new).
async fn upload(ep: &EpShared, req: Request<Incoming>, ip: IpAddr) -> Out {
    let Some(s) = session(ep, &req, ip) else {
        return json(401, json!({ "err": "not paired" }));
    };
    if !same_origin(&req) {
        return text(403, "Forbidden");
    }
    let name = query(&req, "name")
        .map(|n| clean_name(&n))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "file".into());
    let Ok((path, mut file)) = new_file(&s.dir, &name) else {
        return json(500, json!({ "err": "MCS couldn't keep the file" }));
    };
    let fail = |status, err: &str| {
        let _ = std::fs::remove_file(&path);
        json(status, json!({ "err": err }))
    };
    let _writing = s.files.lock().await;
    let mut body = req.into_body();
    let mut written = 0u64;
    let room = MAX_SESSION_FILES.saturating_sub(s.stored());
    loop {
        let frame = match tokio::time::timeout(UPLOAD_IDLE, body.frame()).await {
            Ok(Some(Ok(frame))) => frame,
            Ok(None) => break,
            Ok(Some(Err(_))) | Err(_) => return fail(400, "the file didn't arrive whole"),
        };
        if let Some(data) = frame.data_ref() {
            written += data.len() as u64;
            if written > MAX_UPLOAD {
                return fail(413, "the file is too large for MCS to take from a browser");
            }
            if written > room {
                return fail(413, FULL);
            }
            if file.write_all(data).is_err() {
                return fail(500, "MCS couldn't keep the file");
            }
        }
    }
    // Disconnected while it arrived: its folder is gone (or going), and so is the file.
    if !s.live() {
        return fail(401, "not paired");
    }
    json(200, json!({ "path": path }))
}

/// A file the browser saved (a command wrote it to its folder), to download.
async fn download(ep: &EpShared, req: &Request<Incoming>, ip: IpAddr) -> Out {
    let Some(s) = session(ep, req, ip) else { return text(401, "Unauthorized") };
    let Some(path) = query(req, "path").filter(|p| in_dir(p, &s.dir) && Path::new(p) != s.dir) else {
        return text(404, "Not Found");
    };
    let file = PathBuf::from(&path);
    let Ok(Ok(bytes)) = tokio::task::spawn_blocking(move || std::fs::read(file)).await else {
        return text(404, "Not Found");
    };
    let name = Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
    full(200, "application/octet-stream", bytes)
        .with_header(
            "Content-Disposition",
            format!("attachment; filename=\"{}\"; filename*=UTF-8''{}", ascii_name(&name), percent_encode(&name)),
        )
        .with_header("Cache-Control", "no-store")
}

/// A file name with nothing that could leave the folder or name a device.
fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .take(120)
        .collect();
    cleaned.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).to_string()
}

/// A new file `name` in `dir`, or "name (2).ext"… when that is taken: created here, so two
/// uploads of the same name at once never get the same file.
fn new_file(dir: &Path, name: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 1..10_000 {
        let path = if i == 1 { dir.join(name) } else { dir.join(format!("{stem} ({i}){ext}")) };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many files of that name"))
}

fn ascii_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' })
        .collect()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn query(req: &Request<Incoming>, name: &str) -> Option<String> {
    req.uri().query()?.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (percent_decode(&k.replace('+', " "))? == name)
            .then(|| percent_decode(&v.replace('+', " ")))
            .flatten()
    })
}

// ------------------------------------------------------------------ the page, tiles, plugins

/** The bridge (src/remote/entry.ts, built as its own file): first, before the app's script. */
const BRIDGE: &str = r#"<script type="module" src="/mcs-remote.js"></script>"#;

/** Before pairing: the same script asks for the code (`data-mcs-pair`), then reloads into the app. */
const PAIR_PAGE: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>MCS</title>
    <link rel="icon" type="image/svg+xml" href="/app-icon.svg" />
    <style>html, body { margin: 0; height: 100%; background: #1e2022; }</style>
    <script type="module" src="/mcs-remote.js"></script>
  </head>
  <body data-mcs-pair><div id="root"></div></body>
</html>
"#;

/// The app's page for a paired browser: index.html with the bridge before its first script.
fn app_page(ep: &EpShared) -> Out {
    let Some((bytes, _)) = ep.host.asset("/index.html") else {
        return text(404, "Not Found");
    };
    let page = String::from_utf8_lossy(&bytes);
    let page = match page.find("<script type=\"module\"") {
        Some(at) => format!("{}{BRIDGE}\n    {}", &page[..at], &page[at..]),
        None => return text(500, "Internal Server Error"),
    };
    html(page)
}

fn html(page: String) -> Out {
    full(200, "text/html; charset=utf-8", page.into_bytes())
        .with_header("Cache-Control", "no-store")
        .with_header("Content-Security-Policy", CSP)
        .with_header("Referrer-Policy", "no-referrer")
}

fn asset(ep: &EpShared, path: &str) -> Out {
    let Some(path) = percent_decode(path) else { return text(400, "Bad Request") };
    if safe_segments(&path).is_none() {
        return text(404, "Not Found");
    }
    let Some((bytes, mime)) = ep.host.asset(&path) else {
        return text(404, "Not Found");
    };
    // Hashed build output never changes under its name; everything else is checked each time.
    let cache = if path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    full(200, &mime, bytes)
        .with_header("Cache-Control", cache)
        .with_header("Content-Security-Policy", CSP)
        .with_header("Referrer-Policy", "no-referrer")
}

/// A map tile or a plugin page, as the WebView's protocols answer it (off the runtime's threads:
/// disk, and downloads through the network gate).
async fn protocol(ep: &EpShared, path: String, plugin: bool) -> Out {
    let host = ep.host.clone();
    let answer = tokio::task::spawn_blocking(move || if plugin { host.plugin_page(&path) } else { host.tile(&path) }).await;
    match answer {
        Ok(r) => r.map(|b| Full::new(Bytes::from(b)).boxed()),
        Err(_) => text(500, "Internal Server Error"),
    }
}

/// The path's parts, or None when one could leave the folder or name a hidden file.
pub(super) fn safe_segments(path: &str) -> Option<Vec<String>> {
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| (!s.starts_with('.') && !s.contains(['\\', ':', '\0'])).then(|| s.to_string()))
        .collect()
}

pub(super) fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ------------------------------------------------------------------ responses

async fn body_json(req: Request<Incoming>, max: usize) -> Option<Value> {
    let bytes = tokio::time::timeout(BODY_TIMEOUT, Limited::new(req.into_body(), max).collect())
        .await
        .ok()?
        .ok()?
        .to_bytes();
    serde_json::from_slice(&bytes).ok()
}

fn full(status: u16, content_type: &str, body: Vec<u8>) -> Out {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("X-Content-Type-Options", "nosniff")
        .body(Full::new(Bytes::from(body)).boxed())
        .unwrap()
}

fn text(status: u16, text: &str) -> Out {
    full(status, "text/plain; charset=utf-8", format!("{status} {text}\n").into_bytes()).with_header("Cache-Control", "no-store")
}

fn json(status: u16, value: Value) -> Out {
    full(status, "application/json", value.to_string().into_bytes()).with_header("Cache-Control", "no-store")
}

fn redirect(to: &str) -> Out {
    text(302, "Found").with_header("Location", to)
}

trait WithHeader {
    fn with_header(self, name: &'static str, value: impl Into<String>) -> Self;
}

impl WithHeader for Out {
    fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        if let Ok(v) = hyper::header::HeaderValue::from_str(&value.into()) {
            self.headers_mut().append(name, v);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_uploads_of_one_name_get_two_files() {
        let dir = std::env::temp_dir().join(format!("mcs-remote-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, _fa) = new_file(&dir, "plan.mission").unwrap();
        let (b, _fb) = new_file(&dir, "plan.mission").unwrap();
        assert_ne!(a, b);
        assert!(b.ends_with("plan (2).mission"), "{}", b.display());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_only_in_the_browsers_folder() {
        let dir = std::env::temp_dir().join("mcs-remote-x").join("7");
        let inside = dir.join("plan.mission");
        assert!(in_dir(inside.to_str().unwrap(), &dir));
        assert!(in_dir(dir.to_str().unwrap(), &dir), "the folder itself (a download's `within`)");
        for bad in [
            dir.join("..").join("8").join("x"),
            dir.join("sub").join("x"),
            dir.join(".hidden"),
            std::env::temp_dir().join("x.txt"),
        ] {
            assert!(!in_dir(bad.to_str().unwrap(), &dir), "{}", bad.display());
        }
        let args = json!({ "path": inside, "plan": {} });
        assert_eq!(foreign_path("plan_save_file", &args, &dir), None);
        assert!(foreign_path("plan_save_file", &json!({ "path": "C:\\Windows\\win.ini" }), &dir).is_some());
        assert!(foreign_path("plan_files_existing", &json!({ "paths": [inside, "C:\\x"] }), &dir).is_some());
        assert!(foreign_path("plan_save_file", &json!({ "path": 7 }), &dir).is_some());
        assert_eq!(foreign_path("ftp_download", &json!({ "dest": inside, "within": null }), &dir), None);
    }

    #[test]
    fn picked_names_are_made_safe() {
        assert_eq!(clean_name("..\\..\\Windows\\win.ini"), "win.ini");
        assert_eq!(clean_name("a/b/flight 1.bin"), "flight 1.bin");
        assert_eq!(clean_name(".env"), "env");
        assert_eq!(clean_name("con:x?.txt"), "conx.txt");
        assert_eq!(clean_name("..."), "");
    }
}
