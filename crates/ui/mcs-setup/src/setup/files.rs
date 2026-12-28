//! VEHICLE > MAVFTP (src/vehicle/VehicleFiles.tsx): the vehicle's files over MAVLink FTP. Browse
//! folders, download files or whole folders, upload, view as text, new folder, rename, delete,
//! CRC32, from the toolbar or a right-click menu. While the vehicle is armed a transfer asks
//! first: it shares the radio link.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::cmp::Ordering as Order;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use egui::{
    self, Align, Align2, Color32, Context, CursorIcon, FontId, Id, Key, Layout, Margin, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use mcs_vehicle::ftp::{FtpEntry, FtpEntryKind};

use super::files_save::local_name_problem;
use super::files_work::{Batch, Direction, Place, Target, Transfer, VIEW_MAX, Work, base_name, file_name};
use super::kit::{self, Cx, Look, size};
use super::logs::{self, Logs};
use mcs_ui::confirm::{Confirm, How};
use mcs_ui::job::Job;
use mcs_ui::theme;
use mcs_ui::toast::{self, Severity};

/// Shortcuts to the folders that matter on an ArduPilot vehicle.
const PLACES: [(&str, Msg); 7] = [
    ("/", msg!("/ (root)")),
    ("/APM/LOGS", msg!("/APM/LOGS: flight logs")),
    ("/APM/scripts", msg!("/APM/scripts: Lua scripts")),
    ("/APM/terrain", msg!("/APM/terrain: terrain data")),
    ("@SYS", msg!("@SYS: system reports")),
    ("@PARAM", msg!("@PARAM: packed parameters")),
    ("@ROMFS", msg!("@ROMFS: firmware files")),
];
const CHANGED: Msg = msg!("The folder or vehicle shown changed: nothing was done");
const ROW: f32 = 26.0;
const TABLE: f32 = 900.0;
const SIZE_COLUMN: f32 = 110.0;
/// The app's `.danger-text`.
const DANGER_ITEM: Color32 = Color32::from_rgb(0xff, 0x70, 0x70);

/// The folder above `path` ("/APM/LOGS": "/APM", "@SYS": "/"); None at the root.
fn parent(path: &str) -> Option<&str> {
    let p = path.trim_end_matches('/');
    match p.rsplit_once('/') {
        _ if p.is_empty() => None,
        Some((above, _)) if !above.is_empty() => Some(above),
        _ => Some("/"),
    }
}

/// "/APM/LOGS": ("/", "/"), ("APM", "/APM"), ("LOGS", "/APM/LOGS"); "@SYS": ("/", "/"), ("@SYS", "@SYS").
fn crumbs(path: &str) -> Vec<(&str, String)> {
    let mut out = vec![("/", "/".to_string())];
    let mut at = path.starts_with('/').then(String::new);
    for part in path.split('/').filter(|p| !p.is_empty()) {
        let next = at.map_or_else(|| part.to_string(), |a| format!("{a}/{part}"));
        out.push((part, next.clone()));
        at = Some(next);
    }
    out
}

/// Why the vehicle can't store `name` as one path part.
fn name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some(tr!("Type a name"))
    } else if name.contains(['/', '\\', '\0']) {
        Some(tr!("No / or \\ in a name"))
    } else {
        matches!(name, "." | "..").then_some(tr!("Not a name"))
    }
}

