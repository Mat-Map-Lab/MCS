//! MCS serve: a web server for a browser build of MCS, small enough for a container image of its
//! own (.github/workflows/planner-image.yml). It serves one folder of static files over plain HTTP and does nothing
//! else: GET and HEAD, no uploads, no directory listings, nothing outside the folder. TLS, if
//! wanted, is the job of whatever is in front of it (a reverse proxy).
//!
//! Only the standard library, on purpose: an image is then this one program, statically linked
//! with musl, plus the files it serves and the license texts. No third-party program is redistributed.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Connections served at once; more are closed straight away (a client tries again).
pub const MAX_CONNECTIONS: usize = 256;
/// A request's head (request line and headers) larger than this is refused.
const MAX_HEAD: u64 = 16 * 1024;
/// A client that sends or reads nothing for this long is dropped.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Serve `root` on `listener` until the process ends. Each connection has its own thread; one
/// that fails (or panics) never affects the others.
pub fn serve(listener: TcpListener, root: PathBuf) {
    let root = Arc::new(root);
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::SeqCst);
            continue; // dropped: closed
        }
        let (root, done) = (root.clone(), open.clone());
        let spawned = std::thread::Builder::new().spawn(move || {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| handle(stream, &root)));
            done.fetch_sub(1, Ordering::SeqCst);
        });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// One request, then the connection is closed.
fn handle(stream: TcpStream, root: &Path) {
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));
    let Ok(mut writer) = stream.try_clone() else { return };
    let response = match read_head(stream) {
        Some((method, target)) => respond(&method, &target, root),
        None => Response::text(400, "Bad Request"),
    };
    let _ = writer.write_all(&response.to_bytes());
    let _ = writer.flush();
}

/// The request line's method and target, after reading (and ignoring) the headers.
fn read_head(stream: TcpStream) -> Option<(String, String)> {
    let mut reader = BufReader::new(stream.take(MAX_HEAD));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if !version.starts_with("HTTP/1.") {
        return None;
    }
    let request = (method.to_string(), target.to_string());
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) => return None, // ended (or over MAX_HEAD) before the blank line
            Ok(_) if header == "\r\n" || header == "\n" => return Some(request),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// HEAD: the headers of a GET, no body.
    pub head_only: bool,
}

impl Response {
    fn text(status: u16, text: &str) -> Self {
        Response {
            status,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".into()), ("Cache-Control", "no-cache".into())],
            body: format!("{status} {text}\n").into_bytes(),
            head_only: false,
        }
    }

    fn reason(&self) -> &'static str {
        match self.status {
            200 => "OK",
            301 => "Moved Permanently",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            _ => "Internal Server Error",
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {} {}\r\n", self.status, self.reason());
        for (name, value) in &self.headers {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
        out.push_str(&format!(
            "Content-Length: {}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            self.body.len()
        ));
        let mut bytes = out.into_bytes();
        if !self.head_only {
            bytes.extend_from_slice(&self.body);
        }
        bytes
    }
}

/// The answer to `method target` for the files under `root`.
pub fn respond(method: &str, target: &str, root: &Path) -> Response {
    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            let mut r = Response::text(405, "Method Not Allowed");
            r.headers.push(("Allow", "GET, HEAD".into()));
            return r;
        }
    };
    let path = target.split(['?', '#']).next().unwrap_or("");
    let Some(decoded) = percent_decode(path).filter(|p| p.starts_with('/')) else {
        return Response::text(400, "Bad Request");
    };
    let Some(segments) = safe_segments(&decoded) else {
        return Response::text(404, "Not Found");
    };
    let mut file = root.to_path_buf();
    file.extend(&segments);
    if file.is_dir() {
        if !decoded.ends_with('/') {
            let mut r = Response::text(301, "Moved Permanently");
            r.headers.push(("Location", format!("{path}/")));
            return r;
        }
        file.push("index.html");
    }
    let Ok(body) = std::fs::read(&file) else {
        return Response::text(404, "Not Found");
    };
    // Hashed build output never changes under its name; everything else is checked each time.
    let cache = if segments.iter().any(|s| s == "assets") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Response {
        status: 200,
        headers: vec![("Content-Type", content_type(&file).into()), ("Cache-Control", cache.into())],
        body,
        head_only,
    }
}

