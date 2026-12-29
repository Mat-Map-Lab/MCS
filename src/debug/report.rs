//! Report an issue (src/debug/ReportIssueDialog.tsx): describe the problem, and MCS adds its version,
//! the system, the vehicle and its latest log lines. The report is shown in full: "Copy report" puts it
//! on the clipboard, "Open on GitHub" opens a new issue in the browser with it filled in. Nothing is
//! sent before the user submits it there. What MCS adds holds no paths, names, addresses or logins.

use mcs_ui::tr;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Button, Context, Id, Label, Margin, OpenUrl, RichText, ScrollArea, TextEdit, Ui, vec2};

use mcs_pages::links::{self, Blocked};

use super::log_panel::line_text;
use super::syslog;
use crate::about;
use crate::theme;

/// Log lines attached to a report.
const LINES: usize = 100;
/// The longest link opened: browsers and GitHub refuse much longer ones.
const MAX_URL: usize = 7500;
/// As much of the log file's end is searched for the run before this one.
const TAIL: u64 = 256 * 1024;
const PASTE: &str = "\n### Logs\n_The full report, with logs, is on the clipboard: paste it here._\n";

/// What is known of this run.
pub struct Now<'a> {
    pub adapter: &'a str,
    /// "ArduPlane (sysid 1)"; None: none seen.
    pub vehicle: Option<String>,
    /// The link, as [`mcs_vehicle::link::LinkConfig::describe`] says it; None: not connected.
    pub link: Option<String>,
}

pub struct Report {
    open: bool,
    summary: String,
    happened: String,
    steps: String,
    with_log: bool,
    with_crash: bool,
    /// The log as it was on opening.
    log: Vec<String>,
    /// The end of the run before this one, when it panicked.
    crash: Option<Vec<String>>,
    reading: Option<Receiver<Option<Vec<String>>>>,
    note: String,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            open: false,
            summary: String::new(),
            happened: String::new(),
            steps: String::new(),
            with_log: true,
            with_crash: true,
            log: Vec::new(),
            crash: None,
            reading: None,
            note: String::new(),
        }
    }
}

impl Report {
    /// What was typed before is kept until MCS closes.
    pub fn open(&mut self, ctx: &Context) {
        let names = names();
        let lines: Vec<Arc<syslog::Line>> = syslog::after(0);
        let last = lines.iter().skip(lines.len().saturating_sub(LINES));
        self.log = last.map(|l| clean(&line_text(l), &names)).collect();
        (self.open, self.note) = (true, String::new());
        let Some(file) = syslog::file().filter(|_| self.crash.is_none()) else {
            return;
        };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let read = crate::platform::spawn("last run's log", move || {
            let crash = tail(file).as_deref().and_then(crashed_run);
            let _ = tx.send(crash.map(|c| c.iter().map(|l| clean(l, &names)).collect()));
            ctx.request_repaint();
        });
        self.reading = read.is_ok().then_some(rx);
    }