/// Names without case, numbers in order, as file managers sort them: signs, then digits, then
/// letters.
fn by_name(a: &str, b: &str) -> Order {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    let number = |s: &mut std::iter::Peekable<std::str::Chars>| {
        let digits: String = std::iter::from_fn(|| s.next_if(char::is_ascii_digit)).collect();
        digits.trim_start_matches('0').to_string()
    };
    let class = |c: char| if c.is_alphabetic() { 2 } else { u8::from(c.is_numeric()) };
    loop {
        let (x, y) = match (a.peek().copied(), b.peek().copied()) {
            (Some(x), Some(y)) => (x, y),
            (x, y) => return x.is_some().cmp(&y.is_some()),
        };
        let c = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (x, y) = (number(&mut a), number(&mut b));
            x.len().cmp(&y.len()).then(x.cmp(&y))
        } else {
            a.next();
            b.next();
            class(x).cmp(&class(y)).then_with(|| x.to_lowercase().cmp(y.to_lowercase()))
        };
        if c != Order::Equal {
            return c;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SortKey {
    #[default]
    Name,
    Size,
}

/// Folders first, then by `key` (equal sizes by name). Folders have no size: by size they stay in
/// name order.
fn sort_entries(list: &mut [&FtpEntry], key: SortKey, desc: bool) {
    list.sort_by(|a, b| {
        let (dir_a, dir_b) = (is_dir(a), is_dir(b));
        let names = by_name(&a.name, &b.name);
        if dir_a != dir_b {
            return dir_b.cmp(&dir_a);
        }
        let c = match key {
            SortKey::Size if dir_a => return names,
            SortKey::Size => a.size.cmp(&b.size).then(names),
            SortKey::Name => names,
        };
        if desc { c.reverse() } else { c }
    });
}

fn is_dir(e: &FtpEntry) -> bool {
    e.kind == FtpEntryKind::Dir
}

/// "3 files, 2 folders"
fn count_text(entries: &[FtpEntry]) -> String {
    let dirs = entries.iter().filter(|e| is_dir(e)).count();
    let files = entries.len() - dirs;
    let (file_text, dir_text) = (tr!("{n} file" | "{n} files" % files), tr!("{n} folder" | "{n} folders" % dirs));
    match (files, dirs) {
        (0, 0) => tr!("no files or folders" => "nothing").into(),
        (_, 0) => file_text,
        (0, _) => dir_text,
        _ => format!("{file_text}, {dir_text}"),
    }
}

/// "3 selected, 1.2 MB"
fn selected_text(sel: &[FtpEntry]) -> String {
    match sel.iter().map(|e| e.size).sum::<u64>() {
        0 => tr!("{selRows} selected", selRows = sel.len()),
        bytes => tr!("{chosenCount} selected, {chosenSize}", chosenCount = sel.len(), chosenSize = size(bytes as f64)),
    }
}

/// "Uploading params.parm (2 of 3)… 12 KB of 40 KB"
fn transfer_text(t: &Transfer) -> String {
    if let Some((_, 0)) = t.batch {
        return tr!("Listing {path}…", path = t.path);
    }
    let name = if t.batch.is_some() { base_name(&t.path) } else { &t.path };
    let done = size(t.done as f64);
    let total = (t.total > 0).then(|| size(t.total as f64));
    if t.direction == Direction::Upload {
        match (t.batch, total) {
            (Some((index, count)), Some(total)) => tr!("Uploading {name} ({index} of {count})… {done} of {total}", name, index, count, done, total),
            (None, Some(total)) => tr!("Uploading {name}… {done} of {total}", name, done, total),
            (Some((index, count)), None) => tr!("Uploading {name} ({index} of {count})… {done}", name, index, count, done),
            (None, None) => tr!("Uploading {name}… {done}", name, done),
        }
    } else {
        match (t.batch, total) {
            (Some((index, count)), Some(total)) => tr!("Reading {name} ({index} of {count})… {done} of {total}", name, index, count, done, total),
            (None, Some(total)) => tr!("Reading {name}… {done} of {total}", name, done, total),
            (Some((index, count)), None) => tr!("Reading {name} ({index} of {count})… {done}", name, index, count, done),
            (None, None) => tr!("Reading {name}… {done}", name, done),
        }
    }
}

/// What a batch did.
fn report(upload: bool, r: &Batch) -> (Severity, String) {
    let size = size(r.bytes as f64);
    let mut text = if upload {
        tr!("Uploaded {n} file ({size})" | "Uploaded {n} files ({size})" % r.files, size)
    } else {
        tr!("Downloaded {n} file ({size})" | "Downloaded {n} files ({size})" % r.files, size)
    };
    if r.skipped > 0 {
        text += "; ";
        text += &tr!("{n} already there, kept" | "{n} already there, kept" % r.skipped);
    }
    if r.failed.is_empty() {
        return (Severity::Info, text);
    }
    let failed = tr!("{n} failed:" | "{n} failed:" % r.failed.len());
    (Severity::Warn, format!("{text}; {failed}\n{}", r.failed.join("\n")))
}

/// A transfer picked, on its way through the questions before it.
#[derive(Debug, Clone)]
struct Step {
    place: Place,
    /// "Download notes.txt": what the question and a failure name.
    what: String,
    want: Want,
    /// Yes was said to doing it while armed.
    armed_ok: bool,
    /// Yes was said to replacing these on the vehicle.
    replace_ok: Vec<String>,
}

#[derive(Debug, Clone)]
enum Want {
    File { name: String, dest: PathBuf },
    Many { entries: Vec<FtpEntry>, dest: PathBuf },
    Upload(Vec<PathBuf>),
    View(String),
}

struct Question {
    text: String,
    since: Instant,
    step: Step,
}

/// What work brought.
enum Done {
    Say(Severity, String, u64),
    Viewed(String, String),
    /// And these are selected.
    Select(Option<(Severity, String)>, Vec<String>),
    Deleted(Vec<String>),
}

struct Task {
    place: Place,
    what: String,
    /// The folder is read again, however it ended.
    reread: bool,
}

enum Editing {
    Mkdir(String),
    Rename { from: String, name: String },
}

#[derive(Clone, Copy)]
struct Menu {
    at: Pos2,
    on_row: bool,
}

/// What was pressed, done once the page is drawn.
enum Act {
    Go(String),
    Refresh,
    Upload,
    Mkdir,
    Download(Vec<FtpEntry>),
    View(String),
    Rename(String),
    Crc(String),
    Delete(Vec<FtpEntry>),
    Copy(Vec<FtpEntry>),
    SelectAll,
}

#[derive(Default)]
pub struct Files {
    pub logs: Logs,
    /// The folder shown: whose, on which link, and its entries.
    target: Option<Target>,
    link: Option<u64>,
    path: String,
    entries: Vec<FtpEntry>,
    error: Option<String>,
    listing: Job<Vec<FtpEntry>>,
    stop_listing: Arc<AtomicBool>,
    /// The component and link the page last looked at.
    seen: Option<(Target, u64)>,

    picker: Job<Option<Step>>,
    question: Option<Question>,
    work: Job<Done>,
    task: Option<Task>,
    cancel: Arc<AtomicBool>,
    shown: Arc<Mutex<Option<Transfer>>>,

    /// The entries as filtered and sorted.
    rows: Vec<FtpEntry>,
    selected: BTreeSet<String>,
    /// Where a Shift-click range starts, and the arrow keys move from.
    anchor: Option<String>,
    typed: String,
    filter: String,
    sort: (SortKey, bool),
    editing: Option<Editing>,
    /// The name field was just opened: it takes the focus.
    edit_new: bool,
    viewing: Option<(String, String)>,
    menu: Option<Menu>,
    scroll_to: Option<usize>,
}

impl Files {
    /// The component the page works on: the shown vehicle's autopilot (the one picked, once there
    /// is a picker).
    fn current(cx: &Cx) -> Option<Target> {
        cx.vehicle.map(|v| Target {
            sysid: v.sysid,
            compid: v.compid,
        })
    }

    /// The link its vehicle is heard on now.
    fn connected(cx: &Cx) -> Option<u64> {
        cx.live()?;
        cx.link().filter(|l| *l == cx.commands.hub.link_id())
    }

    fn here(&self) -> Option<Place> {
        Some(Place {
            target: self.target?,
            path: self.path.clone(),
            link: self.link?,
        })
    }

    fn changed(&self, cx: &Cx, p: &Place) -> bool {
        self.here().as_ref() != Some(p) || Self::current(cx) != Some(p.target) || cx.commands.hub.link_id() != p.link
    }

    /// `p` is the folder shown, and its listing is there.
    fn still_here(&self, cx: &Cx, p: &Place) -> bool {
        !self.changed(cx, p) && !self.listing.busy() && self.error.is_none()
    }

    fn transfer(&self) -> Option<Transfer> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Something was started and isn't done: a file dialog, a question, or work with the vehicle.
    fn busy(&self) -> bool {
        self.picker.busy() || self.question.is_some() || self.work.busy()
    }

    /// Read folder `path`. The entries of another folder go at once: none are shown that don't
    /// belong to the folder named.
    fn open_folder(&mut self, ctx: &Context, cx: &Cx, path: String) {
        let (Some(target), Some(link)) = (Self::current(cx), Self::connected(cx)) else {
            return;
        };
        if (self.target, self.link) != (Some(target), Some(link)) || self.path != path {
            self.entries.clear();
            self.selected.clear();
            self.filter.clear();
            (self.anchor, self.editing, self.menu) = (None, None, None);
        }
        (self.target, self.link, self.error) = (Some(target), Some(link), None);
        self.typed.clone_from(&path);
        self.path.clone_from(&path);
        self.resort();
        // The folder left behind needn't be read to its end.
        self.stop_listing.store(true, Ordering::SeqCst);
        self.stop_listing = Arc::default();
        let work = Work {
            hub: cx.commands.hub.clone(),
            place: Place { target, path, link },
            cancel: self.stop_listing.clone(),
            shown: Arc::default(),
            ctx: ctx.clone(),
        };
        self.listing.start(ctx, "ftp list", move || work.list(&work.place.path));
    }

    fn refresh(&mut self, ctx: &Context, cx: &Cx) {
        self.open_folder(ctx, cx, self.path.clone());
    }

    /// The rows, after the entries, the filter or the order changed.
    fn resort(&mut self) {
        let q = self.filter.trim().to_lowercase();
        let mut rows: Vec<&FtpEntry> = self.entries.iter().filter(|e| e.name.to_lowercase().contains(&q)).collect();
        sort_entries(&mut rows, self.sort.0, self.sort.1);
        self.rows = rows.into_iter().cloned().collect();
    }

    fn select(&mut self, names: impl IntoIterator<Item = String>) {
        self.selected = names.into_iter().collect();
    }

    /// The selection as shown: names gone after a refresh, a delete or a filter drop out.
    fn selection(&self) -> Vec<FtpEntry> {
        self.rows.iter().filter(|e| self.selected.contains(&e.name)).cloned().collect()
    }

    /// Every frame, whether or not the page shows.
    pub fn poll(&mut self, ctx: &Context, cx: &Cx) {
        self.logs.poll(ctx, cx);
        if let Some(r) = self.listing.take() {
            match r {
                Ok(entries) => self.entries = entries,
                Err(e) => (self.entries, self.error) = (Vec::new(), Some(e)),
            }
            self.resort();
        }
        // Files listed on another link are never shown, or acted on, as this one's.
        if self.link.is_some_and(|l| l != cx.commands.hub.link_id()) && !self.entries.is_empty() {
            self.entries.clear();
            self.selected.clear();
            self.editing = None;
            self.resort();
        }
        match self.picker.take() {
            Some(Ok(Some(step))) => self.proceed(ctx, cx, step),
            Some(Err(e)) => toast::bad(ctx, tr!("The file dialog didn't open: {error}", error = e)),
            Some(Ok(None)) | None => {}
        }
        self.ask(ctx, cx);
        if let Some(r) = self.work.take() {
            self.finish(ctx, cx, r);
        }
    }

    /// The question before a transfer, over whichever page shows.
    fn ask(&mut self, ctx: &Context, cx: &Cx) {
        let Some(q) = &self.question else { return };
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(12.0);
        let answer = egui::Modal::new(Id::unique("ftp question")).frame(frame).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("MAVFTP").font(theme::bold(13.0)));
            ui.add_space(4.0);
            ui.label(&q.text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                // Not by a click meant for what was here before.
                let ready = q.since.elapsed() > Duration::from_millis(400);
                let t = theme::of(ui.ctx());
                let yes = ui.add_enabled(ready, theme::colored(tr!("Yes"), t.danger_dim, t.danger)).clicked();
                (yes, ui.button(tr!("No")).clicked())
            })
            .inner
        });
        ctx.request_repaint_after(Duration::from_millis(400));
        if answer.inner.0 {
            if let Some(q) = self.question.take() {
                self.proceed(ctx, cx, q.step);
            }
        } else if answer.inner.1 || answer.should_close() {
            self.question = None;
        }
    }

    /// Start `step`, or ask first. Just before it starts, after any dialog or question, the
    /// folder shown must still be its folder, and what was not asked yet is asked now.
    fn proceed(&mut self, ctx: &Context, cx: &Cx, mut step: Step) {
        let uploads = matches!(step.want, Want::Upload(_));
        if self.changed(cx, &step.place) || (uploads && !self.still_here(cx, &step.place)) {
            return toast::bad(ctx, format!("{}: {}", step.what, CHANGED.tr()));
        }
        let mut ask = |text: String, step: Step| {
            let since = Instant::now();
            self.question = Some(Question { text, since, step });
        };
        if let Want::Upload(sources) = &step.want {
            // FAT ignores case: "A.TXT" would replace "a.txt" too.
            let taken = |n: &String| self.entries.iter().any(|e| e.name.eq_ignore_ascii_case(n));
            let replaced: Vec<String> = sources.iter().map(|s| file_name(s)).filter(taken).collect();
            if replaced.iter().any(|n| !step.replace_ok.contains(n)) {
                let text = tr!(
                    "Replace {names} in {folder} on the vehicle?",
                    names = replaced.join(", "),
                    folder = step.place.path
                );
                step.replace_ok = replaced;
                return ask(text, step);
            }
        }
        if !step.armed_ok && cx.commands.hub.is_armed(step.place.target.sysid) {
            step.armed_ok = true;
            let text = tr!(
                "The vehicle is ARMED. {what} anyway? It shares the telemetry link while it runs.",
                what = step.what
            );
            return ask(text, step);
        }
        let Step { place, mut what, want, .. } = step;
        if let Want::View(name) = &want {
            what = tr!("View {name}", name);
        }
        self.run(ctx, cx, place, what, uploads, move |w| match want {
            Want::File { name, dest } => {
                let n = w.download(&name, &dest)?;
                Ok(Done::Say(Severity::Info, tr!("Downloaded {name} ({size})", name, size = size(n as f64)), 4))
            }
            Want::Many { entries, dest } => {
                let (severity, text) = report(false, &w.download_many(&entries, &dest)?);
                Ok(Done::Say(severity, text, 8))
            }
            Want::Upload(sources) => {
                let r = w.upload_many(&sources)?;
                let names: Vec<String> = sources.iter().map(|s| file_name(s)).collect();
                let say = match names.as_slice() {
                    [name] if r.failed.is_empty() => (Severity::Info, tr!("Uploaded {name} (checked)", name)),
                    _ => report(true, &r),
                };
                Ok(Done::Select(Some(say), names))
            }
            Want::View(name) => Ok(Done::Viewed(w.place.file(&name), w.view(&name)?)),
        });
    }

    /// Work with the vehicle on a thread, one at a time.
    fn run(&mut self, ctx: &Context, cx: &Cx, place: Place, what: String, reread: bool, work: impl FnOnce(&Work) -> Result<Done, String> + Send + 'static) {
        if self.work.busy() {
            return;
        }
        // Its own flag and status line: a cancel never carries over.
        (self.cancel, self.shown) = (Arc::default(), Arc::default());
        let w = Work {
            hub: cx.commands.hub.clone(),
            place: place.clone(),
            cancel: self.cancel.clone(),
            shown: self.shown.clone(),
            ctx: ctx.clone(),
        };
        self.task = Some(Task { place, what, reread });
        self.work.start(ctx, "ftp", move || work(&w));
    }

    fn finish(&mut self, ctx: &Context, cx: &Cx, r: Result<Done, String>) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let Some(task) = self.task.take() else { return };
        let here = !self.changed(cx, &task.place);
        match r {
            Ok(Done::Say(severity, text, secs)) => toast::show(ctx, severity, text, Duration::from_secs(secs)),
            Ok(Done::Viewed(path, text)) => self.viewing = Some((path, text)),
            Ok(Done::Select(say, names)) => {
                if here {
                    self.select(names);
                }
                if let Some((severity, text)) = say {
                    toast::show(ctx, severity, text, Duration::from_secs(if severity == Severity::Info { 4 } else { 8 }));
                }
            }
            Ok(Done::Deleted(failed)) => {
                if here {
                    self.selected.clear();
                }
                if !failed.is_empty() {
                    toast::bad(ctx, format!("{}\n{}", tr!("Not deleted:"), failed.join("\n")));
                }
            }
            Err(e) if e == "cancelled" => toast::info(ctx, tr!("{what}: cancelled", what = task.what)),
            Err(e) => toast::bad(ctx, format!("{}: {e}", task.what)),
        }
        if task.reread && here {
            self.refresh(ctx, cx);
        }
    }

    /// Choose where in a file dialog (on a thread), then go on in [`Files::proceed`].
    fn pick(&mut self, ctx: &Context, what: String, dialog: impl FnOnce() -> Option<Want> + Send + 'static) {
        let Some(place) = self.here() else { return };
        self.picker.start(ctx, "ftp dialog", move || {
            Ok(dialog().map(|want| {
                let what = match &want {
                    Want::Upload(s) => match s.as_slice() {
                        [one] => tr!("Upload {name}", name = file_name(one)),
                        all => tr!("Upload {n} file" | "Upload {n} files" % all.len()),
                    },
                    _ => what,
                };
                Step {
                    place,
                    what,
                    want,
                    armed_ok: false,
                    replace_ok: Vec::new(),
                }
            }))
        });
    }

    fn download(&mut self, ctx: &Context, entries: Vec<FtpEntry>) {
        match entries.as_slice() {
            [] => {}
            [e] if !is_dir(e) => {
                let name = e.name.clone();
                // A name only the vehicle can have isn't suggested.
                let suggested = if local_name_problem(&name).is_none() { name.clone() } else { String::new() };
                self.pick(ctx, tr!("Download {first}", first = name), move || {
                    let dest = mcs_platform::FileDialog::new().set_file_name(suggested).save_file()?;
                    Some(Want::File { name, dest })
                });
            }
            _ => {
                let what = tr!("Download {first}", first = count_text(&entries));
                let title = mcs_ui::bidi::unmarked(&tr!("{what} into…", what));
                self.pick(ctx, what, move || {
                    let dest = mcs_platform::FileDialog::new().set_title(title).pick_folder()?;
                    Some(Want::Many { entries, dest })
                });
            }
        }
    }

    fn view(&mut self, ctx: &Context, cx: &Cx, name: String) {
        let Some(place) = self.here() else { return };
        let step = Step {
            place,
            what: tr!("Read {name}", name),
            want: Want::View(name),
            armed_ok: false,
            replace_ok: Vec::new(),
        };
        self.proceed(ctx, cx, step);
    }

    /// Only entries of the listing shown: none while another folder's is on its way.
    fn delete(&mut self, ctx: &Context, cx: &Cx, entries: Vec<FtpEntry>) {
        let listed = |e: &FtpEntry| self.entries.iter().any(|x| x.name == e.name && x.kind == e.kind);
        let place = self.here().filter(|p| self.still_here(cx, p) && entries.iter().all(listed));
        let Some(place) = place else {
            return toast::bad(
                ctx,
                format!("{}: {}", tr!("verb" => "Delete"), tr!("The folder shown changed: nothing was deleted")),
            );
        };
        self.run(ctx, cx, place, tr!("verb" => "Delete").into(), true, move |w| {
            w.remove_many(&entries).map(Done::Deleted)
        });
    }

    fn crc(&mut self, ctx: &Context, cx: &Cx, name: String) {
        let Some(place) = self.here() else { return };
        self.run(ctx, cx, place, tr!("CRC32 of {name}", name), false, move |w| {
            let path = w.place.file(&name);
            let text = match w.ftp(|ftp| ftp.crc(&path))? {
                Some(v) => tr!("CRC32 of {name}: {value}", name, value = format!("{:08X}", v)),
                None => tr!("The vehicle can't compute a CRC32").into(),
            };
            Ok(Done::Say(Severity::Info, text, 10))
        });
    }

    /// Enter in the name field.
    fn commit_edit(&mut self, ctx: &Context, cx: &Cx) {
        let name = match &self.editing {
            Some(Editing::Mkdir(name) | Editing::Rename { name, .. }) => name.clone(),
            None => return,
        };
        if let Some(why) = name_problem(&name) {
            self.edit_new = true;
            return toast::warn(ctx, why);
        }
        let (Some(editing), Some(place)) = (self.editing.take(), self.here()) else {
            return;
        };
        let what = match &editing {
            Editing::Mkdir(_) => tr!("New folder {name}", name),
            Editing::Rename { from, .. } if *from == name => return,
            Editing::Rename { from, .. } => tr!("Rename {from}", from),
        };
        if !self.still_here(cx, &place) {
            return toast::bad(ctx, format!("{what}: {}", CHANGED.tr()));
        }
        self.run(ctx, cx, place, what, true, move |w| {
            let to = w.place.file(&name);
            w.ftp(|ftp| match &editing {
                Editing::Mkdir(_) => ftp.create_dir(&to),
                Editing::Rename { from, .. } => ftp.rename(&w.place.file(from), &to),
            })?;
            Ok(Done::Select(None, vec![name]))
        });
    }

    fn copy_paths(&self, ctx: &Context, entries: &[FtpEntry]) {
        let place = |e: &FtpEntry| mcs_vehicle::ftp::join(&self.path, &e.name);
        let text = match entries {
            [] => self.path.clone(),
            _ => entries.iter().map(place).collect::<Vec<_>>().join("\n"),
        };
        toast::info(
            ctx,
            match entries.len() {
                0 | 1 => tr!("Copied {text}", text),
                n => tr!("Copied {n} path" | "Copied {n} paths" % n),
            },
        );
        ctx.copy_text(text);
    }

    fn act(&mut self, ctx: &Context, cx: &Cx, act: Act) {
        match act {
            Act::Go(path) => self.open_folder(ctx, cx, path),
            Act::Refresh => self.refresh(ctx, cx),
            Act::Upload => {
                let title = mcs_ui::bidi::unmarked(&tr!("Upload into {folder}", folder = self.path));
                self.pick(ctx, tr!("Upload").into(), move || {
                    mcs_platform::FileDialog::new().set_title(title).pick_files().map(Want::Upload)
                });
            }
            Act::Mkdir => (self.editing, self.edit_new) = (Some(Editing::Mkdir(String::new())), true),
            Act::Rename(from) => {
                let name = from.clone();
                (self.editing, self.edit_new) = (Some(Editing::Rename { from, name }), true);
            }
            Act::Download(entries) => self.download(ctx, entries),
            Act::View(name) => self.view(ctx, cx, name),
            Act::Crc(name) => self.crc(ctx, cx, name),
            Act::Delete(entries) => self.delete(ctx, cx, entries),
            Act::Copy(entries) => self.copy_paths(ctx, &entries),
            Act::SelectAll => self.selected = self.rows.iter().map(|e| e.name.clone()).collect(),
        }
    }

    /// Double-click or Enter: open a folder, view a small file, download the others.
    fn activate(&self, e: &FtpEntry) -> Act {
        if is_dir(e) {
            Act::Go(mcs_vehicle::ftp::join(&self.path, &e.name))
        } else if (1..=u64::from(VIEW_MAX)).contains(&e.size) {
            Act::View(e.name.clone())
        } else {
            Act::Download(vec![e.clone()])
        }
    }

    /// Click, Ctrl-click (toggle), Shift-click (range from the last click).
    fn click(&mut self, name: &str, m: Modifiers) {
        let at = |n: &str| self.rows.iter().position(|e| e.name == n);
        if let (true, Some(a), Some(b)) = (m.shift, self.anchor.as_deref().and_then(at), at(name)) {
            let range = self.rows.iter().take(a.max(b) + 1).skip(a.min(b)).map(|e| e.name.clone()).collect();
            if m.command {
                self.selected.extend::<BTreeSet<String>>(range);
            } else {
                self.selected = range;
            }
            return;
        }
        self.anchor = Some(name.into());
        if !m.command {
            self.select([name.into()]);
        } else if !self.selected.remove(name) {
            self.selected.insert(name.into());
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &Cx) {
        let ctx = ui.ctx().clone();
        // A new component or link: its root. The same one back with nothing shown: read it again.
        let now = Self::current(cx).zip(Self::connected(cx));
        if now.is_some() && now != self.seen {
            if now != self.target.zip(self.link) {
                self.open_folder(&ctx, cx, "/".into());
            } else if self.entries.is_empty() && !self.listing.busy() && self.error.is_none() {
                self.refresh(&ctx, cx);
            }
        }
        self.seen = now;
        let state = State {
            connected: now.is_some(),
            busy: self.busy(),
            transfer: self.transfer(),
            ready: now.is_some() && !self.listing.busy() && self.error.is_none(),
            sel: self.selection(),
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut act = self.toolbar(ui, &state);
        act = self.status(ui, cx, &state).or(act);
        if self.viewing.is_some() {
            let mut rest = ui.available_rect_before_wrap();
            let view = rest.split_top_bottom_at_fraction(0.6);
            rest = view.0;
            ui.scope_builder(egui::UiBuilder::new().max_rect(view.1), |ui| self.view_pane(ui));
            act = ui
                .scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| self.table(ui, cx, &state))
                .inner
                .or(act);
        } else {
            act = self.table(ui, cx, &state).or(act);
        }
        act = self.menu(&ctx, ui, &state).or(act);
        if let Some(a) = act {
            self.act(&ctx, cx, a);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, s: &State) -> Option<Act> {
        let up = parent(&self.path).map(String::from);
        let one = s.one();
        let file = one.filter(|e| !is_dir(e));
        // Moving to another folder is for when no transfer runs.
        let move_ok = s.connected && s.transfer.is_none();
        let act_ok = s.connected && !s.busy;
        let mut act = None;
        kit::toolbar(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let mut tool = |ui: &mut Ui, text: &str, on: bool, hint: &str, then: &dyn Fn() -> Option<Act>| {
                if kit::button(ui, text, Look::Plain, (!on).then_some(hint), hint) {
                    act = then();
                }
            };
            tool(
                ui,
                tr!("parent folder" => "↑ Up"),
                move_ok && up.is_some(),
                tr!("The folder above (Backspace)"),
                &|| up.clone().map(Act::Go),
            );
            tool(ui, tr!("⟳ Refresh"), move_ok, tr!("Read this folder again (F5)"), &|| Some(Act::Refresh));
            let path = egui::TextEdit::singleline(&mut self.typed)
                .align(Align2::LEFT_CENTER)
                .font(FontId::monospace(12.0))
                .desired_width(244.0);
            let path = ui
                .add_enabled(s.connected, path)
                .on_hover_text(tr!("A folder on the vehicle: type it and press Enter"));
            let entered = path.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let mut go = entered.then(|| match self.typed.trim() {
                "" => "/".to_string(),
                p => p.to_string(),
            });
            ui.add_enabled_ui(move_ok, |ui| {
                let hint = tr!("Folders an ArduPilot vehicle has (the SD card's are missing on a vehicle without one)");
                let places = egui::ComboBox::from_id_salt("ftp places").selected_text(tr!("Go to…")).width(80.0);
                let places = places.show_ui(ui, |ui| {
                    for (path, label) in PLACES {
                        if ui.selectable_label(false, label.tr()).clicked() {
                            go = Some(path.into());
                        }
                    }
                });
                places.response.on_hover_text(hint).on_disabled_hover_text(hint);
            });
            let filter = egui::TextEdit::singleline(&mut self.filter)
                .hint_text(tr!("Filter names…"))
                .desired_width(134.0);
            if ui.add_enabled(s.ready, filter).on_hover_text(tr!("Show only names containing this")).changed() {
                self.resort();
            }
            separator(ui);
            let hint = tr!("Copy files from this PC into this folder (each checked by the vehicle's CRC32)");
            tool(ui, tr!("⇧ Upload…"), act_ok && s.ready, hint, &|| Some(Act::Upload));
            tool(ui, tr!("+ New folder"), act_ok && s.ready, tr!("Create a folder here"), &|| Some(Act::Mkdir));
            separator(ui);
            let hint = tr!("Copy the selection to this PC (folders with everything in them)");
            tool(ui, tr!("⇩ Download…"), act_ok && !s.sel.is_empty(), hint, &|| {
                Some(Act::Download(s.sel.clone()))
            });
            let small = file.is_some_and(|e| e.size <= u64::from(VIEW_MAX));
            let hint = tr!("Show the selected file as text (up to {viewMaxKb} KB)", viewMaxKb = VIEW_MAX / 1024);
            tool(ui, tr!("view a file" => "View"), act_ok && small, &hint, &|| {
                file.map(|e| Act::View(e.name.clone()))
            });
            tool(
                ui,
                tr!("Rename"),
                act_ok && one.is_some(),
                tr!("Rename the selected file or folder (F2)"),
                &|| one.map(|e| Act::Rename(e.name.clone())),
            );
            let hint = tr!("The vehicle's CRC32 of the selected file (to compare with a copy)");
            tool(ui, "CRC32", act_ok && file.is_some(), hint, &|| file.map(|e| Act::Crc(e.name.clone())));
            let question = if s.sel.len() > 1 {
                tr!("Delete {selCount}?", selCount = s.sel.len())
            } else {
                tr!("Delete it?").into()
            };
            let hint = tr!("Delete the selection from the vehicle (folders only when empty)");
            let off = (!act_ok || s.sel.is_empty()).then_some(hint);
            if kit::ask_as(
                ui,
                "ftpDelete",
                ("ftp delete", self.delete_key(s)),
                tr!("Delete"),
                &question,
                Look::Danger,
                off,
                hint,
            ) {
                act = Some(Act::Delete(s.sel.clone()));
            }
            act = go.map(Act::Go).or(act.take());
            // At the right end while there is room.
            let free = ui.available_size_before_wrap().x - logs::button_width(ui) - 1.0;
            if free > 0.0 {
                ui.add_space(free);
            }
            logs::button(ui);
        });
        act
    }

    /// A Delete half confirmed starts over when what it would delete changes.
    fn delete_key(&self, s: &State) -> impl std::hash::Hash + std::fmt::Debug + use<> {
        let names: Vec<String> = s.sel.iter().map(|e| e.name.clone()).collect();
        (self.target, self.link, self.path.clone(), names)
    }

    fn status(&mut self, ui: &mut Ui, cx: &Cx, s: &State) -> Option<Act> {
        let t = theme::of(ui.ctx());
        let mut act = None;
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::hover());
        ui.painter().hline(line.x_range(), line.bottom(), Stroke::new(1.0, t.border));
        let inner = egui::UiBuilder::new()
            .max_rect(line.shrink2(vec2(10.0, 2.0)))
            .layout(Layout::left_to_right(Align::Center));
        // A child of its own: a scope would pull what follows up to its end.
        let ui = &mut ui.new_child(inner);
        ui.style_mut().override_font_id = Some(FontId::proportional(12.0));
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(tr) = &s.transfer {
            ui.label(transfer_text(tr));
            let (bar, _) = ui.allocate_exact_size(vec2(220.0, 8.0), Sense::hover());
            let part = if tr.total > 0 { (tr.done as f32 / tr.total as f32).min(1.0) } else { 0.05 };
            ui.painter().rect_filled(bar, 4.0, t.bg_input);
            ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * part), 4.0, t.accent);
            if let Some(rate) = kit::rate(tr.done, tr.total, tr.started) {
                ui.weak(rate);
            }
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().button_padding.y = 1.0;
            if ui
                .button(tr!("Cancel"))
                .on_hover_text(tr!("Stop this transfer (and the rest of the batch)"))
                .clicked()
            {
                self.cancel.store(true, Ordering::SeqCst);
            }
            // The speed and time left move on their own.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            return None;
        }
        if !s.connected {
            ui.weak(tr!("Connect a vehicle to see its files."));
            return None;
        }
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(format!(
            "{}:",
            cx.vehicle.map_or(String::new(), |v| tr!("Vehicle {vehicleSelect}", vehicleSelect = v.sysid))
        ));
        let all = crumbs(&self.path);
        for (i, (label, path)) in all.iter().enumerate() {
            if i > 1 {
                ui.weak("/");
            }
            if i + 1 == all.len() {
                ui.label(RichText::new(*label).font(theme::bold(12.0)));
            } else if ui.link(*label).clicked() {
                act = Some(Act::Go(path.clone()));
            }
        }
        if self.listing.busy() {
            ui.weak(format!("· {}", tr!("reading…")));
        } else if let Some(e) = &self.error {
            ui.add(egui::Label::new(RichText::new(format!("· {e}")).color(t.danger_text)).truncate());
        } else {
            let mut text = format!("· {}", count_text(&self.entries));
            if !self.filter.is_empty() {
                text += &format!(" · {}", tr!("{shownCount} shown", shownCount = self.rows.len()));
            }
            if s.sel.len() > 1 {
                text += &format!(" · {}", selected_text(&s.sel));
            }
            ui.weak(text);
        }
        if let Some(task) = self.task.as_ref().filter(|_| self.work.busy()) {
            ui.weak(format!("· {}", tr!("{busy}: waiting for the vehicle…", busy = task.what)));
        }
        act
    }

    fn table(&mut self, ui: &mut Ui, cx: &Cx, s: &State) -> Option<Act> {
        let t = theme::of(ui.ctx());
        let area = ui.available_rect_before_wrap();
        // The list takes the keys once clicked. Under the rows, so they get the pointer.
        let list = ui.interact(area, Id::unique("ftp list"), Sense::focusable_noninteractive());
        let mut act = self.keys(ui, &list, s);

        // Headings, which stay while the rows scroll.
        let width = area.width().min(TABLE);
        let (head, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
        let (name_head, size_head) = head.split_left_right_at_x(head.right() - SIZE_COLUMN);
        for (rect, key, text, hint) in [
            (name_head, SortKey::Name, tr!("Name"), tr!("Sort by name")),
            (size_head, SortKey::Size, tr!("Size"), tr!("Sort by size")),
        ] {
            let r = ui.interact(rect, Id::unique(("ftp sort", hint)), Sense::click()).on_hover_text(hint);
            let arrow = match self.sort {
                (k, false) if k == key => " ▴",
                (k, true) if k == key => " ▾",
                _ => "",
            };
            let (align, x) = match key {
                SortKey::Name => (Align2::LEFT_CENTER, rect.left() + 8.0),
                SortKey::Size => (Align2::RIGHT_CENTER, rect.right() - 8.0),
            };
            let color = if r.hovered() { t.text } else { t.text_muted };
            ui.painter()
                .text(pos2(x, rect.center().y), align, format!("{text}{arrow}"), theme::bold(12.0), color);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.sort = (key, self.sort.0 == key && !self.sort.1);
                self.resort();
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, t.border));

        let up = parent(&self.path).filter(|_| s.ready && self.filter.is_empty()).map(String::from);
        let mkdir = matches!(self.editing, Some(Editing::Mkdir(_)));
        let first = usize::from(mkdir) + usize::from(up.is_some());
        let body = ui.available_rect_before_wrap();
        let mut on_row = false;
        let mut scroll = egui::ScrollArea::vertical().id_salt("ftp rows").auto_shrink(false);
        if mkdir && self.edit_new {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        let out = scroll.show_viewport(ui, |ui, view| {
            let total = first + self.rows.len();
            let origin = ui.max_rect().left_top();
            ui.set_height(total as f32 * ROW);
            let row_at = |i: usize| Rect::from_min_size(origin + vec2(0.0, i as f32 * ROW), vec2(width, ROW));
            if let Some(i) = self.scroll_to.take() {
                ui.scroll_to_rect(row_at(first + i), None);
            }
            let from = (view.top() / ROW).max(0.0) as usize;
            let to = ((view.bottom() / ROW).ceil().max(0.0) as usize).min(total);
            for i in from..to {
                let r = row_at(i);
                if mkdir && i == 0 {
                    paint_row(ui, r, true, false);
                    paint_icon(ui, r, true);
                    self.name_field(ui, cx, r);
                } else if i < first {
                    let resp = ui.interact(r, Id::unique("ftp up row"), Sense::click()).on_hover_text(tr!("The folder above"));
                    paint_row(ui, r, false, resp.hovered());
                    paint_icon(ui, r, true);
                    ui.painter().text(
                        pos2(r.left() + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        "..",
                        FontId::proportional(12.0),
                        t.text,
                    );
                    if resp.double_clicked() && !s.busy {
                        act = up.clone().map(Act::Go);
                    }
                } else if let Some(e) = self.rows.get(i - first).cloned() {
                    on_row |= self.entry_row(ui, cx, s, r, &e, &mut act);
                }
            }
            if s.ready && self.rows.is_empty() && !mkdir {
                let text = if self.filter.is_empty() {
                    tr!("Empty folder")
                } else {
                    tr!("No names match the filter.")
                };
                let at = pos2(ui.clip_rect().center().x, row_at(first).top() + 30.0);
                ui.painter().text(at, Align2::CENTER_CENTER, text, FontId::proportional(13.0), t.text_muted);
            }
        });
        // Beside the rows: nothing is selected; a right click is about the folder.
        let bg = ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| body.contains(p) && out.inner_rect.contains(p))
            && list.layer_id == ui.layer_id();
        let over = bg && ui.ctx().rect_contains_pointer(ui.layer_id(), body);
        let (pressed, released, second) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.any_released(), i.pointer.secondary_clicked()));
        if over && !on_row && self.editing.is_none() {
            if pressed {
                self.selected.clear();
            }
            if second && s.connected {
                self.selected.clear();
                self.menu = ui.input(|i| i.pointer.interact_pos()).map(|at| Menu { at, on_row: false });
            }
        }
        // Also when the button is let go: egui takes the focus from what a row covers.
        if over && (pressed || released) && self.editing.is_none() {
            list.request_focus();
        }
        act
    }

    /// One entry; whether the pointer is on it.
    fn entry_row(&mut self, ui: &mut Ui, cx: &Cx, s: &State, r: Rect, e: &FtpEntry, act: &mut Option<Act>) -> bool {
        let t = theme::of(ui.ctx());
        let resp = ui.interact(r, Id::unique("ftp row").with(&e.name), Sense::click());
        let selected = self.selected.contains(&e.name);
        paint_row(ui, r, selected, resp.hovered());
        paint_icon(ui, r, is_dir(e));
        let font = FontId::proportional(12.0);
        if matches!(&self.editing, Some(Editing::Rename { from, .. }) if *from == e.name) {
            self.name_field(ui, cx, r);
        } else {
            let clip = r.with_max_x(r.right() - SIZE_COLUMN).intersect(ui.clip_rect());
            let at = pos2(r.left() + 30.0, r.center().y);
            ui.painter().with_clip_rect(clip).text(at, Align2::LEFT_CENTER, &e.name, font.clone(), t.text);
        }
        let mut resp = resp;
        if !is_dir(e) {
            let unknown = e.size == 0;
            let (text, color) = if unknown { ("?".into(), t.text_muted) } else { (size(e.size as f64), t.text) };
            ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, text, font, color);
            let on_size = resp.hover_pos().is_some_and(|p| p.x > r.right() - SIZE_COLUMN);
            if unknown && on_size {
                resp = resp.on_hover_text(tr!("The vehicle doesn't say (a virtual file)"));
            }
        }
        if self.editing.is_some() {
            return resp.contains_pointer();
        }
        if resp.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
            self.click(&e.name, ui.input(|i| i.modifiers));
        }
        if resp.double_clicked() && !s.busy && s.connected {
            *act = Some(self.activate(e));
        }
        if resp.secondary_clicked() && s.connected {
            // Outside the selection it selects just that one, as Explorer does.
            if !selected {
                self.click(&e.name, Modifiers::NONE);
            }
            self.menu = resp.interact_pointer_pos().map(|at| Menu { at, on_row: true });
        }
        resp.contains_pointer()
    }

    /// The name of a new folder or a rename: Enter keeps it, Escape or leaving it cancels.
    fn name_field(&mut self, ui: &mut Ui, cx: &Cx, row: Rect) {
        let new = std::mem::take(&mut self.edit_new);
        let (name, hint) = match &mut self.editing {
            Some(Editing::Mkdir(name)) => (name, tr!("Folder name")),
            Some(Editing::Rename { name, .. }) => (name, ""),
            None => return,
        };
        let rect = Rect::from_min_size(row.left_top() + vec2(28.0, 3.0), vec2(300.0, 20.0));
        let id = Id::unique("ftp name");
        let field = egui::TextEdit::singleline(name)
            .id(id)
            .hint_text(hint)
            .font(FontId::proportional(12.0))
            .margin(Margin::symmetric(4, 1));
        let r = ui.put(rect, field);
        if new {
            // The name without its extension, as Explorer does.
            let stem = name.rsplit_once('.').map(|(stem, _)| stem).filter(|s| !s.is_empty()).unwrap_or(name.as_str());
            let end = egui::text::CCursor::new(stem.chars().count());
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), id);
            r.request_focus();
        } else if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.commit_edit(ui.ctx(), cx);
        } else if !r.has_focus() && ui.input(|i| i.focused) {
            self.editing = None;
        }
    }

    fn keys(&mut self, ui: &Ui, list: &egui::Response, s: &State) -> Option<Act> {
        if !list.has_focus() || self.editing.is_some() || self.menu.is_some() || !s.connected {
            return None;
        }
        let filter = egui::EventFilter {
            vertical_arrows: true,
            escape: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(list.id, filter));
        let key = |m, k| ui.input_mut(|i| i.consume_key(m, k));
        if key(Modifiers::COMMAND, Key::A) {
            return Some(Act::SelectAll);
        }
        let (down, up) = (key(Modifiers::NONE, Key::ArrowDown), key(Modifiers::NONE, Key::ArrowUp));
        if (down || up) && !self.rows.is_empty() {
            let at = self.anchor.as_ref().and_then(|a| self.rows.iter().position(|e| e.name == *a));
            let next = match at {
                Some(i) if down => (i + 1).min(self.rows.len() - 1),
                Some(i) => i.saturating_sub(1),
                None => 0,
            };
            if let Some(name) = self.rows.get(next).map(|e| e.name.clone()) {
                self.click(&name, Modifiers::NONE);
                self.scroll_to = Some(next);
            }
        }
        if key(Modifiers::NONE, Key::Escape) {
            self.selected.clear();
        }
        if s.busy {
            return None;
        }
        if key(Modifiers::NONE, Key::F5) {
            Some(Act::Refresh)
        } else if key(Modifiers::NONE, Key::Backspace) {
            parent(&self.path).map(|p| Act::Go(p.into()))
        } else if key(Modifiers::NONE, Key::Enter) {
            s.one().map(|e| self.activate(e))
        } else if key(Modifiers::NONE, Key::F2) {
            s.one().map(|e| Act::Rename(e.name.clone()))
        } else {
            None
        }
    }

    fn view_pane(&mut self, ui: &mut Ui) {
        let Some((path, text)) = &self.viewing else { return };
        let t = theme::of(ui.ctx());
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0.0, t.bg_panel);
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, t.border));
        let mut close = false;
        let head = egui::Frame::new().inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(path).font(theme::bold(12.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("✕").on_hover_text(tr!("Close the view")).clicked();
                    if ui.button(tr!("Copy")).on_hover_text(tr!("Copy the text")).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                });
            });
        });
        ui.painter().hline(r.x_range(), head.response.rect.bottom(), Stroke::new(1.0, t.border));
        egui::ScrollArea::both().id_salt("ftp view").auto_shrink(false).show(ui, |ui| {
            // Read only: a `&str` can be selected and copied, not changed.
            let mut text = text.as_str();
            let shown = egui::TextEdit::multiline(&mut text)
                .font(FontId::monospace(12.0))
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY);
            egui::Frame::new().inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| ui.add(shown));
        });
        if close {
            self.viewing = None;
        }
    }

    /// The right-click menu.
    fn menu(&mut self, ctx: &Context, ui: &Ui, s: &State) -> Option<Act> {
        let menu = self.menu?;
        let mut open = s.connected;
        let mut act = None;
        let popup = egui::Popup::new(Id::unique("ftp menu"), ctx.clone(), menu.at, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(egui::containers::menu::menu_style)
            .gap(0.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .open_bool(&mut open);
        popup.show(|ui| {
            ui.set_min_width(200.0);
            act = if menu.on_row && !s.sel.is_empty() {
                self.entry_menu(ui, s)
            } else {
                self.folder_menu(ui, s)
            };
            if act.is_some() {
                ui.close();
            }
        });
        if !open {
            self.menu = None;
        }
        act
    }

    fn entry_menu(&self, ui: &mut Ui, s: &State) -> Option<Act> {
        let mut act = None;
        let mut item = |ui: &mut Ui, text: &str, on: bool, hint: &str, then: Act| {
            if ui.add_enabled(on, egui::Button::new(text)).on_disabled_hover_text(hint).clicked() {
                act = Some(then);
            }
        };
        let n = s.sel.len();
        let one = s.one();
        ui.weak(one.map_or_else(|| selected_text(&s.sel), |e| e.name.clone()));
        if let Some(e) = one {
            if is_dir(e) {
                item(ui, tr!("Open"), s.transfer.is_none(), "", self.activate(e));
            } else {
                let small = e.size <= u64::from(VIEW_MAX);
                let hint = if small {
                    String::new()
                } else {
                    tr!("Larger than {viewMaxKb} KB: download it", viewMaxKb = VIEW_MAX / 1024)
                };
                item(ui, tr!("View as text"), !s.busy && small, &hint, Act::View(e.name.clone()));
            }
        }
        let download = match n {
            _ if s.sel.iter().any(is_dir) => tr!("Download with folder contents…").into(),
            1 => tr!("Download…").into(),
            _ => tr!("Download {n} file…" | "Download {n} files…" % n),
        };
        item(ui, &download, !s.busy, "", Act::Download(s.sel.clone()));
        ui.separator();
        let name = one.map(|e| e.name.clone()).unwrap_or_default();
        item(ui, tr!("Rename"), !s.busy && one.is_some(), "", Act::Rename(name.clone()));
        item(ui, if n > 1 { tr!("Copy paths") } else { tr!("Copy path") }, true, "", Act::Copy(s.sel.clone()));
        if one.is_some_and(|e| !is_dir(e)) {
            item(ui, "CRC32", !s.busy, "", Act::Crc(name));
        }
        ui.separator();
        let (label, question) = match n {
            1 => (tr!("Delete").into(), tr!("Delete it? Click again").into()),
            _ => (
                tr!("Delete {n} item" | "Delete {n} items" % n),
                tr!("Delete {n} item? Click again" | "Delete {n} items? Click again" % n),
            ),
        };
        ui.scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for v in [&mut w.inactive, &mut w.hovered] {
                v.fg_stroke.color = DANGER_ITEM;
            }
            let delete = Confirm {
                id: Id::unique("ftp menu delete").with(self.delete_key(s)),
                label: &label,
                question: &question,
                how: How::As("ftpDelete"),
                fill: Color32::TRANSPARENT,
                border: Color32::TRANSPARENT,
                size: vec2(ui.available_width(), ui.spacing().interact_size.y),
            };
            let hint = tr!("Delete from the vehicle (folders only when empty)");
            if ui.add_enabled_ui(!s.busy, |ui| delete.ui(ui, hint)).inner {
                act = Some(Act::Delete(s.sel.clone()));
            }
        });
        act
    }

    fn folder_menu(&self, ui: &mut Ui, s: &State) -> Option<Act> {
        ui.weak(&self.path);
        let ok = !s.busy && s.ready;
        let item = |ui: &mut Ui, text: &str, on: bool, act: Act| ui.add_enabled(on, egui::Button::new(text)).clicked().then_some(act);
        let mut act = item(ui, tr!("Upload files here…"), ok, Act::Upload);
        act = item(ui, tr!("New folder"), ok, Act::Mkdir).or(act);
        ui.separator();
        act = item(ui, tr!("Select all"), !self.rows.is_empty(), Act::SelectAll).or(act);
        act = item(ui, tr!("Copy folder path"), true, Act::Copy(Vec::new())).or(act);
        item(ui, tr!("Refresh"), s.transfer.is_none(), Act::Refresh).or(act)
    }
}