/// The path's parts, or None when one could leave the folder or name a hidden file (`..`, `.x`,
/// a drive or a backslash).
fn safe_segments(path: &str) -> Option<Vec<String>> {
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| (!s.starts_with('.') && !s.contains(['\\', ':', '\0'])).then(|| s.to_string()))
        .collect()
}

/// `%xx` decoded; None for a bad escape or text that isn't UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

fn content_type(file: &Path) -> &'static str {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        // WebAssembly.instantiateStreaming needs exactly this.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder like the planner build: index.html, an asset, LICENSE, a hidden file.
    fn site() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcs-serve-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(dir.join("assets/mcs_web-1.wasm"), [0, 97, 115, 109]).unwrap();
        std::fs::write(dir.join("THIRD-PARTY-NOTICES.txt"), "notices").unwrap();
        std::fs::write(dir.join(".secret"), "no").unwrap();
        dir
    }

    #[test]
    fn serves_files_with_their_types() {
        let root = site();
        let r = respond("GET", "/", &root);
        assert_eq!(
            (r.status, r.header("content-type"), r.body.as_slice()),
            (200, Some("text/html; charset=utf-8"), b"<!doctype html>".as_slice())
        );
        assert_eq!(r.header("cache-control"), Some("no-cache"));
        let r = respond("GET", "/assets/mcs_web-1.wasm?x=1", &root);
        assert_eq!((r.status, r.header("content-type")), (200, Some("application/wasm")));
        assert!(r.header("cache-control").unwrap().contains("immutable"));
        assert_eq!(respond("GET", "/THIRD-PARTY-NOTICES.txt", &root).body, b"notices");
    }

    #[test]
    fn never_leaves_the_folder_or_shows_hidden_files() {
        let root = site();
        for t in [
            "/../Cargo.toml",
            "/assets/../../x",
            "/%2e%2e/x",
            "/.secret",
            "/a\\..\\b",
            "/C:/Windows/win.ini",
            "/missing",
        ] {
            assert_eq!(respond("GET", t, &root).status, 404, "{t}");
        }
        assert_eq!(respond("GET", "/%zz", &root).status, 400);
        assert_eq!(respond("GET", "no-slash", &root).status, 400);
    }

    #[test]
    fn get_and_head_only() {
        let root = site();
        let r = respond("POST", "/", &root);
        assert_eq!((r.status, r.header("allow")), (405, Some("GET, HEAD")));
        let r = respond("HEAD", "/", &root);
        assert_eq!(r.status, 200);
        let bytes = String::from_utf8(r.to_bytes()).unwrap();
        assert!(bytes.contains("Content-Length: 15\r\n") && bytes.ends_with("\r\n\r\n"), "{bytes}");
    }

    #[test]
    fn a_folder_without_its_slash_is_redirected() {
        let root = site();
        let r = respond("GET", "/assets", &root);
        assert_eq!((r.status, r.header("location")), (301, Some("/assets/")));
    }

    /// Over a real socket (127.0.0.1 only), a request split into pieces, and a junk one.
    #[test]
    fn answers_over_http() {
        let root = site();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || serve(listener, root));
        let ask = |parts: &[&str]| {
            let mut s = TcpStream::connect(addr).unwrap();
            for p in parts {
                s.write_all(p.as_bytes()).unwrap();
                s.flush().unwrap();
                std::thread::sleep(Duration::from_millis(20));
            }
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let ok = ask(&["GET /THIRD-PARTY-NOTICES.txt HTTP/1.1\r\nHost: x\r\n", "Accept: */*\r\n\r\n"]);
        assert!(ok.starts_with("HTTP/1.1 200 OK\r\n") && ok.ends_with("\r\n\r\nnotices"), "{ok}");
        assert!(ask(&["hello\r\n\r\n"]).starts_with("HTTP/1.1 400 "));
    }
}