    fn text(&self, now: &Now<'_>, logs: bool) -> String {
        let mut out = String::new();
        let mut section = |head: &str, body: &str| out.push_str(&format!("### {head}\n{body}\n\n"));
        let happened = self.happened.trim();
        section("What happened", if happened.is_empty() { "_(not described)_" } else { happened });
        if !self.steps.trim().is_empty() {
            section("Steps to reproduce", self.steps.trim());
        }
        let vehicle = match (&now.vehicle, &now.link) {
            (_, None) => "not connected".into(),
            (None, Some(l)) => format!("none seen on {}", clean(l, &[])),
            (Some(v), Some(l)) => format!("{v}, {}", clean(l, &[])),
        };
        let system = format!(
            "- MCS {}{}\n- Platform: {} {}, {}\n- Vehicle: {vehicle}",
            about::VERSION,
            about::commit(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            now.adapter,
        );
        section("System", &system);
        section("Network", &fenced(mcs_net::report().trim()));
        if logs && self.with_log && !self.log.is_empty() {
            section(&format!("System log (last {} lines)", self.log.len()), &fenced(&self.log.join("\n")));
        }
        if let Some(c) = self.crash.as_ref().filter(|_| logs && self.with_crash) {
            section("The last run's log (end)", &fenced(&c.join("\n")));
        }
        out.truncate(out.trim_end().len());
        out + "\n"
    }

    /// The link to a new issue, and whether the whole report is in it: too long, the logs are left out.
    fn link(&self, now: &Now<'_>) -> (String, bool) {
        let whole = issue_url(&self.summary, &self.text(now, true));
        if whole.len() <= MAX_URL {
            return (whole, true);
        }
        let short = issue_url(&self.summary, &(self.text(now, false) + PASTE));
        if short.len() <= MAX_URL {
            return (short, false);
        }
        // A long description: all of it is pasted.
        (issue_url(&self.summary, PASTE.trim_start()), false)
    }

    pub fn ui(&mut self, ctx: &Context, now: &Now<'_>) {
        if !self.open {
            return;
        }
        if let Some(Ok(crash)) = self.reading.as_ref().map(Receiver::try_recv) {
            (self.crash, self.reading) = (crash, None);
        }
        let screen = ctx.content_rect().size();
        let size = vec2(900.0_f32.min(screen.x * 0.92), 460.0_f32.min(screen.y * 0.7));
        let t = theme::of(ctx);
        let shown = egui::Modal::new(Id::unique("report an issue")).show(ctx, |ui| {
            ui.set_width(size.x);
            ui.label(RichText::new(tr!("Report an issue")).font(theme::bold(15.0)));
            ui.add_space(8.0);
            let text = self.text(now, true);
            ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                let half = (size.x - 14.0) / 2.0;
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.allocate_ui_with_layout(vec2(half, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(half);
                    ScrollArea::vertical().id_salt("form").max_height(size.y).show(ui, |ui| self.form(ui));
                });
                ui.allocate_ui_with_layout(vec2(half, size.y), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(half);
                    ui.label(RichText::new(tr!("issue report" => "Report")).size(11.0).color(t.text_muted));
                    egui::Frame::new()
                        .fill(t.bg_input)
                        .corner_radius(3.0)
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            ScrollArea::both().id_salt("report").auto_shrink(false).show(ui, |ui| {
                                ui.add(Label::new(RichText::new(&text).monospace().size(11.0)).extend());
                            });
                        });
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr!("Copy report")).clicked() {
                    ui.ctx().copy_text(text);
                    self.note = tr!("Report copied.").into();
                }
                let ready = !self.summary.trim().is_empty();
                let open = ui.add_enabled(ready, Button::new(tr!("Open on GitHub")));
                let hint = tr!("New issue on {repo}", repo = about::REPO);
                if open.on_hover_text(hint).on_disabled_hover_text(tr!("Write a summary first")).clicked() {
                    self.note = self.to_github(ui.ctx(), now, links::blocked());
                }
                let close = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = ui.button(tr!("Close")).clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(&self.note).size(11.0).color(t.text_muted)).truncate());
                    });
                    close
                });
                close.inner
            })
            .inner
        });
        if shown.inner || shown.should_close() {
            self.open = false;
        }
    }

    fn to_github(&self, ctx: &Context, now: &Now<'_>, blocked: Option<Blocked>) -> String {
        if blocked.is_some() {
            // The report rather than the link's address: one fits on the clipboard.
            ctx.copy_text(self.text(now, true));
            let page = format!("{}/issues/new", about::REPO);
            return tr!(
                "MCS doesn't open web pages now (network settings). The report was copied: paste it at {page}",
                page
            );
        }
        let (url, full) = self.link(now);
        if !full {
            ctx.copy_text(self.text(now, true));
        }
        ctx.open_url(OpenUrl::new_tab(url));
        if full {
            tr!("GitHub opens in your browser: check the report there and submit it.").into()
        } else {
            tr!("GitHub opens in your browser; the full report is on the clipboard: paste it in the description.").into()
        }
    }

    fn form(&mut self, ui: &mut Ui) {
        let t = theme::of(ui.ctx());
        let muted = |s: &str| RichText::new(s.to_string()).size(11.0).color(t.text_muted);
        let field = |ui: &mut Ui, name: &str, hint: &str, text: &mut String, rows: usize| {
            let label = ui.label(muted(name));
            let edit = if rows == 1 { TextEdit::singleline(text) } else { TextEdit::multiline(text) };
            ui.add(edit.desired_rows(rows).desired_width(f32::INFINITY).hint_text(hint))
                .labelled_by(label.id);
            ui.add_space(4.0);
        };
        field(ui, tr!("Summary"), tr!("One line: what went wrong"), &mut self.summary, 1);
        field(
            ui,
            tr!("What happened"),
            tr!("What you expected, and what MCS did instead"),
            &mut self.happened,
            4,
        );
        field(ui, tr!("Steps to reproduce"), tr!("1. Connect to …\n2. Click …"), &mut self.steps, 4);
        ui.checkbox(&mut self.with_log, tr!("Last {REPORT_LINES} system log lines", REPORT_LINES = LINES));
        let none = self.crash.is_none();
        ui.add_enabled_ui(!none, |ui| {
            let text = if none {
                tr!("End of the last run's log, if it crashed (none)")
            } else {
                tr!("End of the last run's log, which crashed")
            };
            let mut on = self.with_crash && !none;
            if ui.checkbox(&mut on, text).changed() {
                self.with_crash = on;
            }
        });
        ui.add_space(6.0);
        let about = tr!(
            "Read the report before you send it. MCS leaves file paths, user names, addresses and logins out of what it adds, but not out of what you write. Nothing is sent until you submit it on GitHub."
        );
        ui.add(Label::new(muted(about)).wrap());
    }
}