/// What the page's parts go by, this frame.
struct State {
    connected: bool,
    busy: bool,
    transfer: Option<Transfer>,
    /// The folder's listing is there.
    ready: bool,
    sel: Vec<FtpEntry>,
}

impl State {
    fn one(&self) -> Option<&FtpEntry> {
        match self.sel.as_slice() {
            [e] => Some(e),
            _ => None,
        }
    }
}

fn separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(5.0, 24.0), Sense::hover());
    let line = Stroke::new(1.0, theme::of(ui.ctx()).border);
    ui.painter().vline(r.center().x, r.shrink(2.0).y_range(), line);
}

fn paint_row(ui: &Ui, r: Rect, selected: bool, hovered: bool) {
    let t = theme::of(ui.ctx());
    if selected {
        ui.painter().rect_filled(r, 0.0, t.accent.gamma_multiply(0.16));
    } else if hovered {
        ui.painter().rect_filled(r, 0.0, t.text.gamma_multiply(0.05));
    }
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, t.row_line));
}

fn paint_icon(ui: &Ui, r: Rect, dir: bool) {
    let t = theme::of(ui.ctx());
    let (icon, color) = if dir { ("📁", t.warn) } else { ("📄", t.text_muted) };
    ui.painter()
        .text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, icon, FontId::proportional(13.0), color);
}

#[cfg(test)]
mod tests {
    use super::super::files_fake::{Rig, wait};
    use super::super::kit::NoParams;
    use super::*;
    use egui::{Event, PointerButton, RawInput, Shape};
    use mcs_pages::Commands;
    use mcs_pages::messages::{Inbox, Messages};
    use mcs_vehicle::ftp_fake::FakeFtp;

    fn entry(name: &str, size: Option<u64>) -> FtpEntry {
        FtpEntry {
            name: name.into(),
            kind: if size.is_some() { FtpEntryKind::File } else { FtpEntryKind::Dir },
            size: size.unwrap_or(0),
        }
    }

    #[test]
    fn paths_and_names() {
        assert_eq!(
            ["/", "", "/APM", "/APM/LOGS/", "@SYS", "@SYS/x"].map(parent),
            [None, None, Some("/"), Some("/APM"), Some("/"), Some("@SYS")]
        );
        let show = |p| crumbs(p).into_iter().map(|(a, b)| format!("{a}={b}")).collect::<Vec<_>>().join(" ");
        assert_eq!(show("/APM/LOGS"), "/=/ APM=/APM LOGS=/APM/LOGS");
        assert_eq!(show("@SYS/a"), "/=/ @SYS=@SYS a=@SYS/a");
        assert!(["", "  ", "a/b", "a\\b", ".."].iter().all(|n| name_problem(n).is_some()));
        assert_eq!(name_problem("a b.txt"), None);
    }