fn fenced(text: &str) -> String {
    format!("```\n{}\n```", text.replace("```", "'''"))
}

fn issue_url(title: &str, body: &str) -> String {
    format!("{}/issues/new?title={}&body={}", about::REPO, encoded(title.trim()), encoded(body))
}

/// For a link's query.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b.into()),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The end of a file.
fn tail(file: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    f.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The last lines of the run before this one, when it panicked.
fn crashed_run(log: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = log.lines().collect();
    let is_start = |l: &&str| l.contains(" mcs::debug::syslog: MCS ") && l.contains(" starting (");
    let this = lines.iter().rposition(is_start)?;
    let before = lines.get(..this)?;
    let run = before.get(before.iter().rposition(is_start).unwrap_or(0)..)?;
    let panicked = run.iter().any(|l| l.contains(" mcs::panic: "));
    panicked.then(|| run.iter().skip(run.len().saturating_sub(LINES / 2)).map(ToString::to_string).collect())
}

// ---------------------------------------------------------------- what isn't said

/// What this PC and its user are called.
fn names() -> Vec<String> {
    let mut all: Vec<String> = ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    let home = ["USERPROFILE", "HOME"].iter().filter_map(std::env::var_os);
    all.extend(home.filter_map(|h| Some(Path::new(&h).file_name()?.to_string_lossy().into_owned())));
    all.retain(|n| n.chars().count() >= 3);
    // "Ann Lee" before "Ann".
    all.sort_by_key(|n| std::cmp::Reverse(n.len()));
    all.dedup();
    all
}

/// A log line without paths, addresses, logins and these names. Rather too much is left out than too
/// little.
fn clean(text: &str, names: &[String]) -> String {
    let lines: Vec<String> = text.split('\n').map(|l| clean_line(l, names)).collect();
    lines.join("\n")
}

fn clean_line(line: &str, names: &[String]) -> String {
    let mut s = without_plugin_text(line);
    s = without_urls(&s);
    s = without_paths(&s);
    s = s.split(' ').map(clean_word).collect::<Vec<_>>().join(" ");
    for n in names {
        s = without_name(&s, n);
    }
    s
}

/// What a plugin says, and what it is started with, is its own affair.
fn without_plugin_text(line: &str) -> String {
    let said = line.split_once(": plugin ").and_then(|(_, after)| after.split_once(": "));
    said.map_or_else(|| line.into(), |(_, text)| format!("{}(left out)", line.strip_suffix(text).unwrap_or_default()))
}

fn without_urls(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once("://") {
        out.push_str(before);
        out.push_str("://<address>");
        rest = after.trim_start_matches(|c: char| !(c.is_whitespace() || "\"'`<>)".contains(c)));
    }
    out + rest
}

/// Whether `rest` starts with an absolute path. `before`: the character before it.
fn starts_path(before: Option<char>, rest: &str) -> bool {
    if before.is_some_and(|c| c.is_alphanumeric() || "\\/<>".contains(c)) {
        return false;
    }
    match rest.as_bytes() {
        [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic() => true,
        [b'\\', b'\\', ..] => true,
        // "/home/ann", not "/" or "3/4".
        [b'/', next, ..] if !next.is_ascii_whitespace() && *next != b'/' => {
            let word = rest.strip_prefix('/').and_then(|r| r.split(' ').next());
            word.is_some_and(|w| w.contains('/'))
        }
        _ => false,
    }
}

fn without_paths(s: &str) -> String {
    let mut out = String::new();
    let (mut before, mut rest) = (None, s);
    loop {
        let mut left = rest.chars();
        let Some(c) = left.next() else { break };
        if !starts_path(before, rest) {
            out.push(c);
            (before, rest) = (Some(c), left.as_str());
            continue;
        }
        // Up to a quote or ": ": a path can have anything else in it.
        let next = |at: usize| rest.get(at + 1..).and_then(|r| r.chars().next());
        let quote = |at: usize| !next(at).is_some_and(char::is_alphanumeric);
        let end = rest
            .char_indices()
            .find(|(at, c)| matches!(c, '"' | '`') || (*c == '\'' && quote(*at)) || (*c == ':' && *at > 1 && next(*at) == Some(' ')))
            .map_or(rest.len(), |(at, _)| at);
        out.push_str("<path>");
        // Where a panic was, in a source file.
        let (path, left) = rest.split_at_checked(end).unwrap_or((rest, ""));
        if path.contains(".rs:") {
            out.push('/');
            out.push_str(path.rsplit(['/', '\\']).next().unwrap_or_default());
        }
        (before, rest) = (path.chars().next_back(), left);
    }
    out
}

/// Files of MCS's own that a line may name.
const FILES: [&str; 13] = [
    "bin", "exe", "geojson", "json", "kml", "log", "mission", "part", "rs", "tlog", "toml", "txt", "ulg",
];

fn clean_word(word: &str) -> String {
    let edge = |c: char| !c.is_alphanumeric() && c != ':';
    let core = word.trim_matches(edge).trim_end_matches(':');
    if core.is_empty() {
        return word.into();
    }
    let instead = if core.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) {
        "<login>"
    } else if is_address(core) {
        "<address>"
    } else {
        return word.into();
    };
    word.replacen(core, instead, 1)
}

fn is_address(s: &str) -> bool {
    let ip = s.parse::<IpAddr>().ok().or_else(|| Some(s.parse::<SocketAddr>().ok()?.ip()));
    if let Some(ip) = ip {
        return !ip.is_loopback() && !ip.is_unspecified();
    }
    let first = s.split('/').next().unwrap_or_default();
    let host = |h: &str| !h.is_empty() && h.contains(char::is_alphabetic) && h.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c));
    let file = |h: &str| h.rsplit_once('.').is_some_and(|(_, e)| FILES.contains(&e.to_ascii_lowercase().as_str()));
    if let Some((h, port)) = first.rsplit_once(':') {
        let number = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
        return number && host(h) && !file(h) || h.parse::<IpAddr>().is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified());
    }
    let ends_as_name = first
        .rsplit_once('.')
        .is_some_and(|(a, e)| !a.is_empty() && e.len() >= 2 && e.chars().all(char::is_alphabetic));
    ends_as_name && host(first) && !file(first)
}