    #[test]
    fn sorts_as_file_managers_do() {
        let list = [
            entry("log10.bin", Some(5)),
            entry("Log9.bin", Some(5)),
            entry("a", Some(9)),
            entry("_x", Some(1)),
            entry("z", None),
            entry("B", None),
        ];
        let sorted = |key, desc| {
            let mut rows: Vec<&FtpEntry> = list.iter().collect();
            sort_entries(&mut rows, key, desc);
            rows.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(sorted(SortKey::Name, false), "B z _x a Log9.bin log10.bin");
        assert_eq!(sorted(SortKey::Name, true), "z B log10.bin Log9.bin a _x");
        assert_eq!(sorted(SortKey::Size, false), "B z _x Log9.bin log10.bin a");
        assert_eq!(sorted(SortKey::Size, true), "B z a log10.bin Log9.bin _x");
        assert_eq!(count_text(&list), "4 files, 2 folders");
    }

    #[test]
    fn says_what_it_did() {
        let mut r = Batch {
            files: 2,
            bytes: 2048,
            skipped: 1,
            failed: Vec::new(),
        };
        assert_eq!(report(false, &r), (Severity::Info, "Downloaded 2 files (2.0 KB); 1 already there, kept".into()));
        r.failed.push("x: why".into());
        assert_eq!(report(true, &r).1, "Uploaded 2 files (2.0 KB); 1 already there, kept; 1 failed:\nx: why");
        let mut t = Transfer {
            path: "/a/b.txt".into(),
            direction: Direction::Upload,
            done: 1024,
            total: 0,
            started: Instant::now(),
            batch: None,
        };
        assert_eq!(transfer_text(&t), "Uploading /a/b.txt… 1.0 KB");
        (t.total, t.batch, t.direction) = (2048, Some((2, 3)), Direction::Download);
        assert_eq!(transfer_text(&t), "Reading b.txt (2 of 3)… 1.0 KB of 2.0 KB");
        t.batch = Some((0, 0));
        assert_eq!(transfer_text(&t), "Listing /a/b.txt…");
    }

    /// The page beside a fake vehicle.
    struct Page {
        ctx: Context,
        files: Files,
        commands: Commands,
        messages: Messages,
        time: f64,
        texts: Vec<(String, Pos2)>,
        modifiers: Modifiers,
        rig: Rig,
    }

    fn texts(shape: &Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            Shape::Text(t) => out.push((t.galley.text().into(), t.visual_bounding_rect().center())),
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }

    impl Page {
        fn new(fs: FakeFtp) -> Self {
            let (ctx, inbox) = (Context::default(), Inbox::default());
            theme::set_fonts(&ctx);
            theme::apply(&ctx, theme::DEFAULT);
            let rig = Rig::start(fs);
            let commands = Commands {
                hub: rig.hub.clone(),
                inbox: inbox.clone(),
                transfer: mcs_pages::transfer::Transfer::default(),
            };
            let messages = Messages::new(inbox, &ctx);
            let mut page = Self {
                ctx,
                files: Files::default(),
                commands,
                messages,
                time: 0.0,
                texts: Vec::new(),
                modifiers: Modifiers::NONE,
                rig,
            };
            page.settle();
            page
        }

        fn with<R>(&mut self, f: impl FnOnce(&mut Files, &Context, &Cx) -> R) -> R {
            let snapshot = self.commands.hub.snapshot();
            let cx = Cx {
                vehicle: snapshot.vehicles.first(),
                snapshot: Some(&snapshot),
                commands: &self.commands,
                messages: &self.messages,
                params: &NoParams,
            };
            f(&mut self.files, &self.ctx, &cx)
        }

        fn frame(&mut self, mut events: Vec<Event>) {
            events.insert(0, Event::ModifiersChanged(self.modifiers));
            self.time += 0.02;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 700.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let mut out = self.with(|files, _, cx| {
                ctx.run_ui(input, |ui| {
                    files.poll(ui.ctx(), cx);
                    files.ui(ui, cx);
                })
            });
            out.textures_delta.clear();
            self.texts.clear();
            for s in &out.shapes {
                texts(&s.shape, &mut self.texts);
            }
        }

        /// Until nothing runs.
        fn settle(&mut self) {
            let end = Instant::now() + Duration::from_secs(10);
            for i in 0.. {
                self.frame(Vec::new());
                if i > 3 && !self.files.listing.busy() && !self.files.work.busy() {
                    return;
                }
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn at(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().rev().find(|(t, _)| t == text);
            found.unwrap_or_else(|| panic!("no {text:?} in {:?}", self.texts)).1
        }

        fn press(&mut self, text: &str, button: PointerButton) {
            let pos = self.at(text);
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: self.modifiers,
                }]);
            }
            self.frame(Vec::new());
        }

        /// A click by itself, not the second of a double one.
        fn click(&mut self, text: &str) {
            self.time += 1.0;
            self.press(text, PointerButton::Primary);
        }

        fn double_click(&mut self, text: &str) {
            self.click(text);
            self.press(text, PointerButton::Primary);
            self.settle();
        }

        fn key(&mut self, key: Key) {
            for pressed in [true, false] {
                self.frame(vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: self.modifiers,
                }]);
            }
            self.frame(Vec::new());
        }

        fn selected(&self) -> String {
            self.files.selected.iter().cloned().collect::<Vec<_>>().join(" ")
        }

        fn has(&self, path: &str) -> bool {
            self.rig.fs.lock().unwrap().file(path).is_some()
        }

        /// As if the file dialog had answered `want`.
        fn picked(&mut self, place: Place, want: Want) {
            let step = Step {
                place,
                what: "Test".into(),
                want,
                armed_ok: false,
                replace_ok: Vec::new(),
            };
            self.with(|f, ctx, cx| f.proceed(ctx, cx, step));
        }

        fn said(&self, text: &str) -> bool {
            toast::texts(&self.ctx).iter().any(|t| t.contains(text))
        }
    }

    fn card() -> FakeFtp {
        let mut fs = FakeFtp::default();
        for n in ["a.txt", "b.txt", "c.txt", "d.txt"] {
            fs.put(&format!("/APM/{n}"), n.as_bytes().to_vec());
        }
        fs.put("/APM/LOGS/1.BIN", b"log".to_vec());
        fs
    }

    #[test]
    fn browse_select_rename_delete() {
        let mut p = Page::new(card());
        p.double_click("APM");
        assert_eq!(p.files.path, "/APM");
        p.click("b.txt");
        assert_eq!(p.selected(), "b.txt");
        p.modifiers = Modifiers::SHIFT;
        p.click("d.txt");
        assert_eq!(p.selected(), "b.txt c.txt d.txt");
        p.modifiers = Modifiers::COMMAND | Modifiers::CTRL;
        p.click("c.txt");
        assert_eq!(p.selected(), "b.txt d.txt");
        p.key(Key::A);
        assert_eq!(p.selected(), "LOGS a.txt b.txt c.txt d.txt");
        p.modifiers = Modifiers::NONE;
        p.key(Key::Escape);
        assert_eq!(p.selected(), "");
        p.click("b.txt");
        p.key(Key::ArrowDown);
        assert_eq!(p.selected(), "c.txt");

        // F2 selects the name without its extension: typing replaces only that.
        p.key(Key::F2);
        p.frame(vec![Event::Text("new".into())]);
        p.key(Key::Enter);
        p.settle();
        assert!(p.has("/APM/new.txt") && !p.has("/APM/c.txt"));
        assert_eq!(p.selected(), "new.txt");

        // A bad name stays open for another try; leaving the field cancels.
        p.click("+ New folder");
        p.frame(vec![Event::Text("x/y".into())]);
        p.key(Key::Enter);
        assert!(p.said("No / or") && p.files.editing.is_some());
        p.key(Key::Escape);
        assert!(p.files.editing.is_none());
        p.click("+ New folder");
        p.frame(vec![Event::Text("sub".into())]);
        p.key(Key::Enter);
        p.settle();
        assert!(p.rig.fs.lock().unwrap().dirs.contains("/APM/sub"));
        assert_eq!(p.selected(), "sub");
        p.click("new.txt");

        // One click only asks, and another selection asks anew.
        p.click("Delete");
        p.settle();
        assert!(p.has("/APM/new.txt"));
        p.click("a.txt");
        p.click("Delete");
        p.settle();
        assert!(p.has("/APM/a.txt") && p.has("/APM/new.txt"));
        p.click("Delete it?");
        p.settle();
        assert!(!p.has("/APM/a.txt") && p.has("/APM/new.txt"));

        // From the right-click menu, on what was clicked.
        p.press("b.txt", PointerButton::Secondary);
        assert_eq!(p.selected(), "b.txt");
        p.click("View as text");
        p.settle();
        assert_eq!(p.files.viewing, Some(("/APM/b.txt".into(), "b.txt".into())));
        assert!(p.files.menu.is_none());
        p.press("d.txt", PointerButton::Secondary);
        // The toolbar has a Delete too: the menu's is the last drawn.
        p.click("Delete");
        assert!(p.files.menu.is_some(), "it asks in the menu");
        p.click("Delete it? Click again");
        p.settle();
        assert!(!p.has("/APM/d.txt") && p.has("/APM/b.txt"));

        p.press("LOGS", PointerButton::Primary);
        p.key(Key::Enter);
        p.settle();
        assert_eq!(p.files.path, "/APM/LOGS");
        assert_eq!(p.selected(), "");
        p.click("1.BIN");
        p.key(Key::Backspace);
        p.settle();
        assert_eq!(p.files.path, "/APM");
    }

    #[test]
    fn nothing_is_done_to_another_folder_or_link() {
        let mut p = Page::new(card());
        p.double_click("APM");
        let place = p.files.here().unwrap();
        let entries = p.files.entries.clone();
        let dest = std::env::temp_dir().join(format!("mcs-native-guard-{}", std::process::id()));
        std::fs::write(&dest, b"mine").unwrap();
        p.with(|f, ctx, cx| f.open_folder(ctx, cx, "/APM/LOGS".into()));
        // While its listing is on its way, and once it is there.
        for _ in 0..2 {
            p.with(|f, ctx, cx| f.delete(ctx, cx, entries.clone()));
            p.picked(place.clone(), Want::Upload(vec![dest.clone()]));
            p.picked(
                place.clone(),
                Want::File {
                    name: "a.txt".into(),
                    dest: dest.clone(),
                },
            );
            assert!(!p.files.busy());
            p.settle();
        }
        assert!(p.said("nothing was deleted") && p.said(CHANGED.tr()));
        assert_eq!(std::fs::read(&dest).unwrap(), b"mine");
        assert_eq!(p.rig.fs.lock().unwrap().files.len(), 5);

        p.rig.hub.disconnect();
        p.settle();
        assert!(p.files.entries.is_empty(), "files of a closed link aren't shown");
        let here = p.files.here().unwrap();
        p.picked(here, Want::View("1.BIN".into()));
        assert!(!p.files.busy());
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn asks_before_replacing_and_while_armed() {
        let mut p = Page::new(card());
        p.double_click("APM");
        let source = std::env::temp_dir().join(format!("mcs-native-ask-{}", std::process::id())).join("A.TXT");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"mine").unwrap();
        p.rig.arm(true);
        let place = p.files.here().unwrap();
        let answer = |p: &mut Page, a: &str| {
            // Yes waits a moment.
            std::thread::sleep(Duration::from_millis(450));
            p.frame(Vec::new());
            p.click(a);
        };
        let text = |p: &Page| p.files.question.as_ref().map_or(String::new(), |q| q.text.clone());

        p.picked(place.clone(), Want::Upload(vec![source.clone()]));
        assert_eq!(text(&p), "Replace A.TXT in /APM on the vehicle?");
        p.settle();
        answer(&mut p, "Yes");
        assert!(text(&p).starts_with("The vehicle is ARMED. Test anyway?"), "{}", text(&p));
        answer(&mut p, "No");
        p.settle();
        assert!(!p.files.busy() && !p.has("/APM/A.TXT"));

        p.picked(place.clone(), Want::View("a.txt".into()));
        p.settle();
        assert!(p.files.viewing.is_none());
        answer(&mut p, "Yes");
        p.settle();
        assert!(p.files.viewing.is_some());

        // Disarmed: not asked; the folder is read again and the file selected.
        p.rig.arm(false);
        p.picked(place, Want::Upload(vec![source.clone()]));
        p.settle();
        answer(&mut p, "Yes");
        wait("the upload", || p.has("/APM/A.TXT"));
        p.settle();
        assert!(p.said("Uploaded A.TXT (checked)"));
        assert_eq!(p.selected(), "A.TXT");
        let _ = std::fs::remove_dir_all(source.parent().unwrap());
    }
}