/// Every place it stands, in any case.
fn without_name(s: &str, name: &str) -> String {
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let mut out = String::new();
    let mut rest = s;
    loop {
        let mut after = rest.chars();
        let Some(c) = after.next() else { break };
        let mut left = rest.chars();
        if name.chars().all(|n| left.next().is_some_and(|c| same(c, n))) {
            out.push_str("<name>");
            rest = left.as_str();
        } else {
            out.push(c);
            rest = after.as_str();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Now<'static> = Now {
        adapter: "A card (Vulkan)",
        vehicle: None,
        link: None,
    };

    #[test]
    fn no_paths_names_addresses_or_logins() {
        let names = ["Ann O'Lee".to_string(), "ANNPC".to_string()];
        for (line, want) in [
            (
                r"layout not saved in C:\Users\Ann O'Lee\AppData\Local\MCS\layout.json: denied",
                "layout not saved in <path>: denied",
            ),
            (r#"moved to "D:\Smith, J\a (old) b\x.bin" now"#, r#"moved to "<path>" now"#),
            (r"kept as \\nas\ann\plan.mission", "kept as <path>"),
            ("not saved in /home/ann/.local/share/mcs/a.json: full", "not saved in <path>: full"),
            (
                "connecting to rtsp://ann:secret@10.0.0.9/live?key=1 (tcp)",
                "connecting to rtsp://<address> (tcp)",
            ),
            ("RTK: connecting to ann:pw@caster.example.org:2101/MOUNT", "RTK: connecting to <login>"),
            ("connected: TCP 192.168.4.1:5760", "connected: TCP <address>"),
            ("connected: UDP base-station:14550", "connected: UDP <address>"),
            ("no answer from tiles.example.org.", "no answer from <address>."),
            ("connected: UDP listen 127.0.0.1:14550", "connected: UDP listen 127.0.0.1:14550"),
            ("connected: COM3 @ 57600", "connected: COM3 @ 57600"),
            (
                "14:05 INFO mcs::x: plugin lights: token abc C:\\x",
                "14:05 INFO mcs::x: plugin lights: (left out)",
            ),
            ("ann o'lee on AnnPC has 3/4 in settings.json", "<name> on <name> has 3/4 in settings.json"),
            (r"panicked at C:\Users\x\.cargo\egui\src\ui.rs:12:5: oh", "panicked at <path>/ui.rs:12:5: oh"),
            (r"thread 'main': panicked at src\lib.rs:12:5:", r"thread 'main': panicked at src\lib.rs:12:5:"),
            (
                "terrain N47E008 download failed, pausing downloads: timeout",
                "terrain N47E008 download failed, pausing downloads: timeout",
            ),
        ] {
            assert_eq!(clean(line, &names), want);
        }
    }

    #[test]
    fn the_text_and_its_link() {
        let mut r = Report {
            summary: " Map & tiles ".into(),
            happened: "It ``` broke".into(),
            ..Report::default()
        };
        let text = r.text(&NOW, true);
        assert!(text.starts_with("### What happened\nIt ``` broke\n\n### System\n- MCS "), "{text}");
        assert!(
            text.contains("- Vehicle: not connected\n") && !text.contains("Steps") && !text.contains("log"),
            "{text}"
        );
        assert_eq!(encoded("é\n#"), "%C3%A9%0A%23");
        let (url, full) = r.link(&NOW);
        assert!(
            full && url.starts_with(&format!("{}/issues/new?title=Map%20%26%20tiles&body=", about::REPO)),
            "{url}"
        );

        r.log = vec!["a ``` line".into(); 1000];
        let text = r.text(&NOW, true);
        assert!(text.contains("### System log (last 1000 lines)\n```\na ''' line\n"));
        let (url, full) = r.link(&NOW);
        assert!(!full && url.len() <= MAX_URL && url.contains("clipboard") && !url.contains("%27%27%27%20line"));
        r.with_log = false;
        assert!(r.link(&NOW).1);
        r.happened = "long ".repeat(3000);
        let (url, full) = r.link(&NOW);
        assert!(!full && url.len() <= MAX_URL);

        let link = Some("TCP 10.1.1.1:5760".to_string());
        let vehicle = Some("ArduPlane (sysid 1)".to_string());
        let text = r.text(&Now { vehicle, link, ..NOW }, true);
        assert!(text.contains("- Vehicle: ArduPlane (sysid 1), TCP <address>\n"), "{text}");
    }

    #[test]
    fn the_last_run_only_if_it_crashed() {
        let start = "2026-12-03T14:05:09.123Z INFO  mcs::debug::syslog: MCS 0.11.0 starting (windows x86_64)";
        let panic = "2026-12-03T14:06:09.123Z ERROR mcs::panic: thread 'main': panicked at src/lib.rs:1:1:";
        let run = |all: &[&str]| crashed_run(&all.join("\n"));
        assert_eq!(run(&[start, panic, "oh", start, "now"]).unwrap(), [start, panic, "oh"]);
        assert!(run(&[start, panic, start, "fine", start]).is_none(), "the one before it is old news");
        assert!(run(&[start, panic]).is_none(), "this run's is in its log");
        assert!(run(&[]).is_none());
    }

    /// Opened, filled in and closed; the browser is only asked to open the link shown.
    #[test]
    fn the_dialog() {
        use eframe::egui::{Event, Key, Modifiers, OutputCommand, Pos2, RawInput, Rect};
        let ctx = Context::default();
        theme::set_fonts(&ctx);
        let mut r = Report::default();
        r.open(&ctx);
        let frame = |r: &mut Report, events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| r.ui(ui.ctx(), &NOW));
            out.textures_delta.clear();
            out.platform_output.commands
        };
        for _ in 0..3 {
            assert!(frame(&mut r, vec![]).is_empty(), "nothing by itself");
        }
        r.summary = "Broken".into();
        let c = Context::default();
        assert!(r.to_github(&c, &NOW, None).starts_with("GitHub opens"));
        let asked = c.output(|o| o.commands.clone());
        assert!(matches!(&asked[..], [OutputCommand::OpenUrl(u)] if u.url == r.link(&NOW).0), "{asked:?}");
        let c = Context::default();
        assert!(r.to_github(&c, &NOW, Some(Blocked::Offline)).contains("was copied"));
        let asked = c.output(|o| o.commands.clone());
        assert!(matches!(&asked[..], [OutputCommand::CopyText(t)] if *t == r.text(&NOW, true)), "{asked:?}");
        let key = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut r, vec![key]);
        assert!(!r.open && r.summary == "Broken");
    }
}
